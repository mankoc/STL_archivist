//! Libraries (see `stl_core::storage::libraries`): the relocatable collections
//! crawls catalogue, each with one or more folders. Listing them, adding a
//! library or a folder to one (a folder, crawled or not yet), renaming a
//! library, setting a folder's pattern or monitoring, moving a folder to
//! another library, and removing a folder or a whole library. Moving a folder to a new root is the `relocate_library`
//! job (it checks every archive first).

use std::path::Path as FsPath;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use stl_core::storage::libraries::{self, Folder, Group, Removed, Target};
use stl_core::storage::names::{self, Scope, Target as NameTarget};
use utoipa::ToSchema;

use crate::accounts::Role;
use crate::auth::CurrentUser;
use crate::{ApiError, AppState, Library};

/// A library and its folders.
#[derive(Debug, Serialize, ToSchema)]
pub struct LibraryInfo {
    pub id: i64,
    /// The same on every instance (export, sync).
    pub uuid: String,
    pub name: String,
    /// Records in its folders.
    pub models: i64,
    /// By root.
    pub folders: Vec<LibraryFolder>,
}

/// One folder of a library.
#[derive(Debug, Serialize, ToSchema)]
pub struct LibraryFolder {
    pub id: i64,
    /// The same on every instance (export, sync).
    pub uuid: String,
    /// Unique among folders (`stl-server libraries relocate` takes it).
    pub name: String,
    /// Where the folder is on the server.
    pub root: String,
    /// Path pattern its crawls use.
    pub pattern: Option<String>,
    /// Folders below the root crawled with a pattern of their own, which their
    /// archives keep using.
    pub subfolder_patterns: Vec<SubfolderPattern>,
    /// Folders below the root that crawls skip (`/` separators).
    pub excluded_folders: Vec<String>,
    pub monitored: bool,
    pub last_crawled_at: Option<String>,
    /// Archives found by its last crawl.
    pub archive_count: Option<i64>,
    /// Records in it.
    pub models: i64,
    /// `migration` when the move to libraries made it for archives outside
    /// every crawled folder.
    pub origin: Option<String>,
    /// Its root is a folder on the server (else it must be relocated).
    pub reachable: bool,
}

/// A folder's own path pattern.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SubfolderPattern {
    /// Relative to the library folder's root (`/` separators).
    pub folder: String,
    pub pattern: String,
}

impl From<Folder> for LibraryFolder {
    fn from(l: Folder) -> Self {
        let reachable = !l.root.is_empty() && FsPath::new(&l.root).is_dir();
        LibraryFolder {
            id: l.id,
            uuid: l.uuid,
            name: l.name,
            root: l.root,
            pattern: l.pattern,
            subfolder_patterns: l.subfolder_patterns.into_iter().map(|(folder, pattern)| SubfolderPattern { folder, pattern }).collect(),
            excluded_folders: l.excluded_folders,
            monitored: l.monitored,
            last_crawled_at: l.last_crawled_at,
            archive_count: l.archive_count,
            models: l.models,
            origin: l.origin,
            reachable,
        }
    }
}

impl From<Group> for LibraryInfo {
    fn from(g: Group) -> Self {
        let models = g.models();
        LibraryInfo { id: g.id, uuid: g.uuid, name: g.name, models, folders: g.folders.into_iter().map(LibraryFolder::from).collect() }
    }
}

fn library(lib: &crate::Library, id: i64) -> Result<LibraryInfo, ApiError> {
    Ok(lib.db.with(|c| libraries::group(c, id))?.ok_or_else(|| ApiError::not_found(format!("no library {id}")))?.into())
}

fn folder_exists(lib: &crate::Library, id: i64) -> Result<Folder, ApiError> {
    lib.db.with(|c| libraries::get(c, id))?.ok_or_else(|| ApiError::not_found(format!("no library folder {id}")))
}

/// Every library with its folders, by name.
#[utoipa::path(get, path = "/api/libraries", tag = "libraries", responses((status = 200, body = Vec<LibraryInfo>)))]
pub async fn list(State(lib): State<AppState>, me: CurrentUser) -> Result<Json<Vec<LibraryInfo>>, ApiError> {
    let rows = lib.run(move |lib| Ok(me.db(lib).with(libraries::groups)?)).await?;
    Ok(Json(rows.into_iter().map(LibraryInfo::from).collect()))
}

