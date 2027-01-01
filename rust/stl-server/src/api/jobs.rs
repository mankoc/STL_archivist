//! Jobs (crawls, maintenance), crawled folders, and the event stream
//! (`/api/events`, a WebSocket of [`ServerEvent`] JSON frames).

use axum::Json;
use axum::extract::ws::{Message, WebSocket};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::Serialize;
use tokio::sync::broadcast::error::RecvError;
use utoipa::ToSchema;

use crate::accounts::Role;
use crate::auth::{CurrentUser, SameOriginUpgrade};
use crate::jobs::{JobInfo, JobRequest, ServerEvent};
use crate::{ApiError, AppState};

/// The largest job request: `remove_files_from_archives` names every file, of thousands of archives.
pub const MAX_REQUEST_BYTES: usize = 64 * 1024 * 1024;

/// Queued, running and recently finished jobs, oldest first (none for a user limited to part of
/// the library: they can name any archive).
#[utoipa::path(get, path = "/api/jobs", tag = "jobs", responses((status = 200, body = Vec<JobInfo>)))]
pub async fn list(State(lib): State<AppState>, me: CurrentUser) -> Json<Vec<JobInfo>> {
    Json(if me.user.limited { Vec::new() } else { lib.jobs.list() })
}

/// Remove the finished jobs from the list, except those holding a result
/// (duplicate searches, record lists, AI suggestions): pages read theirs from
/// the job. Needs the editor role.
#[utoipa::path(delete, path = "/api/jobs", tag = "jobs",
    responses((status = 200, body = super::lookups::Count), (status = 403, body = crate::error::ErrorBody)))]
pub async fn clear(State(lib): State<AppState>, me: CurrentUser) -> Result<Json<super::lookups::Count>, ApiError> {
    me.require(Role::Editor)?;
    Ok(Json(super::lookups::Count { count: lib.jobs.clear_finished() as i64 }))
}

/// Queue a job. Jobs run in order, up to three at once when they touch different parts of the
/// library. Needs the editor role
/// (compacting the database, backups, imports and syncs: admin).
#[utoipa::path(post, path = "/api/jobs", tag = "jobs", request_body = JobRequest,
    responses((status = 202, body = JobInfo), (status = 403, body = crate::error::ErrorBody)))]
pub async fn submit(
    State(lib): State<AppState>,
    me: CurrentUser,
    Json(mut request): Json<JobRequest>,
) -> Result<(StatusCode, Json<JobInfo>), ApiError> {
    me.require(request.required_role())?;
    request.validate().map_err(ApiError::bad_request)?;
    // A searched folder is read and records may point into it: the same access as a crawl.
    if let JobRequest::SearchFolder { folder, .. }
    | JobRequest::SortFiles { target_dir: folder, .. }
    | JobRequest::RelocateLibrary { root: folder, .. } = &request
    {
        let (lib2, me2, path) = (std::sync::Arc::clone(&lib), me.clone(), std::path::PathBuf::from(folder));
        lib2.run(move |lib| super::files::check_access(lib, &me2, &path)).await?;
    }
    if let JobRequest::AiPattern { folder, ids } = &request {
        if folder.is_empty() == ids.is_empty() {
            return Err(ApiError::bad_request("ai_pattern takes a folder or model ids"));
        }
        if !folder.is_empty() {
            let (lib2, me2, path) = (std::sync::Arc::clone(&lib), me.clone(), std::path::PathBuf::from(folder));
            lib2.run(move |lib| super::files::check_access(lib, &me2, &path)).await?;
        }
    }
    if let JobRequest::UpdateFolders { folders } = &request {
        for folder in folders.clone() {
            let (lib2, me2) = (std::sync::Arc::clone(&lib), me.clone());
            lib2.run(move |lib| super::files::check_access(lib, &me2, &std::path::PathBuf::from(folder))).await?;
        }
    }
    if let JobRequest::Crawl { folder, .. } = &mut request {
        let (lib2, me2, path) = (std::sync::Arc::clone(&lib), me.clone(), std::path::PathBuf::from(&*folder));
        let known = lib2
            .run(move |lib| {
                super::files::check_access(lib, &me2, &path)?;
                super::files::known_spelling(lib, &path)
            })
            .await?;
        // Crawl a known folder under its stored spelling (`C:/STL` = `C:\STL`).
        if let Some(known) = known {
            *folder = known;
        }
    }
    let info = lib.submit_job(request, &me.user.name);
    tracing::info!(job = info.id, kind = info.kind, user = %me.user.name, "job queued");
    Ok((StatusCode::ACCEPTED, Json(info)))
}

/// A job with its log and result.
#[derive(Serialize, ToSchema)]
pub struct JobDetail {
    pub job: JobInfo,
    /// The job's log, oldest line first (at most the last 2,000 lines).
    pub log: Vec<String>,
    /// What a duplicate finder found, once it is done (`pairs` or `groups`).
    pub result: Option<crate::jobs::JobResult>,
    /// The archives a crawl added, updated and deleted (for jobs with `counts`).
    pub changes: Option<crate::jobs::JobChanges>,
}

/// One job with its log.
#[utoipa::path(get, path = "/api/jobs/{id}", tag = "jobs", params(("id" = u64, Path, description = "Job id")),
    responses((status = 200, body = JobDetail), (status = 404, body = crate::error::ErrorBody)))]
