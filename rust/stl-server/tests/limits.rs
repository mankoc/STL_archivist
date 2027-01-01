//! Users limited to part of the library (`/api/users/{id}/access`): what they see, what they may
//! call, and what becomes of a limit when the library changes.

use std::collections::BTreeSet;
use std::time::Duration;

use axum::http::StatusCode;
use serde_json::{Value, json};
use stl_server::accounts::{self, Role};

use crate::common::{LOCAL, TestLib, call, empty_library, send_from};
use crate::search::{png, upload};

/// Dragon (id 1, image 10, tag elves) and Orc (id 2, image 20, tag orcs) that share nothing, an
/// administrator and an editor limited to what is not tagged orcs.
async fn fixture() -> (TestLib, String, String) {
    let lib = empty_library();
    lib.state
        .db
        .with(|c| {
            c.execute_batch(
                "INSERT INTO library_groups (id, uuid, name) VALUES (1, 'ga', 'Elf library'), (2, 'gb', 'Orc library');
                 INSERT INTO libraries (id, uuid, name, root, group_id) VALUES (1, 'a', 'elf folder', 'F:/elf', 1), (2, 'b', 'orc folder', 'F:/orc', 2);
                 INSERT INTO sculptors (id, name) VALUES (1, 'Ann'), (2, 'Orc sculptor');
                 INSERT INTO collections (id, name) VALUES (1, 'Forest'), (2, 'Orc collection');
                 INSERT INTO subcollections (id, name, collection_id) VALUES (1, 'Trees', 1), (2, 'Orc part', 2);
                 INSERT INTO tags (id, name) VALUES (1, 'elves'), (2, 'orcs');
                 INSERT INTO models (id, title, creator, library_id, rel_path, rel_folder, archive_hash, sculptor_id, collection_id, subcollection_id, archive_size, is_missing, to_print) VALUES
                     (1, 'Dragon', 'Studio', 1, 'x/dragon.zip', 'x', 'h1', 1, 1, 1, 100, 0, 0),
                     (2, 'Orc', 'Orc studio', 2, 'y/orc.zip', 'y', 'h2', 2, 2, 2, 100, 0, 0);
                 INSERT INTO model_tags (model_id, tag_id) VALUES (1, 1), (2, 2);
                 INSERT INTO images (id, model_id, filename) VALUES (10, 1, 'd.png'), (20, 2, 'orc.png');
                 INSERT INTO archive_files (model_id, name, size, crc) VALUES (1, 'd.stl', 1, 1), (2, 'orc.stl', 1, 2);",
            )
        })
        .unwrap();
    let (admin, ed) = (lib.user("admin", Role::Admin), lib.user("ed", Role::Editor));
    let r = limit(&lib, &admin, json!({"filter": {"exclude": {"tag": ["orcs"]}}})).await;
    assert_eq!((r.0, &r.1["limited"]), (StatusCode::OK, &json!(true)), "{}", r.1);
    (lib, admin, ed)
}

/// Limit `ed` (user 2).
async fn limit(lib: &TestLib, token: &str, query: Value) -> (StatusCode, Value) {
    let r = call(&lib.state, "PUT", "/api/users/2/access", Some(token), Some(query)).await;
    (r.status, r.json())
}

