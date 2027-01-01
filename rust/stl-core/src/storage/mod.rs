//! The SQLite library database: connections and schema migrations.
//!
//! The schema is owned here (compatibility rule 4): `db.init_db` calls
//! [`migrate`], which brings any older library up to date in this order:
//!
//! 1. renames from the old schema (`categories` → `collections`, ...);
//! 2. `images.dhash` rebuilt with TEXT affinity on databases that declared it INTEGER;
//! 3. missing tables created from [`schema_sql`] (the source of truth since Phase 4h);
//! 4. the sqlite-vec table `image_vec` (and moving legacy `images.embedding` blobs);
//! 5. missing columns added;
//! 6. absolute archive paths turned into libraries and relative paths
//!    ([`libraries::migrate`], one-way: `crawled_folders` become libraries and
//!    `models` is rebuilt with `library_id` / `rel_path`);
//! 7. extra indexes created, `ANALYZE`;
//! 8. the legacy single `models.scale_id` copied into `model_scales`;
//! 9. `models_view` recreated.
//!
//! Every connection gets the SQL functions `path_join(root, rel)` and
//! `posix_join(root, rel)` (see [`crate::relpath`]): queries build absolute
//! paths from a library's root with them.

pub mod delta;
pub mod admin;
pub mod model_files;
pub mod crawl;
pub mod duplicates;
pub mod writes;
pub mod jobs;
pub mod libraries;
mod limit;
pub mod queries;
pub mod search_query;
pub mod maintenance;
pub mod model_editor;
pub mod pool;
pub mod schema_sql;
pub mod sidecar;
pub mod stats;
pub mod vectors;
pub mod model_views;
pub mod names;
pub mod printing;
pub mod untrusted;
pub mod removed;
pub mod supports;
pub mod warnings;

use std::collections::HashSet;
use std::path::Path;
use std::sync::Once;

use rusqlite::{Connection, OptionalExtension, Transaction, params};

/// A database operation's result.
pub type Result<T> = rusqlite::Result<T>;

/// Register sqlite-vec for every connection this process opens (once).
fn register_sqlite_vec() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // SAFETY: sqlite3_vec_init has the extension entry-point signature that
        // sqlite3_auto_extension expects; the transmute only erases its arguments.
        unsafe {
            #[expect(clippy::missing_transmute_annotations)]
            rusqlite::ffi::sqlite3_auto_extension(Some(std::mem::transmute(
                sqlite_vec::sqlite3_vec_init as *const (),
            )));
        }
    });
}

/// `text` matched literally in a `LIKE … ESCAPE '!'` pattern (`%`, `_` and `!` escaped).
pub fn like_literal(text: &str) -> String {
    text.chars().flat_map(|c| if matches!(c, '%' | '_' | '!') { vec!['!', c] } else { vec![c] }).collect()
}

/// `ids` as a JSON array, for `… IN (SELECT value FROM json_each(?))`.
pub fn id_json(ids: &[i64]) -> String {
    format!("[{}]", ids.iter().map(i64::to_string).collect::<Vec<_>>().join(","))
}

/// Where the archive of record `id` is; `None` without the record or a path.
pub(crate) fn archive_path(conn: &Connection, id: i64) -> Result<Option<String>> {
    let path = schema_sql::archive_path_sql("models");
    Ok(conn.query_row(&format!("SELECT {path} FROM models WHERE id = ?1"), [id], |r| r.get(0)).optional()?.flatten())
}

/// Whether the model `id` exists.
pub(crate) fn model_exists(conn: &Connection, id: i64) -> Result<bool> {
    Ok(conn.query_row("SELECT 1 FROM models WHERE id = ?1", [id], |_| Ok(())).optional()?.is_some())
}

/// Open the database with the pragmas `db.init_db` sets on every connection.
pub fn open(path: &Path) -> Result<Connection> {
    register_sqlite_vec();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let conn = Connection::open(path)?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.execute_batch(
        "PRAGMA foreign_keys=ON;
         PRAGMA synchronous=NORMAL;
         PRAGMA cache_size=-65536;
         PRAGMA temp_store=MEMORY;
         PRAGMA mmap_size=2147483648;
         PRAGMA busy_timeout=30000;
         PRAGMA wal_autocheckpoint=1000;",
    )?;
    add_path_functions(&conn)?;
    add_vector_delete_trigger(&conn)?;
    Ok(conn)
}

