//! Database Maintenance: record lists, Search in Folder, Find Moved in DB and
//! Merge Moved, duplicate entries, removal and the warning re-checks.

use std::io::Write;
use std::path::Path;
use std::time::Duration;

use axum::http::StatusCode;
use crate::common::{TestLib, call, empty_library};
use serde_json::{Value, json};
use stl_server::accounts::Role;

fn png(rgb: [u8; 3]) -> Vec<u8> {
    let img = image::RgbImage::from_pixel(40, 30, image::Rgb(rgb));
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

fn rows(v: &Value) -> &Vec<Value> {
    assert_eq!(v["result"]["type"], "records", "{v}");
    v["result"]["rows"].as_array().unwrap()
}

fn scalar<T: rusqlite::types::FromSql>(lib: &TestLib, sql: &str) -> T {
    lib.state.db.with(|c| c.query_row(sql, [], |r| r.get(0))).unwrap()
}

fn path_s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// `archives/Studio/{Dragon,Knight}.zip` (Knight has no image), crawled.
async fn library() -> (TestLib, String, std::path::PathBuf) {
    let lib = empty_library();
    let ed = lib.user("ed", Role::Editor);
    let root = lib.dir.path().join("archives");
    write_zip(&root.join("Studio").join("Dragon.zip"), &[("dragon.stl", b"solid d\nendsolid\n"), ("render.png", &png([200, 0, 0]))]);
    write_zip(&root.join("Studio").join("Knight.zip"), &[("knight.stl", b"solid k\nendsolid\n")]);
    run(&lib, &ed, json!({"kind": "crawl", "folder": path_s(&root), "pattern": "{sculptor}/{title}"})).await;
    (lib, ed, root)
}

#[tokio::test(flavor = "multi_thread")]
async fn verify_search_folder_and_merge_moved() {
    let (lib, ed, root) = library().await;
    let knight: i64 = scalar(&lib, "SELECT id FROM models WHERE title = 'Knight'");
    lib.state.db.with(|c| c.execute("UPDATE models SET title = 'Sir Knight' WHERE id = ?1", [knight])).unwrap();

    // The archive moves out of the library: Verify lists it as missing.
    let away = lib.dir.path().join("away");
    std::fs::create_dir_all(&away).unwrap();
    std::fs::rename(root.join("Studio").join("Knight.zip"), away.join("Knight.zip")).unwrap();
    let v = run(&lib, &ed, json!({"kind": "verify_archives"})).await;
    let missing = rows(&v);
    assert_eq!(missing.len(), 1, "only problems are listed: {missing:?}");
    assert_eq!((missing[0]["id"].as_i64(), missing[0]["status"].as_str()), (Some(knight), Some("Missing")));

    // Editors may only search inside the library's folders; a missing folder is refused.
    let outside = tempfile::tempdir().unwrap();
    let r = call(&lib.state, "POST", "/api/jobs", Some(&ed), Some(json!({"kind": "search_folder", "folder": path_s(outside.path()), "ids": [knight]}))).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "{:?}", r.json());
    let gone = path_s(&lib.dir.path().join("nowhere"));
    let r = call(&lib.state, "POST", "/api/jobs", Some(&ed), Some(json!({"kind": "search_folder", "folder": gone, "ids": [knight]}))).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);

    // Search in Folder finds it by content hash and points the record there.
    let v = run(&lib, &ed, json!({"kind": "search_folder", "folder": path_s(&away), "ids": [knight]})).await;
    assert_eq!(v["job"]["message"], "1 archive(s) found and relocated");
    let found = rows(&v);
    assert_eq!((found[0]["status"].as_str(), found[0]["match_path"].as_str()), (Some("Found"), Some(path_s(&away.join("Knight.zip")).as_str())));
    let path: String = scalar(&lib, &format!("SELECT archive_path FROM models_view WHERE id = {knight}"));
    assert_eq!(path, path_s(&away.join("Knight.zip")));

    // A copy is crawled elsewhere (a second record), then the original goes away.
    let elsewhere = lib.dir.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::copy(away.join("Knight.zip"), elsewhere.join("Knight.zip")).unwrap();
    run(&lib, &ed, json!({"kind": "crawl", "folder": path_s(&elsewhere)})).await;
    assert_eq!(scalar::<i64>(&lib, "SELECT count(*) FROM models"), 3);
    std::fs::remove_file(away.join("Knight.zip")).unwrap();

    // Search in Folder leaves an archive to the record it has, and goes on with the others.
    let dragon: i64 = scalar(&lib, "SELECT id FROM models WHERE title = 'Dragon'");
    std::fs::rename(root.join("Studio").join("Dragon.zip"), elsewhere.join("Dragon.zip")).unwrap();
    let v = run(&lib, &ed, json!({"kind": "search_folder", "folder": path_s(&elsewhere), "ids": [knight, dragon]})).await;
    assert_eq!(v["job"]["message"], "1 archive(s) found and relocated", "{v}");
    assert_eq!(rows(&v)[0]["id"], dragon);
    assert!(v["log"].to_string().contains("Knight.zip is in the library already"), "{}", v["log"]);
    let path: String = scalar(&lib, &format!("SELECT archive_path FROM models_view WHERE id = {knight}"));
    assert_eq!(path, path_s(&away.join("Knight.zip")), "as it was");

    let v = run(&lib, &ed, json!({"kind": "find_moved", "ids": [knight]})).await;
    let moved = rows(&v);
    assert_eq!(moved.len(), 1);
    assert_eq!((moved[0]["status"].as_str(), moved[0]["match_path"].as_str()), (Some("Moved (in DB)"), Some(path_s(&elsewhere.join("Knight.zip")).as_str())));

    // Merging keeps the edited metadata at the new location.
    let r = call(&lib.state, "POST", "/api/maintenance/merge-moved", Some(&ed),
        Some(json!({"items": [{"id": knight, "path": moved[0]["match_path"]}]}))).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.json());
    assert_eq!(r.json(), json!({"merged": 1, "errors": 0}));
    assert_eq!(scalar::<i64>(&lib, "SELECT count(*) FROM models"), 2);
    let title: String = scalar(&lib, &format!("SELECT title FROM models_view WHERE archive_path = '{}'", path_s(&elsewhere.join("Knight.zip")).replace('\'', "''")));
    assert_eq!(title, "Sir Knight");
}

