//! The library's `settings.json` (shared with the desktop app, compatibility
//! rule 6): read on each use, so changes made elsewhere apply at once.

use std::path::Path;

use serde_json::Value;

/// The settings' file, in the data directory.
pub const FILE: &str = "settings.json";
const MAX_THUMB_SIZE_DEFAULT: u32 = 512;
/// The ranges the settings API accepts. The readers clamp to them too, so a hand-edited or
/// imported `settings.json` (`max_workers: 1000`) is used within them.
pub const THUMB_SIZE_MAX: u32 = 10_000;
/// The highest value of `max_thumbnails`.
pub const MAX_THUMBNAILS_MAX: usize = 1000;
/// The highest value of `max_workers`.
pub const MAX_WORKERS_MAX: usize = 64;
/// The highest AI temperature.
pub const AI_TEMPERATURE_MAX: f64 = 2.0;
/// The most questions asked of the AI at once.
pub const AI_AT_ONCE_MAX: u32 = 8;

/// `(key, lowest, highest)` of the numbers above, for checking a file as written (a package's
/// settings are refused, not clamped).
const RANGES: [(&str, f64, f64); 7] = [
    ("max_thumb_size", 1.0, THUMB_SIZE_MAX as f64),
    ("view_thumb_size", 1.0, THUMB_SIZE_MAX as f64),
    ("max_thumbnails", 0.0, MAX_THUMBNAILS_MAX as f64),
    ("max_workers", 1.0, MAX_WORKERS_MAX as f64),
    ("ai_temperature", 0.0, AI_TEMPERATURE_MAX),
    ("ai_at_once", 1.0, AI_AT_ONCE_MAX as f64),
    ("low_compression_threshold", 0.0, 1.0),
];
/// The values of `ai_provider`.
pub const AI_PROVIDERS: [&str; 3] = ["local", "openrouter", "openai"];
/// The model asked at the OpenAI-compatible endpoint (Gemini's by default).
const OPENAI_MODEL_DEFAULT: &str = "gemini-flash-lite-latest";
/// A free vision model; the settings page lists the current free ones.
const OPENROUTER_MODEL_DEFAULT: &str = "nvidia/nemotron-3.5-super-vl:free";

/// The library's settings as `settings.json` has them; each method gives the default when one is
/// absent or makes no sense.
pub struct LibrarySettings(Value);

impl LibrarySettings {
    /// The settings in `data_dir` (empty when the file is missing or unreadable).
    pub fn load(data_dir: &Path) -> Self {
        Self::parse(&std::fs::read(data_dir.join(FILE)).unwrap_or_default())
    }

    /// The settings in the file's bytes (empty when they are not JSON).
    pub fn parse(bytes: &[u8]) -> Self {
        LibrarySettings(serde_json::from_slice(bytes).unwrap_or(Value::Null))
    }

    /// The first number of [`RANGES`] outside its range, as `"max_workers is 1 to 64"`.
    pub fn out_of_range(&self) -> Option<String> {
        RANGES.iter().find_map(|&(key, lo, hi)| {
            let v = self.0.get(key)?.as_f64()?;
            (!(lo..=hi).contains(&v)).then(|| format!("{key} is {lo} to {hi}"))
        })
    }

    fn get_bool(&self, key: &str, default: bool) -> bool {
        self.0.get(key).and_then(Value::as_bool).unwrap_or(default)
    }

