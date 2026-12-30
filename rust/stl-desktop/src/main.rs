//! StlArchivist desktop shell (Phase 7): a native window on an stl-server.
//!
//! The bundled launcher page (`ui/`) lists remembered servers and can start a
//! local library: the `stl-server` beside this program, on a loopback port that
//! stays the library's own: what the window keeps for its pages (their files, the
//! panes' widths) goes by address. Connecting navigates the window to the server, which serves the web
//! client itself. The shell holds no library logic; a server's pages may call
//! only `open_folder`, the MeshPeek and packer ones and the compute worker's
//! commands (granted per server at connect).
//!
//! MeshPeek: when the MeshPeek viewer is installed, "Open in MeshPeek" starts
//! it on a model's archive (or one model file inside it, MeshPeek's
//! `<archive>/<entry>` path). It runs on its own, not ended with the shell.
//! Its program can be chosen (Settings → Account), only in a file dialog: a
//! page never names a program for the shell to run. "Open in packer" starts an
//! archive program (PeaZip, 7-Zip, …) on an archive the same way.
//!
//! The compute worker: on a server's Maintenance page, "Use this computer for
//! AI" hands the shell a worker token, and the shell runs `stl-server worker`
//! for that server (embeddings and AI tags on this machine's GPU), with the
//! components of its folder, which the page can fill with
//! `stl-server components` (the same downloads as a library's Maintenance). It
//! is remembered and started again when the app connects to that server.
//!
//! Links that open a new window (`target="_blank"`, `window.open`): pages of
//! a server the app connected to open in a window of their own (signed in, as
//! the main one); other web pages in the default browser; nothing else opens.
//!
//! Updates: a page names only a version. The shell builds the GitHub address
//! itself, takes only a release newer than this app, and asks in its own dialog.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod programs;
mod secret;
mod update;
mod update_sig;
mod worker;

use std::collections::{BTreeMap, HashSet};
use std::io::BufRead;
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::ipc::CapabilityBuilder;
use tauri::menu::{MenuBuilder, MenuItemBuilder, PredefinedMenuItem, SubmenuBuilder};
use tauri::tray::TrayIconBuilder;
use tauri::webview::NewWindowResponse;
use tauri::{AppHandle, Manager, RunEvent, Url, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

use worker::{Installing, WorkerProc, run_worker};

const USER_GUIDE: &str = "https://github.com/mankoc/STL_archivist/blob/main/docs/user-guide.md";
const CHANGELOG: &str = "https://github.com/mankoc/STL_archivist/blob/main/CHANGELOG.md";
const MAIN: &str = "main";
const ABOUT: &str = "about";
/// The shell's name and version: the window's title until a page names it.
const TITLE: &str = concat!("StlArchivist ", env!("CARGO_PKG_VERSION"));
const SERVERS_FILE: &str = "servers.json";
/// How long the local server gets to stop by itself: a running job can hold it up.
const LOCAL_STOP_TIMEOUT: Duration = Duration::from_secs(15);
/// How long a local server that is still running may take to answer. A first
/// start can be slow (backing a large library up and moving it to libraries),
/// and a server that fails exits, so this only bounds a hung one.
const LOCAL_START_TIMEOUT: Duration = Duration::from_secs(30 * 60);

/// A remembered server.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
struct Server {
    name: String,
    url: String,
}

/// What the shell remembers (`<app config dir>/servers.json`).
#[derive(Debug, Default, Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    servers: Vec<Server>,
    /// The data directory last opened as a local library.
    #[serde(default)]
    local_data_dir: Option<String>,
    /// The server this computer works for, with its worker token.
    #[serde(default)]
    worker: Option<SavedWorker>,
    /// Where the worker's components are (chosen on a server's page).
    #[serde(default)]
    worker_data_dir: Option<String>,
    /// MeshPeek's program, when chosen (else it is looked for).
    #[serde(default)]
    meshpeek_path: Option<String>,
    /// The archive program ("Open in packer"), when chosen (else PeaZip or 7-Zip is looked for).
    #[serde(default)]
    packer_path: Option<String>,
    /// What was opened last: opened again when the app starts.
    #[serde(default)]
    last_opened: Option<Opened>,
    /// Open [`Saved::last_opened`] at start (`None`: yes).
    #[serde(default)]
    open_last_at_start: Option<bool>,
    /// The local library asks for an account and a password, as any server does (`None`:
    /// no, the app signs in to it by itself).
    #[serde(default)]
    local_accounts: Option<bool>,
    /// The port each local library had last, by its data directory. On the same one again the window
    /// finds what it keeps for an address: the page's files, the widths of the panes and the like.
    #[serde(default)]
    local_ports: BTreeMap<String, u16>,
}

/// A library opened from the launcher.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Opened {
    Local { data_dir: String },
    Server { url: String },
}

