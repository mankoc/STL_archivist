//! Jobs on archives and their helpers: components, Rescan and thumbnails, deleting, moving and sorting files, the AI tagger.

use super::*;

// ── components ───────────────────────────────────────────────────────────────

/// An unknown component is named, or a variant it does not have.
pub(super) fn bad_components(ids: &[String], variants: &BTreeMap<String, String>) -> bool {
    use crate::components::{IDS, variants as offered};
    ids.is_empty()
        || ids.iter().any(|c| !IDS.contains(&c.as_str()))
        || variants.iter().any(|(id, v)| !offered(id).contains(&v.as_str()))
}

/// What may be named instead of [`bad_components`].
pub(super) fn components_hint() -> String {
    use crate::components::{IDS, variants};
    let v: Vec<String> = IDS.iter().filter(|id| !variants(id).is_empty()).map(|id| format!("{id}: {:?}", variants(id))).collect();
    let v = if v.is_empty() { String::new() } else { format!(", with variants among {}", v.join(", ")) };
    format!("choose components among {IDS:?}{v}")
}

/// Download and install optional components.
pub(super) fn install_components(lib: &Library, job: &Job, ids: &[String], variants: &BTreeMap<String, String>) -> Result<String, String> {
    let log = |line: String| lib.job_log(job, line);
    let n = crate::components::install(&lib.place(), &job.ctl, &log, ids, variants)?;
    Ok(format!("{n} component(s) installed"))
}

// ── archive tools ────────────────────────────────────────────────────────────

/// Read the models' archives again.
pub(super) fn rescan(lib: &Library, job: &Job, ids: &[i64]) -> Result<String, String> {
    let log = |line: String| lib.job_log(job, line);
    let out = crate::archive_tools::rescan_models(lib, &job.ctl, &log, ids)?;
    job.touch_sidecars(out.touched);
    Ok(format!("{} of {} model(s) updated", out.done, ids.len()))
}

/// Make the models' pictures from their archives again, at most `max` each.
pub(super) fn generate_thumbnails(lib: &Library, job: &Job, ids: &[i64], max: Option<usize>) -> Result<String, String> {
    let log = |line: String| lib.job_log(job, line);
    let max = max.unwrap_or_else(|| LibrarySettings::load(&lib.config.data_dir).max_thumbnails());
    let out = crate::archive_tools::generate_thumbnails(lib, &job.ctl, &log, ids, max, false)?;
    job.touch_sidecars(out.touched);
    Ok(format!("thumbnails generated for {} of {} model(s)", out.done, ids.len()))
}

/// Look for supports in the models' files.
pub(super) fn check_supports(lib: &Library, job: &Job, ids: &[i64]) -> Result<String, String> {
    let log = |line: String| lib.job_log(job, line);
    let out = crate::archive_tools::check_supports(lib, &job.ctl, &log, ids)?;
    job.touch_sidecars(out.touched);
    let doubtful = if out.doubtful > 0 { format!("; {} named as supported without any seen (see the log)", out.doubtful) } else { String::new() };
    Ok(format!(
        "{} file(s) of {} model(s) checked: {} with supports, {} of them not known from their names{doubtful}",
        out.files, out.models, out.supported, out.new
    ))
}

/// Render missing previews: a picture drawn of each catalogued model without images, when
/// its archive has a model file.
pub(super) fn render_previews(lib: &Library, job: &Job) -> Result<String, String> {
    let ids = lib.db.with(maintenance::models_without_images).map_err(db_err)?;
    if ids.is_empty() {
        return Ok("every model has an image".to_string());
    }
    lib.job_log(job, format!("{} model(s) without images.", ids.len()));
    let log = |line: String| lib.job_log(job, line);
    let max = LibrarySettings::load(&lib.config.data_dir).max_thumbnails().max(1);
    let out = crate::archive_tools::generate_thumbnails(lib, &job.ctl, &log, &ids, max, true)?;
    job.touch_sidecars(out.touched);
    let left = lib.db.with(maintenance::models_without_images).map_err(db_err)?.len();
    Ok(format!("{} of {} model(s) now have a picture", ids.len().saturating_sub(left), ids.len()))
}

