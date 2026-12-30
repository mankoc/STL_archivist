//! Shared test helpers: a temporary library, the router with a peer address,
//! and request shortcuts.
#![allow(dead_code)] // `tools.rs` uses only a few of them

use std::net::SocketAddr;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::connect_info::MockConnectInfo;
use axum::http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::Value;
use stl_server::accounts::{self, Role};
use stl_server::{AppState, Config, Library, app};
use tower::ServiceExt;

pub(crate) const LOCAL: &str = "127.0.0.1:50000";
pub(crate) const REMOTE: &str = "192.0.2.7:50000";

pub(crate) struct TestLib {
    pub dir: tempfile::TempDir,
    pub state: AppState,
}

pub(crate) fn empty_library() -> TestLib {
    library_with(|_| {})
}

/// A temporary library whose configuration `adjust` may change first.
pub(crate) fn library_with(adjust: impl FnOnce(&mut Config)) -> TestLib {
    let dir = tempfile::tempdir().unwrap();
    let mut config = Config {
        data_dir: dir.path().to_path_buf(),
        bind: "127.0.0.1:0".parse().unwrap(),
        unrar: None,
        onnxruntime: None,
        pdfium: None,
        // Editors may crawl anything in the test's directory.
        roots: vec![dir.path().to_string_lossy().into_owned()],
        path_map: vec![],
        web_dir: None,
        ai: Default::default(), components_mirror: None, compute: Default::default(), trusted_proxies: vec![], local_secret: None,
    };
    adjust(&mut config);
    stl_core::thumbstore::use_small_maps();
    let state = Arc::new(Library::open(config).unwrap());
    TestLib { dir, state }
}

impl TestLib {
    /// A user with `role` and a session token for them.
    pub(crate) fn user(&self, name: &str, role: Role) -> String {
        self.state
            .accounts
            .with(|c| {
                let u = accounts::create_user(c, name, "password123", role)?;
                accounts::create_session(c, u.id)
            })
            .unwrap()
    }
}

pub(crate) struct Reply {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

impl Reply {
    pub(crate) fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
}

pub(crate) async fn send_from(state: &AppState, peer: &str, req: Request<Body>) -> Reply {
    let peer: SocketAddr = peer.parse().unwrap();
    let resp = app(state.clone()).layer(MockConnectInfo(peer)).oneshot(req).await.unwrap();
    let (parts, body) = resp.into_parts();
    Reply { status: parts.status, headers: parts.headers, body: body.collect().await.unwrap().to_bytes().to_vec() }
}

pub(crate) fn request(method: &str, uri: &str, token: Option<&str>, body: Option<Value>) -> Request<Body> {
    let mut b = Request::builder().method(method).uri(uri);
    if let Some(t) = token {
        b = b.header(header::AUTHORIZATION, format!("Bearer {t}"));
    }
    match body {
        Some(v) => b.header(header::CONTENT_TYPE, "application/json").body(Body::from(v.to_string())).unwrap(),
        None => b.body(Body::empty()).unwrap(),
    }
}

pub(crate) async fn call(state: &AppState, method: &str, uri: &str, token: Option<&str>, body: Option<Value>) -> Reply {
    send_from(state, LOCAL, request(method, uri, token, body)).await
}

/// A fixture's archive in a library at `root` (made when needed): `(library
/// id, path relative to it, its folder)`, for inserting models by hand.
pub(crate) fn located(tx: &rusqlite::Transaction, root: &str, abs: &str) -> (i64, String, String) {
    let id = stl_core::storage::libraries::create(tx, root, stl_core::storage::libraries::Target::Around, None, None).unwrap();
    let rel = stl_core::relpath::RelPath::from_abs(root, abs).unwrap_or_else(|| panic!("{abs} is not under {root}"));
    (id, rel.as_str().to_string(), rel.folder().to_string())
}
