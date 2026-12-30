//! The library's settings (`settings.json`, shared with the desktop app): what
//! the crawler and sidecars use. Anyone signed in reads them, administrators
//! change them. Keys this server does not know are kept as they are.
//!
//! Each answer carries the file's revision as its `ETag`; a change sent with it
//! in `If-Match` is refused (412) once the file changed meanwhile.

use std::path::Path;
use std::sync::Mutex;

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderName, StatusCode, header};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use utoipa::ToSchema;

use crate::accounts::Role;
use crate::auth::CurrentUser;
use crate::library_settings::{FILE, LibrarySettings};
use crate::{ApiError, AppState, Library};

/// The settings, with their effective values (defaults filled in).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    /// Thumbnails taken per archive.
    pub max_thumbnails: usize,
    /// Longest thumbnail edge in pixels.
    pub max_thumb_size: u32,
    /// Crawls make a thumbnail of each PDF's first page (among the `max_thumbnails`); off, PDFs are not read.
    pub pdf_thumbnails: bool,
    /// An archive without images gets the picture its first 3MF or sliced file (G-code, binary
    /// G-code) carries.
    pub slicer_previews: bool,
    /// An archive still without images gets a picture of its largest model file (STL, OBJ, 3MF…),
    /// drawn on the server.
    pub render_previews: bool,
    /// Longest edge of a thumbnail made from a model viewer capture (default: `max_thumb_size`).
    pub view_thumb_size: u32,
    /// Parallel crawl workers.
    pub max_workers: usize,
    pub recurse_subdirs: bool,
    /// Crawls and monitored folders take an archive of the stored size as
    /// unchanged, whatever its modification time.
    pub detect_changes_by_size: bool,
    /// Write `METADATA.7z` sidecars into archive folders.
    pub metadata_sidecar_enabled: bool,
    /// Include thumbnails in sidecars.
    pub metadata_thumbnails: bool,
    pub warn_presupported_stl: bool,
    pub warn_no_images: bool,
    pub warn_nested_archive: bool,
    pub warn_no_printable: bool,
    /// Warn when an archive's name is not the one its folder's path pattern gives.
    pub warn_file_names: bool,
    pub warn_low_compression: bool,
    /// Compression rate above which an archive counts as poorly compressed.
    pub low_compression_threshold: f64,
    /// Regular expressions for presupported STL file names (case-insensitive).
    pub presupport_patterns: Vec<String>,
    pub ai_embeddings_enabled: bool,
    pub ai_embeddings_during_crawl: bool,
    /// *Delete files* may remove archives from disk.
    pub allow_file_delete: bool,
    /// Administrators may remove files from inside archives (`remove_archive_files`).
    pub allow_archive_edit: bool,
    /// Deleted archives go to `trash_folder_path` instead of being deleted; without that set, none are deleted.
    pub use_trash_folder: bool,
    /// Where they go. Archives as they were before files were removed from them always go there,
    /// and without it no files are removed.
    pub trash_folder_path: String,
    /// *Sort files* may move archives.
    pub file_sorting_enabled: bool,
    /// The AI tagger's sampling temperature (0 to 2; lower is more literal).
    pub ai_temperature: f64,
    /// How many questions the AI tagger's jobs ask at the same time (1 to 8). A service with a limit
    /// of questions per minute refuses more of them sooner; a local model needs more memory for each.
    pub ai_at_once: u32,
    /// Where the AI tagger's model runs: `local` (this server's llama-server or
    /// a compute worker), `openrouter` (its key: `PUT /api/ai/openrouter`) or
    /// `openai`, an OpenAI-compatible endpoint (its address and key: `PUT /api/ai/openai`).
    pub ai_provider: String,
    /// The OpenRouter model id (for example `nvidia/nemotron-3.5-super-vl:free`).
    pub openrouter_model: String,
    /// The model asked at the OpenAI-compatible endpoint (for example `gemini-flash-lite-latest`).
    pub openai_model: String,
    /// Monitored folders are checked this often (minutes, 1 to 1440).
    pub monitor_interval_minutes: u32,
    /// Scheduled backups: `off`, `daily` or `weekly`.
    pub backup_schedule: String,
    /// The hour scheduled backups start at, in UTC (0 to 23).
    pub backup_hour: u32,
    /// The day of weekly backups: 0 is Monday, 6 Sunday.
    pub backup_weekday: u32,
    /// Scheduled backups kept (1 to 365): older ones are deleted. Backups made by hand stay.
    pub backup_keep: u32,
}

