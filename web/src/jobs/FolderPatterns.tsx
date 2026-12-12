// The Libraries page's patterns of a library folder (its Patterns button): the folder's
// path pattern, and every folder below it that holds archives, each with its own pattern
// or the library folder's. A folder's pattern is for the archives directly in it, not
// those of its sub-folders.
import { Button, Checkbox, Group, Loader, Stack, Text, TextInput } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";

import { api, type Schemas, unwrap } from "../api/client";
import { SetPatternModal } from "../browser/SetPatternModal";
import { folderRows } from "./folderRows";
import { StoredPattern } from "./StoredPattern";

type Folder = Schemas["LibraryFolder"];

export function FolderPatterns({ folder, editor }: { folder: Folder; editor: boolean }) {
  const queryClient = useQueryClient();
  const [filter, setFilter] = useState("");
  const [ticked, setTicked] = useState<ReadonlySet<string>>(new Set());
  const [setting, setSetting] = useState(false);
  const rows = useQuery({
    queryKey: ["folder-patterns", folder.id],
    queryFn: async () => unwrap(await api.GET("/api/libraries/folders/{id}/folders", { params: { path: { id: folder.id } } })),
  });
  const save = async (body: { pattern?: string; subfolder?: { folder: string; pattern: string } }) => {
    try {
      unwrap(await api.PATCH("/api/libraries/folders/{id}", { params: { path: { id: folder.id } }, body }));
    } catch (err) {
      notifications.show({ color: "red", message: (err as Error).message });
    }
    await queryClient.invalidateQueries({ queryKey: ["libraries"] });
    await queryClient.invalidateQueries({ queryKey: ["folder-patterns", folder.id] });
  };
  const library = folder.pattern ?? "";
  const shown = folderRows(rows.data ?? [], filter);
  const chosen = (rows.data ?? []).filter((r) => ticked.has(r.folder));
  const tick = (folders: string[], on: boolean) =>
    setTicked((old) => {
      const next = new Set(old);
      for (const f of folders) if (on) next.add(f); else next.delete(f);
      return next;
    });
  const allShown = shown.rows.length > 0 && shown.rows.every((r) => ticked.has(r.folder));
  return (
    <Stack gap={4} data-testid="folder-patterns">
      <StoredPattern folder={folder.root} pattern={library} editor={editor} sampleFolder={folder.root} onSave={(pattern) => void save({ pattern })} />
      {rows.data && rows.data.length > 0 && (
        <Stack gap={4} pl="md">
          {rows.data.length > 10 && (
            <TextInput size="xs" placeholder="Filter folders" value={filter} onChange={(e) => setFilter(e.currentTarget.value)} maw={320} />
          )}
          {editor && shown.rows.length > 1 && (
            <Group gap="sm">
              <Checkbox
                size="xs"
                label="All shown"
                checked={allShown}
                indeterminate={!allShown && shown.rows.some((r) => ticked.has(r.folder))}
                onChange={(e) => tick(shown.rows.map((r) => r.folder), e.currentTarget.checked)}
              />
              <Button size="compact-xs" variant="light" disabled={chosen.length === 0} onClick={() => setSetting(true)} data-testid="set-patterns">
                Set the pattern of {chosen.length || ""} folder{chosen.length === 1 ? "" : "s"}…
              </Button>
            </Group>
          )}
          {shown.rows.map((r) => (
            <Group key={r.folder} gap={6} wrap="nowrap" align="flex-start">
            {editor && shown.rows.length > 1 && (
              <Checkbox size="xs" aria-label={`Select ${r.folder}`} checked={ticked.has(r.folder)} onChange={(e) => tick([r.folder], e.currentTarget.checked)} />
            )}
            <div style={{ flex: 1, minWidth: 0 }}>
            <StoredPattern
              folder={r.folder}
              count={r.archives}
              pattern={r.pattern ?? ""}
              fallback={library}
              editor={editor}
              sampleFolder={`${folder.root.replace(/[\\/]+$/, "")}/${r.folder}`}
              onSave={(pattern) => void save({ subfolder: { folder: r.folder, pattern } })}
            />
            </div>
            </Group>
          ))}
          {shown.hidden > 0 && (
            <Text size="xs" c="dimmed">
              {shown.hidden} more: filter to find them.
            </Text>
          )}
        </Stack>
      )}
      {rows.isPending && <Loader size="xs" />}
      {setting && (
        <SetPatternModal
          place={{
            id: folder.id,
            root: folder.root,
            folders: chosen.map((r) => r.folder),
            // The pattern they share, if they do.
            pattern: chosen.every((r) => r.pattern === chosen[0]?.pattern) ? (chosen[0]?.pattern ?? "") : "",
            fallback: library,
          }}
          onClose={() => {
            setSetting(false);
            setTicked(new Set());
          }}
        />
      )}
    </Stack>
  );
}
