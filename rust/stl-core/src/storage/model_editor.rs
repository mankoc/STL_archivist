//! Model editing for the editor dialog, the AI tagger and the mass editor.
//! A tag list that would link one tag twice returns [`EditError::Unsupported`]
//! before writing.

use std::collections::{BTreeSet, HashMap};

use rusqlite::{Connection, OptionalExtension, Transaction, params};

use super::Result;
use super::writes::{
    EditError, Row, assign_scales_ext, assign_tags_ext, clean, load_row, lookup, py_int, py_strip, release_date,
    set_collection, set_subcollection, split_list, store_row, subcollection, tag,
};
use crate::path_pattern::{format_release_date, parse_release_date};
use crate::winpath::WinPath;

type EResult<T> = std::result::Result<T, EditError>;

fn sorted_distinct_texts(conn: &Connection, sql: &str) -> Result<Vec<String>> {
    let mut st = conn.prepare(sql)?;
    let mut v: Vec<String> =
        st.query_map([], |r| r.get::<_, Option<String>>(0))?.filter_map(|r| r.transpose()).collect::<Result<_>>()?;
    v.retain(|s| !s.is_empty());
    v.sort();
    Ok(v)
}

fn names(conn: &Connection, table: &str) -> Result<Vec<String>> {
    let mut v = sorted_distinct_texts(conn, &format!("SELECT name FROM {table}"))?;
    v.sort();
    Ok(v)
}

fn dates(conn: &Connection, scope: Option<&str>) -> Result<Vec<String>> {
    let mut sql = String::from(
        "SELECT DISTINCT release_year, release_month FROM models WHERE release_year IS NOT NULL",
    );
    if let Some(ids) = scope {
        sql.push_str(&format!(" AND id IN (SELECT value FROM json_each('{ids}'))"));
    }
    let mut st = conn.prepare(&sql)?;
    let set: BTreeSet<String> = st
        .query_map([], |r| Ok(format_release_date(r.get(0)?, r.get(1)?)))?
        .collect::<Result<_>>()?;
    Ok(set.into_iter().collect())
}

/// `editor_choices`.
pub fn editor_choices(conn: &Connection) -> Result<Vec<(&'static str, Vec<String>)>> {
    let mut tags_st = conn.prepare("SELECT name FROM tags ORDER BY name")?;
    let tags: Vec<String> = tags_st.query_map([], |r| r.get(0))?.collect::<Result<_>>()?;
    Ok(vec![
        ("titles", sorted_distinct_texts(conn, "SELECT DISTINCT title FROM models")?),
        ("creators", sorted_distinct_texts(conn, "SELECT DISTINCT creator FROM models")?),
        ("sources", sorted_distinct_texts(conn, "SELECT DISTINCT source FROM models")?),
        ("dates", dates(conn, None)?),
        ("tags", tags),
        ("releases", names(conn, "releases")?),
        ("sculptors", names(conn, "sculptors")?),
        ("collections", names(conn, "collections")?),
        ("subcollections", all_names(conn, "subcollections")?),
        ("categories", names(conn, "categories")?),
        ("scales", names(conn, "scales")?),
    ])
}

/// Every name of a table, duplicates kept (subcollection names repeat across collections), sorted.
fn all_names(conn: &Connection, table: &str) -> Result<Vec<String>> {
    let mut st = conn.prepare(&format!("SELECT name FROM {table}"))?;
    let mut v: Vec<String> = st.query_map([], |r| r.get(0))?.collect::<Result<_>>()?;
    v.sort();
    Ok(v)
}

/// `subcollection_names`.
pub fn subcollection_names(conn: &Connection, collection_name: &str) -> Result<Vec<String>> {
    let name = py_strip(collection_name);
    let col: Option<i64> = if name.is_empty() {
        None
    } else {
        conn.query_row("SELECT id FROM collections WHERE name = ?1 ORDER BY id LIMIT 1", [name], |r| r.get(0))
            .optional()?
    };
    let (sql, p): (&str, Vec<i64>) = match col {
        Some(c) => ("SELECT name FROM subcollections WHERE collection_id = ?1 ORDER BY name, id", vec![c]),
        None => ("SELECT name FROM subcollections ORDER BY name, id", vec![]),
    };
    let mut st = conn.prepare(sql)?;
    st.query_map(rusqlite::params_from_iter(p), |r| r.get(0))?.collect()
}

fn lookup_name(conn: &Connection, table: &str, id: Option<i64>) -> Result<Option<String>> {
    match id {
        None => Ok(None),
        Some(i) => conn.query_row(&format!("SELECT name FROM {table} WHERE id = ?1"), [i], |r| r.get(0)).optional(),
    }
}

