//! Sort files: preview where a pattern would move the selected archives (the
//! move itself is the `sort_files` job), or the names their folders' patterns would give
//! them (the `rename_files` job).

use std::path::PathBuf;

use axum::Json;
use axum::extract::State;
use serde::{Deserialize, Serialize};
use stl_core::sort_files;
use stl_core::storage::model_files;
use stl_core::storage::names::{self, OwnPatterns};
use utoipa::ToSchema;

use crate::accounts::Role;
use crate::auth::CurrentUser;
use crate::{ApiError, AppState};

/// Archives to sort into folders.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SortRequest {
    pub ids: Vec<i64>,
    /// The folder the tree is built in (a server folder).
    pub target_dir: String,
    /// `{collection}/{creator}/{title}`: folders, then the file name.
    pub pattern: String,
    /// What fields without a value become; `""` leaves them empty (a folder level
    /// is left out, a file name is the archive's). Default: `_unknown`.
    #[serde(default)]
    pub missing: Option<String>,
}

/// What sorting would do with one archive.
#[derive(Serialize, ToSchema)]
pub struct SortRow {
    pub id: i64,
    /// `OK`, `COLLISION` (a free name is used), `MISS`, `SKIP`, `ERROR`, or `FILE`:
    /// another file of a folder whose archives all go to one folder, moved with them. A
    /// rename preview also has `SAME`: the name fits already.
    pub status: String,
    pub from: String,
    pub to: String,
    /// The destination folder's own path pattern, when it names the file instead of the one
    /// given; in a rename preview the pattern the name comes from.
    pub pattern: Option<String>,
}

impl From<sort_files::PlanRow> for SortRow {
    fn from(r: sort_files::PlanRow) -> SortRow {
        SortRow { id: r.id, status: r.status.into(), from: r.from, to: r.to, pattern: r.pattern }
    }
}

/// Archives to rename after their models.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RenameRequest {
    pub ids: Vec<i64>,
}

/// Where the archives would go (nothing is moved). A destination folder with a path pattern
/// of its own names its files; the others keep the pattern given once the archives are there.
#[utoipa::path(post, path = "/api/sort/preview", tag = "editing", request_body = SortRequest,
    responses((status = 200, body = Vec<SortRow>), (status = 403, body = crate::error::ErrorBody)))]
pub async fn preview(State(lib): State<AppState>, me: CurrentUser, Json(req): Json<SortRequest>) -> Result<Json<Vec<SortRow>>, ApiError> {
    me.require(Role::Editor)?;
    if req.pattern.trim().is_empty() {
        return Err(ApiError::bad_request("give a path pattern"));
    }
    let rows = lib
        .run(move |lib| {
            super::files::check_access(lib, &me, &PathBuf::from(&req.target_dir))?;
            let (sources, own) = lib.db.with(|c| Ok::<_, rusqlite::Error>((model_files::sort_sources(c, &req.ids)?, OwnPatterns::load(c)?)))?;
            let missing = req.missing.as_deref().unwrap_or(sort_files::UNKNOWN);
            Ok::<_, ApiError>(sort_files::preview(&sources, &req.ids, &PathBuf::from(&req.target_dir), &req.pattern, missing, &|dir| own.of(&dir.to_string_lossy()).map(str::to_string)))
        })
        .await?;
    Ok(Json(rows.into_iter().map(SortRow::from).collect()))
}

/// The names the archives would get from the path patterns of their folders, each staying
/// in its folder (nothing is renamed). Rows that are not renamed say why in `to`.
#[utoipa::path(post, path = "/api/sort/rename-preview", tag = "editing", request_body = RenameRequest,
    responses((status = 200, body = Vec<SortRow>), (status = 403, body = crate::error::ErrorBody)))]
pub async fn rename_preview(State(lib): State<AppState>, me: CurrentUser, Json(req): Json<RenameRequest>) -> Result<Json<Vec<SortRow>>, ApiError> {
    me.require(Role::Editor)?;
    let rows = lib
        .run(move |lib| {
            let (sources, patterns) = lib.db.with(|c| Ok::<_, rusqlite::Error>((model_files::sort_sources(c, &req.ids)?, names::patterns_of(c, &req.ids)?)))?;
            Ok::<_, ApiError>(sort_files::renames(&sources, &req.ids, &patterns))
        })
        .await?;
    Ok(Json(rows.into_iter().map(SortRow::from).collect()))
}
