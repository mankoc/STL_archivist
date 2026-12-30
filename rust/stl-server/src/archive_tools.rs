//! Archive tools on selected models (the desktop browser's context menu):
//! Rescan, Generate Thumbnails, Delete Files, and Warning Details.

use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use serde::Serialize;
use stl_core::ahead;
use stl_core::control::Control;
use stl_core::rescan::{self, Options};
use stl_core::rules::{self, Checks, PresupportPatterns};
use stl_core::storage::libraries::{FolderPatterns, Roots};
use stl_core::storage::{model_files, names, crawl as crawl_db, jobs as jobs_db};
use utoipa::ToSchema;

use crate::Library;
use crate::error::db_err;
use crate::library_settings::LibrarySettings;

/// The rescan settings, the presupport patterns compiled once for the job.
fn options(lib: &Library, settings: &LibrarySettings) -> Result<Options, String> {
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

/// `read` done to each model's archive (its path, size, time and hash as recorded) by the crawl's
/// workers, and the results given to `store` in order, with the model's number in `ids` from 1,
/// until the job is stopped. Models without a record are passed over.
fn each_archive<R: Send>(
    lib: &Library,
    settings: &LibrarySettings,
    ctl: &Control,
    ids: &[i64],
    read: impl Fn(&str, Option<i64>, Option<i64>, &str) -> R + Sync,
    mut store: impl FnMut(usize, i64, String, R) -> Result<(), String>,
) -> Result<(), String> {
    let pool = ahead::workers(settings.max_workers()).map_err(|e| e.to_string())?;
    ctl.set_total(ids.len() as u64);
    let records = ids.iter().enumerate().map(|(k, &id)| (k + 1, id, lib.db.with(|c| jobs_db::rescan_state(c, id)).map_err(db_err)));
    ahead::in_order(
        &pool,
        records,
        |(k, id, record)| {
            let found = match record? {
                Some((Some(path), size, mtime, hash)) if !ctl.is_stopped() => {
                    let result = read(&path, size, mtime, &hash);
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
    let read = |path: &str, size, mtime, hash: &str| rescan::rescan(path, size, mtime, hash, &opts);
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
    let read = |path: &str, _, _, _: &str| rescan::thumbnails(path, max, size, &opts);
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

/// Where Delete Files puts archives: the trash folder, or nowhere (deleted).
fn trash(settings: &LibrarySettings) -> Option<PathBuf> {
    let path = settings.trash_folder_path();
    (settings.use_trash_folder() && !path.is_empty()).then(|| PathBuf::from(path))
}

/// `_move_to_trash`: move the archive into the trash folder (a free name: a file
/// already there is never replaced) and write a JSON recovery note beside it.
fn move_to_trash(file: &Path, trash: &Path, title: Option<&str>, creator: Option<&str>, hash: Option<&str>) -> Result<(), String> {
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
    Ok(())
}

/// Delete Files: move each archive to the trash folder (or delete it), then
/// remove the records whose file step succeeded. Needs *allow file delete* in
/// the library settings. Returns how many were deleted, the errors (`path:
/// why`) and the paths deleted. A stop ends it between files: the records of
/// those already gone are removed.
pub fn delete_files(lib: &Library, ctl: &Control, log: &dyn Fn(String), ids: &[i64]) -> Result<(usize, Vec<String>, Vec<String>), String> {
    let settings = LibrarySettings::load(&lib.config.data_dir);
    if !settings.allow_file_delete() {
        return Err("deleting archive files is disabled in the library settings (allow file delete)".into());
    }
    let trash = trash(&settings);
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
            Ok(())
        } else if let Some(t) = &trash {
            move_to_trash(file, t, title.as_deref(), creator.as_deref(), hash.as_deref())
        } else {
            std::fs::remove_file(file).map_err(|e| e.to_string())
        };
        match step {
            Ok(()) => {
                log(format!("{} {}", if trash.is_some() { "Moved to trash:" } else { "Deleted:" }, path));
                done.push(id);
                paths.push(path);
            }
            Err(e) => {
                log(format!("ERROR {path}: {e}"));
                failed.push(format!("{path}: {e}"));
            }
        }
    }
    let refs = lib.db.with_tx(|tx| model_files::delete_models(tx, &done)).map_err(db_err)?;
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
                    matches = rules::explain_warnings(&names, Checks::default(), &pats);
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
