//! `POST /api/models/export`: CSV and JSON, by selection or by query, quoting, a large export.

mod common;

use axum::http::StatusCode;
use common::{call, empty_library};
use serde_json::{Value, json};
use stl_server::accounts::Role;

fn fill(lib: &common::TestLib, extra: usize) {
    let mut sql = String::from(
        "INSERT INTO libraries (uuid, name, root) VALUES ('u1', 'lib', 'F:/lib');
         INSERT INTO models (id, title, creator, library_id, rel_path, archive_hash, is_missing, to_print, archive_size) VALUES
           (1, 'Dragon, red', 'Studio \"A\"', 1, 'Studio/dragon.zip', 'a', 0, 0, 100),
           (2, '=SUM(A1)', NULL, 1, 'knight.zip', 'b', 0, 0, 50);",
    );
    for i in 0..extra {
        sql.push_str(&format!(
            "INSERT INTO models (id, title, library_id, rel_path, archive_hash, is_missing, to_print) VALUES ({}, 'Model {i}', 1, 'm{i}.zip', 'h{i}', 0, 0);",
            100 + i
        ));
    }
    lib.state.db.with(|c| c.execute_batch(&sql)).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn csv_of_a_selection() {
    let lib = empty_library();
    let token = lib.user("vi", Role::Viewer);
    fill(&lib, 0);
    let r = call(&lib.state, "POST", "/api/models/export", Some(&token), Some(json!({"ids": [2, 1], "format": "csv", "columns": ["id", "title", "creator", "archive_size"]}))).await;
    assert_eq!(r.status, StatusCode::OK);
    let text = String::from_utf8(r.body.clone()).unwrap();
    assert_eq!(text, "\u{feff}id,title,creator,archive_size\r\n2,'=SUM(A1),,50\r\n1,\"Dragon, red\",\"Studio \"\"A\"\"\",100\r\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn json_of_a_query() {
    let lib = empty_library();
    let token = lib.user("vi", Role::Viewer);
    fill(&lib, 0);
    let body = json!({"query": {"search": "dragon", "sort": {"column": "title"}}, "format": "json", "columns": ["title", "rel_path"]});
    let r = call(&lib.state, "POST", "/api/models/export", Some(&token), Some(body)).await;
    assert_eq!(r.status, StatusCode::OK);
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v, json!([{"title": "Dragon, red", "rel_path": "Studio/dragon.zip"}]));
}

#[tokio::test(flavor = "multi_thread")]
async fn refuses_what_it_cannot_export() {
    let lib = empty_library();
    let token = lib.user("vi", Role::Viewer);
    for body in [
        json!({"ids": [1], "format": "xml"}),
        json!({"ids": [1], "format": "csv", "columns": ["password"]}),
        json!({"format": "csv"}),
        json!({"query": {"sort": {"column": "nope"}}, "format": "csv"}),
    ] {
        let r = call(&lib.state, "POST", "/api/models/export", Some(&token), Some(body.clone())).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{body}");
    }
    assert_eq!(call(&lib.state, "POST", "/api/models/export", None, Some(json!({"ids": [1], "format": "csv"}))).await.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_large_export_comes_in_full() {
    let lib = empty_library();
    let token = lib.user("vi", Role::Viewer);
    fill(&lib, 5000);
    let r = call(&lib.state, "POST", "/api/models/export", Some(&token), Some(json!({"query": {}, "format": "json", "columns": ["id"]}))).await;
    assert_eq!(r.status, StatusCode::OK);
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v.as_array().unwrap().len(), 5002);
    let r = call(&lib.state, "POST", "/api/models/export", Some(&token), Some(json!({"query": {}, "format": "csv"}))).await;
    assert_eq!(String::from_utf8(r.body.clone()).unwrap().lines().count(), 5003, "a header and a line per model");
}
