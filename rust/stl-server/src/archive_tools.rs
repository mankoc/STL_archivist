//! Archive tools on selected models (the desktop browser's context menu):
//! Rescan, Generate Thumbnails, Delete Files, and Warning Details; removing files from
//! inside one archive.

use std::collections::{HashMap, HashSet};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use rayon::prelude::*;
use serde::Serialize;
use stl_core::ahead;
use stl_core::control::Control;
use stl_core::rescan::{self, Options};
use stl_core::rules::{self, Checks, Marks, PresupportPatterns};
use stl_core::storage::libraries::{FolderPatterns, Roots};
use stl_core::storage::{model_files, names, supports, crawl as crawl_db, jobs as jobs_db};
use utoipa::ToSchema;

use crate::Library;
use crate::error::{ApiError, db_err};
use crate::library_settings::LibrarySettings;

/// The rescan settings, the presupport patterns compiled once for the job.
pub(crate) fn options(lib: &Library, settings: &LibrarySettings) -> Result<Options, String> {
    Ok(Options {
        unrar: lib.config.unrar_tool(),
        warn: settings.checks(),
        patterns: PresupportPatterns::new(Some(&settings.presupport_patterns())).map_err(|e| e.to_string())?,
        low_compression: settings.warn_low_compression().then(|| settings.low_compression_threshold()),
        slicer_previews: settings.slicer_previews(),
        render_previews: settings.render_previews(),
    })
}

fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

/// What a per-model job did: counts, and the archive paths it changed.
#[derive(Default)]
pub struct Outcome {
    pub done: usize,
    pub touched: Vec<String>,
}

/// Fill the model's empty fields with the path pattern of its folder.
fn apply_folder_pattern(lib: &Library, roots: &Roots, id: i64, path: &str) -> Result<(), String> {
    let Some((library, rel)) = roots.locate(path) else { return Ok(()) };
    let patterns = lib.db.with(|c| FolderPatterns::load(c, library)).map_err(db_err)?;
    let matched = patterns.of(rel.folder()).zip(roots.root(library)).and_then(|(pattern, root)| stl_core::crawler::match_pattern(pattern, path, root));
    match matched {
        Some(ex) => lib.db.with_tx(|tx| crawl_db::reapply_pattern(tx, id, &ex)).map_err(db_err),
        None => Ok(()),
    }
}

/// `read` done to each model's archive (its path, size, time and hash as recorded, and what is
/// known of its files' supports) by the crawl's
/// workers, and the results given to `store` in order, with the model's number in `ids` from 1,
/// until the job is stopped. Models without a record are passed over.
fn each_archive<R: Send>(
    lib: &Library,
    settings: &LibrarySettings,
    ctl: &Control,
    ids: &[i64],
    read: impl Fn(&str, Option<i64>, Option<i64>, &str, &Marks) -> R + Sync,
    mut store: impl FnMut(usize, i64, String, R) -> Result<(), String>,
) -> Result<(), String> {
    let pool = ahead::workers(lib.job_workers(settings)).map_err(|e| e.to_string())?;
    ctl.set_total(ids.len() as u64);
    let record = |id| lib.db.with(|c| Ok((jobs_db::rescan_state(c, id)?, supports::marks(c, id)?))).map_err(db_err);
    let records = ids.iter().enumerate().map(|(k, &id)| (k + 1, id, record(id)));
    ahead::in_order(
        &pool,
        records,
        |(k, id, record)| {
            let found = match record? {
                (Some((Some(path), size, mtime, hash)), marks) if !ctl.is_stopped() => {
                    let result = read(&path, size, mtime, &hash, &marks);
                    Some((path, result))
                }
                _ => None,
            };
            Ok::<_, String>((k, id, found))
        },
        |done| {
            let (k, id, found) = done?;
            if ctl.is_stopped() {
                return Ok(ControlFlow::Break(()));
            }
            ctl.advance(1);
            if let Some((path, result)) = found {
                store(k, id, path, result)?;
            }
            Ok(ControlFlow::Continue(()))
        },
    )
}

