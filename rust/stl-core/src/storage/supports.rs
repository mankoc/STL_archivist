//! What is known of the supports of archives' files besides their names, by the name in the
//! archive: the files someone marked as false positives of the presupport detection
//! (`not_presupported`), and those whose shape has supports (`found_supports`, with the CRC-32
//! of the file looked at; the *check for supports*). Everything that detects presupports takes
//! them as [`Marks`].

use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension, Transaction, params};

use super::Result;
use crate::rescan::{self, Options};
use crate::rules::Marks;

/// What is known of the model's files.
pub fn marks(conn: &Connection, model_id: i64) -> Result<Marks> {
    let mut st = conn.prepare_cached("SELECT name FROM not_presupported WHERE model_id = ?1")?;
    let dismissed = st.query_map([model_id], |r| r.get(0))?.collect::<Result<_>>()?;
    let mut st = conn.prepare_cached("SELECT name, crc FROM found_supports WHERE model_id = ?1")?;
    let found = st.query_map([model_id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_>>()?;
    Ok(Marks { dismissed, found })
}

/// That of every model there is something known of.
pub fn all_marks(conn: &Connection) -> Result<HashMap<i64, Marks>> {
    let mut out: HashMap<i64, Marks> = HashMap::new();
    let mut st = conn.prepare("SELECT model_id, name, NULL FROM not_presupported UNION ALL SELECT model_id, name, crc FROM found_supports")?;
    for row in st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))? {
        let (id, name, crc): (i64, String, Option<u32>) = row?;
        let marks = out.entry(id).or_default();
        match crc {
            Some(crc) => drop(marks.found.insert(name, crc)),
            None => drop(marks.dismissed.insert(name)),
        }
    }
    Ok(out)
}

/// [`all_marks`] by the `relpath::path_key` of the models' archives.
pub fn marks_by_path(conn: &Connection) -> Result<HashMap<String, Marks>> {
    let mut marks = all_marks(conn)?;
    let mut st = conn.prepare(&format!(
        "SELECT id, {} FROM models WHERE id IN (SELECT model_id FROM not_presupported UNION SELECT model_id FROM found_supports)",
        super::schema_sql::archive_path_sql("models")
    ))?;
    let rows: Vec<(i64, Option<String>)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_>>()?;
    Ok(rows.into_iter().filter_map(|(id, path)| Some((crate::relpath::path_key(&path?), marks.remove(&id)?))).collect())
}

/// Record that the files `names` are not presupported, and nothing else.
pub(crate) fn insert_dismissed(tx: &Transaction, model_id: i64, names: &[String]) -> Result<()> {
    let mut st = tx.prepare_cached("INSERT OR IGNORE INTO not_presupported (model_id, name) VALUES (?1, ?2)")?;
    names.iter().try_for_each(|n| st.execute(params![model_id, n]).map(drop))
}

/// Record that the files `found` (name, CRC-32) have supports, and nothing else.
pub(crate) fn insert_found<'a>(tx: &Transaction, model_id: i64, found: impl IntoIterator<Item = (&'a str, u32)>) -> Result<()> {
    let mut st = tx.prepare_cached("INSERT OR REPLACE INTO found_supports (model_id, name, crc) VALUES (?1, ?2, ?3)")?;
    found.into_iter().try_for_each(|(name, crc)| st.execute(params![model_id, name, crc]).map(drop))
}

/// Forget what is known of the files `gone` from the model's archive.
pub(crate) fn forget(tx: &Transaction, model_id: i64, gone: &[String]) -> Result<()> {
    for table in ["not_presupported", "found_supports"] {
        let mut st = tx.prepare_cached(&format!("DELETE FROM {table} WHERE model_id = ?1 AND name = ?2"))?;
        gone.iter().try_for_each(|n| st.execute(params![model_id, n]).map(drop))?;
    }
    Ok(())
}

/// The model's file list was read again: forget what was found in files that are others now.
pub(crate) fn drop_stale(tx: &Transaction, model_id: i64) -> Result<()> {
    tx.prepare_cached(
        "DELETE FROM found_supports WHERE model_id = ?1 AND NOT EXISTS \
         (SELECT 1 FROM archive_files f WHERE f.model_id = ?1 AND f.name = found_supports.name AND f.crc = found_supports.crc)",
    )?
    .execute([model_id])
    .map(drop)
}

/// `change` the model's marks; its warning and presupports follow, for an archive with the files
/// `files`. A value someone edited and a warning someone cleared stay. Whether anything
/// changed; `None` without the model.
fn changed(tx: &Transaction, model_id: i64, files: &[String], opts: &Options, change: impl FnOnce() -> Result<()>) -> Result<Option<bool>> {
    let state: Option<(Option<String>, Option<String>)> =
        tx.query_row("SELECT warning, presupports FROM models WHERE id = ?1", [model_id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    let Some((warning, presupports)) = state else { return Ok(None) };
    let before = marks(tx, model_id)?;
    change()?;
    let after = marks(tx, model_id)?;
    let (warning, presupports) = rescan::follow((files, &before), (files, &after), warning.as_deref(), presupports.as_deref(), opts);
    let rows = tx.execute(
        "UPDATE models SET warning = ?2, presupports = ?3, updated_at = ?4 WHERE id = ?1 AND (warning IS NOT ?2 OR presupports IS NOT ?3)",
        params![model_id, warning, presupports, super::writes::utc_now_text()],
    )?;
    Ok(Some(rows > 0 || before != after))
}

/// Mark the files `names` of a model's archive as not presupported (`on`), or take the marks
/// away. Its warning and presupports follow. Whether there is such a model.
pub fn mark(tx: &Transaction, model_id: i64, names: &[String], on: bool, opts: &Options) -> Result<bool> {
    let files: Vec<String> = super::model_views::archive_files(tx, model_id)?.into_iter().map(|(name, ..)| name).collect();
    let change = || {
        if on {
            return insert_dismissed(tx, model_id, names);
        }
        let mut st = tx.prepare("DELETE FROM not_presupported WHERE model_id = ?1 AND name = ?2")?;
        names.iter().try_for_each(|n| st.execute(params![model_id, n]).map(drop))
    };
    Ok(changed(tx, model_id, &files, opts, change)?.is_some())
}

/// A file whose shape was looked at.
#[derive(Debug, Clone)]
pub struct Checked {
    pub name: String,
    pub crc: u32,
    pub supports: bool,
}

/// The files `checked` of the model's archive, which has the files `files`, were looked at.
/// Whether anything changed; `None` without the model.
pub fn record(tx: &Transaction, model_id: i64, files: &[String], checked: &[Checked], opts: &Options) -> Result<Option<bool>> {
    changed(tx, model_id, files, opts, || {
        let mut st = tx.prepare_cached("DELETE FROM found_supports WHERE model_id = ?1 AND name = ?2")?;
        checked.iter().filter(|c| !c.supports).try_for_each(|c| st.execute(params![model_id, c.name]).map(drop))?;
        insert_found(tx, model_id, checked.iter().filter(|c| c.supports).map(|c| (c.name.as_str(), c.crc)))
    })
}
