# StlArchivist

<p align="center"><img src="resources/logo.png" alt="StlArchivist" width="256" /></p>

**StlArchivist** manages local collections of 3D-printable model archives. It scans folders of
`.zip`, `.7z` and `.rar` files, extracts metadata and thumbnails, and stores everything in a
library database so you can browse, search, tag and de-duplicate your collection without
unpacking anything.

It is a server (`stl-server`, Rust) with a web client (React) that runs in any browser, and
a small desktop app (`stl-desktop`, Tauri) that shows the same client in its own window and
can open a library on your computer without setting up a server.

**Guides:** [using StlArchivist](docs/user-guide.md) · [deploying a server](docs/deployment.md) ·
[the HTTP API](docs/api.md) ·
and in the interface, the **?** button: searchable in-depth help on every feature

Version: 2026.53.11

> The earlier PyQt6 desktop application lives on in the repository's history (and on its
> own branch). This version opens its data directory and, since 2026.43.7, converts it once
> to libraries with relative paths (backing it up first); the earlier application cannot
> open the converted library. Before that conversion it opened the same data directory
> (`stlLibrary.db`, `thumbnails.lmdb/`, `settings.json`). Since 2026.43.10 the model
> database is `models.db`; a data directory holding only `stlLibrary.db` opens as a new,
> empty library (crawl the folders again).

## Features

- **Archive scanning** — crawls folders of archives in parallel using CRC-based
  fingerprints (no decompression needed to notice what changed); moved archives keep their
  record, metadata and thumbnails, even when moved between libraries. A crawl uses every
  processor, at a low priority: other programs and the pages go first. Its log ends with where
  the time went
- **Status bar** — the running job's progress and the number of archives catalogued, on
  every page; a badge on Jobs counts the jobs under way, and a notice (optionally a system
  notification) tells when a job you started ends, with *Open result*
- **Libraries** — named collections of one or more folders (one library over several disks);
  records store paths relative to their folder, in a form that is the same on Windows, Linux
  and macOS, so a folder moves to another disk, mount point or machine (and from Windows to
  Linux) by pointing it at its new place — no re-crawl, nothing lost; folders can sit inside
  one another; paths show as the library's name and the folder in it (*Miniatures › Studio/Dragon.zip*),
  the full path on hover
- **Metadata extraction** — from `info.json` (in the archive, or beside a lone archive), `.url` files and the folder structure
  through [path patterns](#path-patterns)
- **Thumbnails** — up to N images per archive (JPEG; animated GIFs stay animated), stored
  once even when many archives share them; PDF previews with pdfium (can be turned off, and those
  made removed with *Maintenance → Remove PDF images*); archives without images take the picture
  their 3MF, G-code or binary G-code carries, or else a picture drawn on the server of their
  largest model file (STL, OBJ, 3MF…; also for older records with *Maintenance → Render missing
  previews*)
- **Scale, presupport and warning detection** — scales such as `28mm`, `32mm`, `1/35` (a model
  can have several); Lychee / Chitubox / presupported STL detection from file and folder names (many
  spellings of *supported*), and on request from the files' shape (*Check for supports*); warnings for archives
  with presupported STLs, no images, no printable files (STL, OBJ, 3MF, Lychee, CHITUBOX; sliced
  files do not count), nested archives or (optionally) low compression or a file name that does not
  match its folder's path pattern, with *Warning
  details* showing which files trigger each (or that none does any more) and *Files* highlighting them; *Clear warnings* (right-click a row) dismisses
  false positives until the archive is rescanned, and right-clicking a file in *Files* marks it as *Not presupported* for good; the *Warnings* filter selects models by kind of warning
- **First steps** — a new server's Library page welcomes you with *Add library*; filters that match nothing offer
  *Clear filters and search*
- **Browser** — faceted filters (include / exclude per value, has-value groups, counts, long
  lists grouped by first letter) shown as removable chips above the table; the search, filters,
  sort and open model are kept in the address (reload, bookmark, *Copy link*; Back closes a model),
  saved views (search, filters, sort and columns under a name, per user), a thumbnail column of any size with a larger preview,
  ⚠ before titles with warnings, keyboard shortcuts (↑/↓, Space, Enter, Ctrl+M, F2…; ? lists them), a command palette on every page (Ctrl+K: go to a page, crawl a library, back up, open a model by name), a details pane
  that folds away, sums up a multi-selection and divides its height as you drag,
  search in chosen fields (optionally fuzzy: accents ignored, typos tolerated) or by field with boolean operators (`title="batman" OR creator="loot studios"`), a sortable virtualised table with in-place editing (suggesting the values in the library), selectable columns and
  (optionally) rows with warnings highlighted, a *Warning importance* column while filtering by warning (how much data it is about, to fix the
  largest first), paths relative to their library, links in the
  URL column, folders of the filter tree crawled or
  rescanned from their right-click menu, an
  image grid, a detail pane with thumbnails (dragged into order; the first, or one chosen with
  right-click → *Set as cover*, is the cover), downloads and image drag-and-drop, and a
  *Folders* tab listing a folder's archives to select, rescan, mass edit or give the folder a path pattern
  (a crawl marks the models it adds *to check* until someone marks them checked); on small screens the filters slide out and the details open full-screen
- **Archive clean-up** — administrators tick files in the details pane's *Files* tab (presupported copies, wrong
  images) and remove them from inside the `.zip`, `.7z` or `.rar`, after a dialog that lists them; a button
  under the presupport warning ticks all presupported STL files (*Actions → Remove presupported files…* lists those of
  many selected models and removes them in one job), right-clicking a thumbnail ticks the file it was made from, and presupported
  files can be checked for real supports by their shape before they go (off until
  *Settings → Archive files* allows it; the whole archive as it was is always kept in the trash folder)
