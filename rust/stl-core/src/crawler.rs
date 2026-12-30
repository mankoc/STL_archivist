//! The crawl pipeline.
//!
//! The workers read the archives ([`Scout`]): the fingerprint (a stored one is reused when
//! size and mtime match), and for an archive that looks new or changed its thumbnails,
//! metadata and rules. This thread takes what they found in batches of 50, in order, while they
//! are some batches ahead ([`crate::ahead`]): diff with early moves, upsert. Then
//! sidecars, move reconciliation, missing records, the crawled-folder record and lookup
//! pruning. The database phases are `storage::crawl`.
//!
//! What needs the server's optional libraries (PDF previews, CLIP vectors) goes
//! to the [`Host`]; without them the crawl continues without that piece.

use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::ControlFlow;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::ahead::{self, Pending, Queue};
use crate::archive;
use crate::metadata::{self, Metadata};
use crate::path_pattern;
use crate::rules::{self, Checks, Marks, MemberPath, PresupportPatterns};
use crate::storage::{self, crawl as db, writes, sidecar};
use crate::thumbstore::ThumbStore;
use crate::winpath::WinPath;

/// Archives recorded in one transaction.
const BATCH_SIZE: usize = 50;
/// Batches the workers go ahead of the one being recorded: enough that they always have work,
/// and no more thumbnails held in memory than that takes.
const BATCHES_AHEAD: usize = 2;
const MAX_CONSECUTIVE_FAILURES: usize = 50;
/// The largest image (or PDF) a crawl reads, and the server serves at full size.
pub const SIZE_LIMIT_IMAGE: u64 = 50 * 1024 * 1024;
const SIZE_LIMIT_META: u64 = metadata::MAX_URL_FILE;

/// The crawl settings (`CrawlerConfig` plus the source folder and pattern).
#[derive(Debug, Clone, Default)]
pub struct CrawlConfig {
    pub source_dir: String,
    /// The pattern given for this crawl of a part of a library folder, to keep
    /// for `source_dir` (`""`: forget the one kept).
    pub keep_pattern: Option<String>,
    /// Crawl `source_dir` as a part of the library folder at this root: its
    /// records stay that folder's (pattern and metadata read from its root),
    /// and `source_dir` is not made a library folder.
    pub library_root: Option<String>,
    pub pattern: String,
    pub recurse: bool,
    /// The trash folder (`""`: none): not entered when it is inside `source_dir`.
    pub trash: String,
    pub force_rescan: bool,
    /// An archive of the stored size is unchanged whatever its modification time.
    pub size_only: bool,
    pub max_thumbnails: usize,
    pub max_thumb_size: u32,
    /// Make no thumbnails of PDFs: they are not read, and take no thumbnail's place.
    pub skip_pdfs: bool,
    /// An archive without images gets the picture of its first 3MF or sliced file (`previews`).
    pub slicer_previews: bool,
    /// An archive still without images gets a picture of its largest model file, drawn on the
    /// CPU (`render`).
    pub render_previews: bool,
    pub max_workers: usize,
    /// The UnRAR executable, resolved (`""`: none).
    pub unrar: String,
    pub sidecars: bool,
    pub sidecar_thumbnails: bool,
    pub warn: Checks,
    pub presupport_patterns: Vec<String>,
    pub embed: bool,
    pub defer_missing_deletion: bool,
    pub upsert: db::UpsertConfig,
}

impl CrawlConfig {
    /// The library folder's root: paths are read relative to it.
    fn root(&self) -> &str {
        self.library_root.as_deref().unwrap_or(&self.source_dir)
    }
}

/// What a worker read from one archive: its catalog, and the members a crawl uses (pictures,
/// texts).
#[derive(Debug, Default)]
pub struct Extracted {
    pub contents: Vec<(String, Vec<u8>)>,
    pub names: Vec<String>,
    pub stl_info: Vec<(String, Option<i64>)>,
    pub uncompressed: Option<i64>,
    /// Why `contents` is empty though the catalog was read (no UnRAR, an
    /// encrypted member, a compression method the readers lack).
    pub unread: Option<String>,
}

/// What the crawl reports, in order.
#[derive(Debug, Clone)]
pub enum Event {
    Log(String),
    Phase(String),
    Warning(String),
    Progress(usize, usize),
    /// Archive path, `"new"` or `"updated"`.
    Result(String, String),
    Deleted(String),
}

/// What a crawl needs from the program that runs it.
pub trait Host: Sync {
    /// A thumbnail of a PDF's first page; `None` without a PDF library.
    fn pdf_thumbnail(&self, pdf: &[u8]) -> Option<Vec<u8>>;
    /// CLIP vectors (float32 blobs) of JPEGs; `None` when none can be computed.
    fn embed(&self, jpegs: &[Vec<u8>]) -> Option<Vec<Option<Vec<u8>>>>;
    fn emit(&self, event: Event);
    fn should_stop(&self) -> bool;
}

/// Why a crawl ended early.
#[derive(Debug)]
pub enum CrawlError {
    Db(rusqlite::Error),
    Io(std::io::Error),
}

impl std::fmt::Display for CrawlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CrawlError::Db(e) => write!(f, "database: {e}"),
            CrawlError::Io(e) => write!(f, "{e}"),
        }
    }
}

impl From<rusqlite::Error> for CrawlError {
    fn from(e: rusqlite::Error) -> Self {
        CrawlError::Db(e)
    }
}

impl From<std::io::Error> for CrawlError {
    fn from(e: std::io::Error) -> Self {
        CrawlError::Io(e)
    }
}

/// Run statistics.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Summary {
    pub total: usize,
    pub new: usize,
    pub updated: usize,
    pub unchanged: usize,
    /// Records matched to an archive that moved.
    pub moved: usize,
    /// Records deleted, and records flagged missing (kept).
    pub deleted: usize,
    pub marked: usize,
    pub new_paths: Vec<String>,
    /// The folder listing cannot be trusted (a folder could not be read, or a
    /// library with records came back empty): what it lacks is not gone.
    pub listing_incomplete: bool,
}

// ── listing ──────────────────────────────────────────────────────────────────

fn suffix_lower(name: &str) -> String {
    WinPath::new(name).suffix().to_lowercase()
}

fn is_archive_suffix(name: &str) -> bool {
    rules::ARCHIVE_SUFFIXES.contains(&suffix_lower(name).as_str())
}

/// Windows `sorted(paths)`: by the lowercased path components.
fn sort_key(p: &str) -> Vec<String> {
    p.to_lowercase().split(['\\', '/']).map(str::to_string).collect()
}

fn sort_paths(v: &mut [String]) {
    v.sort_by_cached_key(|p| sort_key(p));
}

/// `iter_archives` (`rglob("*")`, no symlinked folders followed) or the
/// folder's own archive files, sorted, without `METADATA.7z`. Only files count:
/// a folder named like an archive (`Dragon.7z/`) is entered, not listed.
/// Folders in `skip` (the roots of libraries inside this one) are not entered.
pub fn list_archives(root: &str, recurse: bool, skip: &[String]) -> Vec<String> {
    list_archives_stat(root, recurse, skip).files.into_iter().map(|(p, _)| p).collect()
}

/// What [`list_archives_stat`] found.
#[derive(Debug, Default)]
pub struct Listing {
    /// Each archive with its `(size, mtime_ns)`.
    pub files: Vec<(String, Option<(i64, i64)>)>,
    /// Folders that could not be read (in full): whether their archives
    /// still exist is unknown, so no record below them may be judged gone.
    pub unreadable: Vec<String>,
    /// New archives of removals of files that were cut short ([`crate::archive::edit::UNFINISHED`]).
    pub unfinished: Vec<String>,
}

/// The trash folder `trash` when it is inside `folder`: a crawl does not enter it, or the
/// archives deleted would come back as new models. Records in it are not judged gone.
pub(crate) fn trash_inside(folder: &str, trash: &str) -> Option<String> {
    let rel = crate::relpath::RelPath::from_abs(folder, trash)?;
    (!rel.as_str().is_empty()).then(|| rel.resolve(folder))
}

/// [`list_archives`] with each archive's `(size, mtime_ns)` as the directory
/// listing gives it (on Windows it comes with the listing, without opening or
/// asking about each file; `None` when it could not be had).
pub fn list_archives_stat(root: &str, recurse: bool, skip: &[String]) -> Listing {
    let skip: Vec<String> = skip.iter().map(|s| crate::relpath::path_key(s)).collect();
    let mut out = Vec::new();
    let mut unreadable = Vec::new();
    let mut unfinished = Vec::new();
    let join = crate::winpath::join;
    let mut stack = vec![root.to_string()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            unreadable.push(dir);
            continue;
        };
        let mut complete = true;
        for e in rd {
            let Ok(e) = e else {
                complete = false;
                continue;
            };
            let name = e.file_name().to_string_lossy().into_owned();
            let path = join(&dir, &name);
            let ft = e.file_type().ok();
            let is_dir = ft.is_some_and(|t| t.is_dir());
            if name.ends_with(crate::archive::edit::UNFINISHED) {
                unfinished.push(path.clone());
            }
            let archive_name = is_archive_suffix(&name) && name != sidecar::METADATA_FILENAME;
            if recurse {
                // A link to a file counts (its target's size and time).
                let md = match ft {
                    Some(t) if t.is_file() && archive_name => e.metadata().ok(),
                    Some(t) if t.is_symlink() && archive_name => std::fs::metadata(&path).ok().filter(|m| m.is_file()),
                    _ => None,
                };
                if let Some(md) = md {
                    out.push((path.clone(), db::stat_of(&md)));
                }
                if is_dir && !skip.contains(&crate::relpath::path_key(&path)) {
                    stack.push(path);
                }
            } else if ft.is_some_and(|t| t.is_file()) && archive_name {
                let stat = e.metadata().ok().and_then(|md| db::stat_of(&md));
                out.push((path, stat));
            }
        }
        if !complete {
            unreadable.push(dir);
        }
        if !recurse {
            break;
        }
    }
    out.sort_by_cached_key(|(p, _)| sort_key(p));
    Listing { files: out, unreadable, unfinished }
}

// ── phase 1 ──────────────────────────────────────────────────────────────────

/// What stands for the content hash of an archive that cannot be read: its size and time.
pub(crate) fn fallback_fingerprint(path: &str) -> String {
    match db::stat(path) {
        Some((size, mtime)) => format!("fallback:{size}:{mtime}"),
        None => "fallback:0:0".into(),
    }
}

/// The fingerprint, and the catalog it came from when the native readers
/// read it (stored as the record's file list).
fn hash_one(path: &str) -> (String, Option<Vec<archive::ArchiveMember>>) {
    match archive::list_members(Path::new(path)) {
        Ok(members) => (archive::fingerprint_of(&members), Some(members)),
        Err(_) => (fallback_fingerprint(path), None),
    }
}

/// An archive's file list, as `store_files` takes it.
type FileList = (String, Vec<archive::ArchiveMember>);

// ── phase 3 ──────────────────────────────────────────────────────────────────

/// A member a crawl reads: images, PDFs (with `pdfs`), `.url` links and `info.json`.
fn is_wanted(name: &str, pdfs: bool) -> bool {
    let p = MemberPath::new(name);
    let suffix = p.suffix().to_lowercase();
    rules::IMAGE_SUFFIXES.contains(&suffix.as_str())
        || (pdfs && suffix == ".pdf")
        || suffix == ".url"
        || (p.name.is_ascii() && p.name.eq_ignore_ascii_case("info.json"))
}

fn is_image_or_pdf(name: &str) -> bool {
    let suffix = MemberPath::new(name).suffix().to_lowercase();
    rules::IMAGE_SUFFIXES.contains(&suffix.as_str()) || suffix == ".pdf"
}

/// A member that may become a thumbnail: an image, or a PDF with `pdfs`.
fn is_thumbnail_source(name: &str, pdfs: bool) -> bool {
    let suffix = MemberPath::new(name).suffix().to_lowercase();
    rules::IMAGE_SUFFIXES.contains(&suffix.as_str()) || (pdfs && suffix == ".pdf")
}

fn size_limit(name: &str) -> u64 {
    if is_image_or_pdf(name) { SIZE_LIMIT_IMAGE } else { SIZE_LIMIT_META }
}

/// The archive's catalog and its `.url` and `info.json` members, with its first
/// `max_images` images and PDFs (PDFs only with `pdfs`; `None`: every one; in a solid
/// archive, reading stops after the last member wanted). `None` where the catalog cannot be read.
fn extract_native(path: &str, unrar: &str, max_images: Option<usize>, pdfs: bool) -> Option<Extracted> {
    let members = archive::list_members(Path::new(path)).ok()?;
    Some(extract_listed(path, &members, unrar, max_images, pdfs))
}

/// [`extract_native`] of an archive whose catalog is at hand.
pub(crate) fn extract_listed(path: &str, members: &[archive::ArchiveMember], unrar: &str, max_images: Option<usize>, pdfs: bool) -> Extracted {
    let p = Path::new(path);
    let names: Vec<String> = members.iter().map(|m| m.name.clone()).collect();
    let uncompressed = Some(members.iter().filter_map(|m| m.size).sum::<u64>() as i64);
    let stl_info = stl_list(members);
    let size_by_name: HashMap<&str, Option<u64>> = members.iter().map(|m| (m.name.as_str(), m.size)).collect();
    let mut images = 0;
    let to_read: Vec<String> = names
        .iter()
        .filter(|n| is_wanted(n, pdfs))
        .filter(|n| size_by_name.get(n.as_str()).copied().flatten().is_none_or(|s| s <= size_limit(n)))
        .filter(|n| {
            images += usize::from(is_thumbnail_source(n, pdfs));
            !is_thumbnail_source(n, pdfs) || max_images.is_none_or(|max| images <= max)
        })
        .cloned()
        .collect();
    // Members that cannot be read cost the thumbnails, not the catalog read above.
    let (read, unread) = if to_read.is_empty() {
        (Vec::new(), None)
    } else {
        match archive::read_members_with(p, &to_read, unrar) {
            Ok(read) => (read, None),
            Err(e) => (Vec::new(), Some(e.to_string())),
        }
    };
    // A dict built from the pairs: first position, last value.
    let mut order: Vec<String> = Vec::new();
    let mut data: HashMap<String, Vec<u8>> = HashMap::new();
    for (name, bytes) in read {
        if !data.contains_key(&name) {
            order.push(name.clone());
        }
        data.insert(name, bytes);
    }
    let contents = order
        .into_iter()
        .filter_map(|n| {
            let b = data.remove(&n)?;
            (b.len() as u64 <= size_limit(&n)).then_some((n, b))
        })
        .collect();
    Extracted { contents, names, stl_info, uncompressed, unread }
}

/// An archive's `.url` and `info.json` members (name, bytes; each at most 1 MB),
/// or `None` when it cannot be read.
pub fn link_files(path: &str, unrar: &str) -> Option<Vec<(String, Vec<u8>)>> {
    let p = Path::new(path);
    let wanted: Vec<String> = archive::list_members(p)
        .ok()?
        .into_iter()
        .filter(|m| (metadata::is_url_file(&m.name) || metadata::is_info_json(&m.name)) && m.size.is_none_or(|s| s <= SIZE_LIMIT_META))
        .map(|m| m.name)
        .collect();
    if wanted.is_empty() {
        return Some(Vec::new());
    }
    let read = archive::read_members_with(p, &wanted, unrar).ok()?;
    Some(read.into_iter().filter(|(_, b)| b.len() as u64 <= SIZE_LIMIT_META).collect())
}

