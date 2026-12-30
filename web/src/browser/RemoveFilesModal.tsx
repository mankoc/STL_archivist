// The confirmation before files are removed from inside an archive: which ones, how large,
// and whether they can be got back.
import { Alert, Button, Group, Modal, ScrollArea, Stack, Text } from "@mantine/core";
import { IconAlertTriangle } from "@tabler/icons-react";
import { useQuery } from "@tanstack/react-query";

import { formatSize } from "../format";
import { count } from "../plural";
import { SETTINGS_QUERY } from "../settings/librarySettings";
import type { ArchiveEntry } from "./fileTree";
import { fateOfOld } from "./removeFiles";
import { queueJob } from "./useModelActions";

/** Lists `files` of model `id`'s archive (`archive`: its file name) and removes them once confirmed. */
export function RemoveFilesModal({ id, archive, files, size, onClose, onRemoved }: {
  id: number;
  archive: string;
  files: ArchiveEntry[];
  size: number;
  onClose: () => void;
  onRemoved: () => void;
}) {
  const settings = useQuery(SETTINGS_QUERY);
  const remove = () => {
    onRemoved();
    void queueJob({ kind: "remove_archive_files", id, names: [...new Set(files.map((f) => f.name))] }, "Removing files");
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
        <Alert color="orange" variant="light" p="xs" icon={<IconAlertTriangle size={16} />}>
          <Text size="xs">
            {settings.data ? fateOfOld(settings.data) : ""} Images made from these files are removed from the model too.
            {archive.toLowerCase().endsWith(".7z") && " What is left of a .7z archive may have to be compressed again, which can take minutes."}
          </Text>
        </Alert>
        <Group justify="flex-end">
          <Button variant="default" onClick={onClose}>Cancel</Button>
          <Button color="red" onClick={remove} disabled={!settings.data} data-testid="confirm-remove-files">
            Remove {count(files.length, "file")}
          </Button>
        </Group>
      </Stack>
    </Modal>
  );
}
