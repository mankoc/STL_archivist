//! Restore packages: "Remove from library" first writes the records it removes to a small
//! SQLite file in `<data_dir>/removed/` — the models' rows, their lookups and tags by name,
//! their images with the thumbnails' bytes, their file lists — kept [`KEEP_DAYS`] days.
//! Restoring puts them back as new rows (the ids may have been taken since), creating the
//! lookups that were pruned meanwhile. A model whose archive is in the library again (a crawl
//! found it) or whose library is gone is skipped and stays in the package.
//!
//! Visual-search vectors are not kept: the embedding job computes them again.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags, OptionalExtension, Transaction, params};
use serde::Serialize;

use super::writes;

/// Days a package is kept.
const KEEP_DAYS: u64 = 30;
/// The folder of the data directory holding the packages.
pub const FOLDER: &str = "removed";
const FORMAT: i64 = 1;

/// Why a restore package could not be written, read or restored.
#[derive(Debug)]
pub enum Error {
    Db(rusqlite::Error),
    Io(std::io::Error),
    /// No package of that name.
    NotFound,
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Error::Db(e)
    }
}
impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Db(e) => write!(f, "{e}"),
            Error::Io(e) => write!(f, "{e}"),
            Error::NotFound => f.write_str("no such restore package"),
        }
    }
}
impl std::error::Error for Error {}

/// A restore package operation's result.
pub type Result<T> = std::result::Result<T, Error>;

/// A package, as listed.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Package {
    /// Its name (the file's, without `.db`).
    pub id: String,
    /// When the records were removed (seconds since 1970, UTC).
    pub created: i64,
    /// Who removed them.
    pub user: String,
    /// The records it still holds.
    pub models: usize,
    /// Some of their titles (or file names), for recognising it.
    pub sample: Vec<String>,
}

/// What a restore did.
#[derive(Debug, Default)]
pub struct Restored {
    /// The new ids of the models put back, with their archive paths (for sidecars).
    pub models: Vec<(i64, String)>,
    /// Archives in the library again, or whose library is gone: left in the package.
    pub skipped: Vec<String>,
    /// Thumbnails to put in the store after the commit: (new image id, JPEG).
    pub thumbs: Vec<(u64, Vec<u8>)>,
}

