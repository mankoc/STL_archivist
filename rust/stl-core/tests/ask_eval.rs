//! The evaluation set of "Ask the library" (`docs/notes/ask-eval.jsonl`, phase 1 of
//! `docs/notes/TODO.md`) on its fixture library.
//!
//! `reference_plans_give_the_expected_results` (every `cargo test`) runs each question's
//! reference plan, so the set, the fixture and `stl_core::ask` stay in step.
//!
//! `ask_model` (ignored) sends each question to a model behind an OpenAI-compatible
//! `/chat/completions` (`llama-server`, OpenRouter, …) and scores its plans:
//!
//! ```text
//! STL_ASK_URL=http://127.0.0.1:8080/v1 STL_ASK_MODEL=qwen3-vl-4b [STL_ASK_KEY=…] [STL_ASK_SCHEMA=0] \
//!   cargo test -p stl-core --test ask_eval -- --ignored --nocapture
//! ```
//!
//! `STL_ASK_SCHEMA=0` leaves `response_format` out; `STL_ASK_ONLY=<n>,<n>` runs those lines.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use rusqlite::{Connection, params};
use serde_json::{Value, json};
use stl_core::ask::{self, Answer, Plan};

const MIB: i64 = 1 << 20;

/// `(title, creator, sculptor, collection, subcollection, category, release, year, month,
/// presupports, size MiB, warning, images, tags, scales, files, rating, printed, last printed)`.
type Row = (
    &'static str,
    Option<&'static str>,
    Option<&'static str>,
    Option<&'static str>,
    Option<&'static str>,
    Option<&'static str>,
    Option<&'static str>,
    Option<i64>,
    Option<i64>,
    Option<&'static str>,
    i64,
    Option<&'static str>,
    i64,
    &'static [&'static str],
    &'static [&'static str],
    &'static [&'static str],
    Option<i64>,
    i64,
    Option<&'static str>,
);

const SQ: Option<&str> = Some("Stalyn Quito");
const HF: Option<&str> = Some("Hexed Forge");
const EV: Option<&str> = Some("Élan Vital");
const MM: Option<&str> = Some("Mini Monsters");
const JF: Option<&str> = Some("Jorge Fuentes");
const AB: Option<&str> = Some("Ana Belén");
const NO_IMAGES: Option<&str> = Some("Archive without images");

#[rustfmt::skip]
const MODELS: &[Row] = &[
    ("Batman Bust", SQ, JF, Some("Gotham"), Some("Heroes"), Some("Bust"), Some("March 2024"), Some(2024), Some(3), Some("Lychee"), 120, None, 2, &[], &["1/10"], &["batman.stl", "batman.lys"], Some(5), 1, Some("2025-02-10")),
    ("Joker Bust", SQ, JF, Some("Gotham"), Some("Villains"), Some("Bust"), Some("March 2024"), Some(2024), Some(3), Some("No"), 90, None, 1, &[], &["1/10"], &["joker.stl"], None, 0, None),
    ("Batman Beyond", SQ, JF, Some("Gotham"), Some("Heroes"), Some("Miniature"), None, Some(2023), Some(11), Some("Presupported"), 40, NO_IMAGES, 0, &[], &["75 mm"], &["beyond_supported.stl"], None, 0, None),
    ("Bane", SQ, JF, Some("Gotham"), Some("Villains"), Some("Bust"), None, Some(2022), Some(6), Some("No"), 200, NO_IMAGES, 0, &[], &["1/10"], &["bane.stl"], None, 0, None),
    ("Red Dragon", HF, AB, Some("Dragon Age"), Some("Wyrms"), Some("Miniature"), Some("Halloween 2023"), Some(2023), Some(10), Some("Lychee"), 300, None, 3, &["dragon", "fantasy"], &["32 mm"], &["red_dragon.stl", "red_dragon.lys"], Some(4), 2, Some("2025-03-01")),
    ("Bone Dragon", HF, AB, Some("Dragon Age"), Some("Wyrms"), Some("Miniature"), Some("Halloween 2023"), Some(2023), Some(10), Some("No"), 250, None, 2, &["dragon", "undead", "fantasy"], &["32 mm"], &["bone_dragon.stl"], None, 0, None),
    ("Dragon Egg Nest", HF, None, Some("Dragon Age"), None, Some("Terrain"), None, Some(2024), Some(1), Some("No"), 15, NO_IMAGES, 0, &["dragon", "scenery"], &["32 mm"], &["nest.stl"], None, 0, None),
    ("Elf Ranger", EV, None, None, None, Some("Miniature"), None, Some(2024), Some(5), Some("Chitubox"), 25, None, 1, &["elf", "fantasy"], &["32 mm"], &["ranger.chitubox", "ranger.stl"], None, 0, None),
    ("Elf Queen", EV, None, None, None, Some("Bust"), None, Some(2025), Some(2), Some("Lychee"), 80, None, 2, &["elf", "fantasy"], &["75 mm"], &["queen.stl", "queen.lys"], Some(5), 0, None),
    ("Skeleton Knight", MM, None, None, None, Some("Miniature"), None, Some(2022), Some(10), Some("Presupported"), 10, None, 1, &["undead", "knight"], &["32 mm"], &["skeleton_supported.stl"], Some(3), 1, Some("2025-01-15")),
    ("Zombie Horde", MM, None, None, None, Some("Miniature"), None, Some(2022), Some(10), Some("No"), 60, Some("Nested archives"), 1, &["undead"], &["32 mm"], &["zombies.zip"], None, 0, None),
    ("Ruined Tower", MM, None, None, None, Some("Terrain"), None, Some(2021), None, Some("No"), 500, Some("Archive with low compression rate"), 1, &["scenery"], &[], &["tower.stl"], None, 0, None),
    ("Knight Errant", Some("Ann Arbor"), None, Some("Quito Classics"), None, Some("Miniature"), None, Some(2025), Some(7), Some("Lychee"), 30, None, 1, &["knight"], &["32 mm"], &["errant.stl", "errant.lys"], None, 0, None),
    ("Untitled Pack", None, None, None, None, None, None, None, None, None, 5, Some("Unreadable archive"), 0, &[], &[], &[], None, 0, None),
    ("Dark Knight Statue", SQ, JF, Some("Gotham"), Some("Heroes"), Some("Bust"), None, Some(2025), Some(1), Some("Lychee"), 150, None, 2, &["knight"], &["1/10"], &["statue.stl"], None, 0, None),
];

