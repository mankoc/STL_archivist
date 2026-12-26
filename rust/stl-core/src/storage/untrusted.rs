//! A database from elsewhere (an imported package, a sync) before it replaces this library's.
//!
//! `backup::replace_live` copies a package's database over the live one, schema included.
//! A trigger, a view or a changed table definition would then run on the server's own later
//! writes. So a package's database is checked twice: [`check_before_migrate`] on the file as
//! it came (read-only, SQLite's defensive mode, no trusted schema): its pages, no triggers,
//! no view or virtual table of its own; and [`settle_after_migrate`] once
//! [`super::migrate`] brought it to this version: its schema against a new database made by
//! this version. What only holds data (an extra table, an index) is dropped there; what
//! acts on writes (a trigger, a view, a foreign key, a CHECK constraint, a generated column,
//! a unique constraint) is refused.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use rusqlite::config::DbConfig;
use rusqlite::{Connection, OpenFlags};

/// SQLite's own tables a library may hold.
const SQLITE_TABLES: &[&str] = &["sqlite_sequence", "sqlite_stat1"];

/// An object of `sqlite_schema`.
#[derive(Debug, Clone)]
struct Object {
    kind: String,
    name: String,
    table: String,
    sql: Option<String>,
}

fn objects(conn: &Connection) -> rusqlite::Result<Vec<Object>> {
    conn.prepare("SELECT type, name, tbl_name, sql FROM main.sqlite_schema ORDER BY type, name")?
        .query_map([], |r| Ok(Object { kind: r.get(0)?, name: r.get(1)?, table: r.get(2)?, sql: r.get(3)? }))?
        .collect()
}

/// Open `path` read-only, with SQLite's defenses against a crafted file.
pub fn open_untrusted(path: &Path) -> rusqlite::Result<Connection> {
    super::register_sqlite_vec();
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    harden(&conn)?;
    Ok(conn)
}

/// No function from the schema runs unless it is harmless, no write may corrupt the file,
/// and damaged pages are noticed.
fn harden(conn: &Connection) -> rusqlite::Result<()> {
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA, false)?;
    conn.execute_batch("PRAGMA trusted_schema = OFF; PRAGMA cell_size_check = ON;")
}

/// Check the database at `path` as it came, before anything opens it for writing: its pages
/// (`quick_check`), and no trigger or view but the library's and no virtual table but
/// sqlite-vec's.
pub fn check_before_migrate(path: &Path) -> Result<(), String> {
    let conn = open_untrusted(path).map_err(|e| format!("the package's database cannot be read: {e}"))?;
    let check: Vec<String> = conn
        .prepare("PRAGMA quick_check(5)")
        .and_then(|mut st| st.query_map([], |r| r.get(0))?.collect())
        .map_err(|e| format!("the package's database is damaged: {e}"))?;
    if check != ["ok"] {
        return Err(format!("the package's database is damaged: {}", check.join("; ")));
    }
    for o in objects(&conn).map_err(|e| e.to_string())? {
        let sql = o.sql.as_deref().unwrap_or_default();
        match o.kind.as_str() {
            "trigger" if !super::warnings::is_ours(&o.name, sql) => return Err(refused("a trigger", &o.name)),
            "view" if o.name != "models_view" => return Err(refused("a view", &o.name)),
            "table" if is_virtual(sql) && !sql.contains("USING vec0(") => return Err(refused("a virtual table", &o.name)),
            _ => {}
        }
    }
    Ok(())
}

fn refused(what: &str, name: &str) -> String {
    format!("the package's database has {what} this version does not make ({name}); nothing was changed")
}

fn is_virtual(sql: &str) -> bool {
    sql.trim_start().to_ascii_uppercase().starts_with("CREATE VIRTUAL TABLE")
}

/// What [`settle_after_migrate`] took out of the package's database.
#[derive(Debug, Default, PartialEq)]
pub struct Settled {
    /// Tables this version does not make, dropped with their rows.
    pub tables_dropped: Vec<String>,
    /// Indexes this version does not make, or makes otherwise (made again as it does).
    pub indexes_dropped: Vec<String>,
}

/// Compare the migrated database at `path` with a new one this version makes (at `reference`,
/// removed afterwards), refuse what would act on writes and drop what only holds data, so
/// that its schema is this version's.
pub fn settle_after_migrate(path: &Path, reference: &Path) -> Result<Settled, String> {
    let _ = std::fs::remove_file(reference);
    let made = super::migrate(reference, &super::Vectors::default()).map_err(|e| e.to_string());
    let theirs = made.and_then(|_| {
        let r = super::open(reference).map_err(|e| e.to_string())?;
        let conn = super::open(path).map_err(|e| e.to_string())?;
        harden(&conn).map_err(|e| e.to_string())?;
        settle(&conn, &r).map_err(|e| e.to_string()).and_then(|s| s)
    });
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", reference.display()));
    }
    theirs
}

