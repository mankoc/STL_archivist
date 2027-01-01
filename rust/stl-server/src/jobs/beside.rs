//! Which jobs may run beside each other: each says what of the library it touches, and one
//! starts when nothing running, or queued before it, touches the same.

use std::collections::HashSet;

use stl_core::storage::libraries::contains;

use super::*;

/// The most jobs that run at once.
pub(super) const MOST_AT_ONCE: usize = 3;

/// What of the library a job touches.
#[derive(Debug)]
enum Scope {
    /// All of it, or files that belong to no model: nothing runs beside it.
    Everything,
    /// It changes nothing.
    Nothing,
    /// These models, whose archives are at these paths.
    Models(HashSet<i64>, Vec<String>),
    /// Every archive below these folders.
    Folders(Vec<Place>),
}

/// A folder, and the drive it is on.
#[derive(Debug)]
struct Place {
    path: String,
    /// `None`: not known, taken for the same as any other.
    drive: Option<String>,
}

/// What a job needs for itself.
#[derive(Debug)]
pub(super) struct Needs {
    scope: Scope,
    /// The AI model, which answers one job at a time.
    ai: bool,
}

/// The drive or network share `folder` is on. Crawls of one take turns: a hard disk that reads
/// for two at once loses its time moving between them.
#[cfg(windows)]
fn drive(folder: &str) -> Option<String> {
    use std::path::{Component, Path, Prefix};
    let Component::Prefix(prefix) = Path::new(folder).components().next()? else { return None };
    match prefix.kind() {
        Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => Some((letter as char).to_ascii_uppercase().to_string()),
        Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
            Some(format!("{}/{}", server.to_string_lossy(), share.to_string_lossy()).to_lowercase())
        }
        _ => None,
    }
}

#[cfg(unix)]
fn drive(folder: &str) -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    Some(std::fs::metadata(folder).ok()?.dev().to_string())
}

fn places(folders: Vec<String>) -> Scope {
    Scope::Folders(folders.into_iter().map(|path| Place { drive: drive(&path), path }).collect())
}

impl Needs {
    pub(super) fn of(lib: &Library, request: &JobRequest) -> Needs {
        use JobRequest as J;
        let models = |ids: &[i64]| match lib.db.with(|c| storage::model_files::archive_paths(c, ids)) {
            Ok(paths) => Scope::Models(ids.iter().copied().collect(), paths),
            Err(e) => {
                tracing::warn!("what a job touches: {e}");
                Scope::Everything
            }
        };
        let only = |scope| Needs { scope, ai: false };
        // No `_` arm, so that a new kind must be placed here.
        match request {
            J::Crawl { folder, .. } => only(places(vec![folder.clone()])),
            J::UpdateFolders { folders } if folders.is_empty() => only(match lib.db.with(duplicates::crawled_folders) {
                Ok(all) => places(all.into_iter().map(|(folder, _)| folder).collect()),
                Err(_) => Scope::Everything,
            }),
            J::UpdateFolders { folders } => only(places(folders.clone())),
            J::Rescan { ids } | J::GenerateThumbnails { ids, .. } | J::CheckSupports { ids } | J::DeleteFiles { ids } => only(models(ids)),
            J::RemoveArchiveFiles { id, .. } => only(models(&[*id])),
            J::RemoveFilesFromArchives { archives, .. } => only(models(&archives.iter().map(|a| a.id).collect::<Vec<_>>())),
            J::AiFill { ids, .. } | J::AiTag { ids, .. } => Needs { scope: models(ids), ai: true },
            J::AiCheck { .. } | J::AiFields { .. } | J::AiPattern { .. } | J::AiSuggest { .. } => Needs { scope: Scope::Nothing, ai: true },
            J::FindContentDuplicates { .. }
            | J::FindDuplicateEntries
            | J::FindImageDuplicates { .. }
            | J::FindMetadataDuplicates { .. }
            | J::FindMoved { .. } => only(Scope::Nothing),
            // They move archives, change records everywhere, or need the library to stand still.
            J::Backup { .. }
            | J::CleanSidecars
            | J::ClearLibrary { .. }
            | J::CompactDatabase
            | J::ComputeEmbeddings { .. }
            | J::GenerateSidecars
            | J::ImportLibrary { .. }
            | J::InstallComponents { .. }
            | J::PruneImages { .. }
            | J::ReadFileLists
            | J::RecheckWarnings { .. }
            | J::RecomputeDhashes { .. }
            | J::RelocateLibrary { .. }
            | J::RemoveComponents { .. }
            | J::RemovePdfImages
            | J::RemoveSidecars
            | J::RenameFiles { .. }
            | J::RenderPreviews
            | J::RereadLinks { .. }
            | J::SearchFolder { .. }
            | J::SortFiles { .. }
            | J::Sync { .. }
            | J::SyncExport { .. }
            | J::VerifyArchives => only(Scope::Everything),
        }
    }

