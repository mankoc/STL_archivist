//! Server files: browsing within roots, archive downloads, client paths.

use std::sync::Arc;

use axum::http::{StatusCode, header};
use crate::common::{self, LOCAL, REMOTE, call, empty_library, request, send_from};
use serde_json::json;
use stl_server::accounts::Role;
use stl_server::config::PathMap;
use stl_server::{Config, Library};

#[tokio::test]
async fn editors_browse_inside_roots_admins_anywhere() {
    let lib = empty_library();
    let s = &lib.state;
    let ed = lib.user("ed", Role::Editor);
    let admin = lib.user("admin", Role::Admin);
    let viewer = lib.user("vi", Role::Viewer);
    let root = lib.dir.path();
    std::fs::create_dir_all(root.join("STL").join("Studio")).unwrap();
    std::fs::write(root.join("STL").join("b.zip"), b"x").unwrap();
    std::fs::write(root.join("STL").join("A.7z"), b"xyz").unwrap();
    std::fs::write(root.join("STL").join("notes.txt"), b"x").unwrap();
    std::fs::write(root.join("STL").join("METADATA.7z"), b"sidecar").unwrap();

    let uri = |p: &std::path::Path| format!("/api/files/browse?path={}", urlencode(&p.to_string_lossy()));
    let r = call(s, "GET", &uri(&root.join("STL")), Some(&ed), None).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.json());
    let v = r.json();
    let names: Vec<&str> = v["entries"].as_array().unwrap().iter().map(|e| e["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Studio", "A.7z", "b.zip"], "folders first, then archives; other files and the sidecar hidden");
    assert_eq!(v["entries"][1]["size"], 3);
    assert!(v["parent"].is_string(), "the root itself is inside the roots");

    // The root's parent is outside: editors may not go there, admins may.
    let outside = root.parent().unwrap();
    assert_eq!(call(s, "GET", &uri(outside), Some(&ed), None).await.status, StatusCode::FORBIDDEN);
    let escape = root.join("STL").join("..").join("..");
    assert_eq!(call(s, "GET", &uri(&escape), Some(&ed), None).await.status, StatusCode::FORBIDDEN, "no escape through ..");
    assert_eq!(call(s, "GET", &uri(outside), Some(&admin), None).await.status, StatusCode::OK);
    assert_eq!(call(s, "GET", &uri(&root.join("STL")), Some(&viewer), None).await.status, StatusCode::FORBIDDEN);
    assert_eq!(call(s, "GET", &uri(&root.join("nope")), Some(&ed), None).await.status, StatusCode::NOT_FOUND);

    // Starting points: the roots (and drives for admins).
    let v = call(s, "GET", "/api/files/browse", Some(&ed), None).await.json();
    assert_eq!(v["entries"].as_array().unwrap().len(), 1);
    let v = call(s, "GET", "/api/files/browse", Some(&admin), None).await.json();
    assert!(v["entries"].as_array().unwrap().len() >= 2);

    // On Windows an editor's network path is refused unseen: looking up this unreachable
    // address takes 20 s. (Elsewhere it is a relative name that does not exist.)
    let start = std::time::Instant::now();
    let refused = if cfg!(windows) { StatusCode::FORBIDDEN } else { StatusCode::NOT_FOUND };
    let share = r"\\192.0.2.1\share";
    assert_eq!(call(s, "GET", &uri(std::path::Path::new(share)), Some(&ed), None).await.status, refused);
    let body = json!({"kind": "crawl", "folder": share});
    assert_eq!(call(s, "POST", "/api/jobs", Some(&ed), Some(body)).await.status, refused);
    assert!(start.elapsed() < std::time::Duration::from_secs(10), "the other computer was contacted");

    // Crawling follows the same rule.
    let body = json!({"kind": "crawl", "folder": outside.to_string_lossy()});
    assert_eq!(call(s, "POST", "/api/jobs", Some(&ed), Some(body)).await.status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn editors_create_folders_inside_roots() {
    let lib = empty_library();
    let s = &lib.state;
    let ed = lib.user("ed", Role::Editor);
    let viewer = lib.user("vi", Role::Viewer);
    let root = lib.dir.path();
    std::fs::create_dir_all(root.join("STL")).unwrap();
    let parent = root.join("STL").to_string_lossy().into_owned();
    let post = |who, body| call(s, "POST", "/api/files/folder", Some(who), Some(body));

    let r = post(&ed, json!({"parent": parent, "name": " Sorted "})).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.json());
    assert!(root.join("STL").join("Sorted").is_dir());
    assert_eq!(r.json()["path"], root.join("STL").join("Sorted").to_string_lossy().as_ref());
    assert_eq!(post(&ed, json!({"parent": parent, "name": "Sorted"})).await.status, StatusCode::CONFLICT);
    for bad in ["", "..", "a/b", r"a\b", "x:y"] {
        assert_eq!(post(&ed, json!({"parent": parent, "name": bad})).await.status, StatusCode::BAD_REQUEST, "{bad:?}");
    }
    let outside = root.parent().unwrap().to_string_lossy().into_owned();
    assert_eq!(post(&ed, json!({"parent": outside, "name": "x"})).await.status, StatusCode::FORBIDDEN);
    assert_eq!(post(&viewer, json!({"parent": parent, "name": "y"})).await.status, StatusCode::FORBIDDEN);
    assert!(!root.join("STL").join("y").exists());
}

