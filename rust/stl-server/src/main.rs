//! `stl-server [--data-dir DIR] [--bind ADDR:PORT]`: run the server (see `stl_server::config`).
//! It stops on Ctrl-C, on SIGTERM (`docker stop`, `systemctl stop`) and, with
//! `STL_STOP_WITH_STDIN` set, when its standard input closes (how the desktop app asks its
//! local server to stop). Stopping takes a few seconds at most: requests still running are
//! cut off, the running job is asked to stop, and the sidecars of the latest edits are written.
//! `stl-server create-admin NAME [--data-dir DIR]`: create the first administrator
//! (password from `STL_ADMIN_PASSWORD` or the first line of standard input), for
//! installs where `POST /api/auth/setup` cannot come from the server's own machine
//! (a container, a headless host).
//! `stl-server openapi`: print the OpenAPI document (`web/` generates its types from it).
//! `stl-server restore BACKUP.7z [--data-dir DIR]`: restore a backup (the server's or the
//! desktop app's) into the data directory, with the library closed: the server and the
//! desktop app must not be running. The replaced files go to `pre-restore-<stamp>`.
//! `stl-server components status|install|remove [ID...] [--variant ID=V]... [--data-dir DIR]`:
//! the optional components of a data directory, without opening its library
//! (the desktop app manages its compute worker's folder with it).
//! `stl-server libraries [list] [--data-dir DIR]`: the libraries and their folders;
//! `stl-server libraries relocate FOLDER NEW_ROOT [--apply] [--fix-case] [--data-dir DIR]`:
//! check a folder's archives under a new root and, with `--apply`, move it there
//! (after restoring a backup on another machine; FOLDER is a folder's id, name
//! or uuid from the list). The server must not be running.
//! `stl-server worker --server URL [--data-dir DIR] [--name NAME]`: compute CLIP
//! embeddings and AI tags for a remote server (see `stl_server::worker`); it ends
//! with exit code 2 when it cannot work (a refused token, nothing installed).

use std::sync::Arc;
use std::time::Duration;

use stl_server::{Config, Library, accounts, app};
use tokio_util::sync::CancellationToken;
use tracing_subscriber::EnvFilter;

/// How long requests still running when the server stops are waited for (a long
/// download is cut off).
const REQUEST_GRACE: Duration = Duration::from_secs(3);
/// How long a client may take to send a request's headers, and how long a connection may
/// stay idle between requests.
const HEADER_READ_TIMEOUT: Duration = Duration::from_secs(30);
/// How long the running job has to reach a checkpoint and stop.
const JOB_GRACE: Duration = Duration::from_secs(5);
/// Blocking work still running after that (a job that did not stop) is left behind
/// rather than waited for: tokio would wait for it however long it takes.
const RUNTIME_GRACE: Duration = Duration::from_secs(1);

fn main() {
    // The PDF helper's standard output is its answer: before logging and the runtime start.
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("avif-decode") {
        std::process::exit(stl_server::tools::avif_decode_cli());
    }
    stl_server::tools::isolate_avif();
    if args.first().map(String::as_str) == Some("pdf-thumb") {
        std::process::exit(match stl_server::tools::pdf_thumb_cli(&args[1..]) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("{e}");
                1
            }
        });
    }
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_env("STL_LOG").unwrap_or_else(|_| EnvFilter::new("info")))
        .init();
    let runtime = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(r) => r,
        Err(e) => {
            tracing::error!("cannot start: {e}");
            std::process::exit(1);
        }
    };
    let code = runtime.block_on(command());
    runtime.shutdown_timeout(RUNTIME_GRACE);
    std::process::exit(code);
}

