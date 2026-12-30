//! The crawl's database phases: Phase 1 lookup, Phase 2 diff (with early move
//! matching), Phase 4 upsert and the post-crawl reconciliation of missing records.
//! The crawler computes what they store: metadata, rule results, path-pattern
//! matches, thumbnails and CLIP vectors.

#![expect(clippy::type_complexity, reason = "row tuples")]

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Mutex;

use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, Transaction, params};

use super::writes::{lookup, py_strip, relocate, subcollection_for, tag, utc_now_text};
use super::libraries::{self, Roots};
use super::{schema_sql, vectors};
use crate::relpath::{self, CASE_INSENSITIVE, RelPath, path_key};
use crate::thumbstore::ThumbStore;
use crate::winpath::WinPath;

/// The warning line of an archive no reader could open.
pub const WARNING_UNREADABLE: &str = "Unreadable archive";
/// The warning line of an archive hardly smaller than its files.
pub const WARNING_LOW_COMPRESSION: &str = "Archive with low compression rate";

type Result<T> = rusqlite::Result<T>;

/// `[[library id, relative path, path], …]` for the given absolute paths that
/// lie in a library, for `json_each` (see [`LOCATED`]).
pub(crate) fn located_json(conn: &Connection, paths: &[String]) -> Result<String> {
    let roots = Roots::load(conn)?;
    let v: Vec<serde_json::Value> =
        paths.iter().filter_map(|p| roots.locate(p).map(|(id, r)| serde_json::json!([id, r.as_str(), p]))).collect();
    Ok(serde_json::Value::Array(v).to_string())
}

/// The models at [`located_json`]'s paths (`?1`); `j.value->>2` is the path asked for.
pub(crate) const LOCATED: &str = "json_each(?1) j JOIN models ON models.library_id = j.value->>0 AND models.rel_path = j.value->>1";

/// `(size, mtime_ns)` of a file, as `int(st.st_size)`, `int(st.st_mtime_ns)`.
pub fn stat(path: &str) -> Option<(i64, i64)> {
    stat_of(&std::fs::metadata(path).ok()?)
}

/// [`stat`] from metadata already at hand (a directory listing's).
pub fn stat_of(md: &std::fs::Metadata) -> Option<(i64, i64)> {
    let mtime = md.modified().ok()?;
    let ns = match mtime.duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => d.as_nanos() as i64,
        Err(e) => -(e.duration().as_nanos() as i64),
    };
    Some((md.len() as i64, ns))
}

/// Whether a file now `size` bytes, modified at `mtime`, is still the archive a
/// record stored with `stored_size` and `stored_mtime`, without opening it: the
/// same size and time, or with `size_only` the same size (for file systems or
/// tools that change times without changing files).
pub fn unchanged(stored_size: Option<i64>, stored_mtime: Option<i64>, (size, mtime): (i64, i64), size_only: bool) -> bool {
    stored_size == Some(size) && (size_only || stored_mtime == Some(mtime))
}

// ── Phase 1 ──────────────────────────────────────────────────────────────────

/// `{archive path: (archive_hash, archive_size, archive_mtime_ns)}` of the given paths.
pub fn existing(conn: &Connection, paths: &[String]) -> Result<Vec<(String, String, Option<i64>, Option<i64>)>> {
    let mut st = conn.prepare(&format!("SELECT j.value->>2, archive_hash, archive_size, archive_mtime_ns FROM {LOCATED}"))?;
    st.query_map([located_json(conn, paths)?], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect()
}

// ── Phase 2 ──────────────────────────────────────────────────────────────────

/// What a batch of listed archives means for the records.
#[derive(Debug, Default)]
pub struct Diff {
    pub to_extract: Vec<String>,
    pub stl_backfill: Vec<String>,
    /// `archive_path → model id`, including early-moved records.
    pub existing: Vec<(String, i64)>,
    /// Paths whose hash is a fallback fingerprint (unreadable archive).
    pub unreadable: Vec<String>,
    /// `(hash, model id, new path)` of the missing records relocated here.
    pub moved: Vec<(String, i64, String)>,
    /// Move-candidate hashes used up (relocated or not).
    pub consumed: Vec<String>,
}

/// `current` with the warning line `text`, unless it has it already.
pub(crate) fn append_warning(current: Option<String>, text: &str) -> String {
    match current {
        Some(w) if !w.is_empty() => if w.contains(text) { w } else { format!("{w}\n{text}") },
        _ => text.to_string(),
    }
}

fn set_stat(tx: &Transaction, id: i64, path: &str) -> Result<()> {
    if let Some((size, mtime)) = stat(path) {
        tx.execute(
            "UPDATE models SET archive_size = ?2, archive_mtime_ns = ?3, updated_at = ?4 \
             WHERE id = ?1 AND (archive_size IS NOT ?2 OR archive_mtime_ns IS NOT ?3)",
            params![id, size, mtime, utc_now_text()],
        )?;
    }
    Ok(())
}

/// Phase 2 for one batch: `batch` is `(path, hash)` in crawl order; `read`: the
/// paths whose catalog phase 1 read (their stored hash was not reused);
/// `trusted`: those taken as their sidecar describes them (not opened);
/// `candidates` maps content hashes to missing record ids (`moves.index_by_hash`).
pub fn diff(
    tx: &Transaction,
    batch: &[(String, String)],
    force: bool,
    read: &HashSet<String>,
    trusted: &HashSet<String>,
    candidates: &HashMap<String, i64>,
) -> Result<Diff> {
    let paths: Vec<String> = batch.iter().map(|(p, _)| p.clone()).collect();
    let mut st = tx.prepare(&format!(
        "SELECT j.value->>2, models.id, archive_hash, warning, stl_list_hash, \
         EXISTS (SELECT 1 FROM stl_files f WHERE f.model_id = models.id) FROM {LOCATED}"
    ))?;
    type Ex = (i64, String, Option<String>, Option<String>, bool);
    let mut existing: HashMap<String, Ex> = st
        .query_map([located_json(tx, &paths)?], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))))?
        .collect::<Result<_>>()?;
    drop(st);
    let mut new_hash_counts: HashMap<&str, usize> = HashMap::new();
    for (p, h) in batch {
        if !existing.contains_key(p) {
            *new_hash_counts.entry(h.as_str()).or_default() += 1;
        }
    }
    let mut out = Diff::default();
    let mut used: HashSet<&str> = HashSet::new();
    for (p, h) in batch {
        if h.starts_with("fallback:") {
            out.unreadable.push(p.clone());
            if let Some(ex) = existing.get_mut(p) {
                let w = Some(append_warning(ex.2.clone(), WARNING_UNREADABLE));
                if w != ex.2 {
                    tx.execute("UPDATE models SET warning = ?2, updated_at = ?3 WHERE id = ?1", params![ex.0, w, utc_now_text()])?;
                    ex.2 = w;
                }
            }
        }
        let Some(ex) = existing.get(p).cloned() else {
            if new_hash_counts.get(h.as_str()) == Some(&1)
                && !used.contains(h.as_str())
                && let Some(&id) = candidates.get(h)
                // Another job may have matched the record to a copy of the archive meanwhile.
                && super::archive_path(tx, id)?.is_none_or(|now| !Path::new(&relpath::on_disk(&now)).exists())
            {
                used.insert(h);
                out.consumed.push(h.clone());
                let old: Option<Option<i64>> =
                    tx.query_row("SELECT archive_size FROM models WHERE id = ?1", [id], |r| r.get(0)).optional()?;
                if let Some(old_size) = old {
                    let (size, mtime) = match stat(p) {
                        Some((s, m)) => (Some(s), Some(m)),
                        None => (old_size, None),
                    };
                    relocate(tx, id, p, h, size, mtime, None)?;
                    out.moved.push((h.clone(), id, p.clone()));
                    out.existing.push((p.clone(), id));
                    existing.insert(p.clone(), (id, h.clone(), None, None, true));
                    continue;
                }
            }
            out.to_extract.push(p.clone());
            continue;
        };
        let (id, ex_hash, _warning, stl_list_hash, has_stl) = ex;
        out.existing.push((p.clone(), id));
        if force {
            out.to_extract.push(p.clone());
        } else if ex_hash.is_empty() {
            tx.execute("UPDATE models SET archive_hash = ?2, updated_at = ?3 WHERE id = ?1", params![id, h, utc_now_text()])?;
            set_stat(tx, id, p)?;
        } else if &ex_hash != h {
            out.to_extract.push(p.clone());
            set_stat(tx, id, p)?;
        } else {
            // Read again (its size or time differed) and unchanged, or just taken from a
            // sidecar: keep its size and time, so the next crawl does not read it.
            if read.contains(p) || trusted.contains(p) {
                set_stat(tx, id, p)?;
            }
            // Without an STL list: from the catalog read for this crawl, if one was.
            if read.contains(p) && !has_stl && stl_list_hash.as_deref() != Some(h.as_str()) {
                out.stl_backfill.push(p.clone());
            }
        }
    }
    Ok(out)
}

