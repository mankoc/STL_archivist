//! Security headers on the web client's pages, its files and the API; what browsers may keep of
//! them, and when answers are compressed.

use std::net::SocketAddr;

use axum::extract::ConnectInfo;
use axum::http::{HeaderValue, StatusCode, header};
use crate::common::{TestLib, call, library_with, request, send_from};
use serde_json::json;

#[tokio::test]
async fn every_response_carries_the_security_headers() {
    let web = tempfile::tempdir().unwrap();
    std::fs::write(web.path().join("index.html"), "<!doctype html><title>StlArchivist</title>").unwrap();
    std::fs::write(web.path().join("app.js"), "export {};").unwrap();
    let dir = web.path().to_string_lossy().into_owned();
    let lib = library_with(|c| c.web_dir = Some(dir));
    let token = lib.user("ann", stl_server::accounts::Role::Viewer);

    for (uri, token, status) in [
        ("/", None, StatusCode::OK),
        ("/app.js", None, StatusCode::OK),
        ("/some/route", None, StatusCode::OK), // index.html for the client's routes
        ("/api/auth/status", None, StatusCode::OK),
        ("/api/stats/library", None, StatusCode::UNAUTHORIZED),
        ("/api/stats/library", Some(token.as_str()), StatusCode::OK),
        ("/no-such-file.png", None, StatusCode::OK),
    ] {
        let r = call(&lib.state, "GET", uri, token, None).await;
        assert_eq!(r.status, status, "{uri}");
        let h = |name| r.headers.get(name).and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
        assert_eq!(h(header::X_CONTENT_TYPE_OPTIONS), "nosniff", "{uri}");
        assert_eq!(h(header::REFERRER_POLICY), "same-origin", "{uri}");
        assert_eq!(h(header::X_FRAME_OPTIONS), "DENY", "{uri}");
        let csp = h(header::CONTENT_SECURITY_POLICY);
        assert_eq!(csp, stl_server::CONTENT_SECURITY_POLICY, "{uri}");
        for part in ["default-src 'self'", "frame-ancestors 'none'", "object-src 'none'", "'wasm-unsafe-eval'"] {
            assert!(csp.contains(part), "{uri}: {part} in {csp}");
        }
        assert!(!csp.contains("'unsafe-eval'"), "{csp}");
    }
}

/// A library with a web client: a page, a picture, and a build's file.
fn library_with_client(web: &std::path::Path) -> TestLib {
    std::fs::create_dir(web.join("assets")).unwrap();
    std::fs::write(web.join("index.html"), "<!doctype html><title>StlArchivist</title>").unwrap();
    std::fs::write(web.join("favicon.png"), "png").unwrap();
    std::fs::write(web.join("assets/index-CxT2aiRO.js"), "export const a = 1;\n".repeat(200)).unwrap();
    let dir = web.to_string_lossy().into_owned();
    library_with(|c| c.web_dir = Some(dir))
}

#[tokio::test]
async fn a_browser_keeps_the_files_of_a_build_and_asks_for_the_rest() {
    let web = tempfile::tempdir().unwrap();
    let lib = library_with_client(web.path());
    for (uri, status, kept, dated) in [
        ("/", StatusCode::OK, "no-cache", false),
        ("/index.html", StatusCode::OK, "no-cache", false),
        ("/some/route", StatusCode::OK, "no-cache", false),
        ("/favicon.png", StatusCode::OK, "no-cache", true),
        ("/assets/index-CxT2aiRO.js", StatusCode::OK, "public, max-age=31536000, immutable", true),
        // Of another build: not index.html in its place, to be kept for good.
        ("/assets/index-Gone1234.js", StatusCode::NOT_FOUND, "", false),
        ("/assets/", StatusCode::NOT_FOUND, "", false),
    ] {
        let r = call(&lib.state, "GET", uri, None, None).await;
        assert_eq!(r.status, status, "{uri}");
        assert_eq!(r.headers.get(header::CACHE_CONTROL).map_or("", |v| v.to_str().unwrap()), kept, "{uri}");
        assert_eq!(r.headers.contains_key(header::LAST_MODIFIED), dated, "{uri}");
        assert_eq!(r.headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff", "{uri}");
    }
    // A file the browser has is not sent again.
    let date = call(&lib.state, "GET", "/favicon.png", None, None).await.headers[header::LAST_MODIFIED].clone();
    let mut again = request("GET", "/favicon.png", None, None);
    again.headers_mut().insert(header::IF_MODIFIED_SINCE, date);
    let r = send_from(&lib.state, "192.0.2.7:5000", again).await;
    assert_eq!((r.status, r.headers[header::CACHE_CONTROL].to_str().unwrap()), (StatusCode::NOT_MODIFIED, "no-cache"));
}

/// Answers are compressed for other computers, also those behind a proxy on this one.
#[tokio::test]
async fn answers_for_this_computer_are_sent_as_they_are() {
    let web = tempfile::tempdir().unwrap();
    let lib = library_with_client(web.path());
    let token = lib.user("ann", stl_server::accounts::Role::Viewer);
    let ask = async |peer: &str, headers: &[(&'static str, &'static str)]| {
        let peer: SocketAddr = peer.parse().unwrap();
        let mut packed = Vec::new();
        for (method, uri, body) in [("GET", "/assets/index-CxT2aiRO.js", None), ("POST", "/api/filter-tree", Some(json!({"filter": {}, "show": ["author", "tags", "source", "date", "release"], "counts": true})))] {
            let mut req = request(method, uri, Some(&token), body);
            req.headers_mut().insert(header::ACCEPT_ENCODING, HeaderValue::from_static("gzip, deflate, br"));
            for (name, value) in headers {
                req.headers_mut().insert(*name, HeaderValue::from_static(value));
            }
            req.extensions_mut().insert(ConnectInfo(peer));
            let r = send_from(&lib.state, &peer.to_string(), req).await;
            assert_eq!(r.status, StatusCode::OK, "{uri}");
            packed.push(r.headers.get(header::CONTENT_ENCODING).is_some_and(|v| v == "gzip"));
        }
        packed
    };
    assert_eq!(ask("127.0.0.1:5000", &[("host", "127.0.0.1:8770")]).await, [false, false]);
    assert_eq!(ask("[::1]:5000", &[("host", "localhost:8770")]).await, [false, false]);
    assert_eq!(ask("192.0.2.7:5000", &[("host", "nas:8770")]).await, [true, true]);
    assert_eq!(ask("127.0.0.1:5000", &[("host", "127.0.0.1:8770"), ("x-forwarded-for", "192.0.2.7")]).await, [true, true], "a proxy");
    assert_eq!(ask("127.0.0.1:5000", &[("host", "stl.example.org")]).await, [true, true], "a proxy that says less");
}