/// `path_join(root, rel)`: an absolute path in this system's spelling;
/// `posix_join(root, rel)`: the same in `/` form, where `rel` may also be `''`
/// (a folder: the root). NULL in, NULL out, and NULL for a `rel` that could
/// name something outside the root ([`crate::relpath::is_valid`]): every
/// archive path comes from here, so a row from another server or a backup
/// that climbs out of its library names no file at all. `path_join` names
/// only archives ([`crate::rules::is_archive_name`]), whatever the root.
/// Also `fuzzy_match(text, query)` ([`crate::fuzzy::Query`]; NULL text: 0), and
/// `in_bits(bits, id)`: whether bit `id % 8` of byte `id / 8` of a blob is set.
pub fn add_path_functions(conn: &Connection) -> Result<()> {
    use crate::relpath::is_valid;
    use rusqlite::functions::FunctionFlags;
    let flags = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC;
    conn.create_scalar_function("path_join", 2, flags, |ctx| {
        let root: Option<String> = ctx.get(0)?;
        let rel = ctx.get::<Option<String>>(1)?.filter(|r| is_valid(r) && crate::rules::is_archive_name(r));
        Ok(root.zip(rel).map(|(root, rel)| crate::relpath::join(&root, &rel)))
    })?;
    conn.create_scalar_function("posix_join", 2, flags, |ctx| {
        let root: Option<String> = ctx.get(0)?;
        let rel = ctx.get::<Option<String>>(1)?.filter(|r| r.is_empty() || is_valid(r));
        Ok(root.zip(rel).map(|(root, rel)| crate::relpath::posix_join(&root, &rel)))
    })?;
    conn.create_scalar_function("fuzzy_match", 2, flags, |ctx| {
        // Prepared once in a statement, where the query is the same for all rows.
        let query = ctx.get_or_create_aux(1, |v| v.as_str().map(crate::fuzzy::Query::new))?;
        Ok(ctx.get_raw(0).as_str_or_null()?.is_some_and(|text| query.matches(text)))
    })?;
    conn.create_scalar_function("in_bits", 2, flags, |ctx| {
        let id = ctx.get_raw(1).as_i64()?;
        let byte = usize::try_from(id / 8).ok().and_then(|at| ctx.get_raw(0).as_blob().ok()?.get(at));
        Ok(id >= 0 && byte.is_some_and(|b| b >> (id % 8) & 1 == 1))
    })?;
    Ok(())
}

/// The TEMP trigger `vectors.on_connect` adds: an image delete removes its
/// `image_vec` row (a virtual table has no foreign keys). Skipped until both
/// tables exist; deliberately not persistent (see `vectors.py`).
fn add_vector_delete_trigger(conn: &Connection) -> Result<()> {
    let n: i64 = conn.query_row(
        "SELECT count(*) FROM sqlite_master WHERE name IN ('images', ?1)",
        [schema_sql::VECTOR_TABLE],
        |r| r.get(0),
    )?;
    if n == 2 {
        conn.execute_batch(schema_sql::VECTOR_DELETE_TRIGGER)?;
    }
    Ok(())
}

/// What [`migrate`] changed (for the log).
#[derive(Debug, Default, Clone)]
pub struct MigrateReport {
    pub renamed: Vec<String>,
    pub tables_created: Vec<String>,
    pub columns_added: Vec<String>,
    /// `Some(n)` when `images.dhash` was rebuilt; n damaged values cleared.
    pub dhash_rebuilt: Option<i64>,
    /// `Some(n)` when legacy `images.embedding` blobs were moved into `image_vec`.
    pub embeddings_moved: Option<usize>,
    /// The embedding model changed, so the stored vectors were dropped.
    pub vectors_reset: bool,
    /// Vector chunks put back under the rowid sqlite-vec reads them by (a sync
    /// before 2026.48.2 moved them).
    pub vector_chunks_fixed: usize,
    pub scales_copied: Option<usize>,
    /// Absolute paths turned into libraries and relative paths (one-way).
    pub paths: Option<libraries::PathsMigration>,
    /// Folders that became a library of their own (folders from before
    /// libraries could have several).
    pub library_groups_made: usize,
    /// `Some(rows)` when `model_warnings` was filled from `models.warning`.
    pub warning_codes: Option<usize>,
}