/// Rescan: re-read each archive's metadata, rules and hash, keeping user edits
/// (`storage::jobs::apply_rescan`), and read its folder's path pattern again, as a crawl does.
pub fn rescan_models(lib: &Library, ctl: &Control, log: &dyn Fn(String), ids: &[i64]) -> Result<Outcome, String> {
    let settings = LibrarySettings::load(&lib.config.data_dir);
    let opts = options(lib, &settings)?;
    let roots = lib.db.with(Roots::load).map_err(db_err)?;
    let mut out = Outcome::default();
    let read = |path: &str, size, mtime, hash: &str, marks: &Marks| rescan::rescan(path, size, mtime, hash, marks, &opts);
    each_archive(lib, &settings, ctl, ids, read, |_, id, path, read| {
        let applied = match read {
            Ok(values) => lib.db.with_tx(|tx| Ok::<_, rusqlite::Error>(jobs_db::apply_rescan(tx, id, &values))).map_err(db_err)?.map_err(|e| e.clone()),
            Err(e) => Err(e),
        };
        match applied {
            Ok(true) => {
                apply_folder_pattern(lib, &roots, id, &path)?;
                out.done += 1;
                out.touched.push(path);
            }
            Ok(false) => {}
            Err(e) => log(format!("{}: {e}", file_name(&path))),
        }
        Ok(())
    })?;
    opts.patterns.gave_up().into_iter().for_each(log);
    Ok(out)
}

/// Generate Thumbnails: replace each model's images with up to `max` from its archive.
/// `render`: draw a picture of an archive left without one, whatever the setting says.
pub fn generate_thumbnails(lib: &Library, ctl: &Control, log: &dyn Fn(String), ids: &[i64], max: usize, render: bool) -> Result<Outcome, String> {
    let settings = LibrarySettings::load(&lib.config.data_dir);
    let mut opts = options(lib, &settings)?;
    opts.render_previews |= render;
    let size = settings.max_thumb_size();
    let mut out = Outcome::default();
    let read = |path: &str, _, _, _: &str, marks: &Marks| rescan::thumbnails(path, max, size, marks, &opts);
    each_archive(lib, &settings, ctl, ids, read, |k, id, path, made| {
        log(format!("[{k}/{}] {}", ids.len(), file_name(&path)));
        let t = match made {
            Ok(t) => t,
            Err(e) => {
                log(format!("  WARNING: {e}, skipping"));
                return Ok(());
            }
        };
        for f in &t.failed {
            log(format!("  WARNING: thumbnail conversion failed for {f}"));
        }
        let stored = lib
            .db
            .with_tx(|tx| jobs_db::replace_thumbnails(tx, Some(&lib.thumbs), id, &t.thumbs, t.warning.as_deref()))
            .map_err(db_err)?;
        if let Some((n, drops)) = stored {
            lib.drop_thumbs(&drops).map_err(db_err)?;
            log(format!("  {n} thumbnail(s) stored"));
            out.done += 1;
            out.touched.push(path);
        }
        Ok(())
    })?;
    if ctl.is_stopped() {
        log("Thumbnail generation cancelled".into());
    }
    opts.patterns.gave_up().into_iter().for_each(log);
    Ok(out)
}

/// The most the check for supports holds of an archive at once, in bytes unpacked; a larger file
/// is read alone.
const CHECK_BYTES: u64 = 512 << 20;

/// How many of the files of these sizes the check for supports reads at once: at least one. One of
/// unknown size counts as a large one.
fn check_batch(sizes: impl Iterator<Item = Option<u64>>) -> usize {
    let mut bytes = 0u64;
    let fits = |size: &Option<u64>| {
        bytes = bytes.saturating_add(size.unwrap_or(CHECK_BYTES));
        bytes <= CHECK_BYTES
    };
    sizes.take_while(fits).count().max(1)
}

/// What a check for supports found.
#[derive(Default)]
pub struct SupportCheck {
    /// Models whose files were looked at.
    pub models: usize,
    pub files: usize,
    /// Files with supports, and those of them no name told of.
    pub supported: usize,
    pub new: usize,
    /// Files named as supported in which none were seen.
    pub doubtful: usize,
    pub touched: Vec<String>,
}

