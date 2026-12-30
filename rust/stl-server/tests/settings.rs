//! Library settings over HTTP: defaults, admin-only changes, unknown keys kept.

use axum::http::StatusCode;
use crate::common::{self, call, empty_library};
use stl_server::accounts::Role;

#[tokio::test]
async fn settings_round_trip() {
    let lib = empty_library();
    let s = &lib.state;
    let admin = lib.user("admin", Role::Admin);
    let ed = lib.user("ed", Role::Editor);
    std::fs::write(lib.dir.path().join("settings.json"), r#"{"color_scheme": "Windows 11 Dark", "max_thumb_size": 256}"#).unwrap();

    let mut v = call(s, "GET", "/api/settings/library", Some(&ed), None).await.json();
    assert_eq!(v["max_thumb_size"], 256);
    assert_eq!(v["view_thumb_size"], 256, "view captures: the thumbnail size unless set");
    assert_eq!(v["max_thumbnails"], 5, "defaults filled in");
    assert_eq!(v["pdf_thumbnails"], true, "PDFs make thumbnails unless turned off");
    assert_eq!(v["presupport_patterns"].as_array().unwrap().len(), 4);

    assert_eq!((v["allow_file_delete"].clone(), v["file_sorting_enabled"].clone(), v["ai_temperature"].clone()), (false.into(), false.into(), 0.2.into()));
    v["max_thumbnails"] = 8.into();
    v["warn_low_compression"] = true.into();
    v["pdf_thumbnails"] = false.into();
    v["allow_file_delete"] = true.into();
    v["trash_folder_path"] = "D:/Trash".into();
    assert_eq!(call(s, "PATCH", "/api/settings/library", Some(&ed), Some(v.clone())).await.status, StatusCode::FORBIDDEN);
    let r = call(s, "PATCH", "/api/settings/library", Some(&admin), Some(v.clone())).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.json());
    assert_eq!(r.json()["max_thumbnails"], 8);
    let file: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(lib.dir.path().join("settings.json")).unwrap()).unwrap();
    assert_eq!(file["color_scheme"], "Windows 11 Dark", "the desktop's own keys are kept");
    assert_eq!(file["warn_low_compression"], true);
    assert_eq!(file["pdf_thumbnails"], false);
    assert_eq!((file["allow_file_delete"].clone(), file["trash_folder_path"].clone()), (true.into(), "D:/Trash".into()));
    let mut bad = v.clone();
    bad["ai_temperature"] = 3.0.into();
    assert_eq!(call(s, "PATCH", "/api/settings/library", Some(&admin), Some(bad)).await.status, StatusCode::BAD_REQUEST);

    // Invalid values are refused, nothing is written.
    let mut bad = v.clone();
    bad["presupport_patterns"] = serde_json::json!(["(unclosed"]);
    assert_eq!(call(s, "PATCH", "/api/settings/library", Some(&admin), Some(bad)).await.status, StatusCode::BAD_REQUEST, "invalid pattern");
    assert_eq!(v["ai_at_once"], 1, "one question after the other unless set");
    let mut bad = v.clone();
    bad["ai_at_once"] = 9.into();
    assert_eq!(call(s, "PATCH", "/api/settings/library", Some(&admin), Some(bad)).await.status, StatusCode::BAD_REQUEST);
    let mut bad = v.clone();
    bad["max_workers"] = 0.into();
    assert_eq!(call(s, "PATCH", "/api/settings/library", Some(&admin), Some(bad)).await.status, StatusCode::BAD_REQUEST);
    let mut bad = v.clone();
    bad["view_thumb_size"] = 0.into();
    assert_eq!(call(s, "PATCH", "/api/settings/library", Some(&admin), Some(bad)).await.status, StatusCode::BAD_REQUEST);
    let mut bad = v.clone();
    bad["surprise"] = 1.into();
    assert!(call(s, "PATCH", "/api/settings/library", Some(&admin), Some(bad)).await.status.is_client_error());
    assert_eq!(call(s, "GET", "/api/settings/library", Some(&ed), None).await.json()["max_thumbnails"], 8);
}