fn linked(conn: &Connection, model_id: i64, tags: bool) -> Result<Vec<String>> {
    let sql = if tags {
        "SELECT tags.name FROM model_tags JOIN tags ON tags.id = model_tags.tag_id WHERE model_tags.model_id = ?1 \
         ORDER BY tags.id"
    } else {
        "SELECT scales.name FROM model_scales JOIN scales ON scales.id = model_scales.scale_id \
         WHERE model_scales.model_id = ?1 ORDER BY scales.id"
    };
    let mut st = conn.prepare(sql)?;
    st.query_map([model_id], |r| r.get(0))?.collect()
}

/// The editor's view of a model (see `model_for_editor`).
pub struct EditorModel {
    pub row: Row,
    pub archive_path: Option<String>,
    pub release: Option<String>,
    pub sculptor: Option<String>,
    pub collection: Option<String>,
    pub subcollection: Option<String>,
    pub category: Option<String>,
    pub scales: Vec<String>,
    pub tags: Vec<String>,
    pub images: Vec<(i64, bool)>,
}

/// `model_for_editor`.
pub fn model_for_editor(tx: &Connection, model_id: i64) -> Result<Option<EditorModel>> {
    let Some((row, archive_path)) = load_row(tx, model_id)? else { return Ok(None) };
    let images = super::model_files::model_images(tx, model_id)?
        .into_iter()
        .map(|(id, thumb)| (id, thumb.is_some_and(|t| !t.is_empty())))
        .collect();
    Ok(Some(EditorModel {
        release: lookup_name(tx, "releases", row.release_id)?,
        sculptor: lookup_name(tx, "sculptors", row.sculptor_id)?,
        collection: lookup_name(tx, "collections", row.collection_id)?,
        subcollection: lookup_name(tx, "subcollections", row.subcollection_id)?,
        category: lookup_name(tx, "categories", row.category_id)?,
        scales: linked(tx, model_id, false)?,
        tags: linked(tx, model_id, true)?,
        images,
        row,
        archive_path,
    }))
}

/// The editor dialog's form (`save_model_editor`).
#[derive(Debug, Default, Clone)]
pub struct EditorForm {
    pub title: String,
    pub creator: String,
    pub source: String,
    pub date: String,
    pub presupports: String,
    pub url: String,
    pub description: String,
    pub sequence: i64,
    pub release: String,
    pub sculptor: String,
    pub collection: String,
    pub subcollection: String,
    pub category: String,
    pub scales: Vec<String>,
    pub tags: Vec<String>,
}

fn opt_stripped(s: &str) -> Option<String> {
    let t = py_strip(s);
    (!t.is_empty()).then(|| t.to_string())
}

fn set_named(tx: &Transaction, table: &str, name: &str) -> Result<Option<i64>> {
    clean(Some(name)).map(|n| lookup(tx, table, &n)).transpose()
}

impl EditorModel {
    /// The editor form showing this model (what saving it unchanged writes back).
    pub fn form(&self) -> EditorForm {
        let s = |v: &Option<String>| v.clone().unwrap_or_default();
        EditorForm {
            title: s(&self.row.title),
            creator: s(&self.row.creator),
            source: s(&self.row.source),
            date: format_release_date(self.row.release_year, self.row.release_month),
            presupports: s(&self.row.presupports),
            url: s(&self.row.url),
            description: s(&self.row.description),
            sequence: self.row.sequence.unwrap_or(0),
            release: s(&self.release),
            sculptor: s(&self.sculptor),
            collection: s(&self.collection),
            subcollection: s(&self.subcollection),
            category: s(&self.category),
            scales: self.scales.clone(),
            tags: self.tags.clone(),
        }
    }
}

/// `save_model_editor`: returns the archive path (`None` when the model is gone).
pub fn save_model_editor(tx: &Transaction, model_id: i64, f: &EditorForm) -> EResult<Option<Option<String>>> {
    let Some((old, archive_path)) = load_row(tx, model_id)? else { return Ok(None) };
    let mut new = old.clone();
    new.title = opt_stripped(&f.title);
    new.creator = opt_stripped(&f.creator);
    new.source = opt_stripped(&f.source);
    (new.release_year, new.release_month) = release_date(py_strip(&f.date))?;
    assign_scales_ext(tx, model_id, &f.scales, true)?;
    new.presupports = opt_stripped(&f.presupports);
    new.url = opt_stripped(&f.url);
    new.description = opt_stripped(&f.description);
    new.sequence = (f.sequence > 0).then_some(f.sequence);
    new.release_id = set_named(tx, "releases", &f.release)?;
    new.sculptor_id = set_named(tx, "sculptors", &f.sculptor)?;
    set_collection(tx, &mut new, clean(Some(&f.collection)).as_deref())?;
    if new.collection_id.is_some() {
        set_subcollection(tx, &mut new, clean(Some(&f.subcollection)).as_deref())?;
    } else {
        new.subcollection_id = None;
    }
    new.category_id = set_named(tx, "categories", &f.category)?;
    assign_tags_ext(tx, model_id, &f.tags, true)?;
    store_row(tx, model_id, &old, &new)?;
    Ok(Some(archive_path))
}

