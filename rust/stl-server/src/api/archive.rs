//! What is inside a model's archive: the stored printable file list (Show
//! Files), the members behind its warnings (Warning Details), and its model
//! files for the viewer (`stl_core::view`).

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use stl_core::storage::{model_editor, model_views};
use stl_core::view::{self, ViewError};
use utoipa::ToSchema;

use crate::archive_tools::WarningDetails;
use crate::auth::CurrentUser;
use crate::{ApiError, AppState};

/// A model file in an archive.
#[derive(Serialize, ToSchema)]
pub struct StlFile {
    pub filename: String,
    pub size: Option<i64>,
    /// The file's content hash, when the crawl stored one.
    pub hash: Option<String>,
}

/// The printable files the crawl stored for a model, by name.
#[utoipa::path(get, path = "/api/models/{id}/files", tag = "library", params(("id" = i64, Path)),
    responses((status = 200, body = Vec<StlFile>)))]
pub async fn files(State(lib): State<AppState>, _me: CurrentUser, Path(id): Path<i64>) -> Result<Json<Vec<StlFile>>, ApiError> {
    let rows = lib.run(move |lib| Ok::<_, ApiError>(lib.db.with(|c| model_views::stl_files(c, id))?)).await?;
    Ok(Json(rows.into_iter().map(|(filename, size, hash)| StlFile { filename, size, hash }).collect()))
}

/// One file inside a model's archive.
#[derive(Serialize, ToSchema)]
pub struct ArchiveFile {
    /// The member's name in the archive (`/` separators).
    pub name: String,
    /// Uncompressed size, when the archive records it.
    pub size: Option<i64>,
    /// The member's CRC-32 from the archive's catalog, as 8 hex digits.
    pub crc: String,
}

/// Every file inside the model's archive (name, size, CRC-32), as the last
/// crawl or rescan read the archive's catalog; empty until then.
#[utoipa::path(get, path = "/api/models/{id}/archive-files", tag = "library", params(("id" = i64, Path)),
    responses((status = 200, body = Vec<ArchiveFile>)))]
pub async fn archive_files(State(lib): State<AppState>, _me: CurrentUser, Path(id): Path<i64>) -> Result<Json<Vec<ArchiveFile>>, ApiError> {
    let rows = lib.run(move |lib| Ok::<_, ApiError>(lib.db.with(|c| model_views::archive_files(c, id))?)).await?;
    Ok(Json(rows.into_iter().map(|(name, size, crc)| ArchiveFile { name, size, crc: format!("{:08x}", crc as u32) }).collect()))
}

/// Which archive members trigger each of the model's stored warnings, from the catalog the
/// last crawl or rescan stored (the archive itself only for a model without one).
#[utoipa::path(get, path = "/api/models/{id}/warnings", tag = "library", params(("id" = i64, Path)),
    responses((status = 200, body = WarningDetails), (status = 404, body = crate::error::ErrorBody)))]
pub async fn warnings(State(lib): State<AppState>, _me: CurrentUser, Path(id): Path<i64>) -> Result<Json<WarningDetails>, ApiError> {
    let details = lib
        .run(move |lib| {
            let (path, warning) = lib.db.with(|c| model_views::path_warning(c, id))?.ok_or_else(|| ApiError::not_found(format!("no model {id}")))?;
            Ok::<_, ApiError>(crate::archive_tools::warning_details(lib, id, path.as_deref(), warning.as_deref()))
        })
        .await?;
    Ok(Json(details))
}

/// A model file inside an archive that the viewer can show.
#[derive(Serialize, ToSchema)]
pub struct ViewableFile {
    /// The member's name in the archive (`/` separators).
    pub name: String,
    /// Uncompressed size, when the archive records it.
    pub size: Option<i64>,
}

