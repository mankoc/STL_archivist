# Update button on icon bar
add an update button that does the same as the update all on libraries.

# Per folder pattern
We want to store on sidecars (or database suggest the best option) the file pattern for all folders.

This pattern must be used to validate file names for example if we have a pattern stored {date} - {name}
and the model has date 2025-11 and name "model a" and the file name is model a we must mark that model with a warning.

Pattern should always be used if the auto sort is used.

Pattern can be defined by right clicking on a folder in left pane, or by using a sort into a folder that does not contain a pattern already (suggest other methods to define a naming pattern)

---

# Plan (2026-12-10)

Decisions taken:

- **Storage:** what exists stays: `folder_patterns` in the database, with a copy in the folder's `METADATA.7z`.
- **One pattern per folder, used both ways:** crawls read fields from it; the check and Sort files build names from
  its last part.
- **"Auto sort"** means the Sort files dialog. Nothing is moved unattended.
- **Sub-folders:** a folder's pattern stays for the archives directly in it. Sort files saves the pattern on each folder
  that receives archives and has none; *Set pattern…* can also set it on sub-folders.
- **The check is off by default** (existing patterns were written for reading paths); the setting shows how many
  models it would flag.
- **A pattern only the library folder has does not override Sort files:** it is prefilled, and what is typed is saved
  as the receiving folder's own.

## 1. Update button (`feature/update-all-button`)

- [x] *Update all* in the icon bar: editors only, disabled without libraries or while an update waits or runs.

## 2. File name check and *Set pattern…* (`feature/file-name-check`)

- [x] Compare the file name with the one built from the model's data and the last part of the folder's pattern (its own,
      else the library folder's). Letter case, characters not allowed in names and the `_1` of a taken name do not
      count. Patterns whose last part has no field, or has `*`, are not checked.
- [x] Two warnings: *File name does not match the pattern*, and *File name pattern needs: date* when a field is empty.
      The expected name is shown in the detail pane, not in the warning (the Warnings filter lists each text).
- [x] Refresh them after crawls, edits, lookup renames, sorts and pattern changes, before the sidecars are written.
- [x] Right-click a folder → *Set pattern…* (replaces *Crawl with a pattern…*): saves without crawling, or *Save and
      crawl*; a sample, the number of mismatches, *Also set on sub-folders*, saved patterns, another folder's pattern,
      *Infer with AI*.
- [x] Settings → Patterns: set several folders at once.
- [x] Bug: *Crawl with a pattern…* prefills a parent folder's pattern, which crawls do not use for that folder
      (`folderPattern` in `web/src/browser/patterns.ts`).

## 3. Sort files follows the pattern (`feature/sort-follows-pattern`)

- [x] The receiving folder's own pattern always names the file; the preview says when it replaces what was typed.
- [x] Otherwise the typed pattern is used, and saved on the receiving folders. Saved whole only when it reads the models'
      values back from the new paths, else only its file name part: from `{creator:1}/{title}` a crawl would read the
      creator "S", and from an `_unknown` folder the creator "_unknown".

## 4. Rename to match pattern

- [x] *Rename to match pattern…* on the selected models: a preview, then all or none, with Sort files' moves.
