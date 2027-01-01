// The confirmation before files are removed from inside an archive: which ones, how large,
// and where the whole archive as it was is kept.
import { Alert, Button, Checkbox, Group, Modal, ScrollArea, Stack, Text } from "@mantine/core";
import { IconAlertTriangle } from "@tabler/icons-react";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";

import { formatSize } from "../format";
import { count } from "../plural";
import { SETTINGS_QUERY } from "../settings/librarySettings";
import type { ArchiveEntry } from "./fileTree";
import { type DetectedFile, presupportedStl } from "./notPresupported";
import { trashFolder } from "./removeFiles";
import { queueJob } from "./useModelActions";

/** The folder that keeps the archives as they were: null when none is set, undefined while that is not known. */
export function useTrash(): string | null | undefined {
  const settings = useQuery(SETTINGS_QUERY).data;
  return settings && trashFolder(settings);
}

/** Whether the job looks for supports in the presupported files first. Off unless asked for: it unpacks
 * them, and the whole archive goes to the trash anyway. */
export function CheckFirst({ checked, onChange }: { checked: boolean; onChange: (on: boolean) => void }) {
  return (
    <Checkbox
      size="sm"
      checked={checked}
      onChange={(e) => onChange(e.currentTarget.checked)}
      label="Check that presupported files really have supports"
      description="Looks at the shape of the presupported .stl files first, and keeps those where no supports are seen. The job's log names them."
      data-testid="check-before-removing"
    />
  );
}

/** What else happens to the `archives` (file names or paths), and where they are kept as they are now. */
export function RemovalNote({ archives, trash }: { archives: string[]; trash: string | null | undefined }) {
  const many = archives.length > 1;
  return (
    <Alert color="orange" variant="light" p="xs" icon={<IconAlertTriangle size={16} />}>
      <Text size="xs">
        {trash
          ? <>The whole {many ? "archives as they are now are" : "archive as it is now is"} kept in the trash folder, <b>{trash}</b>. </>
          : trash === null && `Set a trash folder first (Settings → Archive files): the whole ${many ? "archives as they are now are" : "archive as it is now is"} kept there. `}
        Images made from these files are removed from the {many ? "models" : "model"} too.
        {archives.some((a) => a.toLowerCase().endsWith(".7z")) && " What is left of a .7z archive may have to be compressed again, which can take minutes."}
      </Text>
    </Alert>
  );
}

/** Lists `files` of model `id`'s archive (`archive`: its file name) and removes them once confirmed. */
export function RemoveFilesModal({ id, archive, files, size, onClose, onRemoved }: {
  id: number;
  archive: string;
  files: (ArchiveEntry & DetectedFile)[];
  size: number;
  onClose: () => void;
  onRemoved: () => void;
}) {
  const trash = useTrash();
  const checkable = presupportedStl(files).length > 0;
  const [check, setCheck] = useState(false);
  const remove = () => {
    onRemoved();
    void queueJob({ kind: "remove_archive_files", id, names: [...new Set(files.map((f) => f.name))], check_supports: checkable && check }, "Removing files");
  };
  return (
    <Modal opened onClose={onClose} title="Remove files from the archive" size="lg" data-testid="remove-files-modal">
      <Stack gap="sm">
        <Text size="sm">
          {count(files.length, "file")} ({formatSize(size)} unpacked) will be removed from <b>{archive}</b>:
        </Text>
        <ScrollArea.Autosize mah="40vh" type="auto" offsetScrollbars>
          <Stack gap={2} data-testid="remove-files-list">
            {files.map((f, i) => (
              <Group key={i} gap="sm" wrap="nowrap" justify="space-between">
                <Text size="xs" style={{ overflowWrap: "anywhere" }}>{f.name}</Text>
                <Text size="xs" c="dimmed" style={{ whiteSpace: "nowrap" }}>{formatSize(f.size ?? null)}</Text>
              </Group>
            ))}
          </Stack>
        </ScrollArea.Autosize>
        {checkable && <CheckFirst checked={check} onChange={setCheck} />}
        <RemovalNote archives={[archive]} trash={trash} />
        <Group justify="flex-end">
          <Button variant="default" onClick={onClose}>Cancel</Button>
          <Button color="red" onClick={remove} disabled={!trash} data-testid="confirm-remove-files">
            Remove {count(files.length, "file")}
          </Button>
        </Group>
      </Stack>
    </Modal>
  );
}