/// Some of the settings (`PATCH`): the fields given change, the others stay.
/// Each takes the values [`Settings`] describes.
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SettingsPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_thumbnails: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_thumb_size: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pdf_thumbnails: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slicer_previews: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub render_previews: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view_thumb_size: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_workers: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recurse_subdirs: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detect_changes_by_size: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata_sidecar_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata_thumbnails: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warn_presupported_stl: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warn_no_images: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warn_nested_archive: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warn_no_printable: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warn_file_names: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warn_low_compression: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub low_compression_threshold: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presupport_patterns: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_embeddings_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_embeddings_during_crawl: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_file_delete: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_archive_edit: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub use_trash_folder: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trash_folder_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_sorting_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_temperature: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_at_once: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub openrouter_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub openai_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monitor_interval_minutes: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_schedule: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_hour: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_weekday: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_keep: Option<u32>,
}

impl Settings {
    fn current(s: &LibrarySettings) -> Settings {
        let checks = s.checks();
        Settings {
            max_thumbnails: s.max_thumbnails(),
            max_thumb_size: s.max_thumb_size(),
            pdf_thumbnails: s.pdf_thumbnails(),
            slicer_previews: s.slicer_previews(),
            render_previews: s.render_previews(),
            view_thumb_size: s.view_thumb_size(),
            max_workers: s.max_workers(),
            recurse_subdirs: s.recurse_subdirs(),
            detect_changes_by_size: s.detect_changes_by_size(),
            metadata_sidecar_enabled: s.sidecars_enabled(),
            metadata_thumbnails: s.sidecar_thumbnails(),
            warn_presupported_stl: checks.presupported,
            warn_no_images: checks.no_images,
            warn_nested_archive: checks.nested_archive,
            warn_no_printable: checks.no_printable,
            warn_file_names: s.warn_file_names(),
            warn_low_compression: s.warn_low_compression(),
            low_compression_threshold: s.low_compression_threshold(),
            presupport_patterns: s.presupport_patterns(),
            ai_embeddings_enabled: s.ai_embeddings_enabled(),
            ai_embeddings_during_crawl: s.ai_embeddings_during_crawl(),
            allow_file_delete: s.allow_file_delete(),
            allow_archive_edit: s.allow_archive_edit(),
            use_trash_folder: s.use_trash_folder(),
            trash_folder_path: s.trash_folder_path(),
            file_sorting_enabled: s.file_sorting_enabled(),
            ai_temperature: s.ai_temperature(),
            ai_at_once: s.ai_at_once(),
            ai_provider: s.ai_provider(),
            openrouter_model: s.openrouter_model(),
            openai_model: s.openai_model(),
            monitor_interval_minutes: s.monitor_interval_minutes(),
            backup_schedule: s.backup_schedule(),
            backup_hour: s.backup_hour(),
            backup_weekday: s.backup_weekday(),
            backup_keep: s.backup_keep(),
        }
    }

