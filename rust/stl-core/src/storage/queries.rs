//! The browser's read queries: table ids and rows, filter-pane values and counts,
//! lookup usage counts, model summaries. A port of `app/services/library_query.py`
//! (`table_ids`, `page_rows`, the predicates of `conditions`), of
//! `app/services/filter_tree.py` and of `lookups.py` / `model_summary.py`.
//!
//! The predicates:
//!
//! * an exclusion keeps the rows without a value (`(...) IS NOT TRUE`: excluding
//!   a creator or a warning does not hide the models that have none);
//! * creator and source compare the exact value, as the pane lists and counts them;
//! * folders are found by library folder and relative folder ([`folder_conditions`]).
//!
//! The pane's sections run side by side ([`SECTIONS`]). Under a filter each is about the models that
//! match the other sections' values: those are read first ([`Scope`]), once for the sections
//! that share them, and handed to every query as a set.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use rusqlite::types::Value;
use rusqlite::{Connection, params_from_iter};

use super::libraries::Roots;
use super::{Result, like_literal};
use crate::winpath::suffix_of;

/// Filter-pane sections, in display order (`FACETS`).
pub const FACETS: &[&str] = &[
    "library", "creator", "source", "tag", "path", "date", "sculptor", "collection", "subcollection", "category",
    "release", "scale", "presupports", "rating", "warning", "filetype",
];

/// Facets that are no filter-pane section, for the Library's Folders tab: `folder` is the
/// archives directly in a folder (absolute, as the Path section spells it), `subtree` those
/// in it or below it, as `path` but on top of the Path section's own values, not beside them.
pub const OTHER_FACETS: &[&str] = &["folder", "subtree"];

/// Keys accepted by the has-value / no-value group filters (`GROUPS`).
/// `check` (the models a crawl added that nobody marked checked yet), `print` (in the print
/// queue) and `printed` (printed at least once) are marks, no section with values.
pub const GROUPS: &[&str] = &[
    "creator", "tag", "source", "date", "sculptor", "collection", "subcollection", "category",
    "release", "scale", "presupports", "warning", "path", "check", "rating", "print", "printed",
];

/// Sections the filter tree can be asked to show (`Show`).
pub const SHOW: &[&str] = &[
    "library", "author", "tags", "source", "date", "sculptor", "collection", "subcollection", "category", "release",
    "scale", "presupports", "path",
];

/// Facets compared against a lookup FK column (`library`: a model's library,
/// the group of its folder; see [`column_of`]).
const ID_FACETS: &[(&str, &str)] = &[
    ("library", LIBRARY),
    ("sculptor", "sculptor_id"),
    ("collection", "collection_id"),
    ("subcollection", "subcollection_id"),
    ("category", "category_id"),
    ("release", "release_id"),
];

/// What the table can sort by: `models_view` columns, and `release_date` (the
/// release year, then its month).
pub const SORT_COLUMNS: &[&str] = &[
    "title", "creator", "source", "sculptor_name", "collection_name", "subcollection_name", "sequence",
    "release_name", "archive_path", "presupports", "created_at", "archive_size", "compression_rate",
    "category_name", "library_name", "release_date", "rating", "printed_count", "last_printed",
];

/// One selected value: text, a lookup id, or a `(year, month)` date.
#[derive(Debug, Clone, PartialEq)]
pub enum FilterValue {
    Text(String),
    Int(i64),
    Date(i64, Option<i64>),
}

/// `FilterSpec`: include/exclude values per facet, has-value / no-value groups,
/// and an optional id restriction. Empty value lists must already be dropped.
#[derive(Debug, Clone, Default)]
pub struct FilterSpec {
    pub include: BTreeMap<String, Vec<FilterValue>>,
    pub exclude: BTreeMap<String, Vec<FilterValue>>,
    pub has_value: BTreeSet<String>,
    pub no_value: BTreeSet<String>,
    pub ids: Option<Vec<i64>>,
}

impl FilterSpec {
    fn facet_active(&self, facet: &str) -> bool {
        self.include.contains_key(facet) || self.exclude.contains_key(facet)
    }

    /// It lets every model through.
    pub fn is_empty(&self) -> bool {
        self.include.is_empty()
            && self.exclude.is_empty()
            && self.has_value.is_empty()
            && self.no_value.is_empty()
            && self.ids.is_none()
    }

    /// The codes of the warnings the filter asks for: those chosen, or all of them for "any warning".
    pub fn warning_codes(&self) -> Vec<&'static str> {
        match self.include.get("warning") {
            Some(values) => Self::texts(values).filter_map(super::warnings::code_of).collect(),
            None if self.has_value.contains("warning") => super::warnings::CODES.iter().map(|(code, _)| *code).collect(),
            None => Vec::new(),
        }
    }

    fn texts(values: &[FilterValue]) -> impl Iterator<Item = &str> {
        values.iter().filter_map(|v| if let FilterValue::Text(s) = v { Some(s.as_str()) } else { None })
    }
}

/// `prune_ancestor_paths`: drop paths whose ancestor is already listed.
fn prune_ancestor_paths(paths: &[&str]) -> Vec<String> {
    let mut normalized: Vec<String> = paths.iter().map(|p| p.replace('\\', "/").trim_end_matches('/').to_string()).collect();
    normalized.sort();
    let mut out: Vec<String> = Vec::new();
    for p in normalized {
        if !out.iter().any(|kept| p.starts_with(&format!("{kept}/"))) {
            out.push(p);
        }
    }
    out
}

/// A SQL fragment with its parameters.
#[derive(Debug, Clone, Default, PartialEq)]
struct Sql {
    text: String,
    params: Vec<Value>,
}

impl Sql {
    fn new(text: impl Into<String>) -> Self {
        Sql { text: text.into(), params: Vec::new() }
    }

    fn with(text: impl Into<String>, params: Vec<Value>) -> Self {
        Sql { text: text.into(), params }
    }

    /// `a AND b AND ...` (empty: none).
    fn and(parts: Vec<Sql>) -> Option<Sql> {
        if parts.is_empty() {
            return None;
        }
        let mut out = Sql::default();
        let texts: Vec<String> = parts.iter().map(|p| p.text.clone()).collect();
        out.text = texts.join(" AND ");
        for p in parts {
            out.params.extend(p.params);
        }
        Some(out)
    }
}

fn placeholders(n: usize) -> String {
    vec!["?"; n].join(", ")
}

fn text_values<'a>(values: impl Iterator<Item = &'a str>) -> Vec<Value> {
    values.map(|s| Value::Text(s.to_string())).collect()
}

/// `expr` is one of `values`, or with `exclude` is not (a NULL is not one of them).
fn one_of(expr: &str, values: Vec<Value>, exclude: bool) -> Sql {
    let test = format!("{expr} IN ({})", placeholders(values.len()));
    Sql::with(if exclude { format!("({test}) IS NOT TRUE") } else { test }, values)
}

fn int_values(values: &[FilterValue]) -> Vec<Value> {
    values
        .iter()
        .filter_map(|v| match v {
            FilterValue::Int(i) => Some(Value::Integer(*i)),
            _ => None,
        })
        .collect()
}

const TAGGED: &str = "SELECT model_tags.model_id FROM model_tags JOIN tags ON model_tags.tag_id = tags.id";

/// A facet's included values, then its excluded ones (`true`), where it has any.
fn sides<'a>(spec: &'a FilterSpec, facet: &str) -> impl Iterator<Item = (&'a [FilterValue], bool)> {
    [(spec.include.get(facet), false), (spec.exclude.get(facet), true)].into_iter().filter_map(|(vs, exclude)| vs.map(|vs| (vs.as_slice(), exclude)))
}

