# Pending work

What is left of the reviews and plans of 2026 whose other items are done. Remove an item when it is
done. The one planned feature, *Ask the library*, has its own plan: [TODO.md](TODO.md).

## To check by hand

Automated tests cover the server side of these; they need a real library, drives or an installed app.
Use a copy of a library.

**Safety**

- [ ] Unmount a share or disconnect a drive holding a library, leaving the mount point empty, then crawl
      (also with *Update all*, and as a monitored folder): the records are marked missing, nothing is
      deleted, and the job says so. Reconnect and crawl: all normal.
- [ ] Move an archive out of a monitored library, wait for a check, move it back: the missing mark clears
      and the record keeps its edits.
- [ ] Delete one archive on purpose and crawl: its record is deleted, and the job's message counts it.
- [ ] Sort two folders that each hold a `cover.jpg` into one folder: the preview shows it, both survive.
- [ ] Sort archives already in place with the pattern that put them there: nothing is renamed.
- [ ] Docker without UnRAR: a compressed `.rar` keeps its file list, with no false warnings and *images not
      read* in the log.

**Features**

- [ ] A sub-folder's own path pattern: a crawl of it reads the fields with it, and so do later full and
      monitored crawls, *Update all* and *Rescan* (which leaves filled fields alone).
- [ ] *Rename to match pattern…*: the names and reasons in the preview, a taken name is numbered, the
      warning goes afterwards.
- [ ] *Sort files*: *Missing fields* (unknown, nothing, your text), and the last target folder is remembered.
- [ ] The table sorts by Date, with undated models last in both directions.
- [ ] *Clear finished* on the Jobs page keeps jobs that hold results.
- [ ] The model viewer shows an `.ags` file's raft and bracing.

**Speed, on the real library**

- [ ] A first crawl of a folder with many large images: memory stays low.
- [ ] A folder of many archives with shared cover images crawls quickly.
- [ ] Filter clicks feel immediate; *Merge similar* on the largest tag list too.
- [ ] Thumbnails of a few new `.7z` crawls are the pictures you expect.

**Desktop, upgrades, Linux**

- [ ] Quit the desktop app after an edit: the sidecar was written. Then open the library again.
- [ ] A real update of the installed app, and display scaling.
- [ ] An older data directory (2026.45, for example) opens and keeps everything.
- [ ] Back up, then restore. Sync two servers on this version, then with an older receiver: it is refused.
- [ ] A sidecar written by this version imports in a new library and in the previous release.
- [ ] The Debian server package on a real Linux machine, with its private data directory.

## To decide

- Hiding a filter value keeps the models without a value (Warnings, Creators, Date): as you want it?
- A folder emptied on purpose is marked missing, not deleted: is *Remove missing archives* the right way out?
- A library at the root of a drive with an unreadable folder (`System Volume Information`) warns at every
  crawl, and *Update all* never cleans up its marked records.

## Decided, not to be reopened without a reason

- **Translations:** not now, until there are users who need another language.
- **Removed records** are restored from a package, not by a soft delete, which would touch every query.
- **API types repeat core structs** on purpose: the API's shape must not follow the library's.
- **Ported code** (`zip.rs`, `ai_tagging.rs`, `pyunicode.rs`, `clip.rs`) stays faithful to its source.
- **Measured, not worth speeding up** (60,000 to 100,000 models, 2026-12-29): server start and memory (50 ms,
  70 MB), a page of rows (3 ms), a model's details (1 ms), sorting and text search (35 and 83 ms), a mass edit
  of 5,000 models (138 ms), a crawl with nothing new (1.4 s for 30,000 archives), duplicates by AI embedding
  (66 s for 363,000 images, near the processor's limit), `prepare_cached`, session checks.
  Not measured: PDF previews, the AI tagger, network shares, slow connections, Linux and Docker at run time.
