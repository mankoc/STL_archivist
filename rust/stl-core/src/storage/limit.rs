//! Part of a library, for users who may see only the models a filter finds ([`Pool::limited`]).
//!
//! On such a connection the names of the tables mean temporary views, which hold the rows of those
//! models only: every query sees that part of the library and no other, whoever wrote it, and a
//! write to a model fails (a view cannot be written to). The ids of what can be seen are kept in
//! temporary tables, made again when the database has changed since.

use rusqlite::{Connection, OptionalExtension, Result};

use super::pool::Pool;
use super::queries::{self, FilterSpec, FilterValue, Search};

/// The models that can be seen: those `spec` and `search` find, as in the browser's table.
pub(super) struct Limit {
    spec: FilterSpec,
    search: Search,
    /// What `spec` named when the limit was made ([`FilterSpec::names`]).
    names: Vec<String>,
    /// Sees the whole library: to find those models.
    whole: Pool,
}

/// The tables whose rows belong to a model (`model_id`).
const OF_MODELS: &[&str] = &[
    "images", "model_scales", "model_tags", "stl_files", "archive_files", "not_presupported", "found_supports", "model_warnings",
];

/// The tables whose rows models share, and the column that holds their ids for the visible models
/// (read in this order: the libraries before their groups).
const SHARED: &[(&str, &str, &str)] = &[
    ("tags", "model_tags", "tag_id"),
    ("scales", "model_scales", "scale_id"),
    ("sculptors", "models", "sculptor_id"),
    ("collections", "models", "collection_id"),
    ("subcollections", "models", "subcollection_id"),
    ("categories", "models", "category_id"),
    ("releases", "models", "release_id"),
    ("libraries", "models", "library_id"),
    ("library_groups", "libraries", "group_id"),
];

/// The other tables, and which of their rows can be seen.
const OTHERS: &[(&str, &str)] = &[
    ("creators", "name IN (SELECT creator FROM models)"),
    // They name folders, also those without a visible model.
    ("folder_patterns", "0"),
    ("excluded_folders", "0"),
];

/// The facets whose values are ids, or names that can be changed, and the table and column those are in.
const NAMED: &[(&str, &str, &str)] = &[
    ("library", "library_groups", "name"),
    ("sculptor", "sculptors", "name"),
    ("collection", "collections", "name"),
    ("subcollection", "subcollections", "name"),
    ("category", "categories", "name"),
    ("release", "releases", "name"),
    ("tag", "tags", "name"),
    ("creator", "models", "creator"),
];

impl FilterSpec {
    /// The names of the libraries, sculptors, collections…, tags and creators the filter is about,
    /// always in the same order; `None` for what does not exist. An id is used again after a
    /// deletion, and a filter that excludes a tag lets its models in when the tag is renamed: while
    /// these names are as they were, the filter still means what it did.
    pub fn names(&self, conn: &Connection) -> Result<Vec<Option<String>>> {
        let mut out = Vec::new();
        for (facet, table, name) in NAMED {
            for value in [&self.include, &self.exclude].into_iter().filter_map(|side| side.get(*facet)).flatten() {
                let (column, value) = match value {
                    FilterValue::Int(id) => ("id", rusqlite::types::Value::from(*id)),
                    FilterValue::Text(text) => (*name, text.clone().into()),
                    FilterValue::Date(..) => continue,
                };
                out.push(conn.query_row(&format!("SELECT {name} FROM {table} WHERE {column} = ?1 LIMIT 1"), [value], |r| r.get(0)).optional()?);
            }
        }
        Ok(out)
    }
}

impl Limit {
    pub(super) fn new(path: &std::path::Path, spec: FilterSpec, search: Search, names: Vec<String>) -> Self {
        Limit { spec, search, names, whole: Pool::new(path) }
    }

