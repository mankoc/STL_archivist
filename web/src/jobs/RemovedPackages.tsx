// Restore packages: the Restore button offered right after removing records, and the
// list of packages kept (Settings → Maintenance).
import { Button, Card, Group, Stack, Text, Title } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import { type QueryClient, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";

import { api, unwrap } from "../api/client";
import { reloadAfterWrite } from "../api/events";
import { packageLabel, restoredMessage } from "./removed";

/** Put a package's records back, with a notice. */
export async function restorePackage(queryClient: QueryClient, id: string): Promise<void> {
  try {
    const r = unwrap(await api.POST("/api/maintenance/removed/{id}/restore", { params: { path: { id } } }));
    notifications.show({ title: "Restore", color: r.skipped.length ? "yellow" : undefined, message: restoredMessage(r) });
    await reloadAfterWrite(queryClient, ["ids", "rows", "tree", "removed"]);
  } catch (err) {
    notifications.show({ color: "red", title: "Could not restore", message: (err as Error).message });
  }
}

/** The notice after removing records: `message`, and a Restore button when they were kept. */
export function showRemoved(queryClient: QueryClient, message: string, restore: string | null | undefined) {
  if (!restore) {
    notifications.show({ message });
    return;
  }
  const id = `removed-${restore}`;
  notifications.show({
    id,
    autoClose: 20000,
    message: (
      <Group justify="space-between" wrap="nowrap" gap="sm">
        <Text size="sm">{message}</Text>
        <Button
          size="compact-xs"
          variant="light"
          data-testid="restore-removed"
          onClick={() => {
            notifications.hide(id);
            void restorePackage(queryClient, restore);
          }}
        >
          Restore
        </Button>
      </Group>
    ),
  });
}

/** Settings → Maintenance: the packages kept, each with Restore and Delete. */
export function RemovedCard({ editor }: { editor: boolean }) {
  const queryClient = useQueryClient();
  const packages = useQuery({
    queryKey: ["removed"],
    queryFn: async () => unwrap(await api.GET("/api/maintenance/removed")),
    enabled: editor,
  });
  const [busy, setBusy] = useState<string | null>(null);
  const forget = async (id: string) => {
    setBusy(id);
    try {
      unwrap(await api.DELETE("/api/maintenance/removed/{id}", { params: { path: { id } } }));
      await queryClient.invalidateQueries({ queryKey: ["removed"] });
    } catch (err) {
      notifications.show({ color: "red", message: (err as Error).message });
    } finally {
      setBusy(null);
    }
  };
  const restore = async (id: string) => {
    setBusy(id);
    await restorePackage(queryClient, id);
    setBusy(null);
  };
  if (!editor) return null;
  const list = packages.data ?? [];
  return (
    <Card withBorder data-testid="removed-packages">
      <Title order={5} mb={4}>Removed records</Title>
      <Text size="xs" c="dimmed" mb="xs">
        Records removed from the library (Remove from library, Remove missing archives) are kept 30 days: Restore puts them back
        with their fields, tags and images.
      </Text>
      {list.length === 0 ? (
        <Text size="sm" c="dimmed">None kept.</Text>
      ) : (
        <Stack gap={6}>
          {list.map((p) => (
            <Group key={p.id} justify="space-between" wrap="nowrap" gap="xs">
              <Text size="sm" lineClamp={2} title={p.sample.join("\n")}>{packageLabel(p)}</Text>
              <Group gap={4} wrap="nowrap">
                <Button size="compact-xs" variant="light" loading={busy === p.id} onClick={() => void restore(p.id)}>
                  Restore
                </Button>
                <Button size="compact-xs" variant="subtle" color="red" disabled={busy === p.id} onClick={() => void forget(p.id)}>
                  Delete
                </Button>
              </Group>
            </Group>
          ))}
        </Stack>
      )}
    </Card>
  );
}
