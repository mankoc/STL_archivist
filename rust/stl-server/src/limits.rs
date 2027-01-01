//! Users limited to part of the library: an administrator gives a viewer or editor a filter
//! (`PUT /api/users/{id}/access`), and they have only the models it finds.
//!
//! Three things keep to it. The lists here are the routes such a user may call at all: the others,
//! new ones too, refuse them ([`check`], run by `CurrentUser` on every request). The routes about
//! one model or image are checked there as well, by the id in their path; the others read through
//! `CurrentUser::db`, whose connections see only that part of the library (`Pool::limited`), and
//! check the models a request names with `CurrentUser::sees`.
//! Limited users start no jobs and see none: a job's log and results can name any archive.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::extract::{FromRequestParts, MatchedPath, RawPathParams};
use axum::http::request::Parts;
use axum::http::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use stl_core::storage::pool::Pool;
use stl_core::storage::queries::{FilterSpec, Search};

use crate::accounts::{self, User};
use crate::api::filter::TreeCache;
use crate::api::models::ModelQuery;
use crate::{ApiError, AppState, Library};

/// The part of the library some users are limited to.
pub struct Limited {
    /// Sees that part only, and cannot write.
    pub db: Pool,
    /// Its unfiltered filter pane.
    pub tree_cache: TreeCache,
}

/// What is open of the limits in use, by the filter as `accounts` stores it.
#[derive(Default)]
pub struct Limits(Mutex<HashMap<String, Arc<Limited>>>);