/// What `ai_model_inputs` returns.
pub struct AiInputs {
    pub archive_path: String,
    pub title: Option<String>,
    pub meta: Vec<(String, String)>,
    pub tags: Vec<String>,
    pub images: Vec<(i64, Option<String>)>,
    pub files: Vec<String>,
}

/// `ai_model_inputs`. The archive's path is given as `library name/relative
/// path`: what the folders say about the model, without where the library
/// happens to be mounted.
pub fn ai_model_inputs(tx: &Connection, model_id: i64) -> Result<Option<AiInputs>> {
    let Some((row, _)) = load_row(tx, model_id)? else { return Ok(None) };
    let archive_path: Option<String> = tx
        .query_row(
            "SELECT library_name || '/' || rel_path FROM models_view WHERE id = ?1",
            [model_id],
            |r| r.get(0),
        )
        .optional()?;
    let mut meta = Vec::new();
    let mut add = |label: &str, value: Option<String>| {
        if let Some(v) = value.filter(|v| !v.is_empty()) {
            meta.push((label.to_string(), py_strip(&v).to_string()));
        }
    };
    add("Title", row.title.clone());
    add("Creator", row.creator.clone());
    add("Sculptor", lookup_name(tx, "sculptors", row.sculptor_id)?);
    add("Category", lookup_name(tx, "categories", row.category_id)?);
    add("Collection", lookup_name(tx, "collections", row.collection_id)?);
    add("Subcollection", lookup_name(tx, "subcollections", row.subcollection_id)?);
    let scales = linked(tx, model_id, false)?;
    add("Scale", (!scales.is_empty()).then(|| scales.join(", ")));
    add("Source", row.source.clone());
    add("Year", row.release_year.map(|y| y.to_string()));
    add("Description", row.description.clone());
    let mut st = tx.prepare(&format!("SELECT id, filename FROM images WHERE model_id = ?1 ORDER BY {}", super::schema_sql::IMAGE_ORDER))?;
    let images = st.query_map([model_id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_>>()?;
    let mut st = tx.prepare("SELECT filename FROM stl_files WHERE model_id = ?1 ORDER BY filename")?;
    let files: Vec<String> = st
        .query_map([model_id], |r| r.get::<_, Option<String>>(0))?
        .filter_map(|r| r.transpose())
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .filter(|f| !f.is_empty())
        .collect();
    Ok(Some(AiInputs {
        archive_path: archive_path.unwrap_or_default(),
        title: row.title,
        meta,
        tags: linked(tx, model_id, true)?,
        images,
        files,
    }))
}

/// The AI tagger's suggestions (`ai_commit`); empty strings mean "no value".
#[derive(Debug, Default, Clone)]
pub struct AiFields {
    pub title: String,
    pub creator: String,
    pub description: String,
    pub source: String,
    pub sculptor: String,
    pub scale: String,
    pub year: Option<i64>,
    /// Empty unless the tagger was asked for collections.
    pub collection: String,
    pub subcollection: String,
}

fn empty(v: &Option<String>) -> bool {
    v.as_deref().is_none_or(str::is_empty)
}

/// `ai_commit`: `false` when the model is gone.
pub fn ai_commit(tx: &Transaction, model_id: i64, f: &AiFields, tags: &[String], overwrite: bool) -> EResult<bool> {
    let Some((old, _)) = load_row(tx, model_id)? else { return Ok(false) };
    let mut new = old.clone();
    if !f.title.is_empty() && (overwrite || empty(&new.title)) {
        new.title = Some(f.title.clone());
    }
    if !f.creator.is_empty() && (overwrite || empty(&new.creator)) {
        new.creator = Some(f.creator.clone());
    }
    if f.year.is_some() && (overwrite || new.release_year.is_none()) {
        new.release_year = f.year;
    }
    if !f.description.is_empty() && (overwrite || empty(&new.description)) {
        new.description = Some(f.description.clone());
    }
    if !f.source.is_empty() && (overwrite || empty(&new.source)) {
        new.source = Some(f.source.clone());
    }
    if !f.sculptor.is_empty() && (overwrite || new.sculptor_id.is_none()) {
        new.sculptor_id = set_named(tx, "sculptors", &f.sculptor)?;
    }
    if !f.collection.is_empty() && (overwrite || new.collection_id.is_none()) {
        set_collection(tx, &mut new, clean(Some(&f.collection)).as_deref())?;
    }
    // A subcollection only within the suggested collection (the model may keep another).
    let in_collection = match new.collection_id {
        Some(id) => lookup_name(tx, "collections", Some(id))?.is_some_and(|n| n.to_lowercase() == py_strip(&f.collection).to_lowercase()),
        None => false,
    };
    if !f.subcollection.is_empty() && in_collection && (overwrite || new.subcollection_id.is_none()) {
        set_subcollection(tx, &mut new, clean(Some(&f.subcollection)).as_deref())?;
    }
    if !f.scale.is_empty() {
        let has_scales: bool =
            tx.query_row("SELECT 1 FROM model_scales WHERE model_id = ?1", [model_id], |_| Ok(())).optional()?.is_some();
        if overwrite || !has_scales {
            assign_scales_ext(tx, model_id, &split_list(Some(&f.scale)), overwrite)?;
        }
    }
    assign_tags_ext(tx, model_id, tags, false)?;
    store_row(tx, model_id, &old, &new)?;
    Ok(true)
}

/// Write what a model's link and `info.json` say ([`crate::metadata::from_files`]):
/// URL, title, creator, type, description and release fill empty fields, or replace
/// them with `overwrite`; tags are added. Whether anything changed (`false` too
/// when the model is gone).
pub fn links_commit(tx: &Transaction, model_id: i64, m: &crate::metadata::Metadata, overwrite: bool) -> EResult<bool> {
    let Some((old, _)) = load_row(tx, model_id)? else { return Ok(false) };
    let mut new = old.clone();
    let put = |value: &Option<String>, field: &mut Option<String>| {
        if let Some(v) = value.as_deref().map(str::trim).filter(|v| !v.is_empty())
            && (overwrite || empty(field))
        {
            *field = Some(v.to_string());
        }
    };
    put(&m.url, &mut new.url);
    put(&m.title, &mut new.title);
    put(&m.creator, &mut new.creator);
    put(&m.distributor, &mut new.source);
    put(&m.description, &mut new.description);
    if let Some(r) = m.release.as_deref().map(str::trim).filter(|r| !r.is_empty())
        && (overwrite || new.release_id.is_none())
    {
        new.release_id = set_named(tx, "releases", r)?;
    }
    let tags_before: i64 = tx.query_row("SELECT count(*) FROM model_tags WHERE model_id = ?1", [model_id], |r| r.get(0))?;
    assign_tags_ext(tx, model_id, &m.tags, false)?;
    let tags_after: i64 = tx.query_row("SELECT count(*) FROM model_tags WHERE model_id = ?1", [model_id], |r| r.get(0))?;
    store_row(tx, model_id, &old, &new)?;
    Ok(old != new || tags_after != tags_before)
}

/// `archive_paths`: `{model_id: archive_path}` for the models that exist.
pub fn archive_paths(conn: &Connection, ids: &[i64]) -> Result<HashMap<i64, String>> {
    let json = super::id_json(ids);
    let mut st =
        conn.prepare(&format!("SELECT id, {} FROM models WHERE id IN (SELECT value FROM json_each(?1))", super::schema_sql::archive_path_sql("models")))?;
    st.query_map([json], |r| Ok((r.get(0)?, r.get::<_, Option<String>>(1)?.unwrap_or_default())))?.collect()
}

// ── mass save ────────────────────────────────────────────────────────────────

/// The mass editor's find & replace.
#[derive(Debug, Clone)]
pub struct Find {
    pub find: String,
    pub replace: String,
    pub case: bool,
    pub regex: bool,
    pub fields: Vec<String>,
}

/// The mass editor's plan (`mass_save`).
#[derive(Debug, Clone, Default)]
pub struct MassPlan {
    pub model_ids: Vec<i64>,
    pub path_results: HashMap<i64, Vec<(String, String)>>,
    pub overwrite: bool,
    /// `(field, template)`; `None` clears.
    pub manual: Vec<(String, Option<String>)>,
    pub clearing: BTreeSet<String>,
    pub scale: String,
    pub presupports: Option<String>,
    pub release: String,
    pub collection: String,
    pub subcollection: String,
    pub category: String,
    pub sculptor: String,
    pub tags: String,
    pub find: Option<Find>,
    pub trim: bool,
}

/// `resolve_tokens`: `{token}` -> `ctx[token]`, unknown tokens unchanged.
pub fn resolve_tokens(value: &str, ctx: &[(String, String)]) -> String {
    use std::sync::LazyLock;
    static TOKEN: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"\{(\w+)\}").unwrap());
    TOKEN
        .replace_all(value, |c: &regex::Captures| {
            // Later entries win, as ctx.update() does.
            ctx.iter().rev().find(|(k, _)| k == &c[1]).map(|(_, v)| v.clone()).unwrap_or_else(|| c[0].to_string())
        })
        .into_owned()
}