- **Printing** — a print queue, the prints made (how often, the last date) and a 1–5 rating, set from the
  details pane, the menus, Mass edit or the keyboard, filtered and sorted in the browser
- **Export** — the selection or every model listed, as CSV (for spreadsheets) or JSON, with the
  table's visible columns
- **Editing** — model editor, mass editor (path patterns with a preview and buttons for their tokens, find & replace, tags added or cleared,
  trimming), lookup editors for tags, categories, collections, subcollections, scales, sculptors, releases and
  creators, with *Merge similar* to find and join near-duplicate names
- **Duplicates** — archives sharing STL files (with their sizes, sorted by most shared or by size), archives with similar images (perceptual hash
  or AI embedding, skipping banners shared by many archives), models with equal or similar
  metadata (exact, Levenshtein, Soundex), with side-by-side comparison and a button
  before each archive that deletes its file (to the trash folder, unless that is turned off); *Resolve*
  groups them and keeps one archive per group (largest, newest, most images or in a library),
  for one group or all of them at once after a review
- **Find by Image** — drop a picture to find models whose thumbnails look like it
- **AI tagger** — a local vision model through llama.cpp (Qwen3-VL 4B by default, or Qwen2.5-VL 3B; chosen in
  *Settings → Components*, any GGUF via `ai.model`), a free OpenRouter vision model, or any OpenAI-compatible
  endpoint (Gemini's `gemini-flash-lite-latest` by default), suggests tags, title,
  creator, sculptor, scale, source, year and description (collection and subcollection too when asked); review one by one or
  tag a selection in one job
- **AI metadata check** — *Actions → AI metadata check…* lists problems the AI model sees in the selected models'
  metadata (implausible scales, misspelled names, mismatched titles) with the current and suggested values; ticked suggestions are applied in one click
- **AI fill and pattern in Mass edit** — *AI fill* saves AI data for the whole selection in one job; *Infer with AI*
  proposes the mass edit's path pattern from the selected models' paths
- **AI data** — in the model editor, the same model infers every field it can (also type, date, release,
  collection, subcollection and category), reusing the library's names, for review before saving
- **From web page** — in the model editor, paste a model page's address (Cults3D, CGTrader, Gambody, or any page
  with OpenGraph / schema.org data): tick the fields and pictures to take; the server fetches only public
  addresses, and a page's pasted source works for sites that refuse it
- **Restore removed records** — *Remove from library* and *Remove missing archives* keep what they remove for 30
  days: *Restore* (in the notice, or *Settings → Maintenance → Removed records*) puts the records back with their
  fields, tags and images
