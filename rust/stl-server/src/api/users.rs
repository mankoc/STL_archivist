//! User administration (admin role) and per-user settings (any user).

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::accounts::{self, Role, User};
use crate::auth::CurrentUser;
use crate::limits;
use super::models::ModelQuery;
use crate::{ApiError, AppState};

/// A user as administrators see them.
#[derive(Serialize, ToSchema)]
pub struct UserRow {
    #[serde(flatten)]
    pub user: User,
    /// The filter they are limited to (`limited`).
    pub access: Option<ModelQuery>,
    /// They see no model until the filter is set again: what it names was deleted or renamed.
    pub access_broken: bool,
}

/// Every user, by name.
#[utoipa::path(get, path = "/api/users", tag = "users",
    responses((status = 200, body = Vec<UserRow>), (status = 403, body = crate::error::ErrorBody)))]
pub async fn list(State(lib): State<AppState>, me: CurrentUser) -> Result<Json<Vec<UserRow>>, ApiError> {
    me.require(Role::Admin)?;
    let rows = lib.run(|lib| {
        let row = |user: User| {
            let (access, works) = user.access.as_deref().filter(|_| user.limited).map_or(Ok((None, true)), |a| limits::describe(lib, a))?;
            Ok(UserRow { user, access, access_broken: !works })
        };
        lib.accounts.with(accounts::list_users)?.into_iter().map(row).collect::<Result<Vec<_>, ApiError>>()
    });
    Ok(Json(rows.await?))
}

/// A user to add.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct NewUser {
    pub name: String,
    pub password: String,
    pub role: Role,
}

/// Create a user.
#[utoipa::path(post, path = "/api/users", tag = "users", request_body = NewUser,
    responses((status = 201, body = User), (status = 409, body = crate::error::ErrorBody)))]
pub async fn create(
    State(lib): State<AppState>,
    me: CurrentUser,
    Json(n): Json<NewUser>,
) -> Result<(StatusCode, Json<User>), ApiError> {
    me.require(Role::Admin)?;
    let user = lib.run(move |lib| Ok(lib.accounts.with(|c| accounts::create_user(c, &n.name, &n.password, n.role))?)).await?;
    tracing::info!(by = %me.user.name, user = %user.name, role = user.role.as_str(), "user created");
    Ok((StatusCode::CREATED, Json(user)))
}

/// Changes to a user; what is absent stays.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UserChange {
    pub role: Option<Role>,
    pub disabled: Option<bool>,
    /// A new password; ends the user's sessions.
    pub password: Option<String>,
    /// Whether a viewer or editor may download archives.
    pub can_download: Option<bool>,
}

/// Change a user's role, enabled state or password. The last enabled
/// administrator cannot be demoted or disabled.
#[utoipa::path(patch, path = "/api/users/{id}", tag = "users", request_body = UserChange,
    params(("id" = i64, Path, description = "User id")),
    responses((status = 200, body = User), (status = 404, body = crate::error::ErrorBody),
              (status = 409, body = crate::error::ErrorBody)))]
pub async fn update(
    State(lib): State<AppState>,
    me: CurrentUser,
    Path(id): Path<i64>,
    Json(ch): Json<UserChange>,
) -> Result<Json<User>, ApiError> {
    me.require(Role::Admin)?;
    let user = lib
        .run(move |lib| {
            Ok(lib.accounts.with_tx(|tx| {
                let user = accounts::update_user(tx, id, ch.role, ch.disabled, ch.password.as_deref())?;
                ch.can_download.map_or(Ok(user), |allowed| accounts::set_can_download(tx, id, allowed))
            })?)
        })
        .await?;
    tracing::info!(by = %me.user.name, user = %user.name, "user changed");
    Ok(Json(user))
}

/// Limit a viewer or editor to part of the library: the models this filter and search find, as
/// the library is at each request. They see nothing of the others, editors change only what they
/// see, and neither starts jobs or changes what models share. The `sort` is ignored.
#[utoipa::path(put, path = "/api/users/{id}/access", tag = "users", request_body = ModelQuery,
    params(("id" = i64, Path, description = "User id")),
    responses((status = 200, body = User), (status = 400, body = crate::error::ErrorBody), (status = 404, body = crate::error::ErrorBody)))]
