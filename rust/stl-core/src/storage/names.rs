//! The file name check: whether an archive's name is the one its folder's path pattern
//! gives for the model's data. The last part of the pattern names the file (`{creator}/{date}
//! - {title}` gives `2025-11 - Dragon`), as *Sort files* does.
//!
//! The result is a line of `models.warning`. It depends on the model's data and on the
//! pattern, not on the archive's content, so it is refreshed when either changes
//! ([`refresh`]), for the models concerned only: a warning the user cleared stays cleared.

use std::collections::{BTreeMap, HashMap};

use rusqlite::{Connection, OptionalExtension, Transaction};
use unicode_normalization::UnicodeNormalization;

use super::Result;
use super::libraries::{FolderPatterns, Roots};
use super::model_files::{SORT_COLUMNS, SORT_JOINS, SortSource, sort_source};
use crate::relpath::path_key;
use crate::{path_pattern, sort_files};

/// The warning line of the file name check.
pub const WARNING_MISMATCH: &str = "File name does not match the pattern";
/// Followed by the fields without a value ("date, creator"). The expected name is not in
/// the warning: the filter pane lists every different text.
pub const WARNING_NEEDS: &str = "File name pattern needs: ";

/// SQL: rows whose warning may hold a line of this check ([`is_name_line`] decides).
const MAY_HAVE_LINE: &str = "m.id IN (SELECT model_id FROM model_warnings WHERE code IN ('name_mismatch', 'name_needs'))";

fn is_name_line(line: &str) -> bool {
    line == WARNING_MISMATCH || line.starts_with(WARNING_NEEDS)
}

