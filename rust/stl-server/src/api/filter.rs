//! The browser filter (`FilterSpec`) as JSON, and the filter pane's data.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use stl_core::storage::pool::Pool;
use stl_core::storage::queries::{self, FilterValue, Key};
use utoipa::ToSchema;

use crate::auth::CurrentUser;
use crate::{ApiError, AppState};

/// A selected filter value: text, a lookup id, or a release date.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(untagged)]
pub enum FilterValueDto {
    Id(i64),
    Text(String),
    Date(DateDto),
}

/// A release date: a year, or a month of it.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
pub struct DateDto {
    pub year: i64,
    /// Absent (or null) for the whole year.
    #[serde(default)]
    pub month: Option<i64>,
}

/// Include/exclude values per facet (`creator`, `tag`, `path`, `date`,
/// `sculptor`, …; `folder`: archives directly in a folder, not below it),
/// has-value / no-value groups and an optional id list.
/// Lookup facets take ids, `date` takes `{year, month}`, `warning` takes codes (`presupported`,
/// `no_images`, `nested`, `no_printable`, `low_compression`, `unreadable`, `name_mismatch`,
/// `name_needs`; the text of a warning line also works), the others text.
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(default, deny_unknown_fields)]
pub struct FilterSpecDto {
    pub include: BTreeMap<String, Vec<FilterValueDto>>,
    pub exclude: BTreeMap<String, Vec<FilterValueDto>>,
    pub has_value: Vec<String>,
    pub no_value: Vec<String>,
    pub ids: Option<Vec<i64>>,
}

impl FilterSpecDto {
    /// The filter as the core takes it; unknown facets and values of the wrong type are refused.
    pub fn to_spec(&self) -> Result<queries::FilterSpec, ApiError> {
        let mut spec = queries::FilterSpec::default();
        for (src, dst) in [(&self.include, &mut spec.include), (&self.exclude, &mut spec.exclude)] {
            for (facet, values) in src {
                if !queries::FACETS.contains(&facet.as_str()) && !queries::OTHER_FACETS.contains(&facet.as_str()) {
                    return Err(ApiError::bad_request(format!("unknown facet {facet:?}")));
                }
                if values.is_empty() {
                    continue;
                }
                let vals = values
                    .iter()
                    .map(|v| match v {
                        FilterValueDto::Id(i) => FilterValue::Int(*i),
                        FilterValueDto::Text(s) => FilterValue::Text(s.clone()),
                        FilterValueDto::Date(d) => FilterValue::Date(d.year, d.month),
                    })
                    .collect();
                dst.insert(facet.clone(), vals);
            }
        }
        for (src, dst) in [(&self.has_value, &mut spec.has_value), (&self.no_value, &mut spec.no_value)] {
            for g in src {
                if !queries::GROUPS.contains(&g.as_str()) {
                    return Err(ApiError::bad_request(format!("unknown group {g:?}")));
                }
                dst.insert(g.clone());
            }
        }
        spec.ids = self.ids.clone();
        Ok(spec)
    }
}

/// What the filter tree should show.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct FilterTreeRequest {
    /// The current filter; the counts of each section are scoped by the others.
    #[serde(default)]
    pub filter: Option<FilterSpecDto>,
    /// Sections to fill: `author`, `tags`, `source`, `date`, `sculptor`,
    /// `collection`, `subcollection`, `category`, `release`, `scale`,
    /// `presupports`, `path`.
    #[serde(default)]
    pub show: Vec<String>,
    /// Compute per-value counts.
    #[serde(default = "yes")]
    pub counts: bool,
}

fn yes() -> bool {
    true
}

/// A row of a lookup table.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct NamedId {
    pub id: i64,
    pub name: String,
}

/// A collection with its subcollections.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct CollectionNode {
    pub id: i64,
    pub name: String,
    pub subcollections: Vec<NamedId>,
}

/// Counts per kind, then per value. Kinds: the facet names (`creator`, `tag`,
/// `sculptor`, …; lookup ids as decimal strings), `date_month` (`"2024-03"`,
/// or `"2024"` for a year without months), `date_year` (`"2024"`) and `group`
/// (models with a value, per group name).
pub type Counts = BTreeMap<&'static str, BTreeMap<String, i64>>;

/// The folders of a library folder that hold archives, itself aside, in the order of a walk
/// through them: a folder, the folders in it, then the next. The lists go together, one entry
/// for each folder.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct FolderList {
    /// The library folder, and its root in `/` form.
    pub id: i64,
    pub root: String,
    /// The archives in it, at any depth.
    pub count: i64,
    /// Each folder's name.
    pub names: Vec<String>,
    /// How many of the folders above it are below the root.
    pub depths: Vec<u32>,
    /// The archives in it, at any depth.
    pub counts: Vec<i64>,
}

/// The values models can be filtered by, with their counts.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct FilterTree {
    pub counts: Counts,
    pub scoped_counts: Counts,
    pub creators: Vec<String>,
    pub tags: Vec<String>,
    pub sources: Vec<String>,
    pub dates: Vec<DateDto>,
    pub libraries: Vec<NamedId>,
    pub sculptors: Vec<NamedId>,
    pub collections: Vec<NamedId>,
    pub subcollections: Vec<CollectionNode>,
    pub categories: Vec<NamedId>,
    pub releases: Vec<NamedId>,
    pub scales: Vec<NamedId>,
    pub presupports: Vec<String>,
    pub filetypes: Vec<String>,
    /// The library folders with archives (that match the filter), and the folders in them.
    pub folders: Vec<FolderList>,
    /// Whether the counts are scoped by a filter.
    pub scoped: bool,
}