impl Limits {
    /// Close them all, when a user's limit changed: those in use open again.
    pub fn forget(&self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
}

/// A limit as `accounts` stores it.
#[derive(Serialize, Deserialize)]
struct Access {
    query: ModelQuery,
    /// What the filter named when it was set (`FilterSpec::names`).
    names: Vec<String>,
}

fn read(stored: &str) -> Option<(Access, FilterSpec, Search)> {
    let access: Access = serde_json::from_str(stored).ok()?;
    let (spec, search) = access.query.parts().ok()?;
    Some((access, spec, search))
}

/// The limit to the models `query` finds, for `accounts::set_access`.
pub fn new(lib: &Library, mut query: ModelQuery) -> Result<String, ApiError> {
    query.sort = None;
    let (spec, search) = query.parts()?;
    if spec.ids.is_some() {
        return Err(ApiError::bad_request("a list of chosen models cannot limit a user: filter by what the models have in common, such as a tag"));
    }
    if spec.is_empty() && search.text.trim().is_empty() {
        return Err(ApiError::bad_request("this filter finds the whole library"));
    }
    // A crawl moves the records of a renamed folder one by one: they would show until it is done.
    if ["path", "folder", "subtree"].iter().any(|f| spec.exclude.contains_key(*f)) {
        return Err(ApiError::bad_request(
            "a folder that is left out cannot limit a user: its models would show once it is renamed or moved. Choose the folders they may see, or leave out a tag or a library",
        ));
    }
    let names: Option<Vec<String>> = lib.db.with(|c| spec.names(c))?.into_iter().collect();
    let names = names.ok_or_else(|| ApiError::bad_request("the filter names something that is not in the library"))?;
    serde_json::to_string(&Access { query, names }).map_err(|e| ApiError::internal(e.to_string()))
}

/// The filter `user` is limited to, for administrators, and whether they see no model at all: what
/// it names may have been deleted or renamed since.
pub fn describe(lib: &Library, user: &User) -> Result<(Option<ModelQuery>, bool), ApiError> {
    let Some((access, ..)) = user.access.as_deref().filter(|_| user.limited).and_then(read) else { return Ok((None, user.limited)) };
    let Some(limited) = of(lib, user)? else { return Ok((None, false)) };
    let nothing = limited.db.with(|c| c.query_row("SELECT NOT EXISTS (SELECT 1 FROM models)", [], |r| r.get(0)))?;
    Ok((Some(access.query), nothing))
}

/// Keep the limits that name a library, collection, sculptor… working when it is renamed from
/// `old` to `new`. (shortcut: not for tags and creators, which filters hold by name: a limit by a
/// renamed one has to be set again; rewrite its filter here when that happens often.)
pub fn renamed(lib: &Library, old: &str, new: &str) -> Result<(), ApiError> {
    for user in lib.accounts.with(accounts::list_users)? {
        let Some((mut access, spec, _)) = user.access.as_deref().and_then(read) else { continue };
        let now = lib.db.with(|c| spec.names(c))?;
        for (name, now) in access.names.iter_mut().zip(now) {
            if name == old && now.as_deref() == Some(new) {
                *name = new.to_string();
            }
        }
        let stored = serde_json::to_string(&access).map_err(|e| ApiError::internal(e.to_string()))?;
        if user.role != accounts::Role::Admin && user.access.as_deref() != Some(&stored) {
            lib.accounts.with(|c| accounts::set_access(c, user.id, Some(&stored)))?;
            lib.limits.forget();
        }
    }
    Ok(())
}

/// What `user` is limited to (`None`: nothing, they have the whole library).
pub fn of(lib: &Library, user: &User) -> Result<Option<Arc<Limited>>, ApiError> {
    if !user.limited {
        return Ok(None);
    }
    // A filter that cannot be read lets nobody in.
    let unreadable = || ApiError::new(StatusCode::FORBIDDEN, "the filter this account is limited to cannot be read: an administrator has to set it again");
    let stored = user.access.as_deref().ok_or_else(unreadable)?;
    let mut open = lib.limits.0.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(limited) = open.get(stored) {
        return Ok(Some(Arc::clone(limited)));
    }
    let (access, spec, search) = read(stored).ok_or_else(unreadable)?;
    let limited = Arc::new(Limited { db: Pool::limited(lib.db.path(), spec, search, access.names), tree_cache: TreeCache::default() });
    open.insert(stored.to_string(), Arc::clone(&limited));
    Ok(Some(limited))
}

/// The routes limited users may call that do not go by a model in their path: they read through
/// `CurrentUser::db`, check the models named in the request with `CurrentUser::sees`, or say
/// nothing about the library. The user's role is asked for as usual.
const OPEN: &[&str] = &[
    // Their account.
    "POST /api/auth/logout",
    "POST /api/auth/logout-others",
    "PUT /api/auth/password",
    "GET /api/me/settings",
    "PUT /api/me/settings/{key}",
    "DELETE /api/me/settings/{key}",
    // The library.
    "GET /api/system/info",
    "GET /api/folders",
    "GET /api/libraries",
    "GET /api/stats/library",
    "GET /api/stats/column",
    "GET /api/editor/choices",
    "GET /api/editor/subcollections",
    "POST /api/filter-tree",
    "POST /api/models/ids",
    "POST /api/models/rows",
    "POST /api/models/export",
    "POST /api/models/parse-paths",
    "POST /api/models/pattern",
    "POST /api/views/grid",
    "POST /api/views/folder",
    "POST /api/search/image",
    // A thumbnail's address is the hash of its content: only who saw the image knows it.
    "GET /api/thumb/{digest}",
    // The settings that say what the client shows; the events but those of jobs; no jobs.
    "GET /api/settings/library",
    "GET /api/events",
    "GET /api/jobs",
    // Edits of the models named in the request.
    "PATCH /api/models/cells",
    "POST /api/models/mass-edit",
    "POST /api/models/clear-warnings",
    "POST /api/models/check",
    "POST /api/models/print",
    // Pages on the web.
    "POST /api/web-page",
    "POST /api/web-page/preview",
];

/// Those they may call for a model they see: its id is in the path.
const OF_MODEL: &[&str] = &[
    "GET /api/models/{id}",
    "GET /api/models/{id}/archive",
    "GET /api/models/{id}/files",
    "GET /api/models/{id}/archive-files",
    "POST /api/models/{id}/not-presupported",
    "GET /api/models/{id}/viewable",
    "POST /api/models/{id}/view",
    "GET /api/models/{id}/warnings",
    "GET /api/models/{id}/editor",
    "PUT /api/models/{id}/editor",
    "POST /api/models/{id}/images",
    "POST /api/models/{id}/images/web",
    "PUT /api/models/{id}/images/order",
];

/// Those they may call for an image of a model they see.
const OF_IMAGE: &[&str] = &["GET /api/images/{id}/thumbnail", "GET /api/images/{id}/original", "DELETE /api/images/{id}"];

/// Refuse a request of a limited user that is not within their part of the library. What they
/// cannot see is as if it did not exist.
pub async fn check(lib: &AppState, limited: &Arc<Limited>, parts: &mut Parts) -> Result<(), ApiError> {
    let method = if parts.method == Method::HEAD { &Method::GET } else { &parts.method };
    let route = format!("{method} {}", parts.extensions.get::<MatchedPath>().map_or("", |p| p.as_str()));
    let (what, table) = match route.as_str() {
        r if OPEN.contains(&r) => return Ok(()),
        r if OF_MODEL.contains(&r) => ("model", "models"),
        r if OF_IMAGE.contains(&r) => ("image", "images"),
        _ => return Err(ApiError::new(StatusCode::FORBIDDEN, "this account is limited to part of the library and cannot do this")),
    };
    let params = RawPathParams::from_request_parts(parts, lib).await.map_err(|e| ApiError::bad_request(e.to_string()))?;
    let id = params.iter().find(|(k, _)| *k == "id").map(|(_, v)| v.to_string()).unwrap_or_default();
    let missing = ApiError::not_found(format!("no {what} {id}"));
    // Not a number: the handler would refuse it too.
    let Ok(id) = id.parse::<i64>() else { return Err(missing) };
    let limited = Arc::clone(limited);
    let sql = format!("SELECT EXISTS (SELECT 1 FROM {table} WHERE id = ?1)");
    let seen: bool = lib.run(move |_| Ok(limited.db.with(|c| c.query_row(&sql, [id], |r| r.get(0)))?)).await?;
    if seen { Ok(()) } else { Err(missing) }
}