/// The name a pattern gives a model's archive.
#[derive(Debug, Clone, PartialEq)]
pub enum Expected {
    /// The pattern's last part does not name files (no field in it, or a `*`).
    Unchecked,
    /// Fields the name needs and the model has no value in.
    Missing(Vec<&'static str>),
    /// The name, without the extension.
    Name(String),
}

/// How the warning names a field.
fn field_name(field: &'static str) -> &'static str {
    match field {
        "source" => "type",
        "release_date" => "date",
        "sculptor_name" => "sculptor",
        "collection_name" => "collection",
        "subcollection_name" => "subcollection",
        "release_name" => "release",
        other => other,
    }
}

/// The last part of `pattern`, without an extension it may name; `None` when it does not
/// name files (no field in it, or a `*`).
pub fn file_part(pattern: &str) -> Option<&str> {
    let last = pattern.trim().trim_matches(['/', '\\']).rsplit(['/', '\\']).next()?;
    let lower = last.to_lowercase();
    let last = crate::rules::ARCHIVE_SUFFIXES
        .iter()
        .find(|e| lower.ends_with(**e))
        .and_then(|e| last.get(..last.len() - e.len()))
        .unwrap_or(last);
    path_pattern::name_tokens(last).map(|_| last)
}

/// The name `pattern` gives the archive of `s`.
pub fn expected(pattern: &str, s: &SortSource) -> Expected {
    let Some(last) = file_part(pattern) else { return Expected::Unchecked };
    let tokens = path_pattern::name_tokens(last).unwrap_or_default();
    let values = sort_files::values(s, "");
    let mut missing: Vec<&'static str> = Vec::new();
    for t in &tokens {
        let empty = values.get(t).is_none_or(|v| v.is_empty());
        if let Some(f) = path_pattern::token_field(t).filter(|_| empty).map(field_name)
            && !missing.contains(&f)
        {
            missing.push(f);
        }
    }
    if !missing.is_empty() {
        missing.sort();
        return Expected::Missing(missing);
    }
    match sort_files::sanitise_segment(&path_pattern::render(last, &values, "")) {
        n if n.is_empty() => Expected::Unchecked,
        n => Expected::Name(n),
    }
}

/// How names compare: NFC, letter case aside, runs of spaces as one.
fn name_key(name: &str) -> String {
    let s: String = sort_files::sanitise_segment(name).nfc().collect::<String>().to_lowercase();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether the archive name `stem` is `expected`. Characters that cannot be in a file
/// name may be `_` or left out, and the `_1` *Sort files* adds to a taken name is ignored.
pub fn matches(expected: &str, stem: &str) -> bool {
    let wanted = [name_key(expected), name_key(&expected.replace('_', ""))];
    let is = |s: &str| wanted.contains(&name_key(s));
    is(stem) || stem.rsplit_once('_').is_some_and(|(s, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) && is(s))
}

/// The name without the `.part1` of a volume of a multi-part archive, when it has one.
pub fn volume(stem: &str) -> Option<&str> {
    let (name, part) = stem.rsplit_once('.')?;
    let n = part.get(..4).filter(|p| p.eq_ignore_ascii_case("part")).map(|_| &part[4..])?;
    (!n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).then_some(name)
}

/// The name of an archive at `rel_path`, without its extension and the number of a volume.
fn stem(rel_path: &str) -> &str {
    let name = rel_path.rsplit('/').next().unwrap_or(rel_path);
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s).trim();
    volume(stem).unwrap_or(stem)
}

/// The warning for an archive at `rel_path` whose folder has `pattern`.
fn line(pattern: Option<&str>, s: &SortSource, rel_path: &str) -> Option<String> {
    match expected(pattern?, s) {
        Expected::Unchecked => None,
        Expected::Missing(f) => Some(format!("{WARNING_NEEDS}{}", f.join(", "))),
        Expected::Name(n) => (!matches(&n, stem(rel_path))).then(|| WARNING_MISMATCH.to_string()),
    }
}

/// `warning` with `line` as its only line of this check.
fn with_line(warning: Option<&str>, line: Option<String>) -> Option<String> {
    let mut lines: Vec<String> =
        warning.unwrap_or("").split('\n').filter(|l| !l.trim().is_empty() && !is_name_line(l)).map(str::to_string).collect();
    lines.extend(line);
    if lines.is_empty() { None } else { Some(lines.join("\n")) }
}

/// The archives a change of a folder's pattern concerns.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub library: i64,
    /// Relative to the library folder's root; `""`: the root, whose pattern is also that
    /// of every folder without one of its own.
    pub folder: String,
    /// Every folder below it too.
    pub below: bool,
}

impl Target {
    fn holds(&self, library: i64, rel_folder: &str, patterns: &FolderPatterns) -> bool {
        if library != self.library {
            return false;
        }
        if self.folder.is_empty() {
            return self.below || rel_folder.is_empty() || patterns.own(rel_folder).is_none();
        }
        let (f, r) = (path_key(&self.folder), path_key(rel_folder));
        r == f || (self.below && r.strip_prefix(&f).is_some_and(|rest| rest.starts_with('/')))
    }
}

/// Which models to check.
#[derive(Debug, Clone, PartialEq)]
pub enum Scope {
    All,
    Models(Vec<i64>),
    /// The models of these archives (absolute paths).
    Paths(Vec<String>),
    /// Those changed since ([`super::writes::utc_now_text`]).
    Since(String),
    Targets(Vec<Target>),
}

/// A model as the check reads it.
struct Row {
    library: i64,
    rel_folder: String,
    rel_path: String,
    warning: Option<String>,
    source: SortSource,
}

/// Every model of `condition` (SQL on `m`, `?1` is `param`), with its library folder's patterns.
fn each(conn: &Connection, condition: &str, param: &dyn rusqlite::ToSql, mut f: impl FnMut(Row, &FolderPatterns)) -> Result<()> {
    let mut st = conn.prepare(&format!(
        "SELECT {SORT_COLUMNS}, m.library_id, m.rel_folder, m.rel_path, m.warning FROM models m {SORT_JOINS} \
         WHERE m.library_id IS NOT NULL AND m.rel_path IS NOT NULL AND ({condition})"
    ))?;
    let mut patterns: HashMap<i64, FolderPatterns> = HashMap::new();
    let params: &[&dyn rusqlite::ToSql] = if condition.contains("?1") { &[param] } else { &[] };
    let mut rows = st.query(params)?;
    while let Some(r) = rows.next()? {
        let row = Row {
            source: sort_source(r)?,
            library: r.get("library_id")?,
            rel_folder: r.get::<_, Option<String>>("rel_folder")?.unwrap_or_default(),
            rel_path: r.get("rel_path")?,
            warning: r.get("warning")?,
        };
        let p = match patterns.entry(row.library) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => e.insert(FolderPatterns::load(conn, row.library)?),
        };
        f(row, p);
    }
    Ok(())
}

