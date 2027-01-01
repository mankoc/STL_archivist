//! Ask the library in plain language ([docs/notes/TODO.md]): the model turns a question
//! into a [`Plan`], the server checks the plan and runs it; the model never answers from
//! its own knowledge.
//!
//! **Phase 1 draft** (the spike and evaluation): the plan, its parser, name grounding, the
//! query views and their schema card, the prompt, and a runner for the evaluation set
//! (`stl-core/tests/ask_eval.rs`, `docs/notes/ask-eval.jsonl`). The views are made as
//! temporary views on the runner's own connection: nothing here changes the data directory.
//! The read-only SQL runner is a draft too: the authorizer and the server's job come in
//! phases 2 and 3, after the go/no-go.
//!
//! [docs/notes/TODO.md]: ../../docs/notes/TODO.md

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rusqlite::Connection;
use rusqlite::types::ValueRef;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::fuzzy;
use crate::storage::queries::{self, FilterSpec, FilterValue};

/// What the model makes of a question.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Plan {
    /// Find models: the search box's language, and a filter for what it cannot say.
    Search {
        query: String,
        #[serde(default)]
        filter: Option<Value>,
        #[serde(default)]
        summary_hint: String,
    },
    /// Anything else: one read-only `SELECT` over the query views.
    Sql {
        query: String,
        #[serde(default)]
        summary_hint: String,
    },
    /// The question is ambiguous: ask the user back.
    Clarify { question: String },
}

/// The plan's JSON schema, sent as `response_format` where the provider takes one.
pub fn plan_schema() -> Value {
    let value = json!({"anyOf": [
        {"type": "string"}, {"type": "integer"},
        {"type": "object", "properties": {"year": {"type": "integer"}, "month": {"type": "integer"}}, "required": ["year"], "additionalProperties": false}
    ]});
    let facets = json!({"type": "object", "additionalProperties": {"type": "array", "items": value}});
    let groups = json!({"type": "array", "items": {"type": "string", "enum": GROUPS}});
    let filter = json!({"type": "object", "properties": {"include": facets, "exclude": facets, "has_value": groups, "no_value": groups}, "additionalProperties": false});
    json!({"oneOf": [
        {"type": "object", "properties": {"kind": {"const": "search"}, "query": {"type": "string"}, "filter": filter, "summary_hint": {"type": "string"}},
         "required": ["kind", "query", "summary_hint"], "additionalProperties": false},
        {"type": "object", "properties": {"kind": {"const": "sql"}, "query": {"type": "string"}, "summary_hint": {"type": "string"}},
         "required": ["kind", "query", "summary_hint"], "additionalProperties": false},
        {"type": "object", "properties": {"kind": {"const": "clarify"}, "question": {"type": "string"}},
         "required": ["kind", "question"], "additionalProperties": false}
    ]})
}

/// The plan in a model's reply: the reply as JSON, or else the first `{…}` object in it
/// (models that wrap JSON in prose or code fences); a `<think>` block is left out.
pub fn parse_plan(reply: &str) -> Result<Plan, String> {
    let mut text = reply.to_string();
    while let Some(start) = text.find("<think>") {
        let end = text[start..].find("</think>").map_or(text.len(), |e| start + e + "</think>".len());
        text.replace_range(start..end, "");
    }
    let text = text.trim();
    if let Ok(plan) = serde_json::from_str::<Plan>(text) {
        return Ok(plan);
    }
    let object = first_object(text).ok_or_else(|| "the reply holds no JSON object".to_string())?;
    serde_json::from_str::<Plan>(object).map_err(|e| format!("the plan is not valid: {e}"))
}

/// The first balanced `{…}` in `text` (braces inside strings do not count).
fn first_object(text: &str) -> Option<&str> {
    let start = text.find('{')?;
    let (mut depth, mut in_string, mut escaped) = (0usize, false, false);
    for (i, c) in text[start..].char_indices() {
        if in_string {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => in_string = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&text[start..start + i + 1]);
                }
            }
            _ => {}
        }
    }
    None
}

