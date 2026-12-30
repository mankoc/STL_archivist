//! Rescan and Generate Thumbnails for one archive: an archive the readers refuse
//! is reported, not guessed at. The results go to `storage::jobs::apply_rescan` / `replace_thumbnails`.

use std::collections::HashSet;

use crate::archive::ArchiveMember;
use crate::crawler::{SIZE_LIMIT_IMAGE, fallback_fingerprint};
use crate::metadata;
use crate::path_pattern;
use crate::rules::{self, Checks, MemberPath, PresupportPatterns};
use crate::storage::crawl::{WARNING_LOW_COMPRESSION, append_warning, round4, stat};
use crate::storage::jobs::Rescan;
use crate::winpath::WinPath;

/// The library settings a rescan uses. One set for a whole job: its
/// `patterns` report afterwards which gave up on names ([`PresupportPatterns::gave_up`]).
#[derive(Debug)]
pub struct Options {
    pub unrar: String,
    pub warn: Checks,
    pub patterns: PresupportPatterns,
    /// Warn about a compression rate at or above this (`None`: off).
    pub low_compression: Option<f64>,
    /// An archive without images gets the picture of its first 3MF or sliced file.
    pub slicer_previews: bool,
    /// An archive still without images gets a picture of its largest model file (`render`).
    pub render_previews: bool,
}

/// Rescan values for the archive at `path`, whose record has `old_size`,
/// `old_mtime` and `old_hash`. The hash is recomputed only when the size or
/// modification time changed; the file list (`files`) is always read again.
/// `dismissed`: its files marked as not presupported.
pub fn rescan(path: &str, old_size: Option<i64>, old_mtime: Option<i64>, old_hash: &str, dismissed: &HashSet<String>, opts: &Options) -> Result<Rescan, String> {
    let path = &crate::relpath::on_disk(path);
    let p = std::path::Path::new(path);
    if !p.exists() {
        return Err("Archive not found".into());
    }
    let (fs_size, fs_mtime) = stat(path).unzip();
    let unchanged = fs_size.is_some() && fs_mtime.is_some() && fs_size == old_size && fs_mtime == old_mtime;
    let members = crate::archive::list_members(p).ok();
    // An empty or size/mtime fingerprint is read again, as crawls do: the readers may list it now.
    let trusted = unchanged && !old_hash.is_empty() && !old_hash.starts_with("fallback:");
    let hash = match &members {
        _ if trusted => old_hash.to_string(),
        Some(members) => crate::archive::fingerprint_of(members),
        None => fallback_fingerprint(path),
    };
    // The catalog listed above, not listed again.
    let listed = members.as_deref().ok_or("the server cannot read this archive; left unchanged")?;
    let extracted = crate::crawler::extract_listed(path, listed, &opts.unrar, Some(0), false);
    if extracted.names.is_empty() {
        return Err("Could not read archive contents — left unchanged".into());
    }
    let files = crate::crawler::link_contents(&extracted.contents);
    let parent = crate::winpath::native(&WinPath::new(path).parent().as_posix());
    let meta = metadata::extract(path, &files, Some(&parent));
    let release = meta.release_date.as_deref().map(path_pattern::parse_release_date).and_then(|(y, m)| y.map(|y| (y, m)));
    let names = &extracted.names;
    let warnings = rules::detect_warnings(names, opts.warn, &opts.patterns, dismissed);
    let name = WinPath::new(path).name().to_string();
    let mut scale_names = vec![name];
    scale_names.extend(names.iter().cloned());
    let compression_rate = match (fs_size, extracted.uncompressed) {
        (Some(s), Some(u)) if u > 0 => Some(round4(s as f64 / u as f64)),
        _ => None,
    };
    let mut warning = Some(warnings).filter(|w| !w.is_empty());
    if opts.low_compression.is_some_and(|t| compression_rate.is_some_and(|r| r >= t)) {
        warning = Some(append_warning(warning, WARNING_LOW_COMPRESSION));
    }
    let stl_files = names
        .iter()
        .filter(|n| rules::is_printable(n))
        .cloned()
        .collect();
    Ok(Rescan {
        archive_hash: hash,
        archive_size: fs_size,
        archive_mtime_ns: fs_mtime,
        compression_rate,
        title: meta.title,
        creator: meta.creator,
        source: meta.distributor,
        release,
        url: meta.url,
        description: meta.description,
        presupports: rules::detect_presupport(names, dismissed).to_string(),
        warning,
        scales: rules::detect_scale(&scale_names),
        stl_files,
        files: members,
    })
}

/// An archive's file names, and those of them marked as not presupported.
type Files<'a> = (&'a [String], &'a HashSet<String>);