/// Delete the models' archives (or move them to the trash folder), and their records.
pub(super) fn delete_files(lib: &Library, job: &Job, ids: &[i64]) -> Result<String, String> {
    let log = |line: String| lib.job_log(job, line);
    let (deleted, failed, paths) = crate::archive_tools::delete_files(lib, &job.ctl, &log, ids)?;
    job.touch_sidecars(paths);
    // Nothing deleted and something failed: the job failed, with the first reason.
    if deleted == 0
        && let Some(first) = failed.first()
    {
        let more = if failed.len() > 1 { format!(" (and {} more, see the log)", failed.len() - 1) } else { String::new() };
        return Err(format!("could not delete {first}{more}"));
    }
    Ok(format!("{deleted} archive(s) deleted{}", if failed.is_empty() { String::new() } else { format!(", {} failed", failed.len()) }))
}

/// Take files out of a model's archive.
pub(super) fn remove_archive_files(lib: &Library, job: &Job, id: i64, names: &[String], check: bool) -> Result<String, String> {
    let log = |line: String| lib.job_log(job, line);
    let (path, _, summary) = crate::archive_tools::remove_archive_files(lib, &job.ctl, &log, id, names, check)?;
    job.touch_sidecars([path]);
    Ok(summary)
}

/// Take files out of several models' archives, one after the other. One that fails stays as it is,
/// and the others go on.
pub(super) fn remove_files_from_archives(lib: &Library, job: &Job, archives: &[ArchiveNames], check: bool) -> Result<String, String> {
    let log = |line: String| lib.job_log(job, line);
    let ids: Vec<i64> = archives.iter().map(|a| a.id).collect();
    let paths = lib.db.with(|c| storage::model_editor::archive_paths(c, &ids)).map_err(db_err)?;
    // The progress after each archive, in megabytes of all of them.
    let size = |id: &i64| paths.get(id).and_then(|p| std::fs::metadata(stl_core::relpath::on_disk(p)).ok()).map_or(0, |m| m.len());
    let after: Vec<u64> = ids.iter().scan(0, |sum, id| {
        *sum += size(id);
        Some(*sum / stl_core::archive::edit::MB)
    }).collect();
    job.ctl.set_total(after.last().map_or(1, |all| (*all).max(1)));
    let (mut files, mut changed, mut failed) = (0, 0, Vec::new());
    for (k, (archive, after)) in archives.iter().zip(after).enumerate() {
        if job.stopped() {
            break;
        }
        update(job, |i| i.phase = Some(format!("Archive {} of {}", k + 1, archives.len())));
        match crate::archive_tools::remove_archive_files(lib, &job.ctl, &log, archive.id, &archive.names, check) {
            Ok((path, removed, summary)) => {
                log(format!("{path}: {summary}"));
                files += removed;
                changed += usize::from(removed > 0);
                job.touch_sidecars([path]);
            }
            Err(e) => failed.push(format!("{}: {e}", paths.get(&archive.id).cloned().unwrap_or_else(|| format!("model {}", archive.id)))),
        }
        // What is removed is not read, nor is an archive that fails.
        job.ctl.advance(after.saturating_sub(job.ctl.progress().0));
    }
    // At the end, where a log cut short still has them.
    failed.iter().for_each(|f| log(format!("ERROR {f}")));
    if changed == 0
        && let Some(first) = failed.first()
    {
        return Err(format!("{} archive(s) failed (see the log): {first}", failed.len()));
    }
    let failures = if failed.is_empty() { String::new() } else { format!(", {} failed (see the log)", failed.len()) };
    Ok(format!("{files} file(s) removed from {changed} of {} archive(s){failures}", archives.len()))
}