    fn validate(&self) -> Result<(), ApiError> {
        use crate::library_settings::{AI_AT_ONCE_MAX, AI_TEMPERATURE_MAX, MAX_THUMBNAILS_MAX, MAX_WORKERS_MAX, THUMB_SIZE_MAX};
        if !(1..=THUMB_SIZE_MAX).contains(&self.max_thumb_size) {
            return Err(ApiError::bad_request("max_thumb_size is 1 to 10000 pixels"));
        }
        if !(1..=THUMB_SIZE_MAX).contains(&self.view_thumb_size) {
            return Err(ApiError::bad_request("view_thumb_size is 1 to 10000 pixels"));
        }
        if self.max_thumbnails > MAX_THUMBNAILS_MAX {
            return Err(ApiError::bad_request("max_thumbnails is at most 1000"));
        }
        if !(1..=MAX_WORKERS_MAX).contains(&self.max_workers) {
            return Err(ApiError::bad_request("max_workers is 1 to 64"));
        }
        if !(0.0..=1.0).contains(&self.low_compression_threshold) {
            return Err(ApiError::bad_request("low_compression_threshold is between 0 and 1"));
        }
        if !(1..=crate::library_settings::MONITOR_INTERVAL_MAX).contains(&self.monitor_interval_minutes) {
            return Err(ApiError::bad_request("monitor_interval_minutes is 1 to 1440"));
        }
        if !crate::library_settings::BACKUP_SCHEDULES.contains(&self.backup_schedule.as_str()) {
            return Err(ApiError::bad_request("backup_schedule is off, daily or weekly"));
        }
        if self.backup_hour > 23 {
            return Err(ApiError::bad_request("backup_hour is 0 to 23 (UTC)"));
        }
        if self.backup_weekday > 6 {
            return Err(ApiError::bad_request("backup_weekday is 0 (Monday) to 6 (Sunday)"));
        }
        if !(1..=crate::library_settings::BACKUP_KEEP_MAX).contains(&self.backup_keep) {
            return Err(ApiError::bad_request("backup_keep is 1 to 365"));
        }
        if !(0.0..=AI_TEMPERATURE_MAX).contains(&self.ai_temperature) {
            return Err(ApiError::bad_request("ai_temperature is between 0 and 2"));
        }
        if !(1..=AI_AT_ONCE_MAX).contains(&self.ai_at_once) {
            return Err(ApiError::bad_request("ai_at_once is 1 to 8"));
        }
        if !crate::library_settings::AI_PROVIDERS.contains(&self.ai_provider.as_str()) {
            return Err(ApiError::bad_request("ai_provider is local, openrouter or openai"));
        }
        let m = &self.openrouter_model;
        if m.is_empty() || m.len() > 200 || m.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(ApiError::bad_request("openrouter_model is a model id such as nvidia/nemotron-3.5-super-vl:free"));
        }
        let m = &self.openai_model;
        if m.is_empty() || m.len() > 200 || m.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(ApiError::bad_request("openai_model is a model name such as gemini-flash-lite-latest"));
        }
        for p in &self.presupport_patterns {
            stl_core::rules::compile_pattern(p).map_err(|e| ApiError::bad_request(format!("pattern {p:?}: {e}")))?;
        }
        Ok(())
    }
}

/// A package's settings (an import, a sync), as the fields to write over this server's:
/// read as the server reads its own, checked as [`patch`] checks them. The trash folder is
/// a folder of this server and stays.
pub(crate) fn imported(bytes: &[u8]) -> Result<Map<String, Value>, String> {
    serde_json::from_slice::<Map<String, Value>>(bytes).map_err(|e| format!("the package's settings: {e}"))?;
    let read = LibrarySettings::parse(bytes);
    if let Some(e) = read.out_of_range() {
        return Err(format!("the package's settings: {e}; nothing was changed"));
    }
    let settings = Settings::current(&read);
    settings.validate().map_err(|e| format!("the package's settings: {}; nothing was changed", e.message))?;
    let Value::Object(mut fields) = serde_json::to_value(settings).expect("settings serialise") else {
        unreachable!("a struct serialises to an object")
    };
    fields.remove("trash_folder_path");
    Ok(fields)
}

/// The settings and their revision (`ETag`).
type Revised = ([(HeaderName, String); 1], Json<Settings>);

/// Settings changes, one at a time: a revision check and its write go together.
static WRITE: Mutex<()> = Mutex::new(());