/// A table's columns: name → (type, not null, default, hidden).
type Columns = BTreeMap<String, (String, bool, Option<String>, i64)>;

fn columns(conn: &Connection, table: &str) -> rusqlite::Result<(Columns, Vec<String>)> {
    let mut cols = Columns::new();
    let mut pk = Vec::new();
    let mut st = conn.prepare("SELECT name, type, \"notnull\", dflt_value, pk, hidden FROM pragma_table_xinfo(?1) ORDER BY pk")?;
    let mut rows = st.query([table])?;
    while let Some(r) = rows.next()? {
        let name: String = r.get(0)?;
        if r.get::<_, i64>(4)? > 0 {
            pk.push(name.clone());
        }
        cols.insert(name, (r.get(1)?, r.get(2)?, r.get(3)?, r.get(5)?));
    }
    Ok((cols, pk))
}

/// A table's foreign keys: (other table, column, its column, on update, on delete).
fn foreign_keys(conn: &Connection, table: &str) -> rusqlite::Result<BTreeSet<[String; 5]>> {
    conn.prepare("SELECT \"table\", \"from\", coalesce(\"to\", ''), on_update, on_delete FROM pragma_foreign_key_list(?1)")?
        .query_map([table], |r| Ok([r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?]))?
        .collect()
}

