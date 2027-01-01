//! Export the table's models as CSV or JSON: the models of a selection (by id) or of a
//! query (filter, search, sort), with the columns asked for. The file is streamed, a
//! batch of rows at a time. It only reads (`announce_changes` lists it).

use axum::Json;
use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::Value;
use utoipa::ToSchema;

use super::models::{MAX_ROWS, ModelQuery, Row, table_rows};
use crate::auth::CurrentUser;
use crate::{ApiError, AppState};

/// The columns an export can have: the table row's fields.
pub const COLUMNS: [&str; 36] = [
    "id",
    "title",
    "creator",
    "source",
    "sculptor",
    "collection",
    "subcollection",
    "category",
    "release",
    "release_year",
    "release_month",
    "sequence",
    "tags",
    "scales",
    "presupports",
    "warning",
    "warning_importance",
    "archive_path",
    "archive_folder",
    "library",
    "library_id",
    "rel_path",
    "archive_size",
    "compression_rate",
    "archive_hash",
    "images",
    "is_missing",
    "created_at",
    "updated_at",
    "to_print",
    "needs_check",
    "printed_count",
    "last_printed",
    "rating",
    "url",
    "description",
];

/// Without columns asked for: these.
const DEFAULT_COLUMNS: [&str; 9] = ["title", "creator", "sculptor", "collection", "category", "release", "tags", "archive_path", "archive_size"];

/// What to export, and how.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportRequest {
    /// The models, in this order (a selection). Without it, those `query` finds.
    #[serde(default)]
    pub ids: Option<Vec<i64>>,
    /// The models to export when `ids` is absent, in its order.
    #[serde(default)]
    pub query: Option<ModelQuery>,
    /// `csv` (UTF-8 with a byte order mark, so spreadsheets read it as such) or `json`
    /// (an array of objects).
    pub format: String,
    /// The fields, in this order: `id`, `title`, `creator`, `source`, `sculptor`,
    /// `collection`, `subcollection`, `category`, `release`, `release_year`,
    /// `release_month`, `sequence`, `tags`, `scales`, `presupports`, `warning`,
    /// `archive_path`, `archive_folder`, `library`, `library_id`, `rel_path`,
    /// `archive_size`, `compression_rate`, `archive_hash`, `images`, `is_missing`,
    /// `created_at`, `updated_at`, `to_print`, `needs_check`, `printed_count`,
    /// `last_printed`, `rating`, `url`, `description`, `warning_importance` (see `warnings`).
    /// Empty: title, creator, sculptor, collection, category, release, tags, archive path and size.
    #[serde(default)]
    pub columns: Vec<String>,
    /// Warnings (the filter tree's codes) `warning_importance` is worked out for, as in
    /// `/api/models/rows`.
    #[serde(default)]
    pub warnings: Vec<String>,
}

/// One CSV field: quoted when it holds a separator, a quote or a line break. Text a
/// spreadsheet would run as a formula (starting with `=`, `+`, `-`, `@`, a tab or a
/// carriage return) gets a leading `'`.
fn csv_field(v: &Value) -> String {
    let text = match v {
        Value::Null => return String::new(),
        Value::String(s) if s.starts_with(['=', '+', '-', '@', '\t', '\r']) => format!("'{s}"),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    if text.contains([',', '"', '\n', '\r']) || text.starts_with(' ') || text.ends_with(' ') {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text
    }
}

/// One CSV line (CRLF ended, as RFC 4180 has it).
fn csv_line<'a>(values: impl IntoIterator<Item = &'a Value>) -> String {
    let mut line = values.into_iter().map(csv_field).collect::<Vec<_>>().join(",");
    line.push_str("\r\n");
    line
}

/// `row`'s `columns`, in their order.
pub fn pick(row: &Row, columns: &[String]) -> Vec<Value> {
    let v = serde_json::to_value(row).unwrap_or(Value::Null);
    columns.iter().map(|c| v.get(c).cloned().unwrap_or(Value::Null)).collect()
}

/// A JSON object of `columns` → `values`.
fn object(columns: &[String], values: Vec<Value>) -> Value {
    Value::Object(columns.iter().cloned().zip(values).collect())
}

/// The models, as a file to download.
#[utoipa::path(post, path = "/api/models/export", tag = "library", request_body = ExportRequest,
    responses(
        (status = 200, description = "The file: `text/csv` or `application/json`", content_type = "application/octet-stream"),
        (status = 400, body = crate::error::ErrorBody)))]