async fn found(lib: &TestLib, token: &str) -> Value {
    call(&lib.state, "POST", "/api/models/ids", Some(token), Some(json!({}))).await.json()["ids"].clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn no_answer_tells_of_other_models() {
    let (lib, admin, ed) = fixture().await;
    let show = ["library", "author", "tags", "source", "date", "sculptor", "collection", "subcollection", "category", "release", "scale", "presupports", "path"];
    for (method, uri, body) in [
        ("POST", "/api/models/rows", json!({"ids": [1, 2]})),
        ("POST", "/api/models/export", json!({"ids": [1, 2], "format": "csv"})),
        ("POST", "/api/models/export", json!({"query": {}, "format": "json"})),
        ("POST", "/api/models/export", json!({"query": {"filter": {"include": {"tag": ["orcs", "elves"]}}}, "format": "json"})),
        ("POST", "/api/filter-tree", json!({"show": show, "counts": true})),
        ("POST", "/api/filter-tree", json!({"show": show, "counts": true, "filter": {"has_value": ["tag"]}})),
        ("POST", "/api/views/grid", json!({"ids": [1, 2]})),
        ("POST", "/api/models/parse-paths", json!({"ids": [1, 2], "pattern": "{creator}/{title}"})),
        ("GET", "/api/folders", Value::Null),
        ("GET", "/api/libraries", Value::Null),
        ("GET", "/api/stats/library", Value::Null),
        ("GET", "/api/editor/choices", Value::Null),
        ("GET", "/api/editor/subcollections?collection=Orc%20collection", Value::Null),
        ("GET", "/api/stats/column?key=creator", Value::Null),
    ] {
        let body = Some(body).filter(|b| !b.is_null());
        let text = |r: &crate::common::Reply| String::from_utf8_lossy(&r.body).to_lowercase();
        let all = call(&lib.state, method, uri, Some(&admin), body.clone()).await;
        assert!(all.status == StatusCode::OK && text(&all).contains("orc"), "{uri}: {} {}", all.status, text(&all));
        let part = call(&lib.state, method, uri, Some(&ed), body).await;
        assert!(part.status == StatusCode::OK && !text(&part).contains("orc"), "{uri}: {} {}", part.status, text(&part));
    }
    assert_eq!((found(&lib, &admin).await, found(&lib, &ed).await), (json!([1, 2]), json!([1])));
    // An id or a name that gives nothing away by what it finds.
    for body in [json!({"filter": {"ids": [2]}}), json!({"search": "orc"}), json!({"filter": {"include": {"tag": ["orcs"]}}})] {
        assert_eq!(call(&lib.state, "POST", "/api/models/ids", Some(&ed), Some(body)).await.json()["ids"], json!([]));
    }
    assert_eq!(call(&lib.state, "POST", "/api/views/folder", Some(&ed), Some(json!({"folder": "F:/orc/y"}))).await.json(), json!([]));
    assert_eq!(call(&lib.state, "GET", "/api/system/info", Some(&ed), None).await.json()["models"], 1);
    assert_eq!(call(&lib.state, "GET", "/api/models/1", Some(&ed), None).await.json()["fields"]["title"], "Dragon");
}

/// Find by Image: the same picture is in both models.
#[tokio::test(flavor = "multi_thread")]
async fn a_picture_finds_only_what_they_see() {
    let (lib, admin, ed) = fixture().await;
    let picture = png(7);
    let hash = format!("2:{:032x}", stl_core::dhash::dhash(&picture).unwrap());
    lib.state.db.with(|c| c.execute("UPDATE images SET dhash = ?1", [hash])).unwrap();
    for (token, found) in [(&admin, json!([1, 2])), (&ed, json!([1]))] {
        let v = send_from(&lib.state, LOCAL, upload("/api/search/image", token, &picture)).await.json();
        let mut ids: Vec<i64> = v["matches"].as_array().unwrap().iter().map(|m| m["model_id"].as_i64().unwrap()).collect();
        ids.sort_unstable();
        assert_eq!(json!(ids), found, "{v}");
    }
}

/// Every route of the API, asked with the ids of what `ed` cannot see: what is not refused is
/// named here. A new route is refused until it is in the lists of `limits.rs`, and then here.
#[tokio::test(flavor = "multi_thread")]
async fn every_other_route_refuses_them() {
    let (lib, _, _) = fixture().await;
    let doc = call(&lib.state, "GET", "/api/openapi.json", None, None).await.json();
    let mut open = BTreeSet::new();
    for (path, item) in doc["paths"].as_object().unwrap() {
        let uri = path.replace("images/{id}", "images/20").replace("{id}", "2").replace("{kind}", "collection").replace("{name}", "x").replace("{key}", "k").replace("{digest}", "ab");
        for method in item.as_object().unwrap().keys().filter(|m| ["get", "post", "put", "patch", "delete"].contains(&m.as_str())) {
            // One of them signs out.
            let token = lib.state.accounts.with(|c| accounts::create_session(c, 2)).unwrap();
            let status = call(&lib.state, &method.to_uppercase(), &uri, Some(&token), None).await.status;
            if status != StatusCode::FORBIDDEN && status != StatusCode::NOT_FOUND {
                open.insert(format!("{method} {path}"));
            }
        }
    }
    let expected = [
        // Without a session.
        "get /api/auth/status", "get /api/auth/local", "post /api/auth/login", "post /api/auth/setup",
        // Their account.
        "post /api/auth/logout", "post /api/auth/logout-others", "put /api/auth/password",
        "get /api/me/settings", "put /api/me/settings/{key}", "delete /api/me/settings/{key}",
        // What the other tests here look at.
        "get /api/system/info", "get /api/folders", "get /api/libraries", "get /api/stats/library", "get /api/stats/column",
        "get /api/editor/choices", "get /api/editor/subcollections", "get /api/settings/library", "get /api/events", "get /api/jobs",
        "post /api/models/ids", "post /api/models/rows", "post /api/models/export", "post /api/models/parse-paths", "post /api/models/pattern",
        "post /api/filter-tree", "post /api/views/grid", "post /api/views/folder", "post /api/search/image",
        "patch /api/models/cells", "post /api/models/mass-edit", "post /api/models/clear-warnings", "post /api/models/check", "post /api/models/print",
        "post /api/web-page", "post /api/web-page/preview",
    ];
    let expected: BTreeSet<String> = expected.iter().map(|s| s.to_string()).collect();
    assert_eq!(open.difference(&expected).collect::<Vec<_>>(), Vec::<&String>::new(), "not refused");
    assert_eq!(expected.difference(&open).collect::<Vec<_>>(), Vec::<&String>::new(), "refused");
}

#[tokio::test(flavor = "multi_thread")]
async fn they_edit_only_what_they_see() {
    let (lib, _, ed) = fixture().await;
    let title = |id: i64| -> String { lib.state.db.with(|c| c.query_row("SELECT title FROM models WHERE id = ?1", [id], |r| r.get(0))).unwrap() };
    for (method, uri, body) in [
        ("PATCH", "/api/models/cells", json!({"edits": [{"id": 1, "field": "title", "value": "x"}, {"id": 2, "field": "title", "value": "x"}]})),
        ("POST", "/api/models/mass-edit", json!({"ids": [1, 2], "manual": {"title": "x"}, "overwrite": true})),
        ("POST", "/api/models/clear-warnings", json!({"ids": [2]})),
        ("POST", "/api/models/check", json!({"ids": [2], "needs_check": true})),
        ("POST", "/api/models/print", json!({"ids": [2], "rating": 5})),
        ("POST", "/api/models/pattern", json!({"ids": [2]})),
    ] {
        let r = call(&lib.state, method, uri, Some(&ed), Some(body)).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{uri}: {}", r.json());
    }
    assert_eq!((title(1), title(2)), ("Dragon".into(), "Orc".into()), "nothing was changed");
    let edit = json!({"edits": [{"id": 1, "field": "title", "value": "Wyrm"}]});
    let r = call(&lib.state, "PATCH", "/api/models/cells", Some(&ed), Some(edit)).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.json());
    assert_eq!(title(1), "Wyrm");
}

