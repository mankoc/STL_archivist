// The right end of the Library page's toolbar: what to do with the selection, exporting,
// the table or images view, and the list of keys.
import { ActionIcon, Button, Center, Group, Menu, SegmentedControl, Tooltip, VisuallyHidden } from "@mantine/core";
import { IconChevronDown, IconEdit, IconFileExport, IconKeyboard, IconPhoto, IconTable } from "@tabler/icons-react";
import type { ReactNode } from "react";

import { type ModelActionHandlers, ModelActionItems } from "./ModelActions";

/** How the models are listed: rows, or their covers. */
export type ListView = "table" | "grid";

/** `selected`: the models the actions are about, null with nothing selected (then none show). */
export function ToolbarActions({ selected, editor, actions, view, onView, onExport, onShortcuts }: {
  selected: number[] | null;
  editor: boolean;
  actions: ModelActionHandlers;
  view: ListView;
  onView: (v: ListView) => void;
  onExport: () => void;
  onShortcuts: () => void;
}) {
  return (
    <Group gap="xs" ml="auto" wrap="nowrap">
      {editor && selected && (
        <>
          <Button size="compact-xs" variant="subtle" leftSection={<IconEdit size={14} />} onClick={actions.massEdit}>
            Mass edit
          </Button>
          <Menu position="bottom-end">
            <Menu.Target>
              <Button size="compact-xs" variant="subtle" rightSection={<IconChevronDown size={14} />} data-testid="actions-menu">
                Actions
              </Button>
            </Menu.Target>
            <Menu.Dropdown>
              <ModelActionItems ids={selected} where="toolbar" editor={editor} on={actions} />
            </Menu.Dropdown>
          </Menu>
        </>
      )}
      <Button size="compact-xs" variant="subtle" leftSection={<IconFileExport size={14} />} data-testid="export"
        onClick={onExport}>
        Export
      </Button>
      <SegmentedControl
        size="xs"
        value={view}
        onChange={(v) => onView(v as ListView)}
        data={[
          { value: "table", label: <ViewLabel label="Table" icon={<IconTable size={14} />} /> },
          { value: "grid", label: <ViewLabel label="Images" icon={<IconPhoto size={14} />} /> },
        ]}
        data-testid="view-toggle"
      />
      <Tooltip label="Keyboard shortcuts (?)">
        <ActionIcon size="sm" variant="subtle" color="gray" onClick={onShortcuts} aria-label="Keyboard shortcuts" data-testid="shortcuts-button">
          <IconKeyboard size={16} />
        </ActionIcon>
      </Tooltip>
    </Group>
  );
}

/** A view toggle choice: its icon, named in a tooltip and to screen readers. */
function ViewLabel({ label, icon }: { label: string; icon: ReactNode }) {
  return (
    <Tooltip label={label} openDelay={400}>
      <Center>
        {icon}
        <VisuallyHidden>{label}</VisuallyHidden>
      </Center>
    </Tooltip>
  );
}
