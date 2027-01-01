# Changelog

Notes up to 2026.53.2 were shortened on 2026-12-30. Their full text, with every measurement and API detail, is in the
[earlier changelog](https://github.com/mankoc/STL_archivist/blob/8711f3f/CHANGELOG.md) and on the
[releases page](https://github.com/mankoc/STL_archivist/releases).

## Unreleased

- **Faster syncs:** the receiving server writes only new thumbnails and changed references, and when only the changes
  are sent, looks on the disk only for new or moved archives. The job log says how long each step took. Update both servers.
- **Image column of any size:** drag its header's right edge to make the thumbnails and rows larger or smaller. The browser
  remembers it.
- **Outdated warnings say so:** a presupport or nested archive warning that no file matches any more is shown as out of date.
- **Remove presupported files from many archives at once:** select the models, then *Actions → Remove presupported
  files…*. A dialog lists each archive's files, to untick or look at in the model viewer, and one job removes them.
- **Warning importance:** filter by a warning and the table gets a column with how much data it is about, such as the size of
  the presupported files or nested archives. Sort by it to find the archives most worth fixing.
- **Show a user only part of the library:** filter the Library page, then choose *Views → Limit a user to these models…*.
  That viewer or editor sees only what the filter finds, as the library changes. *Settings → Users* shows and removes
  limits. Choose the folders they may see: a folder that is left out cannot limit a user.
- **Edit and Download switches per user** in *Settings → Users*: a viewer or editor can be kept from editing (they become
  a viewer) or from downloading and opening the archives.
- **Downloads and syncs no longer hang:** one that receives nothing for a minute fails, and *Stop* works on it. Before,
  a lost connection could hold up every other job until the server was restarted.
- **A failed scheduled backup** is tried again the next day, not every minute.
- **Search in folder…** skips an archive that already has a record of its own and finds the others, instead of failing.
- **Sort files** shortens names a disk cannot take, and avoids names Windows reserves, such as `Con`.
- **Less memory on small servers:** cancelled model viewer loads and sign-ins no longer pile up.

## 2026.53.9 — 2026-12-31

- **Remove files from inside an archive**, such as presupported files or wrong images. The original goes to the trash
  folder. Administrators only; allow it in *Settings → Archive files*.
- **Better presupport detection**, by file name and by the model's shape.
- **Faster:** crawls run 1.2 to 4.4 times as fast in our tests, large libraries respond sooner, and backups take seconds.
- **Up to three jobs at once**, when they work on different archives.
- **Safer deleting:** records stay when a drive is disconnected, and trashed archives do not come back.
- **Easier browsing:** folder search, dotted lines in the trees, and a details pane you can resize.

**Server owners:** if your nginx setup follows our old example, add `X-Forwarded-Proto`. In API scripts, replace
`PUT /api/settings/library` with `PATCH`.

## 2026.52.2 — 2026-12-27

**Finding and fixing models**

- **Folders tab** in the Library's filter pane (it was Tools → Folders): a folder's archives in the table or grid, to
  select, rescan, mass edit or give a pattern.
- **To check:** crawls mark the models they add until someone marks them checked; *Only archives to check* narrows the tree.
- ***Set pattern… → Save and apply…*** opens Mass edit on the archives that use the pattern, with every change shown first.
  Mass edit now replaces existing values by default. Buttons under pattern fields add tokens.
- **Address and views:** search, filters, sort and the open model are in the address (Back, bookmarks, *Copy link*);
  *Views* saves them under a name.
- **Command palette** (Ctrl+K), Ctrl- and Shift-click in the image grid, **Export** to CSV or JSON.
- **Print queue, prints and rating,** with filters, columns and keys (P, Shift+P, 0–5).
- **Import from a web page** in the model editor: title, creator, tags and pictures of a model's page, for review.
- **Resolve duplicates in one step:** one archive per group is kept by a rule, the others are deleted in one job.

**Pictures and viewer**

- Archives without images get the picture their 3MF or G-code carries, else one drawn of their largest model file. 3MF
  counts as a printable file.
- The viewer shows the colours files bring (MeshPeek 0.5.17), with a *File colours* switch.
- Warnings say how large the files behind them are, and explain from the stored file list.

**Safety**

- **Restore removed records** for 30 days (*Settings → Maintenance → Removed records*).
- **Scheduled backups,** daily or weekly, keeping the last few.
- Moving files never replaces one, and a crawl no longer deletes a new image's thumbnail.
- A save of the library settings changes only what you changed (`PATCH /api/settings/library`; `PUT` stays for one release).
- A presupport pattern that gives up on a name no longer costs the archive its other warnings.

**Jobs, desktop and server**

- A badge and notices for jobs that end; system notifications on request.
- The desktop's local library opens without a sign-in; the start page can turn that off.
- Archive downloads resume; the Docker image has a health check (`stl-server health`); idle connections are closed.

**Security**

- WebSockets, first-run setup and imports are closed to other sites and crafted packages; a reverse proxy must pass the
  original `Host`. Records name only `.7z`, `.zip` and `.rar` files inside their library.
- Failed sign-ins count per name and address: behind a proxy, list it in `trusted_proxies`. Sign-ins end after 90 days,
  and a password change signs you out everywhere else, compute workers included.
- PDF and AVIF pictures are decoded in helper processes; UnRAR, sidecars and archive reads have limits.
- Security headers, signed installers, an audit that stops releases, and dependency updates.

## 2026.50.3 — 2026-12-13

- **PDF thumbnails can be turned off** (*Settings → Library → Crawler*); *Maintenance → Remove PDF images* deletes
  those made.

## 2026.50.2 — 2026-12-12

- **Library page:** an Image column, ⚠ with the reasons beside titles, active filters as chips, a summary for several
  selected models, and keyboard shortcuts (**?** lists them).
- **Paths show the library's name** and the folder in it; the full path is on hover and when copied.
- **Simpler navigation:** *Library*, *Libraries*, *Jobs* and a *Tools* menu; Lookups is *Settings → Tags & names*, folder
  patterns are on the Libraries page. Small screens have a layout of their own.
- **Libraries page:** labelled buttons, each folder's last crawl, patterns grouped.
- A welcome panel, Save bars that stay in sight, statistics tiles that open the library filtered. Actions that are not
  allowed are hidden.

## 2026.50.0 — 2026-12-11

- **File name check** (off by default): warns about archives whose name does not match their folder's pattern; *Rename to
  match pattern…* fixes them.
- ***Set pattern…*** keeps a folder's pattern without crawling, for several folders too. *Sort files* follows folder
  patterns and suggests one.
- **Update all** can be started from every page.

## 2026.48.4 — 2026-11-26

- The AI tagger judges collections from the image tags too. The image grid has a size slider, sorting and a choice of
  details.

## 2026.48.3 — 2026-11-26

- The AI tagger can suggest collection and subcollection; placeholders such as "(no change needed)" are no longer saved.
- *Lookups* deletes several values, or all unused ones, on every tab.

## 2026.48.2 — 2026-11-26

- **Fixed:** a sync damaged the CLIP index's row ids, which broke Find by Image and deletions (repaired on opening); a tag
  listed twice in different case lost the archive.

## 2026.48.1 — 2026-11-25

- ONNX Runtime comes from NuGet, as its GitHub repository is gone. Mirrors need the new files.

## 2026.48.0 — 2026-11-25

- **Image order and cover:** drag images into order; right-click → *Set as cover*. Maintenance keeps the order.
- **A stopped crawl deletes no records** it did not get to; inner library folders keep their exclusions and patterns.
- **Safer server:** limits for GIFs and link files, rate-limited password changes, an `X-Requested-With` check on
  changes, and tokens that connect only a compute worker. Unknown job options are refused.
- **Fixed:** thumbnails lost to a reused image id or a failed write; `_` and `%` taken as wildcards in filters; the desktop
  window freezing while a library starts, and its black page after *Switch server…*.
- No workflow starts by itself any more.

## 2026.46.2 — 2026-11-15

- **Search by field:** `title="batman" OR creator="loot studios"`, with `AND`, `OR`, `NOT` and parentheses.
- **Excluded folders** that crawls and monitoring skip. The low compression warning works in filters and *Rescan*.

## 2026.46.1 — 2026-11-12

- **More from the AI:** *AI data* in the model editor, *AI fill* in Mass edit, path patterns inferred from the paths, and a
  metadata check whose suggestions can be applied.
- **Choice of model:** Qwen3-VL 4B is the default; OpenRouter or any OpenAI-compatible endpoint can be used instead.
- **Mass edit:** typed tags are added; *Clear* replaces them. MeshPeek 0.5.10 in the viewer.

## 2026.46.0 — 2026-11-09

- **Releases and nightly builds:** `main` receives only releases; Debian packages for the server and the desktop app.
- **Details pane** in three tabs: Images, Details, Files. The library keeps its state while you visit other pages.
- **Changed:** a folder's path pattern is for the archives directly in it; sub-folders need their own.
- **Fixed:** monitored folders stopped being checked; a stopped server did not write its last sidecars; a sidecar or an
  upload could name any image on the server.
- Much faster tag deletion, merging and filtering. `.jfif` images are read. A new icon, the dragon.

## 2026.45.0 to 2026.45.41 — 2026-11-02 to 2026-11-06

- **Path patterns per folder,** kept and used by later crawls and *Rescan*; samples while typing one.
- **Library page:** one *Actions* menu and a full right-click menu, suggestions while editing, sorting by date, filter
  values grouped by letter, a resizable filter pane, rows highlighted by warning, crawl or rescan of a folder from the tree.
- **Merge similar** names in Lookups, with Sculptors and Releases tabs. *Sort files* chooses what missing fields become.
- **Duplicates** can delete an archive from the results. *Check for updates*, and *Open in packer*, in the desktop app.
- **Viewer:** `.ags` support projects, MeshPeek 0.5.8 and 0.5.9. MeshPeek's crates come from its own repository.
- **Safety:** *Sort files* no longer overwrites files; crawls no longer take what they cannot see for deleted; an unreadable
  member costs only itself; a damaged ZIP or a `.lys` file can no longer crash the server or open other files.
- **Speed:** far less memory in crawls, *Generate Thumbnails* nine times as fast, faster filters and RAR reading.
- Renaming or merging a tag, creator or other value updates the sidecars. Custom presupport patterns take any regular
  expression.

## 2026.44.0 to 2026.44.18 — 2026-10-26 to 2026-11-01

- **Sync with other servers** (pull and push, sending only what changed) and **export / import of a library** with its folders
  mapped to their new places.
- **Jobs** can be paused; a crawl lists what it added, updated and deleted.
- **Links and `info.json`** beside an archive or one folder up are read, and URLs are stored (they were lost before).
- **Search options** with a choice of fields and typo tolerance; *Sort files* takes a folder's other files along and keeps
  patterns.
- **A local library starts in a second** instead of minutes, and the last one opens by itself.
- Sidecars alone describe a copied folder; columns can be reordered; the Docker image is on Docker Hub, its files in `docker/`.
- **Fixed:** archives with accented names reported missing; nothing could be dragged in the desktop app.

## 2026.43.0 to 2026.43.21 — 2026-10-20 to 2026-10-25

- **The program is called StlArchivist** (it was stlLibrary). Versions are `<year>.<ISO week>.<N>`.
- **Libraries** with paths relative to their folders, so that a library can move to another disk, machine or system. Older
  databases are converted once, after a backup, and the PyQt application can no longer open them.
- **The database is `models.db`** (2026.43.10): a directory holding only `stlLibrary.db`, and backups made before, are not
  read. Crawl the folders again.
- **Model viewer** with MeshPeek's renderer: folder tree, several files at once, materials, view cube, file information, and
  a view added to the model's images.
- **Monitored folders, compute workers** (AI on another computer) and CLIP on the GPU.
- **Every archive's file list** is stored. AVIF images get thumbnails; UnRAR is a downloadable component.
- **Built-in help,** a status bar, accent colours, *Clean sidecars* and *Compact database*.
- **Fixed:** crawls on Linux found nothing in subfolders; every crawl read archives and sidecars again that had not
  changed; images over 2 MB were refused.

## 2026.25.0 to 2026.28.0 — 2026-10-19 to 2026-10-20

- **The Rust server, web client and desktop app** replace the PyQt6 application, which stays in the git history: accounts
  with roles, jobs with live progress, mass editing, duplicate finders, Find by Image, the AI tagger, sidecars and backups.
- Run *Recompute image hashes* once on a library from the older application: perceptual hashes have a new format.
- AI and other components are downloaded from the interface (2026.28.0); more table columns (2026.27.0); installers are built
  on GitHub (2026.26.0).

## 2026.17 to 2026.24 — 2026-04-26 to 2026-06-15

- The earlier desktop application (Python, PyQt6): see the
  [earlier changelog](https://github.com/mankoc/STL_archivist/blob/8711f3f/CHANGELOG.md).
