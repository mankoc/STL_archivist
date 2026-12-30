//! `METADATA.7z` sidecars: `metadata.json` and thumbnails, written beside the
//! archives of a folder and read back by a crawl of it. An import refuses
//! ([`SidecarError::Unsupported`]) a sidecar it cannot read in full, before
//! writing anything.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::BuildHasher;
use std::io::{BufWriter, Cursor};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::writes::{lookup, py_strip, subcollection, tag, utc_now_text};
use super::libraries::{self, Roots};
use super::pool::Pool;
use crate::ahead;
use crate::thumbstore::ThumbStore;
use crate::winpath::WinPath;

/// The name of the sidecar in an archive's folder.
pub const METADATA_FILENAME: &str = "METADATA.7z";
const JSON_MEMBER: &str = "metadata.json";
const THUMBS_DIR: &str = "thumbnails";
const SCHEMA_VERSION: i64 = 1;

/// Why a sidecar could not be written or read.
#[derive(Debug)]
pub enum SidecarError {
    Db(rusqlite::Error),
    /// Input that cannot be taken (nothing was written).
    Unsupported(String),
    /// Writing the sidecar file failed.
    Io(String),
    Store(String),
}

impl std::fmt::Display for SidecarError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SidecarError::Db(e) => write!(f, "database: {e}"),
            SidecarError::Unsupported(m) => write!(f, "unsupported: {m}"),
            SidecarError::Io(m) => write!(f, "{m}"),
            SidecarError::Store(m) => write!(f, "thumbnail store: {m}"),
        }
    }
}

impl From<rusqlite::Error> for SidecarError {
    fn from(e: rusqlite::Error) -> Self {
        SidecarError::Db(e)
    }
}

type SResult<T> = Result<T, SidecarError>;

fn unsupported<T>(m: impl Into<String>) -> SResult<T> {
    Err(SidecarError::Unsupported(m.into()))
}

fn value_json(v: Value) -> SResult<Json> {
    Ok(match v {
        Value::Null => Json::Null,
        Value::Integer(i) => i.into(),
        Value::Real(f) => f.into(),
        Value::Text(s) => s.into(),
        Value::Blob(_) => return unsupported("a blob value in a model column"),
    })
}

/// `str(Path(folder))` lowercased, for Windows path equality.
fn normcase(p: &str) -> String {
    WinPath::new(p).as_posix().to_lowercase()
}

use crate::winpath::join;

/// `metadata.json`.
#[derive(Serialize)]
struct SidecarFile {
    version: i64,
    generated_at: String,
    models: Vec<SidecarModel>,
    pattern: Json,
    /// The pattern of this folder, when it is a sub-folder with one of its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    folder_pattern: Option<String>,
}

#[derive(Serialize)]
struct SidecarModel {
    archive_name: String,
    archive_hash: String,
    title: Json,
    creator: Json,
    source: Json,
    release_year: Json,
    release_month: Json,
    url: Json,
    description: Json,
    sequence: Json,
    presupports: Json,
    warning: Json,
    compression_rate: Json,
    sculptor: Json,
    collection: Json,
    subcollection: Json,
    category: Json,
    release: Json,
    /// The archive's size, so a library reading the sidecar elsewhere can trust
    /// it without opening the archive while the size still matches.
    archive_size: Json,
    scales: Vec<String>,
    tags: Vec<String>,
    images: Vec<SidecarImage>,
    stl_files: Vec<SidecarStl>,
    /// Files marked as false positives of the presupport detection.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    not_presupported: Vec<String>,
    /// Files whose shape has supports, with the CRC-32 of the file looked at.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    found_supports: BTreeMap<String, u32>,
}

#[derive(Serialize)]
struct SidecarImage {
    filename: String,
    thumbnail: String,
}

#[derive(Serialize)]
struct SidecarStl {
    filename: Json,
    file_size: Json,
    archive_hash: Json,
}

struct Snapshot {
    data: SidecarFile,
    /// `(member name, image id)` of the thumbnails to embed.
    thumbs: Vec<(String, i64)>,
}