    /// A `u32` above 0, or `None`.
    fn get_positive_u32(&self, key: &str) -> Option<u32> {
        self.0.get(key).and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).filter(|&n| n > 0)
    }

    /// Text without surrounding whitespace, `None` when empty.
    fn get_trimmed(&self, key: &str) -> Option<&str> {
        self.0.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
    }

    /// The longest side of a new thumbnail, in pixels.
    pub fn max_thumb_size(&self) -> u32 {
        self.get_positive_u32("max_thumb_size").unwrap_or(MAX_THUMB_SIZE_DEFAULT).min(THUMB_SIZE_MAX)
    }

    /// Longest edge of a thumbnail made from a model viewer capture; default: [`Self::max_thumb_size`].
    pub fn view_thumb_size(&self) -> u32 {
        self.get_positive_u32("view_thumb_size").map_or_else(|| self.max_thumb_size(), |n| n.min(THUMB_SIZE_MAX))
    }

    /// Crawls and the monitor take an archive of the stored size as unchanged, whatever its time.
    pub fn detect_changes_by_size(&self) -> bool {
        self.get_bool("detect_changes_by_size", false)
    }

    /// `METADATA.7z` sidecars are written beside the archives.
    pub fn sidecars_enabled(&self) -> bool {
        self.get_bool("metadata_sidecar_enabled", true)
    }

    /// Sidecars hold the thumbnails too.
    pub fn sidecar_thumbnails(&self) -> bool {
        self.get_bool("metadata_thumbnails", true)
    }

    /// Crawls make thumbnails of the PDFs in archives (their first page, with pdfium).
    pub fn pdf_thumbnails(&self) -> bool {
        self.get_bool("pdf_thumbnails", true)
    }

    /// An archive without images gets the picture of its first 3MF or sliced file (`stl_core::previews`).
    pub fn slicer_previews(&self) -> bool {
        self.get_bool("slicer_previews", true)
    }

    /// An archive still without images gets a picture of its largest model file, drawn on the
    /// server (`stl_core::render`).
    pub fn render_previews(&self) -> bool {
        self.get_bool("render_previews", true)
    }

    /// How many pictures a model gets from its archive.
    pub fn max_thumbnails(&self) -> usize {
        self.0.get("max_thumbnails").and_then(Value::as_u64).map_or(MAX_THUMBS_DEFAULT, |n| n.min(MAX_THUMBNAILS_MAX as u64) as usize)
    }

    /// Default: every logical processor, 2 to 32 (the workers run in the background,
    /// `stl_proc::in_background`).
    pub fn max_workers(&self) -> usize {
        let cpus = std::thread::available_parallelism().map_or(2, |n| n.get());
        self.0
            .get("max_workers")
            .and_then(Value::as_u64)
            .map_or_else(|| cpus.clamp(2, 32), |n| n.clamp(1, MAX_WORKERS_MAX as u64) as usize)
    }

    /// Crawls go into sub-folders.
    pub fn recurse_subdirs(&self) -> bool {
        self.get_bool("recurse_subdirs", true)
    }

    /// The warnings that crawls give.
    pub fn checks(&self) -> stl_core::rules::Checks {
        stl_core::rules::Checks {
            presupported: self.get_bool("warn_presupported_stl", true),
            no_images: self.get_bool("warn_no_images", true),
            nested_archive: self.get_bool("warn_nested_archive", true),
            no_printable: self.get_bool("warn_no_printable", true),
        }
    }

    /// Check archives' names against their folder's path pattern (`stl_core::storage::names`).
    /// Off by default: patterns may have been written for reading paths only.
    pub fn warn_file_names(&self) -> bool {
        self.get_bool("warn_file_names", false)
    }

    /// Off, crawls compute no CLIP vectors, whatever `ai_embeddings_during_crawl` says.
    pub fn ai_embeddings_enabled(&self) -> bool {
        self.get_bool("ai_embeddings_enabled", true)
    }

    /// Crawls compute the CLIP vectors of new pictures.
    pub fn ai_embeddings_during_crawl(&self) -> bool {
        self.get_bool("ai_embeddings_during_crawl", false)
    }

    /// AI embeddings enabled, and computed during crawls.
    pub fn embed_during_crawl(&self) -> bool {
        self.ai_embeddings_enabled() && self.ai_embeddings_during_crawl()
    }

    /// Archives hardly smaller than their files get a warning.
    pub fn warn_low_compression(&self) -> bool {
        self.get_bool("warn_low_compression", false)
    }

    /// Sort Files may move archives (`get_file_sorting_enabled`).
    pub fn file_sorting_enabled(&self) -> bool {
        self.get_bool("file_sorting_enabled", false)
    }

    /// Delete Files may remove archives from disk (`get_allow_file_delete`).
    pub fn allow_file_delete(&self) -> bool {
        self.get_bool("allow_file_delete", false)
    }

    /// Administrators may take files out of archives (`remove_archive_files`).
    pub fn allow_archive_edit(&self) -> bool {
        self.get_bool("allow_archive_edit", false)
    }

    /// Deleted archives go to the trash folder (`get_use_trash_folder`).
    pub fn use_trash_folder(&self) -> bool {
        self.get_bool("use_trash_folder", true)
    }

    /// Where deleted archives go; empty: not set.
    pub fn trash_folder_path(&self) -> String {
        self.0.get("trash_folder_path").and_then(Value::as_str).unwrap_or("").to_string()
    }

    /// The AI tagger's sampling temperature (`get_ai_temperature`).
    pub fn ai_temperature(&self) -> f64 {
        self.0.get("ai_temperature").and_then(Value::as_f64).unwrap_or(0.2).clamp(0.0, AI_TEMPERATURE_MAX)
    }

    /// How many questions the AI tagger's jobs ask at the same time.
    pub fn ai_at_once(&self) -> u32 {
        self.get_positive_u32("ai_at_once").unwrap_or(1).min(AI_AT_ONCE_MAX)
    }

    /// Where the AI tagger's model runs: `local` (llama-server or a compute
    /// worker), `openrouter` or `openai` (an OpenAI-compatible endpoint).
    pub fn ai_provider(&self) -> String {
        self.0.get("ai_provider").and_then(Value::as_str).filter(|p| AI_PROVIDERS.contains(p)).unwrap_or("local").to_string()
    }

    /// The OpenRouter model the AI tagger uses with `ai_provider: openrouter`.
    pub fn openrouter_model(&self) -> String {
        self.get_trimmed("openrouter_model").unwrap_or(OPENROUTER_MODEL_DEFAULT).to_string()
    }

    /// The model the AI tagger asks with `ai_provider: openai`.
    pub fn openai_model(&self) -> String {
        self.get_trimmed("openai_model").unwrap_or(OPENAI_MODEL_DEFAULT).to_string()
    }

    /// How often monitored folders are checked (minutes).
    pub fn monitor_interval_minutes(&self) -> u32 {
        self.0
            .get("monitor_interval_minutes")
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| (1..=MONITOR_INTERVAL_MAX).contains(n))
            .unwrap_or(MONITOR_INTERVAL_DEFAULT)
    }

    /// Scheduled backups: `off`, `daily` or `weekly` ([`BACKUP_SCHEDULES`]).
    pub fn backup_schedule(&self) -> String {
        self.get_trimmed("backup_schedule").filter(|s| BACKUP_SCHEDULES.contains(s)).unwrap_or("off").to_string()
    }

    /// The hour (UTC, 0 to 23) scheduled backups start at.
    pub fn backup_hour(&self) -> u32 {
        self.get_u32_below("backup_hour", 24).unwrap_or(BACKUP_HOUR_DEFAULT)
    }

    /// The day of weekly backups: 0 is Monday, 6 Sunday.
    pub fn backup_weekday(&self) -> u32 {
        self.get_u32_below("backup_weekday", 7).unwrap_or(BACKUP_WEEKDAY_DEFAULT)
    }

    /// How many scheduled backups are kept (the oldest go); backups made by hand all stay.
    pub fn backup_keep(&self) -> u32 {
        self.get_positive_u32("backup_keep").filter(|&n| n <= BACKUP_KEEP_MAX).unwrap_or(BACKUP_KEEP_DEFAULT)
    }

    /// A `u32` below `limit`, or `None`.
    fn get_u32_below(&self, key: &str, limit: u32) -> Option<u32> {
        self.0.get(key).and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).filter(|&n| n < limit)
    }

    /// The archive's share of its files' size from which `warn_low_compression` applies (0 to 1).
    pub fn low_compression_threshold(&self) -> f64 {
        self.0.get("low_compression_threshold").and_then(Value::as_f64).unwrap_or(0.95).clamp(0.0, 1.0)
    }

    /// The presupport filename patterns (`get_presupport_patterns`): the saved
    /// list, or the defaults when none is saved or it is the retired default.
    pub fn presupport_patterns(&self) -> Vec<String> {
        let defaults = || stl_core::rules::DEFAULT_PRESUPPORT_PATTERNS.iter().map(|s| s.to_string()).collect();
        let Some(saved) = self.0.get("presupport_patterns").and_then(Value::as_array) else { return defaults() };
        let saved: Vec<String> = saved.iter().filter_map(|v| v.as_str().map(str::to_string)).collect();
        if saved == LEGACY_PRESUPPORT_PATTERNS { defaults() } else { saved }
    }
}

