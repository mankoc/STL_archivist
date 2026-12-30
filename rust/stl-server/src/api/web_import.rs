//! Import from a web page: read a model page's metadata and pictures, and add pictures
//! from it to a model. Fetches go through [`crate::web_fetch`] (public http(s) only).

use axum::Json;
use axum::extract::{Path, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::edit::{AddedImages, store_images};
use crate::accounts::Role;
use crate::auth::CurrentUser;
use crate::web_fetch;
use crate::{ApiError, AppState};

/// The largest page source accepted in a request (pasted page source).
pub const MAX_REQUEST_BYTES: usize = web_fetch::MAX_PAGE_BYTES as usize + 64 * 1024;

/// A model page to read metadata from.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct WebPageRequest {
    /// The model page's address.
    pub url: String,
    /// The page's source, when the browser has it (a site that refuses the server):
    /// read instead of fetching the address.
    #[serde(default)]
    pub html: Option<String>,
}

/// What a page says about its model; empty fields: the page did not say.
#[derive(Serialize, ToSchema)]
pub struct WebPage {
    /// The page's address, after redirects.
    pub url: String,
    pub title: Option<String>,
    pub creator: Option<String>,
    /// The site's name.
    pub source: Option<String>,
    pub description: Option<String>,
    pub tags: Vec<String>,
    /// Picture addresses, absolute.
    pub images: Vec<String>,
}

fn bad(e: web_fetch::FetchError) -> ApiError {
    ApiError::bad_request(e.0)
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(f).await.map_err(|e| ApiError::internal(e.to_string()))
}

/// Read a model's web page (fetched, or the source given) for its title, creator,
/// description, tags and pictures. Nothing is stored. Editors only.
#[utoipa::path(post, path = "/api/web-page", tag = "editing", request_body = WebPageRequest,
    responses((status = 200, body = WebPage), (status = 400, body = crate::error::ErrorBody),
              (status = 403, body = crate::error::ErrorBody)))]
pub async fn read_page(me: CurrentUser, Json(req): Json<WebPageRequest>) -> Result<Json<WebPage>, ApiError> {
    me.require(Role::Editor)?;
    let url = web_fetch::check_url(&req.url).map_err(bad)?.to_string();
    let (html, final_url) = match req.html {
        Some(h) if !h.trim().is_empty() => (h, url),
        _ => blocking(move || web_fetch::page(&url)).await?.map_err(bad)?,
    };
    let m = blocking(move || stl_core::webpage::read(&final_url, &html)).await?;
    Ok(Json(WebPage { url: m.url, title: m.title, creator: m.creator, source: m.source, description: m.description, tags: m.tags, images: m.images }))
}

/// The side of a picture's preview.
const PREVIEW_SIZE: u32 = 320;

/// A picture of a model page.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct WebPicture {
    /// The picture's address (http or https).
    pub url: String,
}

/// A small JPEG of a picture on the web, for choosing which to add: the page shows only
/// pictures of its own server (its content security policy).
#[utoipa::path(post, path = "/api/web-page/preview", tag = "editing", request_body = WebPicture,
    responses((status = 200, description = "JPEG bytes", content_type = "image/jpeg"),
              (status = 400, body = crate::error::ErrorBody), (status = 403, body = crate::error::ErrorBody)))]
pub async fn preview(me: CurrentUser, Json(req): Json<WebPicture>) -> Result<Response, ApiError> {
    me.require(Role::Editor)?;
    let jpeg = blocking(move || {
        let (_, _, data) = web_fetch::get(&req.url, web_fetch::MAX_IMAGE_BYTES)?;
        stl_core::thumbnail::make_thumbnail(&data, PREVIEW_SIZE, false)
            .map_err(|e| web_fetch::FetchError(format!("not a picture: {e}")))
    })
    .await?
    .map_err(bad)?;
    Ok(([(header::CONTENT_TYPE, "image/jpeg"), (header::CACHE_CONTROL, "private, max-age=3600")], jpeg).into_response())
}

/// Pictures of a model page to add to a model.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct WebImages {
    /// Picture addresses (http or https, at most 30).
    pub urls: Vec<String>,
}

/// The file name a picture is stored under: the last part of its address.
fn file_name(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.path_segments().and_then(|mut s| s.next_back().map(str::to_string)))
        .map(|s| s.chars().filter(|c| !matches!(c, '/' | '\\' | ':')).take(120).collect::<String>())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "image".into())
}

/// Fetch pictures from the web and add them to a model, as uploads are. Addresses that
/// cannot be fetched or read as pictures are listed in `failed`.
#[utoipa::path(post, path = "/api/models/{id}/images/web", tag = "editing", request_body = WebImages,
    params(("id" = i64, Path, description = "Model id")),
    responses((status = 200, body = AddedImages), (status = 400, body = crate::error::ErrorBody),
              (status = 403, body = crate::error::ErrorBody), (status = 404, body = crate::error::ErrorBody)))]
pub async fn add_web_images(
    State(lib): State<AppState>,
    me: CurrentUser,
    Path(id): Path<i64>,
    Json(req): Json<WebImages>,
) -> Result<Json<AddedImages>, ApiError> {
    me.require(Role::Editor)?;
    if req.urls.len() > web_fetch::MAX_IMAGES {
        return Err(ApiError::bad_request(format!("at most {} pictures at a time", web_fetch::MAX_IMAGES)));
    }
    let (files, mut failed) = blocking(move || {
        let mut files = Vec::new();
        let mut failed = Vec::new();
        for url in req.urls {
            match web_fetch::get(&url, web_fetch::MAX_IMAGE_BYTES) {
                Ok((_, _, data)) => files.push((file_name(&url), data, url)),
                Err(e) => {
                    tracing::info!("picture {url} not fetched: {e}");
                    failed.push(url);
                }
            }
        }
        (files, failed)
    })
    .await?;
    // Failures are reported by address, not by the stored name.
    let by_name: Vec<(String, String)> = files.iter().map(|(n, _, u)| (n.clone(), u.clone())).collect();
    let files: Vec<(String, Vec<u8>)> = files.into_iter().map(|(n, d, _)| (n, d)).collect();
    let (mut result, path) = lib.run(move |lib| store_images(lib, id, files, false)).await?;
    for name in std::mem::take(&mut result.failed) {
        failed.push(by_name.iter().find(|(n, _)| *n == name).map(|(_, u)| u.clone()).unwrap_or(name));
    }
    result.failed = failed;
    if !result.added.is_empty() {
        lib.schedule_sidecars([path]);
    }
    Ok(Json(result))
}

#[cfg(test)]
mod tests {
    #[test]
    fn pictures_are_named_by_the_last_part_of_their_address() {
        assert_eq!(super::file_name("https://cdn.example/a/b/dragon.jpg?w=800"), "dragon.jpg");
        assert_eq!(super::file_name("https://cdn.example/"), "image");
        assert_eq!(super::file_name("https://cdn.example/x/C%3A%5Cevil.png"), "C%3A%5Cevil.png");
    }
}
