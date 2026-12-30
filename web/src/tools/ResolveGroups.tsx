// Resolve duplicate groups: per group, keep one archive and delete the others in one job;
// a rule preselects the one to keep, and "Apply to all groups" shows the whole plan first.
import { Anchor, Badge, Box, Button, Card, Group, Modal, Pagination, Radio, ScrollArea, Select, Stack, Table, Text } from "@mantine/core";
import { useQuery } from "@tanstack/react-query";
import { useMemo, useState } from "react";

import { api, type Schemas, unwrap } from "../api/client";
import { formatSize } from "../format";
import { PathText } from "../PathText";
import { count } from "../plural";
import { deletionLabel, KEEP_RULES, type KeepRule, type Member, pageCount, pageOf, type Resolution, resolve } from "./duplicates";

type Row = Schemas["Row"];

/** Most rows one `/api/models/rows` request takes. */
const ROWS_PER_REQUEST = 2000;
/** Groups on a page (each a card). */
const GROUPS_PER_PAGE = 20;

/** Deletes archives of the groups, and tells how that goes. */
export type GroupRemover = {
  shown: boolean;
  blocked: string | null;
  /** Where deleted archives go, or null when they are deleted for good. */
  trash: string | null;
  state: (id: number) => { state: "deleting" | "deleted" | "failed"; message?: string } | null;
  /** Delete the archives of `ids` in one job. */
  removeMany: (ids: number[]) => Promise<void>;
};

/** The table rows of `ids`, by id ("rows" keys reload when the library changes). */
function useMembers(ids: number[]) {
  return useQuery({
    queryKey: ["rows", "duplicate-groups", ids],
    queryFn: async () => {
      const out = new Map<number, Row>();
      for (let i = 0; i < ids.length; i += ROWS_PER_REQUEST) {
        const { rows } = unwrap(await api.POST("/api/models/rows", { body: { ids: ids.slice(i, i + ROWS_PER_REQUEST) } }));
        for (const r of rows) out.set(r.id, r);
      }
      return out;
    },
    enabled: ids.length > 0,
    placeholderData: (previous) => previous,
  });
}

