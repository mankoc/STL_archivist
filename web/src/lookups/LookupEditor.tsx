// One kind of value (tags, categories, …) as a list to edit, with its dialogs.
import {
  ActionIcon,
  Autocomplete,
  Button,
  Card,
  Checkbox,
  Group,
  Modal,
  Radio,
  ScrollArea,
  Select,
  Stack,
  Table,
  Text,
  TextInput,
} from "@mantine/core";
import { IconEdit, IconTrash } from "@tabler/icons-react";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";

import { api, type Schemas, unwrap } from "../api/client";
import { hasRole, useUser } from "../auth/user";
import { dialogOf, useDialog } from "../dialog";
import { SimilarModal } from "./SimilarModal";
import { count } from "../plural";
import { showError } from "../notify";
import { type Kind, KINDS, useRefreshLookups } from "./kinds";

type Row = Schemas["LookupRow"];

/** The lookup editor's dialogs, one at a time (`useDialog`). */
type Dialog =
  | { kind: "rename"; row: Row; to: string }
  | { kind: "delete"; row: Row; info: Schemas["DeleteInfo"] }
  | { kind: "deleteSelected" }
  /** Merging the two checked values; `keep` is the id kept. */
  | { kind: "merge"; keep: string }
  | { kind: "similar" };

/** The list of one kind: add, rename, merge and delete its values. */
export function LookupEditor({ kind }: { kind: Kind }) {
  const editor = hasRole(useUser(), "editor");
  const refresh = useRefreshLookups();
  const rows = useQuery({
    queryKey: ["lookups", kind],
    queryFn: async () => unwrap(await api.GET("/api/lookups/{kind}", { params: { path: { kind } } })),
  });
  const collections = useQuery({
    queryKey: ["lookups", "collection"],
    queryFn: async () => unwrap(await api.GET("/api/lookups/{kind}", { params: { path: { kind: "collection" } } })),
    enabled: kind === "subcollection",
  });
  const [search, setSearch] = useState("");
  const [checked, setChecked] = useState<number[]>([]);
  const [newName, setNewName] = useState("");
  const [newParent, setNewParent] = useState<string | null>(null);
  const { dialog, open, close } = useDialog<Dialog>();
  const renaming = dialogOf(dialog, "rename");
  const deleting = dialogOf(dialog, "delete");
  const merging = dialogOf(dialog, "merge");
  const [tagTarget, setTagTarget] = useState("");
  const unused = (rows.data ?? []).filter((r) => r.models === 0).length;

  const list = (rows.data ?? []).filter((r) => r.name.toLowerCase().includes(search.toLowerCase()));
  const byId = new Map((rows.data ?? []).map((r) => [r.id, r]));
  const label = (r: Row) => (r.collection ? `${r.name} (${r.collection})` : r.name);
  const act = async (f: () => Promise<unknown>) => {
    try {
      await f();
    } catch (err) {
      showError(err);
    }
    setChecked([]);
    await refresh();
  };

  return (
    <Stack maw={860}>
      <Group>
        <TextInput placeholder="Search" value={search} onChange={(e) => setSearch(e.currentTarget.value)} w={260} />
        {editor && (
          <Button variant="default" onClick={() => open({ kind: "similar" })}>
            Merge similar…
          </Button>
        )}
        {editor && checked.length === 2 && (
          <Button
            variant="light"
            onClick={() => open({ kind: "merge", keep: String(checked[0]) })}
          >
            Merge the two selected
          </Button>
        )}
        {editor && kind === "tag" && checked.length > 0 && (
          <Group gap="xs">
            <Autocomplete
              placeholder="Merge selected into…"
              value={tagTarget}
              onChange={setTagTarget}
              data={(rows.data ?? []).map((r) => r.name)}
              limit={30}
              w={220}
            />
            <Button
              variant="light"
              disabled={!tagTarget.trim()}
              onClick={() => act(async () => unwrap(await api.POST("/api/tags/merge", { body: { ids: checked, target: tagTarget } })))}
            >
              Merge tags
            </Button>
          </Group>
        )}
        {editor && checked.length > 0 && (
          <Button variant="light" color="red" onClick={() => open({ kind: "deleteSelected" })} data-testid="delete-selected">
            Delete {checked.length} selected
          </Button>
        )}
        {editor && unused > 0 && (
          <Button variant="subtle" color="red" onClick={() => act(async () => unwrap(await api.DELETE("/api/lookups/{kind}/unused", { params: { path: { kind } } })))}>
            Delete {unused} unused
          </Button>
        )}
      </Group>
      <LookupTable kind={kind} rows={list} editor={editor} checked={checked} onCheck={setChecked} onOpen={open} />
      {editor && (
        <Group align="flex-end">
          <TextInput label="New name" value={newName} onChange={(e) => setNewName(e.currentTarget.value)} data-testid="lookup-new-name" />
          {kind === "subcollection" && (
            <Select label="In collection" data={(collections.data ?? []).map((c) => c.name)} value={newParent} onChange={setNewParent} searchable />
          )}
          <Button
            disabled={!newName.trim() || (kind === "subcollection" && !newParent)}
            onClick={() =>
              act(async () => {
                unwrap(await api.POST("/api/lookups/{kind}", { params: { path: { kind } }, body: { name: newName, collection: newParent } }));
                setNewName("");
              })
            }
          >
            Add
          </Button>
        </Group>
      )}

      <Modal opened={renaming != null} onClose={() => close("rename")} title={`Rename ${renaming?.row.name ?? ""}`}>
        <Stack>
          <TextInput value={renaming?.to ?? ""} onChange={(e) => renaming && open({ ...renaming, to: e.currentTarget.value })} data-autofocus />
          <Button
            onClick={() => {
              const { row: r, to } = renaming!;
              close("rename");
              return act(async () => unwrap(await api.PATCH("/api/lookups/{kind}/{id}", { params: { path: { kind, id: r.id } }, body: { name: to } })));
            }}
          >
            Rename
          </Button>
        </Stack>
      </Modal>
      <Modal opened={deleting != null} onClose={() => close("delete")} title={`Delete ${deleting?.row.name ?? ""}`}>
        {deleting && (
          <Stack>
            <Text size="sm">
              {count(deleting.info.models, "model")} {deleting.info.models === 1 ? "loses" : "lose"} this value.
              {deleting.info.subcollections > 0 && ` Its ${count(deleting.info.subcollections, "subcollection")} ${deleting.info.subcollections === 1 ? "is" : "are"} deleted too.`}
            </Text>
            <Group justify="flex-end">
              <Button variant="default" onClick={() => close("delete")}>
                Cancel
              </Button>
              <Button
                color="red"
                data-testid="confirm-delete"
                onClick={() => {
                  const r = deleting.row;
                  close("delete");
                  return act(async () => unwrap(await api.DELETE("/api/lookups/{kind}/{id}", { params: { path: { kind, id: r.id } } })));
                }}
              >
                Delete
              </Button>
            </Group>
          </Stack>
        )}
      </Modal>
      <Modal opened={dialog?.kind === "deleteSelected"} onClose={() => close("deleteSelected")} title={`Delete ${checked.length} selected`}>
        <Stack>
          <Text size="sm">
            {((n) => `${count(n, "model")} ${n === 1 ? "loses" : "lose"} these values.`)(checked.reduce((n, id) => n + (byId.get(id)?.models ?? 0), 0))}
            {kind === "collection" && " Their subcollections are deleted too."}
          </Text>
          <Group justify="flex-end">
            <Button variant="default" onClick={() => close("deleteSelected")}>
              Cancel
            </Button>
            <Button
              color="red"
              data-testid="confirm-delete-selected"
              onClick={() => {
                const ids = checked;
                close("deleteSelected");
                return act(async () => {
                  for (const id of ids) unwrap(await api.DELETE("/api/lookups/{kind}/{id}", { params: { path: { kind, id } } }));
                });
              }}
            >
              Delete
            </Button>
          </Group>
        </Stack>
      </Modal>
      <SimilarModal kind={kind} label={KINDS.find((k) => k.kind === kind)!.label.toLowerCase()} opened={dialog?.kind === "similar"} onClose={() => close("similar")} onMerged={refresh} />
      <Modal opened={merging != null} onClose={() => close("merge")} title="Merge">
        <Stack>
          <Radio.Group label="Keep" value={merging?.keep ?? ""} onChange={(keep) => open({ kind: "merge", keep })}>
            <Stack gap="xs" mt="xs">
              {checked.map((id) => {
                const r = byId.get(id);
                return r ? <Radio key={id} value={String(id)} label={`${label(r)} — ${count(r.models, "model")}`} /> : null;
              })}
            </Stack>
          </Radio.Group>
          <Text size="xs" c="dimmed">
            The other one's models get the kept value, then it is deleted.
          </Text>
          <Button
            onClick={() => {
              const k = Number(merging!.keep);
              const remove = checked.find((id) => id !== k)!;
              close("merge");
              return act(async () => unwrap(await api.POST("/api/lookups/{kind}/merge", { params: { path: { kind } }, body: { keep: k, remove } })));
            }}
          >
            Merge
          </Button>
        </Stack>
      </Modal>
    </Stack>
  );
}