- **Excluded folders** — folders inside a library that crawls and monitoring skip; excluding one removes the
  records of its archives (the files stay)
- **Monitored folders** — crawled automatically when their archives change (checked by size
  and date at an interval); archives that vanish are marked missing, and unmarked if they return
- **Maintenance** (*Settings* tabs) — verify archives, re-read links and `info.json`, find moved and duplicate records, search a folder for
  missing archives, remove the records of missing archives, re-check warnings, recompute image hashes and embeddings, prune images,
  compact the database, rescan archives, regenerate thumbnails, delete files to a trash
  folder, sort files into a folder tree by pattern (fields without a value become *unknown*, your own text, or nothing),
  rename files to match their folder's pattern
- **Metadata sidecars** — a `METADATA.7z` per archive folder lets a new library restore its
  records without re-crawling; *Clean sidecars* rewrites stale ones and deletes orphans (one with a
  `metadata.json` over 16 MB or a thumbnail over 50 MB is not imported)
- **Backups, export and import** — database, thumbnails and settings in one `.7z`, by hand or
  on a daily or weekly schedule that keeps the last few; import one
  on another server (or this one) from *Settings*, each library folder mapped to its place
  there; restore offline with `stl-server restore`
- **Sync** — pull another server's library into this one, or push this one to it, with
  folder rules for both sides; after the first sync only the changed rows and new
  thumbnails travel
- **Users** — viewer, editor and administrator roles; a viewer or editor can be limited to the models a
  filter finds (*Views → Limit a user to these models…*) and kept from downloading archives; per-user preferences (up to 200 settings of
  2 MB in all per user); a sign-in lasts 30 days unused and 90 days at most, a password change
  signs the user out everywhere else, and *Settings → Account → Sign out everywhere else* does
  it on request
- **Statistics** — totals, rankings and the distribution of any column
- **Model viewer** — the 3D models inside an archive (STL, OBJ, PLY, 3MF, Lychee, CHITUBOX, `.ags`)
  in the browser, with the renderer of [MeshPeek](https://github.com/mankoc/meshpeek)
  (WebGPU or WebGL2): a folder tree of the files, several shown together, per-file colour,
  material and wireframe, the colours files bring (STL, PLY, OBJ polypaint, 3MF; a *File colours* switch), a view cube; in the desktop app, **Open in MeshPeek** when it is installed (found
  on the `PATH` or in Program Files, or chosen in *Settings → Account*)
- **Open in packer** (desktop app) — opens a model's archive in an archive program: PeaZip
  or 7-Zip when installed, or the program chosen in *Settings → Account*
- **Update check** — off until you turn it on in *Settings → Account*: a banner announces a
  new GitHub release, and on Windows the desktop app can download and install it (only an
  installer signed with the release key, see [docs/releasing.md](docs/releasing.md))

## Installation

### Windows installer

The [Releases](../../releases) page has `StlArchivist_<version>_x64-setup.exe`: the desktop
app with the server and the web client. It installs for the current user and needs no
administrator rights (Windows 10 and 11 ship the WebView2 runtime it uses).

### Linux packages (.deb)

Each release also has two Debian packages (amd64; Debian 12, Ubuntu 22.04 and newer):

- `stlarchivist-server_<version>_amd64.deb`: the server and its web client, run as the
  `stlarchivist` systemd service on port 8770, with its library in `/var/lib/stlarchivist`.
  `sudo apt install ./stlarchivist-server_<version>_amd64.deb`, then open
  http://127.0.0.1:8770 on that machine to create the first administrator. Settings such as
  `STL_BIND=0.0.0.0:8770` (to reach it from the network) go in `/etc/default/stlarchivist`.
  The service runs as the `stlarchivist` user, which needs read access to your archive folders.
- The desktop app's package, with the server and the web client inside (it needs WebKitGTK,
  which `apt` installs with it).

Releases, the installer and the packages are built by GitHub Actions (see *Development and
releases* below).

### From source

