//! Server configuration: defaults, then `<data_dir>/server.json`, then the
//! environment (`STL_DATA_DIR`, `STL_BIND`, `STL_UNRAR_PATH`, `STL_AI_URL`), then the
//! command line (`--data-dir`, `--bind`). Later sources win.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use serde::Deserialize;

/// The library database's file name inside the data directory (as the desktop app).
pub const DB_FILE: &str = stl_core::backup::DB_FILE;
/// The thumbnail store's directory inside the data directory.
pub const THUMB_DIR: &str = "thumbnails.lmdb";
/// The optional settings file inside the data directory.
pub const SETTINGS_FILE: &str = "server.json";

/// The address served on unless another is given: this computer only.
pub const DEFAULT_BIND: &str = "127.0.0.1:8770";

/// How the server was started: arguments, environment and `server.json`.
#[derive(Debug, Clone)]
pub struct Config {
    pub data_dir: PathBuf,
    pub bind: SocketAddr,
    /// The UnRAR tool for `.rar` archives (a name on `PATH` or a path); `None`: `unrar`.
    pub unrar: Option<String>,
    /// The ONNX Runtime library for CLIP embeddings (see `tools`).
    pub onnxruntime: Option<String>,
    /// The pdfium library for PDF previews (see `tools`).
    pub pdfium: Option<String>,
    /// Folders editors may browse and crawl (admins: anywhere). Crawled
    /// folders count as roots too.
    pub roots: Vec<String>,
    /// How clients see the server's paths, for "open folder" (see `api::files`).
    pub path_map: Vec<PathMap>,
    /// The built web client (`web/dist`); see [`Config::web_dir`].
    pub web_dir: Option<String>,
    /// The AI tagger's model server (see `ai`).
    pub ai: crate::ai::AiConfig,
    /// A base URL that serves the downloadable components' files by name,
    /// instead of their own sources (an offline mirror; see `components`).
    pub components_mirror: Option<String>,
    /// Where CLIP embeddings and the AI tagger run (see `workers`).
    pub compute: Compute,
    /// Reverse proxies whose forwarded client addresses count (see `peer`).
    pub trusted_proxies: Vec<crate::peer::IpRange>,
    /// `STL_LOCAL_SECRET`: the desktop app's one-time secret for signing in to its local
    /// library without an account (`GET /api/auth/local`).
    pub local_secret: Option<Secret>,
}

/// A secret that `Debug` (logs, error messages) does not show.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(pub String);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(…)")
    }
}

/// The shortest secret taken: the desktop sends 64 hex digits (32 random bytes).
const LOCAL_SECRET_MIN: usize = 32;

/// `server.json` → `"compute"` (or `STL_COMPUTE`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Compute {
    /// A connected compute worker when there is one, else this server's own
    /// ONNX Runtime and `llama-server`.
    #[default]
    Local,
    /// Only compute workers: jobs wait for one, crawls skip embeddings.
    Workers,
}

/// A server path prefix and how clients reach it (`"D:/STL"` → `"\\nas\stl"`).
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PathMap {
    pub server: String,
    pub client: String,
}

/// What `server.json` may set.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileSettings {
    bind: Option<String>,
    unrar: Option<String>,
    onnxruntime: Option<String>,
    pdfium: Option<String>,
    #[serde(default)]
    roots: Vec<String>,
    #[serde(default)]
    path_map: Vec<PathMap>,
    web_dir: Option<String>,
    #[serde(default)]
    ai: crate::ai::AiConfig,
    components_mirror: Option<String>,
    #[serde(default)]
    compute: Compute,
    #[serde(default)]
    trusted_proxies: Vec<crate::peer::IpRange>,
}

impl Config {
    /// The library database.
    pub fn db_path(&self) -> PathBuf {
        self.data_dir.join(DB_FILE)
    }

    /// The thumbnail store's folder.
    pub fn thumb_dir(&self) -> PathBuf {
        self.data_dir.join(THUMB_DIR)
    }

