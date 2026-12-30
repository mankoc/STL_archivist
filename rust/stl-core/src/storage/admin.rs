//! Lookup-table administration for the editor dialogs: a port of
//! `app/services/lookup_admin.py` (tags, categories, collections,
//! subcollections, scales, creator names and creator profiles).
//!
//! What the ORM did as a side effect is done explicitly here:
//!
//! * deleting a category, collection or subcollection nulls the models'
//!   reference first (the ORM's dependency UPDATE, which also sets
//!   `updated_at`); a collection takes its subcollections with it;
//! * deleting a tag or scale only removes its link rows;
//! * bulk creator updates (`query.update`) set `updated_at`.

use rusqlite::{Connection, OptionalExtension, Transaction, params};

use super::Result;
use super::writes::utc_now_text;

/// `(table, models column or link table)` per lookup kind.
fn table(kind: &str) -> Result<&'static str> {
    Ok(match kind {
        "tag" => "tags",
        "category" => "categories",
        "collection" => "collections",
        "subcollection" => "subcollections",
        "scale" => "scales",
        "sculptor" => "sculptors",
        "release" => "releases",
        other => return Err(rusqlite::Error::InvalidParameterName(format!("unknown lookup kind: {other}"))),
    })
}

/// One editor row: `(id, name, models, collection_id, collection_name)`; the
/// last two only for subcollections.
pub type AdminRow = (i64, String, i64, Option<i64>, Option<String>);

/// `list_lookups`.
pub fn list(conn: &Connection, kind: &str) -> Result<Vec<AdminRow>> {
    let t = table(kind)?;
    let counts = super::queries::usage_counts(conn, kind)?;
    if kind == "subcollection" {
        let mut st = conn.prepare(
            "SELECT subcollections.id, subcollections.name, collections.id, collections.name FROM subcollections \
             JOIN collections ON subcollections.collection_id = collections.id \
             ORDER BY collections.name, subcollections.name",
        )?;
        return st
            .query_map([], |r| {
                let id: i64 = r.get(0)?;
                Ok((id, r.get(1)?, counts.get(&id).copied().unwrap_or(0), Some(r.get(2)?), Some(r.get(3)?)))
            })?
            .collect();
    }
    let mut st = conn.prepare(&format!("SELECT id, name FROM {t} ORDER BY name"))?;
    st.query_map([], |r| {
        let id: i64 = r.get(0)?;
        Ok((id, r.get(1)?, counts.get(&id).copied().unwrap_or(0), None, None))
    })?
    .collect()
}

fn id_by_name(tx: &Connection, t: &str, name: &str) -> Result<Option<i64>> {
    tx.query_row(&format!("SELECT id FROM {t} WHERE name = ?1 ORDER BY id LIMIT 1"), [name], |r| r.get(0)).optional()
}

/// `add`: `false` when the name exists (or the parent collection does not).
pub fn add(tx: &Transaction, kind: &str, name: &str, collection_name: Option<&str>) -> Result<bool> {
    let t = table(kind)?;
    if kind == "subcollection" {
        let Some(col) = id_by_name(tx, "collections", collection_name.unwrap_or_default())? else { return Ok(false) };
        let taken: Option<i64> = tx
            .query_row(
                "SELECT id FROM subcollections WHERE name = ?1 AND collection_id = ?2 LIMIT 1",
                params![name, col],
                |r| r.get(0),
            )
            .optional()?;
        if taken.is_some() {
            return Ok(false);
        }
        tx.execute("INSERT INTO subcollections (collection_id, name) VALUES (?1, ?2)", params![col, name])?;
        return Ok(true);
    }
    if id_by_name(tx, t, name)?.is_some() {
        return Ok(false);
    }
    tx.execute(&format!("INSERT INTO {t} (name) VALUES (?1)"), [name])?;
    Ok(true)
}

/// `name_of`: `(name, collection_id)`.
pub fn name_of(conn: &Connection, kind: &str, id: i64) -> Result<Option<(String, Option<i64>)>> {
    let t = table(kind)?;
    if kind == "subcollection" {
        return conn
            .query_row("SELECT name, collection_id FROM subcollections WHERE id = ?1", [id], |r| {
                Ok((r.get(0)?, Some(r.get(1)?)))
            })
            .optional();
    }
    conn.query_row(&format!("SELECT name FROM {t} WHERE id = ?1"), [id], |r| Ok((r.get(0)?, None))).optional()
}

