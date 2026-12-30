//! The programs that open an archive: MeshPeek and an archive program (PeaZip, 7-Zip). Each is
//! found, or chosen in a file dialog; a page never names one.

use super::*;

/// The first program found: one of `on_path` (names without `.exe`) on the
/// `PATH`, else `(folder, name)` in Program Files, where Windows installers put them.
pub(super) fn find_program(on_path: &[&str], installed: &[(&str, &str)]) -> Option<PathBuf> {
    let exe = |name: &str| if cfg!(windows) { format!("{name}.exe") } else { name.to_string() };
    let path_dirs = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect::<Vec<_>>()).unwrap_or_default();
    let program_files: Vec<PathBuf> =
        ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"].into_iter().filter_map(std::env::var_os).map(PathBuf::from).collect();
    let in_path = on_path.iter().flat_map(|name| path_dirs.iter().map(move |d| d.join(exe(name))));
    let in_program_files = installed.iter().flat_map(|(folder, name)| program_files.iter().map(move |d| d.join(folder).join(exe(name))));
    in_path.chain(in_program_files).find(|p| p.is_file())
}

/// MeshPeek found without a chosen program: `meshpeek` on the `PATH`, else
/// where its Windows installer puts it.
pub(super) fn find_meshpeek() -> Option<PathBuf> {
    find_program(&["meshpeek"], &[("MeshPeek", "meshpeek")])
}

/// The archive program found without a chosen one: PeaZip, else 7-Zip's file manager.
pub(super) fn find_packer() -> Option<PathBuf> {
    find_program(&["peazip", "7zFM"], &[("PeaZip", "peazip"), ("7-Zip", "7zFM")])
}

/// A program: the chosen one (none while it is missing), else the one found.
pub(super) fn chosen_program(chosen: Option<&str>, find: fn() -> Option<PathBuf>) -> Option<PathBuf> {
    match chosen {
        Some(path) => Some(PathBuf::from(path)).filter(|p| p.is_file()),
        None => find(),
    }
}

/// The MeshPeek the shell would run.
pub(super) fn meshpeek_program(chosen: Option<&str>) -> Option<PathBuf> {
    chosen_program(chosen, find_meshpeek)
}

/// A program chosen in Settings (MeshPeek, the packer), and the one the shell runs.
#[derive(Serialize)]
pub(super) struct ProgramState {
    chosen: Option<String>,
    program: Option<String>,
}

/// The state of a program chosen as `chosen`, or else found by `find`.
pub(super) fn program_state(chosen: Option<String>, find: fn() -> Option<PathBuf>) -> ProgramState {
    let program = chosen_program(chosen.as_deref(), find).map(|p| p.to_string_lossy().into_owned());
    ProgramState { chosen, program }
}

/// [`meshpeek_state`], for the shell itself.
pub(super) fn meshpeek_state_of(app: &AppHandle) -> ProgramState {
    program_state(load_saved(app).meshpeek_path, find_meshpeek)
}

/// [`packer_state`], for the shell itself.
pub(super) fn packer_state_of(app: &AppHandle) -> ProgramState {
    program_state(load_saved(app).packer_path, find_packer)
}

/// A program chosen in a file dialog titled `title`; `None` when cancelled.
pub(super) fn pick_program(app: &AppHandle, title: &str) -> Result<Option<String>, String> {
    let mut dialog = app.dialog().file().set_title(title);
    if cfg!(windows) {
        dialog = dialog.add_filter("Programs", &["exe"]);
    }
    let Some(picked) = dialog.blocking_pick_file() else { return Ok(None) };
    Ok(Some(picked.into_path().map_err(|e| e.to_string())?.to_string_lossy().into_owned()))
}

/// The MeshPeek chosen and the one "Open in MeshPeek" starts.
#[tauri::command]
pub(super) fn meshpeek_state(app: AppHandle) -> ProgramState {
    meshpeek_state_of(&app)
}

/// Choose MeshPeek's program in a file dialog; `None` when cancelled.
#[tauri::command]
pub(super) async fn pick_meshpeek(app: AppHandle) -> Result<Option<ProgramState>, String> {
    let Some(path) = pick_program(&app, "MeshPeek's program")? else { return Ok(None) };
    let mut saved = load_saved(&app);
    saved.meshpeek_path = Some(path);
    store_saved(&app, &saved)?;
    Ok(Some(meshpeek_state_of(&app)))
}

/// Forget the chosen program: look for MeshPeek again.
#[tauri::command]
pub(super) fn clear_meshpeek(app: AppHandle) -> Result<ProgramState, String> {
    let mut saved = load_saved(&app);
    saved.meshpeek_path = None;
    store_saved(&app, &saved)?;
    Ok(meshpeek_state_of(&app))
}