fn names(conn: &Connection, sql: &str, id: i64) -> SResult<Vec<String>> {
    let mut st = conn.prepare_cached(sql)?;
    Ok(st.query_map([id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
}

fn snapshot(conn: &Connection, folder: &str, include_thumbnails: bool) -> SResult<Option<Snapshot>> {
    // The folder's archives: in the deepest library holding it, at its relative folder.
    let roots = Roots::load(conn)?;
    let Some((library, rel_folder)) = roots.locate_folder(folder) else { return Ok(None) };
    let mut st = conn.prepare_cached(&format!(
        "SELECT m.id, {}, m.archive_hash, m.title, m.creator, m.source, m.release_year, m.release_month, \
         m.url, m.description, m.sequence, m.presupports, m.warning, m.compression_rate, \
         scu.name, col.name, sub.name, cat.name, rel.name, m.archive_size FROM models m \
         LEFT JOIN sculptors scu ON m.sculptor_id = scu.id \
         LEFT JOIN collections col ON m.collection_id = col.id \
         LEFT JOIN subcollections sub ON m.subcollection_id = sub.id \
         LEFT JOIN categories cat ON m.category_id = cat.id \
         LEFT JOIN releases rel ON m.release_id = rel.id \
         WHERE m.library_id = ?1 AND m.rel_folder = ?2 ORDER BY m.id",
        super::schema_sql::archive_path_sql("m")
    ))?;
    let want = normcase(folder);
    let rows: Vec<Vec<Value>> = st
        .query_map(params![library, rel_folder], |r| (0..20).map(|k| r.get::<_, Value>(k)).collect())?
        .collect::<rusqlite::Result<_>>()?;
    let mut models = Vec::new();
    let mut thumbs = Vec::new();
    for row in rows {
        let mut row = row.into_iter();
        let mut next = || row.next().unwrap_or(Value::Null);
        let Value::Integer(id) = next() else { return unsupported("a model without an integer id") };
        let Value::Text(path) = next() else { return unsupported("a model without a text archive_path") };
        if normcase(&WinPath::new(&path).parent().as_posix()) != want {
            continue;
        }
        let archive_hash = match next() {
            Value::Text(s) => s,
            Value::Null => String::new(),
            _ => return unsupported("a non-text archive_hash"),
        };
        let images = if include_thumbnails { image_entries(conn, id, models.len(), &mut thumbs)? } else { Vec::new() };
        let stl_files = stl_entries(conn, id)?;
        models.push(SidecarModel {
            archive_name: WinPath::new(&path).name().to_string(),
            archive_hash,
            // In the order of the SELECT.
            title: value_json(next())?,
            creator: value_json(next())?,
            source: value_json(next())?,
            release_year: value_json(next())?,
            release_month: value_json(next())?,
            url: value_json(next())?,
            description: value_json(next())?,
            sequence: value_json(next())?,
            presupports: value_json(next())?,
            warning: value_json(next())?,
            compression_rate: value_json(next())?,
            sculptor: value_json(next())?,
            collection: value_json(next())?,
            subcollection: value_json(next())?,
            category: value_json(next())?,
            release: value_json(next())?,
            archive_size: value_json(next())?,
            scales: names(conn, "SELECT s.name FROM model_scales k JOIN scales s ON s.id = k.scale_id WHERE k.model_id = ?1 ORDER BY s.id", id)?,
            tags: names(conn, "SELECT t.name FROM model_tags k JOIN tags t ON t.id = k.tag_id WHERE k.model_id = ?1 ORDER BY t.id", id)?,
            images,
            stl_files,
            not_presupported: names(conn, "SELECT name FROM not_presupported WHERE model_id = ?1 ORDER BY name", id)?,
            found_supports: super::supports::marks(conn, id)?.found.into_iter().collect(),
        });
    }
    if models.is_empty() {
        return Ok(None);
    }
    let (pattern, folder_pattern) = folder_patterns(conn, &roots, folder)?;
    let data = SidecarFile {
        version: SCHEMA_VERSION,
        generated_at: format!("{}+00:00", utc_now_text().replacen(' ', "T", 1)),
        models,
        pattern: value_json(pattern.unwrap_or(Value::Null))?,
        folder_pattern,
    };
    Ok(Some(Snapshot { data, thumbs }))
}

/// The thumbnailed images of model `model_id`, the `m_idx`-th of the sidecar, in
/// the model's order; their `(member, image id)` go to `thumbs` for embedding.
fn image_entries(conn: &Connection, model_id: i64, m_idx: usize, thumbs: &mut Vec<(String, i64)>) -> SResult<Vec<SidecarImage>> {
    let mut st = conn.prepare_cached(&format!("SELECT id, filename, thumbnail_path FROM images WHERE model_id = ?1 ORDER BY {}", super::schema_sql::IMAGE_ORDER))?;
    let imgs: Vec<(i64, Option<String>, Option<String>)> =
        st.query_map([model_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<_>>()?;
    let mut images = Vec::new();
    for (i_idx, (image_id, filename, thumb)) in imgs.into_iter().enumerate() {
        if thumb.is_none_or(|t| t.is_empty()) {
            continue;
        }
        let member = format!("{THUMBS_DIR}/{m_idx}_{i_idx}.jpg");
        images.push(SidecarImage { filename: filename.unwrap_or_default(), thumbnail: member.clone() });
        thumbs.push((member, image_id));
    }
    Ok(images)
}

/// Model `model_id`'s STL file list, by file name.
fn stl_entries(conn: &Connection, model_id: i64) -> SResult<Vec<SidecarStl>> {
    let mut st = conn.prepare_cached("SELECT filename, file_size, archive_hash FROM stl_files WHERE model_id = ?1 ORDER BY filename")?;
    let files: Vec<(Value, Value, Value)> =
        st.query_map([model_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<_>>()?;
    files
        .into_iter()
        .map(|(f, s, h)| Ok(SidecarStl { filename: value_json(f)?, file_size: value_json(s)?, archive_hash: value_json(h)? }))
        .collect()
}

/// The pattern of the library `folder` is the root of (none for other folders), and
/// the pattern of `folder` itself when it is a sub-folder with one of its own.
fn folder_patterns(conn: &Connection, roots: &Roots, folder: &str) -> SResult<(Option<Value>, Option<String>)> {
    let pattern: Option<Value> = match roots.locate_root(folder) {
        Some(id) => conn.query_row("SELECT pattern FROM libraries WHERE id = ?1", [id], |r| r.get(0)).optional()?,
        None => None,
    };
    let folder_pattern = match roots.locate_folder(folder) {
        Some((id, rel)) if !rel.is_empty() => conn
            .query_row("SELECT pattern FROM folder_patterns WHERE library_id = ?1 AND rel_folder = ?2", params![id, rel], |r| r.get(0))
            .optional()?,
        _ => None,
    };
    Ok((pattern, folder_pattern))
}

/// The turn of an export of `folder`, held until it is written. A crawl's and the after-edit
/// exporter's can meet in the same folder: both wrote `METADATA.7z.tmp` at once, and the one
/// renamed last could hold the older records. In turn, the export that reads the records last
/// writes last. (Now and then two folders share a turn.)
fn turn(folder: &str) -> MutexGuard<'static, ()> {
    static TURNS: [Mutex<()>; 64] = [const { Mutex::new(()) }; 64];
    static HASHER: std::sync::LazyLock<std::hash::RandomState> = std::sync::LazyLock::new(std::hash::RandomState::new);
    let n = HASHER.hash_one(normcase(folder)) as usize % TURNS.len();
    TURNS[n].lock().unwrap_or_else(|e| e.into_inner())
}

/// What an [`export`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exported {
    /// Nothing: there is no such folder (any more).
    NoFolder,
    /// Nothing: the folder has no records.
    NoRecords,
    /// Nothing: the sidecar has this content already.
    Unchanged,
    Written,
}

/// Bring `folder/METADATA.7z` up to date with the records of the archives directly in `folder`.
/// It is written only when its content changes. A write failure is [`SidecarError::Io`].
pub fn export(conn: &Connection, store: Option<&ThumbStore>, folder: &str, include_thumbnails: bool) -> SResult<Exported> {
    if include_thumbnails && store.is_none() {
        return unsupported("thumbnails requested without a native thumbnail store");
    }
    if !Path::new(folder).is_dir() {
        return Ok(Exported::NoFolder);
    }
    let _turn = turn(folder);
    let Some(mut snap) = snapshot(conn, folder, include_thumbnails)? else { return Ok(Exported::NoRecords) };
    let picture = |id: i64| -> SResult<Option<Vec<u8>>> {
        let Some(store) = store else { return Ok(None) };
        let found = store.get_many(&[id as u64]).map_err(|e| SidecarError::Store(e.to_string()))?;
        Ok(found.into_iter().map(|(_, bytes)| bytes).find(|b| !b.is_empty()))
    };
    let dest = PathBuf::from(join(folder, METADATA_FILENAME));
    let json = |data: &SidecarFile| serde_json::to_vec_pretty(data).expect("the sidecar serialises");
    if let Some((date, old)) = with_pictures(&dest, &snap.thumbs, picture)? {
        // The same but for its date?
        let now = std::mem::replace(&mut snap.data.generated_at, date);
        if json(&snap.data) == old {
            return Ok(Exported::Unchanged);
        }
        snap.data.generated_at = now;
    }
    let tmp = PathBuf::from(format!("{}.tmp", dest.display()));
    let written = write_archive(&tmp, json(&snap.data), &snap.thumbs, picture)
        .and_then(|()| std::fs::rename(&tmp, &dest).map_err(|e| SidecarError::Io(e.to_string())));
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(SidecarError::Io(format!("Failed to write {}: {e}", dest.display())));
    }
    Ok(Exported::Written)
}

/// The most exports at once: as many as a pool keeps connections.
const MAX_EXPORTS: usize = 8;

/// [`export`] of every one of `folders`, up to `workers` at once: most of an export is waiting,
/// for the disk or the network, and for a virus scanner to look into the new archive. What came of
/// each goes to `each`, in order, until that says to stop.
pub fn export_all(
    db: &Pool,
    store: Option<&ThumbStore>,
    folders: &[String],
    include_thumbnails: bool,
    workers: usize,
    mut each: impl FnMut(&str, SResult<Exported>) -> ControlFlow<()>,
) -> std::io::Result<()> {
    let threads = ahead::workers(workers.min(folders.len()).min(MAX_EXPORTS))?;
    ahead::in_order(
        &threads,
        folders,
        |folder| (folder, db.get().map_err(SidecarError::from).and_then(|conn| export(&conn, store, folder, include_thumbnails))),
        |(folder, done)| Ok(each(folder, done)),
    )
}

/// The date and the `metadata.json` of the sidecar at `path`, when its other members are just
/// these thumbnails: `(member, image id)`, for those with a `picture`.
fn with_pictures(path: &Path, thumbs: &[(String, i64)], picture: impl Fn(i64) -> SResult<Option<Vec<u8>>>) -> SResult<Option<(String, Vec<u8>)>> {
    #[derive(Deserialize)]
    struct Dated {
        generated_at: String,
    }
    let Ok(members) = crate::archive::list_members(path) else { return Ok(None) };
    let mut listed: HashMap<&str, (Option<u64>, u32)> = members.iter().map(|m| (m.name.as_str(), (m.size, m.crc))).collect();
    if !listed.remove(JSON_MEMBER).is_some_and(|(size, _)| size.is_some_and(|size| size <= MAX_JSON_BYTES)) {
        return Ok(None);
    }
    for (member, id) in thumbs {
        if let Some(bytes) = picture(*id)?
            && listed.remove(member.as_str()) != Some((Some(bytes.len() as u64), crc32fast::hash(&bytes)))
        {
            return Ok(None);
        }
    }
    if !listed.is_empty() {
        return Ok(None);
    }
    let json = crate::archive::read_members(path, &[JSON_MEMBER.to_string()]).ok().and_then(|mut read| read.pop());
    Ok(json.and_then(|(_, json)| Some((serde_json::from_slice::<Dated>(&json).ok()?.generated_at, json))))
}

/// Write a sidecar: `metadata.json` and the thumbnails (`(member, image id)`) with a `picture`,
/// one at a time: they are not all in memory at once.
fn write_archive(path: &Path, json: Vec<u8>, thumbs: &[(String, i64)], picture: impl Fn(i64) -> SResult<Option<Vec<u8>>>) -> SResult<()> {
    use sevenz_rust2::{ArchiveEntry, ArchiveWriter, EncoderMethod, encoder_options::Lzma2Options};
    let failed = |e: sevenz_rust2::Error| SidecarError::Io(e.to_string());
    // Quickly, and with a dictionary for its size: the default (level 6, 8 MB) took most of an
    // export's time, to save a few KB beside the pictures.
    let mut quick = Lzma2Options::from_level(1);
    quick.set_dictionary_size(json.len().clamp(1 << 16, 1 << 20).next_power_of_two() as u32);
    let file = std::fs::File::create(path).map_err(|e| SidecarError::Io(e.to_string()))?;
    let mut w = ArchiveWriter::new(BufWriter::with_capacity(1 << 20, file)).map_err(failed)?;
    w.set_content_methods(vec![quick.into()]);
    w.push_archive_entry(ArchiveEntry::new_file(JSON_MEMBER), Some(Cursor::new(json))).map_err(failed)?;
    // JPEG thumbnails do not compress: store them, as LZMA2 only costs time.
    w.set_content_methods(vec![EncoderMethod::COPY.into()]);
    for (member, id) in thumbs {
        if let Some(bytes) = picture(*id)? {
            w.push_archive_entry(ArchiveEntry::new_file(member), Some(Cursor::new(bytes))).map_err(failed)?;
        }
    }
    w.finish().map_err(|e| SidecarError::Io(e.to_string()))?;
    Ok(())
}

// ── import ───────────────────────────────────────────────────────────────────

/// Python truthiness of a JSON value.
fn truthy(v: &Json) -> bool {
    match v {
        Json::Null => false,
        Json::Bool(b) => *b,
        Json::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Json::String(s) => !s.is_empty(),
        Json::Array(a) => !a.is_empty(),
        Json::Object(o) => !o.is_empty(),
    }
}

fn opt_text(v: Option<&Json>, what: &str) -> SResult<Option<String>> {
    match v {
        None | Some(Json::Null) => Ok(None),
        Some(Json::String(s)) => Ok(Some(s.clone())),
        Some(_) => unsupported(format!("{what} is not text")),
    }
}

fn opt_int(v: Option<&Json>, what: &str) -> SResult<Option<i64>> {
    match v {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Number(n)) if n.is_i64() => Ok(n.as_i64()),
        Some(_) => unsupported(format!("{what} is not an integer")),
    }
}

/// `a or b` over two optional JSON values, as text.
fn or_text(a: Option<&Json>, b: Option<&Json>, what: &str) -> SResult<Option<String>> {
    match a {
        Some(v) if truthy(v) => opt_text(Some(v), what),
        _ => opt_text(b, what),
    }
}

fn list<'a>(v: Option<&'a Json>, what: &str) -> SResult<&'a [Json]> {
    match v {
        None => Ok(&[]),
        Some(Json::Array(a)) => Ok(a),
        Some(_) => unsupported(format!("{what} is not a list")),
    }
}

/// An STL file of a sidecar model: name, size, archive hash.
type StlEntry = (String, Option<i64>, Option<String>);

/// Everything one model of the sidecar needs, checked before any write.
struct Planned {
    archive_path: String,
    columns: [Option<String>; 7], // title creator source url description presupports warning
    archive_hash: String,
    /// The archive's size when the sidecar was written (none in older sidecars).
    archive_size: Option<i64>,
    release_year: Option<i64>,
    release_month: Option<i64>,
    sequence: Option<i64>,
    compression_rate: Option<Json>,
    sculptor: Option<String>,
    collection: Option<String>,
    subcollection: Option<String>,
    category: Option<String>,
    release: Option<String>,
    scales: Vec<String>,
    tags: Vec<String>,
    images: Vec<(Option<String>, Vec<u8>)>,
    stl_files: Vec<StlEntry>,
    not_presupported: Vec<String>,
    found_supports: Vec<(String, u32)>,
}

fn plan_model(m: &serde_json::Map<String, Json>, path: String, thumbs: &HashMap<String, Vec<u8>>) -> SResult<Planned> {
    let text = |k: &str| opt_text(m.get(k), k);
    let archive_hash = match m.get("archive_hash") {
        None => String::new(),
        Some(Json::String(s)) => s.clone(),
        Some(_) => return unsupported("archive_hash is not text"),
    };
    let compression_rate = match m.get("compression_rate") {
        None | Some(Json::Null) => None,
        Some(v @ Json::Number(_)) => Some(v.clone()),
        Some(_) => return unsupported("compression_rate is not a number"),
    };
    let truthy_text = |k: &str| -> SResult<Option<String>> {
        match m.get(k) {
            Some(v) if truthy(v) => opt_text(Some(v), k),
            _ => Ok(None),
        }
    };
    let collection = or_text(m.get("collection"), m.get("category"), "collection")?.filter(|s| !s.is_empty());
    let subcollection = or_text(m.get("subcollection"), m.get("subcategory"), "subcollection")?.filter(|s| !s.is_empty());
    let category = if m.contains_key("collection") { truthy_text("category")? } else { None };
    // In this order, so that a sidecar with several faults is refused for the same one.
    let scales = plan_scales(m)?;
    let tags = plan_tags(m)?;
    let images = plan_images(m, thumbs)?;
    let stl_files = plan_stl_files(m)?;
    Ok(Planned {
        archive_path: path,
        columns: [
            text("title")?,
            or_text(m.get("creator"), m.get("author"), "creator")?,
            text("source")?,
            text("url")?,
            text("description")?,
            text("presupports")?,
            text("warning")?,
        ],
        archive_hash,
        archive_size: opt_int(m.get("archive_size"), "archive_size")?,
        release_year: opt_int(m.get("release_year"), "release_year")?,
        release_month: opt_int(m.get("release_month"), "release_month")?,
        sequence: opt_int(m.get("sequence"), "sequence")?,
        compression_rate,
        sculptor: truthy_text("sculptor")?,
        collection,
        subcollection,
        category,
        release: truthy_text("release")?,
        scales,
        tags,
        images,
        stl_files,
        not_presupported: list(m.get("not_presupported"), "not_presupported")?.iter().filter_map(|v| v.as_str().map(str::to_string)).collect(),
        found_supports: match m.get("found_supports") {
            Some(Json::Object(found)) => found.iter().filter_map(|(name, crc)| Some((name.clone(), u32::try_from(crc.as_u64()?).ok()?))).collect(),
            _ => Vec::new(),
        },
    })
}

/// A model's scales: the `scales` list (empty entries dropped), or an older sidecar's single `scale`.
fn plan_scales(m: &serde_json::Map<String, Json>) -> SResult<Vec<String>> {
    match m.get("scales") {
        None | Some(Json::Null) => match m.get("scale") {
            Some(v) if truthy(v) => Ok(vec![opt_text(Some(v), "scale")?.unwrap_or_default()]),
            _ => Ok(Vec::new()),
        },
        Some(Json::Array(a)) => a.iter().filter(|v| truthy(v)).map(|v| opt_text(Some(v), "scale").map(Option::unwrap_or_default)).collect(),
        Some(v) if !truthy(v) => Ok(Vec::new()),
        Some(_) => unsupported("scales is not a list"),
    }
}

/// A model's tags, blank ones dropped.
fn plan_tags(m: &serde_json::Map<String, Json>) -> SResult<Vec<String>> {
    match m.get("tags") {
        None => Ok(Vec::new()),
        Some(Json::Array(a)) => Ok(a
            .iter()
            .map(|v| match v {
                Json::String(s) => Ok(s.clone()),
                _ => unsupported("a tag is not text"),
            })
            .collect::<SResult<Vec<_>>>()?
            .into_iter()
            .filter(|t| !py_strip(t).is_empty())
            .collect()),
        Some(_) => unsupported("tags is not a list"),
    }
}

/// A model's images whose thumbnail the sidecar holds: `(file name, thumbnail bytes)`.
fn plan_images(m: &serde_json::Map<String, Json>, thumbs: &HashMap<String, Vec<u8>>) -> SResult<Vec<(Option<String>, Vec<u8>)>> {
    let mut images = Vec::new();
    for img in list(m.get("images"), "images")? {
        let Json::Object(img) = img else { return unsupported("an image entry is not an object") };
        let key = match img.get("thumbnail") {
            None => String::new(),
            Some(Json::String(s)) => s.clone(),
            Some(Json::Array(_) | Json::Object(_)) => return unsupported("an unhashable thumbnail key"),
            Some(_) => continue, // never a key of the thumbnail map
        };
        let Some(raw) = thumbs.get(&key).filter(|b| !b.is_empty()) else { continue };
        let filename = match img.get("filename") {
            None => Some(String::new()),
            v => opt_text(v, "image filename")?,
        };
        images.push((filename, raw.clone()));
    }
    Ok(images)
}

/// A model's STL file list `(name, size, archive hash)`; a name listed twice is refused.
fn plan_stl_files(m: &serde_json::Map<String, Json>) -> SResult<Vec<StlEntry>> {
    let mut stl_files = Vec::new();
    let mut seen = HashSet::new();
    for sf in list(m.get("stl_files"), "stl_files")? {
        let Json::Object(sf) = sf else { return unsupported("an stl_files entry is not an object") };
        let Some(fname) = sf.get("filename").filter(|v| truthy(v)) else { continue };
        let Json::String(fname) = fname else { return unsupported("an STL file name is not text") };
        if !seen.insert(fname.clone()) {
            return unsupported("an STL file listed twice");
        }
        stl_files.push((fname.clone(), opt_int(sf.get("file_size"), "file_size")?, opt_text(sf.get("archive_hash"), "stl archive_hash")?));
    }
    Ok(stl_files)
}

/// The most a sidecar's `metadata.json` may hold.
const MAX_JSON_BYTES: u64 = 16 << 20;

/// The most a member of a sidecar may hold: `metadata.json`, a thumbnail (an
/// image a crawl would read), `None` for others, which are not read.
fn member_limit(name: &str) -> Option<u64> {
    if name == JSON_MEMBER {
        Some(MAX_JSON_BYTES)
    } else if name.starts_with("thumbnails/") && !name[THUMBS_DIR.len() + 1..].contains(['/', '\\']) && name.len() > THUMBS_DIR.len() + 1 {
        Some(crate::crawler::SIZE_LIMIT_IMAGE)
    } else {
        None
    }
}

/// The `metadata.json` of a sidecar, and `with_thumbnails` those, as `_read_metadata_7z`
/// extracts them. Sidecars come with folders from anywhere: one with a member larger than
/// its limit ([`member_limit`], by the catalog) is refused, and its other members
/// are not read.
fn read_sidecar(path: &Path, with_thumbnails: bool) -> SResult<(Json, HashMap<String, Vec<u8>>)> {
    let members = crate::archive::list_members(path).map_err(|e| SidecarError::Unsupported(format!("reading {}: {e}", path.display())))?;
    let mut names = Vec::new();
    for m in members.iter().filter(|m| !m.name.ends_with('/')) {
        let n = &m.name;
        let lower = n.to_lowercase();
        let Some(limit) = member_limit(n) else {
            if lower == JSON_MEMBER || lower.starts_with(THUMBS_DIR) || n.contains('\\') {
                return unsupported(format!("member name {n:?} differs from what this port extracts"));
            }
            continue;
        };
        if m.size.unwrap_or(0) > limit {
            return unsupported(format!("{n} is larger than {} MB", limit >> 20));
        }
        if with_thumbnails || n == JSON_MEMBER {
            names.push(n.clone());
        }
    }
    let data = crate::archive::read_members(path, &names).map_err(|e| SidecarError::Unsupported(format!("reading {}: {e}", path.display())))?;
    let mut json = None;
    let mut thumbs = HashMap::new();
    for (name, bytes) in data {
        if member_limit(&name).is_none_or(|limit| bytes.len() as u64 > limit) {
            return unsupported(format!("{name} is larger than its catalog says"));
        }
        if name == JSON_MEMBER {
            json = Some(bytes);
        } else if let Some(rest) = name.strip_prefix("thumbnails/") {
            thumbs.insert(format!("{THUMBS_DIR}/{rest}"), bytes);
        }
    }
    let Some(json) = json else { return unsupported("metadata.json not found") };
    let text = std::str::from_utf8(json.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&json))
        .map_err(|_| SidecarError::Unsupported("metadata.json is not UTF-8".into()))?;
    let value = serde_json::from_str(text).map_err(|e| SidecarError::Unsupported(format!("metadata.json: {e}")))?;
    Ok((value, thumbs))
}

