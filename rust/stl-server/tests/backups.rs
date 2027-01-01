//! Sidecar jobs and backups: generate / remove METADATA.7z, the backup job, its
//! routes, and restoring a server backup into a library that opens.

use std::io::Write;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use axum::http::StatusCode;
use crate::common::{self, TestLib, call, empty_library};
use serde_json::{Value, json};
use stl_server::accounts::Role;
use stl_server::{Config, Library};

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

/// A job, run to its end (done or not).
async fn finish(lib: &TestLib, token: &str, body: Value) -> Value {
    let r = call(&lib.state, "POST", "/api/jobs", Some(token), Some(body)).await;
    assert_eq!(r.status, StatusCode::ACCEPTED, "{:?}", r.json());
    let id = r.json()["id"].as_u64().unwrap();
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
    let v = finish(lib, token, body).await;
    assert_eq!(v["job"]["state"], "done", "{v}");
    v
}

async fn library() -> (TestLib, String, std::path::PathBuf) {
    let lib = empty_library();
    let ed = lib.user("ed", Role::Editor);
    let root = lib.dir.path().join("archives");
    write_zip(&root.join("Studio").join("Dragon.zip"), &[("dragon.stl", b"solid d\nendsolid\n")]);
    write_zip(&root.join("Other").join("Knight.zip"), &[("knight.stl", b"solid k\nendsolid\n")]);
    run(&lib, &ed, json!({"kind": "crawl", "folder": root.to_string_lossy(), "pattern": "{sculptor}/{title}"})).await;
    (lib, ed, root)
}

