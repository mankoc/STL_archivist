// The Folders tab's bar above a folder's archives: which folder, how many archives, and the
// fixes made most there (select them, give the folder a pattern, rescan, mass edit, mark checked).
import { Button, Checkbox, Group, Text, Tooltip } from "@mantine/core";
import { IconEdit, IconListCheck, IconRefresh, IconSelectAll, IconTemplate } from "@tabler/icons-react";

import { count } from "../plural";
import { folderName } from "./folders";

export function FolderBar({ folder, archives, selected, subfolders, editor, manage, onSubfolders, onSelectAll, onSetPattern, onRescan, onMassEdit, onChecked }: {
  /** None: no folder is chosen yet. */
  folder: string | null;
  /** The archives shown (undefined while they load). */
  archives: number | undefined;
  selected: number;
  subfolders: boolean;
  editor: boolean;
  /** May set patterns and start jobs (`canManage`). */
  manage: boolean;
  onSubfolders: (on: boolean) => void;
  onSelectAll: () => void;
  onSetPattern: () => void;
  onRescan: () => void;
  onMassEdit: () => void;
  onChecked: () => void;
}) {
  if (folder == null) {
    return (
      <Text size="xs" c="dimmed" px="xs" py={6} data-testid="folder-bar">
        Choose a folder on the left to see its archives.
      </Text>
    );
  }
  // Rescan and Mass edit act on the selected archives, or on all the folder shows.
  const target = selected > 0 ? count(selected, "selected archive") : archives != null ? count(archives, "archive") : "";
  return (
    <Group px="xs" py={4} gap="xs" wrap="nowrap" data-testid="folder-bar" style={{ borderBottom: "1px solid var(--mantine-color-default-border)" }}>
      <Text size="sm" fw={600} truncate title={folder} style={{ minWidth: 0 }}>
        {folderName(folder)}
      </Text>
      <Text size="xs" c="dimmed" style={{ flexShrink: 0 }}>
        {archives == null ? "…" : count(archives, "archive")}
        {archives === 0 && !subfolders ? " directly in it" : ""}
      </Text>
      <Checkbox size="xs" label="Include subfolders" checked={subfolders} onChange={(e) => onSubfolders(e.currentTarget.checked)} data-testid="folder-subfolders" />
      <Group gap={4} ml="auto" wrap="nowrap">
        <Button size="compact-xs" variant="subtle" leftSection={<IconSelectAll size={14} />} onClick={onSelectAll} disabled={!archives}>
          Select all
        </Button>
        {editor && (
          <>
            {manage && (
              <>
                <Button size="compact-xs" variant="subtle" leftSection={<IconTemplate size={14} />} onClick={onSetPattern} data-testid="folder-set-pattern">
                  Set pattern…
                </Button>
                <Tooltip label={`Read ${target} again`} disabled={!archives}>
                  <Button size="compact-xs" variant="subtle" leftSection={<IconRefresh size={14} />} onClick={onRescan} disabled={!archives} data-testid="folder-rescan">
                    Rescan
                  </Button>
                </Tooltip>
              </>
            )}
            <Tooltip label={`Mass edit ${target}`} disabled={!archives}>
              <Button size="compact-xs" variant="subtle" leftSection={<IconEdit size={14} />} onClick={onMassEdit} disabled={!archives} data-testid="folder-mass-edit">
                Mass edit…
              </Button>
            </Tooltip>
            <Tooltip label={`Mark ${target} checked`} disabled={!archives}>
              <Button size="compact-xs" variant="subtle" leftSection={<IconListCheck size={14} />} onClick={onChecked} disabled={!archives} data-testid="folder-checked">
                Checked
              </Button>
            </Tooltip>
          </>
        )}
      </Group>
    </Group>
  );
}