// ── Phase 4 ──────────────────────────────────────────────────────────────────

/// What the crawl configuration contributes to an upsert.
#[derive(Debug, Clone, Default)]
pub struct UpsertConfig {
    pub warn_low_compression: bool,
    pub low_compression_threshold: f64,
    pub embed_dim: usize,
}

/// A path-pattern match with its date and number parsed.
#[derive(Debug, Clone, Default)]
pub struct Extracted {
    pub fields: Vec<(String, String)>,
    /// `parse_release_date(fields["release_date"])`.
    pub release_date: Option<(Option<i64>, Option<i64>)>,
    /// `int(fields["sequence"])`, `None` where it raises.
    pub sequence: Option<i64>,
}

/// One extracted image.
#[derive(Debug, Clone, Default)]
pub struct Thumb {
    pub name: String,
    pub jpeg: Option<Vec<u8>>,
    /// Formatted perceptual hash.
    pub dhash: Option<String>,
    /// CLIP vector blob.
    pub vector: Option<Vec<u8>>,
}

/// What a new or changed archive contributes.
#[derive(Debug, Clone, Default)]
pub struct Changed {
    pub title: Option<String>,
    pub creator: Option<String>,
    pub source: Option<String>,
    pub release_year: Option<i64>,
    pub release_month: Option<i64>,
    pub description: Option<String>,
    /// From a `.url` or `info.json`; `None` keeps the stored one.
    pub url: Option<String>,
    pub release: Option<String>,
    pub tags: Vec<String>,
    pub presupports: String,
    pub warnings: Option<String>,
    pub scales: Vec<String>,
    pub uncompressed_size: Option<i64>,
    /// The thumbnail candidates (`image_names[:max_thumbnails]`), in order.
    pub thumbs: Vec<Thumb>,
    /// Images from the archive's folders: name (the file path), JPEG, dHash.
    pub folder_images: Vec<(String, Option<Vec<u8>>, Option<String>)>,
    /// The printable files (the STL file list): name, size.
    pub stl_info: Vec<(String, Option<i64>)>,
}

/// One archive to record.
#[derive(Debug, Clone)]
pub struct UpsertInput {
    pub path: String,
    pub hash: String,
    pub existing: Option<i64>,
    pub extracted: Option<Extracted>,
    /// `None`: unchanged, only the pattern is applied.
    pub changed: Option<Changed>,
}

/// How many pictures an archive's record got.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Upserted {
    pub thumbnails: usize,
    pub folder_images: usize,
}

/// The model columns an upsert reads and writes.
#[derive(Debug, Clone, Default, PartialEq)]
struct ModelRow {
    archive_hash: String,
    archive_size: Option<i64>,
    archive_mtime_ns: Option<i64>,
    compression_rate: Option<f64>,
    presupports: Option<String>,
    warning: Option<String>,
    title: Option<String>,
    creator: Option<String>,
    source: Option<String>,
    url: Option<String>,
    release_year: Option<i64>,
    release_month: Option<i64>,
    sequence: Option<i64>,
    description: Option<String>,
    stl_list_hash: Option<String>,
    sculptor_id: Option<i64>,
    collection_id: Option<i64>,
    subcollection_id: Option<i64>,
    category_id: Option<i64>,
    release_id: Option<i64>,
}

const ROW_COLUMNS: &str = "archive_hash, archive_size, archive_mtime_ns, compression_rate, presupports, \
     warning, title, creator, source, url, release_year, release_month, sequence, description, stl_list_hash, \
     sculptor_id, collection_id, subcollection_id, category_id, release_id";

fn load(tx: &Transaction, id: i64) -> Result<ModelRow> {
    tx.query_row(&format!("SELECT {ROW_COLUMNS} FROM models WHERE id = ?1"), [id], |r| {
        Ok(ModelRow {
            archive_hash: r.get(0)?,
            archive_size: r.get(1)?,
            archive_mtime_ns: r.get(2)?,
            compression_rate: r.get(3)?,
            presupports: r.get(4)?,
            warning: r.get(5)?,
            title: r.get(6)?,
            creator: r.get(7)?,
            source: r.get(8)?,
            url: r.get(9)?,
            release_year: r.get(10)?,
            release_month: r.get(11)?,
            sequence: r.get(12)?,
            description: r.get(13)?,
            stl_list_hash: r.get(14)?,
            sculptor_id: r.get(15)?,
            collection_id: r.get(16)?,
            subcollection_id: r.get(17)?,
            category_id: r.get(18)?,
            release_id: r.get(19)?,
        })
    })
}

fn row_values(r: &ModelRow) -> Vec<Value> {
    let t = |v: &Option<String>| v.clone().map(Value::Text).unwrap_or(Value::Null);
    let i = |v: &Option<i64>| v.map(Value::Integer).unwrap_or(Value::Null);
    vec![
        Value::Text(r.archive_hash.clone()),
        i(&r.archive_size),
        i(&r.archive_mtime_ns),
        r.compression_rate.map(Value::Real).unwrap_or(Value::Null),
        t(&r.presupports),
        t(&r.warning),
        t(&r.title),
        t(&r.creator),
        t(&r.source),
        t(&r.url),
        i(&r.release_year),
        i(&r.release_month),
        i(&r.sequence),
        t(&r.description),
        t(&r.stl_list_hash),
        i(&r.sculptor_id),
        i(&r.collection_id),
        i(&r.subcollection_id),
        i(&r.category_id),
        i(&r.release_id),
    ]
}

