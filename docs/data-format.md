# The data directory: compatibility rules

What must hold for existing libraries to keep opening. Breaking one of these damages users'
libraries. The code refers to the rules by number.

The directory holds `models.db` (SQLite with sqlite-vec), `thumbnails.lmdb/`, `settings.json`,
`server.db` (accounts), `backups/` and `removed/`; `METADATA.7z` sidecars lie beside the archives.

## Rules

1. **Bit-identical fingerprints.** `archive_hash` is xxh64 over the members sorted by name, each as
   its UTF-8 name bytes plus its CRC as 4 little-endian bytes. A reader that decodes one member name
   differently makes every such archive look changed, and it is extracted again. The readers follow
   the programs the first hashes came from: CPython's `zipfile`, `py7zr`'s name rule (`\` becomes
   `/`), `rarfile`. When in doubt they return an error, and the caller falls back.
2. **Perceptual hashes carry their format.** A dHash is stored as `"2:"` + 32 hex digits. A change of
   the decoders or the resampler that moves bits needs a new number and one recompute; hashes of
   different formats are never compared. CLIP embeddings work the same way: `vector_store_info`
   records the model and preprocessing, and a different one recreates `image_vec`. The golden tests
   (`stl-core/tests/golden.rs`) guard both.
3. **One owner for LMDB per process.** LMDB forbids opening the same environment twice in a process:
   there is one `ThumbStore`.
4. **One owner for the schema.** `storage/schema_sql.rs` (`TABLES`, `ADD_COLUMNS`), migrated by
   `storage::migrate`. The schema only grows.
5. **SQLite concurrency.** WAL mode, several connections; writes serialise, so long ones commit in
   batches.
6. **Stable formats on disk.** Thumbnail keys (`R<id>` → `D<digest>`), the `METADATA.7z` layout, the
   keys of `settings.json`, and the `image_vec` and `vector_store_info` tables stay as they are. New
   sidecar and settings keys are optional, so that older readers ignore them.
7. **One server per library.** The server owns the data directory and holds `library.lock` for its
   lifetime; nothing else opens the database or the store meanwhile.

Older versions: a `models.db` of any version opens and is migrated. A directory that holds only
`stlLibrary.db` (before 2026.43.10) is not read: it opens as a new, empty library.

## Libraries and paths

- `library_groups` is the library users see (`uuid`, unique `name`). A row of `libraries` is one of
  its **folders** (`group_id`): the absolute `root` on this machine, a path pattern, monitoring, and a
  `uuid` that is the same on every instance.
- A model is `library_id` (the folder) + `rel_path` + `rel_folder` (`""` at the root), unique by
  `(library_id, rel_path)`. No absolute path of an archive is stored, so moving a folder to another
  disk, machine or system changes only its `root`.
- A `RelPath` has `/` separators, no leading `/`, no drive, no empty, `.` or `..` segment, Unicode NFC,
  and the case found on disk. `RelPath::from_absolute` and `RelPath::resolve` are the only conversions.
- Folders may lie inside one another: an archive belongs to the deepest one above it, and a crawl of
  the outer folder skips the inner one.
- An archive that moves between folders keeps its record, matched by hash.
