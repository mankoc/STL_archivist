//! The `/api` routes and their OpenAPI document (`/api/openapi.json`).

pub mod auth;
pub mod edit;
pub mod export;
pub mod files;
pub mod filter;
pub mod jobs;
pub mod libraries;
pub mod lookups;
pub mod models;
pub mod search;
pub mod settings;
pub mod ai;
pub mod archive;
pub mod backups;
pub mod components;
pub mod maintenance;
pub mod sort;
pub mod stats;
pub mod sync;
pub mod views;
pub mod system;
pub mod thumbs;
pub mod users;
pub mod workers;
pub mod web_import;
pub mod removed;

use axum::Json;
use axum::Router;
use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::{Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post, put};
use utoipa::{Modify, OpenApi};

use crate::AppState;

/// Bytes read at a time for a download: each read is a trip to the blocking pool.
pub const DOWNLOAD_CHUNK: usize = 256 * 1024;

/// The API's OpenAPI document (`stl-server openapi`): every route is listed here.
#[derive(OpenApi)]
#[openapi(
    info(title = "StlArchivist API", description = "The StlArchivist server's HTTP API. Every route except \
        `/api/auth/status`, `/api/auth/setup`, `/api/auth/login`, `/api/auth/local` and this document needs a session: \
        `Authorization: Bearer <token>` or the `stl_session` cookie set at sign-in."),
    paths(
        auth::status,
        auth::setup,
        auth::local,
        auth::login,
        auth::logout,
        auth::logout_others,
        auth::change_password,
        users::list,
        users::create,
        users::update,
        users::limit,
        users::unlimit,
        users::delete,
        users::settings,
        users::put_setting,
        users::delete_setting,
        system::info,
        models::ids,
        models::rows,
        export::export,
        models::detail,
        filter::tree,
        thumbs::image_thumbnail,
        thumbs::image_original,
        thumbs::thumb,
        edit::cells,
        edit::get_editor,
        edit::save_editor,
        edit::choices,
        edit::subcollections,
        edit::mass_edit,
        edit::parse_paths,
        edit::shared_pattern,
        edit::delete_models,
        edit::clear_warnings,
        edit::set_check,
        edit::print_marks,
        edit::add_images,
        web_import::add_web_images,
        web_import::read_page,
        web_import::preview,
        edit::delete_image,
        edit::order_images,
        lookups::list,
        lookups::add,
        lookups::info,
        lookups::rename,
        lookups::delete,
        lookups::merge,
        lookups::similar,
        lookups::merge_tags,
        lookups::delete_unused,
        lookups::authors,
        lookups::change_author,
        lookups::profile,
        lookups::save_profile,
        jobs::list,
        jobs::clear,
        jobs::submit,
        jobs::detail,
        jobs::cancel,
        jobs::pause,
        jobs::resume,
        jobs::events,
        libraries::list,
        libraries::pattern_sample,
        libraries::folder_patterns,
        libraries::pattern_models,
        libraries::name_check,
        libraries::add,
        libraries::change,
        libraries::remove,
        libraries::change_folder,
        libraries::remove_folder,
        files::browse,
        files::create_folder,
        files::download,
        settings::get,
        settings::patch,
        archive::files,
        archive::archive_files,
        archive::not_presupported,
        archive::presupported_files,
        archive::viewable,
        archive::view,
        views::grid,
        sort::preview,
        sort::rename_preview,
        views::folders,
        views::folder,
        archive::warnings,
        ai::status,
        ai::commit,
        ai::openrouter_get,
        ai::openrouter_put,
        ai::openai_get,
        ai::openai_put,
        backups::list,
        components::status,
        backups::download,
        backups::upload,
        backups::delete,
        maintenance::merge_moved,
        maintenance::remove,
        stats::library,
        stats::column,
        search::by_image,
        workers::list,
        maintenance::remove_missing,
        removed::list,
        removed::restore,
        removed::delete,
        workers::token,
        workers::tokens,
        workers::revoke,
        workers::connect,
        sync::thumbnails,
        sync::have,
        sync::blocks,
        sync::post_blocks,
        sync::exists,
        sync::list,
        sync::add,
        sync::change,
        sync::delete,
        sync::login,
        sync::preview,
    ),
    components(schemas(crate::error::ErrorBody)),
    modifiers(&OperationIds)
)]
pub struct ApiDoc;

