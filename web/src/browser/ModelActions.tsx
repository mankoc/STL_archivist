// The actions on models, the same in the toolbar's Actions menu (the selected
// models) and the right-click menu of a row or image: editing, metadata,
// archive files and removal for editors; for one model also its archive
// (download, open, copy path), which viewers get too.
import { Menu, Text } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import {
  IconAlertTriangleOff,
  IconCopy,
  IconCursorText,
  IconDownload,
  IconEdit,
  IconFileExport,
  IconExternalLink,
  IconFileX,
  IconFileZip,
  IconFolderOpen,
  IconFolders,
  IconFileMinus,
  IconGrain,
  IconLink,
  IconListCheck,
  IconListDetails,
  IconPrinter,
  IconPrinterOff,
  IconCheck,
  IconPhoto,
  IconRefresh,
  IconSparkles,
  IconTrash,
} from "@tabler/icons-react";
import { useQuery } from "@tanstack/react-query";

import { api, unwrap } from "../api/client";
import { canManage, useUser } from "../auth/user";
import { inDesktopShell, meshpeekState, openFolder, openInMeshPeek, openInPacker, packerState } from "../desktop";
import type { JobRequest } from "../jobs/jobs";
import { SETTINGS_QUERY } from "../settings/librarySettings";
import { useRemovable } from "./MarkFileItem";
import type { PrintChange } from "./marks";
import { localDay } from "./printing";
import { keyOf, type ShortcutId } from "./shortcuts";
import { modelLink } from "./urlState";
import { showError } from "../notify";

/** A menu item's key (`shortcuts.ts`), at its right. */
const key = (id: ShortcutId) => (
  <Text size="xs" c="dimmed">
    {keyOf(id)}
  </Text>
);

/** What can be done with models, from the toolbar, the menus and the keyboard. */
export interface ModelActionHandlers {
  edit: (id: number) => void;
  massEdit: () => void;
  aiTagger: () => void;
  aiCheck: (ids: number[]) => void;
  clearWarnings: (ids: number[]) => void;
  /** Mark checked (`needsCheck` false) or to be checked again. */
  setChecked: (ids: number[], needsCheck: boolean) => void;
  /** The print queue, a print made, a rating. */
  print: (ids: number[], change: PrintChange) => void;
  queueJob: (body: JobRequest, what: string) => void;
  sortFiles: () => void;
  renameFiles: () => void;
  removePresupported: () => void;
  deleteFiles: () => void;
  remove: () => void;
  /** Export `ids` as CSV or JSON. */
  export: (ids: number[]) => void;
}


/**
 * Menu items for `ids`. The toolbar's (`where: "toolbar"`) leave out editing, its own
 * button; a right-click menu's (`"menu"`) start with Edit… (one model) or Mass edit…
 * and, for one model, its archive. What changes archives (sorting, renaming and deleting them,
 * removing files from them) shows only when the library settings allow it; jobs and removals not to a
 * user limited to part of the library.
 */