/// The fixture library's database, made by this version, in `dir`.
fn fixture(dir: &Path) -> PathBuf {
    let path = dir.join("models.db");
    stl_core::storage::migrate(&path, &Default::default()).unwrap();
    let conn = stl_core::storage::open(&path).unwrap();
    conn.execute("INSERT INTO libraries (uuid, name, root) VALUES ('u1', 'Minis', '/lib')", []).unwrap();
    let id_of = |table: &str, name: Option<&str>, parent: Option<i64>| -> Option<i64> {
        let name = name?;
        let (find, make) = match parent {
            Some(_) => (format!("SELECT id FROM {table} WHERE name = ?1 AND collection_id = ?2"), format!("INSERT INTO {table} (name, collection_id) VALUES (?1, ?2)")),
            None => (format!("SELECT id FROM {table} WHERE name = ?1 AND ?2 IS NULL"), format!("INSERT INTO {table} (name) VALUES (?1)")),
        };
        if let Ok(id) = conn.query_row(&find, params![name, parent], |r| r.get(0)) {
            return Some(id);
        }
        match parent {
            Some(p) => conn.execute(&make, params![name, p]).unwrap(),
            None => conn.execute(&make, params![name]).unwrap(),
        };
        Some(conn.last_insert_rowid())
    };
    for (i, m) in MODELS.iter().enumerate() {
        let id = i as i64 + 1;
        let (title, creator, sculptor, collection, subcollection, category, release, year, month, presupports, size, warning, images, tags, scales, files, rating, printed, last) = *m;
        let collection_id = id_of("collections", collection, None);
        let folder = creator.unwrap_or("Misc");
        conn.execute(
            "INSERT INTO models (id, title, creator, sculptor_id, collection_id, subcollection_id, category_id, release_id, \
             release_year, release_month, presupports, archive_size, warning, library_id, rel_path, rel_folder, archive_hash, \
             is_missing, to_print, rating, printed_count, last_printed, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, 1, ?14, ?15, ?16, 0, 0, ?17, ?18, ?19, '2025-01-01 00:00:00')",
            params![
                id, title, creator, id_of("sculptors", sculptor, None), collection_id,
                collection_id.and_then(|c| id_of("subcollections", subcollection, Some(c))), id_of("categories", category, None),
                id_of("releases", release, None), year, month, presupports, size * MIB, warning,
                format!("{folder}/{title}.zip"), folder, format!("h{id}"), rating, printed, last
            ],
        )
        .unwrap();
        for n in 0..images {
            conn.execute("INSERT INTO images (model_id, filename, position) VALUES (?1, ?2, ?3)", params![id, format!("{n}.jpg"), n]).unwrap();
        }
        for t in tags {
            let tag = id_of("tags", Some(t), None);
            conn.execute("INSERT INTO model_tags (model_id, tag_id) VALUES (?1, ?2)", params![id, tag]).unwrap();
        }
        for s in scales {
            let scale = id_of("scales", Some(s), None);
            conn.execute("INSERT INTO model_scales (model_id, scale_id) VALUES (?1, ?2)", params![id, scale]).unwrap();
        }
        for (n, f) in files.iter().enumerate() {
            conn.execute("INSERT INTO archive_files (model_id, name, size, crc) VALUES (?1, ?2, ?3, ?4)", params![id, f, (n as i64 + 1) * MIB, n as i64]).unwrap();
        }
    }
    path
}

