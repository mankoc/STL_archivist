//! Security headers on the web client's pages, its files and the API.

mod common;

use axum::http::{StatusCode, header};
use common::{call, library_with};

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
