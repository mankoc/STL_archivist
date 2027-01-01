//! StlArchivist server: the HTTP API
//! over `stl-core`. The server owns the data directory (rule 7 in `docs/data-format.md`):
//! it holds the library lock, migrates the database and opens the thumbnail
//! store once. Accounts live in their own database (`accounts`).
//!
//! Database and store work is blocking; handlers run it on tokio's blocking
//! pool through [`Library::run`].

pub mod accounts;
pub mod ai;
pub mod archive_tools;
pub mod api;
pub mod auth;
pub mod components;
pub mod config;
mod download;
pub mod dupes;
pub mod error;
pub mod health;
pub mod jobs;
pub mod library_settings;
pub mod limits;
pub mod maint;
pub mod backup_schedule;
pub mod monitor;
mod names;
pub mod peer;
pub mod sidecars;
pub mod sync;
pub mod tools;
pub mod updates;
pub mod web_fetch;
pub mod worker;
pub mod workers;

use std::sync::Arc;

use stl_core::lock::LibraryLock;
use stl_core::storage::{self, pool::Pool};
use stl_core::thumbstore::ThumbStore;
use tokio::sync::Semaphore;

pub use config::Config;
pub use error::ApiError;

/// What a library change announces when only table rows differ: nothing in the
/// filter pane changed.
pub const ROWS_CHANGED: &str = "rows";

/// Everything a request handler needs.
pub struct Library {
    pub config: Config,
    pub db: Pool,
    pub thumbs: ThumbStore,
    /// `server.db`: users, sessions, per-user settings.
    pub accounts: Pool,
    /// The desktop app's secret for signing in without an account, until it is used
    /// (`api::auth::local`): once per start.
    pub local_secret: std::sync::Mutex<Option<config::Secret>>,
    pub logins: auth::LoginThrottle,
    pub sidecars: sidecars::SidecarQueue,
    pub jobs: jobs::Jobs,
    pub tools: tools::Tools,
    pub ai: Arc<ai::AiRuntime>,
    /// Connected compute workers (see `workers`).
    pub workers: workers::Workers,
    /// When monitored folders were last checked (see `monitor`).
    pub monitor: monitor::Monitor,
    /// When a scheduled backup was last tried (Unix seconds; see `backup_schedule`).
    pub backup_tried: std::sync::atomic::AtomicI64,
    /// Model viewer loads running at once (`POST /api/models/{id}/view`).
    pub view_loads: Arc<Semaphore>,
    /// Full-size images read at once (`GET /api/images/{id}/original`).
    pub image_loads: Arc<Semaphore>,
    /// Password checks running at once (`POST /api/auth/login`).
    pub password_checks: Semaphore,
    /// An imported library is replacing this one (`import_library`): writes wait.
    pub importing: std::sync::atomic::AtomicBool,
    /// Random, for this run: a sync refuses a "remote" that is this server.
    pub instance: String,
    /// Raised by library changes ([`Library::changed`]): cached answers go stale.
    pub generation: std::sync::atomic::AtomicU64,
    /// The unfiltered filter pane (see `api::filter`).
    pub tree_cache: api::filter::TreeCache,
    /// The parts of the library users are limited to.
    pub limits: limits::Limits,
    /// Check for updates on GitHub.
    pub updates: updates::UpdateChecker,
    _lock: LibraryLock,
}

/// What every handler gets.
pub type AppState = Arc<Library>;

/// The move to libraries is one-way: back the library up first (into
/// `backups/`, named `…_pre_libraries.7z`), and refuse to go on without it.
fn backup_before_libraries(config: &Config, thumbs: &ThumbStore) -> Result<(), String> {
    let db = config.db_path();
    if !db.is_file() {
        return Ok(());
    }
    let conn = storage::open(&db).map_err(|e| format!("database {}: {e}", db.display()))?;
    if !storage::libraries::needs_migration(&conn).map_err(|e| e.to_string())? {
        return Ok(());
    }
    let name = api::backups::new_name().replace(".7z", "_pre_libraries.7z");
    let dest = api::backups::dir(&config.data_dir).join(name);
    let settings = config.data_dir.join(stl_core::backup::SETTINGS_FILE);
    tracing::info!(backup = %dest.display(), "backing up before moving archive paths to libraries");
    stl_core::backup::write(&conn, thumbs, settings.is_file().then_some(settings.as_path()), &dest, &stl_core::control::Control::new())
        .map_err(|e| format!("could not back up the library before moving it to libraries ({e}); nothing was changed"))?;
    Ok(())
}

