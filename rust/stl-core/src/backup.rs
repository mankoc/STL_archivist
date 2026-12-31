//! Library backups: the desktop's Backup / Restore (`backup_restore_dialog.py`)
//! layout, one `.7z` holding `models.db`, `thumbnails.lmdb/` and
//! `settings.json` at its root, so either side restores the other's backups.
//!
//! Writing takes consistent snapshots of the open library (`VACUUM INTO` for the
//! database, a read transaction for the thumbnails), so it works while the
//! library is in use. Restoring replaces those files and must run with the
//! library closed (the caller holds the library lock).

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use sevenz_rust2::encoder_options::{EncoderOptions, Lzma2Options};
use sevenz_rust2::{Archive, ArchiveEntry, ArchiveWriter, BlockDecoder, EncoderConfiguration, EncoderMethod, Password};

use crate::control::Control;
use crate::thumbstore::ThumbStore;

/// The model database in the data directory (and in backups). Before 2026.43.10 it was
/// `stlLibrary.db`; older data directories are not read (their libraries are recreated).
pub const DB_FILE: &str = "models.db";
/// A sync's database changes, in place of `models.db` (see `storage::delta`).
pub const DELTA_FILE: &str = "delta.db";
/// The thumbnail store's folder, in the data directory and in a backup.
pub const THUMB_DIR: &str = "thumbnails.lmdb";
/// The library settings, in the data directory and in a backup.
pub const SETTINGS_FILE: &str = "settings.json";
const LMDB_DATA: &str = "data.mdb";
/// The thumbnail store's entry in a backup.
const THUMBS: &str = "thumbnails.lmdb/data.mdb";

/// Why a backup could not be made or restored.
#[derive(Debug)]
pub enum BackupError {
    Io(io::Error),
    Db(rusqlite::Error),
    Store(String),
    Archive(String),
    /// Not a library backup (no database inside).
    Invalid(String),
    Stopped,
}

impl std::fmt::Display for BackupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BackupError::Io(e) => write!(f, "I/O error: {e}"),
            BackupError::Db(e) => write!(f, "database: {e}"),
            BackupError::Store(e) => write!(f, "thumbnail store: {e}"),
            BackupError::Archive(e) => write!(f, "archive: {e}"),
            BackupError::Invalid(e) => write!(f, "not a library backup: {e}"),
            BackupError::Stopped => write!(f, "stopped"),
        }
    }
}

impl std::error::Error for BackupError {}

impl From<io::Error> for BackupError {
    fn from(e: io::Error) -> Self {
        BackupError::Io(e)
    }
}

impl From<rusqlite::Error> for BackupError {
    fn from(e: rusqlite::Error) -> Self {
        BackupError::Db(e)
    }
}

impl From<sevenz_rust2::Error> for BackupError {
    fn from(e: sevenz_rust2::Error) -> Self {
        BackupError::Archive(e.to_string())
    }
}

/// A backup operation's result.
pub type Result<T> = std::result::Result<T, BackupError>;

/// Removes its path (file or folder) when dropped: temporary snapshots.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = if self.0.is_dir() { fs::remove_dir_all(&self.0) } else { fs::remove_file(&self.0) };
    }
}

/// What is read and written in one go. Below it an SSD spends its time on the calls; a megabyte is too much for
/// the system to read ahead meanwhile, which makes a copy on a hard disk a quarter slower.
const CHUNK: usize = 256 << 10;

fn processors() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get())
}

/// A backup's archive being written, until `ctl` stops it.
struct Pack<'a> {
    archive: ArchiveWriter<BufWriter<File>>,
    ctl: &'a Control,
}

