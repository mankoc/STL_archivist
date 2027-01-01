//! Warning codes: `model_warnings (model_id, code, detail)`, one row per warning of a model.
//!
//! `models.warning` stays the stored form (one line per warning: sidecars, sync and older
//! data directories read it, and every check writes it). Two triggers derive the codes from
//! it on every insert and change, whoever writes, so filters and counts go by code and a
//! warning can be reworded or translated without breaking them. [`ensure`] (run by
//! `migrate`) makes the triggers and fills the table again when they were missing or made
//! otherwise.

use std::sync::LazyLock;

use rusqlite::{Connection, Result};

use super::crawl::{WARNING_LOW_COMPRESSION, WARNING_UNREADABLE};
use super::names::{WARNING_MISMATCH, WARNING_NEEDS};
use crate::rules::{WARNING_NESTED, WARNING_NO_IMAGES, WARNING_NO_PRINTABLE, WARNING_PRESUPPORTED};

const PRESUPPORTED: &str = "presupported";
/// The name clients use for [`crate::rules::WARNING_NO_IMAGES`].
pub const NO_IMAGES: &str = "no_images";
const NESTED: &str = "nested";
const NO_PRINTABLE: &str = "no_printable";
const LOW_COMPRESSION: &str = "low_compression";
const UNREADABLE: &str = "unreadable";
const NAME_MISMATCH: &str = "name_mismatch";
/// The line is [`WARNING_NEEDS`] and the fields: the fields are its detail.
const NAME_NEEDS: &str = "name_needs";

/// Every code and the text of its line (the start of it for [`NAME_NEEDS`]), in the filter
/// pane's order.
pub const CODES: &[(&str, &str)] = &[
    (PRESUPPORTED, WARNING_PRESUPPORTED),
    (NO_IMAGES, WARNING_NO_IMAGES),
    (NESTED, WARNING_NESTED),
    (NO_PRINTABLE, WARNING_NO_PRINTABLE),
    (LOW_COMPRESSION, WARNING_LOW_COMPRESSION),
    (UNREADABLE, WARNING_UNREADABLE),
    (NAME_MISMATCH, WARNING_MISMATCH),
    (NAME_NEEDS, WARNING_NEEDS),
];

/// The code a filter value names: a code, or the text of its line (filters saved before codes).
pub fn code_of(value: &str) -> Option<&'static str> {
    CODES.iter().find(|(code, line)| *code == value || *line == value).map(|(code, _)| *code)
}