/// Write the columns that differ, with `updated_at` only when any does.
fn store_model(tx: &Transaction, id: i64, old: &ModelRow, new: &ModelRow) -> Result<()> {
    let names: Vec<&str> = ROW_COLUMNS.split(',').map(str::trim).collect();
    let (ov, nv) = (row_values(old), row_values(new));
    let mut sets = Vec::new();
    let mut vals = Vec::new();
    for ((name, o), n) in names.iter().zip(ov).zip(nv) {
        if o != n {
            sets.push(format!("{name} = ?"));
            vals.push(n);
        }
    }
    if sets.is_empty() {
        return Ok(());
    }
    sets.push("updated_at = ?".into());
    vals.push(Value::Text(utc_now_text()));
    vals.push(Value::Integer(id));
    tx.execute(&format!("UPDATE models SET {} WHERE id = ?", sets.join(", ")), rusqlite::params_from_iter(vals))?;
    Ok(())
}

/// A new record, marked to be checked (`needs_check`): what a crawl read from an archive
/// nobody has looked at yet. Records taken from a sidecar are not made here.
fn insert(tx: &Transaction, path: &str, r: &ModelRow) -> Result<i64> {
    let now = utc_now_text();
    let (library, rel) = libraries::locate_or_create(tx, path, None)?;
    let mut vals = row_values(r);
    vals.push(Value::Integer(library));
    vals.push(Value::Text(rel.as_str().to_string()));
    vals.push(Value::Text(rel.folder().to_string()));
    vals.push(Value::Text(now.clone()));
    vals.push(Value::Text(now));
    let n = vals.len();
    let marks: Vec<String> = (1..=n).map(|k| format!("?{k}")).collect();
    tx.execute(
        &format!(
            "INSERT INTO models ({ROW_COLUMNS}, library_id, rel_path, rel_folder, created_at, updated_at, is_missing, to_print, needs_check) \
             VALUES ({}, 0, 0, 1)",
            marks.join(", ")
        ),
        rusqlite::params_from_iter(vals),
    )?;
    Ok(tx.last_insert_rowid())
}

fn falsy_id(v: Option<i64>) -> bool {
    v.is_none_or(|i| i == 0)
}

fn falsy_text(v: &Option<String>) -> bool {
    v.as_deref().is_none_or(str::is_empty)
}

/// `apply_extracted_to_model(..., overwrite=False)` after a flush (the crawler
/// flushes first, so foreign keys read as assigned).
fn apply_pattern(tx: &Transaction, row: &mut ModelRow, ex: &Extracted) -> Result<()> {
    for (attr, value) in &ex.fields {
        if value.is_empty() {
            continue;
        }
        match attr.as_str() {
            "source" if falsy_text(&row.source) => row.source = Some(value.clone()),
            "creator" if falsy_text(&row.creator) => row.creator = Some(value.clone()),
            "title" if falsy_text(&row.title) => row.title = Some(value.clone()),
            "url" if falsy_text(&row.url) => row.url = Some(value.clone()),
            "release_date" if falsy_id(row.release_year) => {
                if let Some((Some(y), m)) = ex.release_date {
                    row.release_year = Some(y);
                    row.release_month = m;
                }
            }
            "sculptor_name" if falsy_id(row.sculptor_id) => row.sculptor_id = Some(lookup(tx, "sculptors", value)?),
            "collection_name" if falsy_id(row.collection_id) => {
                row.collection_id = Some(lookup(tx, "collections", value)?);
            }
            "subcollection_name" if falsy_id(row.subcollection_id) => {
                if let Some(id) = subcollection_for(tx, value, row.collection_id)? {
                    row.subcollection_id = Some(id);
                }
            }
            "sequence" if falsy_id(row.sequence) => {
                if let Some(n) = ex.sequence {
                    row.sequence = Some(n);
                }
            }
            "release_name" if falsy_id(row.release_id) => row.release_id = Some(lookup(tx, "releases", value)?),
            _ => {}
        }
    }
    Ok(())
}

/// Fill the record's empty fields from a pattern's match.
pub fn reapply_pattern(tx: &Transaction, id: i64, ex: &Extracted) -> Result<()> {
    let old = load(tx, id)?;
    let mut row = old.clone();
    apply_pattern(tx, &mut row, ex)?;
    store_model(tx, id, &old, &row)
}

/// Python's `round(x, 4)`: correctly rounded, ties to even on the exact value.
pub(crate) fn round4(x: f64) -> f64 {
    format!("{x:.4}").parse().unwrap_or(x)
}

fn link_all(tx: &Transaction, table: &str, col: &str, model_id: i64, ids: &[i64]) -> Result<()> {
    tx.execute(&format!("DELETE FROM {table} WHERE model_id = ?1"), [model_id])?;
    for id in ids {
        tx.execute(&format!("INSERT INTO {table} (model_id, {col}) VALUES (?1, ?2)"), [model_id, *id])?;
    }
    Ok(())
}

/// Image ids from stored thumbnail references.
pub fn ref_ids(refs: &[String]) -> Vec<u64> {
    refs.iter()
        .filter_map(|r| {
            if !r.is_empty() && r.bytes().all(|b| b.is_ascii_digit()) {
                r.parse().ok()
            } else {
                WinPath::new(r).stem().parse().ok()
            }
        })
        .collect()
}

/// What the model's row, scales and tags become.
fn new_values(tx: &Transaction, cfg: &UpsertConfig, input: &UpsertInput, ch: &Changed, old: Option<&ModelRow>, hash_changed: bool) -> Result<(ModelRow, Option<Vec<i64>>, Vec<i64>)> {
    let mut row = old.cloned().unwrap_or_default();
    row.archive_hash = input.hash.clone();
    if let Some((size, mtime)) = stat(&input.path) {
        row.archive_size = Some(size);
        row.archive_mtime_ns = Some(mtime);
    }
    if let (Some(unc), Some(size)) = (ch.uncompressed_size, row.archive_size)
        && unc > 0
    {
        row.compression_rate = Some(round4(size as f64 / unc as f64));
    }
    // _detect_rules
    row.presupports = Some(ch.presupports.clone());
    row.warning = ch.warnings.clone().filter(|w| !w.is_empty());
    // Images beside the archive count as its images, and so do the thumbnails of its PDFs,
    // the pictures of its slicer files and those drawn of its models: the new ones made now,
    // else those it has.
    let made = |j: &Option<Vec<u8>>| j.as_ref().is_some_and(|j| !j.is_empty());
    let picture = |name: &str| name.to_lowercase().ends_with(".pdf") || crate::previews::is_source(name) || name.ends_with(crate::render::RENDERED_SUFFIX);
    let beside = ch.folder_images.iter().any(|(_, j, _)| made(j))
        || ch.thumbs.iter().any(|t| picture(&t.name) && made(&t.jpeg))
        || match input.existing {
            Some(id) if !hash_changed => super::maintenance::has_outside_images(tx, id)?,
            _ => false,
        };
    if beside {
        row.warning = super::maintenance::without_warning(row.warning.as_deref(), crate::rules::WARNING_NO_IMAGES);
    }
    let mut scales: Option<Vec<i64>> = None; // none found: the record's stay
    if !ch.scales.is_empty() {
        scales = Some(ch.scales.iter().map(|s| lookup(tx, "scales", s)).collect::<Result<_>>()?);
    }
    if cfg.warn_low_compression && row.compression_rate.is_some_and(|r| r >= cfg.low_compression_threshold) {
        row.warning = Some(append_warning(row.warning.take(), WARNING_LOW_COMPRESSION));
    }
    if input.hash.starts_with("fallback:") {
        row.warning = Some(append_warning(row.warning.take(), WARNING_UNREADABLE));
    }
    // _assign_metadata
    row.title = ch.title.clone();
    row.creator = ch.creator.clone();
    row.source = ch.source.clone();
    row.release_year = ch.release_year;
    row.release_month = ch.release_month;
    row.description = ch.description.clone();
    if let Some(u) = ch.url.as_deref().filter(|u| !u.trim().is_empty()) {
        row.url = Some(u.to_string());
    }
    if let Some(rel) = ch.release.as_deref().filter(|r| !r.is_empty()) {
        row.release_id = Some(lookup(tx, "releases", rel)?);
    }
    if let Some(ex) = &input.extracted {
        apply_pattern(tx, &mut row, ex)?;
    }
    let mut tag_ids = Vec::new();
    for t in &ch.tags {
        // `tag` lowercases: "NSFW" and "nsfw" are one tag, linked once.
        if !py_strip(t).is_empty() {
            let id = tag(tx, t)?;
            if !tag_ids.contains(&id) {
                tag_ids.push(id);
            }
        }
    }
    row.stl_list_hash = Some(input.hash.clone());
    Ok((row, scales, tag_ids))
}