impl Library {
    /// After a write committed: delete the thumbnails of the store keys `ids` that no
    /// image uses any more ([`stl_core::storage::crawl::drop_unused_thumbs`]: never
    /// `thumbs.delete_many`, which could take a new image's thumbnail). A store that
    /// fails to delete leaves them unused, and is logged.
    pub fn drop_thumbs(&self, ids: &[u64]) -> rusqlite::Result<()> {
        if let Some(e) = self.db.with(|c| storage::crawl::drop_unused_thumbs(c, &self.thumbs, ids))? {
            tracing::warn!("could not delete the thumbnails no image uses any more: {e}");
        }
        Ok(())
    }

    /// Lock the data directory, migrate the database and open the thumbnail store.
    pub fn open(config: Config) -> Result<Library, String> {
        // Crawls and uploads decode AVIF pictures in a helper (once per process).
        tools::isolate_avif();
        let owner = format!("stl-server {}, pid {}", stl_core::VERSION, std::process::id());
        let lock = LibraryLock::acquire(&config.data_dir, &owner).map_err(|e| e.to_string())?;
        let thumbs = ThumbStore::open(&config.thumb_dir())
            .map_err(|e| format!("thumbnail store {}: {e}", config.thumb_dir().display()))?;
        backup_before_libraries(&config, &thumbs)?;
        let mut report = storage::migrate(&config.db_path(), &storage::Vectors::default())
            .map_err(|e| format!("database {}: {e}", config.db_path().display()))?;
        if let Some(p) = &mut report.paths {
            // The merged-away duplicates' thumbnails (taken out: not for the log).
            let refs = std::mem::take(&mut p.thumbnail_refs);
            tracing::warn!(
                libraries = p.libraries,
                extra_libraries = p.extra_libraries,
                models = p.models,
                duplicates_merged = p.duplicates_merged,
                thumbnails_deleted = refs.len(),
                "archive paths moved to libraries (relative paths); the earlier desktop app can no longer open this library"
            );
            let ids: Vec<u64> = storage::crawl::ref_ids(&refs);
            if !ids.is_empty() {
                thumbs.delete_many(&ids).map_err(|e| format!("thumbnail store: {e}"))?;
            }
        }
        tracing::info!(?report, "database ready");
        let accounts_path = config.data_dir.join(accounts::DB_FILE);
        let accounts = Pool::new(&accounts_path);
        accounts
            .with(|c| accounts::ensure_schema(c).and_then(|_| sync::ensure_schema(c)).and_then(|_| ai::ensure_schema(c)))
            .map_err(|e| format!("accounts {}: {e}", accounts_path.display()))?;
        Ok(Library {
            db: Pool::new(&config.db_path()),
            thumbs,
            accounts,
            local_secret: std::sync::Mutex::new(config.local_secret.clone()),
            logins: auth::LoginThrottle::default(),
            sidecars: sidecars::SidecarQueue::default(),
            jobs: jobs::Jobs::default(),
            tools: tools::Tools::default(),
            ai: Arc::default(),
            workers: workers::Workers::default(),
            monitor: monitor::Monitor::default(),
            backup_tried: Default::default(),
            view_loads: Arc::new(Semaphore::new(2)),
            image_loads: Arc::new(Semaphore::new(4)),
            password_checks: Semaphore::new(4),
            importing: Default::default(),
            instance: sync::new_instance(),
            generation: Default::default(),
            tree_cache: Default::default(),
            limits: Default::default(),
            updates: Default::default(),
            config,
            _lock: lock,
        })
    }

