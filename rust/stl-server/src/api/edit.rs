//! Editing (editor role): browser cell edits, the model editor, the mass
//! editor, removing models from the library, and images. Each change runs in
//! one transaction and then queues the touched folders' sidecars.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use axum::{Extension, Json};
use axum::extract::{Multipart, Path, Query, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use stl_core::storage::writes::{self as core_edit, EditError};
use stl_core::storage::model_editor::{self, EditorForm, Find, MassPlan};
use stl_core::storage::{model_files, maintenance};
use utoipa::ToSchema;

use super::models::ImageRef;
use super::thumbs::thumbnail_url;
use super::Announce;
use crate::accounts::Role;
use crate::auth::CurrentUser;
use crate::library_settings::LibrarySettings;
use crate::{ApiError, AppState, Library};

impl From<EditError> for ApiError {
    fn from(e: EditError) -> Self {
        match e {
            EditError::Db(e) => e.into(),
            EditError::UnknownField(f) => ApiError::bad_request(format!("unknown field {f:?}")),
            EditError::Invalid(m) => ApiError::bad_request(m),
            EditError::Unsupported(m) => ApiError::bad_request(format!("unsupported input: {m}")),
        }
    }
}

fn editor(me: &CurrentUser) -> Result<(), ApiError> {
    me.require(Role::Editor)
}

// ── cell edits ───────────────────────────────────────────────────────────────

/// One value typed into the table.
#[derive(Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CellEdit {
    pub id: i64,
    /// `title`, `creator`, `source`, `date`, `tags`, `sculptor`, `collection`,
    /// `subcollection`, `category`, `sequence`, `release`, `scale`,
    /// `presupports` or `to_print`.
    pub field: String,
    /// The cell text as typed; empty or null clears the field.
    pub value: Option<String>,
}

/// Values typed into the table, saved together.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CellEdits {
    pub edits: Vec<CellEdit>,
}

/// The answer to an edit.
#[derive(Serialize, ToSchema)]
pub struct Changed {
    /// How many of the listed models exist (and were changed).
    pub models: usize,
}

/// Apply browser-table cell edits in one transaction, in order. Tags are
/// lowercased and de-duplicated; a subcollection belongs to its collection.
#[utoipa::path(patch, path = "/api/models/cells", tag = "editing", request_body = CellEdits,
    responses((status = 200, body = Changed), (status = 400, body = crate::error::ErrorBody),
              (status = 403, body = crate::error::ErrorBody)))]
pub async fn cells(State(lib): State<AppState>, me: CurrentUser, Json(req): Json<CellEdits>) -> Result<(Extension<Announce>, Json<Changed>), ApiError> {
    editor(&me)?;
    for e in &req.edits {
        if !core_edit::CELL_FIELDS.contains(&e.field.as_str()) {
            return Err(ApiError::bad_request(format!("unknown field {:?}", e.field)));
        }
    }
    // These aren't in the filter pane, so its tree stays as it is.
    let rows_only = req.edits.iter().all(|e| matches!(e.field.as_str(), "title" | "sequence" | "to_print"));
    me.sees(&lib, req.edits.iter().map(|e| e.id)).await?;
    let edits: Vec<(i64, String, Option<String>)> = req.edits.into_iter().map(|e| (e.id, e.field, e.value)).collect();
    let paths = lib.run(move |lib| Ok(lib.db.with_tx(|tx| core_edit::apply_cell_edits(tx, &edits))?)).await?;
    // One path per applied edit: count each model once.
    let paths: BTreeSet<String> = paths.into_iter().collect();
    let models = paths.len();
    // A title is part of most file name patterns: its warning may have changed.
    let warnings_changed = lib.edited(paths.into_iter().collect()).await;
    Ok((Extension(Announce(if rows_only && !warnings_changed { crate::ROWS_CHANGED } else { "models" })), Json(Changed { models })))
}

// ── model editor ─────────────────────────────────────────────────────────────