fn tables(conn: &Connection) -> Result<HashSet<String>> {
    let mut st = conn.prepare("SELECT name FROM sqlite_master WHERE type='table'")?;
    st.query_map([], |r| r.get(0))?.collect()
}

/// `(name, upper-cased declared type)` of each column.
fn columns(conn: &Connection, table: &str) -> Result<Vec<(String, String)>> {
    let mut st = conn.prepare(&format!("PRAGMA table_info(\"{table}\")"))?;
    st.query_map([], |r| Ok((r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?.unwrap_or_default().to_uppercase())))?
        .collect()
}

fn column_names(conn: &Connection, table: &str) -> Result<HashSet<String>> {
    Ok(columns(conn, table)?.into_iter().map(|(n, _)| n).collect())
}

/// The embedding store [`migrate`] prepares (`vectors.ensure_schema`).
#[derive(Debug, Clone)]
pub struct Vectors {
    /// Model the stored vectors must come from; others are discarded.
    pub model_id: String,
    pub dim: i64,
    /// `false` skips the step entirely, as Python does when it cannot load
    /// sqlite-vec: legacy `images.embedding` data then stays where it is.
    pub enabled: bool,
}

impl Default for Vectors {
    fn default() -> Self {
        Vectors { model_id: schema_sql::EMBED_MODEL_ID.into(), dim: schema_sql::EMBED_DIM, enabled: true }
    }
}