    /// Run blocking work `f` on the blocking pool.
    pub async fn run<T: Send + 'static>(
        self: &Arc<Self>,
        f: impl FnOnce(&Library) -> Result<T, ApiError> + Send + 'static,
    ) -> Result<T, ApiError> {
        let lib = Arc::clone(self);
        tokio::task::spawn_blocking(move || f(&lib)).await.map_err(|e| ApiError::internal(format!("task failed: {e}")))?
    }

    /// [`Self::run`] for heavy work, of which only so many run at once: it waits for one of
    /// `places` and keeps it until `f` ends. A client that hangs up ends the request, not `f`.
    pub async fn run_in<T: Send + 'static>(
        self: &Arc<Self>,
        places: &Arc<Semaphore>,
        f: impl FnOnce(&Library) -> Result<T, ApiError> + Send + 'static,
    ) -> Result<T, ApiError> {
        let place = Arc::clone(places).acquire_owned().await.map_err(|e| ApiError::internal(e.to_string()))?;
        self.run(move |lib| {
            let _place = place;
            f(lib)
        })
        .await
    }
}

/// The application router. Serve it with
/// `into_make_service_with_connect_info::<SocketAddr>()`: first-run setup
/// checks the peer address.
pub fn app(state: AppState) -> axum::Router {
    let web = state.config.web_dir();
    let router = api::router(Arc::clone(&state)).with_state(state);
    let router = match web {
        Some(dir) => web_client(router, &dir),
        None => router,
    };
    router
        .layer(compression())
        .layer(axum::middleware::map_request(plain_on_this_computer))
        .layer(axum::middleware::map_response(security_headers))
}

/// `router`, and the web client's files in `dir`, with index.html for its routes (a
/// single-page app).
fn web_client(router: axum::Router, dir: &std::path::Path) -> axum::Router {
    use axum::middleware::map_response;
    use tower_http::services::{ServeDir, ServeFile};
    // One of another build is not found: index.html in its place would be kept as that file.
    let assets = axum::Router::new().fallback_service(ServeDir::new(dir.join("assets"))).layer(map_response(kept_for_good));
    let index = ServeFile::new(dir.join("index.html"));
    let pages = axum::Router::new().fallback_service(ServeDir::new(dir).fallback(index)).layer(map_response(asked_each_time));
    router.nest_service("/assets", assets).fallback_service(pages)
}

/// The build names its files by their content: a browser that has one never asks again.
async fn kept_for_good(mut resp: axum::response::Response) -> axum::response::Response {
    use axum::http::{HeaderValue, StatusCode, header};
    if resp.status().is_success() || resp.status() == StatusCode::NOT_MODIFIED {
        resp.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=31536000, immutable"));
    }
    resp
}

/// index.html and what else keeps its name in every version: the browser asks whether its
/// copy is still right. (Without being told so it may take one for a while, and open the page of the
/// version before.)
async fn asked_each_time(mut resp: axum::response::Response) -> axum::response::Response {
    use axum::http::{HeaderValue, header};
    let h = resp.headers_mut();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    // The page itself is always sent: by its date, that of an older version installed again
    // would pass for unchanged.
    if h.get(header::CONTENT_TYPE).is_some_and(|t| t.as_bytes().starts_with(b"text/html")) {
        h.remove(header::LAST_MODIFIED);
    }
    resp
}

/// A browser on this computer (and with it the desktop app) gets answers as they are: nothing
/// crosses a network, and packing them took most of the time of the larger ones.
async fn plain_on_this_computer(mut req: axum::extract::Request) -> axum::extract::Request {
    let peer = req.extensions().get::<axum::extract::ConnectInfo<std::net::SocketAddr>>();
    if peer.is_some_and(|p| p.ip().is_loopback()) && !auth::proxied(req.headers()) && auth::loopback_host(req.headers(), req.uri()) {
        req.headers_mut().remove(axum::http::header::ACCEPT_ENCODING);
    }
    req
}

