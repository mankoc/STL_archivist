# StlArchivist API

Generated from `web/openapi.json` by `tools/api_doc.py`; the
running server serves the same document at `GET /api/openapi.json`. Do not edit by hand:
run `npm run gen:api` (in `web/`) and then `python tools/api_doc.py` after changing routes.

## Conventions

- Every route except `/api/auth/status`, `/api/auth/setup`, `/api/auth/login`, `/api/auth/local` and this document needs a session: `Authorization: Bearer <token>` or the `stl_session` cookie set at sign-in.
- Requests and responses are JSON. Request bodies refuse unknown fields (422).
- **Roles:** every signed-in user may read (viewer). Routes marked *editors* need the
  editor role, *administrators* the admin role; otherwise the answer is 403.
- **Errors** answer with an [ErrorBody](#errorbody) (`{"error": "…"}`) and a status:
  400 invalid request, 401 not signed in, 403 role too low, 404 not found, 409 conflict,
  422 a body that does not parse.
- Long work (crawls, maintenance, backups, AI batches) runs as a [job](#jobs-and-events):
  `POST /api/jobs` answers 202 with the job; follow it on `GET /api/events` (WebSocket)
  or `GET /api/jobs/{id}`.
- Writes that change the library are announced on `/api/events` as `library_changed`.

## Endpoints (127)

- [Sign-in and sessions](#sign-in-and-sessions) (7)
- [Users and preferences](#users-and-preferences) (9)
- [System](#system) (1)
- [Browsing the library](#browsing-the-library) (14)
- [Editing models](#editing-models) (21)
- [Lookups (sculptors, collections, tags…)](#lookups-sculptors-collections-tags) (13)
- [Thumbnails and images](#thumbnails-and-images) (3)
- [Files and folders](#files-and-folders) (3)
- [Libraries and their folders](#libraries-and-their-folders) (10)
- [Jobs and events](#jobs-and-events) (8)
- [Maintenance](#maintenance) (6)
- [Backups](#backups) (4)
- [Search](#search) (1)
- [Statistics](#statistics) (2)
- [Library settings](#library-settings) (2)
- [AI tagger](#ai-tagger) (6)
- [Compute workers](#compute-workers) (5)
- [Optional components](#optional-components) (1)
- [Sync](#sync) (11)
- [Types](#types)

### Sign-in and sessions

| Endpoint | Description | Request | Response | Errors |
|---|---|---|---|---|
| `GET /api/auth/local` | The desktop app's local library: trade the one-time secret it started the server with for a session of the local administrator (`local`, made on first use), then go to the web client. Only once per server start, from this machine (a loopback address, no proxy, a loopback `Host`), and only when the server was started with a secret. | query `secret`: string |  | 303, 403 |
| `POST /api/auth/login` | Sign in. After five failures from one address, a name is locked out there for 15 minutes; past five failures from anywhere, its sign-ins are spaced out (up to a few seconds apart), except from addresses where it signed in before. | body: [Credentials](#credentials) | 200 [Session](#session) | 401, 429 |
| `POST /api/auth/logout` | End this session. |  | 204 |  |
| `POST /api/auth/logout-others` | Sign out everywhere else: your sessions in other browsers and desktop apps end; this one stays. Compute workers' sessions stay too (`DELETE /api/workers/tokens/{id}` ends them; a password change ends them all). |  | 200 [SessionsEnded](#sessionsended) |  |
| `PUT /api/auth/password` | Change your own password. Ends your other sessions (compute workers' too); this one stays. | body: [PasswordChange](#passwordchange) | 204 | 400, 429 |
| `POST /api/auth/setup` | Create the first administrator and sign in. Only while no user exists, and only from the server's own machine (not through a proxy), at a loopback address (`localhost`, `127.0.0.1`, `[::1]`): a page of another site whose name resolves to this machine (DNS rebinding) is refused. | body: [Credentials](#credentials) | 200 [Session](#session) | 403, 409 |
| `GET /api/auth/status` | Whether setup is needed and who is signed in. Needs no session. |  | 200 [AuthStatus](#authstatus) |  |

### Users and preferences

| Endpoint | Description | Request | Response | Errors |
|---|---|---|---|---|
| `GET /api/me/settings` | Your own settings: key → any JSON value. |  | 200 map of  |  |
| `PUT /api/me/settings/{key}` | Store one of your settings (the body is its JSON value, at most 64 KB). Each user keeps at most 200 settings, of 2 MB in all. | path `key`: string<br>body:  | 204 | 400 |
| `DELETE /api/me/settings/{key}` | Remove one of your settings. | path `key`: string | 204 |  |
| `GET /api/users` | Every user, by name. |  | 200 [UserRow](#userrow)[] | 403 |
| `POST /api/users` | Create a user. | body: [NewUser](#newuser) | 201 [User](#user) | 409 |
| `PATCH /api/users/{id}` | Change a user's role, enabled state or password. The last enabled administrator cannot be demoted or disabled. | path `id`: integer<br>body: [UserChange](#userchange) | 200 [User](#user) | 404, 409 |
| `DELETE /api/users/{id}` | Delete a user (not the last enabled administrator). | path `id`: integer | 204 | 404, 409 |
| `PUT /api/users/{id}/access` | Limit a viewer or editor to part of the library: the models this filter and search find, as the library is at each request. They see nothing of the others, editors change only what they see, and neither starts jobs or changes what models share. The `sort` is ignored. | path `id`: integer<br>body: [ModelQuery](#modelquery) | 200 [User](#user) | 400, 404 |
| `DELETE /api/users/{id}/access` | Give a user the whole library again. | path `id`: integer | 200 [User](#user) | 404 |

### System

| Endpoint | Description | Request | Response | Errors |
|---|---|---|---|---|
| `GET /api/system/info` | Name, version and library size. |  | 200 [ServerInfo](#serverinfo) |  |

### Browsing the library

| Endpoint | Description | Request | Response | Errors |
|---|---|---|---|---|
| `POST /api/filter-tree` | Every value list and count the filter pane shows. | body: [FilterTreeRequest](#filtertreerequest) | 200 [FilterTree](#filtertree) | 400 |
| `GET /api/folders` | The folders holding catalogued archives (forward slashes), sorted. |  | 200 string[] |  |
| `POST /api/models/export` | The models, as a file to download. | body: [ExportRequest](#exportrequest) | 200 `application/octet-stream` | 400 |
| `POST /api/models/ids` | The ids of the models matching the query, in display order. | body: [ModelQuery](#modelquery) | 200 [IdList](#idlist) | 400 |
| `POST /api/models/presupported-files` | The presupported `.stl` files of the models that have the presupport warning, for `remove_files_from_archives`. Left out: models without the warning or whose archive is missing, and files marked as not presupported. | body: [IdsRequest](#idsrequest) | 200 [PresupportedArchive](#presupportedarchive)[] | 400 |
| `POST /api/models/rows` | Rows for `ids`, in that order; unknown ids are skipped. | body: [RowsRequest](#rowsrequest) | 200 [Rows](#rows) | 400 |
| `GET /api/models/{id}` | One model's display fields and its images. | path `id`: integer | 200 [ModelDetail](#modeldetail) | 404 |
| `GET /api/models/{id}/archive-files` | Every file inside the model's archive (name, size, CRC-32), as the last crawl or rescan read the archive's catalog; empty until then. | path `id`: integer | 200 [ArchiveFile](#archivefile)[] |  |
| `GET /api/models/{id}/files` | The printable files the crawl stored for a model, by name. | path `id`: integer | 200 [StlFile](#stlfile)[] |  |
| `POST /api/models/{id}/view` | Model files of the archive, loaded for the viewer in one pass over the archive: a bundle (`stl_core::view::encode_bundle`) of each file's scene (models, supports, build plates) in MeshPeek's wire format (`meshpeek_core::wire`), or why it has none. A file is at most 1 GB, the files together too; the server loads two requests at a time. | path `id`: integer<br>body: [ViewRequest](#viewrequest) | 200 `application/octet-stream` | 400, 404, 413, 422 |
| `GET /api/models/{id}/viewable` | The model files in the archive the viewer can show (STL, OBJ, PLY, 3MF, Lychee and CHITUBOX files), from the archive's catalog read now, by name. | path `id`: integer | 200 [ViewableFile](#viewablefile)[] | 404, 422 |
| `GET /api/models/{id}/warnings` | Which archive members trigger each of the model's stored warnings, from the catalog the last crawl or rescan stored (the archive itself only for a model without one). | path `id`: integer | 200 [WarningDetails](#warningdetails) | 404 |
| `POST /api/views/folder` | Thumbnail cells for the archives in a folder (and its subfolders), by path. | body: [FolderRequest](#folderrequest) | 200 [Cell](#cell)[] |  |
| `POST /api/views/grid` | Thumbnail cells for models, in the order asked. | body: [GridRequest](#gridrequest) | 200 [Cell](#cell)[] | 400 |

### Editing models

| Endpoint | Description | Request | Response | Errors |
|---|---|---|---|---|
| `GET /api/editor/choices` | Completion lists: `titles`, `creators`, `sources`, `dates`, `tags`, `releases`, `sculptors`, `collections`, `subcollections`, `categories`, `scales`. |  | 200 object |  |
| `GET /api/editor/subcollections` | The subcollection names of one collection. | query `collection`: string | 200 string[] |  |
| `DELETE /api/images/{id}` | Remove one image and its thumbnail. | path `id`: integer | 204 | 404 |
| `PATCH /api/models/cells` | Apply browser-table cell edits in one transaction, in order. Tags are lowercased and de-duplicated; a subcollection belongs to its collection. | body: [CellEdits](#celledits) | 200 [Changed](#changed) | 400, 403 |
| `POST /api/models/check` | Mark models checked, or to be checked again: the mark a crawl puts on the models it adds (not on those taken from a sidecar). Editing a model leaves it. | body: [CheckRequest](#checkrequest) | 200 [Changed](#changed) | 403 |
| `POST /api/models/clear-warnings` | Clear the warnings of models (false positives); a rescan detects them again. | body: [IdsRequest](#idsrequest) | 200 [Changed](#changed) | 403 |
| `POST /api/models/delete` | Remove models from the library (their images and thumbnails too). The archive files are not touched. Their records are first written to a restore package. | body: [IdsRequest](#idsrequest) | 200 [RemovedModels](#removedmodels) | 403 |
| `POST /api/models/mass-edit` | Apply the mass editor's changes to the listed models in one transaction. | body: [MassEdit](#massedit) | 200 [MassResult](#massresult) | 400 |
| `POST /api/models/parse-paths` | What a path pattern extracts from each model's archive path (the mass editor's "Show parsed values"); nothing is saved. | body: [ParseRequest](#parserequest) | 200 [Parsed](#parsed)[] |  |
| `POST /api/models/pattern` | The path pattern the models' archives share, for Mass edit to start from. | body: [IdsRequest](#idsrequest) | 200 [SharedPattern](#sharedpattern) | 400 |
| `POST /api/models/print` | The print queue, the prints made and the rating of models. They describe how the library is used, not the archives: no sidecar carries them, and `updated_at` stays. | body: [PrintRequest](#printrequest) | 200 [PrintChanged](#printchanged) | 400, 403 |
| `GET /api/models/{id}/editor` | A model as the editor shows it. | path `id`: integer | 200 [EditorModel](#editormodel) | 404 |
| `PUT /api/models/{id}/editor` | Save the editor's form for one model. | path `id`: integer<br>body: [EditorSave](#editorsave) | 204 | 400, 404 |
| `POST /api/models/{id}/images` | Add images to a model (multipart form, one file per part). Each becomes a thumbnail (resized to the library's thumbnail size, or its view capture size with `view`); the original is not kept. | path `id`: integer<br>query `view`?: boolean<br>body: `multipart/form-data` | 200 [AddedImages](#addedimages) | 404, 413 |
| `PUT /api/models/{id}/images/order` | Reorder a model's images (and so choose its cover, the first). | path `id`: integer<br>body: [ImageOrder](#imageorder) | 204 | 403, 404 |
| `POST /api/models/{id}/images/web` | Fetch pictures from the web and add them to a model, as uploads are. Addresses that cannot be fetched or read as pictures are listed in `failed`. | path `id`: integer<br>body: [WebImages](#webimages) | 200 [AddedImages](#addedimages) | 400, 403, 404 |
| `POST /api/models/{id}/not-presupported` | Mark files of a model's archive as false positives of the presupport detection, or take the marks away (editors). The model's warning and presupports follow now, and crawls and rescans keep to the marks. | path `id`: integer<br>body: [NotPresupported](#notpresupported) | 204 | 400, 403, 404 |
| `POST /api/sort/preview` | Where the archives would go (nothing is moved). A destination folder with a path pattern of its own names its files; the others keep the pattern given once the archives are there. | body: [SortRequest](#sortrequest) | 200 [SortRow](#sortrow)[] | 403 |
| `POST /api/sort/rename-preview` | The names the archives would get from the path patterns of their folders, each staying in its folder (nothing is renamed). Rows that are not renamed say why in `to`. | body: [RenameRequest](#renamerequest) | 200 [SortRow](#sortrow)[] | 403 |
| `POST /api/web-page` | Read a model's web page (fetched, or the source given) for its title, creator, description, tags and pictures. Nothing is stored. Editors only. | body: [WebPageRequest](#webpagerequest) | 200 [WebPage](#webpage) | 400, 403 |
| `POST /api/web-page/preview` | A small JPEG of a picture on the web, for choosing which to add: the page shows only pictures of its own server (its content security policy). | body: [WebPicture](#webpicture) | 200 `image/jpeg` | 400, 403 |

### Lookups (sculptors, collections, tags…)

| Endpoint | Description | Request | Response | Errors |
|---|---|---|---|---|
| `GET /api/authors` | Every creator name with its model count. |  | 200 [Author](#author)[] |  |
| `POST /api/authors` | Rename, merge or delete a creator name across all models. | body: [AuthorChange](#authorchange) | 204 | 400 |
| `GET /api/authors/profile` | A creator's profile (404 when there is none). | query `name`: string | 200 [Profile](#profile) | 404 |
| `PUT /api/authors/profile` | Create or update a creator's profile; blank values are stored as null. | query `name`: string<br>body: [Profile](#profile) | 204 |  |
| `GET /api/lookups/{kind}` | Every row of a lookup table by name (subcollections by collection, then name). | path `kind`: string | 200 [LookupRow](#lookuprow)[] | 404 |
| `POST /api/lookups/{kind}` | Add a row. 409 when the name exists (within the collection, for a subcollection) or the parent collection does not. | path `kind`: string<br>body: [NewLookup](#newlookup) | 201 | 409 |
| `POST /api/lookups/{kind}/merge` | Merge two rows: models of `remove` get `keep`, then `remove` is deleted. | path `kind`: string<br>body: [Merge](#merge) | 204 | 404 |
| `GET /api/lookups/{kind}/similar` | Pairs of near-duplicate names of a lookup, or of the creators (kind `creator`), to merge. Subcollections are compared within their collection. | path `kind`: string<br>query `method`?: string \| null<br>query `threshold`?: integer \| null | 200 [SimilarNames](#similarnames) | 400, 404 |
| `DELETE /api/lookups/{kind}/unused` | Delete the rows of a lookup kind that no model uses (their `models` is 0 in the list); a collection takes its subcollections. How many were deleted. | path `kind`: string | 200 [Count](#count) | 404 |
| `GET /api/lookups/{kind}/{id}` | What deleting a row would affect. | path `kind`: string<br>path `id`: integer | 200 [DeleteInfo](#deleteinfo) | 404 |
| `PATCH /api/lookups/{kind}/{id}` | Rename a row; 409 when the new name is taken. | path `kind`: string<br>path `id`: integer<br>body: [Rename](#rename) | 204 | 404, 409 |
| `DELETE /api/lookups/{kind}/{id}` | Delete a row. Models lose the value; a collection takes its subcollections. | path `kind`: string<br>path `id`: integer | 204 | 404 |
| `POST /api/tags/merge` | Merge tags into one (Tag editor → Merge). | body: [TagMerge](#tagmerge) | 204 |  |

### Thumbnails and images

| Endpoint | Description | Request | Response | Errors |
|---|---|---|---|---|
| `GET /api/images/{id}/original` | An image at full size: the original the thumbnail was made from, read from the archive (or from the file beside it, in the model's library folder). 404 when it cannot be had (an image added by hand, a moved archive, one larger than a crawl reads): show the thumbnail instead. | path `id`: integer | 200 `image/jpeg` | 404 |
| `GET /api/images/{id}/thumbnail` | An image's thumbnail: a redirect to its content address. | path `id`: integer | 200 `image/jpeg` | 308, 404 |
| `GET /api/thumb/{digest}` | A thumbnail by content address. | path `digest`: string | 200 `image/jpeg` | 404 |

### Files and folders

| Endpoint | Description | Request | Response | Errors |
|---|---|---|---|---|
| `GET /api/files/browse` | List a folder on the server (editor role): subfolders and archives. | query `path`?: string | 200 [Listing](#listing) | 403, 404 |
| `POST /api/files/folder` | Create a folder inside `parent` (editor role, inside the library's roots unless an administrator), for a target such as *Sort files*' folder. | body: [NewFolder](#newfolder) | 200 [CreatedFolder](#createdfolder) | 400, 403, 404, 409 |
| `GET /api/models/{id}/archive` | Download a model's archive file. `Range` and conditional requests are answered, so an interrupted download can resume. | path `id`: integer | 200 `application/octet-stream`<br>206 `application/octet-stream` | 304, 403, 404, 416 |

### Libraries and their folders

| Endpoint | Description | Request | Response | Errors |
|---|---|---|---|---|
| `GET /api/libraries` | Every library with its folders, by name. |  | 200 [LibraryInfo](#libraryinfo)[] |  |
| `POST /api/libraries` | Add a folder (editors, inside their roots) to a library, or as a new library: 201, or 200 with the folder already there (in that library). Records of folders around it below the folder move into it. | body: [NewLibrary](#newlibrary) | 200 [LibraryInfo](#libraryinfo)<br>201 [LibraryInfo](#libraryinfo) | 400, 403, 404 |
| `PATCH /api/libraries/folders/{id}` | Set a library folder's pattern, monitor it, exclude a folder below its root from crawls (deleting its records) or include it again, or move it with its records to another library or a new one (editors). A library left without folders goes. | path `id`: integer<br>body: [FolderChange](#folderchange) | 200 [LibraryFolder](#libraryfolder) | 400, 404 |
| `GET /api/libraries/folders/{id}/folders` | Every folder of a library folder that holds archives, with its own pattern (Settings → Patterns). | path `id`: integer | 200 [FolderPatternRow](#folderpatternrow)[] | 404 |
| `POST /api/libraries/folders/{id}/models` | The models that read their archives with these folders' pattern (*Set pattern* → *Save and apply*, which opens Mass edit on them), folder by folder. | path `id`: integer<br>body: [PatternScope](#patternscope) | 200 [ModelIds](#modelids) | 400, 404 |
| `POST /api/libraries/folders/{id}/remove` | Remove one folder of a library (editors): its records go to the folder around it, or are deleted with their images when there is none. A library left without folders goes too. Files are not touched. | path `id`: integer | 200 [LibraryRemoved](#libraryremoved) | 404 |
| `GET /api/libraries/name-check` | How many archives' names are not the ones their folders' path patterns give, with the stored patterns or with one being typed (editors). Nothing is changed. | query `folder`?: string \| null<br>query `pattern`?: string<br>query `below`?: boolean | 200 [NameCheck](#namecheck) | 403, 404 |
| `GET /api/libraries/pattern-sample` | What a crawl with this pattern would read from a few archives directly in the folder, picked at random (editors). Nothing is changed. | query `folder`: string<br>query `pattern`: string | 200 [PatternSample](#patternsample)[] | 403 |
| `PATCH /api/libraries/{id}` | Rename a library (editors). A name another library has gets a number. | path `id`: integer<br>body: [LibraryChange](#librarychange) | 200 [LibraryInfo](#libraryinfo) | 400, 404 |
| `POST /api/libraries/{id}/remove` | Remove a library with all its folders (editors): their records go to a folder of another library around them, or are deleted with their images. Files are not touched. | path `id`: integer | 200 [LibraryRemoved](#libraryremoved) | 404 |

### Jobs and events

| Endpoint | Description | Request | Response | Errors |
|---|---|---|---|---|
| `GET /api/events` | The event stream: `ServerEvent` JSON text frames (job progress and logs, library changes; for a user limited to part of the library, no jobs). Authenticates like any route (the session cookie works for browsers, which cannot set headers on a WebSocket); a handshake whose `Origin` is not this server's is refused. |  | 101 [ServerEvent](#serverevent) | 403 |
| `GET /api/jobs` | Queued, running and recently finished jobs, oldest first (none for a user limited to part of the library: they can name any archive). |  | 200 [JobInfo](#jobinfo)[] |  |
| `POST /api/jobs` | Queue a job. Jobs run in order, up to three at once when they touch different parts of the library. Needs the editor role (compacting the database, backups, imports and syncs: admin). | body: [JobRequest](#jobrequest) | 202 [JobInfo](#jobinfo) | 403 |
| `DELETE /api/jobs` | Remove the finished jobs from the list, except those holding a result (duplicate searches, record lists, AI suggestions): pages read theirs from the job. Needs the editor role. |  | 200 [Count](#count) | 403 |
| `GET /api/jobs/{id}` | One job with its log. | path `id`: integer | 200 [JobDetail](#jobdetail) | 404 |
| `DELETE /api/jobs/{id}` | Cancel a job: a queued one at once, a running one at its next checkpoint (what it finished so far stays). 409 when it has already finished. | path `id`: integer | 202 | 404, 409 |
| `POST /api/jobs/{id}/pause` | Pause a job: a running one waits at its next checkpoint, a queued one is passed over, until it is resumed. 409 when it has already finished. | path `id`: integer | 202 | 404, 409 |
| `POST /api/jobs/{id}/resume` | Resume a paused job. 409 when it has already finished. | path `id`: integer | 202 | 404, 409 |

### Maintenance

| Endpoint | Description | Request | Response | Errors |
|---|---|---|---|---|
| `POST /api/maintenance/merge-moved` | Merge each missing record into the record found at its new location: the metadata of the missing one moves there (Merge Moved). | body: [MergeMoved](#mergemoved) | 200 [Merged](#merged) | 403 |
| `POST /api/maintenance/remove` | Remove records from the library and prune lookups left unused (Remove Selected / All Missing). The archive files are not touched. | body: [RemoveRecords](#removerecords) | 200 [Removed](#removed) | 403 |
| `POST /api/maintenance/remove-missing` | Remove the records of every missing archive (editors), as *Remove* does for a selection: archives gone from monitored folders are marked missing, and this clears them out. The archive files are not touched. |  | 200 [Removed](#removed) | 403 |
| `GET /api/maintenance/removed` | The restore packages kept (newest first). Packages older than 30 days are deleted. |  | 200 [RemovedPackage](#removedpackage)[] | 403 |
| `DELETE /api/maintenance/removed/{id}` | Delete a restore package (its records can no longer be restored). | path `id`: string | 204 | 403, 404 |
| `POST /api/maintenance/removed/{id}/restore` | Put a package's records back: their fields, tags, images and file lists, as new models. | path `id`: string | 200 [RestoredModels](#restoredmodels) | 403, 404 |

### Backups

| Endpoint | Description | Request | Response | Errors |
|---|---|---|---|---|
| `GET /api/backups` | The backups on the server, newest first. |  | 200 [BackupFile](#backupfile)[] | 403 |
| `POST /api/backups/upload` | Upload a library package: the body is a backup `.7z` (from this server, another one or the desktop app). It joins the backups list (`…_upload.7z`), ready to import. | body: `application/octet-stream` | 201 [BackupFile](#backupfile) | 400, 403 |
| `GET /api/backups/{name}` | Download a backup. | path `name`: string | 200 `application/x-7z-compressed` | 404 |
| `DELETE /api/backups/{name}` | Delete a backup. | path `name`: string | 204 | 404 |

### Search

| Endpoint | Description | Request | Response | Errors |
|---|---|---|---|---|
| `POST /api/search/image` | Search with an image (multipart, one file). | query `method`?: string \| null<br>query `max_distance`?: integer \| null<br>query `threshold`?: number \| null<br>body: `multipart/form-data` | 200 [SearchResult](#searchresult) | 400, 413 |

### Statistics

| Endpoint | Description | Request | Response | Errors |
|---|---|---|---|---|
| `GET /api/stats/column` | How the models spread over one column's values, most frequent first. | query `key`: string<br>query `top`?: integer \| null | 200 [ColumnStats](#columnstats) | 400 |
| `GET /api/stats/library` | Counts, sums and rankings for the Statistics view. |  | 200 [LibraryStats](#librarystats) |  |

### Library settings

| Endpoint | Description | Request | Response | Errors |
|---|---|---|---|---|
| `GET /api/settings/library` | The library settings, with their revision as the `ETag`. |  | 200 [Settings](#settings) |  |
| `PATCH /api/settings/library` | Change some library settings (administrators): the fields given, checked together with the others; the rest of the file stays. With `If-Match` (the `ETag` they were read with), refused once the settings changed meanwhile. | header `If-Match`?: string \| null<br>body: [SettingsPatch](#settingspatch) | 200 [Settings](#settings) | 400, 403, 409, 412 |

### AI tagger

| Endpoint | Description | Request | Response | Errors |
|---|---|---|---|---|
| `POST /api/ai/commit/{id}` | Save a reviewed suggestion to a model. | path `id`: integer<br>body: [AiCommit](#aicommit) | 200 [AiSaved](#aisaved) | 404 |
| `GET /api/ai/openai` | The AI tagger's OpenAI-compatible endpoint. |  | 200 [OpenAiEndpointState](#openaiendpointstate) |  |
| `PUT /api/ai/openai` | Set the OpenAI-compatible endpoint's address and key (administrators). Both are kept in `server.db`, so the key only goes to the address set here: an address on another server (scheme, host or port) without a new key removes the stored one. | body: [OpenAiEndpoint](#openaiendpoint) | 200 [OpenAiEndpointState](#openaiendpointstate) | 400, 403 |
| `GET /api/ai/openrouter` | Whether the AI tagger has an OpenRouter API key. |  | 200 [OpenRouterKeyState](#openrouterkeystate) |  |
| `PUT /api/ai/openrouter` | Set or remove the OpenRouter API key (administrators). Kept in `server.db`. | body: [OpenRouterKey](#openrouterkey) | 200 [OpenRouterKeyState](#openrouterkeystate) | 400, 403 |
| `GET /api/ai/status` | Whether the AI tagger can run, and with what. |  | 200 [AiStatus](#aistatus) |  |

### Compute workers

| Endpoint | Description | Request | Response | Errors |
|---|---|---|---|---|
| `GET /api/workers` | The compute mode and the connected workers. |  | 200 [WorkersStatus](#workersstatus) |  |
| `GET /api/workers/connect` | A compute worker's connection (editors): a WebSocket of JSON frames, the worker's `hello` first (see `crate::workers::ToServer` / `ToWorker`). The token comes only from `Authorization: Bearer`, never the cookie; a handshake whose `Origin` is not this server's is refused. |  | 101 | 403 |
| `POST /api/workers/token` | A compute worker's token (editors): the web client asks for one and hands it to the desktop app, which starts the worker with it. |  | 200 [WorkerToken](#workertoken) | 403 |
| `GET /api/workers/tokens` | The live compute worker sessions (editors: their own; administrators: everyone's). |  | 200 [WorkerSession](#workersession)[] | 403 |
| `DELETE /api/workers/tokens/{id}` | End a compute worker session (editors: their own; administrators: anyone's). A worker connected with it is disconnected within a minute. | path `id`: string | 204 | 403, 404 |

### Optional components

| Endpoint | Description | Request | Response | Errors |
|---|---|---|---|---|
| `GET /api/components` | The downloadable components and whether each is installed. |  | 200 [ComponentsInfo](#componentsinfo) | 403 |

### Sync

| Endpoint | Description | Request | Response | Errors |
|---|---|---|---|---|
| `GET /api/sync/blocks` | This server's database fingerprints (`storage::delta`): a pushing server sends only the rows that differ. 409 when the database cannot be fingerprinted. |  | 200 `application/octet-stream` | 403, 409 |
| `POST /api/sync/blocks` | Hand over a pulling server's database fingerprints (the body, as `GET` gives them) for a `sync_export` job; kept for a day. | body: `application/octet-stream` | 200 [HaveId](#haveid) | 400, 403 |
| `POST /api/sync/exists` | Which of `paths` are folders on this server (a pushing server's preview). | body: [Paths](#paths) | 200 boolean[] | 403 |
| `GET /api/sync/remotes` | The remote servers this server syncs with. |  | 200 [RemoteInfo](#remoteinfo)[] | 403 |
| `POST /api/sync/remotes` | Add a remote server: this server signs in there as an administrator (the password is not kept). | body: [NewRemote](#newremote) | 201 [RemoteInfo](#remoteinfo) | 400, 409, 502 |
| `PATCH /api/sync/remotes/{id}` | Rename a remote, set its folder rules, or whether the receiving side backs up first. | path `id`: integer<br>body: [RemoteChange](#remotechange) | 200 [RemoteInfo](#remoteinfo) | 404, 409 |
| `DELETE /api/sync/remotes/{id}` | Forget a remote, and end this server's session there (when it can be reached). | path `id`: integer | 204 | 404 |
| `POST /api/sync/remotes/{id}/login` | Sign in to a remote again (its session expired or was revoked). | path `id`: integer<br>body: [SignIn](#signin) | 200 [RemoteInfo](#remoteinfo) | 404, 502 |
| `GET /api/sync/remotes/{id}/preview` | What a sync with a remote would do: the versions, and where each of the sending side's folders would go on the receiving side. Nothing is sent. | path `id`: integer<br>query `direction`: [Direction](#direction) | 200 [SyncPreview](#syncpreview) | 404, 502 |
| `GET /api/sync/thumbnails` | This server's thumbnail keys (each a length byte and the key): a pushing server leaves those images out. |  | 200 `application/octet-stream` | 403 |
| `POST /api/sync/thumbnails` | Hand over a pulling server's thumbnail keys (the body, as `GET` gives them) for a `sync_export` job; kept for a day. | body: `application/octet-stream` | 200 [HaveId](#haveid) | 400, 403 |

## Types

The request and response bodies named above.

### AddedImages

The images added to a model.

| Field | Type | Description |
|---|---|---|
| `added` | [ImageRef](#imageref)[] |  |
| `failed` | string[] | File names that could not be read as images. |

### AiCommit

Suggestions a user accepted for a model.

| Field | Type | Description |
|---|---|---|
| `fields` | [AiFieldValues](#aifieldvalues) |  |
| `overwrite` (optional) | boolean | Replace values already set (default: fill empty fields only). Tags are merged. |
| `tags` (optional) | string[] |  |

### AiEditorFields

What the model infers for the editor's fields ("AI data"); empty when unknown.

| Field | Type | Description |
|---|---|---|
| `category` | string |  |
| `collection` | string |  |
| `creator` | string |  |
| `date` | string | `YYYY-MM` or `YYYY`. |
| `description` | string |  |
| `model_id` | integer |  |
| `release` | string |  |
| `scales` | string[] | Only scales written in the path, file names or metadata. |
| `sculptor` | string |  |
| `source` | string | The editor's *Type*. |
| `subcollection` | string |  |
| `tags` | string[] |  |
| `title` | string |  |

### AiFieldValues

The metadata fields the tagger fills (`normalize_meta`).

| Field | Type | Description |
|---|---|---|
| `collection` (optional) | string | Only when collections were asked for. |
| `creator` (optional) | string |  |
| `description` (optional) | string |  |
| `scale` (optional) | string |  |
| `sculptor` (optional) | string |  |
| `source` (optional) | string | `patreon`, `kickstarter`, `myminifactory` or empty. |
| `subcollection` (optional) | string |  |
| `title` (optional) | string |  |
| `year` (optional) | integer \| null |  |

### AiIssue

A metadata problem the model found in one model (`ai_check`).

| Field | Type | Description |
|---|---|---|
| `archive_path` | string |  |
| `field` | string | `Title`, `Creator`, `Sculptor`, `Category`, `Collection`, `Subcollection`, `Scale`, `Source`, `Year` or `Description`. |
| `model_id` | integer |  |
| `problem` | string |  |
| `suggestion` | string | What the model proposes instead (empty: nothing). |
| `title` | string |  |
| `value` | string | The catalogued value. |

### AiPattern

A path pattern the model inferred for a folder (`ai_pattern`).

| Field | Type | Description |
|---|---|---|
| `fits` | integer | Sampled archives it reads something from… |
| `folder` | string |  |
| `pattern` | string |  |
| `sampled` | integer | …of this many. |
| `samples` | [PatternSample](#patternsample)[] | What it reads from a few of the sampled archives (paths below the folder). |

### AiSaved

The answer to saving suggestions.

| Field | Type | Description |
|---|---|---|
| `saved` | boolean |  |

### AiStatus

What the AI tagger can use.

| Field | Type | Description |
|---|---|---|
| `available` | boolean |  |
| `detail` | string | Why it is not available, or where it comes from. |
| `model` | string |  |
| `running` | boolean | A started `llama-server` is running (always false with `url`). |

### AiSuggestion

What the model suggests for one model.

| Field | Type | Description |
|---|---|---|
| `archive_path` | string |  |
| `fields` | [AiFieldValues](#aifieldvalues) |  |
| `image_ids` | integer[] | The images sent (their thumbnails), in order. |
| `model_id` | integer |  |
| `tags` | string[] |  |
| `title` | string |  |

### ArchiveFile

One file inside a model's archive.

| Field | Type | Description |
|---|---|---|
| `crc` | string | The member's CRC-32 from the archive's catalog, as 8 hex digits. |
| `name` | string | The member's name in the archive (`/` separators). |
| `not_presupported` | boolean | Someone marked it as a false positive of that (`not-presupported`). |
| `presupported` | boolean | It looks presupported: by its name, its folders or its type, or its supports were found. |
| `size` (optional) | integer \| null | Uncompressed size, when the archive records it. |
| `supports_found` | boolean | The check for supports (`check_supports`) found some in it. |

### ArchiveNames

Files in a model's archive.

| Field | Type | Description |
|---|---|---|
| `id` | integer | The model. |
| `names` | string[] | The files, as `/api/models/{id}/archive-files` lists them. |

### AuthStatus

What a client needs to know before signing in.

| Field | Type | Description |
|---|---|---|
| `setup_required` | boolean | No user exists yet: the first administrator must be created (`POST /api/auth/setup`, from the server's own machine). |
| `user` (optional) | null \| [User](#user) |  |
| `version` | string |  |

### Author

A creator with their number of models.

| Field | Type | Description |
|---|---|---|
| `models` | integer |  |
| `name` | string |  |

### AuthorChange

A change to a creator's name in all of their models.

| Field | Type | Description |
|---|---|---|
| `action` | string | `rename` (`name` → `to`), `merge` (`name` into `to`, keeping `to`'s profile) or `delete` (clear `name` from its models). |
| `name` | string |  |
| `to` (optional) | string \| null |  |

### BTreeMap

Type: map of map of integer

### BackupFile

A backup on the server.

| Field | Type | Description |
|---|---|---|
| `modified` | integer | Unix seconds. |
| `name` | string |  |
| `size` | integer |  |

### Cell

One model as a thumbnail cell.

| Field | Type | Description |
|---|---|---|
| `archive_path` (optional) | string \| null |  |
| `archive_size` (optional) | integer \| null | Image grid only, like the next three. |
| `created_at` (optional) | string \| null | When it was added (`YYYY-MM-DD HH:MM:SS…`, UTC). |
| `creator` (optional) | string \| null |  |
| `id` | integer |  |
| `image_id` (optional) | integer \| null | The first image (for the full-size viewer); image grid only. |
| `images` | integer | How many images the model has. |
| `release_month` (optional) | integer \| null |  |
| `release_year` (optional) | integer \| null |  |
| `thumbnail` (optional) | string \| null | The first thumbnail. |
| `title` (optional) | string \| null |  |

### CellEdit

One value typed into the table.

| Field | Type | Description |
|---|---|---|
| `field` | string | `title`, `creator`, `source`, `date`, `tags`, `sculptor`, `collection`, `subcollection`, `category`, `sequence`, `release`, `scale`, `presupports` or `to_print`. |
| `id` | integer |  |
| `value` (optional) | string \| null | The cell text as typed; empty or null clears the field. |

### CellEdits

Values typed into the table, saved together.

| Field | Type | Description |
|---|---|---|
| `edits` | [CellEdit](#celledit)[] |  |

### Changed

The answer to an edit.

| Field | Type | Description |
|---|---|---|
| `models` | integer | How many of the listed models exist (and were changed). |

### CheckRequest

Models to mark as checked, or to be checked again.

| Field | Type | Description |
|---|---|---|
| `ids` | integer[] |  |
| `needs_check` (optional) | boolean | False: checked (the usual); true: to be checked again. |

### CollectionNode

A collection with its subcollections.

| Field | Type | Description |
|---|---|---|
| `id` | integer |  |
| `name` | string |  |
| `subcollections` | [NamedId](#namedid)[] |  |

### ColumnRow

A value and how many models have it.

| Field | Type | Description |
|---|---|---|
| `count` | integer |  |
| `label` | string |  |

### ColumnStats

How often each value of a column occurs.

| Field | Type | Description |
|---|---|---|
| `rows` | [ColumnRow](#columnrow)[] |  |
| `total` | integer | Models in the library. |

### ComponentStatus

One component as the Maintenance page shows it.

| Field | Type | Description |
|---|---|---|
| `default_variant` (optional) | string \| null | The variant to offer, from the GPUs found. |
| `detail` | string | Where it is, or why it is in that state. |
| `enables` | string |  |
| `id` | string |  |
| `label` | string |  |
| `license` | string |  |
| `license_url` | string |  |
| `sizes` | [VariantSize](#variantsize)[] | Download sizes per variant (`default` for components without variants). |
| `state` | string | `installed`, `missing`, `external` (configured elsewhere, not managed here) or `unavailable` (no download for this platform). |
| `variant` (optional) | string \| null | The installed variant. |
| `variants` | string[] | Its variants here (`cpu`, `cuda`, `directml`); empty when it has none. |

### ComponentsInfo

The components, and what this computer can use.

| Field | Type | Description |
|---|---|---|
| `clip_provider` (optional) | string \| null | The execution provider of the loaded CLIP encoder (`CPU`, `CUDA`, `DirectML`, …); null until it is first used. |
| `components` | [ComponentStatus](#componentstatus)[] |  |
| `data_dir` | string | The data directory the components go into. |
| `free_bytes` (optional) | integer \| null | Free space where the data directory is. |
| `gpus` | string[] | GPU vendors found: `nvidia`, `amd`, `intel` (on Windows only `nvidia` is detected). |
| `platform` (optional) | string \| null | `windows-x64`, `linux-x64`, or null when nothing can be downloaded here. |

### ContentRow

Two archives sharing STL files (name and size).

| Field | Type | Description |
|---|---|---|
| `id_a` | integer |  |
| `id_b` | integer |  |
| `overlap` | integer | Files in both. |
| `path_a` (optional) | string \| null |  |
| `path_b` (optional) | string \| null |  |
| `similarity` | number | `overlap` over the larger list. |
| `size_a` (optional) | integer \| null | Archive size in bytes, when known. |
| `size_b` (optional) | integer \| null |  |
| `title_a` (optional) | string \| null |  |
| `title_b` (optional) | string \| null |  |
| `total_a` | integer |  |
| `total_b` | integer |  |

### Count

A number of rows.

| Field | Type | Description |
|---|---|---|
| `count` | integer |  |

### CreatedFolder

The folder made.

| Field | Type | Description |
|---|---|---|
| `path` | string | The new folder, spelled like the listing's entries. |

### Credentials

A user name and password.

| Field | Type | Description |
|---|---|---|
| `name` | string |  |
| `password` | string |  |

### DateDto

A release date: a year, or a month of it.

| Field | Type | Description |
|---|---|---|
| `month` (optional) | integer \| null | Absent (or null) for the whole year. |
| `year` | integer |  |

### DeleteInfo

What deleting a named value would take with it.

| Field | Type | Description |
|---|---|---|
| `models` | integer | Models that lose the value. |
| `name` | string |  |
| `subcollections` | integer | Subcollections deleted with a collection. |

### Direction

Which way a sync goes: `pull` makes this library a copy of the remote's, `push` makes the remote's a copy of this one.

Type: `"pull"` \| `"push"`

### EditorModel

A model's data as the editor shows it.

| Field | Type | Description |
|---|---|---|
| `archive_path` (optional) | string \| null |  |
| `category` (optional) | string \| null |  |
| `collection` (optional) | string \| null |  |
| `creator` (optional) | string \| null |  |
| `date` | string | `YYYY-MM`, `YYYY` or empty. |
| `description` (optional) | string \| null |  |
| `id` | integer |  |
| `images` | [ImageRef](#imageref)[] |  |
| `presupports` (optional) | string \| null |  |
| `release` (optional) | string \| null |  |
| `scales` | string[] |  |
| `sculptor` (optional) | string \| null |  |
| `sequence` (optional) | integer \| null |  |
| `source` (optional) | string \| null |  |
| `subcollection` (optional) | string \| null |  |
| `tags` | string[] |  |
| `title` (optional) | string \| null |  |
| `to_print` | boolean |  |
| `url` (optional) | string \| null |  |

### EditorSave

The editor's form. Empty strings clear; lookups are created by name.

| Field | Type | Description |
|---|---|---|
| `category` (optional) | string |  |
| `collection` (optional) | string |  |
| `creator` (optional) | string |  |
| `date` (optional) | string | `YYYY-MM`, `YYYY_MM`, `YYYY` or empty. |
| `description` (optional) | string |  |
| `presupports` (optional) | string |  |
| `release` (optional) | string |  |
| `scales` (optional) | string[] |  |
| `sculptor` (optional) | string |  |
| `sequence` (optional) | integer | 0 clears. |
| `source` (optional) | string |  |
| `subcollection` (optional) | string |  |
| `tags` (optional) | string[] |  |
| `title` (optional) | string |  |
| `url` (optional) | string |  |

### Entry

A folder or archive in a listing.

| Field | Type | Description |
|---|---|---|
| `kind` | string | `folder` or `archive`. |
| `name` | string |  |
| `path` | string |  |
| `size` (optional) | integer \| null | Archives only. |

### ErrorBody

The body of every error response.

| Field | Type | Description |
|---|---|---|
| `error` | string |  |

### ExportRequest

What to export, and how.

| Field | Type | Description |
|---|---|---|
| `columns` (optional) | string[] | The fields, in this order: `id`, `title`, `creator`, `source`, `sculptor`, `collection`, `subcollection`, `category`, `release`, `release_year`, `release_month`, `sequence`, `tags`, `scales`, `presupports`, `warning`, `archive_path`, `archive_folder`, `library`, `library_id`, `rel_path`, `archive_size`, `compression_rate`, `archive_hash`, `images`, `is_missing`, `created_at`, `updated_at`, `to_print`, `needs_check`, `printed_count`, `last_printed`, `rating`, `url`, `description`, `warning_importance` (see `warnings`). Empty: title, creator, sculptor, collection, category, release, tags, archive path and size. |
| `format` | string | `csv` (UTF-8 with a byte order mark, so spreadsheets read it as such) or `json` (an array of objects). |
| `ids` (optional) | integer[] \| null | The models, in this order (a selection). Without it, those `query` finds. |
| `query` (optional) | null \| [ModelQuery](#modelquery) |  |
| `warnings` (optional) | string[] | Warnings (the filter tree's codes) `warning_importance` is worked out for, as in `/api/models/rows`. |

### FilterSpecDto

Include/exclude values per facet (`creator`, `tag`, `path`, `date`, `sculptor`, …; `folder`: archives directly in a folder, not below it), has-value / no-value groups and an optional id list. Lookup facets take ids, `date` takes `{year, month}`, `warning` takes codes (`presupported`, `no_images`, `nested`, `no_printable`, `low_compression`, `unreadable`, `name_mismatch`, `name_needs`; the text of a warning line also works), the others text.

| Field | Type | Description |
|---|---|---|
| `exclude` (optional) | map of [FilterValueDto](#filtervaluedto)[] |  |
| `has_value` (optional) | string[] |  |
| `ids` (optional) | integer[] \| null |  |
| `include` (optional) | map of [FilterValueDto](#filtervaluedto)[] |  |
| `no_value` (optional) | string[] |  |

### FilterTree

The values models can be filtered by, with their counts.

| Field | Type | Description |
|---|---|---|
| `categories` | [NamedId](#namedid)[] |  |
| `collections` | [NamedId](#namedid)[] |  |
| `counts` | [BTreeMap](#btreemap) |  |
| `creators` | string[] |  |
| `dates` | [DateDto](#datedto)[] |  |
| `filetypes` | string[] |  |
| `folders` | [FolderList](#folderlist)[] | The library folders with archives (that match the filter), and the folders in them. |
| `libraries` | [NamedId](#namedid)[] |  |
| `presupports` | string[] |  |
| `releases` | [NamedId](#namedid)[] |  |
| `scales` | [NamedId](#namedid)[] |  |
| `scoped` | boolean | Whether the counts are scoped by a filter. |
| `scoped_counts` | [BTreeMap](#btreemap) |  |
| `sculptors` | [NamedId](#namedid)[] |  |
| `sources` | string[] |  |
| `subcollections` | [CollectionNode](#collectionnode)[] |  |
| `tags` | string[] |  |

### FilterTreeRequest

What the filter tree should show.

| Field | Type | Description |
|---|---|---|
| `counts` (optional) | boolean | Compute per-value counts. |
| `filter` (optional) | null \| [FilterSpecDto](#filterspecdto) |  |
| `show` (optional) | string[] | Sections to fill: `author`, `tags`, `source`, `date`, `sculptor`, `collection`, `subcollection`, `category`, `release`, `scale`, `presupports`, `path`. |

### FilterValueDto

A selected filter value: text, a lookup id, or a release date.

One of:

- variant
- variant
- [DateDto](#datedto)

### FindReplace

A replacement in a text field, over many models.

| Field | Type | Description |
|---|---|---|
| `case` (optional) | boolean | Case-sensitive matching. |
| `fields` | string[] | Any of `title`, `creator`, `source`, `url`. |
| `find` | string |  |
| `regex` (optional) | boolean | `find` is a regular expression (Rust fancy-regex); `replace` then takes `\1`, `\g<name>`, `\n` as in Python. |
| `replace` | string |  |

### FolderChange

Changes to a library folder; what is absent stays.

| Field | Type | Description |
|---|---|---|
| `exclude` (optional) | string \| null | A folder below the root (relative, `/` separators) for crawls to skip: its records are deleted (the files stay). |
| `folder_patterns` (optional) | null \| [FolderPatternsChange](#folderpatternschange) |  |
| `include` (optional) | string \| null | An excluded folder to crawl again (its archives come back with the next crawl). |
| `library` (optional) | integer \| null | Move the folder (with its records) to this library. |
| `monitored` (optional) | boolean \| null |  |
| `new_library` (optional) | string \| null | Move the folder (with its records) to a new library with this name. |
| `pattern` (optional) | string \| null | A path pattern; `""` clears it. |
| `subfolder` (optional) | null \| [SubfolderPattern](#subfolderpattern) |  |

### FolderList

The folders of a library folder that hold archives, itself aside, in the order of a walk through them: a folder, the folders in it, then the next. The lists go together, one entry for each folder.

| Field | Type | Description |
|---|---|---|
| `count` | integer | The archives in it, at any depth. |
| `counts` | integer[] | The archives in it, at any depth. |
| `depths` | integer[] | How many of the folders above it are below the root. |
| `id` | integer | The library folder, and its root in `/` form. |
| `names` | string[] | Each folder's name. |
| `root` | string |  |

### FolderPatternRow

A folder below a library folder's root that holds archives.

| Field | Type | Description |
|---|---|---|
| `archives` | integer | Archives directly in it. |
| `folder` | string | Relative to the root (`/` separators). |
| `pattern` (optional) | string \| null | Its own pattern; none: the library folder's. |

### FolderPatternsChange

A path pattern for folders of a library folder.

| Field | Type | Description |
|---|---|---|
| `below` (optional) | boolean | The folders below them that hold archives too. Below the root, they forget theirs and so use the root's. |
| `folders` | string[] | Relative to the library folder's root (`/` separators); `""` is the root. |
| `pattern` | string | Their path pattern; `""` forgets it. |

### FolderRequest

A folder whose models are wanted.

| Field | Type | Description |
|---|---|---|
| `folder` | string | A folder from `/api/folders`. |
| `include_subfolders` (optional) | boolean |  |

### GridRequest

The models whose cards are wanted.

| Field | Type | Description |
|---|---|---|
| `ids` | integer[] | The models, in the order wanted (at most 500). |

### HaveId

The list was kept, under this id.

| Field | Type | Description |
|---|---|---|
| `id` | string | For the `sync_export` job's `have`. |

### IdList

The ids of the models found, in order.

| Field | Type | Description |
|---|---|---|
| `ids` | integer[] |  |

### IdsRequest

The models meant.

| Field | Type | Description |
|---|---|---|
| `ids` | integer[] |  |

### ImageOrder

A new order for a model's images.

| Field | Type | Description |
|---|---|---|
| `ids` | integer[] | The model's image ids in the new order; the first is the cover. Its images not listed follow, as added. |

### ImagePair

Two archives with matching images.

| Field | Type | Description |
|---|---|---|
| `best` | number | The best match: differing bits (`dhash`) or cosine similarity (`clip`). |
| `id_a` | integer |  |
| `id_b` | integer |  |
| `imgs_a` | integer | Images of the model compared. |
| `imgs_b` | integer |  |
| `pairs` | integer | Matching image pairs. |
| `path_a` | string |  |
| `path_b` | string |  |
| `size_a` (optional) | integer \| null |  |
| `size_b` (optional) | integer \| null |  |
| `title_a` | string |  |
| `title_b` | string |  |

### ImageRef

An image of a model.

| Field | Type | Description |
|---|---|---|
| `id` | integer |  |
| `thumbnail` (optional) | string \| null | Where the thumbnail is served; absent when the image has none. |

### ImageResult

Models with alike pictures.

| Field | Type | Description |
|---|---|---|
| `images` | integer | Images compared. |
| `items` | integer | Distinct images (identical ones collapsed). |
| `method` | string | `dhash` or `clip`. |
| `near_pairs` | integer |  |
| `pairs` | [ImagePair](#imagepair)[] |  |
| `shared_skipped` | integer | Distinct images left out as shared by too many models. |
| `truncated` | boolean | More pairs matched than are kept. |

### ImportFolder

One of a package's outermost folders.

| Field | Type | Description |
|---|---|---|
| `case_only` | integer | Found only with another letter case. |
| `found` | integer | Archives found under `new_root`. |
| `inner` | integer | Folders inside it, moved along. |
| `library` | string | The library it is a folder of. |
| `missing` | integer |  |
| `missing_examples` | string[] | Some relative paths not found. |
| `models` | integer | Records in it and the folders inside it. |
| `name` | string |  |
| `new_root` | string | Its root here: the one given, else the old one (kept when nothing maps it). |
| `root` | string | Its root where the package was made. |
| `root_exists` | boolean | `new_root` is a folder on this server. |
| `unchanged` | integer | Not looked up: a sync of only the changes leaves them where this server has them. |
| `uuid` | string |  |

### ImportPreview

A library package checked (and imported) by `import_library`.

| Field | Type | Description |
|---|---|---|
| `applied` | boolean | It replaced this server's library (else it was only checked). |
| `folders` | [ImportFolder](#importfolder)[] | Its outermost folders; the folders inside them move along. |
| `models` | integer | Records in the package. |
| `name` | string | The package (a name in the backups list). |

### JobChanges

The archives behind a job's [`JobCounts`] (at most 10,000 in each list).

| Field | Type | Description |
|---|---|---|
| `deleted` | string[] |  |
| `new` | string[] |  |
| `updated` | string[] |  |

### JobCounts

The records a crawl changed so far.

| Field | Type | Description |
|---|---|---|
| `deleted` | integer |  |
| `new` | integer |  |
| `updated` | integer |  |

### JobDetail

A job with its log and result.

| Field | Type | Description |
|---|---|---|
| `changes` (optional) | null \| [JobChanges](#jobchanges) |  |
| `job` | [JobInfo](#jobinfo) |  |
| `log` | string[] | The job's log, oldest line first (at most the last 2,000 lines). |
| `result` (optional) | null \| [JobResult](#jobresult) |  |

### JobInfo

A job as lists and events show it.

| Field | Type | Description |
|---|---|---|
| `counts` (optional) | null \| [JobCounts](#jobcounts) |  |
| `created_at` | integer |  |
| `done` | integer |  |
| `finished_at` (optional) | integer \| null |  |
| `id` | integer |  |
| `kind` | string |  |
| `message` (optional) | string \| null | The outcome (a summary, or the error). |
| `paused` | boolean | Paused: a running job waits at its next checkpoint, a queued one is passed over, until it is resumed. |
| `phase` (optional) | string \| null |  |
| `request` | [JobRequest](#jobrequest) |  |
| `started_at` (optional) | integer \| null |  |
| `state` | [JobState](#jobstate) |  |
| `total` | integer |  |
| `user` | string | Who submitted it. |

### JobRequest

What to run. Crawl settings not given here come from the library's `settings.json`, as in the desktop app.

One of:

- `kind: "crawl"` — `folder`, `force_rescan`, `in_library`, `keep_missing`, `pattern`, `recurse`: Crawl a folder of archives.
- `kind: "update_folders"` — `folders`: Re-crawl crawled folders (all of them, or `folders`) with their stored patterns, matching archives moved from one folder to another before deleting the records of archives that are gone (Update Folders).
- `kind: "clear_library"` — `confirm`: Delete every record, lookup and thumbnail of the library (Delete Database; administrators). `confirm` must be `"DELETE"`.
- `kind: "verify_archives"`: Check that every archive is still on disk, unchanged in size.
- `kind: "read_file_lists"`: Read the catalog of every archive whose file list or STL list was never read (crawls open only new and changed archives).
- `kind: "reread_links"` — `overwrite`: Read every archive's `.url` and `info.json` again (as a crawl does) into empty fields, or over them with `overwrite`; tags are added.
- `kind: "recompute_dhashes"` — `all`: Compute perceptual hashes from stored thumbnails (all, or only missing / outdated).
- `kind: "prune_images"` — `keep`: Keep at most `keep` images per model (the oldest).
- `kind: "remove_pdf_images"`: Delete the images made from PDFs in archives, then check the images warning again.
- `kind: "render_previews"`: Draw a picture of each model without images from its largest model file.
- `kind: "compact_database"`: `VACUUM` the database and truncate its write-ahead log; drop unused thumbnails and rewrite the thumbnail store without its free pages.
- `kind: "compute_embeddings"` — `all`: Compute CLIP embeddings from stored thumbnails (all, or only images without one).
- `kind: "find_content_duplicates"` — `threshold`: Find Duplicate Archives → STL files: archive pairs whose file lists (name and size) overlap by at least `threshold` (0–1) of the larger list.
- `kind: "find_image_duplicates"` — `max_distance`, `max_models`, `method`, `threshold`: Find Duplicate Archives → Images: archive pairs with matching images.
- `kind: "generate_sidecars"`: Write `METADATA.7z` in every folder holding catalogued archives (needs sidecars enabled in the library settings).
- `kind: "remove_sidecars"`: Delete `METADATA.7z` from every folder holding catalogued archives.
- `kind: "clean_sidecars"`: Tidy the `METADATA.7z` files under the crawled folders: rewrite those listing archives that are gone, delete those whose archives are all gone, and delete leftover `METADATA.7z.tmp` files.
- `kind: "backup"` — `scheduled`: Back up the database, thumbnails and settings to `<data dir>/backups/stlLibrary_backup_<stamp>.7z` (administrators).
- `kind: "import_library"` — `apply`, `backup_first`, `confirm`, `name`, `roots`, `rules`: Import a library package (a backup, from this server or another one) from the backups list (administrators). Lists its folders and checks their archives under `roots` (folder uuid → root here; a folder not given keeps its root when that is a folder here). With `apply` (and `confirm: "REPLACE"`), backs this library up (`…_pre_import.7z`) and replaces it with the package, the folders at their new roots; user accounts stay. `rules` (path starts) map the folders `roots` does not name; `backup_first: false` skips the backup (a sync's choice). A package whose records point outside their folders, or at anything but an archive, is refused.
- `kind: "sync"` — `backup_first`, `confirm`, `direction`, `remote`: Sync with a remote server (administrators; `confirm: "REPLACE"`): `pull` replaces this library with the remote's, `push` the remote's with this one, each folder mapped by the remote's path rules. Only the thumbnails the receiving side lacks travel.
- `kind: "sync_export"` — `blocks`, `have`: Pack this library for a sync that pulls it (administrators; another server asks for it): `backups/…_sync.7z` without the thumbnails in `have` (the receiver's list, `POST /api/sync/thumbnails`), and with only the database's changes when `blocks` (its fingerprints, `POST /api/sync/blocks`) allow.
- `kind: "install_components"` — `components`, `variants`: Download optional components into the data directory (administrators): `ai_runtime`, `ai_model`, `clip_model`, `onnxruntime`, `pdfium`. `variants` picks a variant per component (`ai_runtime`: `cpu`, or `cuda` on Windows; `onnxruntime`: `cpu`, `directml` on Windows, `cuda` on Linux); the others get the default for the GPUs found.
- `kind: "remove_components"` — `components`: Delete downloaded components (administrators).
- `kind: "rescan"` — `ids`: Re-read the models' archives: metadata, presupports, warnings, scales, hash (Rescan).
- `kind: "generate_thumbnails"` — `ids`, `max_thumbnails`: Replace the models' images with ones from their archives, at most `max_thumbnails` each (default: the library setting).
- `kind: "check_supports"` — `ids`: Unpack the `.stl` files of the models' archives and look for print supports in their shape. Files with supports count as presupported from then on, whatever their names.
- `kind: "sort_files"` — `ids`, `missing`, `pattern`, `target_dir`: Move the models' archives into a folder tree under `target_dir` built from `pattern` (Sort Files), fields without a value becoming `missing` (default `_unknown`; `""` leaves them empty). Needs *file sorting* in the settings.
- `kind: "rename_files"` — `ids`: Rename the models' archives, each in its folder, to the name the folder's path pattern gives (`POST /api/sort/rename-preview` shows them). Needs *file sorting* in the settings.
- `kind: "relocate_library"` — `apply`, `fix_case`, `id`, `root`: Move a library's folder to a new root: check every archive there and, with `apply`, set the root (and those of the folders inside it). With `fix_case`, paths found only with another letter case take the spelling on disk. Nothing is re-read.
- `kind: "delete_files"` — `ids`: Move the models' archive files to the trash folder (or delete them, when that is turned off) and remove the records. Needs *allow file delete*.
- `kind: "remove_archive_files"` — `check_supports`, `id`, `names`: Remove files (`names`, as `/api/models/{id}/archive-files` lists them) from inside a model's archive (administrators). The archive is written anew without them and replaced; the whole one before always goes to the trash folder. Images made from the files go too. Needs *allow archive edit* and a trash folder. Solid `.rar` archives are refused. With `check_supports`, the shape of the `.stl` files among them that count as presupported is looked at first, and those without supports, or that cannot be read, stay in the archive.
- `kind: "remove_files_from_archives"` — `archives`, `check_supports`: `remove_archive_files` for several models (administrators), one archive after the other. An archive that cannot be changed stays as it is; the log names it and why.
- `kind: "ai_suggest"` — `collections`, `id`, `ignore_meta`, `max_tags`: Ask the AI tagger for one model's tags and metadata; nothing is saved (save the reviewed result with `/api/ai/commit/{id}`).
- `kind: "ai_fields"` — `id`: "AI data": ask the model for as many of one model's editor fields as it can infer; nothing is saved (the editor shows them for review).
- `kind: "ai_pattern"` — `folder`, `ids`: Ask the model for a path pattern for crawling a folder, from the archive paths below it; nothing is saved.
- `kind: "ai_fill"` — `ids`, `overwrite`: "AI fill": infer each model's editor fields with the AI model and save them: empty fields only unless `overwrite`; new tags added.
- `kind: "ai_check"` — `ids`: Ask the model to check each model's catalogued metadata for problems (implausible scales, misspelled names…); nothing is changed.
- `kind: "ai_tag"` — `collections`, `ids`, `ignore_meta`, `max_tags`, `overwrite`: Tag every model with the AI tagger and save the results: empty fields only, unless `overwrite`; tags are merged.
- `kind: "find_duplicate_entries"`: Records cataloguing the same archive more than once (same content hash, else same file name and size).
- `kind: "find_moved"` — `ids`: For each record, another record with the same content whose archive is on disk (Find Moved in DB); merge them with `/api/maintenance/merge-moved`.
- `kind: "search_folder"` — `folder`, `ids`: Look under `folder` for the records' archives (by content hash) and point the records at the archives found.
- `kind: "recheck_warnings"` — `warning`: Re-read every archive's file list and fix one warning line: `no_images` or `presupported`.
- `kind: "find_metadata_duplicates"` — `columns`, `max_distance`, `method`: Find Duplicates (metadata): models with equal or similar values.

### JobResult

What a finder or maintenance job found (`JobDetail.result`).

One of:

- `type: "content"` — `pairs`
- variant
- `type: "metadata"` — `groups`
- `type: "records"` — `rows`: Records of a maintenance list (Verify, duplicate entries, moved, found).
- variant: The AI tagger's suggestion for one model (`ai_suggest`).
- variant: The editor fields the model inferred for one model (`ai_fields`).
- variant: The path pattern the model inferred for a folder (`ai_pattern`).
- `type: "ai_issues"` — `rows`: The metadata problems the model found (`ai_check`).
- variant: What moving a library to a new root found (`relocate_library`).
- variant: A package's folders and where their archives are here (`import_library`).

### JobState

Where a job is in its life.

Type: `"queued"` \| `"running"` \| `"done"` \| `"failed"` \| `"cancelled"`

### LibraryChange

A library's new name.

| Field | Type | Description |
|---|---|---|
| `name` | string |  |

### LibraryFolder

One folder of a library.

| Field | Type | Description |
|---|---|---|
| `archive_count` (optional) | integer \| null | Archives found by its last crawl. |
| `excluded_folders` | string[] | Folders below the root that crawls skip (`/` separators). |
| `id` | integer |  |
| `last_crawled_at` (optional) | string \| null |  |
| `models` | integer | Records in it. |
| `monitored` | boolean |  |
| `name` | string | Unique among folders (`stl-server libraries relocate` takes it). |
| `origin` (optional) | string \| null | `migration` when the move to libraries made it for archives outside every crawled folder. |
| `pattern` (optional) | string \| null | Path pattern its crawls use. |
| `reachable` | boolean | Its root is a folder on the server (else it must be relocated). |
| `root` | string | Where the folder is on the server. |
| `subfolder_patterns` | [SubfolderPattern](#subfolderpattern)[] | Folders below the root crawled with a pattern of their own, which their archives keep using. |
| `uuid` | string | The same on every instance (export, sync). |

### LibraryInfo

A library and its folders.

| Field | Type | Description |
|---|---|---|
| `folders` | [LibraryFolder](#libraryfolder)[] | By root. |
| `id` | integer |  |
| `models` | integer | Records in its folders. |
| `name` | string |  |
| `uuid` | string | The same on every instance (export, sync). |

### LibraryRemoved

What removing a library folder did with its records.

| Field | Type | Description |
|---|---|---|
| `deleted` | integer | Records deleted (no folder around it). The archive files stay. |
| `moved` | integer |  |
| `moved_to` (optional) | integer \| null | The folder (of another library) around it that took its records. |

### LibraryStats

The numbers of the Statistics page.

| Field | Type | Description |
|---|---|---|
| `rankings` | map of [RankEntry](#rankentry)[] | `by_source`, `by_year`, `top_sculptors`, … each most frequent first. |
| `scalars` | map of number | `total_models`, `total_images`, `total_archive_size`, `presupported`, … |

### Listing

A server folder's content.

| Field | Type | Description |
|---|---|---|
| `entries` | [Entry](#entry)[] | Folders first, then archives, each by name. |
| `parent` (optional) | string \| null | Its parent, when the user may go there. |
| `path` | string | The listed folder (empty for the starting points). |
| `truncated` | boolean | More entries exist than were returned. |

### LookupRow

A tag, sculptor, collection or other named value.

| Field | Type | Description |
|---|---|---|
| `collection` (optional) | string \| null |  |
| `collection_id` (optional) | integer \| null | Subcollections only. |
| `id` | integer |  |
| `models` | integer | Models using it. |
| `name` | string |  |

### MassEdit

One change to many models.

| Field | Type | Description |
|---|---|---|
| `category` (optional) | string |  |
| `clearing` (optional) | string[] | Fields to clear (`tags` removes the models' tags before `tags` are added). |
| `collection` (optional) | string |  |
| `find` (optional) | null \| [FindReplace](#findreplace) |  |
| `ids` (optional) | integer[] |  |
| `manual` (optional) | map of string \| null | `source`, `creator`, `release_date`, `url`, `title` → template (`{token}`s from the path pattern and file name), or null to clear. |
| `overwrite` (optional) | boolean | Path values replace existing ones (otherwise they fill empty fields). |
| `pattern` (optional) | string | A path pattern (`{sculptor}/{release}/{title}`) parsed from each model's archive path; its values are applied per model. |
| `presupports` (optional) | string \| null | Null: no change; empty: clear. |
| `release` (optional) | string |  |
| `scale` (optional) | string |  |
| `sculptor` (optional) | string |  |
| `subcollection` (optional) | string |  |
| `tags` (optional) | string | Comma-separated tags to add (a template). |
| `trim` (optional) | boolean | Strip leading and trailing whitespace from the text fields. |

### MassResult

What a mass edit did.

| Field | Type | Description |
|---|---|---|
| `models` | integer |  |
| `pattern_matches` | integer | Models whose archive path matched `pattern`. |

### Match

A model with a picture like the one sent.

| Field | Type | Description |
|---|---|---|
| `archive` | string |  |
| `model_id` | integer |  |
| `score` | number | Bits differing (dHash) or cosine similarity (CLIP). |
| `thumbnail` (optional) | string \| null |  |
| `title` | string |  |

### Merge

Two named values to make one.

| Field | Type | Description |
|---|---|---|
| `keep` | integer | The row that stays. |
| `remove` | integer | The row merged into it and deleted. |

### MergeMoved

Moved archives whose two records become one.

| Field | Type | Description |
|---|---|---|
| `items` | [MovedRecord](#movedrecord)[] |  |

### Merged

What merging moved records did.

| Field | Type | Description |
|---|---|---|
| `errors` | integer | Items whose records no longer exist. |
| `merged` | integer |  |

### MetadataGroup

Models with equal or similar values in one column.

| Field | Type | Description |
|---|---|---|
| `column` | string | The column's label. |
| `models` | [MetadataModel](#metadatamodel)[] |  |
| `similarity` | string | `Exact`, `Levenshtein: n` or `Soundex: code`. |

### MetadataModel

A model of a group with alike metadata.

| Field | Type | Description |
|---|---|---|
| `id` | integer |  |
| `title` | string |  |
| `value` | string |  |

### ModelDetail

Everything about one model.

| Field | Type | Description |
|---|---|---|
| `client_path` (optional) | string \| null | The archive's path as this client sees it, when it can open it there (a client on the server's machine, or a `path_map` entry); otherwise offer `/api/models/{id}/archive`. |
| `fields` | object | `title`, `creator`, `source`, `sculptor_name`, `collection_name`, `subcollection_name`, `category_name`, `release_name`, `release_year`, `release_month`, `archive_path`, `archive_size`, `is_missing`, `warning`, `presupports`, `compression_rate`, `sequence`, `created_at`, `to_print`, `needs_check`, `printed_count`, `last_printed`, `rating`, `url`, `description`, `tags` and `scales` (comma-separated), `image_count`, `file_count` (the stored file list) and `stl_count`. |
| `id` | integer |  |
| `images` | [ModelImage](#modelimage)[] |  |

### ModelIds

Models, by id.

| Field | Type | Description |
|---|---|---|
| `ids` | integer[] |  |

### ModelImage

An image of a model, with the file it comes from.

| Field | Type | Description |
|---|---|---|
| `archive_file` (optional) | string \| null | The file in the archive it was made from (a picture, a PDF, a slicer file), as `archive-files` names it; absent for an image from elsewhere or drawn from a model file. |
| `id` | integer |  |
| `thumbnail` (optional) | string \| null | Where the thumbnail is served; absent when the image has none. |

### ModelQuery

Which models, in what order.

| Field | Type | Description |
|---|---|---|
| `filter` (optional) | [FilterSpecDto](#filterspecdto) |  |
| `fuzzy` (optional) | boolean | Match each word of `search` anywhere in the fields, ignoring accents and allowing a typo or two in longer words, instead of the text as a substring. |
| `search` (optional) | string | Searched for in `search_fields` (case-insensitive). May name fields and combine terms: `title="batman" OR creator="loot studios"`, with `AND`, `NOT` and parentheses (terms side by side are ANDed; plain words side by side stay one phrase). Text that does not parse is searched as typed. |
| `search_fields` (optional) | string[] | Where to search: `title`, `creator`, `source`, `sculptor`, `collection`, `subcollection`, `category`, `release`, `path`, `tags`, `description`, `url`. Empty: title, creator, sculptor, collection, path and tags. |
| `sort` (optional) | null \| [Sort](#sort) |  |

### MovedRecord

A missing record and the one crawled where its archive is now.

| Field | Type | Description |
|---|---|---|
| `id` | integer | The missing record, whose metadata is kept. |
| `path` | string | The archive path of the record crawled at the new location. |

### NameCheck

What the file name check finds.

| Field | Type | Description |
|---|---|---|
| `checked` | integer | Models whose folder's pattern names files. |
| `enabled` | boolean | Whether the check is on (`warn_file_names`): only then are warnings raised. |
| `examples` | [NameMismatch](#namemismatch)[] | A few of the mismatches. |
| `mismatched` | integer |  |
| `missing` | integer | Models without a value in a field the name needs. |

### NameMismatch

An archive whose name is not the one its pattern gives.

| Field | Type | Description |
|---|---|---|
| `expected` | string | The name expected, without the extension. |
| `path` | string | Below the library folder's root. |

### NamedId

A row of a lookup table.

| Field | Type | Description |
|---|---|---|
| `id` | integer |  |
| `name` | string |  |

### NewFolder

A folder to make on the server.

| Field | Type | Description |
|---|---|---|
| `name` | string | The new folder's name: one level, no `\ / : * ? " < > \|`. |
| `parent` | string | An existing folder the user may browse. |

### NewLibrary

A folder to add, to a library or as a new one.

| Field | Type | Description |
|---|---|---|
| `library` (optional) | integer \| null | The library to add the folder to; without it, a new library. |
| `name` (optional) | string \| null | A new library's name (default: the folder's name). |
| `path` | string | The folder on the server. |
| `pattern` (optional) | string \| null | The folder's path pattern. |

### NewLookup

A named value to add.

| Field | Type | Description |
|---|---|---|
| `collection` (optional) | string \| null | The parent collection's name (subcollections only). |
| `name` | string |  |

### NewRemote

Another server to sync with.

| Field | Type | Description |
|---|---|---|
| `name` | string |  |
| `password` | string |  |
| `rules` (optional) | [PathRule](#pathrule)[] |  |
| `url` | string | `http(s)://host:port` of the other server. |
| `user` | string | An administrator there; this server signs in once and keeps only the session. |

### NewUser

A user to add.

| Field | Type | Description |
|---|---|---|
| `name` | string |  |
| `password` | string |  |
| `role` | [Role](#role) |  |

### NotPresupported

Files that look presupported and are not.

| Field | Type | Description |
|---|---|---|
| `marked` | boolean | True: they are false positives; false: they are detected again. |
| `names` | string[] | The files' names, as `archive-files` lists them. |

### OpenAiEndpoint

A new address for the OpenAI-compatible endpoint (empty: Gemini's) and, when given, its API key (empty removes it).

| Field | Type | Description |
|---|---|---|
| `key` (optional) | string \| null |  |
| `url` | string |  |

### OpenAiEndpointState

The OpenAI-compatible endpoint: its address, and whether a key is set (the key itself is never sent back).

| Field | Type | Description |
|---|---|---|
| `key_set` | boolean |  |
| `url` | string |  |

### OpenRouterKey

A new OpenRouter API key; empty removes it.

| Field | Type | Description |
|---|---|---|
| `key` | string |  |

### OpenRouterKeyState

Whether an OpenRouter API key is set (the key itself is never sent back).

| Field | Type | Description |
|---|---|---|
| `key_set` | boolean |  |

### ParseRequest

A path pattern to try on models.

| Field | Type | Description |
|---|---|---|
| `ids` | integer[] |  |
| `pattern` | string |  |

### Parsed

What a path pattern reads from one model's archive path.

| Field | Type | Description |
|---|---|---|
| `archive_path` | string |  |
| `fields` | [][] | What the pattern extracted (`title`, `sculptor_name`, `release_name`, …), in pattern order; empty when the path does not match. |
| `filled` | string[] | The `fields` the model has a value for already (replaced when the mass edit overwrites). |
| `id` | integer |  |

### PasswordChange

A user's change of their own password.

| Field | Type | Description |
|---|---|---|
| `current` | string |  |
| `new` | string |  |

### PathRule

A folder here and the same folder on the remote: a path-start rule, used both ways (`D:\Minis` here is `/library` there).

| Field | Type | Description |
|---|---|---|
| `local` | string |  |
| `remote` | string |  |

### Paths

Paths on the other server.

| Field | Type | Description |
|---|---|---|
| `paths` | string[] |  |

### PatternSample

One archive, and what the pattern reads from its path.

| Field | Type | Description |
|---|---|---|
| `fields` | [SampleField](#samplefield)[] | Empty when the pattern does not fit the path. |
| `path` | string | Below the library folder's root. |

### PatternScope

The folders whose models are meant.

| Field | Type | Description |
|---|---|---|
| `below` (optional) | boolean | The folders below them too (as *Set pattern*'s "Also set on the folders below"). |
| `folders` | string[] | Folders relative to the library folder's root (`""` is the root). |

### PresupportedArchive

An archive with presupported `.stl` files.

| Field | Type | Description |
|---|---|---|
| `archive_path` | string |  |
| `files` | [PresupportedFile](#presupportedfile)[] | Its presupported `.stl` files, by name. |
| `id` | integer | The model. |
| `only_presupported` | boolean | Every model file in the archive is presupported: none without supports is left once these go. |

### PresupportedFile

A presupported file in an archive.

| Field | Type | Description |
|---|---|---|
| `name` | string | The member's name in the archive (`/` separators). |
| `size` (optional) | integer \| null | Uncompressed size, when the archive records it. |

### PreviewFolder

One outermost folder of the sending side, and where a sync puts it.

| Field | Type | Description |
|---|---|---|
| `exists` | boolean | `target` is a folder on the receiving side. |
| `library` | string | The library it is a folder of. |
| `models` | integer | Records in it and the folders inside it. |
| `name` | string |  |
| `root` | string | Its root on the sending side. |
| `target` (optional) | string \| null | Its root on the receiving side (a rule's, else the same when that exists there); `None`: no rule maps it, and its records would show as missing. |
| `uuid` | string |  |

### PrintChanged

What a print change did.

| Field | Type | Description |
|---|---|---|
| `models` | integer | The models that changed. |
| `to_print` (optional) | boolean \| null | Whether the queue change put them in the queue (a toggle's answer). |

### PrintRequest

A change to the print queue or the prints of models.

| Field | Type | Description |
|---|---|---|
| `ids` | integer[] |  |
| `printed_on` (optional) | string \| null | A print made that day (`YYYY-MM-DD`, the client's date): one more print, the last print's day, and out of the queue. |
| `queue` (optional) | null \| [QueueChange](#queuechange) |  |
| `rating` (optional) | integer \| null | 1 to 5; 0 clears the rating. |

### Profile

A creator's profile links; each may be null.

| Field | Type | Description |
|---|---|---|
| `artstation_url` (optional) | string \| null |  |
| `full_name` (optional) | string \| null |  |
| `gumroad_url` (optional) | string \| null |  |
| `myminifactory_url` (optional) | string \| null |  |
| `patreon_url` (optional) | string \| null |  |

### QueueChange

A change to the print queue.

Type: `"add"` \| `"remove"` \| `"toggle"`

### RankEntry

A value and how many models have it.

| Field | Type | Description |
|---|---|---|
| `count` | integer |  |
| `value` | object | The value (a name, a year, …); null for "none". |

### RecordRow

One record of a maintenance list (`_result_row`).

| Field | Type | Description |
|---|---|---|
| `hash` | string |  |
| `id` | integer |  |
| `match_path` | string | Another record's path (duplicates, moved) or where the archive was found. |
| `path` | string |  |
| `size` (optional) | integer \| null |  |
| `status` | string | `Missing`, `Flagged Missing`, `Modified`, `Duplicate`, `Moved (in DB)` or `Found`. |
| `title` | string |  |

### Relocation

The check (and move) of a library to a new root.

| Field | Type | Description |
|---|---|---|
| `applied` | boolean | The root was changed (else only checked). |
| `case_only` | integer | Found only with another letter case. |
| `found` | integer |  |
| `inner` | integer | Libraries inside it, moved along. |
| `library` | integer |  |
| `missing` | integer |  |
| `missing_examples` | string[] | Some relative paths not found. |
| `root` | string |  |
| `total` | integer |  |

### RemoteChange

Changes to a remote; what is absent stays.

| Field | Type | Description |
|---|---|---|
| `backup_first` (optional) | boolean \| null |  |
| `name` (optional) | string \| null |  |
| `rules` (optional) | [PathRule](#pathrule)[] \| null |  |

### RemoteInfo

A remote as the API shows it (without its token).

| Field | Type | Description |
|---|---|---|
| `backup_first` | boolean | The receiving side backs its library up before a sync replaces it. |
| `id` | integer |  |
| `last_direction` (optional) | string \| null |  |
| `last_result` (optional) | string \| null |  |
| `last_sync_at` (optional) | integer \| null | Unix seconds. |
| `name` | string |  |
| `rules` | [PathRule](#pathrule)[] |  |
| `url` | string |  |
| `user` | string | The remote's administrator this server signed in as. |

### RemoveRecords

Records to delete.

| Field | Type | Description |
|---|---|---|
| `ids` | integer[] |  |

### Removed

What deleting records did.

| Field | Type | Description |
|---|---|---|
| `pruned` | map of integer | Lookup rows no model uses any more, deleted with them: `{table: rows}`. |
| `removed` | integer |  |
| `restore` (optional) | string \| null | The restore package holding the removed records (`/api/maintenance/removed/{id}/restore`). |

### RemovedModels

What removing models from the library did.

| Field | Type | Description |
|---|---|---|
| `models` | integer | How many of the listed models existed (and were removed). |
| `restore` (optional) | string \| null | The restore package holding them (`/api/maintenance/removed/{id}/restore`), kept 30 days. |

### RemovedPackage

A restore package: records removed together.

| Field | Type | Description |
|---|---|---|
| `created` | integer | When they were removed (seconds since 1970, UTC). |
| `id` | string |  |
| `models` | integer | The records it holds. |
| `sample` | string[] | Some of their titles or paths. |
| `user` | string | Who removed them. |

### Rename

The new name.

| Field | Type | Description |
|---|---|---|
| `name` | string |  |

### RenameRequest

Archives to rename after their models.

| Field | Type | Description |
|---|---|---|
| `ids` | integer[] |  |

### RestoredModels

What restoring a package did.

| Field | Type | Description |
|---|---|---|
| `restored` | integer[] | The models put back (new ids). |
| `skipped` | string[] | Archive paths in the library again (a crawl found them) or whose library is gone: not restored; they stay in the package. |

### Role

What a user may do. Ordered: each role includes the ones before it.

Type: `"viewer"` \| `"editor"` \| `"admin"`

### RootRule

A path-start rule as the import applies it: roots below `from` go below `to`.

| Field | Type | Description |
|---|---|---|
| `from` | string |  |
| `to` | string |  |

### Row

One table row.

| Field | Type | Description |
|---|---|---|
| `archive_folder` (optional) | string \| null | The archive's folder (forward slashes). |
| `archive_hash` (optional) | string \| null |  |
| `archive_path` (optional) | string \| null |  |
| `archive_size` (optional) | integer \| null |  |
| `category` (optional) | string \| null |  |
| `collection` (optional) | string \| null |  |
| `compression_rate` (optional) | number \| null |  |
| `created_at` (optional) | string \| null |  |
| `creator` (optional) | string \| null |  |
| `description` (optional) | string \| null |  |
| `id` | integer |  |
| `images` | integer | Images catalogued for the model. |
| `is_missing` | boolean | The archive was not on disk when last checked. |
| `last_printed` (optional) | string \| null | The last print's day (`YYYY-MM-DD`). |
| `library` | string |  |
| `library_id` | integer |  |
| `needs_check` | boolean | Added by a crawl and not marked checked yet (`POST /api/models/check`). |
| `presupports` (optional) | string \| null |  |
| `printed_count` | integer | Prints made (`POST /api/models/print`). |
| `rating` (optional) | integer \| null | 1 to 5. |
| `rel_path` | string | The archive's path relative to its library (`/` form). |
| `release` (optional) | string \| null |  |
| `release_month` (optional) | integer \| null |  |
| `release_year` (optional) | integer \| null |  |
| `scales` | string | Comma-separated, by name. |
| `sculptor` (optional) | string \| null |  |
| `sequence` (optional) | integer \| null |  |
| `source` (optional) | string \| null |  |
| `subcollection` (optional) | string \| null |  |
| `tags` | string | Comma-separated, by name. |
| `title` (optional) | string \| null |  |
| `to_print` | boolean |  |
| `updated_at` (optional) | string \| null |  |
| `url` (optional) | string \| null |  |
| `warning` (optional) | string \| null |  |
| `warning_importance` (optional) | integer \| null | How many bytes the request's `warnings` are about: the files that raise them (presupported files, nested archives), or the whole archive for a warning about the archive itself. Absent without such a warning, or when no stored file raises it. |

### Rows

Table rows, in the order asked for.

| Field | Type | Description |
|---|---|---|
| `rows` | [Row](#row)[] |  |

### RowsRequest

The models whose table rows are wanted.

| Field | Type | Description |
|---|---|---|
| `ids` | integer[] |  |
| `warnings` (optional) | string[] | Warnings (the filter tree's codes) to work out `warning_importance` for; others are ignored. |

### SampleField

A field a pattern read, and its value.

| Field | Type | Description |
|---|---|---|
| `field` | string |  |
| `value` | string |  |

### SearchResult

The models found by a picture.

| Field | Type | Description |
|---|---|---|
| `capped` | boolean | All of the closest images matched: more may exist (tighten the threshold). |
| `matches` | [Match](#match)[] | Best first. |
| `method` | string |  |
| `outdated` | integer | dHash: stored hashes in an older format, not compared (run Recompute image hashes). |

### ServerEvent

What WebSocket clients receive (`/api/events`), as JSON text frames.

One of:

- `type: "job"` — `job`: A job was queued, started, progressed or finished.
- `type: "job_log"` — `id`, `line`: One log line of a running job.
- `type: "library_changed"` — `what`: The library changed (`models`, `lookups`, `crawl`, …): reload what is shown.
- `type: "resync"`: Events were dropped for this client (it was too slow); reload everything.
- `type: "jobs_cleared"`: Finished jobs were cleared: reload the job list.

### ServerInfo

What runs here.

| Field | Type | Description |
|---|---|---|
| `build` (optional) | string \| null | Beside the version for a development build ("nightly 9940de4"); none for a release. |
| `models` | integer | Models in the library. |
| `name` | string | Always `"stlLibrary"`. |
| `update` (optional) | null \| [UpdateInfo](#updateinfo) |  |
| `version` | string |  |

### Session

A new session.

| Field | Type | Description |
|---|---|---|
| `token` | string | For `Authorization: Bearer`; browsers can rely on the cookie instead. |
| `user` | [User](#user) |  |

### SessionsEnded

The answer to signing out everywhere else.

| Field | Type | Description |
|---|---|---|
| `ended` | integer | How many sessions ended. |

### Settings

The settings, with their effective values (defaults filled in).

| Field | Type | Description |
|---|---|---|
| `ai_at_once` | integer | How many questions the AI tagger's jobs ask at the same time (1 to 8). A service with a limit of questions per minute refuses more of them sooner; a local model needs more memory for each. |
| `ai_embeddings_during_crawl` | boolean |  |
| `ai_embeddings_enabled` | boolean |  |
| `ai_provider` | string | Where the AI tagger's model runs: `local` (this server's llama-server or a compute worker), `openrouter` (its key: `PUT /api/ai/openrouter`) or `openai`, an OpenAI-compatible endpoint (its address and key: `PUT /api/ai/openai`). |
| `ai_temperature` | number | The AI tagger's sampling temperature (0 to 2; lower is more literal). |
| `allow_archive_edit` | boolean | Administrators may remove files from inside archives (`remove_archive_files`). |
| `allow_file_delete` | boolean | *Delete files* may remove archives from disk. |
| `backup_hour` | integer | The hour scheduled backups start at, in UTC (0 to 23). |
| `backup_keep` | integer | Scheduled backups kept (1 to 365): older ones are deleted. Backups made by hand stay. |
| `backup_schedule` | string | Scheduled backups: `off`, `daily` or `weekly`. |
| `backup_weekday` | integer | The day of weekly backups: 0 is Monday, 6 Sunday. |
| `detect_changes_by_size` | boolean | Crawls and monitored folders take an archive of the stored size as unchanged, whatever its modification time. |
| `file_sorting_enabled` | boolean | *Sort files* may move archives. |
| `low_compression_threshold` | number | Compression rate above which an archive counts as poorly compressed. |
| `max_thumb_size` | integer | Longest thumbnail edge in pixels. |
| `max_thumbnails` | integer | Thumbnails taken per archive. |
| `max_workers` | integer | Parallel crawl workers. |
| `metadata_sidecar_enabled` | boolean | Write `METADATA.7z` sidecars into archive folders. |
| `metadata_thumbnails` | boolean | Include thumbnails in sidecars. |
| `monitor_interval_minutes` | integer | Monitored folders are checked this often (minutes, 1 to 1440). |
| `openai_model` | string | The model asked at the OpenAI-compatible endpoint (for example `gemini-flash-lite-latest`). |
| `openrouter_model` | string | The OpenRouter model id (for example `nvidia/nemotron-3.5-super-vl:free`). |
| `pdf_thumbnails` | boolean | Crawls make a thumbnail of each PDF's first page (among the `max_thumbnails`); off, PDFs are not read. |
| `presupport_patterns` | string[] | Regular expressions for presupported STL file names (case-insensitive). |
| `recurse_subdirs` | boolean |  |
| `render_previews` | boolean | An archive still without images gets a picture of its largest model file (STL, OBJ, 3MF…), drawn on the server. |
| `slicer_previews` | boolean | An archive without images gets the picture its first 3MF or sliced file (G-code, binary G-code) carries. |
| `trash_folder_path` | string | Where they go. Archives as they were before files were removed from them always go there, and without it no files are removed. |
| `use_trash_folder` | boolean | Deleted archives go to `trash_folder_path` instead of being deleted; without that set, none are deleted. |
| `view_thumb_size` | integer | Longest edge of a thumbnail made from a model viewer capture (default: `max_thumb_size`). |
| `warn_file_names` | boolean | Warn when an archive's name is not the one its folder's path pattern gives. |
| `warn_low_compression` | boolean |  |
| `warn_nested_archive` | boolean |  |
| `warn_no_images` | boolean |  |
| `warn_no_printable` | boolean |  |
| `warn_presupported_stl` | boolean |  |

### SettingsPatch

Some of the settings (`PATCH`): the fields given change, the others stay. Each takes the values [`Settings`] describes.

| Field | Type | Description |
|---|---|---|
| `ai_at_once` (optional) | integer \| null |  |
| `ai_embeddings_during_crawl` (optional) | boolean \| null |  |
| `ai_embeddings_enabled` (optional) | boolean \| null |  |
| `ai_provider` (optional) | string \| null |  |
| `ai_temperature` (optional) | number \| null |  |
| `allow_archive_edit` (optional) | boolean \| null |  |
| `allow_file_delete` (optional) | boolean \| null |  |
| `backup_hour` (optional) | integer \| null |  |
| `backup_keep` (optional) | integer \| null |  |
| `backup_schedule` (optional) | string \| null |  |
| `backup_weekday` (optional) | integer \| null |  |
| `detect_changes_by_size` (optional) | boolean \| null |  |
| `file_sorting_enabled` (optional) | boolean \| null |  |
| `low_compression_threshold` (optional) | number \| null |  |
| `max_thumb_size` (optional) | integer \| null |  |
| `max_thumbnails` (optional) | integer \| null |  |
| `max_workers` (optional) | integer \| null |  |
| `metadata_sidecar_enabled` (optional) | boolean \| null |  |
| `metadata_thumbnails` (optional) | boolean \| null |  |
| `monitor_interval_minutes` (optional) | integer \| null |  |
| `openai_model` (optional) | string \| null |  |
| `openrouter_model` (optional) | string \| null |  |
| `pdf_thumbnails` (optional) | boolean \| null |  |
| `presupport_patterns` (optional) | string[] \| null |  |
| `recurse_subdirs` (optional) | boolean \| null |  |
| `render_previews` (optional) | boolean \| null |  |
| `slicer_previews` (optional) | boolean \| null |  |
| `trash_folder_path` (optional) | string \| null |  |
| `use_trash_folder` (optional) | boolean \| null |  |
| `view_thumb_size` (optional) | integer \| null |  |
| `warn_file_names` (optional) | boolean \| null |  |
| `warn_low_compression` (optional) | boolean \| null |  |
| `warn_nested_archive` (optional) | boolean \| null |  |
| `warn_no_images` (optional) | boolean \| null |  |
| `warn_no_printable` (optional) | boolean \| null |  |
| `warn_presupported_stl` (optional) | boolean \| null |  |

### SharedPattern

The path pattern that several models have in common.

| Field | Type | Description |
|---|---|---|
| `pattern` (optional) | string \| null | The path pattern the models' archives are read with (their folder's own, else their library folder's), when they all share one; null when they differ or have none. |

### SignIn

An administrator's sign-in on the other server.

| Field | Type | Description |
|---|---|---|
| `password` | string |  |
| `user` | string |  |

### SimilarName

One name of a similar pair.

| Field | Type | Description |
|---|---|---|
| `id` | integer | The row's id (0 for a creator, who has a name only). |
| `models` | integer | Models using it. |
| `name` | string |  |

### SimilarNames

Names that may mean the same.

| Field | Type | Description |
|---|---|---|
| `pairs` | [SimilarPair](#similarpair)[] | The closest first. |
| `truncated` | boolean | More pairs exist than are returned. |

### SimilarPair

Two names that may mean the same.

| Field | Type | Description |
|---|---|---|
| `a` | [SimilarName](#similarname) |  |
| `b` | [SimilarName](#similarname) |  |
| `score` | string | The distance, the Soundex code or the percentage of words shared. |

### Sort

The order of the models.

| Field | Type | Description |
|---|---|---|
| `column` | string | One of `title`, `creator`, `source`, `sculptor_name`, `collection_name`, `subcollection_name`, `sequence`, `release_name`, `archive_path`, `presupports`, `created_at`, `archive_size`, `compression_rate`, `category_name`, `library_name`, `release_date` (the release year, then its month), `rating`, `printed_count`, `last_printed`, `warning_importance` (for the warnings `filter` asks for; by id when it asks for none). |
| `descending` (optional) | boolean |  |

### SortRequest

Archives to sort into folders.

| Field | Type | Description |
|---|---|---|
| `ids` | integer[] |  |
| `missing` (optional) | string \| null | What fields without a value become; `""` leaves them empty (a folder level is left out, a file name is the archive's). Default: `_unknown`. |
| `pattern` | string | `{collection}/{creator}/{title}`: folders, then the file name. |
| `target_dir` | string | The folder the tree is built in (a server folder). |

### SortRow

What sorting would do with one archive.

| Field | Type | Description |
|---|---|---|
| `from` | string |  |
| `id` | integer |  |
| `pattern` (optional) | string \| null | The destination folder's own path pattern, when it names the file instead of the one given; in a rename preview the pattern the name comes from. |
| `status` | string | `OK`, `COLLISION` (a free name is used), `MISS`, `SKIP`, `ERROR`, or `FILE`: another file of a folder whose archives all go to one folder, moved with them. A rename preview also has `SAME`: the name fits already. |
| `to` | string |  |

### StlFile

A model file in an archive.

| Field | Type | Description |
|---|---|---|
| `filename` | string |  |
| `hash` (optional) | string \| null | The file's content hash, when the crawl stored one. |
| `size` (optional) | integer \| null |  |

### SubfolderPattern

A folder's own path pattern.

| Field | Type | Description |
|---|---|---|
| `folder` | string | Relative to the library folder's root (`/` separators). |
| `pattern` | string |  |

### SyncPreview

What a sync would do, before it runs.

| Field | Type | Description |
|---|---|---|
| `direction` | [Direction](#direction) |  |
| `folders` | [PreviewFolder](#previewfolder)[] |  |
| `local_version` | string |  |
| `problem` (optional) | string \| null | Why the sync would be refused (versions), if it would. |
| `remote_version` | string |  |

### TagMerge

Tags to make one.

| Field | Type | Description |
|---|---|---|
| `ids` | integer[] |  |
| `target` | string | The resulting tag's name (an existing tag, matched case-insensitively, or a new one). |

### UpdateInfo

This version and the latest release.

| Field | Type | Description |
|---|---|---|
| `current` | string |  |
| `installer_url` (optional) | string \| null | The newer release's Windows installer. |
| `latest` (optional) | string \| null | The newer version, when there is one. |
| `release_url` (optional) | string \| null | The newer release's page. |

### User

A user, without the password.

| Field | Type | Description |
|---|---|---|
| `can_download` | boolean | May download archives (administrators always may). |
| `disabled` | boolean |  |
| `id` | integer |  |
| `limited` | boolean | Has only part of the library: the models an administrator's filter finds. |
| `name` | string |  |
| `role` | [Role](#role) |  |

### UserChange

Changes to a user; what is absent stays.

| Field | Type | Description |
|---|---|---|
| `can_download` (optional) | boolean \| null | Whether a viewer or editor may download archives. |
| `disabled` (optional) | boolean \| null |  |
| `password` (optional) | string \| null | A new password; ends the user's sessions. |
| `role` (optional) | null \| [Role](#role) |  |

### UserRow

A user as administrators see them.

Type: [User](#user) \| object

### VariantSize

A component's variant and its download size.

| Field | Type | Description |
|---|---|---|
| `bytes` | integer |  |
| `variant` | string |  |

### ViewRequest

The model files to show together.

| Field | Type | Description |
|---|---|---|
| `names` | string[] | The model files' names in the archive, as `viewable` lists them: 1 to 16 different names. |

### ViewableFile

A model file inside an archive that the viewer can show.

| Field | Type | Description |
|---|---|---|
| `name` | string | The member's name in the archive (`/` separators). |
| `size` (optional) | integer \| null | Uncompressed size, when the archive records it. |

### WarningDetails

Why a model has its warnings.

| Field | Type | Description |
|---|---|---|
| `error` (optional) | string \| null | Why the archive's files could not be listed, or which presupport pattern gave up on some of them (they were checked without it). |
| `sections` | [WarningSection](#warningsection)[] |  |

### WarningMember

A file of an archive that causes a warning.

| Field | Type | Description |
|---|---|---|
| `name` | string |  |
| `size` (optional) | integer \| null |  |

### WarningSection

One warning of a model and what causes it.

| Field | Type | Description |
|---|---|---|
| `members` | [WarningMember](#warningmember)[] | The members that trigger it now (empty for warnings raised by an absence, or ones that no longer reproduce). |
| `note` (optional) | string \| null | More about a warning that is not about the archive's files: the file name expected. |
| `warning` | string |  |

### WebImages

Pictures of a model page to add to a model.

| Field | Type | Description |
|---|---|---|
| `urls` | string[] | Picture addresses (http or https, at most 30). |

### WebPage

What a page says about its model; empty fields: the page did not say.

| Field | Type | Description |
|---|---|---|
| `creator` (optional) | string \| null |  |
| `description` (optional) | string \| null |  |
| `images` | string[] | Picture addresses, absolute. |
| `source` (optional) | string \| null | The site's name. |
| `tags` | string[] |  |
| `title` (optional) | string \| null |  |
| `url` | string | The page's address, after redirects. |

### WebPageRequest

A model page to read metadata from.

| Field | Type | Description |
|---|---|---|
| `html` (optional) | string \| null | The page's source, when the browser has it (a site that refuses the server): read instead of fetching the address. |
| `url` | string | The model page's address. |

### WebPicture

A picture of a model page.

| Field | Type | Description |
|---|---|---|
| `url` | string | The picture's address (http or https). |

### WorkerInfo

A connected worker as users see it.

| Field | Type | Description |
|---|---|---|
| `busy` | integer | Requests it is working on. |
| `chat_model` (optional) | string \| null | The AI tagger's model, when it has one. |
| `clip_provider` (optional) | string \| null | Where its CLIP encoder runs, when this server uses it. |
| `connected_at` | integer | Unix seconds. |
| `done` | integer | Requests it has answered. |
| `id` | integer |  |
| `name` | string | The worker's machine. |
| `note` (optional) | string \| null | Why part of it is not used (a different CLIP model). |
| `user` | string | The user whose session it uses. |
| `version` | string |  |

### WorkerSession

A compute worker's session, as listed (never its token).

| Field | Type | Description |
|---|---|---|
| `created_at` | integer | Unix seconds. |
| `id` | string | Names the session to end it (the hex of its token's hash). |
| `last_used` | integer | Unix seconds; the session ends after 30 days unused. |
| `user` | string |  |

### WorkerToken

A new worker's session.

| Field | Type | Description |
|---|---|---|
| `token` | string | A new compute worker session of the signed-in user, for `stl-server worker` (`STL_WORKER_TOKEN`): it opens `/api/workers/connect` and no other route. Signing out (here or everywhere else) does not end it; `DELETE /api/workers/tokens/{id}` or a password change does. |

### WorkersStatus

The compute workers connected.

| Field | Type | Description |
|---|---|---|
| `compute` | string | `local` or `workers` (see `server.json` → `compute`). |
| `workers` | [WorkerInfo](#workerinfo)[] |  |
