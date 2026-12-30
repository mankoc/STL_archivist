# Changelog

## Unreleased

- **Signed updates:** the desktop app now trusts StlArchivist's release keys, so it installs an update only when
  the installer carries a valid signature from one of them. 2026.52.2 was the first release signed with them;
  builds without the keys (2026.52.2 and older) still send you to the release page to update.
- **Network paths on a Windows server:** a downloaded folder's `METADATA.7z` can name a picture on another computer
  (`\\host\share\…`), and opening it at full size made the server connect there, which may offer that computer the
  server's Windows account. The server now refuses such a path without looking it up, unless it lies in the model's
  library folder. The same goes for a folder an editor names outside the library's folders; administrators can still
  add a network share.
- **Docker `latest` follows the published release:** the Release workflow moves `:latest` to a new version only once
  that release is signed and published. A release that stops half-way leaves `:latest` on the one before (2026.52.2
  had moved it while the release was still waiting for its signature).
- **Private data directory on Linux:** the Debian package's service keeps `/var/lib/stlarchivist` to its own user
  (it holds API keys and other servers' sessions, which other users of the machine could read), also for existing
  installs. The service also gives up what it never needs: it cannot write below `/usr`, `/boot` and `/etc`, has
  its own `/tmp`, and cannot gain privileges. Use `sudo` to copy backups out.
- **An API key stays with its server:** when the address of the AI tagger's *OpenAI-compatible endpoint* moves to
  another server (another scheme, host or port), the stored key is removed and must be entered again, so nobody
  can have it sent elsewhere by changing the address. Changing only the path keeps it.
- **Release audit:** a critical advisory in the web client's build tools now stops a release too, not only one in
  the packages it ships; the lower ones are listed. The build tools with known advisories (Vite, cross-spawn, ws,
  jsdom and others) are updated; none of them were part of the app.
- **Sync sign-ins:** adding a server over plain `http://` (or signing in to it again) warns that the password can be
  read on the network. Removing a server signs out there, and so does signing in again for the session before;
  those sessions used to stay valid until they expired.
- **nginx example:** it now sends `X-Forwarded-Proto`, without which the server does not know it is reached over
  HTTPS and leaves the session cookie usable over plain http. Add the line to an nginx set up from the old example
  (Caddy sends it by itself).
- **Tighter Docker sample:** `compose.yml` runs the container without Linux capabilities and without a way to gain
  privileges (`cap_drop`, `no-new-privileges`); add both lines to your own `compose.yml` if you like. The image is
  built from base images pinned by digest, and every GitHub Action the builds use is pinned by commit.
- **Sign-ins under load:** one address gets at most two of the server's four password checks at a time, whatever the
  names, so that a stream of made-up names from it no longer delays everyone else's sign-in. A name that signed in
  from that address in the last 30 days does not wait for them.
- **Faster test runs (development):** the server's test files are one program instead of 26, and dependencies are
  built optimised in development builds too. Building and running all tests after a change in `stl-core` takes about
  80 s instead of 260 s. A new file in `stl-server/tests/` needs its `mod` line in `tests/all.rs`; a test checks that.
  The first build after this change, or after a dependency changes, takes longer.
- **Faster RAR archives on Windows:** UnRAR starts without a console and without looking for a configuration file,
  which took longer than reading the pictures: a crawl gets previews out of compressed `.rar` archives up to about
  three times as fast. A `rar.ini` or `.rarrc` of yours no longer changes what the server reads. PDF and AVIF
  previews start their helper the same way, and are picked up as soon as they are ready.
- **Faster thumbnails:** crawls, rescans and *Generate Thumbnails* decode JPEG pictures of the usual sizes (1280 to
  4000 pixels) at a half or a quarter of their size, which takes little more than half the time. New thumbnails differ
  invisibly from those made before; the existing ones stay, and so does the format of the hashes that Duplicates and
  Find by Image use.
- **Crawls without pauses:** the workers read archives ahead while earlier ones are being recorded; until now they
  waited for each other and for the database after every 50 archives. *Rescan* and *Generate Thumbnails* work the
  same way. *Parallel workers* is now as many as the server has processors (up to 32) unless you set a number; it was
  half of them, up to 8. The workers run at a low priority, so that other programs and the pages go first, and
  UnRAR uses one thread for each archive they read, which takes a quarter less of the processors' time.
- **Where a crawl's time went:** the last line of a crawl's log says how long the listing, the archives and the
  `METADATA.7z` files took, and what the workers spent it on: reading and unpacking, or making thumbnails.
- **Archives in fewer, larger reads:** the catalog of a `.zip` or `.7z` comes in one or two reads, and pictures that lie
  together in one more, instead of a few kilobytes at a time. A crawl from a hard disk gets through ZIP archives about
  twice as fast (1.7 and 2.4 times in two tests) and through 7z archives up to 1.8 times; network drives have fewer requests to answer, and SSDs
  gain a little. Moving archives to another drive copies a megabyte at a time instead of 8 KB.
- **Folders answer at once:** choosing a folder in the Folders tab or in the filter pane's *Path* section now reads
  that folder's records from an index instead of comparing the path of every model. With 60,000 models the list of a
  folder takes under 1 ms on the server instead of 65 ms, and the filter pane beside it 0.06 s instead of 1.8 s. On
  Linux, folders whose names differ only in letter case are now told apart; on Windows a folder is still found
  whatever the case it is written in.
- **Folder tree for large libraries:** the page no longer freezes with thousands of folders. The Folders tab and the
  filter pane's *Path* section draw only the folders on screen, and the server sends each folder once instead of
  three times with its full path (0.9 MB instead of 17.6 MB for a library of 51,000 folders). In that library the
  Folders tab opens in 0.1 s instead of 0.8 s, a click on an archive beside it takes 0.07 s instead of 0.26 s, and the
  filter pane is up to date 0.1 s after an edit instead of 0.5 s.
- **Find a folder:** a box above the tree in the Folders tab leaves the folders whose name has the text typed, with
  those above them. The *Path* section of the Filters tab has its own box, as other long sections have.
- **API:** in the answer of `/api/filter-tree`, `folders` is now a list per library folder with the names, depths and
  counts of the folders in it; `path_counts`, `scoped_path_counts`, `scoped_folders` and `new_folders` are gone. Only
  scripts of your own would notice.
- **Edits show at once:** a cell edited in the table shows its new text right away instead of the old one for a third of
  a second. If saving fails, the old text comes back with the message. Changes made elsewhere (another window, a mass
  edit, a job) also show sooner: the first one after a quiet moment reloads the page's lists after 0.03 s instead of
  0.3 s; when many come one after another, the lists are still reloaded at most every 0.3 s.
- **Desktop app starts sooner:** a local library opens as soon as its server answers, 0.05 s after its start instead of
  0.5 s, and the server of the library opened last starts together with the app's window instead of after it.
- **Faster typo-tolerant search:** comparing the words takes a fifth of the time, with the same results. With 60,000
  models such a search takes 0.3 s instead of 0.55 s on the server, and 0.02 s instead of 0.08 s in the title alone.
- **`METADATA.7z` files are written faster, and only when they change:**
  - A sidecar whose content would be the same is left as it is: no upload for a backup or cloud program that watches
    the folder. *Generate sidecars* counts those as *up to date*.
  - Crawls and *Generate sidecars* write up to eight folders at once (3.4 s → 0.6 s for 400 small folders; 9 ms →
    2 ms a folder with pictures), one picture in memory at a time.
  - The text part is compressed quickly instead of strongly: a few KB more in a file, a tenth of the time.
  - *Clean sidecars* reads only the text part of the files it looks into, not their pictures.
- **Pictures drawn of models take a fraction of the time.** A crawl of archives that hold only models is five times as
  fast for ZIP (27 → 133 a second) and two and a half times for RAR (20 → 50):
  - A binary STL is drawn straight from the file's bytes; loading it as a scene first took longer than drawing it.
  - The drawing works row by row, in pieces that fit the processor's cache, and becomes a thumbnail without the detour
    through a PNG: on one core 45 → 5 ms for a small model, 197 → 34 ms for 200,000 triangles, 656 → 98 ms for a
    million.
  - The server needs less memory for it: 1.1 GB → 410 MB at most in such a crawl with 16 workers.
  - The pictures look the same. Damaged coordinates in a file (not a number, infinite) leave out their triangle only.
- **The page opens faster, and the desktop app remembers it:**
  - The desktop app starts a local library on the same port each time. Until now every start looked like a new site to
    the window: it loaded the whole page again and forgot the widths of the panes, the accent colour, the size of the
    cards, the search options and everything else that is remembered in the browser. The list shows about 0.07 s sooner.
  - Browsers keep the page's scripts and styles for good and ask only for the page itself, so a new version shows at
    the next reload. They no longer keep the address of a thumbnail whose image was deleted.
  - A browser on the server's own computer gets answers uncompressed, and other computers get them compressed at a
    lighter level: the filter pane of 60,000 models takes 4 ms on the server instead of 24 (about 8 ms for other computers,
    12% larger).
- **The filter pane under a wide filter:** a filter that leaves most of a large library (a whole library folder, all but
  one folder, *archives to check*) took up to 1.3 s to count in 60,000 models; now it takes about 0.04 s. Other filters and the
  first look after an edit take between a quarter and half of the time they did. *Unreadable archive* now has its
  count under a filter too; it showed 0.
- **Faster Duplicates searches**, with the same results:
  - *Similar names and titles* (Levenshtein): 60,000 titles are compared in 0.5 s instead of 23 s. Two creators with
    thousands of models each and nearly the same name no longer make the server list every pair of their models in
    memory, only the ones it shows.
  - *Similar images*: 1.4 s instead of 2.4 s for 360,000 pictures, with half the work for the processor.
- **Backups in seconds instead of minutes**, as ordinary `.7z` files that older versions and 7-Zip open too:
  - The database is compressed at a fast level on half of the processors: 0.5 s instead of 47 s for a library of 60,000
    models. Its part of the file is about a quarter larger.
  - The thumbnails go straight from the store into the backup, in the order they lie on the disk; they used to be copied
    twice, picture by picture. On an SSD a backup with 1.5 GB of thumbnails takes 2.5 s instead of 54 s, on a hard disk
    45 s instead of almost 7 minutes, with half as much written and without the space for a second copy.
  - Restoring takes 1 s instead of 3.5 s on an SSD. Importing a library and syncing no longer read through the thumbnails
    to get at the database.
  - Stopping a backup takes effect at once.
- **AI jobs can ask about several models at the same time**: *Settings → Library → AI tagger → Models asked about at
  once* (1 to 8, default 1 as before) for *Process all*, *AI fill* and the metadata check.
  - With a hosted model that allows it, four at once take about a quarter of the time. They also reach a limit of requests
    per minute sooner, which ends the job (what was answered until then is saved).
  - The local model needs about 1 GB more graphics memory for each. If the model does not start with that many, the job
    says why. Several compute workers share the questions.
  - When you stop an AI job, a question that was cut short is no longer listed as an error.
- **Renames in letter case only** (Windows): after renaming a folder or an archive in nothing but its capitals
  (`Studio` to `STUDIO`), the next crawl gave every archive concerned a second record beside the one with your edits.
  Now the record takes the new spelling, and a path pattern of the folder's own goes with it. *Settings → Maintenance →
  Find duplicate entries* lists the records that were doubled before.
- **Faster image builds (development):** the Docker image compiles the server's dependencies in a step of their own, which
  is kept until one of them changes. On GitHub the image takes about 4 minutes instead of 6, or 7½ when the dependencies
  changed or nothing was built for a week; it no longer spends up to 2 minutes storing files that no later build can use.
  Building the image on your own computer after an update gains the same way.
- **Notifications no longer cover the buttons:** they appeared over *Save* and *Apply* of the editing panels and of the
  library settings, for up to 10 s after a job, longer while the mouse pointer waited there, and until closed after a job
  that failed. They now appear a little higher.
- **Faster installer builds (development):** `build.ps1 -Installer` compiled the desktop app twice, the second time with the
  settings an installer needs. The server and the app are now compiled together, once, with those settings: 5 minutes
  instead of 7½ on the computer it was measured on, and about 2 minutes less on GitHub, also for the Linux desktop package.
  The installer holds the same files as before.
- **Web tests on a busy computer (development):** a test may take 30 s instead of 5 before it counts as hanging. Beside a
  compiler that uses every processor, one could stand still that long and fail.
- **Tidier web client (development):** the error notice, the job and library queries, starting a job and the clock of a
  running job are each written once instead of in up to 50 places. An error the desktop shell reports as plain text now
  always shows its text.
- **Library page in smaller parts (development):** the page and its details pane, the web client's two largest
  components, are split into files of their own (overlays, keys, actions, filter side, toolbar, the details' parts),
  and two new smoke tests cover the keys, menus, dialogs and details that moved.
- **Smaller components in the web client (development):** the model table's header and cell editor, the tags and
  creators editors, the shell's page buttons, user menu and dialogs, and the AI provider forms have files of their own;
  the two lists of duplicate pairs share one table. Four more smoke tests cover them.
- Development: stricter Rust lints for all crates (`[workspace.lints]`), a stated reason for every `unsafe` block, and 141 functions and constants that only their own file uses are private. Nothing changes in use.
- Development: the RAR parsers, *Clean sidecars*, the warning re-check and the library folder changes are split into smaller functions, the desktop shell into modules, and three repeated blocks are shared; the RAR3 reader has a test. Nothing changes in use.
- Development: every Rust type, function and constant shared between files has a description; the API reference shows those of its types.
- Development: the web client's shared functions, types and constants have descriptions; an unused constant is gone.
- **Details pane:** the tabs no longer lie over the warnings and the rest of the text above them. The two parts scroll
  on their own, and the edge between them can be dragged up and down (or moved with ↑ / ↓; a double-click resets it).
  The height is remembered in the browser.
- **Remove files from inside an archive:** administrators can tick files and folders in the details pane's *Files* tab
  (presupported copies, wrong images) and remove them from the `.zip`, `.7z` or `.rar`, after a dialog that lists them.
  Off until *Allow administrators to remove files from inside archives* is turned on in Settings → Archive files. The archive
  is written anew beside the old one, checked, then put in its place; the whole old one is always kept in the trash
  folder, without which nothing is removed. File list, warnings, presupports and hash follow, images made from the files go, edits stay. Solid `.7z`
  archives are compressed again; solid, locked, signed or encrypted `.rar` archives are refused.
- **Mark a thumbnail's file for removal:** right-click a thumbnail in the details pane (or the cover) → *Mark its file
  for removal* ticks the file it was made from in the *Files* tab and shows it there; nothing is removed until you
  confirm. For administrators, where removing files is allowed. New: `archive_file` of a model's images in the API.
- **Settings → Archive files:** what may be done to the archives (sort and rename, delete, remove files from inside,
  the trash folder) has a settings tab of its own, moved out of *Library*. Messages that name these settings say so.
- **Trash folder:** Settings → Archive files chooses it in the folder dialog, which can also make a new folder, instead of
  a text to type.

## 2026.52.2 — 2026-12-27

- **Mass edit replaces by default:** *Parsed and typed values replace existing ones* and AI fill's *Replace filled
  fields* start on. In the path pattern's sample, a value that replaces one the model has is highlighted; with the
  switch off it is struck out (the model keeps its own). *Read values from the paths, or ask the AI* starts open.
- **Less rounded buttons:** buttons, icon buttons and segmented controls have half the corner radius they had (as
  round as the fields), instead of pill shapes.
- **Pattern buttons:** under every path pattern field (Set pattern, the crawl dialog, the Libraries page, Mass edit,
  Sort files) a row of buttons adds `/`, ` - `, `*` (when reading paths) or a token such as `{creator}` or `{title}`
  at the end of the pattern.
- **Warning sizes:** on the Files tab, a warning raised by files (presupported stl, nested archives) says how large
  those files are together and what share of the archive that is, e.g. *12 files, 340.5 MB (48% of the archive)*.
- **Live updates only from the server's own pages:** a WebSocket to `/api/events` or `/api/workers/connect` opened
  from another site, or from another port of the same host, is refused (403): such a page can no longer follow job
  events with your session or connect as a compute worker. Compute workers send their token in the `Authorization`
  header only, never the session cookie. A reverse proxy must pass the original `Host` (or `X-Forwarded-Host`), as
  the Caddy and nginx examples do.
- **Crawls no longer delete a new image's thumbnail:** after removing records (archives gone from disk, or found moved),
  a crawl deleted the thumbnails of their images without checking that no new image had taken one of the freed ids
  meanwhile. It now checks first, as every other removal does. A thumbnail store that fails to delete is logged.
- **Moving files never replaces one:** *Sort files*, *Rename to match pattern* and *Delete files* (to the trash folder)
  checked their targets before moving, then moved with an operation that replaces an existing file, so a file that
  appeared at a target meanwhile could be overwritten. Each move now refuses an existing target, and the archive takes
  the next free name. Moves to another drive keep the file's modification time, and a sort that fails and is rolled
  back removes the folders it made.
- **First-run setup only at localhost:** creating the first administrator also needs the page to be opened at
  `localhost`, `127.0.0.1` or `[::1]`. Before, a web page whose name its owner pointed at the server's machine (DNS
  rebinding) could create the administrator of a new server, or of the desktop's new local library, with its own
  password. On another name of the server's machine, the setup screen now says to use `http://localhost:<port>`.
- **Imports stay inside their library folders:** importing a library package, or a sync, accepted records whose paths
  climbed out of their library folder (`../…`), so a damaged or crafted package, or a compromised remote server, could
  make *Download* (open to viewers) serve any file the server can read, its own `server.db` included; delete, sort and
  rename would act on such a path as well. Such a package is now refused before anything changes, and a record like
  that already in a library names no file: downloads, the viewer and file operations skip it.
- **Records name only archives:** a model's path now names a file only when it ends in `.7z`, `.zip` or `.rar`, the
  only files the catalog records, and an import or a sync refuses a package with any other. Before, a crafted package
  could give one of its folders an existing folder of the server as its root (the data directory, say) and name a file
  there, such as `server.db`, for *Download* to serve.
- **A presupport pattern that gives up no longer costs every warning:** when a custom presupport pattern was too
  complex for a file name (the regular expression's backtracking limit), a crawl stored that archive with no warning at
  all, the built-in checks included, and said nothing, while *Rescan*, *Generate thumbnails* and *Check presupport
  warning* failed or skipped the whole archive. Now only that pattern is skipped for that name: the other patterns and
  every other warning still count, and the crawl or job log says which pattern gave up and on how many names. *Rescan*
  and *Generate thumbnails* also stop at once on a custom pattern that is not a valid regular expression, instead of
  failing every archive with it.
- **3MF counts as a printable file:** an archive whose models are `.3mf` files no longer gets *Archive without printable
  files*, and its 3MF files are in the model's STL file list (content duplicates, the file counts). Sliced files
  (G-code, resin layer files such as `.ctb`) still do not count. *Rescan* now keeps the same files in that list as a
  crawl (it left out `.lyt` and `.ctp`). Models already in the library change when they are crawled again after their
  archive changed, or rescanned.
- **A session that ends brings back the sign-in screen from writes too:** when a session ended (30 days without use,
  or an administrator disabled the user or signed them out), only a failed read showed the sign-in screen; saving,
  deleting or starting a job showed an error and left the page as it was. Any request refused that way now shows the
  sign-in screen.
- **Library settings: a save changes only what you changed.** Two administrators saving the
  *Settings → Library* page at once no longer undo each other's changes: a save sends only the
  settings that changed, and when the settings were changed elsewhere since the page read them,
  nothing is saved: the page loads them again with your changes on top, to check and save again.
  The sidecar switches save only themselves. API: `PATCH /api/settings/library` (every field
  optional; `If-Match` with the `ETag` that `GET` returns, else 412). `PUT` stays for one release.
- **The launcher keeps one entry per server:** adding a server again under another spelling of its address
  (`http://nas:8770` beside a remembered `http://nas:8770/`, another case, or a page's address) no longer
  leaves two entries: the new one replaces the old, and keeps its name unless you type another.
- **Nobody can lock an account out from elsewhere:** failed sign-ins now count per name *and* address: five
  from one address lock the name out there for 15 minutes (an IPv6 address counts with its /64), while its owner
  still signs in from other addresses. Against guessing from many addresses, past five failures from anywhere a
  name's sign-ins are spaced out (up to 4 seconds apart; one more than 10 seconds away is refused for the
  moment), except from addresses where it signed in during the last 30 days. Behind a reverse proxy, list it in
  the new `trusted_proxies` setting (`server.json`, or `STL_TRUSTED_PROXIES`) so that the client address it
  forwards counts; without it, all its clients share the proxy's address, as before.
- **Per-user settings are limited:** each user keeps at most 200 settings of 2 MB in all (column choices, saved
  patterns and the like; a setting still holds at most 64 KB), so that no account, a viewer's included, can make
  `server.db` grow without end. A change beyond the limit is refused with a message saying which; settings already
  kept can still change within it, and removing one makes room.
- **UnRAR runs are contained:** a member whose name starts with `@` no longer goes on UnRAR's command line (UnRAR
  read it as a list file to open, so an archive could make the server open a network path), and UnRAR's list
  files are switched off (`-@`). As before for names with `*` or `?`, such members are read only when stored.
  A run stops once it has printed the members asked for (plus 1 MB), and after a time limit (a minute, plus a
  second for each 10 MB it decodes), so a broken or hostile archive can no longer flood the server's memory or
  hold one of the image reads forever.
- **Sidecars and archive reads have size limits:** a `METADATA.7z` found beside archives (also in folders copied
  from elsewhere) is read only for its `metadata.json` (at most 16 MB) and its thumbnails (at most 50 MB each), as
  its catalog gives their sizes before anything is read; one over a limit is not imported (the crawl log says why)
  and its archives are crawled as usual. Other members of a sidecar are no longer read. As a backstop, one read of
  archive members takes at most 2 GB in all; members past that are left out, like members that cannot be read.
- **Compute workers re-encode what they are sent:** a worker decodes each image a server sends for the AI tagger
  with the Rust decoders (and their limits) and gives its model only its own JPEG of it (at most 2048 pixels a
  side), leaving out anything that does not decode, so no image from a server reaches llama.cpp's own decoders
  on the worker's computer; replies are capped at 1024 tokens. CLIP decodes large images shrunk (at most 1792
  pixels a side, a JPEG by its DCT scaling) instead of at full size; their embeddings may differ very slightly.