#[tokio::test(flavor = "multi_thread")]
async fn sidecar_jobs() {
    let (lib, ed, root) = library().await;
    let sidecars = [root.join("Studio").join("METADATA.7z"), root.join("Other").join("METADATA.7z")];
    assert!(sidecars.iter().all(|p| p.is_file()), "the crawl wrote them");

    let v = run(&lib, &ed, json!({"kind": "remove_sidecars"})).await;
    assert_eq!(v["job"]["message"], "removed 2 sidecar(s) from 2 folder(s)");
    assert!(sidecars.iter().all(|p| !p.exists()));

    let v = run(&lib, &ed, json!({"kind": "generate_sidecars"})).await;
    assert_eq!(v["job"]["message"], "updated 2 of 2 folder(s)");
    assert!(sidecars.iter().all(|p| p.is_file()));
    let v = run(&lib, &ed, json!({"kind": "generate_sidecars"})).await;
    assert_eq!(v["job"]["message"], "updated 0 of 2 folder(s), 2 were up to date");

    // Cleaning: an out-of-date sidecar is rewritten, an orphan whose archives are
    // gone is removed, one whose archives exist but are not catalogued is kept,
    // and leftover temporary files go.
    let studio = std::fs::read(&sidecars[0]).unwrap();
    std::fs::write(&sidecars[1], &studio).unwrap(); // Other's now lists Dragon.zip
    std::fs::write(root.join("Other").join("METADATA.7z.tmp"), b"partial").unwrap();
    std::fs::create_dir_all(root.join("Gone")).unwrap();
    std::fs::write(root.join("Gone").join("METADATA.7z"), &studio).unwrap();
    std::fs::create_dir_all(root.join("Extra")).unwrap();
    std::fs::write(root.join("Extra").join("METADATA.7z"), &studio).unwrap();
    std::fs::copy(root.join("Studio").join("Dragon.zip"), root.join("Extra").join("Dragon.zip")).unwrap();
    let v = run(&lib, &ed, json!({"kind": "clean_sidecars"})).await;
    assert_eq!(v["job"]["message"], "4 sidecar folder(s): 1 rewritten, 1 removed, 1 kept", "{v}");
    let listed = |p: &Path| stl_core::storage::sidecar::listed_archives(p).unwrap();
    assert_eq!(listed(&sidecars[1]), ["Knight.zip"]);
    assert!(!root.join("Other").join("METADATA.7z.tmp").exists());
    assert!(!root.join("Gone").join("METADATA.7z").exists());
    assert!(root.join("Extra").join("METADATA.7z").is_file());
    assert_eq!(listed(&sidecars[0]), ["Dragon.zip"]);
    // A second run finds nothing to do.
    let v = run(&lib, &ed, json!({"kind": "clean_sidecars"})).await;
    assert_eq!(v["job"]["message"], "3 sidecar folder(s): 0 rewritten, 0 removed, 1 kept", "{v}");

    // Disabled in the settings: the job refuses.
    std::fs::write(lib.dir.path().join("settings.json"), r#"{"metadata_sidecar_enabled": false}"#).unwrap();
    let r = call(&lib.state, "POST", "/api/jobs", Some(&ed), Some(json!({"kind": "generate_sidecars"}))).await;
    let id = r.json()["id"].as_u64().unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let v = call(&lib.state, "GET", &format!("/api/jobs/{id}"), Some(&ed), None).await.json();
    assert_eq!(v["job"]["state"], "failed", "{v}");
}

#[tokio::test(flavor = "multi_thread")]
async fn backups_and_restore() {
    let (lib, ed, _root) = library().await;
    let admin = lib.user("admin", Role::Admin);
    let r = call(&lib.state, "POST", "/api/jobs", Some(&ed), Some(json!({"kind": "backup"}))).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(call(&lib.state, "GET", "/api/backups", Some(&ed), None).await.status, StatusCode::FORBIDDEN);

    let v = run(&lib, &admin, json!({"kind": "backup"})).await;
    assert!(v["job"]["message"].as_str().unwrap().ends_with(" MB"), "{v}");
    let list = call(&lib.state, "GET", "/api/backups", Some(&admin), None).await.json();
    assert_eq!(list.as_array().unwrap().len(), 1, "{list}");
    let name = list[0]["name"].as_str().unwrap().to_string();
    assert!(name.starts_with("stlLibrary_backup_") && name.ends_with(".7z"));

    let r = call(&lib.state, "GET", &format!("/api/backups/{name}"), Some(&admin), None).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(&r.body[..6], b"7z\xBC\xAF\x27\x1C", "a 7z archive");
    assert_eq!(r.body.len() as u64, list[0]["size"].as_u64().unwrap());
    let r = call(&lib.state, "GET", "/api/backups/server.db", Some(&admin), None).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);

    // The backup restores into an empty data directory as a working library.
    let target = tempfile::tempdir().unwrap();
    let file = target.path().join("backup.7z");
    std::fs::write(&file, &r_body(&lib, &admin, &name).await).unwrap();
    let data = target.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    let restored = stl_core::backup::restore(&file, &data, "t").unwrap();
    assert!(restored.thumbnails);
    assert!(restored.previous.is_none(), "nothing was replaced in an empty directory");
    let config = Config { data_dir: data.clone(), roots: vec![], ..lib.state.config.clone() };
    stl_core::thumbstore::use_small_maps();
    let opened = Arc::new(Library::open(config).unwrap());
    let n: i64 = opened.db.with(|c| c.query_row("SELECT count(*) FROM models", [], |r| r.get(0))).unwrap();
    assert_eq!(n, 2);
    drop(opened);

    let r = call(&lib.state, "DELETE", &format!("/api/backups/{name}"), Some(&admin), None).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    assert_eq!(call(&lib.state, "GET", "/api/backups", Some(&admin), None).await.json(), json!([]));
}

async fn r_body(lib: &TestLib, token: &str, name: &str) -> Vec<u8> {
    call(&lib.state, "GET", &format!("/api/backups/{name}"), Some(token), None).await.body
}