/** The values shown (`rows`), with a checkbox and the rename and delete buttons for editors; the
 * checked ones may include values the search hides. */
function LookupTable({ kind, rows, editor, checked, onCheck, onOpen }: {
  kind: Kind;
  rows: Row[];
  editor: boolean;
  checked: number[];
  onCheck: (ids: number[]) => void;
  onOpen: (dialog: Dialog) => void;
}) {
  const toggle = (id: number) => onCheck(checked.includes(id) ? checked.filter((x) => x !== id) : [...checked, id]);
  return (
    <Card withBorder p={0}>
      <ScrollArea h="60vh">
        <Table fz="sm" highlightOnHover stickyHeader verticalSpacing={4}>
          <Table.Thead>
            <Table.Tr>
              {editor && (
                <Table.Th w={36}>
                  <Checkbox
                    aria-label="Select all shown"
                    checked={rows.length > 0 && rows.every((r) => checked.includes(r.id))}
                    indeterminate={rows.some((r) => checked.includes(r.id)) && !rows.every((r) => checked.includes(r.id))}
                    onChange={(e) => onCheck(e.currentTarget.checked ? [...new Set([...checked, ...rows.map((r) => r.id)])] : checked.filter((id) => !rows.some((r) => r.id === id)))}
                  />
                </Table.Th>
              )}
              <Table.Th>Name</Table.Th>
              {kind === "subcollection" && <Table.Th>Collection</Table.Th>}
              <Table.Th w={90}>Models</Table.Th>
              {editor && <Table.Th w={80} />}
            </Table.Tr>
          </Table.Thead>
          <Table.Tbody>
            {rows.map((r) => (
              <Table.Tr key={r.id} data-testid="lookup-row">
                {editor && (
                  <Table.Td>
                    <Checkbox checked={checked.includes(r.id)} onChange={() => toggle(r.id)} aria-label={`Select ${r.name}`} />
                  </Table.Td>
                )}
                <Table.Td>{r.name}</Table.Td>
                {kind === "subcollection" && <Table.Td c="dimmed">{r.collection}</Table.Td>}
                <Table.Td>{r.models}</Table.Td>
                {editor && (
                  <Table.Td>
                    <Group gap={4} wrap="nowrap">
                      <ActionIcon
                        variant="subtle"
                        aria-label={`Rename ${r.name}`}
                        onClick={() => onOpen({ kind: "rename", row: r, to: r.name })}
                      >
                        <IconEdit size={16} />
                      </ActionIcon>
                      <ActionIcon
                        variant="subtle"
                        color="red"
                        aria-label={`Delete ${r.name}`}
                        onClick={async () => {
                          try {
                            const info = unwrap(await api.GET("/api/lookups/{kind}/{id}", { params: { path: { kind, id: r.id } } }));
                            onOpen({ kind: "delete", row: r, info });
                          } catch (err) {
                            showError(err);
                          }
                        }}
                      >
                        <IconTrash size={16} />
                      </ActionIcon>
                    </Group>
                  </Table.Td>
                )}
              </Table.Tr>
            ))}
          </Table.Tbody>
        </Table>
      </ScrollArea>
    </Card>
  );
}