/// Run the command line's command; the process's exit code.
async fn command() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("create-admin") => create_admin(&args[1..]),
        Some("restore") => restore(&args[1..]),
        Some("components") => stl_server::components::cli(&args[1..]),
        Some("libraries") => libraries(&args[1..]),
        Some("health") => tokio::task::block_in_place(|| stl_server::health::cli(&args[1..])),
        Some("worker") => {
            // Started by the desktop app with a pipe for its input: it ends with the app,
            // even when the app is killed (it holds no library to close).
            if std::env::var_os("STL_STOP_WITH_STDIN").is_some() {
                std::thread::spawn(|| {
                    let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
                    std::process::exit(0);
                });
            }
            if let Err(e) = stl_server::worker::run(&args[1..]).await {
                tracing::error!("{e}");
                return 2;
            }
            Ok(())
        }
        Some("openapi") => {
            print!("{}", stl_server::api::openapi_json());
            Ok(())
        }
        _ => run(&args).await,
    };
    match result {
        Ok(()) => 0,
        Err(e) => {
            tracing::error!("{e}");
            1
        }
    }
}

async fn run(args: &[String]) -> Result<(), String> {
    let config = Config::load(args)?;
    let bind = config.bind;
    tracing::info!(data_dir = %config.data_dir.display(), "opening library");
    let library = tokio::task::spawn_blocking(move || Library::open(config)).await.map_err(|e| e.to_string())??;
    let listener = tokio::net::TcpListener::bind(bind).await.map_err(|e| format!("bind {bind}: {e}"))?;
    tracing::info!("listening on http://{bind}");
    let library = Arc::new(library);
    stl_server::monitor::start(&library);
    stl_server::backup_schedule::start(&library);
    // Read the filter pane while the web client loads (seconds on a cold hard disk).
    let warm = Arc::clone(&library);
    tokio::task::spawn_blocking(move || stl_server::api::filter::warm_tree(&warm));
    let stop = CancellationToken::new();
    tokio::spawn({
        let stop = stop.clone();
        async move {
            stop_requested().await;
            stop.cancel();
        }
    });
    let server = stl_server::serve(listener, app(Arc::clone(&library)), stop.clone(), HEADER_READ_TIMEOUT);
    let cut_off = async {
        stop.cancelled().await;
        tokio::time::sleep(REQUEST_GRACE).await;
    };
    tokio::select! {
        () = server => {}
        () = cut_off => tracing::info!("requests still running are cut off"),
    }
    if !library.stop_jobs(JOB_GRACE).await {
        tracing::warn!("the running job did not stop in time; it ends with the server");
    }
    // Edits made just before shutdown (and those of the stopped job) still get their sidecars.
    let lib = Arc::clone(&library);
    tokio::task::spawn_blocking(move || lib.export_pending_sidecars()).await.map_err(|e| e.to_string())
}

async fn stop_requested() {
    let stdin_closed = async {
        if std::env::var_os("STL_STOP_WITH_STDIN").is_none() {
            return std::future::pending().await;
        }
        let (closed, wait) = tokio::sync::oneshot::channel::<()>();
        // A thread of its own: the runtime would wait for a blocking task when it ends.
        std::thread::spawn(move || {
            let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
            let _ = closed.send(());
        });
        let _ = wait.await;
    };
    // What `docker stop` and `systemctl stop` send. In a container the server is process 1,
    // which ignores a signal it does not handle: Docker then killed it after 10 seconds,
    // before the sidecars of the latest edits were written.
    let terminated = async {
        #[cfg(unix)]
        if let Ok(mut term) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            term.recv().await;
            return;
        }
        std::future::pending::<()>().await;
    };
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        () = stdin_closed => {}
        () = terminated => {}
    }
    tracing::info!("shutting down");
}

fn create_admin(args: &[String]) -> Result<(), String> {
    let (name, rest) = args.split_first().ok_or("usage: stl-server create-admin NAME [--data-dir DIR]")?;
    let config = Config::load(rest)?;
    let password = match std::env::var("STL_ADMIN_PASSWORD") {
        Ok(p) => p,
        Err(_) => {
            eprint!("Password for {name}: ");
            let mut line = String::new();
            std::io::stdin().read_line(&mut line).map_err(|e| e.to_string())?;
            line.trim_end_matches(['\r', '\n']).to_string()
        }
    };
    // Only the accounts database: this works while the server runs.
    let path = config.data_dir.join(accounts::DB_FILE);
    let pool = stl_core::storage::pool::Pool::new(&path);
    pool.with(accounts::ensure_schema).map_err(|e| format!("{}: {e}", path.display()))?;
    let user = pool
        .with_tx(|tx| {
            if accounts::user_count(tx)? > 0 {
                return Err(accounts::AccountError::Conflict("users exist already; an administrator can add more".into()));
            }
            accounts::create_user(tx, name, &password, accounts::Role::Admin)
        })
        .map_err(|e| e.to_string())?;
    println!("Created administrator {:?}.", user.name);
    Ok(())
}