/// Sort Files: plan, move every archive or none, then point the records at
/// the new paths in one transaction.
pub(super) fn relocate_library(lib: &Library, job: &Job, id: i64, root: &str, apply: bool, fix_case: bool) -> Result<String, String> {
    use storage::libraries;
    let name = lib.db.with(|c| libraries::get(c, id)).map_err(db_err)?.ok_or_else(|| format!("no library folder {id}"))?.name;
    lib.job_log(job, format!("Checking the archives of {name} under {root}…"));
    let check = lib.db.with(|c| Ok(libraries::check_relocate(c, id, root, Some(&job.ctl)))).map_err(db_err)??;
    for m in &check.missing_examples {
        lib.job_log(job, format!("Not found: {m}"));
    }
    let applied = apply && !job.stopped();
    if applied {
        lib.db.with_tx(|tx| libraries::relocate(tx, id, root, &check, fix_case)).map_err(db_err)?;
        lib.job_log(job, format!("{name} now lives in {root}."));
    }
    let summary = format!(
        "{} of {} found, {} with another letter case, {} missing{}",
        check.found,
        check.total,
        check.case_only.len(),
        check.missing,
        if applied { "; moved" } else { " (checked only)" }
    );
    job.set_result(JobResult::Relocation(Relocation {
        library: id,
        root: root.to_string(),
        total: check.total,
        found: check.found,
        case_only: check.case_only.len(),
        missing: check.missing,
        missing_examples: check.missing_examples.clone(),
        inner: check.inner.len(),
        applied,
    }));
    Ok(summary)
}

/// Move the models' archives into folders built from `pattern`.
pub(super) fn sort_files(lib: &Library, job: &Job, ids: &[i64], target_dir: &str, pattern: &str, missing: &str) -> Result<String, String> {
    if !LibrarySettings::load(&lib.config.data_dir).file_sorting_enabled() {
        return Err("sorting files is not allowed in Settings → Archive files".into());
    }
    let (sources, own) = lib
        .db
        .with(|c| Ok::<_, rusqlite::Error>((storage::model_files::sort_sources(c, ids)?, storage::names::OwnPatterns::load(c)?)))
        .map_err(db_err)?;
    let own = |dir: &std::path::Path| own.of(&dir.to_string_lossy()).map(str::to_string);
    let rows = stl_core::sort_files::preview(&sources, ids, std::path::Path::new(target_dir), pattern, missing, &own);
    for r in rows.iter().filter(|r| !r.moves()) {
        lib.job_log(job, format!("{}: {} ({})", r.status, r.from, r.to));
    }
    job.ctl.set_total(rows.len() as u64);
    let moved = stl_core::sort_files::execute(&rows)?;
    let recorded = lib.db.with_tx(|tx| {
        storage::model_files::set_archive_paths(tx, &moved, Some(target_dir))?;
        storage::names::keep_sorted(tx, pattern, &sources, &moved)
    });
    job.ctl.advance(rows.len() as u64);
    // The files have moved either way: say where, and refresh both folders' sidecars.
    for r in rows.iter().filter(|r| r.moves()) {
        lib.job_log(job, format!("Moved: {} → {}", r.from, r.to));
    }
    job.touch_sidecars(rows.iter().filter(|r| r.moves()).map(|r| r.from.clone()).chain(moved.iter().map(|(_, p)| p.clone())));
    match recorded {
        Ok(kept) => {
            for (folder, pattern) in kept {
                lib.job_log(job, format!("Pattern kept for {folder}: {pattern}"));
            }
        }
        Err(e) => {
            return Err(format!(
                "the files were moved but their records could not be updated ({e}): crawl {target_dir} to find them again"
            ));
        }
    }
    let others = rows.iter().filter(|r| r.status == "FILE").count();
    Ok(if others > 0 {
        format!("moved {} archive(s) and {others} other file(s)", moved.len())
    } else {
        format!("moved {} archive(s)", moved.len())
    })
}

