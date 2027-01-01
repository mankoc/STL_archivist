# StlArchivist — Developer Guide
## Rust build rules
- Verify changes with `cargo check --workspace`. Only run `cargo build` when a binary is actually needed.
- Tests: `cargo test --workspace` or a targeted `cargo test -p <crate> <name>`. 
- Never use `--release`, `--features`, `--target`, `+nightly`, or inline `RUSTFLAGS=` unless I ask.
- Never set `CARGO_TARGET_DIR`.
- Do not run cargo commands in parallel.
- Lints for all crates are in `rust/Cargo.toml` (`[workspace.lints]`; a new crate says `[lints] workspace = true`):
  every `unsafe` block says why it is safe (`// SAFETY:`), an exception is `#[expect(…)]`, not `#[allow(…)]`, and
  what only its own file uses is private, so that the compiler reports dead code.
## Overview

StlArchivist (formerly stlLibrary) catalogues local collections of 3D-printable model archives (`.zip`, `.7z`,
`.rar`): metadata, thumbnails, tags, duplicates, AI tagging. It is a Rust server
(`stl-server`, over the `stl-core` library) with a React web client served by it, and a Tauri
desktop app (`stl-desktop`) that shows the client in a window and can run a local server.
The PyQt6 application it replaced is in the git history.

## Building and running

```bash
.\build.ps1                 # Windows: web/dist + rust/target/release/{stl-server,stl-desktop}
.\build.ps1 -Installer      # + NSIS installer (needs: cargo install tauri-cli --version 2.12.3)
./build.sh [--server]       # Linux / macOS

# Server (takes the library lock)
cd rust && cargo run -p stl-server -- --data-dir <dir> --bind 127.0.0.1:8770
# Desktop app (starts the stl-server beside it for a local library)
cd rust && cargo build -p stl-server -p stl-desktop && cargo run -p stl-desktop

# Web client (Node 24): dev server on :5173 proxying /api to :8770
cd web && npm install && npm run dev
npm run build        # web/dist, served by stl-server
npm test             # vitest
npm run e2e          # Playwright smoke suite, by hand: needs web/dist (npm run build) and a debug
                     # stl-server (cargo build -p stl-server); a server on a temporary data dir, in Edge
npm run lint         # ESLint: React's hooks rules
npm run gen:api      # after changing server routes or schemas, then (from the repository root)
python tools/api_doc.py  # docs/api.md, the API reference, from web/openapi.json
npm run gen:viewer   # after changing rust/stl-viewer or the MeshPeek tag: web/src/viewer/wasm (committed);
                     # needs the wasm32-unknown-unknown target and wasm-bindgen-cli 0.2.129

# Checks (all must pass)
cd rust && cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings
cd web && npm test && npm run lint && npx tsc --noEmit -p .
# ... or all of them in turn, with `python tools/api_doc.py --check`, and a summary for the PR:
.\tools\check.ps1          # Windows (finds rc.exe when RC is unset); ./tools/check.sh elsewhere
.\tools\check.ps1 web      # only some parts: rust, web, api
```

`rust-toolchain.toml` pins the Rust version for development and CI; the `rust` image
in `docker/Dockerfile` (version and digest) must match it. That file builds the dependencies in a layer of
their own, from the manifests and empty sources: a new `[[test]]` or `[[bin]]` entry needs its empty file in the
`manifests` stage (new crates need nothing). CI also runs the server's tests on Linux.

## Architecture

```text
stl_database/
├── rust/
│   ├── stl-core/      # Library: archive readers, fingerprints, metadata, rules, thumbnails,
│   │                  #   dHash, CLIP preprocessing, thumbnail store (LMDB), storage (SQLite +
│   │                  #   sqlite-vec), crawler, backups, rescan, sort files, AI tagger text
│   ├── stl-server/    # axum HTTP + WebSocket API, accounts, jobs, sidecars, tools (pdfium,
│   │                  #   ONNX Runtime), AI (llama-server), backups
│   ├── stl-desktop/   # Tauri shell: launcher page (ui/), window on a server, tray, menus
│   ├── stl-proc/      # end_with_parent: child processes die with their parent (Windows job);
│   │                  #   no_window: no console window for a child; in_background: threads that yield
│   └── stl-viewer/    # the web client's model viewer: meshpeek-render in WebAssembly
├── web/               # React 19 + Mantine 8 + TanStack client
├── docker/            # Server image (Dockerfile, built from the repository root), compose.yml
├── resources/         # Application icon (copies in rust/stl-desktop/icons)
└── docs/              # guides, api.md, data-format.md (compatibility rules), releasing.md, notes/ (open work)
```

