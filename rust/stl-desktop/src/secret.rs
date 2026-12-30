//! The compute worker's token in the system's credential store: Windows' Credential Manager
//! or the macOS keychain. Elsewhere (and when the store refuses) it stays in `servers.json`,
//! as before. The app works for one server at a time, so there is one entry.

const SERVICE: &str = "StlArchivist";
const USER: &str = "compute-worker";

#[cfg(any(windows, target_os = "macos"))]
fn entry() -> Option<keyring_core::Entry> {
    entry_for(USER)
}

#[cfg(any(windows, target_os = "macos"))]
fn entry_for(user: &str) -> Option<keyring_core::Entry> {
    #[cfg(windows)]
    let store: std::sync::Arc<keyring_core::CredentialStore> = windows_native_keyring_store::Store::new().ok()?;
    #[cfg(target_os = "macos")]
    let store: std::sync::Arc<keyring_core::CredentialStore> = apple_native_keyring_store::keychain::Store::new().ok()?;
    keyring_core::Entry::new_in_store(&store, SERVICE, user).ok()
}

/// The stored token, if any.
pub(crate) fn get() -> Option<String> {
    #[cfg(any(windows, target_os = "macos"))]
    {
        entry()?.get_password().ok().filter(|t| !t.is_empty())
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        None
    }
}

/// Keep `token` in the store: whether it is there now.
pub(crate) fn put(token: &str) -> bool {
    #[cfg(any(windows, target_os = "macos"))]
    {
        if get().as_deref() == Some(token) {
            return true;
        }
        entry().is_some_and(|e| e.set_password(token).is_ok())
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = token;
        false
    }
}

/// Remove the stored token (none stored is fine).
pub(crate) fn forget() {
    #[cfg(any(windows, target_os = "macos"))]
    if let Some(e) = entry() {
        let _ = e.delete_credential();
    }
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn the_credential_manager_keeps_a_token() {
        let user = format!("compute-worker-test-{}", std::process::id());
        let e = super::entry_for(&user).expect("Credential Manager");
        e.set_password("abc123").unwrap();
        assert_eq!(super::entry_for(&user).unwrap().get_password().unwrap(), "abc123");
        e.delete_credential().unwrap();
        assert!(super::entry_for(&user).unwrap().get_password().is_err());
    }
}
