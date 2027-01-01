//! Archive tools on selected models: Show Files, Warning Details, Rescan,
//! Generate Thumbnails and Delete Files; removing files from inside an archive; the model
//! viewer's files.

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

fn scalar<T: rusqlite::types::FromSql>(lib: &TestLib, sql: &str) -> T {
    lib.state.db.with(|c| c.query_row(sql, [], |r| r.get(0))).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn files_warnings_rescan_and_thumbnails() {
    let lib = empty_library();
    let ed = lib.user("ed", Role::Editor);
    std::fs::write(lib.dir.path().join("settings.json"), r#"{"max_thumbnails": 5}"#).unwrap();
    let root = lib.dir.path().join("archives");
    let (red, green) = (png([200, 0, 0]), png([0, 200, 0]));
    write_zip(&root.join("Studio").join("Dragon.zip"), &[("dragon_presupported.stl", b"solid d\nendsolid\n"), ("a.png", &red), ("b.png", &green)]);
    write_zip(&root.join("Studio").join("Knight.zip"), &[("knight.stl", b"solid k\nendsolid\n")]);
    run(&lib, &ed, json!({"kind": "crawl", "folder": root.to_string_lossy(), "pattern": "{sculptor}/{title}"})).await;
    let dragon: i64 = scalar(&lib, "SELECT id FROM models WHERE title = 'Dragon'");
    let knight: i64 = scalar(&lib, "SELECT id FROM models WHERE title = 'Knight'");

    let files = call(&lib.state, "GET", &format!("/api/models/{dragon}/files"), Some(&ed), None).await.json();
    assert_eq!(files[0]["filename"], "dragon_presupported.stl", "{files}");

    // Every file of the archive, with the CRC-32 its catalog records.
    let all = call(&lib.state, "GET", &format!("/api/models/{dragon}/archive-files"), Some(&ed), None).await.json();
    let mut zip = zip::ZipArchive::new(std::fs::File::open(root.join("Studio").join("Dragon.zip")).unwrap()).unwrap();
    let mut want: Vec<Value> = (0..zip.len())
        .map(|i| {
            let f = zip.by_index(i).unwrap();
            let supported = f.name().unwrap().contains("presupported");
            json!({"name": f.name().unwrap(), "size": f.size(), "crc": format!("{:08x}", f.crc32()), "presupported": supported, "not_presupported": false, "supports_found": false})
        })
        .collect();
    want.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    assert_eq!(all, Value::Array(want));

    // Warning Details: the presupported member, and an absence without members.
    let w = call(&lib.state, "GET", &format!("/api/models/{dragon}/warnings"), Some(&ed), None).await.json();
    assert_eq!(w["error"], Value::Null, "{w}");
    assert_eq!(w["sections"][0]["warning"], "Models with presupported stl");
    assert_eq!(w["sections"][0]["members"][0]["name"], "dragon_presupported.stl");
    let w = call(&lib.state, "GET", &format!("/api/models/{knight}/warnings"), Some(&ed), None).await.json();
    assert_eq!(w["sections"][0]["warning"], "Archive without images", "{w}");
    assert_eq!(w["sections"][0]["members"], json!([]));
    assert_eq!(call(&lib.state, "GET", "/api/models/9999/warnings", Some(&ed), None).await.status, StatusCode::NOT_FOUND);
    // From the stored catalog: an archive gone from disk still names its member.
    let moved = lib.dir.path().join("Dragon.zip.away");
    std::fs::rename(root.join("Studio").join("Dragon.zip"), &moved).unwrap();
    let w = call(&lib.state, "GET", &format!("/api/models/{dragon}/warnings"), Some(&ed), None).await.json();
    assert_eq!((&w["error"], &w["sections"][0]["members"][0]["name"]), (&Value::Null, &json!("dragon_presupported.stl")), "{w}");
    std::fs::rename(&moved, root.join("Studio").join("Dragon.zip")).unwrap();

    // Rescan picks up a changed archive: an image now, so the warning goes.
    write_zip(&root.join("Studio").join("Knight.zip"), &[("knight.stl", b"solid k2\nendsolid\n"), ("k.png", &red)]);
    let v = run(&lib, &ed, json!({"kind": "rescan", "ids": [knight]})).await;
    assert_eq!(v["job"]["message"], "1 of 1 model(s) updated");
    let warning: Option<String> = scalar(&lib, &format!("SELECT warning FROM models WHERE id = {knight}"));
    assert_eq!(warning, None);

    // Generate Thumbnails, at most one per model this time.
    let v = run(&lib, &ed, json!({"kind": "generate_thumbnails", "ids": [dragon, knight], "max_thumbnails": 1})).await;
    assert_eq!(v["job"]["message"], "thumbnails generated for 2 of 2 model(s)");
    assert_eq!(scalar::<i64>(&lib, &format!("SELECT count(*) FROM images WHERE model_id = {dragon}")), 1);
    assert_eq!(scalar::<i64>(&lib, &format!("SELECT count(*) FROM images WHERE model_id = {knight}")), 1);
    let image: i64 = scalar(&lib, &format!("SELECT id FROM images WHERE model_id = {dragon}"));
    assert_eq!(lib.state.thumbs.get_many(&[image as u64]).unwrap().len(), 1, "the thumbnail is stored");
}

#[tokio::test(flavor = "multi_thread")]
async fn files_marked_as_not_presupported_stay_so() {
    let lib = empty_library();
    let (ed, viewer) = (lib.user("ed", Role::Editor), lib.user("vi", Role::Viewer));
    let root = lib.dir.path().join("archives");
    let archive = root.join("Knight.zip");
    let (stand, arm) = ("Support/stand.stl", "arm_supported.stl");
    let red = png([200, 0, 0]);
    let first: &[(&str, &[u8])] = &[(stand, b"solid s\nendsolid\n"), (arm, b"solid a\nendsolid\n"), ("a.png", &red)];
    write_zip(&archive, first);
    let crawl = json!({"kind": "crawl", "folder": root.to_string_lossy()});
    run(&lib, &ed, crawl.clone()).await;
    let id: i64 = scalar(&lib, "SELECT id FROM models");
    let state = || (scalar::<Option<String>>(&lib, "SELECT warning FROM models"), scalar::<String>(&lib, "SELECT presupports FROM models"));
    let raised = Some("Models with presupported stl".to_string());
    let url = format!("/api/models/{id}/not-presupported");
    let mark = async |names: &[&str], marked: bool| call(&lib.state, "POST", &url, Some(&ed), Some(json!({"names": names, "marked": marked}))).await.status;
    assert_eq!(state(), (raised.clone(), "Presupported".into()));

    // Editors only, and only files the archive has.
    let body = json!({"names": [arm], "marked": true});
    assert_eq!(call(&lib.state, "POST", &url, Some(&viewer), Some(body.clone())).await.status, StatusCode::FORBIDDEN);
    assert_eq!(call(&lib.state, "POST", "/api/models/9999/not-presupported", Some(&ed), Some(body)).await.status, StatusCode::NOT_FOUND);
    assert_eq!(mark(&["other.stl"], true).await, StatusCode::BAD_REQUEST);

    // One of the two: its presupports go, the warning stays for the other file alone (only a folder's name tells of it).
    assert_eq!(mark(&[arm], true).await, StatusCode::NO_CONTENT);
    assert_eq!(state(), (raised.clone(), "No".into()));
    let w = call(&lib.state, "GET", &format!("/api/models/{id}/warnings"), Some(&ed), None).await.json();
    assert_eq!(w["sections"][0]["members"].as_array().unwrap().iter().map(|m| &m["name"]).collect::<Vec<_>>(), [stand]);
    assert_eq!(mark(&[stand], true).await, StatusCode::NO_CONTENT);
    let clean = (None, "No".to_string());
    assert_eq!(state(), clean);
    let files = call(&lib.state, "GET", &format!("/api/models/{id}/archive-files"), Some(&ed), None).await.json();
    let of = |name: &str| files.as_array().unwrap().iter().find(|f| f["name"] == name).cloned().unwrap();
    assert_eq!((&of(stand)["presupported"], &of(stand)["not_presupported"]), (&json!(true), &json!(true)));
    assert_eq!((&of("a.png")["presupported"], &of("a.png")["not_presupported"]), (&json!(false), &json!(false)));

    // Everything that detects presupports keeps to the marks.
    for job in [
        json!({"kind": "rescan", "ids": [id]}),
        json!({"kind": "recheck_warnings", "warning": "presupported"}),
        json!({"kind": "generate_thumbnails", "ids": [id], "max_thumbnails": 1}),
        json!({"kind": "crawl", "folder": root.to_string_lossy(), "force_rescan": true}),
    ] {
        run(&lib, &ed, job.clone()).await;
        assert_eq!(state(), clean, "{job}");
    }
    // So does a crawl that finds the archive changed, and one that finds it moved.
    write_zip(&archive, &[first[0], first[1], first[2], ("b.png", &red)]);
    let v = run(&lib, &ed, crawl.clone()).await;
    assert_eq!(v["job"]["message"], "0 new, 1 updated, 0 unchanged");
    assert_eq!(state(), clean);
    std::fs::create_dir(root.join("Sub")).unwrap();
    std::fs::rename(&archive, root.join("Sub").join("Knight.zip")).unwrap();
    run(&lib, &ed, json!({"kind": "crawl", "folder": root.to_string_lossy(), "force_rescan": true})).await;
    assert_eq!((scalar::<i64>(&lib, "SELECT id FROM models"), state()), (id, clean));

    // Taken away, both are detected again.
    assert_eq!(mark(&[stand, arm], false).await, StatusCode::NO_CONTENT);
    assert_eq!(state(), (raised, "Presupported".into()));
}

/// A binary STL of `n` pillars (1 mm wide, 7 mm high) under a slab.
fn stl_on_pillars(n: usize) -> Vec<u8> {
    let block = |lo: [f32; 3], hi: [f32; 3]| {
        let c = move |i: usize| [0, 1, 2].map(|k| if i >> k & 1 == 1 { hi[k] } else { lo[k] });
        [[0, 1, 3, 2], [4, 5, 7, 6], [0, 1, 5, 4], [2, 3, 7, 6], [0, 2, 6, 4], [1, 3, 7, 5]]
            .into_iter()
            .flat_map(move |[a, b, d, e]| [[c(a), c(b), c(d)], [c(a), c(d), c(e)]])
    };
    let mut triangles: Vec<[[f32; 3]; 3]> = block([0.0, 0.0, 6.0], [100.0, 20.0, 20.0]).collect();
    for x in (0..n).map(|i| i as f32 * 2.0) {
        triangles.extend(block([x, 5.0, 0.0], [x + 1.0, 6.0, 7.0]));
    }
    let mut out = vec![0; 80];
    out.extend((triangles.len() as u32).to_le_bytes());
    for t in triangles {
        out.extend([0; 12]);
        out.extend(t.iter().flatten().flat_map(|v| v.to_le_bytes()));
        out.extend([0; 2]);
    }
    out
}

#[tokio::test(flavor = "multi_thread")]
async fn supports_are_found_by_shape() {
    let lib = empty_library();
    let (ed, viewer) = (lib.user("ed", Role::Editor), lib.user("vi", Role::Viewer));
    let root = lib.dir.path().join("archives");
    let archive = root.join("Knight.zip");
    let (on_supports, plain, red) = (stl_on_pillars(40), stl_on_pillars(1), png([200, 0, 0]));
    write_zip(&archive, &[("arm.stl", &on_supports), ("leg.stl", &plain), ("base_supported.stl", &plain), ("bad.stl", b"x"), ("__MACOSX/._arm.stl", b"x"), ("a.png", &red)]);
    let crawl = json!({"kind": "crawl", "folder": root.to_string_lossy()});
    run(&lib, &ed, crawl.clone()).await;
    let id: i64 = scalar(&lib, "SELECT id FROM models");
    let mark = async |name: &str| call(&lib.state, "POST", &format!("/api/models/{id}/not-presupported"), Some(&ed), Some(json!({"names": [name], "marked": true}))).await.status;
    // Without the file whose name says it, nothing tells of supports.
    assert_eq!(mark("base_supported.stl").await, StatusCode::NO_CONTENT);
    let state = || (scalar::<Option<String>>(&lib, "SELECT warning FROM models"), scalar::<String>(&lib, "SELECT presupports FROM models"));
    let raised = (Some("Models with presupported stl".to_string()), "Presupported".to_string());
    assert_eq!(state(), (None, "No".into()));

    let check = json!({"kind": "check_supports", "ids": [id]});
    assert_eq!(call(&lib.state, "POST", "/api/jobs", Some(&viewer), Some(check.clone())).await.status, StatusCode::FORBIDDEN);
    assert_eq!(call(&lib.state, "POST", "/api/jobs", Some(&ed), Some(json!({"kind": "check_supports", "ids": []}))).await.status, StatusCode::BAD_REQUEST);
    let v = run(&lib, &ed, check.clone()).await;
    let said = "3 file(s) of 1 model(s) checked: 1 with supports, 1 of them not known from their names; 1 named as supported without any seen (see the log)";
    assert_eq!(v["job"]["message"], said);
    assert_eq!(state(), raised);
    let files = call(&lib.state, "GET", &format!("/api/models/{id}/archive-files"), Some(&ed), None).await.json();
    let found: Vec<&str> = files.as_array().unwrap().iter().filter(|f| f["supports_found"] == true).map(|f| f["name"].as_str().unwrap()).collect();
    assert_eq!(found, ["arm.stl"]);

    // It stays known, until the file in the archive is another.
    for job in [json!({"kind": "rescan", "ids": [id]}), json!({"kind": "recheck_warnings", "warning": "presupported"}), check.clone()] {
        run(&lib, &ed, job.clone()).await;
        assert_eq!(state(), raised, "{job}");
    }
    write_zip(&archive, &[("arm.stl", &on_supports), ("leg.stl", &plain), ("a.png", &red)]);
    run(&lib, &ed, crawl.clone()).await;
    assert_eq!(state(), raised, "the archive changed, the file did not");
    write_zip(&archive, &[("arm.stl", &plain), ("leg.stl", &plain), ("a.png", &red)]);
    run(&lib, &ed, crawl).await;
    assert_eq!(state(), (None, "No".into()));
    assert_eq!(scalar::<i64>(&lib, "SELECT count(*) FROM found_supports"), 0);

    // A person's mark goes before what the check finds.
    write_zip(&archive, &[("arm.stl", &on_supports), ("a.png", &red)]);
    run(&lib, &ed, check.clone()).await;
    assert_eq!(state(), raised);
    run(&lib, &ed, json!({"kind": "rescan", "ids": [id]})).await;
    assert_eq!(mark("arm.stl").await, StatusCode::NO_CONTENT);
    run(&lib, &ed, check).await;
    assert_eq!(state(), (None, "No".into()));
}

#[tokio::test(flavor = "multi_thread")]
async fn viewer_lists_and_loads_model_files() {
    let lib = empty_library();
    let viewer = lib.user("vi", Role::Viewer);
    let root = lib.dir.path().join("archives");
    let triangle: &[u8] = b"solid t\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid t\n";
    let archive = root.join("Studio").join("Dragon.zip");
    write_zip(&archive, &[("parts/Dragon.STL", triangle), ("broken.obj", b"f 1 2 3\n"), ("a.png", &png([1, 2, 3]))]);
    run(&lib, &lib.user("ed", Role::Editor), json!({"kind": "crawl", "folder": root.to_string_lossy()})).await;
    let dragon: i64 = scalar(&lib, "SELECT id FROM models");

    let files = call(&lib.state, "GET", &format!("/api/models/{dragon}/viewable"), Some(&viewer), None).await.json();
    assert_eq!(files, json!([{"name": "broken.obj", "size": 8}, {"name": "parts/Dragon.STL", "size": triangle.len()}]));

    // Several files in one request, each with its scene or why it has none.
    let uri = format!("/api/models/{dragon}/view");
    let r = call(&lib.state, "POST", &uri, Some(&viewer), Some(json!({"names": ["parts/Dragon.STL", "broken.obj", "a.png", "missing.stl"]}))).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.headers["content-type"], "application/octet-stream");
    let bundle = stl_core::view::decode_bundle(&r.body).unwrap();
    assert_eq!(bundle.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["parts/Dragon.STL", "broken.obj", "a.png", "missing.stl"]);
    let scene = meshpeek_core::wire::decode(bundle[0].1.as_ref().unwrap()).unwrap();
    assert_eq!(scene.objects[0].mesh.n_faces(), 1);
    assert!(bundle[1].1.is_err() && bundle[2].1.as_ref().unwrap_err().contains("not a model file"));
    assert!(bundle[3].1.as_ref().unwrap_err().contains("not in the archive"));
    let (state, token) = (&lib.state, viewer.as_str());
    let status = |uri: String, body: Value| async move { call(state, "POST", &uri, Some(token), Some(body)).await.status };
    assert_eq!(status(uri.clone(), json!({"names": []})).await, StatusCode::BAD_REQUEST);
    assert_eq!(status(uri.clone(), json!({"names": ["a.stl", "a.stl"]})).await, StatusCode::BAD_REQUEST);
    assert_eq!(status(uri.clone(), json!({"names": (0..17).map(|i| format!("{i}.stl")).collect::<Vec<_>>()})).await, StatusCode::BAD_REQUEST);
    assert_eq!(status(uri.clone(), json!({"names": ["a.stl"], "other": 1})).await, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(status("/api/models/9999/view".into(), json!({"names": ["a.stl"]})).await, StatusCode::NOT_FOUND);
    assert_eq!(call(&lib.state, "GET", "/api/models/9999/viewable", Some(token), None).await.status, StatusCode::NOT_FOUND);
    std::fs::remove_file(&archive).unwrap();
    assert_eq!(call(&lib.state, "GET", &format!("/api/models/{dragon}/viewable"), Some(token), None).await.status, StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread")]
async fn delete_files_to_the_trash() {
    let lib = empty_library();
    let ed = lib.user("ed", Role::Editor);
    let root = lib.dir.path().join("archives");
    write_zip(&root.join("Studio").join("Dragon.zip"), &[("dragon.stl", b"solid d\nendsolid\n")]);
    run(&lib, &ed, json!({"kind": "crawl", "folder": root.to_string_lossy()})).await;
    let dragon: i64 = scalar(&lib, "SELECT id FROM models");

    // Off by default.
    let v = finish(&lib, &ed, json!({"kind": "delete_files", "ids": [dragon]})).await;
    assert_eq!(v["job"]["state"], "failed", "{v}");
    assert!(root.join("Studio").join("Dragon.zip").is_file());

    // The trash folder is to be used, and none is set.
    std::fs::write(lib.dir.path().join("settings.json"), json!({"allow_file_delete": true}).to_string()).unwrap();
    let v = finish(&lib, &ed, json!({"kind": "delete_files", "ids": [dragon]})).await;
    assert!(v["job"]["message"].as_str().unwrap().contains("no trash folder is set"), "{v}");
    assert!(root.join("Studio").join("Dragon.zip").is_file());

    let trash = lib.dir.path().join("trash");
    let settings = json!({"allow_file_delete": true, "use_trash_folder": true, "trash_folder_path": trash.to_string_lossy()});
    std::fs::write(lib.dir.path().join("settings.json"), settings.to_string()).unwrap();
    let v = run(&lib, &ed, json!({"kind": "delete_files", "ids": [dragon]})).await;
    assert_eq!(v["job"]["message"], "1 archive(s) deleted");
    assert!(!root.join("Studio").join("Dragon.zip").exists());
    assert!(trash.join("Dragon.zip").is_file());
    let note: Value = serde_json::from_str(&std::fs::read_to_string(trash.join("Dragon.zip.json")).unwrap()).unwrap();
    assert!(note["original_path"].as_str().unwrap().ends_with("Dragon.zip"));
    assert_eq!(scalar::<i64>(&lib, "SELECT count(*) FROM models"), 0);

    // Another archive of that name keeps the first one in the trash.
    write_zip(&root.join("Studio").join("Dragon.zip"), &[("dragon.stl", b"solid d2\nendsolid\n")]);
    run(&lib, &ed, json!({"kind": "crawl", "folder": root.to_string_lossy()})).await;
    let again: i64 = scalar(&lib, "SELECT id FROM models");
    let first = std::fs::read(trash.join("Dragon.zip")).unwrap();
    run(&lib, &ed, json!({"kind": "delete_files", "ids": [again]})).await;
    assert_eq!(std::fs::read(trash.join("Dragon.zip")).unwrap(), first, "the first one stays");
    assert!(trash.join("Dragon_1.zip").is_file() && trash.join("Dragon_1.zip.json").is_file());
    assert_eq!(scalar::<i64>(&lib, "SELECT count(*) FROM models"), 0);

    // Nothing deleted: the job fails with the reason, and the record stays.
    write_zip(&root.join("Studio").join("Knight.zip"), &[("knight.stl", b"solid k\nendsolid\n")]);
    run(&lib, &ed, json!({"kind": "crawl", "folder": root.to_string_lossy()})).await;
    let knight: i64 = scalar(&lib, "SELECT id FROM models");
    std::fs::remove_file(root.join("Studio").join("Knight.zip")).unwrap();
    std::fs::create_dir(root.join("Studio").join("Knight.zip")).unwrap();
    std::fs::write(lib.dir.path().join("settings.json"), json!({"allow_file_delete": true, "use_trash_folder": false}).to_string()).unwrap();
    let v = finish(&lib, &ed, json!({"kind": "delete_files", "ids": [knight]})).await;
    assert_eq!(v["job"]["state"], "failed", "{v}");
    assert!(v["job"]["message"].as_str().unwrap().starts_with("could not delete "), "{v}");
    assert_eq!(scalar::<i64>(&lib, "SELECT count(*) FROM models"), 1);
}

/// An archive that is not there may be on a drive that is away: its record stays.
#[tokio::test(flavor = "multi_thread")]
async fn delete_files_keeps_the_record_of_an_archive_out_of_reach() {
    let lib = empty_library();
    let ed = lib.user("ed", Role::Editor);
    let root = lib.dir.path().join("archives");
    write_zip(&root.join("Dragon.zip"), &[("dragon.stl", b"solid d\nendsolid\n")]);
    std::fs::write(lib.dir.path().join("settings.json"), json!({"allow_file_delete": true, "use_trash_folder": false}).to_string()).unwrap();
    run(&lib, &ed, json!({"kind": "crawl", "folder": root.to_string_lossy()})).await;
    let dragon: i64 = scalar(&lib, "SELECT id FROM models");

    let away = lib.dir.path().join("away");
    std::fs::rename(&root, &away).unwrap();
    let v = finish(&lib, &ed, json!({"kind": "delete_files", "ids": [dragon]})).await;
    assert_eq!(v["job"]["state"], "failed", "{v}");
    assert!(v["job"]["message"].as_str().unwrap().contains("not on disk"), "{v}");
    assert_eq!(scalar::<i64>(&lib, "SELECT count(*) FROM models"), 1);

    std::fs::rename(&away, &root).unwrap();
    run(&lib, &ed, json!({"kind": "delete_files", "ids": [dragon]})).await;
    assert!(!root.join("Dragon.zip").exists());
    assert_eq!(scalar::<i64>(&lib, "SELECT count(*) FROM models"), 0);
}

/// Crawls and the check of monitored folders leave out a trash folder inside the library:
/// what was deleted stays so. A record already in it is not judged gone.
#[tokio::test(flavor = "multi_thread")]
async fn a_trash_folder_inside_the_library_is_not_crawled() {
    let lib = empty_library();
    let ed = lib.user("ed", Role::Editor);
    let root = lib.dir.path().join("archives");
    let trash = root.join("Trash");
    write_zip(&root.join("Dragon.zip"), &[("dragon.stl", b"solid d\nendsolid\n")]);
    write_zip(&root.join("Knight.zip"), &[("knight.stl", b"solid k\nendsolid\n")]);
    write_zip(&trash.join("Old.zip"), &[("old.stl", b"solid o\nendsolid\n")]);
    let crawl = json!({"kind": "crawl", "folder": root.to_string_lossy()});
    run(&lib, &ed, crawl.clone()).await;
    assert_eq!(scalar::<i64>(&lib, "SELECT count(*) FROM models"), 3, "no trash folder is set yet");

    // In another spelling than the listing's.
    let named = format!("{}/", trash.to_string_lossy().replace('\\', "/"));
    std::fs::write(lib.dir.path().join("settings.json"), json!({"allow_file_delete": true, "trash_folder_path": named}).to_string()).unwrap();
    let dragon: i64 = scalar(&lib, "SELECT id FROM models WHERE rel_path = 'Dragon.zip'");
    run(&lib, &ed, json!({"kind": "delete_files", "ids": [dragon]})).await;
    assert!(trash.join("Dragon.zip").is_file());

    lib.state.db.with(|c| c.execute("UPDATE libraries SET monitored = 1", [])).unwrap();
    let state = lib.state.clone();
    let queued = tokio::task::spawn_blocking(move || stl_server::monitor::check(&state, true)).await.unwrap();
    assert!(queued.is_empty(), "nothing new to crawl");
    let v = run(&lib, &ed, crawl).await;
    assert_eq!(v["job"]["message"], "0 new, 0 updated, 1 unchanged", "{v}");
    let left: String = scalar(&lib, "SELECT group_concat(rel_path || is_missing) FROM (SELECT * FROM models ORDER BY rel_path)");
    assert_eq!(left, "Knight.zip0,Trash/Old.zip0");
}

#[tokio::test(flavor = "multi_thread")]
async fn files_are_removed_from_inside_an_archive() {
    let lib = empty_library();
    let (admin, ed) = (lib.user("admin", Role::Admin), lib.user("ed", Role::Editor));
    let root = lib.dir.path().join("archives");
    let archive = root.join("Studio").join("Dragon.zip");
    let (red, green) = (png([200, 0, 0]), png([0, 200, 0]));
    write_zip(&archive, &[("sup/dragon_presupported.stl", b"solid s\nendsolid\n"), ("dragon.stl", b"solid d\nendsolid\n"), ("a.png", &red), ("wrong.png", &green)]);
    run(&lib, &ed, json!({"kind": "crawl", "folder": root.to_string_lossy()})).await;
    let dragon: i64 = scalar(&lib, "SELECT id FROM models");
    assert_eq!(scalar::<String>(&lib, "SELECT warning FROM models"), "Models with presupported stl");
    assert_eq!(scalar::<i64>(&lib, "SELECT count(*) FROM images"), 2);
    // Each image names the file it was made from; one added by hand has none.
    lib.state.db.with(|c| c.execute("INSERT INTO images (model_id, filename) VALUES (?1, 'dropped.png')", [dragon])).unwrap();
    let detail = call(&lib.state, "GET", &format!("/api/models/{dragon}"), Some(&ed), None).await.json();
    let sources: Vec<&Value> = detail["images"].as_array().unwrap().iter().map(|i| &i["archive_file"]).collect();
    assert_eq!(sources, [&json!("a.png"), &json!("wrong.png"), &Value::Null], "{detail}");
    lib.state.db.with(|c| c.execute("DELETE FROM images WHERE filename = 'dropped.png'", [])).unwrap();
    lib.state.db.with(|c| c.execute("UPDATE models SET title = 'My dragon'", [])).unwrap();
    let original = std::fs::read(&archive).unwrap();
    let body = json!({"kind": "remove_archive_files", "id": dragon, "names": ["sup/dragon_presupported.stl", "wrong.png"]});

    // Administrators only, and off by default.
    let r = call(&lib.state, "POST", "/api/jobs", Some(&ed), Some(body.clone())).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    let v = finish(&lib, &admin, body.clone()).await;
    assert_eq!(v["job"]["state"], "failed", "{v}");
    assert!(v["job"]["message"].as_str().unwrap().contains("not allowed in Settings"), "{v}");
    let none = json!({"kind": "remove_archive_files", "id": dragon, "names": []});
    assert_eq!(call(&lib.state, "POST", "/api/jobs", Some(&admin), Some(none)).await.status, StatusCode::BAD_REQUEST);
    assert!(std::fs::read(&archive).unwrap() == original);

    let trash = lib.dir.path().join("trash");
    let settings = json!({"allow_archive_edit": true, "trash_folder_path": trash.to_string_lossy()});
    std::fs::write(lib.dir.path().join("settings.json"), settings.to_string()).unwrap();
    // A file the archive does not have: nothing changes.
    let v = finish(&lib, &admin, json!({"kind": "remove_archive_files", "id": dragon, "names": ["dragon.stl", "other.stl"]})).await;
    assert_eq!(v["job"]["state"], "failed", "{v}");
    assert!(std::fs::read(&archive).unwrap() == original);

    let v = run(&lib, &admin, body).await;
    assert!(v["job"]["message"].as_str().unwrap().starts_with("2 file(s) removed"), "{v}");
    let left: Vec<String> = stl_core::archive::list_members(&archive).unwrap().into_iter().map(|m| m.name).collect();
    assert_eq!(left, ["dragon.stl", "a.png"]);
    assert!(std::fs::read(trash.join("Dragon.zip")).unwrap() == original, "the archive as it was");
    assert!(trash.join("Dragon.zip.json").is_file());
    let beside = std::fs::read_dir(archive.parent().unwrap()).unwrap().filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().contains("tmp")).count();
    assert_eq!(beside, 0, "no temporary file stays");

    // The record follows: files, warning, presupports, hash and size, the image; the edited title stays.
    let files = call(&lib.state, "GET", &format!("/api/models/{dragon}/archive-files"), Some(&ed), None).await.json();
    assert_eq!(files.as_array().unwrap().iter().map(|f| f["name"].as_str().unwrap()).collect::<Vec<_>>(), ["a.png", "dragon.stl"]);
    assert_eq!(scalar::<Option<String>>(&lib, "SELECT warning FROM models"), None);
    assert_eq!(scalar::<String>(&lib, "SELECT presupports FROM models"), "No");
    assert_eq!(scalar::<String>(&lib, "SELECT archive_hash FROM models"), stl_core::archive::fingerprint(&archive).unwrap());
    assert_eq!(scalar::<String>(&lib, "SELECT group_concat(filename) FROM images"), "a.png");
    assert_eq!(scalar::<String>(&lib, "SELECT group_concat(filename) FROM stl_files"), "dragon.stl");
    assert_eq!(scalar::<String>(&lib, "SELECT title FROM models"), "My dragon");
    // A crawl finds the archive unchanged.
    let v = run(&lib, &ed, json!({"kind": "crawl", "folder": root.to_string_lossy()})).await;
    assert_eq!(v["job"]["message"], "0 new, 0 updated, 1 unchanged");

    // Without a trash folder nothing is removed: the archive could not be kept.
    let with = |settings: Value| std::fs::write(lib.dir.path().join("settings.json"), settings.to_string()).unwrap();
    let picture = json!({"kind": "remove_archive_files", "id": dragon, "names": ["a.png"]});
    let second = std::fs::read(&archive).unwrap();
    with(json!({"allow_archive_edit": true}));
    let v = finish(&lib, &admin, picture.clone()).await;
    assert_eq!(v["job"]["state"], "failed", "{v}");
    assert!(v["job"]["message"].as_str().unwrap().contains("no trash folder is set"), "{v}");
    assert!(std::fs::read(&archive).unwrap() == second);
    // It is kept even where deleted archives are not.
    with(json!({"allow_archive_edit": true, "use_trash_folder": false, "trash_folder_path": trash.to_string_lossy()}));
    run(&lib, &admin, picture).await;
    assert!(std::fs::read(trash.join("Dragon_1.zip")).unwrap() == second, "beside the first one");
    assert_eq!(stl_core::archive::list_members(&archive).unwrap().len(), 1);
    assert_eq!(scalar::<i64>(&lib, "SELECT count(*) FROM images"), 0);
    assert_eq!(scalar::<String>(&lib, "SELECT warning FROM models"), "Archive without images");
    // The last file: the archive itself would have to go.
    let v = finish(&lib, &admin, json!({"kind": "remove_archive_files", "id": dragon, "names": ["dragon.stl"]})).await;
    assert_eq!(v["job"]["state"], "failed", "{v}");
    assert_eq!(std::fs::read_dir(&trash).unwrap().count(), 4, "two archives and their notes: nothing for the refused one");
}

#[tokio::test(flavor = "multi_thread")]
async fn presupported_files_without_supports_can_stay() {
    let lib = empty_library();
    let (admin, ed) = (lib.user("admin", Role::Admin), lib.user("ed", Role::Editor));
    let root = lib.dir.path().join("archives");
    let archive = root.join("Knight.zip");
    let (on_supports, plain) = (stl_on_pillars(40), stl_on_pillars(1));
    let files: [(&str, &[u8]); 7] = [
        ("arm_supported.stl", &on_supports),
        ("leg_supported.stl", &plain),
        ("bad_supported.stl", b"x"),
        ("marked_supported.stl", &plain),
        ("base.stl", &plain),
        ("knight.lys", b"project"),
        ("body.stl", &plain),
    ];
    write_zip(&archive, &files);
    run(&lib, &ed, json!({"kind": "crawl", "folder": root.to_string_lossy()})).await;
    let id: i64 = scalar(&lib, "SELECT id FROM models");
    let marked = json!({"names": ["marked_supported.stl"], "marked": true});
    assert_eq!(call(&lib.state, "POST", &format!("/api/models/{id}/not-presupported"), Some(&ed), Some(marked)).await.status, StatusCode::NO_CONTENT);
    let trash = lib.dir.path().join("trash");
    std::fs::write(lib.dir.path().join("settings.json"), json!({"allow_archive_edit": true, "trash_folder_path": trash.to_string_lossy()}).to_string()).unwrap();
    let left = || stl_core::archive::list_members(&archive).unwrap().into_iter().map(|m| m.name).collect::<Vec<_>>();
    let remove = |names: &[&str], check: bool| json!({"kind": "remove_archive_files", "id": id, "names": names, "check_supports": check});

    // A file the archive does not have is refused as ever, and nothing changes.
    let v = finish(&lib, &admin, remove(&["arm_supported.stl", "other_supported.stl"], true)).await;
    assert_eq!((v["job"]["state"].as_str(), left().len()), (Some("failed"), 7), "{v}");

    // The one with supports goes, and so do files chosen for another reason or that have no shape to look at.
    let all_but_body: Vec<&str> = files.iter().map(|f| f.0).filter(|n| *n != "body.stl").collect();
    let v = run(&lib, &admin, remove(&all_but_body, true)).await;
    let said = v["job"]["message"].as_str().unwrap();
    assert!(said.starts_with("4 file(s) removed") && said.ends_with("; 2 kept, without supports seen (see the log)"), "{v}");
    assert_eq!(left(), ["leg_supported.stl", "bad_supported.stl", "body.stl"]);
    assert_eq!(scalar::<String>(&lib, "SELECT group_concat(filename) FROM (SELECT filename FROM stl_files ORDER BY filename)"), "bad_supported.stl,body.stl,leg_supported.stl");

    // Nothing left to remove: the archive is not touched, nor copied to the trash folder.
    let before = std::fs::read(&archive).unwrap();
    let v = run(&lib, &admin, remove(&["leg_supported.stl"], true)).await;
    assert_eq!(v["job"]["message"], "0 file(s) removed; 1 kept, without supports seen (see the log)");
    assert!(std::fs::read(&archive).unwrap() == before);
    assert_eq!(std::fs::read_dir(&trash).unwrap().count(), 2);

    // Without the check it goes.
    run(&lib, &admin, remove(&["leg_supported.stl"], false)).await;
    assert_eq!(left(), ["bad_supported.stl", "body.stl"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn warning_importance_sorts_lists_and_exports() {
    let lib = empty_library();
    let ed = lib.user("ed", Role::Editor);
    let root = lib.dir.path().join("archives");
    write_zip(&root.join("Small.zip"), &[("a_supported.stl", &[b' '; 100]), ("a.stl", &[b' '; 5000])]);
    write_zip(&root.join("Large.zip"), &[("b_supported.stl", &[b' '; 700]), ("sup/c.stl", &[b' '; 50]), ("more.zip", &[b' '; 9000])]);
    write_zip(&root.join("None.zip"), &[("c.stl", &[b' '; 100])]);
    run(&lib, &ed, json!({"kind": "crawl", "folder": root.to_string_lossy()})).await;
    let id = |name: &str| scalar::<i64>(&lib, &format!("SELECT id FROM models WHERE rel_path = '{name}.zip'"));
    let (small, large, none) = (id("Small"), id("Large"), id("None"));
    let post = async |uri: &str, body: Value| {
        let r = call(&lib.state, "POST", uri, Some(&ed), Some(body)).await;
        assert_eq!(r.status, StatusCode::OK, "{uri}");
        r
    };
    let presupported = json!({"include": {"warning": ["presupported"]}});
    let sorted = async |filter: &Value, descending: bool| {
        post("/api/models/ids", json!({"filter": filter, "sort": {"column": "warning_importance", "descending": descending}})).await.json()["ids"].clone()
    };
    assert_eq!(sorted(&presupported, true).await, json!([large, small]));
    assert_eq!(sorted(&presupported, false).await, json!([small, large]));
    assert_eq!(sorted(&json!({}), true).await.as_array().unwrap().len(), 3, "without a warning filter: every model, by id");

    let sizes = async |warnings: Value| {
        let rows = post("/api/models/rows", json!({"ids": [small, large, none], "warnings": warnings})).await.json();
        rows["rows"].as_array().unwrap().iter().map(|r| r["warning_importance"].as_i64()).collect::<Vec<_>>()
    };
    assert_eq!(sizes(json!(["presupported"])).await, [Some(100), Some(750), None]);
    assert_eq!(sizes(json!(["presupported", "nested", "unknown"])).await, [Some(100), Some(9750), None]);
    assert_eq!(sizes(json!([])).await, [None, None, None]);

    let export = json!({"query": {"filter": presupported, "sort": {"column": "warning_importance", "descending": true}},
        "format": "csv", "columns": ["id", "warning_importance"], "warnings": ["presupported"]});
    let csv = String::from_utf8(post("/api/models/export", export).await.body).unwrap();
    assert!(csv.ends_with(&format!("{large},750\r\n{small},100\r\n")), "{csv}");
}

#[tokio::test(flavor = "multi_thread")]
async fn presupported_files_of_several_archives_go_in_one_job() {
    let lib = empty_library();
    let (admin, ed) = (lib.user("admin", Role::Admin), lib.user("ed", Role::Editor));
    let root = lib.dir.path().join("archives");
    let stl: &[u8] = b"solid s\nendsolid\n";
    let large = [stl, &vec![b' '; 3 << 20]].concat();
    // Dragon has both kinds, Elf only presupported files, Gone is no longer on disk, and Knight has none.
    write_zip(&root.join("Dragon.zip"), &[("sup/arm.stl", stl), ("sup/arm.lys", b"project"), ("leg_supported.stl", &large), ("tail_supported.stl", stl), ("arm.stl", stl)]);
    write_zip(&root.join("Elf.zip"), &[("elf_supported.stl", stl), ("elf.png", &png([200, 0, 0]))]);
    write_zip(&root.join("Gone.zip"), &[("gone_supported.stl", stl), ("gone.stl", stl)]);
    write_zip(&root.join("Knight.zip"), &[("knight.stl", stl)]);
    run(&lib, &ed, json!({"kind": "crawl", "folder": root.to_string_lossy()})).await;
    let id = |name: &str| scalar::<i64>(&lib, &format!("SELECT id FROM models WHERE rel_path = '{name}.zip'"));
    let (dragon, elf, gone, knight) = (id("Dragon"), id("Elf"), id("Gone"), id("Knight"));
    let marked = json!({"names": ["tail_supported.stl"], "marked": true});
    assert_eq!(call(&lib.state, "POST", &format!("/api/models/{dragon}/not-presupported"), Some(&ed), Some(marked)).await.status, StatusCode::NO_CONTENT);
    lib.state.db.with(|c| c.execute("UPDATE models SET is_missing = 1 WHERE id = ?1", [gone])).unwrap();

    // The files, of the models that have any: no false positives, no slicer projects.
    let mut events = lib.state.jobs.events.subscribe();
    let ids = json!({"ids": [knight, gone, elf, dragon]});
    let r = call(&lib.state, "POST", "/api/models/presupported-files", Some(&ed), Some(ids)).await;
    assert_eq!(r.status, StatusCode::OK);
    let found = r.json();
    let seen: Vec<(i64, Vec<&str>, bool)> = found.as_array().unwrap().iter().map(|a| {
        let names = a["files"].as_array().unwrap().iter().map(|f| f["name"].as_str().unwrap()).collect();
        (a["id"].as_i64().unwrap(), names, a["only_presupported"].as_bool().unwrap())
    }).collect();
    assert_eq!(seen, [(dragon, vec!["leg_supported.stl", "sup/arm.stl"], false), (elf, vec!["elf_supported.stl"], true)]);
    assert!(found[0]["archive_path"].as_str().unwrap().ends_with("Dragon.zip"), "{found}");
    assert_eq!(found[0]["files"][0]["size"], large.len());
    assert!(events.try_recv().is_err(), "a look changes nothing");

    let trash = lib.dir.path().join("trash");
    std::fs::write(lib.dir.path().join("settings.json"), json!({"allow_archive_edit": true, "trash_folder_path": trash.to_string_lossy()}).to_string()).unwrap();
    let remove = |archives: Value| json!({"kind": "remove_files_from_archives", "archives": archives});
    let both = json!({"id": dragon, "names": ["leg_supported.stl", "sup/arm.stl"]});
    let status = async |token: &str, body: Value| call(&lib.state, "POST", "/api/jobs", Some(token), Some(body)).await.status;
    assert_eq!(status(&ed, remove(json!([both]))).await, StatusCode::FORBIDDEN);
    assert_eq!(status(&admin, remove(json!([]))).await, StatusCode::BAD_REQUEST);
    assert_eq!(status(&admin, remove(json!([both, {"id": elf, "names": []}]))).await, StatusCode::BAD_REQUEST);

    // Knight has no such file: it stays as it is, and the archives after it are still done.
    let knight_before = std::fs::read(root.join("Knight.zip")).unwrap();
    let wrong = json!({"id": knight, "names": ["other.stl"]});
    let v = run(&lib, &admin, remove(json!([wrong, both, {"id": elf, "names": ["elf_supported.stl"]}]))).await;
    assert_eq!(v["job"]["message"], "3 file(s) removed from 2 of 3 archive(s), 1 failed (see the log)");
    assert_eq!((&v["job"]["done"], &v["job"]["total"]), (&json!(3), &json!(3)), "megabytes of all the archives, though what goes is not read");
    let last = v["log"].as_array().unwrap().last().unwrap().as_str().unwrap();
    assert!(last.starts_with("ERROR ") && last.contains("Knight.zip: “other.stl” is not in the archive"), "{v}");
    let left = |name: &str| stl_core::archive::list_members(&root.join(name)).unwrap().into_iter().map(|m| m.name).collect::<Vec<_>>();
    assert_eq!(left("Dragon.zip"), ["sup/arm.lys", "tail_supported.stl", "arm.stl"]);
    assert_eq!(left("Elf.zip"), ["elf.png"]);
    assert!(std::fs::read(root.join("Knight.zip")).unwrap() == knight_before);
    assert!(trash.join("Dragon.zip").is_file() && trash.join("Elf.zip").is_file() && !trash.join("Knight.zip").exists());
    assert_eq!(scalar::<i64>(&lib, "SELECT count(*) FROM models WHERE warning LIKE '%presupported%' AND is_missing IS NOT 1"), 0);

    // All of them failed: so did the job.
    let v = finish(&lib, &admin, remove(json!([wrong]))).await;
    assert_eq!(v["job"]["state"], "failed", "{v}");
    assert!(v["job"]["message"].as_str().unwrap().starts_with("1 archive(s) failed (see the log): "), "{v}");
}

#[tokio::test(flavor = "multi_thread")]
async fn sort_files_by_pattern() {
    let lib = empty_library();
    let ed = lib.user("ed", Role::Editor);
    let root = lib.dir.path().join("archives");
    write_zip(&root.join("In").join("Dragon.zip"), &[("dragon.stl", b"solid d\nendsolid\n")]);
    run(&lib, &ed, json!({"kind": "crawl", "folder": root.to_string_lossy(), "pattern": "{sculptor}/{title}"})).await;
    let dragon: i64 = scalar(&lib, "SELECT id FROM models");
    let target = root.join("Sorted");
    std::fs::create_dir_all(&target).unwrap();
    let body = json!({"ids": [dragon], "target_dir": target.to_string_lossy(), "pattern": "{sculptor}/{title}"});
    // The folder's picture goes with its only archive.
    std::fs::write(root.join("In").join("cover.jpg"), b"jpeg").unwrap();

    let rows = call(&lib.state, "POST", "/api/sort/preview", Some(&ed), Some(body.clone())).await.json();
    assert_eq!(rows[0]["status"], "OK", "{rows}");
    assert_eq!(rows[0]["to"], json!(target.join("In").join("Dragon.zip").to_string_lossy()));
    assert_eq!((rows[1]["status"].as_str(), rows[1]["id"].as_i64()), (Some("FILE"), Some(0)));
    assert_eq!(rows[1]["to"], json!(target.join("In").join("cover.jpg").to_string_lossy()));

    // Fields without a value: a text, or left empty.
    let mut empty = body.clone();
    empty["pattern"] = json!("{url}/{sculptor}/{title}");
    let mut text = empty.clone();
    text["missing"] = json!("none");
    let rows = call(&lib.state, "POST", "/api/sort/preview", Some(&ed), Some(text)).await.json();
    assert_eq!(rows[0]["to"], json!(target.join("none").join("In").join("Dragon.zip").to_string_lossy()));
    empty["missing"] = json!("");
    let rows = call(&lib.state, "POST", "/api/sort/preview", Some(&ed), Some(empty.clone())).await.json();
    assert_eq!(rows[0]["to"], json!(target.join("In").join("Dragon.zip").to_string_lossy()));

    // Off by default.
    let mut job = empty;
    job["kind"] = json!("sort_files");
    assert_eq!(finish(&lib, &ed, job.clone()).await["job"]["state"], "failed");
    std::fs::write(lib.dir.path().join("settings.json"), r#"{"file_sorting_enabled": true}"#).unwrap();
    let v = run(&lib, &ed, job).await;
    assert_eq!(v["job"]["message"], "moved 1 archive(s) and 1 other file(s)");
    let path: String = scalar(&lib, "SELECT archive_path FROM models_view");
    assert_eq!(path, target.join("In").join("Dragon.zip").to_string_lossy());
    assert!(Path::new(&path).is_file());
    assert!(!root.join("In").join("Dragon.zip").exists());
    assert!(target.join("In").join("cover.jpg").is_file());
    assert!(!root.join("In").exists(), "the emptied folder (its sidecar left alone) is removed");
}

#[tokio::test(flavor = "multi_thread")]
async fn sorting_follows_and_keeps_folder_patterns() {
    let lib = empty_library();
    std::fs::write(lib.dir.path().join("settings.json"), r#"{"file_sorting_enabled": true, "warn_file_names": true}"#).unwrap();
    let ed = lib.user("ed", Role::Editor);
    let root = lib.dir.path().join("archives");
    for name in ["One", "Two"] {
        write_zip(&root.join("In").join(format!("{name}.zip")), &[("x.stl", name.as_bytes())]);
    }
    run(&lib, &ed, json!({"kind": "crawl", "folder": root.to_string_lossy()})).await;
    let set = async |sql: &str| lib.state.db.with(|c| c.execute_batch(sql)).unwrap();
    set("UPDATE models SET release_year = 2025, release_month = 11, creator = 'New';
         UPDATE models SET creator = 'Known' WHERE title = 'One';
         INSERT INTO folder_patterns (library_id, rel_folder, pattern) SELECT id, 'Known', '{creator}/{date} - {title}' FROM libraries").await;
    let ids: Vec<i64> = ["One", "Two"].iter().map(|t| scalar(&lib, &format!("SELECT id FROM models WHERE title = '{t}'"))).collect();
    let mut body = json!({"ids": ids, "target_dir": root.to_string_lossy(), "pattern": "{creator}/{title} ({date})"});

    let rows = call(&lib.state, "POST", "/api/sort/preview", Some(&ed), Some(body.clone())).await.json();
    assert_eq!(rows[0]["to"], json!(root.join("Known").join("2025-11 - One.zip").to_string_lossy()), "{rows}");
    assert_eq!(rows[0]["pattern"], "{creator}/{date} - {title}");
    assert_eq!(rows[1]["to"], json!(root.join("New").join("Two (2025-11).zip").to_string_lossy()));
    assert_eq!(rows[1]["pattern"], Value::Null);

    body["kind"] = json!("sort_files");
    let v = run(&lib, &ed, body).await;
    assert!(root.join("Known").join("2025-11 - One.zip").is_file() && root.join("New").join("Two (2025-11).zip").is_file());
    let log = v["log"].to_string();
    assert!(log.contains("Pattern kept for") && log.contains("{creator}/{title} ({date})"), "{log}");
    let kept: String = scalar(&lib, "SELECT group_concat(rel_folder || '=' || pattern, ';') FROM (SELECT * FROM folder_patterns ORDER BY rel_folder)");
    assert_eq!(kept, "Known={creator}/{date} - {title};New={creator}/{title} ({date})");
    assert_eq!(scalar::<i64>(&lib, "SELECT count(*) FROM models WHERE warning LIKE '%File name%'"), 0, "sorted names fit their patterns");
}

#[tokio::test(flavor = "multi_thread")]
async fn archives_are_renamed_to_match_their_pattern() {
    let lib = empty_library();
    let settings = |sorting: bool| {
        let s = json!({"file_sorting_enabled": sorting, "warn_file_names": true});
        std::fs::write(lib.dir.path().join("settings.json"), s.to_string()).unwrap();
    };
    settings(false);
    let (ed, viewer) = (lib.user("ed", Role::Editor), lib.user("v", Role::Viewer));
    let root = lib.dir.path().join("archives");
    for name in ["One", "Two", "2025-11 - Three"] {
        write_zip(&root.join("In").join(format!("{name}.zip")), &[("x.stl", name.as_bytes())]);
    }
    run(&lib, &ed, json!({"kind": "crawl", "folder": root.to_string_lossy()})).await;
    lib.state
        .db
        .with(|c| {
            c.execute_batch(
                "UPDATE models SET release_year = 2025, release_month = 11;
                 UPDATE models SET title = 'Three' WHERE title LIKE '%Three';
                 UPDATE models SET release_year = NULL, release_month = NULL WHERE title = 'Two';
                 INSERT INTO folder_patterns (library_id, rel_folder, pattern) SELECT id, 'In', '{creator}/{date} - {title}' FROM libraries",
            )
        })
        .unwrap();
    let ids: Vec<i64> = ["One", "Two", "Three"].iter().map(|t| scalar(&lib, &format!("SELECT id FROM models WHERE title = '{t}'"))).collect();
    let body = json!({"ids": ids});

    assert_eq!(call(&lib.state, "POST", "/api/sort/rename-preview", Some(&viewer), Some(body.clone())).await.status, 403);
    let rows = call(&lib.state, "POST", "/api/sort/rename-preview", Some(&ed), Some(body.clone())).await.json();
    let status: Vec<&str> = rows.as_array().unwrap().iter().map(|r| r["status"].as_str().unwrap()).collect();
    assert_eq!(status, ["OK", "SKIP", "SAME"], "{rows}");
    let renamed = root.join("In").join("2025-11 - One.zip");
    assert_eq!(rows[0]["to"], json!(renamed.to_string_lossy()));
    assert_eq!(rows[0]["pattern"], "{creator}/{date} - {title}");
    assert_eq!(rows[1]["to"], "the name needs: date");
    assert!(!renamed.exists(), "a preview renames nothing");

    // Off by default, as Sort files.
    let job = json!({"kind": "rename_files", "ids": ids});
    assert_eq!(finish(&lib, &ed, job.clone()).await["job"]["state"], "failed");
    assert!(!renamed.exists());
    settings(true);
    let v = run(&lib, &ed, job).await;
    assert_eq!(v["job"]["message"], "renamed 1 archive(s), 1 had their name already, 1 left as they are (see the log)");
    assert!(v["log"].to_string().contains("Renamed: "), "{v}");
    assert!(renamed.is_file() && !root.join("In").join("One.zip").exists() && root.join("In").join("Two.zip").is_file());
    let path: String = scalar(&lib, &format!("SELECT archive_path FROM models_view WHERE id = {}", ids[0]));
    assert_eq!(Path::new(&path), renamed);
    assert_eq!(scalar::<i64>(&lib, "SELECT count(*) FROM models"), 3);
    let warning: Option<String> = scalar(&lib, &format!("SELECT warning FROM models WHERE id = {}", ids[0]));
    assert!(!warning.unwrap_or_default().contains("File name"), "its warning is gone");

    // The archive is still the same model after a crawl.
    run(&lib, &ed, json!({"kind": "crawl", "folder": root.to_string_lossy()})).await;
    assert_eq!(scalar::<i64>(&lib, "SELECT count(*) FROM models WHERE is_missing = 0"), 3);
    assert_eq!(scalar::<String>(&lib, &format!("SELECT title FROM models WHERE id = {}", ids[0])), "One");
}