## Rules

- **Compatibility:** the data directory (`models.db` — `stlLibrary.db` before 2026.43.10, not
  read any more —, `thumbnails.lmdb/`, `settings.json`,
  `METADATA.7z` sidecars, backups) keeps its formats: bit-identical `archive_hash`, perceptual
  hashes as `"2:" + 32 hex`, the schema in `rust/stl-core/src/storage/schema_sql.rs` (`TABLES`
  plus `ADD_COLUMNS`, migrated by `storage::migrate`; data steps in `storage/mod.rs`). Since
  2026.43.7 the database is no longer readable by the PyQt app: `storage::libraries::migrate`
  converted absolute paths to libraries once (the server backs up first). Libraries, sidecars,
  thumbnails and settings must still open older data directories. See
  `docs/data-format.md` (numbered compatibility rules) before changing formats.
- **Paths:** a model's archive is `library_id` + `rel_path` (a `relpath::RelPath`: `/`
  separators, NFC, no `..`) below the root of its library *folder* (a row of `libraries`,
  `storage::libraries::Folder`; the library users see is its `library_groups` row, a
  `Group`, through `libraries.group_id`); never store an absolute path. In Rust go
  between absolute and relative paths with `libraries::Roots` (`locate` = deepest library;
  `locate_or_create` where a move may leave every library), in SQL read
  `schema_sql::archive_path_sql` / `archive_folder_sql` or `models_view.archive_path`, and look
  batches up with `crawl::located_json` + `crawl::LOCATED` (the unique index).
- **Library lock:** `stl_core::lock::LibraryLock` (`library.lock` + `library.owner`). The
  server holds it for its lifetime; never open a library's database or store from a second
  process without it. One `ThumbStore` per process (LMDB).
- **Logic lives in `stl-core`;** the server converts JSON and calls it. Long operations take a
  `Control` (progress, stop).
- **Archive readers** (`stl-core/src/archive/`) must keep the names and CRCs that give the
  stored `archive_hash`es, or return `Unsupported`; callers then fall back (a size/mtime
  fingerprint in the crawler, "cannot read" in rescans). A catalog read stays when reading
  members fails (`Extracted.unread`). ZIP and 7z files are read through `reads::Source`, which is told what
  will be needed (`expect`) and takes it in few, large requests: each costs a hard disk a seek and a network
  drive a round trip. `zip.rs` ports CPython's `zipfile`; never use
  `sevenz-rust2`'s `BlockDecoder` on a block with an empty entry (it drops that block's last
  files). Decode JPEGs with `jpeg-decoder`, not the `image` crate (zune-jpeg misreads the
  core encoder's output).
- **Changing archives:** only `archive::edit::remove_members` writes one (the `remove_archive_files` and `remove_files_from_archives` jobs, administrators,
  `allow_archive_edit`): to a new file, whose catalog must equal the files kept before it takes the archive's place. Kept
  data is copied packed. After a change to a writer run its ignored test `archives_of_the_real_programs` (WinRAR, 7-Zip).
- **Rules:** custom presupport patterns are any regular expression `rules::compile_pattern` accepts.
  What is known of files' supports besides their names (`storage::supports`: false positives someone marked, and
  supports the `check_supports` job found by shape, `stl_core::pillars`) goes as `rules::Marks` to everything that detects
  presupports; new code that does must pass it too.
- **Path patterns:** a library folder's is `libraries.pattern`; a folder below its root may have
  its own in `folder_patterns` (`libraries::FolderPatterns`), for the archives directly in it
  only: sub-folders use theirs or the library folder's. Crawls and Rescan use them.
- **File name check:** `storage::names` (warning lines in `models.warning`, off by default:
  `warn_file_names`). It depends on the model's data and pattern, so after a write that changes
  either, call `lib.edited(paths)` (edits; it queues the sidecars too) or `lib.refresh_names(scope)`;
  jobs do it when they end (`names.rs` in `stl-server`). Check only the models concerned: a
  warning the user cleared must stay cleared.
- **Crawl workers:** they read archives (`crawler::Scout`, on an `ahead::Queue`) some batches ahead of the
  one being recorded and never touch the database, which has the last word (`Run::prepare_rest`). What a
  crawl records and logs must not depend on their number (a test compares 1 and 8). Never wait for an
  `ahead::Pending` inside a job. *Rescan* and *Generate Thumbnails* use `ahead::in_order`.
- **Missing records:** a crawl never treats what it could not see as gone: records below an
  unreadable folder are not judged, a library that lists empty is flagged, not deleted
  (`Summary.listing_incomplete`), and a flagged archive found again is unflagged. On Windows a rename in letter
  case only is no other archive: its record takes the new spelling (`storage::crawl::respelled`).