impl<'a> Pack<'a> {
    /// Its files are compressed at LZMA2's fastest level, in parts of 4 MB, on half of the processors. A database
    /// of 100 MB takes 1 s that way instead of 42 at the usual level, for 33 MB instead of 27, which is little
    /// beside the thumbnails; and the parts are unpacked side by side too.
    fn create(path: &Path, ctl: &'a Control) -> Result<Pack<'a>> {
        let quick = EncoderOptions::Lzma2(Lzma2Options::from_level_mt(0, processors().div_ceil(2) as u32, 4 << 20));
        let mut archive = ArchiveWriter::new(BufWriter::with_capacity(CHUNK, File::create(path)?))?;
        archive.set_content_methods(vec![EncoderConfiguration::new(EncoderMethod::LZMA2).with_options(quick)]);
        Ok(Pack { archive, ctl })
    }

    /// The files from here on as they are: thumbnails are JPEGs, and compressing them again only costs time.
    fn stop_compressing(&mut self) {
        self.archive.set_content_methods(vec![EncoderMethod::COPY.into()]);
    }

    /// Add the file `path`, or, when that differs, what `from` reads, with the dates of `path`.
    fn push(&mut self, name: &str, path: &Path, from: impl Read) -> Result<()> {
        let from = BufReader::with_capacity(CHUNK, Until { from, ctl: self.ctl });
        match self.archive.push_archive_entry(ArchiveEntry::from_path(path, name.to_string()), Some(from)) {
            Ok(_) => Ok(()),
            Err(_) if self.ctl.stop_requested() => Err(BackupError::Stopped),
            Err(e) => Err(e.into()),
        }
    }

    fn file(&mut self, name: &str, path: &Path) -> Result<()> {
        self.push(name, path, File::open(path)?)
    }
}

/// A reader that fails once `ctl` is stopped (it does not wait while paused: snapshots are held open meanwhile).
struct Until<'a, R> {
    from: R,
    ctl: &'a Control,
}

impl<R: Read> Read for Until<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.ctl.stop_requested() {
            return Err(io::Error::other("stopped"));
        }
        self.from.read(buf)
    }
}

/// Write a backup of the open library to `dest` (`.7z`). `settings` is the
/// library's `settings.json`, when there is one. Progress counts the three
/// steps (the database's copy, the database, the thumbnails). Returns the
/// backup's size in bytes.
pub fn write(conn: &Connection, store: &ThumbStore, settings: Option<&Path>, dest: &Path, ctl: &Control) -> Result<u64> {
    let failed = |e: heed::Error| BackupError::Store(e.to_string());
    write_with(dest, settings, ctl, |path| snapshot(conn, path), |pack, path| {
        // Straight from the store, unless that carries much that was deleted.
        if store.free_share().map_err(failed)? <= 0.1 {
            return store.read_through(|file| pack.push(THUMBS, &store.file(), file)).map_err(failed)?;
        }
        store.copy_compacted(path).map_err(failed)?;
        pack.file(THUMBS, path)
    })
}

/// A consistent copy of the open database at `path` (`VACUUM INTO`).
fn snapshot(conn: &Connection, path: &Path) -> Result<&'static str> {
    conn.execute("VACUUM INTO ?1", [path.to_string_lossy()])?;
    Ok(DB_FILE)
}

/// What [`write_sync`] packed.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SyncPackage {
    /// Its size in bytes.
    pub size: u64,
    /// Thumbnail blobs sent, and left out (the receiver has them).
    pub sent: u64,
    pub skipped: u64,
    /// The database's changes only (`delta.db`), when they were few enough;
    /// else the whole database.
    pub delta: Option<crate::storage::delta::Built>,
}