export function ModelActionItems({ ids, where, editor, on }: { ids: number[]; where: "toolbar" | "menu"; editor: boolean; on: ModelActionHandlers }) {
  const one = ids.length === 1 ? ids[0] : null;
  const menu = where === "menu";
  const settings = useQuery(SETTINGS_QUERY).data;
  const moves = settings?.file_sorting_enabled === true;
  const deletes = settings?.allow_file_delete === true;
  const removable = useRemovable(false);
  const manage = canManage(useUser());
  return (
    <>
      {menu && editor && (
        <Menu.Item leftSection={<IconEdit size={14} />} rightSection={key(one != null ? "edit" : "massEdit")} onClick={() => (one != null ? on.edit(one) : on.massEdit())}>
          {one != null ? "Edit…" : `Mass edit ${ids.length} models…`}
        </Menu.Item>
      )}
      {menu && one != null && <ArchiveItems id={one} />}
      {menu && (
        <Menu.Item leftSection={<IconFileExport size={14} />} onClick={() => on.export(ids)}>
          Export {ids.length === 1 ? "" : `${ids.length} models `}…
        </Menu.Item>
      )}
      {editor && (
        <>
          <Menu.Label>Metadata</Menu.Label>
          {manage && (
            <>
              <Menu.Item leftSection={<IconSparkles size={14} />} rightSection={key("aiTagger")} onClick={on.aiTagger}>AI tagger…</Menu.Item>
              <Menu.Item leftSection={<IconSparkles size={14} />} rightSection={key("aiCheck")} onClick={() => on.aiCheck(ids)}>AI metadata check…</Menu.Item>
            </>
          )}
          <Menu.Item leftSection={<IconAlertTriangleOff size={14} />} onClick={() => on.clearWarnings(ids)}>Clear warnings</Menu.Item>
          <Menu.Item leftSection={<IconListCheck size={14} />} onClick={() => on.setChecked(ids, false)} data-testid="mark-checked">Mark checked</Menu.Item>
          <Menu.Item leftSection={<IconListDetails size={14} />} onClick={() => on.setChecked(ids, true)}>Mark to check</Menu.Item>
          <Menu.Label>Printing</Menu.Label>
          <Menu.Item leftSection={<IconPrinter size={14} />} rightSection={key("printQueue")} onClick={() => on.print(ids, { queue: "add" })} data-testid="add-to-print-queue">
            Add to print queue
          </Menu.Item>
          <Menu.Item leftSection={<IconPrinterOff size={14} />} onClick={() => on.print(ids, { queue: "remove" })}>Remove from print queue</Menu.Item>
          <Menu.Item leftSection={<IconCheck size={14} />} rightSection={key("printed")} onClick={() => on.print(ids, { printed_on: localDay() })}>
            Mark printed
          </Menu.Item>
        </>
      )}
      {manage && (
        <>
          <Menu.Label>Archive files</Menu.Label>
          <Menu.Item leftSection={<IconRefresh size={14} />} rightSection={key("rescan")} onClick={() => on.queueJob({ kind: "rescan", ids }, "Rescan")}>
            {ids.length > 1 ? `Rescan ${ids.length} archives` : "Rescan"}
          </Menu.Item>
          <Menu.Item leftSection={<IconPhoto size={14} />} onClick={() => on.queueJob({ kind: "generate_thumbnails", ids }, "Thumbnail generation")}>
            Generate thumbnails
          </Menu.Item>
          <Menu.Item leftSection={<IconGrain size={14} />} onClick={() => on.queueJob({ kind: "check_supports", ids }, "Check for supports")} data-testid="check-supports">
            Check for supports
          </Menu.Item>
          {moves && (
            <>
              <Menu.Item leftSection={<IconFolders size={14} />} rightSection={key("sort")} onClick={on.sortFiles}>Sort files…</Menu.Item>
              <Menu.Item leftSection={<IconCursorText size={14} />} rightSection={key("rename")} onClick={on.renameFiles}>Rename to match pattern…</Menu.Item>
            </>
          )}
          {removable && (
            <Menu.Item color="red" leftSection={<IconFileMinus size={14} />} onClick={on.removePresupported} data-testid="remove-presupported">
              Remove presupported files…
            </Menu.Item>
          )}
          {deletes && <Menu.Item color="red" leftSection={<IconFileX size={14} />} rightSection={key("deleteFiles")} onClick={on.deleteFiles}>Delete files…</Menu.Item>}
          <Menu.Divider />
          <Menu.Item color="red" leftSection={<IconTrash size={14} />} rightSection={key("remove")} onClick={on.remove} data-testid="remove-models">
            Remove from library…
          </Menu.Item>
        </>
      )}
    </>
  );
}

/** One model's archive: download it, open it on this computer (desktop app), copy its path. */
function ArchiveItems({ id }: { id: number }) {
  const { can_download } = useUser();
  // The detail pane's queries: the right-clicked model is the one it shows.
  const detail = useQuery({
    queryKey: ["model", id],
    queryFn: async () => unwrap(await api.GET("/api/models/{id}", { params: { path: { id } } })),
  });
  const meshpeek = useQuery({ queryKey: ["meshpeek"], queryFn: meshpeekState, enabled: inDesktopShell() });
  const packer = useQuery({ queryKey: ["packer"], queryFn: packerState, enabled: inDesktopShell() });
  const path = detail.data?.client_path;
  const copy = async (text: string, what: string) => {
    try {
      await navigator.clipboard.writeText(text);
      notifications.show({ message: `${what} copied` });
    } catch (err) {
      showError(err);
    }
  };
  return (
    <>
      <Menu.Label>This archive</Menu.Label>
      {can_download && (
        <Menu.Item component="a" href={`/api/models/${id}/archive`} download leftSection={<IconDownload size={14} />}>
          Download
        </Menu.Item>
      )}
      {path && inDesktopShell() && (
        <Menu.Item leftSection={<IconFolderOpen size={14} />} onClick={() => openFolder(path).catch(showError)}>Open folder</Menu.Item>
      )}
      {path && meshpeek.data?.program && (
        <Menu.Item leftSection={<IconExternalLink size={14} />} onClick={() => openInMeshPeek(path).catch(showError)}>Open in MeshPeek</Menu.Item>
      )}
      {path && packer.data?.program && (
        <Menu.Item leftSection={<IconFileZip size={14} />} onClick={() => openInPacker(path).catch(showError)}>Open in packer</Menu.Item>
      )}
      {path && (
        <Menu.Item leftSection={<IconCopy size={14} />} onClick={() => copy(path, "Path")}>Copy path</Menu.Item>
      )}
      <Menu.Item leftSection={<IconLink size={14} />} onClick={() => copy(modelLink(id), "Link")} data-testid="copy-link">Copy link</Menu.Item>
    </>
  );
}