    /// Whether the two jobs must not run at once.
    pub(super) fn conflicts(&self, other: &Needs) -> bool {
        (self.ai && other.ai) || self.scope.meets(&other.scope)
    }
}

impl Scope {
    fn meets(&self, other: &Scope) -> bool {
        use Scope::*;
        match (self, other) {
            (Everything, _) | (_, Everything) => true,
            (Nothing, _) | (_, Nothing) => false,
            (Models(a, _), Models(b, _)) => !a.is_disjoint(b),
            (Models(_, paths), Folders(folders)) | (Folders(folders), Models(_, paths)) => {
                folders.iter().any(|f| paths.iter().any(|p| contains(&f.path, p)))
            }
            (Folders(a), Folders(b)) => a.iter().any(|a| {
                b.iter().any(|b| a.drive.is_none() || b.drive.is_none() || a.drive == b.drive || contains(&a.path, &b.path) || contains(&b.path, &a.path))
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folders(list: &[(&str, Option<&str>)]) -> Needs {
        let place = |(path, drive): &(&str, Option<&str>)| Place { path: path.to_string(), drive: drive.map(str::to_string) };
        Needs { scope: Scope::Folders(list.iter().map(place).collect()), ai: false }
    }

    fn models(list: &[(i64, &str)], ai: bool) -> Needs {
        Needs { scope: Scope::Models(list.iter().map(|m| m.0).collect(), list.iter().map(|m| m.1.to_string()).collect()), ai }
    }

    #[test]
    fn jobs_on_the_same_archives_take_turns() {
        let meet = |a: &Needs, b: &Needs| {
            assert_eq!(a.conflicts(b), b.conflicts(a));
            a.conflicts(b)
        };
        let (all, nothing) = (Needs { scope: Scope::Everything, ai: false }, Needs { scope: Scope::Nothing, ai: false });
        let (crawl, orc, elf) = (folders(&[("D:/stl", Some("D"))]), models(&[(1, "D:/stl/orc.7z")], false), models(&[(2, "D:/stlx/elf.7z")], false));
        assert!(meet(&all, &nothing) && meet(&all, &orc) && meet(&all, &crawl) && meet(&all, &all));
        assert!(!meet(&nothing, &crawl) && !meet(&nothing, &orc) && !meet(&nothing, &nothing));
        assert!(meet(&crawl, &orc), "its archive may be read by the crawl");
        assert!(!meet(&crawl, &elf), "beside the folder");
        assert!(!meet(&orc, &elf) && meet(&orc, &models(&[(3, "E:/x.7z"), (1, "D:/stl/orc.7z")], false)));
    }

    #[test]
    fn crawls_run_at_once_on_different_drives_only() {
        let d = folders(&[("D:/stl", Some("D"))]);
        assert!(!d.conflicts(&folders(&[("E:/stl", Some("E"))])));
        assert!(d.conflicts(&folders(&[("E:/stl", Some("E")), ("D:/other", Some("D"))])));
        assert!(d.conflicts(&folders(&[("E:/stl", None)])), "a drive that is not known");
        // One mounted in a folder of the other.
        assert!(folders(&[("/data", Some("1"))]).conflicts(&folders(&[("/data/usb", Some("2"))])));
    }

    #[test]
    fn the_ai_model_answers_one_job_at_a_time() {
        let (a, b) = (models(&[(1, "D:/a.7z")], true), models(&[(2, "D:/b.7z")], true));
        assert!(a.conflicts(&b));
        assert!(a.conflicts(&Needs { scope: Scope::Nothing, ai: true }));
        assert!(!a.conflicts(&models(&[(2, "D:/b.7z")], false)));
    }

    #[cfg(windows)]
    #[test]
    fn drives_are_letters_and_shares() {
        assert_eq!(drive(r"d:\stl"), drive("D:/other"));
        assert_ne!(drive("D:/stl"), drive("E:/stl"));
        assert_eq!(drive(r"\\NAS\stl\a"), drive("//nas/STL/b"));
        assert_ne!(drive(r"\\nas\stl"), drive(r"\\nas\other"));
        assert_eq!(drive("relative"), None);
    }
}