/// A model's data as the editor shows it.
#[derive(Serialize, ToSchema)]
pub struct EditorModel {
    pub id: i64,
    pub archive_path: Option<String>,
    pub title: Option<String>,
    pub creator: Option<String>,
    pub source: Option<String>,
    /// `YYYY-MM`, `YYYY` or empty.
    pub date: String,
    pub sequence: Option<i64>,
    pub presupports: Option<String>,
    pub url: Option<String>,
    pub description: Option<String>,
    pub to_print: bool,
    pub release: Option<String>,
    pub sculptor: Option<String>,
    pub collection: Option<String>,
    pub subcollection: Option<String>,
    pub category: Option<String>,
    pub scales: Vec<String>,
    pub tags: Vec<String>,
    pub images: Vec<ImageRef>,
}

fn date_text(year: Option<i64>, month: Option<i64>) -> String {
    stl_core::path_pattern::format_release_date(year, month)
}

/// A model as the editor shows it.
#[utoipa::path(get, path = "/api/models/{id}/editor", tag = "editing",
    params(("id" = i64, Path, description = "Model id")),
    responses((status = 200, body = EditorModel), (status = 404, body = crate::error::ErrorBody)))]
pub async fn get_editor(State(lib): State<AppState>, _me: CurrentUser, Path(id): Path<i64>) -> Result<Json<EditorModel>, ApiError> {
    let m = lib
        .run(move |lib| {
            let Some(m) = lib.db.with(|c| model_editor::model_for_editor(c, id))? else { return Ok(None) };
            let ids: Vec<u64> = m.images.iter().map(|&(i, _)| i as u64).collect();
            let digests: HashMap<u64, Option<Vec<u8>>> = lib.thumbs.digests(&ids)?.into_iter().collect();
            let images = m
                .images
                .iter()
                .map(|&(image_id, _)| ImageRef {
                    id: image_id,
                    thumbnail: digests.get(&(image_id as u64)).map(|d| thumbnail_url(image_id, d.as_deref())),
                })
                .collect();
            let r = m.row;
            Ok(Some(EditorModel {
                id,
                archive_path: m.archive_path,
                date: date_text(r.release_year, r.release_month),
                title: r.title,
                creator: r.creator,
                source: r.source,
                sequence: r.sequence,
                presupports: r.presupports,
                url: r.url,
                description: r.description,
                to_print: r.to_print,
                release: m.release,
                sculptor: m.sculptor,
                collection: m.collection,
                subcollection: m.subcollection,
                category: m.category,
                scales: m.scales,
                tags: m.tags,
                images,
            }))
        })
        .await?;
    m.map(Json).ok_or_else(|| ApiError::not_found(format!("no model {id}")))
}

/// The editor's form. Empty strings clear; lookups are created by name.
#[derive(Deserialize, ToSchema, Default)]
#[serde(default, deny_unknown_fields)]
pub struct EditorSave {
    pub title: String,
    pub creator: String,
    pub source: String,
    /// `YYYY-MM`, `YYYY_MM`, `YYYY` or empty.
    pub date: String,
    pub presupports: String,
    pub url: String,
    pub description: String,
    /// 0 clears.
    pub sequence: i64,
    pub release: String,
    pub sculptor: String,
    pub collection: String,
    pub subcollection: String,
    pub category: String,
    pub scales: Vec<String>,
    pub tags: Vec<String>,
}

/// Save the editor's form for one model.
#[utoipa::path(put, path = "/api/models/{id}/editor", tag = "editing", request_body = EditorSave,
    params(("id" = i64, Path, description = "Model id")),
    responses((status = 204), (status = 400, body = crate::error::ErrorBody), (status = 404, body = crate::error::ErrorBody)))]