/// `rename`: `false` when the new name is taken (within the collection, for a subcollection).
pub fn rename(tx: &Transaction, kind: &str, id: i64, new_name: &str) -> Result<bool> {
    let t = table(kind)?;
    let Some((_, col)) = name_of(tx, kind, id)? else { return Ok(false) };
    let taken: Option<i64> = if kind == "subcollection" {
        tx.query_row(
            "SELECT id FROM subcollections WHERE name = ?1 AND collection_id = ?2 LIMIT 1",
            params![new_name, col],
            |r| r.get(0),
        )
        .optional()?
    } else {
        id_by_name(tx, t, new_name)?
    };
    if taken.is_some() {
        return Ok(false);
    }
    tx.execute(&format!("UPDATE {t} SET name = ?1 WHERE id = ?2"), params![new_name, id])?;
    Ok(true)
}

/// `delete_info`: `(name, models using it, subcollections)`.
pub fn delete_info(conn: &Connection, kind: &str, id: i64) -> Result<Option<(String, i64, i64)>> {
    let Some((name, _)) = name_of(conn, kind, id)? else { return Ok(None) };
    let used = super::queries::usage_counts(conn, kind)?.get(&id).copied().unwrap_or(0);
    let subs = if kind == "collection" {
        conn.query_row("SELECT count(*) FROM subcollections WHERE collection_id = ?1", [id], |r| r.get(0))?
    } else {
        0
    };
    Ok(Some((name, used, subs)))
}

/// Null a model column for the rows matching `where_sql`, setting `updated_at`.
fn null_ref(tx: &Transaction, column: &str, where_sql: &str, param: i64) -> Result<()> {
    tx.execute(
        &format!("UPDATE models SET {column} = NULL, updated_at = ?2 WHERE {where_sql}"),
        params![param, utc_now_text()],
    )?;
    Ok(())
}

/// The archives of the models a lookup row is set on: what a change to the row
/// touches, read before it (sidecars hold the names).
pub fn archive_paths(conn: &Connection, kind: &str, id: i64) -> Result<Vec<String>> {
    let sql = match kind {
        "tag" => "SELECT model_id FROM model_tags WHERE tag_id = ?1",
        "scale" => "SELECT model_id FROM model_scales WHERE scale_id = ?1",
        "category" => "SELECT id FROM models WHERE category_id = ?1",
        "subcollection" => "SELECT id FROM models WHERE subcollection_id = ?1",
        "sculptor" => "SELECT id FROM models WHERE sculptor_id = ?1",
        "release" => "SELECT id FROM models WHERE release_id = ?1",
        "collection" => {
            "SELECT id FROM models WHERE collection_id = ?1 \
             OR subcollection_id IN (SELECT id FROM subcollections WHERE collection_id = ?1)"
        }
        other => return Err(rusqlite::Error::InvalidParameterName(format!("unknown lookup kind: {other}"))),
    };
    paths_of(conn, sql, id)
}

/// [`archive_paths`] for a creator's name.
pub fn author_archive_paths(conn: &Connection, name: &str) -> Result<Vec<String>> {
    paths_of(conn, "SELECT id FROM models WHERE creator = ?1", name)
}

fn paths_of(conn: &Connection, sql: &str, key: impl rusqlite::ToSql) -> Result<Vec<String>> {
    let ids = conn.prepare(sql)?.query_map([key], |r| r.get(0))?.collect::<Result<Vec<i64>>>()?;
    Ok(super::model_editor::archive_paths(conn, &ids)?.into_values().collect())
}

/// `delete`.
pub fn delete(tx: &Transaction, kind: &str, id: i64) -> Result<()> {
    match kind {
        "tag" => {
            tx.execute("DELETE FROM model_tags WHERE tag_id = ?1", [id])?;
            tx.execute("DELETE FROM tags WHERE id = ?1", [id])?;
        }
        "scale" => {
            tx.execute("DELETE FROM model_scales WHERE scale_id = ?1", [id])?;
            tx.execute("DELETE FROM scales WHERE id = ?1", [id])?;
        }
        "category" => {
            null_ref(tx, "category_id", "category_id = ?1", id)?;
            tx.execute("DELETE FROM categories WHERE id = ?1", [id])?;
        }
        "subcollection" => {
            null_ref(tx, "subcollection_id", "subcollection_id = ?1", id)?;
            tx.execute("DELETE FROM subcollections WHERE id = ?1", [id])?;
        }
        "sculptor" => {
            null_ref(tx, "sculptor_id", "sculptor_id = ?1", id)?;
            tx.execute("DELETE FROM sculptors WHERE id = ?1", [id])?;
        }
        "release" => {
            null_ref(tx, "release_id", "release_id = ?1", id)?;
            tx.execute("DELETE FROM releases WHERE id = ?1", [id])?;
        }
        "collection" => delete_collection(tx, id)?,
        other => return Err(rusqlite::Error::InvalidParameterName(format!("unknown lookup kind: {other}"))),
    }
    Ok(())
}