/// The model's images, from what was just read; the thumbnails go in `puts`, and
/// the replaced images' store keys in `drops` (for [`drop_unused_thumbs`] after
/// the commit). A new image keeps the place of the old one with its name.
#[expect(clippy::too_many_arguments)]
fn replace_images<'a>(
    tx: &Transaction,
    store: Option<&ThumbStore>,
    cfg: &UpsertConfig,
    ch: &'a Changed,
    model_id: i64,
    hash_changed: bool,
    puts: &mut Vec<(u64, &'a [u8])>,
    drops: &mut Vec<u64>,
) -> Result<Upserted> {
    let mut out = Upserted::default();
    let positions = if hash_changed { remove_images(tx, model_id, drops)? } else { HashMap::new() };
    // An image row for each thumbnail made; its id is the store's key.
    let add = |name: &str, dhash: &Option<String>| -> Result<i64> {
        tx.execute(
            "INSERT INTO images (model_id, filename, dhash, position) VALUES (?1, ?2, ?3, ?4)",
            params![model_id, name, dhash, positions.get(name)],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute("UPDATE images SET thumbnail_path = ?2 WHERE id = ?1", params![id, id.to_string()])?;
        Ok(id)
    };
    let mut vecs: Vec<(i64, Vec<u8>)> = Vec::new();
    for Thumb { name, jpeg, dhash, vector } in &ch.thumbs {
        let Some(j) = jpeg.as_ref().filter(|j| !j.is_empty()) else { continue };
        let id = add(name, dhash)?;
        if store.is_some() {
            puts.push((id as u64, j.as_slice()));
        }
        vecs.extend(vector.clone().map(|v| (id, v)));
        out.thumbnails += 1;
    }
    if !vecs.is_empty() {
        vectors::store(tx, cfg.embed_dim, &vecs)?;
    }
    for (name, jpeg, dhash) in &ch.folder_images {
        if let Some(j) = jpeg.as_ref().filter(|j| !j.is_empty() && store.is_some()) {
            let id = add(name, dhash)?;
            puts.push((id as u64, j.as_slice()));
            out.folder_images += 1;
        }
    }
    Ok(out)
}

/// Phase 4 for one archive (`_upsert_archive`), inside the caller's savepoint.
/// The thumbnails to store go to `puts` (image id, JPEG), written by
/// [`upsert_batch`] in one transaction of the store.
fn upsert<'a>(
    tx: &Transaction,
    store: Option<&ThumbStore>,
    cfg: &UpsertConfig,
    input: &'a UpsertInput,
    puts: &mut Vec<(u64, &'a [u8])>,
    drops: &mut Vec<u64>,
) -> Result<Upserted> {
    let Some(ch) = &input.changed else {
        // Unchanged: re-apply the pattern without overwriting.
        if let (Some(id), Some(ex)) = (input.existing, &input.extracted) {
            reapply_pattern(tx, id, ex)?;
        }
        return Ok(Upserted::default());
    };
    let old = match input.existing {
        Some(id) => Some(load(tx, id)?),
        None => None,
    };
    let hash_changed = old.as_ref().is_some_and(|o| o.archive_hash != input.hash);
    let (row, scales, tag_ids) = new_values(tx, cfg, input, ch, old.as_ref(), hash_changed)?;

    let model_id = match (input.existing, &old) {
        (Some(id), Some(o)) => {
            store_model(tx, id, o, &row)?;
            id
        }
        _ => insert(tx, &input.path, &row)?,
    };
    if let Some(ids) = &scales {
        link_all(tx, "model_scales", "scale_id", model_id, ids)?;
    }
    link_all(tx, "model_tags", "tag_id", model_id, &tag_ids)?;

    let out = if input.existing.is_none() || hash_changed {
        replace_images(tx, store, cfg, ch, model_id, hash_changed, puts, drops)?
    } else {
        Upserted::default()
    };
    tx.execute("DELETE FROM stl_files WHERE model_id = ?1", [model_id])?;
    for (name, size) in &ch.stl_info {
        tx.execute(
            "INSERT INTO stl_files (model_id, filename, file_size, archive_hash) VALUES (?1, ?2, ?3, ?4)",
            params![model_id, name, size, input.hash],
        )?;
    }
    Ok(out)
}

// ── Post-crawl ───────────────────────────────────────────────────────────────

/// A record whose archive is gone, or may be.
#[derive(Debug, Clone)]
pub struct Missing {
    pub id: i64,
    pub path: String,
    /// `""` when it has none.
    pub hash: String,
    /// The archive's file name.
    pub name: String,
    pub size: Option<i64>,
}

/// What [`collect_missing`] found.
#[derive(Debug, Default)]
pub struct MissingScan {
    /// Records whose archive is gone (flagged or not).
    pub missing: Vec<Missing>,
    /// Records flagged missing whose archive is there again.
    pub back: Vec<i64>,
    /// Records elsewhere, not looked at: see [`Outside`].
    pub outside: Vec<Missing>,
}

/// The records outside a crawled folder. Their disks are left alone (they may be
/// asleep) unless a new archive may be one of them: the same content, or the same
/// name and size. Only then is that record's file looked for.
#[derive(Debug, Default)]
pub struct Outside {
    rows: Vec<Missing>,
    by_hash: HashMap<String, Vec<usize>>,
    by_name: HashMap<(String, i64), Vec<usize>>,
    /// The records already answered for by [`Outside::gone_with_hash`] and `gone_with_name`.
    checked: Mutex<HashSet<usize>>,
}

impl Outside {
    pub fn new(rows: Vec<Missing>) -> Self {
        let mut outside = Outside::default();
        for (i, m) in rows.iter().enumerate() {
            if !m.hash.is_empty() && !m.hash.starts_with("fallback:") {
                outside.by_hash.entry(m.hash.clone()).or_default().push(i);
            }
            if let Some(size) = m.size {
                outside.by_name.entry((m.name.clone(), size)).or_default().push(i);
            }
        }
        outside.rows = rows;
        outside
    }

    /// Whether the archive of a record with this content is gone.
    pub fn any_gone(&self, hash: &str) -> bool {
        self.by_hash.get(hash).is_some_and(|found| found.iter().any(|&i| self.is_gone(i)))
    }

    /// The records with this content whose archive is gone; each record once, whichever way it
    /// is asked for.
    pub fn gone_with_hash(&self, hash: &str) -> Vec<Missing> {
        self.gone(self.by_hash.get(hash))
    }

    /// The records of this file name and size whose archive is gone; each record once.
    pub fn gone_with_name(&self, name: &str, size: i64) -> Vec<Missing> {
        self.gone(self.by_name.get(&(name.to_string(), size)))
    }

    fn gone(&self, found: Option<&Vec<usize>>) -> Vec<Missing> {
        let mut checked = self.checked.lock().unwrap_or_else(|e| e.into_inner());
        found.into_iter().flatten().filter(|&&i| checked.insert(i) && self.is_gone(i)).map(|&i| self.rows[i].clone()).collect()
    }

    fn is_gone(&self, i: usize) -> bool {
        !Path::new(&relpath::on_disk(&self.rows[i].path)).exists()
    }
}

/// Which records' archives are gone, and which flagged ones have returned, below
/// the crawled `folder` but not below `inner` (the roots of libraries inside it).
///
/// `listed`: a library and every archive found in it (`relpath::path_key`s of a
/// full listing): its records are judged by that listing, without asking the
/// file system about each; others below `folder` are looked up. Records below an
/// `unreadable` folder are not judged at all.
pub fn collect_missing(
    conn: &Connection,
    listed: Option<(i64, &HashSet<String>)>,
    unreadable: &[String],
    folder: &str,
    inner: &[String],
) -> Result<MissingScan> {
    use rayon::prelude::*;
    type Row = (i64, Option<i64>, Option<String>, Option<String>, Option<i64>, bool);
    let mut st = conn.prepare(&format!(
        "SELECT id, library_id, {}, archive_hash, archive_size, is_missing FROM models",
        schema_sql::archive_path_sql("models")
    ))?;
    let rows: Vec<Row> = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get::<_, Option<bool>>(5)?.unwrap_or(false))))?
        .collect::<Result<_>>()?;
    let gone = |library: Option<i64>, path: &str| match listed {
        Some((id, keys)) if library == Some(id) => !keys.contains(&path_key(path)),
        _ => !Path::new(&relpath::on_disk(path)).exists(),
    };
    let in_scope = |library: Option<i64>, path: &str| {
        listed.is_some_and(|(id, _)| library == Some(id))
            || (libraries::contains(folder, path) && !inner.iter().any(|root| libraries::contains(root, path)))
    };
    let judged = |p: &Option<String>| p.as_deref().is_some_and(|p| !p.is_empty() && !unreadable.iter().any(|d| libraries::contains(d, p)));
    let absent: HashSet<i64> = rows
        .par_iter()
        .filter(|(_, _, p, ..)| judged(p))
        .filter(|(_, library, p, ..)| in_scope(*library, p.as_deref().unwrap_or_default()))
        .filter(|(_, library, p, ..)| gone(*library, p.as_deref().unwrap_or_default()))
        .map(|(id, ..)| *id)
        .collect();
    let missing = |id, path: Option<String>, hash: Option<String>, size| {
        let path = path.unwrap_or_default();
        let name = WinPath::new(&path).name().to_string();
        Missing { id, path, hash: hash.unwrap_or_default(), name, size }
    };
    let mut scan = MissingScan::default();
    for (id, library, p, h, size, flagged) in rows {
        if !judged(&p) {
            continue;
        }
        if !in_scope(library, p.as_deref().unwrap_or_default()) {
            scan.outside.push(missing(id, p, h, size));
        } else if absent.contains(&id) {
            scan.missing.push(missing(id, p, h, size));
        } else if flagged {
            scan.back.push(id);
        }
    }
    Ok(scan)
}

