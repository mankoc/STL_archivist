// Everything that can float over the Library page (overlays.ts): its dialogs, drawers and menus.
import { useQueryClient } from "@tanstack/react-query";

import { api, unwrap } from "../api/client";
import { reloadAfterWrite } from "../api/events";
import { showRemoved } from "../jobs/RemovedPackages";
import { showError } from "../notify";
import { count } from "../plural";
import { AiCheckDrawer } from "./AiCheckDrawer";
import { AiTaggerDrawer } from "./AiTaggerDrawer";
import type { ColumnChoice } from "./columns";
import { ConfirmModal } from "./ConfirmModal";
import { EditorDrawer } from "./EditorDrawer";
import { exportFields } from "./exporting";
import { ExportModal } from "./ExportModal";
import { FolderMenu, FolderPatternModal } from "./FolderMenu";
import { MassEditDrawer } from "./MassEditDrawer";
import { type ModelActionHandlers, ModelActionItems } from "./ModelActions";
import { type Query, shownColumns } from "./ModelTable";
import { editingId, shown } from "./overlays";
import { PointerMenu } from "./PointerMenu";
import { RemovePresupportedModal } from "./RemovePresupportedModal";
import { RenameModal } from "./RenameModal";
import type { Selection } from "./selection";
import { ShortcutsModal } from "./ShortcutsModal";
import { SortModal } from "./SortModal";
import { queueJob } from "./useModelActions";
import type { Overlays } from "./useOverlays";
import { filteredWarnings } from "./warnings";

export function BrowserOverlays({ overlays, active, editor, actions, selection, selected, onRemoved, total, query, columns }: {
  overlays: Overlays;
  /** The page shows. */
  active: boolean;
  editor: boolean;
  actions: ModelActionHandlers;
  selection: Selection;
  /** The selected models, in table order. */
  selected: number[];
  /** The selected models were removed from the library. */
  onRemoved: () => void;
  /** How many models are listed, and by what (the export). */
  total: number;
  query: Query;
  columns: ColumnChoice;
}) {
  const { overlay, open, close, edit } = overlays;
  const queryClient = useQueryClient();
  const menu = shown(overlay, "menu");
  const applying = shown(overlay, "applyPattern");
  const aiCheck = shown(overlay, "aiCheck");
  const remove = async () => {
    close("confirmRemove")();
    try {
      const r = unwrap(await api.POST("/api/models/delete", { body: { ids: [...selection.ids] } }));
      showRemoved(queryClient, `Removed ${count(r.models, "model")} from the library.`, r.restore);
      onRemoved();
      await reloadAfterWrite(queryClient, ["ids", "rows", "tree"]);
    } catch (err) {
      showError(err);
    }
  };
  return (
    <>
      <ShortcutsModal opened={overlay?.kind === "shortcuts"} onClose={close("shortcuts")} />
      <AiCheckDrawer ids={aiCheck?.ids ?? []} opened={aiCheck != null} onClose={close("aiCheck")} onEdit={edit} />
      <EditorDrawer id={editingId(overlay)} onClose={close("editor")} />
      <MassEditDrawer ids={selected} opened={overlay?.kind === "massEdit"} onClose={close("massEdit")} />
      <MassEditDrawer ids={applying?.ids ?? []} pattern={applying?.pattern} opened={applying != null} onClose={close("applyPattern")} />
      <AiTaggerDrawer ids={selected} opened={overlay?.kind === "aiTagger"} onClose={close("aiTagger")} />
      <PointerMenu at={menu} onClose={close("menu")} testId="row-menu">
        {menu && <ModelActionItems ids={menu.ids} where="menu" editor={editor} on={actions} />}
      </PointerMenu>
      {/* Only while shown: leaving the page drops a half-typed pattern crawl. */}
      {active && <FolderMenu at={shown(overlay, "folderMenu")?.at ?? null} onClose={close("folderMenu")} queueJob={queueJob} onSetPattern={(f) => open({ kind: "setPattern", folder: f })} />}
      {active && (
        <FolderPatternModal
          folder={shown(overlay, "setPattern")?.folder ?? null}
          onClose={close("setPattern")}
          queueJob={queueJob}
          onApply={(ids, pattern) => open({ kind: "applyPattern", ids, pattern })}
        />
      )}
      {overlay?.kind === "sort" && <SortModal ids={selected} opened onClose={close("sort")} />}
      {overlay?.kind === "removePresupported" && <RemovePresupportedModal ids={selected} onClose={close("removePresupported")} />}
      {overlay?.kind === "rename" && <RenameModal ids={selected} onClose={close("rename")} />}
      {overlay?.kind === "export" && (
        <ExportModal
          selected={overlay.ids}
          total={total}
          query={{ filter: query.filter, search: query.search, search_fields: query.searchFields, fuzzy: query.fuzzy, sort: query.sort }}
          fields={exportFields(shownColumns(query.filter, columns).map((c) => c.id))}
          warnings={filteredWarnings(query.filter)}
          onClose={close("export")}
        />
      )}
      <ConfirmModal
        opened={overlay?.kind === "confirmDelete"}
        title="Delete archive files"
        confirm="Delete files"
        onCancel={close("confirmDelete")}
        onConfirm={() => { close("confirmDelete")(); void queueJob({ kind: "delete_files", ids: selected }, "Deleting files"); }}
      >
        Delete the archive files of {count(selection.ids.size, "model")} and remove them from the library? The files are
        moved to the trash folder, or deleted for good when that is turned off in Settings → Archive files. Needs “Allow Delete files” there.
      </ConfirmModal>
      <ConfirmModal
        opened={overlay?.kind === "confirmRemove"}
        title="Remove from library"
        confirm="Remove"
        onCancel={close("confirmRemove")}
        onConfirm={remove}
        testId="confirm-remove"
      >
        Remove {count(selection.ids.size, "model")} from the library? Their records, images and thumbnails are deleted;
        the archive files stay where they are. The records are kept 30 days for Restore (Settings → Maintenance).
      </ConfirmModal>
    </>
  );
}