fn delete_collection(tx: &Transaction, id: i64) -> Result<()> {
    null_ref(tx, "subcollection_id", "subcollection_id IN (SELECT id FROM subcollections WHERE collection_id = ?1)", id)?;
    null_ref(tx, "collection_id", "collection_id = ?1", id)?;
    tx.execute("DELETE FROM subcollections WHERE collection_id = ?1", [id])?;
    tx.execute("DELETE FROM collections WHERE id = ?1", [id])?;
    Ok(())
}

/// The models linked to `delete_id` in `links` (`col`: the lookup's column) are
/// linked to `keep_id` instead, once each, and `delete_id` leaves `table`.
fn merge_links(tx: &Transaction, links: &str, col: &str, table: &str, keep_id: i64, delete_id: i64, now: &str) -> Result<()> {
    tx.execute(
        &format!("UPDATE models SET updated_at = ?2 WHERE id IN (SELECT model_id FROM {links} WHERE {col} = ?1)"),
        params![delete_id, now],
    )?;
    tx.execute(
        &format!("INSERT OR IGNORE INTO {links} (model_id, {col}) SELECT model_id, ?1 FROM {links} WHERE {col} = ?2"),
        [keep_id, delete_id],
    )?;
    tx.execute(&format!("DELETE FROM {links} WHERE {col} = ?1"), [delete_id])?;
    tx.execute(&format!("DELETE FROM {table} WHERE id = ?1"), [delete_id])?;
    Ok(())
}

/// `merge`: the models of `delete_id` move to `keep_id`, then `delete_id` goes.
pub fn merge(tx: &Transaction, kind: &str, keep_id: i64, delete_id: i64) -> Result<()> {
    let now = utc_now_text();
    match kind {
        "tag" => merge_links(tx, "model_tags", "tag_id", "tags", keep_id, delete_id, &now)?,
        "scale" => merge_links(tx, "model_scales", "scale_id", "scales", keep_id, delete_id, &now)?,
        "category" => {
            tx.execute(
                "UPDATE models SET category_id = ?1, updated_at = ?3 WHERE category_id = ?2",
                params![keep_id, delete_id, now],
            )?;
            tx.execute("DELETE FROM categories WHERE id = ?1", [delete_id])?;
        }
        "subcollection" => {
            tx.execute(
                "UPDATE models SET subcollection_id = ?1, updated_at = ?3 WHERE subcollection_id = ?2",
                params![keep_id, delete_id, now],
            )?;
            tx.execute("DELETE FROM subcollections WHERE id = ?1", [delete_id])?;
        }
        "sculptor" => {
            tx.execute("UPDATE models SET sculptor_id = ?1, updated_at = ?3 WHERE sculptor_id = ?2", params![keep_id, delete_id, now])?;
            tx.execute("DELETE FROM sculptors WHERE id = ?1", [delete_id])?;
        }
        "release" => {
            tx.execute("UPDATE models SET release_id = ?1, updated_at = ?3 WHERE release_id = ?2", params![keep_id, delete_id, now])?;
            tx.execute("DELETE FROM releases WHERE id = ?1", [delete_id])?;
        }
        "collection" => {
            tx.execute(
                "UPDATE models SET collection_id = ?1, subcollection_id = NULL, updated_at = ?3 WHERE collection_id = ?2",
                params![keep_id, delete_id, now],
            )?;
            delete_collection(tx, delete_id)?;
        }
        other => return Err(rusqlite::Error::InvalidParameterName(format!("merge is not offered for {other}"))),
    }
    Ok(())
}

/// Delete the rows of a lookup kind no model uses (a collection takes its
/// subcollections, which then no model uses either). How many were deleted.
pub fn delete_unused(tx: &Transaction, kind: &str) -> Result<usize> {
    let unused: Vec<i64> = list(tx, kind)?.into_iter().filter(|r| r.2 == 0).map(|r| r.0).collect();
    for &id in &unused {
        delete(tx, kind, id)?;
    }
    Ok(unused.len())
}