/// *Rename to match pattern*: plan, rename every archive or none, then update the records.
pub(super) fn rename_files(lib: &Library, job: &Job, ids: &[i64]) -> Result<String, String> {
    if !LibrarySettings::load(&lib.config.data_dir).file_sorting_enabled() {
        return Err("renaming files is not allowed in Settings → Archive files".into());
    }
    let (sources, patterns) = lib
        .db
        .with(|c| Ok::<_, rusqlite::Error>((storage::model_files::sort_sources(c, ids)?, storage::names::patterns_of(c, ids)?)))
        .map_err(db_err)?;
    let rows = stl_core::sort_files::renames(&sources, ids, &patterns);
    let left: Vec<_> = rows.iter().filter(|r| !r.moves() && r.status != "SAME").collect();
    for r in &left {
        lib.job_log(job, format!("{}: {} ({})", r.status, r.from, r.to));
    }
    job.ctl.set_total(rows.len() as u64);
    let moved = stl_core::sort_files::execute(&rows)?;
    let recorded = lib.db.with_tx(|tx| storage::model_files::set_archive_paths(tx, &moved, None));
    job.ctl.advance(rows.len() as u64);
    // `execute` returns the rows that move, in their order.
    for (r, (_, to)) in rows.iter().filter(|r| r.moves()).zip(&moved) {
        lib.job_log(job, format!("Renamed: {} → {to}", r.from));
    }
    job.touch_sidecars(moved.iter().map(|(_, p)| p.clone()));
    if let Err(e) = recorded {
        return Err(format!("the files were renamed but their records could not be updated ({e}): crawl their folders to find them again"));
    }
    let same = rows.iter().filter(|r| r.status == "SAME").count();
    let mut summary = format!("renamed {} archive(s)", moved.len());
    if same > 0 {
        summary.push_str(&format!(", {same} had their name already"));
    }
    if !left.is_empty() {
        summary.push_str(&format!(", {} left as they are (see the log)", left.len()));
    }
    Ok(summary)
}

// ── AI tagger ────────────────────────────────────────────────────────────────

/// Ask the AI for a model's tags, and more.
pub(super) fn ai_suggest(lib: &Library, job: &Job, id: i64, max_tags: usize, ignore_meta: bool, collections: bool) -> Result<String, String> {
    let log = |line: String| lib.job_log(job, line);
    job.ctl.set_total(1);
    let s = crate::ai::suggest(lib, &job.ctl, &log, id, max_tags, ignore_meta, collections).inspect_err(|e| log_rate_limit(lib, job, e))?;
    job.ctl.advance(1);
    let msg = format!("{}: {} tag(s) suggested", s.title, s.tags.len());
    job.set_result(JobResult::AiSuggestion(Box::new(s)));
    Ok(msg)
}

/// Ask the AI for a model's metadata.
pub(super) fn ai_fields(lib: &Library, job: &Job, id: i64) -> Result<String, String> {
    let log = |line: String| lib.job_log(job, line);
    job.ctl.set_total(1);
    let f = crate::ai::infer_fields(lib, &job.ctl, &log, id).inspect_err(|e| log_rate_limit(lib, job, e))?;
    job.ctl.advance(1);
    let msg = format!("{}: metadata inferred", if f.title.is_empty() { format!("#{id}") } else { f.title.clone() });
    job.set_result(JobResult::AiFields(Box::new(f)));
    Ok(msg)
}

/// Ask the AI for a path pattern that fits a folder's archives.
pub(super) fn ai_pattern(lib: &Library, job: &Job, folder: &str, ids: &[i64]) -> Result<String, String> {
    let log = |line: String| lib.job_log(job, line);
    job.ctl.set_total(1);
    let p = crate::ai::infer_pattern(lib, &job.ctl, &log, folder, ids).inspect_err(|e| log_rate_limit(lib, job, e))?;
    job.ctl.advance(1);
    let msg = format!("pattern {} (reads {} of {} sampled paths)", p.pattern, p.fits, p.sampled);
    job.set_result(JobResult::AiPattern(Box::new(p)));
    Ok(msg)
}