fn png(rgb: [u8; 3]) -> Vec<u8> {
    let img = image::RgbImage::from_pixel(40, 30, image::Rgb(rgb));
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

/// A package whose library holds a folder inside another: the outer folder is listed,
/// the inner one moves along, and a check names the archives it would not find.
#[tokio::test(flavor = "multi_thread")]
async fn importing_a_folder_inside_another() {
    let a = empty_library();
    let a_admin = a.user("admin", Role::Admin);
    let a_root = a.dir.path().join("archives");
    archives(&a_root);
    run(&a, &a_admin, json!({"kind": "crawl", "folder": a_root.to_string_lossy(), "pattern": "{title}"})).await;
    let r = call(&a.state, "POST", "/api/libraries", Some(&a_admin), Some(json!({"path": a_root.join("Studio").to_string_lossy(), "name": "Studio"}))).await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.json());
    run(&a, &a_admin, json!({"kind": "backup"})).await;
    let name = call(&a.state, "GET", "/api/backups", Some(&a_admin), None).await.json()[0]["name"].as_str().unwrap().to_string();
    let package = r_body(&a, &a_admin, &name).await;

    let b = empty_library();
    let admin = b.user("boss", Role::Admin);
    let r = upload(&b, &admin, package).await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.json());
    let pkg = r.json()["name"].as_str().unwrap().to_string();
    let v = run(&b, &admin, json!({"kind": "import_library", "name": pkg})).await;
    let folders = v["result"]["folders"].as_array().unwrap().clone();
    assert_eq!(folders.len(), 1, "only the outer folder: {folders:?}");
    assert_eq!((folders[0]["inner"].as_u64(), folders[0]["models"].as_i64(), folders[0]["found"].as_u64()), (Some(1), Some(2), Some(2)), "{folders:?}");

    let uuid = folders[0]["uuid"].as_str().unwrap().to_string();
    let nowhere = b.dir.path().join("nowhere").to_string_lossy().into_owned();
    let v = run(&b, &admin, json!({"kind": "import_library", "name": pkg, "roots": {&uuid: nowhere}})).await;
    let mut examples: Vec<String> =
        v["result"]["folders"][0]["missing_examples"].as_array().unwrap().iter().map(|e| e.as_str().unwrap().to_string()).collect();
    examples.sort();
    assert_eq!(examples, ["Other/Knight.zip", "Studio/Dragon.zip"], "the inner folder's archives under its path");
}

/// The archives of the exported library, wherever they are put.
fn archives(root: &Path) {
    write_zip(&root.join("Studio").join("Dragon.zip"), &[("dragon.stl", b"solid d\nendsolid\n"), ("dragon.png", &png([200, 30, 30]))]);
    write_zip(&root.join("Other").join("Knight.zip"), &[("knight.stl", b"solid k\nendsolid\n")]);
}

async fn upload(lib: &TestLib, token: &str, bytes: Vec<u8>) -> common::Reply {
    let req = axum::http::Request::builder()
        .method("POST")
        .uri("/api/backups/upload")
        .header(axum::http::header::AUTHORIZATION, format!("Bearer {token}"))
        .header(axum::http::header::CONTENT_TYPE, "application/octet-stream")
        .body(axum::body::Body::from(bytes))
        .unwrap();
    common::send_from(&lib.state, common::LOCAL, req).await
}