pub async fn limit(State(lib): State<AppState>, me: CurrentUser, Path(id): Path<i64>, Json(q): Json<ModelQuery>) -> Result<Json<User>, ApiError> {
    me.require(Role::Admin)?;
    set_access(&lib, &me, id, Some(q)).await
}

/// Give a user the whole library again.
#[utoipa::path(delete, path = "/api/users/{id}/access", tag = "users",
    params(("id" = i64, Path, description = "User id")),
    responses((status = 200, body = User), (status = 404, body = crate::error::ErrorBody)))]
pub async fn unlimit(State(lib): State<AppState>, me: CurrentUser, Path(id): Path<i64>) -> Result<Json<User>, ApiError> {
    me.require(Role::Admin)?;
    set_access(&lib, &me, id, None).await
}

async fn set_access(lib: &AppState, me: &CurrentUser, id: i64, access: Option<ModelQuery>) -> Result<Json<User>, ApiError> {
    let user = lib
        .run(move |lib| {
            let access = access.map(|q| limits::new(lib, q)).transpose()?;
            let user = lib.accounts.with_tx(|tx| accounts::set_access(tx, id, access.as_deref()))?;
            lib.limits.forget();
            Ok(user)
        })
        .await?;
    tracing::info!(by = %me.user.name, user = %user.name, limited = user.limited, "user access changed");
    Ok(Json(user))
}

/// Delete a user (not the last enabled administrator).
#[utoipa::path(delete, path = "/api/users/{id}", tag = "users",
    params(("id" = i64, Path, description = "User id")),
    responses((status = 204), (status = 404, body = crate::error::ErrorBody), (status = 409, body = crate::error::ErrorBody)))]
pub async fn delete(State(lib): State<AppState>, me: CurrentUser, Path(id): Path<i64>) -> Result<StatusCode, ApiError> {
    me.require(Role::Admin)?;
    lib.run(move |lib| Ok(lib.accounts.with_tx(|tx| accounts::delete_user(tx, id))?)).await?;
    tracing::info!(by = %me.user.name, user = id, "user deleted");
    Ok(StatusCode::NO_CONTENT)
}

/// Your own settings: key → any JSON value.
#[utoipa::path(get, path = "/api/me/settings", tag = "users",
    responses((status = 200, body = std::collections::HashMap<String, serde_json::Value>)))]
pub async fn settings(State(lib): State<AppState>, me: CurrentUser) -> Result<Json<serde_json::Value>, ApiError> {
    let s = lib.run(move |lib| Ok(lib.accounts.with(|c| accounts::settings(c, me.user.id))?)).await?;
    Ok(Json(serde_json::Value::Object(s)))
}

/// Store one of your settings (the body is its JSON value, at most 64 KB). Each
/// user keeps at most 200 settings, of 2 MB in all.
#[utoipa::path(put, path = "/api/me/settings/{key}", tag = "users", request_body = serde_json::Value,
    params(("key" = String, Path, description = "Setting key: a-z, A-Z, 0-9, '.', '_', '-'")),
    responses((status = 204), (status = 400, body = crate::error::ErrorBody)))]
pub async fn put_setting(
    State(lib): State<AppState>,
    me: CurrentUser,
    Path(key): Path<String>,
    Json(value): Json<serde_json::Value>,
) -> Result<StatusCode, ApiError> {
    lib.run(move |lib| Ok(lib.accounts.with(|c| accounts::set_setting(c, me.user.id, &key, &value))?)).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Remove one of your settings.
#[utoipa::path(delete, path = "/api/me/settings/{key}", tag = "users",
    params(("key" = String, Path, description = "Setting key")),
    responses((status = 204)))]
pub async fn delete_setting(State(lib): State<AppState>, me: CurrentUser, Path(key): Path<String>) -> Result<StatusCode, ApiError> {
    lib.run(move |lib| Ok(lib.accounts.with(|c| accounts::delete_setting(c, me.user.id, &key))?)).await?;
    Ok(StatusCode::NO_CONTENT)
}
