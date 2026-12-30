//! Installing a newer release: a page names only a version.

use super::*;

const RELEASE_DOWNLOADS: &str = "https://github.com/mankoc/STL_archivist/releases/download";
const RELEASE_API: &str = "https://api.github.com/repos/mankoc/STL_archivist/releases/tags";
const INSTALLER_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// `version` in its usual spelling, when it names a release newer than `current`.
pub(super) fn newer_version(version: &str, current: &str) -> Result<String, String> {
    let parts = |v: &str| v.split('.').map(str::parse::<u32>).collect::<Result<Vec<_>, _>>();
    let wanted = parts(version).ok().filter(|p| p.len() == 3).ok_or_else(|| format!("Not a version: {version}"))?;
    if parts(current).is_ok_and(|mine| wanted <= mine) {
        return Err(format!("This app is already at version {current}"));
    }
    Ok(format!("{}.{}.{}", wanted[0], wanted[1], wanted[2]))
}

/// The installer's address, file name and release address for `version` (from [`newer_version`]).
pub(super) fn installer_of(version: &str) -> (String, String, String) {
    let name = format!("StlArchivist_{version}_x64-setup.exe");
    (format!("{RELEASE_DOWNLOADS}/v{version}/{name}"), name, format!("{RELEASE_API}/v{version}"))
}

/// The SHA-256 GitHub publishes for the asset `name`, from a release's JSON.
pub(super) fn asset_digest(release: &str, name: &str) -> Option<String> {
    let release: serde_json::Value = serde_json::from_str(release).ok()?;
    let asset = release["assets"].as_array()?.iter().find(|a| a["name"] == name)?;
    Some(asset["digest"].as_str()?.strip_prefix("sha256:")?.to_lowercase())
}

/// The SHA-256 of a file, in hexadecimal.
pub(super) fn sha256_of(path: &Path) -> std::io::Result<String> {
    use sha2::Digest as _;
    let mut hash = sha2::Sha256::new();
    std::io::copy(&mut std::fs::File::open(path)?, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}

/// Download the installer to `dest`; it stays there only if its checksum is right and it
/// carries a valid signature ([`update_sig`]).
pub(super) fn download_installer(url: &str, release: &str, name: &str, dest: &Path) -> Result<(), String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(INSTALLER_TIMEOUT)).build().into();
    let about = agent.get(release).call().and_then(|mut r| r.body_mut().read_to_string());
    let about = about.map_err(|e| format!("Cannot read the release: {e}"))?;
    let expected = asset_digest(&about, name).ok_or_else(|| format!("The release gives no checksum for {name}"))?;
    let signature = agent.get(format!("{url}.minisig")).call().and_then(|mut r| r.body_mut().with_config().limit(64 * 1024).read_to_string());
    let signature = signature.map_err(|e| format!("The release has no signature for {name}, so nothing was installed ({e})"))?;
    let mut resp = agent.get(url).call().map_err(|e| format!("Download failed: {e}"))?;
    let mut file = std::fs::File::create(dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    std::io::copy(&mut resp.body_mut().as_reader(), &mut file).map_err(|e| format!("Download failed: {e}"))?;
    drop(file);
    if sha256_of(dest).map_err(|e| format!("{}: {e}", dest.display()))? != expected {
        let _ = std::fs::remove_file(dest);
        return Err("The download is damaged (its checksum differs), so nothing was installed".to_string());
    }
    if let Err(e) = update_sig::verify_installer(dest, name, &signature, update_sig::UPDATE_KEYS) {
        let _ = std::fs::remove_file(dest);
        return Err(e);
    }
    Ok(())
}

/// Download `version`'s installer, run it and close the app, once the user agrees.
#[tauri::command]
pub(super) async fn install_update(app: AppHandle, version: String) -> Result<(), String> {
    if !cfg!(windows) {
        return Err("Updates install only on Windows; download this one from the release page".to_string());
    }
    let version = newer_version(&version, env!("CARGO_PKG_VERSION"))?;
    if update_sig::UPDATE_KEYS.is_empty() {
        return Err("This build of the app cannot check an update's signature: download it from the release page".to_string());
    }
    let (url, name, release) = installer_of(&version);
    let agreed = app
        .dialog()
        .message(format!("Download and install StlArchivist {version}? The app closes to update."))
        .title("Update StlArchivist")
        .buttons(MessageDialogButtons::OkCancelCustom("Install".to_string(), "Cancel".to_string()))
        .blocking_show();
    if !agreed {
        return Ok(());
    }
    let dest = std::env::temp_dir().join(&name);
    let target = dest.clone();
    tauri::async_runtime::spawn_blocking(move || download_installer(&url, &release, &name, &target)).await.map_err(|e| e.to_string())??;
    Command::new(&dest).spawn().map_err(|e| format!("The installer could not start: {e}"))?;
    app.exit(0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installer_checksums() {
        let release = r#"{"assets": [{"name": "a.exe", "digest": "sha256:ABC1"}, {"name": "b.exe", "digest": null}]}"#;
        assert_eq!(asset_digest(release, "a.exe").as_deref(), Some("abc1"));
        assert_eq!(asset_digest(release, "b.exe"), None, "an older asset without one");
        assert_eq!(asset_digest(release, "c.exe"), None);
        assert_eq!(asset_digest("not json", "a.exe"), None);

        let file = std::env::temp_dir().join(format!("stl-desktop-sha-{}", std::process::id()));
        std::fs::write(&file, "abc").unwrap();
        let hash = sha256_of(&file).unwrap();
        std::fs::remove_file(&file).unwrap();
        assert_eq!(hash, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn a_page_can_only_ask_for_a_newer_release() {
        assert_eq!(newer_version("2026.046.00", "2026.45.13").unwrap(), "2026.46.0", "as the dialog shows it");
        let (url, name, release) = installer_of(&newer_version("2026.46.0", "2026.45.13").unwrap());
        assert!(release.ends_with("/releases/tags/v2026.46.0"));
        assert_eq!(name, "StlArchivist_2026.46.0_x64-setup.exe");
        assert_eq!(url, format!("{RELEASE_DOWNLOADS}/v2026.46.0/{name}"));
        assert!(newer_version("2026.45.13", "2026.45.13").is_err());
        assert!(newer_version("2026.45.12", "2026.45.13").is_err());
        assert!(newer_version("../../evil", "2026.45.13").is_err());
        assert!(newer_version("2027.1", "2026.45.13").is_err());
    }
}