- **Sign-ins last at most 90 days:** a sign-in now also ends 90 days after it began, however often it is used
  (compute workers' sessions still end only after 30 unused days). Changing your password keeps you signed in where
  you changed it and signs you out everywhere else, compute workers included (before, it signed you out there too).
  *Settings → Account → Sign out everywhere else* ends your other sign-ins on request
  (`POST /api/auth/logout-others`); compute workers keep theirs.
- **One command for every check:** `tools/check.ps1` (Windows) and `tools/check.sh` run the Rust tests and clippy,
  the web client's tests, lint and type check, and `tools/api_doc.py --check` (whether `docs/api.md` is current)
  one after another, and end with a summary to paste into the pull request. On Windows they find Node.js, Python and
  the Windows SDK's `rc.exe` when those are not on `PATH`. `git config core.hooksPath tools/hooks` runs them before
  every push.
- **The Library in the address:** the search, the filters, the sort and the open model are kept in the address
  (`#/library?q=dragon&tag=elves&sort=-added&model=123`), so a reload keeps them and a view can be bookmarked or
  sent. Opening a model adds a history step, so Back closes it; leaving the Library and coming back keeps
  everything. *Copy link* in a model's right-click menu copies a link to that model.
- **Apply a new pattern to the archives already there:** crawls and rescans only fill empty fields, so a folder's new
  path pattern left the values read with the old one. *Set pattern…* (right-click a folder in the Path section) now
  has *Save and apply…*: it saves the pattern and opens Mass edit on the archives that use it, with the pattern
  filled in and *replace* on, so the sample shows every value that changes before you apply. Mass edit's *Path
  pattern* also starts with the pattern of the selected models' folder when they share one
  (`POST /api/models/pattern`; `POST /api/libraries/folders/{id}/models` lists a folder pattern's archives).
- **Selection in the image grid:** Ctrl-click (Cmd on a Mac) adds or removes a model and Shift-click selects a range,
  as in the table; the open model is outlined and the other selected ones are tinted, so Mass edit, Rescan and the
  right-click menu can act on a selection made by looking at the images.
- **Folders tab:** the Tools → Folders page became a *Folders* tab in the Library's filter pane. A folder lists the archives directly in it (or below it, with *Include subfolders*) in the table or the grid, with the filters still applying, and a bar above the list selects them all, sets the folder's path pattern (*Save and apply…* opens Mass edit with it), and rescans or mass edits the selection (or everything shown). The folder is kept in the address; `#/folders` links open the tab. The filter specification gains the `folder` and `subtree` facets.
- **To check:** a crawl marks the models it adds *to check* (not those taken from a sidecar; models already catalogued count as checked). *Only archives to check* in the Folders tab narrows the tree to the folders that still hold some; the details pane has a *Checked* button, Mass edit a *Mark checked* box, the Actions and right-click menus *Mark checked* / *Mark to check*, and the Folders tab's bar *Checked*. Editing leaves the mark. New: the `needs_check` column of `models`, `POST /api/models/check`, the `check` filter group, and an optional *To check* table column.
- **Job notices:** a badge on the Jobs button counts the jobs queued or running, and when a job started in this window ends (done, failed or stopped) a notice says so with its outcome and *Open result*, which shows it on the Jobs page (`#/jobs?job=<id>`). *Settings → Account → Notify me when my jobs end* adds a system notification while the window is in the background. The user guide no longer lists the old Tools → Folders page.
- **Print queue, prints and rating:** models can be put in a print queue, marked printed (counted and dated, and taken out of the queue) and rated 1 to 5. Set them in the details pane, the Actions and right-click menus, Mass edit, or with the keys **P** (queue on or off), **Shift+P** (printed), **1**–**5** and **0** (rating). The filter pane's new *Printing* and *Rating* sections filter them, and the table has optional *Rating*, *Prints* and *Last printed* columns, which sort. They are kept in the database, so backups and sync carry them; sidecars don't. New: the `printed_count`, `last_printed` and `rating` columns of `models`, `POST /api/models/print`, the `rating` facet, and the `print`, `printed` and `rating` filter groups.
- **Pictures from slicer files:** an archive without images now gets the picture its first 3MF, G-code or binary G-code file carries: a 3MF's largest thumbnail (`Metadata/thumbnail.png`, Bambu Studio's `plate_1.png`, …), the largest `; thumbnail begin` block of G-code (PNG, JPG or QOI), or the largest thumbnail block of a `.bgcode`. Files up to 64 MB are read, in crawls and *Generate thumbnails*, and the picture counts as an image for *Archive without images*. A library setting (*Settings → Library → Crawler*, on by default) turns it off.
- **Faster web tests:** vitest runs in Node by default; only the seven test files that need browser globals start a jsdom (`// @vitest-environment jsdom`). The run takes about 5.6 s instead of 7.9 s.
- **One dialog at a time on the Library page:** its drawers, dialogs and menus are one state, so choosing an item in a context menu that opens a dialog no longer has the closing menu shut the dialog again, and the Libraries card and the lookup editors open one dialog at a time the same way.
- **Your settings save one way everywhere:** the column order, shown columns, saved patterns, appearance and account switches show a change at once and, when the server refuses it, go back and say so (a refused column change used to stay until the page reloaded).
- **Fewer silent failures:**
  - When a folder's METADATA.7z cannot store its pictures, the import is now reported in the crawl's log and the archives are read instead. Before, their records arrived without pictures and nothing was said.
  - Clearing a library no longer ignores a failure to clear its image search vectors.
- **One reload after an edit:** saving a model, a mass edit, marks, image changes, lookups and library folders no longer load the same lists twice: the server's change notice reloads them, and a page reloads them itself only while that connection is down.
- **Accessibility:**
  - The pane edges (filter pane, details pane, Mass edit) can be focused with Tab and moved with the arrow keys; screen readers announce them as separators with their width.
  - The backup and sync rows' icon buttons have names.
  - Closing a dialog opened from the Library page returns the focus to what opened it.
  - Light accent colours (yellow, lime, orange, green, teal, cyan) put dark text on their filled buttons, so the text stays readable.
- **Scheduled backups:** *Settings → Backups* can back the library up daily or weekly at an hour, keeping the last few scheduled backups (older ones are deleted; backups made by hand stay).
- **Export to CSV and JSON:** *Export* above the table (or *Export…* in the right-click menu) saves the selected models or every model listed, with the table's visible columns.
- **Resolve duplicates in one step:** *Resolve* in each Duplicates tab groups the results and marks one archive per group to keep (the largest, the newest, the one with the most images, or the one in a library). The others of a group, or of every group after a review, are deleted in one job.
- **Saved views:** *Views* on the Library page keeps the current search, filters, sort and columns under a name, per user, and opens them again.
- **No sign-in for the desktop's local library:** a library opened under *This computer* opens signed in, as the administrator `local` (made the first time). The app gives its server a one-time secret in the environment (`STL_LOCAL_SECRET`), which `GET /api/auth/local` trades for a session only from the server's own machine. *Ask for an account in the local library* on the start page keeps the sign-in page.
- **Security headers:** every response of the server carries `X-Content-Type-Options: nosniff`, `Referrer-Policy: same-origin`, `X-Frame-Options: DENY` and a `Content-Security-Policy` (the server's own scripts, styles, images and connections, WebAssembly for the viewer, OpenRouter's model list and the desktop's IPC; no framing).
- **Signed desktop updates:** the desktop app installs an update only when the installer carries a valid minisign signature from a release key built into the app, made for that installer's file name. The Release workflow signs each installer in a new `sign` job (the protected `release` environment) and publishes the `.minisig` beside it. Key setup and rotation: `docs/releasing.md`. Until keys are set, a build installs no updates and points to the release page.
- **Imported and synced libraries are checked:**
  - A package's database is opened read-only with SQLite's defensive mode, and its pages are checked before anything writes to it.
  - It is refused when it carries a trigger, a view, or a virtual table this version does not make.
  - Once migrated, its schema must match a new library database's. Changed tables (foreign keys, CHECK constraints, generated columns, unique constraints) are refused; extra tables and indexes are left out.
  - The package's settings are checked as the settings page checks them, and only known settings are taken.
- **Model colours in the viewer (MeshPeek 0.5.17):** the model viewer shows the colours files bring: per-triangle colours in binary STLs (VisCAM / SolidView and Materialise Magics), face colours in PLY, and ZBrush polypaint in OBJ, as well as the vertex and 3MF colours it already showed. A new *File colours* button (top left of the view) hides them to show the model colour. See MeshPeek's [release notes](https://github.com/mankoc/meshpeek/releases/tag/v0.5.17).
- **CI hardening:**
  - Third-party GitHub Actions are pinned by commit SHA, and Dependabot keeps the pins current.
  - Workflows default to read-only permissions; only the jobs that push or publish get write access.
  - Workflow inputs and step outputs reach scripts through environment variables.
- **PDF previews render outside the server:**
  - pdfium now runs in a helper process (`stl-server pdf-thumb`), at most four at once, never inside the server.
  - The helper limits its own memory to 1 GB and is stopped after 30 seconds. A PDF that crashes or hangs it just gets no thumbnail, and the crawl goes on.
  - pdfium moves to build 8230 (components and the Docker image), with `pdfium-render` 0.9.8.
- **Releases stop on known vulnerabilities:**
  - The Release workflow first runs `tools/audit.py`. A RustSec vulnerability, or a high or critical npm advisory in the web client's shipped packages, stops the release.
  - Reviewed exceptions go in `.github/audit-allowlist.txt`, with the reason.
  - Unmaintained crates and lower severities are only reported.
- **Security updates:** serde_json 1.0.157 (RUSTSEC-2026-0649, -0650, -0659), url 2.5.9 (RUSTSEC-2026-0592) and cookie 0.18.4 (RUSTSEC-2026-0594); yanked serde, pin-project-lite and async-executor versions replaced.
- **Rendered previews:**
  - An archive with no image and no slicer picture now gets a picture of its largest model file (STL, OBJ, 3MF and the other files the viewer shows, up to 256 MB).
  - It is drawn on the server's CPU (no GPU needed, so it works in Docker), from the front right, with the colours the file brings.
  - Crawls, rescans and *Generate thumbnails* make it while the library setting *Draw a picture of the largest model file* is on (default).
  - *Maintenance → Render missing previews* draws one for every model still without images.
  - Named `<file> (rendered)`, the picture counts as an image for *Archive without images*.
- **Import from a web page:** *From web page…* in the model editor reads a model's page (Cults3D, CGTrader,
  Gambody, MyMiniFactory, Printables, or any page with OpenGraph / schema.org data) for its title, creator,
  type, URL, description, tags and pictures; tick what to take, then review and save. The server fetches only
  public http(s) addresses (checked on every connection, redirects included), with size and time limits; for a
  site that refuses it, paste the page's source. New routes: `POST /api/web-page`, `/api/web-page/preview`,
  `/api/models/{id}/images/web` (editors).
- **Restore removed records:** *Remove from library* (and *Remove missing archives*, *Remove* in the record list)
  first keeps the removed records — fields, lookups, tags, scales, images with their thumbnails, file lists — in a
  package in the data directory's `removed/` folder for 30 days. *Restore* in the notice that follows, or in
  *Settings → Maintenance → Removed records*, puts them back as new records (lookups pruned meanwhile are made
  again); one whose archive a crawl added again stays in the package. New routes:
  `GET /api/maintenance/removed`, `POST /api/maintenance/removed/{id}/restore`, `DELETE /api/maintenance/removed/{id}`;
  `/api/models/delete` and `/api/maintenance/remove` return the package id (`restore`).
- **Damaged AVIF pictures no longer crash the server:** the AV1 decoder ends its whole process on some damaged
  pictures; the server now decodes AVIF in a helper process (`stl-server avif-decode`, 1 GB, 30 s), so such a
  picture in an archive or on a web page only gets no thumbnail. A parser assertion on damaged AVIF containers
  (debug builds) is an error too.
- **Fuzzing:** every `cargo test` now runs seeded random mutations of real inputs through the readers of outside
  files (ZIP, 7z, RAR catalogs and members, JPEG/PNG/GIF/AVIF thumbnails, sidecars, web pages, path patterns);
  `rust/fuzz/` holds cargo-fuzz targets for deeper runs (nightly, by hand).
- **Tests:** the core now tests the crawl's rules on its own — missing records judged only where the listing
  could see (never below an unreadable folder), moves matched by hash then by unique name and size with their
  edits kept, deletion in scope and flagging elsewhere, an empty listing flagging instead of deleting, flagged
  records unflagged when found again.
- **End-to-end smoke suite:** `npm run e2e` in `web/` (Playwright, run by hand in the installed Edge or Chrome)
  starts the debug server on a temporary data directory with fixture archives and an administrator from
  `stl-server create-admin`, then signs in, crawls, searches, filters, mass edits, opens the model viewer and
  saves a setting.
- **Faster filter tree on large libraries:** the folder counts gave each ancestor folder its sums one folder
  at a time; they are now added once per ancestor (50 000 models in 43 000 folders: the Folders section
  in half the time). `tools/large_library.py` builds a synthetic large library and times the Library page's
  requests against targets; an opt-in Playwright spec times the page itself.
- **Warnings have codes:** each model's warnings are also kept as codes (a `model_warnings` table that the database fills from the warning text by itself, whoever writes it; filled once for existing libraries on start). The Warnings filter and its counts go by code, so rewording a warning no longer breaks them, and the file name warnings (*does not match the pattern*, *pattern needs fields*) can now be filtered too. Filters saved before still work: the server accepts the old warning text as well. Packages and syncs accept the library's own triggers only as this version makes them.
- **Ask the library, groundwork:** an evaluation set of 56 questions (`docs/notes/ask-eval.jsonl`) with a fixture library, and the draft of the planner it measures (`stl_core::ask`: plans, name grounding, query views, schema card, prompt, a read-only query runner). Nothing users see yet: the feature waits for the evaluation's scores against real models (`docs/notes/TODO.md`, phase 1).
- **Worker token in the credential store:** the desktop app keeps the compute worker's token in Windows' Credential Manager or the macOS keychain instead of `servers.json` (Linux keeps the file). A token saved by an older version moves there the next time the app saves its settings.
- **Safer component unpacking:** downloaded `.tar.gz` components may hold symbolic links only to places inside their own folder, no hard links, and no member is written through a link that leads out of the folder (before, only each download's pinned checksum stood in the way).
- **Local AI model server locked down:** the `llama-server` the server starts now takes a new random API key each time (other programs on the machine can no longer use the model) and no longer serves its web page.
- **Desktop window stays on your servers:** the app's window goes only to the launcher and the servers you connected to; a page sending it elsewhere opens that address in your browser instead. The launcher marks servers reached over plain http on another computer as *Not encrypted*.
- **No folders named after Windows devices:** *New folder* refuses `CON`, `PRN`, `AUX`, `NUL`, `COM1`–`COM9`, `LPT1`–`LPT9` (also with an extension) on every system, as Windows clients could not open them.
- **Server timeouts:** the server closes connections whose client takes more than 30 seconds to send a request's headers or stays idle that long between requests, so slow or idle clients can no longer hold connections open indefinitely.
- **Roots at the top of a disk documented:** a root (or library) at `/` or a drive such as `D:\` gives editors that whole disk; the deployment guide says so, and tests pin it.
- **Resumable archive downloads:** archive downloads answer `Range` and conditional requests, so a browser or download manager can resume a large download that broke off.
- **Command palette.** Ctrl+K on any page opens a palette: type to go to a page, crawl a library (editors), back up now (admins), search the library, or open a model by name (fuzzy). The library's search keeps `/`; Ctrl+K moved to the palette.
- **Docker health check.** The image has a `HEALTHCHECK` (and `compose.yml` spells it out): `docker ps` shows whether the server answers. It runs the new `stl-server health [--url URL | --bind ADDRESS]`, which asks `/api/auth/status` and exits 0 or 1 (the image has no curl).
- **Duplicates → STL files stays quick with stock files.** A file found in more than 200 archives (a stock base or support plate) is no longer counted as shared: before, a base in thousands of archives made millions of pairs and could take minutes and gigabytes. It still counts in each archive's total, and Stop now answers during that work too.
- **AVIF pictures over 64 megapixels are refused** (or with a side over 16,384 pixels): read from the picture's header before decoding, and enforced by the decoder too. Before, such a picture was decoded at full size until the server's helper ran out of memory and was killed.
- **Library settings stay within their ranges when read.** A hand-edited `settings.json` with, say, `max_workers: 1000` or `max_thumb_size: 100000` is now used within the ranges the Settings page allows (1–64 workers, thumbnails up to 10,000 pixels, …) instead of as is. A backup or sync package with such values is still refused.
- **Warnings explain from the stored file list:** the Files tab's warning details (which files raise *Models with presupported stl* or *Nested archives*) now come from the file list the last crawl or rescan stored, instead of opening the archive each time. An archive that is missing from disk still has its responsible files marked, where before its warnings said they were "raised by something the archive lacks" and that its files "cannot be listed" above the list of them.
- **Update all counts what it deletes:** with a single library folder, *Update all* deleted the records of archives gone from disk but its summary said "0 deleted" (and "0 moved"); it now counts them, as it did with several folders.
- **The *Checked* button shows its name:** in the details pane's *To check* box, the button was squeezed to "Che"; the text beside it now wraps instead.
- ***Set pattern…* shows the pattern just saved:** opening it again right after saving a folder's pattern showed the pattern from before (or none) until the page was reloaded; the field now fills in with the saved one as soon as the libraries reload, unless you have started typing.
- **Release audit:** advisory RUSTSEC-2026-0724 (zbus, a D-Bus client library) is accepted after review: only the
  Linux desktop app uses zbus, for *Show in folder*, and the worst case is that this one action fails. No version
  of the library Tauri uses for it has the fix yet.

## 2026.50.3 — 2026-12-13

- **PDFs as thumbnails, or not:** *Settings → Library → Crawler → Make thumbnails of PDFs* (on by default, as before).
  Off, crawls do not read the PDFs in archives, and they take no thumbnail's place.
- **Maintenance → Remove PDF images:** deletes the thumbnails made from PDFs, then checks the images warning again
  (a model whose only pictures were PDFs gets *Archive without images*).

## 2026.50.2 — 2026-12-12

- **Sort files… and Rename to match pattern… are hidden when they are not allowed:** *Actions* and the right-click menu
  show them only with *Settings → Library → Archive files → Allow Sort files and Rename to match pattern* on (it is off
  by default). Before, they were offered and their jobs failed.
- **Libraries: folder patterns grouped by pattern:** under each library folder, every pattern shows once with the
  folders that use it below it, folded away until its arrow shows them; its pencil changes, and its bin forgets, the
  pattern of all of them at once. Each folder keeps its own pencil and bin.
- **Friendlier screens (quick wins of the interface review):**
  - A new server's Library page shows a welcome panel with *Add library* (it opens the folder picker on the
    Libraries page); libraries without models point to the Libraries page; filters and a search that match
    nothing offer *Clear filters and search*.
  - *Edit model* and *Mass edit* keep Save / Apply and Cancel at the bottom while you scroll.
  - *Mass edit* starts with the fields; the path pattern and AI fill are in *Read values from the paths, or ask
    the AI*, folded away until opened.
  - *Settings → Library* shows a Save bar (with *Undo changes*) only when something was changed.
  - Checkboxes are square, no longer like radio buttons.
  - The details pane shows a model's warnings above its tabs, with a link to the files concerned; the *Files*
    button (a second way to the Files tab) is gone, and the size says what its percentage is ("61 % of
    unpacked").
  - The AI tagger's "not available" message offers administrators *Choose the AI provider* and *Install the
    local model*.
  - Counts read "1 model" / "3 models" instead of "model(s)"; the setup screen shows the `create-admin` command
    as code and says that a password needs 8 characters.
  - *Delete files…* is hidden in the menus unless *Allow Delete files* is on, as *Sort files…* is.
- **Library page:**
  - An **Image** column (first, on by default; hide it in *Columns*) shows each model's first picture, larger while
    pointed at.
  - A **⚠** before a title marks a model with warnings, its reasons on hover (rows are coloured only with
    *Highlight models with warnings*, as before).
  - A shadow at the table's right edge says that more columns are there; the scrollbar is easier to see.
  - The active filters and the search show as **chips** above the table: × removes one, a click on its text opens its
    section, *Clear all* removes them all.
  - *Has a value / None* moved from the circle on each section's header into the open section (*Any / Has a value /
    None*); a section with an active filter has its title in the accent colour.
  - The details pane folds to a strip while nothing is selected, and with several models selected sums them up
    (pictures, warnings, creators, size) with *Mass edit* and *Actions*.
  - **Keyboard shortcuts:** ↑/↓ (Shift extends), Space, Esc, / or Ctrl+K (search), Enter (edit), Ctrl+M (mass edit),
    V (view model), F2 (rename to match pattern), Ctrl+Shift+O (sort files), R (rescan), Ctrl+I (AI tagger),
    Ctrl+Shift+I (AI metadata check), Del (remove), Shift+Del (delete files), and Alt+1/2/3/5 for Library, Libraries,
    Jobs and Settings. The menus show each key; **?** (or the keyboard button above the table) lists them.
- **Paths by library:** paths show as the library's name and the folder in it (*Miniatures › Studio/Dragon.zip*)
  in Edit model, Mass edit's preview, the AI drawers, Sort files, Rename to match pattern, Duplicates, the Folders
  page, the crawl dialog and job names; hovering shows the full path, and the Path column and copying still give it.
  The Folders page's tree and the filter pane's Path section start at the libraries' names (a library with several
  folders lists them by their last name).
- **Libraries page:** folders have labelled **Crawl** and **Monitor** / **Monitored** buttons (**Find it…** when the
  root is not found) and a **⋯** menu with the rest; libraries have **Add folder** and a ⋯ menu with *Rename…* and
  *Remove library…*. Each folder shows its archives, records and last crawl (*crawled 2 hours ago*). The log of a
  crawl started here shows below the libraries until it is hidden, instead of an empty Log card beside them.
- **Settings → Patterns moved to the Libraries page:** *Patterns of its folders…* on a library folder lists its
  folders with their patterns (and sets several at once); `#/settings/patterns` leads to the Libraries page.
- **Simpler top bar:** *Library*, *Libraries* and *Jobs* buttons and a **Tools** menu (Alt+4) with *Folders*,
  *Find by Image*, *Duplicates* and *Statistics* (the button shows the tool that is open); **Settings** is a gear beside
  the user menu, and in it. **Update all** moved to the left of the status bar.
- **Lookups is now Settings → Tags & names:** the same editors, as a Settings tab; `#/lookups` leads there.
- **Statistics tiles open the Library:** a total in blue (*Models*, *Presupported*, *With warnings*, *Without images*,
  *Sculptors*, *Tags*, …) shows its models in the Library with the matching filter.
- **Maintenance explains its buttons:** each one has a line saying what it does.
- **Small screens:** below 900 pixels the table fills the page: **Filters** in its toolbar slides the filter pane
  out (with the number of sections in use), clicking a model opens its details full-screen, and the pages are in one
  menu at the top (Alt+4). Below 1300 pixels the filter and details panes start narrower (a width you dragged stays).
- **Libraries: pattern groups stay as you left them:** a group of folders under a pattern you opened is open again
  next time (remembered in this browser).
- **Fixed: "unknown group \"library\"" in the filter pane:** the Library section no longer offers *Any / Has a value /
  None* (every model has a library, and the server has no such filter for it), which emptied the table.

## 2026.50.0 — 2026-12-11

- **Update button at the top of every page:** editors can start *Libraries → Update all* from any page. The button
  shows a spinner and is disabled while such an update waits or runs, and is disabled when there are no libraries.
- **File name check:** with *Settings → Library → Warnings → Archives whose name does not match their folder's path
  pattern* on (off by default; the setting says how many it would mark), the last part of a folder's pattern also says
  how its files are named. With `{date} - {title}`, a model *model a* of 2025-11 in `model a.zip` gets the warning *File
  name does not match the pattern*, and one without a date *File name pattern needs: date*. The *Files* tab shows the
  name expected. The warnings follow edits, lookup changes, crawls, sorts and pattern changes by themselves.
- **Set pattern…** replaces *Crawl with a pattern…* in the folder menu of the filter pane's Path section: it keeps a
  pattern without crawling (or with *Save and crawl*), can set the folders below too, shows how many archives' names
  would not fit, and offers the patterns saved in Sort files and those other folders use. It no longer starts from the
  pattern of a folder above, which crawls do not use for that folder.
- **Settings → Patterns: several folders at once:** tick folders and *Set the pattern of N folders…*.
- API: `GET /api/libraries/name-check`, `folder_patterns` in `PATCH /api/libraries/folders/{id}`, `note` in a model's
  warning details, and `warn_file_names` in the library settings (`PUT` needs it, as every other field).
- **Sort files follows folder patterns:** a folder with a path pattern of its own names the files sorted into it by that
  pattern's last part, whatever was typed; the preview says which. Every other folder archives go to keeps the typed
  pattern, so later crawls and the file name check use it: whole when crawls read the models' values back with it, else
  only its file name part (from `{creator:1}/{title}` they would read the creator "S"). The library folder's own pattern
  is never changed by a sort.
- **Sort files suggests a pattern:** choosing a target folder starts from the pattern used there, unless one was typed,
  and *Saved* also lists the patterns folders use. `SortRow` carries `pattern`.
- **Rename to match pattern…** in *Actions* and the right-click menu gives the selected archives the names their
  folders' patterns build from the models' data, each in its own folder: what the file name check marks. A preview lists
  the new names and why an archive cannot be renamed; then all files are renamed, or none. It needs *Allow Sort files*
  in the library settings. API: `POST /api/sort/rename-preview` and the `rename_files` job.
- **File name check:** the `.part1` of a multi-part archive does not count as part of its name.

## 2026.48.4 — 2026-11-26

- **AI tagger: collections from the image tags:** with *Collection and subcollection* ticked, the tags the model
  just read from the images (franchises, characters…) go into the metadata request beside the catalogued metadata
  and the path, so the collection is judged from all three. The prompt's collection lines are also tidied (a
  subcollection line no longer starts with stray spaces).
- **Image grid options:** the browser's *Images* view has a toolbar: a slider sizes the images (remembered in this
  browser, apart from the Folders page's), a sort control orders them by title, creator, date, file size, added,
  path, sculptor or collection (the table's sort, so both views agree; the arrow flips the direction), and a list
  picks what shows below each title: creator, file name, path, file size, date and added. Double-clicking an image
  opens the model's images at full size, as the detail pane's thumbnails do. `/api/views/grid` cells carry
  `image_id`, `archive_size`, `release_year`, `release_month` and `created_at`.

## 2026.48.3 — 2026-11-26

- **AI tagger: collection and subcollection:** the AI tagger drawer has a **Collection and subcollection** option
  (in both *Review one by one* and *Process all*) that also asks the model for them, listing the library's
  collection names to reuse and matching its answer to their spelling. Saving fills them like the other fields
  (empty ones only, unless *Overwrite filled fields*); a subcollection is saved only within the suggested
  collection. The `ai_suggest` and `ai_tag` jobs take `collections`, and the suggestion's fields carry
  `collection` and `subcollection`.
- **AI placeholders are not saved as values:** what a model writes instead of a value, such as "(no change needed)",
  "leave as is", "(no problem)" or "None", or a remark after the value (`"Vyra studio" (no change)`), is no longer
  taken as the value by the AI tagger, *AI data*, *AI fill* or the *AI metadata check*. The check also drops the
  lines that report no problem, so *Apply* cannot write such text into a field. Values already saved stay: fix them
  with *Mass edit*, then remove the lookup values left unused.
- **Lookups: delete unused values on every tab:** the Lookups page's **Delete … unused** button, which tags had,
  now works for categories, collections (with their subcollections), subcollections, scales, sculptors and releases
  too (`DELETE /api/lookups/{kind}/unused`, replacing `/api/tags/unused`).
- **Lookups: delete several values at once:** tick rows (the header's box ticks every row shown, after a search
  too) and **Delete N selected**; the confirmation says how many models lose the values.

## 2026.48.2 — 2026-11-26

- **Find by Image and deleting records after a sync:** a sync gave the CLIP vector index's storage rows new
  internal ids (sqlite-vec reads them by those ids, which a column named `rowid` hid from the sync). Searches
  could then read the wrong vectors, and deleting an image with a vector failed with "Could not fetch vector data
  … opening blob failed", which stopped *Update libraries* and any other cleanup of missing archives. Syncs now
  keep the ids, and opening a library puts damaged rows back in place (the server log reports
  `vector_chunks_fixed`).
- **Archives with the same tag in different case:** a new archive whose metadata lists a tag twice in different
  case (such as `NSFW` and `nsfw`) failed with "UNIQUE constraint failed: model_tags" and was not added; the tag is
  now linked once.

## 2026.48.1 — 2026-11-25

- **ONNX Runtime comes from NuGet:** Microsoft's ONNX Runtime repository is no longer on GitHub, so the component's
  download and the Docker image's build failed. The same version (1.22.0) now comes from Microsoft's NuGet packages,
  as the DirectML variant already did; the CPU download is larger (121 MB, every platform in one package).
  Installed copies need nothing. Mirrors need the new files (`microsoft.ml.onnxruntime.1.22.0.nupkg` and
  `microsoft.ml.onnxruntime.gpu.linux.1.22.0.nupkg`).

## 2026.48.0 — 2026-11-25

- **No automatic workflows:** the checks and the Debian package build no longer start on pushes and pull requests,
  only from *Actions*; the Nightly and MeshPeek schedules are disabled on GitHub.
- **Image order and cover:** editors drag a model's images into order on the detail pane's *Images* tab, and
  right-click an image → *Set as cover* to put it first; the first image is the cover everywhere (the pane, the
  image grid, sidecars). The cover now shows above the tabs on the *Images* tab too. The order is a new
  `images.position` column (older databases gain it on opening) and `PUT /api/models/{id}/images/order`.
- **A stopped crawl keeps missing records:** a crawl stopped (or aborted after repeated failures) before it read
  every archive no longer deletes or flags records it did not find; an archive moved into a batch it never
  reached kept being deleted with its tags, edits and thumbnails.
- **Job options are checked:** `POST /api/jobs` refuses unknown fields, so a misspelled option (such as
  `keep_mising`) is an error instead of being ignored.
- **Oversized GIFs no longer crash the server:** an animated GIF declaring a screen over 4096 pixels wide or tall
  is not animated, and GIF frames are decoded within the usual memory limits; a small file declaring 65535×65535
  asked for about 17 GB and aborted the server on every crawl.
- **The chosen cover survives maintenance:** *Generate Thumbnails* and a crawl of a changed archive keep each image's
  place in the model's order (matched by name), and *Prune Images* keeps the first images in that order, so the
  cover is no longer pruned. Pruning now also updates the folders' `METADATA.7z`.
- **Thumbnails stay with their images:** replaced thumbnails are deleted only after the database commits, so a failed
  or rolled-back write no longer leaves image records without thumbnails.
- **Password changes are rate-limited:** changing your password takes the same memory-bounded check as signing in,
  and repeated wrong current passwords lock the name out like failed sign-ins (429).
- **Account changes reach open connections:** a compute worker whose user is disabled, demoted below editor or
  signed out is disconnected within 30 seconds, and the event stream of a session that ended closes within a minute.
- **Inner library folders keep their settings:** a library folder added inside another takes over the excluded
  folders and folder patterns below it (and gives them back when removed), so excluded folders are no longer
  crawled again and their patterns no longer lost.
- **Link files are size-checked:** `.url` files over 1 MB, inside an archive or beside it, are no longer read when
  looking for a model's link, so a huge (or highly compressed) one cannot exhaust memory during crawls.
- **The AI status answers while the model loads:** starting the local AI model server no longer blocks
  `/api/ai/status` (or hangs it indefinitely when the AI job is paused meanwhile).
- **The desktop app stays responsive while a library starts:** reloading, *Switch server…* or quitting while a local
  library is starting (which can take minutes the first time) no longer freezes the window.
- **Rescans refresh the open model:** after a crawl or *Rescan*, the detail pane's file list, viewable files and
  warnings, and the *Statistics* page, reload instead of showing what they showed before.
- **Clear upload errors:** a refused image upload or *Find by image* search shows the server's (or proxy's) error,
  such as *Payload Too Large*, instead of a JSON parse error.
- **Cross-site request protection:** changes made with the session cookie need an `X-Requested-With` header, which
  the web client sends and no other site can, so a page on another port or subdomain of the same host cannot make
  them. Clients using `Authorization: Bearer` (the desktop app, compute workers, sync) are unaffected.
- **Stopped jobs show as cancelled:** a job stopped by hand ends as *Cancelled* even when its work ends with an
  error, instead of *Failed*.
- **Sort Files reports a half-done sort:** when the files moved but their records could not be updated, the job log
  lists every move, the sidecars are refreshed, and the error says to crawl the target folder.
- **The UnRAR download can be stopped:** stopping the components install stops it, and an endless or oversized
  response is cut off.
- **Archive reading fixes:** one ZIP member that cannot be read no longer hides the archive's other members
  (thumbnails, `info.json`); *Rescan* re-reads a fingerprint that was only size and time, as crawls do; images over
  50 MB beside an archive are skipped like those inside it.
- **Sort Files names match Windows:** trailing dots and spaces are dropped from folder and file names, as Windows does,
  so the stored path matches the file.
- **The desktop app asks before opening network paths:** a server page asking to open a folder or archive on another
  computer (`\host\share\…`) gets a confirmation first, since Windows connects there and may sign in with your
  account; *Its folder* no longer runs macOS app bundles or Windows shell folders.
- **Compute worker fixes:** another server's page cannot change the worker's components or folder; a components
  install that cannot start restarts the worker; the worker ends with the app even when the app is killed.
- **Verified downloads in the Docker image and the MeshPeek workflow:** the image checks pdfium's and ONNX Runtime's
  SHA-256, and the MeshPeek update accepts only version tags.
- **Steadier image ordering and selection:** a new image order shows at once, so two quick drags no longer undo each
  other; a search the server refuses no longer clears the table's selection.
- **Literal `_` and `%` in filters and searches:** folder filters, file-type and warning filters, the search box
  and the folder view's subfolders no longer treat `_` and `%` as wildcards (a filter on `Set_1` matched `SetX1`).
- **Including a folder again ignores case where excluding does:** on Windows, *Include* finds an exclusion
  spelled with other letter case.
- **Fewer small surprises:** query parameters refuse unknown names like request bodies; creating the same user
  twice at once answers 409 instead of 500; *Delete Files* can be stopped between files (the records of files
  already gone are removed); *Sort Files* drops its copy when a move between drives cannot remove the original;
  a model file asked for twice in one viewer batch loads both times; the desktop update dialog shows the version
  it installs in its usual spelling.
- **New thumbnails survive a reused image id:** SQLite gives a deleted image's id to the next new image, and
  cleaning up a deleted image's thumbnail right after another write stored the new image's thumbnail under that
  id could delete it (the image then showed none until *Generate Thumbnails*). Thumbnail cleanup now waits for
  other writes and keeps every thumbnail an image still uses.
- **Code simplified (no behaviour change):** duplicated helpers merged (Python string semantics, path suffix and
  stem, JSON id lists, model existence checks, database error messages, library setting getters), guard clauses
  and `let … else` in place of nesting, and nested conditionals in the web client's view logic rewritten as early
  returns.
- **Hooks are linted:** the web client's checks include `npm run lint` (ESLint with React's hooks rules:
  `rules-of-hooks` and `exhaustive-deps`, both errors), also in the *Server, web client and desktop shell*
  workflow. The three effects that left dependencies out on purpose use `useEffectEvent` instead.
