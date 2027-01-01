//! Portable paths of archives relative to their library's root (see
//! `storage::libraries`). A [`RelPath`] is what the database stores: the same
//! text on every operating system, so a library catalogued on Windows opens on
//! Linux (and back) once its root is set.
//!
//! The form: `/` separators; no leading `/`, drive, empty, `.` or `..` part;
//! Unicode NFC (macOS stores some names decomposed); letter case as on disk.

use std::fmt;

use unicode_normalization::UnicodeNormalization;

/// A path below a library folder's root, in its one stored spelling: `/` separators, NFC, no `..`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RelPath(String);

/// Folders that differ only in letter case are the same folder here.
pub const CASE_INSENSITIVE: bool = cfg!(windows);

/// `path` with `/` separators (and `\` read as one on Windows), no trailing `/`.
fn slashed(path: &str) -> String {
    let s = if cfg!(windows) { path.replace('\\', "/") } else { path.to_string() };
    let t = s.trim_end_matches('/');
    if t.is_empty() && s.starts_with('/') { "/".into() } else { t.to_string() }
}

/// A name Windows keeps for a device (`CON`, `NUL`, `COM1`…, also with an extension), on
/// every system: Windows clients and path maps could not open what has it.
pub fn is_reserved_on_windows(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").trim_end().to_uppercase();
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") {
        return true;
    }
    let mut chars = stem.chars();
    let prefix: String = chars.by_ref().take(3).collect();
    let rest: Vec<char> = chars.collect();
    matches!(prefix.as_str(), "COM" | "LPT") && matches!(rest.as_slice(), ['1'..='9' | '¹' | '²' | '³'])
}

/// How two absolute paths compare here (NFC, case folded on Windows).
pub fn path_key(path: &str) -> String {
    let s: String = slashed(path).nfc().collect();
    if CASE_INSENSITIVE { s.to_lowercase() } else { s }
}

/// `path` as it is spelled on disk. Stored paths are NFC, but Windows and Linux
/// keep a name as it was written, so an archive named in decomposed form (NFD)
/// is only found part by part, comparing names in NFC. `path` itself when it
/// exists as given or is not found.
pub fn on_disk(path: &str) -> String {
    use std::path::{Component, Path, PathBuf};
    if path.is_ascii() || Path::new(path).exists() {
        return path.to_string();
    }
    let fold = |s: &str| -> String {
        let n: String = s.nfc().collect();
        if CASE_INSENSITIVE { n.to_lowercase() } else { n }
    };
    let mut found = PathBuf::new();
    for c in Path::new(path).components() {
        let next = found.join(c);
        if !matches!(c, Component::Normal(_)) || next.exists() {
            found = next;
            continue;
        }
        let want = fold(&c.as_os_str().to_string_lossy());
        let Some(name) = std::fs::read_dir(&found).ok().and_then(|d| d.flatten().map(|e| e.file_name()).find(|n| fold(&n.to_string_lossy()) == want)) else {
            return path.to_string();
        };
        found.push(name);
    }
    found.to_string_lossy().into_owned()
}