/// Bring the database at `path` to the current schema; see the module docs.
pub fn migrate(path: &Path, vectors: &Vectors) -> Result<MigrateReport> {
    let mut conn = open(path)?;
    let mut report = MigrateReport::default();

    let tx = conn.transaction()?;
    rename_old_schema(&tx, &mut report)?;
    tx.commit()?;

    let tx = conn.transaction()?;
    report.dhash_rebuilt = fix_dhash_affinity(&tx)?;
    tx.commit()?;

    let tx = conn.transaction()?;
    create_missing_tables(&tx, &mut report)?;
    tx.commit()?;

    if vectors.enabled {
        let tx = conn.transaction()?;
        ensure_vector_schema(&tx, vectors, &mut report)?;
        report.vector_chunks_fixed = fix_vector_chunk_rowids(&tx)?;
        tx.commit()?;
    }
    if report.embeddings_moved.is_some() {
        conn.execute_batch("VACUUM")?; // give the dropped blob columns' space back
    }

    let tx = conn.transaction()?;
    add_missing_columns(&tx, &mut report)?;
    tx.commit()?;

    if libraries::needs_migration(&conn)? {
        // Rebuilding `models` drops the old table: without this its rows'
        // images, tags and files would be deleted with it.
        conn.execute_batch("PRAGMA foreign_keys=OFF")?;
        let models = schema_sql::TABLES.iter().find(|t| t.name == "models").expect("the models table");
        let indexes: Vec<String> = models.indexes.iter().map(|i| strip_cr(i)).collect();
        let tx = conn.transaction()?;
        report.paths = libraries::migrate(&tx, &strip_cr(models.create), &indexes.iter().map(String::as_str).collect::<Vec<_>>())?;
        let broken: bool = tx.prepare("PRAGMA foreign_key_check")?.exists([])?;
        if broken {
            return Err(rusqlite::Error::InvalidQuery);
        }
        tx.commit()?;
        conn.execute_batch("PRAGMA foreign_keys=ON")?;
    }

    let tx = conn.transaction()?;
    report.library_groups_made = libraries::ensure_groups(&tx)?;
    tx.commit()?;

    let tx = conn.transaction()?;
    let index_count = |tx: &Transaction| tx.query_row("SELECT count(*) FROM sqlite_master WHERE type = 'index'", [], |r| r.get::<_, i64>(0));
    let indexes_before = index_count(&tx)?;
    for ddl in schema_sql::ENSURE_INDEXES {
        tx.execute_batch(ddl)?;
    }
    // Each is the start of a longer index, and costs every write.
    tx.execute_batch(
        "DROP INDEX IF EXISTS ix_models_release_year;
         DROP INDEX IF EXISTS ix_models_creator;
         DROP INDEX IF EXISTS ix_models_sculptor_id;
         DROP INDEX IF EXISTS ix_models_collection_id;
         DROP TABLE IF EXISTS filter_cache;",
    )?;
    // ANALYZE reads every table and index: minutes on a hard disk, on every start. It
    // runs (on a sample of each index) when there are no statistics yet or the schema
    // changed; otherwise `PRAGMA optimize` refreshes only the statistics gone stale.
    // As Python, a failed ANALYZE is ignored.
    let has_stats = tx.prepare("SELECT 1 FROM sqlite_master WHERE name = 'sqlite_stat1'")?.exists([])?;
    let changed = !report.tables_created.is_empty()
        || !report.columns_added.is_empty()
        || report.dhash_rebuilt.is_some()
        || report.paths.is_some()
        || index_count(&tx)? != indexes_before;
    let _ = tx.execute_batch(if has_stats && !changed { "PRAGMA analysis_limit = 1000; PRAGMA optimize" } else { "PRAGMA analysis_limit = 1000; ANALYZE" });
    // The bundled SQLite is built with STAT4 and Python's is not; drop the extra
    // statistics table so the file is the same whichever side migrated.
    tx.execute_batch("DROP TABLE IF EXISTS sqlite_stat4")?;
    tx.commit()?;

    let tx = conn.transaction()?;
    if column_names(&tx, "models")?.contains("scale_id") {
        report.scales_copied = Some(tx.execute(
            "INSERT OR IGNORE INTO model_scales (model_id, scale_id) \
             SELECT id, scale_id FROM models WHERE scale_id IS NOT NULL",
            [],
        )?);
    }
    tx.commit()?;

    let tx = conn.transaction()?;
    tx.execute_batch("DROP VIEW IF EXISTS models_view")?;
    tx.execute_batch(&strip_cr(schema_sql::MODELS_VIEW))?;
    report.warning_codes = warnings::ensure(&tx)?;
    tx.commit()?;

    conn.close().map_err(|(_, e)| e)?;
    Ok(report)
}

/// The generated DDL must reach SQLite with `\n` line ends, as Python sends it.
fn strip_cr(sql: &str) -> String {
    sql.replace('\r', "")
}

/// `_migrate_schema`: one-time renames, each applied only if still needed.
fn rename_old_schema(tx: &Transaction, report: &mut MigrateReport) -> Result<()> {
    let mut t = tables(tx)?;
    let run = |sql: &str, report: &mut MigrateReport| -> Result<()> {
        tx.execute_batch(sql)?;
        report.renamed.push(sql.to_string());
        Ok(())
    };
    if t.contains("categories") && !t.contains("collections") {
        run("ALTER TABLE categories RENAME TO collections", report)?;
        t.remove("categories");
        t.insert("collections".into());
    }
    if t.contains("subcategories") && !t.contains("subcollections") {
        run("ALTER TABLE subcategories RENAME TO subcollections", report)?;
        t.remove("subcategories");
        t.insert("subcollections".into());
    }
    if t.contains("subcollections") {
        let cols = column_names(tx, "subcollections")?;
        if cols.contains("category_id") && !cols.contains("collection_id") {
            run("ALTER TABLE subcollections RENAME COLUMN category_id TO collection_id", report)?;
        }
    }
    if t.contains("models") {
        for (old, new) in [("author", "creator"), ("category_id", "collection_id"), ("subcategory_id", "subcollection_id")] {
            let cols = column_names(tx, "models")?;
            if cols.contains(old) && !cols.contains(new) {
                run(&format!("ALTER TABLE models RENAME COLUMN {old} TO {new}"), report)?;
            }
        }
        // Only the PyQt app wrote the old wording, and its databases still have
        // `archive_path`: a library moved to libraries is not scanned again on every start.
        if libraries::needs_migration(tx)? {
            tx.execute(
                "UPDATE models SET warning = REPLACE(warning, 'Archive inside archive', 'Nested archives') \
                 WHERE warning LIKE '%Archive inside archive%'",
                [],
            )?;
        }
    }
    Ok(())
}