pub async fn save_editor(
    State(lib): State<AppState>,
    me: CurrentUser,
    Path(id): Path<i64>,
    Json(f): Json<EditorSave>,
) -> Result<StatusCode, ApiError> {
    editor(&me)?;
    let form = EditorForm {
        title: f.title,
        creator: f.creator,
        source: f.source,
        date: f.date,
        presupports: f.presupports,
        url: f.url,
        description: f.description,
        sequence: f.sequence,
        release: f.release,
        sculptor: f.sculptor,
        collection: f.collection,
        subcollection: f.subcollection,
        category: f.category,
        scales: f.scales,
        tags: f.tags,
    };
    let saved = lib.run(move |lib| Ok(lib.db.with_tx(|tx| model_editor::save_model_editor(tx, id, &form))?)).await?;
    match saved {
        None => Err(ApiError::not_found(format!("no model {id}"))),
        Some(path) => {
            lib.edited(path.into_iter().collect()).await;
            Ok(StatusCode::NO_CONTENT)
        }
    }
}

/// Completion lists: `titles`, `creators`, `sources`, `dates`, `tags`,
/// `releases`, `sculptors`, `collections`, `subcollections`, `categories`, `scales`.
#[utoipa::path(get, path = "/api/editor/choices", tag = "editing", responses((status = 200, body = Object)))]
pub async fn choices(State(lib): State<AppState>, me: CurrentUser) -> Result<Json<BTreeMap<String, Vec<String>>>, ApiError> {
    let c = lib.run(move |lib| Ok(me.db(lib).with(model_editor::editor_choices)?)).await?;
    Ok(Json(c.into_iter().map(|(k, v)| (k.to_string(), v)).collect()))
}

/// The collection whose subcollections are asked for.
#[derive(Deserialize, utoipa::IntoParams)]
#[serde(deny_unknown_fields)]
pub struct CollectionQuery {
    pub collection: String,
}

/// The subcollection names of one collection.
#[utoipa::path(get, path = "/api/editor/subcollections", tag = "editing", params(CollectionQuery),
    responses((status = 200, body = Vec<String>)))]
pub async fn subcollections(
    State(lib): State<AppState>,
    me: CurrentUser,
    Query(q): Query<CollectionQuery>,
) -> Result<Json<Vec<String>>, ApiError> {
    Ok(Json(lib.run(move |lib| Ok(me.db(lib).with(|c| model_editor::subcollection_names(c, &q.collection))?)).await?))
}

// ── mass editor ──────────────────────────────────────────────────────────────

/// Fields the mass editor sets directly, in the order they are applied.
const MANUAL_FIELDS: &[&str] = &["source", "creator", "release_date", "url", "title"];

/// A replacement in a text field, over many models.
#[derive(Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct FindReplace {
    pub find: String,
    pub replace: String,
    /// Case-sensitive matching.
    #[serde(default)]
    pub case: bool,
    /// `find` is a regular expression (Rust fancy-regex); `replace` then takes
    /// `\1`, `\g<name>`, `\n` as in Python.
    #[serde(default)]
    pub regex: bool,
    /// Any of `title`, `creator`, `source`, `url`.
    pub fields: Vec<String>,
}

/// One change to many models.
#[derive(Deserialize, ToSchema, Default)]
#[serde(default, deny_unknown_fields)]
pub struct MassEdit {
    pub ids: Vec<i64>,
    /// A path pattern (`{sculptor}/{release}/{title}`) parsed from each
    /// model's archive path; its values are applied per model.
    pub pattern: String,
    /// Path values replace existing ones (otherwise they fill empty fields).
    pub overwrite: bool,
    /// `source`, `creator`, `release_date`, `url`, `title` → template
    /// (`{token}`s from the path pattern and file name), or null to clear.
    pub manual: BTreeMap<String, Option<String>>,
    /// Fields to clear (`tags` removes the models' tags before `tags` are added).
    pub clearing: Vec<String>,
    pub scale: String,
    /// Null: no change; empty: clear.
    pub presupports: Option<String>,
    pub release: String,
    pub collection: String,
    pub subcollection: String,
    pub category: String,
    pub sculptor: String,
    /// Comma-separated tags to add (a template).
    pub tags: String,
    pub find: Option<FindReplace>,
    /// Strip leading and trailing whitespace from the text fields.
    pub trim: bool,
}

/// What a mass edit did.
#[derive(Serialize, ToSchema)]
pub struct MassResult {
    pub models: usize,
    /// Models whose archive path matched `pattern`.
    pub pattern_matches: usize,
}