#[tokio::test(flavor = "multi_thread")]
async fn administrators_set_limits() {
    let (lib, admin, ed) = fixture().await;
    for (query, why) in [
        (json!({}), "whole library"),
        (json!({"filter": {"include": {"tag": []}}}), "whole library"),
        (json!({"filter": {"ids": [1]}}), "chosen models"),
        (json!({"filter": {"include": {"nope": ["x"]}}}), "unknown facet"),
        (json!({"filter": {"include": {"sculptor": [99]}}}), "not in the library"),
        (json!({"search": "x", "search_fields": ["nope"]}), "cannot search"),
        (json!({"filter": {"exclude": {"path": ["F:/orc"]}}}), "a folder that is left out"),
    ] {
        let (status, v) = limit(&lib, &admin, query.clone()).await;
        assert!(status == StatusCode::BAD_REQUEST && v["error"].as_str().unwrap().contains(why), "{query}: {status} {v}");
    }
    assert_eq!(found(&lib, &ed).await, json!([1]), "the limit stays");
    let r = call(&lib.state, "PUT", "/api/users/1/access", Some(&admin), Some(json!({"search": "x"}))).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "an administrator has the whole library");

    // A search, with a filter.
    let query = json!({"filter": {"include": {"library": [2]}}, "search": "orc", "search_fields": ["title"], "sort": {"column": "title"}});
    assert_eq!(limit(&lib, &admin, query).await.0, StatusCode::OK);
    assert_eq!(found(&lib, &ed).await, json!([2]), "at once");
    let users = call(&lib.state, "GET", "/api/users", Some(&admin), None).await.json();
    assert_eq!((&users[1]["access"]["filter"]["include"], &users[1]["access"]["search"]), (&json!({"library": [2]}), &json!("orc")), "{users}");
    assert_eq!((&users[0]["access"], &users[1]["sees_nothing"]), (&Value::Null, &json!(false)));
    let status = call(&lib.state, "GET", "/api/auth/status", Some(&ed), None).await.json();
    assert_eq!((&status["user"]["limited"], &status["user"]["access"]), (&json!(true), &Value::Null), "they do not learn the filter: {status}");

    // Not while they are an administrator, but again afterwards.
    for (role, ids) in [("admin", json!([1, 2])), ("viewer", json!([2]))] {
        call(&lib.state, "PATCH", "/api/users/2", Some(&admin), Some(json!({"role": role}))).await;
        assert_eq!(found(&lib, &ed).await, ids, "{role}");
    }
    let r = call(&lib.state, "DELETE", "/api/users/2/access", Some(&admin), None).await;
    assert_eq!((r.status, &r.json()["limited"]), (StatusCode::OK, &json!(false)));
    assert_eq!(found(&lib, &ed).await, json!([1, 2]));
}