- **Model viewer:** `stl_core::view` loads an archive member with `meshpeek-core` and
  encodes it with `meshpeek_core::wire`, which `stl-viewer` (wasm) decodes; change both ends
  together (and its version). `meshpeek-core` and `meshpeek-render` live in the MeshPeek repository
  and are used by release tag: change them there. `.github/workflows/meshpeek.yml` follows new releases by
  itself (tag, wasm, checks, version, changelog, push to main). To try unreleased MeshPeek code, add a
  `[patch."https://github.com/mankoc/meshpeek"]` with paths to your own `~/.cargo/config.toml`. Load files
  with `LoadOptions::default()`: `external_files` must stay off here, because project files name paths. `stl-viewer` has dependencies only on `wasm32`
  (empty elsewhere), and the web client never loads its wasm in tests.

## Server (`rust/stl-server`)

- Handlers convert JSON and call `stl-core`; blocking work goes through `Library::run`, heavy work of which only
  so many may run at once through `Library::run_in`: a client that hangs up drops the handler, not the work.
  Read downloads through `download::Watched` (they end when silent, and Stop works).
  Every route gets a `#[utoipa::path]`, an entry in `api::ApiDoc`, and a test in
  `stl-server/tests/` (the router on a temporary library, `tests/common`; the files are modules of
  one program, so a new one gets its `mod` line in `tests/all.rs`). Request types use
  `deny_unknown_fields` and validate names before reaching the core.
- **Accounts:** `accounts.rs` over `<data_dir>/server.db` (never the library database). Every
  library route takes an `auth::CurrentUser` and calls `me.require(Role::…)` when it needs
  more than viewer (writes: `Editor`; users, backups, compacting, clearing: `Admin`). Tests get
  a session with `TestLib::user(name, role)`; `library_with` adjusts the config.
- **Limited users** (`limits.rs`): a viewer or editor can be limited to the models a filter finds. Every route refuses
  them until it is in the lists there (and in `tests/limits.rs`). One that is listed reads the library through
  `me.db(lib)`, never `lib.db`, and calls `me.sees(ids)` before it changes models named in its body. A new table gets its
  view in `stl_core::storage::limit` (a test names those without), a new facet whose values can be renamed or deleted
  its line in `NAMED` there. In the web client, `canManage(user)` is an
  editor with the whole library.
- **Edits:** after a write commits, call `lib.edited(archive_paths)` (or `lib.schedule_sidecars` when no field
  of the models changed); delete
  thumbnails with one `lib.drop_thumbs` after the commit (never `thumbs.delete_many`: image ids are reused). Writes under `/api/models`,
  `/api/images`, `/api/lookups`, `/api/maintenance`, `/api/libraries` and `/api/ai/commit` are announced by
  the `announce_changes` middleware (POSTs that only read are listed there). Library settings
  come from `library_settings::LibrarySettings` (`settings.json`, read per use).
- **Jobs:** `jobs/` (the queue in `mod.rs`, `request.rs`, the bodies by subject). A new kind is a `JobRequest` variant, a `kind()` name, a `run` arm,
  checks in `JobRequest::validate` and (for read-only jobs) `read_only`, and what it touches in `Needs::of`
  (`beside.rs`): jobs that touch different things run at once, so a job must not take for granted that a record
  or file outside its scope stays as it was read (a crawl moves records from anywhere). Threads: `lib.job_workers`. Report through
  `job.ctl` and `lib.job_log`, check `job.stopped()` between batches, queue sidecars with
  `job.touch_sidecars`. Results go in `JobResult` (`jobs/result.rs`), returned in
  `JobDetail.result`. Crawls run `stl_core::crawler::crawl` with `ServerHost`. Monitored
  folders (`monitor.rs`) queue ordinary `crawl` jobs (`keep_missing`) from a background pass.
- **Files:** browsing, crawling and any job given a folder (search folder, sort files,
  update folders) go through `api::files::check_access` (editors inside roots, admins
  anywhere; canonical paths). A crawl of a known folder takes its stored spelling
  (`files::known_spelling`). Never serve a file by a client-given path: downloads go by model
  id, backups by validated name.
- **AVIF:** `rav1d` aborts its process on some damaged pictures (a panic behind its C API), so
  the server decodes AVIF in the `stl-server avif-decode` helper (`tools::isolate_avif`, set in
  `main` and `Library::open`; `stl_core::avif::decode_with`); `decode_here` is for that helper only.