/// Apply the mass editor's changes to the listed models in one transaction.
#[utoipa::path(post, path = "/api/models/mass-edit", tag = "editing", request_body = MassEdit,
    responses((status = 200, body = MassResult), (status = 400, body = crate::error::ErrorBody)))]
pub async fn mass_edit(State(lib): State<AppState>, me: CurrentUser, Json(m): Json<MassEdit>) -> Result<Json<MassResult>, ApiError> {
    editor(&me)?;
    if let Some(k) = m.manual.keys().find(|k| !MANUAL_FIELDS.contains(&k.as_str())) {
        return Err(ApiError::bad_request(format!("unknown field {k:?}")));
    }
    me.sees(&lib, m.ids.iter().copied()).await?;
    let (result, paths) = lib
        .run(move |lib| {
            let paths = lib.db.with(|c| model_editor::archive_paths(c, &m.ids))?;
            let pattern = m.pattern.trim().to_string();
            let mut path_results = HashMap::new();
            if !pattern.is_empty() {
                for &id in &m.ids {
                    if let Some(p) = paths.get(&id) {
                        let fields = stl_core::path_pattern::parse_path(&pattern, p);
                        if !fields.is_empty() {
                            path_results.insert(id, fields);
                        }
                    }
                }
            }
            let pattern_matches = path_results.len();
            let manual = MANUAL_FIELDS
                .iter()
                .filter_map(|f| m.manual.get(*f).map(|v| (f.to_string(), v.clone())))
                .collect();
            let plan = MassPlan {
                model_ids: m.ids,
                path_results,
                overwrite: m.overwrite,
                manual,
                clearing: m.clearing.into_iter().collect::<BTreeSet<_>>(),
                scale: m.scale,
                presupports: m.presupports,
                release: m.release,
                collection: m.collection,
                subcollection: m.subcollection,
                category: m.category,
                sculptor: m.sculptor,
                tags: m.tags,
                find: m.find.map(|f| Find { find: f.find, replace: f.replace, case: f.case, regex: f.regex, fields: f.fields }),
                trim: m.trim,
            };
            lib.db.with_tx(|tx| model_editor::mass_save(tx, &plan))?;
            Ok((MassResult { models: paths.len(), pattern_matches }, paths.into_values().collect::<Vec<_>>()))
        })
        .await?;
    lib.edited(paths).await;
    Ok(Json(result))
}

/// A path pattern to try on models.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ParseRequest {
    pub ids: Vec<i64>,
    pub pattern: String,
}

/// What a path pattern reads from one model's archive path.
#[derive(Serialize, ToSchema)]
pub struct Parsed {
    pub id: i64,
    pub archive_path: String,
    /// What the pattern extracted (`title`, `sculptor_name`, `release_name`, …), in
    /// pattern order; empty when the path does not match.
    pub fields: Vec<(String, String)>,
    /// The `fields` the model has a value for already (replaced when the mass edit overwrites).
    pub filled: Vec<String>,
}

/// What a path pattern extracts from each model's archive path (the mass
/// editor's "Show parsed values"); nothing is saved.
#[utoipa::path(post, path = "/api/models/parse-paths", tag = "editing", request_body = ParseRequest,
    responses((status = 200, body = Vec<Parsed>)))]
pub async fn parse_paths(State(lib): State<AppState>, me: CurrentUser, Json(req): Json<ParseRequest>) -> Result<Json<Vec<Parsed>>, ApiError> {
    if req.ids.len() > 10_000 {
        return Err(ApiError::bad_request("at most 10000 models"));
    }
    let out = lib
        .run(move |lib| {
            let paths = me.db(lib).with(|c| model_editor::archive_paths(c, &req.ids))?;
            let pattern = req.pattern.trim().to_string();
            let mut out = Vec::new();
            for (id, archive_path) in req.ids.iter().filter_map(|id| paths.get(id).map(|p| (*id, p.clone()))) {
                let fields = if pattern.is_empty() { Vec::new() } else { stl_core::path_pattern::parse_path(&pattern, &archive_path) };
                let filled = lib
                    .db
                    .with(|c| Ok::<_, rusqlite::Error>(model_editor::filled_fields(c, id, &fields)))?
                    .map_err(|e| ApiError::internal(e.to_string()))?;
                out.push(Parsed { id, archive_path, fields, filled });
            }
            Ok(out)
        })
        .await?;
    Ok(Json(out))
}

