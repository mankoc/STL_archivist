//! False positives of the presupport detection: files of a model's archive someone marked as
//! not presupported (`not_presupported`, by the name in the archive). Crawls, rescans and the
//! checks of the warnings pass them over.

use std::collections::{HashMap, HashSet};

use rusqlite::{Connection, OptionalExtension, Transaction, params};

use super::Result;
use crate::rescan::{self, Options};

/// The model's files marked as not presupported.
pub fn dismissed(conn: &Connection, model_id: i64) -> Result<HashSet<String>> {
    let mut st = conn.prepare_cached("SELECT name FROM not_presupported WHERE model_id = ?1")?;
    st.query_map([model_id], |r| r.get(0))?.collect()
}

/// Those of every model that has any.
pub fn all_dismissed(conn: &Connection) -> Result<HashMap<i64, HashSet<String>>> {
    let mut out: HashMap<i64, HashSet<String>> = HashMap::new();
    let mut st = conn.prepare("SELECT model_id, name FROM not_presupported")?;
    for row in st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))? {
        let (id, name) = row?;
        out.entry(id).or_default().insert(name);
    }
    Ok(out)
}

/// Those of every model that has any, by the `relpath::path_key` of its archive.
pub fn dismissed_by_path(conn: &Connection) -> Result<HashMap<String, HashSet<String>>> {
    let mut marks = all_dismissed(conn)?;
    let mut st = conn.prepare(&format!(
        "SELECT id, {} FROM models WHERE id IN (SELECT model_id FROM not_presupported)",
        super::schema_sql::archive_path_sql("models")
    ))?;
    let rows: Vec<(i64, Option<String>)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_>>()?;
    Ok(rows.into_iter().filter_map(|(id, path)| Some((crate::relpath::path_key(&path?), marks.remove(&id)?))).collect())
}

/// Record the marks alone.
pub(crate) fn insert(tx: &Transaction, model_id: i64, names: &[String]) -> Result<()> {
    let mut st = tx.prepare_cached("INSERT OR IGNORE INTO not_presupported (model_id, name) VALUES (?1, ?2)")?;
    names.iter().try_for_each(|n| st.execute(params![model_id, n]).map(drop))
}

/// Mark the files `names` of a model's archive as not presupported (`on`), or take the marks
/// away. Its warning and presupports follow, by its stored file list; a value someone edited
/// and a warning someone cleared stay. Whether there is such a model.
pub fn mark(tx: &Transaction, model_id: i64, names: &[String], on: bool, opts: &Options) -> Result<bool> {
    let state: Option<(Option<String>, Option<String>)> =
        tx.query_row("SELECT warning, presupports FROM models WHERE id = ?1", [model_id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    let Some((warning, presupports)) = state else { return Ok(false) };
    let before = dismissed(tx, model_id)?;
    if on {
        insert(tx, model_id, names)?;
    } else {
        let mut st = tx.prepare("DELETE FROM not_presupported WHERE model_id = ?1 AND name = ?2")?;
        for n in names {
            st.execute(params![model_id, n])?;
        }
    }
    let after = dismissed(tx, model_id)?;
    let files: Vec<String> = super::model_views::archive_files(tx, model_id)?.into_iter().map(|(name, ..)| name).collect();
    let (warning, presupports) = rescan::follow((&files, &before), (&files, &after), warning.as_deref(), presupports.as_deref(), opts);
    tx.execute(
        "UPDATE models SET warning = ?2, presupports = ?3, updated_at = ?4 WHERE id = ?1 AND (warning IS NOT ?2 OR presupports IS NOT ?3)",
        params![model_id, warning, presupports, super::writes::utc_now_text()],
    )?;
    Ok(true)
}