/// A sync's package (`.7z`, the backup layout): like [`write`], but its
/// thumbnail store holds every image's reference and only the blobs not in
/// `have` (the receiver has those; the import completes the store from its
/// own). With the receiver's fingerprints (`theirs`), the database travels as
/// a delta (`delta.db`, see `storage::delta`) when the schemas match and it
/// holds at most a third of the rows. Not a backup to keep.
pub fn write_sync(
    conn: &Connection,
    store: &ThumbStore,
    settings: Option<&Path>,
    dest: &Path,
    have: &HashSet<Vec<u8>>,
    theirs: Option<&crate::storage::delta::State>,
    ctl: &Control,
) -> Result<SyncPackage> {
    let mut counts = (0, 0);
    let mut delta = None;
    let database = |path: &Path| -> Result<&'static str> {
        if let Some(theirs) = theirs {
            let tx = conn.unchecked_transaction()?;
            match crate::storage::delta::write_delta(&tx, theirs, path) {
                Ok(Some(built)) if built.rows.saturating_mul(3) <= built.total => {
                    delta = Some(built);
                    return Ok(DELTA_FILE);
                }
                _ => {
                    let _ = fs::remove_file(path);
                }
            }
        }
        snapshot(conn, path)
    };
    let size = write_with(dest, settings, ctl, database, |pack, path| {
        let dir = Scratch(path.with_extension("store"));
        let _ = fs::remove_dir_all(&dir.0);
        let partial = ThumbStore::open(&dir.0).map_err(|e| BackupError::Store(e.to_string()))?;
        let copied = store.copy_partial(&partial, have, ctl);
        partial.close();
        counts = copied.map_err(|e| if ctl.is_stopped() { BackupError::Stopped } else { BackupError::Store(e.to_string()) })?;
        fs::rename(dir.0.join(LMDB_DATA), path)?;
        pack.file(THUMBS, path)
    })?;
    Ok(SyncPackage { size, sent: counts.0, skipped: counts.1, delta })
}

/// [`write`] with the database file written by `database` to the path given
/// (it names the entry), and the thumbnail store added by `thumbnails`, which
/// gets a path for a file of its own.
fn write_with(
    dest: &Path,
    settings: Option<&Path>,
    ctl: &Control,
    database: impl FnOnce(&Path) -> Result<&'static str>,
    thumbnails: impl FnOnce(&mut Pack, &Path) -> Result<()>,
) -> Result<u64> {
    let dir = dest.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let stem = dest.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "backup".into());
    ctl.set_total(3);

    let db = Scratch(dir.join(format!(".{stem}.db.tmp")));
    let _ = fs::remove_file(&db.0);
    let db_entry = database(&db.0)?;
    ctl.advance(1);
    if ctl.is_stopped() {
        return Err(BackupError::Stopped);
    }

    let tmp = Scratch(dir.join(format!(".{stem}.tmp")));
    let mut pack = Pack::create(&tmp.0, ctl)?;
    pack.file(db_entry, &db.0)?;
    drop(db);
    if let Some(s) = settings.filter(|s| s.is_file()) {
        pack.file(SETTINGS_FILE, s)?;
    }
    ctl.advance(1);
    if ctl.is_stopped() {
        return Err(BackupError::Stopped);
    }

    let lmdb = Scratch(dir.join(format!(".{stem}.lmdb.tmp")));
    let _ = fs::remove_file(&lmdb.0);
    pack.stop_compressing();
    thumbnails(&mut pack, &lmdb.0)?;
    pack.archive.finish()?;
    fs::rename(&tmp.0, dest)?;
    std::mem::forget(tmp);
    ctl.advance(1);
    Ok(fs::metadata(dest)?.len())
}

/// The entries a restore takes from a backup; anything else is ignored.
fn wanted(name: &str) -> bool {
    let name = name.replace('\\', "/");
    if name.starts_with('/') || name.contains(':') || name.split('/').any(|c| c == "..") {
        return false;
    }
    name == DB_FILE || name == DELTA_FILE || name == SETTINGS_FILE || name.starts_with(&format!("{THUMB_DIR}/"))
}

/// Whether `src` is a library backup: a `.7z` with a database inside (its
/// header is read, nothing is unpacked).
pub fn check_package(src: &Path) -> Result<()> {
    let archive = Archive::open(src)?;
    if archive.files.iter().any(|f| f.name() == DB_FILE || f.name() == DELTA_FILE) {
        Ok(())
    } else {
        Err(BackupError::Invalid(format!("it holds no {DB_FILE}")))
    }
}

/// What [`extract`] takes from a backup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Parts {
    /// The database, the settings and the thumbnails.
    All,
    /// The database and the settings.
    Database,
    /// The thumbnail store.
    Thumbnails,
}