/// A folder to add, to a library or as a new one.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct NewLibrary {
    /// The folder on the server.
    pub path: String,
    /// The library to add the folder to; without it, a new library.
    pub library: Option<i64>,
    /// A new library's name (default: the folder's name).
    pub name: Option<String>,
    /// The folder's path pattern.
    pub pattern: Option<String>,
}

/// Add a folder (editors, inside their roots) to a library, or as a new
/// library: 201, or 200 with the folder already there (in that library).
/// Records of folders around it below the folder move into it.
#[utoipa::path(post, path = "/api/libraries", tag = "libraries", request_body = NewLibrary,
    responses((status = 201, body = LibraryInfo), (status = 200, body = LibraryInfo), (status = 400, body = crate::error::ErrorBody),
        (status = 403, body = crate::error::ErrorBody), (status = 404, body = crate::error::ErrorBody)))]
pub async fn add(State(lib): State<AppState>, me: CurrentUser, Json(req): Json<NewLibrary>) -> Result<(StatusCode, Json<LibraryInfo>), ApiError> {
    me.require(Role::Editor)?;
    let path = req.path.trim().to_string();
    if path.is_empty() {
        return Err(ApiError::bad_request("a folder is needed"));
    }
    let (created, info) = lib
        .run(move |lib| {
            crate::api::files::check_access(lib, &me, FsPath::new(&path))?;
            if !FsPath::new(&path).is_dir() {
                return Err(ApiError::bad_request(format!("{path} is not a folder")));
            }
            if let Some(g) = req.library {
                library(lib, g)?;
            }
            let path = crate::api::files::known_spelling(lib, FsPath::new(&path))?.unwrap_or(path);
            if let Some(f) = lib.db.with(|c| libraries::by_root(c, &path))? {
                return match req.library {
                    Some(g) if f.group_id != Some(g) => Err(ApiError::bad_request(format!("{path} is already a folder of another library"))),
                    _ => Ok((false, library(lib, f.group_id.unwrap_or_default())?)),
                };
            }
            let default = libraries::default_name(&path);
            let name = req.name.as_deref().map(str::trim).filter(|n| !n.is_empty()).unwrap_or(&default);
            let into = match req.library {
                Some(g) => Target::Group(g),
                None => Target::New(name),
            };
            let id = lib.db.with_tx(|tx| libraries::create(tx, &path, into, req.pattern.as_deref().filter(|p| !p.trim().is_empty()), None))?;
            // Records it took from the folder around it may have another pattern now.
            lib.refresh_names(&Scope::Targets(vec![NameTarget { library: id, folder: String::new(), below: true }]));
            let group = folder_exists(lib, id)?.group_id.ok_or_else(|| ApiError::internal("the folder has no library"))?;
            Ok((true, library(lib, group)?))
        })
        .await?;
    Ok((if created { StatusCode::CREATED } else { StatusCode::OK }, Json(info)))
}

/// A library's new name.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct LibraryChange {
    pub name: String,
}

/// Rename a library (editors). A name another library has gets a number.
#[utoipa::path(patch, path = "/api/libraries/{id}", tag = "libraries", request_body = LibraryChange, params(("id" = i64, Path)),
    responses((status = 200, body = LibraryInfo), (status = 400, body = crate::error::ErrorBody), (status = 404, body = crate::error::ErrorBody)))]
pub async fn change(State(lib): State<AppState>, me: CurrentUser, Path(id): Path<i64>, Json(req): Json<LibraryChange>) -> Result<Json<LibraryInfo>, ApiError> {
    me.require(Role::Editor)?;
    let name = req.name.trim().to_string();
    if name.is_empty() {
        return Err(ApiError::bad_request("a name is needed"));
    }
    let info = lib
        .run(move |lib| {
            let old = library(lib, id)?.name;
            let new = lib.db.with_tx(|tx| libraries::rename_group(tx, id, &name))?;
            crate::limits::renamed(lib, &old, &new)?;
            library(lib, id)
        })
        .await?;
    Ok(Json(info))
}

