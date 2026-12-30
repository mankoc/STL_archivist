//! Archive catalogs: member names, CRCs and sizes, read without decompressing.
//!
//! The member list feeds the archive fingerprint (`archive_hash`), so what these
//! readers return must not change: names and CRCs of existing archives must keep
//! giving the fingerprints already stored (compatibility rule 1 in
//! `docs/rust-migration-plan.md`).
//!
//! * ZIP: a port of CPython 3.14's `zipfile` catalog reader (`zip.rs`).
//! * 7z: `sevenz-rust2`, with `py7zr`'s name rule (`\` becomes `/`).
//! * RAR: a port of `rarfile`'s catalog (`rar.rs`).
//!
//! Whenever a catalog looks unusual, these readers return an error instead of
//! guessing: the crawler then gives the archive a fallback fingerprint from its
//! size and date, and a rescan reports that it cannot read it.

pub mod edit;
mod rar;
mod sevenz;
mod zip;

use std::fmt;
use std::path::Path;

use crate::fingerprint::{self, Member};

/// One catalog entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveMember {
    pub name: String,
    pub crc: u32,
    /// Uncompressed size; `None` when the catalog does not record it.
    pub size: Option<u64>,
}

/// Why an archive could not be listed or read.
#[derive(Debug)]
pub enum ArchiveError {
    Io(std::io::Error),
    /// Corrupt, truncated or not an archive of the expected type.
    Format(String),
    /// A valid archive using something this reader does not handle (yet).
    Unsupported(String),
}

impl fmt::Display for ArchiveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ArchiveError::Io(e) => write!(f, "I/O error: {e}"),
            ArchiveError::Format(m) => write!(f, "bad archive: {m}"),
            ArchiveError::Unsupported(m) => write!(f, "unsupported: {m}"),
        }
    }
}

impl std::error::Error for ArchiveError {}

impl From<std::io::Error> for ArchiveError {
    fn from(e: std::io::Error) -> Self {
        ArchiveError::Io(e)
    }
}

/// A damaged archive, or not one of the expected type.
pub(crate) fn format_err(msg: impl Into<String>) -> ArchiveError {
    ArchiveError::Format(msg.into())
}

fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default()
}

/// Catalog of the archive at `path`, chosen by extension (`.zip`, `.7z`, `.rar`).
pub fn list_members(path: &Path) -> Result<Vec<ArchiveMember>, ArchiveError> {
    list_as(path, &extension(path))
}

/// [`list_members`] of a file that has another extension than `kind`, its type.
fn list_as(path: &Path, kind: &str) -> Result<Vec<ArchiveMember>, ArchiveError> {
    match kind {
        "zip" => zip::list_members(path),
        "7z" => sevenz::list_members(path),
        "rar" => rar::list_members(path),
        other => Err(ArchiveError::Unsupported(format!("archive type .{other}"))),
    }
}

/// Decompressed bytes of the named members, as `(name, data)`.
///
/// Names that are missing or empty, and damaged members (bad CRC and the like,
/// per member for ZIP), are left out, and so is what the reader does not handle (an
/// encrypted member, a compression method) as long as something else could be
/// read: with nothing read, that fails the call.
pub fn read_members(path: &Path, names: &[String]) -> Result<Vec<(String, Vec<u8>)>, ArchiveError> {
    read_members_with(path, names, "")
}

/// [`read_members`] with the UnRAR tool `.rar` members need (`""`: none, so
/// compressed RAR members are unsupported).
pub fn read_members_with(path: &Path, names: &[String], unrar: &str) -> Result<Vec<(String, Vec<u8>)>, ArchiveError> {
    read_within(path, names, unrar, MAX_READ_BYTES)
}

/// The most one [`read_members`] call reads, by the catalog sizes of the members
/// asked for (the readers stop at those sizes): a backstop for every caller, which
/// still checks what it asks for. Members past it are left out, as members the
/// reader cannot read are.
const MAX_READ_BYTES: u64 = 2 << 30;

/// Why members were left out for [`MAX_READ_BYTES`].
const OVER_READ_LIMIT: &str = "the members asked for are larger than 2 GiB in all";

/// [`read_members_with`] reading at most `budget` bytes.
fn read_within(path: &Path, names: &[String], unrar: &str, budget: u64) -> Result<Vec<(String, Vec<u8>)>, ArchiveError> {
    let budget = ReadBudget(budget);
    match extension(path).as_str() {
        "zip" => zip::read_members(path, names, budget),
        "7z" => sevenz::read_members(path, names, budget),
        "rar" => rar::read_members(path, names, unrar, budget),
        other => Err(ArchiveError::Unsupported(format!("archive type .{other}"))),
    }
}

/// What a read may still take, in bytes.
struct ReadBudget(u64);

impl ReadBudget {
    /// Whether a member of `size` bytes still fits; if so, it counts.
    fn take(&mut self, size: u64) -> bool {
        let fits = size <= self.0;
        if fits {
            self.0 -= size;
        }
        fits
    }
}

/// Archive fingerprint (`archive_hash`) computed from the catalog.
pub fn fingerprint(path: &Path) -> Result<String, ArchiveError> {
    Ok(fingerprint_of(&list_members(path)?))
}

/// Archive fingerprint (`archive_hash`) of a catalog [`list_members`] read.
pub fn fingerprint_of(members: &[ArchiveMember]) -> String {
    let mut members: Vec<Member> = members.iter().map(|m| Member { name: m.name.clone(), crc: m.crc }).collect();
    fingerprint::archive_fingerprint(&mut members)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// `members` in a ZIP or 7z archive at `path`, stored.
    fn write_archive(path: &Path, members: &[(&str, Vec<u8>)]) {
        if path.extension().is_some_and(|e| e == "zip") {
            let mut z = ::zip::ZipWriter::new(std::fs::File::create(path).unwrap());
            let o = ::zip::write::SimpleFileOptions::default().compression_method(::zip::CompressionMethod::Stored);
            for (name, data) in members {
                z.start_file(*name, o).unwrap();
                z.write_all(data).unwrap();
            }
            z.finish().unwrap();
        } else {
            let mut w = sevenz_rust2::ArchiveWriter::create(path).unwrap();
            for (name, data) in members {
                w.push_archive_entry(sevenz_rust2::ArchiveEntry::new_file(name), Some(std::io::Cursor::new(data.clone()))).unwrap();
            }
            w.finish().unwrap();
        }
    }

    #[test]
    fn a_read_stops_at_its_budget() {
        let dir = tempfile::tempdir().unwrap();
        let members = [("a.bin", vec![b'a'; 1000]), ("b.bin", vec![b'b'; 1000]), ("c.bin", vec![b'c'; 1000])];
        let names: Vec<String> = members.iter().map(|(n, _)| n.to_string()).collect();
        for file in ["x.zip", "x.7z"] {
            let path = dir.path().join(file);
            write_archive(&path, &members);
            let read = |budget| read_within(&path, &names, "", budget);
            assert_eq!(read(u64::MAX).unwrap().len(), 3, "{file}");
            let some: Vec<String> = read(2500).unwrap().into_iter().map(|(n, _)| n).collect();
            assert_eq!(some, ["a.bin", "b.bin"], "{file}: the members that fit, the others left out");
            match read(500) {
                Err(ArchiveError::Unsupported(why)) => assert_eq!(why, OVER_READ_LIMIT, "{file}"),
                other => panic!("{file}: {other:?}"),
            }
        }
        assert_eq!(MAX_READ_BYTES, 2 << 30);
    }
}