/// `(id, archive path)` of those of the models `ids` that have the presupport warning and whose
/// archive is not missing, by path.
pub fn presupported_models(conn: &Connection, ids: &[i64]) -> Result<Vec<(i64, String)>> {
    let path = super::schema_sql::archive_path_sql("models");
    let mut st = conn.prepare(&format!(
        "SELECT id, {path} AS archive FROM models WHERE id IN (SELECT value FROM json_each(?1)) AND is_missing IS NOT 1 \
         AND archive IS NOT NULL AND id IN (SELECT model_id FROM model_warnings WHERE code = {}) ORDER BY archive",
        literal(PRESUPPORTED)
    ))?;
    st.query_map([super::id_json(ids)], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
}

fn literal(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// `SELECT <id>, code, detail` for each code whose line is in `w` (`from`: more tables).
fn select(id: &str, w: &str, from: &str) -> String {
    let lines = CODES
        .iter()
        .map(|(code, line)| format!("SELECT {} AS code, {} AS line", literal(code), literal(line)))
        .collect::<Vec<_>>()
        .join(" UNION ALL ");
    let rest = format!("substr({w}, instr({w}, c.line) + length(c.line))");
    format!(
        "SELECT {id}, c.code, CASE WHEN c.code = {needs} THEN rtrim(CASE WHEN instr({rest}, char(10)) > 0 \
         THEN substr({rest}, 1, instr({rest}, char(10)) - 1) ELSE {rest} END, char(13)) END \
         FROM {from}({lines}) AS c WHERE instr({w}, c.line) > 0",
        needs = literal(NAME_NEEDS),
    )
}

/// The library's triggers: `(name, sql)`, as `sqlite_schema` keeps them.
static TRIGGERS: LazyLock<Vec<(&'static str, String)>> = LazyLock::new(|| {
    let body = format!(
        "BEGIN DELETE FROM model_warnings WHERE model_id = new.id; \
         INSERT INTO model_warnings (model_id, code, detail) {}; END",
        select("new.id", "new.warning", "")
    );
    vec![
        ("model_warnings_insert", format!("CREATE TRIGGER model_warnings_insert AFTER INSERT ON models {body}")),
        (
            "model_warnings_update",
            format!("CREATE TRIGGER model_warnings_update AFTER UPDATE OF warning ON models WHEN old.warning IS NOT new.warning {body}"),
        ),
    ]
});

/// Whether `name` is one of the library's triggers, made as this version makes it.
pub fn is_ours(name: &str, sql: &str) -> bool {
    TRIGGERS.iter().any(|(n, s)| *n == name && s == sql)
}

/// Make the triggers and fill `model_warnings` from `models.warning` when a trigger was missing
/// or made otherwise: `Some(rows)` when it was filled.
pub fn ensure(conn: &Connection) -> Result<Option<usize>> {
    let mut current = true;
    for (name, sql) in TRIGGERS.iter() {
        let stored: Option<String> = conn
            .query_row("SELECT sql FROM main.sqlite_schema WHERE type = 'trigger' AND name = ?1", [name], |r| r.get(0))
            .map(Some)
            .or_else(|e| if e == rusqlite::Error::QueryReturnedNoRows { Ok(None) } else { Err(e) })?;
        current &= stored.as_deref() == Some(sql.as_str());
    }
    if current {
        return Ok(None);
    }
    for (name, sql) in TRIGGERS.iter() {
        conn.execute_batch(&format!("DROP TRIGGER IF EXISTS main.{name}; {sql}"))?;
    }
    conn.execute("DELETE FROM model_warnings", [])?;
    let rows = conn.execute(
        &format!(
            "INSERT INTO model_warnings (model_id, code, detail) {}",
            select("m.id", "m.warning", "models AS m, ").replace("WHERE ", "WHERE m.warning IS NOT NULL AND ")
        ),
        [],
    )?;
    Ok(Some(rows))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library() -> (tempfile::TempDir, Connection) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("models.db");
        super::super::migrate(&path, &super::super::Vectors::default()).unwrap();
        let conn = super::super::open(&path).unwrap();
        conn.execute("INSERT INTO libraries (uuid, name, root) VALUES ('u1', 'L', '/lib')", []).unwrap();
        (dir, conn)
    }

    fn codes(conn: &Connection, id: i64) -> Vec<(String, Option<String>)> {
        conn.prepare("SELECT code, detail FROM model_warnings WHERE model_id = ?1 ORDER BY code")
            .unwrap()
            .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<_>>()
            .unwrap()
    }

    fn insert(conn: &Connection, id: i64, warning: Option<&str>) {
        conn.execute(
            "INSERT INTO models (id, title, library_id, rel_path, archive_hash, warning, is_missing, to_print) \
             VALUES (?1, 'm', 1, ?2, 'h', ?3, 0, 0)",
            rusqlite::params![id, format!("m{id}.zip"), warning],
        )
        .unwrap();
    }

    #[test]
    fn every_write_of_the_text_gives_its_codes() {
        let (_dir, conn) = library();
        let text = format!("{WARNING_NO_IMAGES}\n{WARNING_NEEDS}date, creator\n{WARNING_UNREADABLE}");
        insert(&conn, 1, Some(&text));
        insert(&conn, 2, None);
        let some = |c: &str, d: Option<&str>| (c.to_string(), d.map(str::to_string));
        assert_eq!(codes(&conn, 1), [some(NAME_NEEDS, Some("date, creator")), some(NO_IMAGES, None), some(UNREADABLE, None)]);
        assert!(codes(&conn, 2).is_empty());

        conn.execute("UPDATE models SET warning = ?1 WHERE id = 1", [format!("{WARNING_NEEDS}date\r")]).unwrap();
        assert_eq!(codes(&conn, 1), [some(NAME_NEEDS, Some("date"))]);
        conn.execute("UPDATE models SET warning = ?1 WHERE id = 2", [WARNING_NESTED]).unwrap();
        assert_eq!(codes(&conn, 2), [some(NESTED, None)]);
        conn.execute("UPDATE models SET warning = NULL WHERE id = 2", []).unwrap();
        assert!(codes(&conn, 2).is_empty());
        conn.execute("DELETE FROM models WHERE id = 1", []).unwrap();
        assert!(codes(&conn, 1).is_empty(), "removed with the model");
    }

    #[test]
    fn migrate_fills_the_codes_of_older_rows_once() {
        let (dir, conn) = library();
        conn.execute_batch("DROP TRIGGER model_warnings_insert; DROP TRIGGER model_warnings_update;").unwrap();
        insert(&conn, 1, Some(&format!("{WARNING_PRESUPPORTED}\nArchive with supports")));
        assert!(codes(&conn, 1).is_empty());
        drop(conn);
        let path = dir.path().join("models.db");
        super::super::migrate(&path, &super::super::Vectors::default()).unwrap();
        let conn = super::super::open(&path).unwrap();
        assert_eq!(codes(&conn, 1), [(PRESUPPORTED.to_string(), None)], "an unknown line has no code");
        assert_eq!(ensure(&conn).unwrap(), None, "current triggers: nothing to do");
        for (name, sql) in TRIGGERS.iter() {
            let stored: String = conn.query_row("SELECT sql FROM sqlite_schema WHERE name = ?1", [name], |r| r.get(0)).unwrap();
            assert!(is_ours(name, &stored), "{sql}");
        }
    }

    #[test]
    fn filter_values_name_codes_or_lines() {
        assert_eq!(code_of(NO_IMAGES), Some(NO_IMAGES));
        assert_eq!(code_of(WARNING_NO_IMAGES), Some(NO_IMAGES));
        assert_eq!(code_of("Archive with supports"), None);
    }
}