async fn count(lib: &TestLib, sql: &str) -> i64 {
    lib.state.db.with(|c| c.query_row(sql, [], |r| r.get(0))).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn export_and_import_with_new_roots() {
    // Library A: two archives, one with an image; exported as a package.
    let a = empty_library();
    let a_admin = a.user("admin", Role::Admin);
    let a_root = a.dir.path().join("archives");
    archives(&a_root);
    run(&a, &a_admin, json!({"kind": "crawl", "folder": a_root.to_string_lossy(), "pattern": "{sculptor}/{title}"})).await;
    run(&a, &a_admin, json!({"kind": "backup"})).await;
    let name = call(&a.state, "GET", "/api/backups", Some(&a_admin), None).await.json()[0]["name"].as_str().unwrap().to_string();
    let package = r_body(&a, &a_admin, &name).await;

    // Library B, elsewhere: its own users and records; A's archives under another root.
    let b = empty_library();
    let admin = b.user("boss", Role::Admin);
    let ed = b.user("ed", Role::Editor);
    let mine = b.dir.path().join("mine");
    write_zip(&mine.join("Orc.zip"), &[("orc.stl", b"solid o\nendsolid\n")]);
    run(&b, &ed, json!({"kind": "crawl", "folder": mine.to_string_lossy(), "pattern": "{title}"})).await;
    let moved = b.dir.path().join("moved");
    archives(&moved);

    assert_eq!(upload(&b, &ed, package.clone()).await.status, StatusCode::FORBIDDEN);
    assert_eq!(upload(&b, &admin, b"not a package".to_vec()).await.status, StatusCode::BAD_REQUEST);
    // Packages are large: no body limit (refused for what it is, not for its size).
    assert_eq!(upload(&b, &admin, vec![7; 3 << 20]).await.status, StatusCode::BAD_REQUEST);
    let r = upload(&b, &admin, package).await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.json());
    let pkg = r.json()["name"].as_str().unwrap().to_string();
    assert!(pkg.ends_with("_upload.7z"), "{pkg}");
    let listed = call(&b.state, "GET", "/api/backups", Some(&admin), None).await.json();
    assert_eq!(listed.as_array().unwrap().len(), 1, "only the package: {listed}");

    // Checking: the folder keeps its root while that exists here, or takes the one given.
    let v = run(&b, &admin, json!({"kind": "import_library", "name": pkg})).await;
    let folder = &v["result"]["folders"][0];
    assert_eq!(v["result"]["type"], "import", "{v}");
    assert_eq!(folder["root"], a_root.to_string_lossy().as_ref());
    assert_eq!((folder["models"].as_i64(), folder["found"].as_u64()), (Some(2), Some(2)), "{folder}");
    let uuid = folder["uuid"].as_str().unwrap().to_string();
    let nowhere = b.dir.path().join("nowhere").to_string_lossy().into_owned();
    let v = run(&b, &admin, json!({"kind": "import_library", "name": pkg, "roots": {&uuid: nowhere}})).await;
    let folder = &v["result"]["folders"][0];
    assert_eq!((folder["missing"].as_u64(), folder["root_exists"].as_bool()), (Some(2), Some(false)), "{folder}");
    assert_eq!(count(&b, "SELECT count(*) FROM models").await, 1, "checking changes nothing");

    // Applying needs an administrator and the confirmation.
    let apply = json!({"kind": "import_library", "name": pkg, "roots": {&uuid: moved.to_string_lossy()}, "apply": true});
    assert_eq!(call(&b.state, "POST", "/api/jobs", Some(&admin), Some(apply.clone())).await.status, StatusCode::BAD_REQUEST);
    let mut confirmed = apply.clone();
    confirmed["confirm"] = json!("REPLACE");
    assert_eq!(call(&b.state, "POST", "/api/jobs", Some(&ed), Some(confirmed.clone())).await.status, StatusCode::FORBIDDEN);
    let v = run(&b, &admin, confirmed).await;
    assert!(v["job"]["message"].as_str().unwrap().ends_with("imported"), "{v}");
    assert_eq!(v["result"]["applied"], true);

    // B is now A's library at its new root; B's users stay.
    let libs = call(&b.state, "GET", "/api/libraries", Some(&ed), None).await.json();
    assert_eq!(libs.to_string().matches("\"root\"").count(), 1, "{libs}");
    assert!(libs.to_string().contains(&serde_json::to_string(&moved.to_string_lossy()).unwrap()), "{libs}");
    assert_eq!(count(&b, "SELECT count(*) FROM models").await, 2);
    assert_eq!(count(&b, "SELECT count(*) FROM models WHERE title = 'Orc'").await, 0);
    let image = count(&b, "SELECT min(id) FROM images").await;
    let r = call(&b.state, "GET", &format!("/api/images/{image}/thumbnail"), Some(&ed), None).await;
    let location = r.headers.get("location").and_then(|l| l.to_str().ok()).unwrap_or_default().to_string();
    let r = call(&b.state, "GET", &location, Some(&ed), None).await;
    assert_eq!(r.status, StatusCode::OK, "the thumbnails came along ({location})");
    assert!(!r.body.is_empty());
    let names: Vec<String> = call(&b.state, "GET", "/api/backups", Some(&admin), None)
        .await
        .json()
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["name"].as_str().unwrap().to_string())
        .collect();
    assert!(names.iter().any(|n| n.ends_with("_pre_import.7z")), "{names:?}");
    assert!(!b.dir.path().join("import").exists(), "the staging folder is gone");

    // While a library is being imported, writes are refused; reads go on.
    b.state.importing.store(true, std::sync::atomic::Ordering::SeqCst);
    let r = call(&b.state, "POST", "/api/models/delete", Some(&ed), Some(json!({"ids": [1]}))).await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(call(&b.state, "GET", "/api/libraries", Some(&ed), None).await.status, StatusCode::OK);
    b.state.importing.store(false, std::sync::atomic::Ordering::SeqCst);
}