/// One part of a replacement template.
#[derive(Debug, Clone, PartialEq)]
enum Part {
    Text(String),
    Group(usize),
    Named(String),
}

/// Python's `re` replacement-template syntax (`sre_parse.parse_template`):
/// `\1`..`\99` and `\g<n>` / `\g<name>` group references, `\0nn` / `\nnn`
/// octal escapes, `\a \b \f \n \r \t \v \\`; an unknown escape of an ASCII
/// letter is an error, other unknown escapes stay as written.
fn parse_template(t: &str) -> std::result::Result<Vec<Part>, String> {
    let c: Vec<char> = t.chars().collect();
    let mut parts = Vec::new();
    let mut text = String::new();
    let mut i = 0;
    let octal = |ch: char| ('0'..='7').contains(&ch);
    while i < c.len() {
        if c[i] != '\\' {
            text.push(c[i]);
            i += 1;
            continue;
        }
        let Some(&e) = c.get(i + 1) else { return Err("bad escape (end of pattern)".into()) };
        i += 2;
        let mut group: Option<Part> = None;
        match e {
            'g' => {
                if c.get(i) != Some(&'<') {
                    return Err("missing <".into());
                }
                let end = c[i + 1..].iter().position(|&x| x == '>').ok_or("missing >, unterminated name")? + i + 1;
                let name: String = c[i + 1..end].iter().collect();
                i = end + 1;
                if name.is_empty() {
                    return Err("missing group name".into());
                }
                group = Some(if name.chars().all(|x| x.is_ascii_digit()) {
                    Part::Group(name.parse().map_err(|_| format!("invalid group reference {name}"))?)
                } else {
                    Part::Named(name)
                });
            }
            '0' => {
                let mut v = 0u32;
                let mut n = 0;
                while n < 2 && c.get(i).is_some_and(|&x| octal(x)) {
                    v = v * 8 + c[i].to_digit(8).unwrap_or(0);
                    i += 1;
                    n += 1;
                }
                text.push(char::from_u32(v).ok_or("bad octal escape")?);
            }
            '1'..='9' => {
                let d2 = c.get(i).copied().filter(|x| x.is_ascii_digit());
                let d3 = c.get(i + 1).copied().filter(|&x| octal(x));
                if let (Some(x2), Some(x3)) = (d2, d3)
                    && octal(e)
                    && octal(x2)
                {
                    let v = e.to_digit(8).unwrap_or(0) * 64 + x2.to_digit(8).unwrap_or(0) * 8 + x3.to_digit(8).unwrap_or(0);
                    if v > 0o377 {
                        return Err(format!("octal escape value \\{e}{x2}{x3} outside of range 0-0o377"));
                    }
                    text.push(char::from_u32(v).ok_or("bad octal escape")?);
                    i += 2;
                } else {
                    let mut n = e.to_digit(10).unwrap_or(0) as usize;
                    if let Some(x2) = d2 {
                        n = n * 10 + x2.to_digit(10).unwrap_or(0) as usize;
                        i += 1;
                    }
                    group = Some(Part::Group(n));
                }
            }
            'a' => text.push('\u{07}'),
            'b' => text.push('\u{08}'),
            'f' => text.push('\u{0c}'),
            'n' => text.push('\n'),
            'r' => text.push('\r'),
            't' => text.push('\t'),
            'v' => text.push('\u{0b}'),
            '\\' => text.push('\\'),
            e if e.is_ascii_alphabetic() => return Err(format!("bad escape \\{e}")),
            e => {
                text.push('\\');
                text.push(e);
            }
        }
        if let Some(g) = group {
            if !text.is_empty() {
                parts.push(Part::Text(std::mem::take(&mut text)));
            }
            parts.push(g);
        }
    }
    if !text.is_empty() {
        parts.push(Part::Text(text));
    }
    Ok(parts)
}