/// Look at the shape of the `.stl` files in the models' archives, and record those with supports
/// (`stl_core::pillars`): they count as presupported, whatever their names. One archive after
/// the other, its files by the crawl's workers.
pub fn check_supports(lib: &Library, ctl: &Control, log: &dyn Fn(String), ids: &[i64]) -> Result<SupportCheck, String> {
    let settings = LibrarySettings::load(&lib.config.data_dir);
    let opts = options(lib, &settings)?;
    let pool = ahead::workers(lib.job_workers(&settings)).map_err(|e| e.to_string())?;
    let mut out = SupportCheck::default();
    ctl.set_total(ids.len() as u64);
    for &id in ids {
        if ctl.is_stopped() {
            break;
        }
        let record = lib.db.with(|c| jobs_db::rescan_state(c, id)).map_err(db_err)?;
        if let Some((Some(path), ..)) = record {
            match look_for_supports(&path, &|_| true, ctl, &pool, &opts) {
                Ok((names, checked, unread)) => {
                    if unread > 0 {
                        log(format!("{}: {unread} .stl file(s) could not be read", file_name(&path)));
                    }
                    let by_name = |c: &&supports::Checked| rules::looks_presupported(&c.name, &opts.patterns);
                    let (with, without): (Vec<_>, Vec<_>) = checked.iter().partition(|c| c.supports);
                    let new = with.iter().filter(|c| !by_name(c)).count();
                    let doubtful: Vec<&str> = without.iter().filter(|c| by_name(c)).map(|c| c.name.as_str()).collect();
                    if !with.is_empty() || !doubtful.is_empty() {
                        log(format!("{}: {} of {} file(s) have supports, {new} not known from the names", file_name(&path), with.len(), checked.len()));
                    }
                    doubtful.iter().take(10).for_each(|n| log(format!("  named as supported, but none seen: {n}")));
                    out.models += usize::from(!checked.is_empty());
                    out.files += checked.len();
                    out.supported += with.len();
                    out.new += new;
                    out.doubtful += doubtful.len();
                    if lib.db.with_tx(|tx| supports::record(tx, id, &names, &checked, &opts)).map_err(db_err)? == Some(true) {
                        out.touched.push(path);
                    }
                }
                Err(e) => log(format!("{}: {e}", file_name(&path))),
            }
        }
        ctl.advance(1);
    }
    opts.patterns.gave_up().into_iter().for_each(log);
    Ok(out)
}

/// The names in the archive at `path`, its `.stl` files that were looked at (of those `which` takes, by
/// name), and how many could not be.
fn look_for_supports(path: &str, which: &dyn Fn(&str) -> bool, ctl: &Control, pool: &rayon::ThreadPool, opts: &Options) -> Result<(Vec<String>, Vec<supports::Checked>, usize), String> {
    let path = stl_core::relpath::on_disk(path);
    let path = Path::new(&path);
    if !path.is_file() {
        return Err("archive not found".into());
    }
    let members = stl_core::archive::list_members(path).map_err(|e| e.to_string())?;
    let wanted: Vec<&stl_core::archive::ArchiveMember> = members.iter().filter(|m| rules::is_stl(&m.name) && m.size != Some(0) && which(&m.name)).collect();
    let (mut checked, mut unread) = (Vec::new(), 0);
    let mut rest = wanted.as_slice();
    while !rest.is_empty() && !ctl.is_stopped() {
        let (now, later) = rest.split_at(check_batch(rest.iter().map(|m| m.size)));
        rest = later;
        let names: Vec<String> = now.iter().map(|m| m.name.clone()).collect();
        let read = stl_core::archive::read_members_with(path, &names, &opts.unrar).unwrap_or_default();
        let seen: Vec<(String, bool)> = pool.install(|| {
            read.into_par_iter().filter_map(|(name, bytes)| stl_core::render::outlines_of(&name, bytes).map(|o| (name, o.supports()))).collect()
        });
        let before = checked.len();
        checked.extend(seen.into_iter().filter_map(|(name, supports)| {
            let crc = now.iter().find(|m| m.name == name)?.crc;
            Some(supports::Checked { name, crc, supports })
        }));
        unread += now.len() - (checked.len() - before).min(now.len());
    }
    Ok((members.iter().map(|m| m.name.clone()).collect(), checked, unread))
}