/// The STL file list (printable files: name, size) of an archive's catalog.
pub fn stl_list(members: &[archive::ArchiveMember]) -> Vec<(String, Option<i64>)> {
    stl_dict(members.iter().map(|m| (m.name.clone(), m.size.map(|s| s as i64))))
}

/// The STL lists of the records that have none but whose catalog this batch read
/// anyway (no archive is opened for them): `(path, hash, list)`.
fn backfill_lists(paths: &[String], pairs: &[(String, String)], members_of: &HashMap<&str, &Vec<archive::ArchiveMember>>) -> Vec<db::StlList> {
    let hash_of: HashMap<&str, &str> = pairs.iter().map(|(p, h)| (p.as_str(), h.as_str())).collect();
    paths
        .iter()
        .filter_map(|p| {
            let m = members_of.get(p.as_str())?;
            Some((p.clone(), hash_of.get(p.as_str()).copied().unwrap_or_default().to_string(), stl_list(m)))
        })
        .collect()
}

/// `{name: size}` for the printable members: a repeated name keeps its first
/// position and its last size.
fn stl_dict(members: impl Iterator<Item = (String, Option<i64>)>) -> Vec<(String, Option<i64>)> {
    let mut out: Vec<(String, Option<i64>)> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for (name, size) in members {
        if !rules::is_printable(&name) {
            continue;
        }
        match index.get(&name) {
            Some(&k) => out[k].1 = size,
            None => {
                index.insert(name.clone(), out.len());
                out.push((name, size));
            }
        }
    }
    out
}

fn dhash_text(jpeg: &[u8]) -> Option<String> {
    crate::dhash::dhash(jpeg).ok().map(|h| format!("2:{h:032x}"))
}

/// A thumbnail of an image, or through the host of a PDF.
fn thumbnail(raw: &[u8], size: u32, pdf: bool, host: &dyn Host) -> Option<Vec<u8>> {
    if pdf { host.pdf_thumbnail(raw) } else { crate::thumbnail::make_thumbnail(raw, size, true).ok() }
}

/// What a new or changed archive gives its record.
struct Prepared {
    /// Without the images beside the archive and the vectors of its thumbnails.
    changed: db::Changed,
    /// Why its images could not be read.
    unread: Option<String>,
}

/// Read an archive for its record: thumbnails, metadata, and what the rules find in its names
/// (`marks`: what its record knows of their supports).
fn prepare(path: &str, members: Option<&Vec<archive::ArchiveMember>>, marks: &Marks, scout: &Scout) -> Prepared {
    let (cfg, host) = (scout.cfg, scout.host);
    let max = Some(cfg.max_thumbnails);
    let x = scout.times.reading(|| match members {
        Some(members) => extract_listed(path, members, &cfg.unrar, max, !cfg.skip_pdfs),
        None => extract_native(path, &cfg.unrar, max, !cfg.skip_pdfs).unwrap_or_default(),
    });
    let mut thumbs: Vec<db::Thumb> = scout.times.pictures(|| {
        x.contents
            .iter()
            .filter(|(name, _)| is_thumbnail_source(name, !cfg.skip_pdfs))
            .take(cfg.max_thumbnails)
            .map(|(name, raw)| {
                let pdf = MemberPath::new(name).suffix().to_lowercase() == ".pdf";
                thumb(name.clone(), if raw.is_empty() { None } else { thumbnail(raw, cfg.max_thumb_size, pdf, host) })
            })
            .collect()
    });
    // No picture of its own: the one a slicer file carries, and failing that one drawn of its
    // largest model file.
    let sources: [(bool, PictureOf); 2] = [(cfg.slicer_previews, slicer_preview), (cfg.render_previews, rendered_preview)];
    for (wanted, picture_of) in sources {
        if wanted
            && cfg.max_thumbnails > 0
            && thumbs.iter().all(|t| t.jpeg.is_none())
            && let Some((name, jpeg)) = scout.times.pictures(|| picture_of(path, members, cfg))
        {
            thumbs.push(thumb(name, Some(jpeg)));
        }
    }
    let meta = metadata_for(path, &x.contents, cfg);
    let current = members.map(|m| marks.current(m));
    let (presupports, warnings, scales) = rules_for(&scout.patterns, scout.checks, WinPath::new(path).name(), &x.names, current.as_ref().unwrap_or(marks));
    let (release_year, release_month) = path_pattern::parse_release_date(meta.release_date.as_deref().unwrap_or(""));
    let changed = db::Changed {
        title: meta.title,
        creator: meta.creator,
        source: meta.distributor,
        release_year,
        release_month,
        description: meta.description,
        url: meta.url,
        release: meta.release,
        tags: meta.tags,
        presupports,
        warnings,
        scales,
        uncompressed_size: x.uncompressed,
        thumbs,
        folder_images: Vec::new(),
        stl_info: x.stl_info,
    };
    Prepared { changed, unread: x.unread }
}

/// A way to a picture of an archive that holds none: `(name, jpeg)`.
type PictureOf = fn(&str, Option<&Vec<archive::ArchiveMember>>, &CrawlConfig) -> Option<(String, Vec<u8>)>;

/// A thumbnail with its hash.
fn thumb(name: String, jpeg: Option<Vec<u8>>) -> db::Thumb {
    let dhash = jpeg.as_deref().and_then(dhash_text);
    db::Thumb { name, jpeg, dhash, vector: None }
}

/// The thumbnail of the picture in the archive's first 3MF or sliced file: `(member, jpeg)`.
fn slicer_preview(path: &str, members: Option<&Vec<archive::ArchiveMember>>, cfg: &CrawlConfig) -> Option<(String, Vec<u8>)> {
    let listed;
    let members = match members {
        Some(m) => m,
        None => {
            listed = archive::list_members(Path::new(path)).ok()?;
            &listed
        }
    };
    if !members.iter().any(|m| crate::previews::is_source(&m.name)) {
        return None;
    }
    let (name, picture) = crate::previews::from_archive(Path::new(path), members, &cfg.unrar)?;
    crate::thumbnail::make_thumbnail(&picture, cfg.max_thumb_size, false).ok().map(|jpeg| (name, jpeg))
}

/// A thumbnail of the archive's largest model file, drawn (`render`): `(image name, jpeg)`.
fn rendered_preview(path: &str, members: Option<&Vec<archive::ArchiveMember>>, cfg: &CrawlConfig) -> Option<(String, Vec<u8>)> {
    let listed;
    let members = match members {
        Some(m) => m,
        None => {
            listed = archive::list_members(Path::new(path)).ok()?;
            &listed
        }
    };
    crate::render::from_archive(Path::new(path), members, &cfg.unrar, cfg.max_thumb_size)
}

// ── phase 4 inputs ───────────────────────────────────────────────────────────

/// `"/" + str(path.relative_to(source)).replace("\\", "/")`, or the path itself.
fn rel_path(path: &str, source: &str) -> String {
    match metadata::win_relative_parts(path, source) {
        Some(parts) => format!("/{}", parts.join("/")),
        None => path.to_string(),
    }
}

/// An archive's path inside the crawled folder (`Studio/2020/Dragon.zip`), for the log.
fn rel_name(path: &str, source: &str) -> String {
    match metadata::win_relative_parts(path, source) {
        Some(parts) if !parts.is_empty() => parts.join("/"),
        _ => WinPath::new(path).name().to_string(),
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// One log line per catalogued archive: position, what happened, which archive,
/// and what was stored.
fn result_line(idx: usize, total: usize, status: &str, name: &str, thumbnails: usize, folder_images: usize) -> String {
    let mut stored = plural(thumbnails, "thumbnail", "thumbnails");
    if folder_images > 0 {
        stored.push_str(&format!(", {}", plural(folder_images, "folder image", "folder images")));
    }
    format!("[{idx}/{total}] {status}: {name} ({stored})")
}

/// What `pattern` reads from the archive's path below `root`.
pub fn match_pattern(pattern: &str, path: &str, root: &str) -> Option<db::Extracted> {
    if pattern.is_empty() {
        return None;
    }
    let fields = path_pattern::parse_path(pattern, &rel_path(path, root));
    if fields.is_empty() {
        return None;
    }
    let get = |k: &str| fields.iter().find(|(f, _)| f == k).map(|(_, v)| v.clone());
    let sequence = get("sequence").filter(|v| !v.is_empty()).and_then(|v| crate::pyunicode::py_int(writes::py_strip(&v)));
    let release_date = get("release_date").filter(|v| !v.is_empty()).map(|v| path_pattern::parse_release_date(&v));
    Some(db::Extracted { fields, release_date, sequence })
}

/// An archive (its path below the library's root), and the fields and values read from it.
pub type PatternSample = (String, Vec<(String, String)>);

/// What `pattern` reads from `limit` recorded archives directly in `folder` (not in its
/// sub-folders, whose patterns are their own), picked at random, as a crawl would.
pub fn pattern_samples(conn: &rusqlite::Connection, folder: &str, pattern: &str, limit: i64) -> rusqlite::Result<Vec<PatternSample>> {
    let roots = storage::libraries::Roots::load(conn)?;
    let Some((library, rel)) = roots.locate_folder(folder) else { return Ok(Vec::new()) };
    let Some(root) = roots.root(library) else { return Ok(Vec::new()) };
    let mut st = conn.prepare(
        "SELECT rel_path FROM models WHERE library_id = ?1 AND rel_folder = ?2 ORDER BY random() LIMIT ?3",
    )?;
    let paths = st.query_map(rusqlite::params![library, rel, limit], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(paths
        .into_iter()
        .map(|p| {
            let fields = match_pattern(pattern, &crate::relpath::join(root, &p), root).map(|x| x.fields).unwrap_or_default();
            (p, fields)
        })
        .collect())
}

/// Presupports, warnings and scales from an archive's member names.
fn rules_for(patterns: &PresupportPatterns, checks: Checks, archive_name: &str, names: &[String], marks: &Marks) -> (String, Option<String>, Vec<String>) {
    let warnings = rules::detect_warnings(names, checks, patterns, marks);
    let mut all = vec![archive_name.to_string()];
    all.extend(names.iter().cloned());
    (rules::detect_presupport(names, marks).to_string(), Some(warnings).filter(|w| !w.is_empty()), rules::detect_scale(&all))
}

/// An image beside an archive: its path, thumbnail and dHash.
type FolderImage = (String, Option<Vec<u8>>, Option<String>);

/// The image files directly in folder `dir`, in order.
fn image_files(dir: &str) -> Vec<String> {
    let mut files: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                // As for members: a folder of huge renders would fill memory, read in parallel.
                .filter(|e| e.metadata().is_ok_and(|m| m.len() <= SIZE_LIMIT_IMAGE))
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| rules::IMAGE_SUFFIXES.contains(&suffix_lower(n).as_str()))
                .map(|n| crate::winpath::join(dir, &n))
                .collect()
        })
        .unwrap_or_default();
    sort_paths(&mut files);
    files
}

/// The folder of the archive at `path` and those above it, up to the library's `root`.
fn folders_up(path: &str, root: &str) -> Vec<String> {
    let mut folders = Vec::new();
    let top = WinPath::new(root).as_posix().to_lowercase();
    let mut folder = WinPath::new(path).parent();
    loop {
        let posix = folder.as_posix();
        if metadata::win_relative_parts(&posix, root).is_none() {
            break;
        }
        folders.push(crate::winpath::native(&posix));
        let parent = folder.parent();
        if posix.to_lowercase() == top || parent == folder {
            break;
        }
        folder = parent;
    }
    folders
}

/// The CLIP vectors of a batch's new thumbnails, asked of the host in one call: per
/// archive (3 to 5 images), each call to a compute worker was a round trip, and a GPU
/// ran a fraction of its batch.
fn embed_batch(host: &dyn Host, inputs: &mut [db::UpsertInput]) {
    let mut slots: Vec<(usize, usize)> = Vec::new();
    let mut jpegs: Vec<Vec<u8>> = Vec::new();
    for (i, input) in inputs.iter().enumerate() {
        for (t, thumb) in input.changed.iter().flat_map(|c| c.thumbs.iter().enumerate()) {
            if let Some(j) = &thumb.jpeg {
                slots.push((i, t));
                jpegs.push(j.clone());
            }
        }
    }
    if jpegs.is_empty() {
        return;
    }
    let Some(vectors) = host.embed(&jpegs) else { return };
    for ((i, t), v) in slots.into_iter().zip(vectors) {
        if let Some(c) = inputs[i].changed.as_mut() {
            c.thumbs[t].vector = v;
        }
    }
}

/// The `.url` and `info.json` members of an archive's read contents (what metadata reads).
pub(crate) fn link_contents(contents: &[(String, Vec<u8>)]) -> Vec<(String, Vec<u8>)> {
    contents
        .iter()
        .filter(|(n, _)| n.to_lowercase().ends_with(".url") || n.to_lowercase().ends_with("info.json"))
        .cloned()
        .collect()
}

fn metadata_for(path: &str, contents: &[(String, Vec<u8>)], cfg: &CrawlConfig) -> Metadata {
    metadata::extract(path, &link_contents(contents), Some(cfg.root()))
}

// ── ahead of the database ────────────────────────────────────────────────────

/// A record's `(archive_hash, archive_size, archive_mtime_ns)`.
type Stored = (String, Option<i64>, Option<i64>);

/// What is known of an archive when its batch is recorded.
struct Looked {
    hash: String,
    /// Its catalog, if this crawl read it (its stored hash was not reused).
    members: Option<Vec<archive::ArchiveMember>>,
    /// Taken as its sidecar describes it, without opening it.
    from_sidecar: bool,
    /// What it gives its record, when it looked new or changed. The database has the last word.
    prepared: Option<Prepared>,
}

/// What a batch asked about an archive.
enum Look {
    /// It need not be opened: it has this hash.
    Known { hash: String, from_sidecar: bool },
    /// A worker looks at it (`None`: the crawl was stopped first).
    Coming(Pending<Option<Looked>>),
}

impl Look {
    fn wait(self) -> Option<Looked> {
        match self {
            Look::Known { hash, from_sidecar } => Some(Looked { hash, members: None, from_sidecar, prepared: None }),
            Look::Coming(looked) => looked.wait(),
        }
    }
}

/// The images beside archives in one folder: its listing, then each image.
type Beside = Pending<Vec<Pending<Option<FolderImage>>>>;

/// What the workers need to read archives before the database's turn. They never touch the
/// database: where it could decide otherwise (a new archive that may be a record moved), the
/// archive waits for it.
struct Scout<'a> {
    cfg: &'a CrawlConfig,
    host: &'a dyn Host,
    patterns: Arc<PresupportPatterns>,
    checks: Checks,
    /// The archives (`relpath::path_key`s) whose records this crawl imported from sidecars.
    from_sidecar: HashSet<String>,
    /// The content hashes of missing records.
    missing: HashSet<String>,
    /// What is known of files' supports, by archive (`relpath::path_key`).
    marks: HashMap<String, Marks>,
    outside: Arc<db::Outside>,
    /// The images of the folders the workers reached, each asked for once: with the number of the
    /// archive that asked, and until the crawl takes them (`Run::folder_images`).
    beside: Mutex<HashMap<String, (usize, Option<Beside>)>>,
    times: WorkerTimes,
}