/// `stored` (a model's warning lines) once its archive's files `before` became `after`: the
/// lines the files no longer give go, those they give now for the first time come. The others
/// stay as they are, and one that was cleared does not come back.
fn warnings_after(stored: Option<&str>, before: Files, after: Files, opts: &Options) -> Option<String> {
    let lines = |(names, dismissed): Files, checks| -> Vec<&str> {
        rules::explain_warnings(names, checks, &opts.patterns, dismissed).into_iter().map(|(w, _)| w).collect()
    };
    let (all_before, all_after) = (lines(before, Checks::default()), lines(after, Checks::default()));
    let mut out: Vec<&str> = stored.unwrap_or_default().split('\n').filter(|l| !l.trim().is_empty()).collect();
    out.retain(|l| !all_before.contains(l) || all_after.contains(l));
    for line in lines(after, opts.warn) {
        if !all_before.contains(&line) && !out.contains(&line) {
            out.push(line);
        }
    }
    (!out.is_empty()).then(|| out.join("\n"))
}

/// A record's `warning` and `presupports` once its files `before` became `after`. What a person
/// may have edited stays: only a presupport value that came from the files follows them.
pub(crate) fn follow(before: Files, after: Files, warning: Option<&str>, presupports: Option<&str>, opts: &Options) -> (Option<String>, String) {
    let detected = |(names, dismissed): Files| rules::detect_presupport(names, dismissed);
    let edited = presupports.filter(|p| *p != detected(before));
    (warnings_after(warning, before, after, opts), edited.unwrap_or_else(|| detected(after)).to_string())
}

/// The record's values after files were taken out of its archive, now at `path` with `files`;
/// `before`: the names it had. `warning` and `presupports` are the record's, and follow as
/// [`follow`] says.
pub fn after_removal(path: &str, before: Files, files: Vec<ArchiveMember>, warning: Option<&str>, presupports: Option<&str>, opts: &Options) -> Rescan {
    let (size, mtime) = stat(&crate::relpath::on_disk(path)).unzip();
    let names: Vec<String> = files.iter().map(|m| m.name.clone()).collect();
    let unpacked: u64 = files.iter().filter_map(|m| m.size).sum();
    let rate = size.filter(|_| unpacked > 0).map(|s| round4(s as f64 / unpacked as f64));
    let (mut warning, presupports) = follow(before, (&names, before.1), warning, presupports, opts);
    if opts.low_compression.is_some_and(|t| rate.is_some_and(|r| r < t)) {
        warning = crate::storage::maintenance::without_warning(warning.as_deref(), WARNING_LOW_COMPRESSION);
    }
    let mut stl_files: Vec<String> = names.iter().filter(|n| rules::is_printable(n)).cloned().collect();
    stl_files.sort();
    stl_files.dedup();
    Rescan {
        archive_hash: crate::archive::fingerprint_of(&files),
        archive_size: size,
        archive_mtime_ns: mtime,
        compression_rate: rate,
        title: None,
        creator: None,
        source: None,
        release: None,
        url: None,
        description: None,
        presupports,
        warning,
        scales: Vec::new(),
        stl_files,
        files: Some(files),
    }
}

/// What Generate Thumbnails stores for one archive.
#[derive(Debug, Default)]
pub struct Thumbnails {
    /// `(member name, JPEG or None for a failed conversion)` in member-name order.
    pub thumbs: Vec<(String, Option<Vec<u8>>)>,
    pub warning: Option<String>,
    /// Members whose conversion failed.
    pub failed: Vec<String>,
}