/// `_fix_dhash_affinity`: `Some(damaged values cleared)` when the column was rebuilt.
fn fix_dhash_affinity(tx: &Transaction) -> Result<Option<i64>> {
    let decl = columns(tx, "images")?.into_iter().find(|(n, _)| n == "dhash").map(|(_, d)| d);
    let Some(decl) = decl else { return Ok(None) };
    if ["CHAR", "CLOB", "TEXT"].iter().any(|k| decl.contains(k)) {
        return Ok(None);
    }
    let damaged: i64 =
        tx.query_row("SELECT count(*) FROM images WHERE typeof(dhash) IN ('integer', 'real')", [], |r| r.get(0))?;
    tx.execute_batch(
        "DROP INDEX IF EXISTS ix_images_dhash;
         ALTER TABLE images RENAME COLUMN dhash TO dhash_old;
         ALTER TABLE images ADD COLUMN dhash VARCHAR(32);
         UPDATE images SET dhash = dhash_old WHERE typeof(dhash_old) = 'text';
         ALTER TABLE images DROP COLUMN dhash_old;",
    )?;
    Ok(Some(damaged))
}

/// `create_all`: each missing table with the indexes created alongside it.
fn create_missing_tables(tx: &Transaction, report: &mut MigrateReport) -> Result<()> {
    let existing = tables(tx)?;
    for t in schema_sql::TABLES {
        if existing.contains(t.name) {
            continue;
        }
        tx.execute_batch(&strip_cr(t.create))?;
        for ix in t.indexes {
            tx.execute_batch(&strip_cr(ix))?;
        }
        report.tables_created.push(t.name.to_string());
    }
    Ok(())
}

/// `vectors.ensure_schema`: the vec0 table for the current embedding model, and
/// the one-time move of legacy `images.embedding` blobs into it.
/// `image_vec_vector_chunks00` keys its rows by a column named `rowid` (not an
/// `INTEGER PRIMARY KEY`, so not the real rowid), and sqlite-vec opens their
/// blobs by the real one. Syncs before 2026.48.2 gave the rows they replaced new
/// real rowids: put every row back under its column's value.
fn fix_vector_chunk_rowids(tx: &Transaction) -> Result<usize> {
    let chunks = format!("{}_vector_chunks00", schema_sql::VECTOR_TABLE);
    if !tables(tx)?.contains(&chunks) {
        return Ok(0);
    }
    tx.execute_batch(&format!(
        "CREATE TEMP TABLE moved_chunks AS SELECT rowid AS r, vectors FROM \"{chunks}\" WHERE _rowid_ <> rowid;
         DELETE FROM \"{chunks}\" WHERE _rowid_ <> rowid;
         INSERT INTO \"{chunks}\" (_rowid_, rowid, vectors) SELECT r, r, vectors FROM temp.moved_chunks;"
    ))?;
    let n = tx.query_row("SELECT count(*) FROM temp.moved_chunks", [], |r| r.get::<_, i64>(0))?;
    tx.execute_batch("DROP TABLE temp.moved_chunks")?;
    Ok(n as usize)
}