impl Scout<'_> {
    /// An archive that need not be opened, now that its file is of the size and time `now`.
    fn known(&self, path: &str, stored: Option<&Stored>, now: Option<(i64, i64)>) -> Option<Look> {
        let ((hash, size, mtime), now) = (stored?, now?);
        // An archive the readers failed on is read again: they may read it now.
        if self.cfg.force_rescan || hash.is_empty() || hash.starts_with("fallback:") {
            return None;
        }
        let as_stored = |from_sidecar| Some(Look::Known { hash: hash.clone(), from_sidecar });
        if db::unchanged(*size, *mtime, now, self.cfg.size_only) {
            return as_stored(false);
        }
        // Just imported from a sidecar: taken as the sidecar describes it, unless the size it
        // recorded differs (the archive changed).
        if self.from_sidecar.contains(&crate::relpath::path_key(path)) && size.is_none_or(|s| s == now.0) {
            return as_stored(true);
        }
        None
    }

    /// Read archive number `at`, whose record has the hash `stored`: its fingerprint, and what its
    /// record needs when it looks new or changed (as `db::diff` will decide).
    fn look<'env>(&'env self, path: &str, at: usize, stored: Option<String>, queue: &Queue<'env>) -> Option<Looked> {
        if self.host.should_stop() {
            return None;
        }
        let (hash, members) = self.times.reading(|| hash_one(path));
        let differs = stored.as_deref() != Some(hash.as_str());
        let wanted = match &stored {
            Some(old) => self.cfg.force_rescan || (differs && !old.is_empty()),
            None => !self.missing.contains(&hash) && !self.outside.any_gone(&hash),
        };
        let prepared = wanted.then(|| {
            if differs {
                for dir in folders_up(path, self.cfg.root()) {
                    let mut beside = self.beside();
                    beside.entry(dir.clone()).or_insert_with(|| (at, Some(self.images_beside(dir, queue))));
                }
            }
            let none = Marks::default();
            prepare(path, members.as_ref(), self.marks.get(&crate::relpath::path_key(path)).unwrap_or(&none), self)
        });
        Some(Looked { hash, members, from_sidecar: false, prepared })
    }

    fn beside(&self) -> std::sync::MutexGuard<'_, HashMap<String, (usize, Option<Beside>)>> {
        self.beside.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Have the images directly in `dir` read, each by a worker of its own.
    fn images_beside<'env>(&'env self, dir: String, queue: &Queue<'env>) -> Beside {
        queue.first(move |queue| {
            // Not left out when the crawl is stopped: the archive that waits for them is recorded.
            // Each goes first: the last one asked for is read first.
            let mut images: Vec<_> = image_files(&dir).into_iter().rev().map(|file| queue.first(move |_| self.image_beside(file))).collect();
            images.reverse();
            images
        })
    }

    fn image_beside(&self, file: String) -> Option<FolderImage> {
        let raw = self.times.reading(|| std::fs::read(&file)).ok()?;
        self.times.pictures(|| {
            let jpeg = thumbnail(&raw, self.cfg.max_thumb_size, false, self.host);
            let dhash = jpeg.as_deref().and_then(dhash_text);
            Some((file, jpeg, dhash))
        })
    }

    /// The images directly in `dir`, for archive number `at`, read now unless they were.
    fn take_beside<'env>(&'env self, dir: &str, at: usize, queue: &Queue<'env>) -> Vec<FolderImage> {
        let asked = self.beside().entry(dir.to_string()).or_insert((at, None)).1.take();
        let images = asked.unwrap_or_else(|| self.images_beside(dir.to_string(), queue)).wait();
        images.into_iter().filter_map(Pending::wait).collect()
    }

    /// The crawl is at archive number `at`, below `folders`. Archives come in path order: a folder
    /// asked for by an earlier one that is not among these is done with.
    fn leave_folders(&self, at: usize, folders: &[String]) {
        self.beside().retain(|dir, (asked, _)| *asked >= at || folders.contains(dir));
    }
}

/// What the workers spent their time on, in nanoseconds of all of them together.
#[derive(Default)]
struct WorkerTimes {
    reading: AtomicU64,
    pictures: AtomicU64,
}

impl WorkerTimes {
    /// `f`, counted as reading archives and image files, unpacking included.
    fn reading<T>(&self, f: impl FnOnce() -> T) -> T {
        timed(&self.reading, f)
    }

    /// `f`, counted as making thumbnails.
    fn pictures<T>(&self, f: impl FnOnce() -> T) -> T {
        timed(&self.pictures, f)
    }
}

fn timed<T>(spent: &AtomicU64, f: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let result = f();
    spent.fetch_add(start.elapsed().as_nanos() as u64, Ordering::Relaxed);
    result
}

/// Where a crawl's time went, for its log.
#[derive(Debug, Default, Clone, PartialEq)]
struct Times {
    /// Listing the folder, and looking for the archives of its records.
    listing: Duration,
    /// Reading and recording the archives.
    archives: Duration,
    /// That part of `archives` in which the workers were waited for.
    waiting: Duration,
    /// Reading and writing `METADATA.7z` files.
    sidecars: Duration,
    workers: usize,
    /// All workers together, within `archives`.
    reading: Duration,
    pictures: Duration,
}

impl Times {
    /// The log's line, for a crawl that took `total`.
    fn line(&self, total: Duration) -> String {
        let mut line = format!("Took {}: {} listing, {} on the archives", duration(total), duration(self.listing), duration(self.archives));
        if self.sidecars >= Duration::from_millis(500) {
            line.push_str(&format!(", {} on METADATA.7z files", duration(self.sidecars)));
        }
        let share = |part: Duration, of: Duration| (100.0 * part.as_secs_f64() / of.as_secs_f64().max(1e-9)).round().min(100.0);
        // Archives that had to be opened: otherwise there is nothing to tell apart.
        if self.reading + self.pictures > Duration::ZERO && self.archives >= Duration::from_secs(1) {
            let work = self.archives * self.workers as u32;
            line.push_str(&format!(
                ". The {} spent {}% of that time reading and unpacking files and {}% making thumbnails; the database took {}% of it",
                plural(self.workers, "worker", "workers"),
                share(self.reading, work),
                share(self.pictures, work),
                share(self.archives.saturating_sub(self.waiting), self.archives),
            ));
        }
        line.push('.');
        line
    }
}

/// `0.4 s`, `12 s`, `3 min 5 s`, `2 h 10 min`.
fn duration(d: Duration) -> String {
    let s = d.as_secs_f64();
    let whole = s.round() as u64;
    match whole {
        _ if s < 9.95 => format!("{s:.1} s"),
        0..=59 => format!("{whole} s"),
        60..=3599 => format!("{} min {} s", whole / 60, whole % 60),
        _ => format!("{} h {} min", whole / 3600, whole % 3600 / 60),
    }
}

// ── the run ──────────────────────────────────────────────────────────────────

struct Run<'a> {
    conn: rusqlite::Connection,
    store: Option<&'a ThumbStore>,
    cfg: &'a CrawlConfig,
    host: &'a dyn Host,
    summary: Summary,
    times: Times,
    failures: usize,
    /// The presupport patterns, compiled once, and the checks they run under.
    patterns: Arc<PresupportPatterns>,
    checks: Checks,
    candidates: HashMap<String, i64>,
    /// Hashes shared by several missing records: which one moved is unknown.
    ambiguous: HashSet<String>,
    /// Records outside the crawled folder, and those of them found gone.
    outside: Arc<db::Outside>,
    gone_outside: Vec<db::Missing>,
    names: HashMap<i64, String>, // missing id -> file name
    early_moved: HashSet<i64>,
    moved_new_paths: HashSet<String>,
    existing_hashes: HashMap<String, String>,
    /// Roots of the libraries inside the crawled one (not entered).
    inner_roots: Vec<String>,
    /// `(size, mtime_ns)` of the archives, from the folder listing.
    listed: HashMap<String, (i64, i64)>,
    /// The archives (`relpath::path_key`s) whose records this crawl imported from sidecars.
    from_sidecar: HashSet<String>,
    /// Records of archives not found are flagged, whatever `defer_missing_deletion` says.
    keep_records: bool,
    /// The patterns of the library folder's sub-folders, ahead of `cfg.pattern`.
    folder_patterns: storage::libraries::FolderPatterns,
    /// The images of the current archive's folders: archives come in path order,
    /// so its neighbours share them, and each is decoded once.
    folder_cache: HashMap<String, Vec<FolderImage>>,
    /// The log said that there is something to read.
    reading: bool,
}

fn tx(conn: &mut rusqlite::Connection) -> rusqlite::Result<rusqlite::Transaction<'_>> {
    conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
}

