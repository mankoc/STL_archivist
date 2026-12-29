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
//! File-type values use `pathlib.WindowsPath` semantics ([`WinPath`]).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use rusqlite::types::Value;
use rusqlite::{Connection, params_from_iter};

use super::libraries::Roots;
use super::{Result, like_literal};
use crate::winpath::WinPath;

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
    pub fn facet_active(&self, facet: &str) -> bool {
        self.include.contains_key(facet) || self.exclude.contains_key(facet)
    }

    pub fn is_empty(&self) -> bool {
        self.include.is_empty()
            && self.exclude.is_empty()
            && self.has_value.is_empty()
            && self.no_value.is_empty()
            && self.ids.is_none()
    }

    fn texts(values: &[FilterValue]) -> impl Iterator<Item = &str> {
        values.iter().filter_map(|v| if let FilterValue::Text(s) = v { Some(s.as_str()) } else { None })
    }
}

/// `prune_ancestor_paths`: drop paths whose ancestor is already listed.
pub fn prune_ancestor_paths(paths: &[&str]) -> Vec<String> {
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
#[derive(Debug, Clone, Default)]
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
pub const DEFAULT_SEARCH: &[&str] = &["title", "creator", "sculptor", "collection", "path", "tags"];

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

/// Count/value keys: `(kind, value)` as the Python payload uses them.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Key {
    Text(String, String),
    Int(String, i64),
    Month(i64, Option<i64>),
    Year(i64),
    Group(String),
}

/// A collection with its subcollections: `(name, id, [(sub name, sub id)])`.
pub type Collection = (String, i64, Vec<(String, i64)>);

/// What `filter_tree_data` returns.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct FilterTree {
    pub counts: HashMap<Key, i64>,
    pub scoped_counts: HashMap<Key, i64>,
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

fn rows_i64_text(conn: &Connection, sql: &str, params: &[Value]) -> Result<Vec<(Value, i64)>> {
    let mut st = conn.prepare(sql)?;
    st.query_map(params_from_iter(params.iter()), |r| Ok((r.get::<_, Value>(0)?, r.get::<_, i64>(1)?)))?.collect()
}

fn key_for(kind: &str, v: Value) -> Option<Key> {
    match v {
        Value::Text(s) => Some(Key::Text(kind.into(), s)),
        Value::Integer(i) => Some(Key::Int(kind.into(), i)),
        _ => None,
    }
}

