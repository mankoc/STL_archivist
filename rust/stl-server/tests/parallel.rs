//! Jobs beside each other: those that touch different archives run at once, the others in turn.

use std::io::Write;
use std::time::Duration;

use axum::Json;
use axum::http::StatusCode;
use serde_json::{Value, json};
use stl_server::accounts::Role;
use tokio::sync::watch;

use crate::common::{TestLib, call, library_with};

async fn submit(lib: &TestLib, token: &str, body: Value) -> u64 {
    let r = call(&lib.state, "POST", "/api/jobs", Some(token), Some(body)).await;
    assert_eq!(r.status, StatusCode::ACCEPTED, "{:?}", r.json());
    r.json()["id"].as_u64().unwrap()
}

async fn state(lib: &TestLib, token: &str, id: u64) -> String {
    let v = call(&lib.state, "GET", &format!("/api/jobs/{id}"), Some(token), None).await.json();
    v["job"]["state"].as_str().unwrap().to_string()
}

async fn until(lib: &TestLib, token: &str, id: u64, wanted: &str) {
    for _ in 0..600 {
        if state(lib, token, id).await == wanted {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("job {id} is {}, not {wanted}", state(lib, token, id).await);
}

/// An AI model that answers nothing until it is told to.
async fn held_model() -> (String, watch::Sender<bool>) {
    let (open, gate) = watch::channel(false);
    let answer = move || {
        let mut gate = gate.clone();
        async move {
            let _ = gate.wait_for(|open| *open).await;
            Json(json!({"choices": [{"message": {"role": "assistant", "content": "monster"}}]}))
        }
    };
    let app = axum::Router::new().route("/v1/chat/completions", axum::routing::post(answer));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (url, open)
}

#[tokio::test(flavor = "multi_thread")]
async fn jobs_on_other_archives_do_not_wait() {
    let (url, open) = held_model().await;
    let lib = library_with(|c| c.ai.url = Some(url));
    let ad = lib.user("ad", Role::Admin);
    let root = lib.dir.path().join("archives");
    std::fs::create_dir_all(&root).unwrap();
    for name in ["Dragon", "Knight"] {
        let mut z = zip::ZipWriter::new(std::fs::File::create(root.join(format!("{name}.zip"))).unwrap());
        z.start_file(format!("{name}.stl"), zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(name.as_bytes()).unwrap();
        z.finish().unwrap();
    }
    let crawl = json!({"kind": "crawl", "folder": root.to_string_lossy(), "pattern": "{title}"});
    let first = submit(&lib, &ad, crawl.clone()).await;
    until(&lib, &ad, first, "done").await;
    let id = |title: &str| -> i64 { lib.state.db.with(|c| c.query_row("SELECT id FROM models WHERE title = ?1", [title], |r| r.get(0))).unwrap() };
    let (dragon, knight) = (id("Dragon"), id("Knight"));

    // A job is held up at the dragon.
    let tag = submit(&lib, &ad, json!({"kind": "ai_tag", "ids": [dragon]})).await;
    until(&lib, &ad, tag, "running").await;
    // What touches neither it nor its archive is done meanwhile.
    for free in [json!({"kind": "rescan", "ids": [knight]}), json!({"kind": "find_duplicate_entries"})] {
        let free = submit(&lib, &ad, free).await;
        until(&lib, &ad, free, "done").await;
    }
    // The same model, a second job for the AI model and the folder it is in have to wait; and
    // once a job waits that needs the whole library, so does everything after it.
    let mut waiting = Vec::new();
    for body in [
        json!({"kind": "rescan", "ids": [knight, dragon]}),
        json!({"kind": "ai_suggest", "id": knight}),
        crawl,
        json!({"kind": "verify_archives"}),
        json!({"kind": "find_duplicate_entries"}),
    ] {
        waiting.push(submit(&lib, &ad, body).await);
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    for &id in &waiting {
        assert_eq!(state(&lib, &ad, id).await, "queued", "{id}");
    }
    assert_eq!(state(&lib, &ad, tag).await, "running");
    // A paused one is passed over and holds up nobody.
    let verify = waiting[3];
    let r = call(&lib.state, "POST", &format!("/api/jobs/{verify}/pause"), Some(&ad), None).await;
    assert!(r.status.is_success(), "{:?}", r.json());
    let free = submit(&lib, &ad, json!({"kind": "find_duplicate_entries"})).await;
    until(&lib, &ad, free, "done").await;
    let r = call(&lib.state, "POST", &format!("/api/jobs/{verify}/resume"), Some(&ad), None).await;
    assert!(r.status.is_success(), "{:?}", r.json());

    open.send(true).unwrap();
    for id in waiting.into_iter().chain([tag]) {
        until(&lib, &ad, id, "done").await;
    }
}