/// The mass editor's find & replace: a literal (escaped) or regular-expression
/// find in the native regex dialect (fancy-regex), and Python's replacement
/// template rules.
struct Replacer {
    rx: fancy_regex::Regex,
    parts: Vec<Part>,
}

impl Replacer {
    fn new(f: &Find) -> EResult<Self> {
        let pattern = if f.regex { f.find.clone() } else { regex::escape(&f.find) };
        let rx = fancy_regex::RegexBuilder::new(&pattern)
            .case_insensitive(!f.case)
            .build()
            .map_err(|e| EditError::Invalid(format!("find: {e}")))?;
        let parts = parse_template(&f.replace).map_err(|e| EditError::Invalid(format!("replace: {e}")))?;
        let groups = rx.captures_len();
        for p in &parts {
            match p {
                Part::Group(n) if *n >= groups => {
                    return Err(EditError::Invalid(format!("replace: invalid group reference {n}")));
                }
                Part::Named(name) if !rx.capture_names().flatten().any(|g| g == name) => {
                    return Err(EditError::Invalid(format!("replace: unknown group name '{name}'")));
                }
                _ => {}
            }
        }
        Ok(Replacer { rx, parts })
    }

    fn sub(&self, s: &str) -> EResult<String> {
        let mut out = String::with_capacity(s.len());
        let mut last = 0;
        for caps in self.rx.captures_iter(s) {
            let caps = caps.map_err(|e| EditError::Invalid(format!("find: {e}")))?;
            let m = caps.get(0).expect("group 0");
            out.push_str(&s[last..m.start()]);
            for p in &self.parts {
                match p {
                    Part::Text(t) => out.push_str(t),
                    Part::Group(n) => out.push_str(caps.get(*n).map_or("", |g| g.as_str())),
                    Part::Named(name) => out.push_str(caps.name(name).map_or("", |g| g.as_str())),
                }
            }
            last = m.end();
        }
        out.push_str(&s[last..]);
        Ok(out)
    }
}