/// `merge_tags`: re-tag the models of `tag_ids` with the tag named `target`
/// (SQL `lower(name)` against `target` lowered the Unicode way, as Python
/// compared; created with `target` as given when missing) and delete them.
pub fn merge_tags(tx: &Transaction, tag_ids: &[i64], target: &str) -> Result<()> {
    let keep: i64 = match tx
        .query_row("SELECT id FROM tags WHERE lower(name) = ?1 ORDER BY id LIMIT 1", [target.to_lowercase()], |r| r.get(0))
        .optional()?
    {
        Some(id) => id,
        None => {
            tx.execute("INSERT INTO tags (name) VALUES (?1)", [target])?;
            tx.last_insert_rowid()
        }
    };
    for &tid in tag_ids {
        if tid == keep {
            continue;
        }
        let exists: Option<i64> = tx.query_row("SELECT id FROM tags WHERE id = ?1", [tid], |r| r.get(0)).optional()?;
        if exists.is_none() {
            continue;
        }
        tx.execute(
            "INSERT INTO model_tags (model_id, tag_id) SELECT model_id, ?1 FROM model_tags WHERE tag_id = ?2 \
             AND model_id NOT IN (SELECT model_id FROM model_tags WHERE tag_id = ?1)",
            params![keep, tid],
        )?;
        tx.execute("DELETE FROM model_tags WHERE tag_id = ?1", [tid])?;
        tx.execute("DELETE FROM tags WHERE id = ?1", [tid])?;
    }
    Ok(())
}

// ── creators ─────────────────────────────────────────────────────────────────

/// Every creator's name with their number of models, by name.
pub fn author_counts(conn: &Connection) -> Result<Vec<(String, i64)>> {
    let mut st = conn.prepare(
        "SELECT creator, count(id) FROM models WHERE creator IS NOT NULL GROUP BY creator ORDER BY creator",
    )?;
    st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
}

fn profile_exists(tx: &Connection, name: &str) -> Result<bool> {
    Ok(tx.query_row("SELECT 1 FROM creators WHERE name = ?1", [name], |_| Ok(())).optional()?.is_some())
}

/// Rename a creator in their models; the profile goes along, unless the new name has one.
pub fn rename_author(tx: &Transaction, old_name: &str, new_name: &str) -> Result<()> {
    tx.execute(
        "UPDATE models SET creator = ?1, updated_at = ?3 WHERE creator = ?2",
        params![new_name, old_name, utc_now_text()],
    )?;
    if profile_exists(tx, old_name)? {
        if profile_exists(tx, new_name)? {
            tx.execute("DELETE FROM creators WHERE name = ?1", [old_name])?;
        } else {
            tx.execute("UPDATE creators SET name = ?1 WHERE name = ?2", params![new_name, old_name])?;
        }
    }
    Ok(())
}

/// Clear a creator from their models and delete the profile.
pub fn delete_author(tx: &Transaction, name: &str) -> Result<()> {
    tx.execute("UPDATE models SET creator = NULL, updated_at = ?2 WHERE creator = ?1", params![name, utc_now_text()])?;
    tx.execute("DELETE FROM creators WHERE name = ?1", [name])?;
    Ok(())
}

/// Give `delete_name`'s models to `keep_name`, which keeps its own profile.
pub fn merge_authors(tx: &Transaction, keep_name: &str, delete_name: &str) -> Result<()> {
    tx.execute(
        "UPDATE models SET creator = ?1, updated_at = ?3 WHERE creator = ?2",
        params![keep_name, delete_name, utc_now_text()],
    )?;
    tx.execute("DELETE FROM creators WHERE name = ?1", [delete_name])?;
    Ok(())
}

/// Profile columns, in `lookup_admin.PROFILE_FIELDS` order.
const PROFILE_FIELDS: [&str; 5] = ["full_name", "patreon_url", "artstation_url", "gumroad_url", "myminifactory_url"];

/// A creator's profile in the order of `PROFILE_FIELDS`, when there is one.
pub fn creator_profile(conn: &Connection, name: &str) -> Result<Option<[Option<String>; 5]>> {
    conn.query_row(
        &format!("SELECT {} FROM creators WHERE name = ?1", PROFILE_FIELDS.join(", ")),
        [name],
        |r| Ok([r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?]),
    )
    .optional()
}

/// Store a creator's profile (in the order of `PROFILE_FIELDS`), made when new.
pub fn save_creator_profile(tx: &Transaction, name: &str, values: &[Option<String>; 5]) -> Result<()> {
    if !profile_exists(tx, name)? {
        tx.execute("INSERT INTO creators (name) VALUES (?1)", [name])?;
    }
    tx.execute(
        &format!(
            "UPDATE creators SET {} WHERE name = ?6",
            PROFILE_FIELDS.iter().enumerate().map(|(i, f)| format!("{f} = ?{}", i + 1)).collect::<Vec<_>>().join(", ")
        ),
        params![values[0], values[1], values[2], values[3], values[4], name],
    )?;
    Ok(())
}