/// Operation ids from method and path (`get_models_by_id`): handler names
/// repeat across modules (`detail`, `list`, …), and generated clients key
/// operations by id.
struct OperationIds;

impl Modify for OperationIds {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        for (path, item) in &mut openapi.paths.paths {
            let name: String = path
                .trim_start_matches("/api/")
                .split('/')
                .map(|seg| match seg.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
                    Some(param) => format!("by_{param}"),
                    None => seg.replace(['-', '.'], "_"),
                })
                .collect::<Vec<_>>()
                .join("_");
            for (method, op) in [
                ("get", &mut item.get),
                ("post", &mut item.post),
                ("put", &mut item.put),
                ("patch", &mut item.patch),
                ("delete", &mut item.delete),
            ] {
                if let Some(op) = op {
                    op.operation_id = Some(format!("{method}_{name}"));
                }
            }
        }
    }
}

/// Every route of the API. The checks on requests (session, origin) are layers around it.
pub fn router(state: AppState) -> Router<AppState> {
    Router::new()
        .route("/api/auth/status", get(auth::status))
        .route("/api/auth/setup", post(auth::setup))
        .route("/api/auth/local", get(auth::local))
        .route("/api/auth/login", post(auth::login))
        .route("/api/auth/logout", post(auth::logout))
        .route("/api/auth/logout-others", post(auth::logout_others))
        .route("/api/auth/password", put(auth::change_password))
        .route("/api/users", get(users::list).post(users::create))
        .route("/api/users/{id}", patch(users::update).delete(users::delete))
        .route("/api/users/{id}/access", put(users::limit).delete(users::unlimit))
        .route("/api/me/settings", get(users::settings))
        .route("/api/me/settings/{key}", put(users::put_setting).delete(users::delete_setting))
        .route("/api/system/info", get(system::info))
        .route("/api/models/ids", post(models::ids))
        .route("/api/models/rows", post(models::rows))
        .route("/api/models/export", post(export::export))
        .route("/api/models/{id}", get(models::detail))
        .route("/api/models/cells", patch(edit::cells))
        .route("/api/models/{id}/editor", get(edit::get_editor).put(edit::save_editor))
        .route("/api/models/mass-edit", post(edit::mass_edit))
        .route("/api/models/parse-paths", post(edit::parse_paths))
        .route("/api/models/pattern", post(edit::shared_pattern))
        .route("/api/models/delete", post(edit::delete_models))
        .route("/api/models/clear-warnings", post(edit::clear_warnings))
        .route("/api/models/check", post(edit::set_check))
        .route("/api/models/print", post(edit::print_marks))
        .route("/api/models/{id}/images", post(edit::add_images).layer(DefaultBodyLimit::max(edit::MAX_IMAGES_REQUEST_BYTES)))
        .route("/api/models/{id}/images/web", post(web_import::add_web_images))
        .route("/api/web-page/preview", post(web_import::preview))
        .route("/api/web-page", post(web_import::read_page).layer(DefaultBodyLimit::max(web_import::MAX_REQUEST_BYTES)))
        .route("/api/models/{id}/images/order", put(edit::order_images))
        .route("/api/images/{id}", delete(edit::delete_image))
        .route("/api/editor/choices", get(edit::choices))
        .route("/api/editor/subcollections", get(edit::subcollections))
        .route("/api/lookups/{kind}", get(lookups::list).post(lookups::add))
        .route("/api/lookups/{kind}/merge", post(lookups::merge))
        .route("/api/lookups/{kind}/similar", get(lookups::similar))
        .route("/api/lookups/{kind}/unused", delete(lookups::delete_unused))
        .route("/api/lookups/{kind}/{id}", get(lookups::info).patch(lookups::rename).delete(lookups::delete))
        .route("/api/tags/merge", post(lookups::merge_tags))
        .route("/api/authors", get(lookups::authors).post(lookups::change_author))
        .route("/api/authors/profile", get(lookups::profile).put(lookups::save_profile))
        .route("/api/filter-tree", post(filter::tree))
        .route("/api/images/{id}/thumbnail", get(thumbs::image_thumbnail))
        .route("/api/images/{id}/original", get(thumbs::image_original))
        .route("/api/thumb/{digest}", get(thumbs::thumb))
        .route("/api/jobs", get(jobs::list).post(jobs::submit).delete(jobs::clear).layer(DefaultBodyLimit::max(jobs::MAX_REQUEST_BYTES)))
        .route("/api/jobs/{id}", get(jobs::detail).delete(jobs::cancel))
        .route("/api/jobs/{id}/pause", post(jobs::pause))
        .route("/api/jobs/{id}/resume", post(jobs::resume))
        .route("/api/events", get(jobs::events))
        .route("/api/libraries", get(libraries::list).post(libraries::add))
        .route("/api/libraries/pattern-sample", get(libraries::pattern_sample))
        .route("/api/libraries/{id}", patch(libraries::change))
        .route("/api/libraries/{id}/remove", post(libraries::remove))
        .route("/api/libraries/folders/{id}", patch(libraries::change_folder))
        .route("/api/libraries/folders/{id}/remove", post(libraries::remove_folder))
        .route("/api/libraries/name-check", get(libraries::name_check))
        .route("/api/libraries/folders/{id}/folders", get(libraries::folder_patterns))
        .route("/api/libraries/folders/{id}/models", post(libraries::pattern_models))
        .route("/api/files/browse", get(files::browse))
        .route("/api/files/folder", post(files::create_folder))
        .route("/api/models/{id}/archive", get(files::download))
        .route("/api/settings/library", get(settings::get).patch(settings::patch))
        .route("/api/models/{id}/files", get(archive::files))
        .route("/api/models/{id}/archive-files", get(archive::archive_files))
        .route("/api/models/{id}/not-presupported", post(archive::not_presupported))
        .route("/api/models/presupported-files", post(archive::presupported_files))
        .route("/api/models/{id}/viewable", get(archive::viewable))
        .route("/api/models/{id}/view", post(archive::view))
        .route("/api/views/grid", post(views::grid))
        .route("/api/sort/preview", post(sort::preview))
        .route("/api/sort/rename-preview", post(sort::rename_preview))
        .route("/api/views/folder", post(views::folder))
        .route("/api/folders", get(views::folders))
        .route("/api/models/{id}/warnings", get(archive::warnings))
        .route("/api/ai/status", get(ai::status))
        .route("/api/ai/commit/{id}", post(ai::commit))
        .route("/api/ai/openrouter", get(ai::openrouter_get).put(ai::openrouter_put))
        .route("/api/ai/openai", get(ai::openai_get).put(ai::openai_put))
        .route("/api/backups", get(backups::list))
        .route("/api/components", get(components::status))
        .route("/api/backups/upload", post(backups::upload).layer(DefaultBodyLimit::disable()))
        .route("/api/backups/{name}", get(backups::download).delete(backups::delete))
        .route("/api/maintenance/merge-moved", post(maintenance::merge_moved))
        .route("/api/maintenance/remove", post(maintenance::remove))
        .route("/api/maintenance/remove-missing", post(maintenance::remove_missing))
        .route("/api/maintenance/removed", get(removed::list))
        .route("/api/maintenance/removed/{id}/restore", post(removed::restore))
        .route("/api/maintenance/removed/{id}", delete(removed::delete))
        .route("/api/stats/library", get(stats::library))
        .route("/api/stats/column", get(stats::column))
        .route("/api/search/image", post(search::by_image).layer(DefaultBodyLimit::max(edit::MAX_IMAGE_BYTES)))
        .route("/api/workers", get(workers::list))
        .route("/api/workers/token", post(workers::token))
        .route("/api/workers/tokens", get(workers::tokens))
        .route("/api/workers/tokens/{id}", delete(workers::revoke))
        .route("/api/workers/connect", get(workers::connect))
        .route("/api/sync/thumbnails", get(sync::thumbnails).post(sync::have).layer(DefaultBodyLimit::disable()))
        .route("/api/sync/blocks", get(sync::blocks).post(sync::post_blocks).layer(DefaultBodyLimit::disable()))
        .route("/api/sync/exists", post(sync::exists))
        .route("/api/sync/remotes", get(sync::list).post(sync::add))
        .route("/api/sync/remotes/{id}", patch(sync::change).delete(sync::delete))
        .route("/api/sync/remotes/{id}/login", post(sync::login))
        .route("/api/sync/remotes/{id}/preview", get(sync::preview))
        .route("/api/openapi.json", get(openapi))
        .layer(middleware::from_fn_with_state(state, announce_changes))
}