    /// Put the views in front of the tables of a new connection. They are empty until [`Limit::refresh`].
    /// The `+` keeps SQLite from looking rows up by the visible ids, which can be nearly all of them:
    /// by what the query itself asks for, as without the view, and then whether the row is visible.
    pub(super) fn prepare(conn: &Connection) -> Result<()> {
        let mut sql = String::from(
            "CREATE TEMP TABLE visible_at (version INTEGER NOT NULL);
             CREATE TEMP TABLE visible_models (id INTEGER PRIMARY KEY);
             CREATE TEMP VIEW models AS SELECT * FROM main.models WHERE +id IN (SELECT id FROM temp.visible_models);
             CREATE TEMP VIEW models_view AS SELECT * FROM main.models_view WHERE +id IN (SELECT id FROM temp.visible_models);",
        );
        for table in OF_MODELS {
            sql.push_str(&format!("CREATE TEMP VIEW {table} AS SELECT * FROM main.{table} WHERE +model_id IN (SELECT id FROM temp.visible_models);"));
        }
        for (table, ..) in SHARED {
            sql.push_str(&format!(
                "CREATE TEMP TABLE visible_{table} (id INTEGER PRIMARY KEY);
                 CREATE TEMP VIEW {table} AS SELECT * FROM main.{table} WHERE +id IN (SELECT id FROM temp.visible_{table});"
            ));
        }
        for (table, rows) in OTHERS {
            sql.push_str(&format!("CREATE TEMP VIEW {table} AS SELECT * FROM main.{table} WHERE {rows};"));
        }
        conn.execute_batch(&sql)
    }

    /// Find again what can be seen on `conn`, when the database has changed since it was found.
    pub(super) fn refresh(&self, conn: &Connection) -> Result<()> {
        // Read first: a change made meanwhile is found the next time.
        let version: i64 = conn.query_row("PRAGMA data_version", [], |r| r.get(0))?;
        let found: Option<i64> = conn.query_row("SELECT version FROM temp.visible_at", [], |r| r.get(0)).optional()?;
        if found == Some(version) {
            return Ok(());
        }
        let ids = self.whole.with(|c| {
            let same = self.spec.names(c)?.iter().map(Option::as_deref).eq(self.names.iter().map(|n| Some(n.as_str())));
            if same { queries::table_ids(c, &self.spec, &self.search, None) } else { Ok(Vec::new()) }
        })?;
        let tx = conn.unchecked_transaction()?;
        tx.execute("DELETE FROM temp.visible_models", [])?;
        tx.execute("INSERT INTO temp.visible_models SELECT value FROM json_each(?1)", [super::id_json(&ids)])?;
        for (table, from, column) in SHARED {
            tx.execute(&format!("DELETE FROM temp.visible_{table}"), [])?;
            tx.execute(&format!("INSERT INTO temp.visible_{table} SELECT DISTINCT {column} FROM {from} WHERE {column} IS NOT NULL"), [])?;
        }
        tx.execute("DELETE FROM temp.visible_at", [])?;
        tx.execute("INSERT INTO temp.visible_at VALUES (?1)", [version])?;
        tx.commit()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::queries::FilterValue;

    /// Dragon (tags elves and dragon, sculptor Ann, library A) and Orc (tag orcs, sculptor Ben, library B).
    fn library() -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("models.db");
        crate::storage::migrate(&path, &crate::storage::Vectors::default()).unwrap();
        let conn = crate::storage::open(&path).unwrap();
        conn.execute_batch(
            "INSERT INTO library_groups (id, uuid, name) VALUES (1, 'ga', 'A'), (2, 'gb', 'B');
             INSERT INTO libraries (id, uuid, name, root, group_id) VALUES (1, 'a', 'A', '/a', 1), (2, 'b', 'B', '/b', 2);
             INSERT INTO sculptors (id, name) VALUES (1, 'Ann'), (2, 'Ben');
             INSERT INTO tags (id, name) VALUES (1, 'elves'), (2, 'orcs'), (3, 'dragon');
             INSERT INTO creators (name) VALUES ('Studio'), ('Other');
             INSERT INTO models (id, title, creator, library_id, rel_path, rel_folder, archive_hash, sculptor_id, warning, is_missing, to_print) VALUES
                 (1, 'Dragon', 'Studio', 1, 'x/dragon.zip', 'x', 'h1', 1, 'Nested archives', 0, 0), (2, 'Orc', 'Other', 2, 'y/orc.zip', 'y', 'h2', 2, 'Nested archives', 0, 0);
             INSERT INTO model_tags (model_id, tag_id) VALUES (1, 1), (1, 3), (2, 2);
             INSERT INTO images (id, model_id, filename) VALUES (10, 1, 'd.png'), (20, 2, 'o.png');
             INSERT INTO archive_files (model_id, name, size, crc) VALUES (1, 'd.stl', 1, 1), (2, 'o.stl', 1, 2);",
        )
        .unwrap();
        (dir, path)
    }

    fn without_orcs(path: &std::path::Path) -> Pool {
        let mut spec = FilterSpec::default();
        spec.exclude.insert("tag".into(), vec![FilterValue::Text("orcs".into())]);
        Pool::limited(path, spec, Search::default(), vec!["orcs".into()])
    }