/// The facets a search plan's filter may use (the others take ids: the query names them).
pub const FACETS: &[&str] = &["creator", "tag", "source", "date", "presupports", "warning", "rating", "filetype"];
/// The sections a filter's `has_value` / `no_value` may name.
pub const GROUPS: &[&str] = &["creator", "tag", "source", "date", "sculptor", "collection", "subcollection", "category", "release", "scale", "presupports", "rating", "warning"];

/// A search plan's filter as the browser's [`FilterSpec`].
fn filter_spec(filter: Option<&Value>) -> Result<FilterSpec, String> {
    let mut spec = FilterSpec::default();
    let Some(filter) = filter.filter(|f| !f.is_null()) else { return Ok(spec) };
    let object = filter.as_object().ok_or("the filter is not an object")?;
    for (key, v) in object {
        match key.as_str() {
            "include" | "exclude" => {
                let facets = v.as_object().ok_or_else(|| format!("{key} is not an object"))?;
                let mut out = BTreeMap::new();
                for (facet, values) in facets {
                    if !FACETS.contains(&facet.as_str()) {
                        return Err(format!("unknown filter facet {facet:?} (use one of {})", FACETS.join(", ")));
                    }
                    let values = values.as_array().ok_or_else(|| format!("{key}.{facet} is not a list"))?;
                    let values = values.iter().map(|v| filter_value(facet, v)).collect::<Result<Vec<_>, _>>()?;
                    if !values.is_empty() {
                        out.insert(facet.clone(), values);
                    }
                }
                if key == "include" { spec.include = out } else { spec.exclude = out }
            }
            "has_value" | "no_value" => {
                let groups = v.as_array().ok_or_else(|| format!("{key} is not a list"))?;
                let mut out = BTreeSet::new();
                for g in groups {
                    let g = g.as_str().filter(|g| GROUPS.contains(g)).ok_or_else(|| format!("unknown {key} section {g}"))?;
                    out.insert(g.to_string());
                }
                if key == "has_value" { spec.has_value = out } else { spec.no_value = out }
            }
            other => return Err(format!("unknown filter key {other:?}")),
        }
    }
    Ok(spec)
}

fn filter_value(facet: &str, v: &Value) -> Result<FilterValue, String> {
    match (facet, v) {
        ("date", Value::Object(o)) => {
            let year = o.get("year").and_then(Value::as_i64).ok_or("a date needs a year")?;
            Ok(FilterValue::Date(year, o.get("month").and_then(Value::as_i64)))
        }
        ("date", Value::Number(n)) => Ok(FilterValue::Date(n.as_i64().ok_or("a year is a whole number")?, None)),
        ("rating", Value::Number(n)) => Ok(FilterValue::Int(n.as_i64().ok_or("a rating is a whole number")?)),
        (_, Value::String(s)) if facet != "date" && facet != "rating" => Ok(FilterValue::Text(s.clone())),
        _ => Err(format!("{v} is not a {facet} value")),
    }
}

/// The kinds of names grounded, with the SQL that lists the library's names of each.
const NAME_KINDS: &[(&str, &str)] = &[
    ("creator", "SELECT DISTINCT creator FROM models WHERE coalesce(creator, '') <> '' ORDER BY creator"),
    ("sculptor", "SELECT name FROM sculptors ORDER BY name"),
    ("collection", "SELECT name FROM collections ORDER BY name"),
    ("subcollection", "SELECT DISTINCT name FROM subcollections ORDER BY name"),
    ("category", "SELECT name FROM categories ORDER BY name"),
    ("release", "SELECT name FROM releases ORDER BY name"),
    ("tag", "SELECT name FROM tags ORDER BY name"),
];

/// The library's names per kind that the question seems to name (each word of a name
/// found in it, typos and accents allowed: [`fuzzy::matches`]), at most `cap` per kind;
/// kinds without one left out.
pub fn candidate_names(conn: &Connection, question: &str, cap: usize) -> rusqlite::Result<Vec<(&'static str, Vec<String>)>> {
    let mut out = Vec::new();
    for (kind, sql) in NAME_KINDS {
        let names: Vec<String> = conn.prepare(sql)?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        let mut found: Vec<String> = names
            .into_iter()
            .filter(|n| fuzzy::fold(n).chars().filter(|c| c.is_alphanumeric()).count() >= 3 && fuzzy::matches(question, n))
            .collect();
        // Longer names first: "Stalyn Quito" before "Quito".
        found.sort_by_key(|n| std::cmp::Reverse(n.chars().count()));
        found.truncate(cap);
        if !found.is_empty() {
            out.push((*kind, found));
        }
    }
    Ok(out)
}