fn remember_opened(app: &AppHandle, opened: Opened) -> Result<(), String> {
    let mut saved = load_saved(app);
    if let Opened::Local { data_dir } = &opened {
        saved.local_data_dir = Some(data_dir.clone());
    }
    saved.last_opened = Some(opened);
    store_saved(app, &saved)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SavedWorker {
    server: String,
    /// Empty in the file when the credential store keeps it ([`secret`]).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    token: String,
}

struct LocalServer {
    child: Child,
    /// Closing it asks the server to stop (`STL_STOP_WITH_STDIN`).
    stdin: Option<ChildStdin>,
    url: String,
    data_dir: String,
    /// The one-time secret the server was started with (`STL_LOCAL_SECRET`), until the
    /// window traded it for a session (`/api/auth/local`).
    sign_in: Option<String>,
}

/// 32 random bytes as hex: the local server's sign-in secret.
fn new_secret() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::getrandom(&mut bytes).map_err(|e| format!("no random numbers for the sign-in secret: {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

impl Drop for LocalServer {
    fn drop(&mut self) {
        // It writes the sidecars of the latest edits before it ends.
        drop(self.stdin.take());
        let deadline = Instant::now() + LOCAL_STOP_TIMEOUT;
        while Instant::now() < deadline {
            if !matches!(self.child.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Default)]
struct Shell {
    /// The running local server; locked only briefly (the launcher reads it).
    local: Mutex<Option<LocalServer>>,
    /// Held while a local server stops and starts (up to [`LOCAL_START_TIMEOUT`]),
    /// so that one start runs at a time without holding `local`.
    starting: Mutex<()>,
    /// The app is closing: nothing starts the worker again.
    exiting: std::sync::atomic::AtomicBool,
    /// Computers whose network paths the user let server pages open (this run).
    network_hosts: Mutex<HashSet<String>>,
    worker: Mutex<Option<WorkerProc>>,
    installing: Mutex<Option<Installing>>,
    granted: Mutex<HashSet<String>>,
    /// The launcher asked what to open at start (it asks once per run).
    started: std::sync::atomic::AtomicBool,
}

fn saved_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app.path().app_config_dir().map_err(|e| e.to_string())?.join(SERVERS_FILE))
}

fn load_saved(app: &AppHandle) -> Saved {
    let mut saved: Saved = saved_path(app)
        .ok()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    if let Some(w) = saved.worker.as_mut()
        && w.token.is_empty()
    {
        w.token = secret::get().unwrap_or_default();
    }
    saved
}

/// Save `saved`; the worker's token goes to the credential store when there is one (a
/// token still in the file from an older version moves there on the next save).
fn store_saved(app: &AppHandle, saved: &Saved) -> Result<(), String> {
    let path = saved_path(app)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let stored_elsewhere = match &saved.worker {
        Some(w) => !w.token.is_empty() && secret::put(&w.token),
        None => {
            secret::forget();
            false
        }
    };
    write_atomic(&path, &file_form(saved, stored_elsewhere)?).map_err(|e| e.to_string())
}

/// `servers.json`'s text for `saved`: without the worker's token when the store keeps it.
fn file_form(saved: &Saved, token_stored_elsewhere: bool) -> Result<String, String> {
    let mut value = serde_json::to_value(saved).map_err(|e| e.to_string())?;
    if token_stored_elsewhere && let Some(w) = value.get_mut("worker").and_then(serde_json::Value::as_object_mut) {
        w.remove("token");
    }
    serde_json::to_string_pretty(&value).map_err(|e| e.to_string())
}

/// Replace `path` in one step: a crash leaves the old file or the new one, whole.
fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

/// `http(s)://host[:port]` with no path, query or credentials.
fn normalize_url(url: &str) -> Result<Url, String> {
    let u = Url::parse(url.trim()).map_err(|e| format!("{url:?} is not a URL: {e}"))?;
    if !matches!(u.scheme(), "http" | "https") || u.host_str().is_none() || !u.username().is_empty() || u.password().is_some() {
        return Err(format!("{url:?} is not an http(s) server address"));
    }
    Url::parse(&u.origin().ascii_serialization()).map_err(|e| e.to_string())
}

/// Whether an stl-server answers at `base`.
fn reachable(base: &Url, timeout: Duration) -> Result<(), String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(timeout)).build().into();
    let status = base.join("api/auth/status").map_err(|e| e.to_string())?;
    agent.get(status.as_str()).call().map(|_| ()).map_err(|e| format!("no StlArchivist server answers at {base}: {e}"))
}

#[tauri::command]
fn list_servers(app: AppHandle) -> Vec<Server> {
    load_saved(&app).servers
}

/// The servers to remember: names trimmed, addresses normalized, one entry per
/// address. A later entry replaces an earlier one with the same address (so
/// adding a server again moves it last), keeping its name when it has none.
fn server_list(servers: Vec<Server>) -> Result<Vec<Server>, String> {
    let mut list: Vec<Server> = Vec::with_capacity(servers.len());
    for s in servers {
        let mut s = Server { name: s.name.trim().to_string(), url: normalize_url(&s.url)?.to_string() };
        if let Some(i) = list.iter().position(|o| o.url == s.url) {
            let old = list.remove(i);
            if s.name.is_empty() {
                s.name = old.name;
            }
        }
        list.push(s);
    }
    Ok(list)
}

#[tauri::command]
fn save_servers(app: AppHandle, servers: Vec<Server>) -> Result<(), String> {
    let mut saved = load_saved(&app);
    saved.servers = server_list(servers)?;
    store_saved(&app, &saved)
}

/// What a server's pages may call.
const SERVER_PERMISSIONS: &[&str] = &[
    "allow-open-folder",
    "allow-meshpeek-state",
    "allow-pick-meshpeek",
    "allow-clear-meshpeek",
    "allow-open-in-meshpeek",
    "allow-packer-state",
    "allow-pick-packer",
    "allow-clear-packer",
    "allow-open-in-packer",
    "allow-install-update",
    "allow-start-worker",
    "allow-stop-worker",
    "allow-worker-state",
    "allow-worker-components",
    "allow-change-worker-components",
    "allow-worker-install-state",
    "allow-pick-worker-folder",
];

/// Let `origin`'s pages call [`SERVER_PERMISSIONS`] (and nothing else).
fn grant(app: &AppHandle, shell: &Shell, origin: &Url) -> Result<(), String> {
    let key = origin.as_str().trim_end_matches('/').to_string();
    let mut granted = shell.granted.lock().unwrap_or_else(|e| e.into_inner());
    if granted.contains(&key) {
        return Ok(());
    }
    let id = format!("server-{}", granted.len() + 1);
    let cap = SERVER_PERMISSIONS.iter().fold(CapabilityBuilder::new(id).remote(format!("{key}/*")).window(MAIN), |c, p| c.permission(*p));
    app.add_capability(cap).map_err(|e| e.to_string())?;
    granted.insert(key);
    Ok(())
}

/// Where a link opening a new window goes (see the module notes).
#[derive(Debug, PartialEq)]
enum NewWindow {
    /// A page of a connected server (`servers`: [`Shell::granted`]'s origins).
    App,
    Browser,
    Refused,
}

fn new_window_target(url: &Url, servers: &HashSet<String>) -> NewWindow {
    if !matches!(url.scheme(), "http" | "https") {
        return NewWindow::Refused;
    }
    if servers.contains(&url.origin().ascii_serialization()) { NewWindow::App } else { NewWindow::Browser }
}

/// Where the main window may go: the launcher (the app's own pages), a connected server
/// (`servers`: [`Shell::granted`]'s origins) and its `blob:` pages, `about:blank`. Another web
/// address opens in the browser: a server page cannot show some other site in the app's
/// own window (where it could ask for a password).
fn navigation_target(url: &Url, servers: &HashSet<String>) -> NewWindow {
    let launcher = url.scheme() == "tauri" || (matches!(url.scheme(), "http" | "https") && url.host_str() == Some("tauri.localhost"));
    if launcher || url.as_str() == "about:blank" {
        return NewWindow::App;
    }
    match url.scheme() {
        "http" | "https" | "blob" if servers.contains(&url.origin().ascii_serialization()) => NewWindow::App,
        "http" | "https" => NewWindow::Browser,
        _ => NewWindow::Refused,
    }
}

fn navigate(app: &AppHandle, url: Url) -> Result<(), String> {
    let window = app.get_webview_window(MAIN).ok_or("the window is closed")?;
    window.navigate(url).map_err(|e| e.to_string())?;
    let _ = window.show();
    let _ = window.set_focus();
    Ok(())
}

/// Open the web client of the server at `url`.
#[tauri::command]
async fn connect(app: AppHandle, url: String) -> Result<(), String> {
    let base = normalize_url(&url)?;
    let probe = base.clone();
    tauri::async_runtime::spawn_blocking(move || reachable(&probe, Duration::from_secs(5))).await.map_err(|e| e.to_string())??;
    grant(&app, &app.state::<Shell>(), &base)?;
    navigate(&app, base.clone())?;
    remember_opened(&app, Opened::Server { url: base.to_string() })?;
    // This computer works for this server: start its worker again.
    if let Some(w) = load_saved(&app).worker.filter(|w| w.server == base.as_str()) {
        let app2 = app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            if let Err(e) = run_worker(&app2, &w.server, &w.token) {
                eprintln!("compute worker: {e}");
            }
        });
    }
    Ok(())
}