struct Case {
    line: usize,
    question: String,
    kind: String,
    plan: Plan,
    expect: Value,
}

fn cases() -> Vec<Case> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/notes/ask-eval.jsonl");
    std::fs::read_to_string(&path)
        .unwrap()
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
        .map(|(i, l)| {
            let v: Value = serde_json::from_str(l).unwrap_or_else(|e| panic!("line {}: {e}", i + 1));
            let plan: Plan = serde_json::from_value(v["plan"].clone()).unwrap_or_else(|e| panic!("line {}: {e}", i + 1));
            Case { line: i + 1, question: v["q"].as_str().unwrap().into(), kind: v["kind"].as_str().unwrap().into(), plan, expect: v["expect"].clone() }
        })
        .collect()
}

fn kind_of(plan: &Plan) -> &'static str {
    match plan {
        Plan::Search { .. } => "search",
        Plan::Sql { .. } => "sql",
        Plan::Clarify { .. } => "clarify",
    }
}

/// A cell as text, numbers in one form (`5`, `5.0` and `"5"` alike).
fn cell(v: &Value) -> String {
    match v {
        Value::Number(n) => n.as_f64().map_or(n.to_string(), |f| format!("{}", (f * 1e6).round() / 1e6)),
        Value::String(s) => s.parse::<f64>().map_or(s.clone(), |f| format!("{}", (f * 1e6).round() / 1e6)),
        Value::Null => "NULL".into(),
        other => other.to_string(),
    }
}

/// Whether every cell of `expected` is among `actual`'s (extra columns allowed).
fn row_matches(expected: &[Value], actual: &[Value]) -> bool {
    let mut cells: Vec<String> = actual.iter().map(cell).collect();
    expected.iter().all(|e| match cells.iter().position(|c| *c == cell(e)) {
        Some(i) => {
            cells.remove(i);
            true
        }
        None => false,
    })
}

/// Whether `answer` is what `expect` says, or why not.
fn check(conn: &Connection, answer: &Answer, kind: &str, expect: &Value) -> Result<(), String> {
    match (kind, answer) {
        ("search", Answer::Models { ids }) => {
            let mut titles: Vec<String> = ids
                .iter()
                .map(|id| conn.query_row("SELECT title FROM models WHERE id = ?1", [id], |r| r.get(0)).unwrap())
                .collect();
            titles.sort();
            let mut want: Vec<String> = serde_json::from_value(expect["titles"].clone()).unwrap();
            want.sort();
            if titles == want { Ok(()) } else { Err(format!("models {titles:?}, expected {want:?}")) }
        }
        ("sql", Answer::Rows { rows, .. }) => {
            let want: Vec<Vec<Value>> = serde_json::from_value(expect["rows"].clone()).unwrap();
            let mode = expect["match"].as_str().unwrap_or("set");
            let ok = match mode {
                "ordered" => rows.len() == want.len() && want.iter().zip(rows).all(|(w, r)| row_matches(w, r)),
                "first" => rows.first().is_some_and(|r| row_matches(&want[0], r)),
                "contains" => want.iter().all(|w| rows.iter().any(|r| row_matches(w, r))),
                _ => rows.len() == want.len() && want.iter().all(|w| rows.iter().any(|r| row_matches(w, r))),
            };
            if ok { Ok(()) } else { Err(format!("rows {rows:?}, expected ({mode}) {want:?}")) }
        }
        ("clarify", Answer::Clarify { .. }) => Ok(()),
        (_, other) => Err(format!("a {} answer, expected {kind}", match other {
            Answer::Models { .. } => "search",
            Answer::Rows { .. } => "sql",
            Answer::Clarify { .. } => "clarify",
        })),
    }
}

