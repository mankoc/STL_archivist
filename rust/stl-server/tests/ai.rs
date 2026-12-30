//! The AI tagger against a stand-in OpenAI-compatible server (`ai.url`): the
//! suggestion job, saving a reviewed suggestion, and the batch job.

use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use crate::common::{TestLib, call, empty_library, library_with};
use serde_json::{Value, json};
use stl_server::accounts::Role;

fn png() -> Vec<u8> {
    let img = image::RgbImage::from_pixel(40, 30, image::Rgb([200, 0, 0]));
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn write_zip(path: &Path, members: &[(&str, &[u8])]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, data) in members {
        z.start_file(*name, opts).unwrap();
        z.write_all(data).unwrap();
    }
    z.finish().unwrap();
}

/// The requests the stand-in received.
type Seen = Arc<Mutex<Vec<Value>>>;

async fn completions(State(seen): State<Seen>, Json(body): Json<Value>) -> Json<Value> {
    let prompt = body["messages"][0]["content"].as_array().unwrap().last().unwrap()["text"].as_str().unwrap().to_string();
    seen.lock().unwrap().push(body);
    let reply = if prompt.contains("metadata problems") {
        "Scale | 280 mm is not a miniature scale | 28 mm\nTitle | matches | Dragon 280mm\nNONE"
    } else if prompt.contains("Write ONE path pattern") {
        "Pattern: `{creator}/{title}`"
    } else if prompt.contains("Output ONLY these 12 lines") {
        "TITLE: Red Dragon
CREATOR: studio
DATE: 2024-3
SCULPTOR: n/a
CATEGORY: Monster
SCALE: 75mm
TAGS: dragon, dragon with wings"
    } else if prompt.contains("EXACT format") {
        "TITLE: The Dark Knight\nCREATOR: n/a\nSCULPTOR: Alice\nCOLLECTION: comics\nSUBCOLLECTION: DC\nSCALE: 54mm\nSOURCE: Patreon\nYEAR: 2023\nDESCRIPTION: A caped hero."
    } else {
        "Batman, batman with cape, DC Comics"
    };
    Json(json!({"choices": [{"message": {"role": "assistant", "content": reply}}]}))
}

/// Start the stand-in on a free port; returns its URL.
async fn fake_model(seen: Seen) -> String {
    let app = axum::Router::new().route("/v1/chat/completions", axum::routing::post(completions)).with_state(seen);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}