/// The path pattern that several models have in common.
#[derive(Serialize, ToSchema)]
pub struct SharedPattern {
    /// The path pattern the models' archives are read with (their folder's own, else their
    /// library folder's), when they all share one; null when they differ or have none.
    pub pattern: Option<String>,
}

/// The path pattern the models' archives share, for Mass edit to start from.
#[utoipa::path(post, path = "/api/models/pattern", tag = "editing", request_body = IdsRequest,
    responses((status = 200, body = SharedPattern), (status = 400, body = crate::error::ErrorBody)))]
pub async fn shared_pattern(State(lib): State<AppState>, me: CurrentUser, Json(req): Json<IdsRequest>) -> Result<Json<SharedPattern>, ApiError> {
    if req.ids.len() > 100_000 {
        return Err(ApiError::bad_request("at most 100000 models"));
    }
    me.sees(&lib, req.ids.iter().copied()).await?;
    let pattern = lib.run(move |lib| Ok(lib.db.with(|c| stl_core::storage::libraries::shared_pattern(c, &req.ids))?)).await?;
    Ok(Json(SharedPattern { pattern }))
}

// ── removing models ──────────────────────────────────────────────────────────

/// The models meant.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct IdsRequest {
    pub ids: Vec<i64>,
}

/// What removing models from the library did.
#[derive(Serialize, ToSchema)]
pub struct RemovedModels {
    /// How many of the listed models existed (and were removed).
    pub models: usize,
    /// The restore package holding them (`/api/maintenance/removed/{id}/restore`), kept 30 days.
    pub restore: Option<String>,
}

/// Remove models from the library (their images and thumbnails too). The
/// archive files are not touched. Their records are first written to a restore package.
#[utoipa::path(post, path = "/api/models/delete", tag = "editing", request_body = IdsRequest,
    responses((status = 200, body = RemovedModels), (status = 403, body = crate::error::ErrorBody)))]
pub async fn delete_models(State(lib): State<AppState>, me: CurrentUser, Json(req): Json<IdsRequest>) -> Result<Json<RemovedModels>, ApiError> {
    editor(&me)?;
    let user = me.user.name.clone();
    let (paths, restore) = lib
        .run(move |lib| {
            let paths = lib.db.with(|c| model_editor::archive_paths(c, &req.ids))?;
            let restore = super::removed::keep(lib, &req.ids, &user)?;
            let refs = lib.db.with_tx(|tx| model_files::delete_models(tx, &req.ids))?;
            delete_thumbnails(lib, &refs)?;
            Ok((paths.into_values().collect::<Vec<_>>(), restore))
        })
        .await?;
    let models = paths.len();
    lib.schedule_sidecars(paths);
    Ok(Json(RemovedModels { models, restore }))
}

/// Clear the warnings of models (false positives); a rescan detects them again.
#[utoipa::path(post, path = "/api/models/clear-warnings", tag = "editing", request_body = IdsRequest,
    responses((status = 200, body = Changed), (status = 403, body = crate::error::ErrorBody)))]
pub async fn clear_warnings(State(lib): State<AppState>, me: CurrentUser, Json(req): Json<IdsRequest>) -> Result<Json<Changed>, ApiError> {
    editor(&me)?;
    me.sees(&lib, req.ids.iter().copied()).await?;
    let paths = lib
        .run(move |lib| {
            let changed = lib.db.with_tx(|tx| maintenance::clear_warnings(tx, &req.ids))?;
            Ok::<_, ApiError>(lib.db.with(|c| model_editor::archive_paths(c, &changed))?.into_values().collect::<Vec<_>>())
        })
        .await?;
    let models = paths.len();
    lib.schedule_sidecars(paths);
    Ok(Json(Changed { models }))
}