fn ensure_vector_schema(tx: &Transaction, v: &Vectors, report: &mut MigrateReport) -> Result<()> {
    use schema_sql::{VECTOR_INFO, VECTOR_TABLE};
    let (model, dim) = (v.model_id.as_str(), v.dim);
    tx.execute_batch(schema_sql::VECTOR_INFO_CREATE)?;
    let stored: Option<(String, i64)> = tx
        .query_row(&format!("SELECT model, dim FROM {VECTOR_INFO}"), [], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    let exists: bool = tx
        .query_row("SELECT 1 FROM sqlite_master WHERE name = ?1", [VECTOR_TABLE], |_| Ok(()))
        .optional()?
        .is_some();
    if exists && stored.as_ref().map(|(m, d)| (m.as_str(), *d)) != Some((model, dim)) {
        tx.execute_batch(&format!("DROP TABLE {VECTOR_TABLE}"))?;
        report.vectors_reset = true;
    }
    // `schema_sql::VECTOR_TABLE_CREATE` with this dimension.
    tx.execute_batch(&format!(
        "CREATE VIRTUAL TABLE IF NOT EXISTS {VECTOR_TABLE} USING vec0(image_id INTEGER PRIMARY KEY, embedding float[{dim}] distance_metric=cosine)"
    ))?;
    tx.execute(&format!("DELETE FROM {VECTOR_INFO}"), [])?;
    tx.execute(&format!("INSERT INTO {VECTOR_INFO} VALUES (?1, ?2)"), params![model, dim])?;

    let cols = column_names(tx, "images")?;
    if cols.contains("embedding") {
        let has_model = cols.contains("embedding_model");
        let filter = if has_model { "AND embedding_model = ?2" } else { "" };
        let sql = format!(
            "INSERT INTO {VECTOR_TABLE}(image_id, embedding) SELECT id, embedding FROM images \
             WHERE embedding IS NOT NULL AND length(embedding) = ?1 {filter}"
        );
        let moved = if has_model {
            tx.execute(&sql, params![dim * 4, model])?
        } else {
            tx.execute(&sql, params![dim * 4])?
        };
        tx.execute_batch("ALTER TABLE images DROP COLUMN embedding")?;
        if has_model {
            tx.execute_batch("ALTER TABLE images DROP COLUMN embedding_model")?;
        }
        report.embeddings_moved = Some(moved);
    }
    Ok(())
}

/// `ALTER TABLE ... ADD COLUMN` for each column a table lacks.
fn add_missing_columns(tx: &Transaction, report: &mut MigrateReport) -> Result<()> {
    let existing_tables = tables(tx)?;
    let mut cache: std::collections::HashMap<&str, HashSet<String>> = std::collections::HashMap::new();
    for &(table, column, ddl) in schema_sql::ADD_COLUMNS {
        if !existing_tables.contains(table) {
            continue;
        }
        if !cache.contains_key(table) {
            cache.insert(table, column_names(tx, table)?);
        }
        if cache[table].contains(column) {
            continue;
        }
        tx.execute_batch(ddl)?;
        cache.get_mut(table).unwrap().insert(column.to_string());
        report.columns_added.push(format!("{table}.{column}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joined_paths_stay_below_their_root() {
        let conn = Connection::open_in_memory().unwrap();
        add_path_functions(&conn).unwrap();
        let join = |f: &str, rel: &str| -> Option<String> { conn.query_row(&format!("SELECT {f}('/srv/stl', ?1)"), [rel], |r| r.get(0)).unwrap() };
        assert_eq!(join("posix_join", "Studio/a.zip").as_deref(), Some("/srv/stl/Studio/a.zip"));
        assert_eq!(join("posix_join", "").as_deref(), Some("/srv/stl"), "a folder: the root");
        assert!(join("path_join", "Studio/a.zip").is_some());
        assert!(join("path_join", "Studio/A.RAR").is_some());
        assert_eq!(join("path_join", ""), None, "an archive is never the root");
        assert_eq!(join("path_join", "server.db"), None, "an archive path names only archives");
        assert!(join("posix_join", "Studio.zip/folder").is_some(), "a folder is any folder");
        for bad in ["../server.db", "Studio/../../x", "/etc/passwd", "C:/Windows/x", "a//b"] {
            assert_eq!((join("path_join", bad), join("posix_join", bad)), (None, None), "{bad}");
        }
    }

    #[test]
    fn fresh_database_gets_the_whole_schema() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lib.db");
        let report = migrate(&path, &Vectors::default()).unwrap();
        assert!(report.tables_created.contains(&"models".to_string()));
        let conn = open(&path).unwrap();
        let t = tables(&conn).unwrap();
        for name in ["models", "images", "image_vec", "vector_store_info", "model_tags"] {
            assert!(t.contains(name), "{name}");
        }
        let v: String = conn.query_row("SELECT vec_version()", [], |r| r.get(0)).unwrap();
        assert_eq!(v, "v0.1.9");
        // A second run changes nothing.
        let again = migrate(&path, &Vectors::default()).unwrap();
        assert!(again.tables_created.is_empty() && again.columns_added.is_empty());
    }

    #[test]
    fn tags_and_scales_are_found_through_an_index() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lib.db");
        migrate(&path, &Vectors::default()).unwrap();
        let conn = open(&path).unwrap();
        let plan = |sql: &str| -> String {
            let mut st = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
            st.query_map([], |r| r.get::<_, String>(3)).unwrap().map(|r| r.unwrap()).collect::<Vec<_>>().join("; ")
        };
        for (sql, index) in [
            ("SELECT model_id FROM model_tags WHERE tag_id = 1", "ix_model_tags_tag"),
            ("SELECT model_id FROM model_scales WHERE scale_id = 1", "ix_model_scales_scale"),
        ] {
            let p = plan(sql);
            assert!(p.contains(index), "{sql}: {p}");
        }
    }

    #[test]
    fn moved_vector_chunks_are_put_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lib.db");
        migrate(&path, &Vectors::default()).unwrap();
        let conn = open(&path).unwrap();
        let v = |x: f32| (0..512).flat_map(|_| x.to_le_bytes()).collect::<Vec<u8>>();
        conn.execute("INSERT INTO image_vec (image_id, embedding) VALUES (1, ?1), (2, ?2)", params![v(1.0), v(0.5)]).unwrap();
        // What an old sync did: the chunk row replaced under a new real rowid.
        conn.execute_batch(
            "CREATE TEMP TABLE c AS SELECT rowid AS r, vectors FROM image_vec_vector_chunks00;
             DELETE FROM image_vec_vector_chunks00;
             INSERT INTO image_vec_vector_chunks00 (_rowid_, rowid, vectors) SELECT r + 100, r, vectors FROM temp.c;",
        )
        .unwrap();
        assert!(conn.execute("DELETE FROM image_vec WHERE image_id = 1", []).is_err(), "sqlite-vec cannot open the chunk");
        drop(conn);
        assert_eq!(migrate(&path, &Vectors::default()).unwrap().vector_chunks_fixed, 1);
        let conn = open(&path).unwrap();
        conn.execute("DELETE FROM image_vec WHERE image_id = 1", []).unwrap();
        let left: i64 = conn.query_row("SELECT image_id FROM image_vec WHERE embedding MATCH ?1 AND k = 1", [v(0.5)], |r| r.get(0)).unwrap();
        assert_eq!(left, 2);
        assert_eq!(migrate(&path, &Vectors::default()).unwrap().vector_chunks_fixed, 0, "nothing more to fix");
    }

    #[test]
    fn vector_ddl_matches_the_generated_one() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lib.db");
        migrate(&path, &Vectors::default()).unwrap();
        let sql: String = open(&path)
            .unwrap()
            .query_row("SELECT sql FROM sqlite_master WHERE name = 'image_vec'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(sql, schema_sql::VECTOR_TABLE_CREATE.replace(" IF NOT EXISTS", ""));
    }

    #[test]
    fn integer_dhash_column_is_rebuilt() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lib.db");
        {
            let c = Connection::open(&path).unwrap();
            c.execute_batch(
                "CREATE TABLE images (id INTEGER PRIMARY KEY, model_id INTEGER NOT NULL, filename VARCHAR(512), dhash INTEGER);
                 INSERT INTO images VALUES (1, 1, 'a', 'abcd'), (2, 1, 'b', '0000123');",
            )
            .unwrap();
        }
        let report = migrate(&path, &Vectors::default()).unwrap();
        assert_eq!(report.dhash_rebuilt, Some(1));
        let c = open(&path).unwrap();
        let rows: Vec<Option<String>> =
            c.prepare("SELECT dhash FROM images ORDER BY id").unwrap().query_map([], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect();
        assert_eq!(rows, vec![Some("abcd".into()), None]);
    }
}