/// The settings file's bytes (none when it is missing): its values and its
/// revision come from one read.
fn read_file(lib: &Library) -> Vec<u8> {
    std::fs::read(lib.config.data_dir.join(FILE)).unwrap_or_default()
}

/// The settings file, to write changes into: its bytes and what they say. A file that is there
/// but cannot be read, or is damaged, is an error: written over, its other settings were lost.
pub(crate) fn read_to_change(data_dir: &Path) -> Result<(Vec<u8>, Map<String, Value>), String> {
    let path = data_dir.join(FILE);
    let refused = |e: String| format!("{} cannot be read ({e}): nothing was changed. Correct the file, or remove it to start from the defaults", path.display());
    let bytes = match std::fs::read(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        read => read.map_err(|e| refused(e.to_string()))?,
    };
    if bytes.trim_ascii().is_empty() {
        return Ok((bytes, Map::new()));
    }
    let doc = serde_json::from_slice(&bytes).map_err(|e| refused(e.to_string()))?;
    Ok((bytes, doc))
}

/// Write `fields` into the settings `doc` and those to the file: its new text.
fn write_file(data_dir: &Path, mut doc: Map<String, Value>, fields: Map<String, Value>) -> Result<String, String> {
    let path = data_dir.join(FILE);
    doc.extend(fields);
    // Write beside, then replace: a crash never leaves half a file.
    let tmp = path.with_extension("json.tmp");
    let text = serde_json::to_string_pretty(&doc).expect("json serialises");
    std::fs::write(&tmp, &text).and_then(|_| std::fs::rename(&tmp, &path)).map_err(|e| e.to_string())?;
    Ok(text)
}

/// Write a package's settings ([`imported`]) over this server's; the rest of its file stays.
pub(crate) fn import(data_dir: &Path, package: &[u8]) -> Result<(), String> {
    let fields = imported(package)?;
    let _one = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let (_, doc) = read_to_change(data_dir)?;
    write_file(data_dir, doc, fields).map(|_| ())
}

/// The revision of the settings file's `bytes`, as an `ETag`.
fn revision(bytes: &[u8]) -> String {
    use sha2::Digest;
    let digest = sha2::Sha256::digest(bytes);
    format!("\"{}\"", digest[..8].iter().map(|b| format!("{b:02x}")).collect::<String>())
}

/// Whether `If-Match` lets a change apply to revision `current`: no header,
/// `*`, or the same tag (also as a weak one, as proxies that compress make it).
fn matches(headers: &HeaderMap, current: &str) -> bool {
    let Some(v) = headers.get(header::IF_MATCH) else { return true };
    v.to_str().is_ok_and(|v| v.split(',').map(str::trim).any(|t| t == "*" || t.trim_start_matches("W/") == current))
}

/// Write `fields` (checked settings fields) into `settings.json` over what it
/// has (`before`, read as `doc`), its other keys kept: the settings saved, their revision, and whether
/// the file name check's warnings changed with them. Under [`WRITE`].
fn store(lib: &Library, before: &[u8], doc: Map<String, Value>, fields: Map<String, Value>) -> Result<(Settings, String, bool), ApiError> {
    let checked_names = LibrarySettings::parse(before).warn_file_names();
    let text = write_file(&lib.config.data_dir, doc, fields).map_err(ApiError::internal)?;
    let saved = Settings::current(&LibrarySettings::parse(text.as_bytes()));
    // The file name check turned on or off: its warnings come or go at once.
    let changed = saved.warn_file_names != checked_names && lib.refresh_names(&stl_core::storage::names::Scope::All);
    Ok((saved, revision(text.as_bytes()), changed))
}

/// The answer to a change that [`read_to_change`] refuses.
fn damaged(message: String) -> ApiError {
    ApiError::new(StatusCode::CONFLICT, message)
}