pub async fn detail(State(lib): State<AppState>, _me: CurrentUser, Path(id): Path<u64>) -> Result<Json<JobDetail>, ApiError> {
    let job = lib.jobs.get(id).ok_or_else(|| ApiError::not_found(format!("no job {id}")))?;
    Ok(Json(JobDetail { job: job.info(), log: job.log(), result: job.result(), changes: job.changes() }))
}

/// Cancel a job: a queued one at once, a running one at its next checkpoint
/// (what it finished so far stays). 409 when it has already finished.
#[utoipa::path(delete, path = "/api/jobs/{id}", tag = "jobs", params(("id" = u64, Path, description = "Job id")),
    responses((status = 202), (status = 404, body = crate::error::ErrorBody), (status = 409, body = crate::error::ErrorBody)))]
pub async fn cancel(State(lib): State<AppState>, me: CurrentUser, Path(id): Path<u64>) -> Result<StatusCode, ApiError> {
    me.require(Role::Editor)?;
    let job = lib.jobs.get(id).ok_or_else(|| ApiError::not_found(format!("no job {id}")))?;
    if lib.jobs.cancel(&job) {
        Ok(StatusCode::ACCEPTED)
    } else {
        Err(ApiError::new(StatusCode::CONFLICT, "the job has already finished"))
    }
}

/// Pause a job: a running one waits at its next checkpoint, a queued one is
/// passed over, until it is resumed. 409 when it has already finished.
#[utoipa::path(post, path = "/api/jobs/{id}/pause", tag = "jobs", params(("id" = u64, Path, description = "Job id")),
    responses((status = 202), (status = 404, body = crate::error::ErrorBody), (status = 409, body = crate::error::ErrorBody)))]
pub async fn pause(State(lib): State<AppState>, me: CurrentUser, Path(id): Path<u64>) -> Result<StatusCode, ApiError> {
    set_paused(&lib, &me, id, true)
}

/// Resume a paused job. 409 when it has already finished.
#[utoipa::path(post, path = "/api/jobs/{id}/resume", tag = "jobs", params(("id" = u64, Path, description = "Job id")),
    responses((status = 202), (status = 404, body = crate::error::ErrorBody), (status = 409, body = crate::error::ErrorBody)))]
pub async fn resume(State(lib): State<AppState>, me: CurrentUser, Path(id): Path<u64>) -> Result<StatusCode, ApiError> {
    set_paused(&lib, &me, id, false)
}

fn set_paused(lib: &AppState, me: &CurrentUser, id: u64, paused: bool) -> Result<StatusCode, ApiError> {
    me.require(Role::Editor)?;
    let job = lib.jobs.get(id).ok_or_else(|| ApiError::not_found(format!("no job {id}")))?;
    if lib.jobs.pause(&job, paused) {
        Ok(StatusCode::ACCEPTED)
    } else {
        Err(ApiError::new(StatusCode::CONFLICT, "the job has already finished"))
    }
}

/// The event stream: [`ServerEvent`] JSON text frames (job progress and logs,
/// library changes; for a user limited to part of the library, no jobs).
/// Authenticates like any route (the session cookie works
/// for browsers, which cannot set headers on a WebSocket); a handshake whose
/// `Origin` is not this server's is refused.
#[utoipa::path(get, path = "/api/events", tag = "jobs",
    responses((status = 101, description = "WebSocket of ServerEvent frames", body = ServerEvent),
        (status = 403, description = "Opened from another origin", body = crate::error::ErrorBody)))]
pub async fn events(State(lib): State<AppState>, me: CurrentUser, SameOriginUpgrade(ws): SameOriginUpgrade) -> Response {
    let rx = lib.jobs.events.subscribe();
    ws.on_upgrade(move |socket| stream(lib, me, socket, rx))
}

/// How often the event stream checks that its session still exists.
const SESSION_CHECK: std::time::Duration = std::time::Duration::from_secs(60);

async fn stream(lib: AppState, me: CurrentUser, mut socket: WebSocket, mut rx: tokio::sync::broadcast::Receiver<ServerEvent>) {
    let mut limited = me.user.limited;
    let mut check = tokio::time::interval_at(tokio::time::Instant::now() + SESSION_CHECK, SESSION_CHECK);
    loop {
        tokio::select! {
            _ = check.tick() => {
                let Some(user) = crate::auth::still_allowed(&lib, &me.token, Role::Viewer).await else { return };
                limited = user.limited;
            }
            event = rx.recv() => {
                let event = match event {
                    Ok(e) => e,
                    Err(RecvError::Lagged(_)) => ServerEvent::Resync,
                    Err(RecvError::Closed) => return,
                };
                if limited && !matches!(event, ServerEvent::LibraryChanged { .. } | ServerEvent::Resync) {
                    continue;
                }
                let text = serde_json::to_string(&event).unwrap_or_default();
                if socket.send(Message::Text(text.into())).await.is_err() {
                    return;
                }
            }
            incoming = socket.recv() => match incoming {
                // Clients only listen; pings are answered by axum.
                Some(Ok(Message::Close(_)) | Err(_)) | None => return,
                Some(Ok(_)) => {}
            }
        }
    }
}

