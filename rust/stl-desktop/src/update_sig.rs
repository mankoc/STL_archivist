//! Signed updates: an installer runs only with a valid minisign signature from one of
//! [`UPDATE_KEYS`], made for its own file name.
//!
//! The release workflow signs each installer (`<installer>.minisig`, beside it on the
//! release) with a secret key kept in a protected GitHub environment. The digest GitHub
//! reports for an asset comes from the same place as the file, so it only catches a damaged
//! download; the signature also catches an installer replaced by someone who can write to
//! the repository but does not hold the key. See docs/releasing.md for the keys.

use std::io::Read;
use std::path::Path;

/// The minisign public keys (base64: the second line of a `.pub` file) whose signatures
/// installers may carry: the current key, and the next one so that the key can be replaced
/// without breaking updates (docs/releasing.md).
pub(crate) const UPDATE_KEYS: &[&str] = &[
    // stlarchivist-1 (2BB75B430A85D144): the current key, the release workflow's.
    "RWRE0YUKQ1u3KyadGR5qjNCRttM5l4v3CIzYnuvCPVbmuUyDXjBtE1XS",
    // stlarchivist-2 (BB41CEF0EF32D983): the next one.
    "RWSD2TLv8M5Bu3ucHydA53IduhszFGMKXMHk2QaW+msrJIkqCVNoQ4TR",
];

/// Check the installer at `path` (published as `name`) against `signature`, the text of its
/// `.minisig` file, with one of `keys`.
pub(crate) fn verify_installer(path: &Path, name: &str, signature: &str, keys: &[&str]) -> Result<(), String> {
    if keys.is_empty() {
        return Err("This build of the app cannot check an update's signature: download it from the release page".to_string());
    }
    let refused = |why: &str| Err(format!("The update was not installed: {why}"));
    let Ok(sig) = minisign_verify::Signature::decode(signature) else {
        return refused("its signature cannot be read");
    };
    // The trusted comment is signed too: it must name this file, so that an older signed
    // installer cannot pass for this version.
    if !sig.trusted_comment().split('\t').any(|field| field == format!("file:{name}")) {
        return refused("its signature is for another file");
    }
    let Some(key) = keys.iter().filter_map(|k| minisign_verify::PublicKey::from_base64(k).ok()).find(|k| k.verify_stream(&sig).is_ok()) else {
        return refused("its signature is not from StlArchivist's release key");
    };
    let mut verifier = key.verify_stream(&sig).map_err(|e| e.to_string())?;
    let mut file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = file.read(&mut buf).map_err(|e| format!("{}: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        verifier.update(&buf[..n]);
    }
    match verifier.finalize() {
        Ok(()) => Ok(()),
        Err(_) => refused("its signature does not match the file"),
    }
}

#[cfg(test)]
mod tests {
    use super::verify_installer;
    use minisign::{KeyAlgorithm, KeyPair};

    const NAME: &str = "StlArchivist_2026.52.0_x64-setup.exe";

    struct Signed {
        dir: tempfile::TempDir,
        key: String,
        signature: String,
    }

    /// An installer `NAME` signed with a new key, with `comment` as the trusted comment.
    fn signed(alg: KeyAlgorithm, comment: &str) -> Signed {
        let dir = tempfile::tempdir().unwrap();
        let data = b"installer bytes".repeat(10_000);
        std::fs::write(dir.path().join(NAME), &data).unwrap();
        let pair = KeyPair::generate_unencrypted_keypair(alg).unwrap();
        let sig = minisign::sign(Some(&pair.pk), &pair.sk, &data[..], Some(comment), None).unwrap();
        Signed { dir, key: pair.pk.to_base64(), signature: sig.into_string() }
    }

    fn check(s: &Signed, keys: &[&str]) -> Result<(), String> {
        verify_installer(&s.dir.path().join(NAME), NAME, &s.signature, keys)
    }

    #[test]
    fn a_signed_installer_passes_with_either_key() {
        for alg in [KeyAlgorithm::Ed25519, KeyAlgorithm::SlhDsa] {
            let s = signed(alg, &format!("timestamp:1\tfile:{NAME}"));
            let other = signed(KeyAlgorithm::Ed25519, &format!("file:{NAME}"));
            assert_eq!(check(&s, &[&s.key]), Ok(()));
            assert_eq!(check(&s, &[&other.key, &s.key]), Ok(()), "the next key");
        }
    }

    #[test]
    fn the_built_in_keys_are_two_distinct_public_keys() {
        assert_eq!(super::UPDATE_KEYS.len(), 2, "the current key and the next one");
        assert_ne!(super::UPDATE_KEYS[0], super::UPDATE_KEYS[1]);
        for key in super::UPDATE_KEYS {
            assert!(minisign_verify::PublicKey::from_base64(key).is_ok(), "{key}");
        }
    }

    #[test]
    fn a_changed_file_is_refused() {
        let s = signed(KeyAlgorithm::Ed25519, &format!("file:{NAME}"));
        std::fs::write(s.dir.path().join(NAME), b"something else").unwrap();
        assert!(check(&s, &[&s.key]).unwrap_err().contains("does not match"));
    }

    #[test]
    fn another_key_or_no_signature_is_refused() {
        let s = signed(KeyAlgorithm::Ed25519, &format!("file:{NAME}"));
        let other = signed(KeyAlgorithm::Ed25519, &format!("file:{NAME}"));
        assert!(check(&s, &[&other.key]).unwrap_err().contains("release key"));
        assert!(check(&s, &["not a key"]).unwrap_err().contains("release key"));
        assert!(verify_installer(&s.dir.path().join(NAME), NAME, "", &[&s.key]).unwrap_err().contains("cannot be read"));
        assert!(verify_installer(&s.dir.path().join(NAME), NAME, "<html>Not Found</html>", &[&s.key]).is_err());
        assert!(check(&s, &[]).unwrap_err().contains("release page"), "a build without keys installs nothing");
    }

    #[test]
    fn a_signature_for_another_file_is_refused() {
        // An older installer, signed for its own name, put up under this version's name.
        let s = signed(KeyAlgorithm::Ed25519, "file:StlArchivist_2026.40.0_x64-setup.exe");
        assert!(check(&s, &[&s.key]).unwrap_err().contains("another file"));
        let s = signed(KeyAlgorithm::Ed25519, &format!("file:{NAME}.old"));
        assert!(check(&s, &[&s.key]).is_err());
    }
}