/// A package name as [`create`] makes it: digits, a dash, four hex digits.
fn valid_id(id: &str) -> bool {
    let Some((a, b)) = id.split_once('-') else { return false };
    !a.is_empty() && a.len() <= 20 && a.bytes().all(|c| c.is_ascii_digit()) && b.len() == 4 && b.bytes().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

fn folder(data_dir: &Path) -> PathBuf {
    data_dir.join(FOLDER)
}

fn file(data_dir: &Path, id: &str) -> Result<PathBuf> {
    if !valid_id(id) {
        return Err(Error::NotFound);
    }
    let p = folder(data_dir).join(format!("{id}.db"));
    if p.is_file() { Ok(p) } else { Err(Error::NotFound) }
}

fn now() -> std::time::Duration {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default()
}

/// Write the records of models `ids` (and the thumbnails `thumbs` gives for their images'
/// references) to a new package, before they are removed. `conn` is the library's database,
/// outside a transaction. Returns the package's id, or `None` when no model is found.
pub fn create(
    data_dir: &Path,
    conn: &Connection,
    ids: &[i64],
    user: &str,
    thumbs: impl Fn(&[String]) -> Vec<(String, Vec<u8>)>,
) -> Result<Option<String>> {
    let json = super::id_json(ids);
    let found: i64 = conn.query_row("SELECT count(*) FROM models WHERE id IN (SELECT value FROM json_each(?1))", [&json], |r| r.get(0))?;
    if found == 0 {
        return Ok(None);
    }
    std::fs::create_dir_all(folder(data_dir))?;
    purge(data_dir);
    let t = now();
    let id = format!("{}-{:04x}", t.as_millis(), (t.subsec_nanos() ^ std::process::id()) & 0xffff);
    let path = folder(data_dir).join(format!("{id}.db"));
    let tmp = path.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    let made = (|| -> Result<()> {
        conn.execute("ATTACH DATABASE ?1 AS pkg", [tmp.to_string_lossy()])?;
        let r = fill(conn, &json, user, t.as_secs() as i64, &thumbs);
        conn.execute_batch("DETACH DATABASE pkg")?;
        r
    })();
    if let Err(e) = made {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    std::fs::rename(&tmp, &path)?;
    Ok(Some(id))
}

const IN: &str = "IN (SELECT value FROM json_each(?1))";

/// Thumbnails by image reference: `(reference, JPEG)`.
type Thumbs = Vec<(String, Vec<u8>)>;

fn fill(conn: &Connection, json: &str, user: &str, created: i64, thumbs: &dyn Fn(&[String]) -> Thumbs) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch("CREATE TABLE pkg.meta (key TEXT PRIMARY KEY, value)")?;
    tx.execute("INSERT INTO pkg.meta VALUES ('format', ?1), ('created', ?2), ('user', ?3)", params![FORMAT, created, user])?;
    tx.execute(&format!("CREATE TABLE pkg.models AS SELECT * FROM main.models WHERE id {IN}"), [json])?;
    tx.execute(
        &format!(
            "CREATE TABLE pkg.names AS SELECT m.id AS model_id, scu.name AS sculptor, col.name AS collection, \
             sub.name AS subcollection, cat.name AS category, rel.name AS release FROM main.models m \
             LEFT JOIN main.sculptors scu ON scu.id = m.sculptor_id LEFT JOIN main.collections col ON col.id = m.collection_id \
             LEFT JOIN main.subcollections sub ON sub.id = m.subcollection_id LEFT JOIN main.categories cat ON cat.id = m.category_id \
             LEFT JOIN main.releases rel ON rel.id = m.release_id WHERE m.id {IN}"
        ),
        [json],
    )?;
    tx.execute(&format!("CREATE TABLE pkg.tags AS SELECT mt.model_id, t.name FROM main.model_tags mt JOIN main.tags t ON t.id = mt.tag_id WHERE mt.model_id {IN}"), [json])?;
    tx.execute(&format!("CREATE TABLE pkg.scales AS SELECT ms.model_id, s.name FROM main.model_scales ms JOIN main.scales s ON s.id = ms.scale_id WHERE ms.model_id {IN}"), [json])?;
    for t in ["images", "stl_files", "archive_files", "not_presupported", "found_supports"] {
        tx.execute(&format!("CREATE TABLE pkg.{t} AS SELECT * FROM main.{t} WHERE model_id {IN}"), [json])?;
    }
    tx.execute_batch("CREATE TABLE pkg.thumbs (ref TEXT PRIMARY KEY, data BLOB NOT NULL)")?;
    let refs: Vec<String> = {
        let mut st = tx.prepare("SELECT thumbnail_path FROM pkg.images WHERE thumbnail_path IS NOT NULL AND thumbnail_path != ''")?;
        st.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?
    };
    for (r, data) in thumbs(&refs) {
        tx.execute("INSERT OR REPLACE INTO pkg.thumbs VALUES (?1, ?2)", params![r, data])?;
    }
    tx.commit()?;
    Ok(())
}

/// Delete the packages older than [`KEEP_DAYS`].
fn purge(data_dir: &Path) {
    let Ok(entries) = std::fs::read_dir(folder(data_dir)) else { return };
    let limit = std::time::Duration::from_secs(KEEP_DAYS * 86_400);
    for e in entries.flatten() {
        let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|m| m.elapsed().ok()).is_some_and(|age| age > limit);
        let name = e.file_name().to_string_lossy().into_owned();
        if old && (name.ends_with(".db") || name.ends_with(".tmp")) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

fn open(path: &Path) -> Result<Connection> {
    Ok(Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?)
}

fn describe(id: &str, path: &Path) -> Result<Package> {
    let c = open(path)?;
    let meta = |k: &str| c.query_row("SELECT value FROM meta WHERE key = ?1", [k], |r| r.get::<_, rusqlite::types::Value>(0)).optional();
    let created = match meta("created")? {
        Some(rusqlite::types::Value::Integer(i)) => i,
        _ => 0,
    };
    let user = match meta("user")? {
        Some(rusqlite::types::Value::Text(s)) => s,
        _ => String::new(),
    };
    let models: i64 = c.query_row("SELECT count(*) FROM models", [], |r| r.get(0))?;
    let mut st = c.prepare("SELECT coalesce(nullif(title, ''), rel_path) FROM models ORDER BY id LIMIT 3")?;
    let sample = st.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    Ok(Package { id: id.to_string(), created, user, models: models as usize, sample })
}

/// The packages kept, newest first (older ones purged first).
pub fn list(data_dir: &Path) -> Vec<Package> {
    purge(data_dir);
    let Ok(entries) = std::fs::read_dir(folder(data_dir)) else { return Vec::new() };
    let mut out: Vec<Package> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let id = name.strip_suffix(".db").filter(|i| valid_id(i))?.to_string();
            describe(&id, &e.path()).ok().filter(|p| p.models > 0)
        })
        .collect();
    out.sort_by(|a, b| b.created.cmp(&a.created).then(b.id.cmp(&a.id)));
    out
}