/// A record of an archive that is on disk under another spelling, and that spelling.
pub struct Respelled {
    id: i64,
    rel: RelPath,
    /// The archive, as listed.
    pub path: String,
}

/// The records of library folder `library` (at `root`) whose archives are `listed` with other
/// capitals: their folder or the archive was renamed in that alone, which on a file system that
/// ignores letter case is still the same one. Not those of archives that have a record by the
/// listed spelling too.
pub fn respelled(conn: &Connection, library: i64, root: &str, listed: &[String]) -> Result<Vec<Respelled>> {
    if !CASE_INSENSITIVE {
        return Ok(Vec::new());
    }
    // Nearly every archive has a record by its path: only what is left on both sides after that
    // is looked at more closely.
    let mut st = conn.prepare("SELECT rel_path, id FROM models WHERE library_id = ?1")?;
    let record = |r: &rusqlite::Row| r.get::<_, String>(0).and_then(|rel| Ok((relpath::join(root, &rel), (rel, r.get(1)?))));
    let mut records: HashMap<String, (String, i64)> = st.query_map([library], record)?.collect::<Result<_>>()?;
    let unknown: Vec<&String> = listed.iter().filter(|p| records.remove(*p).is_none()).collect();
    if unknown.is_empty() || records.is_empty() {
        return Ok(Vec::new());
    }
    // (A name in another Unicode form is the same spelling.)
    let mut records: HashMap<String, i64> = records.into_values().collect();
    let unknown = unknown.into_iter().filter_map(|p| Some((RelPath::from_abs(root, p)?, p)));
    let unknown: Vec<(RelPath, &String)> = unknown.filter(|(rel, _)| records.remove(rel.as_str()).is_none()).collect();
    let mut others: HashMap<String, i64> = HashMap::new();
    for (rel, id) in records {
        // Of several records that differ only in that the oldest.
        others.entry(path_key(&rel)).and_modify(|first| *first = id.min(*first)).or_insert(id);
    }
    let found = |(rel, path): (RelPath, &String)| Some(Respelled { id: others.remove(&path_key(rel.as_str()))?, rel, path: path.clone() });
    Ok(unknown.into_iter().filter_map(found).collect())
}

/// Give the records of `found` in library folder `library` the listed spelling, and the patterns
/// of their folders.
pub fn respell(tx: &Transaction, library: i64, found: &[Respelled]) -> Result<()> {
    let mut old_folder = tx.prepare("SELECT rel_folder FROM models WHERE id = ?1")?;
    let mut st = tx.prepare("UPDATE models SET rel_path = ?2, rel_folder = ?3, updated_at = ?4 WHERE id = ?1")?;
    let now = utc_now_text();
    let mut folders: HashSet<(String, &str)> = HashSet::new();
    for r in found {
        folders.insert((old_folder.query_row([r.id], |row| row.get(0))?, r.rel.folder()));
        st.execute(params![r.id, r.rel.as_str(), r.rel.folder(), now])?;
    }
    for (old, new) in folders.iter().filter(|(old, new)| old != new) {
        libraries::respell_folder_pattern(tx, library, old, new)?;
    }
    Ok(())
}

