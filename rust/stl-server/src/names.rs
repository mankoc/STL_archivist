//! Keeping the file name check's warnings (`stl_core::storage::names`) up to date: after
//! edits, pattern changes and jobs, for the models concerned. A failure is logged and
//! never fails what was saved.

use std::sync::Arc;

use stl_core::storage::names::{self, Patterns, Scope, Target};
use stl_core::storage::writes::utc_now_text;

use crate::Library;
use crate::jobs::JobRequest;
use crate::library_settings::LibrarySettings;

/// What a job finds before it starts, to know afterwards which models to check.
pub(crate) struct BeforeJob {
    started: String,
    patterns: Patterns,
}

impl Library {
    /// Check the file names of the models in `scope`; whether a warning changed.
    pub fn refresh_names(&self, scope: &Scope) -> bool {
        let enabled = LibrarySettings::load(&self.config.data_dir).warn_file_names();
        match self.db.with_tx(|tx| names::refresh(tx, scope, enabled)) {
            Ok(n) => n > 0,
            Err(e) => {
                tracing::warn!("file name check failed: {e}");
                false
            }
        }
    }

    /// After an edit of the models of `archive_paths` committed: check their file names,
    /// then queue their sidecars. Whether a warning changed.
    pub async fn edited(self: &Arc<Self>, archive_paths: Vec<String>) -> bool {
        if archive_paths.is_empty() {
            return false;
        }
        let scope = Scope::Paths(archive_paths.clone());
        let changed = self.run(move |lib| Ok(lib.refresh_names(&scope))).await.unwrap_or(false);
        self.schedule_sidecars(archive_paths);
        changed
    }

    /// The stored patterns and the time, before `request` runs; none for a job that only reads.
    pub(crate) fn before_job(&self, request: &JobRequest) -> Option<BeforeJob> {
        if request.read_only() {
            return None;
        }
        Some(BeforeJob { started: utc_now_text(), patterns: self.db.with(names::patterns).unwrap_or_default() })
    }

    /// After a job: check the models it changed, and those of folders whose pattern it
    /// changed. Models it left alone keep their warnings as they are (they may have been
    /// cleared), except those it was asked to read again.
    pub(crate) fn after_job(&self, request: &JobRequest, before: BeforeJob) {
        match request {
            // The warnings came with the records, whose dates are the other server's.
            JobRequest::ImportLibrary { .. } | JobRequest::Sync { .. } => {
                let enabled = LibrarySettings::load(&self.config.data_dir).warn_file_names();
                if !enabled || !self.db.with(names::any).unwrap_or(true) {
                    self.refresh_names(&Scope::All);
                }
                return;
            }
            JobRequest::Rescan { ids } => {
                self.refresh_names(&Scope::Models(ids.clone()));
            }
            _ => {}
        }
        self.refresh_names(&Scope::Since(before.started));
        let mut targets = names::changed(&before.patterns, &self.db.with(names::patterns).unwrap_or_default());
        if let JobRequest::Crawl { folder, force_rescan: true, .. } = request
            && let Ok(roots) = self.db.with(stl_core::storage::libraries::Roots::load)
            && let Some((library, folder)) = roots.locate_folder(folder)
        {
            targets.push(Target { library, folder, below: true });
        }
        if !targets.is_empty() {
            self.refresh_names(&Scope::Targets(targets));
        }
    }
}