/// The archive names a sidecar lists (its models' `archive_name`), for cleaning
/// up sidecars whose archives are gone.
pub fn listed_archives(path: &Path) -> SResult<Vec<String>> {
    let (data, _) = read_sidecar(path, false)?;
    let models = match &data {
        Json::Object(d) => list(d.get("models"), "models")?,
        _ => return unsupported("metadata.json is not an object"),
    };
    Ok(models
        .iter()
        .filter_map(|m| m.get("archive_name").and_then(Json::as_str))
        .filter(|n| !n.is_empty() && !n.contains(['/', '\\', ':']) && *n != "." && *n != "..")
        .map(str::to_string)
        .collect())
}

/// A folder's sidecar, read for [`import`].
pub struct Sidecar {
    data: Json,
    thumbs: HashMap<String, Vec<u8>>,
}

/// Read `folder`'s sidecar. This decompresses all its thumbnails, so it comes
/// before the transaction of [`import`]: edits wait for that one.
pub fn read(folder: &str) -> SResult<Sidecar> {
    let (data, thumbs) = read_sidecar(&PathBuf::from(join(folder, METADATA_FILENAME)), true)?;
    Ok(Sidecar { data, thumbs })
}

/// Insert the sidecar's records whose archive exists
/// and is not in the database yet; returns their archive paths. Thumbnails are
/// written to `store` in one transaction.
pub fn import(tx: &Transaction, store: &ThumbStore, folder: &str, sidecar: Sidecar) -> SResult<Vec<String>> {
    let Sidecar { data, thumbs } = sidecar;
    let Json::Object(data) = data else { return unsupported("metadata.json is not an object") };
    let version_ok = match data.get("version") {
        Some(Json::Number(n)) => n.as_f64() == Some(1.0),
        Some(Json::Bool(true)) => true,
        _ => false,
    };
    if !version_ok {
        return Ok(Vec::new());
    }
    let pattern = match data.get("pattern") {
        Some(v) if truthy(v) => opt_text(Some(v), "pattern")?,
        _ => None,
    };
    let folder_pattern = match data.get("folder_pattern") {
        Some(v) if truthy(v) => opt_text(Some(v), "folder_pattern")?,
        _ => None,
    };
    // Plan every model first: refusals happen before any write.
    let plans = plan_models(&data, folder, &thumbs)?;
    // A sidecar at a library's root gives that library its pattern when it has none.
    if let Some(pattern) = &pattern
        && let Some(id) = Roots::load(tx)?.locate_root(folder)
    {
        tx.execute("UPDATE libraries SET pattern = ?1 WHERE id = ?2 AND coalesce(pattern, '') = ''", params![pattern, id])?;
    }
    // An archive listed twice is inserted once: the second finds the first, as in Python.
    let mut imported = Vec::new();
    let mut thumb_writes: Vec<(i64, Vec<u8>)> = Vec::new();
    for p in plans {
        if let Some(path) = insert_model(tx, p, folder, &mut thumb_writes)? {
            imported.push(path);
        }
    }
    store_thumbnails(tx, store, &thumb_writes)?;
    if let Some(pattern) = folder_pattern
        && let Some((id, rel)) = Roots::load(tx)?.locate_folder(folder).filter(|(_, rel)| !rel.is_empty())
    {
        tx.execute("INSERT OR IGNORE INTO folder_patterns (library_id, rel_folder, pattern) VALUES (?1, ?2, ?3)", params![id, rel, pattern])?;
    }
    Ok(imported)
}