/// Where Delete Files puts archives: the trash folder, or nowhere (deleted).
fn trash(settings: &LibrarySettings) -> Result<Option<PathBuf>, String> {
    if !settings.use_trash_folder() {
        return Ok(None);
    }
    let path = settings.trash_folder_path();
    if path.trim().is_empty() {
        return Err("no trash folder is set in Settings → Archive files: choose one, or turn the trash folder off there to delete files for good".into());
    }
    Ok(Some(PathBuf::from(path.trim())))
}

/// `_move_to_trash`: move the archive into the trash folder (a free name: a file
/// already there is never replaced) and write a JSON recovery note beside it. Returns
/// where it is now.
fn move_to_trash(file: &Path, trash: &Path, title: Option<&str>, creator: Option<&str>, hash: Option<&str>) -> Result<PathBuf, String> {
    let stem = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let suffix = file.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let mut dest = trash.join(file.file_name().ok_or("no file name")?);
    let mut n = 1;
    loop {
        match stl_core::fsmove::move_no_replace(file, &dest) {
            Ok(()) => break,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n <= 10_000 => {
                dest = trash.join(format!("{stem}_{n}{suffix}"));
                n += 1;
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    let note = serde_json::json!({
        "original_path": file.to_string_lossy(),
        "title": title,
        "creator": creator,
        "archive_hash": hash,
        "deleted_at": stl_core::storage::writes::utc_now_text(),
    });
    let mut sidecar = dest.clone().into_os_string();
    sidecar.push(".json");
    if let Err(e) = std::fs::write(&sidecar, serde_json::to_string_pretty(&note).unwrap_or_default()) {
        tracing::warn!("could not write the recovery note {}: {e}", Path::new(&sidecar).display());
    }
    Ok(dest)
}

/// Put the file `new` in the place of the archive `file`, which went to `kept` in the trash
/// folder. When that fails, the archive is moved back.
fn put_in_place(new: &Path, file: &Path, kept: PathBuf) -> Result<(), String> {
    stl_core::fsmove::move_no_replace(new, file).map_err(|e| match stl_core::fsmove::move_no_replace(&kept, file) {
        Ok(()) => {
            let mut note = kept.into_os_string();
            note.push(".json");
            let _ = std::fs::remove_file(note);
            e.to_string()
        }
        Err(back) => format!("{e}; the archive is in the trash folder, {}, and could not be moved back: {back}", kept.display()),
    })
}

/// Of the files `names` to remove from the archive at `path`, those to keep after all: the `.stl` files
/// that count as presupported and in whose shape no supports are seen, or that cannot be read. Each
/// is logged. Files of other types cannot be checked, and one not taken for presupported was
/// chosen for another reason: both go.
fn without_supports(lib: &Library, ctl: &Control, log: &dyn Fn(String), path: &str, names: &[String], (marks, settings, opts): (&Marks, &LibrarySettings, &Options)) -> Result<HashSet<String>, String> {
    let asked: HashSet<&str> = names.iter().map(String::as_str).filter(|n| rules::is_stl(n) && marks.presupported(n, &opts.patterns)).collect();
    if asked.is_empty() {
        return Ok(HashSet::new());
    }
    log(format!("Checking {} presupported file(s) for supports…", asked.len()));
    let pool = ahead::workers(lib.job_workers(settings)).map_err(|e| e.to_string())?;
    let (members, checked, _) = look_for_supports(path, &|n| asked.contains(n), ctl, &pool, opts)?;
    if ctl.is_stopped() {
        return Err("nothing was removed".into());
    }
    let seen: HashMap<&str, bool> = checked.iter().map(|c| (c.name.as_str(), c.supports)).collect();
    let mut keep = HashSet::new();
    // A name the archive does not have is left to the removal, which refuses it.
    for name in members.into_iter().filter(|n| asked.contains(n.as_str())) {
        let why = match seen.get(name.as_str()) {
            Some(true) => continue,
            Some(false) => "no supports seen",
            None => "could not be read",
        };
        if !keep.contains(&name) {
            log(format!("Kept, {why}: {name}"));
            keep.insert(name);
        }
    }
    Ok(keep)
}

/// Remove the files `names` from inside a model's archive: a new archive without them is
/// written beside it, checked, and put in its place; then the record follows (file list,
/// hash, warnings, the images made from the files). The whole archive as it was always goes to
/// the trash folder, whatever *use trash folder* says of deleted archives. Needs that folder and
/// *allow archive edit* in the library settings. `check`: presupported files in which no supports
/// are seen stay ([`without_supports`]). Returns the archive's path, how many files were removed, and
/// what was done. A total that `ctl` has already, for several archives, stays.
pub fn remove_archive_files(lib: &Library, ctl: &Control, log: &dyn Fn(String), id: i64, names: &[String], check: bool) -> Result<(String, usize, String), String> {
    let settings = LibrarySettings::load(&lib.config.data_dir);
    if !settings.allow_archive_edit() {
        return Err("removing files from archives is not allowed in Settings → Archive files".into());
    }
    let trash = PathBuf::from(settings.trash_folder_path().trim());
    if trash.as_os_str().is_empty() {
        return Err("no trash folder is set in Settings → Archive files: the archive as it is now is kept there".into());
    }
    std::fs::create_dir_all(&trash).map_err(|e| format!("trash folder {}: {e}", trash.display()))?;
    let opts = options(lib, &settings)?;
    let row = lib.db.with(|c| model_files::deletion_rows(c, &[id])).map_err(db_err)?.pop();
    let (_, path, title, creator, hash) = row.ok_or_else(|| format!("no model {id}"))?;
    let path = path.unwrap_or_default();
    let mut file = PathBuf::from(stl_core::relpath::on_disk(&path));
    if file.is_symlink() {
        // The archive it points to is the one to change, not the link.
        file = file.canonicalize().map_err(|e| format!("{path}: {e}"))?;
    }
    let md = std::fs::metadata(&file).map_err(|_| "the archive is not on disk".to_string())?;
    let before: Vec<String> = stl_core::archive::list_members(&file).map_err(|e| e.to_string())?.into_iter().map(|m| m.name).collect();

    let marks = lib.db.with(|c| supports::marks(c, id)).map_err(db_err)?;
    let keep = if check { without_supports(lib, ctl, log, &path, names, (&marks, &settings, &opts))? } else { HashSet::new() };
    let names: Vec<String> = names.iter().filter(|n| !keep.contains(*n)).cloned().collect();
    let kept_note = if keep.is_empty() { String::new() } else { format!("; {} kept, without supports seen (see the log)", keep.len()) };
    if names.is_empty() {
        return Ok((path, 0, format!("0 file(s) removed{kept_note}")));
    }

    // Beside the archive, so that taking its place is a rename; no archive by its name, so
    // that a crawl passes it over. One left by a server that was killed is overwritten.
    let mut new = file.clone().into_os_string();
    new.push(stl_core::archive::edit::UNFINISHED);
    let new = PathBuf::from(new);
    log(format!("Writing {} without {} file(s)…", file_name(&path), names.len()));
    if ctl.progress().1 == 0 {
        ctl.set_total((md.len() / stl_core::archive::edit::MB).max(1));
    }
    let files = stl_core::archive::edit::remove_members(&file, &names, &new, ctl).map_err(|e| if ctl.is_stopped() { "nothing was removed".to_string() } else { e })?;
    let size = std::fs::metadata(&new).map_or(0, |m| m.len());
    let placed = (|| {
        let now = std::fs::metadata(&file).map_err(|e| e.to_string())?;
        if crawl_db::stat_of(&now) != crawl_db::stat_of(&md) {
            return Err("the archive was changed by another program meanwhile; nothing was removed".to_string());
        }
        #[cfg(unix)]
        std::fs::set_permissions(&new, md.permissions()).map_err(|e| e.to_string())?;
        let kept = move_to_trash(&file, &trash, title.as_deref(), creator.as_deref(), hash.as_deref())?;
        log(format!("The archive as it was: {}", kept.display()));
        put_in_place(&new, &file, kept)
    })();
    if let Err(e) = placed {
        let _ = std::fs::remove_file(&new);
        return Err(format!("{}: {e}", file_name(&path)));
    }

    names.iter().for_each(|n| log(format!("Removed: {n}")));
    // Read again: the marks may have changed while the archive was written.
    let (state, marks) = lib.db.with(|c| Ok((jobs_db::removal_state(c, id)?, supports::marks(c, id)?))).map_err(db_err)?;
    let (warning, presupports) = state.unwrap_or_default();
    let values = rescan::after_removal(&path, (&before, &marks), files, warning.as_deref(), presupports.as_deref(), &opts);
    let applied = lib.db.with_tx(|tx| jobs_db::apply_removal(tx, id, &names, &values).map_err(ApiError::internal));
    let drops = applied.map_err(|e| format!("the files were removed, but the record was not updated (rescan the model): {}", e.message))?;
    lib.drop_thumbs(&drops.unwrap_or_default()).map_err(db_err)?;
    opts.patterns.gave_up().into_iter().for_each(log);
    let mb = |n: u64| format!("{:.1} MB", n as f64 / (1 << 20) as f64);
    Ok((path, names.len(), format!("{} file(s) removed, {} before, {} now{kept_note}", names.len(), mb(md.len()), mb(size))))
}

/// Delete Files: move each archive to the trash folder (or delete it), then
/// remove the records whose file step succeeded. Needs *allow file delete* in
/// the library settings. Returns how many were deleted, the errors (`path:
/// why`) and the paths deleted. A stop ends it between files: the records of
/// those already gone are removed.
pub fn delete_files(lib: &Library, ctl: &Control, log: &dyn Fn(String), ids: &[i64]) -> Result<(usize, Vec<String>, Vec<String>), String> {
    let settings = LibrarySettings::load(&lib.config.data_dir);
    if !settings.allow_file_delete() {
        return Err("deleting archive files is not allowed in Settings → Archive files".into());
    }
    let trash = trash(&settings)?;
    if let Some(t) = &trash {
        std::fs::create_dir_all(t).map_err(|e| format!("trash folder {}: {e}", t.display()))?;
    }
    let rows = lib.db.with(|c| model_files::deletion_rows(c, ids)).map_err(db_err)?;
    ctl.set_total(rows.len() as u64);
    let (mut done, mut failed, mut paths) = (Vec::new(), Vec::new(), Vec::new());
    for (id, path, title, creator, hash) in rows {
        if ctl.is_stopped() {
            break;
        }
        ctl.advance(1);
        let path = path.unwrap_or_default();
        let file = Path::new(&path);
        let step = if !file.exists() {
            // Its drive or share may only be away: the record is all there is of it then.
            Err("the archive is not on disk, so its record stays (Remove from library removes it)".to_string())
        } else if let Some(t) = &trash {
            move_to_trash(file, t, title.as_deref(), creator.as_deref(), hash.as_deref()).map(|_| ())
        } else {
            std::fs::remove_file(file).map_err(|e| e.to_string())
        };
        match step {
            Ok(()) => {
                log(format!("{} {}", if trash.is_some() { "Moved to trash:" } else { "Deleted:" }, path));
                done.push((id, path.clone()));
                paths.push(path);
            }
            Err(e) => {
                log(format!("ERROR {path}: {e}"));
                failed.push(format!("{path}: {e}"));
            }
        }
    }
    let refs = lib.db.with_tx(|tx| model_files::delete_models_at(tx, &done)).map_err(db_err)?;
    let thumb_ids: Vec<u64> = stl_core::storage::crawl::ref_ids(&refs);
    lib.drop_thumbs(&thumb_ids).map_err(db_err)?;
    Ok((done.len(), failed, paths))
}

/// A file of an archive that causes a warning.
#[derive(Serialize, ToSchema)]
pub struct WarningMember {
    pub name: String,
    pub size: Option<u64>,
}

/// One warning of a model and what causes it.
#[derive(Serialize, ToSchema)]
pub struct WarningSection {
    pub warning: String,
    /// The members that trigger it now (empty for warnings raised by an
    /// absence, or ones that no longer reproduce).
    pub members: Vec<WarningMember>,
    /// More about a warning that is not about the archive's files: the file name expected.
    pub note: Option<String>,
}

/// Why a model has its warnings.
#[derive(Serialize, ToSchema)]
pub struct WarningDetails {
    pub sections: Vec<WarningSection>,
    /// Why the archive's files could not be listed, or which presupport pattern
    /// gave up on some of them (they were checked without it).
    pub error: Option<String>,
}

/// What the file name check's warnings leave out: the name expected, or the pattern that
/// needs the fields.
fn name_note(line: &str, pattern: &str, expected: &names::Expected) -> Option<String> {
    match expected {
        names::Expected::Name(n) if line == names::WARNING_MISMATCH => Some(format!("expected “{n}” from the pattern {pattern}")),
        names::Expected::Missing(_) if line.starts_with(names::WARNING_NEEDS) => {
            Some(format!("the folder's pattern is {pattern}; fill the field in, or change the pattern"))
        }
        _ => None,
    }
}

/// The archive's members as `(name, size)`: the catalog the last crawl or rescan stored, or,
/// for a model catalogued before file lists were stored, the archive's own; an error says
/// why neither could be had.
fn members_for_warnings(lib: &Library, id: i64, path: Option<&str>) -> Result<Vec<(String, Option<u64>)>, String> {
    let stored = lib.db.with(|c| stl_core::storage::model_views::archive_files(c, id)).unwrap_or_default();
    if !stored.is_empty() {
        return Ok(stored.into_iter().map(|(name, size, _)| (name, size.and_then(|s| u64::try_from(s).ok()))).collect());
    }
    let on_disk = path.map(stl_core::relpath::on_disk);
    match on_disk.as_deref().map(Path::new).filter(|p| p.is_file()) {
        None => Err("The archive is no longer at the catalogued path, and no file list is stored for it.".to_string()),
        Some(p) => match stl_core::archive::list_members(p) {
            Err(e) => Err(format!("The archive could not be read: {e}")),
            Ok(members) if members.is_empty() => Err("The archive could not be opened, so its files cannot be listed.".into()),
            Ok(members) => Ok(members.into_iter().map(|m| (m.name, m.size)).collect()),
        },
    }
}

/// Warning Details: which archive members trigger each stored warning line (every check on,
/// as the desktop's `_WarningDetailRunnable`), from the stored catalog: the archive is
/// opened only for a model without one, so an archive gone from disk still explains.
pub fn warning_details(lib: &Library, id: i64, path: Option<&str>, warning: Option<&str>) -> WarningDetails {
    let name = lib.db.with(|c| names::explain(c, id)).unwrap_or_default();
    let lines: Vec<String> = warning.unwrap_or("").split('\n').map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).collect();
    let mut matches: Vec<(&'static str, Vec<String>)> = Vec::new();
    let mut sizes: std::collections::HashMap<String, Option<u64>> = std::collections::HashMap::new();
    let error = match members_for_warnings(lib, id, path) {
        Err(e) => Some(e),
        Ok(members) => {
            let names: Vec<String> = members.iter().map(|(n, _)| n.clone()).collect();
            sizes.extend(members);
            let settings = LibrarySettings::load(&lib.config.data_dir);
            match PresupportPatterns::new(Some(&settings.presupport_patterns())) {
                Ok(pats) => {
                    let marks = lib.db.with(|c| supports::marks(c, id)).unwrap_or_default();
                    matches = rules::explain_warnings(&names, Checks::default(), &pats, &marks);
                    pats.gave_up().first().cloned()
                }
                Err(e) => Some(e.to_string()),
            }
        }
    };
    let sections = lines
        .into_iter()
        .map(|line| {
            let note = name.as_ref().and_then(|(pattern, e)| name_note(&line, pattern, e));
            let members = matches
                .iter()
                .find(|(w, _)| *w == line)
                .map(|(_, ms)| ms.iter().map(|n| WarningMember { name: n.clone(), size: sizes.get(n).copied().flatten() }).collect())
                .unwrap_or_default();
            WarningSection { warning: line, members, note }
        })
        .collect();
    WarningDetails { sections, error }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_for_supports_reads_files_of_any_size() {
        let of = |sizes: &[Option<u64>]| check_batch(sizes.iter().copied());
        assert_eq!(of(&[Some(1), Some(2), Some(3)]), 3);
        assert_eq!(of(&[Some(CHECK_BYTES), Some(1)]), 1);
        assert_eq!(of(&[Some(3 * CHECK_BYTES), Some(1)]), 1, "a large one alone");
        assert_eq!(of(&[Some(1), Some(CHECK_BYTES)]), 1);
        assert_eq!(of(&[None, Some(1)]), 1);
        assert_eq!(of(&[Some(1), Some(u64::MAX)]), 1);
    }
}
