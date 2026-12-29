//! Moving a file without replacing one already at the target. Sorting, renaming
//! and the trash choose their targets first and move later: a file that appears
//! at a target meanwhile (another job, a sync client, the user) must survive.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::Path;

/// Move the file `from` to `to`; an existing `to` is never replaced: the move fails
/// with [`io::ErrorKind::AlreadyExists`] and both files stay as they are.
///
/// On one volume this is a rename that refuses an existing target (Windows:
/// `MoveFileExW` without `MOVEFILE_REPLACE_EXISTING`; elsewhere a hard link, then
/// removing `from`). Across volumes it copies into a new file, keeping the
/// modification time (the crawler's size-and-time fingerprint, for archives it
/// cannot read, relies on it), then removes `from`, or the copy when `from`
/// cannot be removed, so that the file is in one place.
pub fn move_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    match rename_no_replace(from, to) {
        Err(e) if crosses_devices(&e) => copy_then_remove(from, to),
        other => other,
    }
}

fn crosses_devices(e: &io::Error) -> bool {
    // ERROR_NOT_SAME_DEVICE on Windows, EXDEV elsewhere.
    e.kind() == io::ErrorKind::CrossesDevices || (cfg!(windows) && e.raw_os_error() == Some(17))
}

#[cfg(windows)]
fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;
    let (from, to) = (wide(from)?, wide(to)?);
    // No flags: no MOVEFILE_REPLACE_EXISTING (an existing target is an error), and
    // no MOVEFILE_COPY_ALLOWED (another volume is an error: copied here instead,
    // since that copy succeeds even when the source cannot be removed).
    // SAFETY: both are NUL-terminated UTF-16 strings that live across the call.
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) } != 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// `path` as a NUL-terminated wide string, in the extended-length form (`\\?\`)
/// when it is long, as the standard library does for its own calls.
#[cfg(windows)]
fn wide(path: &Path) -> io::Result<Vec<u16>> {
    use std::os::windows::ffi::OsStrExt;
    // Backslashes, no `.` or `..`: the extended form takes the path as it is.
    let full: Vec<u16> = std::path::absolute(path)?.as_os_str().encode_wide().collect();
    let has = |prefix: &str| full.starts_with(&prefix.encode_utf16().collect::<Vec<u16>>());
    let mut out = Vec::with_capacity(full.len() + 9);
    if full.len() < 248 || has(r"\\?\") {
        out.extend_from_slice(&full);
    } else if has(r"\\") {
        out.extend(r"\\?\UNC\".encode_utf16());
        out.extend_from_slice(&full[2..]);
    } else {
        out.extend(r"\\?\".encode_utf16());
        out.extend_from_slice(&full);
    }
    out.push(0);
    Ok(out)
}

#[cfg(not(windows))]
fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    match fs::hard_link(from, to) {
        // `link` never replaces its target. The file now has both names: drop the old one.
        Ok(()) => fs::remove_file(from).inspect_err(|_| {
            let _ = fs::remove_file(to);
        }),
        Err(e) if matches!(e.kind(), io::ErrorKind::AlreadyExists | io::ErrorKind::NotFound) || crosses_devices(&e) => Err(e),
        // No hard links on this file system (FAT, exFAT, many network shares): look, then
        // rename. The target is not reserved, but it is checked right before the rename.
        Err(_) => match fs::symlink_metadata(to) {
            Ok(_) => Err(io::ErrorKind::AlreadyExists.into()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => fs::rename(from, to),
            Err(e) => Err(e),
        },
    }
}

/// Across volumes: copy into a new file (never over one), keep the modification
/// time, then remove `from`; when anything fails, the copy goes again.
fn copy_then_remove(from: &Path, to: &Path) -> io::Result<()> {
    let mut src = File::open(from)?;
    let modified = src.metadata()?.modified();
    let mut dst = OpenOptions::new().write(true).create_new(true).open(to)?;
    // A megabyte at a time: `io::copy` alone takes 8 KB.
    let copied = io::copy(&mut io::BufReader::with_capacity(1 << 20, &mut src), &mut dst)
        .and_then(|_| match modified {
            Ok(m) => dst.set_modified(m),
            Err(_) => Ok(()), // a file system without modification times
        })
        .and_then(|_| dst.sync_all());
    drop((src, dst));
    if let Err(e) = copied.and_then(|_| fs::remove_file(from)) {
        let _ = fs::remove_file(to);
        return Err(e);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    #[test]
    fn a_file_at_the_target_is_never_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a.zip"), dir.path().join("b.zip"));
        std::fs::write(&a, "moving").unwrap();
        std::fs::write(&b, "already there").unwrap();
        let e = move_no_replace(&a, &b).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::AlreadyExists, "{e}");
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "moving");
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "already there");

        let c = dir.path().join("sub").join("c.zip");
        std::fs::create_dir(c.parent().unwrap()).unwrap();
        move_no_replace(&a, &c).unwrap();
        assert!(!a.exists());
        assert_eq!(std::fs::read_to_string(&c).unwrap(), "moving");
        assert_eq!(move_no_replace(&a, &b).unwrap_err().kind(), io::ErrorKind::NotFound, "a gone source");
    }

    #[test]
    fn a_copy_keeps_the_modification_time_and_replaces_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a.zip"), dir.path().join("b.zip"));
        std::fs::write(&a, "data").unwrap();
        let then = SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000);
        File::options().write(true).open(&a).unwrap().set_modified(then).unwrap();
        copy_then_remove(&a, &b).unwrap();
        assert!(!a.exists());
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "data");
        assert_eq!(std::fs::metadata(&b).unwrap().modified().unwrap(), then);

        std::fs::write(&a, "other").unwrap();
        assert_eq!(copy_then_remove(&a, &b).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "data", "the target stays");
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "other", "the source stays");
    }

    #[cfg(windows)]
    #[test]
    fn long_paths_move() {
        let dir = tempfile::tempdir().unwrap();
        let deep = (0..6).fold(dir.path().to_path_buf(), |p, i| p.join(format!("{i}-{}", "x".repeat(50))));
        std::fs::create_dir_all(&deep).unwrap();
        let (a, b) = (deep.join("a.zip"), deep.join("b.zip"));
        assert!(b.as_os_str().len() > 260);
        std::fs::write(&a, "deep").unwrap();
        move_no_replace(&a, &b).unwrap();
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "deep");
    }
}