/// The `stl-server` program: beside this one (the Windows installer, or
/// `target/<profile>`), else among the Linux package's resources.
fn server_exe() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    server_candidates(&exe)
        .into_iter()
        .find(|p| p.is_file())
        .ok_or_else(|| format!("stl-server was not found beside {}", exe.display()))
}

/// Where `stl-server` may be for the program at `exe`. The .deb puts this program in
/// `/usr/bin` and its resources (the server and the web client) in `/usr/lib/<product>`.
fn server_candidates(exe: &Path) -> Vec<PathBuf> {
    let name = if cfg!(windows) { "stl-server.exe" } else { "stl-server" };
    let dir = exe.parent().unwrap_or(Path::new("."));
    let mut out = vec![dir.join(name)];
    if !cfg!(windows) {
        out.push(dir.join("../lib/StlArchivist").join(name));
    }
    out
}

/// `port`, when nothing listens on it (0: any free one).
fn free_port(port: u16) -> Result<u16, String> {
    let l = std::net::TcpListener::bind(("127.0.0.1", port)).map_err(|e| e.to_string())?;
    Ok(l.local_addr().map_err(|e| e.to_string())?.port())
}

/// The port for the library in `data_dir`: the one it had (`ports`: [`Saved::local_ports`]), or a
/// free one when something else uses that. Never one that another library had: the window
/// would take what it keeps of that one for this one's.
fn library_port(ports: &BTreeMap<String, u16>, data_dir: &str) -> Result<u16, String> {
    if let Some(port) = ports.get(data_dir).and_then(|port| free_port(*port).ok()) {
        return Ok(port);
    }
    loop {
        let port = free_port(0)?;
        if !ports.values().any(|p| *p == port) {
            return Ok(port);
        }
    }
}

/// The last lines of the local server's log, for an error message.
fn log_tail(path: &Path) -> String {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(3)..].join("\n")
}