/// `_reconcile_moved_files` matching and merging: returns `(matched (id, old
/// path, new path), skipped ambiguous file names, thumbnail refs)`.
pub fn reconcile(
    tx: &Transaction,
    missing: &[Missing],
    new_paths: &[String],
) -> Result<(Vec<(i64, String, String)>, Vec<String>, Vec<String>)> {
    let mut st = tx.prepare(&format!("SELECT j.value->>2, models.id, archive_hash, archive_size FROM {LOCATED} ORDER BY models.id"))?;
    let news: Vec<(String, i64, Option<String>, Option<i64>)> =
        st.query_map([located_json(tx, new_paths)?], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<Result<_>>()?;
    drop(st);
    let new_ids: HashMap<String, i64> = news.iter().map(|(p, id, ..)| (p.clone(), *id)).collect();
    let mut hash_to_path: HashMap<String, String> = HashMap::new();
    let mut hash_collision: HashSet<String> = HashSet::new();
    let mut ns_to_path: HashMap<(String, i64), String> = HashMap::new();
    let mut ns_collision: HashSet<(String, i64)> = HashSet::new();
    for (path, _, h, size) in &news {
        if let Some(h) = h.as_ref().filter(|h| !h.is_empty()) {
            if hash_to_path.contains_key(h) {
                hash_collision.insert(h.clone());
            } else {
                hash_to_path.insert(h.clone(), path.clone());
            }
        }
        if let Some(size) = size {
            let key = (WinPath::new(path).name().to_string(), *size);
            match ns_to_path.entry(key) {
                Entry::Occupied(e) => {
                    ns_collision.insert(e.key().clone());
                }
                Entry::Vacant(v) => {
                    v.insert(path.clone());
                }
            }
        }
    }
    let mut missing_collision: HashSet<&str> = HashSet::new();
    let mut seen: HashSet<&str> = HashSet::new();
    for Missing { hash: h, .. } in missing {
        if !h.is_empty() && !seen.insert(h.as_str()) {
            missing_collision.insert(h.as_str());
        }
    }
    let mut used: HashSet<String> = HashSet::new();
    let (mut matched, mut skipped, mut refs) = (Vec::new(), Vec::new(), Vec::new());
    for Missing { id, path: old_path, hash: h, name, size } in missing {
        let mut target: Option<String> = None;
        if !h.is_empty() && !hash_collision.contains(h) && !missing_collision.contains(h.as_str())
            && let Some(c) = hash_to_path.get(h)
            && !used.contains(c)
        {
            target = Some(c.clone());
        }
        if target.is_none()
            && !name.is_empty()
            && let Some(size) = size
        {
            let key = (name.clone(), *size);
            if ns_collision.contains(&key) {
                skipped.push(name.clone());
            } else if let Some(c) = ns_to_path.get(&key).filter(|c| !used.contains(*c)) {
                target = Some(c.clone());
            }
        }
        let Some(new_path) = target else { continue };
        let Some(&new_id) = new_ids.get(&new_path) else { continue };
        if !still_at(tx, *id, old_path)? {
            continue;
        }
        refs.extend(super::writes::merge_into_missing(tx, *id, new_id)?);
        used.insert(new_path.clone());
        matched.push((*id, old_path.clone(), new_path));
    }
    Ok((matched, skipped, refs))
}

/// Whether record `id` is there and still that of the archive at `path`: since a crawl found that
/// gone, another job may have matched the record to the place the archive was moved to.
fn still_at(tx: &Transaction, id: i64, path: &str) -> Result<bool> {
    Ok(super::archive_path(tx, id)?.is_some_and(|now| path_key(&now) == path_key(path)))
}

/// `_mark_records_missing`: in-scope records are deleted (or, with `defer`,
/// flagged); others are flagged missing. Returns `(deleted paths, marked
/// paths, deferred count, thumbnail refs)`.
pub fn mark_missing(
    tx: &Transaction,
    missing: &[Missing],
    source_dir: &str,
    inner_roots: &[String],
    defer: bool,
) -> Result<(Vec<String>, Vec<String>, usize, Vec<String>)> {
    let source = WinPath::new(source_dir).as_posix().to_lowercase();
    let in_scope = |p: &str| {
        if inner_roots.iter().any(|r| libraries::contains(r, p)) {
            return false; // an inner library's record: its own crawl's business
        }
        let mut cur = WinPath::new(p);
        loop {
            if cur.as_posix().to_lowercase() == source {
                return true;
            }
            let parent = cur.parent();
            if parent == cur {
                return false;
            }
            cur = parent;
        }
    };
    let (mut deleted, mut marked, mut deferred, mut refs) = (Vec::new(), Vec::new(), 0, Vec::new());
    for Missing { id, path, .. } in missing {
        let flag: Option<bool> = tx
            .query_row("SELECT is_missing FROM models WHERE id = ?1", [id], |r| r.get::<_, Option<bool>>(0))
            .optional()?
            .map(|f| f.unwrap_or(false));
        let Some(already) = flag else { continue };
        if !still_at(tx, *id, path)? {
            continue;
        }
        if in_scope(path) {
            if defer {
                if !already {
                    tx.execute("UPDATE models SET is_missing = 1, updated_at = ?2 WHERE id = ?1", params![id, utc_now_text()])?;
                }
                deferred += 1;
            } else {
                refs.extend(super::writes::delete_model(tx, *id)?);
                deleted.push(path.clone());
            }
        } else if !already {
            tx.execute("UPDATE models SET is_missing = 1, updated_at = ?2 WHERE id = ?1", params![id, utc_now_text()])?;
            marked.push(path.clone());
        }
    }
    Ok((deleted, marked, deferred, refs))
}

/// `_record_crawled_folder`: the crawled library's counts (the library is made
/// when the folder is none yet).
pub fn record_folder(
    tx: &Transaction,
    path: &str,
    pattern: Option<&str>,
    crawled_at: &str,
    archive_count: i64,
    new_count: i64,
    updated_count: i64,
) -> Result<()> {
    let id = libraries::create(tx, path, libraries::Target::Around, None, None)?;
    tx.execute(
        "UPDATE libraries SET pattern = ?2, last_crawled_at = ?3, archive_count = ?4, new_count = ?5, \
         updated_count = ?6 WHERE id = ?1",
        params![id, pattern, crawled_at, archive_count, new_count, updated_count],
    )?;
    Ok(())
}

// ── archive files ────────────────────────────────────────────────────────────

/// `(archive path, archive hash)` of the records whose file list or STL list
/// was never read (crawled before they were kept, imported from a sidecar),
/// for *Read missing file lists*. Missing archives and those the readers
/// failed on (retried by every crawl) are left out.
pub fn lacking_lists(conn: &Connection) -> Result<Vec<(String, String)>> {
    let mut st = conn.prepare(&format!(
        "SELECT {}, archive_hash FROM models m WHERE NOT coalesce(m.is_missing, 0) \
         AND coalesce(m.archive_hash, '') != '' AND m.archive_hash NOT LIKE 'fallback:%' \
         AND (m.stl_list_hash IS NOT m.archive_hash OR NOT EXISTS (SELECT 1 FROM archive_files f WHERE f.model_id = m.id)) \
         ORDER BY 1",
        schema_sql::archive_path_sql("m")
    ))?;
    let rows: Vec<(Option<String>, String)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_>>()?;
    Ok(rows.into_iter().filter_map(|(path, hash)| Some((path?, hash))).collect())
}

/// Store the file lists (every member's name, size and CRC, as the archive's
/// catalog records them) of the records at these paths, replacing what they
/// had. Paths without a record are skipped. Returns how many lists were stored.
pub fn store_files(tx: &Transaction, lists: &[(String, Vec<crate::archive::ArchiveMember>)]) -> Result<usize> {
    if lists.is_empty() {
        return Ok(0);
    }
    let paths: Vec<String> = lists.iter().map(|(p, _)| p.clone()).collect();
    let ids: HashMap<String, i64> = {
        let mut st = tx.prepare(&format!("SELECT j.value->>2, models.id FROM {LOCATED}"))?;
        st.query_map([located_json(tx, &paths)?], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_>>()?
    };
    let mut clear = tx.prepare("DELETE FROM archive_files WHERE model_id = ?1")?;
    let mut ins = tx.prepare("INSERT INTO archive_files (model_id, name, size, crc) VALUES (?1, ?2, ?3, ?4)")?;
    let mut stored = 0;
    for (path, members) in lists {
        let Some(&id) = ids.get(path) else { continue };
        clear.execute([id])?;
        for m in members {
            ins.execute(params![id, m.name, m.size.map(|s| s as i64), m.crc as i64])?;
        }
        super::supports::drop_stale(tx, id)?;
        stored += 1;
    }
    Ok(stored)
}

/// An archive's STL file list as [`store_stl_lists`] takes it: path, archive hash, `[(name, size)]`.
pub type StlList = (String, String, Vec<(String, Option<i64>)>);

/// Store the STL file lists read for records that had none (`stl_backfill`:
/// `(path, archive hash, [(name, size)])`) and mark them read
/// (`stl_list_hash`), so later crawls do not read those archives again.
pub fn store_stl_lists(tx: &Transaction, lists: &[StlList]) -> Result<()> {
    if lists.is_empty() {
        return Ok(());
    }
    let paths: Vec<String> = lists.iter().map(|(p, ..)| p.clone()).collect();
    let ids: HashMap<String, i64> = {
        let mut st = tx.prepare(&format!("SELECT j.value->>2, models.id FROM {LOCATED}"))?;
        st.query_map([located_json(tx, &paths)?], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_>>()?
    };
    let mut clear = tx.prepare("DELETE FROM stl_files WHERE model_id = ?1")?;
    let mut ins = tx.prepare("INSERT INTO stl_files (model_id, filename, file_size, archive_hash) VALUES (?1, ?2, ?3, ?4)")?;
    let mut mark = tx.prepare("UPDATE models SET stl_list_hash = ?2 WHERE id = ?1")?;
    for (path, hash, stl) in lists {
        let Some(&id) = ids.get(path) else { continue };
        clear.execute([id])?;
        for (name, size) in stl {
            ins.execute(params![id, name, size, hash])?;
        }
        mark.execute(params![id, hash])?;
    }
    Ok(())
}

/// Phase 4 for a batch: each archive in its own savepoint, as the Python
/// worker's `begin_nested()`. Stops after `max_failures` consecutive failures
/// (counting `failures_before` from earlier batches); the remaining archives
/// get no result. Returns per archive `Ok(counts)` or the error text.
///
/// The batch's thumbnails go to the store in one write transaction at the end
/// (one disk sync per batch, not one per archive and image), before the caller
/// commits `tx`; when the store refuses them, their image rows are removed.
/// Also returns the store keys of the images replaced, for [`drop_unused_thumbs`]
/// once `tx` is committed.
pub fn upsert_batch(
    tx: &Transaction,
    store: Option<&ThumbStore>,
    cfg: &UpsertConfig,
    inputs: &[UpsertInput],
    failures_before: usize,
    max_failures: usize,
) -> Result<(Vec<std::result::Result<Upserted, String>>, Vec<u64>)> {
    let mut out = Vec::with_capacity(inputs.len());
    let mut failures = failures_before;
    let mut puts: Vec<(u64, &[u8])> = Vec::new();
    let mut drops: Vec<u64> = Vec::new();
    for input in inputs {
        tx.execute_batch("SAVEPOINT crawl_upsert")?;
        let (before, dropped) = (puts.len(), drops.len());
        match upsert(tx, store, cfg, input, &mut puts, &mut drops) {
            Ok(u) => {
                tx.execute_batch("RELEASE crawl_upsert")?;
                failures = 0;
                out.push(Ok(u));
            }
            Err(e) => {
                tx.execute_batch("ROLLBACK TO crawl_upsert; RELEASE crawl_upsert")?;
                puts.truncate(before);
                drops.truncate(dropped);
                failures += 1;
                out.push(Err(e.to_string()));
                if failures >= max_failures {
                    break;
                }
            }
        }
    }
    if let Some(s) = store
        && !puts.is_empty()
        && s.put_many(&puts).is_err()
    {
        let ids: Vec<i64> = puts.iter().map(|(id, _)| *id as i64).collect();
        super::maintenance::delete_images(tx, &ids)?;
    }
    Ok((out, drops))
}

/// Delete a model's images; their store keys go to `drops`. Returns the place
/// each name had in the model's order.
pub(super) fn remove_images(tx: &Transaction, model_id: i64, drops: &mut Vec<u64>) -> Result<HashMap<String, i64>> {
    let mut st = tx.prepare("SELECT thumbnail_path, filename, position FROM images WHERE model_id = ?1")?;
    let mut refs = Vec::new();
    let mut positions = HashMap::new();
    let mut rows = st.query([model_id])?;
    while let Some(r) = rows.next()? {
        let (thumb, name, position): (Option<String>, Option<String>, Option<i64>) = (r.get(0)?, r.get(1)?, r.get(2)?);
        refs.extend(thumb);
        if let (Some(n), Some(p)) = (name, position) {
            positions.insert(n, p);
        }
    }
    drops.extend(ref_ids(&refs));
    tx.execute("DELETE FROM images WHERE model_id = ?1", [model_id])?;
    Ok(positions)
}

/// After a commit (no transaction open on `conn`): delete the thumbnails of the
/// store keys `ids` that no image uses. Image ids are reused (no `AUTOINCREMENT`),
/// so a freed key may already belong to a new image of another writer. Thumbnails
/// are only written inside write transactions, so this looks and deletes holding
/// the write lock: no other writer is then between storing a new image's thumbnail
/// and committing its row. Returns the store's error when deleting failed: those
/// thumbnails then stay, unused, and the caller logs it (nothing in the database
/// changed, so nothing is to be undone).
pub fn drop_unused_thumbs(conn: &Connection, store: &ThumbStore, ids: &[u64]) -> Result<Option<heed::Error>> {
    if ids.is_empty() {
        return Ok(None);
    }
    let tx = Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Immediate)?;
    let json = format!("[{}]", ids.iter().map(u64::to_string).collect::<Vec<_>>().join(","));
    let used: HashSet<i64> = {
        let mut st = tx.prepare("SELECT id FROM images WHERE id IN (SELECT value FROM json_each(?1))")?;
        st.query_map([json], |r| r.get(0))?.collect::<Result<_>>()?
    };
    let unused: Vec<u64> = ids.iter().copied().filter(|&i| !used.contains(&(i as i64))).collect();
    let failed = store.delete_many(&unused).err();
    tx.commit()?;
    Ok(failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn python_round_and_warnings() {
        assert_eq!(round4(0.12345), 0.1235); // 0.12345 is just above the tie in binary
        assert_eq!(round4(2.0 / 3.0), 0.6667);
        assert_eq!(append_warning(None, "x"), "x");
        assert_eq!(append_warning(Some("a".into()), "x"), "a\nx");
        assert_eq!(append_warning(Some("a\nx".into()), "x"), "a\nx");
        assert_eq!(ref_ids(&["12".into(), "0000/7.jpg".into(), "bad".into()]), vec![12, 7]);
    }

    /// A library at `C:/lib` and models `(id, rel_path, hash, size, flagged)`.
    fn library(models: &[(i64, &str, &str, i64, bool)]) -> (tempfile::TempDir, Connection) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lib.db");
        super::super::migrate(&path, &super::super::Vectors::default()).unwrap();
        let conn = super::super::open(&path).unwrap();
        conn.execute("INSERT INTO libraries (id, uuid, name, root) VALUES (1, 'u1', 'Lib', 'C:/lib')", []).unwrap();
        for (id, rel, hash, size, flagged) in models {
            let folder = rel.rsplit_once('/').map_or("", |(f, _)| f);
            conn.execute(
                "INSERT INTO models (id, title, library_id, rel_path, rel_folder, archive_hash, archive_size, is_missing, to_print) \
                 VALUES (?1, ?2, 1, ?3, ?4, ?5, ?6, ?7, 0)",
                params![id, format!("title {id}"), rel, folder, hash, size, flagged],
            )
            .unwrap();
        }
        (dir, conn)
    }

    fn ids(list: &[Missing]) -> Vec<i64> {
        let mut v: Vec<i64> = list.iter().map(|m| m.id).collect();
        v.sort();
        v
    }

    /// Judged by the library's listing: what it lacks is missing, a flagged record it has is
    /// back, and nothing below a folder that could not be read is judged at all.
    #[test]
    fn missing_records_are_judged_only_where_the_listing_could_see() {
        let (_dir, conn) = library(&[
            (1, "a/here.zip", "h1", 10, false),
            (2, "a/gone.zip", "h2", 10, false),
            (3, "b/flagged-back.zip", "h3", 10, true),
            (4, "locked/unseen.zip", "h4", 10, false),
            (5, "b/flagged-gone.zip", "h5", 10, true),
        ]);
        let listed: HashSet<String> = ["C:/lib/a/here.zip", "C:/lib/b/flagged-back.zip"].iter().map(|p| path_key(p)).collect();
        let scan = collect_missing(&conn, Some((1, &listed)), &["C:/lib/locked".to_string()], "C:/lib", &[]).unwrap();
        assert_eq!(ids(&scan.missing), [2, 5], "gone, flagged or not; never the unreadable folder's");
        assert_eq!(scan.back, [3]);
        assert!(scan.outside.is_empty());
        let gone = scan.missing.iter().find(|m| m.id == 2).unwrap();
        assert_eq!((gone.name.as_str(), gone.hash.as_str(), gone.size), ("gone.zip", "h2", Some(10)));

        // A crawl of a part (no whole listing) looks at the disk, and only below it: the
        // others are outside. The fake drive does not exist, so all of them are gone there.
        let scan = collect_missing(&conn, None, &[], "C:/lib/a", &[]).unwrap();
        assert_eq!(ids(&scan.missing), [1, 2]);
        assert_eq!(ids(&scan.outside), [3, 4, 5]);
        // An inner library's records are its own crawl's business.
        let scan = collect_missing(&conn, None, &[], "C:/lib", &["C:/lib/b".to_string()]).unwrap();
        assert_eq!(ids(&scan.missing), [1, 2, 4]);
    }

    /// A missing record moves to the new record of the same archive — by hash, or else by
    /// name and size when that pair is unique — keeping its edits; ambiguous ones stay.
    #[test]
    fn moved_archives_are_matched_by_hash_then_by_name_and_size() {
        let (_dir, conn) = library(&[
            (1, "old/knight.zip", "h1", 10, false),
            (2, "old/orc.zip", "fallback-1", 20, false),
            (3, "old/elf.zip", "fallback-2", 30, false),
            (11, "new/renamed.zip", "h1", 10, false),
            (12, "new/orc.zip", "fallback-9", 20, false),
            (13, "x/elf.zip", "fallback-7", 30, false),
            (14, "y/elf.zip", "fallback-8", 30, false),
        ]);
        conn.execute("UPDATE models SET title = 'Edited knight' WHERE id = 1", []).unwrap();
        let tx = conn.unchecked_transaction().unwrap();
        let missing: Vec<Missing> = [(1, "old/knight.zip", "h1", 10), (2, "old/orc.zip", "fallback-1", 20), (3, "old/elf.zip", "fallback-2", 30)]
            .iter()
            .map(|(id, rel, h, size)| Missing {
                id: *id,
                path: format!("C:/lib/{rel}"),
                hash: h.to_string(),
                name: rel.rsplit('/').next().unwrap().to_string(),
                size: Some(*size),
            })
            .collect();
        let new_paths: Vec<String> = ["new/renamed.zip", "new/orc.zip", "x/elf.zip", "y/elf.zip"].iter().map(|p| format!("C:/lib/{p}")).collect();
        let (matched, skipped, _refs) = reconcile(&tx, &missing, &new_paths).unwrap();
        tx.commit().unwrap();
        let mut moved: Vec<(i64, String)> = matched.iter().map(|(id, _, new)| (*id, new.clone())).collect();
        moved.sort();
        assert_eq!(moved, [(1, "C:/lib/new/renamed.zip".to_string()), (2, "C:/lib/new/orc.zip".to_string())]);
        assert_eq!(skipped, ["elf.zip"], "two new archives of that name and size");
        let at = |id: i64| -> Option<(String, String)> {
            conn.query_row("SELECT rel_path, title FROM models WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).optional().unwrap()
        };
        assert_eq!(at(1), Some(("new/renamed.zip".into(), "Edited knight".into())), "the old record, with its edits, at the new place");
        assert_eq!(at(11), None, "the new record of the moved archive is merged away");
        assert_eq!(at(3).map(|(p, _)| p).as_deref(), Some("old/elf.zip"));
        assert!(at(13).is_some() && at(14).is_some());
    }

    /// Records of the crawled folder are deleted (flagged with `defer`); records of other
    /// folders, an inner library's included, are only flagged.
    #[test]
    fn missing_records_are_deleted_in_scope_and_flagged_elsewhere() {
        let (_dir, conn) = library(&[(1, "a/x.zip", "h1", 1, false), (2, "b/y.zip", "h2", 1, false), (3, "a/inner/z.zip", "h3", 1, false)]);
        let missing: Vec<Missing> = [(1, "a/x.zip"), (2, "b/y.zip"), (3, "a/inner/z.zip")]
            .iter()
            .map(|(id, rel)| Missing { id: *id, path: format!("C:/lib/{rel}"), hash: String::new(), name: String::new(), size: None })
            .collect();
        let flagged = |id: i64| -> Option<bool> { conn.query_row("SELECT is_missing FROM models WHERE id = ?1", [id], |r| r.get(0)).optional().unwrap() };
        let tx = conn.unchecked_transaction().unwrap();
        let (deleted, marked, deferred, _) = mark_missing(&tx, &missing, "C:/lib/a", &["C:/lib/a/inner".to_string()], true).unwrap();
        tx.commit().unwrap();
        assert_eq!((deleted.len(), marked, deferred), (0, vec!["C:/lib/b/y.zip".to_string(), "C:/lib/a/inner/z.zip".to_string()], 1));
        assert_eq!((flagged(1), flagged(2), flagged(3)), (Some(true), Some(true), Some(true)));
        let tx = conn.unchecked_transaction().unwrap();
        let (deleted, marked, deferred, _) = mark_missing(&tx, &missing, "C:/lib/a", &["C:/lib/a/inner".to_string()], false).unwrap();
        tx.commit().unwrap();
        assert_eq!((deleted, marked.len(), deferred), (vec!["C:/lib/a/x.zip".to_string()], 0, 0), "already flagged: not counted again");
        assert_eq!((flagged(1), flagged(2), flagged(3)), (None, Some(true), Some(true)));
    }
}
