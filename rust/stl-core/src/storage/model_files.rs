//! Browser panel and sort-dialog data: a port of `app/services/browser_data.py`.

use rusqlite::types::Value;
use rusqlite::{Connection, Transaction, params};

use super::Result;
use super::schema_sql::IMAGE_ORDER;
use super::writes::{delete_model, utc_now_text};

/// `(id, thumbnail_path)` of a model's images, in [`IMAGE_ORDER`].
pub fn model_images(conn: &Connection, model_id: i64) -> Result<Vec<(i64, Option<String>)>> {
    let mut st = conn.prepare(&format!("SELECT id, thumbnail_path FROM images WHERE model_id = ?1 ORDER BY {IMAGE_ORDER}"))?;
    st.query_map([model_id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
}

/// `(id, member name)` of a model's images that come from a file in its archive, by its stored
/// file list: not those beside the archive, added by hand or drawn from a model file.
pub fn image_members(conn: &Connection, model_id: i64) -> Result<Vec<(i64, String)>> {
    let mut st = conn.prepare(
        "SELECT id, filename FROM images WHERE model_id = ?1 AND filename IN (SELECT name FROM archive_files WHERE model_id = ?1)",
    )?;
    st.query_map([model_id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
}

/// Put a model's images in the order of `ids` (the first is the cover); its images
/// not listed follow, as added. Ids of other models' images are ignored. Returns
/// whether the model has images.
pub fn order_images(tx: &Transaction, model_id: i64, ids: &[i64]) -> Result<bool> {
    let n = tx.execute("UPDATE images SET position = NULL WHERE model_id = ?1", [model_id])?;
    let mut st = tx.prepare("UPDATE images SET position = ?1 WHERE id = ?2 AND model_id = ?3")?;
    for (pos, id) in ids.iter().enumerate() {
        st.execute(params![pos as i64, id, model_id])?;
    }
    Ok(n > 0)
}

/// Insert image records without thumbnails; returns their ids.
pub fn add_images(tx: &Transaction, model_id: i64, filenames: &[String]) -> Result<Vec<i64>> {
    let mut st = tx.prepare("INSERT INTO images (model_id, filename) VALUES (?1, ?2)")?;
    filenames
        .iter()
        .map(|f| {
            st.execute(params![model_id, f])?;
            Ok(tx.last_insert_rowid())
        })
        .collect()
}

/// Store the thumbnails of images as `(image id, thumbnail reference)`.
pub fn set_image_thumbnails(tx: &Transaction, items: &[(i64, String)]) -> Result<()> {
    let mut st = tx.prepare("UPDATE images SET thumbnail_path = ?2 WHERE id = ?1")?;
    for (id, path) in items {
        st.execute(params![id, path])?;
    }
    Ok(())
}

/// `moves.delete_model` for each existing id; returns all thumbnail references.
pub fn delete_models(tx: &Transaction, ids: &[i64]) -> Result<Vec<String>> {
    let mut refs = Vec::new();
    for &id in ids {
        refs.extend(delete_model(tx, id)?);
    }
    Ok(refs)
}

/// [`delete_models`] of the records whose archive is still the one at the path given, as
/// [`deletion_rows`] has it: one that a crawl matched to a copy elsewhere meanwhile stays.
pub fn delete_models_at(tx: &Transaction, models: &[(i64, String)]) -> Result<Vec<String>> {
    let mut ids = Vec::with_capacity(models.len());
    for (id, path) in models {
        let now = super::archive_path(tx, *id)?.map(|p| crate::relpath::on_disk(&p)).unwrap_or_default();
        if now == *path {
            ids.push(*id);
        }
    }
    delete_models(tx, &ids)
}

/// Where the archives of the given models are, of those that have one.
pub fn archive_paths(conn: &Connection, ids: &[i64]) -> Result<Vec<String>> {
    let path = super::schema_sql::archive_path_sql("models");
    let mut st = conn.prepare(&format!("SELECT {path} FROM models WHERE id IN (SELECT value FROM json_each(?1))"))?;
    st.query_map([super::id_json(ids)], |r| r.get::<_, Option<String>>(0))?.filter_map(Result::transpose).collect()
}

/// The fields the sort dialog's path pattern uses.
pub struct SortSource {
    pub id: i64,
    pub archive_path: Option<String>,
    pub title: Option<String>,
    pub source: Option<String>,
    pub creator: Option<String>,
    pub release_year: Value,
    pub release_month: Value,
    pub url: Option<String>,
    pub sequence: Value,
    pub sculptor: Option<String>,
    pub collection: Option<String>,
    pub subcollection: Option<String>,
    pub release: Option<String>,
}

/// What *Sort files* needs of the given models, by id.
pub fn sort_sources(conn: &Connection, ids: &[i64]) -> Result<Vec<SortSource>> {
    let json = super::id_json(ids);
    let mut st = conn.prepare(&format!(
        "SELECT {SORT_COLUMNS}, {} FROM models m {SORT_JOINS} WHERE m.id IN (SELECT value FROM json_each(?1)) ORDER BY m.id",
        super::schema_sql::archive_path_sql("m")
    ))?;
    st.query_map([json], |r| {
        let path = r.get::<_, Option<String>>(12)?.map(|p| crate::relpath::on_disk(&p));
        Ok(SortSource { archive_path: path, ..sort_source(r)? })
    })?
    .collect()
}

/// The columns [`sort_source`] reads, first in a query of `models m` with [`SORT_JOINS`].
pub(crate) const SORT_COLUMNS: &str = "m.id, m.title, m.source, m.creator, m.release_year, m.release_month, m.url, \
     m.sequence, scu.name, col.name, sub.name, rel.name";

/// The tables that hold the names [`sort_sources`] reads.
pub(crate) const SORT_JOINS: &str = "LEFT JOIN sculptors scu ON m.sculptor_id = scu.id \
     LEFT JOIN collections col ON m.collection_id = col.id \
     LEFT JOIN subcollections sub ON m.subcollection_id = sub.id \
     LEFT JOIN releases rel ON m.release_id = rel.id";

/// A row's [`SORT_COLUMNS`]; the archive's path is left out.
pub(crate) fn sort_source(r: &rusqlite::Row) -> Result<SortSource> {
    Ok(SortSource {
        id: r.get(0)?,
        archive_path: None,
        title: r.get(1)?,
        source: r.get(2)?,
        creator: r.get(3)?,
        release_year: r.get(4)?,
        release_month: r.get(5)?,
        url: r.get(6)?,
        sequence: r.get(7)?,
        sculptor: r.get(8)?,
        collection: r.get(9)?,
        subcollection: r.get(10)?,
        release: r.get(11)?,
    })
}

/// Point models at their moved archives (absolute paths); a path outside every
/// library goes into a library at `fallback_root` (or at its folder).
/// `updated_at` changes only for rows that really change.
pub fn set_archive_paths(tx: &Transaction, items: &[(i64, String)], fallback_root: Option<&str>) -> Result<()> {
    let now = utc_now_text();
    for (id, path) in items {
        let (library, rel) = super::libraries::locate_or_create(tx, path, fallback_root)?;
        tx.execute(
            "UPDATE models SET library_id = ?2, rel_path = ?3, rel_folder = ?4, updated_at = ?5 \
             WHERE id = ?1 AND (library_id IS NOT ?2 OR rel_path IS NOT ?3)",
            params![id, library, rel.as_str(), rel.folder(), now],
        )?;
    }
    Ok(())
}

/// `(id, archive_path, title, creator, archive_hash)` of existing models, in id order
/// (archive deletion and its trash recovery sidecar).
pub type DeletionRow = (i64, Option<String>, Option<String>, Option<String>, Option<String>);

/// What deleting the given models' archives needs to know of them, by id.
pub fn deletion_rows(conn: &Connection, ids: &[i64]) -> Result<Vec<DeletionRow>> {
    let json = super::id_json(ids);
    let mut st = conn.prepare(&format!(
        "SELECT id, {}, title, creator, archive_hash FROM models \
         WHERE id IN (SELECT value FROM json_each(?1)) ORDER BY id",
        super::schema_sql::archive_path_sql("models")
    ))?;
    st.query_map([json], |r| Ok((r.get(0)?, r.get::<_, Option<String>>(1)?.map(|p| crate::relpath::on_disk(&p)), r.get(2)?, r.get(3)?, r.get(4)?)))?.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{Vectors, migrate, open};

    #[test]
    fn browser_writes_and_stats() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lib.db");
        migrate(&path, &Vectors::default()).unwrap();
        let mut conn = open(&path).unwrap();
        conn.execute_batch(
            "INSERT INTO sculptors (name) VALUES ('Bob'), ('Alice');
             INSERT INTO libraries (uuid, name, root) VALUES ('u1', 'F', 'F:');
             INSERT INTO models (title, source, library_id, rel_path, archive_hash, sculptor_id, is_missing, to_print)
             VALUES ('A', 'patreon', 1, 'a.7z', 'h1', 1, 0, 0), ('B', NULL, 1, 'b.7z', 'h2', 1, 0, 0),
                    ('C', 'patreon', 1, 'c.7z', 'h3', 2, 0, 0);",
        )
        .unwrap();
        let tx = conn.transaction().unwrap();
        let at = |id: i64, path: &str| (id, crate::relpath::on_disk(path));
        assert_eq!(archive_paths(&tx, &[1, 3, 9]).unwrap(), ["F:/a.7z", "F:/c.7z"].map(crate::winpath::native));
        assert!(delete_models_at(&tx, &[at(3, "F:/elsewhere/c.7z")]).unwrap().is_empty());
        assert_eq!(archive_paths(&tx, &[3]).unwrap().len(), 1, "its archive is another one now");
        let ids = add_images(&tx, 1, &["a.png".into(), "b.png".into()]).unwrap();
        set_image_thumbnails(&tx, &[(ids[0], ids[0].to_string())]).unwrap();
        set_archive_paths(&tx, &[(2, "G:/s/b.7z".into())], None).unwrap();
        assert_eq!(delete_models(&tx, &[3, 99]).unwrap(), Vec::<String>::new());
        tx.commit().unwrap();
        assert_eq!(model_images(&conn, 1).unwrap(), [(ids[0], Some(ids[0].to_string())), (ids[1], None)]);
        let tx = conn.transaction().unwrap();
        let more = add_images(&tx, 1, &["c.png".into()]).unwrap();
        assert!(order_images(&tx, 1, &[ids[1], 999, ids[0]]).unwrap());
        assert!(!order_images(&tx, 3, &[ids[0]]).unwrap(), "a deleted model has no images");
        tx.commit().unwrap();
        let order: Vec<i64> = model_images(&conn, 1).unwrap().into_iter().map(|(id, _)| id).collect();
        assert_eq!(order, [ids[1], ids[0], more[0]], "listed first, the rest after");
        let sql = format!("SELECT {} FROM models WHERE id = 2", crate::storage::schema_sql::archive_folder_sql("models"));
        let folder: String = conn.query_row(&sql, [], |r| r.get(0)).unwrap();
        assert_eq!(folder, "G:/s", "moved into a library made at its folder");
        let (rows, total) = crate::storage::stats::column(&conn, "sculptor", None).unwrap();
        assert_eq!(total, 2);
        assert_eq!(rows, [(Value::Text("Bob".into()), 2)]);
        let st = crate::storage::stats::library(&conn).unwrap();
        assert!(st.scalars.contains(&("total_file_size", Value::Integer(0))));
    }
}