/// `conditions(spec, cols, skip=...)` over table `t` (`models` or `models_view`), in a fixed
/// order: ids, then each facet, then the has-value and no-value groups. `folders`: those of
/// [`folder_conditions`].
fn conditions(spec: &FilterSpec, t: &str, skip: Option<&str>, folders: &[(&'static str, Sql)]) -> Vec<Sql> {
    let want = |facet: &str| Some(facet) != skip && spec.facet_active(facet);
    let texts = |vs: &[FilterValue]| text_values(FilterSpec::texts(vs));
    let mut out = Vec::new();

    if let Some(ids) = &spec.ids {
        out.push(Sql::with(format!("{t}.id IN (SELECT value FROM json_each(?))"), vec![Value::Text(super::id_json(ids))]));
    }
    for facet in ["creator", "source"] {
        if want(facet) {
            out.extend(sides(spec, facet).map(|(vs, exclude)| one_of(&format!("{t}.{facet}"), texts(vs), exclude)));
        }
    }
    if want("tag") {
        out.extend(sides(spec, "tag").map(|(vs, exclude)| member_of(t, &format!("{TAGGED} WHERE tags.name"), texts(vs), exclude)));
    }
    out.extend(folders.iter().filter(|(facet, _)| want(facet)).map(|(_, s)| s.clone()));
    if want("date") {
        out.extend(sides(spec, "date").map(|(vs, exclude)| date_condition(t, vs, exclude)));
    }
    for &(facet, column) in ID_FACETS {
        if want(facet) {
            out.extend(sides(spec, facet).map(|(vs, exclude)| one_of(&column_of(t, column), int_values(vs), exclude)));
        }
    }
    if want("scale") {
        out.extend(sides(spec, "scale").map(|(vs, exclude)| member_of(t, SCALED, int_values(vs), exclude)));
    }
    if want("presupports") {
        out.extend(sides(spec, "presupports").map(|(vs, exclude)| one_of(&format!("{t}.presupports"), texts(vs), exclude)));
    }
    if want("rating") {
        out.extend(sides(spec, "rating").map(|(vs, exclude)| one_of(&format!("{t}.rating"), int_values(vs), exclude)));
    }
    if want("warning") {
        out.extend(sides(spec, "warning").map(|(vs, exclude)| warning_condition(t, vs, exclude)));
    }
    if want("filetype") {
        out.extend(sides(spec, "filetype").map(|(vs, exclude)| filetype_condition(t, vs, exclude)));
    }
    for key in &spec.has_value {
        out.push(Sql::new(group_has_value(key, t)));
    }
    for key in &spec.no_value {
        out.push(Sql::new(format!("NOT ({})", group_has_value(key, t))));
    }
    out
}

const SCALED: &str = "SELECT model_scales.model_id FROM model_scales WHERE model_scales.scale_id";

/// The model is (with `exclude`, is not) among those `select` gives for one of `values`:
/// `select` ends with the column compared (`… WHERE tags.name`).
fn member_of(t: &str, select: &str, values: Vec<Value>, exclude: bool) -> Sql {
    let neg = if exclude { "NOT " } else { "" };
    Sql::with(format!("{t}.id {neg}IN ({select} IN ({}))", placeholders(values.len())), values)
}

/// The conditions of the facets on folders, over table `t`, each with its facet: `path` (the
/// Path section's values) and `subtree` (on top of them) take the folders below the chosen ones
/// too, `folder` only the archives directly in them. Made once for a request: it takes the
/// library folders' roots to tell where a folder is.
fn folder_conditions(conn: &Connection, spec: &FilterSpec, t: &str) -> Result<Vec<(&'static str, Sql)>> {
    let mut out = Vec::new();
    for (facet, below) in [("path", true), ("folder", false), ("subtree", true)] {
        for (values, exclude) in sides(spec, facet) {
            let folders: Vec<&str> = FilterSpec::texts(values).collect();
            if !folders.is_empty() {
                let s = in_folders(conn, t, &folders, below)?;
                out.push((facet, if exclude { Sql::with(format!("NOT ({})", s.text), s.params) } else { s }));
            }
        }
    }
    Ok(out)
}

/// The archives in `folders` (absolute, as the folder tree spells them), with `below` those in
/// the folders below them too: by library folder and relative folder, which have an index.
fn in_folders(conn: &Connection, t: &str, folders: &[&str], below: bool) -> Result<Sql> {
    let roots = Roots::load(conn)?;
    let mut parts: Vec<String> = Vec::new();
    let mut params: Vec<Value> = Vec::new();
    let mut whole: BTreeSet<i64> = BTreeSet::new();
    let folders = if below { prune_ancestor_paths(folders) } else { folders.iter().map(|f| f.to_string()).collect() };
    for folder in &folders {
        for (library, rel) in roots.places(folder) {
            match rel {
                None if !below => {}
                None => _ = whole.insert(library),
                Some(rel) if below && rel.is_empty() => _ = whole.insert(library),
                Some(rel) => {
                    for rel in spellings(conn, library, rel)? {
                        parts.push(format!("{t}.library_id = ? AND {t}.rel_folder = ?"));
                        params.extend([Value::Integer(library), Value::Text(rel.clone())]);
                        if below {
                            // Everything that begins with `rel/`: `0` comes after `/`.
                            parts.push(format!("{t}.library_id = ? AND {t}.rel_folder > ? AND {t}.rel_folder < ?"));
                            params.extend([Value::Integer(library), Value::Text(format!("{rel}/")), Value::Text(format!("{rel}0"))]);
                        }
                    }
                }
            }
        }
    }
    let libraries: i64 = conn.query_row("SELECT count(*) FROM libraries", [], |r| r.get(0))?;
    if whole.len() as i64 == libraries {
        return Ok(Sql::new(if whole.is_empty() { "0" } else { "1" }));
    }
    for library in whole {
        parts.push(format!("{t}.library_id = ?"));
        params.push(Value::Integer(library));
    }
    if parts.is_empty() {
        return Ok(Sql::new("0"));
    }
    Ok(Sql::with(format!("({})", parts.join(" OR ")), params))
}

/// The folder `rel` of a library folder as its records spell it. A folder renamed on Windows in
/// letter case only is still found by the name it had, in a saved view or a link.
fn spellings(conn: &Connection, library: i64, rel: String) -> Result<Vec<String>> {
    if !crate::relpath::CASE_INSENSITIVE {
        return Ok(vec![rel]);
    }
    const KNOWN: &str = "SELECT EXISTS (SELECT 1 FROM models WHERE library_id = ?1 AND rel_folder = ?2) \
         OR EXISTS (SELECT 1 FROM models WHERE library_id = ?1 AND rel_folder > ?2 || '/' AND rel_folder < ?2 || '0')";
    if conn.query_row(KNOWN, rusqlite::params![library, rel], |r| r.get(0))? {
        return Ok(vec![rel]);
    }
    let key = rel.to_lowercase();
    let mut found = BTreeSet::new();
    let mut st = conn.prepare("SELECT DISTINCT rel_folder FROM models WHERE library_id = ?1")?;
    let mut rows = st.query([library])?;
    while let Some(row) = rows.next()? {
        let folder = row.get_ref(0)?.as_str()?;
        let end = folder.match_indices('/').nth(rel.matches('/').count()).map_or(folder.len(), |(i, _)| i);
        if folder[..end].to_lowercase() == key {
            found.insert(folder[..end].to_string());
        }
    }
    Ok(found.into_iter().collect())
}

/// Released in one of the years or months of `values` (with `exclude`, in none of them).
fn date_condition(t: &str, values: &[FilterValue], exclude: bool) -> Sql {
    let mut parts = Vec::new();
    let mut params = Vec::new();
    for v in values {
        let FilterValue::Date(y, m) = v else { continue };
        params.push(Value::Integer(*y));
        match m {
            None => parts.push(format!("{t}.release_year = ?")),
            Some(m) => {
                parts.push(format!("{t}.release_year = ? AND {t}.release_month = ?"));
                params.push(Value::Integer(*m));
            }
        }
    }
    let joined = parts.iter().map(|p| format!("({p})")).collect::<Vec<_>>().join(" OR ");
    let text = if exclude { format!("({joined}) IS NOT TRUE") } else { format!("({joined})") };
    Sql::with(text, params)
}

/// The model has a warning of one of `values` (with `exclude`, of none of them): codes of
/// `model_warnings`, or the text of their lines (filters saved before codes); any other
/// value is looked for in the warning's text.
fn warning_condition(t: &str, values: &[FilterValue], exclude: bool) -> Sql {
    let (mut codes, mut texts) = (Vec::new(), Vec::new());
    for v in FilterSpec::texts(values) {
        match super::warnings::code_of(v) {
            Some(code) if !codes.contains(&code) => codes.push(code),
            Some(_) => {}
            None => texts.push(v),
        }
    }
    let mut parts = Vec::new();
    let mut params = text_values(codes.iter().copied());
    if !codes.is_empty() {
        parts.push(format!("{t}.id IN (SELECT model_id FROM model_warnings WHERE code IN ({}))", placeholders(codes.len())));
    }
    for _ in &texts {
        parts.push(format!("{t}.warning LIKE '%' || ? || '%' ESCAPE '!'"));
    }
    params.extend(escaped(text_values(texts.into_iter())));
    let joined = parts.join(" OR ");
    Sql::with(if exclude { format!("({joined}) IS NOT TRUE") } else { format!("({joined})") }, params)
}

/// The archive's name ends with one of the suffixes in `values` (with `exclude`, none of them).
fn filetype_condition(t: &str, values: &[FilterValue], exclude: bool) -> Sql {
    let p: Vec<Value> = FilterSpec::texts(values).map(|e| Value::Text(format!("%{}", like_literal(e)))).collect();
    let (part, join) = if exclude {
        (format!("lower({t}.rel_path) NOT LIKE ? ESCAPE '!'"), " AND ")
    } else {
        (format!("lower({t}.rel_path) LIKE ? ESCAPE '!'"), " OR ")
    };
    Sql::with(format!("({})", vec![part; p.len()].join(join)), p)
}

/// The "column" of a model's library: the library (`library_groups`) of its
/// folder (`models.library_id`).
const LIBRARY: &str = "library_group";

/// SQL for the facet column `col` of table `t`.
fn column_of(t: &str, col: &str) -> String {
    if col == LIBRARY { format!("(SELECT group_id FROM libraries WHERE libraries.id = {t}.library_id)") } else { format!("{t}.{col}") }
}

/// Text values matched literally in `LIKE … ESCAPE '!'`.
fn escaped(values: Vec<Value>) -> Vec<Value> {
    values.into_iter().map(|v| if let Value::Text(s) = v { Value::Text(like_literal(&s)) } else { v }).collect()
}

fn group_has_value(key: &str, t: &str) -> String {
    let non_empty = |col: &str| format!("({t}.{col} IS NOT NULL AND {t}.{col} != '')");
    match key {
        "tag" => format!("{t}.id IN (SELECT DISTINCT model_tags.model_id FROM model_tags)"),
        "scale" => format!("{t}.id IN (SELECT DISTINCT model_scales.model_id FROM model_scales)"),
        "date" => format!("{t}.release_year IS NOT NULL"),
        "path" => non_empty("rel_path"),
        "check" => format!("{t}.needs_check"),
        "rating" => format!("{t}.rating IS NOT NULL"),
        "print" => format!("{t}.to_print"),
        "printed" => format!("{t}.printed_count > 0"),
        k => match ID_FACETS.iter().find(|(f, _)| *f == k) {
            Some((_, col)) => format!("{} IS NOT NULL", column_of(t, col)),
            None if matches!(k, "creator" | "source" | "presupports" | "warning") => non_empty(k),
            None => "0".to_string(), // not a group: nothing has it (and no name reaches the SQL)
        },
    }
}

/// Fields the browser's search can look in.
pub const SEARCH_FIELDS: &[&str] = &[
    "title", "creator", "source", "sculptor", "collection", "subcollection", "category", "release", "path", "tags",
    "description", "url",
];

/// The fields searched when none are named.
const DEFAULT_SEARCH: &[&str] = &["title", "creator", "sculptor", "collection", "path", "tags"];

/// The browser's search box: `text` in `fields` (none: [`DEFAULT_SEARCH`]),
/// as a substring, or with [`fuzzy`](crate::fuzzy) word matching.
#[derive(Debug, Clone, Default)]
pub struct Search {
    pub text: String,
    pub fields: Vec<String>,
    pub fuzzy: bool,
}

/// A search field's value in `models_view` (`tags`: the names joined by spaces).
fn search_column(field: &str) -> Option<String> {
    Some(match field {
        "title" | "creator" | "source" => format!("models_view.{field}"),
        "sculptor" | "collection" | "subcollection" | "category" | "release" => format!("models_view.{field}_name"),
        "path" => "models_view.archive_path".into(),
        "description" | "url" => format!("(SELECT m.{field} FROM models m WHERE m.id = models_view.id)"),
        "tags" => "(SELECT group_concat(tags.name, ' ') FROM model_tags JOIN tags ON model_tags.tag_id = tags.id \
                   WHERE model_tags.model_id = models_view.id)"
            .into(),
        _ => return None,
    })
}

/// The search box's query (see [`super::search_query`]): each term in its fields.
fn search_condition(search: &Search) -> Result<Sql> {
    use super::search_query::{Query, parse};
    let fields: Vec<&str> = if search.fields.is_empty() {
        DEFAULT_SEARCH.to_vec()
    } else {
        search.fields.iter().map(String::as_str).collect()
    };
    fn sql(q: &Query, fields: &[&str], fuzzy: bool) -> Result<Sql> {
        let join = |parts: &[Query], op: &str| -> Result<Sql> {
            let parts = parts.iter().map(|p| sql(p, fields, fuzzy)).collect::<Result<Vec<_>>>()?;
            let text = parts.iter().map(|p| p.text.as_str()).collect::<Vec<_>>().join(op);
            Ok(Sql::with(format!("({text})"), parts.into_iter().flat_map(|p| p.params).collect()))
        };
        match q {
            Query::Text(t) => text_condition(t, fields, fuzzy),
            Query::Field(f, t) => text_condition(t, &[f.as_str()], fuzzy),
            // A field that is empty does not hold the text either.
            Query::Not(q) => sql(q, fields, fuzzy).map(|s| Sql::with(format!("NOT coalesce({}, 0)", s.text), s.params)),
            Query::And(parts) => join(parts, " AND "),
            Query::Or(parts) => join(parts, " OR "),
        }
    }
    match parse(&search.text) {
        Some(q) => sql(&q, &fields, search.fuzzy),
        None => Ok(Sql::new("1")),
    }
}

/// `text` in any of `fields`, as a substring or fuzzy.
fn text_condition(text: &str, fields: &[&str], fuzzy: bool) -> Result<Sql> {
    let mut cols = Vec::new();
    for f in fields {
        cols.push(search_column(f).ok_or_else(|| rusqlite::Error::InvalidParameterName(format!("not a search field: {f}")))?);
    }
    if fuzzy {
        // All the fields as one text, so the words may come from different fields.
        let text_sql = cols.iter().map(|c| format!("coalesce({c}, '')")).collect::<Vec<_>>().join(" || ' ' || ");
        return Ok(Sql::with(format!("fuzzy_match({text_sql}, ?)"), vec![Value::Text(text.to_string())]));
    }
    let pat = format!("%{}%", like_literal(text));
    // `LIKE` ignores the case of ASCII letters, and that is all SQLite's `lower()` folds
    // (no ICU in this build): `lower()` on both sides found the same rows in twice the time.
    let parts: Vec<String> = fields
        .iter()
        .zip(&cols)
        .map(|(f, c)| match *f {
            // Through the tag names (a small table) rather than joining them per model.
            "tags" => format!("models_view.id IN ({TAGGED} WHERE tags.name LIKE ? ESCAPE '!')"),
            _ => format!("{c} LIKE ? ESCAPE '!'"),
        })
        .collect();
    let n = parts.len();
    Ok(Sql::with(format!("({})", parts.join(" OR ")), vec![Value::Text(pat); n]))
}

/// `table_ids`: the ids the browser table shows, in display order (`None`: by id).
pub fn table_ids(conn: &Connection, spec: &FilterSpec, search: &Search, sort: Option<(&str, bool)>) -> Result<Vec<i64>> {
    let mut parts = conditions(spec, "models_view", None, &folder_conditions(conn, spec, "models_view")?);
    if !search.text.trim().is_empty() {
        parts.push(search_condition(search)?);
    }
    let mut sql = String::from("SELECT models_view.id FROM models_view");
    let mut params = Vec::new();
    if let Some(w) = Sql::and(parts) {
        sql.push_str(&format!(" WHERE {}", w.text));
        params = w.params;
    }
    if let Some((column, descending)) = sort {
        if !SORT_COLUMNS.contains(&column) {
            return Err(rusqlite::Error::InvalidParameterName(format!("not a sortable column: {column}")));
        }
        let dir = if descending { "DESC" } else { "ASC" };
        let order = match column {
            "release_date" => format!("models_view.release_year {dir} NULLS LAST, models_view.release_month {dir} NULLS LAST"),
            _ => format!("models_view.{column} {dir} NULLS LAST"),
        };
        sql.push_str(&format!(" ORDER BY {order}, models_view.id"));
    }
    let mut st = conn.prepare(&sql)?;
    let mut ids: Vec<i64> = st.query_map(params_from_iter(params), |r| r.get(0))?.collect::<Result<_>>()?;
    if sort.is_none() {
        // They come in the order of the index the filter was read from. Sorted here, not by
        // `ORDER BY`: that would make SQLite prefer reading every record.
        ids.sort_unstable();
    }
    Ok(ids)
}

/// A display row; see `page_rows`.
#[derive(Debug, Clone, Default)]
pub struct PageRow {
    pub id: i64,
    pub title: Option<String>,
    pub creator: Option<String>,
    pub source: Option<String>,
    pub release_year: Option<i64>,
    pub release_month: Option<i64>,
    pub archive_path: Option<String>,
    pub presupports: Option<String>,
    pub warning: Option<String>,
    pub archive_size: Option<i64>,
    pub compression_rate: Option<f64>,
    pub sequence: Option<i64>,
    pub created_at: Option<String>,
    pub sculptor_name: Option<String>,
    pub collection_name: Option<String>,
    pub subcollection_name: Option<String>,
    pub category_name: Option<String>,
    pub release_name: Option<String>,
    pub scales: String,
    pub tags: String,
    pub to_print: Option<bool>,
    /// Added by a crawl and not marked checked yet.
    pub needs_check: bool,
    pub printed_count: i64,
    /// The last print's day (`YYYY-MM-DD`).
    pub last_printed: Option<String>,
    /// 1 to 5.
    pub rating: Option<i64>,
    pub url: Option<String>,
    pub description: Option<String>,
    pub updated_at: Option<String>,
    pub archive_folder: Option<String>,
    pub archive_hash: Option<String>,
    pub is_missing: Option<bool>,
    /// Images catalogued for the model.
    pub image_count: i64,
    pub library_id: i64,
    pub library_name: String,
    /// The archive's path relative to its library (`/` form).
    pub rel_path: String,
}

/// `page_rows`: rows for `ids` in that order (missing ids skipped).
pub fn page_rows(conn: &Connection, ids: &[i64]) -> Result<Vec<PageRow>> {
    let json = Value::Text(super::id_json(ids));
    let mut st = conn.prepare(
        "SELECT v.id, v.title, v.creator, v.source, v.release_year, v.release_month, v.archive_path, v.presupports, \
         v.warning, v.archive_size, v.compression_rate, v.sequence, v.created_at, v.sculptor_name, v.collection_name, \
         v.subcollection_name, v.category_name, v.release_name, v.to_print, \
         m.url, m.description, m.updated_at, \
         posix_join((SELECT root FROM libraries WHERE libraries.id = v.library_id), v.rel_folder), m.archive_hash, m.is_missing, \
         (SELECT count(*) FROM images i WHERE i.model_id = v.id), v.library_id, v.library_name, v.rel_path, m.needs_check, \
         m.printed_count, m.last_printed, m.rating \
         FROM models_view v JOIN models m ON m.id = v.id WHERE v.id IN (SELECT value FROM json_each(?1))",
    )?;
    let mut by_id: HashMap<i64, PageRow> = st
        .query_map([&json], |r| {
            Ok(PageRow {
                id: r.get(0)?,
                title: r.get(1)?,
                creator: r.get(2)?,
                source: r.get(3)?,
                release_year: r.get(4)?,
                release_month: r.get(5)?,
                archive_path: r.get(6)?,
                presupports: r.get(7)?,
                warning: r.get(8)?,
                archive_size: r.get(9)?,
                compression_rate: r.get(10)?,
                sequence: r.get(11)?,
                created_at: r.get(12)?,
                sculptor_name: r.get(13)?,
                collection_name: r.get(14)?,
                subcollection_name: r.get(15)?,
                category_name: r.get(16)?,
                release_name: r.get(17)?,
                scales: String::new(),
                tags: String::new(),
                to_print: r.get(18)?,
                needs_check: r.get::<_, Option<bool>>(29)?.unwrap_or(false),
                printed_count: r.get::<_, Option<i64>>(30)?.unwrap_or(0),
                last_printed: r.get(31)?,
                rating: r.get(32)?,
                url: r.get(19)?,
                description: r.get(20)?,
                updated_at: r.get(21)?,
                archive_folder: r.get(22)?,
                archive_hash: r.get(23)?,
                is_missing: r.get(24)?,
                image_count: r.get(25)?,
                library_id: r.get(26)?,
                library_name: r.get(27)?,
                rel_path: r.get(28)?,
            })
        })?
        .map(|r| r.map(|row| (row.id, row)))
        .collect::<Result<_>>()?;
    for (join, fk, lookup, is_tags) in
        [("model_tags", "tag_id", "tags", true), ("model_scales", "scale_id", "scales", false)]
    {
        let mut st = conn.prepare(&format!(
            "SELECT {join}.model_id, {lookup}.name FROM {join} JOIN {lookup} ON {join}.{fk} = {lookup}.id \
             WHERE {join}.model_id IN (SELECT value FROM json_each(?1)) ORDER BY {join}.model_id, {lookup}.id"
        ))?;
        let mut rows = st.query([&json])?;
        while let Some(r) = rows.next()? {
            let (mid, name): (i64, String) = (r.get(0)?, r.get(1)?);
            if let Some(row) = by_id.get_mut(&mid) {
                let s = if is_tags { &mut row.tags } else { &mut row.scales };
                if !s.is_empty() {
                    s.push_str(", ");
                }
                s.push_str(&name);
            }
        }
    }
    Ok(ids.iter().filter_map(|id| by_id.remove(id)).collect())
}

/// `usage_counts(kind)`: `{lookup id: models referencing it}`.
pub fn usage_counts(conn: &Connection, kind: &str) -> Result<HashMap<i64, i64>> {
    let (table, col) = usage_column(kind)?;
    let mut st = conn.prepare(&format!(
        "SELECT {table}.{col}, count(*) FROM {table} WHERE {table}.{col} IS NOT NULL GROUP BY {table}.{col}"
    ))?;
    st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
}

fn usage_column(kind: &str) -> Result<(&'static str, &'static str)> {
    Ok(match kind {
        "tag" => ("model_tags", "tag_id"),
        "scale" => ("model_scales", "scale_id"),
        "category" => ("models", "category_id"),
        "collection" => ("models", "collection_id"),
        "subcollection" => ("models", "subcollection_id"),
        "sculptor" => ("models", "sculptor_id"),
        "release" => ("models", "release_id"),
        other => return Err(rusqlite::Error::InvalidParameterName(format!("unknown lookup kind: {other}"))),
    })
}

/// A model summary column value.
pub type SummaryValue = Value;

/// `model_summary`: `(column, value)` pairs, or `None` when the model is gone.
pub fn model_summary(conn: &Connection, model_id: i64) -> Result<Option<Vec<(String, SummaryValue)>>> {
    let mut st = conn.prepare(
        "SELECT v.id, v.title, v.creator, v.source, v.sculptor_name, v.collection_name, \
         v.subcollection_name, v.category_name, v.release_name, v.release_year, \
         v.release_month, v.archive_path, v.archive_size, v.is_missing, v.warning, \
         v.presupports, v.compression_rate, v.sequence, v.created_at, v.to_print, m.needs_check, m.printed_count, m.last_printed, m.rating, \
         m.url, m.description, \
         (SELECT group_concat(t.name, ', ') FROM model_tags mt \
            JOIN tags t ON t.id = mt.tag_id WHERE mt.model_id = v.id) AS tags, \
         (SELECT group_concat(s.name, ', ') FROM model_scales ms \
            JOIN scales s ON s.id = ms.scale_id WHERE ms.model_id = v.id) AS scales, \
         (SELECT count(*) FROM images i WHERE i.model_id = v.id) AS image_count, \
         (SELECT count(*) FROM archive_files a WHERE a.model_id = v.id) AS file_count, \
         (SELECT count(*) FROM stl_files f WHERE f.model_id = v.id) AS stl_count \
         FROM models_view v JOIN models m ON m.id = v.id WHERE v.id = ?1",
    )?;
    let names: Vec<String> = st.column_names().map(str::to_string).collect();
    let mut rows = st.query([model_id])?;
    let Some(r) = rows.next()? else { return Ok(None) };
    let mut out = Vec::with_capacity(names.len());
    for (i, n) in names.into_iter().enumerate() {
        out.push((n, r.get::<_, Value>(i)?));
    }
    Ok(Some(out))
}

// ── Filter pane ──────────────────────────────────────────────────────────────

/// What is counted: the models with a value of a facet (a text, or the id of a lookup's row),
/// released in a month or a year, or with any value of a facet or a mark (see [`GROUPS`]).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Key {
    Text(&'static str, String),
    Int(&'static str, i64),
    Month(i64, Option<i64>),
    Year(i64),
    Group(&'static str),
}

/// How many models have each filter value.
pub type Counts = HashMap<Key, i64>;

/// A collection with its subcollections: `(name, id, [(sub name, sub id)])`.
pub type Collection = (String, i64, Vec<(String, i64)>);

/// The filter pane's lists and counts.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct FilterTree {
    /// Over the whole library.
    pub counts: Counts,
    /// Under a filter: over the models that match the other sections'.
    pub scoped_counts: Counts,
    pub creators: Vec<String>,
    pub tags: Vec<String>,
    pub sources: Vec<String>,
    pub dates: Vec<(i64, Option<i64>)>,
    pub libraries: Vec<(String, i64)>,
    pub sculptors: Vec<(String, i64)>,
    pub collections: Vec<(String, i64)>,
    pub sub_by_col: Vec<Collection>,
    pub categories: Vec<(String, i64)>,
    pub releases: Vec<(String, i64)>,
    pub scales: Vec<(String, i64)>,
    pub presupports: Vec<String>,
    pub filetypes: Vec<String>,
    pub folders: Vec<FolderList>,
    pub scoped: bool,
}

/// Which sections the tree shows (`show` flags).
#[derive(Debug, Clone, Default)]
pub struct Show(pub HashSet<String>);

impl Show {
    fn get(&self, k: &str) -> bool {
        self.0.contains(k)
    }
}

/// The folders below the root of a library folder that hold archives, in the order of a walk
/// through them: a folder, the folders in it, then the next. The lists go together.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct FolderList {
    /// The library folder (`libraries.id`), and its root as `posix_join` spells it.
    pub id: i64,
    pub root: String,
    /// The archives in it, at any depth.
    pub count: i64,
    pub names: Vec<String>,
    /// How many of the folders above each are below the root.
    pub depths: Vec<u32>,
    /// The archives in each, at any depth.
    pub counts: Vec<i64>,
}

impl FolderList {
    /// Add `n` archives directly in `folder` (relative). Folders must come in the order of the
    /// walk, `way` being the one to the folder before.
    fn add(&mut self, way: &mut Vec<usize>, folder: &str, n: i64) {
        self.count += n;
        for (depth, part) in folder.split('/').filter(|p| !p.is_empty()).enumerate() {
            if way.get(depth).is_none_or(|&at| self.names[at] != part) {
                way.truncate(depth);
                way.push(self.names.len());
                self.names.push(part.to_string());
                self.depths.push(depth as u32);
                self.counts.push(0);
            }
            self.counts[way[depth]] += n;
        }
    }

    /// Count `n` archives of a library folder at `folder` (relative) in the folders above it.
    fn add_inner(&mut self, folder: &str, n: i64) {
        self.count += n;
        let mut from = 0;
        for (depth, part) in folder.split('/').enumerate() {
            // The folders in the one before are those of this depth until a shallower one.
            let inside = self.depths[from..].iter().take_while(|&&d| d as usize >= depth).count();
            let Some(at) = (from..from + inside).find(|&i| self.depths[i] as usize == depth && self.names[i] == part) else { return };
            self.counts[at] += n;
            from = at + 1;
        }
    }
}

/// The library folders that hold archives (in scope), each with its folders. A library folder
/// inside another counts in the folders above it there: choosing one of them shows its archives.
fn folder_lists(s: &Section) -> Result<Vec<FolderList>> {
    let mut found: BTreeMap<i64, Vec<(String, i64)>> = BTreeMap::new();
    // Counted here, in half the time that `GROUP BY` takes.
    let sql = format!("SELECT library_id, rel_folder FROM models WHERE {} ORDER BY library_id, rel_folder", s.holds("id"));
    s.each(&sql, |r| {
        let folders = found.entry(r.get(0)?).or_default();
        let folder = r.get_ref(1)?.as_str()?;
        match folders.last_mut() {
            Some((last, n)) if last == folder => *n += 1,
            _ => folders.push((folder.to_string(), 1)),
        }
        Ok(())
    })?;
    let roots = Roots::load(&*s.pool.get()?)?;
    let mut lists: Vec<FolderList> = Vec::new();
    for (id, mut folders) in found {
        let root = roots.root(id).map(|root| crate::relpath::posix_join(root, "")).unwrap_or_default();
        // Part by part, as a walk goes: `A/x` before `A b`, though a space sorts before a slash.
        let part = |b: u8| if b == b'/' { 0 } else { b as u16 + 1 };
        folders.sort_by(|(a, _), (b, _)| a.bytes().map(part).cmp(b.bytes().map(part)));
        let mut list = FolderList { id, root, ..Default::default() };
        let mut way = Vec::new();
        for (folder, n) in folders {
            list.add(&mut way, &folder, n);
        }
        lists.push(list);
    }
    let own: Vec<(String, i64)> = lists.iter().map(|l| (l.root.clone(), l.count)).collect();
    for list in &mut lists {
        for (root, n) in &own {
            if let Some(folder) = crate::relpath::below(&list.root, root).filter(|f| !f.is_empty()) {
                list.add_inner(&folder, *n);
            }
        }
    }
    Ok(lists)
}

/// The models a section lists and counts the values of: those that match every other
/// section's filter.
struct Scope {
    models: i64,
    /// What [`Scope::holds`] compares with. A large part of the library: a bit for each id (see
    /// `in_bits` in [`super::add_path_functions`]), asked about each entry of the index a
    /// section reads. A small one: the ids as JSON, which lead to the entries.
    ids: Value,
}

impl Scope {
    /// `last`: the largest id of a model, which is about how many there are.
    fn of(ids: &[i64], last: i64) -> Scope {
        let few = (ids.len() as i64) * 10 < last || ids.iter().any(|&id| id < 0);
        let value = if few {
            Value::Text(super::id_json(ids))
        } else {
            let last = ids.iter().copied().fold(last, i64::max);
            let mut bits = vec![0; last as usize / 8 + 1];
            for &id in ids {
                bits[id as usize / 8] |= 1 << (id % 8);
            }
            Value::Blob(bits)
        };
        Scope { models: ids.len() as i64, ids: value }
    }

    fn few(&self) -> bool {
        matches!(self.ids, Value::Text(_))
    }

    /// That `column`, a model's id, is one of them, given [`Scope::ids`] as the only parameter.
    fn holds(&self, column: &str) -> String {
        if self.few() { format!("{column} IN (SELECT value FROM json_each(?1))") } else { format!("in_bits(?1, {column})") }
    }
}

/// Per facet its section's scope, where the filter gives it one.
type Scopes = HashMap<&'static str, std::sync::Arc<Scope>>;

fn scopes_of(pool: &super::pool::Pool, spec: &FilterSpec) -> Result<Scopes> {
    use rayon::prelude::*;
    let conn = pool.get()?;
    let folders = folder_conditions(&conn, spec, "models")?;
    let last = conn.query_row("SELECT coalesce(max(id), 0) FROM models", [], |r| r.get(0))?;
    drop(conn);
    // Most sections have the same one: each is read once.
    let mut wanted: Vec<(Sql, Vec<&'static str>)> = Vec::new();
    for &facet in FACETS {
        let Some(w) = Sql::and(conditions(spec, "models", Some(facet), &folders)) else { continue };
        match wanted.iter_mut().find(|(other, _)| *other == w) {
            Some((_, facets)) => facets.push(facet),
            None => wanted.push((w, vec![facet])),
        }
    }
    let read = wanted.into_par_iter().map(|(w, facets)| {
        let conn = pool.get()?;
        let mut st = conn.prepare(&format!("SELECT models.id FROM models WHERE {}", w.text))?;
        let ids = st.query_map(params_from_iter(w.params), |r| r.get(0))?.collect::<Result<Vec<i64>>>()?;
        Ok((std::sync::Arc::new(Scope::of(&ids, last)), facets))
    });
    let read = read.collect::<Result<Vec<_>>>()?;
    Ok(read.into_iter().flat_map(|(scope, facets)| facets.into_iter().map(move |f| (f, scope.clone()))).collect())
}

/// The pane's sections at once, each with connections of its own: on a hard disk the reads of
/// several indexes queue together instead of one after the other.
fn sections(pool: &super::pool::Pool, scopes: Option<&Scopes>, show: &Show, counts: bool) -> Result<FilterTree> {
    use rayon::prelude::*;
    let parts = SECTIONS.par_iter().map(|(facet, section)| {
        let scope = scopes.and_then(|s| s.get(facet)).map(|s| &**s);
        // Under a filter, a section that none of the others narrows has the library's counts.
        let counts = counts && (scopes.is_none() || scope.is_some());
        let mut ft = FilterTree::default();
        section(&Section { pool, scope, show, counts }, &mut ft)?;
        Ok(ft)
    });
    let mut ft = FilterTree::default();
    for part in parts.collect::<Result<Vec<_>>>()? {
        ft.absorb(part);
    }
    Ok(ft)
}

/// The tree without a filter.
pub fn filter_tree(pool: &super::pool::Pool, show: &Show, show_counts: bool) -> Result<FilterTree> {
    sections(pool, None, show, show_counts)
}

/// The tree under a filter: each section's values, and with `show_counts` the scoped counts.
/// The `counts` over the whole library do not depend on the filter, so they are left to the
/// unfiltered tree, which is kept.
pub fn scoped_tree(pool: &super::pool::Pool, spec: &FilterSpec, show: &Show, show_counts: bool) -> Result<FilterTree> {
    let mut ft = sections(pool, Some(&scopes_of(pool, spec)?), show, show_counts)?;
    ft.scoped_counts = std::mem::take(&mut ft.counts);
    ft.scoped = true;
    Ok(ft)
}

impl FilterTree {
    /// Take what a section filled in.
    fn absorb(&mut self, part: FilterTree) {
        fn take_vec<T>(into: &mut Vec<T>, v: Vec<T>) {
            if !v.is_empty() {
                *into = v;
            }
        }
        // Every field named: a new one cannot be forgotten here.
        let FilterTree {
            counts,
            scoped_counts,
            creators,
            tags,
            sources,
            dates,
            libraries,
            sculptors,
            collections,
            sub_by_col,
            categories,
            releases,
            scales,
            presupports,
            filetypes,
            folders,
            scoped,
        } = part;
        self.counts.extend(counts);
        self.scoped_counts.extend(scoped_counts);
        take_vec(&mut self.creators, creators);
        take_vec(&mut self.tags, tags);
        take_vec(&mut self.sources, sources);
        take_vec(&mut self.dates, dates);
        take_vec(&mut self.libraries, libraries);
        take_vec(&mut self.sculptors, sculptors);
        take_vec(&mut self.collections, collections);
        take_vec(&mut self.sub_by_col, sub_by_col);
        take_vec(&mut self.categories, categories);
        take_vec(&mut self.releases, releases);
        take_vec(&mut self.scales, scales);
        take_vec(&mut self.presupports, presupports);
        take_vec(&mut self.filetypes, filetypes);
        take_vec(&mut self.folders, folders);
        self.scoped |= scoped;
    }
}

/// A section of the pane at work: where it reads, the models it is about (`None`: all), what the
/// pane shows, and whether to count.
struct Section<'a> {
    pool: &'a super::pool::Pool,
    scope: Option<&'a Scope>,
    show: &'a Show,
    counts: bool,
}

/// Each section by its facet: it reads its index once, for the counts and the list together.
type ReadSection = fn(&Section, &mut FilterTree) -> Result<()>;

const SECTIONS: &[(&str, ReadSection)] = &[
    ("library", library_section),
    ("creator", |s, ft| s.texts("creator", "author", &mut ft.counts, &mut ft.creators)),
    ("source", |s, ft| s.texts("source", "source", &mut ft.counts, &mut ft.sources)),
    ("sculptor", |s, ft| s.lookup("sculptor", ("sculptors", "sculptor_id"), &mut ft.counts, &mut ft.sculptors)),
    ("collection", |s, ft| s.lookup("collection", ("collections", "collection_id"), &mut ft.counts, &mut ft.collections)),
    ("subcollection", subcollection_section),
    ("category", |s, ft| s.lookup("category", ("categories", "category_id"), &mut ft.counts, &mut ft.categories)),
    ("release", |s, ft| s.lookup("release", ("releases", "release_id"), &mut ft.counts, &mut ft.releases)),
    ("presupports", |s, ft| s.texts("presupports", "presupports", &mut ft.counts, &mut ft.presupports)),
    ("date", date_section),
    ("warning", warning_section),
    ("rating", rating_section),
    ("filetype", filetype_section),
    ("path", path_section),
    ("tag", tag_section),
    ("scale", scale_section),
];

/// How many models have each id of a lookup, and how many have any.
#[derive(Default)]
struct Used {
    by_id: HashMap<i64, i64>,
    models: i64,
}

impl Section<'_> {
    fn wanted(&self, shown: &str) -> bool {
        self.counts || self.show.get(shown)
    }

    /// SQL: `column`, a model's id, is in scope. For a query of [`Section::each`].
    fn holds(&self, column: &str) -> String {
        self.scope.map_or("1".into(), |s| s.holds(column))
    }

    /// Call `row` with each row of `sql`, whose only parameter is that of [`Section::holds`].
    fn each(&self, sql: &str, mut row: impl FnMut(&rusqlite::Row) -> Result<()>) -> Result<()> {
        let conn = self.pool.get()?;
        let mut st = conn.prepare(sql)?;
        let mut rows = st.query(params_from_iter(self.scope.map(|s| &s.ids)))?;
        while let Some(r) = rows.next()? {
            row(r)?;
        }
        Ok(())
    }

    /// A facet that is a text column of `models`: its values into `list`, in order.
    fn texts(&self, facet: &'static str, shown: &str, counts: &mut Counts, list: &mut Vec<String>) -> Result<()> {
        if !self.wanted(shown) {
            return Ok(());
        }
        let mut models = 0;
        let sql = format!("SELECT {facet}, count(*) FROM models WHERE {facet} IS NOT NULL AND {} GROUP BY {facet} ORDER BY {facet}", self.holds("id"));
        self.each(&sql, |r| {
            let (value, n): (String, i64) = (r.get(0)?, r.get(1)?);
            if self.counts {
                counts.insert(Key::Text(facet, value.clone()), n);
                models += n;
            }
            if self.show.get(shown) && !value.is_empty() {
                list.push(value);
            }
            Ok(())
        })?;
        if self.counts {
            counts.insert(Key::Group(facet), models);
        }
        Ok(())
    }

    /// The list is every row of the lookup, and nothing is counted.
    fn needs_no_models(&self) -> bool {
        !self.counts && self.scope.is_none()
    }

    /// The models by a column of `models` that holds a lookup's id.
    fn by_column(&self, column: &str) -> Result<Used> {
        let mut used = Used::default();
        if self.needs_no_models() {
            return Ok(used);
        }
        let sql = format!("SELECT {column}, count(*) FROM models WHERE {column} IS NOT NULL AND {} GROUP BY {column}", self.holds("id"));
        self.each(&sql, |r| {
            let n = r.get(1)?;
            used.by_id.insert(r.get(0)?, n);
            used.models += n;
            Ok(())
        })?;
        Ok(used)
    }

    /// The models by a lookup they may have several of: `column` of `table`, which links the two.
    fn by_link(&self, table: &str, column: &str) -> Result<Used> {
        use rayon::prelude::*;
        if self.needs_no_models() {
            return Ok(Used::default());
        }
        // Models have several each, so this is the longest read of all: in parts, side by side.
        let last: i64 = self.pool.get()?.query_row(&format!("SELECT coalesce(max(model_id), 0) FROM {table}"), [], |r| r.get(0))?;
        let quarter = last.max(0) / 4;
        let cuts = match self.scope {
            Some(scope) if scope.few() => vec![i64::MIN, i64::MAX],
            _ => vec![i64::MIN, quarter, quarter * 2, quarter * 3, i64::MAX],
        };
        let parts = cuts.par_windows(2).map(|part| {
            let mut used = Used::default();
            let mut before = None;
            // In the order of the primary key: the rows of a model come together.
            let sql = format!(
                "SELECT model_id, {column} FROM {table} WHERE {} AND model_id > {} AND model_id <= {} ORDER BY model_id",
                self.holds("model_id"),
                part[0],
                part[1]
            );
            self.each(&sql, |r| {
                let model: i64 = r.get(0)?;
                used.models += (before.replace(model) != Some(model)) as i64;
                *used.by_id.entry(r.get(1)?).or_default() += 1;
                Ok(())
            })?;
            Ok(used)
        });
        let mut used = Used::default();
        for part in parts.collect::<Result<Vec<_>>>()? {
            used.models += part.models;
            for (id, n) in part.by_id {
                *used.by_id.entry(id).or_default() += n;
            }
        }
        Ok(used)
    }

    /// The rows of a lookup's `table` by name, without a scope also those that no model has.
    fn names(&self, table: &str, used: &Used) -> Result<Vec<(String, i64)>> {
        let conn = self.pool.get()?;
        let mut st = conn.prepare(&format!("SELECT name, id FROM {table} ORDER BY name"))?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.filter(|r| self.scope.is_none() || r.as_ref().map_or(true, |(_, id)| used.by_id.contains_key(id))).collect()
    }

    /// A facet that is a lookup, counted by the ids of its `table`: the rows into `list`.
    fn rows(&self, facet: &'static str, table: &str, used: &Used, counts: &mut Counts, list: &mut Vec<(String, i64)>) -> Result<()> {
        if self.counts {
            counts.extend(used.by_id.iter().map(|(id, n)| (Key::Int(facet, *id), *n)));
            counts.insert(Key::Group(facet), used.models);
        }
        if self.show.get(facet) {
            *list = self.names(table, used)?;
        }
        Ok(())
    }

    /// The same for one that a column of `models` names.
    fn lookup(&self, facet: &'static str, (table, column): (&str, &str), counts: &mut Counts, list: &mut Vec<(String, i64)>) -> Result<()> {
        if self.wanted(facet) { self.rows(facet, table, &self.by_column(column)?, counts, list) } else { Ok(()) }
    }
}

/// The libraries: the models by library folder, each folder's in its library.
fn library_section(s: &Section, ft: &mut FilterTree) -> Result<()> {
    if !s.wanted("library") {
        return Ok(());
    }
    let library: HashMap<i64, i64> = s.pool.with(|c| {
        let mut st = c.prepare("SELECT id, group_id FROM libraries WHERE group_id IS NOT NULL")?;
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_>>()
    })?;
    let mut used = Used::default();
    for (folder, n) in s.by_column("library_id")?.by_id {
        if let Some(id) = library.get(&folder) {
            *used.by_id.entry(*id).or_default() += n;
            used.models += n;
        }
    }
    s.rows("library", "library_groups", &used, &mut ft.counts, &mut ft.libraries)
}

/// The subcollections, below their collections.
fn subcollection_section(s: &Section, ft: &mut FilterTree) -> Result<()> {
    if !s.wanted("subcollection") {
        return Ok(());
    }
    let used = s.by_column("subcollection_id")?;
    if s.counts {
        ft.counts.extend(used.by_id.iter().map(|(id, n)| (Key::Int("subcollection", *id), *n)));
        ft.counts.insert(Key::Group("subcollection"), used.models);
    }
    if !s.show.get("subcollection") {
        return Ok(());
    }
    let conn = s.pool.get()?;
    let mut st = conn.prepare(
        "SELECT collections.name, collections.id, subcollections.name, subcollections.id FROM collections \
         JOIN subcollections ON subcollections.collection_id = collections.id \
         ORDER BY collections.name, subcollections.name",
    )?;
    let mut rows = st.query([])?;
    while let Some(r) = rows.next()? {
        let (id, sub): (i64, i64) = (r.get(1)?, r.get(3)?);
        if s.scope.is_some() && !used.by_id.contains_key(&sub) {
            continue;
        }
        if ft.sub_by_col.last().is_none_or(|(_, last, _)| *last != id) {
            ft.sub_by_col.push((r.get(0)?, id, Vec::new()));
        }
        ft.sub_by_col.last_mut().expect("just added").2.push((r.get(2)?, sub));
    }
    Ok(())
}

/// The months with releases: the latest year first, its months in order.
fn date_section(s: &Section, ft: &mut FilterTree) -> Result<()> {
    if !s.wanted("date") {
        return Ok(());
    }
    let mut models = 0;
    let sql = format!(
        "SELECT release_year, release_month, count(*) FROM models WHERE release_year IS NOT NULL AND {} \
         GROUP BY release_year, release_month ORDER BY release_year DESC, release_month",
        s.holds("id")
    );
    s.each(&sql, |r| {
        let (year, month, n) = (r.get(0)?, r.get(1)?, r.get::<_, i64>(2)?);
        if s.counts {
            ft.counts.insert(Key::Month(year, month), n);
            *ft.counts.entry(Key::Year(year)).or_default() += n;
            models += n;
        }
        if s.show.get("date") {
            ft.dates.push((year, month));
        }
        Ok(())
    })?;
    if s.counts {
        ft.counts.insert(Key::Group("date"), models);
    }
    Ok(())
}

/// The models with each warning, by its code, and those with any.
fn warning_section(s: &Section, ft: &mut FilterTree) -> Result<()> {
    if !s.counts {
        return Ok(());
    }
    ft.counts.extend(super::warnings::CODES.iter().map(|(code, _)| (Key::Text("warning", code.to_string()), 0)));
    s.each(&format!("SELECT code, count(*) FROM model_warnings WHERE {} GROUP BY code", s.holds("model_id")), |r| {
        ft.counts.insert(Key::Text("warning", r.get(0)?), r.get(1)?);
        Ok(())
    })?;
    // `<> ''` leaves out NULL too, and that way SQLite reads the index of the warnings.
    s.each(&format!("SELECT count(*) FROM models WHERE warning <> '' AND {}", s.holds("id")), |r| {
        ft.counts.insert(Key::Group("warning"), r.get(0)?);
        Ok(())
    })
}

/// The models with each rating. Over the whole library also the marks' totals (`check`,
/// `print`, `printed`), which no filter changes: they have no section.
fn rating_section(s: &Section, ft: &mut FilterTree) -> Result<()> {
    if !s.counts {
        return Ok(());
    }
    let mut marks = [("check", 0), ("print", 0), ("printed", 0)];
    let mut rated = 0;
    let sql = format!("SELECT rating, needs_check, to_print, printed_count > 0 FROM models WHERE {}", s.holds("id"));
    s.each(&sql, |r| {
        if let Some(rating) = r.get(0)? {
            *ft.counts.entry(Key::Int("rating", rating)).or_default() += 1;
            rated += 1;
        }
        for (i, (_, n)) in marks.iter_mut().enumerate() {
            *n += r.get::<_, bool>(i + 1)? as i64;
        }
        Ok(())
    })?;
    ft.counts.insert(Key::Group("rating"), rated);
    if s.scope.is_none() {
        ft.counts.extend(marks.map(|(mark, n)| (Key::Group(mark), n)));
    }
    Ok(())
}

/// The archives' suffixes, in lower case.
fn filetype_section(s: &Section, ft: &mut FilterTree) -> Result<()> {
    let mut found: HashMap<String, i64> = HashMap::new();
    s.each(&format!("SELECT rel_path FROM models WHERE rel_path <> '' AND {}", s.holds("id")), |r| {
        let suffix = suffix_of(r.get_ref(0)?.as_str()?.rsplit(['/', '\\']).next().unwrap_or_default());
        match found.get_mut(suffix) {
            Some(n) => *n += 1,
            None => _ = found.insert(suffix.to_string(), 1),
        }
        Ok(())
    })?;
    let mut types: BTreeMap<String, i64> = BTreeMap::new();
    for (suffix, n) in found {
        *types.entry(suffix.to_lowercase()).or_default() += n;
    }
    if s.counts {
        ft.counts.insert(Key::Group("filetype"), types.values().sum());
        ft.counts.extend(types.iter().map(|(suffix, n)| (Key::Text("filetype", suffix.clone()), *n)));
    }
    ft.filetypes = types.into_keys().filter(|suffix| !suffix.is_empty()).collect();
    Ok(())
}

/// Folders, with their counts, and how many archives they hold in all.
fn path_section(s: &Section, ft: &mut FilterTree) -> Result<()> {
    if s.counts {
        let models = match s.scope {
            Some(scope) => scope.models,
            None => s.pool.get()?.query_row("SELECT count(*) FROM models", [], |r| r.get(0))?,
        };
        ft.counts.insert(Key::Group("path"), models);
    }
    if s.show.get("path") {
        ft.folders = folder_lists(s)?;
    }
    Ok(())
}

/// The tags, which a filter names by their text.
fn tag_section(s: &Section, ft: &mut FilterTree) -> Result<()> {
    if !s.wanted("tags") {
        return Ok(());
    }
    let used = s.by_link("model_tags", "tag_id")?;
    let tags = s.names("tags", &used)?;
    if s.counts {
        ft.counts.extend(tags.iter().filter_map(|(tag, id)| Some((Key::Text("tag", tag.clone()), *used.by_id.get(id)?))));
        ft.counts.insert(Key::Group("tag"), used.models);
    }
    if s.show.get("tags") {
        ft.tags = tags.into_iter().map(|(tag, _)| tag).collect();
    }
    Ok(())
}

fn scale_section(s: &Section, ft: &mut FilterTree) -> Result<()> {
    if !s.wanted("scale") {
        return Ok(());
    }
    s.rows("scale", "scales", &s.by_link("model_scales", "scale_id")?, &mut ft.counts, &mut ft.scales)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_groups_reach_no_sql() {
        assert_eq!(group_has_value("title) OR (1", "m"), "0");
        assert_eq!(group_has_value("creator", "m"), "(m.creator IS NOT NULL AND m.creator != '')");
    }

    /// Four models in one library, with sculptors, tags and scales.
    fn sample() -> (tempfile::TempDir, crate::storage::pool::Pool) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("models.db");
        crate::storage::migrate(&path, &crate::storage::Vectors::default()).unwrap();
        let pool = crate::storage::pool::Pool::new(&path);
        pool.with_tx(|tx| {
            let lib = crate::storage::libraries::create(tx, "F:/lib", crate::storage::libraries::Target::Around, None, None)?;
            tx.execute_batch(
                "INSERT INTO sculptors (name) VALUES ('Alice'), ('Bob');
                 INSERT INTO tags (name) VALUES ('dragon'), ('knight');
                 INSERT INTO scales (name) VALUES ('32mm');",
            )?;
            for (i, (title, creator, rel, sculptor, warning, year)) in [
                ("Red", "Ann", "A/red.7z", Some(1), Some("Nested archives"), Some(2024)),
                ("Blue", "Ann", "A/sub/blue.zip", Some(1), None, Some(2023)),
                ("Knight", "Ben", "B/knight.rar", Some(2), Some("Archive without images\nNested archives\nArchive with low compression rate"), None),
                ("Loose", "", "loose.7z", None, None, None),
            ]
            .into_iter()
            .enumerate()
            {
                let folder = rel.rsplit_once('/').map_or("", |(f, _)| f);
                tx.execute(
                    "INSERT INTO models (title, creator, library_id, rel_path, rel_folder, archive_hash, sculptor_id, warning, \
                     release_year, release_month, presupports, is_missing, to_print) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?1, ?6, ?7, ?8, 3, ?9, 0, 0)",
                    rusqlite::params![title, creator, lib, rel, folder, sculptor, warning, year, (i % 2 == 0).then_some("Yes")],
                )?;
                let id = tx.last_insert_rowid();
                tx.execute("INSERT INTO model_tags (model_id, tag_id) VALUES (?1, ?2)", [id, 1 + (i as i64 % 2)])?;
                if i < 2 {
                    tx.execute("INSERT INTO model_scales (model_id, scale_id) VALUES (?1, 1)", [id])?;
                }
            }
            Ok::<_, rusqlite::Error>(())
        })
        .unwrap();
        (dir, pool)
    }

    #[test]
    fn search_by_field_and_fuzzy() {
        let (_dir, pool) = sample();
        let find = |text: &str, fields: &[&str], fuzzy: bool| {
            let search = Search { text: text.into(), fields: fields.iter().map(|f| f.to_string()).collect(), fuzzy };
            pool.with(|c| table_ids(c, &FilterSpec::default(), &search, Some(("title", false)))).unwrap()
        };
        assert_eq!(find("knight", &[], false), vec![2, 3, 4]); // Knight's title; Blue's and Loose's tag
        assert_eq!(find("knight", &["title"], false), vec![3]);
        assert_eq!(find("knigt", &[], false), Vec::<i64>::new());
        assert_eq!(find("knigt", &["tags"], true), vec![2, 4]);
        assert_eq!(find("ann drgon", &[], true), vec![1]); // creator and tag together
        assert_eq!(find("ben", &["creator"], true), vec![3]);
        assert!(pool.with(|c| table_ids(c, &FilterSpec::default(), &Search { text: "x".into(), fields: vec!["nope".into()], fuzzy: false }, None)).is_err());
        // Fields and operators.
        assert_eq!(find(r#"title="knight" OR creator=ann"#, &[], false), vec![2, 3, 1]);
        assert_eq!(find("creator=ann NOT tags=knight", &[], false), vec![1]);
        assert_eq!(find("NOT tags=knight", &[], false), vec![3, 1]);
        assert_eq!(find("NOT description=x", &[], false), vec![2, 3, 4, 1], "no description: not x either");
        assert_eq!(find("(red OR blue) AND tags=dragon", &["title"], false), vec![1]);
        assert_eq!(find("tags=drgon", &["title"], true), vec![3, 1]);
    }

    #[test]
    fn like_wildcards_are_literal() {
        let (_dir, pool) = sample();
        let ids = |spec: &FilterSpec, text: &str| {
            let search = Search { text: text.into(), fields: vec!["title".into()], fuzzy: false };
            pool.with(|c| table_ids(c, spec, &search, None)).unwrap()
        };
        let mut folder = FilterSpec::default();
        folder.include.insert("path".into(), vec![FilterValue::Text("F:/lib/_".into())]);
        assert!(ids(&folder, "").is_empty(), "`_` is no wildcard: A and B do not match");
        assert!(ids(&FilterSpec::default(), "R_d").is_empty());
        assert!(ids(&FilterSpec::default(), "%").is_empty());
    }

    #[test]
    fn archives_directly_in_a_folder() {
        let (_dir, pool) = sample();
        let ids = |include: &[&str], exclude: &[&str]| {
            let mut spec = FilterSpec::default();
            let texts = |v: &[&str]| v.iter().map(|s| FilterValue::Text(s.to_string())).collect::<Vec<_>>();
            if !include.is_empty() {
                spec.include.insert("folder".into(), texts(include));
            }
            if !exclude.is_empty() {
                spec.exclude.insert("folder".into(), texts(exclude));
            }
            let mut out = pool.with(|c| table_ids(c, &spec, &Search::default(), None)).unwrap();
            out.sort();
            out
        };
        assert_eq!(ids(&["F:/lib/A"], &[]), vec![1], "Red, not Blue in A/sub");
        assert_eq!(ids(&["F:/lib/A/sub"], &[]), vec![2]);
        assert_eq!(ids(&["F:/lib/A/"], &[]), vec![1], "a trailing slash");
        assert_eq!(ids(&["F:\\lib\\B"], &[]), vec![3], "backslashes");
        assert_eq!(ids(&["F:/lib"], &[]), vec![4], "the root's own");
        assert_eq!(ids(&["F:/lib/A", "F:/lib/B"], &[]), vec![1, 3]);
        assert_eq!(ids(&[], &["F:/lib/A"]), vec![2, 3, 4]);
        assert!(ids(&["F:/lib/_"], &[]).is_empty(), "`_` is no wildcard");
        // With its subfolders, on top of the Path section's values.
        let mut spec = FilterSpec::default();
        spec.include.insert("subtree".into(), vec![FilterValue::Text("F:/lib/A".into())]);
        let mut found = pool.with(|c| table_ids(c, &spec, &Search::default(), None)).unwrap();
        found.sort();
        assert_eq!(found, vec![1, 2]);
        spec.include.insert("path".into(), vec![FilterValue::Text("F:/lib/B".into())]);
        assert!(pool.with(|c| table_ids(c, &spec, &Search::default(), None)).unwrap().is_empty(), "both apply");
    }

    /// A library in several folders, one inside another, on several drives.
    fn folders() -> (tempfile::TempDir, super::super::pool::Pool) {
        let (dir, pool) = sample();
        let rels = [
            (1, "A b"), (1, "A0"), (1, "A-1"), (1, "A.x/sub"), (1, "A%"), (1, "A_c/deep/er"), (1, "Zoë/Straße"), (1, "C/D/E"),
            (2, ""), (2, "A"), (2, "A/sub"), (3, ""), (3, "lib/A"), (4, "own"), (4, "own/x y"),
        ];
        pool.with_tx(|tx| {
            tx.execute_batch(
                "INSERT INTO libraries (id, uuid, name, root) VALUES (2, 'u2', 'inner', 'F:/lib/B/inner'), (3, 'u3', 'drive', 'G:/'), (4, 'u4', 'net', '//nas/share');",
            )?;
            for (n, (library, folder)) in rels.iter().enumerate() {
                let sep = if folder.is_empty() { "" } else { "/" };
                tx.execute(
                    "INSERT INTO models (title, library_id, rel_path, rel_folder, archive_hash) VALUES (?1, ?2, ?3, ?4, ?1)",
                    rusqlite::params![format!("m{n}"), library, format!("{folder}{sep}{n}.zip"), folder],
                )?;
            }
            Ok::<_, rusqlite::Error>(())
        })
        .unwrap();
        (dir, pool)
    }

    /// Every folder of the tree, chosen in each way, gives the archives whose path begins with it.
    #[test]
    fn folders_choose_the_archives_whose_path_says_so() {
        let (_dir, pool) = folders();
        let paths: Vec<(i64, String)> = pool
            .with(|c| {
                let mut st = c.prepare("SELECT m.id, posix_join(l.root, m.rel_path) FROM models m JOIN libraries l ON l.id = m.library_id ORDER BY m.id")?;
                st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_>>()
            })
            .unwrap();
        assert_eq!(paths.len(), 19);
        // Each archive's folder and all above it, and some that are none.
        let mut choices: BTreeSet<String> = ["F:/li", "F:/lib/A/su", "F:/lib/a b/none", "H:", "F:/lib/B/inner/B", "/", "//nas"].map(String::from).into();
        for (_, path) in &paths {
            choices.extend(path.match_indices('/').map(|(i, _)| path[..i].to_string()).filter(|f| !f.trim_matches('/').is_empty()));
        }
        assert!(choices.len() > 25, "{choices:?}");
        let found = |facet: &str, folders: &[&str], exclude: bool| {
            let mut spec = FilterSpec::default();
            let side = if exclude { &mut spec.exclude } else { &mut spec.include };
            side.insert(facet.into(), folders.iter().map(|f| FilterValue::Text(f.to_string())).collect());
            let ids = pool.with(|c| table_ids(c, &spec, &Search::default(), None)).unwrap();
            let scoped = scoped_tree(&pool, &spec, &Show::default(), true).unwrap().scoped_counts;
            // The creators' section is scoped by the folders too.
            let counted: i64 = pool.with(|c| c.query_row("SELECT count(*) FROM models WHERE creator IS NOT NULL AND id IN (SELECT value FROM json_each(?1))", [crate::storage::id_json(&ids)], |r| r.get(0))).unwrap();
            assert_eq!(scoped.get(&Key::Group("creator")).copied().unwrap_or(0), counted, "{facet} {folders:?}");
            ids
        };
        let expected = |folders: &[&str], below: bool, exclude: bool| -> Vec<i64> {
            let holds = |folder: &str, path: &str| {
                let rest = path.strip_prefix(&format!("{}/", folder.trim_end_matches('/')));
                rest.is_some_and(|rest| below || !rest.contains('/'))
            };
            paths.iter().filter(|(_, p)| folders.iter().any(|f| holds(f, p)) != exclude).map(|(id, _)| *id).collect()
        };
        let choices: Vec<&str> = choices.iter().map(String::as_str).collect();
        let pairs = choices.windows(4).map(|w| vec![w[0], w[3]]);
        for folders in choices.iter().map(|f| vec![*f]).chain(pairs) {
            for exclude in [false, true] {
                assert_eq!(found("subtree", &folders, exclude), expected(&folders, true, exclude), "below {folders:?}, exclude: {exclude}");
                assert_eq!(found("path", &folders, exclude), expected(&folders, true, exclude), "path {folders:?}, exclude: {exclude}");
                assert_eq!(found("folder", &folders, exclude), expected(&folders, false, exclude), "directly in {folders:?}, exclude: {exclude}");
            }
        }
    }

    /// The tree lists each folder with archives of its library folder, and those above it, with
    /// the archives in it at any depth, those of library folders inside it included.
    #[test]
    fn folder_lists_hold_every_folder_with_what_is_in_it() {
        let (_dir, pool) = folders();
        // More of them, at random: names that repeat, and some that sort before a slash.
        let mut rng = 7u64;
        let mut next = |n: u64| {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng % n
        };
        pool.with_tx(|tx| {
            for n in 0..300 {
                let library = 1 + next(4) as i64;
                let folder = (0..next(5)).map(|_| ["d", "d ", "d-1", "D", "é"][next(5) as usize]).collect::<Vec<_>>().join("/");
                let sep = if folder.is_empty() { "" } else { "/" };
                tx.execute(
                    "INSERT INTO models (title, library_id, rel_path, rel_folder, archive_hash) VALUES (?1, ?2, ?3, ?4, ?1)",
                    rusqlite::params![format!("r{n}"), library, format!("{folder}{sep}r{n}.zip"), folder],
                )?;
            }
            Ok::<_, rusqlite::Error>(())
        })
        .unwrap();
        let all = Show(SHOW.iter().map(|s| s.to_string()).collect());
        for (creator, wanted) in [(None, "1"), (Some("Ann"), "m.creator = 'Ann'"), (Some("Nobody"), "0")] {
            // Every archive's library folder, that one's root, and its folder.
            let archives: Vec<(i64, String, String)> = pool
                .with(|c| {
                    let sql = format!("SELECT l.id, posix_join(l.root, ''), posix_join(l.root, m.rel_folder) FROM models m JOIN libraries l ON l.id = m.library_id WHERE {wanted}");
                    c.prepare(&sql)?.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_>>()
                })
                .unwrap();
            let mut spec = FilterSpec::default();
            if let Some(creator) = creator {
                spec.include.insert("creator".into(), vec![FilterValue::Text(creator.into())]);
            }
            let tree = if spec.is_empty() { filter_tree(&pool, &all, true) } else { scoped_tree(&pool, &spec, &all, true) }.unwrap();
            let below = |folder: &str| archives.iter().filter(|(.., f)| f == folder || f.starts_with(&format!("{folder}/"))).count() as i64;
            let ids: BTreeSet<i64> = archives.iter().map(|(id, ..)| *id).collect();
            assert_eq!(tree.folders.iter().map(|l| l.id).collect::<Vec<_>>(), ids.into_iter().collect::<Vec<_>>());
            for list in &tree.folders {
                assert_eq!(list.count, below(&list.root), "{}", list.root);
                let mut expected: BTreeSet<String> = BTreeSet::new();
                for (_, root, folder) in archives.iter().filter(|(id, ..)| *id == list.id) {
                    let ends = folder.match_indices('/').map(|(i, _)| i).chain([folder.len()]);
                    expected.extend(ends.filter(|&end| end > root.len()).map(|end| folder[..end].to_string()));
                }
                let mut way: Vec<&str> = Vec::new();
                let mut found: BTreeSet<String> = BTreeSet::new();
                for ((name, &depth), &count) in list.names.iter().zip(&list.depths).zip(&list.counts) {
                    assert!(depth as usize <= way.len(), "a folder comes after the one it is in");
                    way.truncate(depth as usize);
                    way.push(name);
                    let path = format!("{}/{}", list.root, way.join("/"));
                    assert_eq!(count, below(&path), "{path}");
                    assert!(found.insert(path), "each folder once");
                }
                assert_eq!(found, expected, "{}", list.root);
            }
            let group = if spec.is_empty() { &tree.counts } else { &tree.scoped_counts }.get(&Key::Group("path"));
            assert_eq!(group, Some(&(archives.len() as i64)));
        }
    }

    /// On Windows a folder is found by a name of other letter case, unless one is spelled so.
    #[test]
    fn a_folders_letter_case_matters_only_where_folders_differ_by_it() {
        let (_dir, pool) = folders();
        let found = |facet: &str, folder: &str| {
            let mut spec = FilterSpec::default();
            spec.include.insert(facet.into(), vec![FilterValue::Text(folder.into())]);
            pool.with(|c| table_ids(c, &spec, &Search::default(), None)).unwrap().len()
        };
        let other = |n: usize| if crate::relpath::CASE_INSENSITIVE { n } else { 0 };
        assert_eq!(found("subtree", "f:/LIB/zOË"), other(1));
        assert_eq!(found("subtree", "F:/lib/c/d"), other(1));
        assert_eq!(found("folder", "F:/lib/a_C/DEEP/er"), other(1));
        assert_eq!(found("folder", "F:/lib/a_C/DEEP"), 0);
        // A second spelling of `C`, as a folder renamed in place leaves: each is its own.
        pool.with_tx(|tx| tx.execute("INSERT INTO models (title, library_id, rel_path, rel_folder, archive_hash) VALUES ('c', 1, 'c/D/z.zip', 'c/D', 'c')", [])).unwrap();
        assert_eq!([found("subtree", "F:/lib/C"), found("subtree", "F:/lib/c"), found("subtree", "F:/lib/c/d")], [1, 1, other(2)]);
    }

    /// Choosing a folder reads its part of the index, not every record.
    #[test]
    fn a_folder_is_read_from_the_index() {
        let (_dir, pool) = folders();
        for (facet, table) in [("folder", "models"), ("subtree", "models"), ("path", "models_view")] {
            let mut spec = FilterSpec::default();
            spec.include.insert(facet.into(), ["F:/lib/A", "G:/lib"].map(|f| FilterValue::Text(f.into())).into());
            let plan: Vec<String> = pool
                .with(|c| {
                    let w = Sql::and(conditions(&spec, table, None, &folder_conditions(c, &spec, table)?)).unwrap();
                    let mut st = c.prepare(&format!("EXPLAIN QUERY PLAN SELECT {table}.id FROM {table} WHERE {}", w.text))?;
                    st.query_map(params_from_iter(w.params), |r| r.get(3))?.collect::<Result<_>>()
                })
                .unwrap();
            assert!(plan.iter().any(|l| l.contains("ix_models_library_folder")), "{facet}: {plan:?}");
            assert!(!plan.iter().any(|l| l.starts_with("SCAN models") || l.starts_with("SCAN m ")), "{facet}: {plan:?}");
        }
    }

    #[test]
    fn sorts_by_release_date() {
        let (_dir, pool) = sample();
        // Red 2024-03, Blue 2023-03, Knight 2024-11, Loose no date.
        pool.with_tx(|tx| tx.execute("UPDATE models SET release_year = 2024, release_month = 11 WHERE id = 3", [])).unwrap();
        let sorted = |descending| pool.with(|c| table_ids(c, &FilterSpec::default(), &Search::default(), Some(("release_date", descending)))).unwrap();
        assert_eq!(sorted(false), vec![2, 1, 3, 4]);
        assert_eq!(sorted(true), vec![3, 1, 2, 4]); // no date stays last
    }

    /// Each section counts and lists what the models have that match the other sections' filter,
    /// whether they are a few (looked up) or many (picked from an index), and no others.
    #[test]
    fn sections_are_about_the_models_in_their_scope() {
        let (_dir, pool) = folders();
        let mut rng = 11u64;
        let mut next = |n: u64| {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            (rng % n) as i64
        };
        pool.with_tx(|tx| {
            tx.execute_batch(
                "INSERT INTO library_groups (id, uuid, name) VALUES (7, 'g7', 'Others');
                 UPDATE libraries SET group_id = 7 WHERE id IN (3, 4);
                 INSERT INTO sculptors (name) VALUES ('Zed'), ('Nobody''s');
                 INSERT INTO collections (name) VALUES ('Gods'), ('Beasts'), ('Empty');
                 INSERT INTO subcollections (collection_id, name) VALUES (1, 'Old'), (1, 'New'), (2, 'Old'), (3, 'None');
                 INSERT INTO categories (name) VALUES ('Bust'), ('Diorama');
                 INSERT INTO releases (name) VALUES ('May'), ('April');
                 INSERT INTO tags (name) VALUES ('Dragon'), ('elf'), ('unused');
                 INSERT INTO scales (name) VALUES ('75mm'), ('1:10'), ('unused');",
            )?;
            let mut pick = |values: &[&str]| Some(values[next(values.len() as u64) as usize].to_string()).filter(|v| v != "-");
            for n in 0..700 {
                let int = |v: Option<String>| v.map(|v| v.parse::<i64>().unwrap());
                let collection = int(pick(&["-", "1", "2"]));
                let sub = match collection { Some(1) => int(pick(&["-", "1", "2"])), Some(_) => int(pick(&["-", "3"])), None => None };
                let year = int(pick(&["-", "2023", "2024"]));
                let folder = pick(&["", "A", "A/sub", "C"]).unwrap();
                let sep = if folder.is_empty() { "" } else { "/" };
                let warning = pick(&["-", "-", "", "Nested archives", "Unreadable archive", "Archive without images\nNested archives"]);
                tx.execute(
                    "INSERT INTO models (title, archive_hash, library_id, rel_path, rel_folder, creator, source, sculptor_id, collection_id, subcollection_id, \
                     category_id, release_id, presupports, rating, release_year, release_month, warning, needs_check, to_print, printed_count) \
                     VALUES (?1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19)",
                    rusqlite::params![
                        format!("x{n}"), int(pick(&["1", "2", "3", "4"])), format!("{folder}{sep}x{n}{}", pick(&[".zip", ".ZIP", ".7z", ".rar"]).unwrap()), folder,
                        pick(&["-", "", "Ann", "ann", "Zoë"]), pick(&["-", "Patreon", "Shop"]), int(pick(&["-", "1", "2", "3"])), collection, sub,
                        int(pick(&["-", "1"])), int(pick(&["-", "1", "2"])), pick(&["-", "Yes", "No"]), int(pick(&["-", "1", "5"])), year,
                        year.and(int(pick(&["-", "3", "11"]))), warning, int(pick(&["0", "1"])), int(pick(&["0", "0", "1"])), int(pick(&["0", "0", "3"])),
                    ],
                )?;
                let id = tx.last_insert_rowid();
                for (table, column) in [("model_tags", "tag_id"), ("model_scales", "scale_id")] {
                    for value in 1..4 {
                        if pick(&["-", "-", "x"]).is_some() {
                            tx.execute(&format!("INSERT INTO {table} (model_id, {column}) VALUES (?1, ?2)"), [id, value])?;
                        }
                    }
                }
            }
            Ok::<_, rusqlite::Error>(())
        })
        .unwrap();

        // Per facet, what each model has of it: from a query of (model, value).
        let has = |facet: &str| -> Vec<(i64, Key)> {
            let text = |sql: &str, facet: &'static str| -> Vec<(i64, Key)> {
                pool.with(|c| c.prepare(sql)?.query_map([], |r| Ok((r.get(0)?, Key::Text(facet, r.get(1)?))))?.collect::<Result<_>>()).unwrap()
            };
            let int = |sql: &str, facet: &'static str| -> Vec<(i64, Key)> {
                pool.with(|c| c.prepare(sql)?.query_map([], |r| Ok((r.get(0)?, Key::Int(facet, r.get(1)?))))?.collect::<Result<_>>()).unwrap()
            };
            match facet {
                "library" => int("SELECT m.id, l.group_id FROM models m JOIN libraries l ON l.id = m.library_id WHERE l.group_id IS NOT NULL", "library"),
                "creator" => text("SELECT id, creator FROM models WHERE creator IS NOT NULL", "creator"),
                "source" => text("SELECT id, source FROM models WHERE source IS NOT NULL", "source"),
                "presupports" => text("SELECT id, presupports FROM models WHERE presupports IS NOT NULL", "presupports"),
                "sculptor" => int("SELECT id, sculptor_id FROM models WHERE sculptor_id IS NOT NULL", "sculptor"),
                "collection" => int("SELECT id, collection_id FROM models WHERE collection_id IS NOT NULL", "collection"),
                "subcollection" => int("SELECT id, subcollection_id FROM models WHERE subcollection_id IS NOT NULL", "subcollection"),
                "category" => int("SELECT id, category_id FROM models WHERE category_id IS NOT NULL", "category"),
                "release" => int("SELECT id, release_id FROM models WHERE release_id IS NOT NULL", "release"),
                "rating" => int("SELECT id, rating FROM models WHERE rating IS NOT NULL", "rating"),
                "scale" => int("SELECT model_id, scale_id FROM model_scales", "scale"),
                "tag" => text("SELECT model_id, name FROM model_tags JOIN tags ON tags.id = tag_id", "tag"),
                "warning" => text("SELECT model_id, code FROM model_warnings", "warning"),
                "filetype" => text("SELECT id, lower(substr(rel_path, instr(rel_path, '.'))) FROM models WHERE rel_path NOT LIKE '%.x/%'", "filetype"),
                "date" => pool
                    .with(|c| {
                        let months = c.prepare("SELECT id, release_year, release_month FROM models WHERE release_year IS NOT NULL")?.query_map([], |r| Ok((r.get(0)?, Key::Month(r.get(1)?, r.get(2)?))))?.collect::<Result<Vec<_>>>()?;
                        let years = months.iter().map(|(id, k)| (*id, Key::Year(if let Key::Month(y, _) = k { *y } else { 0 }))).collect::<Vec<_>>();
                        Ok::<_, rusqlite::Error>([months, years].concat())
                    })
                    .unwrap(),
                _ => Vec::new(),
            }
        };
        let has: Vec<(&'static str, Vec<(i64, Key)>)> = FACETS.iter().map(|&facet| (facet, has(facet))).collect();
        let odd: HashSet<i64> = pool.with(|c| c.prepare("SELECT id FROM models WHERE rel_path LIKE '%.x/%'")?.query_map([], |r| r.get(0))?.collect::<Result<_>>()).unwrap();
        let text = |v: &str| FilterValue::Text(v.into());
        let spec = |include: &[(&str, FilterValue)], exclude: &[(&str, FilterValue)], with: &[&str], without: &[&str]| {
            let mut spec = FilterSpec::default();
            for (facet, v) in include { spec.include.entry(facet.to_string()).or_default().push(v.clone()) }
            for (facet, v) in exclude { spec.exclude.entry(facet.to_string()).or_default().push(v.clone()) }
            spec.has_value = with.iter().map(|s| s.to_string()).collect();
            spec.no_value = without.iter().map(|s| s.to_string()).collect();
            spec
        };
        let mut selected = spec(&[], &[], &[], &[]);
        selected.ids = Some((100..160).collect());
        let specs = [
            ("one creator", spec(&[("creator", text("Ann"))], &[], &[], &[])),
            ("all but one", spec(&[], &[("creator", text("Ann"))], &[], &[])),
            ("the whole library folder", spec(&[("subtree", text("F:/lib"))], &[], &[], &[])),
            ("a folder", spec(&[("path", text("F:/lib/A_c"))], &[], &[], &[])),
            ("tag and scale", spec(&[("tag", text("elf")), ("scale", FilterValue::Int(2))], &[], &[], &[])),
            ("three", spec(&[("date", FilterValue::Date(2024, None)), ("rating", FilterValue::Int(5))], &[("warning", text("nested"))], &[], &[])),
            ("to check", spec(&[], &[], &["check"], &["tag"])),
            ("a selection", selected),
            ("nothing", spec(&[("creator", text("Who"))], &[("library", FilterValue::Int(7))], &[], &[])),
        ];
        let show = Show(SHOW.iter().map(|s| s.to_string()).collect());
        let (mut few, mut many) = (0, 0);
        for (name, spec) in &specs {
            let tree = scoped_tree(&pool, spec, &show, true).unwrap();
            assert!(tree.scoped && tree.counts.is_empty(), "{name}");
            let scopes = scopes_of(&pool, spec).unwrap();
            let mut expected = Counts::new();
            for (facet, has) in &has {
                let mut others = spec.clone();
                others.include.remove(*facet);
                others.exclude.remove(*facet);
                assert_eq!(scopes.contains_key(facet), !others.is_empty(), "{name}: {facet}");
                let Some(scope) = scopes.get(facet) else { continue };
                if scope.few() { few += 1 } else { many += 1 }
                let ids: HashSet<i64> = pool.with(|c| table_ids(c, &others, &Search::default(), None)).unwrap().into_iter().collect();
                assert_eq!(scope.models, ids.len() as i64, "{name}: {facet}");
                let mut models = HashSet::new();
                for (id, key) in has.iter().filter(|(id, _)| ids.contains(id)) {
                    *expected.entry(key.clone()).or_default() += 1;
                    if !matches!(key, Key::Text("creator" | "warning", v) if v.is_empty()) || *facet == "creator" { models.insert(*id); }
                }
                let mut any = models.len() as i64;
                match *facet {
                    "path" => any = ids.len() as i64,
                    "warning" => super::super::warnings::CODES.iter().for_each(|(code, _)| _ = expected.entry(Key::Text("warning", code.to_string())).or_default()),
                    "filetype" => {
                        // The names in a folder with a dot, which the query of this test leaves out.
                        let zips = ids.intersection(&odd).count() as i64;
                        if zips > 0 { *expected.entry(Key::Text("filetype", ".zip".into())).or_default() += zips }
                        any += zips;
                    }
                    _ => {}
                }
                expected.insert(Key::Group(facet), any);
            }
            assert_eq!(tree.scoped_counts, expected, "{name}");
            // The lists hold the counted values, or without a scope every one there is.
            let whole = filter_tree(&pool, &show, true).unwrap();
            let texts = |facet: &'static str, all: &[String]| -> Vec<String> {
                all.iter().filter(|v| !scopes.contains_key(facet) || expected.contains_key(&Key::Text(facet, (*v).clone()))).cloned().collect()
            };
            let rows = |facet: &'static str, all: &[(String, i64)]| -> Vec<(String, i64)> {
                all.iter().filter(|(_, id)| !scopes.contains_key(facet) || expected.contains_key(&Key::Int(facet, *id))).cloned().collect()
            };
            assert_eq!(tree.creators, texts("creator", &whole.creators), "{name}");
            assert_eq!(tree.sources, texts("source", &whole.sources), "{name}");
            assert_eq!(tree.presupports, texts("presupports", &whole.presupports), "{name}");
            assert_eq!(tree.tags, texts("tag", &whole.tags), "{name}");
            assert_eq!(tree.filetypes, texts("filetype", &whole.filetypes), "{name}");
            assert_eq!(tree.libraries, rows("library", &whole.libraries), "{name}");
            assert_eq!(tree.sculptors, rows("sculptor", &whole.sculptors), "{name}");
            assert_eq!(tree.collections, rows("collection", &whole.collections), "{name}");
            assert_eq!(tree.categories, rows("category", &whole.categories), "{name}");
            assert_eq!(tree.releases, rows("release", &whole.releases), "{name}");
            assert_eq!(tree.scales, rows("scale", &whole.scales), "{name}");
            let subs: Vec<Collection> = whole.sub_by_col.iter().map(|(name, id, subs)| (name.clone(), *id, rows("subcollection", subs))).filter(|(.., subs)| !subs.is_empty()).collect();
            assert_eq!(tree.sub_by_col, subs, "{name}");
            let dates: Vec<_> = whole.dates.iter().filter(|(y, m)| !scopes.contains_key("date") || expected.contains_key(&Key::Month(*y, *m))).copied().collect();
            assert_eq!(tree.dates, dates, "{name}");
        }
        assert!(few > 20 && many > 20, "both ways: {few} and {many}");

        // Without a filter: everything counted, with the values that no model has in the lists.
        let tree = filter_tree(&pool, &show, true).unwrap();
        for (facet, has) in &has {
            let mut counted: BTreeMap<&Key, i64> = BTreeMap::new();
            has.iter().for_each(|(_, key)| *counted.entry(key).or_default() += 1);
            for (key, n) in counted {
                let zips = if matches!(key, Key::Text("filetype", v) if v == ".zip") { odd.len() as i64 } else { 0 };
                assert_eq!(tree.counts[key], n + zips, "{facet}");
            }
        }
        let marks = |sql: &str| -> i64 { pool.with(|c| c.query_row(&format!("SELECT count(*) FROM models WHERE {sql}"), [], |r| r.get(0))).unwrap() };
        for (group, sql) in [("check", "needs_check"), ("print", "to_print"), ("printed", "printed_count > 0"), ("path", "1"), ("warning", "coalesce(warning, '') <> ''")] {
            assert_eq!(tree.counts[&Key::Group(group)], marks(sql), "{group}");
        }
        assert_eq!(tree.creators, ["Ann", "Ben", "Zoë", "ann"]);
        assert_eq!(tree.dates, [(2024, None), (2024, Some(3)), (2024, Some(11)), (2023, None), (2023, Some(3)), (2023, Some(11))]);
        assert_eq!(tree.scales.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), ["1:10", "32mm", "75mm", "unused"]);
        assert!(tree.tags.contains(&"unused".to_string()) && !tree.counts.contains_key(&Key::Text("tag", "unused".into())));
        assert_eq!(tree.sub_by_col.iter().map(|(name, _, subs)| (name.as_str(), subs.len())).collect::<Vec<_>>(), [("Beasts", 1), ("Empty", 1), ("Gods", 2)]);
        // Only what is asked for.
        let lists = filter_tree(&pool, &show, false).unwrap();
        assert_eq!(FilterTree { counts: tree.counts.clone(), ..lists }, tree);
        let counts = filter_tree(&pool, &Show::default(), true).unwrap();
        assert_eq!(counts, FilterTree { counts: tree.counts.clone(), filetypes: tree.filetypes.clone(), ..Default::default() });
        assert_eq!(filter_tree(&pool, &Show::default(), false).unwrap(), FilterTree { filetypes: tree.filetypes, ..Default::default() });
    }

    /// Tags and scales are read in parts, by the models' ids: each model once, however few there are.
    #[test]
    fn links_are_counted_once() {
        let (_dir, pool) = sample();
        for models in (0..=4).rev() {
            pool.with(|c| c.execute("DELETE FROM models WHERE id > ?1", [models])).unwrap();
            let counts = filter_tree(&pool, &Show::default(), true).unwrap().counts;
            let tags = ["dragon", "knight"].map(|tag| counts.get(&Key::Text("tag", tag.into())).copied().unwrap_or(0));
            assert_eq!((tags, counts[&Key::Group("tag")]), ([(models + 1) / 2, models / 2], models), "{models} models");
            assert_eq!(counts[&Key::Group("scale")], models.min(2));
        }
    }

    /// Ids that are far apart, or none that a bit could stand for, are looked up.
    #[test]
    fn a_scope_takes_no_more_memory_than_its_ids_are_worth() {
        let bits = |ids: &[i64], last| match Scope::of(ids, last).ids {
            Value::Blob(b) => Some(b.len()),
            _ => None,
        };
        assert_eq!(bits(&[], 0), Some(1));
        assert_eq!(bits(&(1..=1000).collect::<Vec<_>>(), 1000), Some(126));
        assert_eq!(bits(&(1..=99).collect::<Vec<_>>(), 1000), None);
        assert_eq!(bits(&[1, 2, 3, i64::MAX], i64::MAX), None);
        assert_eq!(bits(&[-5, 1, 2], 3), None);
        assert_eq!(bits(&[1, 2, 17], 3), Some(3), "a model added since the last id was read");
    }

    #[test]
    fn ancestors_stand_for_their_folders() {
        assert_eq!(prune_ancestor_paths(&["D:/a/b", "D:\\a", "D:/ab/"]), vec!["D:/a", "D:/ab"]);
    }
}