/// The kind of library data a request changes (`None`: it changes none).
fn changes(method: &Method, path: &str) -> Option<&'static str> {
    if method == Method::GET {
        return None;
    }
    match path {
        // POSTs that only read.
        "/api/models/ids" | "/api/models/rows" | "/api/models/export" | "/api/models/parse-paths" | "/api/models/pattern"
        | "/api/models/presupported-files" | "/api/filter-tree" => None,
        p if p.starts_with("/api/libraries/folders/") && p.ends_with("/models") => None,
        p if p.starts_with("/api/models/") && p.ends_with("/view") => None,
        p if p.starts_with("/api/models") || p.starts_with("/api/images") => Some("models"),
        p if p.starts_with("/api/maintenance") || p.starts_with("/api/ai/commit") || p.starts_with("/api/libraries") => Some("models"),
        p if p.starts_with("/api/lookups") || p.starts_with("/api/tags") || p.starts_with("/api/authors") => Some("lookups"),
        _ => None,
    }
}

/// In a response's extensions: what to announce, when the handler knows better
/// than [`changes`], which sees only the route.
#[derive(Clone, Copy)]
pub struct Announce(pub &'static str);

/// After a successful write, tell event-stream clients what kind of data changed.
/// While an imported library replaces this one, writes are refused: they would
/// land on other records in the new database.
async fn announce_changes(State(lib): State<AppState>, req: Request, next: Next) -> Response {
    let what = changes(req.method(), req.uri().path());
    if what.is_some() && lib.importing.load(std::sync::atomic::Ordering::SeqCst) {
        return crate::ApiError::new(StatusCode::CONFLICT, "a library is being imported; try again when it is done").into_response();
    }
    let folders = req.uri().path().starts_with("/api/libraries");
    let resp = next.run(req).await;
    if let Some(what) = what.filter(|_| resp.status().is_success()) {
        if folders {
            lib.jobs.forget_needs();
        }
        lib.changed(resp.extensions().get::<Announce>().map_or(what, |a| a.0));
    }
    resp
}

async fn openapi() -> Json<utoipa::openapi::OpenApi> {
    Json(ApiDoc::openapi())
}

/// The OpenAPI document, pretty-printed with a final newline (what
/// `web/openapi.json` must hold). It names no version, so that the file changes
/// only with the API; a running server's `/api/openapi.json` has its own.
pub fn openapi_json() -> String {
    let mut doc = ApiDoc::openapi();
    doc.info.version = "current".to_string();
    doc.to_pretty_json().expect("the document serialises") + "
"
}