/// Models to mark as checked, or to be checked again.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckRequest {
    pub ids: Vec<i64>,
    /// False: checked (the usual); true: to be checked again.
    #[serde(default)]
    pub needs_check: bool,
}

/// Mark models checked, or to be checked again: the mark a crawl puts on the models it
/// adds (not on those taken from a sidecar). Editing a model leaves it.
#[utoipa::path(post, path = "/api/models/check", tag = "editing", request_body = CheckRequest,
    responses((status = 200, body = Changed), (status = 403, body = crate::error::ErrorBody)))]
pub async fn set_check(State(lib): State<AppState>, me: CurrentUser, Json(req): Json<CheckRequest>) -> Result<Json<Changed>, ApiError> {
    editor(&me)?;
    if req.ids.len() > 100_000 {
        return Err(ApiError::bad_request("at most 100000 models"));
    }
    me.sees(&lib, req.ids.iter().copied()).await?;
    let models = lib
        .run(move |lib| Ok::<_, ApiError>(lib.db.with_tx(|tx| maintenance::set_needs_check(tx, &req.ids, req.needs_check))?.len()))
        .await?;
    Ok(Json(Changed { models }))
}

/// A change to the print queue.
#[derive(Deserialize, ToSchema, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum QueueChange {
    Add,
    Remove,
    /// Add them all, unless all are in the queue: then remove them.
    Toggle,
}

/// A change to the print queue or the prints of models.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PrintRequest {
    pub ids: Vec<i64>,
    #[serde(default)]
    pub queue: Option<QueueChange>,
    /// A print made that day (`YYYY-MM-DD`, the client's date): one more print, the last
    /// print's day, and out of the queue.
    #[serde(default)]
    pub printed_on: Option<String>,
    /// 1 to 5; 0 clears the rating.
    #[serde(default)]
    pub rating: Option<i64>,
}

/// What a print change did.
#[derive(Serialize, ToSchema)]
pub struct PrintChanged {
    /// The models that changed.
    pub models: usize,
    /// Whether the queue change put them in the queue (a toggle's answer).
    pub to_print: Option<bool>,
}

/// The print queue, the prints made and the rating of models. They describe how the library is
/// used, not the archives: no sidecar carries them, and `updated_at` stays.
#[utoipa::path(post, path = "/api/models/print", tag = "editing", request_body = PrintRequest,
    responses((status = 200, body = PrintChanged), (status = 400, body = crate::error::ErrorBody), (status = 403, body = crate::error::ErrorBody)))]
pub async fn print_marks(State(lib): State<AppState>, me: CurrentUser, Json(req): Json<PrintRequest>) -> Result<Json<PrintChanged>, ApiError> {
    use stl_core::storage::printing;
    editor(&me)?;
    if req.ids.len() > 100_000 {
        return Err(ApiError::bad_request("at most 100000 models"));
    }
    if let Some(day) = &req.printed_on
        && !printing::is_day(day)
    {
        return Err(ApiError::bad_request("printed_on: a date as YYYY-MM-DD"));
    }
    if req.rating.is_some_and(|r| !(0..=5).contains(&r)) {
        return Err(ApiError::bad_request("rating: 1 to 5, or 0 to clear it"));
    }
    me.sees(&lib, req.ids.iter().copied()).await?;
    let change = printing::Change {
        queue: req.queue.map(|q| match q {
            QueueChange::Add => printing::Queue::Add,
            QueueChange::Remove => printing::Queue::Remove,
            QueueChange::Toggle => printing::Queue::Toggle,
        }),
        printed_on: req.printed_on,
        rating: req.rating.map(|r| (r > 0).then_some(r)),
    };
    let out = lib.run(move |lib| Ok::<_, ApiError>(lib.db.with_tx(|tx| printing::apply(tx, &req.ids, &change))?)).await?;
    Ok(Json(PrintChanged { models: out.changed.len(), to_print: out.to_print }))
}