    fn texts(pool: &Pool, sql: &str) -> Vec<String> {
        pool.with(|c| c.prepare(sql)?.query_map([], |r| r.get(0))?.collect::<Result<_>>()).unwrap()
    }

    #[test]
    fn every_query_sees_the_visible_models_only() {
        let (_dir, path) = library();
        let pool = without_orcs(&path);
        for (sql, seen) in [
            ("SELECT title FROM models", vec!["Dragon"]),
            ("SELECT archive_path FROM models_view WHERE sculptor_name = 'Ben'", vec![]),
            ("SELECT filename FROM images", vec!["d.png"]),
            ("SELECT name FROM archive_files", vec!["d.stl"]),
            ("SELECT name FROM tags ORDER BY name", vec!["dragon", "elves"]),
            ("SELECT name FROM sculptors", vec!["Ann"]),
            ("SELECT name FROM creators", vec!["Studio"]),
            ("SELECT name FROM libraries", vec!["A"]),
            ("SELECT name FROM library_groups", vec!["A"]),
            ("SELECT CAST(count(*) AS TEXT) FROM model_warnings", vec!["1"]),
        ] {
            assert_eq!(texts(&pool, sql), seen, "{sql}");
        }
        let all: FilterSpec = FilterSpec::default();
        assert_eq!(pool.with(|c| queries::table_ids(c, &all, &Search::default(), None)).unwrap(), [1]);
        let tree = queries::filter_tree(&pool, &queries::Show(queries::SHOW.iter().map(|s| s.to_string()).collect()), true).unwrap();
        assert_eq!((tree.tags, tree.creators), (vec!["dragon".to_string(), "elves".to_string()], vec!["Studio".to_string()]));
        assert!(pool.with_tx(|tx| tx.execute("UPDATE models SET title = 'x'", [])).is_err(), "no writes");
    }

    #[test]
    fn a_change_shows_at_once() {
        let (_dir, path) = library();
        let pool = without_orcs(&path);
        let titles = || texts(&pool, "SELECT title FROM models ORDER BY id");
        assert_eq!(titles(), ["Dragon"]);
        let conn = crate::storage::open(&path).unwrap();
        conn.execute("DELETE FROM model_tags WHERE model_id = 2", []).unwrap();
        assert_eq!(titles(), ["Dragon", "Orc"]);
        conn.execute("INSERT INTO model_tags (model_id, tag_id) VALUES (1, 2)", []).unwrap();
        assert_eq!(titles(), ["Orc"]);
        assert_eq!(texts(&pool, "SELECT name FROM sculptors"), ["Ben"]);
    }

    /// A limit whose filter no longer means what it did shows nothing, not other models.
    #[test]
    fn what_a_filter_names_must_stay() {
        let (_dir, path) = library();
        let conn = crate::storage::open(&path).unwrap();
        let mut spec = FilterSpec::default();
        spec.include.insert("sculptor".into(), vec![FilterValue::Int(2)]);
        spec.include.insert("library".into(), vec![FilterValue::Int(2)]);
        assert_eq!(spec.names(&conn).unwrap(), [Some("B".to_string()), Some("Ben".into())]);
        let ben = Pool::limited(&path, spec, Search::default(), vec!["B".into(), "Ben".into()]);
        let no_orcs = without_orcs(&path);
        assert_eq!((texts(&ben, "SELECT title FROM models"), texts(&no_orcs, "SELECT title FROM models")), (vec!["Orc".to_string()], vec!["Dragon".to_string()]));
        // Ben goes, and the next sculptor takes the id; the tag is renamed.
        conn.execute_batch("UPDATE sculptors SET name = 'Cid' WHERE id = 2; UPDATE tags SET name = 'orks' WHERE name = 'orcs';").unwrap();
        assert!(texts(&ben, "SELECT title FROM models").is_empty() && texts(&no_orcs, "SELECT title FROM models").is_empty());
    }

    /// A new table is either put behind a view here, or says nothing of the models and is named below.
    #[test]
    fn no_table_is_forgotten() {
        let (_dir, path) = library();
        let pool = without_orcs(&path);
        let views = texts(&pool, "SELECT name FROM temp.sqlite_schema WHERE type = 'view'");
        let open: Vec<String> = texts(&pool, "SELECT name FROM main.sqlite_schema WHERE type IN ('table', 'view') ORDER BY name")
            .into_iter()
            .filter(|n| !views.contains(n) && !n.starts_with(super::super::schema_sql::VECTOR_TABLE) && !n.starts_with("sqlite_"))
            .collect();
        assert_eq!(open, [super::super::schema_sql::VECTOR_INFO]);
    }
}