/// The sidecar's models whose archive is in `folder`, each checked ([`plan_model`]).
fn plan_models(data: &serde_json::Map<String, Json>, folder: &str, thumbs: &HashMap<String, Vec<u8>>) -> SResult<Vec<Planned>> {
    let mut plans = Vec::new();
    for m in list(data.get("models"), "models")? {
        let Json::Object(m) = m else { return unsupported("a model entry is not an object") };
        let name = match m.get("archive_name") {
            Some(v) if truthy(v) => match v {
                Json::String(s) => s.clone(),
                _ => return unsupported("archive_name is not text"),
            },
            _ => continue,
        };
        if name.contains(['/', '\\', ':']) || name == "." || name == ".." || py_strip(&name) != name {
            return unsupported(format!("archive name {name:?} is not a plain file name"));
        }
        let path = join(folder, &name);
        if !Path::new(&path).exists() {
            continue;
        }
        plans.push(plan_model(m, path, thumbs)?);
    }
    Ok(plans)
}

/// Insert one planned model with its links, images and STL files; its thumbnails go
/// to `thumb_writes` (image id, bytes). Its archive path, or `None` when the archive
/// already has a record.
fn insert_model(tx: &Transaction, p: Planned, folder: &str, thumb_writes: &mut Vec<(i64, Vec<u8>)>) -> SResult<Option<String>> {
    let (library, rel) = libraries::locate_or_create(tx, &p.archive_path, Some(folder))?;
    if tx
        .query_row("SELECT id FROM models WHERE library_id = ?1 AND rel_path = ?2 LIMIT 1", params![library, rel.as_str()], |r| {
            r.get::<_, i64>(0)
        })
        .optional()?
        .is_some()
    {
        return Ok(None);
    }
    let sculptor = p.sculptor.as_deref().map(|n| lookup(tx, "sculptors", n)).transpose()?;
    let collection = p.collection.as_deref().map(|n| lookup(tx, "collections", n)).transpose()?;
    let sub = match (p.subcollection.as_deref(), collection) {
        (Some(n), Some(cid)) => Some(subcollection(tx, n, cid)?),
        _ => None,
    };
    let category = p.category.as_deref().map(|n| lookup(tx, "categories", n)).transpose()?;
    let release = p.release.as_deref().map(|n| lookup(tx, "releases", n)).transpose()?;
    let mut scale_ids = Vec::new();
    for s in &p.scales {
        let id = lookup(tx, "scales", s)?;
        if scale_ids.contains(&id) {
            return unsupported("a scale linked twice");
        }
        scale_ids.push(id);
    }
    let mut tag_ids = Vec::new();
    for t in &p.tags {
        let id = tag(tx, t)?;
        if tag_ids.contains(&id) {
            return unsupported("a tag linked twice");
        }
        tag_ids.push(id);
    }
    let rate: Value = match &p.compression_rate {
        Some(Json::Number(n)) if n.is_i64() => Value::Integer(n.as_i64().unwrap_or(0)),
        Some(Json::Number(n)) => Value::Real(n.as_f64().unwrap_or(0.0)),
        _ => Value::Null,
    };
    let now = utc_now_text();
    let [title, creator, source, url, description, presupports, warning] = &p.columns;
    tx.execute(
        "INSERT INTO models (title, creator, source, release_year, release_month, url, description, library_id, rel_path, \
         rel_folder, archive_hash, sequence, presupports, warning, compression_rate, is_missing, to_print, \
         created_at, updated_at, sculptor_id, collection_id, subcollection_id, category_id, release_id, archive_size) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, 0, 0, ?16, ?16, ?17, ?18, ?19, ?20, ?21, ?22)",
        params![
            title, creator, source, p.release_year, p.release_month, url, description, library, rel.as_str(),
            rel.folder(), p.archive_hash, p.sequence, presupports, warning, rate, now,
            sculptor, collection, sub, category, release, p.archive_size
        ],
    )?;
    let model_id = tx.last_insert_rowid();
    for id in scale_ids {
        tx.execute("INSERT INTO model_scales (model_id, scale_id) VALUES (?1, ?2)", [model_id, id])?;
    }
    for id in tag_ids {
        tx.execute("INSERT INTO model_tags (model_id, tag_id) VALUES (?1, ?2)", [model_id, id])?;
    }
    for (filename, raw) in p.images {
        tx.execute("INSERT INTO images (model_id, filename) VALUES (?1, ?2)", params![model_id, filename])?;
        thumb_writes.push((tx.last_insert_rowid(), raw));
    }
    for (fname, size, hash) in p.stl_files {
        tx.execute(
            "INSERT INTO stl_files (model_id, filename, file_size, archive_hash) VALUES (?1, ?2, ?3, ?4)",
            params![model_id, fname, size, hash],
        )?;
    }
    super::supports::insert_dismissed(tx, model_id, &p.not_presupported)?;
    super::supports::insert_found(tx, model_id, p.found_supports.iter().map(|(name, crc)| (name.as_str(), *crc)))?;
    Ok(Some(p.archive_path))
}