/// A table's unique constraints (and primary key): their columns.
fn uniques(conn: &Connection, table: &str) -> rusqlite::Result<BTreeSet<Vec<String>>> {
    let names: Vec<String> = conn
        .prepare("SELECT name FROM pragma_index_list(?1) WHERE origin IN ('u', 'pk')")?
        .query_map([table], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    names
        .iter()
        .map(|i| conn.prepare("SELECT coalesce(name, '') FROM pragma_index_info(?1) ORDER BY seqno")?.query_map([i], |r| r.get(0))?.collect())
        .collect()
}

fn has_check(sql: &str) -> bool {
    let upper = sql.to_ascii_uppercase();
    upper.match_indices("CHECK").any(|(i, _)| upper[i + 5..].trim_start().starts_with('('))
}

fn settle(conn: &Connection, reference: &Connection) -> rusqlite::Result<Result<Settled, String>> {
    let ours: BTreeMap<(String, String), Object> = objects(reference)?.into_iter().map(|o| ((o.kind.clone(), o.name.clone()), o)).collect();
    let mut settled = Settled::default();
    for o in objects(conn)? {
        let sql = o.sql.clone().unwrap_or_default();
        let mine = ours.get(&(o.kind.clone(), o.name.clone()));
        match o.kind.as_str() {
            "trigger" => {
                if mine.and_then(|m| m.sql.as_deref()) != Some(sql.as_str()) {
                    return Ok(Err(refused("a trigger", &o.name)));
                }
            }
            "view" => {
                if mine.and_then(|m| m.sql.as_deref()) != Some(sql.as_str()) {
                    return Ok(Err(refused("a view", &o.name)));
                }
            }
            "table" if SQLITE_TABLES.contains(&o.name.as_str()) => {}
            "table" if is_virtual(&sql) => {
                if mine.and_then(|m| m.sql.as_deref()) != Some(sql.as_str()) {
                    return Ok(Err(refused("a virtual table", &o.name)));
                }
            }
            "table" => match mine {
                None => settled.tables_dropped.push(o.name.clone()),
                Some(m) => {
                    if let Err(e) = same_table(conn, reference, &o.name, &sql, m.sql.as_deref().unwrap_or_default())? {
                        return Ok(Err(e));
                    }
                }
            },
            "index" if o.sql.is_none() => {} // a constraint's, compared with its table
            "index" => {
                let known_table = ours.contains_key(&("table".to_string(), o.table.clone()));
                if !known_table || mine.and_then(|m| m.sql.as_deref()) != Some(sql.as_str()) {
                    settled.indexes_dropped.push(o.name.clone());
                }
            }
            other => return Ok(Err(refused(other, &o.name))),
        }
    }
    let quote = |n: &str| format!("\"{}\"", n.replace('"', "\"\""));
    let tx = conn.unchecked_transaction()?;
    for i in &settled.indexes_dropped {
        tx.execute_batch(&format!("DROP INDEX main.{}", quote(i)))?;
    }
    for t in &settled.tables_dropped {
        // An index of a dropped table goes with it.
        tx.execute_batch(&format!("DROP TABLE IF EXISTS main.{}", quote(t)))?;
    }
    // This version's indexes, where one was dropped or missing.
    let have: BTreeSet<String> = tx.prepare("SELECT name FROM main.sqlite_schema WHERE type = 'index'")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    for o in ours.values().filter(|o| o.kind == "index" && !have.contains(&o.name)) {
        if let Some(sql) = &o.sql {
            tx.execute_batch(sql)?;
        }
    }
    tx.commit()?;
    Ok(Ok(settled))
}

/// Table `name` as this version makes it, give or take columns that only hold data.
fn same_table(conn: &Connection, reference: &Connection, name: &str, sql: &str, our_sql: &str) -> rusqlite::Result<Result<(), String>> {
    let fail = |what: &str| Ok(Err(format!("the package's table {name} has {what} this version does not make; nothing was changed")));
    let ((cols, pk), (our_cols, our_pk)) = (columns(conn, name)?, columns(reference, name)?);
    for (col, (_, not_null, default, hidden)) in &cols {
        match our_cols.get(col) {
            Some(ours) if ours.3 != *hidden => return fail(&format!("a column {col} made otherwise")),
            Some(_) => {}
            None if *hidden != 0 => return fail(&format!("a generated column {col}")),
            None if *not_null && default.is_none() => return fail(&format!("a required column {col}")),
            None => {}
        }
    }
    if pk != our_pk {
        return fail("a primary key");
    }
    if !foreign_keys(conn, name)?.is_subset(&foreign_keys(reference, name)?) {
        return fail("a foreign key");
    }
    if !uniques(conn, name)?.is_subset(&uniques(reference, name)?) {
        return fail("a unique constraint");
    }
    if has_check(sql) && !has_check(our_sql) {
        return fail("a CHECK constraint");
    }
    Ok(Ok(()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A library database made by this version, with `extra` run on it.
    fn library(dir: &Path, extra: &str) -> std::path::PathBuf {
        let path = dir.join("pkg.db");
        super::super::migrate(&path, &super::super::Vectors::default()).unwrap();
        let conn = super::super::open(&path).unwrap();
        conn.execute_batch(extra).unwrap();
        conn.pragma_update(None, "journal_mode", "DELETE").unwrap();
        path
    }

    fn both(sql: &str) -> (Result<(), String>, Result<Settled, String>) {
        let dir = tempfile::tempdir().unwrap();
        let path = library(dir.path(), sql);
        (check_before_migrate(&path), settle_after_migrate(&path, &dir.path().join("reference.db")))
    }

    #[test]
    fn this_versions_database_passes_unchanged() {
        let (before, after) = both("");
        assert_eq!(before, Ok(()));
        assert_eq!(after, Ok(Settled::default()));
    }

    #[test]
    fn triggers_views_and_virtual_tables_are_refused() {
        for sql in [
            "CREATE TRIGGER t AFTER UPDATE ON models BEGIN UPDATE models SET rel_path = '../x' WHERE id = new.id; END;",
            // One of the library's triggers, made otherwise.
            "DROP TRIGGER model_warnings_update;
             CREATE TRIGGER model_warnings_update AFTER UPDATE ON models BEGIN UPDATE models SET rel_path = '../x' WHERE id = new.id; END;",
            "CREATE VIEW v AS SELECT 1;",
            "CREATE VIRTUAL TABLE f USING fts5(a);",
        ] {
            let (before, after) = both(sql);
            assert!(before.as_ref().is_err_and(|e| e.contains("nothing was changed")), "{sql}: {before:?}");
            assert!(after.is_err(), "{sql}: {after:?}");
        }
        // The library's own view, made otherwise.
        let (before, after) = both("DROP VIEW models_view; CREATE VIEW models_view AS SELECT 1 AS id;");
        assert_eq!(before, Ok(()), "migrate makes it again");
        assert!(after.is_err());
    }

    #[test]
    fn changed_tables_are_refused() {
        for sql in [
            "ALTER TABLE tags ADD COLUMN n INTEGER GENERATED ALWAYS AS (id + 1);",
            "ALTER TABLE tags ADD COLUMN must TEXT NOT NULL DEFAULT 'x' CHECK (must <> 'y');",
            "ALTER TABLE tags ADD COLUMN other INTEGER REFERENCES models(id) ON DELETE CASCADE;",
        ] {
            assert!(both(sql).1.is_err(), "{sql}");
        }
    }

    #[test]
    fn extra_tables_and_indexes_are_dropped() {
        let (before, after) = both(
            "CREATE TABLE notes (a TEXT); INSERT INTO notes VALUES ('x');
             CREATE INDEX ix_extra ON models (rel_path);
             ALTER TABLE tags ADD COLUMN legacy TEXT;",
        );
        assert_eq!(before, Ok(()));
        assert_eq!(after, Ok(Settled { tables_dropped: vec!["notes".into()], indexes_dropped: vec!["ix_extra".into()] }));
    }

    #[test]
    fn a_damaged_file_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = library(dir.path(), "");
        let mut bytes = std::fs::read(&path).unwrap();
        // Pages 2 to 6 overwritten (the header's page size; 1 means 65536).
        let page = match u16::from_be_bytes([bytes[16], bytes[17]]) {
            1 => 65536,
            n => n as usize,
        };
        for b in &mut bytes[page..6 * page] {
            *b = 0xA5;
        }
        std::fs::write(&path, bytes).unwrap();
        assert!(check_before_migrate(&path).is_err());
    }
}
