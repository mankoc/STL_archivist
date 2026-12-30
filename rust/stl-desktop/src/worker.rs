//! The compute worker: `stl-server worker` run for a server on this computer, its folder and
//! the components in it.

use super::*;

/// A running `stl-server worker`.
pub(super) struct WorkerProc {
    child: Child,
    /// Its end of a pipe: the worker stops when it closes, so it ends with the app
    /// even when the app is killed (`STL_STOP_WITH_STDIN`).
    _stdin: Option<ChildStdin>,
    server: String,
    data_dir: String,
    log_path: PathBuf,
}

impl Drop for WorkerProc {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A running `stl-server components install|remove` for the worker's folder.
pub(super) struct Installing {
    child: Child,
    progress: Arc<Mutex<InstallState>>,
}

impl Drop for Installing {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// What a components install reported (its JSON lines).
#[derive(Debug, Clone, Default, Serialize)]
pub(super) struct InstallState {
    running: bool,
    /// Bytes done and in all.
    progress: Option<(u64, u64)>,
    log: Vec<String>,
    /// How it ended: a summary, or why it failed.
    done: Option<String>,
    error: Option<String>,
}

/// The folder whose components the worker uses: the one chosen for it, else
/// the local library's, else `worker` in the default data directory (not the
/// default itself: older installers put the program there, and a library beside
/// `stl-server` counts as configured elsewhere).
pub(super) fn worker_data_dir(app: &AppHandle) -> String {
    let saved = load_saved(app);
    saved.worker_data_dir.or(saved.local_data_dir).unwrap_or_else(|| PathBuf::from(default_data_dir()).join("worker").to_string_lossy().into_owned())
}

/// Start the remembered worker again (after its folder or components changed).
pub(super) fn restart_worker(app: &AppHandle) {
    let running = app.state::<Shell>().worker.lock().unwrap_or_else(|e| e.into_inner()).is_some();
    if let (true, Some(w)) = (running, load_saved(app).worker)
        && let Err(e) = run_worker(app, &w.server, &w.token)
    {
        eprintln!("compute worker: {e}");
    }
}

/// Start `stl-server worker` for `server`, replacing a running one.
pub(super) fn run_worker(app: &AppHandle, server: &str, token: &str) -> Result<(), String> {
    let exe = server_exe()?;
    let data_dir = worker_data_dir(app);
    let log_dir = app.path().app_log_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&log_dir).map_err(|e| e.to_string())?;
    let log_path = log_dir.join("stl-worker.log");
    let shell = app.state::<Shell>();
    let mut slot = shell.worker.lock().unwrap_or_else(|e| e.into_inner());
    *slot = None; // the old one lets go of its log first
    let log = std::fs::File::create(&log_path).map_err(|e| e.to_string())?;
    let mut cmd = Command::new(&exe);
    cmd.args(["worker", "--server", server, "--data-dir", &data_dir])
        .env("STL_WORKER_TOKEN", token)
        .env("NO_COLOR", "1")
        .env("STL_STOP_WITH_STDIN", "1")
        .stdin(Stdio::piped())
        .stdout(log.try_clone().map_err(|e| e.to_string())?)
        .stderr(log);
    stl_proc::no_window(&mut cmd);
    let mut child = cmd.spawn().map_err(|e| format!("cannot start {}: {e}", exe.display()))?;
    stl_proc::end_with_parent(&child);
    let stdin = child.stdin.take();
    *slot = Some(WorkerProc { child, _stdin: stdin, server: server.to_string(), data_dir, log_path });
    Ok(())
}

/// Refuse a change to the worker (its components, its folder) from another
/// server's page than the one it works for: worker commands act for their caller.
pub(super) fn worker_is_callers(app: &AppHandle, webview: &tauri::Webview) -> Result<(), String> {
    let origin = caller_origin(webview)?;
    match load_saved(app).worker {
        Some(w) if w.server != origin => Err(format!("the compute worker works for {}: change it from there", w.server)),
        _ => Ok(()),
    }
}

/// The compute worker as a server's page sees it.
#[derive(Serialize)]
pub(super) struct WorkerState {
    /// A worker runs for the calling server.
    running: bool,
    /// The server a worker runs for, when it is another one.
    other_server: Option<String>,
    /// Where its components come from.
    data_dir: String,
    /// Why it stopped (its exit status and last log lines), when it did.
    stopped: Option<String>,
}

/// The worker as the calling server's page sees it.
#[tauri::command]
pub(super) fn worker_state(app: AppHandle, webview: tauri::Webview) -> Result<WorkerState, String> {
    let origin = caller_origin(&webview)?;
    let shell = app.state::<Shell>();
    let mut slot = shell.worker.lock().unwrap_or_else(|e| e.into_inner());
    let Some(w) = slot.as_mut() else {
        return Ok(WorkerState { running: false, other_server: None, data_dir: worker_data_dir(&app), stopped: None });
    };
    if w.server != origin {
        return Ok(WorkerState { running: false, other_server: Some(w.server.clone()), data_dir: w.data_dir.clone(), stopped: None });
    }
    let stopped = match w.child.try_wait() {
        Ok(None) => None,
        Ok(Some(status)) => Some(format!("{status}: {}", log_tail(&w.log_path))),
        Err(e) => Some(e.to_string()),
    };
    Ok(WorkerState { running: stopped.is_none(), other_server: None, data_dir: w.data_dir.clone(), stopped })
}

/// Work for the calling server with `token` (from `POST /api/workers/token`),
/// now and whenever the app connects to it again.
#[tauri::command]
pub(super) async fn start_worker(app: AppHandle, webview: tauri::Webview, token: String) -> Result<WorkerState, String> {
    let origin = caller_origin(&webview)?;
    if token.is_empty() || !token.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("not a worker token".into());
    }
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        run_worker(&app2, &origin, &token)?;
        let mut saved = load_saved(&app2);
        saved.worker = Some(SavedWorker { server: origin, token });
        store_saved(&app2, &saved)
    })
    .await
    .map_err(|e| e.to_string())??;
    worker_state(app, webview)
}