/// Ask about every model, `ai_at_once` of them at the same time, and `take` the answers one by one
/// as they come, each with its model's place in `ids`. The first model goes alone: what fails there
/// (most likely the setup) would fail for all. That ends the job, as do a rate limit and an answer
/// that could not be taken; the other failures are logged and skipped.
fn each_model<T>(
    lib: &Library,
    job: &Job,
    ids: &[i64],
    ask: impl Fn(i64) -> Result<T, String> + Sync,
    take: impl FnMut(usize, T) -> Result<(), String> + Send,
) -> Result<(), String> {
    job.ctl.set_total(ids.len() as u64);
    let take = Mutex::new(take);
    let one = |k: usize| {
        match ask(ids[k]) {
            Ok(answer) => take.lock().unwrap_or_else(|e| e.into_inner())(k, answer)?,
            Err(_) if job.ctl.stop_requested() => return Ok(()), // cut short, not a failure
            Err(e) if k == 0 || e.starts_with(crate::ai::RATE_LIMITED) => return Err(e),
            Err(e) => lib.job_log(job, format!("Error: model #{}: {e}", ids[k])),
        }
        job.ctl.advance(1);
        Ok(())
    };
    let (next, ended) = (AtomicUsize::new(0), OnceLock::new());
    let work = |most: usize| {
        for _ in 0..most {
            if ended.get().is_some() || job.stopped() {
                return;
            }
            let k = next.fetch_add(1, Ordering::Relaxed);
            if k >= ids.len() {
                return;
            }
            if let Err(e) = one(k) {
                let _ = ended.set(e); // the first one counts
            }
        }
    };
    work(1);
    std::thread::scope(|threads| {
        for _ in 1..LibrarySettings::load(&lib.config.data_dir).ai_at_once() {
            threads.spawn(|| work(ids.len()));
        }
        work(ids.len());
    });
    match ended.into_inner() {
        Some(e) => {
            log_rate_limit(lib, job, &e);
            Err(e)
        }
        None => Ok(()),
    }
}

/// The error that ended a job, with what had been saved until a rate limit was hit.
fn saved_until(e: String, saved: usize, ids: &[i64]) -> String {
    if e.starts_with(crate::ai::RATE_LIMITED) { format!("{e} (saved {saved} of {} model(s))", ids.len()) } else { e }
}

/// "AI fill" over a selection: infer and save each model's fields.
pub(super) fn ai_fill(lib: &Library, job: &Job, ids: &[i64], overwrite: bool) -> Result<String, String> {
    let log = |line: String| lib.job_log(job, line);
    let mut saved = 0usize;
    let fill = |id| crate::ai::fill(lib, &job.ctl, &log, id, overwrite);
    each_model(lib, job, ids, fill, |_, path| {
        if let Some(path) = path {
            saved += 1;
            job.touch_sidecars([path]);
        }
        Ok(())
    })
    .map_err(|e| saved_until(e, saved, ids))?;
    Ok(format!("filled {saved} of {} model(s)", ids.len()))
}

/// Check each model's metadata with the model; the problems go in the result, also those found
/// until an error ended the job.
pub(super) fn ai_check(lib: &Library, job: &Job, ids: &[i64]) -> Result<String, String> {
    let log = |line: String| lib.job_log(job, line);
    let mut found = Vec::new();
    let done = each_model(lib, job, ids, |id| crate::ai::check(lib, &job.ctl, &log, id), |k, issues| {
        for i in &issues {
            log(format!("{}: {} — {}", i.title, i.field, i.problem));
        }
        found.push((k, issues));
        Ok(())
    });
    found.sort_unstable_by_key(|&(k, _)| k);
    let checked = found.len();
    let rows: Vec<_> = found.into_iter().flat_map(|(_, issues)| issues).collect();
    let msg = format!("{} problem(s) in {checked} of {} model(s)", rows.len(), ids.len());
    job.set_result(JobResult::AiIssues { rows });
    done.map(|()| msg)
}

/// An error line (`Error: `, shown in red) when the model's rate limit was hit.
fn log_rate_limit(lib: &Library, job: &Job, e: &str) {
    if e.starts_with(crate::ai::RATE_LIMITED) {
        lib.job_log(job, format!("Error: {e}. Stopped; try again later."));
    }
}

/// `_BatchThread`: suggest and save each model.
pub(super) fn ai_tag(lib: &Library, job: &Job, ids: &[i64], overwrite: bool, ignore_meta: bool, max_tags: usize, collections: bool) -> Result<String, String> {
    let log = |line: String| lib.job_log(job, line);
    let mut saved = 0usize;
    let suggest = |id| crate::ai::suggest(lib, &job.ctl, &log, id, max_tags, ignore_meta, collections);
    each_model(lib, job, ids, suggest, |_, s| {
        if let Some(path) = crate::ai::commit(lib, s.model_id, s.fields, &s.tags, overwrite)? {
            saved += 1;
            job.touch_sidecars([path]);
        }
        Ok(())
    })
    .map_err(|e| saved_until(e, saved, ids))?;
    Ok(format!("saved {saved} of {} model(s)", ids.len()))
}