fn spawn_local(app: &AppHandle, data_dir: &str, sign_in: Option<String>) -> Result<LocalServer, String> {
    let exe = server_exe()?;
    let port = library_port(&load_saved(app).local_ports, data_dir)?;
    let log_dir = app.path().app_log_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&log_dir).map_err(|e| e.to_string())?;
    let log_path = log_dir.join("stl-server.log");
    // The last run's log survives one start, for when that run crashed.
    let _ = std::fs::rename(&log_path, log_dir.join("stl-server.previous.log"));
    let log = std::fs::File::create(&log_path).map_err(|e| e.to_string())?;
    let mut cmd = Command::new(&exe);
    cmd.args(["--data-dir", data_dir, "--bind", &format!("127.0.0.1:{port}")])
        .env("NO_COLOR", "1")
        .env("STL_STOP_WITH_STDIN", "1")
        .stdin(Stdio::piped())
        .stdout(log.try_clone().map_err(|e| e.to_string())?)
        .stderr(log);
    // In the environment, not on the command line, where other users' programs can read it.
    if let Some(secret) = &sign_in {
        cmd.env("STL_LOCAL_SECRET", secret);
    }
    stl_proc::no_window(&mut cmd);
    let mut child = cmd.spawn().map_err(|e| format!("cannot start {}: {e}", exe.display()))?;
    // Even if this shell crashes, the server (and its library lock) goes with it.
    stl_proc::end_with_parent(&child);
    let stdin = child.stdin.take();
    let stopped = || child.try_wait().ok().flatten().map(|status| format!("the local server stopped ({status})"));
    match wait_for_local(port, LOCAL_START_TIMEOUT, stopped) {
        Ok(url) => {
            let mut saved = load_saved(app);
            if saved.local_ports.insert(data_dir.to_string(), port) != Some(port)
                && let Err(e) = store_saved(app, &saved)
            {
                eprintln!("the local library's port is not remembered: {e}");
            }
            Ok(LocalServer { child, stdin, url, data_dir: data_dir.to_string(), sign_in })
        }
        Err(why) => {
            let _ = child.kill();
            Err(format!("{why}:\n{}", log_tail(&log_path)))
        }
    }
}

/// Wait until the server on `port` of this computer answers, and return its address. `stopped`
/// says why it ended, once it has.
fn wait_for_local(port: u16, timeout: Duration, mut stopped: impl FnMut() -> Option<String>) -> Result<String, String> {
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let url = format!("http://{address}");
    let base = Url::parse(&url).map_err(|e| e.to_string())?;
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(why) = stopped() {
            return Err(why);
        }
        // Short tries: Windows keeps trying a port on which nobody listens yet for two seconds.
        if TcpStream::connect_timeout(&address, Duration::from_millis(20)).is_ok() && reachable(&base, Duration::from_secs(2)).is_ok() {
            return Ok(url);
        }
        if Instant::now() > deadline {
            return Err(format!("the local server did not answer within {} minutes", timeout.as_secs() / 60));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The computer a Windows network path names (`\\host\share`, `//host/share`,
/// `\\?\UNC\host\share`); `Some("")` for a device path (`\\.\…`).
fn unc_host(path: &str) -> Option<String> {
    let p = path.replace('/', "\\");
    let host = |rest: &str| rest.split('\\').next().unwrap_or("").to_string();
    if let Some(rest) = p.strip_prefix(r"\\?\UNC\") {
        return Some(host(rest));
    }
    if p.starts_with(r"\\?\") {
        return None; // a local drive in long form
    }
    if p.starts_with(r"\\.\") {
        return Some(String::new());
    }
    p.strip_prefix(r"\\").map(host)
}

/// Before a page's path is looked at: on Windows, checking a network path makes
/// the system connect to that computer and offer the user's credentials. A path
/// on the calling server's own computer passes; another computer needs the user's
/// yes (remembered for this run); a device path never passes.
fn allow_network_path(app: &AppHandle, webview: &tauri::Webview, path: &str) -> Result<(), String> {
    if !cfg!(windows) {
        return Ok(());
    }
    let Some(host) = unc_host(path) else { return Ok(()) };
    if host.is_empty() {
        return Err(format!("{path} is not a file or folder"));
    }
    let server = webview.url().ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default();
    let key = host.to_lowercase();
    let shell = app.state::<Shell>();
    if key == server.to_lowercase() || shell.network_hosts.lock().unwrap_or_else(|e| e.into_inner()).contains(&key) {
        return Ok(());
    }
    let agreed = app
        .dialog()
        .message(format!(
            "The page of {server} asks to open {path}, on the computer {host}.\n\nWindows connects to {host} to find it, \
             and may sign in there with your Windows account. Open it?"
        ))
        .title("Open a network folder")
        .buttons(MessageDialogButtons::OkCancelCustom("Open".to_string(), "Cancel".to_string()))
        .blocking_show();
    if !agreed {
        return Err(format!("{path} was not opened"));
    }
    shell.network_hosts.lock().unwrap_or_else(|e| e.into_inner()).insert(key);
    Ok(())
}

/// The origin of the page that called (a server's web client).
fn caller_origin(webview: &tauri::Webview) -> Result<String, String> {
    let url = webview.url().map_err(|e| e.to_string())?;
    Ok(normalize_url(url.as_str())?.to_string())
}

/// Have a local server run on `dir`: the one that does, or a new one in the place of another
/// library's.
fn local_server(app: &AppHandle, dir: &str) -> Result<(), String> {
    let shell = app.state::<Shell>();
    let _starting = shell.starting.lock().unwrap_or_else(|e| e.into_inner());
    let old = {
        let mut local = shell.local.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(l) = local.as_mut()
            && l.data_dir == dir
            && matches!(l.child.try_wait(), Ok(None))
        {
            return Ok(());
        }
        local.take()
    };
    drop(old); // stop another library first, outside the lock
    let accounts = load_saved(app).local_accounts == Some(true);
    let secret = if accounts { None } else { Some(new_secret()?) };
    let started = spawn_local(app, dir, secret)?;
    *shell.local.lock().unwrap_or_else(|e| e.into_inner()) = Some(started);
    Ok(())
}

/// Start (or reuse) a local server on `data_dir` and open it.
#[tauri::command]
async fn start_local(app: AppHandle, data_dir: String) -> Result<String, String> {
    let dir = data_dir.trim().to_string();
    if dir.is_empty() {
        return Err("choose a data directory".into());
    }
    std::fs::create_dir_all(&dir).map_err(|e| format!("{dir}: {e}"))?;
    let app2 = app.clone();
    // The server's URL, and the secret to sign in with when it is still unused.
    let (url, sign_in) = tauri::async_runtime::spawn_blocking(move || -> Result<(String, Option<String>), String> {
        local_server(&app2, &dir)?;
        let shell = app2.state::<Shell>();
        let mut local = shell.local.lock().unwrap_or_else(|e| e.into_inner());
        let l = local.as_mut().filter(|l| l.data_dir == dir).ok_or("another library was opened meanwhile")?;
        Ok((l.url.clone(), l.sign_in.take()))
    })
    .await
    .map_err(|e| e.to_string())??;
    let base = Url::parse(&url).map_err(|e| e.to_string())?;
    grant(&app, &app.state::<Shell>(), &base)?;
    // Without accounts the window first trades the secret for a session, then the server
    // sends it on to the web client.
    let target = match sign_in {
        Some(secret) => {
            let mut u = base.join("/api/auth/local").map_err(|e| e.to_string())?;
            u.query_pairs_mut().append_pair("secret", &secret);
            u
        }
        None => base,
    };
    navigate(&app, target)?;
    remember_opened(&app, Opened::Local { data_dir: data_dir.trim().to_string() })?;
    Ok(url)
}

/// What the launcher opens by itself: the last library, on the app's first
/// launcher page only (not after *Switch server…*), unless that is turned off.
#[tauri::command]
fn startup_target(app: AppHandle) -> Option<Opened> {
    if app.state::<Shell>().started.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    last_library(load_saved(&app))
}

/// The library the app opens when it starts, unless that is turned off.
fn last_library(saved: Saved) -> Option<Opened> {
    if saved.open_last_at_start == Some(false) {
        return None;
    }
    // Before 2026.44.9 only the local library was remembered.
    saved.last_opened.or(saved.local_data_dir.map(|data_dir| Opened::Local { data_dir }))
}

/// Whether the local library asks for an account (from its next start).
#[tauri::command]
fn set_local_accounts(app: AppHandle, on: bool) -> Result<(), String> {
    let mut saved = load_saved(&app);
    saved.local_accounts = Some(on);
    store_saved(&app, &saved)
}

/// Turn opening the last library at start on or off.
#[tauri::command]
fn set_open_last(app: AppHandle, on: bool) -> Result<(), String> {
    let mut saved = load_saved(&app);
    saved.open_last_at_start = Some(on);
    store_saved(&app, &saved)
}

#[derive(Serialize)]
struct LocalState {
    /// The data directory of the running local server.
    running: Option<String>,
    /// The one opened last.
    last: Option<String>,
    /// The last library is opened when the app starts.
    open_last: bool,
    /// The local library asks for an account (else the app signs in by itself).
    accounts: bool,
}

#[tauri::command]
fn local_state(app: AppHandle) -> LocalState {
    let shell = app.state::<Shell>();
    let running = shell.local.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|l| l.data_dir.clone());
    let saved = load_saved(&app);
    LocalState { running, last: saved.local_data_dir, open_last: saved.open_last_at_start != Some(false), accounts: saved.local_accounts == Some(true) }
}

/// The desktop app's default data directory.
#[tauri::command]
fn default_data_dir() -> String {
    let home = || std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_default();
    let dir = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(home).join("stlLibrary")
    } else if cfg!(target_os = "macos") {
        home().join("Library/Application Support/stlLibrary")
    } else {
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".local/share")).join("stlLibrary")
    };
    dir.to_string_lossy().into_owned()
}