/// PATCH changes only the fields given, checked with the others, and is refused
/// once the settings changed since the revision it names.
#[tokio::test]
async fn settings_patch_with_revisions() {
    use axum::http::{HeaderValue, header};
    use common::{LOCAL, request, send_from};
    use serde_json::json;
    let lib = empty_library();
    let s = &lib.state;
    let admin = lib.user("admin", Role::Admin);
    let ed = lib.user("ed", Role::Editor);
    let file = lib.dir.path().join("settings.json");
    std::fs::write(&file, r#"{"color_scheme": "Windows 11 Dark", "max_workers": 3}"#).unwrap();
    let patch = |token: &str, body: serde_json::Value, revision: Option<&str>| {
        let mut req = request("PATCH", "/api/settings/library", Some(token), Some(body));
        if let Some(r) = revision {
            req.headers_mut().insert(header::IF_MATCH, HeaderValue::from_str(r).unwrap());
        }
        send_from(s, LOCAL, req)
    };
    let tag = |r: &common::Reply| r.headers[header::ETAG].to_str().unwrap().to_string();

    let r = call(s, "GET", "/api/settings/library", Some(&ed), None).await;
    let first = tag(&r);
    assert_eq!(first.len(), 18, "a quoted tag: {first}");
    assert_eq!(patch(&ed, json!({"max_thumbnails": 9}), Some(&first)).await.status, StatusCode::FORBIDDEN);

    let r = patch(&admin, json!({"max_thumbnails": 9}), Some(&first)).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.json());
    assert_eq!((r.json()["max_thumbnails"].clone(), r.json()["max_workers"].clone()), (9.into(), 3.into()), "the others stay");
    let second = tag(&r);
    assert_ne!(second, first);
    let saved: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(saved, json!({"color_scheme": "Windows 11 Dark", "max_workers": 3, "max_thumbnails": 9}), "only the field given is written");

    // A change made from the settings as they were before is refused.
    let r = patch(&admin, json!({"max_workers": 5}), Some(&first)).await;
    assert_eq!(r.status, StatusCode::PRECONDITION_FAILED);
    assert_eq!(call(s, "GET", "/api/settings/library", Some(&ed), None).await.json()["max_workers"], 3);
    let r = patch(&admin, json!({"max_workers": 5}), Some(&format!("W/{second}"))).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.json());
    let third = tag(&r);
    assert_eq!(patch(&admin, json!({"pdf_thumbnails": false}), None).await.status, StatusCode::OK, "no revision: no check");

    // Invalid values, unknown fields and wrong types are refused, nothing is written.
    for bad in [json!({"max_workers": 0}), json!({"presupport_patterns": ["(unclosed"]}), json!({"surprise": 1}), json!({"max_workers": "many"})] {
        assert!(patch(&admin, bad.clone(), None).await.status.is_client_error(), "{bad}");
    }
    let r = call(s, "GET", "/api/settings/library", Some(&ed), None).await;
    assert_eq!((r.json()["max_workers"].clone(), r.json()["pdf_thumbnails"].clone()), (5.into(), false.into()));
    assert_ne!(tag(&r), third, "the last change made a new revision");
    assert_eq!(patch(&admin, json!({"max_workers": 6}), Some(&tag(&r))).await.status, StatusCode::OK);
}

/// A settings file that is damaged is not written over: its other settings would be lost.
#[tokio::test]
async fn a_damaged_settings_file_is_left_alone() {
    let lib = empty_library();
    let admin = lib.user("admin", Role::Admin);
    let file = lib.dir.path().join("settings.json");
    let typo = r#"{"trash_folder_path": "D:/Trash" "max_workers": 3}"#;
    std::fs::write(&file, typo).unwrap();
    let save = || call(&lib.state, "PATCH", "/api/settings/library", Some(&admin), Some(serde_json::json!({"max_thumbnails": 9})));
    let r = save().await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert!(r.json()["error"].as_str().unwrap().contains("settings.json"), "{:?}", r.json());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), typo);

    // An empty file and none are no settings yet.
    std::fs::write(&file, "").unwrap();
    assert_eq!(save().await.status, StatusCode::OK);
    std::fs::remove_file(&file).unwrap();
    assert_eq!(save().await.status, StatusCode::OK);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{\n  \"max_thumbnails\": 9\n}");
}