You need [Rust](https://rustup.rs) (on Windows with the Visual Studio C++ Build Tools) and
[Node.js](https://nodejs.org) 24.

```powershell
# Windows: the web client, the server and the desktop app (release build)
.\build.ps1
# ... and the installer (rust\target\release\bundle\nsis\)
cargo install tauri-cli --version 2.12.3 --locked
.\build.ps1 -Installer
```

Or double-click **`build-installer.bat`**: it finds Node.js (on `PATH`, in `NODE_HOME` or its
usual folders), installs the Tauri CLI when missing, builds the installer and shows where it
is. `build-installer.bat --no-pause` does the same unattended (for a scheduled task; exit
code 0 on success).

```bash
# Linux / macOS
./build.sh             # everything (the desktop app needs WebKitGTK on Linux)
./build.sh --server    # only the web client and the server, for a headless host
```

The model viewer's WebAssembly is committed (`web/src/viewer/wasm`), so building needs no
WebAssembly tools. After changing `rust/stl-viewer` or the MeshPeek tag,
regenerate it with `npm run gen:viewer` (in `web/`; needs `rustup target add
wasm32-unknown-unknown` and `cargo install wasm-bindgen-cli --version 0.2.129`).

The binaries end up in `rust/target/release`. Keep `stl-server` beside `stl-desktop`; the
server finds the web client in `web/` beside it, or in `web/dist` of the checkout.

### Docker

The Docker files are in `docker/`: `docker/Dockerfile` builds the server and the web client
with pdfium and ONNX Runtime (see the comments at its top), and `docker/compose.yml` runs
the Docker Hub image (see *Option C: Docker* in `docs/deployment.md`). Build from the
repository root:

```bash
docker build -f docker/Dockerfile -t stlarchivist .
docker run -d --name stl -p 8770:8770 -v /srv/stl-data:/data -v /srv/STL:/library:ro stlarchivist
docker exec -it stl stl-server create-admin admin
```

The image has a health check (`stl-server health`, which asks the server's
`/api/auth/status`), so `docker ps` shows whether the server answers.

Or use Docker Compose with `docker/compose.override.yml` to customize paths for your setup.
Create or edit `docker/compose.override.yml` with your data and library paths:

```yaml
services:
  stlarchivist:
    image: mankoc/stlarchivist:latest
    container_name: stlarchivist
    restart: unless-stopped
    cap_drop: [ALL]
    security_opt: ["no-new-privileges:true"]
    ports:
      - "8770:8770"
    volumes:
      - /home/user/stlarchivist-data:/data
      - /mnt/archive1:/library
      - /mnt/archive2:/library2
    environment:
      STL_LOG: info
```

Then:

```bash
cd docker
docker compose up -d
docker compose exec stlarchivist stl-server create-admin admin
```

Update with `docker compose pull && docker compose up -d`.

## Running

### Desktop app

Start `stl-desktop` (or *StlArchivist* from the Start menu). Its start page offers:

- **This computer** — pick a data directory (by default `%LOCALAPPDATA%\stlLibrary` on
  Windows) and **Open**. The app starts a server for that window on a local port (the same
  each time, unless something else uses it) and stops it when the window closes.
- **Servers** — add `http://host:8770` to connect to a server elsewhere; the list is
  remembered, one entry per server (adding one again, under any spelling of its address,
  replaces its entry and keeps its name unless you type another).

When the app starts it opens the library opened last, local or on a server. Untick **Open
the last library when the app starts** on the start page to choose each time.

A library on this computer needs no sign-in: the app signs in by itself, as the administrator
`local` (made the first time; other accounts still work as before). It hands its server a
one-time secret in the environment and trades it for a session from the server's own machine,
so nothing else can use it. Tick **Ask for an account in the local library** on the start page
to sign in as with any server (from the library's next start). A server elsewhere asks for an
account as always: the first time a library is opened you create its administrator account. *File → Switch
server…* (Ctrl+L) returns to the start page; Ctrl+R reloads; *Help → StlArchivist Help* (F1) opens the help
pages (the user guide on the start page), *Help → Changelog* the changelog in your browser; *Help → About StlArchivist*
shows the app's version and creator (the window's title shows the version too: the app's on
the start page, the server's once connected). Inside the app, the detail pane can show an
archive's folder in the file manager.

### Server

```bash
stl-server --data-dir D:\STL_DB --bind 127.0.0.1:8770
```

Open `http://127.0.0.1:8770/`. On first start, create the administrator from the server's own
machine (in the browser, or `stl-server create-admin NAME` on a headless host; the password
comes from `STL_ADMIN_PASSWORD` or is asked for). Put the server behind an HTTPS reverse proxy
before exposing it beyond `127.0.0.1`; the proxy must pass WebSocket upgrades and the original
`Host` header ([docs/deployment.md](docs/deployment.md#https-and-remote-access)).

A library can be open in one process at a time: a second server (or the desktop app's local
server) on the same data directory is refused.

Ctrl-C, or SIGTERM (`docker stop`, `systemctl stop`), stops the server within a few seconds:
the running job stops at its next checkpoint (the next crawl goes on from there), queued jobs
are cancelled, and the `METADATA.7z` sidecars of the latest edits are written first.

### First steps

1. **Libraries → Add library**: browse to your archive folder, set a path pattern if your folders
   follow one, and **Crawl**. Jobs run in the server, up to three at once on different archives; the page can be closed. *Jobs* pauses,
   continues and stops them.
2. **Library**: filter, search, edit; the columns icon (right end of the table header) chooses
   the table's columns, the images icon shows a grid. Select models (click, Ctrl+click,
   Shift+click, a row's checkbox, or the header's checkbox / Ctrl+A for all) for *Mass edit* or
   *Actions* (AI tagger, clear warnings, rescan, thumbnails, sort files and rename to match the pattern when the settings allow them, delete files, remove),
   or right-click them for the same actions and, for one model, its archive (download, open,
   copy path). In the filter tree, a folder opens on a click and filters on a double-click.
3. **Libraries → Update all** (or **Update all** in the status bar of any page) re-crawls every library later, keeping the records of archives moved
   between libraries and removing those of archives that are gone.
4. Or let the server keep up: **Monitor** on a library folder **monitors** it. The server
   compares it with the library every 30 minutes (*Settings → Library*) by file size and
   date, and crawls it when archives were added, changed or removed. Removed archives are
   marked missing; *Settings → Maintenance → Remove missing archives* deletes their records.

## Server configuration

`<data dir>/server.json` (all keys optional), then environment variables, then the command
line:

```json
{
  "bind": "0.0.0.0:8770",
  "roots": ["D:/STL"],
  "path_map": [{"server": "D:/STL", "client": "\\\\nas\\stl"}],
  "unrar": "C:/Program Files/WinRAR/UnRAR.exe",
  "pdfium": "C:/libs/pdfium.dll",
  "onnxruntime": "C:/libs/onnxruntime.dll",
  "web_dir": "C:/stlLibrary/web",
  "ai": {"llama_server": "...", "model": "...", "mmproj": "...", "gpu_layers": 99}
}
```

| Setting | Environment | Purpose |
|---|---|---|
| `--data-dir` | `STL_DATA_DIR` | Library data directory |
| `bind` / `--bind` | `STL_BIND` | Address and port (default `127.0.0.1:8770`) |
| `roots` | | Folders editors may browse and crawl (administrators: anywhere; libraries count too) |
| `path_map` | | How clients see the server's paths (for *Open folder* and *Copy path*) |
| `unrar` | `STL_UNRAR_PATH` | UnRAR for compressed `.rar` members (default: the one *Settings → Components* downloads, else `unrar` on `PATH`). It runs with `-@` (no list files) and `-cfg-` (no configuration file: a `rar.ini` or `.rarrc` of yours is not read), so it must know both switches, as UnRAR 7.23, the one downloaded, does; in crawls, which keep every processor busy themselves, also with `-mt1` (one thread) if it takes it. A run stops once it printed what was asked for, or after a minute plus a second per 10 MB it decodes |
| `pdfium` | `STL_PDFIUM_PATH` | pdfium for PDF previews ([builds](https://github.com/bblanchon/pdfium-binaries), 8230), run in a helper process with a time and memory limit |
| `onnxruntime` | `ORT_DYLIB_PATH` | ONNX Runtime 1.17+ for AI image embeddings |
| `web_dir` | `STL_WEB_DIR` | The built web client |
| `ai.url` | `STL_AI_URL` | A running OpenAI-compatible model server for the AI tagger |
| `ai.openrouter_url` | | OpenRouter's API base for the AI tagger (default `https://openrouter.ai/api`; for a proxy) |
| `trusted_proxies` | `STL_TRUSTED_PROXIES` | Reverse proxies (addresses or ranges) whose forwarded client address counts for sign-in limits |

Library settings (thumbnails per model and size, crawler warnings, sidecars, file deletion
and sorting, AI temperature, …) live in `<data dir>/settings.json` and are edited on the
**Settings** page by administrators. A save changes only the settings it names
(`PATCH /api/settings/library`), and is refused when the file changed since the page read
it (`If-Match` with the `ETag` the settings came with) or is damaged.

### AI features

Administrators can download everything below, and UnRAR, from *Settings → Components*
(Windows x64 and Linux x64; checked by SHA-256, UnRAR on Windows by RARLab's signature). Where a GPU helps, the page offers it and
picks the default from the GPUs it finds: the AI tagger's runtime with CUDA (Windows, NVIDIA),
and ONNX Runtime with DirectML (Windows, any DirectX 12 GPU) or CUDA (Linux, NVIDIA; CUDA 12
and cuDNN 9 must be installed). To install by hand:

- **AI tagger** — needs llama.cpp's `llama-server` and a vision GGUF model with its mmproj
  (`Qwen3VL-4B-Instruct-Q4_K_M.gguf` and `mmproj-Qwen3VL-4B-Instruct-F16.gguf`, from
  [Qwen/Qwen3-VL-4B-Instruct-GGUF](https://huggingface.co/Qwen/Qwen3-VL-4B-Instruct-GGUF), or the older
  Qwen2.5-VL-3B files). *Settings → Components* can keep both installed and switches between them.
  Put them in `<data dir>/ai/bin` and `<data dir>/ai/models` (the layout the earlier desktop
  app's AI setup created) or point `"ai"` at them. The server starts `llama-server` on first
  use and stops it after ten idle minutes.
- **AI tagger on OpenRouter** — instead of a local model: *Settings → Library → AI tagger → OpenRouter*,
  pick a model (the free ones that read images are suggested from openrouter.ai; paste any other model's slug,
  such as `qwen/qwen2.5-vl-72b-instruct`, or its page address; paid models are charged to the key) and save an
  [OpenRouter API key](https://openrouter.ai/keys). The key is kept in `<data dir>/server.db`, never in
  `settings.json` (which travels in backups and syncs), and is never shown again. The thumbnails and prompts go to
  OpenRouter and its model provider; free models have daily request limits. Compute workers are not used then.
- **AI tagger on an OpenAI-compatible endpoint** — *Settings → Library → AI tagger → OpenAI-compatible endpoint*:
  a model name (default `gemini-flash-lite-latest`), the endpoint's base address (requests go to
  `<address>/chat/completions`; empty means Google's `https://generativelanguage.googleapis.com/v1beta/openai`, or
  use e.g. `https://api.openai.com/v1` or a local server's) and its API key (for Gemini from
  [Google AI Studio](https://aistudio.google.com/apikey)). The address and key are kept together in
  `<data dir>/server.db` and only administrators set them, so a key only ever goes to the address saved with it:
  moving the address to another server removes the key.
  The thumbnails and prompts are sent there; compute workers are not used then.
- **Several models at once** — *Models asked about at once* in the same place (1 to 8, default 1) makes *Process all*,
  *AI fill* and the metadata check faster with a hosted model that allows more requests per minute, with several
  compute workers, or with memory to spare on the graphics card: `llama-server` is started with room for 8,192 tokens
  for each question at once (about 1.2 GB with Qwen3-VL-4B, 0.3 GB with Qwen2.5-VL-3B).
- **AI image embeddings (CLIP)** — needs ONNX Runtime and the CLIP image encoder at
  `<data dir>/models/clip_image_encoder.onnx` (or `STLLIBRARY_CLIP_MODEL`): `onnx/vision_model.onnx`
  from [Xenova/clip-vit-base-patch32](https://huggingface.co/Xenova/clip-vit-base-patch32).
  Then run *Settings → Maintenance → Compute missing embeddings*; the AI method appears in *Find by
  Image* and *Duplicates*. The encoder runs on a GPU when the ONNX Runtime build supports
  one for the GPUs found (DirectML; CUDA, MIGraphX, ROCm or OpenVINO on Linux), else on the
  CPU; the components card shows which.
- **Compute workers** — a server on a machine without a GPU can let a computer with one do
  the embeddings and tagging: in the desktop app, *Settings → Workers → Use this
  computer for AI*; the same card downloads the models into a folder of that computer you
  choose. With `"compute": "workers"` (or `STL_COMPUTE=workers`) the server never
  runs the models itself and its jobs wait for a worker. A worker signs in with a session of
  its own that opens only the worker connection; *Settings → Workers → Worker sessions* lists
  them (editors their own, administrators everyone's) and ends one (a password change ends the
  user's: start the worker again). A worker re-encodes the images a
  server sends before its model sees them. See the deployment guide.

### Backups and restore

Administrators back up from *Settings → Backups*; backups are kept in
`<data dir>/backups`. To restore, stop the server (and close the desktop app) and run:

```bash
stl-server restore D:\STL_DB\backups\stlLibrary_backup_<time>.7z --data-dir D:\STL_DB
```

The files it replaces are moved to `pre-restore-<time>` in the data directory.

To copy a library to another server (from the desktop app to a Docker server, say), click
*Export library* there and *Import library…* on the other server (*Settings → Backups &
transfer*). The import shows the package's folders and checks each at the root you give it
on that server. It then replaces that server's library while it runs, after backing it up;
user accounts stay. A package whose records point outside their library folders, or at anything
but an archive, is refused, and so is one whose database is damaged or carries what this
version does not make and that would act on later writes (triggers, views, changed tables), or
whose settings the settings page would refuse. Extra tables and indexes are left out, and only
the settings this server knows are taken. Syncs are checked the same way.

To keep two servers alike, use *Sync with other servers* on the same tab instead.

- Add the other server once: its address, and one of its administrators, to sign in.
- Give it folder rules (`D:\Minis` here is `/library` there).
- **Pull** makes this library a copy of the other's; **Push** does the reverse.
- Each sync shows where the folders go and asks you to type `REPLACE`. Only the thumbnails
  the receiving side lacks are sent and written.
- When only the changes are sent, only new or moved archives are looked for on the disk; the others count as
  *unchanged*. The job's log says how long each step took.

### Known limitations

Compared with the earlier desktop application, which could fall back to Python libraries:

- an archive the built-in readers refuse is skipped (its fingerprint falls back to its size
  and date) rather than read another way;
- CMYK JPEG and tiled ("grid") AVIF images get no thumbnail (other AVIF images do);
- the interface is in English only.

## Path Patterns

Crawls, the mass editor and *Sort files* read and write folder paths with `{token}`
placeholders. **Infer with AI** in the crawl dialogs asks the AI model for a pattern from the archive paths
below the folder and the library's known names. Right-click a folder → **Set pattern…** keeps a pattern for it (*Save and apply…* then opens Mass edit on its
archives, to replace the values an older pattern read after checking them); with
the file name check on (*Settings → Library → Warnings*), archives whose name is not the one the pattern's last part
gives (`{date} - {title}` → `2025-11 - model a.zip`) get a warning. *Sort files* names files by the pattern of the
folder they go to, and keeps the one you type for folders without one; *Rename to match pattern…* renames archives in
place.

| Placeholder | Aliases | Maps to |
|---|---|---|
| `{source}` | | Distribution / shop name |
| `{creator}` | `{author}` | Creator / designer name |
| `{title}` | `{name}` | Model title |
| `{date}` | `{month}` | Release date (`YYYY-MM` or `YYYY`) |
| `{sculptor}` | | Sculptor |
| `{collection}` | `{category}` | Collection |
| `{subcollection}` | `{subcategory}` | Subcollection / variant |
| `{release}` | | Release / bundle name |
| `{sequence}` | | Position in a series |
| `{url}` | | Source URL |
| `*` | | Ignored segment (any value) |

`{token:n}` uses only the first *n* characters: `{creator:1}/{creator}/{title}` renders creator
`Sanix` as `S/Sanix/<title>`. For archives organised as
`/ArtistName/2024-01 Some Release/model_name.zip`, use `{sculptor}/{release}/{title}`.

## Project Structure

```
stl_database/
├── build.ps1, build.sh      # Build the web client, the server and the desktop app
├── build-installer.bat      # Builds the Windows installer unattended (wraps build.ps1)
├── docker/                  # Server image (Dockerfile) and a sample compose.yml
├── rust/
│   ├── stl-core/            # The library: archives, metadata, rules, thumbnails, storage, crawler
│   ├── stl-server/          # HTTP + WebSocket API (axum), jobs, accounts, AI, backups
│   ├── stl-desktop/         # Desktop app (Tauri): launcher page and window on a server
│   ├── stl-proc/            # Child processes that end with their parent
│   └── stl-viewer/          # The web client's model viewer: meshpeek-render in WebAssembly
├── web/                     # Web client (React, TypeScript, Mantine, TanStack)
├── resources/               # Application icon (the dragon; copies in rust/stl-desktop/icons, rust/stl-desktop/ui and web/public) and logo.png (the README's)
├── tools/api_doc.py         # Writes docs/api.md (the API reference) from web/openapi.json
├── tools/version.py         # Raises the version everywhere and adds its changelog section
└── docs/                    # Guides, API reference, data format, open work (notes/)
```

For users: [docs/user-guide.md](docs/user-guide.md). For installing a server (Linux,
Docker, Windows, HTTPS, configuration, backups): [docs/deployment.md](docs/deployment.md).
Developer notes are in [CLAUDE.md](CLAUDE.md), the rules of the data directory in
[docs/data-format.md](docs/data-format.md), and open work in [docs/notes/TODO.md](docs/notes/TODO.md).

## Development and releases

Work happens on the `development` branch: each feature on its own branch, merged into
`development` through a pull request. `main` only receives releases. A release (*Actions →
Release*) first stops on a known vulnerability in the dependencies (`tools/audit.py`, see
[docs/releasing.md](docs/releasing.md)), then raises the version, merges `development` into
`main`, tags it and publishes the Windows installer on GitHub (signed) and the Docker image
(`<version>` and `latest`). **Nightly builds**
of `development` (*Actions → Nightly*) are on the rolling
[`nightly` pre-release](https://github.com/mankoc/STL_archivist/releases/tag/nightly) and on
Docker Hub as `:nightly`; they show "nightly <commit>" beside the version and are never
offered as updates.

No workflow runs by itself: the checks (*Server, web client and desktop shell*), Debian packages
and Nightly run only from *Actions*, and the nightly and MeshPeek schedules are disabled on GitHub.

Before a pull request, run every check with `.\tools\check.ps1` (Windows) or `./tools/check.sh`:
the Rust tests and clippy, the web client's tests, lint and type check, and whether
`docs/api.md` is current, one after another. It ends with a summary to paste into the pull
request and exits 1 when a check failed; `check.ps1 web` (or `rust`, `api`) runs only those
parts. On Windows it finds Node.js, Python and the Windows SDK's `rc.exe` when they are not on
`PATH`. To run it before every push: `git config core.hooksPath tools/hooks` (a push that only
deletes branches is not checked; `git push --no-verify` skips it once).

A browser smoke suite runs by hand: `npm run build` and `cargo build -p stl-server`, then
`npm run e2e` in `web/` (Playwright, in the installed Edge or Chrome): a server on a temporary data
directory with fixture archives — sign in, crawl, search, filter, mass edit, the model viewer, a setting.
For a large library, `python tools/large_library.py make DIR` builds a synthetic one (50 000 models,
200 000 images by default) and `python tools/large_library.py measure DIR` times the server's answers to
the Library page against targets; `E2E_DATA_DIR=DIR npm run e2e -- large` times the page itself.

## License

This project is licensed under the [Creative Commons Attribution-NonCommercial-ShareAlike 4.0 International License](https://creativecommons.org/licenses/by-nc-sa/4.0/) (CC BY-NC-SA 4.0).

You are free to share and adapt this work for non-commercial purposes, provided you give appropriate credit and distribute any derivative works under the same license.