/// Which of the `extracted` fields (with a value) model `id` has already: those a mass edit
/// replaces with `overwrite`, and leaves alone without it (as `apply_extracted` judges them).
pub fn filled_fields(conn: &rusqlite::Connection, id: i64, extracted: &[(String, String)]) -> EResult<Vec<String>> {
    let Some((row, _)) = load_row(conn, id)? else { return Ok(Vec::new()) };
    let set = |v: Option<i64>| v.is_some_and(|n| n != 0);
    Ok(extracted
        .iter()
        .filter(|(_, value)| !value.is_empty())
        .filter(|(attr, _)| match attr.as_str() {
            "source" => !empty(&row.source),
            "creator" => !empty(&row.creator),
            "title" => !empty(&row.title),
            "url" => !empty(&row.url),
            "release_date" => set(row.release_year),
            "sculptor_name" => set(row.sculptor_id),
            "collection_name" => set(row.collection_id),
            "subcollection_name" => set(row.subcollection_id),
            "sequence" => set(row.sequence),
            "release_name" => set(row.release_id),
            _ => false,
        })
        .map(|(attr, _)| attr.clone())
        .collect())
}

/// `path_pattern.apply_extracted_to_model` on a row.
fn apply_extracted(tx: &Transaction, row: &mut Row, extracted: &[(String, String)], overwrite: bool) -> EResult<()> {
    let should = |current_empty: bool| overwrite || current_empty;
    for (attr, value) in extracted {
        if value.is_empty() {
            continue;
        }
        match attr.as_str() {
            "source" if should(empty(&row.source)) => row.source = Some(value.clone()),
            "creator" if should(empty(&row.creator)) => row.creator = Some(value.clone()),
            "title" if should(empty(&row.title)) => row.title = Some(value.clone()),
            "url" if should(empty(&row.url)) => row.url = Some(value.clone()),
            "release_date" if should(row.release_year.is_none_or(|y| y == 0)) => {
                let (y, m) = parse_release_date(value);
                if y.is_some() {
                    row.release_year = y;
                    row.release_month = m;
                }
            }
            "sculptor_name" if should(row.sculptor_id.is_none_or(|i| i == 0)) => {
                row.sculptor_id = Some(lookup(tx, "sculptors", value)?)
            }
            "collection_name" if should(row.collection_id.is_none_or(|i| i == 0)) => {
                row.collection_id = Some(lookup(tx, "collections", value)?)
            }
            "subcollection_name" if should(row.subcollection_id.is_none_or(|i| i == 0)) => match row.collection_id {
                Some(col) => row.subcollection_id = Some(subcollection(tx, value, col)?),
                None => {
                    let sc: Option<i64> = tx
                        .query_row("SELECT id FROM subcollections WHERE name = ?1 ORDER BY id LIMIT 1", [value], |r| r.get(0))
                        .optional()?;
                    if sc.is_some() {
                        row.subcollection_id = sc;
                    }
                }
            },
            "sequence" if should(row.sequence.is_none_or(|s| s == 0)) => {
                if let Some(n) = py_int(value)? {
                    row.sequence = Some(n);
                }
            }
            "release_name" if should(row.release_id.is_none_or(|i| i == 0)) => {
                row.release_id = Some(lookup(tx, "releases", value)?)
            }
            _ => {}
        }
    }
    Ok(())
}

fn set_text_field(row: &mut Row, field: &str, value: Option<String>) {
    match field {
        "title" => row.title = value,
        "creator" => row.creator = value,
        "source" => row.source = value,
        "url" => row.url = value,
        "description" => row.description = value,
        _ => {}
    }
}

fn text_field(row: &Row, field: &str) -> Option<String> {
    match field {
        "title" => row.title.clone(),
        "creator" => row.creator.clone(),
        "source" => row.source.clone(),
        "url" => row.url.clone(),
        "description" => row.description.clone(),
        _ => None,
    }
}

/// Fields the mass editor trims.
const TRIMMABLE: [&str; 5] = ["title", "creator", "source", "url", "description"];