/// Drop thumbnail references (`images.thumbnail_path`: the image id) from the
/// store, after the database change committed.
fn delete_thumbnails(lib: &Library, refs: &[String]) -> Result<(), ApiError> {
    lib.drop_thumbs(&stl_core::storage::crawl::ref_ids(refs))?;
    Ok(())
}

// ── images ───────────────────────────────────────────────────────────────────

/// Largest upload accepted per image.
pub const MAX_IMAGE_BYTES: usize = 64 * 1024 * 1024;
/// Largest request of images (the route's body limit; axum's default is 2 MB).
pub const MAX_IMAGES_REQUEST_BYTES: usize = 4 * MAX_IMAGE_BYTES;

/// The images added to a model.
#[derive(Serialize, ToSchema)]
pub struct AddedImages {
    pub added: Vec<ImageRef>,
    /// File names that could not be read as images.
    pub failed: Vec<String>,
}

/// How to treat the images sent.
#[derive(Deserialize, utoipa::IntoParams)]
#[serde(deny_unknown_fields)]
pub struct ImagesQuery {
    /// The images are captures of the model viewer: thumbnails at the library's `view_thumb_size`.
    #[serde(default)]
    pub view: bool,
}

/// Add images to a model (multipart form, one file per part). Each becomes a
/// thumbnail (resized to the library's thumbnail size, or its view capture
/// size with `view`); the original is not kept.
#[utoipa::path(post, path = "/api/models/{id}/images", tag = "editing",
    params(("id" = i64, Path, description = "Model id"), ImagesQuery),
    request_body(content_type = "multipart/form-data", description = "Image files (64 MB each, 256 MB in all)"),
    responses((status = 200, body = AddedImages), (status = 404, body = crate::error::ErrorBody),
              (status = 413, body = crate::error::ErrorBody)))]
pub async fn add_images(
    State(lib): State<AppState>,
    me: CurrentUser,
    Path(id): Path<i64>,
    Query(q): Query<ImagesQuery>,
    mut form: Multipart,
) -> Result<Json<AddedImages>, ApiError> {
    editor(&me)?;
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    while let Some(field) = form.next_field().await? {
        let name = base_name(field.file_name().unwrap_or_default()).to_string();
        let data = field.bytes().await?;
        if data.len() > MAX_IMAGE_BYTES {
            return Err(ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, format!("{name} is larger than 64 MB")));
        }
        files.push((name, data.to_vec()));
    }
    let (result, path) = lib.run(move |lib| store_images(lib, id, files, q.view)).await?;
    lib.schedule_sidecars([path]);
    Ok(Json(result))
}

/// Make thumbnails of `files` (name, bytes) and add them to model `id` as its last
/// images; with `view`, at the size of the viewer's captures. Returns them and the
/// model's archive path, whose sidecar the caller queues.
pub fn store_images(lib: &Library, id: i64, files: Vec<(String, Vec<u8>)>, view: bool) -> Result<(AddedImages, String), ApiError> {
    let path = lib.db.with(|c| model_editor::archive_paths(c, &[id]))?.remove(&id);
    let Some(path) = path else { return Err(ApiError::not_found(format!("no model {id}"))) };
    let settings = LibrarySettings::load(&lib.config.data_dir);
    let size = if view { settings.view_thumb_size() } else { settings.max_thumb_size() };
    let mut thumbs = Vec::new();
    let mut failed = Vec::new();
    for (name, data) in files {
        match stl_core::thumbnail::make_thumbnail(&data, size, true) {
            Ok(t) => thumbs.push((name, t)),
            Err(_) => failed.push(name),
        }
    }
    let names: Vec<String> = thumbs.iter().map(|(n, _)| n.clone()).collect();
    let ids = lib.db.with_tx(|tx| model_files::add_images(tx, id, &names))?;
    let items: Vec<(u64, &[u8])> = ids.iter().zip(&thumbs).map(|(&i, (_, t))| (i as u64, t.as_slice())).collect();
    if let Err(e) = lib.thumbs.put_many(&items) {
        lib.db.with_tx(|tx| maintenance::delete_images(tx, &ids))?;
        return Err(e.into());
    }
    let refs: Vec<(i64, String)> = ids.iter().map(|&i| (i, i.to_string())).collect();
    lib.db.with_tx(|tx| {
        model_files::set_image_thumbnails(tx, &refs)?;
        // An image of its own: the model is no longer "without images".
        if !ids.is_empty() {
            maintenance::clear_no_images(tx, id)?;
        }
        Ok::<_, rusqlite::Error>(())
    })?;
    let digests: HashMap<u64, Option<Vec<u8>>> =
        lib.thumbs.digests(&ids.iter().map(|&i| i as u64).collect::<Vec<_>>())?.into_iter().collect();
    let added = ids
        .iter()
        .map(|&i| ImageRef { id: i, thumbnail: digests.get(&(i as u64)).map(|d| thumbnail_url(i, d.as_deref())) })
        .collect();
    Ok((AddedImages { added, failed }, path))
}