/// Renaming what a limit names keeps it; what was deleted or renamed otherwise closes it, and says so.
#[tokio::test(flavor = "multi_thread")]
async fn a_limit_never_changes_its_meaning() {
    let (lib, admin, ed) = fixture().await;
    let by_id = json!({"filter": {"include": {"library": [2], "collection": [2]}}});
    assert_eq!(limit(&lib, &admin, by_id).await.0, StatusCode::OK);
    for uri in ["/api/libraries/2", "/api/lookups/collection/2"] {
        let r = call(&lib.state, "PATCH", uri, Some(&admin), Some(json!({"name": "Greenskins"}))).await;
        assert!(r.status.is_success(), "{uri}: {}", r.json());
        assert_eq!(found(&lib, &ed).await, json!([2]), "{uri}");
    }
    let broken = async || call(&lib.state, "GET", "/api/users", Some(&admin), None).await.json()[1]["sees_nothing"].clone();
    assert_eq!(broken().await, false);
    // The collection goes and another one takes its id.
    lib.state.db.with(|c| c.execute("UPDATE collections SET name = 'Secret' WHERE id = 2", [])).unwrap();
    assert_eq!((found(&lib, &ed).await, broken().await), (json!([]), json!(true)));

    assert_eq!(limit(&lib, &admin, json!({"filter": {"exclude": {"tag": ["orcs"]}}})).await.0, StatusCode::OK);
    assert_eq!((found(&lib, &ed).await, broken().await), (json!([1]), json!(false)));
    let r = call(&lib.state, "PATCH", "/api/lookups/tag/2", Some(&admin), Some(json!({"name": "orks"}))).await;
    assert!(r.status.is_success(), "{}", r.json());
    assert_eq!((found(&lib, &ed).await, broken().await), (json!([]), json!(true)), "Orc does not appear");

    // Stored by a server that knew other filters.
    lib.state.accounts.with(|c| accounts::set_access(c, 2, Some("{}"))).unwrap();
    lib.state.limits.forget();
    assert_eq!(call(&lib.state, "POST", "/api/models/ids", Some(&ed), Some(json!({}))).await.status, StatusCode::FORBIDDEN);
    assert_eq!(broken().await, true);
}

/// Jobs name archives: a limited user is told of none, only that the library changed.
#[tokio::test(flavor = "multi_thread")]
async fn no_events_of_jobs() {
    use futures_util::StreamExt;
    let (lib, admin, ed) = fixture().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = stl_server::app(lib.state.clone()).into_make_service_with_connect_info::<std::net::SocketAddr>();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut req = tokio_tungstenite::tungstenite::client::IntoClientRequest::into_client_request(format!("ws://{addr}/api/events")).unwrap();
    req.headers_mut().insert("cookie", format!("stl_session={ed}").parse().unwrap());
    let (mut ws, _) = tokio_tungstenite::connect_async(req).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await; // subscribed before the job starts

    let id = call(&lib.state, "POST", "/api/jobs", Some(&admin), Some(json!({"kind": "verify_archives"}))).await.json()["id"].as_u64().unwrap();
    while call(&lib.state, "GET", &format!("/api/jobs/{id}"), Some(&admin), None).await.json()["job"]["state"] != "done" {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(call(&lib.state, "GET", "/api/jobs", Some(&ed), None).await.json(), json!([]));
    let edit = json!({"edits": [{"id": 2, "field": "title", "value": "Ork"}]});
    assert_eq!(call(&lib.state, "PATCH", "/api/models/cells", Some(&admin), Some(edit)).await.status, StatusCode::OK);
    let msg = tokio::time::timeout(Duration::from_secs(10), ws.next()).await.expect("an event").unwrap().unwrap();
    let event: Value = serde_json::from_str(msg.to_text().unwrap()).unwrap();
    assert_eq!(event["type"], "library_changed", "the first event they get: {event}");
}
