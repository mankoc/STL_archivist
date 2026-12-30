// The trash folder setting: chosen in the folder dialog on the server, where a new folder can
// be made too, or cleared.
import { Button, CloseButton, Group, TextInput } from "@mantine/core";
import { IconFolderOpen } from "@tabler/icons-react";
import { useState } from "react";

import { FolderPicker } from "../jobs/FolderPicker";

export function TrashFolderInput({ value, editable, onChange }: { value: string; editable: boolean; onChange: (path: string) => void }) {
  const [picking, setPicking] = useState(false);
  return (
    <>
      <Group align="flex-end" gap="xs" wrap="nowrap">
        <TextInput
          style={{ flex: 1, minWidth: 0 }}
          label="Trash folder"
          description="On the server, best outside your libraries: a crawl would add what lies there. Without one, deleted archives are gone for good, and no files can be removed from inside archives, since the whole archive is kept here first"
          placeholder="None chosen"
          value={value}
          title={value || undefined}
          readOnly
          disabled={!editable}
          onClick={() => editable && setPicking(true)}
          rightSection={editable && value ? <CloseButton size="sm" aria-label="Clear the trash folder" onClick={(e) => { e.stopPropagation(); onChange(""); }} /> : null}
          data-testid="trash-folder"
        />
        <Button variant="default" leftSection={<IconFolderOpen size={16} />} disabled={!editable} onClick={() => setPicking(true)} style={{ flexShrink: 0 }} data-testid="choose-trash-folder">
          Choose…
        </Button>
      </Group>
      <FolderPicker
        canCreate
        opened={picking}
        start={value || undefined}
        onClose={() => setPicking(false)}
        onPick={(p) => {
          setPicking(false);
          onChange(p);
        }}
      />
    </>
  );
}
