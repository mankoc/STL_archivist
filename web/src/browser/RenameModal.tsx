// Rename to match pattern: give the selected archives, each in its own folder, the
// name their folder's path pattern builds from the model's data, after a preview.
import { Alert, Badge, Button, Code, Group, Loader, Modal, Stack, Table, Text } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";

import { api, unwrap } from "../api/client";
import { useShortPath } from "../paths";
import { archives, renamePlan } from "./patterns";
import classes from "./SortModal.module.css";
import { errorText } from "../notify";
import { postJob } from "../jobs/queries";

/** Rows shown of each kind: a whole library can be selected. */
const SHOWN = 200;

export function RenameModal({ ids, onClose }: { ids: number[]; onClose: () => void }) {
  const short = useShortPath();
  // Always asked again: the files and the models' data change.
  const preview = useQuery({
    queryKey: ["rename-preview", ids],
    queryFn: async () => unwrap(await api.POST("/api/sort/rename-preview", { body: { ids } })),
    gcTime: 0,
    staleTime: 0,
  });
  const [error, setError] = useState<string | null>(null);
  const plan = preview.data && renamePlan(preview.data);

  const rename = async () => {
    try {
      await postJob({ kind: "rename_files", ids: plan!.renames.map((r) => r.id) });
      notifications.show({ message: "Renaming the archives: follow it on the Jobs page" });
      onClose();
    } catch (err) {
      setError(errorText(err));
    }
  };

  return (
    <Modal opened onClose={onClose} title={`Rename ${archives(ids.length)} to match the pattern`} size="xl" classNames={{ content: classes.content, body: classes.body }}>
      <Stack className={classes.stack}>
        {(error ?? preview.error) && <Alert color="red">{error ?? (preview.error as Error).message}</Alert>}
        {preview.isLoading && <Loader size="sm" />}
        {plan && (
          <>
            <Group justify="space-between">
              <Text size="sm" data-testid="rename-summary">{plan.summary}</Text>
              <Button onClick={rename} disabled={plan.renames.length === 0} data-testid="rename-files">
                Rename {archives(plan.renames.length)}
              </Button>
            </Group>
            {plan.renames.length + plan.left.length > 0 && (
              <div className={classes.rows}>
                <Table fz="xs" striped data-testid="rename-rows">
                  <Table.Tbody>
                    {plan.renames.slice(0, SHOWN).map((r) => (
                      <Table.Tr key={r.id}>
                        <Table.Td style={{ wordBreak: "break-word" }}>
                          <Text size="xs" c="dimmed" title={r.folder}>{short(r.folder)}</Text>
                          {r.from}
                        </Table.Td>
                        <Table.Td style={{ wordBreak: "break-word" }}>
                          <Code fz="xs">{r.pattern}</Code>
                          <div>
                            {r.to} {r.numbered && <Badge size="xs" color="yellow">name taken: numbered</Badge>}
                          </div>
                        </Table.Td>
                      </Table.Tr>
                    ))}
                    <More n={plan.renames.length - SHOWN} what="to rename" />
                    {plan.left.slice(0, SHOWN).map((r) => (
                      <Table.Tr key={r.id}>
                        <Table.Td style={{ wordBreak: "break-word" }}>
                          <Text size="xs" c="dimmed" title={r.folder}>{short(r.folder)}</Text>
                          {r.from}
                        </Table.Td>
                        <Table.Td><Text size="xs" c="orange">Not renamed: {r.to}</Text></Table.Td>
                      </Table.Tr>
                    ))}
                    <More n={plan.left.length - SHOWN} what="not renamed" />
                  </Table.Tbody>
                </Table>
              </div>
            )}
          </>
        )}
        <Text size="xs" c="dimmed">
          Archives stay in their folders. Every file is renamed, or none: if one fails, the others get their old names back. Needs
          “Allow Sort files” in Settings → Archive files.
        </Text>
      </Stack>
    </Modal>
  );
}

function More({ n, what }: { n: number; what: string }) {
  if (n <= 0) return null;
  return (
    <Table.Tr>
      <Table.Td colSpan={2}><Text size="xs" c="dimmed">…and {n.toLocaleString()} more {what}</Text></Table.Td>
    </Table.Tr>
  );
}
