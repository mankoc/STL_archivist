//! Taking files out of an archive.
//!
//! The archive is never changed in place: what stays is written to a new file, which must then
//! list exactly the files kept, with their checksums, before the caller puts it in the
//! archive's place. Kept data is copied as it is packed. Only a 7z block that loses one of
//! several files is packed again, since its files are compressed as one: several files at a time.

use std::collections::HashSet;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

use super::{ArchiveError, ArchiveMember, extension, list_as, rar, sevenz, zip};
use crate::control::Control;

/// What the name of a new archive ends in until it takes the old one's place: no archive's
/// suffix, so that a crawl does not add it.
pub const UNFINISHED: &str = ".stlarchivist-tmp";

/// Progress is told in megabytes of the archive read.
pub const MB: u64 = 1 << 20;

/// The archive read: it reports the progress, and fails once a stop is requested.
pub(super) struct Watched<'a> {
    file: File,
    ctl: &'a Control,
    /// Bytes read that are not told yet.
    untold: u64,
}

impl Read for Watched<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.ctl.is_stopped() {
            // Not `Interrupted`, which readers take as a reason to try again.
            return Err(io::Error::other("stopped"));
        }
        let n = self.file.read(buf)?;
        self.untold += n as u64;
        self.ctl.advance(self.untold / MB);
        self.untold %= MB;
        Ok(n)
    }
}

impl Seek for Watched<'_> {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.file.seek(pos)
    }
}

/// The archive as the writers of each format read it.
pub(super) type Old<'a> = BufReader<Watched<'a>>;