/// `mass_save`: every selected model in one transaction.
pub fn mass_save(tx: &Transaction, plan: &MassPlan) -> EResult<()> {
    let replacer = plan.find.as_ref().map(Replacer::new).transpose()?;
    let clearing = |f: &str| plan.clearing.contains(f);
    let apply_scale = clearing("scale") || !plan.scale.is_empty();
    let apply_presupports = clearing("presupports") || plan.presupports.is_some();
    let presupports_value = if clearing("presupports") { None } else { plan.presupports.clone() };
    let apply_tags = clearing("tags") || !py_strip(&plan.tags).is_empty();
    for &mid in &plan.model_ids {
        let Some((old, archive_path)) = load_row(tx, mid)? else { continue };
        let mut row = old.clone();
        let extracted = plan.path_results.get(&mid).map(Vec::as_slice).unwrap_or(&[]);
        apply_extracted(tx, &mut row, extracted, plan.overwrite)?;
        let ctx = token_context(&row, archive_path.as_deref().unwrap_or_default(), extracted);
        apply_manual(&mut row, &plan.manual, &ctx)?;
        apply_names(tx, &mut row, plan, &ctx)?;
        if apply_scale {
            set_scales(tx, mid, plan)?;
        }
        if apply_presupports {
            row.presupports = presupports_value.clone().filter(|v| !v.is_empty());
        }
        if apply_tags {
            add_tags(tx, mid, plan, &ctx)?;
        }
        if let (Some(r), Some(f)) = (&replacer, &plan.find) {
            find_replace(tx, &mut row, r, f)?;
        }
        if plan.trim {
            trim_fields(&mut row);
        }
        store_row(tx, mid, &old, &row)?;
    }
    Ok(())
}

/// `token_context`: what `{token}`s in the mass editor's templates read for a model
/// (its fields so far, its archive's path, folder and file name), then what its
/// path pattern extracted.
fn token_context(row: &Row, archive_path: &str, extracted: &[(String, String)]) -> Vec<(String, String)> {
    let wp = WinPath::new(archive_path);
    let folder = if archive_path.is_empty() { String::new() } else { wp.parent().name().to_string() };
    let filename = if archive_path.is_empty() { String::new() } else { wp.stem().to_string() };
    let mut ctx: Vec<(String, String)> = vec![
        ("creator".into(), row.creator.clone().unwrap_or_default()),
        ("source".into(), row.source.clone().unwrap_or_default()),
        ("title".into(), row.title.clone().unwrap_or_default()),
        ("date".into(), format_release_date(row.release_year, row.release_month)),
        ("path".into(), archive_path.to_string()),
        ("folder".into(), folder),
        ("filename".into(), filename),
    ];
    ctx.extend(extracted.iter().cloned());
    ctx
}

/// The typed fields: a template resolved against `ctx` (empty clears), `None` clears.
fn apply_manual(row: &mut Row, manual: &[(String, Option<String>)], ctx: &[(String, String)]) -> EResult<()> {
    for (attr, value) in manual {
        match value {
            None if attr == "release_date" => {
                row.release_year = None;
                row.release_month = None;
            }
            None => set_text_field(row, attr, None),
            Some(t) => {
                let resolved = resolve_tokens(t, ctx);
                if attr == "release_date" {
                    (row.release_year, row.release_month) = release_date(&resolved)?;
                } else {
                    set_text_field(row, attr, (!resolved.is_empty()).then_some(resolved));
                }
            }
        }
    }
    Ok(())
}

/// The named fields (release, collection and subcollection, category, sculptor):
/// cleared, or set to the typed name (the release's a template).
fn apply_names(tx: &Transaction, row: &mut Row, plan: &MassPlan, ctx: &[(String, String)]) -> EResult<()> {
    let clearing = |f: &str| plan.clearing.contains(f);
    if clearing("release") {
        row.release_id = None;
    } else if !plan.release.is_empty() {
        let name = resolve_tokens(&plan.release, ctx);
        if !name.is_empty() {
            row.release_id = Some(lookup(tx, "releases", &name)?);
        }
    }
    if clearing("collection") {
        row.collection_id = None;
        row.subcollection_id = None;
    } else if !plan.collection.is_empty() {
        let col = lookup(tx, "collections", &plan.collection)?;
        row.collection_id = Some(col);
        if clearing("subcollection") {
            row.subcollection_id = None;
        } else if !plan.subcollection.is_empty() {
            row.subcollection_id = Some(subcollection(tx, &plan.subcollection, col)?);
        }
    }
    if clearing("category") {
        row.category_id = None;
    } else if !plan.category.is_empty() {
        row.category_id = Some(lookup(tx, "categories", &plan.category)?);
    }
    if clearing("sculptor") {
        row.sculptor_id = None;
    } else if !plan.sculptor.is_empty() {
        row.sculptor_id = Some(lookup(tx, "sculptors", &plan.sculptor)?);
    }
    Ok(())
}