/// Changes to a library folder; what is absent stays.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct FolderChange {
    /// A path pattern; `""` clears it.
    pub pattern: Option<String>,
    pub monitored: Option<bool>,
    /// Move the folder (with its records) to this library.
    pub library: Option<i64>,
    /// Move the folder (with its records) to a new library with this name.
    pub new_library: Option<String>,
    /// Set the pattern of a folder below the root; `""` forgets it.
    pub subfolder: Option<SubfolderPattern>,
    /// Set the pattern of several folders at once.
    pub folder_patterns: Option<FolderPatternsChange>,
    /// A folder below the root (relative, `/` separators) for crawls to skip: its
    /// records are deleted (the files stay).
    pub exclude: Option<String>,
    /// An excluded folder to crawl again (its archives come back with the next crawl).
    pub include: Option<String>,
}

/// A path pattern for folders of a library folder.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct FolderPatternsChange {
    /// Relative to the library folder's root (`/` separators); `""` is the root.
    pub folders: Vec<String>,
    /// Their path pattern; `""` forgets it.
    pub pattern: String,
    /// The folders below them that hold archives too. Below the root, they forget theirs
    /// and so use the root's.
    #[serde(default)]
    pub below: bool,
}

/// A folder below the root as it is stored (trimmed, NFC, `/` separators); `""` is the root.
fn rel_or_root(folder: &str) -> Result<String, ApiError> {
    match folder.trim() {
        "" => Ok(String::new()),
        f => Ok(stl_core::relpath::RelPath::parse(f).map_err(ApiError::bad_request)?.as_str().to_string()),
    }
}

/// Set a library folder's pattern, monitor it, exclude a folder below its root
/// from crawls (deleting its records) or include it again, or move it with its
/// records to another library or a new one (editors). A library left without
/// folders goes.
#[utoipa::path(patch, path = "/api/libraries/folders/{id}", tag = "libraries", request_body = FolderChange, params(("id" = i64, Path)),
    responses((status = 200, body = LibraryFolder), (status = 400, body = crate::error::ErrorBody), (status = 404, body = crate::error::ErrorBody)))]
pub async fn change_folder(State(lib): State<AppState>, me: CurrentUser, Path(id): Path<i64>, Json(req): Json<FolderChange>) -> Result<Json<LibraryFolder>, ApiError> {
    me.require(Role::Editor)?;
    let info = lib
        .run(move |lib| {
            folder_exists(lib, id)?;
            let new_library = req.new_library.as_deref().map(str::trim);
            if req.library.is_some() && new_library.is_some() {
                return Err(ApiError::bad_request("give library or new_library, not both"));
            }
            if new_library == Some("") {
                return Err(ApiError::bad_request("a new library needs a name"));
            }
            if let Some(g) = req.library {
                library(lib, g)?;
            }
            let patterns = patterns_to_set(id, &req)?;
            let (exclude, include) = (rel_below_root(req.exclude.as_deref())?, rel_below_root(req.include.as_deref())?);
            if let Some(x) = &exclude {
                no_library_folder_in(lib, id, x)?;
            }
            let mut excluded = None;
            let mut repatterned = Vec::new();
            lib.db.with_tx(|tx| {
                let to = match new_library {
                    Some(name) => Some(libraries::new_group(tx, name)?),
                    None => req.library,
                };
                if let Some(to) = to {
                    libraries::move_folder(tx, id, to)?;
                }
                for (target, pattern) in &patterns {
                    repatterned.extend(names::set_pattern(tx, target, pattern)?);
                }
                if let Some(m) = req.monitored {
                    libraries::set_monitored(tx, id, m)?;
                }
                if let Some(f) = &include {
                    libraries::include_folder(tx, id, f)?;
                }
                if let Some(f) = &exclude {
                    excluded = Some(libraries::exclude_folder(tx, id, f)?);
                }
                Ok::<_, rusqlite::Error>(())
            })?;
            let folder = folder_exists(lib, id)?;
            // A folder's sidecar holds its pattern: anything inside it queues the folder.
            let touched: Vec<String> = repatterned
                .iter()
                .map(|f| stl_core::relpath::join(&folder.root, &if f.is_empty() { "_".to_string() } else { format!("{f}/_") }))
                .collect();
            if !patterns.is_empty() {
                lib.refresh_names(&Scope::Targets(patterns.into_iter().map(|(t, _)| t).collect()));
            }
            // The excluded folders' sidecars stay as they are: their folders are not read any more,
            // and they bring the records back if the folder is included again.
            if let Some((refs, _)) = excluded {
                lib.drop_thumbs(&stl_core::storage::crawl::ref_ids(&refs))?;
            }
            Ok((LibraryFolder::from(folder), touched))
        })
        .await?;
    let (info, touched) = info;
    lib.schedule_sidecars(touched);
    Ok(Json(info))
}