/// Generate Thumbnails: the archive's images, sorted by name, converted until
/// `max_thumbnails` succeed (failures are kept, as the desktop records them),
/// and the warnings (the desktop checks printable files here regardless of the
/// setting). Only as many images are read as may be needed: more after a failure.
/// `dismissed`: its files marked as not presupported.
pub fn thumbnails(path: &str, max_thumbnails: usize, max_size: u32, dismissed: &HashSet<String>, opts: &Options) -> Result<Thumbnails, String> {
    let path = &crate::relpath::on_disk(path);
    if !std::path::Path::new(path).exists() {
        return Err("archive not found".into());
    }
    let members = crate::archive::list_members(std::path::Path::new(path)).map_err(|_| "the server cannot read this archive")?;
    let mut images: Vec<String> = members
        .iter()
        .filter(|m| m.size.is_none_or(|s| s <= SIZE_LIMIT_IMAGE))
        .filter(|m| rules::IMAGE_SUFFIXES.contains(&MemberPath::new(&m.name).suffix().to_lowercase().as_str()))
        .map(|m| m.name.clone())
        .collect();
    images.sort();
    images.dedup();
    let mut out = Thumbnails::default();
    let mut stored = 0;
    let mut unread = None;
    let mut rest = images.as_slice();
    while stored < max_thumbnails && !rest.is_empty() {
        let (now, later) = rest.split_at((max_thumbnails - stored).min(rest.len()));
        rest = later;
        let read = match crate::archive::read_members_with(std::path::Path::new(path), now, &opts.unrar) {
            Ok(read) => read,
            Err(e) => {
                unread = Some(e.to_string());
                continue;
            }
        };
        // By name, whatever order the reader gives.
        let read: std::collections::BTreeMap<String, Vec<u8>> = read.into_iter().collect();
        for (name, raw) in read.into_iter().filter(|(_, raw)| raw.len() as u64 <= SIZE_LIMIT_IMAGE) {
            let jpeg = crate::thumbnail::make_thumbnail(&raw, max_size, true).ok();
            if jpeg.is_some() {
                stored += 1;
            } else {
                out.failed.push(name.clone());
            }
            out.thumbs.push((name, jpeg));
        }
    }
    // No picture of its own: the one a slicer file carries.
    let mut preview = false;
    if opts.slicer_previews
        && max_thumbnails > 0
        && stored == 0
        && let Some((name, picture)) = crate::previews::from_archive(std::path::Path::new(path), &members, &opts.unrar)
        && let Ok(jpeg) = crate::thumbnail::make_thumbnail(&picture, max_size, false)
    {
        out.thumbs.push((name, Some(jpeg)));
        preview = true;
    }
    // Still none: one drawn of its largest model file.
    if opts.render_previews
        && max_thumbnails > 0
        && stored == 0
        && !preview
        && let Some((name, jpeg)) = crate::render::from_archive(std::path::Path::new(path), &members, &opts.unrar, max_size)
    {
        out.thumbs.push((name, Some(jpeg)));
        preview = true;
    }
    if let Some(why) = unread.filter(|_| out.thumbs.is_empty()) {
        return Err(format!("the archive's images cannot be read ({why})"));
    }
    let warn = Checks { no_printable: true, ..opts.warn };
    let names: Vec<String> = members.into_iter().map(|m| m.name).collect();
    let mut w = rules::detect_warnings(&names, warn, &opts.patterns, dismissed);
    if preview {
        w = crate::storage::maintenance::without_warning(Some(&w), rules::WARNING_NO_IMAGES).unwrap_or_default();
    }
    out.warning = Some(w).filter(|w| !w.is_empty());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    fn png(rgb: [u8; 3]) -> Vec<u8> {
        let img = image::RgbImage::from_pixel(20, 10, image::Rgb(rgb));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn warnings_follow_the_files_removed() {
        let opts = Options {
            unrar: String::new(),
            warn: Checks { nested_archive: false, ..Checks::default() },
            patterns: PresupportPatterns::new::<&str>(None).unwrap(),
            low_compression: None,
            slicer_previews: false,
            render_previews: false,
        };
        let names = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let before = names(&["a_supported.stl", "a.stl", "a.png", "b.zip"]);
        let after = |stored: Option<&str>, left: &[&str]| warnings_after(stored, (&before, &HashSet::new()), (&names(left), &HashSet::new()), &opts);
        let supported = rules::WARNING_PRESUPPORTED;
        let both = format!("{supported}\nSomething else");
        assert_eq!(after(Some(&both), &["a.stl", "a.png"]).as_deref(), Some("Something else"));
        assert_eq!(after(Some(&both), &["a_supported.stl", "a.png"]), Some(both), "still true");
        assert_eq!(after(None, &["a_supported.stl", "a.png"]), None, "cleared stays cleared");
        assert_eq!(after(Some(supported), &["a.stl"]).as_deref(), Some(rules::WARNING_NO_IMAGES));
    }

    fn zip(path: &std::path::Path, members: &[(&str, &[u8])]) {
        let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for (n, d) in members {
            z.start_file(*n, o).unwrap();
            z.write_all(d).unwrap();
        }
        z.finish().unwrap();
    }

    fn opts() -> Options {
        Options {
            unrar: String::new(),
            warn: Checks::default(),
            patterns: PresupportPatterns::new(Some(rules::DEFAULT_PRESUPPORT_PATTERNS)).unwrap(),
            low_compression: None,
            slicer_previews: false,
            render_previews: false,
        }
    }

    #[test]
    fn rescan_reads_metadata_rules_and_hash() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("Hero 32mm.zip");
        let info = br#"{"name": "The Hero", "author": "Studio"}"#;
        zip(&p, &[("hero_supported.stl", b"solid\nendsolid\n"), ("parts/arm.obj", b"o"), ("info.json", info)]);
        let path = p.to_string_lossy().into_owned();
        let r = rescan(&path, None, None, "", &HashSet::new(), &opts()).unwrap();
        assert_eq!(r.archive_hash, crate::archive::fingerprint(&p).unwrap());
        assert_eq!(r.files, Some(crate::archive::list_members(&p).unwrap()), "the file list, read again");
        assert_eq!((r.title.as_deref(), r.creator.as_deref()), (Some("The Hero"), Some("Studio")));
        assert_eq!(r.scales, vec!["32 mm".to_string()]);
        assert_eq!(r.stl_files, vec!["hero_supported.stl".to_string(), "parts/arm.obj".to_string()]);
        assert!(r.warning.as_deref().unwrap().contains(rules::WARNING_NO_IMAGES));
        assert!(r.compression_rate.is_some());
        assert!(!r.warning.as_deref().unwrap().contains(WARNING_LOW_COMPRESSION), "off by default");
        let low = Options { low_compression: Some(0.95), ..opts() }; // stored members: no compression
        assert!(rescan(&path, None, None, "", &HashSet::new(), &low).unwrap().warning.unwrap().ends_with(WARNING_LOW_COMPRESSION));
        // Unchanged size and time: the stored hash is kept.
        let (s, m) = stat(&path).unwrap();
        assert_eq!(rescan(&path, Some(s), Some(m), "kept", &HashSet::new(), &opts()).unwrap().archive_hash, "kept");
        // Unless it is a size/mtime fingerprint: the readers list the archive now.
        let fallback = rescan(&path, Some(s), Some(m), "fallback:1:2", &HashSet::new(), &opts()).unwrap();
        assert_eq!(fallback.archive_hash, crate::archive::fingerprint(&p).unwrap());
        assert!(rescan(&dir.path().join("gone.zip").to_string_lossy(), None, None, "", &HashSet::new(), &opts()).is_err());
    }

    /// A ZIP member zipfile would not read (its local header names another file)
    /// is skipped alone: the archive's other members are still read.
    #[test]
    fn one_odd_zip_member_leaves_the_others() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.zip");
        zip(&path, &[("a.txt", b"one"), ("b.txt", b"two")]);
        let mut bytes = std::fs::read(&path).unwrap();
        bytes[30] = b'x'; // the first local header now says "x.txt"
        std::fs::write(&path, &bytes).unwrap();
        let read = crate::archive::read_members(&path, &["a.txt".into(), "b.txt".into()]).unwrap();
        assert_eq!(read, [("b.txt".to_string(), b"two".to_vec())]);
    }

    #[test]
    fn images_that_cannot_be_read_give_way_to_the_next() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.zip");
        let image = png([1, 2, 3]);
        zip(&path, &[("a.png", &image), ("b.png", &image), ("c.png", &image)]);
        let mut bytes = std::fs::read(&path).unwrap();
        let first = bytes.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
        bytes[first + 8] |= 1; // a.png is encrypted
        std::fs::write(&path, &bytes).unwrap();
        let t = thumbnails(&path.to_string_lossy(), 1, 100, &HashSet::new(), &opts()).unwrap();
        assert_eq!(t.thumbs.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["b.png"]);
    }

    #[test]
    fn thumbnails_stop_at_the_limit_and_keep_failures() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.zip");
        let (r, g) = (png([255, 0, 0]), png([0, 255, 0]));
        zip(&p, &[("b.png", &g), ("a.png", &r), ("broken.jpg", b"not an image"), ("c.png", &r), ("x.stl", b"s")]);
        let t = thumbnails(&p.to_string_lossy(), 2, 64, &HashSet::new(), &opts()).unwrap();
        let names: Vec<&str> = t.thumbs.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["a.png", "b.png"]);
        let t = thumbnails(&p.to_string_lossy(), 3, 64, &HashSet::new(), &opts()).unwrap();
        let names: Vec<&str> = t.thumbs.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["a.png", "b.png", "broken.jpg", "c.png"]);
        assert_eq!(t.failed, ["broken.jpg"]);
        assert_eq!(t.warning, None);
    }

    #[test]
    fn an_archive_without_images_takes_its_slicer_files_picture() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.zip");
        let package = {
            let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            z.start_file("Metadata/thumbnail.png", zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(&png([0, 0, 255])).unwrap();
            z.finish().unwrap().into_inner()
        };
        zip(&p, &[("x.stl", b"s"), ("plate.3mf", &package)]);
        let warn = Checks { no_images: true, ..Checks::default() };
        let with = |slicer_previews| thumbnails(&p.to_string_lossy(), 3, 64, &HashSet::new(), &Options { warn, slicer_previews, ..opts() }).unwrap();
        let t = with(true);
        assert_eq!(t.thumbs.iter().map(|(n, j)| (n.as_str(), j.is_some())).collect::<Vec<_>>(), [("plate.3mf", true)]);
        assert!(!t.warning.unwrap_or_default().contains(rules::WARNING_NO_IMAGES), "it has a picture");
        let t = with(false);
        assert!(t.thumbs.is_empty());
        assert!(t.warning.unwrap_or_default().contains(rules::WARNING_NO_IMAGES));
    }
}