/// The last part of an uploaded file's name. Browsers send no folders, and nothing
/// else may be stored: an absolute name would make the image's original a file on
/// the server.
fn base_name(name: &str) -> &str {
    name.rsplit(['/', '\\', ':']).next().map(str::trim).filter(|n| !n.is_empty()).unwrap_or("image")
}

/// A new order for a model's images.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ImageOrder {
    /// The model's image ids in the new order; the first is the cover. Its images
    /// not listed follow, as added.
    pub ids: Vec<i64>,
}

/// Reorder a model's images (and so choose its cover, the first).
#[utoipa::path(put, path = "/api/models/{id}/images/order", tag = "editing", request_body = ImageOrder,
    params(("id" = i64, Path, description = "Model id")),
    responses((status = 204), (status = 403, body = crate::error::ErrorBody), (status = 404, body = crate::error::ErrorBody)))]
pub async fn order_images(
    State(lib): State<AppState>,
    me: CurrentUser,
    Path(id): Path<i64>,
    Json(req): Json<ImageOrder>,
) -> Result<StatusCode, ApiError> {
    editor(&me)?;
    let path = lib
        .run(move |lib| {
            let Some(path) = lib.db.with(|c| model_editor::archive_paths(c, &[id]))?.remove(&id) else { return Ok(None) };
            if !lib.db.with_tx(|tx| model_files::order_images(tx, id, &req.ids))? {
                return Ok(None);
            }
            Ok(Some(path))
        })
        .await?;
    let path = path.ok_or_else(|| ApiError::not_found(format!("no images of model {id}")))?;
    lib.schedule_sidecars([path]);
    Ok(StatusCode::NO_CONTENT)
}

/// Remove one image and its thumbnail.
#[utoipa::path(delete, path = "/api/images/{id}", tag = "editing",
    params(("id" = i64, Path, description = "Image id")),
    responses((status = 204), (status = 404, body = crate::error::ErrorBody)))]
pub async fn delete_image(State(lib): State<AppState>, me: CurrentUser, Path(id): Path<i64>) -> Result<StatusCode, ApiError> {
    editor(&me)?;
    let path = lib
        .run(move |lib| {
            let path: Option<Option<String>> = lib.db.with(|c| {
                use rusqlite::OptionalExtension;
                c.query_row(
                    &format!(
                        "SELECT {} FROM images i JOIN models m ON m.id = i.model_id WHERE i.id = ?1",
                        stl_core::storage::schema_sql::archive_path_sql("m")
                    ),
                    [id],
                    |r| r.get(0),
                )
                .optional()
            })?;
            let Some(path) = path else { return Ok(None) };
            lib.db.with_tx(|tx| maintenance::delete_images(tx, &[id]))?;
            lib.drop_thumbs(&[id as u64])?;
            Ok(Some(path))
        })
        .await?;
    match path {
        None => Err(ApiError::not_found(format!("no image {id}"))),
        Some(p) => {
            lib.schedule_sidecars(p);
            Ok(StatusCode::NO_CONTENT)
        }
    }
}