/// The query views `sql` plans read: `(name, select)`. Paths are relative to their library.
const VIEWS: &[(&str, &str)] = &[
    (
        "v_models",
        "SELECT id, title, creator, source, sculptor_name AS sculptor, collection_name AS collection, \
         subcollection_name AS subcollection, category_name AS category, release_name AS release, release_year, \
         release_month, presupports, rel_path AS path, library_name AS library, archive_size, compression_rate, \
         created_at, to_print, printed_count, last_printed, rating, is_missing FROM models_view",
    ),
    ("v_model_tags", "SELECT mt.model_id, t.name AS tag FROM model_tags mt JOIN tags t ON t.id = mt.tag_id"),
    ("v_model_scales", "SELECT ms.model_id, s.name AS scale FROM model_scales ms JOIN scales s ON s.id = ms.scale_id"),
    ("v_model_files", "SELECT model_id, name AS filename, size FROM archive_files"),
    ("v_model_images", "SELECT m.id AS model_id, (SELECT count(*) FROM images i WHERE i.model_id = m.id) AS image_count FROM models m"),
    ("v_model_warnings", "SELECT model_id, code FROM model_warnings"),
];

/// Every view's columns: `(view, column, meaning, example)`. The card, the runner's
/// checks and the docs come from this one list.
const CARD: &[(&str, &str, &str, &str)] = &[
    ("v_models", "id", "model id", "42"),
    ("v_models", "title", "model name", "Batman Bust"),
    ("v_models", "creator", "who published it (studio or artist)", "Stalyn Quito"),
    ("v_models", "source", "where it came from", "Patreon"),
    ("v_models", "sculptor", "who sculpted it", "Jorge Fuentes"),
    ("v_models", "collection", "the creator's series", "Gotham"),
    ("v_models", "subcollection", "part of a collection", "Villains"),
    ("v_models", "category", "kind of model", "Bust"),
    ("v_models", "release", "release name", "March 2024"),
    ("v_models", "release_year", "release year, may be NULL", "2024"),
    ("v_models", "release_month", "release month 1-12, may be NULL", "3"),
    ("v_models", "presupports", "'Lychee', 'Chitubox', 'Presupported' or 'No'; NULL unknown", "Lychee"),
    ("v_models", "path", "archive path inside its library", "Stalyn Quito/2024-03 - Batman Bust.zip"),
    ("v_models", "library", "library name", "Minis"),
    ("v_models", "archive_size", "archive size in bytes", "52428800"),
    ("v_models", "compression_rate", "packed / unpacked size, 0-1", "0.35"),
    ("v_models", "created_at", "when it was catalogued, 'YYYY-MM-DD hh:mm:ss'", "2025-01-31 10:00:00"),
    ("v_models", "to_print", "1 when in the print queue", "0"),
    ("v_models", "printed_count", "times printed", "2"),
    ("v_models", "last_printed", "last print date 'YYYY-MM-DD', may be NULL", "2025-02-01"),
    ("v_models", "rating", "1-5 stars, may be NULL", "4"),
    ("v_models", "is_missing", "1 when the archive is gone", "0"),
    ("v_model_tags", "model_id", "v_models.id", "42"),
    ("v_model_tags", "tag", "a tag of the model", "dragon"),
    ("v_model_scales", "model_id", "v_models.id", "42"),
    ("v_model_scales", "scale", "a scale of the model", "75 mm"),
    ("v_model_files", "model_id", "v_models.id", "42"),
    ("v_model_files", "filename", "a file inside the archive", "body/head.stl"),
    ("v_model_files", "size", "its size in bytes", "1048576"),
    ("v_model_images", "model_id", "v_models.id", "42"),
    ("v_model_images", "image_count", "images of the model (0: none)", "3"),
    ("v_model_warnings", "model_id", "v_models.id", "42"),
    ("v_model_warnings", "code", "presupported, no_images, nested, no_printable, low_compression, unreadable, name_mismatch, name_needs", "no_images"),
];