/// The archive's path on the server, when the model exists and the file is there.
fn archive_on_disk(lib: &crate::Library, id: i64) -> Result<std::path::PathBuf, ApiError> {
    let path = lib.db.with(|c| model_editor::archive_paths(c, &[id]))?.remove(&id).ok_or_else(|| ApiError::not_found(format!("no model {id}")))?;
    let path = std::path::PathBuf::from(stl_core::relpath::on_disk(&path));
    if !path.is_file() {
        return Err(ApiError::not_found("the archive is not on disk"));
    }
    Ok(path)
}

/// The model files in the archive the viewer can show (STL, OBJ, PLY, 3MF,
/// Lychee and CHITUBOX files), from the archive's catalog read now, by name.
#[utoipa::path(get, path = "/api/models/{id}/viewable", tag = "library", params(("id" = i64, Path)),
    responses((status = 200, body = Vec<ViewableFile>), (status = 404, body = crate::error::ErrorBody),
              (status = 422, body = crate::error::ErrorBody)))]
pub async fn viewable(State(lib): State<AppState>, _me: CurrentUser, Path(id): Path<i64>) -> Result<Json<Vec<ViewableFile>>, ApiError> {
    let members = lib
        .run(move |lib| {
            let path = archive_on_disk(lib, id)?;
            view::viewable_members(&path).map_err(|e| ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, format!("the archive could not be read: {e}")))
        })
        .await?;
    Ok(Json(members.into_iter().map(|m| ViewableFile { name: m.name, size: m.size.map(|s| s as i64) }).collect()))
}

/// The model files to show together.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ViewRequest {
    /// The model files' names in the archive, as `viewable` lists them: 1 to
    /// 16 different names.
    pub names: Vec<String>,
}

/// Model files of the archive, loaded for the viewer in one pass over the
/// archive: a bundle (`stl_core::view::encode_bundle`) of each file's scene
/// (models, supports, build plates) in MeshPeek's wire format
/// (`meshpeek_core::wire`), or why it has none. A file is at most 1 GB, the
/// files together too; the server loads two requests at a time.
#[utoipa::path(post, path = "/api/models/{id}/view", tag = "library", params(("id" = i64, Path)), request_body = ViewRequest,
    responses((status = 200, description = "The scenes", content_type = "application/octet-stream"),
              (status = 400, body = crate::error::ErrorBody), (status = 404, body = crate::error::ErrorBody),
              (status = 413, body = crate::error::ErrorBody), (status = 422, body = crate::error::ErrorBody)))]
pub async fn view(State(lib): State<AppState>, _me: CurrentUser, Path(id): Path<i64>, Json(req): Json<ViewRequest>) -> Result<Response, ApiError> {
    let unique: std::collections::HashSet<&str> = req.names.iter().map(String::as_str).collect();
    if req.names.is_empty() || req.names.len() > view::MAX_BATCH_FILES || unique.len() != req.names.len() {
        return Err(ApiError::bad_request(format!("names: 1 to {} different model files", view::MAX_BATCH_FILES)));
    }
    if req.names.iter().any(|n| n.is_empty() || n.len() > 4096) {
        return Err(ApiError::bad_request("names: a file name in the archive"));
    }
    // Loading takes a few times the files' size in memory: two at a time.
    let _permit = lib.view_loads.acquire().await.map_err(|e| ApiError::internal(e.to_string()))?;
    let bundle = lib
        .run(move |lib| {
            let path = archive_on_disk(lib, id)?;
            let loaded = view::load_members(&path, &req.names, &lib.config.unrar_tool()).map_err(|e| match e {
                ViewError::BatchTooLarge { .. } => ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, e.to_string()),
                _ => ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, format!("the archive could not be read: {e}")),
            })?;
            let files: Vec<view::BundleFile> = loaded.into_iter().map(|(n, r)| (n, r.map_err(|e| e.to_string()))).collect();
            Ok(view::encode_bundle(&files))
        })
        .await?;
    let mut resp = bundle.into_response();
    resp.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("application/octet-stream"));
    Ok(resp)
}