/// Every pattern a change sets: where, and the pattern.
fn patterns_to_set(id: i64, req: &FolderChange) -> Result<Vec<(NameTarget, String)>, ApiError> {
    let mut patterns = Vec::new();
    let at = |folder: String, below: bool| NameTarget { library: id, folder, below };
    if let Some(p) = &req.pattern {
        patterns.push((at(String::new(), false), p.clone()));
    }
    if let Some(s) = &req.subfolder {
        stl_core::relpath::RelPath::parse(&s.folder).map_err(ApiError::bad_request)?;
        patterns.push((at(rel_or_root(&s.folder)?, false), s.pattern.trim().to_string()));
    }
    if let Some(c) = &req.folder_patterns {
        for f in &c.folders {
            patterns.push((at(rel_or_root(f)?, c.below), c.pattern.trim().to_string()));
        }
    }
    Ok(patterns)
}

/// A folder below the library folder's root as stored: trimmed, NFC, `/` separators.
fn rel_below_root(folder: Option<&str>) -> Result<Option<String>, ApiError> {
    match folder.map(str::trim) {
        None => Ok(None),
        Some("") => Err(ApiError::bad_request("a folder below the root is needed")),
        Some(f) => Ok(Some(stl_core::relpath::RelPath::parse(f).map_err(ApiError::bad_request)?.as_str().to_string())),
    }
}

/// Refuse to exclude `rel` from library folder `id` when a library folder is inside it: that
/// one is crawled on its own, so excluding it here would not stop that.
fn no_library_folder_in(lib: &Library, id: i64, rel: &str) -> Result<(), ApiError> {
    let abs = stl_core::relpath::join(&folder_exists(lib, id)?.root, rel);
    let roots = lib.db.with(libraries::Roots::load)?;
    match roots.inner(id).into_iter().find(|(_, r)| libraries::contains(&abs, r)) {
        Some((_, inner)) => Err(ApiError::bad_request(format!("{inner} is a library folder of its own: remove it from its library instead"))),
        None => Ok(()),
    }
}

/// A folder below a library folder's root that holds archives.
#[derive(Serialize, ToSchema)]
pub struct FolderPatternRow {
    /// Relative to the root (`/` separators).
    pub folder: String,
    /// Archives directly in it.
    pub archives: i64,
    /// Its own pattern; none: the library folder's.
    pub pattern: Option<String>,
}

/// Every folder of a library folder that holds archives, with its own pattern (Settings →
/// Patterns).
#[utoipa::path(get, path = "/api/libraries/folders/{id}/folders", tag = "libraries", params(("id" = i64, Path)),
    responses((status = 200, body = Vec<FolderPatternRow>), (status = 404, body = crate::error::ErrorBody)))]
pub async fn folder_patterns(State(lib): State<AppState>, _me: CurrentUser, Path(id): Path<i64>) -> Result<Json<Vec<FolderPatternRow>>, ApiError> {
    let rows = lib
        .run(move |lib| {
            folder_exists(lib, id)?;
            Ok(lib.db.with(|c| libraries::folders_with_archives(c, id))?)
        })
        .await?;
    Ok(Json(rows.into_iter().map(|(folder, archives, pattern)| FolderPatternRow { folder, archives, pattern }).collect()))
}