/// Delete package `id`.
pub fn delete(data_dir: &Path, id: &str) -> Result<()> {
    std::fs::remove_file(file(data_dir, id)?)?;
    Ok(())
}

/// The columns of `table` in schema `db` (`main`, `pkg`).
fn columns(c: &Connection, db: &str, table: &str) -> Result<Vec<String>> {
    let mut st = c.prepare(&format!("SELECT name FROM pragma_table_info('{table}', '{db}')"))?;
    Ok(st.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
}

/// The columns both `main` and `pkg` have for `table`, without `skip`; quoted, comma-separated.
fn shared(c: &Connection, table: &str, skip: &[&str]) -> Result<String> {
    let here = columns(c, "main", table)?;
    let there = columns(c, "pkg", table)?;
    Ok(here
        .iter()
        .filter(|n| there.contains(n) && !skip.contains(&n.as_str()))
        .map(|n| format!("\"{}\"", n.replace('"', "\"\"")))
        .collect::<Vec<_>>()
        .join(", "))
}

/// Put the records of package `id` back into the library's database (`conn`, outside a
/// transaction). Restored models leave the package; it is deleted once empty. The caller
/// puts [`Restored::thumbs`] in the thumbnail store and refreshes the models' sidecars.
pub fn restore(data_dir: &Path, conn: &Connection, id: &str) -> Result<Restored> {
    let path = file(data_dir, id)?;
    conn.execute("ATTACH DATABASE ?1 AS pkg", [path.to_string_lossy()])?;
    let r = restore_attached(conn);
    conn.execute_batch("DETACH DATABASE pkg")?;
    let out = r?;
    let left: i64 = open(&path)?.query_row("SELECT count(*) FROM models", [], |r| r.get(0))?;
    if left == 0 {
        let _ = std::fs::remove_file(&path);
    }
    Ok(out)
}

fn restore_attached(conn: &Connection) -> Result<Restored> {
    let tx = conn.unchecked_transaction()?;
    let lookups = ["sculptor_id", "collection_id", "subcollection_id", "category_id", "release_id"];
    let mut skip = vec!["id"];
    skip.extend(lookups);
    let model_cols = shared(&tx, "models", &skip)?;
    let image_cols = shared(&tx, "images", &["id", "model_id", "thumbnail_path"])?;
    let stl_cols = shared(&tx, "stl_files", &["model_id"])?;
    let file_cols = shared(&tx, "archive_files", &["model_id"])?;
    // None in a package from before the tables: there is nothing to put back.
    let mark_cols = shared(&tx, "not_presupported", &["model_id"])?;
    let found_cols = shared(&tx, "found_supports", &["model_id"])?;
    let saved: Vec<(i64, i64, String)> = {
        let mut st = tx.prepare("SELECT id, library_id, rel_path FROM pkg.models ORDER BY id")?;
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<_>>()?
    };
    let mut out = Restored::default();
    let mut done = Vec::new();
    for (old, library, rel) in saved {
        let library_there: bool = tx.query_row("SELECT count(*) FROM main.libraries WHERE id = ?1", [library], |r| r.get::<_, i64>(0))? > 0;
        let taken: bool = tx.query_row("SELECT count(*) FROM main.models WHERE library_id = ?1 AND rel_path = ?2", params![library, rel], |r| r.get::<_, i64>(0))? > 0;
        if !library_there || taken {
            out.skipped.push(rel);
            continue;
        }
        tx.execute(&format!("INSERT INTO main.models ({model_cols}) SELECT {model_cols} FROM pkg.models WHERE id = ?1"), [old])?;
        let new = tx.last_insert_rowid();
        restore_names(&tx, old, new)?;
        let tags: Vec<String> = names(&tx, "SELECT name FROM pkg.tags WHERE model_id = ?1", old)?;
        for t in tags {
            let tag = writes::tag(&tx, &t)?;
            tx.execute("INSERT OR IGNORE INTO main.model_tags (model_id, tag_id) VALUES (?1, ?2)", params![new, tag])?;
        }
        for s in names(&tx, "SELECT name FROM pkg.scales WHERE model_id = ?1", old)? {
            let scale = writes::lookup(&tx, "scales", &s)?;
            tx.execute("INSERT OR IGNORE INTO main.model_scales (model_id, scale_id) VALUES (?1, ?2)", params![new, scale])?;
        }
        let images: Vec<(i64, Option<String>)> = {
            let mut st = tx.prepare("SELECT id, thumbnail_path FROM pkg.images WHERE model_id = ?1 ORDER BY id")?;
            st.query_map([old], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?
        };
        for (old_image, reference) in images {
            let insert = if image_cols.is_empty() {
                "INSERT INTO main.images (model_id) VALUES (?2)".to_string()
            } else {
                format!("INSERT INTO main.images (model_id, {image_cols}) SELECT ?2, {image_cols} FROM pkg.images WHERE id = ?1")
            };
            tx.execute(&insert, params![old_image, new])?;
            let image = tx.last_insert_rowid();
            let data: Option<Vec<u8>> = match &reference {
                Some(r) => tx.query_row("SELECT data FROM pkg.thumbs WHERE ref = ?1", [r], |r| r.get(0)).optional()?,
                None => None,
            };
            if let Some(d) = data {
                tx.execute("UPDATE main.images SET thumbnail_path = ?1 WHERE id = ?2", params![image.to_string(), image])?;
                out.thumbs.push((image as u64, d));
            }
        }
        for (table, cols) in [("stl_files", &stl_cols), ("archive_files", &file_cols), ("not_presupported", &mark_cols), ("found_supports", &found_cols)] {
            if !cols.is_empty() {
                tx.execute(&format!("INSERT INTO main.{table} (model_id, {cols}) SELECT ?2, {cols} FROM pkg.{table} WHERE model_id = ?1"), params![old, new])?;
            }
        }
        done.push(old);
        out.models.push((new, rel));
    }
    let json = super::id_json(&done);
    for t in ["models", "names", "tags", "scales", "images", "stl_files", "archive_files"] {
        let key = if t == "models" { "id" } else { "model_id" };
        tx.execute(&format!("DELETE FROM pkg.{t} WHERE {key} {IN}"), [&json])?;
    }
    tx.execute("DELETE FROM pkg.thumbs WHERE ref NOT IN (SELECT thumbnail_path FROM pkg.images WHERE thumbnail_path IS NOT NULL)", [])?;
    tx.commit()?;
    Ok(out)
}

fn names(tx: &Transaction, sql: &str, model: i64) -> Result<Vec<String>> {
    let mut st = tx.prepare(sql)?;
    Ok(st.query_map([model], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
}

/// The model's lookups, by the names it had (made again when pruned since).
fn restore_names(tx: &Transaction, old: i64, new: i64) -> Result<()> {
    type Names = (Option<String>, Option<String>, Option<String>, Option<String>, Option<String>);
    let n: Option<Names> = tx
        .query_row("SELECT sculptor, collection, subcollection, category, release FROM pkg.names WHERE model_id = ?1", [old], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })
        .optional()?;
    let Some((sculptor, collection, subcollection, category, release)) = n else { return Ok(()) };
    let get = |table: &str, name: &Option<String>| -> rusqlite::Result<Option<i64>> {
        name.as_deref().filter(|n| !n.is_empty()).map(|n| writes::lookup(tx, table, n)).transpose()
    };
    let collection_id = get("collections", &collection)?;
    let subcollection_id = match (collection_id, subcollection.as_deref().filter(|s| !s.is_empty())) {
        (Some(c), Some(s)) => Some(writes::subcollection(tx, s, c)?),
        _ => None,
    };
    tx.execute(
        "UPDATE main.models SET sculptor_id = ?1, collection_id = ?2, subcollection_id = ?3, category_id = ?4, release_id = ?5 WHERE id = ?6",
        params![get("sculptors", &sculptor)?, collection_id, subcollection_id, get("categories", &category)?, get("releases", &release)?, new],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{Vectors, migrate, model_files};

    /// A test database: `with` reads, `with_tx` writes in a transaction.
    struct Db(Connection);
    impl Db {
        fn with<T>(&self, f: impl FnOnce(&Connection) -> T) -> T {
            f(&self.0)
        }
        fn with_tx<T>(&self, f: impl FnOnce(&Transaction) -> rusqlite::Result<T>) -> rusqlite::Result<T> {
            let tx = self.0.unchecked_transaction()?;
            let r = f(&tx)?;
            tx.commit()?;
            Ok(r)
        }
    }

    fn library() -> (tempfile::TempDir, Db) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("models.db");
        migrate(&path, &Vectors::default()).unwrap();
        let db = Db(crate::storage::open(&path).unwrap());
        db.with_tx(|tx| {
            tx.execute_batch(
                "INSERT INTO library_groups (id, uuid, name) VALUES (1, 'g', 'Lib');
                 INSERT INTO libraries (id, uuid, name, root, group_id) VALUES (1, 'u', 'Lib', 'C:/lib', 1);
                 INSERT INTO sculptors (name) VALUES ('Alice');
                 INSERT INTO collections (name) VALUES ('Heroes');
                 INSERT INTO subcollections (collection_id, name) VALUES (1, 'Knights');
                 INSERT INTO tags (name) VALUES ('knight'), ('fantasy');
                 INSERT INTO scales (name) VALUES ('32mm');
                 INSERT INTO models (id, title, library_id, rel_path, rel_folder, archive_hash, sculptor_id, collection_id, subcollection_id, rating)
                   VALUES (5, 'Knight', 1, 'a/knight.zip', 'a', 'h1', 1, 1, 1, 4), (6, 'Orc', 1, 'a/orc.zip', 'a', 'h2', NULL, NULL, NULL, NULL);
                 INSERT INTO model_tags VALUES (5, 1), (5, 2);
                 INSERT INTO model_scales VALUES (5, 1);
                 INSERT INTO images (id, model_id, filename, thumbnail_path, dhash, position) VALUES (10, 5, 'k.jpg', '10', '2:00', 0), (11, 5, 'k2.jpg', NULL, NULL, 1);
                 INSERT INTO stl_files VALUES (5, 'knight.stl', 100, NULL);
                 INSERT INTO archive_files VALUES (5, 'knight.stl', 100, 1234);
                 INSERT INTO not_presupported VALUES (5, 'knight.stl');
                 INSERT INTO found_supports VALUES (5, 'knight.stl', 1234);",
            )
        })
        .unwrap();
        (dir, db)
    }

    fn snapshot(db: &Db, id: i64) -> String {
        db.with(|c| {
            c.query_row(
                "SELECT m.title || '|' || m.rel_path || '|' || coalesce(scu.name,'') || '|' || coalesce(col.name,'') || '|' || coalesce(sub.name,'') \
                 || '|' || coalesce(m.rating,'') || '|' || (SELECT group_concat(t.name) FROM (SELECT t.name FROM model_tags mt JOIN tags t ON t.id = mt.tag_id WHERE mt.model_id = m.id ORDER BY t.name) t) \
                 || '|' || (SELECT group_concat(s.name) FROM model_scales ms JOIN scales s ON s.id = ms.scale_id WHERE ms.model_id = m.id) \
                 || '|' || (SELECT group_concat(filename || ':' || coalesce(dhash,'') || ':' || position) FROM (SELECT * FROM images WHERE model_id = m.id ORDER BY id)) \
                 || '|' || (SELECT count(*) FROM stl_files WHERE model_id = m.id) || (SELECT count(*) FROM archive_files WHERE model_id = m.id) || (SELECT count(*) FROM not_presupported WHERE model_id = m.id) || (SELECT sum(crc) FROM found_supports WHERE model_id = m.id) \
                 FROM models m LEFT JOIN sculptors scu ON scu.id = m.sculptor_id LEFT JOIN collections col ON col.id = m.collection_id \
                 LEFT JOIN subcollections sub ON sub.id = m.subcollection_id WHERE m.id = ?1",
                [id],
                |r| r.get(0),
            )
            .unwrap()
        })
    }

    #[test]
    fn removed_records_come_back_with_their_names_images_and_files() {
        let (dir, db) = library();
        let before = snapshot(&db, 5);
        let id = db
            .with(|c| create(dir.path(), c, &[5, 6, 99], "ann", |refs| refs.iter().map(|r| (r.clone(), format!("jpeg {r}").into_bytes())).collect()))
            .unwrap()
            .unwrap();
        assert!(valid_id(&id), "{id}");
        db.with_tx(|tx| model_files::delete_models(tx, &[5, 6])).unwrap();
        // Lookups pruned meanwhile, and the ids taken by something else.
        db.with_tx(|tx| writes::prune_unused_lookups(tx).map(|_| ())).unwrap();
        db.with_tx(|tx| tx.execute_batch("INSERT INTO models (id, library_id, rel_path, archive_hash) VALUES (5, 1, 'b/new.zip', 'h3')")).unwrap();

        let listed = list(dir.path());
        assert_eq!(listed.len(), 1);
        assert_eq!((listed[0].models, listed[0].user.as_str(), listed[0].sample.clone()), (2, "ann", vec!["Knight".to_string(), "Orc".to_string()]));

        let r = db.with(|c| restore(dir.path(), c, &id)).unwrap();
        assert_eq!(r.models.len(), 2);
        assert!(r.skipped.is_empty());
        let knight = r.models.iter().find(|(_, p)| p == "a/knight.zip").unwrap().0;
        assert_ne!(knight, 5);
        assert_eq!(snapshot(&db, knight), before);
        assert_eq!(r.thumbs.len(), 1);
        assert_eq!(r.thumbs[0].1, b"jpeg 10");
        let tp: String = db.with(|c| c.query_row("SELECT thumbnail_path FROM images WHERE model_id = ?1 AND filename = 'k.jpg'", [knight], |r| r.get(0)).unwrap());
        assert_eq!(tp, r.thumbs[0].0.to_string());
        assert!(list(dir.path()).is_empty(), "an emptied package is deleted");
        assert!(matches!(db.with(|c| restore(dir.path(), c, &id)), Err(Error::NotFound)));
    }

    #[test]
    fn archives_back_in_the_library_stay_in_the_package() {
        let (dir, db) = library();
        let id = db.with(|c| create(dir.path(), c, &[5, 6], "ann", |_| Vec::new())).unwrap().unwrap();
        db.with_tx(|tx| model_files::delete_models(tx, &[5, 6])).unwrap();
        db.with_tx(|tx| tx.execute_batch("INSERT INTO models (library_id, rel_path, archive_hash) VALUES (1, 'a/orc.zip', 'h2')")).unwrap();
        let r = db.with(|c| restore(dir.path(), c, &id)).unwrap();
        assert_eq!(r.models.iter().map(|(_, p)| p.as_str()).collect::<Vec<_>>(), ["a/knight.zip"]);
        assert_eq!(r.skipped, ["a/orc.zip"]);
        let left = list(dir.path());
        assert_eq!((left.len(), left[0].models), (1, 1));
        // Again: nothing new is restored, and the record stays.
        let r = db.with(|c| restore(dir.path(), c, &id)).unwrap();
        assert_eq!((r.models.len(), r.skipped.len()), (0, 1));
        delete(dir.path(), &id).unwrap();
        assert!(list(dir.path()).is_empty());
    }

    #[test]
    fn nothing_is_written_for_unknown_models_and_bad_names_are_refused() {
        let (dir, db) = library();
        assert_eq!(db.with(|c| create(dir.path(), c, &[99], "ann", |_| Vec::new())).unwrap(), None);
        assert!(list(dir.path()).is_empty());
        for bad in ["../x", "1-ABCD", "1-abc", "-abcd", "1-abcd.db", "", "1-abcd/../2"] {
            assert!(!valid_id(bad), "{bad}");
            assert!(matches!(delete(dir.path(), bad), Err(Error::NotFound)));
        }
        assert!(valid_id("1766780000000-0a1f"));
    }
}
