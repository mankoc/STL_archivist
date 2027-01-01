# StlArchivist user guide

StlArchivist keeps a catalogue of your 3D-printable model archives (`.zip`, `.7z`, `.rar`):
titles, creators, sculptors, collections, tags, scales, preview images. It reads the archives
where they are; nothing is unpacked or copied.

You use it in a web browser, or in the **StlArchivist** desktop app, which shows the same
pages in its own window. Installing and running the server is covered in
[deployment.md](deployment.md). The same guide, in more depth and searchable, is built into the
interface: the **?** button at the top right (or *Help* in the menu under your name).

- [Getting started](#getting-started)
- [The pages](#the-pages)
- [Adding archives: crawling](#adding-archives-crawling)
- [Browsing and finding models](#browsing-and-finding-models)
- [Editing](#editing)
- [Working with archives](#working-with-archives)
- [Duplicates and Find by Image](#duplicates-and-find-by-image)
- [AI tagger](#ai-tagger)
- [Maintenance](#maintenance)
- [Settings and accounts](#settings-and-accounts)
- [Path patterns](#path-patterns)
- [Keyboard and mouse](#keyboard-and-mouse)

## Getting started

**Desktop app, library on this computer.** Start *StlArchivist*. Under **This computer**,
choose the library folder (a new, empty folder starts a new library; an existing one, such as
a library made by the earlier version (then called stlLibrary), opens as it is) and click **Open**.

**Desktop app or browser, shared server.** In the desktop app, add the server's address
(for example `http://nas:8770`) under **Servers** and click **Connect**. In a browser, open
that address.

**First time.** A new library asks for an administrator account: a name and a password of
at least 8 characters. Afterwards everyone signs in with their own account (see
[Settings and accounts](#settings-and-accounts)).

In the desktop app a library on this computer opens without signing in: the app signs in by
itself as the administrator **local**. To be asked for an account instead, tick **Ask for an
account in the local library** on the start page (it applies from the library's next start).

What you can do depends on your role: **viewers** browse; **editors** also edit, crawl and run
maintenance; **administrators** also manage users, library settings and backups. Buttons you
cannot use are hidden or disabled. An administrator can also let a viewer or editor see only
[part of the library](#showing-a-user-only-part-of-the-library).

## The pages

The bar at the top has **Library**, **Libraries**, **Jobs** and the **Tools** menu (Alt+4);
**Settings** is the gear beside your name (and in its menu):

| Page | For |
|---|---|
| **Library** | Browsing, searching, filtering and editing models |
| **Libraries** | Libraries and their folders: add, crawl, monitor, rename, move, remove, their path patterns |
| **Jobs** | Every background job with its log; the status bar opens the page too, and a badge on its button counts the jobs queued or running |
| Tools → **Find by Image** | Finding models that look like a picture |
| Tools → **Duplicates** | Archives that share files or images; models with similar names |
| Tools → **Statistics** | Totals, rankings, and the distribution of any column |
| **Settings** | Your account, the library's settings, **Tags & names** (tags, categories, collections, subcollections, scales, sculptors, releases, creators), and tabs for maintenance, sidecars, backups, compute workers, components and users |

The Tools button shows the tool that is open. The **status bar** at the bottom of every page has
**Update all** (editors: every library crawled again, as on the Libraries page), the running
job with its progress (and how many wait behind it; click it for the Jobs page), and how many
archives all libraries hold. When a job you started in this window ends (done, failed or
stopped), a notice says so with its outcome and **Open result**, which shows the job on the Jobs
page; with *Notify me when my jobs end* on (Settings → Account), a system notification also
appears when the window is in the background.

The **?** button opens the built-in help: every topic of this guide in more depth, with a
search box; the **?** beside some cards' titles opens the topic about that card. The **ⓘ**
beside it opens **About**: the server's version and who made StlArchivist (the browser tab
and the desktop window show the version too). The menu at the top right (your name) has
**Help**, **About**, **Change password** and **Sign out**.

## Adding archives: crawling

A *crawl* reads a folder of archives (and its subfolders) and catalogues every archive:
it reads the archive's file list, preview images, `info.json` and `.url` files, works out
scales and presupports, and takes metadata from the folder names when you give a
[path pattern](#path-patterns).

1. Open **Libraries** and click **Add library** (on a new server, the Library page's welcome panel
   has the same button).
2. Browse to the folder that holds your archives and click **Use this folder**.
3. In *Crawl folder*, optionally enter a path pattern such as `{sculptor}/{release}/{title}`.
   Tick **Force rescan** only to re-read archives that have not changed.
4. Click **Crawl**.

The crawl runs on the server as a **job**: its progress and log appear on the right of the
Jobs page, and you can leave the page, close the browser or use the app meanwhile. The stop
button stops a job at its next safe point, keeping the work already done.

Up to three jobs run at once when they touch different archives: removing files from an archive or a
rescan of some models does not wait for the crawl of another folder. These take turns:

- jobs on the same archives, and a crawl with jobs on archives in its folder;
- crawls of folders on one drive or network share, which two at once would only slow down (two
  partitions of one disk count as two drives);
- AI jobs, since there is one AI model.

Jobs on the whole library (backups, compacting, sync, sorting and renaming files, sidecars, clean-ups)
run alone, and the jobs queued after one wait for it. Jobs that start beside others share the
*Parallel workers* with them.

A crawl uses every processor of the server, at a low priority: other programs and the pages go
first (*Settings → Library → Parallel workers* sets another number). The last line of its log
says where the time went, for example: *Took 12 min 5 s: 4.0 s listing, 11 min 40 s on the
archives, 21 s on METADATA.7z files. The 16 workers spent 61% of that time reading and unpacking
files and 30% making thumbnails; the database took 6% of it.* Workers that mostly read are
waiting for the disk or the network; workers that mostly make thumbnails would gain from fewer
*Thumbnails per archive*.

Later crawls are quick: a crawl opens only new and changed archives (an archive whose size
and modification time match its record is skipped without being opened). Moved archives are
recognised by their content and keep their record, edits and images. So do archives that were
renamed in letter case only, or whose folder was (`Studio` to `STUDIO`): on Windows that is still
the same file. A folder copied with
its `METADATA.7z` sidecars to another machine starts from them: a new library takes each
archive as its sidecar describes it, without opening it (unless its size differs from the
one the sidecar recorded). A sidecar whose `metadata.json` is over 16 MB, or with a thumbnail
over 50 MB, is not imported (the crawl log says so); its archives are crawled as usual.

- **Update all** re-crawls every folder in the list with its saved pattern, matches archives
  moved from one folder to another, and removes the records of archives that are gone. The
  **Update** button at the top of every page does the same (editors).
- Each folder in the list has buttons to crawl it alone or to remove it from the list
  (removing it from the list does not delete records or files).

Editors can only choose folders the administrator made available; administrators can choose
any folder on the server.

**Libraries.** A *library* is a name and one or more folders — your miniatures on two disks
can be one library. **Add library** makes a new one from a folder; **Add folder** (on a library) adds
another folder to it. Each folder shows its archives, records and last crawl (*crawled 2 hours
ago*), a **Crawl** and a **Monitor** button, and a **⋯** menu with the rest; a library's ⋯ menu
has *Rename…* and *Remove library…*. A crawl started here shows its log below the libraries
until you hide it (×). Each folder has its root and its own path
pattern, and is crawled, monitored and moved on its own. Part of a folder laid out differently
can have a pattern of its own: right-click it in the filter pane's Path section, **Set
pattern…** (*Save and crawl* crawls it at once; *Save and apply…* opens Mass edit on the
archives that use it, so the values it reads replace those an older pattern read: check them in
the sample, then apply), or set it here: **Patterns of its folders…** on
a folder lists every folder holding archives below it with the pattern it uses and sets several
ticked folders together. Folded, a library folder lists each pattern of its folders once; its arrow shows
the folders, and this browser remembers which groups you left open. A folder's pattern is for the archives directly in it: its sub-folders keep
their own, or the library folder's when they have none. While you type one, a sample shows what
it reads from a few of the folder's archives, picked at random (*Other samples* shows others).
Crawls, monitoring and Rescan use it. Records store their archive's path
relative to their folder, the same on every operating system. When a folder moves (another
disk, a new mount point, a new server, from Windows to Linux), choose **Move to another folder…** in its ⋯ menu (**Find it…** when it is not found), choose
the new place, **Check** (every archive is looked up there) and **Move**: records, edits,
tags and thumbnails stay and nothing is re-read. A folder that is gone shows *root not
found*. **Move to another library…** (in a folder's ⋯ menu) takes the folder and its records to another library or
a new one, nothing re-read. **Rename** changes the library's name. Removing a folder gives its records to the
folder around it, or deletes them when there is none (the files stay); a library left
without folders goes too, and **Remove library** removes all its folders. A folder may sit
inside another: an archive belongs to the deepest folder above it, and the outer folder's
crawls skip the inner one. The browser has a **Library** filter section and column, and its
**Path** section lists each library by name, then its folders, then their sub-folders. Elsewhere
(dialogs, Duplicates, job names) a path shows as the library's name and the
folder in it, *Miniatures › Studio/Dragon.zip*; hover for the full path, which the Path column
and copying still give.

**Monitored folders.** **Monitor** on a library folder monitors it: every *Check monitored
folders every* minutes (*Settings → Library*, default 30) the server compares the folder with
the library by file size and date (size alone with *Detect changed archives by size only*),
without opening archives, and crawls it only when archives were added, changed or removed (the job shows as started by `monitor`). Archives that vanished
are marked missing instead of deleted; *Settings → Maintenance → Remove missing archives* deletes their
records. An archive that comes back clears its mark at the next check.

**When a folder cannot be read.** A crawl never takes what it cannot see for deleted: the records
below a folder it could not read stay as they are, and when a whole library comes back empty (a
share that is not mounted, a disconnected drive) its records are only marked missing. The job says
so, and they are back to normal at the first crawl that finds the archives again.

> In the desktop app's *This computer* mode, the server belongs to the window: closing the
> window stops a running crawl. The next crawl or *Update all* continues from there.

## Browsing and finding models

The **Library** page has the filter pane on the left, the models in the middle and the
selected model's details on the right.

The address keeps the search, the filters, the sort and the open model
(`#/library?q=dragon&tag=elves&sort=-added&model=123`): a reload keeps them, and the address
can be bookmarked or sent to someone with access to the library. Opening a model adds a step to
the browser's history, so **Back** closes it again. **Copy link** (right-click a model) copies a
link to that model alone.

### Search and filters

**Views** (left of the search box) keeps the current search, filters, sort and the table's
columns under a name: *Save the current view…*, then pick it from the menu to come back to it
(× deletes one). Views are yours: other users have their own. A view is the page's address,
so a link copied from the address bar shows the same models too.

Drag the filter pane's right edge to resize it (a double-click resets it). The details pane's and the Mass edit drawer's left edges work the same way. With the keyboard, Tab to an edge and use the arrow keys (Shift moves it further).

- **Search** (above the table) matches titles, creators, paths and tags.
- **Filter pane** — one section per field (Creators, Tags, Type, Date, Sculptor, Collection,
  Category, Release, Scale, Presupports, Warnings, File Type, Path). Click the arrow to open a
  section, and click a value to cycle it: **+** (green) shows only models with that value,
  **−** (red) hides them, a third click clears it. Several values combine.
  Hiding a value keeps the models with no value there (hiding one warning still shows models
  without warnings). Creators and types match exactly as listed: *Merge similar…* on Settings → Tags & names
  page joins spellings like `Alice` and `ALICE`.
- An open section starts with **Any / Has a value / None**, for example "models without
  tags". A section with an active filter has its title in the accent colour.
- **Chips** above the table list the active filters and the search: blue for a value shown,
  red ("not …") for one hidden, grey for *has a value / none* and the search. The × removes
  that filter, a click on the text opens its section, and **Clear all** removes every filter
  and the search.
- The numbers beside values count the models each would match together with the other
  active filters. Long sections have their own search box.
- **Clear** (top of the pane) removes every filter.

### Table and grid

- Click a column header to sort (ascending, descending, off); drag a header's edge to resize.
- **Export** (above the table, or *Export…* in the right-click menu) saves the selected models or
  every model listed as CSV (opens in a spreadsheet) or JSON, with the visible columns and each
  model's id. Values a spreadsheet would read as a formula (starting with `=`, `+`, `-`, `@`) get
  a leading `'`.
- The **Image** column (first, on by default; hide it in **Columns**) shows each model's first
  picture, larger while you point at it. Drag its header's right edge to make the pictures (and the rows)
  larger or smaller; this browser remembers the size. A **⚠** before a title says the model has warnings;
  point at it to read them. When columns go past the right edge, a shadow there says so and
  the scrollbar below scrolls to them.
- **Columns** chooses which columns are shown (saved with your account). The standard
  columns are on until you hide them; *More columns* lists further fields, off until you turn
  them on: Warning, Sequence, Images, Compression, To print, Missing, Added, Updated, URL,
  Description, Folder and Archive hash.
- **Warning importance** appears after the title while the *Warnings* filter asks for a warning, and says
  how much data that warning is about, to find the archives most worth fixing: for presupported files and nested archives
  the size of those files together (unpacked), for the other warnings the size of the whole archive. With several
  warnings chosen, the files are added up, or the whole archive counts when that is more. Click its header
  twice for the largest first. It is empty when no file in the stored list raises the warning any more, or the archive's file
  list was never read (Rescan reads it).
- **Moving a column:** point at its header in the table; a grip (⋮⋮) shows at the left of
  its name. Press the grip, drag it onto the header of the column whose place it should take
  (that header is outlined while you are over it) and let go: the column moves there and the
  ones in between shift over. Clicking a header still sorts and its right edge still resizes.
  The order is saved with your account; **Columns → Reset column order** puts the columns
  back in their default order.
- **Table / Images** switches between the table and a grid of thumbnails of the same models. The
  grid's toolbar sizes the images (slider), sorts them (the same sort as the table's: title, creator,
  date, file size, added, path, sculptor, collection; the arrow flips the direction) and picks what
  shows below each title (creator, file name, path, file size, date, added). Double-click an image to
  see the model's images at full size.
- Click a row (or an image in the grid) to select it; **Ctrl**-click adds or removes rows;
  **Shift**-click selects a range. In the grid the open model is outlined and the other selected
  ones are tinted.
  The count of selected models shows above the table. The keys do the same (↑/↓, Shift+↑/↓,
  Space, Esc), and act on the selection: see [Keyboard and mouse](#keyboard-and-mouse), or press
  **?** (or the keyboard button above the table).

### Details pane

With nothing selected the pane folds to a thin strip. With several models selected it sums them
up: how many, their pictures, how many have warnings, their creators and size, with **Mass edit**
and **Actions** (*Show the last clicked model* shows that one's details instead). With one model:
the model's title, one row of actions, and three tabs: **Images** (the pane opens on
it), **Details** and **Files**; the tab chosen last stays chosen. Drag the pane's left edge to
make it wider or narrower (double-click the edge to reset); the width is remembered in this
browser. The part above the tabs and the tabs scroll on their own: drag the edge between them up or
down to give either more room (or focus it and press **↑** / **↓**; double-click resets). On a screen narrower than 1300 pixels the filter and details panes start narrower.

**Small screens** (narrower than 900 pixels: a tablet, a phone, a small window): the table fills
the page, **Filters** at the left of its toolbar slides the filter pane out (with the number of
sections in use), clicking a model opens its details full-screen (× or Esc closes them), and the
pages are in one menu at the top (Alt+4 opens it).

- A model with warnings shows them in an orange box above the tabs; *Show the files concerned*
  opens the **Files** tab.
- The actions: **View model**, **Download** the archive, **Open**
  (desktop app: in MeshPeek, in the archive program, or its folder in the file manager) and
  the copy button for the archive's path (as it makes sense on your computer).
- **Images** shows the model's images, with the drop zone that adds more (editors remove one
  with its ✕). On the other tabs the first image shows above as the cover.
- **Details** lists every field with a value: creator, type, sculptor, collection, category,
  release, date, scales, size (with the archive's size as a share of its files unpacked), the file and STL counts, presupports and when
  it was added; then tags, the description, the source link and the path.
- **Files** (marked ⚠ when the model has warnings) names each warning and why it is raised,
  then shows the archive's folders and files as a tree (a chain of single folders is one
  row), with each file's size and each folder's file count, the files behind a warning and the folders holding them highlighted, as the last crawl or
  rescan read the archive's catalog (a crawl reads only new and changed archives: a record
  without a list gets it from *Rescan* or *Settings → Maintenance → Read missing file
  lists*). The cube beside a model file opens it in the model viewer.
  A file wrongly taken for presupported: right-click it → **Not presupported (false positive)** (editors);
  on a folder, this marks all such files in it. The *Models with presupported stl* warning and the model's
  presupports follow at once, and crawls and rescans keep to the mark. The same menu takes it away
  (**Detect as presupported again**).
  Administrators can **remove files from the archive** here (presupported copies, wrong images…), once
  *Allow administrators to remove files from inside archives* is on in *Settings → Archive files*: tick files,
  or a folder for all its files, then **Remove…**. Under the *Models with presupported stl* warning,
  **Select the … presupported STL files** ticks all of those at once; false positives and files of other
  types (slicer projects, pictures) are left out. A thumbnail can do the ticking: right-click it (in
  *Images*, or the cover) → **Mark its file for removal** ticks the file it was made from and opens *Files* on
  it. Ticks stay while you mark more, and marked thumbnails have a red outline. The menu names
  the file; it is off for images that are none in the archive (added by hand, lying beside it, or drawn from a
  model file). A dialog lists the files before anything happens.
  With presupported `.stl` files among them, *Check that presupported files really have supports* (off
  unless you tick it) looks at their shape first and keeps those where no supports are seen, or that
  cannot be read; the job's log names them. Files of other types cannot be checked and are removed. A
  job then writes the archive anew without them, checks the new one and puts it in the old one's place.
  The whole archive as it was always goes to the trash folder (with a small `.json` note), so a trash
  folder must be set; empty it yourself when you no longer need them.
  The file list, warnings, presupports and hash follow, images made from the files are removed, and your
  edits stay. What remains is copied as it is packed (`.zip`, `.rar`, most `.7z`); a *solid* `.7z` is
  compressed again, which can take minutes and change its size. Solid, locked, signed, encrypted and
  multi-part `.rar` archives are refused, unchanged: only WinRAR can write those.
- **View model** opens the model viewer: the archive's 3D model files (STL, OBJ, PLY, 3MF,
  Lychee `.lys`, CHITUBOX `.chitubox`, `.ctp` and `.ctb`, `.ags` support projects) on the left, the chosen one drawn
  with MeshPeek's renderer (WebGPU, or WebGL2 in browsers without it). The server unpacks the
  file, so it works in any browser. The files are a folder tree (drag its edge to widen it):
  click a file to show it alone; tick files, or a folder for all its files, or **Ctrl**-click,
  to show several together (in their own coordinates, so the parts of a model fit together);
  **↑** / **↓** step through the files (in the tree, **Enter** shows the focused file and
  **Space** adds or takes it away). Files taken out of the view are kept for a while, so
  showing them again is instant. Right-click a file (or a folder, for all its files)
  for its colour, material (Matte, Plastic, Glossy, Metal), wireframe, **Centre on it**,
  **Information** and **Open in MeshPeek**. The ⓘ beside a shown file (or in the toolbar,
  for the current file) shows its information as MeshPeek does: path, triangles, support
  triangles, width, depth and height, and what the file says about itself (format, file
  size, the slicer and printer, layers, contact points…). In the view, left drag orbits, middle or Shift drag pans, the wheel
  or right drag zooms, **F** frames everything, **W** switches the wireframe of the shown
  files and **0**–**6** pick the standard views; the view cube (top right) turns with the
  model: clicking a face looks from that side (Top, Front, Right…), dragging the cube turns
  the view. The buttons top left switch the
  wireframe, *Colour each model*, *File colours* (the colours files bring: per-triangle
  colours in binary STLs from VisCAM, SolidView or Magics, vertex and face colours in PLY,
  ZBrush polypaint in OBJ, colours in 3MF; off shows the model colour instead), the build
  plate and **Spread out**, which puts the shown
  files side by side on the build plane (in rows, each file with its supports; heights stay)
  instead of where each file places them, often all on top of each other; switching it back
  returns them. Lychee and CHITUBOX scenes show their supports and build plate. Editors also
  have **Add this view to the model's images** (the camera button): the shown models as
  drawn, cropped to them with a small margin (not the empty sides of the view, the build
  plate or the buttons), become one of the model's images, made into a thumbnail of the
  library's *Model viewer captures* size (handy for archives without renders: turn the
  model, pick a material, then click).
- **Open → In MeshPeek** (desktop app) opens the archive in the
  [MeshPeek](https://github.com/mankoc/meshpeek) viewer, when it is installed (`meshpeek` on
  the `PATH`, or in Program Files) and the archive is reachable from your computer; in the
  model viewer it opens the file shown. When MeshPeek is elsewhere, **Settings → Account →
  MeshPeek on this computer → Choose program…** picks it (kept by the desktop app for this
  computer); **Find automatically** goes back to looking for it.
- Warnings (for example *Archive without images*) show on the **Files** tab (marked ⚠), with
  the files that trigger each one, how large they are together and their share of the archive
  (*Models with presupported stl — 12 files, 340.5 MB (48% of the archive)*). When no file matches a warning any more (the patterns or the
  detection changed since the last crawl), it says so: *Rescan* clears it. *Archive without images* goes once the model has an image
  of its own: one beside the archive, a view added from the model viewer, or an image dropped
  on the pane. A [file name warning](#file-name-check) shows the name expected.
- Click an image to view it full screen at full resolution: the original is read from the
  archive (the thumbnail shows meanwhile, and stays when the original cannot be read, for
  example for an image added by hand). **←** / **→** or the side arrows step through the
  model's images; the link at the top right opens the original in a new tab.

### Folders tab

The **Folders** tab at the top of the Library's filter pane (beside **Filters**) shows the
libraries and their folders as a tree. Click a folder to list the archives directly in it, in
the table or the image grid, with the filters still applying; **Include subfolders** adds the
archives below it. **Find a folder** above the tree leaves the folders whose name has the text
typed, and those above them. It is the place to put a folder whose names the crawler read wrongly
right: a bar above the list names the folder and how many models it shows, and offers

- **Select all** — selects every model shown (Ctrl- and Shift-click pick some);
- **Set pattern…** — the folder's [path pattern](#path-patterns); **Save and apply…** opens
  Mass edit with the fields the new pattern reads, for the models in the folder;
- **Rescan**, **Mass edit…** and **Checked** — for the selected models, or every model shown
  when none is.

**To check.** A crawl marks the models it adds *to check*: what it read from their folder
names and files may be wrong, and only a look tells. (Models it takes from a `METADATA.7z`
sidecar were checked where the sidecar was written, and the models catalogued before this mark
existed count as checked.) **Only archives to check** at the top of the Folders tab narrows the
tree to the folders that still hold some, with their counts; the details pane says so and has a
**Checked** button, Mass edit a *Mark checked* box applied with it, and the Actions and
right-click menus *Mark checked* and *Mark to check*. Editing a model leaves the mark, since one
fix may not be the last. The table's optional *To check* column shows it.

The folder, the tab and *Include subfolders* are part of the address, so a link or the browser's
back button returns to the same folder. (The Tools → Folders page this replaces still opens
here: `#/folders` goes to the Folders tab.)

### Statistics

Totals (models, images, sizes, presupported, with warnings, …), the most frequent values per
field, and **Column distribution**: pick a field to see how the models spread over its
values. A total in blue opens the Library with its models: *With warnings 17* shows the 17
models with warnings, *Tags* the models with a tag.

## Editing

Editing needs the editor role.

- **In the table** — double-click a cell, type, press **Enter** to save or **Esc** to cancel.
  Tags and scales are comma-separated.
- **Model editor** — **Edit** in the details pane: every field with suggestions from the
  library (title, creator, type, date `YYYY-MM` or `YYYY`, sequence, sculptor, release,
  collection, subcollection, category, presupports, scales, tags, URL, description).
- **From web page…** — in the model editor: paste the address of the model's page (Cults3D,
  CGTrader, Gambody, MyMiniFactory, Printables, or any page that describes itself with
  OpenGraph or schema.org data) and **Read**. The dialog lists the title, creator, type, URL,
  description and new tags the page gives (fields the model leaves empty are ticked) and its
  pictures; **Apply** fills the ticked fields into the editor for review (tags are added) and adds
  the ticked pictures to the model at once (at most 30). The server reads the page itself, and
  only public web addresses; for a site that refuses it (Cloudflare's checks), open the page in
  your browser, view its source (**Ctrl+U**), copy all of it into **Page source** and **Read**.
- **Images** — drop image files on the details pane (or click the drop area) to add them; the
  × on an image removes it.
- **Printing** — the details pane rates a model (1 to 5 stars; × clears it), puts it in the
  **print queue** or takes it out, and records a print (**Printed**: one more print, today's
  date, and out of the queue), and says how often it was printed. The Actions and right-click
  menus do the same for the selected models (*Add to print queue*, *Remove from print queue*,
  *Mark printed*), Mass edit sets the queue and the rating, and the keys are **P** (into the
  queue, or out when all are in it), **Shift+P** (printed), **1**–**5** (rating) and **0**
  (rating cleared). The filter pane's **Printing** section filters the queue and what was
  printed (include or exclude), **Rating** by stars; the table has optional *Rating*, *Prints*
  and *Last printed* columns, sortable. These describe how you use the library, not the
  archives: they are kept in the database (backups and sync carry them), not in sidecars.
- **Mass edit** — select several models, then **Mass edit** (**Apply** and **Cancel** stay at
  the bottom, as **Save** does in *Edit*):
  - *Fields* sets values for all of them; **Clear** empties a field. With the *replace*
    switch on (the default), typed and parsed values replace existing ones; off, they only fill
    empty fields. Scales and tags are added.
  - *Find & replace* changes text in the chosen fields (optionally case-sensitive or a
    regular expression); *Trim* removes stray spaces.
  - *Read values from the paths, or ask the AI* (open; its arrow folds it): *Path pattern*
    takes values from each model's folder path and shows what it finds before saving (it starts
    with the pattern of the models' folder when they share one); a value
    that replaces one the model has is highlighted, and with the *replace* switch off such a
    value is struck out (the model keeps its own). *AI fill* asks the AI model in one job
    (*Replace filled fields* is on by default).
- **Remove from library** removes the selected records (and their images) from the catalogue;
  the archive files stay. Crawling the folder again brings them back, as new records. The removed
  records are kept 30 days in `removed/` of the data directory: **Restore** in the notice that
  follows (or in *Settings → Maintenance → Removed records*) puts them back with their fields,
  tags, images and file lists. A record whose archive is in the library again (a crawl added it)
  is not restored and stays in the package. Visual-search embeddings are computed again by
  *Compute missing embeddings*.
- **Settings → Tags & names** (`#/lookups` leads there) — tags, categories, collections, subcollections, scales, sculptors and releases: rename,
  delete (it shows how many models lose the value first), merge two entries (for tags: merge
  the selected tags into one) **Delete N selected** (tick rows, or the header's box for every row shown) and **Delete … unused** (every value of the tab that no model uses). The **Creators** tab renames,
  merges and clears creators, and edits a creator's profile. **Merge similar…**, on every
  tab, lists near-duplicates by spelling, sound or shared words; click the name to keep.

Edits update the folder's `METADATA.7z` sidecar shortly afterwards when sidecars are on.

## Working with archives

Select models, then open **Archives** above the table (or right-click a row or image for
**Rescan**: the selection when the row is part of it, else just that model):

- **Rescan** re-reads the archives (metadata, file list, presupports, warnings, scales) and fills
  empty fields from the folder's path pattern. Use it
  after replacing an archive's contents in place.
- **Check for supports** unpacks the models' `.stl` files and looks for the many thin pillars that print
  supports are. Files that have them count as presupported from then on, whatever their names (*supports
  found* in the **Files** tab), until the file in the archive changes; *Not presupported* there overrules it. The
  job's log names the files called supported in which none were seen, and leaves them as they are. It reads
  whole archives, so many models take a while. Sizes are taken to be in millimetres.
- **Generate thumbnails** replaces the models' images with new ones from their archives, up
  to the library's *thumbnails per archive*.
- **Sort files…** moves the archives into a folder tree built from a pattern, for example
  `{collection}/{creator}/{title}` under a target folder. **Preview** shows every move first
  (*COLLISION* means a file of that name exists or another move goes there, and a numbered name
  is used; *MISS* means the archive is not on disk). **Move** moves all of them or none: if one move fails, the others
  are put back, and the folders made for them go. No move replaces a file: one that appears at a target
  while the files move stays, and the archive takes a numbered name. The menus show it only with *Allow Sort files and Rename to match pattern* on in *Settings → Archive files*. A folder with a [path pattern](#path-patterns)
  of its own names the files sorted into it by that pattern's last part, whatever you typed (the preview
  says so); the other folders keep the pattern you typed for later crawls and the file name check, or
  only its file name part when crawls would read other values from the folders (`{creator:1}`). The
  library folder's own pattern is never changed. Names longer than a disk takes are cut (to 200 bytes), and
  those Windows keeps for devices, such as `Con` or `Aux`, get a `_` in front. Choosing a target starts from the pattern used there.
- **Rename to match pattern…** gives the archives the names their folders' [path patterns](#path-patterns)
  build from the models' data (the folder's own pattern, else the library folder's). Each archive stays in
  its folder. The preview lists the new names, and the archives that cannot be renamed with the reason: the
  model lacks a field the name needs, the folder has no pattern that names files, or the archive is one part
  of a multi-part archive (`.part1.rar`). Names that fit already are left alone, and a number is added to a
  name that is taken. All files are renamed, or none. Shown with the same setting as *Sort files*.
- **Remove presupported files…** takes the presupported `.stl` files out of all the selected archives in one job
  (administrators, once *Allow administrators to remove files from inside archives* is on in *Settings → Archive
  files*). To find such archives, filter by the warning *Models with presupported stl*. A dialog lists them as a tree, each
  archive with the files that would go: untick a file or a whole archive to keep it; the cube opens the file, or
  the archive's first model, in the model viewer, and closing that returns to the list. Archives in which every
  model file is presupported say *nothing else to print* and are not ticked at first. Left out are models without the
  warning or whose archive is missing, files marked *Not presupported*, and files of other types (slicer projects).
  *Check that presupported files really have supports*, the trash folder and what happens to each archive are as for
  one archive (see **Files** in the [details pane](#details-pane)). An archive that cannot be changed stays as it
  is, and the others go on; the job's log ends with those that failed and why.
- **Delete files…** deletes the archive files and removes their records. The files are
  moved to the trash folder chosen in *Settings → Archive files*, with a small note (`.json`) for
  recovery (or deleted for good, when the trash folder is turned off there); a file of the same name already there stays, and a number is added to the new one.
  A trash folder inside a library folder is left out of crawls. An archive that is not found (its drive may be
  away) keeps its record: *Remove from library* removes that. Shown only with *Allow Delete files* on in *Settings → Archive files*.

These run as jobs: follow them on the Jobs page.

## Duplicates and Find by Image

**Find by Image** — drop a picture (or click to choose one). *Perceptual hash* finds
near-identical images; move the slider to allow more differing bits. *AI embedding* (when the
server has it) finds the same model in other renders, angles and colours; the slider sets the
minimum similarity. Results update as you change the slider; click one for its details.

**Duplicates** has three tabs; each search runs as a job, and the newest result is shown again
when you come back:

- **STL files** — archive pairs that share at least the chosen share of their files (same name
  and size).
- **Images** — archive pairs with matching images, by perceptual hash (differing bits) or AI
  embedding (similarity). *Skip images in more than N models* ignores banners and logos that
  appear everywhere.
- **Metadata** — models with equal (*Exact*), almost equal (*Levenshtein*, up to N edits) or
  similar-sounding (*Soundex*) values in the chosen columns.

**Compare** opens the models side by side. Filter the results with the box above them.

**Resolve** (beside the filter box) shows the results as groups: archives linked by any pair
are one group. In each, one archive is marked to keep, by the rule chosen in **Keep** (the
largest archive, the newest, the one with the most images, or the one in a library you pick;
an archive on disk always wins over a missing one). Mark another one to change it.
**Keep the chosen one, delete N others** deletes the rest of that group in one job; **Apply to
all groups** first lists what every group keeps and deletes. Files go to the trash folder unless
that is turned off, and deleting needs *Allow Delete files* in *Settings → Archive files*.

## AI tagger

Select models, then **AI tagger** (when the server has the AI model installed; otherwise the
drawer says what is missing). The model looks at the thumbnails, the archive path, file names
and the metadata already catalogued.

- **Review one by one** — **Suggest** asks the model about the current model (the first
  request also loads the model, which can take a while). Edit the suggested tags (× removes,
  type and Enter adds) and fields, then **Save & next**, or **Skip**.
- **Process all** — tags every selected model in one job and saves the results.
- Options: **Max tags**; **Ignore catalogued metadata** (use only the images and names);
  **Collection and subcollection** (also ask for them, judged from the tags just read from the images, the
  catalogued metadata and the path, reusing the library's collection names; a
  subcollection is saved only within the suggested collection); **Overwrite filled fields** (by default only empty fields are filled; tags are always added
  to the existing ones).

## AI image embeddings and compute workers

*AI embedding* in Find by Image and Duplicates needs the CLIP encoder and ONNX Runtime
(*Settings → Components*) and *Compute missing embeddings*. ONNX Runtime has
a GPU variant — DirectML on Windows, CUDA on Linux — that the card preselects when it finds a
GPU; the card also shows where the encoder runs.

A server without a GPU can let a computer with one do the AI work: on that computer, open the
server in the desktop app, go to *Settings → Workers*, download the components
under **This computer** (**Change folder…** chooses where they go) and turn on **Use this
computer for AI**. The card lists the connected workers. A server set to `"compute":
"workers"` never runs the models itself: its AI jobs wait for a worker.

## Maintenance

Maintenance is in **Settings**: the **Maintenance** tab (editors run its jobs) holds the cards below, each button
with a line saying what it does; **Sidecars**, **Backups** (administrators) and **Workers** are tabs of their own:

- **Records**
  - **Verify archives** checks that every archive is still on disk, unchanged in size, and
    lists the problems (*Missing*, *Flagged Missing*, *Modified*).
  - **Find duplicate entries** lists records that catalogue the same archive twice.
  - On the list: **Find moved in DB** looks for each missing record's archive among the other
    records (the same content crawled elsewhere); **Merge moved** moves the missing record's
    metadata onto it. **Search in folder…** looks for the missing archives inside a folder you
    pick and points the records at them; it skips those that have a record of their own, which *Find
    moved in DB* finds. **Remove selected** / **Remove all missing** delete records. Actions apply to the ticked rows, or to all matching rows when none is ticked.
  - **Remove missing archives** deletes the records of every archive marked missing (for
    example by monitored folders), after a confirmation. Archive files are not touched.
  - **Removed records** lists the records removed in the last 30 days (Remove from library,
    Remove missing archives, Remove in the record list): **Restore** or **Delete**.
- **Warnings** — **Check images warning** and **Check presupport warning** re-read every
  archive's file list and fix just that warning, much faster than a rescan.
- **Images and storage** — compute missing (or all) image hashes and AI embeddings; **Prune
  images** keeps at most N images per model; **Render missing previews** draws a picture of each
  model without images from its largest model file (on the server, also for models crawled
  before); **Remove PDF images** deletes the thumbnails crawls
  made of PDFs (then checks the images warning again: a model whose only pictures were PDFs is
  *without images*); **Compact database** (administrators) reclaims
  space after large deletions: it rewrites the database without its free pages, drops the
  thumbnails no image uses any more, and rewrites the thumbnail store (`thumbnails.lmdb`)
  the same way. Thumbnails wait while the store is rewritten; both files need room for a
  copy on their drive while the job runs.
- **Metadata sidecars** (*Settings → Sidecars*) — whether the server writes `METADATA.7z`
  into archive folders, with or without thumbnails (administrators; saved as soon as
  ticked); **Generate sidecars** brings the `METADATA.7z` of every archive folder up to date
  (one whose content would be the same is left as it is);
  **Clean sidecars** tidies the `METADATA.7z` files under the libraries: one that lists
  other archives than the folder's records is rewritten, one in a folder without records
  whose archives are all gone is deleted (one whose archives still exist is kept: crawling
  the folder imports them), and leftover `METADATA.7z.tmp` files are deleted. **Remove all
  sidecars** deletes them. Sidecars let a new library restore its records when it crawls the
  folders.
- **Components** (*Settings → Components*; administrators for the server's) — downloads the
  optional parts into the library's folder (in the desktop app also those of this computer's
  compute worker, when it uses another folder): the AI tagger's runtime (llama.cpp, with a *CPU* / *NVIDIA GPU (CUDA)*
  choice on Windows; CUDA is preselected when an NVIDIA GPU is found) and model (about 3.3 GB;
  tick the box accepting its licence, which limits commercial use), the CLIP encoder and
  ONNX Runtime (AI image embeddings), pdfium (PDF previews) and UnRAR (compressed RAR
  archives). Tick components, then
  **Download**; the card shows each one's size, licence and state (*installed*, *not
  installed*, or *configured elsewhere* when the server's configuration points at another
  copy). An interrupted download resumes where it stopped. **Remove selected** deletes
  downloaded ones. After installing the CLIP encoder and ONNX Runtime, run *Compute missing
  embeddings*.
- **Backups & transfer** (administrators):
  - **Back up now** saves the database, thumbnails and library settings in one file;
    download or delete backups from the list. Restoring offline is done on the server (see
    [deployment.md](deployment.md#backups-restore-and-upgrades)).
  - **Scheduled backups**: daily or weekly, at an hour (kept in UTC; the list shows the time
    here too). The server keeps the last few (**Keep the last**) and deletes older scheduled
    ones, named `…_auto.7z`; backups made by hand are never deleted. One that fails or
    that you stop shows in Jobs and is tried again the next day.
  - **Export library** makes a backup and downloads it: the package that copies this
    library to another server.
  - **Import library…** (or the import button of a backup in the list) replaces this
    server's library with a package, in these steps:
    1. Choose a package on the server, or **Upload a package…**.
    2. The package's folders are listed, each checked at its place here. Give each folder
       where its archives are on this server: type it, **Browse…**, or set one rule for
       all (*Replace the path start* `D:\Minis` *with* `/library`, then **Apply to all**).
    3. **Check again** counts the archives found.
    4. Type `REPLACE` and click **Import and replace this library**.

    The library here is backed up first (`…_pre_import.7z`). User accounts and the trash
    folder setting stay; while the import runs, edits wait. A package whose database is
    damaged or was changed by hand (triggers, views, changed tables), or whose settings
    are out of range, is refused and nothing changes.
  - **Sync with other servers** keeps this server and another one alike; this server does
    all the talking, so the other one only has to be reachable from here.
    - **Add a server…** takes its name, address (`http://nas:8770`) and one of its
      administrators. This server signs in there once and keeps only the session, not the
      password. When that session ends (unused for 30 days, 90 days after signing in, or
      signed out there), use **Sign in again** (the key button).
    - **Folder rules** (the folders button) pair a folder here with the same folder there
      (`D:\Minis` ⇄ `/library`); the folders below follow, both ways. You can also choose
      whether the receiving side backs up first (on by default).
    - **Pull…** makes this library a copy of the other server's; **Push…** makes the other
      server's a copy of this one. The dialog shows each folder, where it goes on the
      receiving side, and whether it exists there. Type `REPLACE` to start.

    A sync replaces the whole receiving library, so edit on one side at a time and sync
    before switching. Only the thumbnails the receiving side lacks are sent, and once both
    sides hold the same library (after the first sync) only the database rows that changed
    (a *smart* sync; the job's log says "only the changes"). The sync dialog has a tick box
    for backing up the receiving side first; the import dialog has one too. Both servers
    must run the same version, or the receiving side a newer one.
- **Delete all records** (administrators) — empties the library after you type `DELETE`.
  Archive files are not touched. Back up first.

Under a running job's progress bar you see how many items are done out of the total and,
after a few seconds, an estimate of the time left. The log of the job you started last shows
at the bottom of the page.

## Settings and accounts

- **Account** — your colour scheme (light, dark, or follow the system) and **accent colour**
  (buttons, selections and highlights: one of 13 colours, saved for your account); in the
  desktop app also the MeshPeek program **Open in MeshPeek** runs. **Notify me when my jobs end**
  adds a system notification (the browser asks to allow it) when a job you started ends while
  StlArchivist is in the background.
  - *Sign-in* — a sign-in ends when you sign out, after 30 days unused, or 90 days after you
    signed in. **Sign out everywhere else** signs you out of other browsers and desktop apps
    (this one stays; compute workers keep running: end their sessions under *Workers*).
    Changing your password (the menu under your name) signs you out everywhere else, compute
    workers included: start a worker again under *Settings → Workers*.
- **Library** (changed by administrators, shown to everyone; once something is changed, a bar at
  the bottom offers **Save** and **Undo changes**; *Save* stores only the settings you changed, so
  another administrator's changes to other settings stay, and when the settings were changed
  elsewhere since the page read them it saves nothing: the page shows them again with your
  changes on top, to check and save again):
  - *Crawler* — thumbnails per archive, thumbnail size, the size of model viewer captures
    (the thumbnail size unless set), parallel workers (as many as the server has processors
    unless set, up to 32), crawl subfolders, **make thumbnails of
    PDFs** (on by default: a PDF's first page becomes one of the archive's thumbnails, with
    pdfium; off, crawls do not read PDFs, and *Maintenance → Remove PDF images* removes those
    already made), **pictures of slicer files** (on by default: an archive without images takes
    the largest picture its first 3MF, G-code or binary G-code file carries, up to 64 MB, in crawls
    and *Generate thumbnails*; it counts as an image for *Archive without images*), **pictures
    drawn of models** (on by default: an archive still without images gets a picture of its
    largest model file, STL, OBJ, 3MF and the other files the viewer shows, up to 256 MB, drawn on
    the server from the front right; named `<file> (rendered)`, it counts as an image too), **detect changed
    archives by size only** (a crawl skips an archive whose size and modification time match
    its record; with this on, the size alone is enough: for drives or sync tools that change
    times without changing files; an archive changed in place to the very same size then
    needs *Rescan*),
    AI image embeddings, compute embeddings during crawls (the list of STL files is always stored);
  - *Warnings* — which warnings crawls raise, the [file name check](#file-name-check) (with how
    many archives it would mark), the low-compression threshold, and the file name patterns that
    mark presupported STLs (regular expressions: one too complex for a file name skips that name,
    and the crawl or job log says which pattern gave up and how often);
  - *AI tagger* — where its model runs, the temperature (lower keeps suggestions literal), and how
    many models jobs ask about at once (more is faster with a hosted model that allows it, or a
    graphics card with about 1 GB to spare for each).
- **Archive files** (administrators change, everyone sees) — what may be done to the archives themselves:
  allow *Sort files* and *Rename to match pattern*, allow *Delete files*, allow administrators to remove
  files from inside archives (the details pane's **Files** tab), and the trash folder that deleted
  archives, and archives as they were before files were removed, go to (**Choose…** picks or makes one
  on the server; keep it outside your libraries, or a crawl adds what lies there).
- **Users** (administrators) — add users with a role, change roles, set a new password,
  disable or delete accounts, and see which of them have only part of the library. Two switches say
  what a viewer or editor may do:
  - **Edit** is the role: without it the user is a viewer, who changes nothing and starts no jobs.
  - **Download**: without it the user has no *Download* or *Open* actions, and the server refuses them the
    archives. Pictures, file lists, the model viewer and *Export* (a list of the models) still work. The viewer has to
    send a model's shape to the browser, so this keeps people from taking the files, not from copying what they can see. A
    shared folder or drive that holds the archives has its own permissions.

### Showing a user only part of the library

An administrator can limit a viewer or editor to the models a filter finds:

1. On the **Library** page, set the filters, the search or the folder (Folders tab) until the table
   lists what the user may see.
2. Choose **Views → Limit a user to these models…**, pick the user and press **Limit**.

It works at once (a page the user has open needs a reload to lose its buttons). The user sees only those models, and their files, pictures, tags, creators, libraries,
folders, counts and search results; the rest is as if it did not exist, also for somebody who types an address by hand.
An editor can still edit the models they see. Limited users start no jobs (crawls, rescans, AI), remove
nothing, and have no Libraries, Jobs and Duplicates pages and no library settings.

The filter is kept, not the list of models: a model that is tagged, moved or added later appears or
disappears as the filter says. So:

- Prefer a filter for what the user **may** see (the tag `kids`, the library *Family*) to one that leaves
  things out: new models without the tag that is left out would show. A folder that is left out cannot limit a
  user, because its models would show once it is renamed.
- An editor who may edit the tags or fields the filter looks at can change what it finds.
- When a tag, creator, collection, sculptor, scale or library that the filter **leaves out** is deleted, or a tag or
  creator it leaves out is renamed, the user sees **nothing** until you set the limit again, so that they never see
  something else by mistake. When one the filter **asks for** is gone, the user still sees what the rest of it finds.
- **Settings → Users** says *Sees nothing* beside a user whose filter finds no model now.

**Settings → Users** shows what each user sees: **Part of it** opens the Library with that user's filter,
and the button beside it gives them the whole library again. Administrators always have all of it.

## Path patterns

A path pattern describes how your folders are named, so crawls and *Mass edit* can fill fields
from them, and *Sort files* can build folders from fields. The pattern a folder was crawled with is
kept, and Rescan fills empty fields from it as a crawl does. Each `{token}` matches one folder
level (or the file name for the last one); `*` matches a level to ignore. Under every pattern
field a row of buttons adds `/`, ` - `, `*` (when reading paths) and each token at the end of the
pattern, so it can be built without typing the braces.

| Token | Aliases | Field |
|---|---|---|
| `{source}` | | Type (shop or platform) |
| `{creator}` | `{author}` | Creator |
| `{title}` | `{name}` | Title |
| `{date}` | `{month}` | Date (`YYYY-MM` or `YYYY`) |
| `{sculptor}` | | Sculptor |
| `{collection}` | `{category}` | Collection |
| `{subcollection}` | `{subcategory}` | Subcollection |
| `{release}` | | Release |
| `{sequence}` | | Position in a series |
| `{url}` | | URL |

Example: archives stored as `ArtistName/2024-01 Some Release/model_name.zip` use
`{sculptor}/{release}/{title}`. In *Sort files*, `{token:n}` keeps the first *n* characters:
`{creator:1}/{creator}/{title}` puts creator *Sanix* under `S/Sanix/`.

### File name check

With *Settings → Library → Warnings → Archives whose name does not match their folder's path
pattern* on (it is off by default), the last part of a folder's pattern also says how its files are
named. With `{date} - {title}`, the model *model a* of 2025-11 is expected in `2025-11 - model a.zip`:

- another name gives the warning *File name does not match the pattern* (the **Files** tab shows
  the name expected);
- a model without a date gives *File name pattern needs: date*.

*Actions → Rename to match pattern…* renames the archives it marks.

Letter case, characters that file names cannot have, the `_1` *Sort files* adds to a taken name and the
`.part1` of a multi-part archive do not count. Patterns whose last part has no field, or has a `*`, are not checked. The warnings
follow when the model, its file or the pattern changes; one you cleared stays cleared until then, or
until a rescan. **Set pattern…** shows how many archives would not fit before you save.

## Keyboard and mouse

| Where | Action |
|---|---|
| Table | Click selects; Ctrl-click adds/removes; Shift-click selects a range; double-click a cell edits it |
| Cell editor | Enter saves; Esc cancels |
| Image viewer | ← / → previous and next image; Esc closes |
| Filter pane | Click a value: include → exclude → off; in an open section, *Any / Has a value / None* |
| Library page | ↑ / ↓ next and previous model (Shift extends the selection); Space selects or unselects; Ctrl+A all; Esc clears the selection; / or Ctrl+K search; ? lists the keys |
| Library page, selected models | Enter edit; Ctrl+M mass edit; V view model; F2 rename to match pattern; Ctrl+Shift+O sort files; R rescan; Ctrl+I AI tagger; Ctrl+Shift+I AI metadata check; Del remove from library; Shift+Del delete files |
| Any page | Alt+1 Library; Alt+2 Libraries; Alt+3 Jobs; Alt+4 the Tools menu; Alt+5 Settings |
| Desktop app | Ctrl+L back to the start page (switch server); Ctrl+R reload; F1 help; Ctrl+Q quit |