/// A package whose records climb out of their library folder, or name anything
/// but an archive (a crafted one, or a compromised remote's), is refused before
/// anything is replaced.
#[tokio::test(flavor = "multi_thread")]
async fn a_package_pointing_outside_its_folders_is_refused() {
    let b = empty_library();
    let admin = b.user("boss", Role::Admin);
    let ed = b.user("ed", Role::Editor);
    let mine = b.dir.path().join("mine");
    write_zip(&mine.join("Orc.zip"), &[("orc.stl", b"solid o\nendsolid\n")]);
    run(&b, &ed, json!({"kind": "crawl", "folder": mine.to_string_lossy(), "pattern": "{title}"})).await;

    // A folder at a root that exists here, and a record naming this server's
    // accounts: from a library folder, or from the data directory as the root.
    for (root, rel) in [(mine.clone(), "../server.db"), (b.dir.path().to_path_buf(), "server.db")] {
        let work = tempfile::tempdir().unwrap();
        let db = work.path().join("models.db");
        stl_core::storage::migrate(&db, &stl_core::storage::Vectors::default()).unwrap();
        let mut c = stl_core::storage::open(&db).unwrap();
        {
            use stl_core::storage::libraries::{Target, create};
            let tx = c.transaction().unwrap();
            let id = create(&tx, &root.to_string_lossy(), Target::New("Mine"), None, None).unwrap();
            tx.execute(
                "INSERT INTO models (title, library_id, rel_path, rel_folder, archive_hash, is_missing, to_print) VALUES ('x', ?1, ?2, '', 'h', 0, 0)",
                rusqlite::params![id, rel],
            )
            .unwrap();
            tx.commit().unwrap();
        }
        let store = stl_core::thumbstore::ThumbStore::open(&work.path().join("thumbs")).unwrap();
        let package = work.path().join("crafted.7z");
        stl_core::backup::write(&c, &store, None, &package, &stl_core::control::Control::new()).unwrap();
        store.close();
        let r = upload(&b, &admin, std::fs::read(&package).unwrap()).await;
        assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.json());
        let pkg = r.json()["name"].as_str().unwrap().to_string();

        for body in [json!({"kind": "import_library", "name": pkg}), json!({"kind": "import_library", "name": pkg, "apply": true, "confirm": "REPLACE"})] {
            let v = finish(&b, &admin, body).await;
            assert_eq!(v["job"]["state"], "failed", "{v}");
            assert!(v["job"]["message"].as_str().unwrap().contains(&format!("models.rel_path {rel:?}")), "{v}");
        }
    }
    assert_eq!(count(&b, "SELECT count(*) FROM models").await, 1, "nothing was replaced");
    assert_eq!(count(&b, "SELECT count(*) FROM models WHERE title = 'Orc'").await, 1);
}

