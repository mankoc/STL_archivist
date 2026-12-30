//! Restore packages of removed records ("Remove from library" keeps them 30 days):
//! list, restore, delete. Editors only.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::Serialize;
use stl_core::storage::{model_editor, removed};
use utoipa::ToSchema;

use crate::accounts::Role;
use crate::auth::CurrentUser;
use crate::{ApiError, AppState, Library};

/// Write the records of models `ids` to a restore package before they are removed; its id
/// (`None` when none of them exists). An error when it cannot be written: the caller must not
/// remove them then, they would be lost.
pub fn keep(lib: &Library, ids: &[i64], user: &str) -> Result<Option<String>, ApiError> {
    lib.db.with(|c| {
        removed::create(&lib.config.data_dir, c, ids, user, |refs| saved_thumbnails(lib, refs))
            .map_err(|e| ApiError::internal(format!("could not keep the removed records for a restore: {e}")))
    })
}

/// The stored thumbnails of image references (`images.thumbnail_path`), by reference.
fn saved_thumbnails(lib: &Library, refs: &[String]) -> Vec<(String, Vec<u8>)> {
    use stl_core::storage::crawl::ref_ids;
    let found: std::collections::HashMap<u64, Vec<u8>> =
        lib.thumbs.get_many(&ref_ids(refs)).map(|v| v.into_iter().collect()).unwrap_or_default();
    refs.iter()
        .filter_map(|r| {
            let id = *ref_ids(std::slice::from_ref(r)).first()?;
            found.get(&id).map(|d| (r.clone(), d.clone()))
        })
        .collect()
}

impl From<removed::Error> for ApiError {
    fn from(e: removed::Error) -> Self {
        match e {
            removed::Error::NotFound => ApiError::not_found("no such restore package"),
            removed::Error::Db(e) => e.into(),
            removed::Error::Io(e) => ApiError::internal(e.to_string()),
        }
    }
}

/// A restore package: records removed together.
#[derive(Serialize, ToSchema)]
pub struct RemovedPackage {
    pub id: String,
    /// When they were removed (seconds since 1970, UTC).
    pub created: i64,
    /// Who removed them.
    pub user: String,
    /// The records it holds.
    pub models: usize,
    /// Some of their titles or paths.
    pub sample: Vec<String>,
}

/// What restoring a package did.
#[derive(Serialize, ToSchema)]
pub struct RestoredModels {
    /// The models put back (new ids).
    pub restored: Vec<i64>,
    /// Archive paths in the library again (a crawl found them) or whose library is gone:
    /// not restored; they stay in the package.
    pub skipped: Vec<String>,
}

/// The restore packages kept (newest first). Packages older than 30 days are deleted.
#[utoipa::path(get, path = "/api/maintenance/removed", tag = "maintenance",
    responses((status = 200, body = Vec<RemovedPackage>), (status = 403, body = crate::error::ErrorBody)))]
pub async fn list(State(lib): State<AppState>, me: CurrentUser) -> Result<Json<Vec<RemovedPackage>>, ApiError> {
    me.require(Role::Editor)?;
    let packages = lib.run(|lib| Ok::<_, ApiError>(removed::list(&lib.config.data_dir))).await?;
    Ok(Json(
        packages
            .into_iter()
            .map(|p| RemovedPackage { id: p.id, created: p.created, user: p.user, models: p.models, sample: p.sample })
            .collect(),
    ))
}

/// Put a package's records back: their fields, tags, images and file lists, as new models.
#[utoipa::path(post, path = "/api/maintenance/removed/{id}/restore", tag = "maintenance",
    params(("id" = String, Path, description = "Package id")),
    responses((status = 200, body = RestoredModels), (status = 403, body = crate::error::ErrorBody),
              (status = 404, body = crate::error::ErrorBody)))]
pub async fn restore(State(lib): State<AppState>, me: CurrentUser, Path(id): Path<String>) -> Result<Json<RestoredModels>, ApiError> {
    me.require(Role::Editor)?;
    let (restored, skipped, paths) = lib
        .run(move |lib| {
            let r = lib.db.with(|c| removed::restore(&lib.config.data_dir, c, &id))?;
            let items: Vec<(u64, &[u8])> = r.thumbs.iter().map(|(i, d)| (*i, d.as_slice())).collect();
            if let Err(e) = lib.thumbs.put_many(&items) {
                tracing::warn!("restored models' thumbnails not stored: {e}");
            }
            let ids: Vec<i64> = r.models.iter().map(|(i, _)| *i).collect();
            let paths = lib.db.with(|c| model_editor::archive_paths(c, &ids))?;
            Ok::<_, ApiError>((ids, r.skipped, paths.into_values().collect::<Vec<_>>()))
        })
        .await?;
    lib.edited(paths).await;
    Ok(Json(RestoredModels { restored, skipped }))
}

/// Delete a restore package (its records can no longer be restored).
#[utoipa::path(delete, path = "/api/maintenance/removed/{id}", tag = "maintenance",
    params(("id" = String, Path, description = "Package id")),
    responses((status = 204), (status = 403, body = crate::error::ErrorBody), (status = 404, body = crate::error::ErrorBody)))]
pub async fn delete(State(lib): State<AppState>, me: CurrentUser, Path(id): Path<String>) -> Result<StatusCode, ApiError> {
    me.require(Role::Editor)?;
    lib.run(move |lib| Ok::<_, ApiError>(removed::delete(&lib.config.data_dir, &id)?)).await?;
    Ok(StatusCode::NO_CONTENT)
}