/// The folders whose models are meant.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PatternScope {
    /// Folders relative to the library folder's root (`""` is the root).
    pub folders: Vec<String>,
    /// The folders below them too (as *Set pattern*'s "Also set on the folders below").
    #[serde(default)]
    pub below: bool,
}

/// Models, by id.
#[derive(Serialize, ToSchema)]
pub struct ModelIds {
    pub ids: Vec<i64>,
}

/// The models that read their archives with these folders' pattern (*Set pattern* →
/// *Save and apply*, which opens Mass edit on them), folder by folder.
#[utoipa::path(post, path = "/api/libraries/folders/{id}/models", tag = "libraries", params(("id" = i64, Path)), request_body = PatternScope,
    responses((status = 200, body = ModelIds), (status = 400, body = crate::error::ErrorBody), (status = 404, body = crate::error::ErrorBody)))]
pub async fn pattern_models(State(lib): State<AppState>, _me: CurrentUser, Path(id): Path<i64>, Json(req): Json<PatternScope>) -> Result<Json<ModelIds>, ApiError> {
    if req.folders.len() > 10_000 {
        return Err(ApiError::bad_request("at most 10000 folders"));
    }
    let ids = lib
        .run(move |lib| {
            folder_exists(lib, id)?;
            Ok(lib.db.with(|c| libraries::models_using_pattern(c, id, &req.folders, req.below))?)
        })
        .await?;
    Ok(Json(ModelIds { ids }))
}

/// Archives shown as a pattern's sample.
const SAMPLES: i64 = 3;

/// A path pattern to try on a folder's archives.
#[derive(Deserialize, utoipa::IntoParams)]
#[serde(deny_unknown_fields)]
pub struct SampleQuery {
    /// A folder of a library, as the filter tree spells it.
    pub folder: String,
    /// The path pattern being typed.
    pub pattern: String,
}

/// A field a pattern read, and its value.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct SampleField {
    pub field: String,
    pub value: String,
}

/// One archive, and what the pattern reads from its path.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PatternSample {
    /// Below the library folder's root.
    pub path: String,
    /// Empty when the pattern does not fit the path.
    pub fields: Vec<SampleField>,
}

/// What a crawl with this pattern would read from a few archives directly in the folder,
/// picked at random (editors). Nothing is changed.
#[utoipa::path(get, path = "/api/libraries/pattern-sample", tag = "libraries", params(SampleQuery),
    responses((status = 200, body = Vec<PatternSample>), (status = 403, body = crate::error::ErrorBody)))]
pub async fn pattern_sample(State(lib): State<AppState>, me: CurrentUser, Query(q): Query<SampleQuery>) -> Result<Json<Vec<PatternSample>>, ApiError> {
    me.require(Role::Editor)?;
    let pattern = q.pattern.trim().to_string();
    let rows = lib.run(move |lib| Ok(lib.db.with(|c| stl_core::crawler::pattern_samples(c, &q.folder, &pattern, SAMPLES))?)).await?;
    let sample = |(path, fields): (String, Vec<(String, String)>)| PatternSample {
        path,
        fields: fields.into_iter().map(|(field, value)| SampleField { field, value }).collect(),
    };
    Ok(Json(rows.into_iter().map(sample).collect()))
}

/// What the file name check should look at.
#[derive(Deserialize, utoipa::IntoParams)]
#[serde(deny_unknown_fields)]
pub struct NameCheckQuery {
    /// A folder of a library, as the filter tree spells it, to try `pattern` on. Without
    /// it: every library, with the stored patterns.
    pub folder: Option<String>,
    /// The path pattern being typed; `""` goes back to the library folder's.
    #[serde(default)]
    pub pattern: String,
    /// The folders below `folder` too.
    #[serde(default)]
    pub below: bool,
}

/// An archive whose name is not the one its pattern gives.
#[derive(Debug, Serialize, ToSchema)]
pub struct NameMismatch {
    /// Below the library folder's root.
    pub path: String,
    /// The name expected, without the extension.
    pub expected: String,
}