async fn wait(lib: &TestLib, token: &str, id: u64) -> Value {
    for _ in 0..300 {
        let v = call(&lib.state, "GET", &format!("/api/jobs/{id}"), Some(token), None).await.json();
        if !matches!(v["job"]["state"].as_str(), Some("queued" | "running")) {
            return v;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("job {id} did not finish");
}

async fn run(lib: &TestLib, token: &str, body: Value) -> Value {
    let r = call(&lib.state, "POST", "/api/jobs", Some(token), Some(body)).await;
    assert_eq!(r.status, StatusCode::ACCEPTED, "{:?}", r.json());
    let v = wait(lib, token, r.json()["id"].as_u64().unwrap()).await;
    assert_eq!(v["job"]["state"], "done", "{v}");
    v
}

fn scalar<T: rusqlite::types::FromSql>(lib: &TestLib, sql: &str) -> T {
    lib.state.db.with(|c| c.query_row(sql, [], |r| r.get(0))).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn suggest_commit_and_batch() {
    let seen: Seen = Arc::default();
    let url = fake_model(Arc::clone(&seen)).await;
    let lib = library_with(|c| c.ai.url = Some(url.clone()));
    let ed = lib.user("ed", Role::Editor);
    let root = lib.dir.path().join("archives");
    write_zip(&root.join("Studio").join("Dragon.zip"), &[("dragon 32mm.stl", b"solid d\nendsolid\n"), ("render.png", &png())]);
    write_zip(&root.join("Studio").join("Knight.zip"), &[("knight.stl", b"solid k\nendsolid\n")]);
    run(&lib, &ed, json!({"kind": "crawl", "folder": root.to_string_lossy(), "pattern": "{sculptor}/{title}"})).await;
    let dragon: i64 = scalar(&lib, "SELECT id FROM models WHERE title = 'Dragon'");

    let status = call(&lib.state, "GET", "/api/ai/status", Some(&ed), None).await.json();
    assert_eq!(status["available"], true, "{status}");

    // A suggestion: nothing is saved yet.
    let v = run(&lib, &ed, json!({"kind": "ai_suggest", "id": dragon})).await;
    let s = &v["result"];
    assert_eq!(s["type"], "ai_suggestion", "{v}");
    assert_eq!(s["tags"], json!(["Batman", "cape", "DC Comics"]));
    assert_eq!(s["fields"]["title"], "The Dark Knight");
    assert_eq!(s["fields"]["source"], "patreon");
    assert_eq!(s["fields"]["year"], 2023);
    assert!(s["fields"].get("collection").is_none(), "{s}");
    assert_eq!(s["fields"]["scale"], "32 mm", "scales come from the text, not the model's guess");
    assert_eq!(s["image_ids"].as_array().unwrap().len(), 1);
    {
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2, "a tags request and a metadata request");
        let content = seen[0]["messages"][0]["content"].as_array().unwrap();
        assert!(content[0]["image_url"]["url"].as_str().unwrap().starts_with("data:image/jpeg;base64,"));
        let prompt = content.last().unwrap()["text"].as_str().unwrap();
        assert!(prompt.contains("- Sculptor: Studio") && prompt.contains("dragon 32mm.stl"), "{prompt}");
        assert_eq!(seen[0]["temperature"], 0.2);
    }
    assert_eq!(scalar::<String>(&lib, &format!("SELECT title FROM models WHERE id = {dragon}")), "Dragon");

    // Saving the reviewed suggestion: empty fields only, tags merged.
    let mut fields = s["fields"].clone();
    fields["description"] = json!("Edited by hand.");
    let body = json!({"fields": fields, "tags": ["Batman", " cape ", ""]});
    let r = call(&lib.state, "POST", &format!("/api/ai/commit/{dragon}"), Some(&ed), Some(body.clone())).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.json());
    assert_eq!(scalar::<String>(&lib, &format!("SELECT title FROM models WHERE id = {dragon}")), "Dragon", "kept");
    assert_eq!(scalar::<String>(&lib, &format!("SELECT description FROM models WHERE id = {dragon}")), "Edited by hand.");
    let tags: i64 = scalar(&lib, &format!("SELECT count(*) FROM model_tags WHERE model_id = {dragon}"));
    assert_eq!(tags, 2);
    let mut over = body.clone();
    over["overwrite"] = json!(true);
    call(&lib.state, "POST", &format!("/api/ai/commit/{dragon}"), Some(&ed), Some(over)).await;
    assert_eq!(scalar::<String>(&lib, &format!("SELECT title FROM models WHERE id = {dragon}")), "The Dark Knight");
    let r = call(&lib.state, "POST", "/api/ai/commit/9999", Some(&ed), Some(body.clone())).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    let viewer = lib.user("vi", Role::Viewer);
    let r = call(&lib.state, "POST", &format!("/api/ai/commit/{dragon}"), Some(&viewer), Some(body)).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);

    // The batch job saves every model.
    let knight: i64 = scalar(&lib, "SELECT id FROM models WHERE title = 'Knight'");
    let v = run(&lib, &ed, json!({"kind": "ai_tag", "ids": [dragon, knight], "max_tags": 2})).await;
    assert_eq!(v["job"]["message"], "saved 2 of 2 model(s)");
    let sculptor: String = scalar(&lib, &format!("SELECT s.name FROM models m JOIN sculptors s ON s.id = m.sculptor_id WHERE m.id = {knight}"));
    assert_eq!(sculptor, "Studio", "filled fields are kept");
    let collections: i64 = scalar(&lib, &format!("SELECT count(collection_id) FROM models WHERE id IN ({dragon}, {knight})"));
    assert_eq!(collections, 0, "the tagger fills collections only when asked");

    // Asked for collections: the prompt has the two lines, the suggestion and the batch carry them.
    seen.lock().unwrap().clear();
    let v = run(&lib, &ed, json!({"kind": "ai_suggest", "id": dragon, "collections": true})).await;
    assert_eq!((v["result"]["fields"]["collection"].as_str(), v["result"]["fields"]["subcollection"].as_str()), (Some("comics"), Some("DC")), "{v}");
    {
        let seen = seen.lock().unwrap();
        let prompt = seen[1]["messages"][0]["content"].as_array().unwrap().last().unwrap()["text"].as_str().unwrap();
        assert!(prompt.contains("SUBCOLLECTION: <") && prompt.ends_with("Output ONLY these 9 lines."), "{prompt}");
        assert!(prompt.contains("Tags seen in the images: Batman, cape, DC Comics.") && prompt.contains("- Title: The Dark Knight"), "the image tags and the catalogued metadata: {prompt}");
    }
    let v = run(&lib, &ed, json!({"kind": "ai_tag", "ids": [dragon, knight], "collections": true})).await;
    assert_eq!(v["job"]["message"], "saved 2 of 2 model(s)");
    let saved: String = scalar(
        &lib,
        &format!("SELECT c.name || '/' || s.name FROM models m JOIN collections c ON c.id = m.collection_id JOIN subcollections s ON s.id = m.subcollection_id WHERE m.id = {knight}"),
    );
    assert_eq!(saved, "comics/DC");
    // A kept collection gets no subcollection meant for another one.
    let other = json!({"fields": {"collection": "Marvel", "subcollection": "X-Men"}, "tags": []});
    call(&lib.state, "POST", &format!("/api/ai/commit/{knight}"), Some(&ed), Some(other)).await;
    let kept: String = scalar(&lib, &format!("SELECT s.name FROM models m JOIN subcollections s ON s.id = m.subcollection_id WHERE m.id = {knight}"));
    assert_eq!(kept, "DC");
    assert_eq!(scalar::<i64>(&lib, "SELECT count(*) FROM subcollections WHERE name = 'X-Men'"), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn ai_data_infers_editor_fields() {
    let seen: Seen = Arc::default();
    let url = fake_model(Arc::clone(&seen)).await;
    let lib = library_with(|c| c.ai.url = Some(url.clone()));
    let ed = lib.user("ed", Role::Editor);
    let root = lib.dir.path().join("archives");
    write_zip(&root.join("Studio").join("Dragon.zip"), &[("dragon 32mm.stl", b"solid d
endsolid
"), ("render.png", &png())]);
    run(&lib, &ed, json!({"kind": "crawl", "folder": root.to_string_lossy(), "pattern": "{creator}/{title}"})).await;
    let dragon: i64 = scalar(&lib, "SELECT id FROM models WHERE title = 'Dragon'");

    let v = run(&lib, &ed, json!({"kind": "ai_fields", "id": dragon})).await;
    let f = &v["result"];
    assert_eq!(f["type"], "ai_fields", "{v}");
    assert_eq!(f["title"], "Red Dragon");
    assert_eq!(f["creator"], "Studio", "snapped to the library's spelling");
    assert_eq!(f["date"], "2024-03");
    assert_eq!(f["sculptor"], "");
    assert_eq!(f["category"], "Monster");
    assert_eq!(f["scales"], json!(["32 mm"]), "scales come from the text");
    assert_eq!(f["tags"], json!(["dragon", "wings"]));
    let prompt = seen.lock().unwrap()[0]["messages"][0]["content"].as_array().unwrap().last().unwrap()["text"].as_str().unwrap().to_string();
    assert!(prompt.contains("- CREATOR: Studio
"), "the library's names are offered: {prompt}");
    assert_eq!(scalar::<String>(&lib, &format!("SELECT title FROM models WHERE id = {dragon}")), "Dragon", "nothing saved");
}

#[tokio::test(flavor = "multi_thread")]
async fn ai_infers_a_path_pattern() {
    let seen: Seen = Arc::default();
    let url = fake_model(Arc::clone(&seen)).await;
    let lib = library_with(|c| c.ai.url = Some(url.clone()));
    let ed = lib.user("ed", Role::Editor);
    let root = lib.dir.path().join("archives");
    write_zip(&root.join("Studio").join("Dragon.zip"), &[("dragon.stl", b"solid d\nendsolid\n")]);
    write_zip(&root.join("Other").join("Knight.zip"), &[("knight.stl", b"solid k\nendsolid\n")]);

    let v = run(&lib, &ed, json!({"kind": "ai_pattern", "folder": root.to_string_lossy()})).await;
    let p = &v["result"];
    assert_eq!(p["type"], "ai_pattern", "{v}");
    assert_eq!(p["pattern"], "{creator}/{title}");
    assert_eq!((p["fits"].as_u64(), p["sampled"].as_u64()), (Some(2), Some(2)));
    assert_eq!(p["samples"][0]["path"], "Other/Knight.zip");
    assert_eq!(p["samples"][0]["fields"][0], json!({"field": "creator", "value": "Other"}));
    let prompt = seen.lock().unwrap()[0]["messages"][0]["content"].as_array().unwrap().last().unwrap()["text"].as_str().unwrap().to_string();
    assert!(prompt.contains("- Studio/Dragon.zip"), "{prompt}");

    // A folder outside the library's roots is refused for editors.
    let r = call(&lib.state, "POST", "/api/jobs", Some(&ed), Some(json!({"kind": "ai_pattern", "folder": std::env::temp_dir().to_string_lossy()}))).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{:?}", r.json());
}

#[tokio::test(flavor = "multi_thread")]
async fn ai_checks_metadata() {
    let seen: Seen = Arc::default();
    let url = fake_model(Arc::clone(&seen)).await;
    let lib = library_with(|c| c.ai.url = Some(url.clone()));
    let ed = lib.user("ed", Role::Editor);
    let root = lib.dir.path().join("archives");
    write_zip(&root.join("Studio").join("Dragon 280mm.zip"), &[("dragon.stl", b"solid d\nendsolid\n")]);
    run(&lib, &ed, json!({"kind": "crawl", "folder": root.to_string_lossy(), "pattern": "{creator}/{title}"})).await;
    let dragon: i64 = scalar(&lib, "SELECT id FROM models");

    let v = run(&lib, &ed, json!({"kind": "ai_check", "ids": [dragon]})).await;
    assert_eq!(v["result"]["type"], "ai_issues", "{v}");
    let rows = v["result"]["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "a suggestion equal to the value is dropped: {v}");
    assert_eq!(rows[0]["model_id"], dragon);
    assert_eq!((rows[0]["field"].as_str(), rows[0]["value"].as_str(), rows[0]["suggestion"].as_str()), (Some("Scale"), Some("280 mm"), Some("28 mm")));
    let prompt = seen.lock().unwrap()[0]["messages"][0]["content"].as_array().unwrap().last().unwrap()["text"].as_str().unwrap().to_string();
    assert!(prompt.contains("- Scale: 280 mm"), "{prompt}");
    let r = call(&lib.state, "POST", "/api/jobs", Some(&ed), Some(json!({"kind": "ai_check", "ids": []}))).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
}

#[tokio::test(flavor = "multi_thread")]
async fn ai_fill_saves_inferred_fields_and_patterns_come_from_models() {
    let seen: Seen = Arc::default();
    let url = fake_model(Arc::clone(&seen)).await;
    let lib = library_with(|c| c.ai.url = Some(url.clone()));
    let ed = lib.user("ed", Role::Editor);
    let root = lib.dir.path().join("archives");
    write_zip(&root.join("Studio").join("Dragon 32mm.zip"), &[("dragon.stl", b"solid d\nendsolid\n")]);
    run(&lib, &ed, json!({"kind": "crawl", "folder": root.to_string_lossy(), "pattern": "{creator}/{title}"})).await;
    let dragon: i64 = scalar(&lib, "SELECT id FROM models");

    // Empty fields only: the title stays, the category and date are filled, tags added.
    let v = run(&lib, &ed, json!({"kind": "ai_fill", "ids": [dragon]})).await;
    assert_eq!(v["job"]["message"], "filled 1 of 1 model(s)", "{v}");
    assert_eq!(scalar::<String>(&lib, "SELECT title FROM models"), "Dragon 32mm");
    assert_eq!(scalar::<i64>(&lib, "SELECT release_year FROM models"), 2024);
    assert_eq!(scalar::<String>(&lib, "SELECT categories.name FROM models JOIN categories ON categories.id = models.category_id"), "Monster");
    assert_eq!(scalar::<i64>(&lib, "SELECT count(*) FROM model_tags"), 2);
    // With overwrite the title is replaced too.
    run(&lib, &ed, json!({"kind": "ai_fill", "ids": [dragon], "overwrite": true})).await;
    assert_eq!(scalar::<String>(&lib, "SELECT title FROM models"), "Red Dragon");

    // A pattern from the models' own paths.
    let v = run(&lib, &ed, json!({"kind": "ai_pattern", "ids": [dragon]})).await;
    assert_eq!(v["result"]["pattern"], "{creator}/{title}", "{v}");
    assert_eq!(v["result"]["samples"][0]["path"], "Studio/Dragon 32mm.zip");
    let r = call(&lib.state, "POST", "/api/jobs", Some(&ed), Some(json!({"kind": "ai_pattern"}))).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "a folder or ids");
}

#[tokio::test(flavor = "multi_thread")]
async fn unavailable_without_a_model() {
    let lib = empty_library();
    let ed = lib.user("ed", Role::Editor);
    let status = call(&lib.state, "GET", "/api/ai/status", Some(&ed), None).await.json();
    assert_eq!(status["available"], false);
    assert!(status["detail"].as_str().unwrap().contains("llama-server"), "{status}");
    let r = call(&lib.state, "POST", "/api/jobs", Some(&ed), Some(json!({"kind": "ai_tag", "ids": []}))).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
}

/// `ai_provider: openrouter`: the key is write-only, and requests name the
/// model and carry the key.
#[tokio::test(flavor = "multi_thread")]
async fn openrouter_provider() {
    let seen: Seen = Arc::default();
    let auth: Arc<Mutex<Vec<String>>> = Arc::default();
    let url = fake_model(Arc::clone(&seen)).await;
    // A proxy in front of the stand-in that records the Authorization header.
    let proxy = {
        let (auth, url) = (Arc::clone(&auth), url.clone());
        let app = axum::Router::new().route(
            "/v1/chat/completions",
            axum::routing::post(move |headers: axum::http::HeaderMap, body: String| async move {
                auth.lock().unwrap().push(headers.get("authorization").map(|v| v.to_str().unwrap().to_string()).unwrap_or_default());
                let reply = tokio::task::spawn_blocking(move || {
                    ureq::post(&format!("{url}/v1/chat/completions")).content_type("application/json").send(body).unwrap().body_mut().read_to_string().unwrap()
                });
                reply.await.unwrap()
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let proxy = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        proxy
    };
    let lib = library_with(|c| c.ai.openrouter_url = Some(proxy.clone()));
    let admin = lib.user("ad", Role::Admin);
    let ed = lib.user("ed", Role::Editor);
    let root = lib.dir.path().join("archives");
    write_zip(&root.join("Studio").join("Dragon.zip"), &[("dragon.stl", b"solid d\nendsolid\n"), ("render.png", &png())]);
    run(&lib, &ed, json!({"kind": "crawl", "folder": root.to_string_lossy(), "pattern": "{sculptor}/{title}"})).await;
    let dragon: i64 = scalar(&lib, "SELECT id FROM models WHERE title = 'Dragon'");

    let mut settings = call(&lib.state, "GET", "/api/settings/library", Some(&admin), None).await.json();
    assert_eq!(settings["ai_provider"], "local");
    settings["ai_provider"] = json!("cloud");
    let r = call(&lib.state, "PATCH", "/api/settings/library", Some(&admin), Some(settings.clone())).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    settings["ai_provider"] = json!("openrouter");
    settings["openrouter_model"] = json!("vendor/vision:free");
    let r = call(&lib.state, "PATCH", "/api/settings/library", Some(&admin), Some(settings)).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.json());

    let status = call(&lib.state, "GET", "/api/ai/status", Some(&ed), None).await.json();
    assert_eq!(status["available"], false, "no key yet: {status}");
    assert_eq!(status["model"], "vendor/vision:free");
    assert_eq!(call(&lib.state, "GET", "/api/ai/openrouter", Some(&ed), None).await.json(), json!({"key_set": false}));
    let r = call(&lib.state, "PUT", "/api/ai/openrouter", Some(&ed), Some(json!({"key": "sk-or-1"}))).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    let r = call(&lib.state, "PUT", "/api/ai/openrouter", Some(&admin), Some(json!({"key": "has space"}))).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    let r = call(&lib.state, "PUT", "/api/ai/openrouter", Some(&admin), Some(json!({"key": " sk-or-1 "}))).await;
    assert_eq!(r.json(), json!({"key_set": true}));
    assert_eq!(call(&lib.state, "GET", "/api/ai/status", Some(&ed), None).await.json()["available"], true);

    let v = run(&lib, &ed, json!({"kind": "ai_suggest", "id": dragon})).await;
    assert_eq!(v["result"]["tags"], json!(["Batman", "cape", "DC Comics"]), "{v}");
    assert_eq!(seen.lock().unwrap()[0]["model"], "vendor/vision:free");
    assert_eq!(auth.lock().unwrap().as_slice(), ["Bearer sk-or-1", "Bearer sk-or-1"]);

    let r = call(&lib.state, "PUT", "/api/ai/openrouter", Some(&admin), Some(json!({"key": ""}))).await;
    assert_eq!(r.json(), json!({"key_set": false}));
}

/// How many questions a stand-in had to answer at the same time.
#[derive(Default)]
struct Load {
    /// Being answered now, when each came.
    at: Vec<usize>,
    now: usize,
    /// The answers wait for each other until this many are there at once (or 5 s; not the first one's).
    together: usize,
    /// From this question on: rate limited.
    limit: Option<usize>,
}

/// With `ai_at_once` above 1 a job asks about several models at the same time, but about the first
/// one alone. Every answer is saved, and a rate limit ends the job with what was saved until then.
#[tokio::test(flavor = "multi_thread")]
async fn several_questions_at_once() {
    let load: Arc<Mutex<Load>> = Arc::default();
    async fn answer(State(load): State<Arc<Mutex<Load>>>, Json(body): Json<Value>) -> (StatusCode, Json<Value>) {
        let n = {
            let mut load = load.lock().unwrap();
            load.now += 1;
            let now = load.now;
            load.at.push(now);
            load.at.len()
        };
        let there = |l: &Load| n == 1 || l.at.iter().any(|&now| now >= l.together);
        for _ in 0..500 {
            if there(&load.lock().unwrap()) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let limited = {
            let mut load = load.lock().unwrap();
            load.now -= 1;
            load.limit.is_some_and(|l| n >= l)
        };
        if limited {
            return (StatusCode::TOO_MANY_REQUESTS, Json(json!({"error": {"message": "slow down", "code": 429}})));
        }
        let prompt = body["messages"][0]["content"].as_array().unwrap().last().unwrap()["text"].as_str().unwrap().to_string();
        let reply = if prompt.contains("metadata problems") { "Title | too short | Longer" } else { "dragon, wings" };
        (StatusCode::OK, Json(json!({"choices": [{"message": {"role": "assistant", "content": reply}}]})))
    }
    let url = {
        let app = axum::Router::new().route("/v1/chat/completions", axum::routing::post(answer)).with_state(Arc::clone(&load));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        url
    };
    let lib = library_with(|c| c.ai.url = Some(url.clone()));
    let ed = lib.user("ed", Role::Editor);
    let root = lib.dir.path().join("archives");
    for name in ["A", "B", "C", "D", "E", "F", "G"] {
        write_zip(&root.join("Studio").join(format!("{name}.zip")), &[(&format!("{name}.stl"), b"solid a\nendsolid\n")]);
    }
    run(&lib, &ed, json!({"kind": "crawl", "folder": root.to_string_lossy(), "pattern": "{sculptor}/{title}"})).await;
    let ids: Vec<i64> = lib.state.db.with(|c| c.prepare("SELECT id FROM models ORDER BY id DESC")?.query_map([], |r| r.get(0))?.collect()).unwrap();
    let ask_at_once = |n: usize| {
        std::fs::write(lib.dir.path().join("settings.json"), json!({"ai_at_once": n}).to_string()).unwrap();
        *load.lock().unwrap() = Load { together: n, ..Load::default() };
    };

    // The problems found are listed in the order asked for, whichever answer came first.
    let mut listed = Vec::new();
    for (n, at_most) in [(1, vec![1; 7]), (3, vec![1, 1, 2, 3])] {
        ask_at_once(n);
        let v = run(&lib, &ed, json!({"kind": "ai_check", "ids": ids})).await;
        assert_eq!(v["job"]["message"], "7 problem(s) in 7 of 7 model(s)");
        let of: Vec<i64> = v["result"]["rows"].as_array().unwrap().iter().map(|r| r["model_id"].as_i64().unwrap()).collect();
        assert_eq!(of, ids);
        let at = std::mem::take(&mut load.lock().unwrap().at);
        assert_eq!((at.len(), &at[..at_most.len()], at.iter().max()), (7, &at_most[..], Some(&n)), "the first alone, then {n} at once");
        listed.push(v["result"].clone());
    }
    assert_eq!(listed[0], listed[1]);

    ask_at_once(4);
    let v = run(&lib, &ed, json!({"kind": "ai_fill", "ids": ids})).await;
    assert_eq!(v["job"]["message"], "filled 0 of 7 model(s)", "nothing usable was said: {v}");
    let v = run(&lib, &ed, json!({"kind": "ai_tag", "ids": ids})).await;
    assert_eq!(v["job"]["message"], "saved 7 of 7 model(s)");
    assert_eq!(scalar::<i64>(&lib, "SELECT count(*) FROM model_tags"), 14, "two tags for each");

    // Two questions about each model: the limit comes in the middle.
    lib.state.db.with(|c| c.execute("DELETE FROM model_tags", [])).unwrap();
    ask_at_once(3);
    load.lock().unwrap().limit = Some(8);
    let r = call(&lib.state, "POST", "/api/jobs", Some(&ed), Some(json!({"kind": "ai_tag", "ids": ids}))).await;
    let v = wait(&lib, &ed, r.json()["id"].as_u64().unwrap()).await;
    assert_eq!(v["job"]["state"], "failed", "{v}");
    let saved = scalar::<i64>(&lib, "SELECT count(DISTINCT model_id) FROM model_tags");
    assert!((1..7).contains(&saved), "{saved}");
    let message = v["job"]["message"].as_str().unwrap();
    assert!(message.starts_with("Rate limit reached") && message.ends_with(&format!("(saved {saved} of 7 model(s))")), "{message}");
    let limited = v["log"].as_array().unwrap().iter().filter(|l| l.as_str().unwrap().starts_with("Error: ")).count();
    assert_eq!(limited, 1, "said once: {}", v["log"]);
    assert!(load.lock().unwrap().at.len() < 14, "no more is asked");
}

/// A rate limit ends the batch at once, with an `Error:` line in its log.
#[tokio::test(flavor = "multi_thread")]
async fn rate_limit_stops_the_batch() {
    let hits: Arc<Mutex<usize>> = Arc::default();
    let limited = {
        let hits = Arc::clone(&hits);
        let app = axum::Router::new().route(
            "/v1/chat/completions",
            // It reads the request: a connection closed on unread data can lose the answer.
            axum::routing::post(move |_body: String| async move {
                *hits.lock().unwrap() += 1;
                let body = json!({"error": {"message": "Provider returned error", "code": 429, "metadata": {"raw": "m is rate-limited upstream"}}});
                (StatusCode::TOO_MANY_REQUESTS, Json(body))
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        url
    };
    let lib = library_with(|c| c.ai.openrouter_url = Some(limited.clone()));
    std::fs::write(lib.dir.path().join("settings.json"), r#"{"ai_provider": "openrouter"}"#).unwrap();
    let admin = lib.user("ad", Role::Admin);
    call(&lib.state, "PUT", "/api/ai/openrouter", Some(&admin), Some(json!({"key": "sk-or-1"}))).await;
    let root = lib.dir.path().join("archives");
    write_zip(&root.join("Studio").join("A.zip"), &[("a.stl", b"solid a\nendsolid\n")]);
    write_zip(&root.join("Studio").join("B.zip"), &[("b.stl", b"solid b\nendsolid\n")]);
    run(&lib, &admin, json!({"kind": "crawl", "folder": root.to_string_lossy(), "pattern": "{sculptor}/{title}"})).await;
    let a: i64 = scalar(&lib, "SELECT id FROM models WHERE title = 'A'");
    let b: i64 = scalar(&lib, "SELECT id FROM models WHERE title = 'B'");

    let r = call(&lib.state, "POST", "/api/jobs", Some(&admin), Some(json!({"kind": "ai_tag", "ids": [a, b]}))).await;
    let v = wait(&lib, &admin, r.json()["id"].as_u64().unwrap()).await;
    assert_eq!(v["job"]["state"], "failed", "{v}");
    assert!(v["job"]["message"].as_str().unwrap().starts_with("Rate limit reached"), "{v}");
    let log: Vec<&str> = v["log"].as_array().unwrap().iter().map(|l| l.as_str().unwrap()).collect();
    assert!(log.iter().any(|l| l.starts_with("Error: Rate limit reached") && l.contains("rate-limited upstream")), "{log:?}");
    assert_eq!(*hits.lock().unwrap(), 1, "nothing is asked after the limit");
}

/// `ai_provider: openai`: an OpenAI-compatible endpoint (Gemini's by default)
/// whose address and key only administrators set; requests go to
/// `<url>/chat/completions` with the key and the model, without OpenRouter's fields.
#[tokio::test(flavor = "multi_thread")]
async fn openai_compatible_endpoint() {
    let seen: Seen = Arc::default();
    let auth: Arc<Mutex<Vec<String>>> = Arc::default();
    let url = fake_model(Arc::clone(&seen)).await;
    // The endpoint lives below a path, as Gemini's does (`…/v1beta/openai`).
    let endpoint = {
        let (auth, url) = (Arc::clone(&auth), url.clone());
        let app = axum::Router::new().route(
            "/compat/chat/completions",
            axum::routing::post(move |headers: axum::http::HeaderMap, body: String| async move {
                auth.lock().unwrap().push(headers.get("authorization").map(|v| v.to_str().unwrap().to_string()).unwrap_or_default());
                let reply = tokio::task::spawn_blocking(move || {
                    ureq::post(&format!("{url}/v1/chat/completions")).content_type("application/json").send(body).unwrap().body_mut().read_to_string().unwrap()
                });
                reply.await.unwrap()
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}/compat", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        base
    };
    let lib = empty_library();
    let admin = lib.user("ad", Role::Admin);
    let ed = lib.user("ed", Role::Editor);
    let root = lib.dir.path().join("archives");
    write_zip(&root.join("Studio").join("Dragon.zip"), &[("dragon.stl", b"solid d\nendsolid\n"), ("render.png", &png())]);
    run(&lib, &ed, json!({"kind": "crawl", "folder": root.to_string_lossy(), "pattern": "{sculptor}/{title}"})).await;
    let dragon: i64 = scalar(&lib, "SELECT id FROM models WHERE title = 'Dragon'");

    let mut settings = call(&lib.state, "GET", "/api/settings/library", Some(&admin), None).await.json();
    assert_eq!(settings["openai_model"], "gemini-flash-lite-latest");
    settings["ai_provider"] = json!("openai");
    settings["openai_model"] = json!("bad model");
    let r = call(&lib.state, "PATCH", "/api/settings/library", Some(&admin), Some(settings.clone())).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    settings["openai_model"] = json!("vision-lite");
    let r = call(&lib.state, "PATCH", "/api/settings/library", Some(&admin), Some(settings)).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.json());

    let state = call(&lib.state, "GET", "/api/ai/openai", Some(&ed), None).await.json();
    assert_eq!(state, json!({"url": "https://generativelanguage.googleapis.com/v1beta/openai", "key_set": false}));
    let status = call(&lib.state, "GET", "/api/ai/status", Some(&ed), None).await.json();
    assert_eq!((status["available"].clone(), status["model"].clone()), (json!(false), json!("vision-lite")), "no key yet: {status}");
    let r = call(&lib.state, "PUT", "/api/ai/openai", Some(&ed), Some(json!({"url": endpoint, "key": "k"}))).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "editors cannot redirect the key");
    for bad in [json!({"url": "ftp://x"}), json!({"url": "https://"}), json!({"url": "", "key": "has space"}), json!({"url": "", "model": "m"})] {
        let r = call(&lib.state, "PUT", "/api/ai/openai", Some(&admin), Some(bad.clone())).await;
        assert!(r.status.is_client_error(), "{bad}");
    }
    let r = call(&lib.state, "PUT", "/api/ai/openai", Some(&admin), Some(json!({"url": format!("{endpoint}/"), "key": " sk-1 "}))).await;
    assert_eq!(r.json(), json!({"url": endpoint, "key_set": true}));
    // Another path on the same server keeps the key; another server, port or scheme does not get it.
    let put = |body| call(&lib.state, "PUT", "/api/ai/openai", Some(&admin), Some(body));
    assert_eq!(put(json!({"url": format!("{endpoint}/v2")})).await.json()["key_set"], true);
    let host = endpoint.strip_prefix("http://").unwrap();
    let elsewhere = [
        "http://127.0.0.1:9/compat".to_string(),
        format!("https://{host}"),
        format!("http://{}@evil.example/", host.split('/').next().unwrap()),
        String::new(),
    ];
    for url in elsewhere {
        assert_eq!(put(json!({"url": endpoint, "key": "sk-1"})).await.json()["key_set"], true);
        assert_eq!(put(json!({"url": url})).await.json()["key_set"], false, "{url:?}");
    }
    assert_eq!(put(json!({"url": endpoint})).await.json()["key_set"], false, "nor does it come back");
    assert_eq!(put(json!({"url": endpoint, "key": "sk-1"})).await.json()["key_set"], true);
    assert_eq!(call(&lib.state, "GET", "/api/ai/status", Some(&ed), None).await.json()["available"], true);

    let v = run(&lib, &ed, json!({"kind": "ai_suggest", "id": dragon})).await;
    assert_eq!(v["result"]["tags"], json!(["Batman", "cape", "DC Comics"]), "{v}");
    let first = seen.lock().unwrap()[0].clone();
    assert_eq!(first["model"], "vision-lite");
    assert!(first.get("reasoning").is_none(), "no OpenRouter fields: {first}");
    assert_eq!(auth.lock().unwrap().as_slice(), ["Bearer sk-1", "Bearer sk-1"]);

    let r = call(&lib.state, "PUT", "/api/ai/openai", Some(&admin), Some(json!({"url": "", "key": ""}))).await;
    assert_eq!(r.json(), json!({"url": "https://generativelanguage.googleapis.com/v1beta/openai", "key_set": false}));
}