fn restore(args: &[String]) -> Result<(), String> {
    let (src, rest) = args.split_first().ok_or("usage: stl-server restore BACKUP.7z [--data-dir DIR]")?;
    let config = Config::load(rest)?;
    let src = std::path::Path::new(src);
    if !src.is_file() {
        return Err(format!("{} is not a file", src.display()));
    }
    // Refuses while the server or the desktop app has the library open.
    let _lock = stl_core::lock::LibraryLock::acquire(&config.data_dir, "stl-server restore").map_err(|e| e.to_string())?;
    let stamp: String = stl_core::storage::writes::utc_now_text().chars().take(19).filter(char::is_ascii_digit).collect();
    let r = stl_core::backup::restore(src, &config.data_dir, &stamp).map_err(|e| e.to_string())?;
    println!("Restored {} into {}.", src.display(), config.data_dir.display());
    if let Some(previous) = &r.previous {
        println!("Replaced files were moved to {}.", previous.display());
    }
    if !r.thumbnails {
        println!("The backup held no thumbnails; the current thumbnail store was kept.");
    }
    Ok(())
}

fn libraries(args: &[String]) -> Result<(), String> {
    use stl_core::storage::libraries as libs;
    let usage = "usage: stl-server libraries [list] | relocate FOLDER NEW_ROOT [--apply] [--fix-case] [--data-dir DIR]";
    let (mut words, mut rest, mut apply, mut fix_case) = (Vec::new(), Vec::new(), false, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--apply" => apply = true,
            "--fix-case" => fix_case = true,
            "--data-dir" => rest.extend([a.clone(), it.next().ok_or(usage)?.clone()]),
            _ => words.push(a.clone()),
        }
    }
    let config = Config::load(&rest)?;
    let lib = Library::open(config)?;
    let all = lib.db.with(libs::list).map_err(|e| e.to_string())?;
    match words.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        [] | ["list"] => {
            for g in lib.db.with(libs::groups).map_err(|e| e.to_string())? {
                println!("{}  ({} model(s))", g.name, g.models());
                for f in &g.folders {
                    let state = if std::path::Path::new(&f.root).is_dir() { "ok" } else { "ROOT NOT FOUND" };
                    println!("  {:>4}  {:<30} {:>7} model(s)  {}  [{state}]", f.id, f.name, f.models, f.root);
                }
            }
            Ok(())
        }
        ["relocate", which, root] => {
            let l = all
                .iter()
                .find(|l| l.id.to_string() == *which || l.name.eq_ignore_ascii_case(which) || l.uuid == *which)
                .ok_or_else(|| format!("no library folder {which:?} (see stl-server libraries list)"))?;
            let check = lib.db.with(|c| Ok(libs::check_relocate(c, l.id, root, None))).map_err(|e: rusqlite::Error| e.to_string())??;
            println!("{}: {} of {} archive(s) found under {root}", l.name, check.found, check.total);
            if !check.case_only.is_empty() {
                println!("  {} found only with another letter case{}", check.case_only.len(), if fix_case { " (fixed)" } else { " (--fix-case to adopt their spelling)" });
            }
            for m in &check.missing_examples {
                println!("  not found: {m}");
            }
            if !apply {
                println!("Nothing changed: add --apply to move the folder.");
                return Ok(());
            }
            lib.db.with_tx(|tx| libs::relocate(tx, l.id, root, &check, fix_case)).map_err(|e| e.to_string())?;
            println!("{} now lives in {root}.", l.name);
            Ok(())
        }
        _ => Err(usage.into()),
    }
}