/// Bring the check's warnings of the models in `scope` up to date; how many changed. With
/// the check off (`enabled` false) its warnings go from every model.
pub fn refresh(tx: &Transaction, scope: &Scope, enabled: bool) -> Result<usize> {
    let mut changes: Vec<(i64, Option<String>)> = Vec::new();
    if !enabled {
        each(tx, MAY_HAVE_LINE, &0, |r, _| {
            let new = with_line(r.warning.as_deref(), None);
            if new != r.warning {
                changes.push((r.source.id, new));
            }
        })?;
    } else {
        const LISTED: &str = "m.id IN (SELECT value FROM json_each(?1))";
        let (condition, param) = match scope {
            Scope::All => ("1", String::new()),
            Scope::Models(ids) => (LISTED, super::id_json(ids)),
            Scope::Paths(paths) => (
                "m.id IN (SELECT models.id FROM json_each(?1) j JOIN models \
                 ON models.library_id = j.value->>0 AND models.rel_path = j.value->>1)",
                super::crawl::located_json(tx, paths)?,
            ),
            Scope::Since(t) => ("m.updated_at >= ?1", t.clone()),
            Scope::Targets(t) => {
                let libraries: Vec<i64> = t.iter().map(|t| t.library).collect();
                ("m.library_id IN (SELECT value FROM json_each(?1))", super::id_json(&libraries))
            }
        };
        each(tx, condition, &param, |r, patterns| {
            if let Scope::Targets(t) = scope
                && !t.iter().any(|t| t.holds(r.library, &r.rel_folder, patterns))
            {
                return;
            }
            let new = with_line(r.warning.as_deref(), line(patterns.of(&r.rel_folder), &r.source, &r.rel_path));
            if new.as_deref().unwrap_or("") != r.warning.as_deref().unwrap_or("") {
                changes.push((r.source.id, new));
            }
        })?;
    }
    super::maintenance::set_warnings(tx, &changes)?;
    Ok(changes.len())
}

/// Whether any model has a warning of this check (an imported library brings its own).
pub fn any(conn: &Connection) -> Result<bool> {
    let mut found = false;
    each(conn, MAY_HAVE_LINE, &0, |r, _| found |= r.warning.as_deref().unwrap_or("").split('\n').any(is_name_line))?;
    Ok(found)
}

/// Every stored pattern: `(library folder, folder below its root)` → pattern (`""` folder:
/// the library folder's own).
pub type Patterns = BTreeMap<(i64, String), String>;

/// Every stored path pattern, by library folder and folder below it (`""` for its root).
pub fn patterns(conn: &Connection) -> Result<Patterns> {
    let mut st = conn.prepare(
        "SELECT id, '', pattern FROM libraries WHERE coalesce(pattern, '') <> '' \
         UNION ALL SELECT library_id, rel_folder, pattern FROM folder_patterns",
    )?;
    st.query_map([], |r| Ok(((r.get(0)?, r.get(1)?), r.get(2)?)))?.collect()
}

/// The folders whose pattern differs between `before` and `after`.
pub fn changed(before: &Patterns, after: &Patterns) -> Vec<Target> {
    let keys: std::collections::BTreeSet<_> = before.keys().chain(after.keys()).collect();
    keys.into_iter()
        .filter(|k| before.get(*k) != after.get(*k))
        .map(|(library, folder)| Target { library: *library, folder: folder.clone(), below: false })
        .collect()
}

/// An archive whose name is not the one its pattern gives.
#[derive(Debug, Clone, PartialEq)]
pub struct Mismatch {
    /// Below the library folder's root.
    pub path: String,
    pub expected: String,
}