impl Run<'_> {
    /// `moves.index_by_hash`: a missing record, as a candidate for what a new archive is.
    fn index_missing(&mut self, db::Missing { id, hash: h, name, .. }: &db::Missing) {
        self.names.insert(*id, name.clone());
        if h.is_empty() || h.starts_with("fallback:") {
            return;
        }
        if self.candidates.contains_key(h) || self.ambiguous.contains(h) {
            self.candidates.remove(h);
            self.ambiguous.insert(h.clone());
        } else {
            self.candidates.insert(h.clone(), *id);
        }
    }

    /// The pattern for the archive at `path`: its folder's own, else the library folder's,
    /// which a crawl of the whole library folder is given (and keeps once it is done).
    fn pattern_of(&self, path: &str) -> &str {
        let own = crate::relpath::RelPath::from_abs(self.cfg.root(), path).and_then(|r| self.folder_patterns.own(r.folder()));
        match own {
            Some(own) => own,
            None if self.cfg.library_root.is_some() => self.folder_patterns.library().unwrap_or(""),
            None => &self.cfg.pattern,
        }
    }

    fn log(&self, s: impl Into<String>) {
        self.host.emit(Event::Log(s.into()));
    }

    /// Look at a batch of archives, of which the first is number `start`: those whose record tells
    /// enough here, the others by the workers.
    fn feed<'env>(&mut self, start: usize, batch: &'env [String], scout: &'env Scout<'_>, queue: &Queue<'env>) -> Result<Vec<Look>, CrawlError> {
        let mut existing: HashMap<String, Stored> = db::existing(&self.conn, batch)?.into_iter().map(|(p, h, s, m)| (p, (h, s, m))).collect();
        let mut looks = Vec::with_capacity(batch.len());
        for (i, path) in batch.iter().enumerate() {
            let stored = existing.remove(path);
            let now = self.listed.get(path).copied().or_else(|| db::stat(path));
            let known = scout.known(path, stored.as_ref(), now);
            let hash = stored.map(|(hash, ..)| hash);
            if let Some(hash) = &hash {
                self.existing_hashes.insert(path.clone(), hash.clone());
            }
            looks.push(known.unwrap_or_else(|| Look::Coming(queue.last(move |queue| scout.look(path, start + i, hash, queue)))));
        }
        Ok(looks)
    }

    /// Store the file lists of the archives whose catalog this batch read. A
    /// crawl opens only new and changed archives: those without a list keep
    /// none until they are read (*Read missing file lists*, Rescan).
    fn store_files(&mut self, lists: Vec<FileList>) -> Result<(), CrawlError> {
        if lists.is_empty() {
            return Ok(());
        }
        let t = tx(&mut self.conn)?;
        db::store_files(&t, &lists)?;
        t.commit()?;
        Ok(())
    }

    /// Record one batch, once the workers looked at it: diff, upsert, report. Whether to stop
    /// here (asked to, or too many upserts failed in a row).
    fn batch<'env>(&mut self, fed: Fed<'env>, scout: &'env Scout<'_>, queue: &Queue<'env>, modified: &mut HashSet<String>) -> Result<bool, CrawlError> {
        let Fed { start, batch, looks } = fed;
        let Some(looked) = self.waiting(|| looks.into_iter().map(Look::wait).collect::<Option<Vec<Looked>>>()) else { return Ok(true) };
        let mut pairs: Vec<(String, String)> = Vec::with_capacity(batch.len());
        let mut lists: Vec<FileList> = Vec::new();
        let mut trusted: HashSet<String> = HashSet::new();
        let mut prepared: HashMap<&str, Prepared> = HashMap::new();
        for (path, looked) in batch.iter().zip(looked) {
            pairs.push((path.clone(), looked.hash));
            lists.extend(looked.members.map(|m| (path.clone(), m)));
            prepared.extend(looked.prepared.map(|p| (path.as_str(), p)));
            if looked.from_sidecar {
                trusted.insert(path.clone());
            }
        }
        let diff = self.diff(&pairs, &lists, &trusted)?;
        if !diff.to_extract.is_empty() && !std::mem::replace(&mut self.reading, true) {
            self.host.emit(Event::Phase("Reading new and changed archives…".into()));
        }
        let members_of: HashMap<&str, &Vec<archive::ArchiveMember>> = lists.iter().map(|(p, m)| (p.as_str(), m)).collect();
        self.prepare_rest(batch, &diff, &members_of, &mut prepared, scout, queue)?;
        let stl_lists = backfill_lists(&diff.stl_backfill, &pairs, &members_of);
        let inputs = self.upsert_inputs(start, &pairs, diff.existing, prepared, scout, queue);
        let results = self.upsert(&inputs, &stl_lists)?;
        if self.report(start, &inputs, results, modified) {
            return Ok(true);
        }
        self.store_files(lists)?;
        Ok(self.host.should_stop())
    }

    /// `f`, counted as waiting for the workers.
    fn waiting<T>(&mut self, f: impl FnOnce() -> T) -> T {
        let start = Instant::now();
        let result = f();
        self.times.waiting += start.elapsed();
        result
    }

    /// Phase 2: the batch against the database (new, changed, moved and unreadable
    /// archives), with the records gone from elsewhere that its hashes may be.
    fn diff(&mut self, pairs: &[(String, String)], lists: &[FileList], trusted: &HashSet<String>) -> Result<db::Diff, CrawlError> {
        for (p, h) in pairs {
            if self.existing_hashes.get(p) != Some(h) {
                for m in self.outside.gone_with_hash(h) {
                    self.index_missing(&m);
                    self.gone_outside.push(m);
                }
            }
        }
        let read: HashSet<String> = lists.iter().map(|(p, _)| p.clone()).collect();
        let t = tx(&mut self.conn)?;
        let diff = db::diff(&t, pairs, self.cfg.force_rescan, &read, trusted, &self.candidates)?;
        t.commit()?;
        for p in &diff.unreadable {
            self.host
                .emit(Event::Warning(format!("cannot read archive (damaged, or in a format this server does not read): {}", WinPath::new(p).name())));
        }
        for h in &diff.consumed {
            let Some(id) = self.candidates.remove(h) else { continue };
            if let Some((_, _, new_path)) = diff.moved.iter().find(|(mh, _, _)| mh == h) {
                self.early_moved.insert(id);
                self.moved_new_paths.insert(new_path.clone());
                let name = self.names.get(&id).cloned().unwrap_or_default();
                self.log(format!("Moved: {name} → {new_path}"));
            }
        }
        Ok(diff)
    }

    /// Have the archives to extract that the workers left for the database to decide read now
    /// (into `prepared`), and forget those it does not want.
    fn prepare_rest<'env>(
        &mut self,
        batch: &'env [String],
        diff: &db::Diff,
        members_of: &HashMap<&str, &Vec<archive::ArchiveMember>>,
        prepared: &mut HashMap<&'env str, Prepared>,
        scout: &'env Scout<'_>,
        queue: &Queue<'env>,
    ) -> Result<(), CrawlError> {
        let wanted: HashSet<&str> = diff.to_extract.iter().map(String::as_str).collect();
        prepared.retain(|path, _| wanted.contains(path));
        // Their records may have moved here just now: their marks are asked for by id.
        let ids: HashMap<&str, i64> = diff.existing.iter().map(|(p, id)| (p.as_str(), *id)).collect();
        let mut rest: Vec<(&'env str, Pending<Prepared>)> = Vec::new();
        for path in batch.iter().map(String::as_str).filter(|path| wanted.contains(path)) {
            if prepared.contains_key(path) {
                continue;
            }
            let members = members_of.get(path).map(|m| (*m).clone());
            let marks = ids.get(path).map(|&id| storage::supports::marks(&self.conn, id)).transpose()?.unwrap_or_default();
            rest.push((path, queue.first(move |_| prepare(path, members.as_ref(), &marks, scout))));
        }
        self.waiting(|| prepared.extend(rest.into_iter().map(|(path, coming)| (path, coming.wait()))));
        Ok(())
    }

    /// Phase 4's rows, one per archive of the batch (fewer when asked to stop), with
    /// the CLIP vectors of their new thumbnails when the crawl computes them.
    fn upsert_inputs<'env>(
        &mut self,
        start: usize,
        pairs: &[(String, String)],
        existing: Vec<(String, i64)>,
        mut prepared: HashMap<&str, Prepared>,
        scout: &'env Scout<'_>,
        queue: &Queue<'env>,
    ) -> Vec<db::UpsertInput> {
        let (cfg, host) = (self.cfg, self.host);
        let existing: HashMap<String, i64> = existing.into_iter().collect();
        let mut inputs = Vec::new();
        for (i, (p, h)) in pairs.iter().enumerate() {
            let existing_id = existing.get(p).copied();
            let changed = prepared.remove(p.as_str()).map(|Prepared { mut changed, unread }| {
                if let Some(why) = unread {
                    host.emit(Event::Warning(format!("{}: images not read ({why}); its file list is kept", WinPath::new(p).name())));
                }
                if existing_id.is_none() || self.existing_hashes.get(p) != Some(h) {
                    changed.folder_images = self.folder_images(p, start + i, scout, queue);
                }
                changed
            });
            inputs.push(db::UpsertInput {
                path: p.clone(),
                hash: h.clone(),
                existing: existing_id,
                extracted: match_pattern(self.pattern_of(p), p, cfg.root()),
                changed,
            });
            if host.should_stop() {
                break;
            }
        }
        if cfg.embed {
            embed_batch(host, &mut inputs);
        }
        inputs
    }

    /// Phase 4: the rows and the backfilled STL lists in one transaction, then the
    /// thumbnails nothing uses any more. Each row's outcome.
    fn upsert(&mut self, inputs: &[db::UpsertInput], stl_lists: &[db::StlList]) -> Result<Vec<Result<db::Upserted, String>>, CrawlError> {
        let t = tx(&mut self.conn)?;
        let (results, drops) = db::upsert_batch(&t, self.store, &self.cfg.upsert, inputs, self.failures, MAX_CONSECUTIVE_FAILURES)?;
        db::store_stl_lists(&t, stl_lists)?;
        t.commit()?;
        if let Some(s) = self.store
            && let Some(e) = db::drop_unused_thumbs(&self.conn, s, &drops)?
        {
            self.log(format!("Could not delete the thumbnails no image uses any more: {e}"));
        }
        Ok(results)
    }

    /// Log and count each row's outcome, noting the folders whose sidecars change.
    /// Whether the crawl aborts (too many failures in a row).
    fn report(&mut self, start: usize, inputs: &[db::UpsertInput], results: Vec<Result<db::Upserted, String>>, modified: &mut HashSet<String>) -> bool {
        let (cfg, total) = (self.cfg, self.summary.total);
        for (k, (input, result)) in inputs.iter().zip(results).enumerate() {
            let idx = start + k + 1;
            match result {
                Err(e) => {
                    self.log(format!("[{idx}/{total}] ERROR {}: {e}", rel_name(&input.path, &cfg.source_dir)));
                    self.failures += 1;
                    if self.failures >= MAX_CONSECUTIVE_FAILURES {
                        self.log(format!("Crawl aborted: {} consecutive upsert failures — last error: {e}", self.failures));
                        return true;
                    }
                }
                Ok(u) => {
                    self.failures = 0;
                    if input.changed.is_some() {
                        let status = if input.existing.is_none() {
                            self.summary.new += 1;
                            self.summary.new_paths.push(input.path.clone());
                            self.host.emit(Event::Result(input.path.clone(), "new".into()));
                            "new"
                        } else {
                            self.summary.updated += 1;
                            self.host.emit(Event::Result(input.path.clone(), "updated".into()));
                            "updated"
                        };
                        self.log(result_line(idx, total, status, &rel_name(&input.path, &cfg.source_dir), u.thumbnails, u.folder_images));
                        modified.insert(WinPath::new(&input.path).parent().as_posix());
                    } else {
                        self.summary.unchanged += 1;
                        if self.moved_new_paths.contains(&input.path) {
                            modified.insert(WinPath::new(&input.path).parent().as_posix());
                        }
                    }
                }
            }
            self.host.emit(Event::Progress(idx, total));
        }
        false
    }

    /// The images in the folder of archive number `at` and those above it, up to the library's root.
    fn folder_images<'env>(&mut self, path: &str, at: usize, scout: &'env Scout<'_>, queue: &Queue<'env>) -> Vec<FolderImage> {
        let folders = folders_up(path, self.cfg.root());
        let mut out = Vec::new();
        for dir in &folders {
            if !self.folder_cache.contains_key(dir) {
                let images = self.waiting(|| scout.take_beside(dir, at, queue));
                self.folder_cache.insert(dir.clone(), images);
            }
            out.extend(self.folder_cache[dir].iter().cloned());
        }
        self.folder_cache.retain(|dir, _| folders.contains(dir));
        scout.leave_folders(at, &folders);
        out
    }
}

/// A batch the workers are looking at.
struct Fed<'env> {
    /// The number of its first archive.
    start: usize,
    batch: &'env [String],
    looks: Vec<Look>,
}

impl<'a> Run<'a> {
    fn open(db_path: &Path, store: Option<&'a ThumbStore>, cfg: &'a CrawlConfig, host: &'a dyn Host) -> Result<Self, CrawlError> {
        let conn = storage::open(db_path)?;
        let (patterns, checks) = match PresupportPatterns::new(Some(&cfg.presupport_patterns)) {
            Ok(patterns) => (patterns, cfg.warn),
            Err(e) => {
                host.emit(Event::Warning(format!("{e}: presupport warnings are skipped in this crawl.")));
                let patterns = PresupportPatterns::new::<&str>(None).map_err(|e| CrawlError::Io(std::io::Error::other(e.to_string())))?;
                (patterns, Checks { presupported: false, ..cfg.warn })
            }
        };
        Ok(Run {
            conn,
            store,
            cfg,
            host,
            summary: Summary::default(),
            times: Times::default(),
            failures: 0,
            patterns: Arc::new(patterns),
            checks,
            candidates: HashMap::new(),
            ambiguous: HashSet::new(),
            outside: Arc::default(),
            gone_outside: Vec::new(),
            names: HashMap::new(),
            early_moved: HashSet::new(),
            moved_new_paths: HashSet::new(),
            existing_hashes: HashMap::new(),
            inner_roots: Vec::new(),
            listed: HashMap::new(),
            from_sidecar: HashSet::new(),
            keep_records: false,
            folder_patterns: Default::default(),
            folder_cache: HashMap::new(),
            reading: false,
        })
    }
}