    /// The web client's folder: `web_dir` (`server.json` / `STL_WEB_DIR`), else
    /// `web` beside the server, else `web/dist` in the working directory (a
    /// development checkout); `None` when none holds an `index.html`.
    pub fn web_dir(&self) -> Option<PathBuf> {
        let exe = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("web")));
        self.web_dir
            .clone()
            .map(PathBuf::from)
            .into_iter()
            .chain(exe)
            .chain([PathBuf::from("web/dist"), PathBuf::from("../web/dist")])
            .find(|d| d.join("index.html").is_file())
    }

    /// The UnRAR executable as a full path, or `""` when none is found: the
    /// configured `unrar`, else the UnRAR component's download in the data
    /// directory, else `unrar` on `PATH` (as `archive._unrar_tool`: a name is
    /// looked up on `PATH`, a path must exist).
    pub fn unrar_tool(&self) -> String {
        let downloaded = self.data_dir.join(crate::components::unrar_file());
        if self.unrar.is_none() && downloaded.is_file() {
            return downloaded.display().to_string();
        }
        let tool = self.unrar.clone().unwrap_or_else(|| "unrar".into());
        which(&tool).unwrap_or_else(|| if Path::new(&tool).is_file() { tool } else { String::new() })
    }

    /// Resolve the configuration from `args` (without the program name) and the
    /// process environment.
    pub fn load(args: &[String]) -> Result<Config, String> {
        Self::resolve(args, |k| std::env::var(k).ok())
    }

    /// The configuration from the arguments, then `env`, then `server.json`, then the defaults.
    pub(crate) fn resolve(args: &[String], env: impl Fn(&str) -> Option<String>) -> Result<Config, String> {
        let mut data_dir: Option<PathBuf> = env("STL_DATA_DIR").map(PathBuf::from);
        let mut bind_arg: Option<String> = None;
        let mut it = args.iter();
        while let Some(a) = it.next() {
            let mut value = |name: &str| it.next().cloned().ok_or(format!("{name} needs a value"));
            match a.as_str() {
                "--data-dir" => data_dir = Some(PathBuf::from(value("--data-dir")?)),
                "--bind" => bind_arg = Some(value("--bind")?),
                other => return Err(format!("unknown argument {other:?} (use --data-dir DIR, --bind ADDR:PORT)")),
            }
        }
        let data_dir = data_dir.unwrap_or_else(default_data_dir);
        let file = read_settings(&data_dir)?;
        let bind = bind_arg.or_else(|| env("STL_BIND")).or(file.bind).unwrap_or_else(|| DEFAULT_BIND.into());
        let bind = bind.parse().map_err(|e| format!("bind address {bind:?}: {e}"))?;
        let unrar = env("STL_UNRAR_PATH").or(file.unrar).filter(|u| !u.is_empty());
        let mut ai = file.ai;
        if let Some(url) = env("STL_AI_URL").filter(|u| !u.is_empty()) {
            ai.url = Some(url);
        }
        let compute = match env("STL_COMPUTE").as_deref() {
            None | Some("") => file.compute,
            Some("local") => Compute::Local,
            Some("workers") => Compute::Workers,
            Some(other) => return Err(format!("STL_COMPUTE={other:?}: use local or workers")),
        };
        let trusted_proxies = match env("STL_TRUSTED_PROXIES").filter(|v| !v.trim().is_empty()) {
            Some(v) => v.split(',').map(str::parse).collect::<Result<_, _>>().map_err(|e| format!("STL_TRUSTED_PROXIES: {e}"))?,
            None => file.trusted_proxies,
        };
        Ok(Config {
            data_dir,
            bind,
            unrar,
            onnxruntime: file.onnxruntime,
            pdfium: file.pdfium,
            roots: file.roots,
            path_map: file.path_map,
            web_dir: env("STL_WEB_DIR").or(file.web_dir),
            ai,
            components_mirror: file.components_mirror,
            compute,
            trusted_proxies,
            local_secret: env("STL_LOCAL_SECRET").map(|s| s.trim().to_string()).filter(|s| s.len() >= LOCAL_SECRET_MIN).map(Secret),
        })
    }
}