#[tauri::command]
async fn pick_folder(app: AppHandle) -> Option<String> {
    let picked = app.dialog().file().blocking_pick_folder()?;
    picked.into_path().ok().map(|p| p.to_string_lossy().into_owned())
}

/// Show a folder (or the folder of a file) in the system's file manager. The
/// path must be absolute and exist; nothing is opened or run.
#[tauri::command]
async fn open_folder(app: AppHandle, webview: tauri::Webview, path: String) -> Result<(), String> {
    allow_network_path(&app, &webview, &path)?;
    show_in_file_manager(&path)
}

/// [`open_folder`]'s work, once the path may be looked at.
fn show_in_file_manager(path: &str) -> Result<(), String> {
    let p = PathBuf::from(path);
    if !p.is_absolute() || !p.exists() {
        return Err(format!("{path} is not reachable from this computer"));
    }
    // A folder that opening would run: a macOS app bundle, a Windows shell folder (`name.{CLSID}`).
    let runs = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("app")) || p.to_string_lossy().contains(".{");
    if p.is_dir() && !runs {
        tauri_plugin_opener::open_path(&p, None::<&str>).map_err(|e| e.to_string())
    } else {
        tauri_plugin_opener::reveal_item_in_dir(&p).map_err(|e| e.to_string())
    }
}

/// The bundled launcher page (`ui/index.html`). Not read from the new window: that
/// still says `about:blank` until the page has loaded.
const LAUNCHER_URL: &str = if cfg!(windows) { "http://tauri.localhost/" } else { "tauri://localhost/" };

/// Back to the launcher page.
fn show_launcher(app: &AppHandle) {
    let url = Url::parse(LAUNCHER_URL).expect("the launcher's address is a URL");
    if let Err(e) = navigate(app, url) {
        eprintln!("could not open the launcher: {e}");
    }
}

