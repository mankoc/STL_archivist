# User interface review (2026-12-12)

Every page was tried in Edge with a sample library of 23 archives (pictures, tags, collections): dark mode at
1600×900, and the library at 1280×720 and 390×844 (a phone). Not checked: the installed desktop window, a library of
thousands of models, and the AI with its components installed.

## Findings

1. **No first steps.** Without libraries, the Library page shows 13 filter sections of zeros, an empty table ("No models
   match.") and an empty details pane; nothing leads to *Libraries → Add library*. *Add library* opens a list of the
   server's drives and creates the library before the crawl dialog.
2. **Save out of sight.** *Edit model*'s Save and Cancel are below the bottom edge at 900 px. *Mass edit* starts with the
   path pattern and AI fill; its ordinary fields and Save come further down. *Settings → Library* is one long form with
   Save at the end and no sign of unsaved changes.
3. **The table has no pictures.** Images only show in the *Images* view. Of the 15 columns shown, 7 fit at 1600 px and 4
   at 1280 px, with nothing to say that more are to the right; the empty details pane keeps a quarter of the width.
4. **Small controls that filter by surprise.** The circle beside each filter section (has a value / has none) is next to
   the arrow that opens it; a misclick filters the library, shown only by a small green tick. Row checkboxes are round
   and look like radio buttons.
5. **Warnings everywhere and nowhere.** With the file name check on, 20 of 23 rows were amber, so the highlight no longer
   picks anything out; a model's own warnings sit in the *Files* tab behind a small icon.
6. **Absolute paths.** Jobs, Duplicates, the Rename and Sort previews, the edit drawer, the Folders tree and the Path
   filter show `C:\Users\…` instead of the library's name and the folder inside it.
7. **A crowded top bar:** nine page buttons, plus *Update*, an action that looks like a page. Pages overlap: Folders with
   the Library's Images view and Path filter, *Settings → Patterns* with the Libraries page, Find by Image with
   *Duplicates → Images*.
8. **Libraries page:** six icon-only buttons per folder, no last crawl or status, and a *Log* card taking half the page
   while empty.
9. **Phones:** the header overlaps the filter pane, the filters fill the screen and the table shows one row.
10. **Smaller things:** no keyboard use of the table beyond Ctrl+A; a *Files* button that only opens the *Files* tab; an
    unexplained "113 %" beside a model's size; the AI tagger's error names a server path and `server.json` instead of
    *Settings → Components*; "model(s)", "file(s)"; the setup screen shows backticks as text and does not say that the
    password needs 8 characters.

## To decide

- *Lookups*: renamed *Tags & names* and moved into Settings, as a tab (decided).
- The thumbnail column: on by default (decided).
- The Folders page: it becomes a Folders tab of the Library, in four steps (decided 2026-12-26, U8 in the improvement plan: done).
- Hide *Delete files…* in the menus when deleting is off, as *Sort files…* now is: yes, done in part 1.

## 1. Quick wins (`feature/ui-quick-wins`)



- [x] A welcome panel when there are no libraries, with *Add library*; *Clear filters* when the filters match nothing.

- [x] Save and Cancel always visible at the bottom of *Edit model* and *Mass edit*.

- [x] *Mass edit*: the fields first; the path pattern and AI fill in a section to open.

- [x] *Settings → Library*: a Save bar, shown only with unsaved changes.

- [x] Square checkboxes.

- [x] Details pane: a warnings banner above the tabs, no separate *Files* button, and what the size percentage means.

- [x] The AI tagger's error offers *Settings → Components* (administrators).

- [x] Proper plurals; on the setup screen, the command as code and the password rule.
- [x] *Delete files…* hidden in the menus when deleting is off.

## 2. Library page (`feature/library-page`)

- [x] A thumbnail column (on by default; can be hidden), with a larger preview on hover.
- [x] A visible horizontal scrollbar when the columns do not fit.
- [x] The details pane folds away when nothing is selected; with several models selected it says how many, with
      *Mass edit* and *Actions*.
- [x] The active filters as chips above the table, each with ×.
- [x] "Has a value / has none" inside each open section, instead of the circle on its header.
- [x] Warnings as an icon in the title cell with the reasons on hover, instead of coloured rows.
- [x] Keys: ↑/↓ move, Space selects, Enter edits, Esc clears the selection, / searches (and the user guide's Keyboard
      table).
- [x] Shortcuts for the features, on the selection (only when no field has the focus and no dialog is open; shown
      beside the menu items, in a **?** list, and in the user guide). Keys the browser keeps (Ctrl+R, Ctrl+S in Edge,
      Ctrl+Shift+A, Ctrl+1…9) are avoided:

      | Key | Feature |
      |---|---|
      | Ctrl+M | Mass edit |
      | Enter | Edit model |
      | F2 | Rename to match pattern |
      | Ctrl+Shift+O | Sort files |
      | Ctrl+I | AI tagger |
      | Ctrl+Shift+I | AI metadata check |
      | R | Rescan (a plain letter: Ctrl+R reloads the page) |
      | V | View model |
      | Delete | Remove from library |
      | Shift+Delete | Delete files (when allowed) |
      | Ctrl+K or / | Search |
      | Alt+1…5 | Library, Libraries, Jobs, Tools, Settings (Alt+4 waits for the Tools menu, part 4) |
      | ? | The list of shortcuts |

## 3. Paths and the Libraries page (`feature/library-paths`)

- [x] Paths as library name + folder everywhere; the full path on hover and when copied.
- [x] The Path filter and the Folders tree start at the library's name.
- [x] Libraries page: labelled folder buttons (or a "⋯" menu with text), each folder's last crawl, archives and status;
      the log only while a crawl runs.
- [x] *Settings → Patterns* merged into the Libraries page.

## 4. Navigation (`feature/navigation`)

- [x] Buttons for *Library*, *Libraries* and *Jobs*; *Folders*, *Find by Image*, *Duplicates* and *Statistics* in a
      *Tools* menu; *Settings* beside the user menu.
- [x] *Lookups* becomes *Settings → Tags & names* (`#/lookups` leads there).
- [x] *Update* beside the status bar.
- [x] Statistics tiles open the library filtered (*With warnings 17*).
- [x] A line of explanation for each Maintenance button.

## 5. Small screens (`feature/small-screens`)

- [x] Below 900 px: the filter pane slides out, details open full-screen, the pages go into a menu.
- [x] Below 1300 px: a narrower details pane.