/// Make the query views as temporary views on `conn` (the runner's own connection).
fn create_views(conn: &Connection) -> rusqlite::Result<()> {
    for (name, select) in VIEWS {
        conn.execute_batch(&format!("CREATE TEMP VIEW IF NOT EXISTS {name} AS {select}"))?;
    }
    Ok(())
}

/// The views and their columns, as the prompt shows them.
fn schema_card() -> String {
    let mut out = String::new();
    for (view, _) in VIEWS {
        out.push_str(&format!("{view}:\n"));
        for (_, column, meaning, example) in CARD.iter().filter(|c| c.0 == *view) {
            out.push_str(&format!("  {column}: {meaning} (e.g. {example})\n"));
        }
    }
    out
}

/// Worked examples: `(question, plan)`.
const EXAMPLES: &[(&str, &str)] = &[
    ("find me models of batman from stalyn quito", r#"{"kind":"search","query":"title=\"batman\" AND creator=\"Stalyn Quito\"","summary_hint":"Batman models by Stalyn Quito"}"#),
    ("dragons that are not presupported", r#"{"kind":"search","query":"tags=\"dragon\"","filter":{"include":{"presupports":["No"]}},"summary_hint":"Dragons without presupports"}"#),
    ("models from 2024 without images", r#"{"kind":"search","query":"","filter":{"include":{"date":[{"year":2024}],"warning":["no_images"]}},"summary_hint":"2024 models without images"}"#),
    ("which creator has the most presupported models?", r#"{"kind":"sql","query":"SELECT creator, count(*) AS models FROM v_models WHERE presupports IN ('Lychee','Chitubox','Presupported') GROUP BY creator ORDER BY models DESC LIMIT 10","summary_hint":"Creators with the most presupported models"}"#),
    ("how many models per year since 2022?", r#"{"kind":"sql","query":"SELECT release_year, count(*) AS models FROM v_models WHERE release_year >= 2022 GROUP BY release_year ORDER BY release_year","summary_hint":"Models per year since 2022"}"#),
    ("the 5 largest archives without images", r#"{"kind":"sql","query":"SELECT m.title, m.creator, m.archive_size FROM v_models m JOIN v_model_images i ON i.model_id = m.id WHERE i.image_count = 0 ORDER BY m.archive_size DESC LIMIT 5","summary_hint":"Largest archives without images"}"#),
    ("show me the quito ones", r#"{"kind":"clarify","question":"Do you mean the creator Stalyn Quito or the collection Quito Classics?"}"#),
];

/// The most rows an `sql` plan returns.
pub const MAX_ROWS: usize = 500;

/// The prompt for `question`, with the library's `names` the question may mean.
pub fn prompt(question: &str, names: &[(&str, Vec<String>)]) -> String {
    let fields = queries::SEARCH_FIELDS.join(", ");
    let examples: String = EXAMPLES.iter().map(|(q, p)| format!("Q: {q}\nA: {p}\n")).collect();
    let names = if names.is_empty() {
        "(none found)".to_string()
    } else {
        names.iter().map(|(kind, list)| format!("- {kind}: {}", list.join(" | "))).collect::<Vec<_>>().join("\n")
    };
    format!(
        "You turn a question about a library of 3D-printable models into a JSON plan. Reply with the JSON object only.\n\
         \n\
         Plans:\n\
         - {{\"kind\":\"search\",\"query\":…,\"filter\":…,\"summary_hint\":…}} to find models. query uses the search box: \
         field=\"value\" with fields {fields}; AND, OR, NOT in capitals; parentheses; plain words search title, creator, \
         sculptor, collection, path and tags. filter (optional): {{\"include\":{{facet:[values]}},\"exclude\":{{…}},\
         \"has_value\":[section],\"no_value\":[section]}} with facets {facets}; date values are {{\"year\":2024}} or \
         {{\"year\":2024,\"month\":3}}; warning values are codes as in v_model_warnings; presupports values as in v_models.\n\
         - {{\"kind\":\"sql\",\"query\":…,\"summary_hint\":…}} for counts, rankings and anything else: one SQLite SELECT \
         over the views below only, LIMIT at most {MAX_ROWS}.\n\
         - {{\"kind\":\"clarify\",\"question\":…}} when the question could mean different things.\n\
         \n\
         Rules: prefer search when the answer is a list of models. Write names exactly as listed under \"Names in the \
         library\". Never invent names or data. summary_hint is a short title for the answer.\n\
         \n\
         Views:\n{card}\n\
         Names in the library that the question may mean:\n{names}\n\
         \n\
         Examples:\n{examples}\n\
         Q: {question}\nA:",
        facets = FACETS.join(", "),
        card = schema_card(),
    )
}

/// A plan's result.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Answer {
    Models { ids: Vec<i64> },
    Rows { columns: Vec<String>, rows: Vec<Vec<Value>>, cut: bool },
    Clarify { question: String },
}

/// Run `plan` on `conn` (made by [`open_for_plans`] for `sql` plans).
pub fn run(conn: &Connection, plan: &Plan) -> Result<Answer, String> {
    match plan {
        Plan::Search { query, filter, .. } => {
            let spec = filter_spec(filter.as_ref())?;
            let search = queries::Search { text: query.clone(), fields: vec![], fuzzy: false };
            let ids = queries::table_ids(conn, &spec, &search, Some(("title", false))).map_err(|e| e.to_string())?;
            Ok(Answer::Models { ids })
        }
        Plan::Sql { query, .. } => run_sql(conn, query, Duration::from_secs(2)),
        Plan::Clarify { question } => Ok(Answer::Clarify { question: question.clone() }),
    }
}

/// A connection to the library database at `path` that `sql` plans may use: read-only, with
/// the query views and `query_only` on.
pub fn open_for_plans(path: &std::path::Path) -> rusqlite::Result<Connection> {
    let conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    crate::storage::add_path_functions(&conn)?;
    create_views(&conn)?;
    conn.execute_batch("PRAGMA query_only = ON")?;
    Ok(conn)
}

/// One read-only statement, stopped after `limit`, at most [`MAX_ROWS`] rows.
fn run_sql(conn: &Connection, sql: &str, limit: Duration) -> Result<Answer, String> {
    let head = sql.trim_start().to_ascii_uppercase();
    if !head.starts_with("SELECT") && !head.starts_with("WITH") {
        return Err("only a SELECT may run".into());
    }
    let mut st = conn.prepare(sql).map_err(|e| format!("the query does not run: {e}"))?;
    if !st.readonly() {
        return Err("only a SELECT may run".into());
    }
    let columns: Vec<String> = st.column_names().map(str::to_string).collect();
    let done = Arc::new(AtomicBool::new(false));
    let watchdog = {
        let (done, handle) = (done.clone(), conn.get_interrupt_handle());
        std::thread::spawn(move || {
            let start = std::time::Instant::now();
            while !done.load(Ordering::Relaxed) {
                if start.elapsed() >= limit {
                    handle.interrupt();
                    return;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        })
    };
    let result = (|| {
        let mut rows = st.query([])?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            if out.len() == MAX_ROWS {
                return Ok((out, true));
            }
            out.push((0..columns.len()).map(|i| r.get_ref(i).map(cell)).collect::<rusqlite::Result<Vec<_>>>()?);
        }
        Ok((out, false))
    })();
    done.store(true, Ordering::Relaxed);
    let _ = watchdog.join();
    match result {
        Ok((rows, cut)) => Ok(Answer::Rows { columns, rows, cut }),
        Err(rusqlite::Error::SqliteFailure(e, _)) if e.code == rusqlite::ErrorCode::OperationInterrupted => Err("the query took too long".into()),
        Err(e) => Err(format!("the query failed: {e}")),
    }
}

/// A value of a result row as JSON; long texts are cut.
fn cell(v: ValueRef) -> Value {
    match v {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(i) => json!(i),
        ValueRef::Real(f) => json!(f),
        ValueRef::Text(t) => Value::String(String::from_utf8_lossy(t).chars().take(500).collect()),
        ValueRef::Blob(b) => Value::String(format!("<{} bytes>", b.len())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_parse_strictly_or_from_wrapped_replies() {
        let search = Plan::Search { query: "title=\"bat}man\"".into(), filter: None, summary_hint: "x".into() };
        let json = r#"{"kind":"search","query":"title=\"bat}man\"","summary_hint":"x"}"#;
        assert_eq!(parse_plan(json), Ok(search.clone()));
        assert_eq!(parse_plan(&format!("Here you go:\n```json\n{json}\n```\nDone.")), Ok(search.clone()));
        assert_eq!(parse_plan(&format!("<think>maybe {{\"kind\":\"sql\"}}</think>\n{json}")), Ok(search));
        assert!(parse_plan(r#"{"kind":"search","query":"x""#).unwrap_err().contains("no JSON"), "truncated");
        assert!(parse_plan(r#"{"kind":"delete","query":"x"}"#).unwrap_err().contains("not valid"));
        assert!(parse_plan(r#"{"kind":"sql","query":"SELECT 1","extra":1}"#).is_err(), "unknown fields");
        assert_eq!(parse_plan(r#"{"kind":"clarify","question":"Which?"}"#), Ok(Plan::Clarify { question: "Which?".into() }));
    }

    #[test]
    fn filters_take_only_the_listed_facets() {
        let spec = filter_spec(Some(&json!({"include": {"date": [{"year": 2024}, 2023], "warning": ["no_images"]}, "no_value": ["tag"]}))).unwrap();
        assert_eq!(spec.include["date"], [FilterValue::Date(2024, None), FilterValue::Date(2023, None)]);
        assert!(spec.no_value.contains("tag"));
        assert!(filter_spec(Some(&json!({"include": {"sculptor": [3]}}))).unwrap_err().contains("unknown filter facet"));
        assert!(filter_spec(Some(&json!({"include": {"rating": ["five"]}}))).is_err());
        assert!(filter_spec(Some(&json!({"ids": [1]}))).is_err());
        assert!(filter_spec(None).unwrap().include.is_empty());
    }

    #[test]
    fn the_card_lists_every_column_of_the_views() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("models.db");
        crate::storage::migrate(&path, &Default::default()).unwrap();
        let conn = open_for_plans(&path).unwrap();
        for (view, _) in VIEWS {
            let columns: Vec<String> =
                conn.prepare(&format!("SELECT name FROM pragma_table_info('{view}')")).unwrap().query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
            let carded: Vec<&str> = CARD.iter().filter(|c| c.0 == *view).map(|c| c.1).collect();
            assert_eq!(columns, carded, "{view}");
        }
        for (_, plan) in EXAMPLES {
            parse_plan(plan).unwrap();
        }
        let p = prompt("batman", &[("creator", vec!["Stalyn Quito".into()])]);
        assert!(p.contains("- creator: Stalyn Quito") && p.ends_with("Q: batman\nA:"));
        // About four characters a token: the card and examples stay well under 2.5k tokens (N_CTX 8192).
        assert!(p.len() < 10_000, "{} characters", p.len());
    }

    #[test]
    fn plan_sql_only_reads() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("models.db");
        crate::storage::migrate(&path, &Default::default()).unwrap();
        let conn = open_for_plans(&path).unwrap();
        assert!(matches!(run_sql(&conn, "SELECT count(*) AS n FROM v_models", Duration::from_secs(2)), Ok(Answer::Rows { .. })));
        for sql in [
            "DELETE FROM models",
            "SELECT 1; DELETE FROM models",
            "UPDATE models SET title = 'x'",
            "WITH x AS (SELECT 1) DELETE FROM models",
            "CREATE TEMP TABLE t (a)",
            "ATTACH DATABASE ':memory:' AS other",
        ] {
            assert!(run_sql(&conn, sql, Duration::from_secs(2)).is_err(), "{sql}");
        }
        let forever = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n) SELECT count(*) FROM n";
        assert_eq!(run_sql(&conn, forever, Duration::from_millis(100)), Err("the query took too long".into()));
        let many = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 1000) SELECT i FROM n";
        assert!(matches!(run_sql(&conn, many, Duration::from_secs(2)), Ok(Answer::Rows { rows, cut: true, .. }) if rows.len() == MAX_ROWS));
    }
}