fn reload(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(MAIN) {
        let _ = w.eval("location.reload()");
    }
}

/// Open `url` in the default browser.
fn open_in_browser(url: &str) {
    if let Err(e) = tauri_plugin_opener::open_url(url, None::<&str>) {
        eprintln!("could not open {url}: {e}");
    }
}

/// The Help page of the server being shown; from the start page, the user guide.
fn show_help(app: &AppHandle) {
    let servers = app.state::<Shell>().granted.lock().unwrap_or_else(|e| e.into_inner()).clone();
    match app.get_webview_window(MAIN).and_then(|w| Some((w.url().ok()?, w))) {
        Some((url, w)) if new_window_target(&url, &servers) == NewWindow::App => {
            let _ = w.eval("location.hash = '#/help'");
        }
        _ => open_in_browser(USER_GUIDE),
    }
}

/// The About window (`ui/about.html`: the splash picture, the version, the creator),
/// in front of the main window and closed with it. Windows' own About box shows only
/// text.
fn show_about(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(ABOUT) {
        let _ = w.set_focus();
        return;
    }
    let Some(main) = app.get_webview_window(MAIN) else { return };
    // Built off the menu's thread: building a window in an event handler deadlocks
    // WebView2.
    let app = app.clone();
    std::thread::spawn(move || {
        let _ = WebviewWindowBuilder::new(&app, ABOUT, WebviewUrl::App("about.html".into()))
            .title("About StlArchivist")
            .inner_size(560.0, 640.0)
            .resizable(false)
            .parent(&main)
            .and_then(|b| b.build());
    });
}

fn on_menu(app: &AppHandle, id: &str) {
    match id {
        "launcher" => show_launcher(app),
        "reload" => reload(app),
        "help" => show_help(app),
        "changelog" => open_in_browser(CHANGELOG),
        "about" => show_about(app),
        "show" => {
            if let Some(w) = app.get_webview_window(MAIN) {
                let _ = w.show();
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }
        "quit" => app.exit(0),
        _ => {}
    }
}

fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let handle = app.handle();
    let launcher = MenuItemBuilder::with_id("launcher", "Switch server…").accelerator("CmdOrCtrl+L").build(handle)?;
    let quit = MenuItemBuilder::with_id("quit", "Quit").accelerator("CmdOrCtrl+Q").build(handle)?;
    let reload_item = MenuItemBuilder::with_id("reload", "Reload").accelerator("CmdOrCtrl+R").build(handle)?;
    let file = SubmenuBuilder::new(handle, "File").item(&launcher).separator().item(&quit).build()?;
    let view = SubmenuBuilder::new(handle, "View")
        .item(&reload_item)
        .item(&PredefinedMenuItem::fullscreen(handle, None)?)
        .build()?;
    let edit = SubmenuBuilder::new(handle, "Edit")
        .item(&PredefinedMenuItem::undo(handle, None)?)
        .item(&PredefinedMenuItem::redo(handle, None)?)
        .separator()
        .item(&PredefinedMenuItem::cut(handle, None)?)
        .item(&PredefinedMenuItem::copy(handle, None)?)
        .item(&PredefinedMenuItem::paste(handle, None)?)
        .item(&PredefinedMenuItem::select_all(handle, None)?)
        .build()?;
    let about = MenuItemBuilder::with_id("about", "About StlArchivist").build(handle)?;
    let help_item = MenuItemBuilder::with_id("help", "StlArchivist Help").accelerator("F1").build(handle)?;
    let changelog = MenuItemBuilder::with_id("changelog", "Changelog").build(handle)?;
    let help = SubmenuBuilder::new(handle, "Help").item(&help_item).item(&changelog).separator().item(&about).build()?;
    let menu = MenuBuilder::new(handle).items(&[&file, &edit, &view, &help]).build()?;

    // The last library's server starts beside the window: the launcher finds it running, or starts
    // it again and shows what went wrong.
    let app2 = handle.clone();
    std::thread::spawn(move || {
        if let Some(Opened::Local { data_dir }) = last_library(load_saved(&app2))
            && !data_dir.trim().is_empty()
        {
            let _ = local_server(&app2, data_dir.trim());
        }
    });

    WebviewWindowBuilder::new(handle, MAIN, WebviewUrl::App("index.html".into()))
        .title(TITLE)
        // Pages name their version in their title (the launcher the shell's, a server's
        // web client the server's).
        .on_document_title_changed(|w, title| {
            let _ = w.set_title(&title);
        })
        .on_navigation({
            let app = handle.clone();
            move |url| {
                let servers = app.state::<Shell>().granted.lock().unwrap_or_else(|e| e.into_inner()).clone();
                match navigation_target(url, &servers) {
                    NewWindow::App => true,
                    NewWindow::Browser => {
                        open_in_browser(url.as_str());
                        false
                    }
                    NewWindow::Refused => false,
                }
            }
        })
        .on_new_window({
            let app = handle.clone();
            move |url, _features| {
                let servers = app.state::<Shell>().granted.lock().unwrap_or_else(|e| e.into_inner()).clone();
                match new_window_target(&url, &servers) {
                    NewWindow::App => NewWindowResponse::Allow,
                    NewWindow::Browser => {
                        open_in_browser(url.as_str());
                        NewWindowResponse::Deny
                    }
                    NewWindow::Refused => NewWindowResponse::Deny,
                }
            }
        })
        // WebView2's own drag and drop: Tauri's handler would refuse every HTML drag
        // (moving columns, dropping images).
        .disable_drag_drop_handler()
        .inner_size(1400.0, 900.0)
        .min_inner_size(800.0, 500.0)
        .menu(menu)
        .build()?;

    let tray_menu = MenuBuilder::new(handle)
        .item(&MenuItemBuilder::with_id("show", "Show StlArchivist").build(handle)?)
        .item(&MenuItemBuilder::with_id("launcher", "Switch server…").build(handle)?)
        .separator()
        .item(&MenuItemBuilder::with_id("quit", "Quit").build(handle)?)
        .build()?;
    let mut tray = TrayIconBuilder::with_id("tray").tooltip("StlArchivist").menu(&tray_menu).on_menu_event(|app, e| on_menu(app, e.id().as_ref()));
    if let Some(icon) = handle.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(handle)?;
    Ok(())
}