pub async fn export(State(lib): State<AppState>, me: CurrentUser, Json(req): Json<ExportRequest>) -> Result<Response, ApiError> {
    let csv = match req.format.as_str() {
        "csv" => true,
        "json" => false,
        f => return Err(ApiError::bad_request(format!("format {f:?}: csv or json"))),
    };
    let columns: Vec<String> = if req.columns.is_empty() { DEFAULT_COLUMNS.map(String::from).to_vec() } else { req.columns };
    if let Some(c) = columns.iter().find(|c| !COLUMNS.contains(&c.as_str())) {
        return Err(ApiError::bad_request(format!("no column {c:?}")));
    }
    let ids = match (req.ids, req.query) {
        (Some(ids), _) => ids,
        (None, Some(q)) => super::models::ids(State(lib.clone()), me.clone(), Json(q)).await?.0.ids,
        (None, None) => return Err(ApiError::bad_request("give ids or a query")),
    };

    // A batch of rows at a time, written by a blocking task while the client reads.
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, std::io::Error>>(4);
    let head = columns.clone();
    tokio::task::spawn_blocking(move || {
        let send = |text: String| tx.blocking_send(Ok(Bytes::from(text))).is_ok();
        let start = if csv { format!("\u{feff}{}", csv_line(&head.iter().map(|c| Value::String(c.clone())).collect::<Vec<_>>())) } else { "[".into() };
        if !send(start) {
            return;
        }
        let mut first = true;
        for batch in ids.chunks(MAX_ROWS) {
            let rows = match table_rows(&lib, &me, batch, &req.warnings) {
                Ok(rows) => rows,
                Err(e) => {
                    tracing::warn!("export: {}", e.message);
                    let _ = tx.blocking_send(Err(std::io::Error::other(e.message)));
                    return;
                }
            };
            let mut chunk = String::new();
            for row in rows {
                let values = pick(&row, &columns);
                if csv {
                    chunk.push_str(&csv_line(&values));
                } else {
                    chunk.push_str(if first { "\n" } else { ",\n" });
                    chunk.push_str(&object(&columns, values).to_string());
                    first = false;
                }
            }
            if !send(chunk) {
                return; // the client went away
            }
        }
        if !csv {
            send("\n]\n".into());
        }
    });
    let stream = futures_util::stream::unfold(rx, |mut rx| async move { rx.recv().await.map(|chunk| (chunk, rx)) });
    let mut resp = Body::from_stream(stream).into_response();
    let (kind, name) = if csv { ("text/csv; charset=utf-8", "models.csv") } else { ("application/json", "models.json") };
    let headers = resp.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(kind));
    if let Ok(v) = HeaderValue::from_str(&format!("attachment; filename=\"{name}\"")) {
        headers.insert(header::CONTENT_DISPOSITION, v);
    }
    Ok(resp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use stl_core::storage::queries;

    #[test]
    fn quotes_what_needs_it() {
        assert_eq!(csv_field(&json!("Dragon")), "Dragon");
        assert_eq!(csv_field(&json!("Elves, Dwarves")), "\"Elves, Dwarves\"");
        assert_eq!(csv_field(&json!("the \"best\"")), "\"the \"\"best\"\"\"");
        assert_eq!(csv_field(&json!("two\nlines")), "\"two\nlines\"");
        assert_eq!(csv_field(&json!(" padded")), "\" padded\"");
        assert_eq!(csv_field(&json!(null)), "");
        assert_eq!(csv_field(&json!(12.5)), "12.5");
        assert_eq!(csv_field(&json!(true)), "true");
    }

    #[test]
    fn keeps_spreadsheets_from_running_formulas() {
        assert_eq!(csv_field(&json!("=HYPERLINK(\"x\")")), "\"'=HYPERLINK(\"\"x\"\")\"");
        assert_eq!(csv_field(&json!("-orc")), "'-orc");
        assert_eq!(csv_field(&json!("@me")), "'@me");
    }

    #[test]
    fn a_line_ends_in_crlf() {
        assert_eq!(csv_line(&[json!("a"), json!(1), json!(null)]), "a,1,\r\n");
    }

    #[test]
    fn every_column_is_a_row_field() {
        let row = serde_json::to_value(Row::from(queries::PageRow::default())).unwrap();
        for c in COLUMNS {
            assert!(row.get(c).is_some(), "{c}");
        }
    }
}
