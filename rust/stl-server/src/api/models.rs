//! The browser table: matching ids in display order, rows by id, one model's detail.

use std::collections::BTreeMap;

use axum::Json;
use std::net::SocketAddr;

use axum::extract::{ConnectInfo, Path, State};
use axum::http::HeaderMap;
use rusqlite::types::Value;
use serde::{Deserialize, Serialize};
use stl_core::storage::{model_files, queries, warnings};
use utoipa::ToSchema;

use super::archive::presupport_patterns;
use super::filter::FilterSpecDto;
use super::thumbs::thumbnail_url;
use crate::auth::CurrentUser;
use crate::{ApiError, AppState, Library};

/// Most rows one `/api/models/rows` request may ask for.
pub const MAX_ROWS: usize = 2000;

/// The order of the models.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Sort {
    /// One of `title`, `creator`, `source`, `sculptor_name`, `collection_name`,
    /// `subcollection_name`, `sequence`, `release_name`, `archive_path`,
    /// `presupports`, `created_at`, `archive_size`, `compression_rate`, `category_name`,
    /// `library_name`, `release_date` (the release year, then its month), `rating`,
    /// `printed_count`, `last_printed`, `warning_importance` (for the warnings `filter` asks for;
    /// by id when it asks for none).
    pub column: String,
    #[serde(default)]
    pub descending: bool,
}

/// Which models, in what order.
#[derive(Debug, Default, Serialize, Deserialize, ToSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ModelQuery {
    pub filter: FilterSpecDto,
    /// Searched for in `search_fields` (case-insensitive). May name fields and
    /// combine terms: `title="batman" OR creator="loot studios"`, with `AND`,
    /// `NOT` and parentheses (terms side by side are ANDed; plain words side by
    /// side stay one phrase). Text that does not parse is searched as typed.
    pub search: String,
    /// Where to search: `title`, `creator`, `source`, `sculptor`, `collection`,
    /// `subcollection`, `category`, `release`, `path`, `tags`, `description`,
    /// `url`. Empty: title, creator, sculptor, collection, path and tags.
    pub search_fields: Vec<String>,
    /// Match each word of `search` anywhere in the fields, ignoring accents and
    /// allowing a typo or two in longer words, instead of the text as a substring.
    pub fuzzy: bool,
    /// Display order; ties and no sort are ordered by id.
    pub sort: Option<Sort>,
}

impl ModelQuery {
    /// The filter and the search as the core takes them; what is not valid is refused.
    pub fn parts(&self) -> Result<(queries::FilterSpec, queries::Search), ApiError> {
        if let Some(f) = self.search_fields.iter().find(|f| !queries::SEARCH_FIELDS.contains(&f.as_str())) {
            return Err(ApiError::bad_request(format!("cannot search in {f:?}")));
        }
        let search = queries::Search { text: self.search.clone(), fields: self.search_fields.clone(), fuzzy: self.fuzzy };
        Ok((self.filter.to_spec()?, search))
    }
}

/// The ids of the models found, in order.
#[derive(Debug, Serialize, ToSchema)]
pub struct IdList {
    pub ids: Vec<i64>,
}

/// The ids of the models matching the query, in display order.
#[utoipa::path(post, path = "/api/models/ids", tag = "library", request_body = ModelQuery,
    responses((status = 200, body = IdList), (status = 400, body = crate::error::ErrorBody)))]
pub async fn ids(State(lib): State<AppState>, me: CurrentUser, Json(q): Json<ModelQuery>) -> Result<Json<IdList>, ApiError> {
    let (spec, search) = q.parts()?;
    if let Some(s) = &q.sort
        && s.column != warnings::IMPORTANCE
        && !queries::SORT_COLUMNS.contains(&s.column.as_str())
    {
        return Err(ApiError::bad_request(format!("cannot sort by {:?}", s.column)));
    }
    let ids = lib
        .run(move |lib| {
            let sort = q.sort.as_ref().map(|s| (s.column.as_str(), s.descending));
            let Some((warnings::IMPORTANCE, descending)) = sort else {
                return Ok(me.db(lib).with(|c| queries::table_ids(c, &spec, &search, sort))?);
            };
            let patterns = presupport_patterns(lib)?;
            Ok(me.db(lib).with(|c| {
                let ids = queries::table_ids(c, &spec, &search, None)?;
                warnings::by_importance(c, ids, &spec.warning_codes(), &patterns, descending)
            })?)
        })
        .await?;
    Ok(Json(IdList { ids }))
}