/// Whether `path`, as Windows reads it, leads to another computer (`\\host\share`) or a
/// device (`\\.\…`), judged by its spelling alone. Merely looking such a path up connects
/// to that computer and may offer it the account's credentials. A drive in long form
/// (`\\?\C:\…`) is local; with other separators Windows resolves its `..`, which can leave
/// the drive, so only that exact form counts.
fn is_network_form(path: &str) -> bool {
    if let Some(rest) = path.strip_prefix(r"\\?\") {
        let b = rest.as_bytes();
        return !(b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\');
    }
    let p = path.replace('/', r"\");
    p.starts_with(r"\\") || p.starts_with(r"\??\")
}

/// Whether `path` is `root` or below it, by its spelling (nothing is looked up).
fn covers(root: &str, path: &str) -> bool {
    path_key(root) == path_key(path) || RelPath::from_abs(root, path).is_some()
}

/// Whether `path` is a network or device path (on Windows) outside all of `roots`: one from
/// outside must be refused before anything looks it up on the disk.
pub fn foreign_network<S: AsRef<str>>(path: &str, roots: &[S]) -> bool {
    cfg!(windows) && is_network_form(path) && !roots.iter().any(|r| covers(r.as_ref(), path))
}

/// What comes in `abs` after `root` (`""` when it is `root` itself); `None` when it is elsewhere.
pub fn below(root: &str, abs: &str) -> Option<String> {
    let (root, abs) = (slashed(root), slashed(abs));
    // Part by part: the root's parts (an empty first one for `/`), then the rest.
    let root_parts: Vec<&str> = if root == "/" { vec![""] } else { root.split('/').collect() };
    let abs_parts: Vec<&str> = abs.split('/').collect();
    let same = |a: &str, b: &str| if CASE_INSENSITIVE { a.to_lowercase() == b.to_lowercase() } else { a == b };
    if abs_parts.len() < root_parts.len() || !root_parts.iter().zip(&abs_parts).all(|(r, a)| same(r, a)) {
        return None;
    }
    Some(abs_parts[root_parts.len()..].join("/"))
}

impl RelPath {
    /// A stored relative path, checked.
    pub fn parse(s: &str) -> Result<RelPath, String> {
        check(s)?;
        Ok(RelPath(s.nfc().collect()))
    }

    /// `abs` relative to `root`, or `None` when it is not below `root`.
    pub fn from_abs(root: &str, abs: &str) -> Option<RelPath> {
        RelPath::parse(&below(root, abs)?).ok()
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The absolute path under `root`, with this system's separator.
    pub fn resolve(&self, root: &str) -> String {
        join(root, &self.0)
    }

    /// The folder part (`""` at the root).
    pub fn folder(&self) -> &str {
        self.0.rfind('/').map_or("", |i| &self.0[..i])
    }

    /// The last part (the archive's file name).
    pub fn name(&self) -> &str {
        self.0.rfind('/').map_or(&self.0, |i| &self.0[i + 1..])
    }
}

impl fmt::Display for RelPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What [`RelPath::parse`] refuses (normalizing changes none of it).
fn check(s: &str) -> Result<(), String> {
    if s.is_empty() {
        return Err("an empty relative path".into());
    }
    if s.starts_with('/') || s.contains('\\') && cfg!(windows) || s.as_bytes().get(1) == Some(&b':') {
        return Err(format!("{s:?} is not a relative path"));
    }
    if s.split('/').any(|p| p.is_empty() || p == "." || p == "..") {
        return Err(format!("{s:?} has an empty, . or .. part"));
    }
    Ok(())
}

/// Whether `rel` is a relative path [`RelPath::parse`] takes: joined to a root,
/// it names something below that root. A row from another server or a backup
/// may hold anything; the crawler stores only such paths.
pub fn is_valid(rel: &str) -> bool {
    check(rel).is_ok()
}

/// `root` joined with a `/`-separated relative path (or folder; `""` gives the
/// root), spelled with this system's separator throughout (a root stored as
/// `F:/STL` gives `F:\STL\…` on Windows, not `F:/STL\…`).
pub fn join(root: &str, rel: &str) -> String {
    let root = crate::winpath::native(root);
    if rel.is_empty() {
        return root;
    }
    crate::winpath::join(&root, &crate::winpath::native(rel))
}

/// `root` joined with a relative path in `/` form whatever the system (what
/// the folder tree and path filters compare).
pub fn posix_join(root: &str, rel: &str) -> String {
    let r = root.replace('\\', "/");
    let r = r.trim_end_matches('/');
    match (r.is_empty(), rel.is_empty()) {
        (_, true) if r.is_empty() => "/".into(),
        (_, true) => r.to_string(),
        (true, false) => format!("/{rel}"),
        (false, false) => format!("{r}/{rel}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_only_portable_relative_paths() {
        assert_eq!(RelPath::parse("Studio/2024-01 Release/Dragon.zip").unwrap().as_str(), "Studio/2024-01 Release/Dragon.zip");
        for bad in ["", "/abs/x.zip", "C:/x.zip", "a//b.zip", "a/./b.zip", "a/../b.zip", "a/", "../x.zip", ".."] {
            assert!(RelPath::parse(bad).is_err(), "{bad}");
            assert!(!is_valid(bad), "{bad}");
        }
        assert!(is_valid("Studio/..Dragon../x.zip"), "dots inside a name");
        assert_eq!(is_valid(r"..\x.zip"), !cfg!(windows), "a backslash is a separator only on Windows");
        // Decomposed (macOS) and composed spellings are the same path.
        let decomposed = "Bu\u{0308}ste.zip";
        assert_eq!(RelPath::parse(decomposed).unwrap().as_str(), "B\u{00fc}ste.zip");
    }

    #[test]
    fn relative_to_a_root() {
        let r = RelPath::from_abs("/library/Gambody", "/library/Gambody/Studio/Dragon.zip").unwrap();
        assert_eq!((r.as_str(), r.folder(), r.name()), ("Studio/Dragon.zip", "Studio", "Dragon.zip"));
        assert_eq!(RelPath::from_abs("/library/Gambody/", "/library/Gambody/x.7z").unwrap().folder(), "");
        assert!(RelPath::from_abs("/library/Gambody", "/library/GambodyX/x.zip").is_none(), "a sibling with the same prefix");
        assert!(RelPath::from_abs("/library/Gambody", "/library/Gambody").is_none(), "the root itself");
        assert!(RelPath::from_abs("/", "/x.zip").is_some());
        if cfg!(windows) {
            let r = RelPath::from_abs(r"D:\STL", r"d:\stl\Studio\Dragon.zip").unwrap();
            assert_eq!(r.as_str(), "Studio/Dragon.zip", "case-insensitive root, the archive's own spelling");
            assert_eq!(r.resolve(r"E:\Moved"), r"E:\Moved\Studio\Dragon.zip");
            assert_eq!(RelPath::from_abs("D:/", r"D:\x.zip").unwrap().as_str(), "x.zip");
        } else {
            assert!(RelPath::from_abs("/Library", "/library/x.zip").is_none(), "case matters on Linux");
            assert_eq!(RelPath::parse("a/b.zip").unwrap().resolve("/mnt/stl/"), "/mnt/stl/a/b.zip");
        }
    }

    #[test]
    fn network_paths_by_spelling() {
        for p in [
            r"\\host\share\x.jpg", "//host/share/x.jpg", r"\/host\share", r"\\?\UNC\host\share", "//?/UNC/host/share", r"\\.\UNC\host\share",
            r"\??\UNC\host\share", r"\\.\pipe\x", r"\\.\C:\..\UNC\host\share", "//?/C:/../UNC/host/share", r"\\?\C:",
        ] {
            assert!(is_network_form(p), "{p}");
        }
        for p in [r"C:\STL\x.jpg", "C:/STL/x.jpg", r"\\?\C:\STL\x.jpg", r"\STL", "STL/x.jpg", ""] {
            assert!(!is_network_form(p), "{p}");
        }
        let nas = [r"\\nas\models"];
        assert!(!foreign_network(r"C:\anywhere", &nas));
        assert!(!foreign_network("//NAS/Models/A/x.jpg", &nas), "a library on a share");
        assert!(!foreign_network(r"\\nas\models\", &nas), "its root");
        for p in [r"\\nas\modelsX\x.jpg", r"\\nas\models\..\other\x.jpg", r"\\evil\models\x.jpg"] {
            assert_eq!(foreign_network(p, &nas), cfg!(windows), "{p}");
        }
    }

    #[test]
    fn finds_decomposed_names_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Hu\u{0308}per");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("Hu\u{0308}per3D - Thor.7z"), b"x").unwrap();
        let stored = dir.path().join("H\u{00fc}per").join("H\u{00fc}per3D - Thor.7z").to_string_lossy().into_owned();
        let found = on_disk(&stored);
        assert!(std::path::Path::new(&found).is_file(), "{found}");
        assert_eq!(path_key(&found), path_key(&stored));
        let gone = dir.path().join("H\u{00fc}per").join("Gone.7z").to_string_lossy().into_owned();
        assert_eq!(on_disk(&gone), gone);
    }

    #[test]
    fn joins() {
        if cfg!(windows) {
            assert_eq!(join("F:/STL", "00 - Kickstarters/a.7z"), r"F:\STL\00 - Kickstarters\a.7z");
            assert_eq!(join("F:/", "a.7z"), r"F:\a.7z");
            assert_eq!(join("F:/STL", ""), r"F:\STL");
        } else {
            assert_eq!(join("/srv/stl", "a/b.7z"), "/srv/stl/a/b.7z");
        }
        assert_eq!(posix_join(r"D:\STL", "a/b.zip"), "D:/STL/a/b.zip");
        assert_eq!(posix_join("/srv/stl/", ""), "/srv/stl");
        assert_eq!(posix_join("/", "x"), "/x");
    }
}