fn read_settings(data_dir: &Path) -> Result<FileSettings, String> {
    let path = data_dir.join(SETTINGS_FILE);
    match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(FileSettings::default()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// `shutil.which`: `name` on `PATH` (with `.exe` / `.cmd` / `.bat` on Windows).
fn which(name: &str) -> Option<String> {
    let path = Path::new(name);
    if path.components().count() > 1 {
        return None;
    }
    let exts: &[&str] = if cfg!(windows) { &["", ".exe", ".cmd", ".bat"] } else { &[""] };
    std::env::split_paths(&std::env::var_os("PATH")?).find_map(|dir| {
        exts.iter().map(|e| dir.join(format!("{name}{e}"))).find(|p| p.is_file()).map(|p| p.to_string_lossy().into_owned())
    })
}

/// The desktop app's platform default (`app/core/settings.py`).
pub fn default_data_dir() -> PathBuf {
    let home = || std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_default();
    if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(home).join("stlLibrary")
    } else if cfg!(target_os = "macos") {
        home().join("Library/Application Support/stlLibrary")
    } else {
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".local/share")).join("stlLibrary")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn later_sources_win() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path().to_str().unwrap().to_string();
        std::fs::write(dir.path().join(SETTINGS_FILE), r#"{"bind": "0.0.0.0:9000"}"#).unwrap();
        let env = |k: &str| (k == "STL_DATA_DIR").then(|| d.clone());
        let c = Config::resolve(&[], env).unwrap();
        assert_eq!(c.data_dir, dir.path());
        assert_eq!(c.bind.to_string(), "0.0.0.0:9000");
        let c = Config::resolve(&args(&["--bind", "127.0.0.1:1234"]), env).unwrap();
        assert_eq!(c.bind.to_string(), "127.0.0.1:1234");
        let env2 = |k: &str| match k {
            "STL_DATA_DIR" => Some(d.clone()),
            "STL_BIND" => Some("127.0.0.1:5555".into()),
            _ => None,
        };
        assert_eq!(Config::resolve(&[], env2).unwrap().bind.to_string(), "127.0.0.1:5555");
        std::fs::write(dir.path().join(SETTINGS_FILE), r#"{"unrar": "C:/Tools/UnRAR.exe"}"#).unwrap();
        assert_eq!(Config::resolve(&[], env).unwrap().unrar.as_deref(), Some("C:/Tools/UnRAR.exe"));
    }

    #[test]
    fn the_downloaded_unrar_is_used_unless_one_is_configured() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path().to_str().unwrap().to_string();
        let mut config = Config::resolve(&args(&["--data-dir", &d]), |_| None).unwrap();
        let downloaded = dir.path().join(crate::components::unrar_file());
        std::fs::create_dir_all(downloaded.parent().unwrap()).unwrap();
        std::fs::write(&downloaded, b"x").unwrap();
        assert_eq!(config.unrar_tool(), downloaded.display().to_string());
        let mine = dir.path().join("my-unrar.exe");
        std::fs::write(&mine, b"x").unwrap();
        config.unrar = Some(mine.display().to_string());
        assert_eq!(config.unrar_tool(), mine.display().to_string(), "the configured one wins");
    }

    #[test]
    fn errors_are_reported() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path().to_str().unwrap();
        assert!(Config::resolve(&args(&["--data-dir", d, "--bind", "nope"]), |_| None).is_err());
        assert!(Config::resolve(&args(&["--data-dir"]), |_| None).is_err());
        assert!(Config::resolve(&args(&["--data-dir", d, "--frobnicate"]), |_| None).is_err());
        std::fs::write(dir.path().join(SETTINGS_FILE), r#"{"bnid": "x"}"#).unwrap();
        assert!(Config::resolve(&args(&["--data-dir", d]), |_| None).is_err(), "unknown keys are refused");
        std::fs::write(dir.path().join(SETTINGS_FILE), r#"{"trusted_proxies": ["proxy.lan"]}"#).unwrap();
        let err = Config::resolve(&args(&["--data-dir", d]), |_| None).unwrap_err();
        assert!(err.contains("proxy.lan"), "{err}");
    }

    #[test]
    fn trusted_proxies() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path().to_str().unwrap();
        assert!(Config::resolve(&args(&["--data-dir", d]), |_| None).unwrap().trusted_proxies.is_empty(), "none by default");
        std::fs::write(dir.path().join(SETTINGS_FILE), r#"{"trusted_proxies": ["127.0.0.1", "172.16.0.0/12"]}"#).unwrap();
        let c = Config::resolve(&args(&["--data-dir", d]), |_| None).unwrap();
        assert_eq!(c.trusted_proxies, ["127.0.0.1".parse().unwrap(), "172.16.0.0/12".parse().unwrap()]);
        let env = |k: &str| (k == "STL_TRUSTED_PROXIES").then(|| " ::1 , 10.0.0.0/8".to_string());
        let c = Config::resolve(&args(&["--data-dir", d]), env).unwrap();
        assert_eq!(c.trusted_proxies, ["::1".parse().unwrap(), "10.0.0.0/8".parse().unwrap()], "the environment wins");
        let bad = |k: &str| (k == "STL_TRUSTED_PROXIES").then(|| "10.0.0.0/40".to_string());
        assert!(Config::resolve(&args(&["--data-dir", d]), bad).unwrap_err().starts_with("STL_TRUSTED_PROXIES"));
    }
}