impl Run<'_> {
    /// The library the crawl is in, with what is known of it.
    fn enter_library(&mut self) -> Result<i64, CrawlError> {
        let cfg = self.cfg;
        // The crawled folder is a library (made now when it is none yet), or a part of
        // one (`library_root`); the libraries inside it are crawled on their own.
        let library = match &cfg.library_root {
            Some(root) => storage::libraries::Roots::load(&self.conn)?
                .locate_root(root)
                .ok_or_else(|| CrawlError::Io(std::io::Error::other(format!("{root} is not a library folder"))))?,
            None => {
                let t = tx(&mut self.conn)?;
                let id = storage::libraries::create(&t, &cfg.source_dir, storage::libraries::Target::Around, None, None)?;
                t.commit()?;
                id
            }
        };
        self.inner_roots = storage::libraries::Roots::load(&self.conn)?.inner(library).into_iter().map(|(_, r)| r).collect();
        // Excluded folders are skipped like the libraries inside this one.
        self.inner_roots.extend(storage::libraries::excluded_roots(&self.conn, library)?);
        if let Some(pattern) = &cfg.keep_pattern
            && let Some(rel) = crate::relpath::RelPath::from_abs(cfg.root(), &cfg.source_dir)
        {
            let t = tx(&mut self.conn)?;
            storage::libraries::set_folder_pattern(&t, library, rel.as_str(), pattern)?;
            t.commit()?;
        }
        self.folder_patterns = storage::libraries::FolderPatterns::load(&self.conn, library)?;
        Ok(library)
    }

    /// The archives found, and the folders not looked into: unreadable ones and the trash.
    fn list(&mut self) -> (Vec<String>, Vec<String>) {
        let (cfg, host) = (self.cfg, self.host);
        // One listing of the folder gives the archives with their sizes and times: the
        // comparisons with the records below happen in memory.
        host.emit(Event::Phase("Retrieving file list…".into()));
        let trash = trash_inside(&cfg.source_dir, &cfg.trash);
        let skip: Vec<String> = self.inner_roots.iter().chain(&trash).cloned().collect();
        let Listing { files, mut unreadable, unfinished } = list_archives_stat(&cfg.source_dir, cfg.recurse, &skip);
        for left in &unfinished {
            // (No removal is at work here: jobs on the same archives wait for one another.)
            let archive = left.strip_suffix(crate::archive::edit::UNFINISHED).unwrap_or(left);
            let what = if Path::new(archive).exists() { "the archive is as it was" } else { "the archive as it was is in the trash folder" };
            host.emit(Event::Warning(format!("{left} is left from removing files from an archive, which was cut short: {what}, and this file can be deleted")));
        }
        for dir in &unreadable {
            host.emit(Event::Warning(format!("cannot read the folder {dir}: its records stay as they are")));
        }
        self.summary.listing_incomplete = !unreadable.is_empty();
        unreadable.extend(trash);
        let archives: Vec<String> = files.iter().map(|(p, _)| p.clone()).collect();
        self.listed = files.into_iter().filter_map(|(p, s)| s.map(|s| (p, s))).collect();
        (archives, unreadable)
    }

    /// Have the records of archives that were renamed in letter case only (or are in a folder that
    /// was) follow them. They would get a second record otherwise.
    fn respell(&mut self, library: i64, archives: &[String]) -> Result<(), CrawlError> {
        let found = db::respelled(&self.conn, library, self.cfg.root(), archives)?;
        if found.is_empty() {
            return Ok(());
        }
        let t = tx(&mut self.conn)?;
        db::respell(&t, library, &found)?;
        t.commit()?;
        self.log(format!("{} renamed in letter case only.", plural(found.len(), "archive", "archives")));
        self.moved_new_paths.extend(found.into_iter().map(|r| r.path)); // their sidecars name them
        Ok(())
    }

    /// The records below the crawled folder whose archives are gone.
    fn scan_missing(&mut self, library: i64, archives: &[String], unreadable: &[String]) -> Result<Vec<db::Missing>, CrawlError> {
        let (cfg, host) = (self.cfg, self.host);
        host.emit(Event::Phase("Scanning for deleted files…".into()));
        // A full (recursive) listing of a whole library folder covers every one of its
        // records; for a part of one, records are looked for on disk.
        let keys: HashSet<String> = archives.iter().map(|p| crate::relpath::path_key(p)).collect();
        let whole = cfg.recurse && cfg.library_root.is_none();
        let db::MissingScan { missing, back, outside } =
            db::collect_missing(&self.conn, whole.then_some((library, &keys)), unreadable, &cfg.source_dir, &self.inner_roots)?;
        self.outside = Arc::new(db::Outside::new(outside));
        if !back.is_empty() {
            let t = tx(&mut self.conn)?;
            storage::maintenance::clear_missing(&t, &back)?;
            t.commit()?;
            self.log(format!("{} archive(s) flagged missing are back on disk.", back.len()));
        }
        // A folder that lost every archive at once is more likely an unmounted share
        // than a deliberate clean-up: flagged records come back by themselves.
        if archives.is_empty() && missing.iter().any(|m| storage::libraries::contains(&cfg.source_dir, &m.path)) {
            self.keep_records = true;
            self.summary.listing_incomplete = true;
            host.emit(Event::Warning(format!(
                "{} holds no archives, but records do: is its drive or share connected? They are flagged missing, not deleted \
                 (Remove missing archives deletes them).",
                cfg.source_dir
            )));
        }
        if !missing.is_empty() {
            self.log(format!("{} recorded archive(s) not found on disk — checked for moves after the crawl.", missing.len()));
        }
        for m in &missing {
            self.index_missing(m);
        }
        Ok(missing)
    }

    /// Records for archives that have none, from their folders' sidecars.
    fn import_sidecars(&mut self, archives: &[String]) -> Result<(), CrawlError> {
        let (cfg, host) = (self.cfg, self.host);
        let Some(st) = self.store.filter(|_| cfg.sidecars) else { return Ok(()) };
        // The folders in crawl order, with their archives.
        let mut folders: Vec<(String, Vec<String>)> = Vec::new();
        let mut at: HashMap<String, usize> = HashMap::new();
        for p in archives {
            let folder = crate::winpath::native(&WinPath::new(p).parent().as_posix());
            match at.get(&folder) {
                Some(&i) => folders[i].1.push(p.clone()),
                None => {
                    at.insert(folder.clone(), folders.len());
                    folders.push((folder, vec![p.clone()]));
                }
            }
        }
        let root = WinPath::new(cfg.root()).as_posix();
        for (folder, paths) in &folders {
            if host.should_stop() {
                break;
            }
            if !Path::new(folder).join(sidecar::METADATA_FILENAME).exists() {
                continue;
            }
            // Importing only adds the archives without a record, and reading a sidecar
            // decompresses all its thumbnails: a folder whose archives all have one is left
            // alone (but the crawled folder's own sidecar can still give the library its pattern).
            let is_root = WinPath::new(folder).as_posix().trim_end_matches('/').eq_ignore_ascii_case(root.trim_end_matches('/'));
            if !is_root && db::existing(&self.conn, paths)?.len() == paths.len() {
                continue;
            }
            let read = sidecar::read(folder);
            let t = tx(&mut self.conn)?;
            let imported = match read.and_then(|s| sidecar::import(&t, st, folder, s)) {
                Ok(v) => {
                    t.commit()?;
                    self.from_sidecar.extend(v.iter().map(|p| crate::relpath::path_key(p)));
                    v.len()
                }
                Err(e) => {
                    drop(t);
                    host.emit(Event::Warning(format!("cannot import METADATA.7z in {folder}: {e}")));
                    0
                }
            };
            if imported > 0 {
                self.log(format!("Imported {imported} record(s) from METADATA.7z in {}", WinPath::new(folder).name()));
            }
        }
        Ok(())
    }

    /// Read and record the archives: the folders changed, and whether every archive was
    /// processed (not stopped or aborted).
    fn process(&mut self, archives: &[String]) -> Result<(HashSet<String>, bool), CrawlError> {
        let mut modified: HashSet<String> = HashSet::new();
        if archives.is_empty() {
            return Ok((modified, true));
        }
        self.host.emit(Event::Phase(format!("Checking {} for changes…", plural(archives.len(), "archive", "archives"))));
        let start = Instant::now();
        let pool = ahead::workers(self.cfg.max_workers)?;
        let scout = Scout {
            cfg: self.cfg,
            host: self.host,
            patterns: self.patterns.clone(),
            checks: self.checks,
            from_sidecar: std::mem::take(&mut self.from_sidecar),
            missing: self.candidates.keys().cloned().collect(),
            marks: storage::supports::marks_by_path(&self.conn)?,
            outside: self.outside.clone(),
            beside: Mutex::default(),
            times: WorkerTimes::default(),
        };
        let complete = ahead::with_queue(&pool, |queue| self.batches(archives, &scout, queue, &mut modified))?;
        self.times.archives = start.elapsed();
        self.times.workers = pool.current_num_threads();
        self.times.reading = Duration::from_nanos(scout.times.reading.load(Ordering::Relaxed));
        self.times.pictures = Duration::from_nanos(scout.times.pictures.load(Ordering::Relaxed));
        Ok((modified, complete))
    }

    /// Record the archives batch by batch, the workers always [`BATCHES_AHEAD`] ahead. Whether
    /// every one was processed.
    fn batches<'env>(
        &mut self,
        archives: &'env [String],
        scout: &'env Scout<'_>,
        queue: &Queue<'env>,
        modified: &mut HashSet<String>,
    ) -> Result<bool, CrawlError> {
        let mut to_feed = archives.chunks(BATCH_SIZE).enumerate();
        let mut fed: VecDeque<Fed<'env>> = VecDeque::new();
        loop {
            if self.host.should_stop() {
                return Ok(false);
            }
            while fed.len() <= BATCHES_AHEAD
                && let Some((k, batch)) = to_feed.next()
            {
                let start = k * BATCH_SIZE;
                fed.push_back(Fed { start, batch, looks: self.feed(start, batch, scout, queue)? });
            }
            let Some(next) = fed.pop_front() else { return Ok(true) };
            if self.batch(next, scout, queue, modified)? {
                return Ok(false);
            }
        }
    }

    /// Bring the sidecars of the folders that changed up to date.
    fn export_sidecars(&self, db_path: &Path, modified: HashSet<String>) -> Result<(), CrawlError> {
        let (cfg, host, store) = (self.cfg, self.host, self.store);
        if modified.is_empty() || !cfg.sidecars || store.is_none() || host.should_stop() {
            return Ok(());
        }
        self.log(format!("Updating METADATA.7z in {} folder(s)…", modified.len()));
        let mut folders: Vec<String> = modified.into_iter().map(|f| crate::winpath::native(&f)).collect();
        sort_paths(&mut folders);
        let db = storage::pool::Pool::new(db_path);
        sidecar::export_all(&db, store, &folders, cfg.sidecar_thumbnails, cfg.max_workers, |folder, done| {
            let path = WinPath::new(folder);
            match done {
                Ok(sidecar::Exported::Written) => self.log(format!("  Updated METADATA.7z in {}", path.name())),
                Ok(sidecar::Exported::Unchanged) => self.log(format!("  METADATA.7z is up to date in {}", path.name())),
                Ok(sidecar::Exported::NoRecords | sidecar::Exported::NoFolder) => {}
                Err(e) => host.emit(Event::Warning(format!("cannot write METADATA.7z in {folder}: {e}"))),
            }
            if host.should_stop() { ControlFlow::Break(()) } else { ControlFlow::Continue(()) }
        })?;
        Ok(())
    }

    /// Match the missing records with the new archives; the rest go, or are flagged.
    fn settle_missing(&mut self, missing: Vec<db::Missing>) -> Result<(), CrawlError> {
        let host = self.host;
        if !self.early_moved.is_empty() {
            self.log(format!("Matched {} moved file(s) by content, without re-extracting.", self.early_moved.len()));
        }
        // New archives may also be records from elsewhere that hashes did not tell.
        for path in self.summary.new_paths.clone() {
            if let Some(&(size, _)) = self.listed.get(&path) {
                let gone = self.outside.gone_with_name(WinPath::new(&path).name(), size);
                for m in gone {
                    self.names.insert(m.id, m.name.clone());
                    self.gone_outside.push(m);
                }
            }
        }
        let gone_outside = std::mem::take(&mut self.gone_outside);
        let missing: Vec<db::Missing> = missing.into_iter().chain(gone_outside).filter(|m| !self.early_moved.contains(&m.id)).collect();
        if !missing.is_empty() {
            host.emit(Event::Phase(format!("Looking for {} archive(s) not found on disk among the new ones…", missing.len())));
            reconcile(self, missing)?;
        }
        Ok(())
    }

    /// Note the crawl on the folder, and drop lookups nothing uses any more.
    fn close(&mut self, total: usize) -> Result<(), CrawlError> {
        let cfg = self.cfg;
        if cfg.library_root.is_none() {
            let now = writes::utc_now_text();
            let t = tx(&mut self.conn)?;
            db::record_folder(
                &t,
                &cfg.source_dir,
                Some(cfg.pattern.as_str()).filter(|p| !p.is_empty()),
                &now,
                total as i64,
                self.summary.new as i64,
                self.summary.updated as i64,
            )?;
            t.commit()?;
        }
        {
            let t = tx(&mut self.conn)?;
            let pruned = writes::prune_unused_lookups(&t)?;
            t.commit()?;
            if !pruned.is_empty() {
                let order = ["subcollections", "collections", "sculptors", "categories", "releases", "scales"];
                let summary: Vec<String> = order
                    .iter()
                    .filter_map(|k| pruned.iter().find(|(n, _)| n == k).map(|(n, c)| format!("{c} {n}")))
                    .collect();
                self.log(format!("Pruned unused lookups: {}", summary.join(", ")));
            }
        }
        Ok(())
    }

    /// The last log line, and what the crawl did.
    fn finish(mut self, took: Duration) -> Summary {
        for line in self.patterns.gave_up() {
            self.host.emit(Event::Warning(line));
        }
        self.summary.moved += self.early_moved.len();
        let s = &self.summary;
        let mut done = format!("Crawl complete: {} new, {} updated, {} unchanged", s.new, s.updated, s.unchanged);
        for (n, what) in [(s.moved, "moved"), (s.deleted, "deleted"), (s.marked, "marked missing")] {
            if n > 0 {
                done.push_str(&format!(", {n} {what}"));
            }
        }
        self.log(format!("{done}."));
        self.log(self.times.line(took));
        self.summary
    }
}

/// Crawl `cfg.source_dir` into the database at `db_path`.
pub fn crawl(db_path: &Path, store: Option<&ThumbStore>, cfg: &CrawlConfig, host: &dyn Host) -> Result<Summary, CrawlError> {
    let start = Instant::now();
    let mut run = Run::open(db_path, store, cfg, host)?;
    let library = run.enter_library()?;
    // Inside an excluded folder there is nothing to crawl (and nothing to judge gone).
    if let Some(x) = storage::libraries::excluded_roots(&run.conn, library)?.into_iter().find(|x| storage::libraries::contains(x, &cfg.source_dir)) {
        host.emit(Event::Warning(format!("{x} is excluded from crawls: {} is not crawled", cfg.source_dir)));
        return Ok(run.finish(start.elapsed()));
    }
    let listing = Instant::now();
    let (archives, unreadable) = run.list();
    run.respell(library, &archives)?;
    let missing = run.scan_missing(library, &archives, &unreadable)?;
    run.times.listing = listing.elapsed();

    let total = archives.len();
    run.summary.total = total;
    let msg = format!("Found {total} archives in {}", cfg.source_dir);
    run.log(msg.clone());
    host.emit(Event::Phase(msg));

    let sidecars = Instant::now();
    run.import_sidecars(&archives)?;
    run.times.sidecars = sidecars.elapsed();
    let (modified, complete) = run.process(&archives)?;
    let sidecars = Instant::now();
    run.export_sidecars(db_path, modified)?;
    run.times.sidecars += sidecars.elapsed();
    // An archive not reached may be a missing record moved: judge none gone.
    if complete {
        run.settle_missing(missing)?;
    } else if !missing.is_empty() {
        run.log(format!("Stopped before every archive was read: {} record(s) not found on disk are left as they are.", missing.len()));
    }
    run.close(total)?;
    Ok(run.finish(start.elapsed()))
}

/// After a commit: delete the thumbnails of the removed images `refs` that no image
/// uses ([`db::drop_unused_thumbs`]: image ids are reused, so a new image of another
/// writer may already have one). What went wrong, for the crawl's log.
fn delete_refs(conn: &rusqlite::Connection, store: Option<&ThumbStore>, refs: &[String]) -> Option<String> {
    let store = store?;
    match db::drop_unused_thumbs(conn, store, &db::ref_ids(refs)) {
        Ok(None) => None,
        Ok(Some(e)) => Some(format!("Could not delete the thumbnails no image uses any more: {e}")),
        Err(e) => Some(format!("Could not delete the thumbnails no image uses any more: database: {e}")),
    }
}

