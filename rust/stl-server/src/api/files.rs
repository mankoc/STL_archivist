//! The server's files: browsing folders to crawl, downloading archives, and
//! how a client sees an archive's path ("open folder" only where it can).
//!
//! Editors browse and crawl within the library's roots (`roots` in
//! `server.json` and the crawled folders); administrators anywhere. Paths are
//! compared after resolving `..` and links, so a root cannot be escaped.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use axum::Json;
use axum::body::Body;
use axum::extract::{Path as UrlPath, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::Response;
use serde::{Deserialize, Serialize};
use stl_core::storage::{duplicates, model_editor};
use utoipa::ToSchema;

use crate::accounts::Role;
use crate::auth::{self, CurrentUser};
use crate::config::PathMap;
use crate::{ApiError, AppState, Library};

/// Most entries one listing returns.
const MAX_ENTRIES: usize = 5000;
const SIDECAR: &str = "METADATA.7z";

/// Canonical form for comparisons: resolved, forward slashes, no trailing
/// slash (case-folded on Windows, whose paths are case-insensitive).
fn canonical(p: &Path) -> Option<String> {
    let c = std::fs::canonicalize(p).ok()?;
    let s = c.to_string_lossy().replace('\\', "/");
    let s = s.strip_prefix("//?/").unwrap_or(&s).trim_end_matches('/').to_string();
    Some(if cfg!(windows) { s.to_lowercase() } else { s })
}

/// Whether canonical `path` is `root` or below it. An empty `root` is the filesystem's root
/// (`/`, as [`canonical`] gives it), and a drive's root is `c:`: a root there gives editors
/// that whole disk or drive, as an administrator who crawls it means to. A root configured as
/// an empty string names no folder (`canonical` refuses it) and covers nothing.
fn within(path: &str, root: &str) -> bool {
    path == root || path.starts_with(&format!("{root}/")) || root.is_empty()
}

/// The library's roots: configured ones and the crawled folders.
fn roots(lib: &Library) -> Result<Vec<String>, ApiError> {
    let mut out = lib.config.roots.clone();
    out.extend(lib.db.with(duplicates::crawled_folders)?.into_iter().map(|(p, _)| p));
    out.sort();
    out.dedup();
    Ok(out)
}

/// The spelling under which the library knows the folder `path`: the crawled
/// folder that is (or contains) the same directory, with the rest appended in
/// its separator style. Archive paths are compared as strings, so a crawl of
/// `C:/STL` must not duplicate every record of `C:\STL`. `None` when no crawled
/// folder covers it.
pub fn known_spelling(lib: &Library, path: &Path) -> Result<Option<String>, ApiError> {
    let Ok(real) = std::fs::canonicalize(path) else { return Ok(None) };
    let mut best: Option<(usize, String)> = None;
    for (stored, _) in lib.db.with(duplicates::crawled_folders)? {
        let Ok(root) = std::fs::canonicalize(&stored) else { continue };
        let Ok(rest) = real.strip_prefix(&root) else { continue };
        let depth = root.components().count();
        if best.as_ref().is_some_and(|(d, _)| *d >= depth) {
            continue;
        }
        let sep = if stored.contains('\\') { "\\" } else { "/" };
        let mut spelled = stored.trim_end_matches(['/', '\\']).to_string();
        for part in rest.components() {
            spelled.push_str(sep);
            spelled.push_str(&part.as_os_str().to_string_lossy());
        }
        best = Some((depth, if rest.as_os_str().is_empty() { stored } else { spelled }));
    }
    Ok(best.map(|(_, s)| s))
}

/// 403 unless `me` may read or crawl `path` (it must exist). A network path outside the roots
/// is refused before it is looked up, which would make Windows connect to that computer;
/// administrators name any folder.
pub fn check_access(lib: &Library, me: &CurrentUser, path: &Path) -> Result<(), ApiError> {
    let outside = || ApiError::new(StatusCode::FORBIDDEN, "outside the library's folders (ask an administrator to add a root)");
    if me.user.role < Role::Admin && stl_core::relpath::foreign_network(&path.to_string_lossy(), &roots(lib)?) {
        return Err(outside());
    }
    let target = canonical(path).ok_or_else(|| ApiError::not_found(format!("{} does not exist", path.display())))?;
    if me.user.role >= Role::Admin {
        return Ok(());
    }
    let ok = roots(lib)?.iter().filter_map(|r| canonical(Path::new(r))).any(|r| within(&target, &r));
    if ok { Ok(()) } else { Err(outside()) }
}

/// The server folder to list.
#[derive(Deserialize, utoipa::IntoParams)]
#[serde(deny_unknown_fields)]
pub struct BrowseQuery {
    /// The folder to list; empty lists the starting points.
    #[serde(default)]
    pub path: String,
}

/// A folder or archive in a listing.
#[derive(Serialize, ToSchema)]
pub struct Entry {
    pub name: String,
    pub path: String,
    /// `folder` or `archive`.
    pub kind: &'static str,
    /// Archives only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
}

/// A server folder's content.
#[derive(Serialize, ToSchema)]
pub struct Listing {
    /// The listed folder (empty for the starting points).
    pub path: String,
    /// Its parent, when the user may go there.
    pub parent: Option<String>,
    /// Folders first, then archives, each by name.
    pub entries: Vec<Entry>,
    /// More entries exist than were returned.
    pub truncated: bool,
}

fn starting_points(lib: &Library, me: &CurrentUser) -> Result<Vec<Entry>, ApiError> {
    let mut paths = roots(lib)?;
    if me.user.role >= Role::Admin {
        if cfg!(windows) {
            paths.extend((b'A'..=b'Z').map(|d| format!("{}:/", d as char)).filter(|d| Path::new(d).is_dir()));
        } else {
            paths.push("/".into());
        }
    }
    Ok(paths
        .into_iter()
        .filter(|p| Path::new(p).is_dir())
        .map(|p| Entry { name: p.clone(), path: p, kind: "folder", size: None })
        .collect())
}

/// List a folder on the server (editor role): subfolders and archives.
#[utoipa::path(get, path = "/api/files/browse", tag = "files", params(BrowseQuery),
    responses((status = 200, body = Listing), (status = 403, body = crate::error::ErrorBody),
              (status = 404, body = crate::error::ErrorBody)))]