/// A package whose database carries a trigger, or whose settings the settings route would
/// refuse, is refused before anything changes; a table this version does not make is left
/// out of the import.
#[tokio::test(flavor = "multi_thread")]
async fn an_untrusted_package_is_checked_before_it_replaces_the_library() {
    let b = empty_library();
    let admin = b.user("boss", Role::Admin);
    let ed = b.user("ed", Role::Editor);
    let mine = b.dir.path().join("mine");
    write_zip(&mine.join("Orc.zip"), &[("orc.stl", b"solid o\nendsolid\n")]);
    run(&b, &ed, json!({"kind": "crawl", "folder": mine.to_string_lossy(), "pattern": "{title}"})).await;
    let settings_before = std::fs::read(b.dir.path().join("settings.json")).ok();

    // A package of one model in `mine`, with `sql` run on its database and `settings`.
    let package = |sql: &str, settings: &str| {
        let work = tempfile::tempdir().unwrap();
        let db = work.path().join("models.db");
        stl_core::storage::migrate(&db, &stl_core::storage::Vectors::default()).unwrap();
        let mut c = stl_core::storage::open(&db).unwrap();
        {
            use stl_core::storage::libraries::{Target, create};
            let tx = c.transaction().unwrap();
            let id = create(&tx, &mine.to_string_lossy(), Target::New("Mine"), None, None).unwrap();
            tx.execute(
                "INSERT INTO models (title, library_id, rel_path, rel_folder, archive_hash, is_missing, to_print) VALUES ('Imported', ?1, 'Orc.zip', '', 'h', 0, 0)",
                [id],
            )
            .unwrap();
            tx.commit().unwrap();
        }
        c.execute_batch(sql).unwrap();
        let settings_file = work.path().join("settings.json");
        std::fs::write(&settings_file, settings).unwrap();
        let store = stl_core::thumbstore::ThumbStore::open(&work.path().join("thumbs")).unwrap();
        let package = work.path().join("crafted.7z");
        stl_core::backup::write(&c, &store, Some(&settings_file), &package, &stl_core::control::Control::new()).unwrap();
        store.close();
        std::fs::read(&package).unwrap()
    };
    let apply = |pkg: &str| json!({"kind": "import_library", "name": pkg, "apply": true, "confirm": "REPLACE", "backup_first": false});

    for (sql, settings, why) in [
        ("CREATE TRIGGER t AFTER UPDATE ON models BEGIN UPDATE models SET title = 'x'; END;", "{}", "a trigger"),
        ("", r#"{"max_workers": 999}"#, "max_workers is 1 to 64"),
        ("", r#"{"presupport_patterns": ["(unclosed"]}"#, "pattern"),
    ] {
        let r = upload(&b, &admin, package(sql, settings)).await;
        assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.json());
        let pkg = r.json()["name"].as_str().unwrap().to_string();
        let v = finish(&b, &admin, apply(&pkg)).await;
        assert_eq!(v["job"]["state"], "failed", "{why}: {v}");
        assert!(v["job"]["message"].as_str().unwrap().contains(why), "{why}: {v}");
        assert_eq!(count(&b, "SELECT count(*) FROM models WHERE title = 'Orc'").await, 1, "{why}: nothing was replaced");
        assert_eq!(std::fs::read(b.dir.path().join("settings.json")).ok(), settings_before, "{why}: the settings stay");
    }

    // Inert extras: left out, and the rest imported.
    let r = upload(&b, &admin, package("CREATE TABLE notes (a TEXT); INSERT INTO notes VALUES ('x');", r#"{"max_workers": 3, "unknown": 1}"#)).await;
    let pkg = r.json()["name"].as_str().unwrap().to_string();
    let v = finish(&b, &admin, apply(&pkg)).await;
    assert_eq!(v["job"]["state"], "done", "{v}");
    assert_eq!(count(&b, "SELECT count(*) FROM models WHERE title = 'Imported'").await, 1);
    assert_eq!(count(&b, "SELECT count(*) FROM sqlite_schema WHERE name = 'notes'").await, 0, "the extra table stays out");
    let settings: Value = serde_json::from_slice(&std::fs::read(b.dir.path().join("settings.json")).unwrap()).unwrap();
    assert_eq!(settings["max_workers"], 3);
    assert!(settings.get("unknown").is_none(), "only settings this server knows: {settings}");
}

/// A package from before libraries is brought up to date when imported: the
/// thumbnails of the duplicate records it merges away do not come along.
#[tokio::test(flavor = "multi_thread")]
async fn importing_a_package_from_before_libraries_drops_merged_thumbnails() {
    let b = empty_library();
    let admin = b.user("boss", Role::Admin);
    let work = tempfile::tempdir().unwrap();
    let root = b.dir.path().join("archives").to_string_lossy().replace('\\', "/");
    let db = work.path().join("old.db");
    {
        // The layout before libraries; record 3 is record 1 under another spelling,
        // changed later, so the merge keeps it and drops record 1's thumbnail.
        let c = rusqlite::Connection::open(&db).unwrap();
        c.execute_batch(&format!(
            "CREATE TABLE crawled_folders (id INTEGER NOT NULL, path TEXT NOT NULL, pattern TEXT, last_crawled_at DATETIME,
                 archive_count INTEGER, new_count INTEGER, updated_count INTEGER, PRIMARY KEY (id), UNIQUE (path));
             CREATE TABLE models (id INTEGER NOT NULL, title VARCHAR(512), archive_path TEXT NOT NULL,
                 archive_folder VARCHAR(512), archive_hash VARCHAR(64) NOT NULL, warning TEXT, is_missing BOOLEAN DEFAULT '0' NOT NULL,
                 to_print BOOLEAN DEFAULT '0' NOT NULL, description TEXT, updated_at DATETIME, PRIMARY KEY (id), UNIQUE (archive_path));
             CREATE TABLE images (id INTEGER NOT NULL, model_id INTEGER NOT NULL, filename VARCHAR(512), thumbnail_path VARCHAR(512),
                 PRIMARY KEY (id), FOREIGN KEY(model_id) REFERENCES models (id) ON DELETE CASCADE);
             INSERT INTO crawled_folders (path, pattern, archive_count) VALUES ('{root}', '{{title}}', 2);
             INSERT INTO models (id, title, archive_path, archive_folder, archive_hash, updated_at) VALUES
                 (1, 'A', '{root}/Studio/a.zip', '{root}/Studio', 'h1', '2020-01-01'),
                 (2, 'B', '{root}/Studio/b.zip', '{root}/Studio', 'h2', NULL),
                 (3, 'A', '{root}/./Studio/a.zip', '{root}/Studio', 'h1', '2024-01-01');
             INSERT INTO images (id, model_id, filename, thumbnail_path) VALUES (1, 1, 'a.png', '1'), (2, 2, 'b.png', '2'), (3, 3, 'a.png', '3');"
        ))
        .unwrap();
        let store = stl_core::thumbstore::ThumbStore::open(&work.path().join("thumbs")).unwrap();
        store.put_many(&[(1, b"\xff\xd8one".as_slice()), (2, b"\xff\xd8two"), (3, b"\xff\xd8three")]).unwrap();
        let package = work.path().join("old.7z");
        stl_core::backup::write(&c, &store, None, &package, &stl_core::control::Control::new()).unwrap();
        store.close();
        let r = upload(&b, &admin, std::fs::read(&package).unwrap()).await;
        assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.json());
        let pkg = r.json()["name"].as_str().unwrap().to_string();
        let v = run(&b, &admin, json!({"kind": "import_library", "name": pkg, "apply": true, "confirm": "REPLACE"})).await;
        assert_eq!(v["result"]["applied"], true, "{v}");
    }
    assert_eq!(count(&b, "SELECT count(*) FROM models").await, 2, "the duplicate was merged");
    let kept: Vec<u64> = b.state.thumbs.get_many(&[1, 2, 3]).unwrap().into_iter().map(|(id, _)| id).collect();
    assert_eq!(kept, [2, 3], "record 1's thumbnail was dropped");
}

#[tokio::test(flavor = "multi_thread")]
async fn scheduled_backups_run_when_due_and_keep_the_newest() {
    let (lib, _ed, _root) = library().await;
    let admin = lib.user("admin", Role::Admin);
    let dir = lib.dir.path().join("backups");
    std::fs::create_dir_all(&dir).unwrap();
    // An older scheduled backup, and one made by hand: only the first may go.
    std::fs::write(dir.join("stlLibrary_backup_20200101_030000_auto.7z"), b"old").unwrap();
    std::fs::write(dir.join("stlLibrary_backup_20200101_120000.7z"), b"by hand").unwrap();
    let body = json!({"backup_schedule": "daily", "backup_hour": 0, "backup_keep": 1});
    let r = call(&lib.state, "PATCH", "/api/settings/library", Some(&admin), Some(body)).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.json());
    assert_eq!(r.json()["backup_schedule"], "daily");
    let r = call(&lib.state, "PATCH", "/api/settings/library", Some(&admin), Some(json!({"backup_hour": 24}))).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);

    stl_server::backup_schedule::start_every(&lib.state, Duration::from_millis(50));
    let names = || {
        // Finished backups only: one being written has scratch files beside it.
        let mut n: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with("stlLibrary_backup_") && n.ends_with(".7z"))
            .collect();
        n.sort();
        n
    };
    let mut made = Vec::new();
    for _ in 0..300 {
        made = names();
        if made.len() == 2 && !made.contains(&"stlLibrary_backup_20200101_030000_auto.7z".to_string()) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(made.len(), 2, "{made:?}");
    assert_eq!(made[0], "stlLibrary_backup_20200101_120000.7z", "the backup made by hand stays");
    assert!(made[1].ends_with("_auto.7z"), "{made:?}");

    // Once made, no other is due until the next day.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let jobs = call(&lib.state, "GET", "/api/jobs", Some(&admin), None).await.json();
    let backups: Vec<&Value> = jobs.as_array().unwrap().iter().filter(|j| j["kind"] == "backup").collect();
    assert_eq!(backups.len(), 1, "{jobs}");
    assert_eq!(backups[0]["user"], stl_server::backup_schedule::USER);
}