#[test]
fn reference_plans_give_the_expected_results() {
    let dir = tempfile::tempdir().unwrap();
    let conn = ask::open_for_plans(&fixture(dir.path())).unwrap();
    let cases = cases();
    assert!((40..=60).contains(&cases.len()), "{} questions", cases.len());
    let mut failed = Vec::new();
    for c in &cases {
        assert_eq!(kind_of(&c.plan), c.kind, "line {}", c.line);
        let result = ask::run(&conn, &c.plan).and_then(|a| check(&conn, &a, &c.kind, &c.expect));
        if let Err(e) = result {
            failed.push(format!("line {} ({}): {e}", c.line, c.question));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

#[test]
fn misspelled_names_reach_the_library_s_spelling() {
    let dir = tempfile::tempdir().unwrap();
    let conn = ask::open_for_plans(&fixture(dir.path())).unwrap();
    let names = |q: &str| -> BTreeMap<&'static str, Vec<String>> { ask::candidate_names(&conn, q, 20).unwrap().into_iter().collect() };
    assert_eq!(names("batman models by stalin quito")["creator"], ["Stalyn Quito"]);
    assert_eq!(names("elf models by elan vital")["creator"], ["Élan Vital"]);
    assert_eq!(names("busts sculpted by jorge fuentes")["sculptor"], ["Jorge Fuentes"]);
    assert_eq!(names("gotham villains")["subcollection"], ["Villains"]);
    assert!(names("show me the quito ones").is_empty(), "a part of a name is not the name");
    assert!(names("what is new").is_empty());
}

/// One question to the model: the reply's text.
fn complete(url: &str, model: &str, key: Option<&str>, prompt: &str, schema: bool) -> Result<String, String> {
    let mut body = json!({"model": model, "temperature": 0, "messages": [{"role": "user", "content": prompt}]});
    if schema {
        body["response_format"] = json!({"type": "json_schema", "json_schema": {"name": "plan", "strict": true, "schema": ask::plan_schema()}});
    }
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(std::time::Duration::from_secs(300))).http_status_as_error(false).build().into();
    let mut req = agent.post(format!("{}/chat/completions", url.trim_end_matches('/')));
    if let Some(k) = key {
        req = req.header("Authorization", &format!("Bearer {k}"));
    }
    let mut resp = req.header("Content-Type", "application/json").send(body.to_string()).map_err(|e| e.to_string())?;
    let status = resp.status();
    let text = resp.body_mut().read_to_string().map_err(|e| e.to_string())?;
    let reply: Value = serde_json::from_str(&text).map_err(|e| format!("{e}: {text}"))?;
    if !status.is_success() {
        return Err(format!("{status}: {reply}"));
    }
    reply["choices"][0]["message"]["content"].as_str().map(str::to_string).ok_or_else(|| format!("no content: {reply}"))
}

#[test]
#[ignore = "needs a model: STL_ASK_URL and STL_ASK_MODEL"]
fn ask_model() {
    let url = std::env::var("STL_ASK_URL").expect("STL_ASK_URL");
    let model = std::env::var("STL_ASK_MODEL").expect("STL_ASK_MODEL");
    let key = std::env::var("STL_ASK_KEY").ok();
    let schema = std::env::var("STL_ASK_SCHEMA").map_or(true, |v| v != "0");
    let only: Option<Vec<usize>> = std::env::var("STL_ASK_ONLY").ok().map(|v| v.split(',').filter_map(|n| n.trim().parse().ok()).collect());
    let dir = tempfile::tempdir().unwrap();
    let conn = ask::open_for_plans(&fixture(dir.path())).unwrap();
    // kind → (questions, valid JSON, right kind, plan runs, right result)
    let mut score: BTreeMap<String, [usize; 5]> = BTreeMap::new();
    let mut seconds = 0.0;
    for c in cases().into_iter().filter(|c| only.as_ref().is_none_or(|o| o.contains(&c.line))) {
        let names = ask::candidate_names(&conn, &c.question, 20).unwrap();
        let start = Instant::now();
        let reply = complete(&url, &model, key.as_deref(), &ask::prompt(&c.question, &names), schema);
        seconds += start.elapsed().as_secs_f64();
        let s = score.entry(c.kind.clone()).or_default();
        s[0] += 1;
        let outcome = reply.and_then(|r| ask::parse_plan(&r).map_err(|e| format!("{e}: {r}"))).and_then(|plan| {
            s[1] += 1;
            if kind_of(&plan) != c.kind {
                return Err(format!("a {} plan: {plan:?}", kind_of(&plan)));
            }
            s[2] += 1;
            let answer = ask::run(&conn, &plan).map_err(|e| format!("{e}: {plan:?}"))?;
            s[3] += 1;
            check(&conn, &answer, &c.kind, &c.expect).map_err(|e| format!("{e}: {plan:?}"))?;
            s[4] += 1;
            Ok(())
        });
        match outcome {
            Ok(()) => println!("ok   {:>2} {}", c.line, c.question),
            Err(e) => println!("FAIL {:>2} {}\n       {e}", c.line, c.question),
        }
    }
    println!("\n{model} (json_schema: {schema}), {seconds:.0} s in all");
    println!("kind     questions  valid JSON  right kind  runs  right result");
    for (kind, s) in &score {
        println!("{kind:<8} {:>9} {:>11} {:>11} {:>5} {:>13}  ({:.0} %)", s[0], s[1], s[2], s[3], s[4], 100.0 * s[4] as f64 / s[0].max(1) as f64);
    }
}