fn urlencode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

#[tokio::test]
async fn archives_download_and_client_paths() {
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("STL").join("Drachen Büste.zip");
    std::fs::create_dir_all(archive.parent().unwrap()).unwrap();
    std::fs::write(&archive, b"PK-archive-bytes").unwrap();
    let config = Config {
        data_dir: dir.path().to_path_buf(),
        bind: "127.0.0.1:0".parse().unwrap(),
        unrar: None,
        onnxruntime: None,
        pdfium: None,
        roots: vec![],
        path_map: vec![PathMap { server: dir.path().join("STL").to_string_lossy().into_owned(), client: r"\\nas\stl".into() }],
        web_dir: None,
        ai: Default::default(), components_mirror: None, compute: Default::default(), trusted_proxies: vec![], local_secret: None,
    };
    stl_core::thumbstore::use_small_maps();
    let state = Arc::new(Library::open(config).unwrap());
    let id = state
        .db
        .with_tx(|c| {
            let (library, rel, folder) = common::located(c, &dir.path().join("STL").to_string_lossy(), &archive.to_string_lossy());
            c.execute(
                "INSERT INTO models (title, library_id, rel_path, rel_folder, archive_hash, is_missing, to_print) VALUES ('t', ?1, ?2, ?3, 'h', 0, 0)",
                rusqlite::params![library, rel, folder],
            )?;
            Ok::<_, rusqlite::Error>(c.last_insert_rowid())
        })
        .unwrap();
    let token = state.accounts.with(|c| {
        let u = stl_server::accounts::create_user(c, "vi", "password123", Role::Viewer)?;
        stl_server::accounts::create_session(c, u.id)
    }).unwrap();

    let r = send_from(&state, LOCAL, request("GET", &format!("/api/models/{id}/archive"), Some(&token), None)).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.body, b"PK-archive-bytes");
    assert_eq!(r.headers[header::CONTENT_LENGTH], "16");
    let disp = r.headers[header::CONTENT_DISPOSITION].to_str().unwrap();
    assert!(disp.contains("filename=\"Drachen B_ste.zip\"") && disp.contains("filename*=UTF-8''Drachen%20B%C3%BCste.zip"), "{disp}");
    assert_eq!(r.headers[header::ACCEPT_RANGES], "bytes");

    // A download that broke off resumes from where it stopped.
    let ranged = |range: &str| {
        let mut req = request("GET", &format!("/api/models/{id}/archive"), Some(&token), None);
        req.headers_mut().insert(header::RANGE, range.parse().unwrap());
        req
    };
    let r = send_from(&state, LOCAL, ranged("bytes=3-")).await;
    assert_eq!(r.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(r.body, b"archive-bytes");
    assert_eq!(r.headers[header::CONTENT_RANGE], "bytes 3-15/16");
    assert!(r.headers[header::CONTENT_DISPOSITION].to_str().unwrap().contains("Drachen"), "the name stays");
    assert_eq!(send_from(&state, LOCAL, ranged("bytes=99-")).await.status, StatusCode::RANGE_NOT_SATISFIABLE);
    // Unchanged since the time the client has: nothing to send.
    let modified = r.headers[header::LAST_MODIFIED].clone();
    let mut req = request("GET", &format!("/api/models/{id}/archive"), Some(&token), None);
    req.headers_mut().insert(header::IF_MODIFIED_SINCE, modified);
    assert_eq!(send_from(&state, LOCAL, req).await.status, StatusCode::NOT_MODIFIED);

    let local = send_from(&state, LOCAL, request("GET", &format!("/api/models/{id}"), Some(&token), None)).await.json();
    assert_eq!(local["client_path"], archive.to_string_lossy().as_ref(), "a local client opens the path itself");
    let remote = send_from(&state, REMOTE, request("GET", &format!("/api/models/{id}"), Some(&token), None)).await.json();
    assert_eq!(remote["client_path"], r"\\nas\stl\Drachen Büste.zip", "a remote client gets the mapped path");

    // A user who may not download: no archive, and not where it lies for them either; the details and the file list stay.
    let admin = state.accounts.with(|c| {
        let u = stl_server::accounts::create_user(c, "ad", "password123", Role::Admin)?;
        stl_server::accounts::create_session(c, u.id)
    }).unwrap();
    let change = async |user: i64, body: serde_json::Value| call(&state, "PATCH", &format!("/api/users/{user}"), Some(&admin), Some(body)).await;
    let r = change(1, serde_json::json!({"can_download": false})).await;
    assert_eq!((r.status, &r.json()["can_download"]), (StatusCode::OK, &serde_json::json!(false)));
    for method in ["GET", "HEAD"] {
        assert_eq!(call(&state, method, &format!("/api/models/{id}/archive"), Some(&token), None).await.status, StatusCode::FORBIDDEN);
    }
    let detail = call(&state, "GET", &format!("/api/models/{id}"), Some(&token), None).await;
    assert_eq!((detail.status, &detail.json()["client_path"]), (StatusCode::OK, &serde_json::Value::Null));
    assert_eq!(call(&state, "GET", &format!("/api/models/{id}/archive-files"), Some(&token), None).await.status, StatusCode::OK);
    // Editors the same; administrators always may; then it holds again, until it is allowed.
    for (body, status) in [
        (serde_json::json!({"role": "editor"}), StatusCode::FORBIDDEN),
        (serde_json::json!({"role": "admin"}), StatusCode::OK),
        (serde_json::json!({"role": "viewer"}), StatusCode::FORBIDDEN),
        (serde_json::json!({"can_download": true}), StatusCode::OK),
    ] {
        assert_eq!(change(1, body.clone()).await.status, StatusCode::OK);
        assert_eq!(call(&state, "GET", &format!("/api/models/{id}/archive"), Some(&token), None).await.status, status, "{body}");
    }
    assert_eq!(change(2, serde_json::json!({"can_download": false})).await.status, StatusCode::BAD_REQUEST, "an administrator");

    // A record that climbs out of its library (written straight into the database:
    // imports refuse one) names no file, though the one it points at is there.
    let outside = state
        .db
        .with_tx(|c| {
            c.execute(
                "INSERT INTO models (title, library_id, rel_path, rel_folder, archive_hash, is_missing, to_print) \
                 SELECT 'x', library_id, '../server.db', '', 'h2', 0, 0 FROM models WHERE id = ?1",
                [id],
            )?;
            Ok::<_, rusqlite::Error>(c.last_insert_rowid())
        })
        .unwrap();
    assert!(dir.path().join("server.db").is_file());
    let r = send_from(&state, LOCAL, request("GET", &format!("/api/models/{outside}/archive"), Some(&token), None)).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    let page = send_from(&state, LOCAL, request("GET", &format!("/api/models/{outside}"), Some(&token), None)).await;
    assert_eq!(page.status, StatusCode::OK, "the record itself still shows");
    assert!(page.json()["archive_path"].is_null(), "{:?}", page.json());
    // Nor does one that names anything but an archive, even in a folder whose root
    // is the data directory.
    let not_archive = state
        .db
        .with_tx(|c| {
            use stl_core::storage::libraries::{Target, create};
            let data = create(c, &dir.path().to_string_lossy(), Target::New("Data"), None, None)?;
            c.execute(
                "INSERT INTO models (title, library_id, rel_path, rel_folder, archive_hash, is_missing, to_print) VALUES ('y', ?1, 'server.db', '', 'h3', 0, 0)",
                [data],
            )?;
            Ok::<_, rusqlite::Error>(c.last_insert_rowid())
        })
        .unwrap();
    let r = send_from(&state, LOCAL, request("GET", &format!("/api/models/{not_archive}/archive"), Some(&token), None)).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);

    std::fs::remove_file(&archive).unwrap();
    let r = send_from(&state, LOCAL, request("GET", &format!("/api/models/{id}/archive"), Some(&token), None)).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    assert_eq!(call(&state, "GET", "/api/models/999/archive", Some(&token), None).await.status, StatusCode::NOT_FOUND);
}