/// The web client's Content-Security-Policy. Its exceptions: WebAssembly for the model viewer,
/// inline styles for Mantine's style attributes, the OpenRouter model list (read by the
/// browser in the AI settings), and Tauri's IPC for the desktop window (`ipc:` on Linux and
/// macOS, `http://ipc.localhost` on Windows). The desktop navigates its window to the server
/// and never frames it, so no page may be framed.
pub const CONTENT_SECURITY_POLICY: &str = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; \
    style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; \
    connect-src 'self' https://openrouter.ai ipc: http://ipc.localhost; \
    frame-ancestors 'none'; base-uri 'none'; object-src 'none'; form-action 'self'";

/// Headers that limit the harm of an injection bug and keep other sites from framing the app,
/// on every response (a handler's own value stays).
async fn security_headers(mut resp: axum::response::Response) -> axum::response::Response {
    use axum::http::{HeaderValue, header};
    let h = resp.headers_mut();
    for (name, value) in [
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "same-origin"),
        (header::X_FRAME_OPTIONS, "DENY"),
        (header::CONTENT_SECURITY_POLICY, CONTENT_SECURITY_POLICY),
    ] {
        h.entry(name).or_insert(HeaderValue::from_static(value));
    }
    resp
}

/// JSON, the client's files and the like. Not images and archives, which are
/// compressed already (and a download keeps its size), nor a WebSocket's upgrade.
fn compression() -> tower_http::compression::CompressionLayer<impl tower_http::compression::Predicate> {
    use axum::http::{Extensions, HeaderMap, StatusCode, Version};
    use tower_http::compression::predicate::{DefaultPredicate, NotForContentType};
    use tower_http::compression::{CompressionLayer, CompressionLevel, Predicate};
    let not_an_upgrade = |status: StatusCode, _: Version, _: &HeaderMap, _: &Extensions| status != StatusCode::SWITCHING_PROTOCOLS;
    // The usual level (6) takes up to four times as long to save a tenth more.
    CompressionLayer::new().quality(CompressionLevel::Precise(3)).compress_when(
        DefaultPredicate::new()
            .and(NotForContentType::const_new("application/octet-stream"))
            .and(NotForContentType::const_new("application/x-7z-compressed"))
            .and(not_an_upgrade),
    )
}

/// Serve `app` on `listener` until `stop`, then let the open connections finish: HTTP/1.1
/// (WebSocket upgrades included) with `header_timeout` for a request's headers (and for idling between requests), which
/// `axum::serve` lacks, so a
/// slow or idle client cannot hold a connection for ever.
pub async fn serve(listener: tokio::net::TcpListener, app: axum::Router, stop: tokio_util::sync::CancellationToken, header_timeout: std::time::Duration) {
    use hyper_util::rt::{TokioIo, TokioTimer};
    use tower::ServiceExt;
    let connections = tokio_util::task::TaskTracker::new();
    loop {
        let (socket, remote) = tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok(a) => a,
                Err(e) => {
                    // Out of file handles and the like: wait rather than spin.
                    tracing::warn!("accepting a connection: {e}");
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                    continue;
                }
            },
            () = stop.cancelled() => break,
        };
        let router = app.clone();
        let service = hyper::service::service_fn(move |mut req: hyper::Request<hyper::body::Incoming>| {
            req.extensions_mut().insert(axum::extract::ConnectInfo(remote));
            router.clone().oneshot(req)
        });
        let stop = stop.clone();
        connections.spawn(async move {
            let conn = hyper::server::conn::http1::Builder::new()
                .timer(TokioTimer::new())
                .header_read_timeout(header_timeout)
                .serve_connection(TokioIo::new(socket), service)
                .with_upgrades();
            tokio::pin!(conn);
            let done = tokio::select! {
                done = conn.as_mut() => done,
                () = stop.cancelled() => {
                    conn.as_mut().graceful_shutdown();
                    conn.await
                }
            };
            if let Err(e) = done {
                tracing::debug!(%remote, "connection: {e}");
            }
        });
    }
    connections.close();
    connections.wait().await;
}