- **Fuzzing:** `stl-core/tests/mutations.rs` mutates real inputs of every reader of outside
  files in `cargo test` (`STL_MUTATIONS=<n>` for more); `rust/fuzz/` holds the cargo-fuzz
  targets (nightly, by hand, outside the workspace). A crash found becomes a test with its input
  in `stl-core/tests/data/`. A new reader of outside files gets a seed in both.
- **Golden outputs:** `stl-core/tests/golden.rs` pins the dHash and the CLIP input tensor of a few
  images: a dependency upgrade that fails it changes stored hashes or embeddings. Update the values only
  for a deliberate change, with a changelog note (and for dHash a new format number).
- **PDF / CLIP:** `tools.rs` loads pdfium and ONNX Runtime at runtime (never link them); a
  missing library disables the feature. CLIP preprocessing is `stl_core::clip`.
- **AI tagger:** `ai.rs` runs `llama-server` as a child (never link llama.cpp) or uses
  `ai.url`; text handling is `stl_core::ai_tagging` (a port of the old Python
  `ai_tagging.py`, kept faithful: Python `str.split`/`splitlines` semantics). Jobs on many models go
  through `each_model` (`jobs/archives.rs`), which asks as many questions at once as `ai_at_once` says.
- **Compute workers:** `workers.rs` (the hub: `/api/workers/connect`, a WebSocket of
  `ToServer`/`ToWorker` JSON) and `worker.rs` (`stl-server worker`, the client; opens no
  library). Embeddings go through `Library::embed` / `can_embed` / `wait_for_embedder`, the
  tagger's model through `workers.chat` then `ai.ask`; never call `tools.embedder` directly
  for library work. `compute: workers` (`Config::compute`) means jobs wait, crawls skip.
