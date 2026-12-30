// The right-click item of a thumbnail that ticks the file it was made from in the Files tab,
// where the ticked files are removed from the archive (or takes the tick away again).
import { Menu, Text } from "@mantine/core";
import { IconFileX } from "@tabler/icons-react";

import { useQuery } from "@tanstack/react-query";

import { hasRole, useUser } from "../auth/user";
import { SETTINGS_QUERY } from "../settings/librarySettings";

/** Whether files can be removed from inside a model's archive: by administrators, once the library settings allow it. */
export function useRemovable(missing: boolean): boolean {
  const admin = hasRole(useUser(), "admin");
  const settings = useQuery({ ...SETTINGS_QUERY, enabled: admin });
  return admin && !missing && settings.data?.allow_archive_edit === true;
}

/** `file`: the thumbnail's file in the archive; null when it comes from elsewhere, and the item is off. */
export function MarkFileItem({ file, marked, onMark }: { file: string | null; marked: boolean; onMark: (file: string) => void }) {
  return (
    <Menu.Item leftSection={<IconFileX size={14} />} disabled={file == null} onClick={() => file != null && onMark(file)} data-testid="mark-file">
      {marked ? "Unmark its file" : "Mark its file for removal"}
      <Text size="xs" c="dimmed" maw={280} style={{ overflowWrap: "anywhere" }}>
        {file ?? "Not made from a file in the archive"}
      </Text>
    </Menu.Item>
  );
}