- **Smaller browser and settings pages (no visible change):** the Settings page's Account, Library and Users tabs
  are files of their own, and the browser's pane resizing, Columns menu, folder menu and confirmations moved out
  of `BrowserPage.tsx` (482 → 328 lines; `SettingsPage.tsx` 682 → 85).
- **Worker tokens connect only a worker:** `POST /api/workers/token` now makes a compute worker session that opens
  `/api/workers/connect` and no other route (it was a full 30-day session of its user). *Settings → Workers →
  Worker sessions* lists them (editors their own, administrators everyone's) and ends one, which disconnects its
  worker within a minute (`GET /api/workers/tokens`, `DELETE /api/workers/tokens/{id}`). `server.db` gains
  `sessions.worker` on opening; workers started with an older token keep connecting until it is ended.
- **Duplicate STL files by size:** the *STL files* tab of *Duplicates* shows each archive's size and sorts the
  pairs by most shared files (as before), largest or smallest archive; the result's pairs carry `size_a` / `size_b`.
- **Desktop app, *Switch server…*:** it opened an empty (black) page instead of the start page, because the
  start page's address was read from the window before the page had loaded.
- **Help menu (desktop app):** *Help → StlArchivist Help* (F1) opens the connected server's help pages, or the user
  guide in the browser from the start page; *Help → Changelog* opens the changelog in the browser.

## 2026.46.2 — 2026-11-15

- **Search by field with boolean operators:** the search box takes `title="batman" OR creator="loot studios"`: a
  search field (those of the search options), `=`, a word or a quoted value (found inside the field), combined with
  `AND`, `OR`, `NOT` (in capitals) and parentheses. Terms side by side must all match; plain words side by side are
  still one phrase. Text without a field or an operator, or that does not form a query, is searched exactly as typed
  (quotes, parentheses and spaces included), as before.
- **Low compression warning everywhere:** *Archive with low compression rate* (*Settings → Library → Warnings*, off
  by default: an archive at least the threshold, 0.95 by default, times the size of its files unpacked) is now a value
  of the *Warnings* filter, and *Rescan* raises it too (it used to drop it).
- **Excluded folders:** *Exclude a folder* on a library folder (*Libraries*) picks a folder inside it that crawls and
  monitoring skip, with the folders inside it; the records of its archives are removed at once (the files stay). It is
  listed as *Not crawled* with a button to include it again (`PATCH /api/libraries/folders/{id}` takes `exclude` and
  `include`; folders list `excluded_folders`; new table `excluded_folders`). A crawl started inside an excluded folder
  crawls nothing; folders compare as crawls compare them (letter case only on Windows); a folder holding another library
  folder cannot be excluded (remove that folder from its library instead).

## 2026.46.1 — 2026-11-12

- **AI fill in Mass edit:** asks the AI model about every selected model for the fields it can infer (as *AI data* in
  the editor) and saves them in one job: empty fields only unless *Replace filled fields*, new tags added (job
  `ai_fill`).
- **Infer with AI in Mass edit:** proposes the path pattern from the selected models' paths (`ai_pattern` takes model
  `ids` as well as a `folder`).
- The Jobs page names the AI jobs (AI data, AI fill, Infer pattern, AI metadata check).
- **Fixed: the model editor could crash** ("Duplicate options are not supported") when a suggestion list held a name
  twice, such as subcollections with the same name in different collections (listed together when the collection is
  new, for example after *AI data* filled it). The editor's lists now hold each value once.
- **The AI metadata check applies its suggestions:** each problem shows the current and the new value with a checkbox
  (ticked when the field can take the suggestion); *Apply selected* saves the ticked ones, one save per model (scales
  replaced by the suggested list, a year keeping the date's month). *Edit* still opens a model.
- **A page error no longer leaves a black window:** the client shows the error with *Reload* and *Try to go on*
  instead of an empty page.
- *AI metadata check…* in a right-click menu checks the right-clicked models (it used to take the selection).
- **AI metadata check:** *Actions → AI metadata check…* asks the AI model to check the selected models' catalogued
  fields against their paths, file names and the library's names (implausible or contradicted scales, misspelled names,
  titles that do not match, values in the wrong field, impossible years) and lists each problem with a suggested value;
  nothing is changed, and *Edit* opens the model (job `ai_check`, read-only, text only).
- **Infer the path pattern with AI when crawling:** *Infer with AI* in the crawl dialogs (*Libraries → Crawl* and
  *Crawl with a pattern…*) sends up to 40 archive paths below the folder, spread over its sub-folders, with the
  library's creators, sculptors, releases and collections found in them, to the AI model and fills the pattern field
  with its answer (only the pattern tokens are accepted), with how many sampled paths it reads (job `ai_pattern`,
  read-only, the same folder access as a crawl).
- **AI data in the model editor:** a button that asks the AI model about the model being edited for every field it can
  infer (title, creator, type, date, sculptor, release, collection, subcollection, category, scales, description and
  tags) from its images, archive path, file names and catalogued metadata. The prompt offers the library's existing
  names (those written in the path, or the whole list when it is short) and replies are matched to their spelling. It
  fills only empty fields and adds new scales and tags, for review before saving (job `ai_fields`, read-only).
- **Mass edit can clear tags:** a **Clear** box beside *Tags* removes the selected models' tags; with tags typed too,
  they replace the old ones. Typed tags without it are now **added** to each model's tags, as the field always said
  (they used to replace them).
- **The AI tagger can use any OpenAI-compatible endpoint**, by default Google's for **`gemini-flash-lite-latest`**:
  *Settings → Library → AI tagger → OpenAI-compatible endpoint* sets the model (library setting `openai_model`), the
  endpoint's base address (requests go to `<address>/chat/completions`; OpenAI's, a local server's or any other) and its
  API key. The address and key are kept together in `server.db` and only administrators change them
  (`GET`/`PUT /api/ai/openai`), so a key is only ever sent to the address saved with it. `ai_provider` takes `openai`.
- **Save & next in the AI tagger asks about the next model at once** (unless its suggestion is already there or
  coming).
