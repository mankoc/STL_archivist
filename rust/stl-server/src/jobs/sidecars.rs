//! Jobs on sidecars, and backups.

use super::*;
use std::collections::{BTreeSet, HashMap};
use std::ops::ControlFlow;
use std::path::Path;
use storage::sidecar::Exported;

// ── sidecars and backups ─────────────────────────────────────────────────────

fn sidecar_folders(lib: &Library, job: &Job) -> Result<Vec<String>, String> {
    // Spelled as the archive paths' parents, as the sidecars store and match them.
    let paths = lib.db.with(duplicates::all_archive_paths).map_err(db_err)?;
    let folders: Vec<String> = paths.iter().filter_map(|p| crate::sidecars::folder_of(p)).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
    if folders.is_empty() {
        lib.job_log(job, "No folders with database records found.".into());
    }
    job.ctl.set_total(folders.len() as u64);
    Ok(folders)
}

/// Write the sidecar of every folder with records.
pub(super) fn generate_sidecars(lib: &Library, job: &Job) -> Result<String, String> {
    let settings = LibrarySettings::load(&lib.config.data_dir);
    if !settings.sidecars_enabled() {
        return Err("metadata sidecars are disabled in the library settings: enable them first".into());
    }
    let thumbs = settings.sidecar_thumbnails();
    let folders = sidecar_folders(lib, job)?;
    lib.job_log(job, format!("Processing {} folder(s); writing METADATA.7z (thumbnails: {})…", folders.len(), if thumbs { "yes" } else { "no" }));
    let (mut written, mut unchanged, mut failed, mut k) = (0usize, 0usize, 0usize, 0usize);
    storage::sidecar::export_all(&lib.db, Some(&lib.thumbs), &folders, thumbs, settings.max_workers(), |folder, done| {
        k += 1;
        let what = match done {
            Ok(Exported::Written) => {
                written += 1;
                "Updated".to_string()
            }
            Ok(Exported::Unchanged) => {
                unchanged += 1;
                "Up to date".to_string()
            }
            Ok(Exported::NoRecords) => "Skipped (no records)".to_string(),
            Ok(Exported::NoFolder) => "Skipped (folder not found)".to_string(),
            Err(e) => {
                failed += 1;
                format!("ERROR ({e})")
            }
        };
        lib.job_log(job, format!("[{k}/{}] {what}: {folder}", folders.len()));
        job.ctl.advance(1);
        if job.stopped() { ControlFlow::Break(()) } else { ControlFlow::Continue(()) }
    })
    .map_err(|e| e.to_string())?;
    let mut msg = format!("updated {written} of {} folder(s)", folders.len());
    for (n, what) in [(unchanged, "were up to date"), (failed, "failed")] {
        if n > 0 {
            msg.push_str(&format!(", {n} {what}"));
        }
    }
    Ok(msg)
}

/// Delete the sidecars of every folder with records.
pub(super) fn remove_sidecars(lib: &Library, job: &Job) -> Result<String, String> {
    let folders = sidecar_folders(lib, job)?;
    let mut removed = 0usize;
    for (k, folder) in folders.iter().enumerate() {
        if job.stopped() {
            break;
        }
        let path = std::path::Path::new(folder).join(storage::sidecar::METADATA_FILENAME);
        let n = format!("[{}/{}]", k + 1, folders.len());
        if path.is_file() {
            match std::fs::remove_file(&path) {
                Ok(()) => {
                    removed += 1;
                    lib.job_log(job, format!("{n} Removed: {}", path.display()));
                }
                Err(e) => lib.job_log(job, format!("{n} ERROR removing {}: {e}", path.display())),
            }
        }
        job.ctl.advance(1);
    }
    Ok(format!("removed {removed} sidecar(s) from {} folder(s)", folders.len()))
}

/// Folders under the crawled folders holding a sidecar or a leftover temporary
/// one (symbolic links are not followed).
fn folders_with_sidecars(roots: &[String], job: &Job) -> Vec<std::path::PathBuf> {
    let tmp_name = format!("{}.tmp", storage::sidecar::METADATA_FILENAME);
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    let mut stack: Vec<std::path::PathBuf> = roots.iter().map(std::path::PathBuf::from).collect();
    while let Some(dir) = stack.pop() {
        if job.stopped() {
            break;
        }
        if !seen.insert(dir.to_string_lossy().to_lowercase()) {
            continue;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        let mut has = false;
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                stack.push(e.path());
            } else if ft.is_file() {
                let name = e.file_name();
                has |= name == storage::sidecar::METADATA_FILENAME || name.to_string_lossy() == tmp_name;
            }
        }
        if has {
            found.push(dir);
        }
    }
    found.sort();
    found
}