/// Copy the bytes from `from` to `to` of the old archive.
pub(super) fn copy_range(old: &mut Old, from: u64, to: u64, out: &mut impl Write) -> io::Result<()> {
    old.seek(SeekFrom::Start(from))?;
    let len = to.saturating_sub(from);
    if io::copy(&mut old.take(len), out)? != len {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(())
}

/// The folders above `name`, without a `/` at the end.
fn folders(name: &str) -> impl Iterator<Item = &str> {
    let name = name.trim_end_matches('/');
    name.match_indices('/').map(|(at, _)| &name[..at])
}

/// The members left without those in `names`, and the names that go: these, and the entries of
/// folders that held nothing else.
fn split(members: Vec<ArchiveMember>, names: &HashSet<&str>) -> Result<(Vec<ArchiveMember>, HashSet<String>), String> {
    let listed: HashSet<&str> = members.iter().map(|m| m.name.as_str()).collect();
    if let Some(name) = names.iter().find(|n| !listed.contains(*n)) {
        return Err(format!("“{name}” is not in the archive; rescan the model to read its files again"));
    }
    let above: HashSet<&str> = names.iter().flat_map(|n| folders(n)).collect();
    // An entry for a folder above a file that goes; one with data is a file, whatever its name.
    let folder = |m: &ArchiveMember| m.size == Some(0) && above.contains(m.name.trim_end_matches('/'));
    let stays = |m: &&ArchiveMember| !names.contains(m.name.as_str());
    let used: HashSet<&str> = members.iter().filter(stays).filter(|m| !folder(m)).flat_map(|m| folders(&m.name)).collect();
    let emptied = |m: &ArchiveMember| folder(m) && !used.contains(m.name.trim_end_matches('/'));
    let gone: HashSet<String> = members.iter().filter(|m| !stays(m) || emptied(m)).map(|m| m.name.clone()).collect();
    let kept: Vec<ArchiveMember> = members.into_iter().filter(|m| !gone.contains(&m.name)).collect();
    if kept.iter().all(|m| m.size == Some(0)) {
        return Err("nothing would be left in the archive: delete the archive instead".into());
    }
    Ok((kept, gone))
}

/// Write the archive at `path` without the members `names` to a new file at `dest` (one there
/// is overwritten), and give the members left. All entries of a name go; so do the entries of
/// folders left empty. An error (or a stop) leaves no file at `dest`; `path` is only read. The
/// progress advances by each [`MB`] read; its total is the caller's to set.
pub fn remove_members(path: &Path, names: &[String], dest: &Path, ctl: &Control) -> Result<Vec<ArchiveMember>, String> {
    let kind = extension(path);
    let text = |e: ArchiveError| e.to_string();
    let names: HashSet<&str> = names.iter().map(String::as_str).collect();
    let (mut kept, gone) = split(list_as(path, &kind).map_err(text)?, &names)?;
    let written = write(path, &kind, &gone, dest, ctl).and_then(|()| list_as(dest, &kind)).map_err(text).and_then(|members| {
        let order = |a: &ArchiveMember, b: &ArchiveMember| (&a.name, a.crc, a.size).cmp(&(&b.name, b.crc, b.size));
        let mut found = members.clone();
        found.sort_by(order);
        kept.sort_by(order);
        if found == kept { Ok(members) } else { Err("the new archive does not hold the files kept; nothing was changed".to_string()) }
    });
    if written.is_err() {
        let _ = std::fs::remove_file(dest);
    }
    written
}

fn write(path: &Path, kind: &str, gone: &HashSet<String>, dest: &Path, ctl: &Control) -> Result<(), ArchiveError> {
    let file = File::open(path)?;
    let mut old = BufReader::with_capacity(MB as usize, Watched { file, ctl, untold: 0 });
    let out = BufWriter::with_capacity(MB as usize, File::create(dest)?);
    let out = match kind {
        "zip" => zip::write_without(path, &mut old, gone, out)?,
        "7z" => sevenz::write_without(&mut old, gone, out, ctl)?,
        "rar" => rar::write_without(path, &mut old, gone, out)?,
        other => return Err(ArchiveError::Unsupported(format!("archive type .{other}"))),
    };
    out.into_inner().map_err(|e| e.into_error())?.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::{fingerprint_of, list_members, read_members_with};

    type Files<'a> = &'a [(&'a str, &'a [u8])];

    /// Take `names` out of the archive at `path`: what is left, by name, once it took its place.
    fn remove(path: &Path, names: &[&str]) -> Result<Vec<String>, String> {
        let dest = path.with_extension("new");
        let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
        let before = std::fs::read(path).unwrap();
        let left = remove_members(path, &names, &dest, &Control::new());
        assert_eq!(dest.exists(), left.is_ok(), "nothing is left behind by an error");
        assert!(std::fs::read(path).unwrap() == before, "the archive itself is only read");
        let left = left?;
        std::fs::rename(&dest, path).unwrap();
        assert_eq!(fingerprint_of(&left), crate::archive::fingerprint(path).unwrap());
        Ok(left.into_iter().map(|m| m.name).collect())
    }

    fn holds(path: &Path, files: Files) {
        let names: Vec<String> = files.iter().map(|(n, _)| n.to_string()).collect();
        let unrar = std::env::var("STL_UNRAR").unwrap_or_default();
        let read: std::collections::HashMap<_, _> = read_members_with(path, &names, &unrar).unwrap().into_iter().collect();
        for (name, data) in files {
            assert!(read.get(*name).is_some_and(|d| d == data), "{name}");
        }
    }

    fn zip_of(path: &Path, files: Files) {
        let mut z = ::zip::ZipWriter::new(File::create(path).unwrap());
        z.set_comment("a comment").unwrap();
        for (name, data) in files {
            if name.ends_with('/') {
                z.add_directory(*name, ::zip::write::SimpleFileOptions::default()).unwrap();
            } else {
                z.start_file(*name, ::zip::write::SimpleFileOptions::default()).unwrap();
                z.write_all(data).unwrap();
            }
        }
        z.finish().unwrap();
    }

    #[test]
    fn a_zip_keeps_its_other_entries_as_they_are() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.zip");
        let files: Files = &[("sup/", b""), ("sup/été_supported.stl", &[b's'; 5000]), ("body.stl", &[b'b'; 9000]), ("bad.png", b"png"), ("x/", b""), ("x/arm.stl", b"arm")];
        zip_of(&p, files);
        // A program before the archive stays, and its entries' offsets then count from the file's start.
        let bytes = [b"MZ program".to_vec(), std::fs::read(&p).unwrap()].concat();
        std::fs::write(&p, bytes).unwrap();
        assert_eq!(remove(&p, &["sup/été_supported.stl", "bad.png"]).unwrap(), ["body.stl", "x/", "x/arm.stl"], "the folder left empty goes too");
        holds(&p, &[files[2], files[5]]);
        let bytes = std::fs::read(&p).unwrap();
        assert!(bytes.starts_with(b"MZ program") && bytes.ends_with(b"a comment"));
        assert!(!bytes.windows(9).any(|w| w == b"supported"), "nothing of a removed file stays");
        let mut z = ::zip::ZipArchive::new(File::open(&p).unwrap()).unwrap();
        assert_eq!(z.len(), 3);
        let mut data = String::new();
        z.by_name("x/arm.stl").unwrap().read_to_string(&mut data).unwrap();
        assert_eq!(data, "arm");
    }

    #[test]
    fn a_zip_with_zip64_records_is_written_with_them() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("many.zip");
        // More entries than the plain end record can count, before and after.
        let names: Vec<String> = (0..66_000).map(|k| format!("{k}.txt")).collect();
        let files: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b"x"[..])).collect();
        zip_of(&p, &files);
        assert_eq!(remove(&p, &["7.txt"]).unwrap().len(), 65_999);
        holds(&p, &[("65999.txt", b"x")]);
        let few: Vec<&str> = names[1000..].iter().map(String::as_str).collect();
        assert_eq!(remove(&p, &few).unwrap().len(), 999);
        assert_eq!(::zip::ZipArchive::new(File::open(&p).unwrap()).unwrap().len(), 999);
    }

    fn sevenz_of(path: &Path, files: Files, solid: bool) {
        use sevenz_rust2::{ArchiveEntry, ArchiveWriter};
        let mut w = ArchiveWriter::create(path).unwrap();
        let (empty, full): (Vec<_>, Vec<_>) = files.iter().partition(|(_, d)| d.is_empty());
        let entry = |name: &str| ArchiveEntry::new_file(name);
        if solid {
            let data = full.iter().map(|(_, d)| io::Cursor::new(d.to_vec()).into()).collect();
            w.push_archive_entries(full.iter().map(|(n, _)| entry(n)).collect(), data).unwrap();
        } else {
            for (n, d) in full {
                w.push_archive_entry(entry(n), Some(d)).unwrap();
            }
        }
        for (n, _) in empty {
            w.push_archive_entry(ArchiveEntry::new_directory(n), None::<&[u8]>).unwrap();
        }
        w.finish().unwrap();
    }

    #[test]
    fn a_7z_archive_loses_files_from_solid_and_single_blocks() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.7z");
        let files: Files = &[("sup/a.stl", &[b'a'; 5000]), ("body.stl", &[b'b'; 9000]), ("arm.stl", b"arm"), ("sup", b""), ("other", b"")];
        for solid in [true, false] {
            sevenz_of(&p, files, solid);
            let mut left = remove(&p, &["sup/a.stl"]).unwrap();
            left.sort();
            assert_eq!(left, ["arm.stl", "body.stl", "other"], "solid: {solid}");
            holds(&p, &files[1..3]);
        }
    }

    /// Packed again by several threads, the files of a solid block keep their order.
    #[test]
    fn files_packed_at_once_keep_their_order() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.7z");
        let data: Vec<(String, Vec<u8>)> = (0..60u32).map(|k| (format!("{:02}.stl", (k * 37) % 60), (0..k * 900).flat_map(|n| (n * k).to_le_bytes()).collect())).collect();
        let files: Vec<(&str, &[u8])> = data.iter().filter(|(_, d)| !d.is_empty()).map(|(n, d)| (n.as_str(), d.as_slice())).collect();
        sevenz_of(&p, &files, true);
        let left = remove(&p, &[files[3].0, files[40].0]).unwrap();
        let kept: Vec<(&str, &[u8])> = files.iter().enumerate().filter(|(k, _)| ![3, 40].contains(k)).map(|(_, f)| *f).collect();
        assert_eq!(left, kept.iter().map(|(n, _)| *n).collect::<Vec<_>>());
        holds(&p, &kept);
    }

    #[test]
    fn what_cannot_be_done_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.zip");
        zip_of(&p, &[("d/", b""), ("d/a.stl", b"a"), ("b.stl", b"b")]);
        assert!(remove(&p, &["gone.stl"]).unwrap_err().contains("“gone.stl” is not in the archive"));
        assert!(remove(&p, &["d/a.stl", "b.stl"]).unwrap_err().contains("nothing would be left"));
        // A stop.
        let ctl = Control::new();
        ctl.request_stop();
        let dest = dir.path().join("new");
        assert!(remove_members(&p, &["b.stl".into()], &dest, &ctl).unwrap_err().contains("stopped"));
        assert!(!dest.exists());
        // An entry whose data is cut short by a wrong size is not copied as if it were good.
        let mut bytes = std::fs::read(&p).unwrap();
        let at = bytes.windows(4).position(|w| w == b"PK\x03\x04").unwrap();
        bytes[at + 28] = 200;
        std::fs::write(&p, bytes).unwrap();
        assert!(remove(&p, &["b.stl"]).is_err());
        assert!(list_members(&p).is_ok());
    }

    /// Archives written by WinRAR and 7-Zip, and checked by them afterwards. By hand:
    /// `STL_RAR=…/Rar.exe STL_UNRAR=…/UnRAR.exe STL_7Z=…/7z.exe cargo test -p stl-core real_programs -- --ignored`
    #[test]
    #[ignore = "needs WinRAR and 7-Zip"]
    fn archives_of_the_real_programs() {
        let program = |var: &str| std::env::var(var).unwrap_or_else(|_| panic!("set {var}"));
        let run = |program: &str, dir: &Path, args: &[&str]| {
            let out = std::process::Command::new(program).current_dir(dir).args(args).output().unwrap();
            assert!(out.status.success(), "{program} {args:?}: {}", String::from_utf8_lossy(&out.stdout));
        };
        let (rar, unrar, sevenz) = (program("STL_RAR"), program("STL_UNRAR"), program("STL_7Z"));
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        std::fs::create_dir_all(src.join("sup")).unwrap();
        let text = |seed: u32| (0..200_000u32).flat_map(|k| (k.wrapping_mul(seed) % 977).to_le_bytes()).collect::<Vec<u8>>();
        let (body, arm, sup) = (text(7), text(11), text(13));
        for (name, data) in [("body.stl", &body), ("été.stl", &arm), ("sup/x_supported.stl", &sup), ("sup/y.stl", &sup)] {
            std::fs::write(src.join(name), data).unwrap();
        }
        for (file, program, make) in [
            ("plain.rar", &rar, &["a", "-r", "-idq"][..]),
            ("recovery.rar", &rar, &["a", "-r", "-idq", "-rr10", "-qo+", "-ts+"]),
            ("stored.rar", &rar, &["a", "-r", "-idq", "-m0"]),
            ("solid.7z", &sevenz, &["a", "-r", "-ms=on"]),
            ("single.7z", &sevenz, &["a", "-r", "-ms=off"]),
            ("a.zip", &sevenz, &["a", "-r"]),
        ] {
            let p = dir.path().join(file);
            let args: Vec<&str> = make.iter().copied().chain([p.to_str().unwrap(), "*"]).collect();
            run(program, &src, &args);
            let left = remove(&p, &["sup/x_supported.stl", "body.stl"]).unwrap_or_else(|e| panic!("{file}: {e}"));
            assert!(!left.iter().any(|n| n.contains("supported") || n.contains("body")), "{file}: {left:?}");
            holds(&p, &[("été.stl", &arm), ("sup/y.stl", &sup)]);
            let tester = if file.ends_with(".rar") { &unrar } else { &sevenz };
            run(tester, dir.path(), &["t", file]);
        }
        run(&rar, &src, &["a", "-r", "-idq", "-s", "../solid.rar", "*"]);
        assert!(remove(&dir.path().join("solid.rar"), &["body.stl"]).unwrap_err().contains("solid"));
        run(&rar, &src, &["a", "-r", "-idq", "-k", "../locked.rar", "*"]);
        assert!(remove(&dir.path().join("locked.rar"), &["body.stl"]).unwrap_err().contains("locked"));
    }
}