export function ResolveGroups({ groups, remover, onCompare }: { groups: number[][]; remover: GroupRemover; onCompare: (ids: number[]) => void }) {
  const ids = useMemo(() => [...new Set(groups.flat())], [groups]);
  const members = useMembers(ids);
  const rows = useMemo(() => members.data ?? new Map<number, Row>(), [members.data]);
  const [rule, setRule] = useState<KeepRule>("largest");
  const [library, setLibrary] = useState<number | null>(null);
  const [chosen, setChosen] = useState<ReadonlyMap<number, number>>(new Map());
  const [page, setPage] = useState(1);
  const [asking, setAsking] = useState<Resolution[] | null>(null);
  // Archives already deleted leave their group; a group of one is resolved.
  const live = useMemo(
    () => groups.map((g) => g.filter((id) => remover.state(id)?.state !== "deleted" && rows.has(id))).filter((g) => g.length > 1),
    [groups, rows, remover],
  );
  const plan = useMemo(() => resolve(live, rows as ReadonlyMap<number, Member>, rule, library, chosen), [live, rows, rule, library, chosen]);
  const byGroup = new Map(plan.map((r) => [Math.min(r.keep, ...r.remove), r]));
  const libraries = useMemo(() => [...new Map([...rows.values()].map((r) => [r.library_id, r.library])).entries()], [rows]);
  if (members.isLoading) return <Text size="sm" c="dimmed">Reading the archives of {count(groups.length, "group")}…</Text>;

  const confirm = async () => {
    const remove = asking?.flatMap((r) => r.remove) ?? [];
    setAsking(null);
    if (remove.length) await remover.removeMany(remove);
  };
  return (
    <Stack gap="xs">
      <Group gap="sm" align="flex-end">
        <Select size="xs" w={250} label="Keep" data={KEEP_RULES} value={rule} allowDeselect={false}
          onChange={(v) => { setRule(v as KeepRule); setChosen(new Map()); }} data-testid="keep-rule" />
        {rule === "library" && (
          <Select size="xs" w={200} label="Library" placeholder="Choose one" data={libraries.map(([id, name]) => ({ value: String(id), label: name }))}
            value={library == null ? null : String(library)} onChange={(v) => setLibrary(v == null ? null : Number(v))} />
        )}
        {remover.shown && (
          <Button size="xs" color="red" variant="light" disabled={!plan.length || remover.blocked != null} title={remover.blocked ?? undefined}
            onClick={() => setAsking(plan)} data-testid="resolve-all">
            Apply to all {count(plan.length, "group")}…
          </Button>
        )}
        <Text size="xs" c="dimmed">{count(live.length, "group")} left to resolve</Text>
        {pageCount(live.length, GROUPS_PER_PAGE) > 1 && (
          <Pagination size="sm" ml="auto" total={pageCount(live.length, GROUPS_PER_PAGE)} value={page} onChange={setPage} />
        )}
      </Group>
      {pageOf(live, page, GROUPS_PER_PAGE).map((g) => {
        const key = Math.min(...g);
        const r = byGroup.get(key);
        return (
          <Card key={key} withBorder p="xs" data-testid="resolve-group">
            <Radio.Group value={r ? String(r.keep) : null} onChange={(v) => setChosen((c) => new Map(c).set(g[0], Number(v)))}>
              <Table fz="sm" verticalSpacing={2}>
                <Table.Tbody>
                  {g.map((id) => {
                    const m = rows.get(id)!;
                    const d = remover.state(id);
                    return (
                      <Table.Tr key={id}>
                        <Table.Td w={70}>
                          <Radio value={String(id)} label="Keep" size="xs" aria-label={`Keep ${m.title || id}`} />
                        </Table.Td>
                        <Table.Td>
                          <Box style={{ minWidth: 0 }}>
                            <Anchor size="sm" component="button" onClick={() => onCompare([id])}>{m.title || "(untitled)"}</Anchor>
                            {m.archive_path && <PathText size="xs" c="dimmed" path={m.archive_path} />}
                            {d && <Text size="xs" c={d.state === "failed" ? "red" : "dimmed"}>{deletionLabel(d)}</Text>}
                          </Box>
                        </Table.Td>
                        <Table.Td w={90}><Text size="xs">{formatSize(m.archive_size)}</Text></Table.Td>
                        <Table.Td w={80}><Text size="xs">{count(m.images, "image")}</Text></Table.Td>
                        <Table.Td w={140}><Text size="xs" c="dimmed">{m.library}</Text></Table.Td>
                        <Table.Td w={90}>{m.is_missing && <Badge size="xs" color="gray">missing</Badge>}</Table.Td>
                      </Table.Tr>
                    );
                  })}
                </Table.Tbody>
              </Table>
            </Radio.Group>
            <Group justify="flex-end" gap="xs" mt={4}>
              <Button size="compact-xs" variant="light" onClick={() => onCompare(g.slice(0, 3))}>Compare</Button>
              {remover.shown && r && (
                <Button size="compact-xs" color="red" variant="light" disabled={remover.blocked != null} title={remover.blocked ?? undefined}
                  onClick={() => setAsking([r])} data-testid="resolve-group-delete">
                  Keep the chosen one, delete {count(r.remove.length, "other")}…
                </Button>
              )}
            </Group>
          </Card>
        );
      })}
      <Modal opened={asking != null} onClose={() => setAsking(null)} title="Delete duplicate archives" size="lg">
        {asking && (
          <Stack>
            <Text size="sm">
              Delete {count(asking.reduce((n, r) => n + r.remove.length, 0), "archive file")} of {count(asking.length, "group")} and remove their
              models from the library? Each group keeps the one marked.
            </Text>
            <ScrollArea.Autosize mah={320}>
              <Table fz="xs" verticalSpacing={2} data-testid="resolve-review">
                <Table.Thead>
                  <Table.Tr><Table.Th>Kept</Table.Th><Table.Th w={90}>Deleted</Table.Th></Table.Tr>
                </Table.Thead>
                <Table.Tbody>
                  {asking.map((r) => (
                    <Table.Tr key={r.keep}>
                      <Table.Td>{rows.get(r.keep)?.title || `#${r.keep}`}</Table.Td>
                      <Table.Td>{r.remove.length}</Table.Td>
                    </Table.Tr>
                  ))}
                </Table.Tbody>
              </Table>
            </ScrollArea.Autosize>
            <Text size="sm">
              {remover.trash ? `The files are moved to the trash folder (${remover.trash}).` : "The files are deleted for good: the trash folder is turned off in Settings → Archive files."}
            </Text>
            <Group justify="flex-end">
              <Button variant="default" onClick={() => setAsking(null)}>Cancel</Button>
              <Button color="red" data-autofocus data-testid="confirm-resolve" onClick={() => void confirm()}>Delete files</Button>
            </Group>
          </Stack>
        )}
      </Modal>
    </Stack>
  );
}