/// Python's `str.rstrip("_id")`: strip any trailing `_`, `i`, `d`.
fn rstrip_id(kind: &str) -> &str {
    kind.trim_end_matches(['_', 'i', 'd'])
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
fn folder_lists(conn: &Connection, sc: Option<&Sql>) -> Result<Vec<FolderList>> {
    let mut found: BTreeMap<i64, Vec<(String, i64)>> = BTreeMap::new();
    let (scope, params) = sc.map_or(("1".into(), Vec::new()), |sc| (format!("id IN ({})", sc.text), sc.params.clone()));
    let mut st = conn.prepare(&format!("SELECT library_id, rel_folder, count(*) FROM models WHERE {scope} GROUP BY library_id, rel_folder"))?;
    let mut rows = st.query(params_from_iter(params))?;
    while let Some(row) = rows.next()? {
        found.entry(row.get(0)?).or_default().push((row.get(1)?, row.get(2)?));
    }
    let roots = Roots::load(conn)?;
    let mut lists: Vec<FolderList> = Vec::new();
    for (id, mut folders) in found {
        let root = roots.root(id).map(|root| crate::relpath::posix_join(root, "")).unwrap_or_default();
        // Part by part, as a walk goes: `A/x` before `A b`, though a space sorts before a slash.
        let parts = |folder: &str| folder.bytes().map(|b| if b == b'/' { 0 } else { b as u16 + 1 }).collect::<Vec<_>>();
        folders.sort_by_cached_key(|(folder, _)| parts(folder));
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

/// The sections of `show` at once, each on a connection of `pool`: on a hard disk
/// the reads of several indexes queue together instead of one after the other.
fn sections_parallel(pool: &super::pool::Pool, scopes: &Scopes, show: &Show, counts: bool) -> Result<FilterTree> {
    use rayon::prelude::*;
    let parts = SECTIONS
        .par_iter()
        .map(|section| {
            let conn = pool.get()?;
            let mut ft = FilterTree::default();
            section(&conn, scopes, show, counts, &mut ft)?;
            Ok(ft)
        })
        .collect::<Result<Vec<_>>>()?;
    let mut ft = FilterTree::default();
    for part in parts {
        ft.absorb(part);
    }
    Ok(ft)
}

/// The tree without a filter.
pub fn filter_tree_parallel(pool: &super::pool::Pool, show: &Show, show_counts: bool) -> Result<FilterTree> {
    sections_parallel(pool, &Scopes::default(), show, show_counts)
}

/// The tree under a filter: each section's values, and with `show_counts` the
/// scoped counts. The `counts` over the whole library do not depend on the
/// filter, so they are left to the unfiltered tree, which is kept.
pub fn scoped_tree(pool: &super::pool::Pool, spec: &FilterSpec, show: &Show, show_counts: bool) -> Result<FilterTree> {
    let scopes = scopes_of(&*pool.get()?, spec)?;
    let (sections, counts) = rayon::join(
        || sections_parallel(pool, &scopes, show, false),
        || {
            let mut ft = FilterTree::default();
            if show_counts {
                scoped_counts(&*pool.get()?, &scopes, &mut ft)?;
            }
            Ok::<_, rusqlite::Error>(ft)
        },
    );
    let mut ft = sections?;
    ft.absorb(counts?);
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

/// One part of the tree: its counts (when asked) and its value list (when shown),
/// so each index is read once.
type Section = fn(&Connection, &Scopes, &Show, bool, &mut FilterTree) -> Result<()>;

const SECTIONS: &[Section] = &[
    library_section,
    creator_section,
    source_section,
    sculptor_section,
    collection_section,
    subcollection_section,
    category_section,
    release_section,
    presupports_section,
    date_section,
    warning_section,
    marks_section,
    filetype_section,
    path_section,
    tag_section,
    scale_section,
];

/// Per section, the SELECT of ids matching every other filter (`facet_scopes`).
fn scopes_of(conn: &Connection, spec: &FilterSpec) -> Result<Scopes> {
    let folders = folder_conditions(conn, spec, "models")?;
    let mut scopes = Scopes::default();
    for &facet in FACETS {
        let conds = conditions(spec, "models", Some(facet), &folders);
        scopes
            .0
            .insert(facet, Sql::and(conds).map(|w| Sql::with(format!("SELECT models.id FROM models WHERE {}", w.text), w.params)));
    }
    Ok(scopes)
}

/// Models per value of a `models` column, and the group's total.
fn column_counts(conn: &Connection, col: &str, kind: &str, ft: &mut FilterTree) -> Result<()> {
    let mut total = 0;
    let col = column_of("models", col);
    for (v, c) in rows_i64_text(conn, &format!("SELECT {col}, count(models.id) FROM models WHERE {col} IS NOT NULL GROUP BY {col}"), &[])? {
        if let Some(k) = key_for(kind, v) {
            ft.counts.insert(k, c);
        }
        total += c;
    }
    ft.counts.insert(Key::Group(kind.into()), total);
    Ok(())
}

fn library_section(conn: &Connection, scopes: &Scopes, show: &Show, counts: bool, ft: &mut FilterTree) -> Result<()> {
    if counts {
        column_counts(conn, LIBRARY, "library_id", ft)?;
    }
    if show.get("library") {
        ft.libraries = lookup_list(conn, "library_groups", LIBRARY, scopes.get("library"))?;
    }
    Ok(())
}

fn creator_section(conn: &Connection, scopes: &Scopes, show: &Show, counts: bool, ft: &mut FilterTree) -> Result<()> {
    if counts {
        column_counts(conn, "creator", "creator", ft)?;
    }
    if show.get("author") {
        ft.creators = distinct_texts(conn, "creator", scopes.get("creator"))?;
    }
    Ok(())
}

fn source_section(conn: &Connection, scopes: &Scopes, show: &Show, counts: bool, ft: &mut FilterTree) -> Result<()> {
    if counts {
        column_counts(conn, "source", "source", ft)?;
    }
    if show.get("source") {
        ft.sources = distinct_texts(conn, "source", scopes.get("source"))?;
    }
    Ok(())
}

fn sculptor_section(conn: &Connection, scopes: &Scopes, show: &Show, counts: bool, ft: &mut FilterTree) -> Result<()> {
    if counts {
        column_counts(conn, "sculptor_id", "sculptor_id", ft)?;
    }
    if show.get("sculptor") {
        ft.sculptors = lookup_list(conn, "sculptors", "sculptor_id", scopes.get("sculptor"))?;
    }
    Ok(())
}

fn collection_section(conn: &Connection, scopes: &Scopes, show: &Show, counts: bool, ft: &mut FilterTree) -> Result<()> {
    if counts {
        column_counts(conn, "collection_id", "collection_id", ft)?;
    }
    if show.get("collection") {
        ft.collections = lookup_list(conn, "collections", "collection_id", scopes.get("collection"))?;
    }
    Ok(())
}

fn subcollection_section(conn: &Connection, scopes: &Scopes, show: &Show, counts: bool, ft: &mut FilterTree) -> Result<()> {
    if counts {
        column_counts(conn, "subcollection_id", "subcollection_id", ft)?;
    }
    if !show.get("subcollection") {
        return Ok(());
    }
    let scoped_ids: Option<HashSet<i64>> = match scopes.get("subcollection") {
        None => None,
        Some(sc) => Some(
            column_ints(
                conn,
                &format!(
                    "SELECT DISTINCT models.subcollection_id FROM models WHERE models.id IN ({}) \
                     AND models.subcollection_id IS NOT NULL",
                    sc.text
                ),
                &sc.params,
            )?
            .into_iter()
            .collect(),
        ),
    };
    let mut st = conn.prepare(
        "SELECT collections.name, collections.id, subcollections.name, subcollections.id FROM collections \
         JOIN subcollections ON subcollections.collection_id = collections.id \
         ORDER BY collections.name, subcollections.name",
    )?;
    let mut order: Vec<i64> = Vec::new();
    let mut by_col: HashMap<i64, (String, Vec<(String, i64)>)> = HashMap::new();
    let mut rows = st.query([])?;
    while let Some(r) = rows.next()? {
        let (cn, cid, sn, sid): (String, i64, String, i64) = (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?);
        if scoped_ids.as_ref().is_some_and(|s| !s.contains(&sid)) {
            continue;
        }
        by_col.entry(cid).or_insert_with(|| {
            order.push(cid);
            (cn, Vec::new())
        });
        by_col.get_mut(&cid).unwrap().1.push((sn, sid));
    }
    ft.sub_by_col = order
        .into_iter()
        .map(|cid| {
            let (name, subs) = by_col.remove(&cid).unwrap();
            (name, cid, subs)
        })
        .collect();
    Ok(())
}

fn category_section(conn: &Connection, scopes: &Scopes, show: &Show, counts: bool, ft: &mut FilterTree) -> Result<()> {
    if counts {
        column_counts(conn, "category_id", "category_id", ft)?;
    }
    if show.get("category") {
        ft.categories = lookup_list(conn, "categories", "category_id", scopes.get("category"))?;
    }
    Ok(())
}

fn release_section(conn: &Connection, scopes: &Scopes, show: &Show, counts: bool, ft: &mut FilterTree) -> Result<()> {
    if counts {
        column_counts(conn, "release_id", "release_id", ft)?;
    }
    if show.get("release") {
        ft.releases = lookup_list(conn, "releases", "release_id", scopes.get("release"))?;
    }
    Ok(())
}

fn presupports_section(conn: &Connection, scopes: &Scopes, show: &Show, counts: bool, ft: &mut FilterTree) -> Result<()> {
    if counts {
        column_counts(conn, "presupports", "presupports", ft)?;
    }
    if show.get("presupports") {
        ft.presupports = distinct_texts(conn, "presupports", scopes.get("presupports"))?;
    }
    Ok(())
}

fn date_section(conn: &Connection, scopes: &Scopes, show: &Show, counts: bool, ft: &mut FilterTree) -> Result<()> {
    if counts {
        let (year_cnt, date_total) = date_counts(conn, None, &mut ft.counts)?;
        for (y, c) in year_cnt {
            ft.counts.insert(Key::Year(y), c);
        }
        ft.counts.insert(Key::Group("date".into()), date_total);
    }
    if show.get("date") {
        let mut sql =
            String::from("SELECT DISTINCT models.release_year, models.release_month FROM models WHERE models.release_year IS NOT NULL");
        let mut params = Vec::new();
        if let Some(sc) = scopes.get("date") {
            sql.push_str(&format!(" AND models.id IN ({})", sc.text));
            params = sc.params.clone();
        }
        sql.push_str(" ORDER BY models.release_year DESC, models.release_month");
        let mut st = conn.prepare(&sql)?;
        ft.dates = st.query_map(params_from_iter(params), |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_>>()?;
    }
    Ok(())
}

/// The marks' totals (`check`, `print`, `printed`: no section scopes them) and the
/// models per rating.
fn marks_section(conn: &Connection, _: &Scopes, _: &Show, counts: bool, ft: &mut FilterTree) -> Result<()> {
    if counts {
        for (group, cond) in [("check", "models.needs_check"), ("print", "models.to_print"), ("printed", "models.printed_count > 0")] {
            ft.counts.insert(Key::Group(group.into()), scalar(conn, &format!("SELECT count(*) FROM models WHERE {cond}"), &[])?);
        }
        column_counts(conn, "rating", "rating", ft)?;
    }
    Ok(())
}

fn warning_section(conn: &Connection, _: &Scopes, _: &Show, counts: bool, ft: &mut FilterTree) -> Result<()> {
    if counts {
        let by_code = warning_counts(conn, &Sql::with("1".to_string(), vec![]))?;
        for (code, _) in super::warnings::CODES {
            ft.counts.insert(Key::Text("warning".into(), code.to_string()), by_code.get(*code).copied().unwrap_or(0));
        }
        let warned: i64 = conn.query_row("SELECT count(*) FROM models WHERE coalesce(warning, '') <> ''", [], |r| r.get(0))?;
        ft.counts.insert(Key::Group("warning".into()), warned);
    }
    Ok(())
}

/// File types: counted over every model, listed in the scope (one read without one).
fn filetype_section(conn: &Connection, scopes: &Scopes, _: &Show, counts: bool, ft: &mut FilterTree) -> Result<()> {
    let scope = scopes.get("filetype");
    let all = if counts || scope.is_none() { Some(filetype_suffixes(conn, None, true)?) } else { None };
    if counts && let Some(suffixes) = &all {
        let mut ft_counts: HashMap<String, i64> = HashMap::new();
        for s in suffixes {
            *ft_counts.entry(s.clone()).or_default() += 1;
        }
        for (s, c) in ft_counts {
            ft.counts.insert(Key::Text("filetype".into(), s), c);
        }
        ft.counts.insert(Key::Group("filetype".into()), suffixes.len() as i64);
    }
    let listed = match (scope, all) {
        (None, Some(all)) => all,
        (sc, _) => filetype_suffixes(conn, sc, true)?,
    };
    let mut fts: Vec<String> = listed.into_iter().filter(|s| !s.is_empty()).collect();
    fts.sort();
    fts.dedup();
    ft.filetypes = fts;
    Ok(())
}

/// Folders, with their counts, and how many archives they hold in all.
fn path_section(conn: &Connection, scopes: &Scopes, show: &Show, counts: bool, ft: &mut FilterTree) -> Result<()> {
    if counts {
        ft.counts.insert(Key::Group("path".into()), scalar(conn, "SELECT count(*) FROM models", &[])?);
    }
    if show.get("path") {
        ft.folders = folder_lists(conn, scopes.get("path"))?;
    }
    Ok(())
}

fn tag_section(conn: &Connection, scopes: &Scopes, show: &Show, counts: bool, ft: &mut FilterTree) -> Result<()> {
    if counts {
        for (v, c) in rows_i64_text(
            conn,
            "SELECT tags.name, count(model_tags.model_id) FROM tags JOIN model_tags ON tags.id = model_tags.tag_id GROUP BY tags.name",
            &[],
        )? {
            if let Some(k) = key_for("tag", v) {
                ft.counts.insert(k, c);
            }
        }
        ft.counts.insert(Key::Group("tag".into()), scalar(conn, "SELECT count(DISTINCT model_tags.model_id) FROM model_tags", &[])?);
    }
    if show.get("tags") {
        ft.tags = match scopes.get("tag") {
            None => column_texts(conn, "SELECT tags.name FROM tags ORDER BY tags.name", &[])?,
            Some(sc) => scoped_tag_names(conn, sc)?,
        };
    }
    Ok(())
}

fn scale_section(conn: &Connection, scopes: &Scopes, show: &Show, counts: bool, ft: &mut FilterTree) -> Result<()> {
    if counts {
        for (v, c) in rows_i64_text(
            conn,
            "SELECT model_scales.scale_id, count(model_scales.model_id) FROM model_scales GROUP BY model_scales.scale_id",
            &[],
        )? {
            if let Some(k) = key_for("scale_id", v) {
                ft.counts.insert(k, c);
            }
        }
        ft.counts
            .insert(Key::Group("scale".into()), scalar(conn, "SELECT count(DISTINCT model_scales.model_id) FROM model_scales", &[])?);
    }
    if show.get("scale") {
        let mut sql = String::from("SELECT scales.name, scales.id FROM scales");
        let mut params = Vec::new();
        if let Some(sc) = scopes.get("scale") {
            sql.push_str(&format!(
                " WHERE scales.id IN (SELECT DISTINCT model_scales.scale_id FROM model_scales \
                 WHERE model_scales.model_id IN ({}))",
                sc.text
            ));
            params = sc.params.clone();
        }
        sql.push_str(" ORDER BY scales.name");
        let mut st = conn.prepare(&sql)?;
        ft.scales = st.query_map(params_from_iter(params), |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_>>()?;
    }
    Ok(())
}

fn scoped_tag_names(conn: &Connection, sc: &Sql) -> Result<Vec<String>> {
    column_texts(
        conn,
        &format!(
            "SELECT name FROM (SELECT DISTINCT tags.id, tags.name FROM tags JOIN model_tags \
             ON tags.id = model_tags.tag_id WHERE model_tags.model_id IN ({})) ORDER BY name",
            sc.text
        ),
        &sc.params,
    )
}

/// Per section, the SELECT of ids matching every other filter (`None`: unscoped).
#[derive(Default)]
struct Scopes(HashMap<&'static str, Option<Sql>>);

impl Scopes {
    fn get(&self, section: &str) -> Option<&Sql> {
        self.0.get(section).and_then(Option::as_ref)
    }
}

fn in_scope(col: &str, sc: &Sql) -> Sql {
    Sql::with(format!("{col} IN ({})", sc.text), sc.params.clone())
}

/// Each scoped section's counts, by the other sections' filters.
fn scoped_counts(conn: &Connection, scopes: &Scopes, ft: &mut FilterTree) -> Result<()> {
    scoped_column_counts(conn, scopes, ft)?;
    if let Some(sc) = scopes.get("scale") {
        let cond = in_scope("model_scales.model_id", sc);
        let rows = format!(
            "SELECT model_scales.scale_id, count(model_scales.model_id) FROM model_scales WHERE {} \
             GROUP BY model_scales.scale_id",
            cond.text
        );
        let models = format!("SELECT count(DISTINCT model_scales.model_id) FROM model_scales WHERE {}", cond.text);
        scoped_link_counts(conn, &cond, "scale_id", "scale", &rows, &models, ft)?;
    }
    if let Some(sc) = scopes.get("tag") {
        let cond = in_scope("model_tags.model_id", sc);
        let rows = format!(
            "SELECT tags.name, count(model_tags.model_id) FROM tags JOIN model_tags ON tags.id = model_tags.tag_id \
             WHERE {} GROUP BY tags.name",
            cond.text
        );
        let models = format!("SELECT count(DISTINCT model_tags.model_id) FROM model_tags WHERE {}", cond.text);
        scoped_link_counts(conn, &cond, "tag", "tag", &rows, &models, ft)?;
    }
    if let Some(sc) = scopes.get("date") {
        scoped_date_counts(conn, sc, ft)?;
    }
    if let Some(sc) = scopes.get("warning") {
        scoped_warning_counts(conn, sc, ft)?;
    }
    if let Some(sc) = scopes.get("filetype") {
        scoped_filetype_counts(conn, sc, ft)?;
    }
    if let Some(sc) = scopes.get("path") {
        ft.scoped_counts.insert(Key::Group("path".into()), scalar(conn, &format!("SELECT count(*) FROM ({})", sc.text), &sc.params)?);
    }
    Ok(())
}

/// The scoped counts of the sections that are a column of `models` (or its library).
fn scoped_column_counts(conn: &Connection, scopes: &Scopes, ft: &mut FilterTree) -> Result<()> {
    for (section, col, kind) in [
        ("library", LIBRARY, "library_id"),
        ("creator", "creator", "creator"),
        ("source", "source", "source"),
        ("sculptor", "sculptor_id", "sculptor_id"),
        ("collection", "collection_id", "collection_id"),
        ("subcollection", "subcollection_id", "subcollection_id"),
        ("category", "category_id", "category_id"),
        ("release", "release_id", "release_id"),
        ("presupports", "presupports", "presupports"),
        ("rating", "rating", "rating"),
    ] {
        if let Some(sc) = scopes.get(section) {
            let cond = in_scope("models.id", sc);
            let rows = rows_i64_text(
                conn,
                &format!(
                    "SELECT {col}, count(models.id) FROM models WHERE {} AND {col} IS NOT NULL \
                     GROUP BY {col}",
                    cond.text,
                    col = column_of("models", col)
                ),
                &cond.params,
            )?;
            let mut total = 0;
            for (v, c) in rows {
                if let Some(k) = key_for(kind, v) {
                    ft.scoped_counts.insert(k, c);
                }
                total += c;
            }
            ft.scoped_counts.insert(Key::Group(rstrip_id(kind).into()), total);
        }
    }
    Ok(())
}

/// A linked section's scoped counts (scales, tags): per value from `rows` (value,
/// count), and the models with any of them from `models`, both under `cond`.
fn scoped_link_counts(conn: &Connection, cond: &Sql, kind: &str, group: &str, rows: &str, models: &str, ft: &mut FilterTree) -> Result<()> {
    for (v, c) in rows_i64_text(conn, rows, &cond.params)? {
        if let Some(k) = key_for(kind, v) {
            ft.scoped_counts.insert(k, c);
        }
    }
    ft.scoped_counts.insert(Key::Group(group.into()), scalar(conn, models, &cond.params)?);
    Ok(())
}

fn scoped_date_counts(conn: &Connection, sc: &Sql, ft: &mut FilterTree) -> Result<()> {
    let (years, total) = date_counts(conn, Some(sc), &mut ft.scoped_counts)?;
    for (y, c) in years {
        ft.scoped_counts.insert(Key::Year(y), c);
    }
    ft.scoped_counts.insert(Key::Group("date".into()), total);
    Ok(())
}

/// Models with each warning code, of the models `cond` (on `w.model_id`) keeps.
fn warning_counts(conn: &Connection, cond: &Sql) -> Result<HashMap<String, i64>> {
    let mut st = conn.prepare(&format!("SELECT w.code, count(*) FROM model_warnings w WHERE {} GROUP BY w.code", cond.text))?;
    st.query_map(params_from_iter(cond.params.iter()), |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
}

fn scoped_warning_counts(conn: &Connection, sc: &Sql, ft: &mut FilterTree) -> Result<()> {
    let by_code = warning_counts(conn, &in_scope("w.model_id", sc))?;
    // Every warning but an unreadable archive, which has no scoped count.
    for (code, _) in super::warnings::CODES.iter().filter(|(c, _)| *c != super::warnings::UNREADABLE) {
        ft.scoped_counts.insert(Key::Text("warning".into(), code.to_string()), by_code.get(*code).copied().unwrap_or(0));
    }
    let cond = in_scope("models.id", sc);
    let warned: i64 = conn.query_row(
        &format!("SELECT count(*) FROM models WHERE {} AND coalesce(models.warning, '') <> ''", cond.text),
        params_from_iter(cond.params.iter()),
        |r| r.get(0),
    )?;
    ft.scoped_counts.insert(Key::Group("warning".into()), warned);
    Ok(())
}

fn scoped_filetype_counts(conn: &Connection, sc: &Sql, ft: &mut FilterTree) -> Result<()> {
    let suffixes = filetype_suffixes(conn, Some(sc), true)?;
    let mut counts: HashMap<String, i64> = HashMap::new();
    for s in &suffixes {
        *counts.entry(s.clone()).or_default() += 1;
    }
    for (s, c) in counts {
        ft.scoped_counts.insert(Key::Text("filetype".into(), s), c);
    }
    ft.scoped_counts.insert(Key::Group("filetype".into()), suffixes.len() as i64);
    Ok(())
}

/// Month counts into `counts`; returns per-year totals and the overall total.
fn date_counts(conn: &Connection, sc: Option<&Sql>, counts: &mut HashMap<Key, i64>) -> Result<(BTreeMap<i64, i64>, i64)> {
    let mut sql = String::from("SELECT models.release_year, models.release_month, count(models.id) FROM models WHERE ");
    let mut params = Vec::new();
    if let Some(sc) = sc {
        sql.push_str(&format!("models.id IN ({}) AND ", sc.text));
        params = sc.params.clone();
    }
    sql.push_str("models.release_year IS NOT NULL GROUP BY models.release_year, models.release_month");
    let mut st = conn.prepare(&sql)?;
    let rows: Vec<(i64, Option<i64>, i64)> =
        st.query_map(params_from_iter(params), |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_>>()?;
    let mut years = BTreeMap::new();
    let mut total = 0;
    for (y, m, c) in rows {
        counts.insert(Key::Month(y, m), c);
        *years.entry(y).or_default() += c;
        total += c;
    }
    Ok((years, total))
}

/// `Path(ap).suffix.lower()` of every non-empty archive path (in scope).
fn filetype_suffixes(conn: &Connection, sc: Option<&Sql>, _all: bool) -> Result<Vec<String>> {
    let mut sql = String::from("SELECT models.rel_path FROM models WHERE 1");
    let mut params = Vec::new();
    if let Some(sc) = sc {
        sql.push_str(&format!(" AND models.id IN ({})", sc.text));
        params = sc.params.clone();
    }
    Ok(column_texts(conn, &sql, &params)?
        .into_iter()
        .filter(|ap| !ap.is_empty())
        .map(|ap| WinPath::new(&ap).suffix().to_lowercase())
        .collect())
}

fn distinct_texts(conn: &Connection, col: &str, sc: Option<&Sql>) -> Result<Vec<String>> {
    let mut sql = format!("SELECT DISTINCT models.{col} FROM models");
    let mut params = Vec::new();
    let null_filter = col == "presupports";
    let mut wheres = Vec::new();
    if null_filter {
        wheres.push(format!("models.{col} IS NOT NULL"));
    }
    if let Some(sc) = sc {
        wheres.push(format!("models.id IN ({})", sc.text));
        params = sc.params.clone();
    }
    if !wheres.is_empty() {
        sql.push_str(&format!(" WHERE {}", wheres.join(" AND ")));
    }
    sql.push_str(&format!(" ORDER BY models.{col}"));
    Ok(column_opt_texts_p(conn, &sql, &params)?.into_iter().flatten().filter(|s| !s.is_empty()).collect())
}

fn lookup_list(conn: &Connection, table: &str, fk: &str, sc: Option<&Sql>) -> Result<Vec<(String, i64)>> {
    let mut sql = format!("SELECT {table}.name, {table}.id FROM {table}");
    let mut params = Vec::new();
    if let Some(sc) = sc {
        sql.push_str(&format!(
            " WHERE {table}.id IN (SELECT DISTINCT {fk} FROM models WHERE models.id IN ({}) \
             AND {fk} IS NOT NULL)",
            sc.text,
            fk = column_of("models", fk)
        ));
        params = sc.params.clone();
    }
    sql.push_str(&format!(" ORDER BY {table}.name"));
    let mut st = conn.prepare(&sql)?;
    st.query_map(params_from_iter(params), |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
}

fn scalar(conn: &Connection, sql: &str, params: &[Value]) -> Result<i64> {
    conn.query_row(sql, params_from_iter(params.iter()), |r| r.get::<_, Option<i64>>(0)).map(|v| v.unwrap_or(0))
}

fn column_texts(conn: &Connection, sql: &str, params: &[Value]) -> Result<Vec<String>> {
    let mut st = conn.prepare(sql)?;
    st.query_map(params_from_iter(params.iter()), |r| r.get(0))?.collect()
}

fn column_opt_texts_p(conn: &Connection, sql: &str, params: &[Value]) -> Result<Vec<Option<String>>> {
    let mut st = conn.prepare(sql)?;
    st.query_map(params_from_iter(params.iter()), |r| r.get(0))?.collect()
}

fn column_ints(conn: &Connection, sql: &str, params: &[Value]) -> Result<Vec<i64>> {
    let mut st = conn.prepare(sql)?;
    st.query_map(params_from_iter(params.iter()), |r| r.get(0))?.collect()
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
            assert_eq!(scoped.get(&Key::Group("creator".into())).copied().unwrap_or(0), counted, "{facet} {folders:?}");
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
            let tree = if spec.is_empty() { filter_tree_parallel(&pool, &all, true) } else { scoped_tree(&pool, &spec, &all, true) }.unwrap();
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
            let group = if spec.is_empty() { &tree.counts } else { &tree.scoped_counts }.get(&Key::Group("path".into()));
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

    #[test]
    fn parallel_tree_is_the_sequential_one() {
        let (_dir, pool) = sample();
        let all = Show(SHOW.iter().map(|s| s.to_string()).collect());
        let sequential = |scopes: &Scopes, show: &Show, counts: bool, ft: &mut FilterTree| {
            pool.with(|c| SECTIONS.iter().try_for_each(|section| section(c, scopes, show, counts, ft))).unwrap()
        };
        for (show, counts) in [(&all, true), (&all, false), (&Show::default(), true)] {
            let mut expected = FilterTree::default();
            sequential(&Scopes::default(), show, counts, &mut expected);
            assert_eq!(filter_tree_parallel(&pool, show, counts).unwrap(), expected, "counts: {counts}");
        }
        // The same under a filter.
        for (facet, value) in [("creator", "Ann"), ("path", "F:/lib/A"), ("subtree", "F:/lib/A")] {
            let mut spec = FilterSpec::default();
            spec.include.insert(facet.into(), vec![FilterValue::Text(value.into())]);
            let scopes = pool.with(|c| scopes_of(c, &spec)).unwrap();
            let mut expected = FilterTree { scoped: true, ..Default::default() };
            sequential(&scopes, &all, false, &mut expected);
            pool.with(|c| scoped_counts(c, &scopes, &mut expected)).unwrap();
            let tree = scoped_tree(&pool, &spec, &all, true).unwrap();
            assert_eq!(tree, expected, "{facet}");
            assert!(tree.scoped && tree.counts.is_empty() && !tree.scoped_counts.is_empty(), "{facet}: {tree:?}");
        }
        let tree = filter_tree_parallel(&pool, &all, true).unwrap();
        assert_eq!(tree.counts[&Key::Text("warning".into(), super::super::warnings::NESTED.into())], 2);
        assert_eq!(tree.counts[&Key::Text("warning".into(), super::super::warnings::LOW_COMPRESSION.into())], 1);
        assert!(tree.creators.contains(&"Ann".to_string()) && tree.creators.contains(&"Ben".to_string()), "{:?}", tree.creators);
        assert_eq!(tree.folders, [FolderList { id: 1, root: "F:/lib".into(), count: 4, names: ["A", "sub", "B"].map(String::from).into(), depths: vec![0, 1, 0], counts: vec![2, 1, 1] }]);
    }

    #[test]
    fn prune_and_rstrip() {
        assert_eq!(prune_ancestor_paths(&["D:/a/b", "D:\\a", "D:/ab/"]), vec!["D:/a", "D:/ab"]);
        assert_eq!(rstrip_id("sculptor_id"), "sculptor");
        assert_eq!(rstrip_id("creator"), "creator");
    }
}