- **Backups:** `stl_core::backup` (the old desktop layout); restoring is the offline
  `stl-server restore` command (it takes the library lock). Never replace the database
  *file* of an open library. The `import_library` job (a backup from another server, folders
  remapped by `libraries::import_roots`) replaces the open library's content through
  `backup::replace_live` (SQLite's online backup) and `ThumbStore::add_missing_blobs` before it and
  `take_refs` after it (in place, only what differs, the references in one transaction), with
  `Library.importing` refusing writes meanwhile.
- **Sync:** `sync.rs` (remotes in `server.db`'s `sync_remotes`, never `settings.json`; the
  blocking `Remote` client) and the `sync` / `sync_export` jobs. The server where a sync is
  started makes every request; the receiving side runs the import. Tokens are remote
  sessions, never sent to clients; passwords are never stored. The receiver must not be
  older than the sender (`check_versions`); raise `sync::MIN_VERSION` when the sync wire
  format changes. Only thumbnails the receiver lacks travel (`backup::write_sync`), and the database as a delta when it can
  (`storage::delta`: block fingerprints, `delta.db` in the package, applied to a copy of the
  live database and verified against the sender's fingerprints; a mismatch retries with
  the whole database). With a delta the import looks up only archives this server does not have at the same path. A delta covers every ordinary table, so new tables need nothing. Rows go by their real rowid
  (`delta::rowid_name`): sqlite-vec's `image_vec_vector_chunks00` has a column named `rowid` that hides it.
- Spawned helpers (`llama-server`, the desktop's local server) call
  `stl_proc::end_with_parent`.

## Web client (`web/`)

React 19 + Mantine 8 + TanStack Query/Table/Virtual. All requests go through
`src/api/client.ts` (`api.GET/POST…` typed from `schema.d.ts`, `unwrap` for errors); never
hand-write API types. After a server route or schema change run `npm run gen:api` (the cargo
test `web_client_types_are_current` enforces it). Keep view logic testable as pure functions
next to the component (`filters.ts`, `rowBlocks.ts`, `columns.ts`, `grid.ts`, …) with a
vitest file. Tests run in Node; one that needs browser globals (`window`, `document`,
`localStorage`) starts with `// @vitest-environment jsdom`. Query keys a library change invalidates are listed in `api/events.ts`
(`LIBRARY_KEYS`). Read jobs and libraries with the queries of `jobs/queries.ts`, start jobs with its `startJob` or
`useStartJob`, and show a failure with `showError` (`notify.ts`). Per-user preferences go through `/api/me/settings`; `localStorage` only for
conveniences (wrap it in try/catch). Pages are hash routes (`shell/route.ts`).

## Desktop shell (`rust/stl-desktop`)

No library logic and no data commands. `main.rs` has the window, the servers and the local server; `worker.rs`, `programs.rs`
(MeshPeek, the archive program) and `update.rs` the rest. New commands go into `build.rs`'s app manifest; the
launcher capability (`capabilities/launcher.json`) lists what the bundled page may call (the
About window, `capabilities/about.json`, only reads the version), and
server origins get only `SERVER_PERMISSIONS` (`open_folder`, the MeshPeek commands
(`meshpeek_state`, `pick_meshpeek` / `clear_meshpeek` — its program is chosen only in a
file dialog, never named by a page — and `open_in_meshpeek` on a local archive), the archive
program's (`packer_state`, `pick_packer`, `clear_packer`, `open_in_packer`, the same way) and the compute worker's
commands: start/stop/state, its folder's components through `stl-server components`, and
picking its folder, and `install_update`, which takes only a version and builds the GitHub
address itself; runtime capability in `grant`). The worker commands act for the calling
page's origin only; links opening a new window go through `new_window_target` (a granted
server's pages in an app window, other web pages in the default browser, nothing else), and the
main window's own navigation through `navigation_target` (the launcher and granted servers only); component changes run the server binary, never code in the shell. Installer
settings are in `tauri.bundle.json`, merged only by `cargo tauri … --config …` (`build.ps1 -Installer`: one
`tauri build` of shell and server, with `tauri.compile.json` on top, then `tauri bundle`), so plain
builds need neither the web client nor the server built.

## Documentation and versions

Always update the README and the changelog with the changes that are made.
Open work is in `docs/notes/` (`TODO.md` plans *Ask the library*); a finished plan or review is
removed, what stays in force moved to `docs/data-format.md` or here. Commit messages carry no co-author lines.

**Branches:** `main` only receives releases, so it is always the latest release; never commit to
it directly. All work goes into `development`: each new feature (and any change beyond a small
fix) on its own branch from `development` (`feature/<short-name>`, `fix/<short-name>`), pushed,
and offered as a pull request into `development` when finished, with what changed, how it was
checked and its `## Unreleased` notes. Then merge it yourself (`gh pr merge --merge
--delete-branch`) once its checks pass (run them locally: no workflow starts by itself; the `audit` job only reports), first merging
`development` into the branch and resolving conflicts (usually the `## Unreleased` notes, which
keep both sides) when it has moved on.

**Versions:** `<year>.<ISO week>.<N>`: the ISO year and week of the release or build, and `N`
counting that week's releases and installer builds from 0 (`2026.45.0`, `2026.45.1`, … then
`2026.46.0`). Commits do not change the version: each adds its changes under `## Unreleased` at the
top of `CHANGELOG.md` (`python tools/version.py note NOTES.md`): one to three lines on what users notice, the measurements and
reasons in the pull request. **Each local installer build raises
it first:** `python tools/version.py bump` (the notes stay under Unreleased), committed to
`development` as `chore: version <version>` and pushed, then `.\build.ps1 -Installer`. The version
is the same in four places, which only `tools/version.py release` and `bump` change: `rust/Cargo.toml` (`[workspace.package] version`, which the
server reports), `rust/stl-desktop/tauri.bundle.json` (the installer), `web/package.json`, and the
`Version:` line of `README.md`. `web/openapi.json` carries no version.

**Releases:** *Actions → Release → Run workflow* (`.github/workflows/release.yml`) raises the
version, turns `## Unreleased` into `## <version> — <date>`, commits that to development, merges
development into main, tags `v<version>`, builds the installer (`installer.yml`) and the Docker
image (`docker.yml`), and publishes the GitHub release (the version's changelog section as notes)
and `<image>:<version>` / `<image>:latest`. It first runs `tools/audit.py` (`audit` job): a RustSec vulnerability or a high or critical
npm advisory in the shipped web packages, or a critical one in the build tools, stops the release, unless its id is in
`.github/audit-allowlist.txt` with the reason. Its `sign` job (the protected `release` environment, approved
by hand) signs the installer with minisign; the app installs only updates signed by a key in
`stl-desktop/src/update_sig.rs` (`UPDATE_KEYS`; setup and rotation in `docs/releasing.md`). **Nightly** (`nightly.yml`, by hand: its schedule
is disabled on GitHub, as is `meshpeek.yml`'s): the installer on the rolling `nightly` pre-release and
`<image>:nightly` / `<image>:nightly-<commit>`, built with `STL_BUILD="nightly <commit>"`
(`stl_core::BUILD`, shown beside the version). The app's update check reads GitHub's latest
release, which skips pre-releases. In workflows, every action is pinned by commit SHA with
the version as a comment, and the Docker base images by digest (`.github/dependabot.yml` moves them), `permissions: contents: read` is
the default with `write` only on the jobs that need it, and inputs and outputs reach `run:`
scripts through `env:`, never as `${{ … }}` inside the script.