/// Replace model `mid`'s scales with the typed ones (letter case aside, each once).
fn set_scales(tx: &Transaction, mid: i64, plan: &MassPlan) -> EResult<()> {
    tx.execute("DELETE FROM model_scales WHERE model_id = ?1", [mid])?;
    if plan.clearing.contains("scale") && plan.scale.is_empty() {
        return Ok(());
    }
    let mut seen = std::collections::HashSet::new();
    for name in plan.scale.split(',').map(py_strip).filter(|s| !s.is_empty()) {
        if !seen.insert(name.to_lowercase()) {
            continue;
        }
        let id = lookup(tx, "scales", name)?;
        tx.execute("INSERT INTO model_scales (model_id, scale_id) VALUES (?1, ?2)", params![mid, id])?;
    }
    Ok(())
}

/// Add the typed tags (a template) to model `mid`; clearing "tags" removes its tags first.
fn add_tags(tx: &Transaction, mid: i64, plan: &MassPlan, ctx: &[(String, String)]) -> EResult<()> {
    if plan.clearing.contains("tags") {
        tx.execute("DELETE FROM model_tags WHERE model_id = ?1", [mid])?;
    }
    let resolved = resolve_tokens(&plan.tags, ctx);
    let names: Vec<&str> = resolved.split(',').map(py_strip).filter(|s| !s.is_empty()).collect();
    let mut seen = std::collections::HashSet::new();
    for name in names {
        if !seen.insert(py_strip(name).to_lowercase()) {
            continue; // a tag listed twice is linked once
        }
        let id = tag(tx, name)?;
        tx.execute("INSERT OR IGNORE INTO model_tags (model_id, tag_id) VALUES (?1, ?2)", params![mid, id])?;
    }
    Ok(())
}

/// Find & replace in the chosen text fields, and in the collection's and
/// subcollection's names (which then point at the named one).
fn find_replace(tx: &Transaction, row: &mut Row, r: &Replacer, f: &Find) -> EResult<()> {
    for field in f.fields.iter().filter(|x| *x != "collection" && *x != "subcollection") {
        let Some(old_val) = text_field(row, field).filter(|v| !v.is_empty()) else { continue };
        let new_val = r.sub(&old_val)?;
        if new_val != old_val {
            set_text_field(row, field, (!new_val.is_empty()).then_some(new_val));
        }
    }
    if f.fields.iter().any(|x| x == "collection")
        && let Some(name) = super_name(tx, "collections", row.collection_id)?
    {
        let new_name = r.sub(&name)?;
        if !new_name.is_empty() && new_name != name {
            row.collection_id = Some(lookup(tx, "collections", &new_name)?);
        }
    }
    if f.fields.iter().any(|x| x == "subcollection")
        && let Some(name) = super_name(tx, "subcollections", row.subcollection_id)?
    {
        let new_name = r.sub(&name)?;
        if !new_name.is_empty()
            && new_name != name
            && let Some(parent) = row.collection_id
        {
            row.subcollection_id = Some(subcollection(tx, &new_name, parent)?);
        }
    }
    Ok(())
}

/// Strip the [`TRIMMABLE`] fields (empty clears).
fn trim_fields(row: &mut Row) {
    for attr in TRIMMABLE {
        if let Some(v) = text_field(row, attr) {
            let t = py_strip(&v);
            if t != v {
                set_text_field(row, attr, (!t.is_empty()).then(|| t.to_string()));
            }
        }
    }
}

fn super_name(tx: &Transaction, table: &str, id: Option<i64>) -> Result<Option<String>> {
    lookup_name(tx, table, id)
}

#[cfg(test)]
mod template_tests {
    use super::*;

    fn find(f: &str, r: &str, regex: bool, case: bool) -> Replacer {
        Replacer::new(&Find { find: f.into(), replace: r.into(), case, regex, fields: vec![] }).unwrap()
    }

    #[test]
    fn python_replacement_templates() {
        assert_eq!(find(r"(\w+)-(\w+)", r"\2_\1", true, true).sub("ab-cd x").unwrap(), "cd_ab x");
        assert_eq!(find(r"(?P<a>x)", r"[\g<a>\g<0>]", true, true).sub("axb").unwrap(), "a[xx]b");
        assert_eq!(find("a.b", r"\t\\", false, true).sub("a.b axb").unwrap(), "\t\\ axb");
        assert_eq!(find("X", "y", false, false).sub("xXx").unwrap(), "yyy");
        assert_eq!(find("(a)|(b)", r"[\2]", true, true).sub("ab").unwrap(), "[][b]");
        assert_eq!(find("a", r"\101\0", true, true).sub("a").unwrap(), "A\u{0}");
        assert_eq!(find("a", r"\-", true, true).sub("a").unwrap(), r"\-");
        assert!(Replacer::new(&Find { find: "a".into(), replace: r"\q".into(), case: true, regex: true, fields: vec![] }).is_err());
        assert!(Replacer::new(&Find { find: "(a)".into(), replace: r"\2".into(), case: true, regex: true, fields: vec![] }).is_err());
        assert!(Replacer::new(&Find { find: "(".into(), replace: "".into(), case: true, regex: true, fields: vec![] }).is_err());
    }
}
