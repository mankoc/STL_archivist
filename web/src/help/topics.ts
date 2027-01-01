// The in-app help (Help page): every topic as data, so the page can search
// it and render it one way. Text may use **bold**, `code` and links to other
// topics written [label](topic-id).
import splash from "./splash.jpg";

/** A part of a topic: a paragraph, a list, a table, a remark. */
export type Block =
  | { p: string }
  | { list: string[] }
  | { steps: string[] }
  | { table: { head: string[]; rows: string[][] } }
  | { tip: string }
  | { warn: string }
  | { h: string }
  | { img: string; alt: string };

/** A page of the help. */
export interface Topic {
  id: string;
  group: string;
  title: string;
  /** One line under the title and in search results. */
  summary: string;
  blocks: Block[];
}

/** The headings topics are listed under, in order. */
export const GROUPS = ["Getting started", "Collecting", "Browsing and editing", "Tools", "AI", "Maintenance", "Administration", "Reference"] as const;

/** The whole help, in the order it is listed. */
export const TOPICS: Topic[] = [
  // ── Getting started ──────────────────────────────────────────────────────
  {
    id: "overview",
    group: "Getting started",
    title: "What StlArchivist is",
    summary: "A catalogue of your 3D-printable model archives, read where they are.",
    blocks: [
      { img: splash, alt: "The archivist with a model in his hand" },
      { p: "StlArchivist keeps a catalogue of your 3D-printable model archives (`.zip`, `.7z`, `.rar`): titles, creators, sculptors, collections, tags, scales and preview images. It reads the archives where they are — nothing is unpacked, copied or changed unless you ask for it (Sort files, Delete files, sidecars)." },
      { h: "How it is built" },
      { list: [
        "**The server** (`stl-server`) owns the library: the model database `models.db`, the thumbnail store `thumbnails.lmdb/` and the settings, all in one **data directory**. It does the heavy work (crawls, thumbnails, AI) as background [jobs](jobs).",
        "**The web client** — these pages — runs in any browser and talks to the server. Several people can use one server at the same time, each with their own account and [role](roles).",
        "**The desktop app** shows the same pages in a window. It can open a library on your computer (it starts a private server for that window) or connect to a server elsewhere. Inside the app a few extra things work: showing an archive in the file manager, and [using the computer for AI](compute-workers).",
      ] },
      { h: "Characteristics" },
      { list: [
        "**Fast re-crawls** — archives are recognised by a fingerprint; unchanged ones are skipped and moved ones keep their record, edits and images.",
        "**Metadata from everywhere** — embedded `info.json` and `.url` files, the folder names through [path patterns](path-patterns), and the [AI tagger](ai-tagger).",
        "**Checks** — scales (28mm, 32mm, 1/35…), presupported files (Lychee, Chitubox, name patterns) and [warnings](warnings) for archives without images, without printable files, with nested archives or that barely compress.",
        "**Live updates** — jobs report progress to every open page, and what one person edits shows up for the others.",
        "**Compatible** — the data directory is the same one the earlier stlLibrary desktop version (the program's former name) used.",
      ] },
      { tip: "A library can be open in one program at a time. A second server, or the desktop app, on the same data directory is refused." },
    ],
  },
  {
    id: "getting-started",
    group: "Getting started",
    title: "Getting started",
    summary: "Open a library, sign in, and catalogue your first folder.",
    blocks: [
      { h: "Open a library" },
      { list: [
        "**Desktop app, library on this computer** — under **This computer** choose the library folder and click **Open**. A new, empty folder starts a new library; an existing one opens as it is.",
        "**Desktop app or browser, shared server** — in the desktop app add the server's address (for example `http://nas:8770`) under **Servers** and click **Connect**; in a browser, open that address.",
      ] },
      { h: "First time" },
      { p: "A new library asks for an administrator account (a name and a password of at least 8 characters). Afterwards everyone signs in with their own account; administrators add users on **Settings → Users**." },
      { h: "Your first catalogue" },
      { steps: [
        "Open **Libraries** and click **Add library**; browse to the folder holding your archives and click **Use this folder**. The folder becomes a [library](libraries).",
        "Optionally give a [path pattern](path-patterns) such as `{sculptor}/{release}/{title}`, so the folder names fill those fields.",
        "Click **Crawl** and follow the job on the right. You can keep working meanwhile.",
        "Open **Library** to browse, filter and edit what was found.",
        "Turn on [monitoring](monitored-folders) (**Monitor** on the folder) to have the folder kept up to date by itself.",
      ] },
      { tip: "What you can do depends on your role: viewers browse, editors also edit, crawl and run maintenance, administrators also manage users, settings, components and backups. Buttons you cannot use are hidden or disabled." },
    ],
  },
  {
    id: "pages",
    group: "Getting started",
    title: "The pages",
    summary: "What each page of the top bar is for.",
    blocks: [
      { table: { head: ["Page", "For"], rows: [
        ["**Library**", "Browsing, searching, filtering and editing models; the AI tagger, mass edit and archive actions on a selection"],
        ["**Libraries**", "Libraries and their folders: add, crawl, monitor, rename, move, remove, their path patterns"],
        ["**Jobs**", "Every background job with its log (the status bar opens it too)"],
        ["Library → **Folders** tab", "Archives folder by folder: select, set the folder's pattern, rescan, mass edit"],
        ["Tools → **Find by Image**", "Models whose pictures look like one you drop"],
        ["Tools → **Duplicates**", "Archives sharing files or images; models with similar metadata"],
        ["Tools → **Statistics**", "Totals, rankings and the distribution of any column"],
        ["**Settings** (the gear)", "Your account, the library's settings, **Tags & names** (tags, categories, collections, subcollections, scales, sculptors, releases and creators), and tabs for maintenance, sidecars, backups, compute workers, components and users"],
      ] } },
      { p: "The top bar has **Library**, **Libraries**, **Jobs** and the **Tools** menu (**Alt+4** opens it; it shows the tool that is open). The gear at the top right opens **Settings**. The menu under your name has **Settings**, **Help**, **About**, **Change password** and **Sign out**. The **?** button opens this help, and the **ⓘ** beside it **About**: the server's version (also in the window's title) and who made StlArchivist." },
      { p: "The **status bar** at the bottom of every page shows a running [job](jobs) with its progress, how many more run and how many wait (click it to open **Jobs**), and how many archives all [libraries](libraries) hold. Editors find **Update all** at its left: every library crawled again for new, changed and removed archives." },
    ],
  },

  // ── Collecting ───────────────────────────────────────────────────────────
  {
    id: "crawling",
    group: "Collecting",
    title: "Crawling folders",
    summary: "How archives get into the library, and how re-crawls stay fast.",
    blocks: [
      { p: "A **crawl** reads a folder of archives (and its subfolders, unless *Crawl subfolders* is off in the settings) and catalogues every archive: its file list, preview images, `info.json` and `.url` files, scales and presupports, and the fields a [path pattern](path-patterns) takes from the folder names." },
      { p: "`info.json` gives the title (`name`), creator (`creator` or `author`), type (`distributor`, spelled as usual: *cults3d* → *Cults3D*), `url`, `description`, `tags` and `release`. It is read inside the archive, or beside it when the archive is the only one in its folder (a downloaded model's folder). A `.url` link is read inside the archive, beside it, in a `…-links` folder, or in the folder above when that one has at most 6 subfolders (a model folder with `Supported/`, `Unsupported/`, … parts); `info.json`'s `url` wins. A crawl that finds no link keeps the URL already stored." },
      { h: "Crawling a folder" },
      { steps: [
        "**Libraries → Add library**, browse to the folder, **Use this folder** (or crawl an existing [library](libraries) with its ▶ button).",
        "In *Crawl folder* optionally enter a path pattern. Tick **Force rescan** only to re-read archives that have not changed (after changing the warning settings, for example).",
        "**Crawl**. The job's progress and log appear on the right.",
      ] },
      { h: "What a crawl does, step by step" },
      { list: [
        "**Missing records** — records whose archive is no longer on disk are noted first, so they can be matched if the archive turns up elsewhere.",
        "**Fingerprints** — each archive gets a fingerprint from its contents' CRCs, without decompressing it. An archive whose size and date match its record is not even read again (its size alone, with *Detect changed archives by size only* in the library settings: for drives or sync tools that change dates without changing files; an archive changed in place to the very same size then needs Rescan).",
        "**New and changed archives** are read in parallel (as many at once as the server has processors, unless *Parallel workers* says otherwise; at a low priority, so that other programs and the pages go first): file list, images (up to *Thumbnails per archive*, at *Thumbnail size*; PDFs' first pages too, unless *Make thumbnails of PDFs* is off; an archive without images takes the picture its first 3MF or G-code file carries, unless that setting is off, and one still without gets a picture drawn of its largest model file, unless *Draw a picture of the largest model file* is off), metadata, scales, presupports and warnings. With embeddings during crawls on, their [AI embeddings](embeddings) are computed too.",
        "**Moved archives** — an archive with a known fingerprint at a new path takes over its old record, keeping its edits, tags and images.",
        "**To check** — the models a crawl adds are marked *to check* (not those taken from a sidecar). **Only archives to check** in the Library's Folders tab shows the folders that still hold some; mark them checked with **Checked** in the details pane, the Folders tab's bar, Mass edit or the right-click menu. Editing leaves the mark.",
        "**Gone archives** — records of archives that vanished from the library are deleted (or [marked missing](monitored-folders) by monitored crawls). Records elsewhere wait for their own folder's crawl, so other drives stay asleep; a new archive that matches one is still recognised as moved. Nothing is deleted below a folder that could not be read, and a library that comes back empty (a disconnected share, say) is only marked missing; a marked archive that returns is unmarked. Libraries inside the crawled one are left to their own crawls.",
        "**Sidecars** — with [sidecars](sidecars) on, each folder's `METADATA.7z` is imported first (restoring records without reading the archives) and written afterwards.",
        "**Where the time went** — the last line of the log says how long the listing, the archives and the `METADATA.7z` files took, and what the workers spent it on: mostly reading means they wait for the disk or the network; mostly making thumbnails, that fewer *Thumbnails per archive* would help.",
      ] },
      { h: "The libraries list" },
      { list: [
        "**Update all** re-crawls every library with its saved pattern, matches archives moved between libraries, then removes the records of archives that are gone. The **Update** button at the top of every page does the same (editors).",
        "Each library can be renamed, given another folder, or removed; each of its folders has buttons to **monitor** it, **crawl** it, [move it](libraries) to another place, or remove it.",
        "**Exclude a folder** (the crossed-out folder button) picks a folder inside a library folder that crawls and monitoring skip, with the folders inside it: the records of its archives are removed at once (the files stay). It is listed under the library folder as *Not crawled*; its **×** includes it again, and the next crawl brings its archives back. A folder holding another library folder cannot be excluded: remove that folder from its library instead.",
        "Editors can only choose folders the administrator made available (`roots`); administrators can choose any folder on the server.",
      ] },
      { warn: "In the desktop app's *This computer* mode the server belongs to the window: closing the window stops a running crawl. The next crawl or Update all continues from there." },
    ],
  },
  {
    id: "libraries",
    group: "Collecting",
    title: "Libraries",
    summary: "Named, movable collections of one or more folders: records store paths relative to their folder.",
    blocks: [
      { p: "A **library** is a named collection of archives that StlArchivist catalogues, made of one or more **folders** — say your miniatures on two disks, `D:\\STL` and `E:\\More STL`, as one *Miniatures* library. Each folder has a **root** (where it is on the server), its own [path pattern](path-patterns) for crawls, and a permanent identity. Every record stores its archive's path **relative to its folder** — `Studio/2024-01 Release/Dragon.zip`, not `D:\\STL\\Studio\\…` — in a form that is the same on Windows, Linux and macOS." },
      { p: "That makes a library **movable**: copy a folder to another disk, mount it elsewhere, move the whole collection to a new server, or open a Windows library on Linux — then point the folder at its new place. Records, tags, edits, thumbnails and AI embeddings stay; nothing is re-read." },
      { h: "Managing libraries" },
      { list: [
        "The **Libraries** page lists each library with its record count, and under it its folders: their archives, records and last crawl (*crawled 2 hours ago*, *never crawled*), and their state: *root not found* (the folder is gone or not mounted; **Find it…** moves it), *monitored*, or *made by the move to libraries*. A folder has **Crawl** and **Monitor** buttons; the rest is in its **⋯** menu, and a library's *Rename…* and *Remove library…* in its own. A crawl started here shows its log below the libraries until you hide it (×); every job is on the **Jobs** page.",
        "**Add library** picks a folder, makes it a new library and offers to crawl it. Crawling a folder that is in no library yet makes it one; crawling a sub-folder of a library's folder keeps it in that library.",
        "**Add folder** (on a library) adds another folder to that library and offers to crawl it. A folder belongs to one library.",
        "**Rename** changes only the library's name (a name another library has gets a number).",
        "**Move to another library…** (a folder's ⋯ menu) takes the folder with its records — edits, tags and thumbnails stay, nothing is re-read — to another library or a new one; a library left without folders goes.",
        "Each folder can be **monitored**, **crawled**, [moved](libraries) or **removed** on its own: removing a folder sends its records to the folder around it, if one contains it, or deletes them; a library left without folders goes too.",
        "**Remove library** removes all its folders the same way. The archive files are never touched.",
        "In the browser, the **Library** filter section and column show which library a model is in; the **Path** section lists each library by name, then its folders (by their last name, when it has several), then their sub-folders. Elsewhere — dialogs, Duplicates, job names — a path shows as the library's name and the folder in it (*Miniatures › Studio/Dragon.zip*); hover for the full path on the server, which the **Path** column and copying still give.",
      ] },
      { h: "Moving a folder" },
      { steps: [
        "Move or copy the folder (or mount it at its new place).",
        "On the folder, choose **Move to another folder…** in its ⋯ menu (**Find it…** when its root is not found), choose the **new folder** and click **Check**: every archive is looked up there, and you see how many were found, missing or found only with another letter case.",
        "Click **Move**. The folder now lives in its new place; folders inside it move along. The library's other folders are not affected.",
      ] },
      { p: "Records whose archive was not found stay, and the next crawl marks them missing. *Adopt the letter case found on disk* helps after moving from Windows (which ignores letter case) to Linux (which does not). On a headless server the same is `stl-server libraries relocate <folder> <new folder> --apply` (`stl-server libraries list` shows the folders' names and ids)." },
      { h: "Folders inside folders" },
      { p: "A folder may sit inside another one — of the same library or of another, a sub-collection with its own pattern. An archive belongs to the **deepest** folder above it: adding an inner folder takes over the records below it, crawling the outer one skips the inner folder, and removing the inner one gives its records back." },
      { h: "Moving to another machine" },
      { steps: [
        "Copy the archives to the new machine, and run StlArchivist there.",
        "On the old machine, **Settings → Backups & transfer → Export library** downloads a package.",
        "On the new one, **Import library…** uploads it and lists its folders: give each its place there (one *Replace the path start* rule can do all), **Check again**, type `REPLACE` and import.",
      ] },
      { p: "Without the web client: restore a backup with `stl-server restore`, then **Move** each folder (it shows *root not found*)." },
      { tip: "Libraries came with version 2026.43.7. Opening an older library converts it once: each crawled folder becomes a library, archives outside every crawled folder get a library of their own, and a backup (`…_pre_libraries.7z`) is made first. The earlier desktop application cannot open the converted library." },
    ],
  },
  {
    id: "monitored-folders",
    group: "Collecting",
    title: "Monitored folders",
    summary: "Folders the server checks for new, changed or removed archives and crawls by itself.",
    blocks: [
      { p: "A monitored folder keeps itself up to date: drop new archives into it, replace or delete some, and the library follows without anyone starting a crawl." },
      { h: "Turning it on" },
      { p: "On the **Libraries** page, click **Monitor** on a library's folder (editors): it then reads *Monitored* and the folder shows a *monitored* badge; click it again to stop." },
      { h: "How it works" },
      { list: [
        "Every *Check monitored folders every* minutes (**Settings → Library**, default 30) the server lists the folder's archives and compares them with the library **by file size and modification date**. No archive is opened, so checking an unchanged folder is cheap, even on a NAS.",
        "Only when an archive was **added, changed or removed** does it queue an ordinary crawl of the folder, shown in **Jobs** as submitted by `monitor`. Nothing is queued when nothing changed, or while that folder's crawl or Update all is already waiting or running.",
        "The crawl uses the folder's saved path pattern and adds or updates records like any crawl.",
        "Archives that vanished are **marked missing** rather than deleted, so a mistake or a disconnected share does not lose your edits. An archive that turns up in another library is matched to its record by content, and one that comes back to its place clears the mark at the next check.",
        "**Settings → Maintenance → Remove missing archives** deletes the records of every missing archive when you are sure.",
      ] },
      { tip: "Changes are found at the next check, not instantly. That also works on network shares and in Docker, where file-change notifications often do not. Changes made while the server was off are found at the first check after it starts." },
    ],
  },
  {
    id: "path-patterns",
    group: "Collecting",
    title: "Path patterns",
    summary: "Describe how your folders are named so fields fill themselves.",
    blocks: [
      { p: "The pattern a folder was crawled with is kept: later crawls, monitoring and Rescan use it. A folder laid out differently can have its own, for the archives **directly in it**: its sub-folders keep theirs, or the library's when they have none. Right-click the folder in the filter pane's Path section and choose **Set pattern…** (*Save and crawl* crawls it at once; *Save and apply…* opens Mass edit on the archives that use it, with the pattern filled in and *replace* on, so the values it reads replace those an older pattern read once you have checked them; *Also set on the folders below* gives them the same pattern), or set it on the **Libraries** page: a folder's *Patterns of its folders…* lists every folder holding archives below it with the pattern it uses, and sets several ticked folders together. Folded, each library folder lists the patterns of its folders, each pattern once with the folders that use it (folded away: its arrow shows them, and this browser remembers which you left open); its pencil changes it for all of them. **Saved** offers your saved patterns, those of Sort files and the ones other folders use." },
      { p: "**File name check** (off by default: **Settings → Library → Warnings**): the last part of a folder's pattern also says how its files are named. With `{date} - {title}`, a model *model a* of 2025-11 is expected in `2025-11 - model a.zip`; any other name gives the [warning](warnings) *File name does not match the pattern*, and a model without a date *File name pattern needs: date*. *Set pattern…* shows how many archives would not fit before you save." },
      { p: "While you type a pattern, in a crawl dialog or on the Libraries page, a **sample** shows what it reads from a few archives directly in that folder, picked at random; **Other samples** shows others." },
      { p: "**Infer with AI** in a crawl dialog asks the [AI model](ai-tagger) for a pattern: it reads up to 40 archive paths below the folder (spread over its sub-folders) and the names already in the library (creators, sculptors, releases, collections) and writes a pattern into the field, saying how many of the sampled paths it reads. Check the sample before starting the crawl." },
      { p: "A path pattern tells crawls and Mass edit how to read fields from folder names, and tells Sort files how to build folders from fields. Each `{token}` matches one folder level (the last one the file name); `*` matches a level to ignore. Under every pattern field a row of buttons adds `/`, ` - `, `*` (when reading paths) and each token at the end of the pattern." },
      { table: { head: ["Token", "Aliases", "Field"], rows: [
        ["`{source}`", "`{type}`", "Type (shop or platform)"],
        ["`{creator}`", "`{author}`", "Creator"],
        ["`{title}`", "`{name}`", "Title"],
        ["`{date}`", "`{month}`", "Date (`YYYY-MM` or `YYYY`)"],
        ["`{sculptor}`", "", "Sculptor"],
        ["`{collection}`", "`{category}`", "Collection"],
        ["`{subcollection}`", "`{subcategory}`", "Subcollection"],
        ["`{release}`", "", "Release"],
        ["`{sequence}`", "", "Position in a series"],
        ["`{url}`", "", "URL"],
        ["`*`", "", "A level to ignore"],
      ] } },
      { h: "Examples" },
      { list: [
        "`ArtistName/2024-01 Some Release/model_name.zip` → `{sculptor}/{release}/{title}`.",
        "`Patreon/Studio/2023-05/Dragon.zip` → `{source}/{creator}/{date}/{title}`.",
        "`Fantasy/whatever/Knight.7z` → `{collection}/*/{title}`.",
      ] },
      { p: "In Sort files, `{token:n}` keeps the first n characters: `{creator:1}/{creator}/{title}` puts creator *Sanix* under `S/Sanix/`." },
      { tip: "Type a pattern in **Mass edit → Path pattern** to see what it reads from the selected models' paths before saving anything." },
    ],
  },
  {
    id: "warnings",
    group: "Collecting",
    title: "Scales, presupports and warnings",
    summary: "What crawls detect in an archive and how to tune it.",
    blocks: [
      { h: "Scales" },
      { p: "Scales such as `28mm`, `32mm` or `1/35` are read from the archive's name, its folders and its file names. A model can have several; they are a filter and a column." },
      { h: "Presupports" },
      { p: "Presupported models are recognised from Lychee and Chitubox project files and from the names of files and folders: *supported* and *sup* in their many spellings (`Pre-supported_arm.stl`, `arm_Sup.stl`, a folder *Suported*), unless they say the opposite (*unsupported*, *no supports*, *supportless*), and the presupport patterns (**Settings → Library → Warnings**). Patterns are regular expressions, matched ignoring case; a saved pattern that is not valid is reported in the crawl log, and that crawl skips the presupport warning. A pattern too complex for a file name is skipped for that name only; the log says which pattern gave up, and how often." },
      { p: "**A file wrongly taken for presupported**: right-click it in the details pane's **Files** tab → **Not presupported (false positive)** (editors); on a folder, it marks all such files in it. The warning and the model's presupports follow at once, and crawls, rescans and the maintenance checks keep to the mark, which also travels in the `METADATA.7z` sidecar. The same menu takes it away (**Detect as presupported again**)." },
      { p: "**Files whose names do not tell**: select the models, then **Actions → Check for supports**. A job unpacks their `.stl` files and looks for the many thin pillars that supports are; files that have them count as presupported from then on (*supports found* in the **Files** tab), until the file changes. The job's log also names the files called supported in which none were seen; those stay as they are, for you to judge. It reads whole archives, so it takes minutes for many models, and is never part of a crawl. The size is taken to be in millimetres." },
      { h: "Warnings" },
      { table: { head: ["Warning", "Raised when"], rows: [
        ["Presupported STL", "An STL looks presupported (by the patterns)"],
        ["No images", "The archive has no preview image, and none was found beside it in its folder"],
        ["Nested archive", "The archive contains another archive"],
        ["No printable files", "No printable model file inside (STL, OBJ, 3MF, Lychee, CHITUBOX or `.ags`; sliced files such as G-code do not count)"],
        ["File name does not match the pattern", "Off by default. The archive's name is not the one its folder's [path pattern](path-patterns) gives for the model's data; the Files tab shows the name expected. Letter case, characters that file names cannot have, the `_1` Sort files adds to a taken name and the `.part1` of a multi-part archive do not count. Patterns whose last part has no field, or has a `*`, are not checked. [Rename to match pattern…](archives) renames the files"],
        ["File name pattern needs: …", "Off by default, with the one above. The name cannot be built: the model has no value in these fields"],
        ["Low compression", "Off by default. The archive's size is at least the threshold (default 0.95) times the size of its files unpacked; set when crawling and by Rescan, and listed under Warnings in the filters"],
      ] } },
      { p: "**Archive without images** is not raised, and goes, when the model has an image of its own: one beside the archive, a view added from the model viewer, or an image dropped on the details pane." },
      { p: "Which warnings are raised is set in **Settings → Library → Warnings**. In the details pane, the **Files** tab (marked ⚠ when the model has warnings) names each warning and why it is raised (for one raised by files: how many, how large together and their share of the archive, so you can see how much the presupported files take), and highlights the files behind it, and the folders holding them, in the archive's tree. After changing the settings, **Settings → Maintenance → Check images warning / Check presupport warning** fixes those warnings quickly without a full rescan. The file name warnings follow by themselves when a model, its file or the folder's pattern changes, and when the check is turned on or off." },
    ],
  },

  // ── Browsing and editing ─────────────────────────────────────────────────
  {
    id: "browsing",
    group: "Browsing and editing",
    title: "Browsing and filtering",
    summary: "Search, faceted filters, the table and grid, and the details pane.",
    blocks: [
      { p: "**Library** has the filter pane on the left, the models in the middle and the selected model's details on the right." },
      { p: "The address keeps the search, the filters, the sort and the open model: a reload keeps them, and it can be bookmarked or sent to someone with access to the library. **Back** closes an open model. **Copy link** (right-click a model) copies a link to that model alone." },
      { h: "Search and filters" },
      { list: [
        "**Search** matches titles, creators, sculptors, collections, paths and tags. The **options** button (sliders) inside the box chooses the fields (also source, subcollection, category, release, description and URL) and turns on **fuzzy** matching: every word must appear somewhere in the chosen fields, accents and case are ignored, and words of four letters or more may have a typo (two from seven letters), so *drgon alce* finds Alice's Red Dragon. The choice is kept in this browser.",
        "**Search by field:** name a field and combine terms with **AND**, **OR** and **NOT** (in capitals) and parentheses: `title=\"batman\" OR creator=\"loot studios\"`, `dragon NOT tags=bust`. The fields are those of the options (title, creator, source, sculptor, collection, subcollection, category, release, path, tags, description, url); a value is one word or quoted, and is found inside the field (fuzzily when fuzzy is on). Terms side by side must all match, but plain words side by side are still one phrase (*dark knight*); a term without a field searches the chosen fields. Text without a field or an operator, and text that does not form a query (an unclosed parenthesis, say), is searched exactly as typed, quotes and parentheses included (*12\" bust*).",
        "**Filter pane** — one section per field. Click a value to cycle it: **+** (green) only models with it, **−** (red) hide them, a third click clears it. Several values combine. Hiding a value keeps the models with no value there: hiding one warning still shows the models without warnings, and to find those choose *None* at the top of the open section. Creators and types match exactly as listed, so `Alice` and `ALICE` are separate rows; **Merge similar…** in [Settings → Tags & names](editing) joins them.",
        "Long lists (**Creators**, **Tags**, **Sculptor**, **Collection** and **Release**, above 15 values) are grouped by first letter, ignoring accents and leading punctuation: all digits are one group, **0-9**, and names with neither letters nor digits are under **#**. Click a letter to open it. Its number adds up its values' counts. A letter holding a filtered value starts open, and the section's search box opens every letter that matches.",
        "Values with children — folders in **Path**, years in **Date**, collections with subcollections — open or close on a click; **double-click** them, or click their mark (a faint funnel until set), to filter.",
        "An open section starts with **Any / Has a value / None** — for example models without tags. A section with an active filter has its title in the accent colour.",
        "**Chips** above the table list the active filters and the search (blue: shown, red *not …*: hidden, grey: *has a value / none* and the search). The × removes one, a click on its text opens its section, **Clear all** removes them all.",
        "Counts beside values show how many models each would match together with the other active filters. Long sections have their own search box. **Clear** removes every filter.",
      ] },
      { h: "Table and grid" },
      { list: [
        "Click a header to sort (ascending, descending, off); drag a header's edge to resize.",
        "**Warning importance** is a column that appears after the title while the **Warnings** filter asks for a warning. It says how much data that warning is about, to find the archives most worth fixing: the size of the presupported files or of the nested archives, unpacked, and for the other warnings the size of the whole archive. Click its header twice for the largest first. Empty: no file in the stored list raises the warning any more, or the list was never read (**Rescan** reads it).",
        "The **Image** column (first, on by default; **Columns** hides it) shows each model's first picture, larger while pointed at. A **⚠** before a title marks a model with warnings; point at it to read them. A shadow at the right edge says more columns are there; the scrollbar below reaches them.",
        "**Columns** (the icon at the right end of the table header) chooses the columns (saved with your account); *More columns* adds Warning, Sequence, Images, Compression, To print, Missing, Added, Updated, URL, Description, Folder and Archive hash. To move a column, point at its header: drag the grip (⋮⋮) left of its name and drop it on the header of the column whose place it should take (outlined while you are over it); the order is saved with your account, and **Reset column order** in the menu restores the default. **Paths relative to their library** shows each path below its library folder (the full path in its tooltip). Web addresses in the URL column are links.",
        "The **table / images** icons switch to a thumbnail grid of the same models. Its toolbar sizes the images, sorts them (the table's sort; the arrow flips the direction) and picks what shows below each title (creator, file name, path, file size, date, added). Double-click an image to see the model's images at full size. Images select as table rows do: **Ctrl**-click adds or removes one, **Shift**-click selects a range, **Ctrl+A** selects all; the open model is outlined, the other selected ones tinted, and the right-click menu acts on the selection.",
        "Click selects; **Ctrl**-click or a row's checkbox adds or removes; **Shift**-click selects a range; the header's checkbox (or **Ctrl+A**) selects all. **✕** beside the count (or **Esc**) clears the selection, and the [keys](keyboard) move and extend it. The selection drives **Mass edit** and **Actions** (AI tagger, Clear warnings, the archive files, Remove from library).",
        "**Right-click** a row or image for the same actions on the selection (the row joins it unless it is part of it), plus **Edit…** and, for one model, its archive: Download, Open folder / in MeshPeek / in packer (desktop app), Copy path and Copy link. Viewers get the archive's part.",
      ] },
      { h: "Details pane" },
      { list: [
        "With nothing selected the pane folds to a strip; with several models it sums them up (how many, their pictures, warnings, creators and size) with **Mass edit** and **Actions**, and *Show the last clicked model*.",
        "With one model: its title, then one row of actions, then three tabs: **Images** (it opens on it), **Details** and **Files**. The last tab chosen stays chosen. Drag the pane's left edge to resize, and the edge above the tabs up or down to give either part more room (double-click resets). On a screen narrower than 1300 pixels the side panes start narrower.",
        "**Small screens** (narrower than 900 pixels): the table fills the page; **Filters** in its toolbar slides the filter pane out, clicking a model opens its details full-screen (× or Esc closes them), and the pages are in one menu at the top (Alt+4).",
        "A model with warnings shows them in an orange box above the tabs; *Show the files concerned* opens **Files**.",
        "The actions: **View model**, **Download** the archive, **Open** (desktop app: in MeshPeek, in the archive program, its folder in the file manager) and the copy button for the archive's path. Paths are translated with the server's `path_map` so they make sense on your computer.",
        "**Details**: every field with a value (creator, type, sculptor, collection, category, release, date, scales, size (with the archive's size as a share of its files unpacked), file and STL counts, presupports, when it was added), then tags, the description and the source link, and the path.",
        "**Images**: the model's images, an image's ✕ removes it (editors), and images dropped on the drop zone are added. Above the other tabs, the first image shows as the cover.",
        "**Files** names the model's warnings and why each is raised, then shows the archive's folders and files as a tree, with each file's size; files behind one of the model's warnings stand out, and pointing at one says which (from the archive's catalog, stored when a crawl or Rescan reads the archive, nothing unpacked; **Settings → Maintenance → Read missing file lists** reads those without one). The cube beside a model file opens it in the model viewer.",
        "**Removing files from an archive** (administrators, once *Allow administrators to remove files from inside archives* is on in **Settings → Archive files**): in **Files**, tick files, or a folder for all its files, then **Remove…**; a dialog lists them first. **Select the … presupported STL files**, under the *Models with presupported stl* warning, ticks all of those at once. In the dialog, *Check that presupported files really have supports* looks at the shape of the presupported `.stl` files first and keeps those where no supports are seen. Right-click a thumbnail (in **Images**, or the cover) → **Mark its file for removal** ticks the file it was made from, which the menu names, and opens **Files** on it; nothing is removed until you confirm. Marked thumbnails have a red outline; images added by hand, lying beside the archive or drawn from a model file have no file to mark. A job writes the archive anew without them, checks it and puts it in the old one's place. The whole archive as it was always goes to the trash folder, which must be set; empty it yourself when you no longer need them. Images made from the files are removed too; your edits stay. Solid `.7z` archives are compressed again (minutes for a large one); solid, locked and encrypted `.rar` archives are refused.",
        "**View model** shows the archive's 3D models (STL, OBJ, PLY, 3MF, Lychee `.lys`, CHITUBOX `.chitubox`, `.ctp` and `.ctb`, `.ags` support projects) with MeshPeek's renderer. The files are a folder tree on the left: click a file to show it alone, tick files or folders (or **Ctrl**-click) to show several together, **↑**/**↓** step through them (in the tree, **Enter** shows the focused file and **Space** adds or takes it away). Files taken out of the view are kept for a while, so showing them again is instant. Right-click a file or folder for its colour, material (Matte, Plastic, Glossy, Metal), wireframe, **Centre on it**, **Information** and **Open in MeshPeek**. The ⓘ beside a shown file (or in the toolbar, for the current file) shows its information as MeshPeek does: path, triangles, support triangles, size in X, Y and Z, and what the file says about itself (format, file size, slicer, printer, layers…). **Spread out** (toolbar) puts the shown files side by side on the build plane instead of on top of each other. Editors can click the camera button (**Add this view to the model's images**) to make the shown models, as drawn and cropped to them, one of the model's images (at the library's *Model viewer captures* size).",
        "In the view: left drag orbits, middle or **Shift** drag pans, the wheel or right drag zooms, **F** frames everything, **W** switches the wireframe, **0**–**6** are the standard views; click a face of the view cube (top right) to look from that side, or drag the cube to turn the view. The buttons top left switch the wireframe, *Colour each model*, *File colours* (the colours files bring: per-triangle colours in binary STLs from VisCAM, SolidView or Magics, PLY vertex and face colours, ZBrush polypaint in OBJ, 3MF colours; off shows the model colour) and the build plate. Lychee and CHITUBOX scenes show their supports and build plate.",
        "**Open → In MeshPeek** (desktop app, when the MeshPeek viewer is installed and the archive is reachable from your computer) opens the archive, or the file shown in the viewer, in MeshPeek. MeshPeek is looked for on the `PATH` and in Program Files; **Settings → Account → MeshPeek on this computer** chooses the program instead.",
        "**Open → In the archive program** (desktop app, when the archive is reachable from your computer) opens the archive in an archive program. PeaZip, else 7-Zip, is looked for on the `PATH` and in Program Files; **Settings → Account → Archive program on this computer** chooses another one (WinRAR, Bandizip, …).",
        "Click an image for the full-resolution original read from the archive; **←**/**→** step through the images.",
      ] },
      { h: "Folders and Statistics" },
      { p: "**Folders** shows the folders holding catalogued archives as a tree (the box above filters it; folders without archives of their own are dimmed); click one to see its archives as thumbnails (**Include subfolders** adds those below; the slider above them changes their size). **Statistics** shows totals, the most frequent values per field and the distribution of any column; a total in blue opens the Library on its models (*With warnings 17*: those 17 models)." },
    ],
  },
  {
    id: "editing",
    group: "Browsing and editing",
    title: "Editing models",
    summary: "In-place edits, the model editor, mass edit and lookups.",
    blocks: [
      { p: "Editing needs the **editor** role. Edits reach everyone's open pages at once, and update the folder's [sidecar](sidecars) shortly after when sidecars are on." },
      { list: [
        "**In the table** — double-click a cell, type, **Enter** saves, **Esc** cancels. Tags and scales are comma-separated. As you type, the values already in the library that match are listed: **↑**/**↓** choose one and **Enter** (or a click) takes it — in a single-value cell that also saves it; in tags and scales it completes the item after the last comma.",
        "**Model editor** — **Edit** in the details pane: every field, with suggestions from the library.",
        "**From web page…** (in the model editor) — paste the address of the model's page (Cults3D, CGTrader, Gambody, MyMiniFactory, Printables, or any page with OpenGraph or schema.org data) and **Read**: tick the fields and pictures to take. **Apply** fills the fields into the editor for review and adds the pictures at once. For a site that refuses the server, paste the page's source (**Ctrl+U** in the browser, copy all) into **Page source**.",
        "**Images** — drop image files on the details pane to add them; the × on an image removes it.",
        "**Printing** — in the details pane rate a model (1 to 5 stars), put it in the **print queue** or take it out, and record a print (**Printed**: counted, dated, out of the queue); the menus, Mass edit and the keys **P**, **Shift+P**, **1**–**5** and **0** do it for the selection. The **Printing** and **Rating** filter sections find them. They stay in the database (not in sidecars).",
        "**Remove from library** — removes the selected records and their images from the catalogue; the archive files stay, and a crawl brings them back (as new records). The removed records are kept 30 days: **Restore** in the notice that follows, or in **Settings → Maintenance → Removed records**, puts them back with their fields, tags and images. A record whose archive a crawl has added again meanwhile is not restored (it stays in the list).",
      ] },
      { h: "Mass edit" },
      { p: "Select several models, then **Mass edit** (drag its left edge to make it wider or narrower; double-click the edge for the usual width). **Apply** and **Cancel** stay at the bottom while you scroll:" },
      { list: [
        "**Read values from the paths, or ask the AI** (below the fields; its arrow folds it) holds **Path pattern** and **AI fill**. The path pattern takes values from each model's folders; it starts with the pattern of the models' folder when they share one. As you type, the values it finds in the first five paths show below it; **Show all parsed values** shows them for every selected model. The **?** button lists the tokens, and **Saved** keeps patterns for your account (apart from Sort files' patterns). In the sample, a value that replaces one the model has is **highlighted**; with *replace* off it is struck out instead (the model keeps its value).",
        "**Fields** sets values for all of them; **Clear** empties a field. With *replace* on (the default), values replace existing ones; off, they only fill empty fields. Scales and tags are added. The fields list the values already in the library that match what you type (**↑**/**↓** and **Enter** take one).",
        "**Find & replace** changes text in the chosen fields (case-sensitive or regular expression if you want); **Trim** removes stray spaces.",
      ] },
      { h: "Tags & names" },
      { p: "**Settings → Tags & names** (the former Lookups page) manages tags, categories, collections, subcollections, scales, sculptors and releases: rename, delete (it says how many models lose the value first), merge two entries, **Delete N selected** (tick rows, or the header's box for every row shown) and **Delete … unused** (every value of the tab that no model uses). The **Creators** tab renames, merges and clears creators and edits their profile (links to Patreon, ArtStation, Gumroad, MyMiniFactory)." },
      { p: "**Merge similar…**, on every tab, finds near-duplicates: *Similar spelling* (up to so many letters apart, ignoring case), *Sounds alike*, or *Shared words* (the same words in another order, or one name inside another). Each pair shows how many models use its names; click the one to keep and the list updates, so you can go through them one by one." },
    ],
  },
  {
    id: "archives",
    group: "Browsing and editing",
    title: "Working with archive files",
    summary: "Rescan, regenerate thumbnails, sort files into folders, rename and delete files.",
    blocks: [
      { p: "Select models, then open **Actions** above the table (or right-click them); the *Archive files* part runs as [jobs](jobs)." },
      { list: [
        "**Rescan** re-reads the archives (metadata, file list, presupports, warnings, scales) and fills empty fields from the folder's [path pattern](path-patterns) — after replacing an archive's contents in place. Right-clicking a row or image offers the same actions: for the selection when the row is part of it, else for that model.",
        "Right-click a folder in the filter pane's **Path** section to **crawl** it (new and changed archives) or **rescan** it (every archive read again) as a part of its library: it uses the folder's [path pattern](path-patterns) (the library's, unless it has its own), and is not added to *Libraries* as a folder of its own. **Set pattern…** gives it a pattern of its own.",
        "**Check for supports** unpacks the models' `.stl` files and finds those with print supports [by their shape](warnings), whatever their names.",
        "**Generate thumbnails** replaces the models' images with new ones from their archives, up to *Thumbnails per archive*.",
        "**Sort files…** moves the archives into a folder tree built from a [pattern](path-patterns) under a target folder (*Browse…* can make a new folder there with **New folder**). When every archive of a folder goes to one folder, the folder's other files (pictures, links, `info.json`) go with them (*FILE* in the preview); subfolders stay, and a folder left empty is removed. The **?** beside the pattern lists the tokens (click one to add it), and **Saved** keeps patterns with your account to pick again later. **Missing fields** chooses what a field without a value becomes: *unknown*, nothing, or a text of yours. Left empty, a folder level is left out and an empty file name keeps the archive's name; separators you typed in the pattern stay (`{date} - {title}` gives `- Dragon`). A folder the archives go to that has a [path pattern](path-patterns) of its own names its files by that pattern's last part, whatever you typed (the preview says so); the other folders keep the pattern you typed, so later crawls and the file name check use it. Only its file name part is kept when crawls would read other values from the folders (`{creator:1}`, a *Missing fields* text). Choosing a target folder starts from the pattern used there. The dialog opens on the target folder, pattern and *Missing fields* of your last preview in this browser. **Preview** shows every move first (*COLLISION*: a file of that name exists, or another move goes there, and a numbered name is used; *MISS*: the archive is not on disk). **Move** moves all or none: if one move fails, the others are put back. Drag the dialog's bottom-right corner to make it larger. Shown only with *Allow Sort files and Rename to match pattern* on in the settings.",
        "**Rename to match pattern…** gives the archives the names their folders' [path patterns](path-patterns) build from the models' data (the folder's own pattern, else the library folder's), each archive staying in its folder: the fix for the warning *File name does not match the pattern*. The preview lists the new names, and why an archive cannot be renamed: its model lacks a field the name needs, its folder has no pattern that names files, or it is one part of a multi-part archive (`.part1.rar`). Names that fit already are left alone, and a number is added to a name that is taken. All files are renamed, or none. Shown with the same setting as Sort files.",
        "**Remove presupported files…** (administrators, once *Allow administrators to remove files from inside archives* is on in **Settings → Archive files**) takes the presupported `.stl` files out of all the selected archives in one job. Filter by the warning *Models with presupported stl* to find them. A dialog lists each archive with the files that would go: untick what should stay, and click the cube to look at a file, or the archive's first model, in the model viewer. Archives in which every model file is presupported (*nothing else to print*) are not ticked at first. The whole archives as they were go to the trash folder. An archive that cannot be changed stays as it is; the job's log ends with those that failed.",
        "**Delete files…** deletes the archive files and their records. With a trash folder set, files go there with a small `.json` note for recovery. Shown only with *Allow file delete* on in the settings.",
      ] },
      { warn: "Sort files, Rename to match pattern and Delete files change your disk. Preview first, and keep backups of archives you cannot download again." },
    ],
  },

  // ── Tools ────────────────────────────────────────────────────────────────
  {
    id: "duplicates",
    group: "Tools",
    title: "Duplicates and Find by Image",
    summary: "Spot the same model under different names, files or renders.",
    blocks: [
      { h: "Find by Image" },
      { p: "Drop a picture (or click to choose one). **Perceptual hash** finds near-identical images; the slider allows more differing bits. **AI embedding** (when [embeddings](embeddings) are available) finds the same model in other renders, angles and colours; the slider sets the minimum similarity. Results update as you move the slider." },
      { h: "Duplicates" },
      { p: "Three searches, each run as a job; the newest result shows again when you come back:" },
      { list: [
        "**STL files** — archive pairs sharing at least the chosen share of their files (same name and size). A file found in more than 200 archives (a stock base or support plate) is not counted as shared.",
        "**Images** — archive pairs with matching images, by perceptual hash or AI embedding. *Skip images in more than N models* ignores banners and logos that appear everywhere.",
        "**Metadata** — models with equal (*Exact*), almost equal (*Levenshtein*, up to N edits) or similar-sounding (*Soundex*) values in the chosen columns.",
      ] },
      { p: "**Compare** opens two models side by side. Filter the results with the box above them." },
      { p: "The bin before an archive deletes its file (editors, once *Allow Delete files* is on in **Settings → Archive files**): after you confirm, a **Delete files** job moves it to the trash folder (or deletes it, without one) and removes the model. The list marks it *Deleted*, or shows why it could not be." },
    ],
  },

  // ── AI ───────────────────────────────────────────────────────────────────
  {
    id: "ai-tagger",
    group: "AI",
    title: "AI tagger",
    summary: "A vision model suggests tags and fields from the images and names.",
    blocks: [
      { p: "The AI tagger uses a vision model (a local Qwen3-VL or Qwen2.5-VL through llama.cpp, an OpenRouter model, or any OpenAI-compatible endpoint such as Gemini's) to look at a model's thumbnails, archive path, file names and catalogued metadata, and suggests tags, title, creator, sculptor, scale, source, year and description; with **Collection and subcollection** ticked, also the collection and subcollection." },
      { h: "Using it" },
      { list: [
        "Select models, then **Actions → AI tagger…** (or right-click them). If the model is not available the drawer says what is missing.",
        "**Review one by one** — **Suggest** asks about the current model (the first request also loads the model, which takes a while). Edit the tags and fields, then **Save & next** (which asks about the next model at once) or **Skip**.",
        "**Process all** — tags every selected model in one job and saves the results.",
        "**AI data** in the model editor (*Edit*) asks about that one model for every field it can infer — title, creator, type, date, sculptor, release, collection, subcollection, category, scales, description, tags — reusing the names already in the library (creators, sculptors, collections…). It fills only empty fields and adds new scales and tags; review them and **Save**. Scales are only taken when written in the path or file names.",
        "**AI fill** in **Mass edit** does the same for every selected model in one job and saves the answers (filled fields replaced too, unless *Replace filled fields* is off; new tags added). **Infer with AI** under its path pattern proposes a pattern from the selected models' paths.",
        "**Actions → AI metadata check…** asks the model to check the selected models' catalogued fields against their paths, file names and the library's names: implausible or contradicted scales, misspelled names, titles that do not match, values in the wrong field, impossible years. It lists each problem with the current and the suggested value; tick the suggestions to take and **Apply selected** (one save per model), or open a model with **Edit**. Nothing changes until you apply.",
        "Options: **Max tags**; **Ignore catalogued metadata** (images and names only); **Collection and subcollection** (also ask for them, judged from the tags just read from the images, the catalogued metadata and the path, reusing the library's collection names; a subcollection is saved only within the suggested collection); **Overwrite filled fields** (by default only empty fields are filled; tags are always added).",
      ] },
      { h: "Where it runs" },
      { list: [
        "On the server, when an administrator installed the runtime and the model (**Settings → Components**). The server starts the model on first use and stops it after ten idle minutes. The CUDA runtime uses an NVIDIA GPU.",
        "Or on a [compute worker](compute-workers): a desktop app on a computer with a GPU.",
        "Or on **OpenRouter** or an **OpenAI-compatible endpoint** (*Settings → Library → AI tagger*): an administrator sets the model and the API key (for the endpoint also its address: empty means Google's, with `gemini-flash-lite-latest`). The thumbnails and prompts are sent there.",
      ] },
      { p: "*Settings → Library → AI tagger → Temperature* sets how literal suggestions are (lower is more literal; default 0.2). **Models asked about at once** (default 1, at most 8) makes **Process all**, **AI fill** and the metadata check faster: they ask about that many models at the same time. With a hosted model more questions at once reach a limit of requests per minute sooner, which ends the job; the local model needs about 1 GB more graphics memory for each, and with several compute workers each takes its share. Models asked about at the same time do not yet see the new names (creators, collections…) that the others' answers add." },
      { tip: "Qwen3-VL is Apache-2.0; Qwen2.5-VL's licence (Qwen Research License) limits commercial use and must be accepted when downloading it." },
    ],
  },
  {
    id: "embeddings",
    group: "AI",
    title: "AI image embeddings (CLIP)",
    summary: "Vectors that let Find by Image and Duplicates match models by what they look like.",
    blocks: [
      { p: "An embedding is a vector describing what an image shows. Two renders of the same model in other colours or angles get similar vectors, so **Find by Image** and **Duplicates → Images** can find them where a perceptual hash would not." },
      { h: "Setting it up" },
      { steps: [
        "An administrator downloads **ONNX Runtime** and the **CLIP image encoder** in **Settings → Components** (or a [compute worker](compute-workers) provides them).",
        "**Settings → Maintenance → Compute missing embeddings** computes the vectors of all thumbnails.",
        "Optionally turn on *Compute embeddings during crawls* in **Settings → Library**, so new archives get theirs at once.",
      ] },
      { h: "GPU acceleration" },
      { list: [
        "ONNX Runtime comes in variants: **CPU**, **GPU (DirectML)** on Windows (any DirectX 12 GPU) and **NVIDIA GPU (CUDA)** on Linux (CUDA 12 and cuDNN 9 must be installed). The components card preselects what fits the GPUs it finds.",
        "The encoder runs on the GPU when the installed build supports it, and falls back to the CPU otherwise. The components card shows where it runs (*CLIP encoder runs on DirectML*).",
        "On Linux the server detects the GPU vendor and tries the matching provider: CUDA for NVIDIA, MIGraphX or ROCm for AMD, OpenVINO for Intel (the last two need a vendor build of ONNX Runtime).",
        "GPU and CPU give the same vectors, so switching never makes old embeddings incomparable. A GPU is several times faster (an RTX 3070: about 2 ms per image instead of 18).",
      ] },
      { tip: "Changing the ONNX Runtime variant needs a server restart if it was already loaded." },
    ],
  },
  {
    id: "compute-workers",
    group: "AI",
    title: "Compute workers",
    summary: "Let a computer with a GPU do the AI work of a small server.",
    blocks: [
      { p: "A server on a small machine (a NAS, a mini PC) can hand CLIP embeddings and the AI tagger to a computer that has a GPU. Jobs, progress, reviews and the database stay on the server; only images and prompts travel to the worker, and vectors and replies come back." },
      { h: "Making this computer a worker" },
      { steps: [
        "On the computer with the GPU, open the server in the **desktop app** and go to **Settings → Workers**.",
        "Under **This computer**, choose where the models go with **Change folder…** (or keep the default), tick the components (ONNX Runtime with DirectML, the CLIP encoder, the AI runtime with CUDA, the AI model) and **Download**. Progress shows below the list.",
        "Turn on **Use this computer for AI**.",
      ] },
      { p: "The worker connects to the server by itself (outgoing, so it works behind a router and through a reverse proxy), starts again whenever the app connects to that server, and stops when the app closes. It pauses while components are installed." },
      { h: "On the server" },
      { list: [
        "The card lists the connected workers, what each does (*CLIP on DirectML · AI tagger*) and how many requests it answered.",
        "A connected worker is always preferred. Without one, a server with `\"compute\": \"local\"` (default) uses its own components; with `\"compute\": \"workers\"` (or `STL_COMPUTE=workers`) it never runs the models: jobs **wait** for a worker, crawls skip embeddings, and Find by Image asks for a worker.",
        "A worker's CLIP encoder is used only when it is the same model as the library's, so all vectors stay comparable.",
      ] },
      { tip: "The worker uses a session of the user who turned it on (an editor). Turning the switch off, or disabling that user, ends it." },
    ],
  },

  // ── Maintenance ──────────────────────────────────────────────────────────
  {
    id: "maintenance",
    group: "Maintenance",
    title: "Maintenance",
    summary: "Checking and repairing the library (Settings → Maintenance).",
    blocks: [
      { p: "Maintenance lives in **Settings**: the **Maintenance** tab checks and repairs records, warnings, image hashes and embeddings; **Sidecars**, **Backups** (administrators) and **Workers** have tabs of their own." },
      { h: "Records" },
      { list: [
        "**Verify archives** checks that every archive is still on disk and unchanged in size, and lists the problems (*Missing*, *Flagged Missing*, *Modified*).",
        "**Re-read links and info.json** opens every archive for its `.url` link and `info.json` again (and looks beside it and in the folder above, as a crawl does), without a rescan. URL, title, creator, type, description and release fill empty fields, or replace the stored ones with *Replace stored values*; tags are added.",
        "**Find duplicate entries** lists records that catalogue the same archive twice.",
        "On that list: **Find moved in DB** looks for each missing record's archive among the other records; **Merge moved** moves its metadata there. **Search in folder…** looks for missing archives in a folder you pick and points the records at them; it skips those that have a record of their own, which *Find moved in DB* finds. **Remove selected** / **Remove all missing** delete records. Actions apply to ticked rows, or to all when none is ticked.",
        "**Remove missing archives** deletes the records of every archive marked missing — for example those [monitored folders](monitored-folders) marked. Files are not touched.",
        "**Removed records** lists what Remove from library and Remove missing archives took out in the last 30 days (when, by whom, which): **Restore** puts the records back with their fields, tags and images; **Delete** forgets them.",
        "**Prune images** keeps at most N images per model; **Render missing previews** draws a picture of each model without images from its largest model file (STL, OBJ, 3MF…), on the server; **Remove PDF images** deletes the thumbnails crawls made of PDFs, then checks the images warning again; **Compact database** (administrators) reclaims space after large deletions: the database and the thumbnail store are rewritten without their free pages, and thumbnails no image uses any more are dropped (thumbnails wait while the store is rewritten; each file needs room for a copy on its drive).",
      ] },
      { h: "Warnings, hashes and embeddings" },
      { list: [
        "**Check images warning** / **Check presupport warning** re-read every archive's file list and fix just that [warning](warnings), much faster than a rescan.",
        "**Compute missing (or all) image hashes** for perceptual-hash duplicates; **Compute missing embeddings** for [AI similarity](embeddings).",
      ] },
      { h: "Other cards" },
      { list: [
        "**Metadata sidecars** (the **Sidecars** tab: whether sidecars are written, with or without thumbnails, and their jobs) — see [sidecars](sidecars).",
        "**Compute workers** — see [compute workers](compute-workers).",
        "Downloads of components are in **Settings → Components** — see [components](components).",
        "**Backups** (administrators) — see [backups](backups).",
        "**Delete all records** (administrators) — empties the library after you type `DELETE`. Archive files are not touched. Back up first.",
      ] },
      { p: "Under a running job's progress bar you see how many items are done and, after a few seconds, the time left. The log of the job you started last shows at the bottom." },
    ],
  },
  {
    id: "sidecars",
    group: "Maintenance",
    title: "Metadata sidecars",
    summary: "A METADATA.7z per folder that carries your edits with the archives.",
    blocks: [
      { p: "With sidecars on (**Settings → Sidecars → Metadata sidecars**), the server keeps a `METADATA.7z` in every archive folder with the records of its archives (and their thumbnails, if chosen). Copy the folder to another disk or computer and a new library restores titles, tags and edits when it crawls it — without reading the archives again." },
      { list: [
        "Edits update the folder's sidecar shortly afterwards.",
        "**Generate sidecars** writes them in every folder now.",
        "**Clean sidecars** rewrites ones listing other archives than the folder's records, deletes ones whose archives are all gone, and removes leftover `.tmp` files.",
        "**Remove all sidecars** deletes them.",
      ] },
      { tip: "Sidecars need write access to the archive folders. Mount archives read-only if you do not want them." },
    ],
  },
  {
    id: "jobs",
    group: "Maintenance",
    title: "Jobs",
    summary: "Background work: the queue, progress, logs, pausing and stopping.",
    blocks: [
      { p: "Crawls, rescans, maintenance, duplicate searches, the AI tagger's batches and downloads run on the server as **jobs**. You can leave the page, close the browser or keep working." },
      { list: [
        "Up to **three jobs run at once** when they touch different archives: removing files from an archive or a rescan of some models does not wait for the crawl of another folder. Jobs on the same archives, crawls of one drive or network share, and AI jobs take turns. Jobs on the whole library (backups, compacting, sorting and renaming files, sidecars, clean-ups) run alone, and those queued after one wait for it. Every open page sees their progress live.",
        "**Jobs** lists them with who started them (`monitor` for [monitored folders](monitored-folders)); click one for its log.",
        "The **pause** button holds a job at its next safe point until you press **continue**; a paused job that has not started yet lets the jobs behind it go first.",
        "The **stop** button stops a job at its next safe point, keeping the work already done.",
        "Progress shows items done out of the total and, after a few seconds, an estimate of the time left.",
        "**Clear finished** removes done, failed and stopped jobs from the list, with their logs. Jobs holding results that other pages show (duplicate searches, record lists, AI suggestions) stay.",
      ] },
    ],
  },

  // ── Administration ───────────────────────────────────────────────────────
  {
    id: "roles",
    group: "Administration",
    title: "Users and roles",
    summary: "Who can do what.",
    blocks: [
      { table: { head: ["", "Viewer", "Editor", "Administrator"], rows: [
        ["Browse, search, filter, download (unless an administrator turned it off)", "✓", "✓", "✓"],
        ["Edit models, mass edit, lookups, AI tagger", "", "✓", "✓"],
        ["Crawl, monitor folders, maintenance jobs", "", "✓", "✓"],
        ["Folders inside the allowed roots", "", "✓", "✓"],
        ["Any folder on the server", "", "", "✓"],
        ["Use this computer for AI (compute worker)", "", "✓", "✓"],
        ["Library settings, users, components, backups, compacting, deleting all", "", "", "✓"],
      ] } },
      { p: "Administrators manage accounts on **Settings → Users**: add users with a role, change roles, set a new password, disable or delete accounts. Everyone changes their own password from the menu under their name." },
      { p: "Two switches on **Settings → Users** say what a viewer or editor may do. **Edit** is the role: without it the user is a viewer, who changes nothing and starts no jobs. Without **Download** the user has no **Download** or **Open** actions and the server refuses them the archives; pictures, file lists and the model viewer still work. The viewer has to send a model's shape to the browser, so this keeps people from taking the files, not from copying what they can see." },
      { h: "Showing a user only part of the library" },
      { p: "An administrator can limit a viewer or editor to the models a filter finds: on the **Library** page set the filters, the search or the folder, then choose **Views → Limit a user to these models…**. The user sees only those models and what belongs to them (files, pictures, tags, creators, folders, counts); the rest is as if it did not exist. An editor can still edit the models they see. Limited users start no jobs, remove nothing, and have no Libraries, Jobs and Duplicates pages." },
      { list: [
        "The filter is kept, not the list: a model tagged or added later appears or disappears as the filter says. Prefer a filter for what the user **may** see (the tag `kids`) to one that leaves things out, which shows new models without that tag. A folder that is left out cannot limit a user.",
        "When a tag, creator, collection, sculptor, scale or library that the filter leaves out is deleted, or a tag or creator it leaves out is renamed, the user sees nothing until you set the limit again. When one it asks for is gone, the user still sees what the rest of the filter finds. **Settings → Users** says *Sees nothing* beside a user whose filter finds no model now.",
        "**Settings → Users** shows what each user sees: **Part of it** opens the Library with their filter, the button beside it gives them the whole library again.",
      ] },
    ],
  },
  {
    id: "settings",
    group: "Administration",
    title: "Settings",
    summary: "Your account and the library's settings.",
    blocks: [
      { list: [
        "**Account** — your colour scheme (light, dark, or follow the system) and accent colour (buttons, selections and highlights), and **Highlight models with warnings**: library table rows of unreadable archives turn red, rows with other warnings yellow, and **Check for updates** (off to start with): the server asks GitHub for a new release when you open StlArchivist and at most once a day, and a banner announces it, with **Download and install** in the desktop app on Windows; in the desktop app also the MeshPeek program **Open in MeshPeek** runs and the archive program **Open in packer** runs.",
        "**Account → Sign-in** — a sign-in ends when you sign out, after 30 days unused, or 90 days after you signed in. **Sign out everywhere else** signs you out of other browsers and desktop apps; this one stays, and compute workers keep running (end their sessions under **Workers**). Changing your password signs you out everywhere else, compute workers included: start a worker again under **Settings → Workers**.",
        "**Library** (administrators change, everyone sees; once something is changed, a bar at the bottom offers **Save** and **Undo changes**):",
      ] },
      { table: { head: ["Section", "Settings"], rows: [
        ["Crawler", "Thumbnails per archive, thumbnail size, the size of model viewer captures (the thumbnail size unless set), make thumbnails of PDFs (their first page; off, crawls skip PDFs), parallel workers (as many as the server has processors unless set, up to 32), detect changed archives by size only, check monitored folders every N minutes, crawl subfolders, AI image embeddings, compute embeddings during crawls (the list of STL files is always stored)"],
        ["Warnings", "Which warnings crawls raise, the low-compression threshold, presupport file-name patterns"],
        ["AI tagger", "Where the model runs, the temperature, how many models are asked about at once"],
      ] } },
      { p: "**Archive files** (administrators change, everyone sees) — what may be done to the archives themselves: allow *Sort files* and *Rename to match pattern*, allow *Delete files*, allow administrators to remove files from inside archives, and the trash folder." },
      { p: "The settings of both tabs live in the data directory (`settings.json`) and apply to everyone." },
    ],
  },
  {
    id: "components",
    group: "Administration",
    title: "Components",
    summary: "Downloading the optional parts: AI runtime and model, CLIP, ONNX Runtime, pdfium, UnRAR.",
    blocks: [
      { p: "**Settings → Components** is the one place for downloads. *Server components* (administrators) go into the library's folder, from their official sources, each file checked by its checksum (UnRAR on Windows by its publisher's signature). In the desktop app, *This computer* lists the components of this computer's [compute worker](compute-workers) — unless the worker uses the library's own folder (a library opened on this computer), when the server's list serves both and is shown once." },
      { table: { head: ["Component", "Enables", "Variants"], rows: [
        ["AI tagger runtime (llama.cpp)", "AI tagger", "CPU, NVIDIA GPU (CUDA, Windows)"],
        ["AI tagger model (Qwen2.5-VL, 3.3 GB)", "AI tagger", "—"],
        ["CLIP image encoder", "AI image similarity", "—"],
        ["ONNX Runtime", "AI image similarity", "CPU, GPU (DirectML, Windows), NVIDIA GPU (CUDA, Linux)"],
        ["pdfium", "PDF previews as thumbnails", "—"],
        ["UnRAR (RARLab)", "Compressed `.rar` archives: thumbnails, metadata, Rescan", "—"],
      ] } },
      { list: [
        "The card shows the GPUs found and preselects the fitting variants. Choosing another variant of an installed component replaces it.",
        "States: *installed*, *not installed*, *configured elsewhere* (the server's configuration points at another copy; not managed here), *not offered here* (no download for this platform).",
        "An interrupted download resumes where it stopped. **Remove selected** deletes downloaded components.",
        "UnRAR goes to `tools/` in the library's folder and is used whenever `unrar` is not set in `server.json` (or `STL_UNRAR_PATH`). On Linux it is version 7.23; on Windows RARLab offers only its latest UnRAR, which is checked by its signature (win.rar GmbH) and unpacks itself.",
      ] },
    ],
  },
  {
    id: "backups",
    group: "Administration",
    title: "Backups, export and import",
    summary: "Saving, restoring and moving the database, thumbnails and settings.",
    blocks: [
      { p: "**Settings → Backups & transfer** (administrators): **Back up now** saves the database, thumbnails and library settings in one `.7z` in `<data dir>/backups`; download or delete backups from the list." },
      { h: "Export and import" },
      { p: "**Export library** makes a backup and downloads it: the package that copies this library to another server. **Import library…** (or a backup's import button) replaces this server's library with a package:" },
      { steps: [
        "Choose a package on the server, or **Upload a package…**.",
        "The package's folders are listed and checked at their place here. Give each the folder where its archives are on this server: type it, **Browse…**, or one rule for all — *Replace the path start* `D:\\Minis` *with* `/library` and **Apply to all**.",
        "**Check again** counts the archives found at the new places.",
        "Type `REPLACE` and click **Import and replace this library**.",
      ] },
      { tip: "The library here is backed up first (`…_pre_import.7z`, in the list). User accounts and the trash folder setting stay. Nothing is re-read: records, edits, tags and thumbnails come as they are." },
      { h: "Sync with other servers" },
      { p: "**Sync with other servers** keeps this server and another one alike: a desktop app's library and a NAS, say. This server does all the talking; the other one only has to be reachable from here." },
      { steps: [
        "**Add a server…**: its name, address (`http://nas:8770`) and one of its administrators. This server signs in there once and keeps only the session.",
        "**Folder rules** (folders button): pair a folder here with the same folder there (`D:\\Minis` ⇄ `/library`); the folders below follow, both ways.",
        "**Pull…** makes this library a copy of the other server's; **Push…** makes the other server's a copy of this one. Check where each folder goes, type `REPLACE` and start.",
      ] },
      { tip: "A sync replaces the whole receiving library (backed up first unless you turned that off): edit on one side at a time. Only the thumbnails the receiving side lacks are sent, and after the first sync only the database rows that changed. The backup before a sync is a tick box in its dialog (the import has one too). When the session there ends (unused for 30 days, 90 days after signing in, or signed out there), use **Sign in again** (key button)." },
      { h: "Restoring offline" },
      { p: "Restoring is done on the server with the library closed (stop the server or close the desktop app):" },
      { p: "`stl-server restore <backup>.7z --data-dir <data dir>`" },
      { p: "The files it replaces are kept in `pre-restore-<time>` in the data directory. Backups made by the earlier desktop version restore the same way." },
    ],
  },
  {
    id: "server",
    group: "Administration",
    title: "Server configuration",
    summary: "server.json settings an administrator may need.",
    blocks: [
      { p: "The server reads `<data dir>/server.json` (all keys optional), then environment variables, then the command line." },
      { table: { head: ["Setting", "Environment", "Purpose"], rows: [
        ["`bind`", "`STL_BIND`", "Address and port (default `127.0.0.1:8770`)"],
        ["`roots`", "", "Folders editors may browse and crawl"],
        ["`path_map`", "", "How clients see server paths, for Copy path and Open folder"],
        ["`compute`", "`STL_COMPUTE`", "`local` or `workers` (see compute workers)"],
        ["`unrar`", "`STL_UNRAR_PATH`", "UnRAR for compressed `.rar` members (default: the downloaded component, else `unrar` on `PATH`)"],
        ["`pdfium` / `onnxruntime`", "`STL_PDFIUM_PATH` / `ORT_DYLIB_PATH`", "Libraries outside the data directory"],
        ["`ai`", "`STL_AI_URL`", "The AI tagger's model server, or a running one to use"],
        ["`components_mirror`", "", "Download components from your own mirror"],
      ] } },
      { tip: "Put the server behind an HTTPS reverse proxy before exposing it beyond your machine. The deployment guide covers Linux, Docker, Windows services and HTTPS." },
    ],
  },

  // ── Reference ────────────────────────────────────────────────────────────
  {
    id: "keyboard",
    group: "Reference",
    title: "Keyboard and mouse",
    summary: "Shortcuts in the library, table, viewer, filters and desktop app.",
    blocks: [
      { table: { head: ["Where", "Action"], rows: [
        ["Table", "Click selects; Ctrl-click adds/removes; Shift-click selects a range; double-click a cell edits it"],
        ["Cell editor", "Enter saves; Esc cancels"],
        ["Image viewer", "← / → previous and next image; Esc closes"],
        ["Filter pane", "Click a value: include → exclude → off; in an open section, *Any / Has a value / None*"],
        ["Library page", "↑ / ↓ next and previous model (Shift extends the selection); Space selects or unselects; Ctrl+A all; Esc clears the selection; / search; ? lists the keys"],
        ["Selected models", "Enter edit; Ctrl+M mass edit; V view model; F2 rename to match pattern; Ctrl+Shift+O sort files; R rescan; Ctrl+I AI tagger; Ctrl+Shift+I AI metadata check; Del remove from library; Shift+Del delete files. The menus show each key."],
        ["Any page", "Ctrl+K the command palette: go to a page or settings tab, crawl a library, back up, or type a model's name to open it; Alt+1 Library; Alt+2 Libraries; Alt+3 Jobs; Alt+4 the Tools menu; Alt+5 Settings"],
        ["Desktop app", "Ctrl+L start page (switch server); Ctrl+R reload; F1 help; Ctrl+Q quit"],
      ] } },
    ],
  },
  {
    id: "troubleshooting",
    group: "Reference",
    title: "Troubleshooting",
    summary: "Common problems and what to do.",
    blocks: [
      { table: { head: ["Problem", "What to check"], rows: [
        ["A crawl finds 0 archives", "The folder as the server sees it (in Docker, the container path such as `/library/...`), and that the server's user can read it. Editors can only crawl inside the allowed roots."],
        ["The library is refused (already open)", "Another server or the desktop app has the same data directory open; close it."],
        ["No AI options, or AI tagger unavailable", "The components are missing (Settings → Components), or with `compute: workers` no worker is connected. The AI tagger drawer says which."],
        ["Embeddings run on the CPU", "Install ONNX Runtime's GPU variant (DirectML or CUDA) and restart the server; on Linux CUDA 12 and cuDNN 9 are needed."],
        ["The compute worker stopped", "The card shows why: no components in its folder (download them under This computer), or its session was ended (turn the switch on again)."],
        ["Jobs wait forever", "With `compute: workers`, AI jobs wait for a worker; connect one or stop the job."],
        ["Open folder / Copy path do not work", "The server's paths mean nothing on your computer: an administrator sets `path_map`."],
        ["Monitored folder not updated", "Changes are found at the next check (Settings → Library interval); the library's root must be reachable."],
        ["A library shows *root not found*", "Its folder moved, was renamed or is not mounted: mount it again, or use [Move](libraries) to point the library at its new folder."],
        ["Missing records pile up", "Settings → Maintenance → Remove missing archives, after checking they are really gone."],
        ["A crawl marked a whole library missing", "Its folder was empty or could not be read: a share not mounted, a disconnected drive. Nothing was deleted: connect it and crawl again, and the marks go. If the archives really are gone, use Remove missing archives."],
        ["A crawl says a folder could not be read", "Its records were left as they are, and the log names the folder: check its permissions or the disk."],
        ["*Images not read* in a crawl's log", "The archive's file list is kept, but its images could not be read: UnRAR is missing for a `.rar` (Settings → Components), or they are encrypted or use a compression the server lacks."],
      ] } },
    ],
  },
];