#[tokio::test(flavor = "multi_thread")]
async fn duplicate_entries_and_removal() {
    let (lib, ed, root) = library().await;
    let copy = lib.dir.path().join("copy");
    std::fs::create_dir_all(&copy).unwrap();
    std::fs::copy(root.join("Studio").join("Dragon.zip"), copy.join("Dragon.zip")).unwrap();
    run(&lib, &ed, json!({"kind": "crawl", "folder": path_s(&copy)})).await;

    let v = run(&lib, &ed, json!({"kind": "find_duplicate_entries"})).await;
    let dups = rows(&v);
    assert_eq!(dups.len(), 2, "{dups:?}");
    assert!(dups.iter().all(|r| r["status"] == "Duplicate" && !r["match_path"].as_str().unwrap().is_empty()));

    let id = dups[1]["id"].as_i64().unwrap();
    let viewer = lib.user("vi", Role::Viewer);
    let r = call(&lib.state, "POST", "/api/maintenance/remove", Some(&viewer), Some(json!({"ids": [id]}))).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    let r = call(&lib.state, "POST", "/api/maintenance/remove", Some(&ed), Some(json!({"ids": [id]}))).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.json());
    assert_eq!(r.json()["removed"], 1);
    assert_eq!(scalar::<i64>(&lib, "SELECT count(*) FROM models"), 2);
    let v = run(&lib, &ed, json!({"kind": "find_duplicate_entries"})).await;
    assert!(rows(&v).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn warning_rechecks() {
    let (lib, ed, _root) = library().await;
    // Stale lines: Dragon has an image; a retired line sits on Knight.
    lib.state
        .db
        .with(|c| {
            c.execute("UPDATE models SET warning = 'Archive without images' WHERE title = 'Dragon'", [])?;
            c.execute("UPDATE models SET warning = 'Archive with supports' WHERE title = 'Knight'", [])
        })
        .unwrap();

    let v = run(&lib, &ed, json!({"kind": "recheck_warnings", "warning": "no_images"})).await;
    assert_eq!(v["job"]["message"], "1 cleared, 1 added, 0 skipped (missing or unreadable)");
    let dragon: Option<String> = scalar(&lib, "SELECT warning FROM models WHERE title = 'Dragon'");
    assert_eq!(dragon, None);
    let knight: Option<String> = scalar(&lib, "SELECT warning FROM models WHERE title = 'Knight'");
    assert_eq!(knight.as_deref(), Some("Archive without images\nArchive with supports"), "unknown lines last");

    let v = run(&lib, &ed, json!({"kind": "recheck_warnings", "warning": "presupported"})).await;
    assert_eq!(v["job"]["message"], "1 cleared, 0 added, 0 skipped (missing or unreadable)");
    let knight: Option<String> = scalar(&lib, "SELECT warning FROM models WHERE title = 'Knight'");
    assert_eq!(knight.as_deref(), Some("Archive without images"));

    // An image added by hand (a name the archive's file list lacks) clears it, as one beside
    // the archive does; one from inside the archive does not.
    let add = |name: &str| {
        lib.state
            .db
            .with(|c| c.execute("INSERT INTO images (model_id, filename) SELECT id, ?1 FROM models WHERE title = 'Knight'", [name]))
            .unwrap()
    };
    let member: String = scalar(&lib, "SELECT a.name FROM archive_files a JOIN models m ON m.id = a.model_id WHERE m.title = 'Knight' LIMIT 1");
    add(&member);
    let v = run(&lib, &ed, json!({"kind": "recheck_warnings", "warning": "no_images"})).await;
    assert_eq!(v["job"]["message"], "0 cleared, 0 added, 0 skipped (missing or unreadable)", "an image from inside the archive");
    add("Knight view.png");
    let v = run(&lib, &ed, json!({"kind": "recheck_warnings", "warning": "no_images"})).await;
    assert_eq!(v["job"]["message"], "1 cleared, 0 added, 0 skipped (missing or unreadable)");
    let knight: Option<String> = scalar(&lib, "SELECT warning FROM models WHERE title = 'Knight'");
    assert_eq!(knight, None);
    lib.state.db.with(|c| c.execute("UPDATE models SET warning = 'Archive without images' WHERE title = 'Knight'", [])).unwrap();
    lib.state.db.with(|c| c.execute("DELETE FROM images WHERE filename = 'Knight view.png'", [])).unwrap();
    add("D:\\minis\\Studio\\cover.jpg");
    let v = run(&lib, &ed, json!({"kind": "recheck_warnings", "warning": "no_images"})).await;
    assert_eq!(v["job"]["message"], "1 cleared, 0 added, 0 skipped (missing or unreadable)", "one beside the archive");

    for bad in [json!({"kind": "recheck_warnings", "warning": "colour"}), json!({"kind": "find_moved", "ids": []})] {
        let r = call(&lib.state, "POST", "/api/jobs", Some(&ed), Some(bad.clone())).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{bad}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn reread_links_and_info_json() {
    let (lib, ed, root) = library().await;
    // The archive gained its link and info.json since the crawl; its title was edited.
    let info = br#"{"name": "Red Dragon", "author": "Sanix", "distributor": "patreon", "tags": ["dragon", "bust"]}"#;
    write_zip(
        &root.join("Studio").join("Dragon.zip"),
        &[("dragon.stl", b"solid d\nendsolid\n"), ("Dragon.url", b"[InternetShortcut]\r\nURL=https://shop.example/dragon\r\n"), ("info.json", info)],
    );
    lib.state.db.with(|c| c.execute("UPDATE models SET title = 'My dragon' WHERE title = 'Dragon'", [])).unwrap();

    let v = run(&lib, &ed, json!({"kind": "reread_links"})).await;
    assert_eq!(v["job"]["message"], "1 updated, 1 unchanged, 0 unreadable");
    let row: (String, String, String, String) = lib
        .state
        .db
        .with(|c| c.query_row("SELECT title, creator, source, url FROM models WHERE url IS NOT NULL", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))))
        .unwrap();
    assert_eq!(row, ("My dragon".into(), "Sanix".into(), "Patreon".into(), "https://shop.example/dragon".into()), "empty fields filled, the edit kept");
    assert_eq!(scalar::<i64>(&lib, "SELECT count(*) FROM model_tags JOIN tags ON tags.id = model_tags.tag_id WHERE tags.name IN ('dragon', 'bust')"), 2);

    let v = run(&lib, &ed, json!({"kind": "reread_links", "overwrite": true})).await;
    assert_eq!(v["job"]["message"], "1 updated, 1 unchanged, 0 unreadable");
    assert_eq!(scalar::<String>(&lib, "SELECT title FROM models WHERE url IS NOT NULL"), "Red Dragon");
    let v = run(&lib, &ed, json!({"kind": "reread_links", "overwrite": true})).await;
    assert_eq!(v["job"]["message"], "0 updated, 2 unchanged, 0 unreadable");
}

/// Render missing previews draws a picture of each model without images from its model file;
/// crawls do it by themselves while `render_previews` is on.
#[tokio::test(flavor = "multi_thread")]
async fn models_without_images_get_a_rendered_picture() {
    let lib = empty_library();
    let ed = lib.user("ed", Role::Editor);
    std::fs::write(lib.dir.path().join("settings.json"), r#"{"render_previews": false}"#).unwrap();
    let stl = b"solid t\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 10 0 0\nvertex 0 0 10\nendloop\nendfacet\nendsolid t\n";
    let root = lib.dir.path().join("archives");
    write_zip(&root.join("Bare.zip"), &[("part.stl", stl)]);
    write_zip(&root.join("Shown.zip"), &[("part.stl", stl), ("render.png", &png([1, 2, 3]))]);
    let v = run(&lib, &ed, json!({"kind": "crawl", "folder": root.to_string_lossy(), "pattern": "{title}"})).await;
    assert_eq!(v["job"]["state"], "done", "{v}");
    assert_eq!(scalar::<i64>(&lib, "SELECT count(*) FROM images"), 1, "the setting is off: only the archive's own image");

    let v = run(&lib, &ed, json!({"kind": "render_previews"})).await;
    assert_eq!(v["job"]["state"], "done", "{v}");
    assert_eq!(v["job"]["message"], "1 of 1 model(s) now have a picture", "{v}");
    let name: String = scalar(&lib, "SELECT i.filename FROM images i JOIN models m ON m.id = i.model_id WHERE m.title = 'Bare'");
    assert_eq!(name, "part.stl (rendered)");
    let warning: Option<String> = scalar(&lib, "SELECT warning FROM models WHERE title = 'Bare'");
    assert!(!warning.unwrap_or_default().contains("Archive without images"));

    let v = run(&lib, &ed, json!({"kind": "render_previews"})).await;
    assert_eq!(v["job"]["message"], "every model has an image", "{v}");
}