/// What MeshPeek is given: the archive, or `<archive>/<entry>` for one file
/// inside it. The archive must be an absolute path to a `.zip`, `.7z` or
/// `.rar` file; the entry a relative name with `/` separators.
pub(super) fn meshpeek_target(path: &str, entry: Option<&str>) -> Result<PathBuf, String> {
    let archive = PathBuf::from(path);
    let ext = archive.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if !archive.is_absolute() || !archive.is_file() || !["zip", "7z", "rar"].contains(&ext.as_str()) {
        return Err(format!("{path} is not an archive on this computer"));
    }
    let Some(entry) = entry else { return Ok(archive) };
    let parts: Vec<&str> = entry.split('/').collect();
    if parts.iter().any(|p| p.is_empty() || *p == "." || *p == ".." || p.contains(['\\', ':'])) {
        return Err(format!("{entry} is not a file name inside an archive"));
    }
    Ok(parts.iter().fold(archive, |p, part| p.join(part)))
}

/// Open an archive (MeshPeek shows its first model and lists the others), or
/// one model file inside it, in MeshPeek.
#[tauri::command]
pub(super) async fn open_in_meshpeek(app: AppHandle, webview: tauri::Webview, path: String, entry: Option<String>) -> Result<(), String> {
    allow_network_path(&app, &webview, &path)?;
    let target = meshpeek_target(&path, entry.as_deref())?;
    let chosen = load_saved(&app).meshpeek_path;
    let program = meshpeek_program(chosen.as_deref()).ok_or_else(|| match &chosen {
        Some(p) => format!("MeshPeek is not at {p} (Settings → Account)"),
        None => "MeshPeek is not installed (no meshpeek on the PATH or in Program Files)".to_string(),
    })?;
    Command::new(program).arg(target).spawn().map_err(|e| format!("MeshPeek could not start: {e}"))?;
    Ok(())
}

/// The archive program chosen and the one "Open in packer" starts.
#[tauri::command]
pub(super) fn packer_state(app: AppHandle) -> ProgramState {
    packer_state_of(&app)
}

/// Choose the archive program in a file dialog; `None` when cancelled.
#[tauri::command]
pub(super) async fn pick_packer(app: AppHandle) -> Result<Option<ProgramState>, String> {
    let Some(path) = pick_program(&app, "Archive program (PeaZip, 7-Zip, …)")? else { return Ok(None) };
    let mut saved = load_saved(&app);
    saved.packer_path = Some(path);
    store_saved(&app, &saved)?;
    Ok(Some(packer_state_of(&app)))
}

/// Forget the chosen archive program: look for PeaZip or 7-Zip again.
#[tauri::command]
pub(super) fn clear_packer(app: AppHandle) -> Result<ProgramState, String> {
    let mut saved = load_saved(&app);
    saved.packer_path = None;
    store_saved(&app, &saved)?;
    Ok(packer_state_of(&app))
}

/// Open an archive in the archive program. Like MeshPeek, it runs on its own.
#[tauri::command]
pub(super) async fn open_in_packer(app: AppHandle, webview: tauri::Webview, path: String) -> Result<(), String> {
    allow_network_path(&app, &webview, &path)?;
    let target = meshpeek_target(&path, None)?;
    let chosen = load_saved(&app).packer_path;
    let program = chosen_program(chosen.as_deref(), find_packer).ok_or_else(|| match &chosen {
        Some(p) => format!("The archive program is not at {p} (Settings → Account)"),
        None => "No archive program found (PeaZip or 7-Zip); choose one in Settings → Account".to_string(),
    })?;
    Command::new(program).arg(target).spawn().map_err(|e| format!("The archive program could not start: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meshpeek_gets_an_archive_or_a_file_inside_it() {
        let dir = std::env::temp_dir().join(format!("stl-desktop-meshpeek-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let archive = dir.join("Dragon.ZIP");
        std::fs::write(&archive, b"PK").unwrap();
        std::fs::write(dir.join("notes.txt"), b"").unwrap();
        let path = archive.to_string_lossy();
        assert_eq!(meshpeek_target(&path, None).unwrap(), archive);
        assert_eq!(meshpeek_target(&path, Some("parts/body.stl")).unwrap(), archive.join("parts").join("body.stl"));
        for bad in ["../x.stl", "a//b.stl", "/abs.stl", "a\\..\\b.stl","C:x.stl", ""] {
            assert!(meshpeek_target(&path, Some(bad)).is_err(), "{bad}");
        }
        assert!(meshpeek_target(&dir.join("notes.txt").to_string_lossy(), None).is_err());
        assert!(meshpeek_target("relative.zip", None).is_err());
        // A chosen program wins, and counts as missing while it is not there.
        assert_eq!(meshpeek_program(Some(&path)), Some(archive.clone()));
        assert_eq!(meshpeek_program(Some(&dir.join("gone.exe").to_string_lossy())), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