/// What the check finds.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tally {
    /// Models whose folder's pattern names files.
    pub checked: usize,
    pub mismatched: usize,
    /// Models without a value in a field the name needs.
    pub missing: usize,
    /// The first mismatches.
    pub examples: Vec<Mismatch>,
}

/// What the check would find: in every library with the stored patterns, or among the
/// archives of `typed` if their pattern were the one given. Nothing is changed.
pub fn tally(conn: &Connection, typed: Option<(&Target, &str)>, examples: usize) -> Result<Tally> {
    let mut out = Tally::default();
    let (condition, library) = match typed {
        Some((t, _)) => ("m.library_id = ?1", t.library),
        None => ("1", 0),
    };
    each(conn, condition, &library, |r, patterns| {
        let pattern = match typed {
            // `""`: back to the library folder's pattern.
            Some((t, p)) if t.holds(r.library, &r.rel_folder, patterns) => {
                if p.is_empty() && !t.folder.is_empty() { patterns.library() } else { Some(p) }
            }
            Some(_) => return,
            None => patterns.of(&r.rel_folder),
        };
        let Some(pattern) = pattern else { return };
        match expected(pattern, &r.source) {
            Expected::Unchecked => {}
            Expected::Missing(_) => {
                out.checked += 1;
                out.missing += 1;
            }
            Expected::Name(n) => {
                out.checked += 1;
                if !matches(&n, stem(&r.rel_path)) {
                    out.mismatched += 1;
                    if out.examples.len() < examples {
                        out.examples.push(Mismatch { path: r.rel_path, expected: n });
                    }
                }
            }
        }
    })?;
    Ok(out)
}

/// Why model `id` has a warning of this check: its folder's pattern, and what that gives.
pub fn explain(conn: &Connection, id: i64) -> Result<Option<(String, Expected)>> {
    let mut out = None;
    each(conn, "m.id = ?1", &id, |r, patterns| {
        out = patterns.of(&r.rel_folder).map(|p| (p.to_string(), expected(p, &r.source)));
    })?;
    Ok(out)
}

/// The pattern that names each of the models `ids` (its folder's own, else the library
/// folder's); none for a model whose folder has no pattern.
pub fn patterns_of(conn: &Connection, ids: &[i64]) -> Result<HashMap<i64, String>> {
    let mut out = HashMap::new();
    each(conn, "m.id IN (SELECT value FROM json_each(?1))", &super::id_json(ids), |r, patterns| {
        out.extend(patterns.of(&r.rel_folder).map(|p| (r.source.id, p.to_string())));
    })?;
    Ok(out)
}

/// Keep `pattern` for `target` (`""` forgets it). With `below`, the folders below it that
/// hold archives get it too; below the root of a library folder, they forget theirs, which
/// comes to the same. Returns the folders whose pattern changed (`""`: the root).
pub fn set_pattern(tx: &Transaction, target: &Target, pattern: &str) -> Result<Vec<String>> {
    use super::libraries;
    let id = target.library;
    if tx.query_row("SELECT 1 FROM libraries WHERE id = ?1", [id], |_| Ok(())).optional()?.is_none() {
        return Ok(Vec::new());
    }
    let before = patterns(tx)?;
    let of_root = target.folder.is_empty();
    if of_root {
        libraries::set_pattern(tx, id, Some(pattern))?;
    } else {
        libraries::set_folder_pattern(tx, id, &target.folder, pattern)?;
    }
    if target.below {
        let mut folders: Vec<String> = before.keys().filter(|(l, f)| *l == id && !f.is_empty()).map(|(_, f)| f.clone()).collect();
        if !of_root && !pattern.is_empty() {
            folders.extend(libraries::folders_with_archives(tx, id)?.into_iter().map(|(f, _, _)| f));
        }
        let prefix = format!("{}/", path_key(&target.folder));
        for f in folders.into_iter().filter(|f| of_root || path_key(f).starts_with(&prefix)) {
            libraries::set_folder_pattern(tx, id, &f, if of_root { "" } else { pattern })?;
        }
    }
    Ok(changed(&before, &patterns(tx)?).into_iter().map(|t| t.folder).collect())
}