/// Go through the sidecars below the crawled folders: rewrite those out of date, delete useless
/// ones.
pub(super) fn clean_sidecars(lib: &Library, job: &Job) -> Result<String, String> {
    let settings = LibrarySettings::load(&lib.config.data_dir);
    // Folders with records, by their case-folded spelling: the stored spelling and
    // the (case-folded) archive names catalogued there.
    let paths = lib.db.with(duplicates::all_archive_paths).map_err(db_err)?;
    let mut catalogued: HashMap<String, Catalogued> = HashMap::new();
    for p in &paths {
        let Some(f) = crate::sidecars::folder_of(p) else { continue };
        let name = p[f.len()..].trim_start_matches(['/', '\\']).to_lowercase();
        catalogued.entry(f.to_lowercase()).or_insert_with(|| (f, Default::default())).1.insert(name);
    }
    let roots: Vec<String> = lib.db.with(duplicates::crawled_folders).map_err(db_err)?.into_iter().map(|(p, _)| p).collect();
    lib.job_log(job, format!("Looking for sidecars under {} crawled folder(s)…", roots.len()));
    let folders = folders_with_sidecars(&roots, job);
    job.ctl.set_total(folders.len() as u64);
    let (mut rewritten, mut removed, mut kept, mut failed) = (0usize, 0usize, 0usize, 0usize);
    for (k, dir) in folders.iter().enumerate() {
        if job.stopped() {
            break;
        }
        let n = format!("[{}/{}]", k + 1, folders.len());
        let tmp = dir.join(format!("{}.tmp", storage::sidecar::METADATA_FILENAME));
        if tmp.is_file() {
            match std::fs::remove_file(&tmp) {
                Ok(()) => lib.job_log(job, format!("{n} Removed leftover: {}", tmp.display())),
                Err(e) => {
                    failed += 1;
                    lib.job_log(job, format!("{n} ERROR removing {}: {e}", tmp.display()));
                }
            }
        }
        let path = dir.join(storage::sidecar::METADATA_FILENAME);
        if !path.is_file() {
            job.ctl.advance(1);
            continue;
        }
        let entry = catalogued.get(&dir.to_string_lossy().to_lowercase());
        if let Some((outcome, what)) = clean_sidecar(lib, &settings, dir, &path, entry)? {
            match outcome {
                Cleaned::Rewritten => rewritten += 1,
                Cleaned::Removed => removed += 1,
                Cleaned::Kept => kept += 1,
                Cleaned::Failed => failed += 1,
            }
            lib.job_log(job, format!("{n} {what}"));
        }
        job.ctl.advance(1);
    }
    let mut msg = format!("{} sidecar folder(s): {rewritten} rewritten, {removed} removed, {kept} kept", folders.len());
    if failed > 0 {
        msg.push_str(&format!(", {failed} failed"));
    }
    Ok(msg)
}

/// A folder with records: its stored spelling, and the case-folded names of its archives.
type Catalogued = (String, BTreeSet<String>);

/// What *Clean sidecars* did with a sidecar.
enum Cleaned {
    Rewritten,
    Removed,
    Kept,
    Failed,
}

/// Clean the sidecar at `path` in `dir`, whose records (if any) are `entry`: what was done and
/// its line for the log, or `None` when it is up to date as far as its archives go.
fn clean_sidecar(lib: &Library, settings: &LibrarySettings, dir: &Path, path: &Path, entry: Option<&Catalogued>) -> Result<Option<(Cleaned, String)>, String> {
    let at = path.display();
    let listed = storage::sidecar::listed_archives(path);
    let Some((folder, records)) = entry else {
        // Not catalogued: useless once none of its archives exist; otherwise a crawl imports them.
        let names = match listed {
            Ok(names) => names,
            Err(e) => return Ok(Some((Cleaned::Kept, format!("Kept (cannot read it: {e:?}): {at}")))),
        };
        let present = names.iter().filter(|a| dir.join(a).exists()).count();
        if present > 0 {
            return Ok(Some((Cleaned::Kept, format!("Kept ({present} archive(s) not in the library; crawl the folder to import them): {at}"))));
        }
        return Ok(Some(match std::fs::remove_file(path) {
            Ok(()) => (Cleaned::Removed, format!("Removed (none of its archives exist): {at}")),
            Err(e) => (Cleaned::Failed, format!("ERROR removing {at}: {e}")),
        }));
    };
    // A catalogued folder's sidecar is rewritten from the database when it cannot be read or
    // lists other archives than the records.
    let why = match &listed {
        Ok(names) if names.iter().map(|a| a.to_lowercase()).collect::<BTreeSet<_>>() == *records => return Ok(None),
        Ok(_) => "out of date",
        Err(_) => "unreadable",
    };
    if !settings.sidecars_enabled() {
        return Ok(Some((Cleaned::Kept, format!("Kept (out of date, but sidecars are disabled): {at}"))));
    }
    let export = |c: &rusqlite::Connection| Ok::<_, rusqlite::Error>(storage::sidecar::export(c, Some(&lib.thumbs), folder, settings.sidecar_thumbnails()));
    Ok(Some(match lib.db.with(export).map_err(db_err)? {
        Ok(_) => (Cleaned::Rewritten, format!("Rewritten ({why}): {at}")),
        Err(e) => (Cleaned::Failed, format!("ERROR rewriting {at}: {e:?}")),
    }))
}

/// Make a backup; a scheduled one also lets old scheduled ones go.
pub(super) fn backup(lib: &Library, job: &Job, scheduled: bool) -> Result<String, String> {
    let name = if scheduled { crate::backup_schedule::scheduled_name() } else { crate::api::backups::new_name() };
    let dir = crate::api::backups::dir(&lib.config.data_dir);
    let dest = dir.join(&name);
    lib.job_log(job, format!("Backing up the database, thumbnails and settings to {}…", dest.display()));
    let settings = lib.config.data_dir.join(stl_core::backup::SETTINGS_FILE);
    let size = lib
        .db
        .with(|c| Ok::<_, rusqlite::Error>(stl_core::backup::write(c, &lib.thumbs, Some(&settings), &dest, &job.ctl)))
        .map_err(db_err)?
        .map_err(|e| e.to_string())?;
    if scheduled {
        let keep = LibrarySettings::load(&lib.config.data_dir).backup_keep();
        for old in crate::backup_schedule::prune(&dir, keep as usize) {
            lib.job_log(job, format!("Deleted the older scheduled backup {old}"));
        }
    }
    Ok(format!("{name}: {:.1} MB", size as f64 / (1024.0 * 1024.0)))
}