- The AI tagger's help describes the current models and providers.
- **The AI tagger can use Qwen3-VL 4B, now the default**, which is better at recognising models and reading text in
  pictures, and is Apache-2.0 (Qwen2.5-VL 3B's licence limits commercial use). *Settings → Components* lets you
  choose the model: both can be installed, and choosing one that is already downloaded switches to it without
  downloading (`ai/models/selected.txt`). Existing Qwen2.5-VL installs keep working until you switch. Only Qwen2.5-VL
  still asks you to accept its licence. The AI status and compute workers report the model in use.
- **The AI tagger can use a free OpenRouter model** instead of the local model: *Settings → Library → AI tagger*
  chooses **OpenRouter**, a model (its free models that read images are suggested from openrouter.ai; any other
  model's slug, or its openrouter.ai page, can be pasted) and its API key. The
  prompts and tag cleaning are the same as with the local model. The key is kept in `server.db` (never in
  `settings.json`, which travels in backups and syncs) and is never sent back to clients. New library settings
  `ai_provider` (`local` or `openrouter`) and `openrouter_model`; `GET`/`PUT /api/ai/openrouter` (whether a key is set,
  set or remove it, administrators); `server.json` `ai.openrouter_url` for a proxy. Errors a model server puts in its
  reply (a rate limit, a bad key) are shown as they are, with OpenRouter's reason.
- **A rate limit stops the AI tagger's batch job** at once (the models done so far stay saved), with the reason as a red
  line in the job's log. Lines of any job's log that start with `Error:` are shown in red; models the batch skips
  for other errors are logged that way.
- **The model viewer has MeshPeek 0.5.10's loaders and renderer**: see its [release notes](https://github.com/mankoc/meshpeek/releases/tag/v0.5.10).

## 2026.46.0 — 2026-11-09

- **Development happens on the `development` branch; `main` only receives releases.** A release (Actions → Release)
  raises the version, merges development into main, tags it and publishes the installer and the Docker image. The version
  no longer rises with every commit: notes gather here until then.
- **Nightly builds:** every night when development changed, or by hand (Actions → Nightly): the installer on the rolling
  `nightly` pre-release, and the Docker image as `:nightly` and `:nightly-<commit>`. They show "nightly <commit>" beside
  the version in About, and the app's update check never offers them.
- `tools/version.py` has `note`, `release`, `current` and `notes`; `GET /api/system/info` carries `build`.
- **The detail pane is reorganised:** the title, one row of actions that all look alike (View model, Download, Files, an
  **Open** menu for MeshPeek, the archive program and the folder, and copy path), then three tabs. **Images** is the one it
  opens on, and the last tab chosen stays chosen. **Details** lists every field with a value, now with scales,
  compression, file and STL counts, presupports, the date added, the description and the source link. **Files** takes the
  place of the Files window: it names each warning and why it is raised, above the tree that highlights the files behind
  them. On Details and Files the first image shows as the cover.
- The model details (`GET /api/models/{id}`) also carry `presupports`, `compression_rate`, `sequence`, `created_at`,
  `to_print`, `url`, `description`, `scales`, `file_count` and `stl_count`.
- The archive's file tree fits a narrow pane.
- **The cover image in the details pane fits the pane's width** at the image's own proportions, up to twice as tall as
  wide: only a taller image is cropped (from its top). It used to be cut to 170 pixels high.
- **A folder's path pattern is for the archives directly in it.** Its sub-folders keep their own, or the library
  folder's when they have none. **Changed:** a sub-folder used to take the nearest pattern above it. A folder whose
  archives sit in sub-folders now needs a pattern on each of those sub-folders, in Settings → Patterns.
- **Settings → Patterns lists every folder holding archives,** with how many it holds directly and the pattern it uses, to
  set, change or forget one (with a filter for big libraries; `GET /api/libraries/folders/{id}/folders`).
- **Pattern samples are picked at random** among the archives directly in the folder, with **Other samples** for more,
  in the crawl dialog and while editing a pattern in Settings.
- **Adding an image to a model clears "Archive without images"**, whether a view captured in the model viewer or an
  image dropped on the details pane. Rescan, crawls and *Check images warning* count such images too (an image whose
  name the archive's file list lacks), as they already did images beside the archive, so the warning doesn't come back.
- **The library keeps its state while you visit another page:** filters, open folders in the filter pane, the selection,
  the detail pane and the scroll position are as you left them when you come back from Settings or any other page.
  Leaving it closes its drawers, dialogs and menus, and Ctrl+A on another page no longer selects models.
- **Linux packages:** each release, and the nightly, has two .deb packages (amd64; Debian 12, Ubuntu 22.04 and newer).
  `stlarchivist-server` installs the server and its web client as the `stlarchivist` systemd service (port 8770, library
  in `/var/lib/stlarchivist`, settings in `/etc/default/stlarchivist`); the desktop app's package has the server and the
  web client inside. The server package is installed and started in CI as a check.
- **Vitest 5:** the web client's test runner moves from 3.2 to 5.1, which clears the audit's advisories (2 critical,
  1 moderate, in `tinypool` and `@vitest/mocker`, test tooling only). It needs Node 22.12 or newer to run the tests.
- **Tags and scales are deleted, merged and filtered much faster on big libraries:** their links to models get an
  index. On 100,000 models, deleting 1,000 unused tags took a minute, during which edits failed with "database is
  locked"; it takes milliseconds. A tag merge or a tag filter is about a hundred times faster.
- **Monitored folders keep being checked.** When the monitor queued the first job since the server started, it stopped
  for good, and its crawl waited until another job started.
- **The server stops cleanly within a few seconds:** also on SIGTERM (`docker stop` and Docker updates, which used to
  kill it after ten seconds without writing the sidecars of the latest edits), and also while a job runs: the job is
  asked to stop and queued ones are cancelled, where stopping used to wait until the job ended.
- **Security:** full-size images (`GET /api/images/{id}/original`) are read only from inside the model's library
  folder: an image's file name, from an upload or a `METADATA.7z`, could name any image file on the server. Uploaded
  images keep only their file name. Full-size images are read four at a time, and not past the 50 MB a crawl reads.
- **Security:** the sync routes that take a body of any size refuse anyone but an administrator before reading it (a
  viewer could make the server hold whatever it sent), and sign-in attempts sent all at once no longer get past the
  lockout after five failures.
- **Two exports of one folder's sidecar no longer overlap** (a crawl's and the one after an edit wrote the same file at
  once): exports run one at a time.
- **The web client catches up after its connection to the server breaks** (a server restart, sleep, the network): it
  reloads what it shows and the job list, which missed the changes meanwhile.
- **Faster:** the search box (about twice as fast), embeddings during a crawl (one request per 50 archives instead of
  one per archive), and the library page (typing in the search box and dragging a pane's edge no longer redraw the
  whole page).
- **Find duplicates by metadata (Levenshtein)** can be stopped while it compares, and keeps at most 100,000 groups.
  Idle sign-in sessions are deleted when a new one starts, not only when presented again.
- **Nightly and release builds retry GitHub downloads** that answer 504: the installer's NSIS (bundling is tried up to three times) and the Docker image's pdfium and ONNX Runtime. Two nightlies failed on them.
- **A new icon: the dragon,** half scales and half wireframe, on a transparent background: the desktop app, its installer and Linux package, the start page, the web client's tab and the README.
- **`.jfif` images are read like `.jpg`:** in archives and beside them, for thumbnails, Rescan, *Archive without images* and full-size viewing (as `image/jpeg`).
- **A PDF that gave the thumbnail counts as the archive's image:** an archive whose only picture is a PDF's first page no longer gets *Archive without images*, in crawls, Rescan and *Check images warning*. Without the PDF library (no thumbnail) the warning stays.
- **Security:** the bundled SQLite is updated (rusqlite 0.41.1, libsqlite3-sys 0.39.1) for RUSTSEC-2026-0459 (CVE-2026-119375 in C SQLite).

## 2026.45.41 — 2026-11-06

- **Warnings show in the detail pane, and the Files window highlights by them.** A model's details never carried its
  warnings, so the badges, *Warning details* and the highlighting of files and folders (new in 2026.45.27) never appeared.
- **Path and other filters work together.** With a warning or any other filter on, the Path section emptied, so no folder
  could be chosen. It now lists the folders left, and always a selected one.
- **The filter pane uses the whole height:** open sections are no longer cut off at 320 pixels with a scrollbar of their
  own; the pane scrolls as one.
- **The filter pane can be resized:** drag its right edge; a double-click resets it. The width is remembered in this
  browser.
- **The crawl dialogs show a sample:** what the pattern being typed reads from the folder's first archives, as the crawl
  would (`GET /api/libraries/pattern-sample`).
- **Settings → Patterns** lists the patterns stored for library folders and the folders inside them, to change or forget.

## 2026.45.40 — 2026-11-06

- **Code structure, with no change in behaviour:** a crawl now reads as a list of named steps, `upsert` is split into its
  new values and its images, and `Missing` and `Thumb` are structs instead of positional tuples.

## 2026.45.39 — 2026-11-06

- **Code structure, with no change in behaviour:** `jobs.rs` is split by subject into `jobs/`, and `JobResult` moved
  there from `dupes.rs`. The overlapping `storage` modules have clearer names: `library` is `queries`, `views` is
  `model_views`, `browser` is `model_files`, `edit` is `writes` and `model_edit` is `model_editor`.
- **Repeated helpers merged:** one parser each for thumbnail references and stored perceptual hashes, one list of archive
  suffixes, and `stl_proc::no_window` for the console window blocks.
- **Schema leftovers removed:** the unused `filter_cache` table goes at start, and so do the `ADD_COLUMNS` entries SQLite
  would have refused (`NOT NULL` without a default).

## 2026.45.38 — 2026-11-06

- **The Lookups page has Sculptors and Releases tabs:** rename, delete, merge and *Merge similar*, as for the other lists.
- **A sub-folder's stored path pattern can be changed or forgotten on the Libraries page,** and its sidecar now keeps it
  (an optional `folder_pattern` key; older readers ignore it). A pattern already set isn't overwritten by an import.

## 2026.45.37 — 2026-11-06

- **RAR archives read much faster with UnRAR:** one run reads all the members needed, instead of one run each, which
  decoded a solid archive from its start every time. 30 members of a solid archive took 1.96 s and now take 0.10 s.
- **An unreadable member in a `.rar` or `.7z` no longer hides the rest,** as already in a ZIP: an encrypted RAR member
  or a damaged 7z block costs only its own members. With nothing readable, the error is still reported.
- **CLIP embeddings prepare a batch's images on all cores,** so a GPU waits less, and the search for duplicate images
  keeps one copy fewer of every vector.

## 2026.45.36 — 2026-11-06

- **Editing a title, sequence or To print cell no longer reloads the filter pane** on any client, and the server keeps
  its filter tree. Clients reload only rows. Other edits can change the pane, so they still reload it.
- **A crawl leaves other folders' disks alone,** so idle drives stay asleep. It checks a record outside the crawled
  folder only when a new archive may be that record (same content, or same name and size), so moves between libraries
  are still found. **Changed:** a gone archive elsewhere is now marked missing when its own folder is crawled, not by
  any crawl.
- **A crawl reads each new archive's catalog once,** not twice.
- **Rescan reads archives in parallel,** with the crawl's worker setting.
- **Big sidecars aren't rewritten back to back:** a sidecar is one file, so after an export the server waits ten times
  as long as it took, up to a minute, before the next. Quitting still writes what's pending.

## 2026.45.35 — 2026-11-06

- **Generate Thumbnails is about nine times faster:** archives are read and converted in parallel (the crawl's worker
  setting), only the images needed are read, and each model's thumbnails go to the store in one commit. 60 archives of
  12 images, keeping 3, took 7.8 s and now take 0.85 s. Images that can't be read give way to the next ones.

## 2026.45.34 — 2026-11-06

- **`rust-toolchain.toml` pins Rust 1.99.0** for development and CI, and the Docker image builds with the same version.
- **CI also runs the server's tests on Linux,** which is what the Docker image ships, and reports dependency advisories.
- **`tools/version.py` raises the version** and adds the changelog section. The MeshPeek workflow uses it too.
- **`web/openapi.json` and `docs/api.md` no longer carry the version,** so they change only with the API.
- **Removed leftovers:** `tools/create_ai_model.py` (it served the Python tagger), `mailmap.txt`, the agent state files,
  the Python launch configuration and most Python entries in `.gitignore`.

## 2026.45.33 — 2026-11-06

- **Find by Image reads less:** only the hashes of all images, then the details of the matches. On 400,000 images a
  search's read takes 0.2 s instead of 0.6 s and holds 28 MB instead of about 100 MB.
- **Job progress events leave out the job's list of ids:** 589 KB per event became under 2 KB for a job on 100,000
  models, and jobs no longer copy that list at every step. `GET /api/jobs/{id}` still has the whole request.
- **Four redundant database indexes are dropped** at start, as each was the start of a longer one. Writes do less work.
- **The web client loads pages when they're opened,** so the main script goes from 1,092 KB to 897 KB. The folder tree
  in the filter pane is no longer rebuilt on every render.

## 2026.45.32 — 2026-11-06

- **Renaming, merging or deleting a tag, scale, category, collection, subcollection or creator now updates the
  `METADATA.7z` sidecars** of the models involved. They used to keep the old name.
- **An encrypted image in a ZIP no longer hides the archive's other images.** Only that member is skipped. An archive
  where nothing can be read still reports the error, so Rescan doesn't take it for an archive with no images.
- **Crawls read sidecars before taking the database's write lock,** so edits don't wait while a sidecar's thumbnails
  are decompressed.
- **The desktop app stops its local server cleanly,** so sidecars of the latest edits are written. It closes the
  server's standard input (`STL_STOP_WITH_STDIN`), and kills it only if it hasn't stopped after 15 seconds.
- **The desktop app keeps the previous server log** as `stl-server.previous.log`, for when a run crashed, and a crash
  can no longer leave `servers.json` half written.
- **Updates check the installer's checksum** against the SHA-256 GitHub publishes for it, and refuse to run a download
  that differs.

## 2026.45.31 — 2026-11-06

- **A damaged archive can no longer crash the server.** A ZIP whose header claimed an impossible size ended the
  whole process, not just the crawl; reads now take what is in the file. A ZIP member can no longer inflate
  far past its declared size, and stored RAR members are read the same safe way.
- **Sign-in is harder to abuse:** names longer than any account's are refused without being remembered, so they
  can't fill memory, and four password checks run at a time.
- **Delete files, Sort files and other tools find archives named in decomposed Unicode** (some macOS names). Delete
  files used to remove the record and leave the file.
- **Responses are compressed** (gzip) for JSON and the web client's files, which helps on slower links. Images
  and archives aren't, and downloads keep their size.
- **Downloads read 256 KB at a time** instead of 4 KB.
- **Bursts of library changes are one reload** in the web client, 0.3 seconds after the first.

## 2026.45.30 — 2026-11-06

- `docs/rust-migration-plan.md` is frozen as history: the migration is finished, and changes are recorded here only. Its compatibility rules still apply.

## 2026.45.29 — 2026-11-06

- The help, user guide and README cover this week's changes: per-folder patterns in the folder menu and
  Rescan, what hiding a filter value keeps, exact creator matching, collisions in Sort files, the highlighted
  files, and new troubleshooting entries for a library marked missing, an unreadable folder and *images not read*.

## 2026.45.28 — 2026-11-06

- **Each folder keeps the path pattern it was crawled with.** A folder inside a library can now have its own
  (*Crawl with a pattern…* in the filter pane's folder menu; the Libraries page lists them), and every later
  crawl of the library, monitored ones and *Update all* included, uses it for the archives below that folder.
  They live in a new table, `folder_patterns`, added by itself when the server starts.
- **Rescan uses the folder's pattern**: it fills empty fields from it, as a crawl does.

## 2026.45.27 — 2026-11-06

- **The Files window highlights the files behind a model's warnings**: they stand out, pointing at one
  says which warning it triggers, and folders holding one are marked, so a closed folder hides nothing. The
  CRC column is gone (the API still gives it).

## 2026.45.26 — 2026-11-06

- **Merge similar** on the Lookups page, on every tab and for creators: it lists near-duplicate names by
  spelling (ignoring case), by sound, or by shared words, with how many models use each, and one click on
  the name to keep merges the pair. Subcollections are compared within their collection. The old desktop
  app had this; the web client only merged by hand.
- **Merge the two selected** now works for tags and scales, where it failed.

## 2026.45.25 — 2026-11-06

- The README no longer lists the limit on custom presupport patterns that 2026.45.24 removed.

## 2026.45.24 — 2026-11-06

- **Custom presupport patterns can be any regular expression**, not only the subset the old Python app
  could also read. The messages that sent you to "the desktop app" for such patterns are gone.
- **Problems with sidecars are reported.** A `METADATA.7z` that cannot be imported or written now shows
  as a warning in the crawl's log; it used to pass silently, or log *Updated* regardless.
- The crawl no longer carries the fallbacks to the retired Python app: its host is two calls (PDF
  thumbnails, CLIP vectors) instead of a request protocol, and the options nothing set are gone. Presupport
  patterns are compiled once per crawl instead of once per archive, and an invalid one now costs only
  the presupport warning, not the archive's presupport value and scales too.
- `metadata.json` in sidecars is written by `serde_json` instead of a copy of Python's JSON layout. The file
  reads the same; older versions read it as before.

## 2026.45.23 — 2026-11-06

- **Crawls use far less memory.** Only the images that become thumbnails are read (the first *Thumbnails
  per archive*, in catalog order; for a 7z that can be other images than before, for new crawls only),
  and their bytes are let go once the thumbnails are made, instead of
  every image of a batch of 50 archives staying in memory: 3 GB down to under 80 MB on a test batch.
  A solid 7z also stops decompressing sooner.
- **Images beside archives are decoded once per folder**, in parallel, instead of again for every archive:
  200 archives sharing 5 images went from 54 s to under half a second.
- **Filtering is much faster**: a click no longer recomputes the counts over the whole library, which are
  kept, and the sections are read at once. On 100,000 models a creator went from 880 ms to 13 ms, a tag
  from 1,060 ms to 240 ms and a folder from 700 ms to 130 ms.

## 2026.45.22 — 2026-11-06

- **Sort files no longer overwrites files.** Two moves with one destination (archives with the same
  name, or a `cover.jpg` from each of two folders sorted together) both got the same "free" name, and
  the second replaced the first. Each now gets its own name, and the preview shows *COLLISION*. An
  archive already where the pattern puts it stays there instead of becoming `name_1`.
- **A crawl no longer deletes the record of an archive that is on disk.** A record marked missing (by a
  monitored crawl, say) was deleted by the next crawl even when its archive had come back. Crawls now
  clear the mark, and a monitored folder starts a crawl when a marked archive returns.
- **A crawl no longer takes what it cannot see for deleted.** The records below a folder that could not
  be read stay as they are, and a library that comes back empty (an unmounted share) has its records
  marked missing, not deleted, until the archives are found or *Remove missing archives* deletes them.
  *Update all* does not clean those up either, and a monitored folder with no archives left is not crawled.
  This also means a folder you emptied on purpose is marked rather than deleted. Crawl results now say how
  many records were moved, deleted or marked missing, and when a folder could not be read in full.
- **An unreadable member no longer costs an archive its file list.** When images could not be read (a
  RAR without UnRAR, an encrypted member, a ZIP method the reader lacks) the catalog already read was
  dropped too, leaving no STL list and false *without images* and *without printable files* warnings.
  The crawl now keeps the list and logs a warning, Rescan updates what it can, and Generate thumbnails
  leaves the images the model has.
- **Excluding a filter value keeps models without a value**: excluding one warning hid every model with
  no warnings, and excluding a creator every model with no creator.
- **Creators and sources are matched exactly**, as the filter pane lists and counts them, so names
  starting with a non-ASCII capital ("Élan") can be selected. `Alice` no longer also selects `ALICE`,
  which has its own row and count.

## 2026.45.21 — 2026-11-06

- **Clear finished on the Jobs page** removes done, failed and stopped jobs from the list. Jobs holding
  results that other pages show (duplicate searches, record lists, AI suggestions) stay.
- The pattern help in Sort files points to *Missing fields* instead of saying a missing value is always
  `_unknown`.

## 2026.45.20 — 2026-11-06

- **Sort files remembers the last target folder** in this browser, as it does the pattern.

## 2026.45.19 — 2026-11-06

- **Sort files can choose what missing fields become**: *Missing fields* writes *unknown* as before,
  leaves them empty, or uses your own text. Left empty, a folder level is left out and an empty file
  name keeps the archive's name.
- **Security:** a `..` segment in a pattern or a field's value could move archives outside the target
  folder. Segments of only dots now count as empty.

## 2026.45.18 — 2026-11-06

- **The table can be sorted by Date**: click the *Date* header to order models by release year, then
  month. Models without a date stay last in both directions.

## 2026.45.17 — 2026-11-04

- **The model viewer has MeshPeek 0.5.9's loaders and renderer**: `.ags` files show their raft and
  bracing as RuneBrace does.
- **Security:** a Lychee `.lys` file could make the server open a path named inside it (`libraryFile`
  objects). Such objects are now skipped: model files never open other files on the server.
- MeshPeek's crates are no longer copied into this repository: `meshpeek-core` and `meshpeek-render`
  come from the MeshPeek repository by release tag. A daily workflow, `meshpeek.yml`, moves to each new
  release, rebuilds the viewer, runs the checks and pushes to `main`.

## 2026.45.16 — 2026-11-04

- **Long lists in the filter pane are grouped by first letter.** *Creators*, *Tags*, *Sculptor*,
  *Collection* and *Release*, when they hold more than 15 values, show a row per letter that
  opens on a click, with its values' counts added up. All digits share one group (**0-9**); accents
  and leading punctuation are ignored, and names with neither letters nor digits go under **#**.

## 2026.45.15 — 2026-11-04

- **The model viewer has MeshPeek 0.5.8's loaders and renderer.** Binary PLY files load about five
  times faster and Lychee scenes faster.
- **Fixed in the model viewer:** binary STL files whose header gives the wrong triangle count
  now load, as do ASCII STL files with names or comments that are not UTF-8. PLY colours stored as
  floating-point or 16-bit values no longer show as black, `diffuse_red/green/blue` are recognised,
  and OBJ vertex colours written from 0 to 255 are no longer all white.

## 2026.45.14 — 2026-11-04

- **`.ags` support projects** open in the model viewer, with MeshPeek's loader: the model, its
  supports and a raft rebuilt from their feet. Only projects that store their model open;
  one that only names a model file is refused.
- Crawls and rescans list `.ags` files with the archive's printable files, and an archive with one
  counts as *Presupported*. Archives already in the library show this after a rescan.

## 2026.45.13 — 2026-11-04

- **Check for updates** (*Settings → Account*, saved for your account, off by default). While
  it is on, the server asks GitHub for the latest release when you open StlArchivist and at
  most once a day, and a banner announces a newer version with a link to it. Closing the banner
  hides that version.
- **Download and install** in the banner (desktop app on Windows): after a confirmation, the app
  downloads the release's installer from GitHub, runs it and closes.
- Server: `GET /api/system/info` returns `update` for users with the check on.

## 2026.45.12 — 2026-11-03

- **Removed Import from a web page** (2026.45.11), with its routes, the desktop app's reader
  window and the `web_allow_private` setting.

## 2026.45.10 — 2026-11-02

- **Duplicates: delete an archive from the results.** A bin button before each archive (STL
  files, Images and Metadata tabs) deletes its file after a confirmation, moving it to the
  trash folder when one is set, and removes the model. The row then shows *Deleting…*,
  *Deleted* (struck through) or why it could not be deleted. Editors only; the button is
  inactive until *Allow Delete files* is on in the library settings.
- A **Delete files** job that could not delete any of its archives now ends as failed, with the
  first reason, instead of "0 archive(s) deleted, 1 failed".

## 2026.45.9 — 2026-11-02

- **Fixed: links did nothing in the desktop app** (the URL column, the project link in
  *About*, the licence links in the components list). Web pages now open in your default
  browser; pages of the server, such as an image's original, open in a window of the app.

## 2026.45.8 — 2026-11-02

- **A tidier library toolbar.** The search options are a button inside the search box; the
  count says how many models are selected, with **✕** to clear the selection. *Select all*
  is gone: the table always has its checkbox column (the header's box selects all or none;
  **Ctrl+A** still works, also in the image grid). **Mass edit** stays a button, and one
  **Actions** menu holds the rest: *AI tagger*, *Clear warnings*, *Rescan*, *Generate
  thumbnails*, *Sort files*, *Delete files* and *Remove from library*. Table / Images are
  icons, and *Columns* is an icon at the right end of the table header.
- **The right-click menu of a row or image** has the same actions, plus *Edit…* (one model)
  or *Mass edit…*, and for one model its archive: *Download*, *Open folder*, *Open in
  MeshPeek*, *Open in packer* and *Copy path*. Viewers get it too, with the archive's part.
- **The filter tree:** a folder (also a year, or a collection with subcollections) opens or
  closes on a click; a **double-click**, or a click on its mark, filters by it.
- **Paths relative to their library** (*Columns* menu, saved for your account): the Path
  column shows each path below its library folder; the full path is its tooltip.
- **The URL column** links web addresses (they open in a new tab).
- **Fixed:** paths mixed separators on Windows (`F:/STL\00 - Kickstarters\…`) when the
  library folder had been stored with `/`; they are spelled `F:\STL\…` now.

## 2026.45.7 — 2026-11-02

- **Mass edit's sculptor, release, collection, subcollection and category** suggest values
  like its other fields (those starting with what you type first).
- **Esc while suggestions show** closes the list; a second Esc cancels a table cell's edit.

## 2026.45.6 — 2026-11-02

- **Suggestions while editing.** Editing a cell of the library table and the typed fields of
  *Mass edit* (title, creator, type, date, scale, tags) list the values already in the
  library that match what you type, the ones starting with it first. **↑**/**↓** choose one,
  **Enter** or a click takes it. In tags and scales the suggestions are for the item after
  the last comma. Picking a value in a single-value cell saves it.

## 2026.45.5 — 2026-11-02

- **Open in packer** (desktop app): the detail pane opens the model's archive in an archive
  program. PeaZip, else 7-Zip, is found on the `PATH` or in Program Files;
  *Settings → Account → Archive program on this computer* chooses another one (WinRAR, …).

## 2026.45.4 — 2026-11-02

- **The AI tagger leaves collection and subcollection alone.** It no longer asks the model
  for them, suggests them or saves them; the drawer has no fields for them.
- **Clear warnings** in a model's right-click menu (editors): removes the warnings of the
  selected models, for false positives. A rescan detects them again.

## 2026.45.3 — 2026-11-02

- **Sort files can be resized:** drag the dialog's bottom-right corner; the preview table
  takes the extra height. The size is remembered in this browser.

## 2026.45.2 — 2026-11-02

- **Mass edit can be resized:** drag its left edge (double-click it for the usual width).
  The width is remembered in this browser.

## 2026.45.1 — 2026-11-02

- **Mass edit's path pattern** has the token help (**?**) and **Saved** patterns of Sort
  files (kept apart from Sort files' list). The values it reads from the first five paths
  show as you type; **Show all parsed values** parses every selected model.

## 2026.45.0 — 2026-11-02

- **Highlight models with warnings** (*Settings → Account*, saved for your account). In
  the library table, rows of unreadable archives are red and rows with any other warning
  yellow. Off by default.
- **Crawl or rescan a folder from the filter tree.** Right-click a folder in the *Path*
  section (editors): *Crawl this folder* takes new and changed archives, *Rescan this
  folder* reads every archive again. The folder is crawled as a part of its library (the
  library's pattern applies) and is not added as a library folder. Archives gone from it
  are removed; records elsewhere are left alone.
- **Shift+click in the table** selects a range of rows without highlighting the text between
  the clicks.

## 2026.44.18 — 2026-11-01

- **Jobs can be paused and continued** (*Jobs*, editors). A running job stops at its next
  safe point and waits; a queued one waits, and the jobs behind it run first. The badge
  says *paused*, and the status bar shows it too. Stop still works on a paused job.

## 2026.44.17 — 2026-11-01

- **Maintenance: *Re-read links and info.json*** (*Settings → Maintenance*, editors). It
  opens every catalogued archive again for its `.url` link and `info.json`, and also looks
  beside the archive and in the folder above, as a crawl does. It does this without a
  rescan. URL, title, creator, type, description and release fill empty fields, or replace
  the stored ones with *Replace stored values*. Tags are added. This fills the URLs of
  records crawled before 2026.44.15.

## 2026.44.16 — 2026-11-01

- **A model's link is also found one folder up**, when that folder has at most 6 subfolders:
  a model folder with its `.url` next to part folders such as `Supported/` and
  `Unsupported/`. A folder with more subfolders holds many models, and its links are not
  used. The lookup order is: inside the archive, beside it, a `…-links` folder, then the
  folder above.

## 2026.44.15 — 2026-11-01

- **Fix: crawls store the model's URL.** The link from a `.url` file or `info.json` was
  read but never saved. A crawl that finds no link keeps the URL already stored. To fill
  existing records, rescan them (*Archives → Rescan*) or crawl their folder again.
- **Fix: one unreadable detail no longer loses an archive's metadata.** An `info.json`
  that is not valid JSON or has a list where text was expected, or a RAR archive's link
  lookup, made the crawl drop everything it had read (title, creator, tags, …). Now only
  that detail is skipped.
- **`info.json` beside the archive:** read when the archive is the only one in its folder,
  as in a downloaded model's folder (archive, pictures, link, `info.json`). Inside the
  archive it still comes first. A byte order mark at the start is accepted, and the
  distributor gets its usual spelling (*cults3d* → *Cults3D*).
- **Sort files moves a folder's other files with its archives.** When every archive of a
  folder goes to the same folder, the pictures, links, `info.json` and other files in it go
  too (*FILE* rows in the preview). Subfolders stay. A folder left empty, or holding only
  its old `METADATA.7z`, is removed.

## 2026.44.14 — 2026-11-01

- **`{type}` token:** another name for `{source}` (the field the editor calls *Type*), in
  Sort files, crawls and Mass edit.
- **Sort files: token help and saved patterns.** A **?** button beside the pattern lists the
  tokens and their aliases (click one to add it to the pattern). **Saved** keeps patterns
  with your account: *Save this pattern* adds the current one, clicking a saved one uses it,
  and its × forgets it.

## 2026.44.13 — 2026-11-01

- **Fix: *Mass edit* no longer opens a blank window** when a subcollection name exists in
  more than one collection (for example *Marvel* in two collections). The subcollection
  suggestions repeated those names, and the suggestion box refused the duplicates, which
  stopped the whole page.
- **New folder when choosing Sort files' target:** the *Browse…* window has a *New folder*
  button that makes a folder inside the one shown and opens it. Editors can make folders
  inside the library's folders; administrators anywhere. New route: `POST /api/files/folder`.

## 2026.44.12 — 2026-11-01

- **Search options:** a *Search* button beside the library's search box chooses the
  fields to search: title, creator, source, sculptor, collection, subcollection, category,
  release, path, tags, description and URL. By default it searches title, creator,
  sculptor, collection, path and tags. It also turns on **fuzzy search**: every word must
  appear in one of the chosen fields, in any order, ignoring accents and case, and longer
  words may have a typo (one from four letters, two from seven). The choice is kept in the
  browser. `POST /api/models/ids` takes `search_fields` and `fuzzy`.
- **The Jobs button is always in the header**, not only while jobs wait or run.

## 2026.44.11 — 2026-10-31

- **The filter pane is read in parallel.** Its sections (creators, sources, dates, warnings,
  folders, tags, …) are read at once, each on its own connection, and each section reads
  its index once for both its counts and its list. On a 1.1 GB library on a hard disk
  after a restart, the pane is ready 5.8 s after the server starts instead of about
  7.4 s. With the database cached in memory it takes 71 ms instead of 0.5 s.
- **Tip for hard disks: run *Compact database*** (*Settings → Maintenance*, administrators)
  on an older library. Years of additions scatter each index across the file, and the disk
  spends its time seeking. On that library, compacting took 11 s, and the pane was then
  ready 1.6 s after a cold start instead of 5.8 s.

## 2026.44.10 — 2026-10-31

- **Select all in the library table:** a *Select all* button in the toolbar (and Ctrl+A
  outside text fields). It becomes *Select none* once everything is selected. While models are
  selected, the table shows a checkbox column: a row's checkbox adds or removes it
  (Shift: the range), and the header's checkbox selects all or none.
- **The filter pane loads faster after a restart.** The server reads the unfiltered pane as
  soon as it starts, while the window loads, and keeps it until the library changes. Opening
  the page again or reloading is then instant. With a 1.1 GB library on a hard disk, the pane
  took 9.8 s after a restart and now takes 5 s. The warning counts read a new small index
  (`ix_models_warning`) instead of every model. The first start after updating builds that
  index once (about 20 s on that library).

## 2026.44.9 — 2026-10-31

- **The desktop app opens the last library by itself:** the local library, or the server,
  opened last. *File → Switch server…* still shows the start page, which has a tick box to
  turn this off.
- **A local library starts in about a second instead of minutes.** Every start used to
  re-read the whole database to refresh its statistics. A 1.1 GB library on a hard disk took
  2–3 minutes after a reboot (27 s in a test copy; 0.6 s now). Statistics are now refreshed
  only where they are out of date, and a full refresh samples each index. A one-time check
  for the old "Archive inside archive" wording now runs only on libraries from the old
  desktop app.

## 2026.44.8 — 2026-10-30

- **A crawl's changed archives, listed:** clicking a crawl or *Update libraries* job opens
  its **Changes**: the archives it added, deleted and updated, under "New (n)",
  "Deleted (n)" and "Updated (n)". It follows the job while it runs. **Log** beside it shows
  the log as before. Up to 10,000 archives are listed per group; the rest are counted.

## 2026.44.7 — 2026-10-29

- **Archives with accented names are no longer reported missing.** Names like
  "Hüper3D - Thor.7z" can be stored on disk in decomposed form ("u" plus a separate
  accent), which the library did not match with its own spelling. Crawls and
  *Update libraries* then marked such archives missing although they were there. Downloads,
  the viewer, rescans, thumbnails, *Verify archives* and monitored folders also find them now.
- **Jobs show their counts:** a crawl or *Update libraries* shows a line
  "New: … · Deleted: … · Updated: …" under its status, updated as it runs. An archive moved
  from one folder to another counts as neither new nor deleted.
- **Clearer crawl logs:** the "N relevant file(s) extracted" line is gone (each archive's
  result line already says what was stored). The crawl ends with a summary
  ("Crawl complete: 3 new, 12 updated, 950 unchanged, 1 deleted"). Records that are kept
  but not found read "Not found on disk (record kept, marked missing): …".

## 2026.44.6 — 2026-10-26

- **Smart sync: only what changed travels.** Once both servers hold the same library (after
  a first sync), a pull or push sends only the database rows that changed, beside the
  thumbnails the other side lacks. The job's log says "only the changes (N of M rows)".
  - **How:** both sides fingerprint their rows in blocks of 128; the receiving side sends
    its fingerprints, and the sending side packs the rows of the blocks that differ.
  - **Checks:** the receiving side applies them to a copy of its library and checks the
    result matches the sender's before swapping it in. If anything changed there
    meanwhile, the sync sends the whole library instead, by itself.
  - **The whole database is sent** the first time, between servers whose databases differ
    in layout, when more than a third of the rows changed, and to or from servers before
    2026.44.6.
- **Backups before a sync or an import are a choice each time:** a tick box in the sync
  dialog (its default is the remote's setting) and in the import dialog.

## 2026.44.5 — 2026-10-26

- **Sync with other servers: pull and push** (*Settings → Backups & transfer → Sync with
  other servers*, administrators). This server starts every sync, so the other one only
  needs to be reachable from here; this one can be behind a router.
  - **Add a server…** signs in there once as one of its administrators. Only the session
    is kept, never the password; **Sign in again** renews it.
  - **Folder rules** map its folders to this server's, both ways: `D:\Minis` here is
    `/library` there, and the folders below follow.
  - **Pull** makes this library a copy of the other server's. **Push** makes the other
    server's a copy of this one.
  - Each sync shows first where every folder will go and whether it exists there, then
    asks you to type `REPLACE`.
  - The receiving side backs its library up first (on by default; the 3 newest
    `…_pre_import.7z` are kept), and its user accounts stay.
  - **Only the thumbnails the receiving side lacks are sent**: a repeat sync carries the
    database and the new images.
  - The receiving side must run the same version or a newer one. A server whose address
    leads back to this one is refused.
- **Import:** the import fills in thumbnails the package leaves out from this server's own
  store; a sync's packages do this, a backup has them all.

## 2026.44.4 — 2026-10-26

- **Columns move by a grip:** pointing at a column's header shows a grip (⋮⋮) left of its
  name; drag it onto another column's header (outlined while you are over it) to move the
  column there. The whole header follows the pointer, and the grip has a tooltip. (The
  headers themselves were the drag handle, which some browsers do not start a drag from.)
  The Columns menu and the guides explain the steps.
- **Fixed: nothing could be dragged in the desktop app** (only a "no" cursor everywhere): its
  window left drag and drop to Tauri's handler, which refuses every drag inside the page on
  Windows. Columns now move there, and images dropped onto a model are taken.
- **Column separators:** thin vertical lines between the library table's columns, just off the
  background colour.
- **About:** an ⓘ button beside **?** in the header opens *About StlArchivist*, which now
  shows the archivist picture of the help's start page and names the creator (MrIxolite), the
  server's version and the project's page. The desktop app has **Help → About StlArchivist**:
  a window with the same picture, the creator and the app's own version. The copyright
  (`LICENSE` too) is MrIxolite's.
- **The version is in the title:** the browser tab and the desktop window read
  `StlArchivist <version>` (the server's in the web client, the desktop app's on its start
  page).
- **Export and import a library** (*Settings → Backups & transfer*, administrators), to copy
  a library exactly to another server, for example from the desktop app to the Docker
  server:
  - **Export library** writes a backup and downloads it; that file is the package.
  - **Import library…** takes a package from the backups list, or one you upload (with
    progress). It lists the package's folders and checks each one at its place here: by
    hand, with **Browse…**, or with one rule for all (*replace the path start*
    `D:\Minis` with `/library`; Windows and Linux paths both work).
  - Typing `REPLACE` then replaces this server's library with the package while the server
    runs. Models, libraries, tags, thumbnails and library settings come along, with each
    folder at its new root; nothing is re-read.
  - User accounts and this server's trash folder stay. The library here is backed up first
    (`…_pre_import.7z`).
  - Any backup can be imported, including older ones and the earlier desktop app's.
  - Sync between servers is designed in the migration plan, to come later.
- **Moving a folder** (*Libraries → Move*, and the import) now also moves the images taken
  from beside its archives, which kept their old paths.

## 2026.44.3 — 2026-10-26

- **The Docker files are in `docker/`:** `Dockerfile` and `.dockerignore` moved there
  (`docker/Dockerfile`, `docker/Dockerfile.dockerignore`), and `docs/compose.yml` is now
  `docker/compose.yml` (download it from there). Build the image from the repository root
  with `docker build -f docker/Dockerfile -t stlarchivist .`.

## 2026.44.2 — 2026-10-26

- **Sidecars as a start:** a folder copied to another machine with its `METADATA.7z`
  sidecars is taken as they describe it: the records the crawl imports from a sidecar keep
  its fingerprints and their archives are not opened (unless an archive's size differs from
  the one the sidecar recorded: it changed). Their size and time are kept, so later crawls
  skip them too. Sidecars now record each archive's size.
- **A crawl opens only new and changed archives.** It no longer reads unchanged archives to
  fill in file lists or STL lists that a record lacks (records crawled before those were kept,
  or imported from a sidecar): **Settings → Maintenance → Read missing file lists** reads
  them when you choose, and *Rescan* does for its archives. (2026.43.21 had every crawl
  fill them.)
- **The Sidecars tab is one card:** the sidecar settings sit with the sidecar jobs, and
  *Generate sidecars* is now **Rebuild all sidecars** (it rewrites every `METADATA.7z` with
  the settings above it; off while sidecars are off).
- **Column order:** drag a column's header in the library table onto another to move it
  there; the order is saved with your account (`table_column_order`), and *Columns → Reset
  column order* goes back to the default. Columns added by later versions appear in their
  default place.
- **Fixed: a release's installer was not published when the account's Actions storage was
  full:** the release workflow kept every tag's installer as a run artifact too, and that
  upload failed first; a tag now only publishes the release (a run started by hand keeps the
  artifact, for 7 days).
- **Install with Docker Compose:** `docs/compose.yml` is a sample that runs the Docker Hub
  image, and *Option C: Docker* in `docs/deployment.md` walks through installing, updating,
  backing up and moving an existing library into the container.

## 2026.44.1 — 2026-10-26

- **Docker image on Docker Hub:** a release tag (`v<version>`) now also builds the server image
  (`Dockerfile`) and pushes it to Docker Hub as `<image>:<version>` and `<image>:latest`
  (`.github/workflows/docker.yml`; set the variable `DOCKERHUB_USERNAME` and the secret
  `DOCKERHUB_TOKEN` in the repository's Actions settings). Started by hand, it only builds.
- **The sidecar settings moved to the Sidecars tab:** *Settings → Sidecars* now holds whether
  `METADATA.7z` sidecars are written (and with thumbnails) above its jobs, instead of
  *Settings → Library*. They are saved as soon as they are ticked, leaving the other library
  settings as saved.

## 2026.44.0 — 2026-10-26

- **Thumbnail size on the Folders page:** a slider above the thumbnails makes them bigger or
  smaller (cards 120 to 480 px wide; images and rows follow), remembered in this browser.

## 2026.43.21 — 2026-10-25

- **Fixed: every crawl read the catalog of every archive without an STL list.** A record
  without one (every record crawled while the list was optional) had its archive listed
  again by each crawl, and the list was thrown away, as the Python app did, so the next
  crawl read it again: since 2026.43.19, tens of thousands of archive reads per crawl,
  whatever *Detect changed archives by size only* said. The list is now stored and the
  record marked, and the same read gives the archive's file list; the next crawl does this
  once, later crawls not at all.
- **One listing per crawl:** the folder walk keeps each archive's size and modification time
  (on Windows they come with the directory listing), so neither the crawl nor the folder
  monitor asks the file system about each archive again; the records of the crawled library
  are found missing by comparing them with that listing (those of other libraries, which can
  be moves, are still looked up).

## 2026.43.20 — 2026-10-25

Faster re-crawls:

- **Sidecars are read only when they can add something.** Each crawl opened every
  `METADATA.7z` in the crawled folders and decompressed it, thumbnails included, only to find
  that its models were already catalogued (on the reference library: 4,606 sidecars, 6.3 GB).
  A folder whose archives all have a record is now left alone; the crawled folder's own
  sidecar is still read (it can give the library its pattern).
- **Detect changed archives by size only** (*Settings → Library*, off by default): crawls
  and monitored folders then take an archive of its recorded size as unchanged whatever its
  modification time, for drives or sync tools that change times without changing files. An
  archive changed in place to the very same size then needs *Rescan*.
- **An unchanged archive is not read again and again.** A crawl skips an archive whose size
  and modification time match the stored ones; when they differed (the file was touched,
  copied, or the times come from another file system) but its catalog had not changed, the
  new time was not stored, so every crawl read the archive again. It is stored now.

## 2026.43.19 — 2026-10-25

- **Compact database compacts the thumbnails too:** after rewriting the database, the job
  drops the thumbnails no image uses any more (deleted models and pruned images left them in
  the store) and rewrites `thumbnails.lmdb` without its free pages, which LMDB reuses but
  never gives back to the disk. The job reports both sizes, before and after; thumbnails
  wait while the store is rewritten.
- **"Archive without images" leaves out archives with images beside them:** an image found
  in the archive's folder (taken as one of its images by the crawl) counts as its image in
  crawls, *Rescan* and *Check images warning*; run *Check images warning* once to clear the
  warnings already stored. Images added by hand still do not count.
- **"Add this view" keeps only the models:** the image is cropped to the shown models (with a
  small margin) instead of the whole view with its empty sides; the build plate does not
  widen it. The viewer finds their extent from their vertices as drawn (`shown_rect`).
- **Fixed: empty `.7z` archives were reported as "possibly corrupted".** An archive of
  nothing (the 32 bytes 7-Zip writes when there was nothing to pack) is now read as an
  archive without files, as py7zr reads it, so its record gets the usual warnings (no
  images, no printable files) instead of *Unreadable archive*. Archives the readers failed
  on are tried again by every crawl even when the file did not change, so records left
  unreadable by earlier versions heal on the next crawl. The crawl log says "cannot read
  archive (damaged, or in a format this server does not read)" once, not "Warning: WARNING:
  Cannot open archive (possibly corrupted)".
- **Right-click Rescan:** editors can right-click a row of the table, or an image of the
  image grid, to rescan that archive (or the whole selection, when the row is part of it; a
  row outside the selection is selected first).
- **Spread out** in the model viewer's toolbar puts the shown files side by side on the build
  plane, in rows of about √n, around where they were (each file with its supports, heights
  unchanged); switching it off puts them back. Files shown later join the rows.
- **Model viewer captures have their own size:** *Settings → Library → Model viewer captures
  (px)* sets the thumbnail size of images added with the camera button (the thumbnail size
  unless set; `POST /api/models/{id}/images?view=true`).
- **Dead code removed:** unused storage functions (`tags_for_scan`, `author_model_count`,
  `tag_names`, `model_panel`, `lookup_names`, `add_tag`, `existing_ids`,
  `thumbnail_image_ids`, `record_crawl`, the `filter_cache` helpers, `any_archive_path`,
  `mass_choices`, `title_path`, `Pooled::detach`, `RelPath::windows_unsafe`), the thumbnail
  store's Python-era sweep (`convert_legacy`, `orphan_blobs`, `delete_keys`), an unused
  monitor field, `sectionActive` in the web client, and the unused test libraries
  (`@testing-library/react`, `user-event`, `jest-dom` and its setup file). The
  `filter_cache` table stays, for older data directories.
- Unused thumbnails are found and deleted in one store transaction, so a crawl running at the
  same time can no longer lose a thumbnail that started sharing one of them (also when
  deleting the database).

## 2026.43.18 — 2026-10-24

- **Crawls write thumbnails once per batch:** the thumbnails of each batch of 50 archives,
  and the images found beside them, go to the thumbnail store in one write (one disk sync)
  instead of one per archive and per image, which kept the data directory's drive busy
  during crawls of new archives. When the store refuses a batch, its new image records are
  removed rather than left pointing at no thumbnail.

## 2026.43.17 — 2026-10-24

- **File information in the viewer**, as in MeshPeek: the ⓘ beside a shown file, its
  right-click **Information**, or the toolbar's ⓘ (the current file) show its path,
  triangles, support triangles, width, depth and height, and the file's own facts (format,
  file size, STL comment, slicer, printer, layers, contact points, 3MF title and units…).
  The scene format sent to the viewer carries them (wire version 2).
- **Accent colour:** *Settings → Account* offers 13 colours for buttons, selections and
  highlights instead of the fixed blue, saved for your account (this browser remembers the
  last one, so pages start in it).
- **Add this view to the model's images:** a camera button in the model viewer's toolbar
  (editors) makes the view as drawn (without the buttons and view cube) one of the model's
  images, as a dropped image would be: a thumbnail for archives that came without renders.
- **The Folders page is a folder tree** instead of a flat list: the first level open, every
  match open while filtering, single-folder chains on one row (`F: / STL`), folders without
  archives of their own dimmed (with a hint to tick *Include subfolders*).
- **Fixed: images over 2 MB could not be added**, nor searched with in *Find by Image*: the
  server kept axum's default 2 MB request limit and answered "Error parsing
  `multipart/form-data` request". Adding images now takes 64 MB per image (256 MB per
  request), *Find by Image* 64 MB; past that the answer is 413 "Request payload is too large".
- **The list of STL files is always stored:** *Settings → Library → Store the list of STL
  files* is gone (it was off unless turned on). Crawls and *Rescan Files* now always keep each
  model's printable files, which duplicate detection by shared files, the AI tagger's prompt
  and the Statistics page's total file size read. The next crawl of a library that did not store them lists the archives
  that lack one (a catalog read, nothing unpacked) and stores it; a `store_stl_file_list` left
  in `settings.json` is ignored.
- **Jobs** moved to the end of the page bar and shows only while jobs wait or run (and on
  the Jobs page); the status bar still opens it at any time.
- The Files window says "1 file", not "1 files".

## 2026.43.16 — 2026-10-24

From a code review of the model viewer:

- **Loading many files no longer floods the server.** The viewer asks for files in batches
  (`POST /api/models/{id}/view` with up to 16 names, replacing the one-file `GET`): the
  server reads the archive's catalog once and extracts the batch in one pass (a solid 7z
  block is decompressed once), answers with a bundle of scenes (or why a file has none),
  loads at most two batches at a time, and refuses files over 1 GB (and batches over 1 GB
  or 16 files). The client sends batches of up to 8 files / 256 MB, one after another.
- **Showing a file again is instant:** files taken out of the view are hidden, not dropped
  (the last 8, up to 4 million triangles); a file that failed is tried again when it is
  shown again.
- **Styling is cheaper:** one call per file sets its colour, material and wireframe, only
  when they changed, and only that file is restyled.
- Fixes: a failed download of the viewer is tried again (and **Try again** offers it)
  instead of being remembered until the page reloads, and is no longer reported as a
  browser without 3D; on very large screens the image keeps its shape (both sides scale
  together) and drags follow the mouse; the title, ↑/↓ and *Open in MeshPeek* follow a
  file that is still shown after another is taken away, and taking every file away no
  longer brings the first back; in the file tree ↑/↓ only move its focus (Enter shows the
  focused file, Space adds or takes it away).
- The Files window's view buttons come from the server's list of model files (no copy of
  MeshPeek's extensions in the web client).
- `build.ps1` releases its build lock when it ends, so a build run in an open PowerShell
  window no longer blocks the next one.

## 2026.43.15 — 2026-10-24

- **The view cube can be dragged** to turn the view (its width turns 200 degrees, as a drag
  across the whole view does); a click without moving still looks from the face's side.
  Faces light up under the pointer, and the wheel over the cube zooms.

## 2026.43.14 — 2026-10-24

- **The model viewer's files are a folder tree**, and **several can be shown together**:
  tick files or folders (or Ctrl-click); a click shows one alone, ↑/↓ step through them. A
  right-click on a file or folder sets its colour, material (MeshPeek's Matte, Plastic,
  Glossy, Metal) and wireframe, centres on it, or opens it in MeshPeek. Toolbar: wireframe
  (**W**), *Colour each model*, build plate. A **view cube** in the corner turns with the
  model; clicking a face looks from that side. The file list is resizable.
- **The Files window is a folder tree** too (sizes, CRCs, file counts; expand/collapse all).
- **MeshPeek's program can be chosen** (desktop app): *Settings → Account → MeshPeek on this
  computer* shows the program **Open in MeshPeek** runs, **Choose program…** picks another in
  a file dialog (kept by the desktop app, per computer), **Find automatically** goes back to
  the `PATH` and Program Files. A page can only open the dialog, never name a program.

## 2026.43.13 — 2026-10-24

- **Model viewer.** **View model** in the details pane shows the archive's 3D model files
  (STL, OBJ, PLY, 3MF, Lychee `.lys`, CHITUBOX `.chitubox`, `.ctp`, `.ctb`) with
  [MeshPeek](https://github.com/mankoc/meshpeek)'s renderer in the browser: the files on the
  left, MeshPeek's mouse and keyboard controls (orbit, pan, zoom, **F**, standard views
  **0**–**6**), supports and build plates of slicer scenes. The **Files** list opens a model
  file directly (the cube beside it). The server unpacks and loads the file
  (`GET /api/models/{id}/viewable`, `GET /api/models/{id}/view`); the browser draws it
  with WebGPU, or WebGL2 where WebGPU is missing.
- **Open in MeshPeek** (desktop app): when MeshPeek is installed and the archive is
  reachable from this computer, opens the archive, or the file shown in the viewer, in
  MeshPeek.
- MeshPeek's loaders and renderer are vendored as `rust/meshpeek-core` and
  `rust/meshpeek-render` (from MeshPeek 0.5.6); `rust/stl-viewer` is the renderer in
  WebAssembly, built into `web/src/viewer/wasm` by `npm run gen:viewer`.

## 2026.43.12 — 2026-10-24

- **Maintenance moved into Settings.** The Maintenance page is gone from the top bar; its
  cards are Settings tabs: **Maintenance** (records, warnings, images and storage, with the
  record list), **Sidecars**, **Backups** (administrators, with Delete all records) and
  **Workers**, beside **Components**. Old `#/maintenance` links open Settings → Maintenance.
- **The page bar is a row of buttons** (the current page filled) instead of a segmented
  control; on a narrow window it scrolls sideways.
- **`build-installer.bat`** builds the Windows installer without questions: it finds Node.js
  (`PATH`, `NODE_HOME` or its usual folders), installs the Tauri CLI when missing, runs
  `build.ps1 -Installer` and shows the installer's path; `--no-pause` for scheduled runs.
  Batch files keep CRLF line ends (`.gitattributes`).

## 2026.43.11 — 2026-10-24

- **Status bar** at the bottom of every page: the running job with a progress bar, its
  phase, count and time left, and how many jobs wait (click: the Jobs page); on the right,
  how many archives all libraries hold. It follows the server's events, no polling.

## 2026.43.10 — 2026-10-24

- **Every crawl keeps each archive's file list:** every file inside with its size and its
  own CRC-32, from the archive's catalog (nothing is unpacked; the archive hash is computed
  from the same list, unchanged). Unchanged archives keep their list; records crawled before
  get theirs at the next crawl (only the catalog is read), Rescan reads it again. The
  details pane's **Files** shows it; `GET /api/models/{id}/archive-files` returns it. New
  table `archive_files` (added to existing databases).
- **Components moved to *Settings → Components*, in one list.** The server's downloads
  (administrators) and, in the desktop app, those of this computer's compute worker are on
  one tab (it was *Maintenance → AI and add-on components*, and the Workers card had a second
  copy). When the worker uses the library's own folder — a library opened on this computer,
  where both lists showed the same files — the list appears once. Settings tabs have links
  (`#/settings/components`).
- **UnRAR as a component:** *Settings → Components* downloads RARLab's UnRAR into the
  library's `tools/` folder, and the server uses it for compressed `.rar` archives whenever
  no `unrar` is configured (before: only `unrar` on `PATH`). Linux: UnRAR 7.23, checked by
  SHA-256. Windows: RARLab offers only its latest UnRAR, so the download is checked by its
  Authenticode signature (win.rar GmbH) and unpacks itself silently.
- **The model database is `models.db`** (it was `stlLibrary.db`). Older data directories
  are not converted: one holding only `stlLibrary.db` opens as a new, empty library, and
  backups made before this version do not restore. Crawl the folders again.
- **AVIF images get thumbnails** (renders inside archives, images beside them): decoded by
  `rav1d`, a Rust port of the dav1d AV1 decoder, with nothing extra to install or to build
  with. Tiled ("grid") AVIF, which some phones write, is still skipped.

## 2026.43.9 — 2026-10-24

- **A library can have several folders** — say your miniatures on two disks as one library.
  The new **Libraries** page (moved out of *Jobs*, with the log of the crawls started there)
  shows each library with its folders; **Add folder** (on a library) adds another one, **Add
  library** makes a new library from a folder. Each folder keeps its own path pattern and
  monitoring, and is crawled, moved and removed on its own; **Move to another library** takes
  a folder with its records (edits, tags and thumbnails stay, nothing is re-read) to another
  library or a new one, and a library left without folders goes. Renaming and removing (all
  folders) are per library. In the browser the **Library** filter, column and
  sort cover all of a library's folders, and the **Path** section lists each library, then
  its folders, then their sub-folders. A crawled sub-folder of a library's folder stays in
  that library. Existing libraries are unchanged: each becomes a library with one folder
  (same name and identity) on first start, nothing is converted.
- API: `GET /api/libraries` returns libraries with their `folders`; `POST /api/libraries`
  takes `library` to add a folder to one; folder settings, moving a folder to another library (`library` or `new_library`) and
  removal are `PATCH /api/libraries/folders/{id}` and `POST /api/libraries/folders/{id}/remove`;
  `PATCH /api/libraries/{id}` renames a library; the `relocate_library` job takes a folder id.
  `stl-server libraries list` prints libraries and their folders, `relocate` takes a folder.
  Changes to libraries are now announced to other open clients.
- **API reference:** `docs/api.md` lists every endpoint (method, path, description, request,
  response, errors) and the request and response types, written from the OpenAPI document by
  `tools/api_doc.py`.
- **The program is now called StlArchivist:** the installer
  (`StlArchivist_<version>_x64-setup.exe`, publisher *StlArchivist*), the Start menu entry,
  the window and tray, the launcher page, the web client (title, header, sign-in, *About*),
  the help, the API description and the guides. The new installer installs to
  `%LOCALAPPDATA%\StlArchivist`; uninstall the old *stlLibrary* entry by hand.
- Unchanged, so existing libraries and settings keep working: the data directory's files
  (`stlLibrary.db`, `stlLibrary_backup_*.7z`), the default library folder
  (`%LOCALAPPDATA%\stlLibrary`), the app identifier (the desktop's saved servers),
  `STLLIBRARY_CLIP_MODEL` and the server's `name` in `/api/system/info` (`"stlLibrary"`).
- **Crawls no longer take folders for archives.** A folder named like an archive
  (`Dragon.7z/`) was listed as one and failed to read (Python's `rglob` yields folders too);
  now only files are, and such a folder is searched like any other. This applies to crawls,
  monitored folders and *Update folders*.
- **Desktop app: a slow first start is no longer cut off.** The local server was stopped after
  60 s, which a large older library needs for its backup before the move to libraries alone
  (the conversion never got to run; nothing was changed). The app now waits as long as the
  server is running (up to 30 minutes), and says that a first start can take minutes.

## 2026.43.8 — 2026-10-23

- **New application icon:** the STL Archivist emblem, for the desktop app (window, taskbar,
  tray, installer), the launcher page and the web client's browser tab (`favicon.png`). The
  old vector `resources/icon.svg` is gone.
- **Help:** *What stlLibrary is* opens with the archivist illustration (a new `img` help
  block).

## 2026.43.7 — 2026-10-23

- **Libraries.** Each catalogued folder is now a *library* — a name, a root folder, a path
  pattern and a permanent id — and records store their archive's path **relative to their
  library**, in a portable form (`/` separators, Unicode NFC, the same on Windows, Linux and
  macOS). Moving a library (another disk, a new mount point, another machine, Windows to
  Linux) is a change of its root: *Jobs → Libraries → Move* checks every archive under the new
  folder (found, missing, found with another letter case — which it can adopt) and then moves
  it; records, edits, tags, thumbnails and embeddings stay, nothing is re-read. Headless:
  `stl-server libraries list | relocate NAME ROOT [--apply] [--fix-case]`.
- Libraries can be renamed and removed (records go to the library around it, or are deleted;
  files stay), show *root not found* when their folder is gone, and may sit inside one
  another (an archive belongs to the deepest library; outer crawls skip inner roots).
  *Crawled folders* is now the **Libraries** card; the browser gains a **Library** filter
  section, column and sort.
- **One-way conversion of older libraries:** on first start the crawled folders become
  libraries, archives outside them get libraries of their own, and the database is rebuilt
  with relative paths — after an automatic backup (`backups/…_pre_libraries.7z`). Records of
  an archive catalogued twice (the same folder crawled once as `F:/STL` and once as `F:\STL`)
  become one: the most recently changed is kept, filled in from the other, with both records'
  tags and scales; the other's images and thumbnails go. Tried on a real library of 89,271
  records: 28,631 duplicates merged, two libraries, about two minutes including the backup.
  The PyQt desktop application can no longer open a converted library.
- No hardcoded paths: GPU detection on Windows reads the Windows folder from `SystemRoot` /
  `WINDIR` instead of assuming `C:\Windows`.
- The project's Claude Code settings lose their stale permission entries with personal
  paths from the Python era, and the tracked `.claude_agent_farm_backups/` copy is removed
  (and ignored).
- API: `GET/POST /api/libraries`, `PATCH /api/libraries/{id}`, `POST
  /api/libraries/{id}/remove`, job `relocate_library` (result `relocation`); model rows gain
  `library_id`, `library` and `rel_path`; the filter tree gains `libraries` and the facet
  `library`. Removed: `/api/crawled-folders` and its `remove` / `monitor` routes.
- The AI tagger sees `library name/relative path` instead of the absolute path.
- Help: new topic *Libraries* (moving a library, nested libraries, moving to another
  machine).

## 2026.43.6 — 2026-10-22

- **Compute worker components from the remote server's page.** In the desktop app,
  *Maintenance → Compute workers → This computer* lists the worker's components and
  downloads or removes them (ONNX Runtime with DirectML or CUDA, the CLIP encoder, the AI
  tagger's runtime and model; defaults follow the GPUs found, with the model's licence to
  accept), with progress — no local library needed any more. *Change folder…* chooses where
  they go (default: the local library's folder, else `%LOCALAPPDATA%\stlLibrary\worker`).
  The worker pauses during an install and starts again with the new components.
- New command `stl-server components status|install|remove [ID...] [--variant ID=V]
  [--data-dir DIR]`: the components of a folder without opening its library (JSON output).
- The components table is shared by the server's card and the worker's (`ComponentsTable`).
- **Monitored folders.** The eye button on a crawled folder (*Jobs*) monitors it: every
  *Check monitored folders every* minutes (*Settings → Library*, `monitor_interval_minutes`,
  default 30) the server compares the folder with the library by file size and date, without
  opening archives, and queues a crawl (user `monitor`) only when archives were added,
  changed or removed. Removed archives are marked missing instead of deleted. New column
  `crawled_folders.monitored` (added by the migration; the old desktop app ignores it), routes
  `POST /api/crawled-folders/monitor` and `GET /api/crawled-folders` → `monitored`, crawl
  option `keep_missing`, and `stl_core::monitor`.
- **Built-in help.** The **?** button in the header (and *Help* in the user menu) opens a Help
  page (`#/help/<topic>`): 24 topics on usage and characteristics — getting started, crawling,
  monitored folders, path patterns, warnings, browsing, editing, archive files, duplicates, the
  AI tagger, embeddings and GPUs, compute workers, maintenance, sidecars, jobs, roles,
  settings, components, backups, server configuration, shortcuts and troubleshooting — with a
  grouped table of contents, search, links between topics and previous/next. A **?** beside
  the Crawled folders, Compute workers and Components cards opens their topic. The written
  user guide gained the newer features too.
- **Rounder interface:** a client theme (`web/src/theme.ts`) gives buttons, action icons and
  segmented controls pill shapes, cards, modals, alerts and notifications larger corners, and
  inputs, menus and thumbnails medium ones; the desktop launcher page follows.
- **Maintenance and Jobs on short windows:** the cards keep their full height and each column
  scrolls, instead of squeezing the cards and hiding their buttons; on narrow screens the
  columns stack and the page scrolls.
- **Remove missing archives** (*Maintenance → Records*, editors; `POST
  /api/maintenance/remove-missing`): deletes the records of every archive marked missing
  (files are not touched).

## 2026.43.5 — 2026-10-22

- **Compute workers.** A server without a GPU can hand CLIP embeddings and the AI tagger
  to a computer with one: in the desktop app, *Maintenance → Compute workers → Use this
  computer for AI* runs `stl-server worker` on that computer, which connects to the server
  (outbound WebSocket `/api/workers/connect`) and computes with the local library folder's
  components (DirectML / CUDA). Jobs, review and the database stay on the server. The switch
  is remembered per server. A worker's CLIP encoder is used only when it is the library's
  model (by SHA-256). New `server.json` option `compute` (`STL_COMPUTE`): `local` (default:
  a connected worker, else the server's own components) or `workers` (the server never runs
  the models: jobs wait for a worker, crawls skip embeddings). New routes `GET /api/workers`,
  `POST /api/workers/token` (editors), `GET /api/workers/connect`; new command
  `stl-server worker`; the desktop shell's server pages may call `start_worker`,
  `stop_worker` and `worker_state`. On an RTX 3070 a worker embedded 6 images 12 s after
  starting (mostly loading and hashing the encoder) and tagged a model in 35 s (including
  loading the model).

## 2026.43.4 — 2026-10-22

- **CLIP embeddings on the GPU.** The CLIP encoder now runs on a GPU when the ONNX Runtime
  build supports one, and falls back to the CPU: DirectML on Windows (any DirectX 12 GPU),
  and on Linux the provider for the GPUs found in sysfs (CUDA for NVIDIA, MIGraphX or ROCm
  for AMD, OpenVINO for Intel). On an RTX 3070, embedding is about 8× faster, with the same
  vectors. The log and the components card show where it runs.
- **ONNX Runtime variants.** *Maintenance → AI and add-on components* offers ONNX Runtime as
  CPU or DirectML on Windows (the DirectML build and DirectML 1.15.4 from NuGet) and CPU or
  CUDA on Linux (the `onnxruntime-linux-x64-gpu` build; CUDA 12 and cuDNN 9 come from the
  system). Each component with variants has its own choice; the defaults follow the GPUs
  found (shown on the card). Switching variants replaces the installed files.
- API: `ComponentStatus` gains `variants` and `default_variant`; `ComponentsInfo` replaces
  `variants` and `nvidia_gpu` with `gpus` and `clip_provider`; `install_components` takes
  `variants` (component → variant) instead of `variant`.
- **Fixed: crawls on Linux found nothing in subfolders.** The crawler joined paths with `\`,
  as on Windows, so on a Linux server (or in Docker) `/library/Creator` + `Model` became the
  file name `Creator\Model`; every subfolder was skipped and a crawl reported `Found 0
  archives`. Paths now use the platform's separator (`\` on Windows as before, `/`
  elsewhere) when listing archives, reading folder images and `.url` files, and writing or
  matching `METADATA.7z` sidecars. Archives found directly in a crawled folder before the fix
  were stored with a `\` in their path; the next crawl finds them again and treats them as
  moved (same hash), keeping their data.

## 2026.43.3 — 2026-10-22

- **Docker build fixed.** The image built with Rust 1.92, but `sevenz-rust2` 0.24 needs 1.93,
  so `docker build` failed; the Dockerfile now uses Rust 1.93 (`RUST_VERSION`), the oldest
  release that builds the locked dependencies. The deployment guide states the minimum.
- **Obsolete documents removed:** `changes.md` (a PyQt-era feature note),
  `docs/code-review-2026-06.md` and `docs/refactoring-plan.md` (reviews and plans for the
  Python code) and `docs/server-migration-plan.md` (superseded by the Rust migration plan);
  they remain in the git history. The manual CLIP encoder setup in the README and the
  deployment guide now downloads the ready-made file instead of exporting it with Python.

## 2026.43.2 — 2026-10-20

- **Progress with counts and time left.** Running jobs show `1,234 / 8,000 (15%) · about
  12 min left` under their progress bars (Jobs, Maintenance, Duplicates, AI tagger); the
  estimate appears after five seconds and follows the rate so far.
- *Compute embeddings* and *Recompute image hashes* now log how many images they process and
  their progress about every 5 %, instead of leaving the log empty.

## 2026.43.1 — 2026-10-20

- **Clean sidecars.** *Maintenance → Metadata sidecars → Clean sidecars* (editors) looks
  for `METADATA.7z` files under the crawled folders: a sidecar listing other archives than
  the folder's records is rewritten from the database (when sidecars are enabled), one in a
  folder without records whose archives are all gone is deleted, one whose archives still
  exist is kept (crawling the folder imports them), and leftover `METADATA.7z.tmp` files are
  deleted. New job kind `clean_sidecars`.

## 2026.43.0 — 2026-10-20

- **New version scheme:** `<year>.<ISO week>.<N>`, where `N` counts the commits of the week
  from 0 (`2026.43.0`, `2026.43.1`, …, then `2026.44.0`). It replaces the running minor
  number (2026.25.0–2026.28.0) and stays above it, so upgrades install over older versions.

## 2026.28.0 — 2026-10-20

- **Download AI and add-on components.** *Maintenance → AI and add-on components*
  (administrators) downloads the optional parts into the library's folder: the AI tagger's
  llama.cpp runtime (build b9789, as the earlier desktop app; CPU or CUDA on Windows, CUDA
  preselected when an NVIDIA GPU is found; CPU on Linux) and Qwen2.5-VL model (after
  accepting its licence), the CLIP image encoder and ONNX Runtime 1.22.0 (AI image
  embeddings), and pdfium (PDF previews). Files come from pinned official URLs, are checked
  by SHA-256, resume when interrupted, and can be removed again; components configured
  elsewhere are left alone. New `GET /api/components`, jobs `install_components` /
  `remove_components`, and the `server.json` key `components_mirror`. A feature whose
  library failed to load is retried five minutes later (or right after an install) instead
  of staying off until a restart.

## 2026.27.0 — 2026-10-19

- **More table columns.** *Columns* has a *More columns* group with fields that were not shown before: Warning, Sequence (editable in place), Images (count), Compression, To print, Missing, Added, Updated, URL, Description, Folder and Archive hash. They start hidden; turning one on is saved with your account (`table_shown_columns`), and the standard columns keep their own setting. Sequence, Compression and Added can be sorted.

## 2026.26.0 — 2026-10-19

- **Installer builds on GitHub.** Pushing a version tag (`v2026.26.0`) builds the Windows installer and publishes it on a GitHub release (the workflow checks that the tag matches the version); it can also be started by hand from the Actions tab, keeping the installer as a run artifact. Ordinary pushes do not build it. The Tauri CLI is cached between runs.

## 2026.25.0 — 2026-10-19

The first release of the Rust server, web client and desktop app (everything below), and
the start of the versioning rule: every commit raises the version by at least the minor part
and gets its own section here.

- **Readable crawl log.** Each catalogued archive now gets one line naming it, e.g. `[12/340] new: Archvillain/2020/Workshop Golem.7z (4 thumbnails, 1 folder image)`, instead of bare "new" / "4 thumbnail(s) stored" lines whose archive could not be told; errors name the archive too.

- **Resizable details pane.** Drag the Library page's details pane by its left edge (double-click resets it); the width is remembered per browser.

- **Full-size images.** Clicking an image in the details pane opens a full-screen viewer with the original image at full resolution, read from the archive (`GET /api/images/{id}/original`); arrow keys step through the model's images. The thumbnail is shown while the original loads, and instead of it when the original cannot be read.

- **Documentation:** a user guide (`docs/user-guide.md`) and a deployment guide (`docs/deployment.md`: the desktop app, Linux with systemd, Docker, Windows, HTTPS proxies, configuration, optional features, roles, moving a library, backups, troubleshooting).
- **Library settings:** the Settings page now also sets *Allow Sort files*, *Allow Delete files*, the trash folder and the AI tagger's temperature (before, only the old desktop app could switch file sorting and deletion on).

- **The PyQt6 desktop application is retired** (it remains on its own branch). stlLibrary is now the server, the web client and the desktop app (`stl-desktop`), which opens a library on this computer or connects to a server. The data directory format is unchanged, so existing libraries open as they are. Build with `build.ps1` / `build.sh`; a Windows installer bundles the desktop app, the server and the web client. Removed with Python: the reader fallbacks for archives the built-in readers refuse, thumbnails of AVIF and CMYK JPEG images, presupport patterns only Python's regex engine read, the in-app AI model download and the translations (see the README's *Known limitations*).

- **Table columns can be hidden.** *Columns* above the browser table shows or hides each column (the title always stays); the choice is saved with your account.

- **Web client step 6n: update folders, delete all records, about.** *Update all* on the Jobs page re-crawls every crawled folder in one job and, like the desktop's Update Folders, keeps the record (and its edits) of an archive moved from one folder to another before deleting the records of archives that are gone; it replaces queuing one crawl per folder, which lost such records. Administrators can empty the library (Maintenance → *Delete all records*, confirmed by typing DELETE), which also drops the thumbnails. *About* in the user menu shows the server version.

- **Web client step 6m: sort files.** *Archives* → *Sort files…* previews where a path pattern (`{collection}/{creator}/{title}`) would move the selected archives under a server folder, then moves them all or none (a failed move puts the others back) and updates the records. Needs *file sorting* in the library settings.

- **Web client step 6l: image grid and archive browser.** The browser switches between the table and an *Images* grid of the same models (loaded as they scroll into view). The *Folders* page lists the folders holding archives and shows a folder's archives (optionally with its subfolders) as thumbnails.

- **Web client step 6k: archive tools.** The detail pane shows a model's warnings with *Warning details* (which files trigger each) and its stored printable *Files*. On a selection, *Archives* → *Rescan*, *Generate thumbnails* and *Delete files…* (to the trash folder from the library settings, only when *allow file delete* is on) run as server jobs.

- **Desktop shell (Phase 7).** `stl-desktop` (Tauri 2) shows the web client in a native window: open a library on this computer (the shell runs `stl-server` for it on a free local port) or connect to a remembered server; tray icon, menus and shortcuts (Ctrl+L switch server, Ctrl+R reload); *Open folder* in the detail pane. A server's pages may only ask the shell to show a folder. Child processes (the shell's local server, the server's `llama-server`) now end with their parent even when it crashes (a Windows job object, crate `stl-proc`).

- **Web client step 6j: AI tagger.** Select models in the browser and choose *AI tagger*: review a suggestion per model (tags and metadata from Qwen2.5-VL through llama.cpp, editable before *Save & next*) or process them all in one job. The server starts `llama-server` from the desktop app's AI install in its data directory (or the paths under `"ai"` in `server.json`, or uses a running server at `"ai": {"url": …}` / `STL_AI_URL`) and stops it after ten idle minutes. The tagger's text handling (tag cleanup, prompts, metadata parsing) moved to `app/utils/ai_tagging.py` so the native port is golden-tested against it.
- Fixed: merging or removing records from Maintenance did not refresh other open clients.

- **Web client step 6i: sidecars and backups.** The Maintenance page generates or removes the METADATA.7z sidecars of every folder, and administrators back up the library (database, thumbnails and settings in one `.7z`, the desktop's Backup / Restore layout, taken from consistent snapshots while the server runs), then download or delete the backups. `stl-server restore FILE.7z --data-dir DIR` restores a backup, the server's or the desktop app's, while neither has the library open; the replaced files are kept in `pre-restore-<time>`.

- **Web client step 6h: Database Maintenance.** A *Maintenance* page replaces the maintenance buttons of the Jobs page. *Verify archives* and *Find duplicate entries* list the records with problems; on that list, *Find moved in DB*, *Search in folder…* (finds missing archives under a folder by content and points their records there), *Merge moved*, *Remove selected* and *Remove all missing* work as in the desktop dialog. *Check images warning* and *Check presupport warning* fix one warning line without a rescan. Searching a folder needs the same access as crawling it (editors: inside the library's folders). Sidecar refreshes skip folders that no longer exist.

- **Web client step 6g: duplicate finders.** The *Duplicates* page finds archives sharing STL files, archives with matching images (perceptual hash or AI embedding, skipping banners shared by many models) and models with equal or similar metadata (exact, Levenshtein, Soundex). Each search runs as a server job; its result stays with the job, and *Compare* shows two archives side by side. A crawl of a folder the library already knows under another spelling (`C:/STL` for `C:\STL`, or a folder inside it) now uses the stored spelling instead of adding every archive again.

- **Web client step 6f: statistics and Find by Image.** The Statistics page shows library totals, rankings and the distribution of any column. Find by Image takes a dropped picture and finds models with similar thumbnails, by perceptual hash or (when the server has ONNX Runtime and the CLIP model) AI embedding.

- **Web client step 6e: mass editor and lookup editors.** Select models and use *Mass edit*: path patterns with a preview of what they extract, manual fields, lookups, tags, find & replace and trimming. The *Lookups* page edits tags, categories, collections, subcollections and scales (add, rename, delete, merge, delete unused tags) and creators (rename, merge, clear, profiles).

- **Web client step 6d: settings.** The Settings page sets your colour scheme, shows the library's crawler, warning and sidecar settings (administrators change them in the same `settings.json` the desktop app uses), and lets administrators manage users: add, change roles, disable, reset passwords, delete.

- **Web client step 6c: the Jobs page.** Add folders by browsing the server's disks, crawl them with a path pattern, run maintenance (verify archives, image hashes, embeddings, prune images, compact the database) and follow each job's progress and log live. Fixes: the server's folder browser no longer counts `METADATA.7z` as an archive, and job logs no longer repeat a line.

- **Web client step 6b: editing.** Editors can edit table cells in place (double-click), open the model editor with completion lists, drop images onto a model, remove images, and remove selected models from the library (Ctrl/Shift-click to select several). Viewers see no editing controls.

- **Rust migration, Phase 6 begins: the web client (step 6a).** `web/` holds the new browser front end (React, TypeScript, Mantine), served by the server. You can sign in, set up the first administrator, and browse the library: the filter pane with include/exclude values, has-value groups and counts, search, a fast virtualised table with server-side sorting, and a detail pane with thumbnails and the archive download. Its API types are generated from the server's OpenAPI description.

- **Server step 5e, completing Phase 5: server files and Docker.** Editors choose folders to crawl by browsing the server's disks, limited to the library's folders unless they are administrators. Anyone signed in can download an archive. Remote clients get a folder path to open only where `server.json` maps the server's paths to theirs. `stl-server create-admin` sets up the first administrator on headless machines and in containers. A `Dockerfile` builds the server with PDF and AI-embedding support included (not yet test-built).

- **Server step 5d-2: PDF previews and AI embeddings without Python.** When it finds pdfium and ONNX Runtime, the server renders PDF previews and computes CLIP embeddings itself, during crawls and as a *compute embeddings* job. Its vectors match the desktop app's (cosine above 0.9999), so both can share one library. The image preparation for CLIP is native and checked against the Python version.

- **Server step 5d-1: jobs and live events.** The server runs crawls and maintenance (verify archives, recompute image hashes, prune images, compact the database) as jobs, one at a time, which can be cancelled. Progress, log lines and library changes stream to clients over a WebSocket (`/api/events`). A server crawl catalogues a folder exactly as the desktop app does. The exceptions are PDF previews, AI embeddings and AVIF or CMYK JPEG images, which the server cannot produce yet.

- **Server step 5c: editing.** Editors can now change the library through the server: browser cell edits, the model editor, the mass editor (path patterns, templates, find & replace), removing models, adding and removing images, and the tag, category, collection, subcollection, scale and creator editors. As in the desktop app, edits refresh the folder's `METADATA.7z` in the background (when sidecars are enabled), and a sidecar written by the server restores in the desktop app.

- **Server step 5b: user accounts.** The server now requires signing in. Users have one of three roles: viewer (read only), editor or admin (also manages users), and each user can store their own settings. The first administrator is created on the server's own machine (`POST /api/auth/setup`); after that, admins create the other accounts. Passwords are stored as Argon2 hashes, sessions end after 30 days without use, and five failed sign-ins lock a name out for 15 minutes. Accounts are kept in `server.db` in the data directory, separate from the library database.

- **Rust migration, Phase 5 begins: the stlLibrary server (step 5a).** `rust/stl-server` serves a library read-only over HTTP: the browser table's ids and rows with filters, search and sorting, the filter pane's values and counts, model details and thumbnails (cacheable forever, because the store is content-addressed), with an OpenAPI description. Run it with `cargo run --release -p stl-server -- --data-dir <dir>`. There is no authentication yet, so it listens on `127.0.0.1` only.
- **A library is open in one process at a time.** The desktop app now refuses to open a library that another app instance or the server has open, and says which process holds it. The lock is released when that process ends, even after a crash.

- **Rust migration, step 4h: the native core is now required, and SQLAlchemy is gone.** Every database read and write, on every platform, goes through the Rust core, which also owns the schema. The `STL_NATIVE` switch is removed. Python remains only for what the core hands back: archives it cannot read exactly, images only Pillow decodes, PDF pages and CLIP embeddings.
  - Dependencies dropped: SQLAlchemy, lmdb and the sqlite-vec Python package. sqlite-vec is built into the native core.
  - Mass Editor → Find & Replace in regex mode now runs natively. It uses the Rust `fancy-regex` dialect, which is Unicode-aware and supports lookarounds and backreferences, with Python's replacement rules (`\1`, `\g<name>`, `\n`). A pattern it cannot read is reported and nothing is saved. A tag listed twice is linked once instead of failing.
  - Dates and sequence numbers written with non-ASCII digits (for example Arabic-Indic) are parsed natively.
  - Configuration → Debug: the *Log SQL statement timings* option is removed, because it timed SQLAlchemy statements.
  - Tests: every test gets its own database file, and test data is built with plain `sqlite3` (`tests/factory.py`).

- **Rust migration, step 4g-5b: the crawl itself runs natively** (on Windows): listing, hashing, extraction and thumbnails in parallel, saving, sidecars, and move and deletion handling. Results are identical to the Python crawler (golden-tested, and on real library folders); PDF previews, CLIP embeddings and the few image formats only Pillow reads are still produced by the Python code during a native crawl.
- **Fix:** crawling a folder without subfolders no longer treats its own `METADATA.7z` sidecar as an archive.

- **Rust migration, step 4g-5a: RAR archives are listed and read natively.** Archive contents and fingerprints come from a port of the `rarfile` reader (verified against every RAR archive of a 60,000-archive library), and data is read through the UnRAR tool as before. Listing a RAR archive is now near-instant.

- **Rust migration, step 4g-6: Generate Thumbnails, Rescan, Recrawl and Update Crawled Folders save natively** (on Windows), with results identical to the Python code.
- **Fix:** *Recrawl* now uses the configured UnRAR tool and crawler settings, so `.rar` archives no longer fail to re-extract.

- **Rust migration, step 4g-4: the crawler's database work runs natively** (on Windows): change detection, move matching, saving new and changed archives, and the clean-up of missing records. Results are identical to the Python code (golden-tested over a multi-step crawl, and on real library folders).
- **Fix:** a folder path pattern no longer overwrites a release, sculptor or collection that the same crawl has just taken from `info.json` or from the crawl's forced values. Before, that depended on internal timing.

- **Rust migration, step 4g-3: METADATA.7z sidecars are written and read natively** (on Windows). Writing is about 9 times faster, because thumbnails are stored instead of being recompressed. Records restored from a sidecar now get their folder set, so folder views show them at once.

- **Fix: the thumbnail store no longer grows by 2 GB every time it is opened.** On Windows the store's `data.mdb` takes the size of its memory map, and the map was sized from that file plus 2 GB of headroom, so each start of the application (and each test run) enlarged it. The map is now sized from the space actually in use. The space is allocated sparsely, so disk usage did not grow with it. An enlarged file keeps its size until *Database Maintenance → Compact Thumbnail Store* rewrites it.

- **Rust migration, step 4g-2: model metadata is inferred natively** (title, creator, source, release date and URL from the path, `.url` files and `info.json`). Results are identical to the Python code on a 60,000-archive library.

- **Presupport patterns are checked when saved.** Configuration now refuses a custom pattern that uses syntax the crawler's native engine would read differently from Python (for example `\w`, named groups, inline flags, POSIX classes or non-ASCII characters) and explains why. Patterns that pass the check run in the native rules, which are faster. See *Help → Configuration → Warnings* for the accepted syntax.

- **Rust migration, step 4f-4d: the crawler tab's folder list and the browser's cell edits run through native-backed services** (on Windows). Every dialog except the crawler-driven ones (rescan, thumbnail generation, re-crawl, Update Crawled Folders) now works without the Python database layer.

- **Rust migration, step 4f-4c: Database Maintenance reads and writes natively** (on Windows). This covers embeddings, the warning re-check, Find Moved, merging moved records, removing records and the free-space figure for Compact.
- **Fix:** *Remove from database* in Database Maintenance now also deletes the removed records' thumbnails, and relocating a missing archive updates its folder as well as its path.

- **Rust migration, step 4f-4b: Find Duplicate Archives (content) and the folder lists run natively** (on Windows). The STL file-list comparison now takes 1.3 s instead of 2.9 s on a 60,000-model library, and pairs with equal similarity are listed in a consistent order. The image comparison's reads, the crawled-folder list and the sidecar dialogs' folder list also run natively.

- **Rust migration, step 4f-4a: the viewer dialogs read natively** (on Windows). This covers Archive Contents and its compare view, Image Browsing, the image grid, Find Duplicate Archives and Find by Image. Results are identical to the Python code (golden-tested). On a 60,000-model library, Find Duplicate Archives loads its data 38 times faster.

- **Rust migration, step 4f-3: the browser panel, statistics and the sort dialog read and write natively** (on Windows). This covers the info panel, thumbnails, dropped images, Delete from DB, Add Tag, the edit-cell lookup lists, Statistics, Column Distribution and Sort Files. Results are identical to the Python code (golden-tested). Statistics rankings now order models with equal counts consistently.
- **Fix:** sorting files into a directory now updates the archive's folder as well as its path, so folder views show moved archives in their new folder at once.

- **Rust migration, step 4f-2: the model editors save natively** (on Windows): the Edit Model dialog, the AI tagger and the Mass Editor, including path-pattern parsing, `{token}` templates, Find & Replace and trimming. Results are identical to the Python code (golden-tested over random edits). A regular-expression Find & Replace still runs in Python, because the two regex engines differ in details.

- **Rust migration, step 4f begins: the lookup editors run natively** (on Windows). Tag, Category, Collection, Subcollection, Scale, Author and creator profile editing all go through a shared service, with identical results (golden-tested over random edit sequences). Renaming an author to an existing name no longer holds the database locked while asking whether to merge.

- **Rust migration, step 4e: maintenance and image search run natively** (on Windows): *Verify Archives* (files are checked in parallel; about 1.8x faster when the drive's metadata is cached), *Find Duplicate Entries*, *Prune Images*, reading the stored AI embeddings, *Find by Image* by embedding, and the embedding duplicate search. Results are identical to the Python code on the reference library. *Verify Archives* and *Find Duplicate Entries* now always list records in the order they were added.

- **Rust migration, step 4d: edits made in the browser table are saved natively** (on Windows), with the same rules as before: tags are lowercased and de-duplicated, a subcollection belongs to its collection, and the modification time only changes when a field really changes. Removing unused lookup values also runs natively. Moving and deleting records are ported too, and switch over with the crawler and dialogs later. Edits containing non-Latin digits (a date such as ٢٠٢٤) are saved by the Python code, as before.

- **Rust migration, step 4c: the browser's queries run natively.** On Windows, the main table's row ids and rows, the filter pane's values and counts, and the lookup editors' usage counts come from the native core. On the reference library they returned identical results to the Python queries. Loading rows is 4x faster and rebuilding a filtered filter pane is 2.9x faster (27 filter combinations: 5.4 s instead of 15.5 s). Other platforms keep the Python queries until the move away from SQLAlchemy is complete, because two SQLite libraries in one process can corrupt a database there.

- **Browser table order is now reproducible.** Rows that tie on the sort column (same title, same creator) are ordered by when they were added, instead of by whatever order SQLite's query plan happened to give. A model's tags and scales are always listed in the order they were created. Internally, the browser's queries moved into Qt-free services (`library_query.table_ids` / `page_rows` and the new `services/filter_tree.py`), ready for the native core.

- **Rust migration, step 4b: the native core migrates the database schema.** At startup, `stlLibrary.db` is brought up to date by Rust: old table and column renames, the dhash column fix, new tables, columns and indexes, the vector table and the view. The SQL is generated from the SQLAlchemy models (`tools/gen_schema.py`), so a database comes out byte-identical whichever side migrated it. That was checked on five generated legacy databases and on a copy of the reference library. The Python migration remains the fallback.

- **Rust migration, Phase 4 begins: crawler rules, path patterns and Soundex run natively.** The presupport classification, archive warnings, scale detection, folder path patterns and Soundex now go through the native core, with the Python versions as the fallback. On the reference library they gave identical results for 484,744 path parses, the member lists of 2,998 archives and 53,841 names. Path parsing is 2.5x faster.
  - A custom list of presupport filename patterns (Configuration → Crawler warnings) is always applied by Python. The two regex engines read some syntax differently without reporting an error, so a native run could flag different archives. The built-in patterns run natively.
  - Plan: Phase 4 now runs in steps 4a–4h, and the open decisions are settled. The PyQt app becomes a shell over the Rust core; the server gets user accounts; the web client uses Mantine; and the PyQt app is removed as soon as the web client reaches parity (`docs/rust-migration-plan.md`).
  - Tests: a test that switched the native core off could leave it on for the following tests, so part of an `STL_NATIVE=0` run quietly used Rust. A shared fixture now resets it after every test.

- **Rust migration, Phase 3: the thumbnail store runs on the native core.** With the native core installed, `thumbnails.lmdb` is opened through Rust (heed) instead of py-lmdb. The on-disk format is unchanged and byte-identical: same keys, same shared blobs for identical thumbnails, same collision handling. A library still opens with either build, and switching back and forth is safe. Without the native core, py-lmdb is used as before.
  - All store access goes through one backend chosen when the store opens. LMDB forbids opening the same store twice in one process, so the two implementations never touch it together.
  - Opening the store no longer writes to it.
  - New golden tests write with one implementation, read with the other, and compare the raw keys. On the reference library, 30,000 random thumbnails and the store statistics read identically through both.

- **Rust migration, Phase 2b–2c: native thumbnails and a new perceptual-hash format.**
  - **Thumbnails are made by the native core** for JPEG, PNG, WebP, BMP, TIFF and GIF, animated GIFs included. On 1,022 images from the reference library this was 1.7x faster than Pillow: PNG 2.2x, JPEG 1.4x. JPEGs are decoded at a reduced DCT scale when that still leaves at least twice the target size. Output sizes are exactly Pillow's `Image.thumbnail` sizes. Pixels differ from Pillow's by 1.2/255 on average (at most 4.9), and the files are the same size. AVIF, CMYK JPEGs and anything the native core cannot decode still go through Pillow.
  - **Fixed: 16-bit greyscale PNGs no longer come out almost white.** Pillow converted them to RGB by clipping at 255; they are now scaled to 8 bits.
  - **Perceptual hashes (dHash) have a new format, computed only by the native core.** The method is the same: 8-bit luma, Lanczos down to 9×9, horizontal and vertical gradients, 128 bits. But Rust's decoders and resampler are not Pillow's, so the bits differ, and one library must not mix the two. New hashes are stored as `2:` plus 32 hex digits, and older ones count as missing. On 2,000 reference thumbnails the new hash is at least as robust as the old one (re-encoding at JPEG quality 50: mean distance 1.1 vs 1.2 bits) and separates unrelated images equally well.
  - **Run _Database Maintenance → Recompute Image Hashes_ once after upgrading.** It now reads thumbnails in batches, hashes each batch in parallel natively and writes it in one statement. Hashing is about 30x faster than before, but on a hard disk the run still takes about an hour for 365,000 images because reading thumbnails dominates. Until then, searches compute missing hashes on the fly (without saving them).
  - **Without the native core no perceptual hash is computed.** Images without a current hash are left out of perceptual-hash searches, and _Find by Image_ offers the AI embedding method only. It used to refuse every image it could not hash, even for the embedding search.
  - The hash recompute moved from the maintenance dialog into `services.maintenance.recompute_dhashes`.
  - PDF first pages are still rendered by PyMuPDF; pdfium comes later.
  - New tests: `tests/golden/test_thumbnail_golden.py` (sizes, formats and pixels against Pillow, fallbacks), `tests/test_dhash_recompute.py`; the hash tests cover the new format and running without the native core.

- **Rust migration, Phase 2a: the crawler reads `.zip` and `.7z` archives natively.** The catalog (names, CRCs, sizes) behind `archive_hash`, and the extraction of images, `info.json` and `.url` files, now go through the native core when it is installed. RAR archives still use UnRAR.
  - **Hashing archives is much faster.** Reading the catalogs of 300 sample archives took 4.7 s in Python and under 0.1 s natively. These figures come from the file cache, since Python read the same files first. Extraction is about 1.3x faster; it is bound by decompression and disk.
  - **The results are the same.** The ZIP reader ports CPython's `zipfile`: CP437 and UTF-8 names, Unicode-path extra fields, NUL and backslash handling, ZIP64, data before the archive, and the per-member checks that make `zipfile` skip a member. Rust recomputed the hash of every `.zip` and `.7z` archive in the reference library (60,487). Wherever the stored hash differed, Rust's matched what Python computes today: 25 archives had changed since their crawl, and 73 had once failed to open in Python. For a random sample of 3,000 archives, the files Rust extracted (29 GB) were byte-for-byte identical to Python's.
  - **Anything unusual is left to the Python readers.** This covers encrypted members, compression methods other than stored and deflate, and archives Rust cannot parse. The fallback is per archive and silent.
  - Fixed before release: `sevenz-rust2`'s block decoder silently drops the last files of a solid block that has a directory or empty file inside it. py7zr writes archives laid out like that. Rust detects those blocks and leaves those archives to py7zr.
  - New golden tests (`tests/golden/test_archive_golden.py`) build ZIP files byte by byte to cover each naming edge case, and compare catalogs and extracted bytes with `zipfile` and py7zr.

- **Rust migration, Phase 1: faster duplicate searches.** Three all-pairs searches now run on the native core, with the Python code kept as the fallback. Timings are from the reference library.
  - **_Find Duplicate Archives → Images_ by perceptual hash: 15.7 s → 3.9 s.** The Hamming scan over 191k distinct hashes takes 2.1 s instead of 13.9 s in NumPy, with identical pairs.
  - **_Find Duplicate Archives → Images_ by AI embedding: 66 s → 36 s.** The scan uses `gemm`, which picks AVX2 or AVX-512 kernels at run time. The NumPy and Rust scans can disagree only on pairs within float rounding (about 1e-6) of the threshold; on the reference library that was 19 of 1.66 million pairs.
  - **_Find Metadata Duplicates_ by Levenshtein: minutes → seconds.** All 51k distinct titles at distance ≤ 2 take 3.3 s; the Python search took an estimated 21 minutes or more. Identical values are now compared once and expanded back to model pairs. The lookup editors' _Merge similar_ (collections, subcollections, categories and the rest) and the author editor use the same function.
  - Long native operations report progress and honour _Stop_. Each scan runs on a worker thread while the calling thread relays progress every 100 ms, so no Python callback runs on a Rust thread.
  - The native core is built for x86-64-v2, which includes hardware popcount; every x86-64 CPU since about 2009 supports it. `tools/build_native.py` now runs Cargo from `rust/` so that this setting applies.
  - New golden tests compare each Rust scan with its Python version, and the duplicate-finder tests run against both.
  - Plan change: perceptual-hash computation moves to Phase 2 with the image pipeline, and path patterns, crawler rules and Soundex move to Phase 4 with the crawler (see `docs/rust-migration-plan.md`).

- **Rust migration, Phase 0: an optional native core.** The codebase is moving to Rust step by step, towards a server that owns the library and a React web client in front of it, like Jellyfin (plan: `docs/rust-migration-plan.md`).
  - New Cargo workspace in `rust/`: `stl-core`, the core library, and `stl-py`, PyO3 bindings that install as the `stl_native` Python module. One `abi3` build covers Python 3.12 and later. Build it with `python tools/build_native.py`; `build_dist.py` builds it before PyInstaller and bundles it, or skips it with `--no-native`.
  - The module is optional. `app/native.py` loads it when present, every ported function keeps its Python fallback, and `STL_NATIVE=0` turns it off. The first log line says whether it is in use.
  - First ported function: the archive fingerprint behind `archive_hash` (xxh64 over member names and CRCs). New golden tests (`tests/golden/`) require the Rust and Python results to be identical. Rust also recomputed the stored hashes of every ZIP (51) and RAR (106) archive and 150 `.7z` archives in the reference library, all identical.
  - Decisions recorded in the plan: perceptual hashes and CLIP embeddings get new Rust implementations and are recomputed once; PDF thumbnails will use pdfium; RAR keeps the external UnRAR tool.
- **Documentation:** new `docs/rust-migration-plan.md`, covering the architecture, phases, crate choices, the compatibility rules for sharing one library between the Python and Rust code, and open decisions. `docs/server-migration-plan.md` is marked as superseded by it. `class_diagram.md` is regenerated from the source: package and module dependency graphs, data model, crawler, services, UI composition and hierarchy, a table of background workers, and the import cycles still present.

- **_Find Duplicate Archives → Images_ is much faster, and complete.** On a 363k-image library the perceptual-hash search takes 16 s and the AI-embedding search 66 s.
  - **Fixed: the perceptual-hash search could stop early and miss duplicates.** It ended the scan after five consecutive rounds of 50-image chunks found no new pairs, which on a large library could happen after the first thousand images. Every pair is now compared.
  - **The AI-embedding search no longer takes hours.** It compared vectors in `float16`, which NumPy cannot pass to its optimised matrix routines, with a Python loop per image. It now multiplies `float32` tiles in BLAS.
  - **Identical images are compared once.** About half the images in a typical library are byte-identical renders shipped with several releases; 363k images held 190k distinct ones, so the quadratic scan does a quarter of the work. Hashes are compared with a cache-tiled, multithreaded XOR + popcount (`np.bitwise_count` on NumPy 2).
  - **New: _Skip images shared by more than N archives_** (default 10), for both methods. Studios ship the same banner or promo render with every release; in the reference library seven such images each appear in 749 archives, which produced millions of meaningless pairs. An image is skipped when it, or a near-identical copy, appears in more than N archives, and the status line reports how many were skipped.
  - **The results table no longer freezes the window.** Archive sizes come from the database instead of a `stat()` per row on the GUI thread, the table is sized once instead of growing row by row, and hover thumbnails load on first hover instead of all up front. At most the best 100,000 pairs are listed.
  - After _Stop_, the status now says _Search stopped._ instead of _No similar image pairs found_.
  - The search logic moved out of the dialog into `app/services/image_duplicates.py`.
- **Fixed: perceptual hashes made only of digits were destroyed.** In databases from early versions, `images.dhash` was declared `INTEGER`, so SQLite turned any hash consisting only of decimal digits (such as the one of a flat image) into an integer or a lossy float; 237 hashes in the reference library were affected. The column is rebuilt as text on the next start (under 2 s); damaged values are cleared, and **Database Maintenance → Recompute Image Hashes** (default mode) refills them along with any older 64-bit hashes.

- **New: _Compact Database_ in Database Maintenance.** SQLite reuses the space left by deleted models, images and embeddings but never shrinks the file on its own. This rewrites it compactly (`VACUUM`) and then empties the write-ahead log, which `VACUUM` otherwise leaves as large as the database. The confirmation shows the database size and how much of it is free, the log reports the before and after sizes, and the progress bar shows a busy animation because `VACUUM` reports no progress. On a copy of the 1 GB reference library it took 8.8 s. `VACUUM`'s temporary copy of the database goes to a temp file instead of RAM. A concurrent write, such as a crawl, makes it fail with "database is locked" without changing anything.

- **Crawling moved archives is much faster.** On a 339-move crawl the end-of-crawl reconciliation took 6.5 minutes, about 1.15 s per move, after the same archives had already been extracted as new. Two causes, both fixed:
  - **Moves are now matched before extraction.** A new archive whose content hash matches exactly one missing record is relocated while the crawler compares archives with the database. It counts as unchanged, keeps its images, and is never decompressed, thumbnailed or embedded. Only moves that need the filename + size fallback are still reconciled after the crawl. The new folder's `METADATA.7z` is refreshed so it includes the moved record.
  - **Thumbnails are deleted in one transaction.** Every thumbnail-store write ends with a disk flush, measured at about 160 ms on the data drive, and images were deleted one transaction each: 3 s for a 20-image model against a few milliseconds batched. This applied to move reconciliation, removing deleted archives, re-crawling changed archives, _Delete Model_ (which ran on the GUI thread and froze the window), _Delete File_, _Regenerate Thumbnails_, _Prune Images_, _Update Crawled Folders_ and _Merge Moved_. Thumbnails of removed records are now deleted after the database commit, so a failed transaction no longer leaves images without thumbnails.
- **Fixed: moved models dropped out of folder views.** Move reconciliation stored the model's folder with backslashes (`F:\STL\…`), while the crawler stores forward slashes (`F:/STL/…`), so moved models formed separate branches in the filter pane's folder tree and were missed by folder lookups. The 238 affected records in the reference library are repaired on the next start.
- **Fixed: _Merge Moved_ left records flagged missing.** It updated the path but not the missing flag or the folder.
- Internally, the move logic that was copied in the crawler, _Update Crawled Folders_ and _Merge Moved_ now lives in one place, `app/services/moves.py`.

- **_Find by Image_: click a result to see its full thumbnail and model details.** A new _Selected Match_ panel shows the stored thumbnail at full size (scaled down to fit), with the model's title, creator, sculptor, collection and subcollection, category, release, release date, tags, image count, archive size and path, and whether the archive is missing. Empty fields are hidden. **Go to Model** shows the model in the main table and brings the main window to the foreground, restoring it if minimized; double-clicking a result does the same. The dialog stays open behind it and has its own taskbar button. On Windows a dialog owned by the main window always stays above it, so _Find by Image_ is no longer owned at window level. Clicking a result previously jumped straight to the main table.
- **_Find by Image_ shows at most the 1024 closest images,** for both the perceptual hash and the AI embedding, with one result per model. When more images match, the status line says so and suggests tightening the threshold. At loose thresholds the dialog used to build a grid of tens of thousands of thumbnails (27,702 models at similarity 0.5 on a 334k-image library). With the cap, an AI embedding search is always a single 1024-nearest query.

- **AI image embeddings now use sqlite-vec: _Find by Image_ is about 5x faster.** The CLIP vectors moved from a BLOB column on `images` into a sqlite-vec `vec0` table, `image_vec`, and the search runs as a nearest-neighbour query inside SQLite instead of streaming every vector into NumPy. On a 334k-embedding library a search at the default 0.85 similarity went from about 1.0 s to 0.2 s, and the database shrank from 1.7 GB to 0.96 GB.
  - **One-time move on first start.** Existing embeddings are copied into `image_vec`, the old `embedding` / `embedding_model` columns are dropped and the file is compacted. On the 334k library this took about 50 s, shown on the splash screen. Back up the database first if you may need to open it with an older version.
  - **Whole-table reads.** _Find Duplicate Archives → Images (AI embedding)_ loads its vectors in 0.9 s, as before. It reads sqlite-vec's chunk tables directly, which is 4.7x faster than reading the table row by row. That layout is internal to sqlite-vec, so the fast read is used only for checked versions (0.1.6–0.1.9) and only when the rows it decodes match the table's row count. Otherwise it falls back to the slower row-by-row read, and a test fails if an upgrade changes the layout.
  - **New requirement:** `sqlite-vec` (in `requirements.txt`, bundled in the executable). It needs a Python whose `sqlite3` module can load extensions. If it cannot be loaded, the embedding features are disabled and existing embeddings are left untouched, while everything else works as before.
  - Removed the **Configuration → Search batch** setting, which only tuned the old NumPy scan.
  - The SQLite memory-map window grew from 256 MB to 2 GB, because the nearest-neighbour search reads every vector and ran 2.8x slower with the smaller window.
  - Deleting an image or model removes its embedding through a per-connection trigger. **Compute Image Embeddings** also removes any embeddings left behind by images deleted outside the app.

- **The three image toolbar buttons now have distinct icons.** *Image Browsing* reused the *Image Grid* icon, and in the colour sets *Image Grid* and *Images* looked nearly identical. Each now has its own icon in every icon set: a grid of tiles, a photo stack or camera, and a single picture.

- **New: _Toolbar buttons_ option** in **Configuration → Appearance → Icons**: *Icon and text* (default) or *Icon only*, for the main toolbar. With icons only, each button's name shows as a tooltip. The change applies as soon as you press OK.
- **Fixed: toolbar labels missing or clipped under the Material themes.** qt-material fixes every tool button at 36 px tall, the same as the toolbar icons, which leaves no room for a label. With the colour icon sets the labels disappeared entirely; with Material icons their bottom was cut off. The toolbar now sets the height it needs. Material icons also render crisply at the toolbar's full 36 px instead of staying at 24 px.

- **New: choose a colourful icon set** in **Configuration → Appearance → Icons**. Alongside the existing monochrome Material icons there are **Fluent Color** (Microsoft's Windows 11 colour icons; the few roles without a colour version use Fluent Emoji), **Fluent Emoji** and **Flat Color Icons** (Icons8). A preview strip shows the chosen set before you commit, and the change applies after a restart. The sets cover the toolbar, crawler buttons and filter-pane section icons. They ship with the app in `resources/iconsets/` (about 110 KB, all MIT-licensed, licenses included) and are refreshed with `python setup_iconsets.py`.

- **Faster, more responsive editing and editors** (refactoring plan steps 1–4, see `docs/refactoring-plan.md`):
  - **Inline table edits no longer freeze the window.** Each edited cell used to be written on the GUI thread and immediately rebuilt the folder's whole `METADATA.7z` (thumbnails included). Edits are now saved in the background, and the sidecar refresh is coalesced to once per folder, a moment after you stop editing. The model editor and the AI tagger use the same background refresh. Pending edits and refreshes are completed when the application closes.
  - **Edits can no longer land on the wrong model.** Debounced cell edits were keyed by table row, so a table reload within the 400 ms window could apply an edit to whichever model now occupied that row. They are now keyed by model.
  - **The Tag, Category, Collection, Subcollection and Scale editors open much faster on large libraries.** Their *Models* column counted usage by loading every referencing model row, one query per entry. It is now one grouped count query.
  - **Settings reads are cached.** Every setting read re-parsed `settings.json` from disk, including inside the filter pane's paint code on every repaint. The file is now re-read only when it changes, and theme colour tokens are read from the theme file once.
  - Database Maintenance: **Find Duplicate Entries** no longer slows down quadratically with the number of duplicates. **Prune Images per Model** works in batches instead of one query per model. **Verify** clears reappeared files' missing flags in one update. Pruning unused lookups after a crawl deletes in bulk.
- **Fixed: generating thumbnails could break the image pane.** The generator reused the attribute holding the image pane's thumbnail loader, so after a *Generate Thumbnails* run (or an attempt blocked by another job) the loader's only reference was dropped.
- **Fixed: possible "QThread: Destroyed while thread is still running"** in Metadata Sidecars, AI setup, Backup/Restore, the duplicate finders, the CLIP download, the tag merge scan and the crawler. As in the earlier Database Maintenance fix, 13 more workers declared their own `finished` signal and so hid Qt's real one. They now use distinct result signals, and a test checks every worker in the application.
- **Fixed: clearing the _Presupports_ cell in the table raised an error** instead of clearing the value.
- **Subcollections stay consistent with their collection.** Changing a model's collection clears a subcollection that belongs to a different collection. Setting a subcollection on a model with no collection adopts that subcollection's parent collection.
- **Filter pane counts now honour the _Path_ has-value/no-value group,** which previously filtered the table but not the counts. Internally, the table and the counts now share one filter model (`app/services/library_query.py`), so they can no longer disagree.

- **Settings no longer require Qt: new `app/core/settings.py`.** This is the first step towards a headless server (see `docs/server-migration-plan.md`). The data directory, the unrar path, every non-visual per-library setting and `build_crawler_config()` now live in a Qt-free module.
  - The desktop app behaves as before. It registers its `QSettings` readers with the module at startup, and `app.ui.config_dialog` / `app.ui.settings_loader` re-export the moved functions, so existing imports keep working.
  - **New environment overrides:** `STL_DATA_DIR` and `STL_UNRAR_PATH` take precedence over Configuration, and `STL_SQL_PROFILING` toggles SQL timing without Qt.
  - The logger, the CLIP model locator and the AI runtime no longer import the UI layer to find the data directory.

- **Compacting the thumbnail store now shows progress.** Compaction is a single blocking call inside LMDB with no callback of its own, so the bar sat still for the whole run and the dialog looked frozen — on a multi-gigabyte store that is a long silence. Progress is now derived by watching the compacted copy grow on disk against the expected payload size, reported as a percentage. This applies both to **Compact Thumbnail Store**, which previously reported no progress at all, and to the compaction phase of **Deduplicate Thumbnails**.

- **Thumbnails are now deduplicated: new _Deduplicate Thumbnails_ action in Database Maintenance.** The store held one copy per image record, so a render shipped in many archives was stored many times — on a 338k-thumbnail library measured at 48% duplicate entries and 4.7 GB (51%) recoverable, with some images held 738 times over. The store is now content-addressed: an image id maps to a key derived from the thumbnail's xxh3-128 digest, and identical payloads share one blob. Digest hits are confirmed by comparing bytes, so a hash collision can never serve the wrong image.
  - The button converts an existing store, sweeps blobs nothing references any more, and compacts, with a progress bar per phase. It commits as it goes, so it is safe to stop and re-run — and a partly converted store still reads correctly. New thumbnails are written deduplicated, so duplicates do not accumulate again.
  - Deleting an image now drops only its reference; the shared image survives for other models and unreferenced blobs are reclaimed on the next run.
  - The public API is unchanged — still addressed by `Image.id` — so nothing outside the thumbnail store needed to change.

- **Fixed: the thumbnail store's reported size was always the 10 GB map.** `store_size_bytes()` used `data.mdb`'s logical length, but LMDB sizes that file to the whole map up front and on Windows it is sparse — so **Compact Thumbnail Store** always reported “10240 MB → 10240 MB, 0 MB reclaimed” however much it actually freed. It now measures blocks actually allocated (`st_blocks` where available, the NTFS valid data length on Windows).

- **Warning details now show file sizes.** Each file listed under a warning carries its size, and the heading gives the total — so *Nested archives* and *Models with presupported stl* tell you how much of the archive they account for, not just which files matched. Sizes come from the archive catalog (no decompression), so they are the uncompressed sizes of those members; a member whose format does not record a size is listed without one and excluded from the total, which says how many were skipped.

- **Mass Edit: new _Show parsed values_ button.** Opens a table of what the path pattern extracts for every selected model — one row per model, one column per field, with paths the pattern misses marked *no match* and a matched-N-of-M summary. The pattern is re-parsed when you open it, so the table always reflects what is in the box.

- **Mass Edit: new _Trim leading/trailing whitespace from text fields_ option.** Strips spaces and tabs from the start and end of Title, Creator, Source, URL and Description on every selected model. It runs last, so values parsed from the path, typed in the manual overrides, or produced by Find & Replace are trimmed as well — handy when a pattern like `{release} -{title}` leaves a stray space. A field left with nothing but whitespace is emptied. Sculptor, Collection, Subcollection, Category and Release names are deliberately excluded: those are shared lookup rows, so trimming one would rename it for every model using it.

- **Mass Edit: fixed the path pattern doing nothing unless you pressed _Parse all paths_ first.** The pattern box previews its result as you type, so a typed pattern looked ready to apply — but the parsed values were only ever collected by that button, and clicking **OK** without it applied nothing at all, silently. **OK** now parses the selected paths itself, and re-parses every time, so a pattern edited *after* pressing the button is honoured instead of the stale result. The button is now an optional preview of how many paths match. If the pattern matches none of the selected paths, Mass Edit now says so and asks whether to apply the rest of the changes, rather than appearing to succeed.
  - Unchanged: **Overwrite existing field values with parsed values** still governs whether parsed values replace non-empty fields. With it unchecked, models that already have a title keep it — tick it to re-title archives that were catalogued before.

- **The _Archive with supports_ warning has been retired; there is now one presupport warning.** It was a second, independent rule for the same idea, and the two agreed on almost nothing: it matched configurable regexes against every member's bare filename, with none of the `.stl` gate, folder awareness, or unsupported veto that *Models with presupported stl* has. It was also unreachable — its `warn_supports` setting defaulted to off and no control in Configuration ever wrote it — so it could only be enabled by hand-editing `settings.json`.
  - **The pattern list in Configuration now drives the surviving warning.** Previously it sat under the *Archive contains supported STLs* checkbox and described itself as driving that warning, while actually feeding only the dead one; editing it changed nothing. The checkbox is relabelled *Archive contains presupported STLs* and its description now explains the folder and negation rules alongside the patterns.
  - **The default pattern list is the union of the two old defaults**, so `body_supported.stl`, `s_wing.stl` and `[s]_base.stl` now raise the presupport warning as well as `body_presupported.stl` and `sup_arm.stl`. The unsupported veto still applies to all of them, so `Unsupported/s_wing.stl` and `No_Supported/body_supported.stl` stay quiet. A saved pattern list identical to the old default is upgraded automatically — it was inert config, and keeping it would have silently dropped the `presupported` filename rule. A customised list is left untouched.
  - **Stored _Archive with supports_ lines are cleaned up** by **Database Maintenance → Check Presupport Warning**, which strips them even from records whose archive can no longer be read (dead text needs no verification). The warning is also gone from the filter pane's warning facets.

- **Fixed: opening Configuration crashed** with `'QFormLayout' object has no attribute 'addSpacing'`. The Warnings page called a method that exists on box layouts but not on `QFormLayout`, and because every page is built when the dialog opens, the whole dialog failed — not just that page.

- **The _Models with presupported stl_ warning now only marks archives that really contain presupported meshes.** Its name patterns (`[_ -]presupported`, `sup_*.stl`) were applied to every archive member regardless of type, so a preview image called `Dragon - Presupported.jpg`, a `readme_presupported.txt`, or even a *directory* entry such as `Biker Mice from Mars Presupported lys` (archives list their folders as members) flagged an archive holding no presupported mesh at all. The rule now requires an `.stl`, which qualifies in either of two ways:
  - its own filename is marked (`body_presupported.stl`, `sup_arm.stl`), or
  - it sits under a folder that marks its contents (`Presupported/`, `PS/`, `Supported STL/`, `Pre-Supported/`, `Presupports/`).

  Folder names match on whole words, so `PSD Sources/` and `Props/` are not mistaken for `PS/`. An “unsupported” marker always wins, wherever it appears — in any folder above the file or in the mesh's own filename. That covers the common raw-mesh folders (`No_Supported/`, `No Supports/`, `Unsupported/`, `Non-Supported/`, `Not Supported/`, `Without Supports/`, `No_PS/` and merged spellings), and crucially the layout where raw meshes are nested *inside* the supported tree — `supports/Unsupported/120MM_Unsup_Emerald.stl` and its `NSFW_supports/NSFW_Unsupported/` twin — which the outermost-marker-wins reading got wrong. Filenames carrying `_Unsup_`, `_UNSUPP`, `_unsupported` or `NoSupport` are excluded the same way, so a mesh can declare itself raw even inside a supported folder. The test is per-file: a clean sibling such as `supports/120MM_Emerald.stl` is still flagged. Only a whole word counts, so `Dino Supported/` and `Casino PS/` still do. Non-`.stl` files in a presupport folder — slicer files, renders, readmes — do not qualify, and the warning details window now names the mesh that matched rather than its folder. This also lines the warning up with the *Presupports* column, whose own detection has always required `.stl`. Existing records keep their stored warning until re-evaluated — use **Rescan Files** on the affected models to clear it.

- **Warning details now list the files responsible.** Clicking the ⚠ in the browser's *Warnings* column already opened a details window, but it matched the *presupported* warning against the configurable **supports** patterns rather than the rule that actually produced it — so the file list was routinely wrong or empty, which is no help when you are trying to work out why an archive is flagged. The detail view and the crawler now share one set of rule tests (`explain_warnings()` alongside `detect_warnings()`), so they cannot disagree. Also: the archive read moved off the GUI thread (it could freeze the window on a large `.7z`/`.rar`); *Archive without printable files*, *Archive with low compression rate*, and *Unreadable archive* now get explanations instead of a blank section; a missing or unopenable archive says so rather than silently showing nothing; and filenames are HTML-escaped.

- **Database Maintenance: fixed `QThread: Destroyed while thread is still running`.** All nine background workers in the dialog declared their own `finished` signal, which shadows `QThread.finished` — the signal Qt emits once a thread has actually stopped. Result handlers therefore ran from inside `run()`, and each one dropped the worker reference there, so an unparented thread could be destroyed while still running. Every worker now reports results through a distinctly named signal (`verify_finished`, `hash_finished`, `prune_finished`, and so on), and a single `_own_worker()` helper parents each thread to the dialog and releases it only when the real `QThread.finished` fires. Affects Verify, Search in Folder, Find Moved in DB, Find Duplicate Entries, Recompute Image Hashes, Compute Image Embeddings, Check Images Warning, Compact Thumbnail Store, and Prune Images per Model.

- **Database Maintenance: new _Check Presupport Warning_ action.** Re-reads every catalogued archive's file list and corrects the *Models with presupported stl* warning across the whole library — clearing it where no presupported `.stl` is present, adding it where one is. Only archive catalogs are read (nothing is decompressed), so it is far faster than rescanning, and it is the way to clear warnings raised by the older, looser presupport rule without re-crawling. Archives that are missing or cannot be opened are reported as skipped and left untouched, and no other warning on a record is modified. It shares a base worker with *Check Images Warning*, so both behave identically around batching, cancellation, thread lifetime, and canonical warning ordering.

- **Database Maintenance: new _Check Images Warning_ action.** Re-reads every catalogued archive's file list and corrects the *Archive without images* warning across the whole library — clearing it where the archive does contain images, adding it where it does not. Only archive catalogs are read (nothing is decompressed), so it is far faster than rescanning, and it is the quickest way to refresh a library after an update adds a new image format. Archives that are missing or cannot be opened are reported as skipped and left untouched, and no other warning on a record is modified.

- **Rescan Files** now recomputes warnings correctly. Rescanning an archive that does contain images did not clear an *Archive without images* warning whenever the archive could not actually be opened — most commonly a `.rar`, because the rescan built its configuration from dataclass defaults rather than from your settings, so the configured **unrar** path was ignored. A failed open returns an empty member list, which then looked exactly like an archive containing nothing, and the warning was re-applied while the rescan still reported success. Three related fixes:
  - The rescan now reads the same settings-backed configuration the crawler uses (unrar path, worker count, warning flags, STL-file-list toggle).
  - An archive that cannot be read is reported as an error and left untouched, instead of having its warnings, presupport status, scales, and file list rewritten from nothing.
  - Warning flags now match the crawler exactly: *Archive without printable files* honours your setting instead of being forced on. (The *Archive with supports* flag it also corrected has since been retired — see above.)

- Fixed **Generate Thumbnails for Selected…** crashing with `AttributeError: 'NoneType' object has no attribute 'finished'` as soon as the run completed. The completion handler clears the worker reference, but the main window was wired to the worker's `finished` signal *after* the modal progress dialog returned — which, for any run short enough to finish while the dialog was still up, meant wiring to a reference that had just been cleared. The completion signal is now emitted from the handler itself.

- **GIF images are now read from archives, and animated GIFs stay animated.** `.gif` joins the set of image types the crawler extracts. An animated GIF is stored as a resized GIF instead of a flattened JPEG, and plays in the image preview pane and the full-size viewer; everywhere a still is needed (table cells, image grid, dHash/CLIP matching, AI Tagging) the first frame is used, so nothing else changes. Safety caps keep one pathological source from bloating the store or pinning the GUI thread: over 60 frames or over 2 MB once resized falls back to a static first-frame JPEG. Already-crawled archives need a rescan (or **Tools → Generate Thumbnails for Selected…**) to pick up their GIFs.

- **AVIF images are now supported.** `.avif` files found inside archives are extracted and turned into thumbnails just like `.jpg`/`.png`/`.webp`, and `.avif` files can be dropped onto the image preview pane or picked in *Find by Image*. Decoding uses Pillow's built-in AVIF codec, so `requirements.txt` now asks for `Pillow>=11.3` (was `>=10.0`); no extra plugin is needed. Qt itself has no AVIF codec, so the *Find by Image* preview falls back to the Pillow-backed transcode when Qt cannot decode the picked file.

- Statistics: fixed **Show Statistics…** failing with `type object 'STLModel' has no attribute 'file_size'` and showing only an error message. *Total size (uncompressed)* is now summed from the catalogued archive contents (`STLFile.file_size`) instead of a column that does not exist on the model.
- Statistics / Column Distribution: fixed `QThread: Destroyed while thread is still running` warnings. Both dialogs' workers declared a `finished` signal that shadowed `QThread.finished`, and dropped the worker reference from the result handler while the thread was still winding down; the signals are renamed (`stats_ready` / `data_ready`), the workers are parented to their dialog, and a refresh waits for the previous run before starting a new one.

- Dependencies: `numpy` is now listed in `requirements.txt`. It was already a hard requirement — Find by Image and Find Content Duplicates import it at module level — but a fresh `pip install -r requirements.txt` did not pull it in.

- Code quality pass: hardened error handling and removed dead code with no change to normal behaviour.
  - AI server: a malformed, empty, or error response from `llama-server` now raises a clear, descriptive error instead of crashing with a low-level `KeyError`/`JSONDecodeError`; a startup that never becomes ready reports the last underlying error; and a force-killed server process is now waited on so it can't linger as a zombie.
  - AI setup: a failed or cancelled model/binary download no longer leaves a partial `.part` file behind.
  - Crawler: thumbnail/LMDB and `info.json` failures that were previously swallowed silently are now logged; a catalogued-but-unextracted image is skipped with a warning instead of risking a crash.
  - The AI tag-cleanup and prompt-building logic moved to a new `app/utils/ai_tagging.py` module with unit-test coverage; behaviour is unchanged.
  - Minor: removed unused imports and dead code, added missing docstrings, and made the crawler's warning scan and the `archive_folder` backfill slightly faster.

- Configuration: all AI settings now live in a dedicated **AI** section (previously split between *Browser* and *Debug*). It gathers **AI Tagging** (model temperature) and **Image similarity (embeddings)** — the CLIP enable/crawl/batch-size controls, the model download button, and the embedding *Search batch* that used to sit under *Debug*. A new **Enable AI tagging** checkbox at the top of the section switches the whole feature on or off; when disabled, the *AI Tagging* action is hidden from the toolbar, the Tools menu, and the table's right-click menu.

- Fixed & faster: applying filters (or refreshing after AI Tagging) with a **path filter** active no longer crashes with `OperationalError: too many SQL variables` on large libraries, and the filter pane rebuilds faster. The path filter's matching IDs are materialised once per rebuild into a connection-local TEMP table in the filter-tree worker; every per-section scoped count then references it as an indexed primary-key lookup, so the un-indexable `archive_path` LIKE scan runs a single time instead of ~once per section — and is never expanded into a giant `IN (?, …)` parameter list.

- Tag Editor: added a filter box that supports wildcards — `*` matches any run of characters and `?` a single one (case-insensitive); a plain query is treated as a substring match (e.g. `drag` finds "dragon", `gob*war*` finds "goblin warrior").
- Tag Editor → Merge Similar: new **Fuzzy (tokens)** method (rapidfuzz token-set ratio) finds tags that share words regardless of order or extra words — e.g. "spectral warrior" ↔ "warrior spectral", "goblin" ↔ "goblin warrior" — with a configurable minimum-similarity %. Complements the existing Levenshtein and Soundex methods.
- Tag Editor → Merge Similar: the kept name is now chosen from an editable **Replace with** combo (pre-filled with the selected value and all its similar tags), so you can keep any of the involved names or type a brand-new one; the value and every checked similar tag are merged into it.
- Tag Editor → Merge Similar: redesigned as pick-a-value / merge-many. Select a tag on the left to see every tag similar to it on the right (checkable, all checked by default), then **Merge checked into selected value** folds them all into that tag in one action — instead of merging one pair at a time.
- Tag Editor → Merge Similar: scan is now near-instant and no longer freezes the UI on large libraries (~5 min → ~0.2 s on 5,000 tags). It uses [rapidfuzz](https://github.com/rapidfuzz/RapidFuzz) for the Levenshtein matrix (falling back to a bounded pure-Python scan if rapidfuzz/numpy are unavailable), fetches tag model-counts in a single `GROUP BY` instead of one query per tag, and runs on a background thread with a result count.
- Browser: the search box and the Creator/Type filters are now explicitly case-insensitive (search uses `ILIKE`; free-text filters match regardless of case), so "patreon" and "Patreon" are treated the same.
- **Scale is now multi-valued.** A model can have several scales at once (e.g. a 180 mm bust and a 32 mm tabletop version in the same archive). Enter scales as a comma-separated list (with autocomplete) in the editor, mass editor, and the table's Scale cell; the filter pane lists each scale and a model appears under every scale it has. The crawler now stores *all* detected scales, AI Tagging can suggest several, and METADATA.7z sidecars round-trip the full list (old single-scale sidecars still import). Existing single scales are migrated automatically on first launch.
- Scale detection: now recognizes scales bounded by underscores (e.g. `Hero_32mm_Base`, `Cyborg_1-35_kit`), which the previous word-boundary regex missed. Fixes both crawl-time detection and AI Tagging.
- AI Tagging: scales are now detected deterministically from the archive path, image filenames, **and the archive's file list** (using the same detector as the crawler), so multi-scale archives are fully captured (e.g. an archive with `_32mm` and `_75mm` files now yields both) instead of relying on the model, which under-reported them.
- AI Tagging: new **Ignore existing metadata** checkbox. When checked, the model's catalogued metadata and file list are withheld from the prompt, so only the images, archive path, and image filenames are used — handy for re-tagging from scratch without prior bias. Applies to both single-model and Process All.
- AI Tagging: the archive's printable file list (`.stl`/`.obj`/… names, when stored) is now passed to the model as context, improving subject and scale recognition (filenames often encode the scale). Used as a hint and as grounding for scale detection.
- AI Tagging: new **Max tags** control in the dialog caps how many AI-generated tags are kept (the first N after cleanup; 0 = no limit). Applies to single-model and Process All, is remembered between sessions, prunes the already-shown tags immediately when you lower it, and doesn't stop you adding tags manually.
- AI Tagging: now suggests **Collection** and **Subcollection** instead of the generic genre Category. The model picks the most specific top-level collection from a fixed list (fantasy, sci-fi, comics, tv, movies, games, books, anime, real life, historic, cartoons, music and musicians, modelling, props, pin-ups) — e.g. Batman → Collection "comics", Subcollection "DC" — instead of defaulting everything to "fantasy". The separate genre Category field is left untouched.
- AI Tagging: cumulative chains of near-identical tags are now broken into their increments. The model often emits a growing ladder ("spectral", "spectral warrior", "spectral warrior gothic metal", …); each tag is reduced to the words it adds over the longest shorter tag that prefixes it, so the chain becomes "spectral", "warrior", "gothic", "metal", … as separate tags. Tags that nothing prefixes (e.g. "dark fantasy") are kept whole.
- AI Tagging: cumulative/run-on tags are now split into atomic ones. The model often emitted overlapping phrases ("x", "x with y", "x with y and z"); tags are now split on connectives (with / and / in / …) and punctuation — e.g. "figure in suit with bow tie and gloves" becomes "figure", "suit", "bow tie", "gloves" — and the prompt asks for single-concept tags. Short noun phrases like "bow tie" are kept whole.
- AI Tagging: scale is no longer hallucinated. Scale can't be seen in a photo, so the model is now told never to guess it, and any suggested scale that doesn't actually appear in the archive path, filenames, or existing metadata is discarded (space/dash-insensitive, so `1/35` still matches `1-35`).
- AI Tagging: the local model server (`llama-server`) is now also shut down when the main window closes, not just when the AI Tagging dialog closes, so the background process never lingers after the app exits.
- AI Tagging: repeated words within a single tag are now collapsed (e.g. "gothic gothic gothic horror" → "gothic horror"), cleaning up the model's occasional stutter.
- Database Maintenance: new **Prune Images per Model…** button reduces the number of stored images per model to a chosen maximum (e.g. keep 3 of 10). The oldest images are kept; the extras and their thumbnails are deleted from the database. Run **Compact Thumbnail Store** afterwards to reclaim the freed disk space.
- Database Maintenance: action buttons are now arranged in a 3-column grid instead of a single row.
- Configuration → Browser: new **AI Tagging → Model temperature** setting (default 0.2) controls the sampling temperature passed to the AI tagging model. Lower values keep tags/metadata literal and grounded in the images; higher values are more creative but more prone to hallucinated results.
- AI Tagging: the tag prompt now tells the AI to tag only what is actually shown and not to add related characters, vehicles, or items from the same franchise that don't appear (e.g. tagging C-3PO on an X-Wing), cutting down hallucinated by-association tags.
- AI Tagging: the prompt no longer assumes every image in an archive shows the same model. The AI is told some images may be a different model, separate parts, packaging, or promo art, and to focus on the main miniature — reducing tag/metadata pollution from mixed-content archives.
- AI Tagging: the model's existing catalogued metadata (title, creator, sculptor, category, scale, source, year, description, and tags) is now included in the prompt as a hint, so the AI can build on and correct what the archive already had instead of guessing from scratch.
- AI Tagging: new **Overwrite existing values** checkbox. Unchecked (default), AI suggestions only fill empty fields; checked, they replace the current values. Applies to both single-model Save and **Process All**. Tags are always merged (never removed).
- AI Tagging: new **Process All** button runs AI analysis on every selected model unattended and saves the results automatically — no per-model review. The dialog shows each model live as it is processed (thumbnails, then tags and metadata fill in) so you can watch progress. Existing values are preserved (only empty fields are filled and new tags merged in); the run can be stopped mid-way.
- Fixed: AI Tagging could crash with `QThread: Destroyed while thread is still running` when navigating between models (Save & Next), finishing a Process All run, or closing the dialog while inference was still in progress. The dialog now waits for the model's `generate()` to finish before releasing the worker thread.
- Fixed: crawling a large library could abort upserts with `MDB_MAP_FULL: Environment mapsize limit reached` once the thumbnail store grew past its fixed 10 GB cap. The LMDB map now grows automatically when full and reopens sized to the existing data, so the store is no longer capped.
- Database Maintenance: new **Compact Thumbnail Store** button reclaims disk space from deleted thumbnails by rewriting the LMDB store (which never shrinks on its own). Run it after removing many models or images.
- **AI tagging no longer uses PyTorch.** It now runs **Qwen2.5-VL-3B** through the bundled-on-demand [llama.cpp](https://github.com/ggml-org/llama.cpp) `llama-server` binary instead of torch + transformers. Benefits:
  - **No Python AI packages** — this removes the torch download (1.5–3 GB), the "Setup incomplete — packages not found" failure, and the requirement to build the exe with a specific Python version (the old approach broke on Python 3.14, which torch has no wheels for).
  - On first use the app downloads the small llama.cpp runtime (~17 MB CPU / ~650 MB CUDA) and the Qwen2.5-VL GGUF model (~3.3 GB) into `<data_dir>/ai/`. A setup dialog offers a **CPU** or **NVIDIA GPU (CUDA)** build and shows download progress.
  - Works on any machine for CPU; GPU acceleration is automatic when the CUDA variant is installed.
  - The model runs as a local background process (`llama-server`) that the app starts on demand and shuts down when the AI Tagging dialog closes.

## 2026.24 — 2026-06-15

- **AI Tagging**: new right-click "AI Tagging…" option (any column, single row) opens a dialog that uses Qwen2-VL-2B-Instruct to suggest tags and fill all editable metadata fields (title, creator, sculptor, category, scale, source, year, description). Each suggestion is editable inline; tags appear as removable pill buttons. OK merges suggestions into the database without overwriting existing tags.
- AI packages and the Qwen2-VL model weights (~4.8 GB total) are downloaded on first use into `<data_dir>/ai_packages/` and `<data_dir>/ai_cache/` — no system install or admin rights required. A first-run setup dialog shows download progress.
- Works on Windows without a GPU (CPU inference via PyTorch CPU wheel); if an NVIDIA GPU is present it is used automatically.
- Packaged `.exe` bundles `pip` so the download-and-install flow works inside the frozen app with no Python on the host system.

## 2026.22 — 2026-05-30

- AI image similarity (optional): images can now carry a learned **CLIP embedding** (ONNX, CPU) for semantic matching of the same model across different renders/angles/colours. New **Database Maintenance → Compute Image Embeddings** button, plus an **AI embedding (CLIP)** method selector in *Find by Image* and *Find Duplicate Archives → Images*. Optional and dependency-light: disabled gracefully until `onnxruntime` + a CLIP ONNX model are present.
- Fixed: the browser's active filters were silently dropped after a mass edit (and any other refresh); the table now stays filtered and the filter-pane selections are preserved.
- Image similarity: perceptual hash upgraded from 64-bit to **128-bit** (horizontal + vertical dHash) for fewer false matches; old hashes are recomputed on the fly, and **Database Maintenance → Recompute Image Hashes** re-hashes the whole library. Still dependency-free (pure Pillow).
- Find Duplicate Archives by Content (STL Files tab): selecting a result now previews the thumbnails of both archives side by side.
- Localization: translatable UI via Qt Linguist `.ts` files in `resources/i18n/` (English and Spanish built-in, more drop-in), with a language picker in Configuration; untranslated strings fall back to English.
- Configuration: Language moved to its own sidebar section; Appearance colour pickers grouped into a collapsible, width-scaling 3-column "Custom Colors" section; sidebar labels now translatable.
- Crawler tab: resizeable folder list (splitter), the path-pattern checkbox doubles as the editor show/hide toggle, and Override metadata is now collapsible.

## 2026.21 — 2026-05-20 … 05-24

- Crawler merged with Update Crawled Folders into a single multi-folder dialog with a colour-coded results table.
- Path patterns: `{token:n}` prefix modifier to emit only the first *n* characters of a value.
- Crawler move tracking: deferred deletion of missing records, cross-session reconciliation, and collision guards for ambiguous matches.
- Database Maintenance: distinct "Flagged Missing" status with dedicated removal; search / find-moved now include flagged rows.
- Tools: Backup / Restore Library dialog (packs db, thumbnails, and settings into one `.7z`).
- Performance: `LookupCache` in the mass editor, a `models_view` SQL view for the browser, and filter-pane query optimisations (~24× faster scoped counts; new presupports/source indexes).
- Crawler log hides unchanged archives by default; urllib3 connection-pool noise suppressed.

## 2026.20 — 2026-05-17

- Find Duplicate Archives by Content: right-click to open an archive's folder or delete the archive from disk.
- Configuration: choose the file manager used to open folders (System default / Double Commander / custom).

## 2026.19 — 2026-05-08 … 05-10

- Crawler: path-pattern apply toggle; Override metadata (Creator, Type/Source); moved-file detection (hash, then name+size); auto-restore dialog on finish.
- Filter pane: faceted filtering across all sections, preserved expansion state, solo-on-double-click, and per-item model counts.
- Browser: Edit Authors dialog (rename / delete / merge / merge-similar).
- Mass editor: Find & Replace across selected fields; autocomplete scoped to selected models.
- Database Maintenance: Find Moved in DB + Merge Moved.
- Update Crawled Folders: per-folder checkbox selection.
- New crawler warning: archive without printable files; `.url` search scope restricted.

## 2026.18 — 2026-05-01 … 05-03

- Browser: background crawl with a status indicator; Show Files; delete archive file from disk; File Size column.
- Tools: Find Archives by Content (STL-file overlap and perceptual-image dHash); Find Metadata Duplicates (exact / Levenshtein / Soundex); Archive Contents and Compare Archive Contents dialogs.
- Storage: `stl_files` table recording each `.stl` name and size, included in sidecars.
- Configuration: Browser section renamed File writing; added file-deletion / trash-folder settings and Store STL file list.
- Fix: thumbnail sidebar resize loop.

## 2026.17 — 2026-04-26

Initial alpha release — a desktop app for cataloguing 3D-printable STL archives.

- Crawler: four-phase parallel pipeline (hash → diff → extract → upsert) for `.zip` / `.7z` / `.rar`, CRC fingerprinting, path-pattern + `info.json` / `.url` metadata, presupport/scale/warning detection, and a CLI entry point.
- Storage: SQLite (WAL + migrations), LMDB thumbnails, rotating logs, and per-folder `METADATA.7z` sidecars.
- Browser: filterable/sortable table with inline editing, tag autocomplete, image pane, image grid, mass editor, and file sorting.
- Dialogs: configuration, statistics, column distribution, database maintenance, scale editor, help, and about.
- Configuration: two-tier (QSettings + per-library JSON); Windows 11 and nine Material themes.
- Build/CI: PyInstaller specs (GUI + headless crawler) and GitHub Actions tests / Windows release builds.