/// The library settings, with their revision as the `ETag`.
#[utoipa::path(get, path = "/api/settings/library", tag = "settings",
    responses((status = 200, body = Settings, headers(("ETag" = String, description = "The settings' revision, for `If-Match` when changing them")))))]
pub async fn get(State(lib): State<AppState>, _me: CurrentUser) -> Result<Revised, ApiError> {
    let (settings, rev) = lib
        .run(|lib| {
            let bytes = read_file(lib);
            Ok((Settings::current(&LibrarySettings::parse(&bytes)), revision(&bytes)))
        })
        .await?;
    Ok(([(header::ETAG, rev)], Json(settings)))
}

/// Change some library settings (administrators): the fields given, checked
/// together with the others; the rest of the file stays. With `If-Match` (the
/// `ETag` they were read with), refused once the settings changed meanwhile.
#[utoipa::path(patch, path = "/api/settings/library", tag = "settings", request_body = SettingsPatch,
    params(("If-Match" = Option<String>, Header, description = "The `ETag` the settings were read with")),
    responses((status = 200, body = Settings, headers(("ETag" = String, description = "The new revision"))),
              (status = 400, body = crate::error::ErrorBody), (status = 403, body = crate::error::ErrorBody),
              (status = 409, description = "The settings file is damaged or cannot be read", body = crate::error::ErrorBody),
              (status = 412, description = "The settings changed since they were read", body = crate::error::ErrorBody)))]
pub async fn patch(State(lib): State<AppState>, me: CurrentUser, headers: HeaderMap, Json(change): Json<SettingsPatch>) -> Result<Revised, ApiError> {
    me.require(Role::Admin)?;
    let Value::Object(fields) = serde_json::to_value(&change).expect("settings serialise") else {
        unreachable!("a struct serialises to an object")
    };
    let (saved, rev, warnings_changed) = lib
        .run(move |lib| {
            let _one = WRITE.lock().unwrap_or_else(|e| e.into_inner());
            let (before, doc) = read_to_change(&lib.config.data_dir).map_err(damaged)?;
            if !matches(&headers, &revision(&before)) {
                return Err(ApiError::new(StatusCode::PRECONDITION_FAILED, "the library settings were changed since they were read: load them again"));
            }
            // The settings as they would be, checked as a whole.
            let Value::Object(mut next) = serde_json::to_value(Settings::current(&LibrarySettings::parse(&before))).expect("settings serialise") else {
                unreachable!("a struct serialises to an object")
            };
            next.extend(fields.clone());
            let next: Settings = serde_json::from_value(Value::Object(next)).map_err(|e| ApiError::bad_request(e.to_string()))?;
            next.validate()?;
            store(lib, &before, doc, fields)
        })
        .await?;
    if warnings_changed {
        lib.changed("models");
    }
    tracing::info!(by = %me.user.name, "library settings changed");
    Ok(([(header::ETAG, rev)], Json(saved)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_patch_has_every_setting_and_nothing_else() {
        let all = serde_json::to_value(Settings::current(&LibrarySettings::parse(b""))).unwrap();
        let patch: SettingsPatch = serde_json::from_value(all.clone()).expect("every setting can be patched");
        assert_eq!(serde_json::to_value(&patch).unwrap(), all);
        assert_eq!(serde_json::to_value(SettingsPatch::default()).unwrap(), serde_json::json!({}), "only the fields given");
    }

    #[test]
    fn if_match() {
        let with = |v: &str| {
            let mut h = HeaderMap::new();
            h.insert(header::IF_MATCH, v.parse().unwrap());
            h
        };
        let current = revision(b"{}");
        assert!(matches(&HeaderMap::new(), &current), "no header: no check");
        assert!(matches(&with(&current), &current));
        assert!(matches(&with(&format!("W/{current}")), &current), "made weak by a proxy");
        assert!(matches(&with(&format!("\"other\", {current}")), &current));
        assert!(matches(&with("*"), &current));
        assert!(!matches(&with(&revision(b"")), &current));
        assert_ne!(revision(b""), current);
    }
}