pub async fn browse(State(lib): State<AppState>, me: CurrentUser, Query(q): Query<BrowseQuery>) -> Result<Json<Listing>, ApiError> {
    me.require(Role::Editor)?;
    let listing = lib
        .run(move |lib| {
            if q.path.trim().is_empty() {
                return Ok(Listing { path: String::new(), parent: None, entries: starting_points(lib, &me)?, truncated: false });
            }
            let dir = PathBuf::from(q.path.trim());
            check_access(lib, &me, &dir)?;
            let read = std::fs::read_dir(&dir).map_err(|e| ApiError::bad_request(format!("{}: {e}", dir.display())))?;
            let mut folders = Vec::new();
            let mut archives = Vec::new();
            for e in read.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                let path = e.path().to_string_lossy().into_owned();
                let Ok(meta) = e.metadata() else { continue };
                if meta.is_dir() {
                    folders.push(Entry { name, path, kind: "folder", size: None });
                } else if Path::new(&name)
                    .extension()
                    .is_some_and(|x| stl_core::rules::ARCHIVE_SUFFIXES.contains(&format!(".{}", x.to_string_lossy().to_lowercase()).as_str()))
                    // The folder's sidecar is not a model archive (the crawler skips it too).
                    && !name.eq_ignore_ascii_case(SIDECAR)
                {
                    archives.push(Entry { name, path, kind: "archive", size: Some(meta.len()) });
                }
            }
            let key = |e: &Entry| e.name.to_lowercase();
            folders.sort_by_key(key);
            archives.sort_by_key(key);
            let mut entries = folders;
            entries.extend(archives);
            let truncated = entries.len() > MAX_ENTRIES;
            entries.truncate(MAX_ENTRIES);
            let parent = dir
                .parent()
                .filter(|p| !p.as_os_str().is_empty() && check_access(lib, &me, p).is_ok())
                .map(|p| p.to_string_lossy().into_owned());
            Ok(Listing { path: dir.to_string_lossy().into_owned(), parent, entries, truncated })
        })
        .await?;
    Ok(Json(listing))
}

/// A folder to make on the server.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct NewFolder {
    /// An existing folder the user may browse.
    pub parent: String,
    /// The new folder's name: one level, no `\ / : * ? " < > |`.
    pub name: String,
}

/// The folder made.
#[derive(Serialize, ToSchema)]
pub struct CreatedFolder {
    /// The new folder, spelled like the listing's entries.
    pub path: String,
}