fn main() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(Shell::default())
        .invoke_handler(tauri::generate_handler![
            list_servers,
            save_servers,
            connect,
            start_local,
            pick_folder,
            default_data_dir,
            local_state,
            startup_target,
            set_open_last,
            set_local_accounts,
            open_folder,
            programs::meshpeek_state,
            programs::pick_meshpeek,
            programs::clear_meshpeek,
            programs::open_in_meshpeek,
            programs::packer_state,
            programs::pick_packer,
            programs::clear_packer,
            programs::open_in_packer,
            update::install_update,
            worker::start_worker,
            worker::stop_worker,
            worker::worker_state,
            worker::worker_components,
            worker::change_worker_components,
            worker::worker_install_state,
            worker::pick_worker_folder
        ])
        .on_menu_event(|app, e| on_menu(app, e.id().as_ref()))
        .setup(setup)
        .build(tauri::generate_context!())
        .expect("the StlArchivist shell could not start");
    app.run(|app, event| {
        if let RunEvent::Exit = event {
            app.state::<Shell>().exiting.store(true, std::sync::atomic::Ordering::Relaxed);
            // Stop the local server (and with it the library lock) and the worker.
            *app.state::<Shell>().local.lock().unwrap_or_else(|e| e.into_inner()) = None;
            *app.state::<Shell>().worker.lock().unwrap_or_else(|e| e.into_inner()) = None;
            *app.state::<Shell>().installing.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_worker_token_leaves_the_file_when_the_store_keeps_it() {
        use super::{Saved, SavedWorker, file_form};
        let saved = Saved { worker: Some(SavedWorker { server: "https://lib.example".into(), token: "abc123".into() }), ..Default::default() };
        assert!(file_form(&saved, true).unwrap().contains("\"server\": \"https://lib.example\""));
        assert!(!file_form(&saved, true).unwrap().contains("abc123"));
        assert!(file_form(&saved, false).unwrap().contains("\"token\": \"abc123\""), "no store: as before");
        // A file without the token (the store keeps it) still reads.
        let read: Saved = serde_json::from_str(&file_form(&saved, true).unwrap()).unwrap();
        assert_eq!(read.worker.unwrap().token, "");
    }

    #[test]
    fn network_paths_name_their_computer() {
        use super::unc_host;
        assert_eq!(unc_host(r"\\nas\models\a.zip").as_deref(), Some("nas"));
        assert_eq!(unc_host("//nas/models/a.zip").as_deref(), Some("nas"));
        assert_eq!(unc_host(r"\\?\UNC\nas\models").as_deref(), Some("nas"));
        assert_eq!(unc_host(r"\\.\pipe\x").as_deref(), Some(""), "a device");
        assert_eq!(unc_host(r"\\?\C:\models"), None, "a local drive");
        assert_eq!(unc_host(r"C:\models\a.zip"), None);
    }

    #[test]
    fn the_server_is_looked_for_beside_the_program_first() {
        let exe = Path::new("/usr/bin/stl-desktop");
        let found = server_candidates(exe);
        assert_eq!(found[0], Path::new("/usr/bin").join(if cfg!(windows) { "stl-server.exe" } else { "stl-server" }));
        assert_eq!(found.len(), if cfg!(windows) { 1 } else { 2 });
    }

    #[test]
    fn write_atomic_replaces_the_file_and_leaves_nothing_else() {
        let dir = std::env::temp_dir().join(format!("stl-desktop-atomic-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("servers.json");
        std::fs::write(&path, "old").unwrap();
        write_atomic(&path, "new").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    use super::*;

    #[test]
    fn a_local_server_is_found_once_it_answers() {
        // One that listens a moment after the wait begins.
        let port = free_port(0).unwrap();
        let server = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            let listener = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
            loop {
                let (mut socket, _) = listener.accept().unwrap();
                let mut head = [0; 2000];
                // A try that only connects sends nothing.
                if std::io::Read::read(&mut socket, &mut head).is_ok_and(|n| n > 0) {
                    std::io::Write::write_all(&mut socket, b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}").unwrap();
                    return;
                }
            }
        });
        assert_eq!(wait_for_local(port, Duration::from_secs(60), || None), Ok(format!("http://127.0.0.1:{port}")));
        server.join().unwrap();
        // One that ends instead, and one that never answers.
        let port = free_port(0).unwrap();
        let mut looks = 0;
        let ended = wait_for_local(port, Duration::from_secs(60), || {
            looks += 1;
            (looks == 3).then(|| "it stopped".to_string())
        });
        assert_eq!(ended, Err("it stopped".into()));
        assert!(wait_for_local(port, Duration::ZERO, || None).unwrap_err().contains("did not answer"));
    }

    #[test]
    fn the_last_library_opens_unless_turned_off() {
        let local = |dir: &str| Opened::Local { data_dir: dir.into() };
        let saved = |last: Option<Opened>, dir: Option<&str>, open: Option<bool>| Saved { last_opened: last, local_data_dir: dir.map(String::from), open_last_at_start: open, ..Default::default() };
        let dir_of = |o: Option<Opened>| match o {
            Some(Opened::Local { data_dir }) => data_dir,
            Some(Opened::Server { url }) => url,
            None => "none".into(),
        };
        assert_eq!(dir_of(last_library(saved(Some(local("a")), Some("b"), None))), "a");
        assert_eq!(dir_of(last_library(saved(None, Some("b"), Some(true)))), "b", "remembered before 2026.44.9");
        assert_eq!(dir_of(last_library(saved(Some(local("a")), Some("b"), Some(false)))), "none");
        assert_eq!(dir_of(last_library(saved(None, None, None))), "none");
    }

    #[test]
    fn server_urls() {
        assert_eq!(normalize_url(" http://nas:8770/some/page?x=1 ").unwrap().as_str(), "http://nas:8770/");
        assert_eq!(normalize_url("https://stl.example.org").unwrap().as_str(), "https://stl.example.org/");
        assert!(normalize_url("file:///C:/x").is_err());
        assert!(normalize_url("http://user:pw@nas").is_err());
        assert!(normalize_url("nas:8770").is_err());
    }

    #[test]
    fn one_entry_per_server_address() {
        use super::{Server, server_list};
        let s = |name: &str, url: &str| Server { name: name.into(), url: url.into() };
        let list = server_list(vec![s("NAS", "http://nas:8770/"), s(" Other ", "https://stl.example.org"), s("", "HTTP://NAS:8770")]).unwrap();
        assert_eq!(list, vec![s("Other", "https://stl.example.org/"), s("NAS", "http://nas:8770/")], "the later entry replaces the earlier, keeping its name");
        let list = server_list(vec![s("NAS", "http://nas:8770"), s("Renamed", "http://nas:8770/page?x=1")]).unwrap();
        assert_eq!(list, vec![s("Renamed", "http://nas:8770/")]);
        let list = server_list(vec![s("a", "http://nas"), s("b", "http://nas:80/"), s("c", "https://nas")]).unwrap();
        assert_eq!(list, vec![s("b", "http://nas/"), s("c", "https://nas/")], "the default port is the same address, another scheme is not");
        assert!(server_list(vec![s("x", "nas:8770")]).is_err());
    }

    #[test]
    fn a_library_keeps_its_port() {
        let mut ports = BTreeMap::new();
        let first = library_port(&ports, "D:\\STL").unwrap();
        ports.insert("D:\\STL".to_string(), first);
        assert_eq!(library_port(&ports, "D:\\STL").unwrap(), first);
        let other = library_port(&ports, "E:\\Other").unwrap();
        assert_ne!(other, first, "another library's page is another address");
        // Something else listens there now.
        let _taken = std::net::TcpListener::bind(("127.0.0.1", first)).unwrap();
        let moved = library_port(&ports, "D:\\STL").unwrap();
        assert!(moved != first && moved != 0);
    }

    #[test]
    fn older_settings_files_still_read() {
        let old: Saved = serde_json::from_str(r#"{"servers": [], "local_data_dir": "D:\\STL"}"#).unwrap();
        assert_eq!((old.last_opened, old.open_last_at_start), (None, None));
        let new: Saved = serde_json::from_str(r#"{"last_opened": {"kind": "server", "url": "http://nas:8770/"}}"#).unwrap();
        assert_eq!(new.last_opened, Some(Opened::Server { url: "http://nas:8770/".into() }));
    }

    #[test]
    fn new_windows_open_server_pages_here_and_the_web_in_the_browser() {
        let servers: HashSet<String> = ["http://127.0.0.1:8770".to_string()].into();
        let target = |u: &str| new_window_target(&Url::parse(u).unwrap(), &servers);
        assert_eq!(target("http://127.0.0.1:8770/api/images/3/original"), NewWindow::App);
        assert_eq!(target("https://www.kickstarter.com/projects/x"), NewWindow::Browser);
        assert_eq!(target("http://127.0.0.1:9999/"), NewWindow::Browser);
        assert_eq!(target("file:///C:/Windows/notepad.exe"), NewWindow::Refused);
        assert_eq!(target("javascript:alert(1)"), NewWindow::Refused);
        let nav = |u: &str| navigation_target(&Url::parse(u).unwrap(), &servers);
        assert_eq!(nav("http://tauri.localhost/index.html"), NewWindow::App, "the launcher (Windows)");
        assert_eq!(nav("tauri://localhost/index.html"), NewWindow::App, "the launcher (macOS, Linux)");
        assert_eq!(nav("http://127.0.0.1:8770/#/library"), NewWindow::App);
        assert_eq!(nav("blob:http://127.0.0.1:8770/0b6c2a4e-1d2f-4a6b-9c3d-2e1f0a9b8c7d"), NewWindow::App);
        assert_eq!(nav("about:blank"), NewWindow::App);
        assert_eq!(nav("https://evil.example/login"), NewWindow::Browser);
        assert_eq!(nav("blob:https://evil.example/x"), NewWindow::Refused);
        assert_eq!(nav("data:text/html,<p>sign in</p>"), NewWindow::Refused);
        assert_eq!(nav("file:///C:/x.html"), NewWindow::Refused);
    }

    #[test]
    fn open_folder_refuses_relative_and_missing_paths() {
        assert!(show_in_file_manager("relative/dir").is_err());
        assert!(show_in_file_manager("C:/definitely/not/here/xyz").is_err());
    }
}