fn reconcile(run: &mut Run<'_>, missing: Vec<db::Missing>) -> Result<(), CrawlError> {
    let mut matched = HashSet::new();
    if !run.summary.new_paths.is_empty() {
        run.log(format!(
            "Reconciling {} missing record(s) against {} new archive(s)…",
            missing.len(),
            run.summary.new_paths.len()
        ));
        let mut new_paths = run.summary.new_paths.clone();
        new_paths.sort();
        let (moves, skipped, refs) = {
            let t = tx(&mut run.conn)?;
            let r = db::reconcile(&t, &missing, &new_paths)?;
            t.commit()?;
            r
        };
        for name in skipped {
            run.log(format!("  Skipped ambiguous name+size match for {name} — multiple candidates"));
        }
        for (id, _, new_path) in moves {
            matched.insert(id);
            let name = run.names.get(&id).cloned().unwrap_or_default();
            run.log(format!("Moved: {name} → {new_path}"));
        }
        if let Some(msg) = delete_refs(&run.conn, run.store, &refs) {
            run.log(msg);
        }
        if !matched.is_empty() {
            run.log(format!("Matched {} moved file(s).", matched.len()));
        }
        run.summary.moved += matched.len();
    }
    let unmatched: Vec<db::Missing> = missing.into_iter().filter(|m| !matched.contains(&m.id)).collect();
    if unmatched.is_empty() {
        return Ok(());
    }
    let (deleted, marked, deferred, refs) = {
        let t = tx(&mut run.conn)?;
        let defer = run.cfg.defer_missing_deletion || run.keep_records;
        let r = db::mark_missing(&t, &unmatched, &run.cfg.source_dir, &run.inner_roots, defer)?;
        t.commit()?;
        r
    };
    for p in &deleted {
        run.log(format!("Deleted: {p}"));
        run.host.emit(Event::Deleted(p.clone()));
    }
    for p in &marked {
        run.log(format!("Not found on disk (record kept, marked missing): {p}"));
    }
    (run.summary.deleted, run.summary.marked) = (deleted.len(), marked.len() + deferred);
    if let Some(msg) = delete_refs(&run.conn, run.store, &refs) {
        run.log(msg);
    }
    if !deleted.is_empty() {
        run.log(format!("Deleted {} record(s) removed from the crawled folder.", deleted.len()));
    }
    if !marked.is_empty() {
        run.log(format!(
            "Marked {} record(s) as missing (outside crawled folder — use DB Maintenance to remove).",
            marked.len()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The thumbnails of removed records go only when no image uses their id: image
    /// ids are reused, and another writer may have given one to a new image already.
    #[test]
    fn removed_records_leave_thumbnails_that_images_use() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lib.db");
        storage::migrate(&path, &storage::Vectors::default()).unwrap();
        let conn = storage::open(&path).unwrap();
        let store = ThumbStore::open(&dir.path().join("thumbs")).unwrap();
        conn.execute_batch(
            "INSERT INTO libraries (uuid, name, root) VALUES ('u1', 'F', 'F:');
             INSERT INTO models (title, library_id, rel_path, archive_hash, is_missing, to_print) VALUES ('New', 1, 'new.7z', 'h1', 0, 0);
             INSERT INTO images (id, model_id, filename) VALUES (7, 1, 'new.jpg');",
        )
        .unwrap();
        store.put_many(&[(6, b"old".as_slice()), (7, b"new".as_slice())]).unwrap();
        let refs = ["6".to_string(), "7".to_string()];
        assert_eq!(delete_refs(&conn, None, &refs), None, "no store, nothing to do");
        assert_eq!(delete_refs(&conn, Some(&store), &refs), None);
        assert!(store.get_many(&[6]).unwrap().is_empty(), "nothing uses 6");
        assert_eq!(store.get_many(&[7]).unwrap().len(), 1, "the new image keeps its thumbnail");
    }

    #[test]
    fn only_the_images_used_are_read() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.zip");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for name in ["1.jpg", "model.stl", "2.png", "info.json", "3.jpg", "link.url", "4.pdf"] {
            z.start_file(name, o).unwrap();
            z.write_all(b"data").unwrap();
        }
        z.finish().unwrap();
        let read_with = |max, pdfs| {
            let x = extract_native(&path.to_string_lossy(), "", max, pdfs).unwrap();
            assert_eq!(x.names.len(), 7, "the catalog is whole");
            x.contents.into_iter().map(|(n, _)| n).collect::<Vec<_>>()
        };
        let read = |max| read_with(max, true);
        assert_eq!(read(Some(2)), ["1.jpg", "2.png", "info.json", "link.url"]);
        assert!(is_image_or_pdf("renders/Cover.JFIF"), "JFIF is JPEG under another name");
        assert_eq!(read(Some(0)), ["info.json", "link.url"]);
        assert_eq!(read(None).len(), 6);
        // Without PDFs, the PDF is not read, and takes no image's place.
        assert!(!read_with(None, false).iter().any(|n| n == "4.pdf"));
        assert_eq!(read_with(Some(4), false), ["1.jpg", "2.png", "info.json", "3.jpg", "link.url"]);
        assert_eq!(read(Some(4)), ["1.jpg", "2.png", "info.json", "3.jpg", "link.url", "4.pdf"]);
    }

    /// A host that records the embedding requests and the warnings it gets.
    #[derive(Default)]
    struct Recorder {
        embeds: Mutex<Vec<usize>>,
        warnings: Mutex<Vec<String>>,
        /// Everything the crawl reported, in order.
        events: Mutex<Vec<String>>,
        /// What a PDF's first page gives (`None`: no PDF library).
        pdf: Option<Vec<u8>>,
        /// Stop requested from the start.
        stop: bool,
        /// Stop requested when the crawl has asked this many times.
        stop_after: Option<u64>,
        asked: AtomicU64,
    }

    impl Host for Recorder {
        fn pdf_thumbnail(&self, _: &[u8]) -> Option<Vec<u8>> {
            self.pdf.clone()
        }
        fn embed(&self, jpegs: &[Vec<u8>]) -> Option<Vec<Option<Vec<u8>>>> {
            self.embeds.lock().unwrap().push(jpegs.len());
            let unit: Vec<u8> = (0..512).flat_map(|i| if i == 0 { 1f32 } else { 0f32 }.to_le_bytes()).collect();
            Some(vec![Some(unit); jpegs.len()])
        }
        fn emit(&self, e: Event) {
            self.events.lock().unwrap().push(format!("{e:?}"));
            if let Event::Warning(w) = e {
                self.warnings.lock().unwrap().push(w);
            }
        }
        fn should_stop(&self) -> bool {
            let asked = self.asked.fetch_add(1, Ordering::Relaxed);
            self.stop || self.stop_after.is_some_and(|n| asked >= n)
        }
    }

    /// A presupport pattern that gives up on a name costs only that check: the
    /// archive keeps its other warnings, and the crawl says which pattern gave up.
    #[test]
    fn a_pattern_that_gives_up_keeps_the_other_warnings() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("archives");
        std::fs::create_dir_all(&folder).unwrap();
        let mut z = zip::ZipWriter::new(std::fs::File::create(folder.join("m.zip")).unwrap());
        for name in [format!("{}.stl", "a".repeat(40)), "parts.zip".to_string()] {
            z.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(b"solid\nendsolid\n").unwrap();
        }
        z.finish().unwrap();
        let db = dir.path().join("lib.db");
        storage::migrate(&db, &storage::Vectors::default()).unwrap();
        let cfg = CrawlConfig {
            source_dir: crate::winpath::native(&folder.to_string_lossy()),
            recurse: true,
            max_workers: 1,
            // Too much backtracking for fancy-regex's limit on a long name.
            presupport_patterns: vec![r"^(\w+\s?)+$\1".into()],
            ..Default::default()
        };
        let host = Recorder::default();
        assert_eq!(crawl(&db, None, &cfg, &host).unwrap().new, 1);
        let warning: String = storage::open(&db).unwrap().query_row("SELECT warning FROM models", [], |r| r.get(0)).unwrap();
        assert_eq!(warning, "Archive without images\nNested archives");
        let logged = host.warnings.lock().unwrap();
        assert!(logged.iter().any(|w| w.starts_with(r#"the presupport pattern "^(\w+\s?)+$\1" gave up on 1 file name(s)"#)), "{logged:?}");
    }

    /// A sidecar over its limits is refused with a warning before anything in it is
    /// read, and the crawl goes on with the archives.
    #[test]
    fn a_sidecar_over_its_limits_is_refused_and_the_crawl_goes_on() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("archives");
        std::fs::create_dir_all(&folder).unwrap();
        let mut z = zip::ZipWriter::new(std::fs::File::create(folder.join("m.zip")).unwrap());
        z.start_file("model.stl", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(b"solid\nendsolid\n").unwrap();
        z.finish().unwrap();
        let mut big = br#"{"models": []}"#.to_vec();
        big.resize(17 << 20, b' ');
        let mut w = sevenz_rust2::ArchiveWriter::create(folder.join("METADATA.7z")).unwrap();
        w.set_content_methods(vec![sevenz_rust2::EncoderMethod::COPY.into()]);
        w.push_archive_entry(sevenz_rust2::ArchiveEntry::new_file("metadata.json"), Some(std::io::Cursor::new(big))).unwrap();
        w.finish().unwrap();
        let db = dir.path().join("lib.db");
        storage::migrate(&db, &storage::Vectors::default()).unwrap();
        let store = ThumbStore::open(&dir.path().join("thumbs")).unwrap();
        let cfg = CrawlConfig {
            source_dir: crate::winpath::native(&folder.to_string_lossy()),
            recurse: true,
            max_workers: 1,
            sidecars: true,
            ..Default::default()
        };
        let host = Recorder::default();
        assert_eq!(crawl(&db, Some(&store), &cfg, &host).unwrap().new, 1, "the archive is crawled");
        let logged = host.warnings.lock().unwrap();
        assert!(logged.iter().any(|w| w.contains("cannot import METADATA.7z") && w.contains("metadata.json is larger than 16 MB")), "{logged:?}");
    }

    /// A stopped crawl did not see every archive, so it judges no record gone: a
    /// moved archive it never reached keeps its record.
    #[test]
    fn a_stopped_crawl_deletes_no_missing_record() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("archives");
        std::fs::create_dir_all(folder.join("sub")).unwrap();
        let mut z = zip::ZipWriter::new(std::fs::File::create(folder.join("m.zip")).unwrap());
        z.start_file("model.stl", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(b"solid
endsolid
").unwrap();
        z.finish().unwrap();
        let db = dir.path().join("lib.db");
        storage::migrate(&db, &storage::Vectors::default()).unwrap();
        let cfg = CrawlConfig { source_dir: crate::winpath::native(&folder.to_string_lossy()), recurse: true, max_workers: 1, ..Default::default() };
        assert_eq!(crawl(&db, None, &cfg, &Recorder::default()).unwrap().new, 1);
        std::fs::rename(folder.join("m.zip"), folder.join("sub").join("m.zip")).unwrap();
        let summary = crawl(&db, None, &cfg, &Recorder { stop: true, ..Default::default() }).unwrap();
        assert_eq!((summary.deleted, summary.marked), (0, 0));
        let records: i64 = storage::open(&db).unwrap().query_row("SELECT count(*) FROM models", [], |r| r.get(0)).unwrap();
        assert_eq!(records, 1, "the moved archive's record is kept");
    }

    /// A ZIP at `path` with one STL whose text makes it unlike other archives.
    fn zip_with(path: &Path, tag: &str) {
        zip_of(path, &[("model.stl", format!("solid {tag}\nendsolid {tag}\n").into_bytes())]);
    }

    fn zip_of(path: &Path, members: &[(&str, Vec<u8>)]) {
        use std::io::Write;
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        for (name, data) in members {
            z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(data).unwrap();
        }
        z.finish().unwrap();
    }

    /// `(id, rel_path, title, is_missing)` of every record, by id.
    fn records(db: &Path) -> Vec<(i64, String, Option<String>, bool)> {
        let c = storage::open(db).unwrap();
        let mut st = c.prepare("SELECT id, rel_path, title, is_missing FROM models ORDER BY id").unwrap();
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap().collect::<rusqlite::Result<_>>().unwrap()
    }

    fn crawl_setup() -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf, CrawlConfig) {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("archives");
        std::fs::create_dir_all(&folder).unwrap();
        let db = dir.path().join("lib.db");
        storage::migrate(&db, &storage::Vectors::default()).unwrap();
        let cfg = CrawlConfig { source_dir: crate::winpath::native(&folder.to_string_lossy()), recurse: true, max_workers: 1, ..Default::default() };
        (dir, folder, db, cfg)
    }

    /// An archive moved to another folder keeps its record — id and edits — at the new place.
    #[test]
    fn a_moved_archive_keeps_its_record_and_its_edits() {
        let (_dir, folder, db, cfg) = crawl_setup();
        zip_with(&folder.join("knight.zip"), "knight");
        zip_with(&folder.join("orc.zip"), "orc");
        assert_eq!(crawl(&db, None, &cfg, &Recorder::default()).unwrap().new, 2);
        let knight = records(&db)[0].0;
        storage::open(&db).unwrap().execute("UPDATE models SET title = 'Edited' WHERE id = ?1", [knight]).unwrap();
        std::fs::create_dir_all(folder.join("Heroes")).unwrap();
        std::fs::rename(folder.join("knight.zip"), folder.join("Heroes").join("knight.zip")).unwrap();
        let s = crawl(&db, None, &cfg, &Recorder::default()).unwrap();
        assert_eq!((s.moved, s.deleted, s.marked), (1, 0, 0));
        let after = records(&db);
        assert_eq!(after.len(), 2, "{after:?}");
        let k = after.iter().find(|r| r.0 == knight).expect("the knight's record kept its id");
        assert_eq!((k.1.as_str(), k.2.as_deref(), k.3), ("Heroes/knight.zip", Some("Edited"), false));
    }

    /// Two crawls at once: an archive moved from one's folder to the other's, whose crawl gives
    /// the record its new place after the first saw it gone. The first leaves it alone then.
    #[test]
    fn a_record_another_crawl_moved_meanwhile_is_not_deleted() {
        /// Lets the other crawl run when this one is about to judge what is gone.
        struct Meanwhile<'a>(&'a Path, &'a CrawlConfig, Mutex<Option<Summary>>);
        impl Host for Meanwhile<'_> {
            fn pdf_thumbnail(&self, _: &[u8]) -> Option<Vec<u8>> {
                None
            }
            fn embed(&self, _: &[Vec<u8>]) -> Option<Vec<Option<Vec<u8>>>> {
                None
            }
            fn emit(&self, e: Event) {
                if matches!(&e, Event::Phase(p) if p.starts_with("Looking for")) {
                    *self.2.lock().unwrap() = Some(crawl(self.0, None, self.1, &Recorder::default()).unwrap());
                }
            }
            fn should_stop(&self) -> bool {
                false
            }
        }
        let (dir, folder, db, cfg) = crawl_setup();
        let other = dir.path().join("other");
        std::fs::create_dir_all(&other).unwrap();
        zip_with(&folder.join("knight.zip"), "knight");
        zip_with(&folder.join("orc.zip"), "orc");
        crawl(&db, None, &cfg, &Recorder::default()).unwrap();
        let knight = records(&db)[0].0;
        storage::open(&db).unwrap().execute("UPDATE models SET title = 'Edited' WHERE id = ?1", [knight]).unwrap();
        std::fs::rename(folder.join("knight.zip"), other.join("knight.zip")).unwrap();
        let elsewhere = CrawlConfig { source_dir: crate::winpath::native(&other.to_string_lossy()), ..cfg.clone() };
        let host = Meanwhile(&db, &elsewhere, Mutex::new(None));
        let s = crawl(&db, None, &cfg, &host).unwrap();
        assert_eq!(host.2.into_inner().unwrap().map(|s| s.moved), Some(1));
        assert_eq!((s.moved, s.deleted, s.marked), (0, 0, 0));
        let after = records(&db);
        assert_eq!(after.len(), 2, "{after:?}");
        let k = after.iter().find(|r| r.0 == knight).expect("the knight's record is still there");
        assert_eq!((k.1.as_str(), k.2.as_deref(), k.3), ("knight.zip", Some("Edited"), false));
    }

    /// A folder or an archive renamed in letter case only is the same one where the file system
    /// says so: the records follow, with their ids and edits, and get no second one.
    #[cfg(windows)]
    #[test]
    fn a_rename_in_letter_case_only_keeps_the_record() {
        let (_dir, folder, db, cfg) = crawl_setup();
        for name in ["Studio/knight.zip", "Studio/Bases/round.zip", "Other/orc.zip"] {
            zip_with(&folder.join(name), name);
        }
        assert_eq!(crawl(&db, None, &cfg, &Recorder::default()).unwrap().new, 3);
        let conn = storage::open(&db).unwrap();
        conn.execute("UPDATE models SET title = 'Edited'", []).unwrap();
        conn.execute("INSERT INTO folder_patterns SELECT id, 'Studio', '{title}' FROM libraries", []).unwrap();
        let before = records(&db);
        let rename = |from: &str, to: &str| {
            std::fs::rename(folder.join(from), folder.join("aside")).unwrap();
            std::fs::rename(folder.join("aside"), folder.join(to)).unwrap();
        };
        let paths = |db: &Path| records(db).into_iter().map(|r| (r.0, r.1, r.2)).collect::<Vec<_>>();
        let after = |to: fn(&str) -> String| before.iter().map(|r| (r.0, to(&r.1), r.2.clone())).collect::<Vec<_>>();

        rename("Studio", "STUDIO");
        let host = Recorder::default();
        let s = crawl(&db, None, &cfg, &host).unwrap();
        assert_eq!((s.new, s.updated, s.unchanged, s.moved, s.deleted, s.marked), (0, 0, 3, 0, 0, 0));
        assert!(host.events.lock().unwrap().iter().any(|e| e.contains("2 archives renamed in letter case only.")));
        assert_eq!(paths(&db), after(|p| p.replace("Studio", "STUDIO")));
        let pattern = |r: &rusqlite::Row| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?));
        assert_eq!(conn.query_row("SELECT rel_folder, pattern FROM folder_patterns", [], pattern).unwrap(), ("STUDIO".into(), "{title}".into()));

        // Also in a crawl of a part of the library, and of the file itself.
        rename("STUDIO/Bases", "STUDIO/BASES");
        rename("STUDIO/BASES/round.zip", "STUDIO/BASES/Round.zip");
        let part = CrawlConfig { source_dir: crate::winpath::native(&folder.join("STUDIO").to_string_lossy()), library_root: Some(cfg.source_dir.clone()), ..cfg.clone() };
        let s = crawl(&db, None, &part, &Recorder::default()).unwrap();
        assert_eq!((s.new, s.unchanged), (0, 2));
        assert_eq!(paths(&db), after(|p| p.replace("Studio/Bases/round", "STUDIO/BASES/Round").replace("Studio", "STUDIO")));

        // An archive that has its record keeps it, whatever others name it otherwise.
        let double = "INSERT INTO models (title, library_id, rel_path, rel_folder, archive_hash, to_print) \
                      SELECT 'Old', library_id, 'other/orc.zip', 'other', archive_hash, 0 FROM models WHERE rel_path = 'Other/orc.zip'";
        assert_eq!(conn.execute(double, []).unwrap(), 1);
        let four = paths(&db);
        crawl(&db, None, &cfg, &Recorder::default()).unwrap();
        assert_eq!(paths(&db), four);
    }

    /// A deleted archive's record goes; with deferred deletion it is flagged first, and
    /// flagged records whose archive comes back are unflagged.
    #[test]
    fn a_deleted_archive_is_flagged_when_deferred_and_unflagged_when_back() {
        let (dir, folder, db, cfg) = crawl_setup();
        zip_with(&folder.join("a.zip"), "a");
        zip_with(&folder.join("b.zip"), "b");
        crawl(&db, None, &cfg, &Recorder::default()).unwrap();
        let aside = dir.path().join("b.zip");
        std::fs::rename(folder.join("b.zip"), &aside).unwrap();
        let deferred = CrawlConfig { defer_missing_deletion: true, ..cfg.clone() };
        let s = crawl(&db, None, &deferred, &Recorder::default()).unwrap();
        assert_eq!((s.deleted, s.listing_incomplete), (0, false));
        assert_eq!(records(&db).iter().map(|r| (r.1.as_str(), r.3)).collect::<Vec<_>>(), [("a.zip", false), ("b.zip", true)]);

        std::fs::rename(&aside, folder.join("b.zip")).unwrap();
        crawl(&db, None, &deferred, &Recorder::default()).unwrap();
        assert!(records(&db).iter().all(|r| !r.3), "found again: unflagged");

        std::fs::remove_file(folder.join("b.zip")).unwrap();
        let s = crawl(&db, None, &cfg, &Recorder::default()).unwrap();
        assert_eq!(s.deleted, 1);
        assert_eq!(records(&db).iter().map(|r| r.1.as_str()).collect::<Vec<_>>(), ["a.zip"]);
    }

    /// What a removal of files that was cut short left is named, and is no archive.
    #[test]
    fn an_unfinished_removal_is_reported() {
        let (_dir, folder, db, cfg) = crawl_setup();
        zip_with(&folder.join("a.zip"), "a");
        zip_with(&folder.join("a.zip.stlarchivist-tmp"), "a");
        zip_with(&folder.join("b.zip.stlarchivist-tmp"), "b");
        let host = Recorder::default();
        assert_eq!(crawl(&db, None, &cfg, &host).unwrap().new, 1);
        let warnings = host.warnings.lock().unwrap();
        let of = |name: &str| warnings.iter().find(|w| w.contains(name)).unwrap_or_else(|| panic!("{warnings:?}"));
        assert!(of("a.zip.stlarchivist-tmp").contains("the archive is as it was"));
        assert!(of("b.zip.stlarchivist-tmp").contains("in the trash folder"));
    }

    /// A library folder that lists no archive while records say it had some (a share not
    /// mounted, a drive gone) flags them instead of deleting them, and says so.
    #[test]
    fn a_library_that_lists_empty_flags_its_records_instead_of_deleting_them() {
        let (dir, folder, db, cfg) = crawl_setup();
        zip_with(&folder.join("a.zip"), "a");
        zip_with(&folder.join("sub").join("b.zip"), "b");
        crawl(&db, None, &cfg, &Recorder::default()).unwrap();
        let aside = dir.path().join("aside");
        std::fs::rename(&folder, &aside).unwrap();
        std::fs::create_dir_all(&folder).unwrap();
        let host = Recorder::default();
        let s = crawl(&db, None, &cfg, &host).unwrap();
        assert!(s.listing_incomplete);
        assert_eq!(s.deleted, 0);
        assert_eq!(records(&db).iter().map(|r| r.3).collect::<Vec<_>>(), [true, true]);
        assert!(host.warnings.lock().unwrap().iter().any(|w| w.contains("holds no archives")), "{:?}", host.warnings.lock().unwrap());

        std::fs::remove_dir(&folder).unwrap();
        std::fs::rename(&aside, &folder).unwrap();
        let s = crawl(&db, None, &cfg, &Recorder::default()).unwrap();
        assert!(!s.listing_incomplete);
        assert_eq!(records(&db).iter().map(|r| r.3).collect::<Vec<_>>(), [false, false], "connected again: unflagged");
    }

    /// An unchanged archive whose catalog is read again (only its time changed) gives
    /// a record without an STL list that list, without extracting the archive again.
    #[test]
    fn a_record_without_an_stl_list_gets_it_from_the_catalog_read() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("archives");
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("m.zip");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        for name in ["model.stl", "readme.txt"] {
            z.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(b"solid\nendsolid\n").unwrap();
        }
        z.finish().unwrap();
        let db = dir.path().join("lib.db");
        storage::migrate(&db, &storage::Vectors::default()).unwrap();
        let cfg = CrawlConfig { source_dir: crate::winpath::native(&folder.to_string_lossy()), recurse: true, max_workers: 1, ..Default::default() };
        assert_eq!(crawl(&db, None, &cfg, &Recorder::default()).unwrap().new, 1);

        let conn = storage::open(&db).unwrap();
        let stl_files = || -> Vec<String> {
            let mut st = conn.prepare("SELECT filename FROM stl_files ORDER BY filename").unwrap();
            st.query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap()
        };
        assert_eq!(stl_files(), ["model.stl"]);
        // A record without a list, as older versions left them.
        conn.execute_batch("DELETE FROM stl_files; UPDATE models SET stl_list_hash = NULL").unwrap();
        // Only the time changes: the catalog is read again, and the hash is the same.
        let mtime = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(mtime).unwrap();

        let summary = crawl(&db, None, &cfg, &Recorder::default()).unwrap();
        assert_eq!((summary.new, summary.updated, summary.unchanged), (0, 0, 1), "not extracted again");
        assert_eq!(stl_files(), ["model.stl"], "the list comes from the catalog");
        let (hash, listed): (String, Option<String>) =
            conn.query_row("SELECT archive_hash, stl_list_hash FROM models", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(listed.as_deref(), Some(hash.as_str()), "marked read, so later crawls skip it");
    }

    #[test]
    fn tags_differing_only_in_case_are_linked_once() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("archives");
        std::fs::create_dir_all(&folder).unwrap();
        let mut z = zip::ZipWriter::new(std::fs::File::create(folder.join("m.zip")).unwrap());
        let info = br#"{"name": "M", "tags": ["NSFW", "nsfw", " Female", "female"]}"#;
        for (name, data) in [("model.stl", &b"solid\nendsolid\n"[..]), ("info.json", &info[..])] {
            z.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(data).unwrap();
        }
        z.finish().unwrap();
        let db = dir.path().join("lib.db");
        storage::migrate(&db, &storage::Vectors::default()).unwrap();
        let cfg = CrawlConfig { source_dir: crate::winpath::native(&folder.to_string_lossy()), recurse: true, max_workers: 1, ..Default::default() };
        assert_eq!(crawl(&db, None, &cfg, &Recorder::default()).unwrap().new, 1);
        let conn = storage::open(&db).unwrap();
        let mut st = conn.prepare("SELECT t.name FROM model_tags mt JOIN tags t ON t.id = mt.tag_id ORDER BY t.name").unwrap();
        let tags: Vec<String> = st.query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        assert_eq!(tags, ["female", "nsfw"]);
    }

    #[test]
    fn a_batch_of_archives_is_embedded_in_one_request() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("archives");
        std::fs::create_dir(&folder).unwrap();
        let png = |shade: u8| {
            let mut out = std::io::Cursor::new(Vec::new());
            image::RgbImage::from_pixel(32, 24, image::Rgb([shade, 0, 0])).write_to(&mut out, image::ImageFormat::Png).unwrap();
            out.into_inner()
        };
        for a in 0..3u8 {
            let mut z = zip::ZipWriter::new(std::fs::File::create(folder.join(format!("m{a}.zip"))).unwrap());
            let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
            for (name, data) in [("model.stl".to_string(), b"solid\nendsolid\n".to_vec()), ("1.png".into(), png(a * 2)), ("2.png".into(), png(a * 2 + 1))] {
                z.start_file(name, o).unwrap();
                z.write_all(&data).unwrap();
            }
            z.finish().unwrap();
        }
        let db = dir.path().join("lib.db");
        storage::migrate(&db, &storage::Vectors::default()).unwrap();
        let store = ThumbStore::open(&dir.path().join("thumbs")).unwrap();
        let cfg = CrawlConfig {
            source_dir: crate::winpath::native(&folder.to_string_lossy()),
            recurse: true,
            max_thumbnails: 5,
            max_thumb_size: 64,
            max_workers: 2,
            embed: true,
            upsert: db::UpsertConfig { embed_dim: 512, ..Default::default() },
            ..Default::default()
        };
        let host = Recorder::default();
        let summary = crawl(&db, Some(&store), &cfg, &host).unwrap();
        assert_eq!(summary.new, 3);
        assert_eq!(*host.embeds.lock().unwrap(), [6], "the three archives' six thumbnails in one request");
        let vectors: i64 = storage::open(&db).unwrap().query_row("SELECT count(*) FROM image_vec", [], |r| r.get(0)).unwrap();
        assert_eq!(vectors, 6);
    }

    /// A PDF whose first page became the thumbnail gives the archive its images.
    #[test]
    fn a_pdf_made_into_a_thumbnail_is_an_image() {
        use std::io::Write;
        let warning_with = |pdf: Option<Vec<u8>>, skip_pdfs: bool| {
            let dir = tempfile::tempdir().unwrap();
            let folder = dir.path().join("archives");
            std::fs::create_dir(&folder).unwrap();
            let mut z = zip::ZipWriter::new(std::fs::File::create(folder.join("m.zip")).unwrap());
            let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
            for (name, data) in [("model.stl", &b"solid
endsolid
"[..]), ("guide.pdf", b"%PDF-1.4")] {
                z.start_file(name, o).unwrap();
                z.write_all(data).unwrap();
            }
            z.finish().unwrap();
            let db = dir.path().join("lib.db");
            storage::migrate(&db, &storage::Vectors::default()).unwrap();
            let store = ThumbStore::open(&dir.path().join("thumbs")).unwrap();
            let cfg = CrawlConfig {
                source_dir: crate::winpath::native(&folder.to_string_lossy()),
                recurse: true,
                max_thumbnails: 5,
                max_thumb_size: 64,
                max_workers: 1,
                skip_pdfs,
                ..Default::default()
            };
            crawl(&db, Some(&store), &cfg, &Recorder { pdf, ..Default::default() }).unwrap();
            storage::open(&db).unwrap().query_row("SELECT warning FROM models", [], |r| r.get::<_, Option<String>>(0)).unwrap().unwrap_or_default()
        };
        let mut page = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(8, 8, image::Rgb([9, 9, 9])).write_to(&mut page, image::ImageFormat::Png).unwrap();
        let page = crate::thumbnail::make_thumbnail(&page.into_inner(), 8, false).unwrap();
        assert!(!warning_with(Some(page.clone()), false).contains(rules::WARNING_NO_IMAGES));
        assert!(warning_with(None, false).contains(rules::WARNING_NO_IMAGES), "no PDF library, no thumbnail: still without images");
        assert!(warning_with(Some(page), true).contains(rules::WARNING_NO_IMAGES), "PDFs skipped: no thumbnail of them");
    }

    /// An archive with no picture at all gets one drawn of its model, which counts as an image.
    #[test]
    fn an_archive_without_pictures_gets_its_model_drawn() {
        use std::io::Write;
        let crawled = |render_previews: bool| {
            let dir = tempfile::tempdir().unwrap();
            let folder = dir.path().join("archives");
            std::fs::create_dir(&folder).unwrap();
            let stl = "solid t\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 10 0 0\nvertex 0 0 10\nendloop\nendfacet\nendsolid t\n";
            let mut z = zip::ZipWriter::new(std::fs::File::create(folder.join("m.zip")).unwrap());
            z.start_file("part.stl", zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(stl.as_bytes()).unwrap();
            z.finish().unwrap();
            let db = dir.path().join("lib.db");
            storage::migrate(&db, &storage::Vectors::default()).unwrap();
            let store = ThumbStore::open(&dir.path().join("thumbs")).unwrap();
            let cfg = CrawlConfig {
                source_dir: crate::winpath::native(&folder.to_string_lossy()),
                recurse: true,
                max_thumbnails: 5,
                max_thumb_size: 64,
                max_workers: 1,
                render_previews,
                warn: Checks { no_images: true, ..Checks::default() },
                ..Default::default()
            };
            crawl(&db, Some(&store), &cfg, &Recorder::default()).unwrap();
            let conn = storage::open(&db).unwrap();
            let images: Vec<String> = conn.prepare("SELECT filename FROM images").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
            let warning: String = conn.query_row("SELECT warning FROM models", [], |r| r.get::<_, Option<String>>(0)).unwrap().unwrap_or_default();
            (images, warning)
        };
        let (images, warning) = crawled(true);
        assert_eq!(images, ["part.stl (rendered)"]);
        assert!(!warning.contains(rules::WARNING_NO_IMAGES), "{warning}");
        let (images, warning) = crawled(false);
        assert!(images.is_empty());
        assert!(warning.contains(rules::WARNING_NO_IMAGES), "{warning}");
    }

    /// An archive without images gets the picture of its slicer file, which counts as an image.
    #[test]
    fn a_slicer_files_picture_is_the_image_of_an_archive_without_images() {
        use std::io::Write;
        let crawled = |slicer_previews: bool| {
            let dir = tempfile::tempdir().unwrap();
            let folder = dir.path().join("archives");
            std::fs::create_dir(&folder).unwrap();
            let mut picture = std::io::Cursor::new(Vec::new());
            image::RgbImage::from_pixel(12, 8, image::Rgb([9, 90, 9])).write_to(&mut picture, image::ImageFormat::Png).unwrap();
            let mut package = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            package.start_file("Metadata/plate_1.png", zip::write::SimpleFileOptions::default()).unwrap();
            package.write_all(&picture.into_inner()).unwrap();
            let package = package.finish().unwrap().into_inner();
            let mut z = zip::ZipWriter::new(std::fs::File::create(folder.join("m.zip")).unwrap());
            let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
            for (name, data) in [("model.stl", &b"solid\nendsolid\n"[..]), ("model.3mf", &package)] {
                z.start_file(name, o).unwrap();
                z.write_all(data).unwrap();
            }
            z.finish().unwrap();
            let db = dir.path().join("lib.db");
            storage::migrate(&db, &storage::Vectors::default()).unwrap();
            let store = ThumbStore::open(&dir.path().join("thumbs")).unwrap();
            let cfg = CrawlConfig {
                source_dir: crate::winpath::native(&folder.to_string_lossy()),
                recurse: true,
                max_thumbnails: 5,
                max_thumb_size: 64,
                max_workers: 1,
                slicer_previews,
                warn: Checks { no_images: true, ..Checks::default() },
                ..Default::default()
            };
            crawl(&db, Some(&store), &cfg, &Recorder::default()).unwrap();
            let conn = storage::open(&db).unwrap();
            let images: Vec<String> = conn.prepare("SELECT filename FROM images").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
            let warning: String = conn.query_row("SELECT warning FROM models", [], |r| r.get::<_, Option<String>>(0)).unwrap().unwrap_or_default();
            (images, warning.contains(rules::WARNING_NO_IMAGES))
        };
        assert_eq!(crawled(true), (vec!["model.3mf".to_string()], false));
        assert_eq!(crawled(false), (Vec::<String>::new(), true));
    }

    /// A small picture unlike those of other numbers.
    fn picture(n: usize) -> Vec<u8> {
        let mut png = std::io::Cursor::new(Vec::new());
        let at = |x: u32, y: u32| ((x * 7 + y * 13) as usize * (n + 1) % 251) as u8;
        image::RgbImage::from_fn(40, 30, |x, y| image::Rgb([at(x, y), at(y, x), at(x / 5, y / 5)])).write_to(&mut png, image::ImageFormat::Png).unwrap();
        png.into_inner()
    }

    fn jpeg() -> Vec<u8> {
        crate::thumbnail::make_thumbnail(&picture(5), 32, false).unwrap()
    }

    /// Archive number `n`: with one, two or no pictures, some with tags or a PDF.
    fn model(path: &Path, n: usize) {
        let mut members = vec![("model.stl", format!("solid {n}\nendsolid {n}\n").into_bytes())];
        members.extend(["front.png", "back.png"].into_iter().take(n % 3).enumerate().map(|(k, name)| (name, picture(2 * n + k))));
        if n.is_multiple_of(7) {
            members.push(("info.json", format!(r#"{{"title": "Model {n}", "tags": ["all", "tag {}"]}}"#, n % 5).into_bytes()));
        }
        if n.is_multiple_of(10) {
            members.push(("sheet.pdf", b"%PDF".to_vec()));
        }
        zip_of(path, &members);
    }

    /// A library of 130 archives (three batches), two of them alike and one damaged, with
    /// pictures beside some and in the folders above them.
    fn library_of_130(folder: &Path) {
        let folders = ["A", "A/deep", "B", "C/x/y", ""];
        for n in 0..130 {
            model(&folder.join(folders[n / 26]).join(format!("{n:03}.zip")), if n == 90 { 40 } else { n });
        }
        std::fs::write(folder.join("B/060.zip"), b"not an archive").unwrap();
        for (n, name) in ["cover.png", "A/a.png", "A/b.png", "C/x/folder.png"].into_iter().enumerate() {
            std::fs::write(folder.join(name), picture(1000 + n)).unwrap();
        }
    }

    /// A database with its thumbnails.
    struct Lib {
        _dir: tempfile::TempDir,
        db: std::path::PathBuf,
        store: ThumbStore,
    }

    impl Lib {
        fn new() -> Lib {
            let dir = tempfile::tempdir().unwrap();
            let db = dir.path().join("lib.db");
            storage::migrate(&db, &storage::Vectors::default()).unwrap();
            let store = ThumbStore::open(&dir.path().join("thumbs")).unwrap();
            Lib { _dir: dir, db, store }
        }

        /// Every row of every table (but its uuid and the time it was written), and the thumbnails.
        fn rows(&self) -> Vec<String> {
            let c = storage::open(&self.db).unwrap();
            let texts = |sql: &str| -> Vec<String> { c.prepare(sql).unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect() };
            let mut out = Vec::new();
            for table in texts("SELECT name FROM sqlite_schema WHERE type = 'table' AND name NOT LIKE 'image_vec%' ORDER BY name") {
                let columns = texts(&format!("SELECT 'quote(\"' || name || '\")' FROM pragma_table_info('{table}') WHERE name <> 'uuid' AND name NOT LIKE '%#_at' ESCAPE '#'"));
                out.extend(texts(&format!("SELECT '{table} ' || {} FROM {table} ORDER BY 1", columns.join(" || ',' || "))));
            }
            let ids: Vec<u64> = texts("SELECT CAST(id AS TEXT) FROM images").iter().map(|id| id.parse().unwrap()).collect();
            out.extend(self.store.get_many(&ids).unwrap().iter().map(|(id, jpeg)| format!("thumbnail {id}: {:x}", crc32fast::hash(jpeg))));
            out
        }
    }

    fn crawl_of(folder: &Path, max_workers: usize) -> CrawlConfig {
        CrawlConfig {
            source_dir: crate::winpath::native(&folder.to_string_lossy()),
            recurse: true,
            max_thumbnails: 5,
            max_thumb_size: 32,
            max_workers,
            pattern: "{collection}/{title}".into(),
            ..Default::default()
        }
    }

    /// However many workers read ahead, a crawl records the same and reports it in the same order.
    #[test]
    fn the_number_of_workers_changes_nothing_in_the_library() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("archives");
        library_of_130(&folder);
        let libs = [(1, Lib::new()), (8, Lib::new())];
        let crawled = |what: &str, force_rescan: bool| {
            let [one, eight] = libs.each_ref().map(|(workers, lib)| {
                let host = Recorder { pdf: Some(jpeg()), ..Default::default() };
                let s = crawl(&lib.db, Some(&lib.store), &CrawlConfig { force_rescan, ..crawl_of(&folder, *workers) }, &host).unwrap();
                let mut events = host.events.into_inner().unwrap();
                let took = events.pop().unwrap();
                assert!(took.starts_with(r#"Log("Took "#), "{took}");
                ((s.new, s.updated, s.unchanged, s.moved, s.deleted), events, lib.rows())
            });
            assert_eq!(one.0, eight.0, "{what}");
            assert_eq!(one.1, eight.1, "{what}");
            assert_eq!(one.2, eight.2, "{what}");
            one
        };
        let (counts, _, rows) = crawled("all new", false);
        assert_eq!(counts, (130, 0, 0, 0, 0));
        let images = |rows: &[String], what: &str| rows.iter().filter(|r| r.starts_with("images ") && r.contains(what)).count();
        assert_eq!(images(&rows, "cover.png"), 130, "the root's picture, for all");
        assert_eq!(images(&rows, "a.png"), 52, "for A and the folder below");
        assert_eq!(images(&rows, "sheet.pdf"), 12);

        assert_eq!(crawled("nothing new", false).0, (0, 0, 130, 0, 0));

        // Moved ahead of all others and behind them, deleted, changed, new, and a new picture.
        for n in 0..10 {
            std::fs::create_dir_all(folder.join("Z")).unwrap();
            std::fs::rename(folder.join(format!("A/{n:03}.zip")), folder.join(format!("Z/{n:03}.zip"))).unwrap();
        }
        std::fs::create_dir_all(folder.join("0")).unwrap();
        for n in 80..85 {
            std::fs::rename(folder.join(format!("C/x/y/{n:03}.zip")), folder.join(format!("0/{n:03} b.zip"))).unwrap();
        }
        for n in 20..23 {
            std::fs::remove_file(folder.join(format!("A/{n:03}.zip"))).unwrap();
        }
        for n in 110..116 {
            model(&folder.join(format!("{n:03}.zip")), 1000 + n);
        }
        for n in 0..8 {
            model(&folder.join(format!("B/new {n}.zip")), 200 + n);
        }
        std::fs::write(folder.join("B/side.png"), picture(2000)).unwrap();
        let (counts, _, rows) = crawled("moved, deleted, changed and new", false);
        assert_eq!(counts, (8, 6, 121, 15, 3));
        assert_eq!(images(&rows, "side.png"), 8, "only new and changed archives take it");

        assert_eq!(crawled("everything read again", true).0, (0, 135, 0, 0, 0));
    }

    /// A crawl stopped anywhere leaves whole records only, and the next one does the rest.
    #[test]
    fn a_stopped_crawl_is_completed_by_the_next() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("archives");
        library_of_130(&folder);
        let cfg = crawl_of(&folder, 4);
        let host = |stop_after| Recorder { pdf: Some(jpeg()), stop_after, ..Default::default() };
        // (Without what a folder's last crawl found: the counts differ.)
        let rows = |lib: &Lib| -> Vec<String> { lib.rows().into_iter().filter(|r| !r.starts_with("libraries ")).collect() };
        let whole = Lib::new();
        crawl(&whole.db, Some(&whole.store), &cfg, &host(None)).unwrap();
        let whole: HashSet<String> = rows(&whole).into_iter().collect();
        for asks in [1, 3, 20, 60, 90, 120, 180, 240, 280] {
            let lib = Lib::new();
            let stopped = crawl(&lib.db, Some(&lib.store), &cfg, &host(Some(asks))).unwrap();
            let some = rows(&lib);
            for row in &some {
                assert!(whole.contains(row), "after {asks} asks and {} archives: {row}", stopped.new);
            }
            let rest = crawl(&lib.db, Some(&lib.store), &cfg, &host(None)).unwrap();
            assert_eq!(stopped.new + rest.new, 130, "after {asks} asks");
            assert_eq!(rows(&lib).into_iter().collect::<HashSet<_>>(), whole, "after {asks} asks");
        }
    }

    /// A reader that crashes on an archive ends the crawl with its message; it does not hang, and
    /// what was recorded stays usable.
    #[test]
    fn a_crash_in_a_worker_ends_the_crawl() {
        struct Crashes;
        impl Host for Crashes {
            fn pdf_thumbnail(&self, _: &[u8]) -> Option<Vec<u8>> {
                panic!("a bad PDF")
            }
            fn embed(&self, _: &[Vec<u8>]) -> Option<Vec<Option<Vec<u8>>>> {
                None
            }
            fn emit(&self, _: Event) {}
            fn should_stop(&self) -> bool {
                false
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("archives");
        for n in 1..=130 {
            // Number 70, in the second batch, has a PDF.
            model(&folder.join(format!("{n:03}.zip")), if n == 70 { 70 } else { 10 * n + 1 });
        }
        for workers in [1, 4] {
            let (lib, cfg) = (Lib::new(), crawl_of(&folder, workers));
            let crashed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| crawl(&lib.db, Some(&lib.store), &cfg, &Crashes)));
            assert_eq!(crashed.unwrap_err().downcast_ref::<&str>(), Some(&"a bad PDF"));
            assert_eq!(records(&lib.db).len(), 50, "the batch before is recorded");
            assert_eq!(crawl(&lib.db, Some(&lib.store), &cfg, &Recorder::default()).unwrap().new, 80);
        }
    }

    /// The pictures beside archives are read once, and forgotten when the crawl has left their folder.
    #[test]
    fn pictures_beside_archives_are_kept_while_needed() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("archives");
        for (n, sub) in ["", "A", "A/deep", "B"].into_iter().enumerate() {
            model(&folder.join(sub).join("m.zip"), n);
            std::fs::write(folder.join(sub).join("cover.png"), picture(n)).unwrap();
        }
        let (cfg, host) = (crawl_of(&folder, 2), Recorder::default());
        let scout = Scout {
            cfg: &cfg,
            host: &host,
            patterns: Arc::new(PresupportPatterns::new::<&str>(None).unwrap()),
            checks: Checks::default(),
            from_sidecar: HashSet::new(),
            missing: HashSet::new(),
            marks: HashMap::new(),
            outside: Arc::default(),
            beside: Mutex::default(),
            times: WorkerTimes::default(),
        };
        let at = |sub: &str| crate::winpath::native(&folder.join(sub).to_string_lossy()).trim_end_matches(crate::winpath::SEP).to_string();
        let paths = ["A/deep", "A", "B"].map(|sub| crate::winpath::join(&at(sub), "m.zip"));
        let kept = || {
            let mut dirs: Vec<String> = scout.beside().keys().cloned().collect();
            dirs.sort();
            dirs
        };
        ahead::with_queue(&ahead::workers(2).unwrap(), |queue| {
            for (n, path) in paths.iter().enumerate() {
                let scout = &scout;
                assert!(queue.last(move |queue| scout.look(path, n, None, queue)).wait().unwrap().prepared.is_some());
            }
            assert_eq!(kept(), [at(""), at("A"), at("A/deep"), at("B")]);
            let first = folders_up(&paths[0], cfg.root());
            assert_eq!(first, [at("A/deep"), at("A"), at("")]);
            for dir in &first {
                let images = scout.take_beside(dir, 0, queue);
                assert_eq!(images.len(), 1, "{dir}");
                assert!(images[0].1.is_some() && images[0].2.is_some());
            }
            scout.leave_folders(0, &first);
            assert_eq!(kept().len(), 4, "B was asked for by a later archive");
            scout.leave_folders(2, &folders_up(&paths[2], cfg.root()));
            assert_eq!(kept(), [at(""), at("B")]);
        });
    }

    #[test]
    fn the_log_says_where_the_time_went() {
        let s = Duration::from_secs;
        let quick = Times { listing: Duration::from_millis(420), archives: Duration::from_millis(880), ..Times::default() };
        assert_eq!(quick.line(Duration::from_millis(1310)), "Took 1.3 s: 0.4 s listing, 0.9 s on the archives.");
        let first = Times { listing: s(4), archives: s(700), waiting: s(658), sidecars: s(21), workers: 16, reading: s(6832), pictures: s(3360) };
        assert_eq!(
            first.line(s(725)),
            "Took 12 min 5 s: 4.0 s listing, 11 min 40 s on the archives, 21 s on METADATA.7z files. The 16 workers spent 61% of \
             that time reading and unpacking files and 30% making thumbnails; the database took 6% of it."
        );
        let one = Times { archives: s(10), waiting: s(10), workers: 1, reading: s(5), ..Times::default() };
        assert!(one.line(s(10)).contains("The 1 worker spent 50% "), "{}", one.line(s(10)));
        assert_eq!([s(9), s(10), s(59), s(60), s(3599), s(7800)].map(duration), ["9.0 s", "10 s", "59 s", "1 min 0 s", "59 min 59 s", "2 h 10 min"]);
        assert_eq!(duration(Duration::from_millis(9960)), "10 s");
    }

    #[test]
    fn log_lines_name_the_archive() {
        assert_eq!(rel_name(r"D:\STL\Studio\2020\Dragon.zip", r"D:\STL"), "Studio/2020/Dragon.zip");
        assert_eq!(rel_name(r"E:\other\Dragon.zip", r"D:\STL"), "Dragon.zip");
        assert_eq!(result_line(3, 40, "new", "Studio/Dragon.zip", 4, 1), "[3/40] new: Studio/Dragon.zip (4 thumbnails, 1 folder image)");
        assert_eq!(result_line(4, 40, "updated", "Knight.zip", 1, 0), "[4/40] updated: Knight.zip (1 thumbnail)");
    }

    #[test]
    fn listing_and_ordering() {
        let dir = tempfile::tempdir().unwrap();
        let root = crate::winpath::native(&dir.path().to_string_lossy());
        std::fs::create_dir_all(dir.path().join("B")).unwrap();
        std::fs::create_dir_all(dir.path().join("D.7z")).unwrap();
        for f in ["a.ZIP", "B/c.7z", "b.rar", "METADATA.7z", "x.txt", "B/METADATA.7z", "D.7z/e.zip"] {
            std::fs::write(dir.path().join(f), b"x").unwrap();
        }
        let names = |v: Vec<String>| v.iter().map(|p| p[root.len() + 1..].to_string()).collect::<Vec<_>>();
        // Python sorts Windows paths by lowercased components: "b" < "b.rar".
        // The folder `D.7z` is entered, not listed.
        let sep = crate::winpath::SEP;
        assert_eq!(names(list_archives(&root, true, &[])), ["a.ZIP", &format!("B{sep}c.7z"), "b.rar", &format!("D.7z{sep}e.zip")]);
        assert_eq!(names(list_archives(&root, false, &[])), ["a.ZIP", "b.rar"]);
        assert_eq!(names(list_archives(&root, true, &[crate::winpath::join(&root, "B")])), ["a.ZIP", "b.rar", &format!("D.7z{sep}e.zip")], "an inner library");
        // The listing's sizes and times are what asking each file gives.
        for (p, stat) in list_archives_stat(&root, true, &[]).files {
            assert_eq!(stat, db::stat(&p), "{p}");
        }
        let stl = stl_dict(
            [("a.stl", Some(1)), ("x.png", Some(2)), ("a.stl", Some(3)), ("b.OBJ", None), ("plate.3MF", Some(4)), ("plate.gcode", Some(5))]
                .into_iter()
                .map(|(n, s)| (n.to_string(), s)),
        );
        assert_eq!(stl, [("a.stl".to_string(), Some(3)), ("b.OBJ".to_string(), None), ("plate.3MF".to_string(), Some(4))]);
        assert_eq!(rel_path(r"F:\STL\a\b.zip", r"f:\stl"), "/a/b.zip");
        assert_eq!(rel_path(r"G:\x.zip", r"f:\stl"), r"G:\x.zip");
    }
}