/// Stop working for the calling server (and forget it).
#[tauri::command]
pub(super) fn stop_worker(app: AppHandle, webview: tauri::Webview) -> Result<WorkerState, String> {
    let origin = caller_origin(&webview)?;
    {
        let shell = app.state::<Shell>();
        let mut slot = shell.worker.lock().unwrap_or_else(|e| e.into_inner());
        if slot.as_ref().is_some_and(|w| w.server == origin) {
            *slot = None;
        }
    }
    let mut saved = load_saved(&app);
    if saved.worker.as_ref().is_some_and(|w| w.server == origin) {
        saved.worker = None;
        store_saved(&app, &saved)?;
    }
    worker_state(app, webview)
}

/// The worker folder's components (`stl-server components status`), with the folder.
#[tauri::command]
pub(super) async fn worker_components(app: AppHandle) -> Result<serde_json::Value, String> {
    let dir = worker_data_dir(&app);
    tauri::async_runtime::spawn_blocking(move || {
        let mut cmd = Command::new(server_exe()?);
        cmd.args(["components", "status", "--data-dir", &dir]).stdin(Stdio::null()).stderr(Stdio::null());
        stl_proc::no_window(&mut cmd);
        let out = cmd.output().map_err(|e| e.to_string())?;
        let info: serde_json::Value = serde_json::from_slice(&out.stdout).map_err(|_| format!("cannot read the components of {dir}"))?;
        Ok(serde_json::json!({"data_dir": dir, "info": info}))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Install or remove components in the worker's folder: `action` is `install`
/// or `remove`, `variants` maps a component to its variant. The worker stops
/// meanwhile (it holds the libraries open) and starts again after.
#[tauri::command]
pub(super) fn change_worker_components(
    app: AppHandle,
    webview: tauri::Webview,
    action: String,
    components: Vec<String>,
    variants: BTreeMap<String, String>,
) -> Result<InstallState, String> {
    let word = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if !matches!(action.as_str(), "install" | "remove") || components.is_empty() || !components.iter().all(|c| word(c)) || !variants.iter().all(|(k, v)| word(k) && word(v)) {
        return Err("not a components request".into());
    }
    worker_is_callers(&app, &webview)?;
    let shell = app.state::<Shell>();
    let mut slot = shell.installing.lock().unwrap_or_else(|e| e.into_inner());
    if slot.as_ref().is_some_and(|i| i.progress.lock().unwrap_or_else(|e| e.into_inner()).running) {
        return Err("components are already being installed".into());
    }
    let had_worker = shell.worker.lock().unwrap_or_else(|e| e.into_inner()).take().is_some();
    // Started again after the change, or now when the change cannot start.
    let restart = {
        let app = app.clone();
        move || {
            if had_worker
                && !app.state::<Shell>().exiting.load(std::sync::atomic::Ordering::Relaxed)
                && let Some(w) = load_saved(&app).worker
            {
                let _ = run_worker(&app, &w.server, &w.token);
            }
        }
    };
    let dir = worker_data_dir(&app);
    let spawned = (|| {
        let mut cmd = Command::new(server_exe()?);
        cmd.arg("components").arg(&action).args(&components);
        for (k, v) in &variants {
            cmd.arg("--variant").arg(format!("{k}={v}"));
        }
        cmd.args(["--data-dir", &dir]).env("NO_COLOR", "1").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        stl_proc::no_window(&mut cmd);
        let mut child = cmd.spawn().map_err(|e| e.to_string())?;
        stl_proc::end_with_parent(&child);
        let stdout = child.stdout.take().ok_or("no output")?;
        Ok::<_, String>((child, stdout))
    })();
    let (child, stdout) = match spawned {
        Ok(s) => s,
        Err(e) => {
            restart();
            return Err(e);
        }
    };
    let progress = Arc::new(Mutex::new(InstallState { running: true, ..Default::default() }));
    let state = Arc::clone(&progress);
    std::thread::spawn(move || {
        for line in std::io::BufReader::new(stdout).lines().map_while(Result::ok) {
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
            let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(l) = v["log"].as_str() {
                s.log.push(l.to_string());
            } else if let (Some(d), Some(t)) = (v["progress"][0].as_u64(), v["progress"][1].as_u64()) {
                s.progress = Some((d, t));
            } else if let Some(d) = v["done"].as_str() {
                s.done = Some(d.to_string());
            } else if let Some(e) = v["error"].as_str() {
                s.error = Some(e.to_string());
            }
        }
        {
            let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
            s.running = false;
            if s.done.is_none() && s.error.is_none() {
                s.error = Some("stopped".into());
            }
        }
        restart();
    });
    let snapshot = progress.lock().unwrap_or_else(|e| e.into_inner()).clone();
    *slot = Some(Installing { child, progress });
    Ok(snapshot)
}

/// The last components install or removal in the worker's folder.
#[tauri::command]
pub(super) fn worker_install_state(app: AppHandle) -> InstallState {
    let shell = app.state::<Shell>();
    let slot = shell.installing.lock().unwrap_or_else(|e| e.into_inner());
    slot.as_ref().map(|i| i.progress.lock().unwrap_or_else(|e| e.into_inner()).clone()).unwrap_or_default()
}

/// Choose the worker's folder (a dialog); the worker starts again with it.
#[tauri::command]
pub(super) async fn pick_worker_folder(app: AppHandle, webview: tauri::Webview) -> Result<Option<String>, String> {
    worker_is_callers(&app, &webview)?;
    let Some(dir) = pick_folder(app.clone()).await else { return Ok(None) };
    let mut saved = load_saved(&app);
    saved.worker_data_dir = Some(dir.clone());
    store_saved(&app, &saved)?;
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || restart_worker(&app2)).await.map_err(|e| e.to_string())?;
    Ok(Some(dir))
}