impl Parts {
    fn takes(self, name: &str) -> bool {
        let thumbnail = name.replace('\\', "/").starts_with(&format!("{THUMB_DIR}/"));
        wanted(name)
            && match self {
                Parts::All => true,
                Parts::Database => !thumbnail,
                Parts::Thumbnails => thumbnail,
            }
    }
}

/// Extract `parts` of a backup (`.7z`) into the folder `dir`, created when
/// needed. A database taken out must open and hold a `models` table.
pub fn extract(src: &Path, dir: &Path, parts: Parts) -> Result<()> {
    fs::create_dir_all(dir)?;
    let mut from = BufReader::with_capacity(CHUNK, File::open(src)?);
    let open = Password::empty();
    let archive = Archive::read(&mut from, &open)?;
    for block in 0..archive.blocks.len() {
        let block = BlockDecoder::new(processors() as u32, block, &archive, &open, &mut from);
        // Left unread when nothing of it is wanted: in our backups each file has its own.
        if !block.entries().iter().any(|e| parts.takes(e.name())) {
            continue;
        }
        block.for_each_entries(&mut |entry, reader| {
            if parts.takes(entry.name()) {
                // `takes` lets no name out of the folder.
                let to = dir.join(entry.name().replace('\\', "/"));
                fs::create_dir_all(to.parent().unwrap_or(dir))?;
                let mut to = BufWriter::with_capacity(CHUNK, File::create(to)?);
                io::copy(reader, &mut to)?;
                to.flush()?;
            } else {
                io::copy(reader, &mut io::sink())?;
            }
            Ok(true)
        })?;
    }
    if parts != Parts::Thumbnails {
        let db = dir.join(DB_FILE);
        if db.is_file() {
            check_database(&db)?;
        } else if !dir.join(DELTA_FILE).is_file() {
            return Err(BackupError::Invalid(format!("{} holds no {DB_FILE}", src.display())));
        }
    }
    Ok(())
}

/// Pages [`replace_live`] copies per step.
const PAGES_PER_STEP: std::ffi::c_int = 1024;