/// The patterns folders have of their own, which name the files sorted into them.
pub struct OwnPatterns {
    roots: Roots,
    libraries: HashMap<i64, FolderPatterns>,
}

impl OwnPatterns {
    /// The patterns of every library folder.
    pub fn load(conn: &Connection) -> Result<OwnPatterns> {
        let mut st = conn.prepare("SELECT id FROM libraries")?;
        let ids: Vec<i64> = st.query_map([], |r| r.get(0))?.collect::<Result<_>>()?;
        let libraries = ids.into_iter().map(|id| Ok((id, FolderPatterns::load(conn, id)?))).collect::<Result<_>>()?;
        Ok(OwnPatterns { roots: Roots::load(conn)?, libraries })
    }

    /// The pattern of the folder `dir` itself (an absolute path): the root's is the library
    /// folder's. A folder that only uses the library folder's has none.
    pub fn of(&self, dir: &str) -> Option<&str> {
        let (library, rel) = self.roots.locate_folder(dir)?;
        let patterns = self.libraries.get(&library)?;
        if rel.is_empty() { patterns.library() } else { patterns.own(&rel).filter(|p| !p.is_empty()) }
    }
}

/// Whether a crawl would read from `rel_path` the values `s` has in the fields that name
/// folders in `pattern`.
fn reads_back(pattern: &str, rel_path: &str, s: &SortSource) -> bool {
    let Some((folders, _)) = pattern.rsplit_once('/') else { return true };
    let Some(tokens) = path_pattern::name_tokens(folders) else { return !folders.contains(['{', '*']) };
    let values = sort_files::values(s, "");
    let read = path_pattern::parse_path(pattern, rel_path);
    tokens.iter().all(|t| {
        let value = values.get(t).map(String::as_str).unwrap_or("");
        let field = path_pattern::token_field(t);
        !value.is_empty() && read.iter().any(|(f, v)| Some(f.as_str()) == field && v == value)
    })
}