const MAX_THUMBS_DEFAULT: usize = 5;
const MONITOR_INTERVAL_DEFAULT: u32 = 30;
/// A day.
pub const MONITOR_INTERVAL_MAX: u32 = 1440;
/// The values of `backup_schedule`.
pub const BACKUP_SCHEDULES: [&str; 3] = ["off", "daily", "weekly"];
const BACKUP_HOUR_DEFAULT: u32 = 3;
const BACKUP_WEEKDAY_DEFAULT: u32 = 6;
const BACKUP_KEEP_DEFAULT: u32 = 7;
/// The most scheduled backups kept.
pub const BACKUP_KEEP_MAX: u32 = 365;

/// `rules.LEGACY_PRESUPPORT_PATTERNS`: a saved list equal to it is upgraded to the defaults.
const LEGACY_PRESUPPORT_PATTERNS: [&str; 3] = [r"(?<!un)[ _-]supported\.stl$", r"^sup_.*\.stl$", r"^(?:s|\[s\])_.*\.stl$"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_values() {
        let dir = tempfile::tempdir().unwrap();
        let s = LibrarySettings::load(dir.path());
        assert_eq!((s.max_thumb_size(), s.sidecars_enabled(), s.sidecar_thumbnails()), (512, true, true));
        std::fs::write(dir.path().join(FILE), r#"{"max_thumb_size": 256, "metadata_sidecar_enabled": false}"#).unwrap();
        let s = LibrarySettings::load(dir.path());
        assert_eq!((s.max_thumb_size(), s.sidecars_enabled(), s.sidecar_thumbnails()), (256, false, true));
    }

    #[test]
    fn values_out_of_range_are_clamped() {
        let s = LibrarySettings::parse(
            br#"{"max_thumb_size": 100000, "view_thumb_size": 99999, "max_thumbnails": 50000, "max_workers": 1000,
                 "ai_temperature": 9.5, "ai_at_once": 100, "low_compression_threshold": 3}"#,
        );
        assert_eq!((s.max_thumb_size(), s.view_thumb_size(), s.max_thumbnails(), s.max_workers()), (THUMB_SIZE_MAX, THUMB_SIZE_MAX, MAX_THUMBNAILS_MAX, MAX_WORKERS_MAX));
        assert_eq!((s.ai_temperature(), s.ai_at_once(), s.low_compression_threshold()), (AI_TEMPERATURE_MAX, AI_AT_ONCE_MAX, 1.0));
        assert_eq!(s.out_of_range().as_deref(), Some("max_thumb_size is 1 to 10000"));
        assert_eq!(LibrarySettings::parse(br#"{"max_workers": 64, "ai_temperature": 2}"#).out_of_range(), None);
        let s = LibrarySettings::parse(br#"{"max_workers": 0, "ai_temperature": -1, "ai_at_once": 0, "low_compression_threshold": -0.5}"#);
        assert_eq!((s.max_workers(), s.ai_temperature(), s.ai_at_once(), s.low_compression_threshold()), (1, 0.0, 1, 0.0));
    }

    #[test]
    fn presupport_patterns_upgrade_the_legacy_default() {
        let dir = tempfile::tempdir().unwrap();
        let defaults: Vec<String> = stl_core::rules::DEFAULT_PRESUPPORT_PATTERNS.iter().map(|s| s.to_string()).collect();
        assert_eq!(LibrarySettings::load(dir.path()).presupport_patterns(), defaults);
        let legacy = serde_json::json!({"presupport_patterns": LEGACY_PRESUPPORT_PATTERNS});
        std::fs::write(dir.path().join(FILE), legacy.to_string()).unwrap();
        assert_eq!(LibrarySettings::load(dir.path()).presupport_patterns(), defaults);
        std::fs::write(dir.path().join(FILE), r#"{"presupport_patterns": ["_sup\\.stl$"]}"#).unwrap();
        assert_eq!(LibrarySettings::load(dir.path()).presupport_patterns(), vec![r"_sup\.stl$".to_string()]);
    }
}