/// The models whose table rows are wanted.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RowsRequest {
    pub ids: Vec<i64>,
    /// Warnings (the filter tree's codes) to work out `warning_importance` for; others are ignored.
    #[serde(default)]
    pub warnings: Vec<String>,
}

/// One table row.
#[derive(Debug, Serialize, ToSchema)]
pub struct Row {
    pub id: i64,
    pub title: Option<String>,
    pub creator: Option<String>,
    pub source: Option<String>,
    pub release_year: Option<i64>,
    pub release_month: Option<i64>,
    pub archive_path: Option<String>,
    pub presupports: Option<String>,
    pub warning: Option<String>,
    pub archive_size: Option<i64>,
    pub compression_rate: Option<f64>,
    pub sequence: Option<i64>,
    pub created_at: Option<String>,
    pub sculptor: Option<String>,
    pub collection: Option<String>,
    pub subcollection: Option<String>,
    pub category: Option<String>,
    pub release: Option<String>,
    /// Comma-separated, by name.
    pub scales: String,
    /// Comma-separated, by name.
    pub tags: String,
    pub to_print: bool,
    /// Added by a crawl and not marked checked yet (`POST /api/models/check`).
    pub needs_check: bool,
    /// Prints made (`POST /api/models/print`).
    pub printed_count: i64,
    /// The last print's day (`YYYY-MM-DD`).
    pub last_printed: Option<String>,
    /// 1 to 5.
    pub rating: Option<i64>,
    pub url: Option<String>,
    pub description: Option<String>,
    pub updated_at: Option<String>,
    /// The archive's folder (forward slashes).
    pub archive_folder: Option<String>,
    pub archive_hash: Option<String>,
    /// The archive was not on disk when last checked.
    pub is_missing: bool,
    /// Images catalogued for the model.
    pub images: i64,
    pub library_id: i64,
    pub library: String,
    /// The archive's path relative to its library (`/` form).
    pub rel_path: String,
    /// How many bytes the request's `warnings` are about: the files that raise them (presupported
    /// files, nested archives), or the whole archive for a warning about the archive itself.
    /// Absent without such a warning, or when no stored file raises it.
    pub warning_importance: Option<i64>,
}

impl From<queries::PageRow> for Row {
    fn from(r: queries::PageRow) -> Self {
        Row {
            id: r.id,
            title: r.title,
            creator: r.creator,
            source: r.source,
            release_year: r.release_year,
            release_month: r.release_month,
            archive_path: r.archive_path,
            presupports: r.presupports,
            warning: r.warning,
            archive_size: r.archive_size,
            compression_rate: r.compression_rate,
            sequence: r.sequence,
            created_at: r.created_at,
            sculptor: r.sculptor_name,
            collection: r.collection_name,
            subcollection: r.subcollection_name,
            category: r.category_name,
            release: r.release_name,
            scales: r.scales,
            tags: r.tags,
            to_print: r.to_print.unwrap_or(false),
            needs_check: r.needs_check,
            printed_count: r.printed_count,
            last_printed: r.last_printed,
            rating: r.rating,
            url: r.url,
            description: r.description,
            updated_at: r.updated_at,
            archive_folder: r.archive_folder,
            archive_hash: r.archive_hash,
            is_missing: r.is_missing.unwrap_or(false),
            images: r.image_count,
            library_id: r.library_id,
            library: r.library_name,
            rel_path: r.rel_path,
            warning_importance: None,
        }
    }
}

/// The table rows of `ids` that `me` may see, with their importance for the warnings `codes` when
/// there are any.
pub fn table_rows(lib: &Library, me: &CurrentUser, ids: &[i64], codes: &[String]) -> Result<Vec<Row>, ApiError> {
    let mut rows: Vec<Row> = me.db(lib).with(|c| queries::page_rows(c, ids))?.into_iter().map(Row::from).collect();
    let codes: Vec<&str> = codes.iter().filter_map(|c| warnings::code_of(c)).collect();
    if !codes.is_empty() {
        let patterns = presupport_patterns(lib)?;
        let sizes = me.db(lib).with(|c| warnings::importance(c, ids, &codes, &patterns))?;
        rows.iter_mut().for_each(|r| r.warning_importance = sizes.get(&r.id).copied());
    }
    Ok(rows)
}

/// Table rows, in the order asked for.
#[derive(Debug, Serialize, ToSchema)]
pub struct Rows {
    pub rows: Vec<Row>,
}

/// Rows for `ids`, in that order; unknown ids are skipped.
#[utoipa::path(post, path = "/api/models/rows", tag = "library", request_body = RowsRequest,
    responses((status = 200, body = Rows), (status = 400, body = crate::error::ErrorBody)))]
