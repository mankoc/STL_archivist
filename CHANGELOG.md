# Changelog

Notes up to 2026.53.2 were shortened on 2026-12-30. Their full text, with every measurement and API detail, is in the
[earlier changelog](https://github.com/mankoc/STL_archivist/blob/8711f3f/CHANGELOG.md) and on the
[releases page](https://github.com/mankoc/STL_archivist/releases).

## Unreleased

- **Jobs run beside each other**, up to three at once, when they touch different archives: removing files from an archive
  no longer waits for the crawl of another folder, and folders on different drives are crawled at the same time.
- **Check for supports** (*Actions*, or right-click models): a job that unpacks their STL files and finds those with
  print supports by their shape, whatever their names. They count as presupported from then on.
- **More presupported files are recognised by name**: *supported* and *sup* anywhere in a file's name and in many
  spellings (`Pre-supported_arm.stl`, `arm_Sup.stl`, `Suported`), and *unsupported* too (`NonSupport`, `Supportless`).
  *Settings → Maintenance → Check presupport warning* applies it to the models already in the library.
- **False positives of the presupport detection**: right-click a file or folder in the details pane's *Files* tab →
  *Not presupported (false positive)*. The warning and the model's presupports follow, and stay so after crawls and rescans.
- **Remove files from inside an archive** (administrators; off until allowed in *Settings → Archive files*): tick files or
  folders in the details pane's *Files* tab, or right-click a thumbnail → *Mark its file for removal*, or let the button
  under the *Models with presupported stl* warning tick all presupported STL files. A dialog
  lists them, and can first check the shape of presupported files (off unless ticked), to keep those without supports;
  the `.zip`, `.7z` or `.rar` is then written anew, checked and swapped in. The whole old archive always goes to
  the trash folder, which must be set. Solid `.7z` archives are compressed again, several files at once; solid, locked, signed, encrypted and
  multi-part `.rar` archives are refused.
- **Settings → Archive files** is a new tab: sorting and renaming, deleting, removing files from archives, and the trash
  folder, now chosen in the folder dialog.
- **Dotted lines in the trees** (files, folders, filters, model viewer) lead from each folder to what is in it.
- **Details pane:** the tabs no longer cover the text above them; drag the edge between the two parts (or ↑ / ↓).
- **Faster crawls**, 1.2 to 4.4 times in tests, most on SSDs and for archives that hold only models: archives are read
  ahead in fewer, larger requests, JPEGs are decoded at a reduced size, UnRAR starts faster, and pictures of models are
  drawn 6 to 9 times as fast in less memory. *Parallel workers* is as many as the server has processors (up to 32) unless
  you set it, at a low priority. The log ends with where the time went.
- **Faster large libraries** (60,000 models): the Folders tab opens in 0.1 s instead of 0.8 s, a folder's filter pane
  takes 0.06 s instead of 1.8 s, a cell edit shows at once, typo-tolerant search takes about half the time, and
  similar titles are found in 0.5 s instead of 23 s.
- **Backups in seconds instead of minutes,** still ordinary `.7z` files; restoring is faster too.
- **Sidecars** are written only when their content changes, up to eight folders at once.
- **Desktop app:** a local library opens sooner, and the window remembers pane widths, colours and search options (each
  start used to look like a new site).
- **Find a folder:** a search box above the tree in the Folders tab.
- **AI jobs can ask about several models at once** (*Settings → Library → AI tagger*, 1 to 8).
- **Signed updates:** the desktop app installs only updates signed with StlArchivist's release key. Versions up to 2026.52.2
  open the release page instead: install this one by hand.
- **Deleted files and settings are safer:** *Delete files* keeps the record of an archive it cannot find (its drive may be
  away); a damaged `settings.json` is no longer replaced by the defaults on the next save; and crawls leave out a trash
  folder inside a library, so deleted archives do not come back. With the trash folder on but none chosen, *Delete files*
  asks for one instead of deleting for good.
- **Security:**
  - A Windows server no longer opens network paths (`\\host\share\…`) named in a sidecar or by an editor, unless they lie
    in the library's folders.
  - The *OpenAI-compatible endpoint*'s key is removed when its address moves to another server; enter it again.
  - Adding a sync server over plain `http://` warns, and removing one signs out there.
  - One address gets at most two of the four password checks at a time.
  - Debian package: `/var/lib/stlarchivist` is private to the service (use `sudo` to copy backups out), which has fewer
    rights.
- **For server owners:** add `X-Forwarded-Proto` to an nginx set up from the old example, and `cap_drop` and
  `no-new-privileges` to your `compose.yml` if you like. Docker's `latest` moves only once a release is published. A
  `rar.ini` or `.rarrc` no longer affects what the server reads.
- **Fixed:** a folder or archive renamed in letter case only got a second record on Windows (*Find duplicate entries* lists
  old ones); notifications covered *Save* and *Apply*; *Unreadable archive* showed 0 under a filter; stopping an AI job
  listed the question cut short as an error; a job cancelled as it started could run on; a crawl names what an interrupted
  removal of files left behind. On Linux, folders that differ only in letter case are told apart.
- **API:** `/api/filter-tree` has a new `folders` (names, depths, counts per library folder), without `path_counts`,
  `scoped_path_counts`, `scoped_folders` and `new_folders`; a model's images carry `archive_file`; the job
  `remove_archive_files`. `PUT /api/settings/library` is gone: use `PATCH`.
- **Development:** faster tests, Docker and installer builds; stricter Rust lints; long components, files and functions
  split; every shared item documented; a critical advisory in the build tools stops a release. Finished plans and reviews
  are removed: the rules still in force are in `docs/data-format.md`, open work in `docs/notes/`.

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