/// The folder name `name` without surrounding spaces (Windows also drops trailing
/// dots), or why it cannot be one.
fn folder_name(name: &str) -> Result<&str, String> {
    let name = name.trim();
    let name = if cfg!(windows) { name.trim_end_matches(['.', ' ']) } else { name };
    if name.is_empty() || name == "." || name == ".." {
        return Err("give the folder a name".into());
    }
    if let Some(c) = name.chars().find(|c| r#"\/:*?"<>|"#.contains(*c) || c.is_control()) {
        return Err(format!("a folder name cannot contain {c:?}"));
    }
    if is_reserved_on_windows(name) {
        return Err(format!("{name:?} is a device name on Windows"));
    }
    Ok(name)
}

/// A name Windows keeps for a device (`CON`, `NUL`, `COM1`…, also with an extension), on
/// every system: Windows clients and path maps could not open such a folder.
fn is_reserved_on_windows(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").trim_end().to_uppercase();
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") {
        return true;
    }
    let mut chars = stem.chars();
    let prefix: String = chars.by_ref().take(3).collect();
    let rest: Vec<char> = chars.collect();
    matches!(prefix.as_str(), "COM" | "LPT") && matches!(rest.as_slice(), ['1'..='9' | '¹' | '²' | '³'])
}

/// Create a folder inside `parent` (editor role, inside the library's roots
/// unless an administrator), for a target such as *Sort files*' folder.
#[utoipa::path(post, path = "/api/files/folder", tag = "files", request_body = NewFolder,
    responses((status = 200, body = CreatedFolder), (status = 400, body = crate::error::ErrorBody),
              (status = 403, body = crate::error::ErrorBody), (status = 404, body = crate::error::ErrorBody),
              (status = 409, body = crate::error::ErrorBody)))]
pub async fn create_folder(State(lib): State<AppState>, me: CurrentUser, Json(req): Json<NewFolder>) -> Result<Json<CreatedFolder>, ApiError> {
    me.require(Role::Editor)?;
    let name = folder_name(&req.name).map_err(ApiError::bad_request)?.to_string();
    let created = lib
        .run(move |lib| {
            let parent = PathBuf::from(req.parent.trim());
            check_access(lib, &me, &parent)?;
            if !parent.is_dir() {
                return Err(ApiError::bad_request(format!("{} is not a folder", parent.display())));
            }
            let path = parent.join(&name);
            match std::fs::create_dir(&path) {
                Ok(()) => Ok(CreatedFolder { path: path.to_string_lossy().into_owned() }),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    Err(ApiError::new(StatusCode::CONFLICT, format!("{name} already exists")))
                }
                Err(e) => Err(ApiError::bad_request(format!("{}: {e}", path.display()))),
            }
        })
        .await?;
    Ok(Json(created))
}

/// Download a model's archive file. `Range` and conditional requests are answered, so an
/// interrupted download can resume.
#[utoipa::path(get, path = "/api/models/{id}/archive", tag = "files",
    params(("id" = i64, Path, description = "Model id")),
    responses((status = 200, description = "The archive file", content_type = "application/octet-stream"),
              (status = 206, description = "The range asked for", content_type = "application/octet-stream"),
              (status = 304, description = "Not modified since the time asked about"),
              (status = 403, description = "This user may not download", body = crate::error::ErrorBody),
              (status = 404, body = crate::error::ErrorBody),
              (status = 416, description = "The range is outside the file")))]
pub async fn download(State(lib): State<AppState>, me: CurrentUser, UrlPath(id): UrlPath<i64>, req: axum::extract::Request) -> Result<Response, ApiError> {
    if !me.user.can_download {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "this account may not download archives"));
    }
    let path = lib.run(move |lib| Ok(lib.db.with(|c| model_editor::archive_paths(c, &[id]))?.remove(&id))).await?;
    let path = stl_core::relpath::on_disk(&path.ok_or_else(|| ApiError::not_found(format!("no model {id}")))?);
    if !tokio::fs::metadata(&path).await.is_ok_and(|m| m.is_file()) {
        return Err(ApiError::not_found("the archive is not on disk"));
    }
    let name = Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "archive".into());
    // RFC 6266: an ASCII fallback plus the UTF-8 name.
    let ascii: String = name.chars().map(|c| if c.is_ascii() && c != '"' && c != '\\' { c } else { '_' }).collect();
    let utf8: String = name.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    let disposition = format!("attachment; filename=\"{ascii}\"; filename*=UTF-8''{utf8}");
    // The file by the path looked up above (never one the client names), with `Range`,
    // `If-Range`, `If-Modified-Since` and the length handled.
    let served = {
        use tower::ServiceExt;
        tower_http::services::ServeFile::new(&path).with_buf_chunk_size(crate::api::DOWNLOAD_CHUNK).oneshot(req).await
    };
    let mut resp = match served {
        Ok(r) => r.map(Body::new),
        Err(never) => match never {},
    };
    let h = resp.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/octet-stream"));
    if let Ok(v) = HeaderValue::from_str(&disposition) {
        h.insert(header::CONTENT_DISPOSITION, v);
    }
    Ok(resp)
}