pub async fn rows(State(lib): State<AppState>, me: CurrentUser, Json(req): Json<RowsRequest>) -> Result<Json<Rows>, ApiError> {
    if req.ids.len() > MAX_ROWS {
        return Err(ApiError::bad_request(format!("at most {MAX_ROWS} rows per request")));
    }
    let rows = lib.run(move |lib| table_rows(lib, &me, &req.ids, &req.warnings)).await?;
    Ok(Json(Rows { rows }))
}

/// An image of a model.
#[derive(Debug, Serialize, ToSchema)]
pub struct ImageRef {
    pub id: i64,
    /// Where the thumbnail is served; absent when the image has none.
    pub thumbnail: Option<String>,
}

/// An image of a model, with the file it comes from.
#[derive(Debug, Serialize, ToSchema)]
pub struct ModelImage {
    pub id: i64,
    /// Where the thumbnail is served; absent when the image has none.
    pub thumbnail: Option<String>,
    /// The file in the archive it was made from (a picture, a PDF, a slicer file), as
    /// `archive-files` names it; absent for an image from elsewhere or drawn from a model file.
    pub archive_file: Option<String>,
}

/// Everything about one model.
#[derive(Debug, Serialize, ToSchema)]
pub struct ModelDetail {
    pub id: i64,
    /// `title`, `creator`, `source`, `sculptor_name`, `collection_name`,
    /// `subcollection_name`, `category_name`, `release_name`, `release_year`,
    /// `release_month`, `archive_path`, `archive_size`, `is_missing`, `warning`,
    /// `presupports`, `compression_rate`, `sequence`, `created_at`, `to_print`, `needs_check`, `printed_count`, `last_printed`, `rating`, `url`,
    /// `description`, `tags` and `scales` (comma-separated), `image_count`, `file_count`
    /// (the stored file list) and `stl_count`.
    #[schema(value_type = Object)]
    pub fields: BTreeMap<String, serde_json::Value>,
    pub images: Vec<ModelImage>,
    /// The archive's path as this client sees it, when it can open it there
    /// (a client on the server's machine, or a `path_map` entry); otherwise
    /// offer `/api/models/{id}/archive`.
    pub client_path: Option<String>,
}

fn json_value(v: Value) -> serde_json::Value {
    match v {
        Value::Integer(i) => i.into(),
        Value::Real(f) => serde_json::Number::from_f64(f).map_or(serde_json::Value::Null, Into::into),
        Value::Text(s) => s.into(),
        Value::Null | Value::Blob(_) => serde_json::Value::Null,
    }
}

/// One model's display fields and its images.
#[utoipa::path(get, path = "/api/models/{id}", tag = "library",
    params(("id" = i64, Path, description = "Model id")),
    responses((status = 200, body = ModelDetail), (status = 404, body = crate::error::ErrorBody)))]
pub async fn detail(
    State(lib): State<AppState>,
    me: CurrentUser,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<ModelDetail>, ApiError> {
    let detail = lib
        .run(move |lib| {
            let (summary, images, members) = lib.db.with(|c| {
                Ok::<_, rusqlite::Error>((queries::model_summary(c, id)?, model_files::model_images(c, id)?, model_files::image_members(c, id)?))
            })?;
            let Some(summary) = summary else { return Ok(None) };
            let ids: Vec<u64> = images.iter().map(|&(i, _)| i as u64).collect();
            let digests: std::collections::HashMap<u64, Option<Vec<u8>>> =
                lib.thumbs.digests(&ids)?.into_iter().collect();
            let mut members: std::collections::HashMap<i64, String> = members.into_iter().collect();
            let images = images
                .into_iter()
                .map(|(image_id, _)| ModelImage {
                    id: image_id,
                    thumbnail: digests.get(&(image_id as u64)).map(|d| thumbnail_url(image_id, d.as_deref())),
                    archive_file: members.remove(&image_id),
                })
                .collect();
            // Where the archive lies for the client's computer, to open it there: not for who may not have it.
            let client_path = summary
                .iter()
                .filter(|_| me.user.can_download)
                .find(|(k, _)| k == "archive_path")
                .and_then(|(_, v)| if let Value::Text(p) = v { Some(p.clone()) } else { None })
                .and_then(|p| super::files::client_path(&p, &peer, &headers, &lib.config.path_map));
            let fields = summary.into_iter().filter(|(k, _)| k != "id").map(|(k, v)| (k, json_value(v))).collect();
            Ok(Some(ModelDetail { id, fields, images, client_path }))
        })
        .await?;
    detail.map(Json).ok_or_else(|| ApiError::not_found(format!("no model {id}")))
}