/// What the file name check finds.
#[derive(Debug, Serialize, ToSchema)]
pub struct NameCheck {
    /// Whether the check is on (`warn_file_names`): only then are warnings raised.
    pub enabled: bool,
    /// Models whose folder's pattern names files.
    pub checked: usize,
    pub mismatched: usize,
    /// Models without a value in a field the name needs.
    pub missing: usize,
    /// A few of the mismatches.
    pub examples: Vec<NameMismatch>,
}

/// How many archives' names are not the ones their folders' path patterns give, with the
/// stored patterns or with one being typed (editors). Nothing is changed.
#[utoipa::path(get, path = "/api/libraries/name-check", tag = "libraries", params(NameCheckQuery),
    responses((status = 200, body = NameCheck), (status = 403, body = crate::error::ErrorBody), (status = 404, body = crate::error::ErrorBody)))]
pub async fn name_check(State(lib): State<AppState>, me: CurrentUser, Query(q): Query<NameCheckQuery>) -> Result<Json<NameCheck>, ApiError> {
    me.require(Role::Editor)?;
    let check = lib
        .run(move |lib| {
            let enabled = crate::library_settings::LibrarySettings::load(&lib.config.data_dir).warn_file_names();
            let target = match q.folder.as_deref() {
                None => None,
                Some(f) => {
                    let (library, folder) = lib
                        .db
                        .with(libraries::Roots::load)?
                        .locate_folder(f)
                        .ok_or_else(|| ApiError::not_found(format!("{f} is in no library")))?;
                    Some(NameTarget { library, folder, below: q.below })
                }
            };
            let typed = target.as_ref().map(|t| (t, q.pattern.trim()));
            let t = lib.db.with(|c| names::tally(c, typed, SAMPLES as usize))?;
            let examples = t.examples.into_iter().map(|m| NameMismatch { path: m.path, expected: m.expected }).collect();
            Ok(NameCheck { enabled, checked: t.checked, mismatched: t.mismatched, missing: t.missing, examples })
        })
        .await?;
    Ok(Json(check))
}

/// What removing a library folder did with its records.
#[derive(Serialize, ToSchema)]
pub struct LibraryRemoved {
    /// The folder (of another library) around it that took its records.
    pub moved_to: Option<i64>,
    pub moved: usize,
    /// Records deleted (no folder around it). The archive files stay.
    pub deleted: usize,
}

fn removed(lib: &crate::Library, r: Removed) -> Result<LibraryRemoved, ApiError> {
    lib.drop_thumbs(&stl_core::storage::crawl::ref_ids(&r.refs))?;
    Ok(LibraryRemoved { moved_to: r.moved_to, moved: r.moved, deleted: r.deleted })
}

/// Remove a library with all its folders (editors): their records go to a
/// folder of another library around them, or are deleted with their images.
/// Files are not touched.
#[utoipa::path(post, path = "/api/libraries/{id}/remove", tag = "libraries", params(("id" = i64, Path)),
    responses((status = 200, body = LibraryRemoved), (status = 404, body = crate::error::ErrorBody)))]
pub async fn remove(State(lib): State<AppState>, me: CurrentUser, Path(id): Path<i64>) -> Result<Json<LibraryRemoved>, ApiError> {
    me.require(Role::Editor)?;
    let out = lib
        .run(move |lib| {
            library(lib, id)?;
            let r = lib.db.with_tx(|tx| libraries::remove_group(tx, id))?;
            removed(lib, r)
        })
        .await?;
    Ok(Json(out))
}

/// Remove one folder of a library (editors): its records go to the folder
/// around it, or are deleted with their images when there is none. A library
/// left without folders goes too. Files are not touched.
#[utoipa::path(post, path = "/api/libraries/folders/{id}/remove", tag = "libraries", params(("id" = i64, Path)),
    responses((status = 200, body = LibraryRemoved), (status = 404, body = crate::error::ErrorBody)))]
pub async fn remove_folder(State(lib): State<AppState>, me: CurrentUser, Path(id): Path<i64>) -> Result<Json<LibraryRemoved>, ApiError> {
    me.require(Role::Editor)?;
    let out = lib
        .run(move |lib| {
            folder_exists(lib, id)?;
            let r = lib.db.with_tx(|tx| libraries::remove(tx, id))?;
            removed(lib, r)
        })
        .await?;
    Ok(Json(out))
}
