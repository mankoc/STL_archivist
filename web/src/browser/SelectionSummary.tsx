// The details pane with several models selected: how many, their pictures,
// warnings, creators and size, and what can be done with them.
import { Anchor, Button, Group, Image, Menu, SimpleGrid, Stack, Text, Title } from "@mantine/core";
import { IconChevronDown, IconEdit } from "@tabler/icons-react";
import { useQuery } from "@tanstack/react-query";

import { api, unwrap } from "../api/client";
import { formatSize } from "../format";
import { count } from "../plural";
import { type ModelActionHandlers, ModelActionItems } from "./ModelActions";
import { keyOf } from "./shortcuts";
import { someNames, summarise } from "./summary";

/** Models the summary reads (the rest are counted only). */
const READ = 100;
const PICTURES = 12;

export function SelectionSummary({ ids, editor, actions, onShowCurrent }: {
  ids: number[];
  editor: boolean;
  actions: ModelActionHandlers;
  /** Show the last clicked model's details instead. */
  onShowCurrent?: () => void;
}) {
  const read = ids.slice(0, READ);
  const rows = useQuery({
    queryKey: ["rows", read],
    queryFn: async () => unwrap(await api.POST("/api/models/rows", { body: { ids: read } })).rows,
    staleTime: 30_000,
  });
  const pictures = useQuery({
    queryKey: ["grid", "summary", read.slice(0, PICTURES)],
    queryFn: async () => unwrap(await api.POST("/api/views/grid", { body: { ids: read.slice(0, PICTURES) } })),
    staleTime: 30_000,
  });
  const s = rows.data ? summarise(rows.data) : null;
  const partial = ids.length > READ ? ` (of the first ${READ})` : "";
  return (
    <Stack gap="sm" p="sm" style={{ height: "100%", overflowY: "auto" }} data-testid="selection-summary">
      <Title order={4}>{count(ids.length, "model")} selected</Title>
      <SimpleGrid cols={4} spacing={6}>
        {(pictures.data ?? []).map((c) =>
          c.thumbnail ? <Image key={c.id} src={c.thumbnail} radius="sm" h={64} fit="cover" alt={c.title ?? ""} title={c.title ?? undefined} /> : null,
        )}
      </SimpleGrid>
      {s && (
        <Stack gap={4}>
          <Text size="sm">{s.warned ? `${count(s.warned, "model")} with warnings${partial}` : `No warnings${partial}`}</Text>
          <Text size="sm">
            Creators: {s.creators.length ? someNames(s.creators) : "none"}
            {s.noCreator && s.creators.length ? `; ${s.noCreator} without` : ""}
          </Text>
          <Text size="sm">Size: {formatSize(s.size)}{partial}</Text>
        </Stack>
      )}
      {editor && (
        <Group gap="xs">
          <Button size="xs" leftSection={<IconEdit size={14} />} onClick={actions.massEdit} data-testid="summary-mass-edit">
            Mass edit · {keyOf("massEdit")}
          </Button>
          <Menu position="bottom-start">
            <Menu.Target>
              <Button size="xs" variant="default" rightSection={<IconChevronDown size={14} />}>
                Actions
              </Button>
            </Menu.Target>
            <Menu.Dropdown>
              <ModelActionItems ids={ids} where="toolbar" editor={editor} on={actions} />
            </Menu.Dropdown>
          </Menu>
        </Group>
      )}
      {onShowCurrent && (
        <Anchor component="button" size="xs" ta="left" onClick={onShowCurrent}>
          Show the last clicked model
        </Anchor>
      )}
      <Text size="xs" c="dimmed">
        Esc clears the selection; ? lists the keys.
      </Text>
    </Stack>
  );
}