/// Replace the content of the open database `live` with the database file
/// `staged` (SQLite's online backup), for every connection at once: the others
/// see the old library until the copy is complete, then the new one; stopping
/// rolls it back. Both must use the same page size. Progress counts pages.
pub fn replace_live(live: &mut Connection, staged: &Path, ctl: &Control) -> Result<()> {
    let src = Connection::open_with_flags(staged, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let page_size = |c: &Connection| c.query_row("PRAGMA page_size", [], |r| r.get::<_, i64>(0));
    let (from, to) = (page_size(&src)?, page_size(live)?);
    if from != to {
        return Err(BackupError::Invalid(format!("its database pages are {from} bytes, this library's {to}")));
    }
    {
        let backup = rusqlite::backup::Backup::new(&src, live)?;
        let mut copied = 0;
        loop {
            let step = backup.step(PAGES_PER_STEP)?;
            let p = backup.progress();
            if copied == 0 {
                ctl.set_total(p.pagecount.max(0) as u64);
            }
            let now = (p.pagecount - p.remaining).max(0) as u64;
            ctl.advance(now.saturating_sub(copied));
            copied = copied.max(now);
            match step {
                rusqlite::backup::StepResult::Done => break,
                rusqlite::backup::StepResult::More => {}
                // Busy or locked: another connection is writing; try again.
                _ => std::thread::sleep(std::time::Duration::from_millis(50)),
            }
            if ctl.is_stopped() {
                return Err(BackupError::Stopped);
            }
        }
    }
    // The whole database went through the write-ahead log.
    live.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
    Ok(())
}

/// What a restore did.
#[derive(Debug)]
pub struct Restored {
    /// Where the replaced files were moved (`<data_dir>/pre-restore-<stamp>`);
    /// `None` when there was nothing to replace.
    pub previous: Option<PathBuf>,
    pub settings: bool,
    pub thumbnails: bool,
}

/// Restore a backup (`.7z`, from this module or the desktop app) into
/// `data_dir`. The library must be closed. The database, thumbnails and
/// settings it replaces are moved to `pre-restore-<stamp>`, not deleted;
/// items the backup lacks are left as they are. `stamp` names that folder.
pub fn restore(src: &Path, data_dir: &Path, stamp: &str) -> Result<Restored> {
    let staging = Scratch(data_dir.join(format!(".restore-{stamp}")));
    let _ = fs::remove_dir_all(&staging.0);
    extract(src, &staging.0, Parts::All)?;
    if !staging.0.join(DB_FILE).is_file() {
        return Err(BackupError::Invalid("a sync's package of changes cannot be restored: it holds no whole database".into()));
    }

    let previous = data_dir.join(format!("pre-restore-{stamp}"));
    fs::create_dir_all(&previous)?;
    let replace = |name: &str| -> Result<bool> {
        let new = staging.0.join(name);
        if !new.exists() {
            return Ok(false);
        }
        let old = data_dir.join(name);
        if old.exists() {
            fs::rename(&old, previous.join(name))?;
        }
        fs::rename(&new, &old)?;
        Ok(true)
    };
    // The write-ahead log and shared memory belong to the replaced database.
    for suffix in ["-wal", "-shm"] {
        let side = data_dir.join(format!("{DB_FILE}{suffix}"));
        if side.exists() {
            fs::rename(&side, previous.join(format!("{DB_FILE}{suffix}")))?;
        }
    }
    replace(DB_FILE)?;
    let thumbnails = replace(THUMB_DIR)?;
    let settings = replace(SETTINGS_FILE)?;
    let kept = fs::read_dir(&previous)?.next().is_some();
    if !kept {
        fs::remove_dir(&previous)?;
    }
    Ok(Restored { previous: kept.then_some(previous), settings, thumbnails })
}

/// A restored database must at least open and hold a `models` table.
fn check_database(path: &Path) -> Result<()> {
    let conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let ok: i64 = conn.query_row("SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'models'", [], |r| r.get(0))?;
    if ok == 0 {
        return Err(BackupError::Invalid("the database has no models table".into()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_library_entries_are_restored() {
        assert!(wanted("models.db"));
        assert!(wanted("settings.json"));
        assert!(wanted("thumbnails.lmdb/data.mdb"));
        assert!(wanted("thumbnails.lmdb\\lock.mdb"));
        assert!(!wanted("thumbnails.lmdb/../../evil"));
        assert!(!wanted("server.db"));
        assert!(!wanted("C:/Windows/x"));
        assert!(!wanted("/etc/passwd"));
    }

    #[test]
    fn backup_and_restore_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        fs::create_dir_all(&data).unwrap();
        let db_path = data.join(DB_FILE);
        {
            let conn = Connection::open(&db_path).unwrap();
            conn.execute_batch("CREATE TABLE models (id INTEGER PRIMARY KEY, title TEXT); INSERT INTO models (title) VALUES ('Dragon');")
                .unwrap();
        }
        fs::write(data.join(SETTINGS_FILE), r#"{"max_workers": 3}"#).unwrap();
        let store = ThumbStore::open(&data.join(THUMB_DIR)).unwrap();
        store.put_many(&[(7, b"jpeg bytes".as_slice())]).unwrap();

        let dest = dir.path().join("backups").join("b.7z");
        let conn = Connection::open(&db_path).unwrap();
        let size = write(&conn, &store, Some(&data.join(SETTINGS_FILE)), &dest, &Control::new()).unwrap();
        assert!(size > 0 && dest.is_file());
        let leftovers: Vec<_> = fs::read_dir(dest.parent().unwrap()).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(leftovers.len(), 1, "temporary snapshots are removed: {leftovers:?}");

        // Change the library, then restore the backup over it.
        conn.execute("UPDATE models SET title = 'Changed'", []).unwrap();
        drop(conn);
        store.close();
        fs::write(data.join(SETTINGS_FILE), "{}").unwrap();
        let r = restore(&dest, &data, "1").unwrap();
        assert!(r.settings && r.thumbnails);
        let conn = Connection::open(&db_path).unwrap();
        let title: String = conn.query_row("SELECT title FROM models", [], |r| r.get(0)).unwrap();
        assert_eq!(title, "Dragon");
        assert_eq!(fs::read_to_string(data.join(SETTINGS_FILE)).unwrap(), r#"{"max_workers": 3}"#);
        let store = ThumbStore::open(&data.join(THUMB_DIR)).unwrap();
        assert_eq!(store.get_many(&[7]).unwrap(), vec![(7, b"jpeg bytes".to_vec())]);
        assert!(r.previous.unwrap().join(DB_FILE).is_file(), "the replaced database is kept");
        assert!(!data.join(".restore-1").exists());
    }

    /// A store in use is read in place; what was deleted from another does not come along.
    #[test]
    fn thumbnails_travel_without_what_was_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let conn = Connection::open(dir.path().join("live.db")).unwrap();
        conn.execute_batch("CREATE TABLE models (id INTEGER PRIMARY KEY)").unwrap();
        let store = ThumbStore::open(&dir.path().join("thumbs")).unwrap();
        let picture = |id: u64| vec![id as u8; 20_000 + id as usize];
        let pictures: Vec<_> = (0..150).map(|id| (id, picture(id))).collect();
        store.put_many(&pictures.iter().map(|(id, d)| (*id, d.as_slice())).collect::<Vec<_>>()).unwrap();
        let mut sizes = Vec::new();
        for kept in [150, 20] {
            store.delete_many(&(kept..150).collect::<Vec<_>>()).unwrap();
            store.delete_orphan_blobs().unwrap();
            assert_eq!(store.free_share().unwrap() <= 0.1, kept == 150);
            let src = dir.path().join(format!("{kept}.7z"));
            sizes.push(write(&conn, &store, None, &src, &Control::new()).unwrap());
            let staged = dir.path().join(format!("staged{kept}"));
            extract(&src, &staged, Parts::All).unwrap();
            let copy = ThumbStore::open(&staged.join(THUMB_DIR)).unwrap();
            assert_eq!(copy.get_many(&(0..150).collect::<Vec<_>>()).unwrap(), pictures[..kept as usize]);
        }
        assert!(sizes[0] > 3_000_000 && sizes[1] < 600_000, "{sizes:?}");
        let left: Vec<_> = fs::read_dir(dir.path()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert!(!left.iter().any(|n| n.ends_with(".tmp")), "{left:?}");
    }

    #[test]
    fn a_stop_ends_the_packing() {
        struct StopsAfter<'a>(usize, &'a Control);
        impl Read for StopsAfter<'_> {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                assert!(!self.1.stop_requested(), "read after the stop");
                self.0 -= 1;
                if self.0 == 0 {
                    self.1.request_stop();
                }
                buf.fill(7);
                Ok(buf.len())
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("b.7z");
        for compressed in [true, false] {
            let ctl = Control::new();
            let mut pack = Pack::create(&dest, &ctl).unwrap();
            if !compressed {
                pack.stop_compressing();
            }
            assert!(matches!(pack.push(DB_FILE, &dest, StopsAfter(12, &ctl)), Err(BackupError::Stopped)));
        }
    }

    #[test]
    fn parts_extract_separately() {
        let dir = tempfile::tempdir().unwrap();
        let conn = Connection::open(dir.path().join("live.db")).unwrap();
        conn.execute_batch("CREATE TABLE models (id INTEGER PRIMARY KEY)").unwrap();
        let store = ThumbStore::open(&dir.path().join("thumbs")).unwrap();
        store.put_many(&[(1, b"jpeg".as_slice())]).unwrap();
        let src = dir.path().join("b.7z");
        write(&conn, &store, None, &src, &Control::new()).unwrap();

        check_package(&src).unwrap();
        let staged = dir.path().join("staged");
        extract(&src, &staged, Parts::Database).unwrap();
        assert!(staged.join(DB_FILE).is_file() && !staged.join(THUMB_DIR).exists());
        extract(&src, &staged, Parts::Thumbnails).unwrap();
        assert!(staged.join(THUMB_DIR).join(LMDB_DATA).is_file());
    }

    /// As the desktop app of old packed them: everything in one block, with what is not ours between.
    #[test]
    fn parts_extract_from_a_solid_backup() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("made.db");
        Connection::open(&db).unwrap().execute_batch("CREATE TABLE models (id INTEGER PRIMARY KEY)").unwrap();
        let files: [(&str, Vec<u8>); 5] = [
            ("notes.txt", b"not ours".to_vec()),
            (DB_FILE, fs::read(&db).unwrap()),
            ("thumbnails.lmdb/data.mdb", b"pictures".to_vec()),
            ("thumbnails.lmdb/lock.mdb", b"lock".to_vec()),
            (SETTINGS_FILE, b"{}".to_vec()),
        ];
        let src = dir.path().join("solid.7z");
        let mut w = ArchiveWriter::create(&src).unwrap();
        let entries = files.iter().map(|(name, _)| ArchiveEntry::new_file(name)).collect();
        let readers = files.iter().map(|(_, data)| sevenz_rust2::SourceReader::new(io::Cursor::new(data.clone()))).collect();
        w.push_archive_entries(entries, readers).unwrap();
        w.finish().unwrap();

        let found = |parts: Parts, name: &str| {
            let to = dir.path().join(name);
            extract(&src, &to, parts).unwrap();
            let there = |n: &str| fs::read(to.join(n)).ok();
            files.iter().map(|(n, data)| there(n).inspect(|d| assert_eq!(d, data, "{n}")).is_some()).collect::<Vec<_>>()
        };
        assert_eq!(found(Parts::All, "all"), [false, true, true, true, true]);
        assert_eq!(found(Parts::Database, "db"), [false, true, false, false, true]);
        assert_eq!(found(Parts::Thumbnails, "thumbs"), [false, false, true, true, false]);
    }

    #[test]
    fn a_sync_package_sends_only_missing_thumbnails() {
        let dir = tempfile::tempdir().unwrap();
        let conn = Connection::open(dir.path().join("live.db")).unwrap();
        conn.execute_batch("CREATE TABLE models (id INTEGER PRIMARY KEY)").unwrap();
        let store = ThumbStore::open(&dir.path().join("thumbs")).unwrap();
        store.put_many(&[(1, b"known".as_slice()), (2, b"new".as_slice())]).unwrap();
        let receiver = ThumbStore::open(&dir.path().join("receiver")).unwrap();
        receiver.put_many(&[(7, b"known".as_slice())]).unwrap();
        let have: HashSet<Vec<u8>> = receiver.blob_keys().unwrap().into_iter().collect();

        let src = dir.path().join("sync.7z");
        let p = write_sync(&conn, &store, None, &src, &have, None, &Control::new()).unwrap();
        assert!(p.size > 0 && p.delta.is_none());
        assert_eq!((p.sent, p.skipped), (1, 1), "one blob sent, one skipped");
        let leftovers: Vec<_> = fs::read_dir(dir.path()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert!(!leftovers.iter().any(|n| n.ends_with(".tmp") || n.ends_with(".store")), "{leftovers:?}");

        let staged = dir.path().join("staged");
        extract(&src, &staged, Parts::All).unwrap();
        let partial = ThumbStore::open(&staged.join(THUMB_DIR)).unwrap();
        assert_eq!(receiver.add_missing_blobs(&partial, &Control::new()).unwrap(), 1);
        assert_eq!(receiver.take_refs(&partial).unwrap(), (3, 0));
        assert_eq!(receiver.get_many(&[1, 2, 7]).unwrap(), vec![(1, b"known".to_vec()), (2, b"new".to_vec())]);
    }

    #[test]
    fn a_sync_package_can_carry_only_the_changes() {
        let dir = tempfile::tempdir().unwrap();
        let conn = Connection::open(dir.path().join("live.db")).unwrap();
        conn.execute_batch("CREATE TABLE models (id INTEGER PRIMARY KEY, title TEXT)").unwrap();
        for i in 1..=600 {
            conn.execute("INSERT INTO models (id, title) VALUES (?1, 'x')", [i]).unwrap();
        }
        let theirs = crate::storage::delta::state(&conn).unwrap();
        conn.execute("UPDATE models SET title = 'changed' WHERE id = 3", []).unwrap();
        let store = ThumbStore::open(&dir.path().join("thumbs")).unwrap();
        let src = dir.path().join("sync.7z");
        let p = write_sync(&conn, &store, None, &src, &HashSet::new(), Some(&theirs), &Control::new()).unwrap();
        let built = p.delta.expect("a delta");
        assert_eq!((built.rows, built.total, built.blocks), (127, 600, 1), "one block of 127 rows (rowids 1 to 127)");
        check_package(&src).unwrap();
        let staged = dir.path().join("staged");
        extract(&src, &staged, Parts::Database).unwrap();
        assert!(staged.join(DELTA_FILE).is_file() && !staged.join(DB_FILE).exists());
        let data = dir.path().join("data");
        fs::create_dir_all(&data).unwrap();
        assert!(matches!(restore(&src, &data, "3"), Err(BackupError::Invalid(_))), "changes alone cannot be restored");

        // Most rows changed: the whole database travels instead.
        conn.execute("UPDATE models SET title = 'all'", []).unwrap();
        let p = write_sync(&conn, &store, None, &dir.path().join("full.7z"), &HashSet::new(), Some(&theirs), &Control::new()).unwrap();
        assert!(p.delta.is_none());
    }

    #[test]
    fn a_staged_database_replaces_the_open_one() {
        let dir = tempfile::tempdir().unwrap();
        let live_path = dir.path().join("live.db");
        let mut live = Connection::open(&live_path).unwrap();
        live.execute_batch("PRAGMA journal_mode = WAL; CREATE TABLE models (title TEXT); INSERT INTO models VALUES ('old');").unwrap();
        let other = Connection::open(&live_path).unwrap();
        let staged = dir.path().join("staged.db");
        Connection::open(&staged)
            .unwrap()
            .execute_batch("CREATE TABLE models (title TEXT); CREATE TABLE extra (x); INSERT INTO models VALUES ('new'), ('newer');")
            .unwrap();

        let ctl = Control::new();
        replace_live(&mut live, &staged, &ctl).unwrap();
        let titles: Vec<String> =
            other.prepare("SELECT title FROM models ORDER BY title").unwrap().query_map([], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect();
        assert_eq!(titles, ["new", "newer"], "another connection sees the new content");
        let (done, total) = ctl.progress();
        assert!(total > 0 && done == total);

        let odd = dir.path().join("odd.db");
        Connection::open(&odd).unwrap().execute_batch("PRAGMA page_size = 8192; CREATE TABLE models (title TEXT); VACUUM;").unwrap();
        assert!(matches!(replace_live(&mut live, &odd, &ctl), Err(BackupError::Invalid(_))));
    }

    #[test]
    fn a_backup_without_a_database_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("x.7z");
        let other = dir.path().join("readme.txt");
        fs::write(&other, "hello").unwrap();
        let ctl = Control::new();
        let mut pack = Pack::create(&src, &ctl).unwrap();
        pack.file("readme.txt", &other).unwrap();
        pack.archive.finish().unwrap();
        let data = dir.path().join("data");
        fs::create_dir_all(&data).unwrap();
        assert!(matches!(restore(&src, &data, "2"), Err(BackupError::Invalid(_))));
        assert!(matches!(check_package(&src), Err(BackupError::Invalid(_))));
        assert!(check_package(&other).is_err(), "not a .7z at all");
    }
}