/// The path a client sees for a server path: the same path for a client on
/// the server's machine, a mapped one where `path_map` covers it, else none.
pub fn client_path(path: &str, peer: &SocketAddr, headers: &HeaderMap, map: &[PathMap]) -> Option<String> {
    if peer.ip().is_loopback() && !auth::proxied(headers) {
        return Some(path.to_string());
    }
    let norm = |s: &str| s.replace('\\', "/").trim_end_matches('/').to_string();
    let p = norm(path);
    map.iter().find_map(|m| {
        let prefix = norm(&m.server);
        let rest = if cfg!(windows) || prefix.contains(':') {
            p.get(..prefix.len()).filter(|h| h.eq_ignore_ascii_case(&prefix)).map(|_| &p[prefix.len()..])
        } else {
            p.strip_prefix(&prefix)
        }?;
        if !(rest.is_empty() || rest.starts_with('/')) {
            return None;
        }
        let client = m.client.trim_end_matches(['/', '\\']);
        let sep = if client.contains('\\') { "\\" } else { "/" };
        Some(format!("{client}{}", rest.replace('/', sep)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_names_are_no_folder_names() {
        for name in ["CON", "con", "Nul.txt", "aux .zip", "COM1", "lpt9", "COM²", "conout$"] {
            assert!(folder_name(name).is_err(), "{name}");
        }
        for name in ["CONSOLE", "COM10", "COM0", "LPT", "Con Air", "nul-models", "AUXILIARY.txt"] {
            assert_eq!(folder_name(name), Ok(name), "{name}");
        }
    }

    #[test]
    fn client_paths() {
        let local: SocketAddr = "127.0.0.1:1".parse().unwrap();
        let remote: SocketAddr = "192.0.2.1:1".parse().unwrap();
        let map = vec![PathMap { server: "D:/STL/".into(), client: r"\\nas\stl".into() }];
        let h = HeaderMap::new();
        assert_eq!(client_path(r"D:\STL\a\b.zip", &local, &h, &map).as_deref(), Some(r"D:\STL\a\b.zip"));
        assert_eq!(client_path(r"D:\STL\a\b.zip", &remote, &h, &map).as_deref(), Some(r"\\nas\stl\a\b.zip"));
        assert_eq!(client_path(r"d:/stl/x.7z", &remote, &h, &map).as_deref(), Some(r"\\nas\stl\x.7z"));
        assert_eq!(client_path(r"D:\STLX\x.7z", &remote, &h, &map), None, "a prefix must end at a separator");
        assert_eq!(client_path(r"E:\x.7z", &remote, &h, &map), None);
        let mut proxied = HeaderMap::new();
        proxied.insert("x-forwarded-for", "192.0.2.1".parse().unwrap());
        assert_eq!(client_path(r"E:\x.7z", &local, &proxied, &map), None, "a proxied client is not local");
    }

    #[test]
    fn within_roots() {
        assert!(within("d:/stl/a", "d:/stl"));
        assert!(within("d:/stl", "d:/stl"));
        assert!(!within("d:/stlx", "d:/stl"));
        assert!(within("c:/stl/a", "c:"), "a drive's root");
        assert!(!within("d:/stl", "c:"));
        assert!(within("/home/a", ""), "the filesystem's root");
    }

    #[test]
    fn roots_at_the_top_of_a_disk() {
        assert_eq!(canonical(Path::new("")), None, "an empty root names no folder");
        #[cfg(unix)]
        assert_eq!(canonical(Path::new("/")).as_deref(), Some(""));
        #[cfg(windows)]
        {
            let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
            let root = canonical(Path::new(&format!("{drive}\\"))).unwrap();
            assert_eq!(root, drive.to_lowercase());
            let windows = canonical(Path::new(&format!("{drive}\\Windows"))).unwrap();
            assert!(within(&windows, &root), "{windows} in {root}");
        }
    }
}