/// Write the imported images' thumbnails to `store` in one transaction, and point
/// the images at them. When the store refuses, the import fails (its transaction is
/// not committed): the crawl reports it and reads the archives themselves instead.
fn store_thumbnails(tx: &Transaction, store: &ThumbStore, thumb_writes: &[(i64, Vec<u8>)]) -> SResult<()> {
    if thumb_writes.is_empty() {
        return Ok(());
    }
    let items: Vec<(u64, &[u8])> = thumb_writes.iter().map(|(id, b)| (*id as u64, b.as_slice())).collect();
    store.put_many(&items).map_err(|e| SidecarError::Store(format!("thumbnails: {e}")))?;
    for (id, _) in thumb_writes {
        tx.execute("UPDATE images SET thumbnail_path = ?1 WHERE id = ?2", params![id.to_string(), id])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{Vectors, migrate, open};

    /// A sidecar of `members` (stored) at `path`.
    fn write_sidecar(path: &Path, members: &[(&str, &[u8])]) {
        let mut w = sevenz_rust2::ArchiveWriter::create(path).unwrap();
        w.set_content_methods(vec![sevenz_rust2::EncoderMethod::COPY.into()]);
        for (name, data) in members {
            w.push_archive_entry(sevenz_rust2::ArchiveEntry::new_file(name), Some(Cursor::new(data.to_vec()))).unwrap();
        }
        w.finish().unwrap();
    }

    /// Sidecars come with folders from anywhere: a member over its limit refuses
    /// the sidecar before anything is read, and members it does not use are not read.
    #[test]
    fn sidecars_are_read_within_limits() {
        assert_eq!(member_limit("metadata.json"), Some(MAX_JSON_BYTES));
        assert_eq!(member_limit("thumbnails/a.jpg"), Some(crate::crawler::SIZE_LIMIT_IMAGE));
        assert_eq!(member_limit("thumbnails/a/b.jpg"), None);
        assert_eq!(member_limit("notes.txt"), None);

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(METADATA_FILENAME);
        let mut big = br#"{"models": []}"#.to_vec();
        big.resize(MAX_JSON_BYTES as usize + 1, b' ');
        write_sidecar(&path, &[(JSON_MEMBER, &big)]);
        match read_sidecar(&path, true) {
            Err(SidecarError::Unsupported(why)) => assert_eq!(why, "metadata.json is larger than 16 MB"),
            other => panic!("{:?}", other.map(|(j, _)| j)),
        }

        write_sidecar(&path, &[(JSON_MEMBER, br#"{"models": []}"#), ("thumbnails/m.jpg", b"jpeg"), ("extra/big.bin", &[0; 4096])]);
        let (data, thumbs) = read_sidecar(&path, true).unwrap();
        assert_eq!(data, serde_json::json!({"models": []}));
        assert_eq!(thumbs.keys().collect::<Vec<_>>(), [&format!("{THUMBS_DIR}/m.jpg")], "the other member is left alone");
        assert!(read_sidecar(&path, false).unwrap().1.is_empty());
    }

    /// A sub-folder's pattern comes back with its sidecar, unless it has one by then.
    #[test]
    fn a_sidecar_keeps_its_folders_pattern() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("models");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("a.zip"), b"x").unwrap();
        let folder_s = crate::winpath::native(&folder.to_string_lossy());
        let root = crate::winpath::native(&dir.path().to_string_lossy());
        let store = ThumbStore::open(&dir.path().join("thumbs")).unwrap();
        let library = |name: &str| {
            let path = dir.path().join(name);
            migrate(&path, &Vectors::default()).unwrap();
            let conn = open(&path).unwrap();
            conn.execute("INSERT INTO libraries (uuid, name, root) VALUES ('u1', 'lib', ?1)", [&root]).unwrap();
            conn
        };
        let src = library("src.db");
        src.execute(
            "INSERT INTO models (title, library_id, rel_path, rel_folder, archive_hash, is_missing, to_print) VALUES ('A', 1, 'models/a.zip', 'models', 'h', 0, 0)",
            [],
        )
        .unwrap();
        src.execute("INSERT INTO folder_patterns (library_id, rel_folder, pattern) VALUES (1, 'models', '{title}')", []).unwrap();
        assert_eq!(export(&src, Some(&store), &folder_s, false).unwrap(), Exported::Written);

        let pattern = |c: &Connection| -> String { c.query_row("SELECT pattern FROM folder_patterns", [], |r| r.get(0)).unwrap() };
        let mut empty = library("empty.db");
        let tx = empty.transaction().unwrap();
        import(&tx, &store, &folder_s, read(&folder_s).unwrap()).unwrap();
        tx.commit().unwrap();
        assert_eq!(pattern(&empty), "{title}");

        let mut own = library("own.db");
        own.execute("INSERT INTO folder_patterns (library_id, rel_folder, pattern) VALUES (1, 'models', 'mine')", []).unwrap();
        let tx = own.transaction().unwrap();
        import(&tx, &store, &folder_s, read(&folder_s).unwrap()).unwrap();
        tx.commit().unwrap();
        assert_eq!(pattern(&own), "mine");
    }

    #[test]
    fn export_then_import() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("models");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("a.zip"), b"x").unwrap();
        let folder_s = crate::winpath::native(&folder.to_string_lossy());
        let store = ThumbStore::open(&dir.path().join("thumbs")).unwrap();

        let src = dir.path().join("src.db");
        migrate(&src, &Vectors::default()).unwrap();
        let conn = open(&src).unwrap();
        // A library around the folder: the sidecar holds the folder's own archives.
        conn.execute("INSERT INTO libraries (uuid, name, root) VALUES ('u1', 'lib', ?1)", [crate::winpath::native(&dir.path().to_string_lossy())])
            .unwrap();
        conn.execute(
            "INSERT INTO models (title, library_id, rel_path, rel_folder, archive_hash, compression_rate, is_missing, to_print) \
             VALUES ('A', 1, 'models/a.zip', 'models', 'h', 0.5, 0, 0)",
            [],
        )
        .unwrap();
        conn.execute("INSERT INTO images (model_id, filename, thumbnail_path) VALUES (1, 'i.jpg', '1')", []).unwrap();
        store.put_many(&[(1, b"jpeg".as_slice())]).unwrap();
        assert_eq!(export(&conn, Some(&store), &folder_s, true).unwrap(), Exported::Written);

        let dst = dir.path().join("dst.db");
        migrate(&dst, &Vectors::default()).unwrap();
        let mut conn = open(&dst).unwrap();
        let tx = conn.transaction().unwrap();
        let imported = import(&tx, &store, &folder_s, read(&folder_s).unwrap()).unwrap();
        tx.commit().unwrap();
        assert_eq!(imported, [join(&folder_s, "a.zip")]);
        let (root, rel): (String, String) =
            conn.query_row("SELECT l.root, m.rel_path FROM models m JOIN libraries l ON l.id = m.library_id", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((root, rel.as_str()), (folder_s.clone(), "a.zip"), "outside every library: the folder became one");
        let (title, rate): (String, f64) =
            conn.query_row("SELECT title, compression_rate FROM models", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((title.as_str(), rate), ("A", 0.5));
        let thumb: String = conn.query_row("SELECT thumbnail_path FROM images", [], |r| r.get(0)).unwrap();
        assert_eq!(store.get_many(&[thumb.parse().unwrap()]).unwrap()[0].1, b"jpeg");
    }

    /// A model's tags, scales and STL file list travel through the sidecar.
    #[test]
    fn links_and_file_lists_survive_a_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("models");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("a.zip"), b"x").unwrap();
        let folder_s = crate::winpath::native(&folder.to_string_lossy());
        let store = ThumbStore::open(&dir.path().join("thumbs")).unwrap();

        let src = dir.path().join("src.db");
        migrate(&src, &Vectors::default()).unwrap();
        let conn = open(&src).unwrap();
        conn.execute("INSERT INTO libraries (uuid, name, root) VALUES ('u1', 'lib', ?1)", [crate::winpath::native(&dir.path().to_string_lossy())])
            .unwrap();
        conn.execute_batch(
            "INSERT INTO models (id, title, library_id, rel_path, rel_folder, archive_hash, is_missing, to_print) \
             VALUES (1, 'A', 1, 'models/a.zip', 'models', 'h', 0, 0);
             INSERT INTO tags (id, name) VALUES (1, 'dragon'), (2, 'bust');
             INSERT INTO model_tags (model_id, tag_id) VALUES (1, 1), (1, 2);
             INSERT INTO scales (id, name) VALUES (1, '32 mm');
             INSERT INTO model_scales (model_id, scale_id) VALUES (1, 1);
             INSERT INTO stl_files (model_id, filename, file_size, archive_hash) VALUES (1, 'body.stl', 100, 'h'), (1, 'base.stl', NULL, 'h');
             INSERT INTO not_presupported VALUES (1, 'body.stl');
             INSERT INTO found_supports VALUES (1, 'base.stl', 4000000000);",
        )
        .unwrap();
        assert_eq!(export(&conn, Some(&store), &folder_s, false).unwrap(), Exported::Written);

        let dst = dir.path().join("dst.db");
        migrate(&dst, &Vectors::default()).unwrap();
        let mut conn = open(&dst).unwrap();
        let tx = conn.transaction().unwrap();
        assert_eq!(import(&tx, &store, &folder_s, read(&folder_s).unwrap()).unwrap().len(), 1);
        tx.commit().unwrap();
        let texts = |sql: &str| -> Vec<String> {
            let mut st = conn.prepare(sql).unwrap();
            st.query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap()
        };
        assert_eq!(texts("SELECT t.name FROM model_tags k JOIN tags t ON t.id = k.tag_id ORDER BY t.name"), ["bust", "dragon"]);
        assert_eq!(texts("SELECT s.name FROM model_scales k JOIN scales s ON s.id = k.scale_id"), ["32 mm"]);
        assert_eq!(texts("SELECT name FROM not_presupported"), ["body.stl"]);
        assert_eq!(texts("SELECT name || ' ' || crc FROM found_supports"), ["base.stl 4000000000"]);
        let files: Vec<(String, Option<i64>, Option<String>)> = {
            let mut st = conn.prepare("SELECT filename, file_size, archive_hash FROM stl_files ORDER BY filename").unwrap();
            st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().collect::<rusqlite::Result<_>>().unwrap()
        };
        assert_eq!(files, [("base.stl".to_string(), None, Some("h".to_string())), ("body.stl".to_string(), Some(100), Some("h".to_string()))]);
    }

    /// A crawl and the after-edit exporter can write the same folder's sidecar at once.
    #[test]
    fn exports_of_one_folder_at_once_all_succeed() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("models");
        std::fs::create_dir(&folder).unwrap();
        let folder_s = crate::winpath::native(&folder.to_string_lossy());
        let store = ThumbStore::open(&dir.path().join("thumbs")).unwrap();
        let db = dir.path().join("lib.db");
        migrate(&db, &Vectors::default()).unwrap();
        let conn = open(&db).unwrap();
        conn.execute("INSERT INTO libraries (uuid, name, root) VALUES ('u1', 'lib', ?1)", [crate::winpath::native(&dir.path().to_string_lossy())])
            .unwrap();
        for i in 0..40 {
            std::fs::write(folder.join(format!("m{i}.zip")), b"x").unwrap();
            conn.execute(
                "INSERT INTO models (title, library_id, rel_path, rel_folder, archive_hash, is_missing, to_print) \
                 VALUES (?1, 1, ?2, 'models', ?1, 0, 0)",
                params![format!("model {i}"), format!("models/m{i}.zip")],
            )
            .unwrap();
            conn.execute("INSERT INTO images (model_id, filename, thumbnail_path) VALUES (?1, 'i.jpg', ?1)", [i + 1]).unwrap();
            store.put_many(&[((i + 1) as u64, vec![i as u8; 20_000].as_slice())]).unwrap();
        }
        std::thread::scope(|s| {
            for _ in 0..6 {
                s.spawn(|| {
                    let conn = open(&db).unwrap();
                    for _ in 0..3 {
                        export(&conn, Some(&store), &folder_s, true).unwrap();
                    }
                });
            }
        });
        let (data, thumbs) = read_sidecar(&folder.join(METADATA_FILENAME), true).unwrap();
        assert_eq!(data["models"].as_array().unwrap().len(), 40);
        assert_eq!(thumbs.len(), 40);
        assert!(!folder.join(format!("{METADATA_FILENAME}.tmp")).exists());
    }

    /// A sidecar is written when a record or a picture of its folder changed, and only then.
    #[test]
    fn a_sidecar_with_the_same_content_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("models");
        std::fs::create_dir(&folder).unwrap();
        let folder_s = crate::winpath::native(&folder.to_string_lossy());
        let store = ThumbStore::open(&dir.path().join("thumbs")).unwrap();
        let db = dir.path().join("lib.db");
        migrate(&db, &Vectors::default()).unwrap();
        let conn = open(&db).unwrap();
        conn.execute("INSERT INTO libraries (uuid, name, root) VALUES ('u1', 'lib', ?1)", [crate::winpath::native(&dir.path().to_string_lossy())])
            .unwrap();
        conn.execute_batch(
            "INSERT INTO models (id, title, library_id, rel_path, rel_folder, archive_hash, compression_rate, is_missing, to_print) \
             VALUES (1, 'A', 1, 'models/a.zip', 'models', 'h', 0.1234567890123, 0, 0);
             INSERT INTO images (id, model_id, filename, thumbnail_path) VALUES (1, 1, 'i.jpg', '1'), (2, 1, 'none.jpg', '2');",
        )
        .unwrap();
        store.put_many(&[(1, b"jpeg".as_slice())]).unwrap(); // the second has no picture in the store
        let path = folder.join(METADATA_FILENAME);
        let export = |pictures: bool| export(&conn, Some(&store), &folder_s, pictures).unwrap();
        let changes = |what: &str, pictures: bool| {
            assert_eq!(export(pictures), Exported::Written, "{what}");
            let written = std::fs::read(&path).unwrap();
            assert_eq!(export(pictures), Exported::Unchanged, "{what}, again");
            assert_eq!(std::fs::read(&path).unwrap(), written, "{what}: the file stays");
        };
        changes("new", true);
        conn.execute("UPDATE models SET title = 'B'", []).unwrap();
        changes("another title", true);
        conn.execute("UPDATE models SET rating = 5", []).unwrap();
        assert_eq!(export(true), Exported::Unchanged, "a rating is not in the sidecar");
        store.put_many(&[(1, b"JPEG".as_slice())]).unwrap();
        changes("another picture", true);
        store.put_many(&[(2, b"second".as_slice())]).unwrap();
        changes("one more picture", true);
        changes("without pictures", false);
        std::fs::write(&path, b"damaged").unwrap();
        changes("a damaged file", true);
        assert_eq!(super::export(&conn, Some(&store), &join(&folder_s, "none"), true).unwrap(), Exported::NoFolder);
        std::fs::create_dir(folder.join("empty")).unwrap();
        assert_eq!(super::export(&conn, Some(&store), &join(&folder_s, "empty"), true).unwrap(), Exported::NoRecords);
    }

    /// Several folders at once: each gets its own records, and the outcomes come in order.
    #[test]
    fn many_folders_are_exported_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let store = ThumbStore::open(&dir.path().join("thumbs")).unwrap();
        let db = dir.path().join("lib.db");
        migrate(&db, &Vectors::default()).unwrap();
        let root = crate::winpath::native(&dir.path().to_string_lossy());
        let conn = open(&db).unwrap();
        conn.execute("INSERT INTO libraries (uuid, name, root) VALUES ('u1', 'lib', ?1)", [&root]).unwrap();
        let folders: Vec<String> = (0..30).map(|i| join(&root, &format!("f{i}"))).collect();
        for (i, folder) in folders.iter().enumerate().filter(|(i, _)| *i != 7) {
            std::fs::create_dir(folder).unwrap();
            conn.execute(
                "INSERT INTO models (title, library_id, rel_path, rel_folder, archive_hash, is_missing, to_print) VALUES (?1, 1, ?2, ?3, 'h', 0, 0)",
                params![format!("model {i}"), format!("f{i}/a{i}.zip"), format!("f{i}")],
            )
            .unwrap();
        }
        let pool = Pool::new(&db);
        let run = |stop_after: usize| {
            let mut seen = Vec::new();
            export_all(&pool, Some(&store), &folders, true, 16, |folder, done| {
                seen.push((folder.to_string(), done.unwrap()));
                if seen.len() == stop_after { ControlFlow::Break(()) } else { ControlFlow::Continue(()) }
            })
            .unwrap();
            seen
        };
        let first = run(usize::MAX);
        assert_eq!(first.iter().map(|(f, _)| f).collect::<Vec<_>>(), folders.iter().collect::<Vec<_>>());
        for (i, (folder, done)) in first.iter().enumerate() {
            if i == 7 {
                assert_eq!(*done, Exported::NoFolder);
                continue;
            }
            assert_eq!(*done, Exported::Written);
            assert_eq!(listed_archives(&Path::new(folder).join(METADATA_FILENAME)).unwrap(), [format!("a{i}.zip")]);
        }
        assert!(run(usize::MAX).iter().enumerate().all(|(i, (_, done))| i == 7 || *done == Exported::Unchanged));
        assert_eq!(run(3).len(), 3, "until told to stop");
        assert!(export_all(&pool, Some(&store), &[], true, 16, |_, _| unreachable!()).is_ok());
    }
}