/// After *Sort files* with `pattern` put the archives of `moved` (model, new path) in
/// place: keep the pattern for each of their folders that has none of its own. Whole when
/// crawls read the models' values back with it, else only its file name part: from
/// `{creator:1}/{title}` they would read the creator "S", from a folder `_unknown` the
/// creator "_unknown". Not for a library folder's root, whose pattern is every folder's.
/// Returns the folders (absolute) and what was kept.
pub fn keep_sorted(tx: &Transaction, pattern: &str, sources: &[SortSource], moved: &[(i64, String)]) -> Result<Vec<(String, String)>> {
    let Some(part) = file_part(pattern) else { return Ok(Vec::new()) };
    let whole = pattern.trim().replace('\\', "/").trim_matches('/').to_string();
    let own = OwnPatterns::load(tx)?;
    let by_id: HashMap<i64, &SortSource> = sources.iter().map(|s| (s.id, s)).collect();
    let mut folders: BTreeMap<(i64, String), bool> = BTreeMap::new();
    for (id, path) in moved {
        let Some((library, rel)) = own.roots.locate(path) else { continue };
        if rel.folder().is_empty() {
            continue;
        }
        let reads = by_id.get(id).is_some_and(|s| reads_back(&whole, rel.as_str(), s));
        *folders.entry((library, rel.folder().to_string())).or_insert(true) &= reads;
    }
    let mut kept = Vec::new();
    for ((library, folder), reads) in folders {
        let patterns = &own.libraries[&library];
        let pattern = if reads { whole.as_str() } else { part };
        if patterns.own(&folder).is_some_and(|p| !p.is_empty()) || patterns.library() == Some(pattern) {
            continue;
        }
        super::libraries::set_folder_pattern(tx, library, &folder, pattern)?;
        kept.push((own.roots.resolve(library, &folder).unwrap_or(folder), pattern.to_string()));
    }
    Ok(kept)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{Vectors, migrate, open};
    use rusqlite::types::Value;

    fn model(title: &str, year: Option<i64>) -> SortSource {
        SortSource {
            id: 1,
            archive_path: None,
            title: Some(title.into()),
            source: None,
            creator: Some("Sanix".into()),
            release_year: year.map_or(Value::Null, Value::Integer),
            release_month: year.map_or(Value::Null, |_| Value::Integer(11)),
            url: None,
            sequence: Value::Null,
            sculptor: None,
            collection: None,
            subcollection: None,
            release: None,
        }
    }

    #[test]
    fn a_patterns_last_part_names_the_file() {
        let m = model("model a", Some(2025));
        let name = |p: &str| expected(p, &m);
        assert_eq!(name("{date} - {name}"), Expected::Name("2025-11 - model a".into()));
        assert_eq!(name("{creator}\\{Date} - {Title}.zip"), Expected::Name("2025-11 - model a".into()));
        assert_eq!(name("{sculptor}/{title:5}"), Expected::Name("model".into()), "a folder's missing field does not count");
        assert_eq!(name("{sculptor}/{release} {title}"), Expected::Missing(vec!["release"]));
        assert_eq!(expected("{date} {month} {name}", &model("x", None)), Expected::Missing(vec!["date"]));
        for p in ["", "files", "{creator}/*", "{creator}/{skip} {title}", "{creator}/models"] {
            assert_eq!(name(p), Expected::Unchecked, "{p}");
        }
    }

    #[test]
    fn names_compare_leniently() {
        let ok = |e, s| assert!(matches(e, s), "{e} / {s}");
        let differs = |e, s| assert!(!matches(e, s), "{e} / {s}");
        ok("2025-11 - model a", "2025-11 - Model  A");
        ok("2025-11 - model a", "2025-11 - model a_2");
        ok("Foo_ Bar", "Foo_ Bar");
        ok("Foo_ Bar", "Foo Bar");
        ok("Cafe\u{301}", "caf\u{e9}");
        ok("Part_2", "Part_2");
        differs("2025-11 - model a", "model a");
        differs("2025-11 - model a", "2025-12 - model a");
        differs("model a", "model a_b");
        differs("model a", "model a 2");
    }

    #[test]
    fn a_volumes_number_is_not_part_of_its_name() {
        assert_eq!(stem("Dated/Dragon.part1.rar"), "Dragon");
        assert_eq!(stem("Dragon v1.5.zip"), "Dragon v1.5");
        assert_eq!(volume("Dragon.PART02"), Some("Dragon"));
        assert_eq!([volume("Dragon.part"), volume("Dragon.parts"), volume("part1"), volume("a.été1")], [None; 4]);
    }

    /// Library 1 (`{title}`), with `Dated` (`{date} - {title}`) and `Dated/Deep`.
    fn library() -> (tempfile::TempDir, Connection) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lib.db");
        migrate(&path, &Vectors::default()).unwrap();
        let conn = open(&path).unwrap();
        conn.execute_batch(
            "INSERT INTO libraries (uuid, name, root, pattern) VALUES ('u1', 'L', '/lib', '{title}');
             INSERT INTO folder_patterns (library_id, rel_folder, pattern) VALUES (1, 'Dated', '{date} - {title}');
             INSERT INTO models (id, title, library_id, rel_path, rel_folder, archive_hash, release_year, release_month, warning, is_missing, to_print, updated_at)
             VALUES (1, 'model a', 1, 'Dated/model a.zip', 'Dated', 'h1', 2025, 11, 'Nested archives', 0, 0, '2025-01-01 00:00:00.000000'),
                    (2, 'model b', 1, 'Dated/2025-11 - model b.zip', 'Dated', 'h2', 2025, 11, NULL, 0, 0, '2025-01-01 00:00:00.000000'),
                    (3, 'model c', 1, 'Dated/model c.zip', 'Dated', 'h3', NULL, NULL, NULL, 0, 0, '2025-01-01 00:00:00.000000'),
                    (4, 'model d', 1, 'Dated/Deep/model d.zip', 'Dated/Deep', 'h4', 2025, 11, NULL, 0, 0, '2025-01-01 00:00:00.000000'),
                    (5, 'model e', 1, 'other.zip', '', 'h5', NULL, NULL, NULL, 0, 0, '2025-01-01 00:00:00.000000');",
        )
        .unwrap();
        (dir, conn)
    }

    fn warnings(c: &Connection) -> Vec<String> {
        let mut st = c.prepare("SELECT coalesce(warning, '') FROM models ORDER BY id").unwrap();
        st.query_map([], |r| r.get(0)).unwrap().collect::<Result<_>>().unwrap()
    }

    fn target(folder: &str, below: bool) -> Target {
        Target { library: 1, folder: folder.into(), below }
    }

    #[test]
    fn warnings_follow_data_and_patterns() {
        let (_dir, mut conn) = library();
        let tx = conn.transaction().unwrap();
        let needs = format!("{WARNING_NEEDS}date");
        assert_eq!(refresh(&tx, &Scope::All, true).unwrap(), 3);
        let first = format!("Nested archives\n{WARNING_MISMATCH}");
        assert_eq!(warnings(&tx), [first.as_str(), "", &needs, "", WARNING_MISMATCH]);
        assert_eq!(refresh(&tx, &Scope::All, true).unwrap(), 0, "nothing changes twice");
        assert_eq!(
            explain(&tx, 1).unwrap(),
            Some(("{date} - {title}".into(), Expected::Name("2025-11 - model a".into())))
        );
        let used = patterns_of(&tx, &[1, 4, 99]).unwrap();
        assert_eq!((used.len(), used[&1].as_str(), used[&4].as_str()), (2, "{date} - {title}", "{title}"));

        // A value filled in: only the model listed is checked again.
        tx.execute_batch("UPDATE models SET release_year = 2025; UPDATE models SET warning = NULL WHERE id = 5").unwrap();
        assert_eq!(refresh(&tx, &Scope::Paths(vec!["/lib/Dated/model c.zip".into()]), true).unwrap(), 1);
        assert_eq!(warnings(&tx)[2], WARNING_MISMATCH);
        assert_eq!(refresh(&tx, &Scope::Since("2099-01-01 00:00:00.000000".into()), true).unwrap(), 0);
        assert_eq!(warnings(&tx)[4], "", "a cleared warning stays cleared");

        // A folder's pattern changes: the archives directly in it, or those below too.
        assert_eq!(set_pattern(&tx, &target("Dated", false), "{title}").unwrap(), ["Dated"]);
        refresh(&tx, &Scope::Targets(vec![target("Dated", false)]), true).unwrap();
        assert_eq!(warnings(&tx), ["Nested archives", WARNING_MISMATCH, "", "", ""]);
        assert_eq!(set_pattern(&tx, &target("Dated", true), "{date} - {title}").unwrap(), ["Dated", "Dated/Deep"]);
        refresh(&tx, &Scope::Targets(vec![target("Dated", true)]), true).unwrap();
        assert_eq!(warnings(&tx)[3], WARNING_MISMATCH);

        // The root's, over every folder's own.
        assert_eq!(set_pattern(&tx, &target("", true), "{creator}/*").unwrap(), ["", "Dated", "Dated/Deep"]);
        assert_eq!(patterns(&tx).unwrap().len(), 1);
        refresh(&tx, &Scope::Targets(vec![target("", true)]), true).unwrap();
        assert_eq!(warnings(&tx), ["Nested archives", "", "", "", ""]);

        // Off: the check's lines go, the others stay.
        tx.execute("UPDATE models SET warning = ?1 WHERE id < 3", [&first]).unwrap();
        assert!(any(&tx).unwrap());
        assert_eq!(refresh(&tx, &Scope::Models(vec![]), false).unwrap(), 2);
        assert_eq!(warnings(&tx)[1], "Nested archives");
        assert!(!any(&tx).unwrap());
    }

    #[test]
    fn sorting_keeps_the_pattern_where_there_is_none() {
        let (_dir, mut conn) = library();
        let m = |id: i64, creator: Option<&str>| SortSource { id, creator: creator.map(str::to_string), ..model("model a", Some(2025)) };
        let sources = [m(1, Some("Sanix")), m(2, None), m(3, Some("A: B"))];
        let mut keep = |pattern: &str, moved: &[(i64, &str)]| {
            let tx = conn.transaction().unwrap(); // rolled back
            let moved: Vec<(i64, String)> = moved.iter().map(|(i, p)| (*i, format!("/lib/{p}"))).collect();
            let kept = keep_sorted(&tx, pattern, &sources, &moved).unwrap();
            let kept: Vec<_> = kept.into_iter().map(|(f, p)| (f.replace('\\', "/"), p)).collect();
            let stored = patterns(&tx).unwrap();
            for (f, p) in &kept {
                assert_eq!(stored.get(&(1, f.trim_start_matches("/lib/").to_string())), Some(p));
            }
            kept.into_iter().map(|(f, p)| format!("{f}: {p}")).collect::<Vec<_>>()
        };
        let dated = "{creator}/{date} - {title}";
        assert_eq!(keep(dated, &[(1, "New/Sanix/2025-11 - model a.zip")]), [format!("/lib/New/Sanix: {dated}")]);
        assert_eq!(keep("{creator:1}\\{creator}\\{title}", &[(1, "S/Sanix/model a.zip")]), ["/lib/S/Sanix: {creator:1}/{creator}/{title}"]);
        // Values a crawl would read wrongly: only the file name part is kept.
        assert_eq!(keep("{creator:1}/{date} {title}", &[(1, "S/2025-11 model a.zip")]), ["/lib/S: {date} {title}"]);
        assert_eq!(keep(dated, &[(2, "_unknown/2025-11 - model a.zip")]), ["/lib/_unknown: {date} - {title}"]);
        assert_eq!(keep(dated, &[(3, "A_ B/2025-11 - model a.zip")]), ["/lib/A_ B: {date} - {title}"]);
        // Nothing to keep: a pattern of its own, the root, the library's pattern, no file name in it.
        let none: [String; 0] = [];
        assert_eq!(keep("{creator} {title}", &[(1, "Dated/Sanix model a.zip"), (1, "Sanix model a.zip")]), none);
        assert_eq!(keep("{title}", &[(1, "New/model a.zip")]), none);
        assert_eq!(keep("{creator}/files", &[(1, "Sanix/files.zip")]), none);
    }

    #[test]
    fn a_folders_own_pattern_is_found_by_its_path() {
        let (_dir, conn) = library();
        let own = OwnPatterns::load(&conn).unwrap();
        assert_eq!(own.of("/lib/Dated"), Some("{date} - {title}"));
        assert_eq!(own.of("/lib"), Some("{title}"));
        assert_eq!((own.of("/lib/Dated/Deep"), own.of("/elsewhere")), (None, None));
    }

    #[test]
    fn a_pattern_can_be_tried_before_it_is_kept() {
        let (_dir, conn) = library();
        let all = tally(&conn, None, 3).unwrap();
        assert_eq!((all.checked, all.mismatched, all.missing), (5, 2, 1));
        let t = |folder, below, p| {
            let t = tally(&conn, Some((&target(folder, below), p)), 1).unwrap();
            (t.checked, t.mismatched, t.missing)
        };
        assert_eq!(t("Dated", false, "{title}"), (3, 1, 0));
        assert_eq!(t("Dated", true, "{date} - {title}"), (4, 2, 1));
        assert_eq!(t("Dated", false, ""), (3, 1, 0), "the library's pattern again");
        assert_eq!(t("", false, "{title}"), (2, 1, 0), "folders with a pattern keep it");
        assert_eq!(t("", true, "{title}"), (5, 2, 0));
        assert_eq!(t("", false, ""), (0, 0, 0));
        let one = tally(&conn, Some((&target("Dated", false), "{title}")), 1).unwrap().examples;
        assert_eq!(one, [Mismatch { path: "Dated/2025-11 - model b.zip".into(), expected: "model b".into() }]);
    }
}