/// A scheduled backup that fails is not queued again every minute, but the next day.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_scheduled_backup_waits_for_the_next_day() {
    let (lib, _ed, _root) = library().await;
    let admin = lib.user("admin", Role::Admin);
    std::fs::write(lib.dir.path().join("backups"), b"a file: no backup can be written").unwrap();
    for (schedule, weekday) in [("daily", 0), ("weekly", 2)] {
        let body = json!({"backup_schedule": schedule, "backup_hour": 0, "backup_weekday": weekday});
        let r = call(&lib.state, "PATCH", "/api/settings/library", Some(&admin), Some(body)).await;
        assert_eq!(r.status, StatusCode::OK, "{:?}", r.json());
    }
    let failed = async || {
        let jobs = call(&lib.state, "GET", "/api/jobs", Some(&admin), None).await.json();
        jobs.as_array().unwrap().iter().filter(|j| j["kind"] == "backup" && j["state"] == "failed").count()
    };
    let wait_for = async |n: usize| {
        for _ in 0..200 {
            if failed().await >= n {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        // Many more looks at the schedule.
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert_eq!(failed().await, n);
    };
    stl_server::backup_schedule::start_every(&lib.state, Duration::from_millis(20));
    wait_for(1).await;
    lib.state.backup_tried.fetch_sub(86_400, std::sync::atomic::Ordering::Relaxed);
    wait_for(2).await;
}