fn counts(src: HashMap<Key, i64>) -> Counts {
    let mut out = Counts::new();
    for (k, n) in src {
        let (kind, value) = match k {
            Key::Text(facet, s) => (facet, s),
            Key::Int(facet, i) => (facet, i.to_string()),
            Key::Month(y, Some(m)) => ("date_month", format!("{y:04}-{m:02}")),
            Key::Month(y, None) => ("date_month", format!("{y:04}")),
            Key::Year(y) => ("date_year", format!("{y:04}")),
            Key::Group(g) => ("group", g.to_string()),
        };
        out.entry(kind).or_default().insert(value, n);
    }
    out
}

fn named(v: Vec<(String, i64)>) -> Vec<NamedId> {
    v.into_iter().map(|(name, id)| NamedId { id, name }).collect()
}

impl From<queries::FilterTree> for FilterTree {
    fn from(t: queries::FilterTree) -> Self {
        FilterTree {
            counts: counts(t.counts),
            scoped_counts: counts(t.scoped_counts),
            creators: t.creators,
            tags: t.tags,
            sources: t.sources,
            dates: t.dates.into_iter().map(|(year, month)| DateDto { year, month }).collect(),
            libraries: named(t.libraries),
            sculptors: named(t.sculptors),
            collections: named(t.collections),
            subcollections: t
                .sub_by_col
                .into_iter()
                .map(|(name, id, subs)| CollectionNode { id, name, subcollections: named(subs) })
                .collect(),
            categories: named(t.categories),
            releases: named(t.releases),
            scales: named(t.scales),
            presupports: t.presupports,
            filetypes: t.filetypes,
            folders: t
                .folders
                .into_iter()
                .map(|queries::FolderList { id, root, count, names, depths, counts }| FolderList { id, root, count, names, depths, counts })
                .collect(),
            scoped: t.scoped,
        }
    }
}

/// Every value list and count the filter pane shows.
#[utoipa::path(post, path = "/api/filter-tree", tag = "library", request_body = FilterTreeRequest,
    responses((status = 200, body = FilterTree), (status = 400, body = crate::error::ErrorBody)))]
pub async fn tree(State(lib): State<AppState>, me: CurrentUser, Json(req): Json<FilterTreeRequest>) -> Result<Response, ApiError> {
    let spec = req.filter.as_ref().map(FilterSpecDto::to_spec).transpose()?.filter(|s| !s.is_empty());
    for s in &req.show {
        if !queries::SHOW.contains(&s.as_str()) {
            return Err(ApiError::bad_request(format!("unknown section {s:?}")));
        }
    }
    let show = queries::Show(req.show.iter().cloned().collect());
    let Some(spec) = spec else {
        let tree = lib.run(move |lib| Ok(unfiltered_tree(lib, me.db(lib), me.tree_cache(lib), show, req.counts)?)).await?;
        return Ok(Json(&*tree).into_response());
    };
    let tree = lib
        .run(move |lib| {
            // After a change of the library both are to be made: side by side. In a thread of its own,
            // as a worker of the sections must not wait for the one that holds the kept tree.
            let (tree, whole) = std::thread::scope(|threads| {
                let whole = req.counts.then(|| threads.spawn(|| unfiltered_tree(lib, me.db(lib), me.tree_cache(lib), show.clone(), true)));
                (queries::scoped_tree(me.db(lib), &spec, &show, req.counts), whole.map(|t| t.join().expect("no panic")))
            });
            let mut tree = FilterTree::from(tree?);
            if let Some(whole) = whole {
                tree.counts = whole?.counts.clone();
            }
            Ok(tree)
        })
        .await?;
    Ok(Json(tree).into_response())
}

/// The unfiltered tree, kept until the library changes: it reads most of the
/// database, which on a hard disk takes seconds after the server starts.
#[derive(Default)]
pub struct TreeCache(std::sync::Mutex<Option<CachedTree>>);

struct CachedTree {
    generation: u64,
    show: BTreeSet<String>,
    counts: bool,
    tree: Arc<FilterTree>,
}

/// The tree of what `db` sees, from its `cache`, computed when missing or stale. Held while computing,
/// so a request arriving meanwhile (the start-up warm-up and the first page) waits
/// for it instead of reading the disk a second time.
fn unfiltered_tree(lib: &crate::Library, db: &Pool, cache: &TreeCache, show: queries::Show, counts: bool) -> rusqlite::Result<Arc<FilterTree>> {
    let mut slot = cache.0.lock().unwrap_or_else(|e| e.into_inner());
    let generation = lib.generation.load(std::sync::atomic::Ordering::SeqCst);
    let key: BTreeSet<String> = show.0.iter().cloned().collect();
    if let Some(c) = slot.as_ref().filter(|c| c.generation == generation && c.show == key && c.counts == counts) {
        return Ok(Arc::clone(&c.tree));
    }
    let tree: Arc<FilterTree> = Arc::new(queries::filter_tree(db, &show, counts)?.into());
    // Computed from what the database held at `generation` (a change since makes it stale).
    *slot = Some(CachedTree { generation, show: key, counts, tree: Arc::clone(&tree) });
    Ok(tree)
}

/// Fill [`TreeCache`] with what the web client's filter pane asks for first.
pub fn warm_tree(lib: &crate::Library) {
    let show = queries::Show(queries::SHOW.iter().map(|s| s.to_string()).collect());
    if let Err(e) = unfiltered_tree(lib, &lib.db, &lib.tree_cache, show, true) {
        tracing::warn!("filter pane warm-up: {e}");
    }
}
