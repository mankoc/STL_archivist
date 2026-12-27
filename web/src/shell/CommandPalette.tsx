// The command palette: Ctrl+K anywhere (palette.ts has its entries).
import { Badge, Group, Text } from "@mantine/core";
import { useDebouncedValue } from "@mantine/hooks";
import { notifications } from "@mantine/notifications";
import { Spotlight, type SpotlightActionData, type SpotlightActionGroupData } from "@mantine/spotlight";
import { IconSearch } from "@tabler/icons-react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";

import { api, unwrap } from "../api/client";
import { EMPTY } from "../browser/filters";
import { useUser } from "../auth/user";
import { PALETTE_KEY } from "../browser/shortcuts";
import { addJob, type Job } from "../jobs/jobs";
import { modelHash, type PaletteItem, type PaletteRun, paletteItems } from "./palette";

/** Models listed for a query. */
const MODELS = 8;

export function CommandPalette() {
  const user = useUser();
  const queryClient = useQueryClient();
  const [query, setQuery] = useState("");
  const [debounced] = useDebouncedValue(query.trim(), 250);
  const libraries = useQuery({ queryKey: ["libraries"], queryFn: async () => unwrap(await api.GET("/api/libraries")), enabled: user.role !== "viewer" });
  const models = useQuery({
    queryKey: ["palette", debounced],
    enabled: debounced.length >= 2,
    queryFn: async () => {
      const { ids } = unwrap(await api.POST("/api/models/ids", { body: { filter: EMPTY, search: debounced, search_fields: [], fuzzy: true, sort: null } }));
      if (ids.length === 0) return [];
      return unwrap(await api.POST("/api/models/rows", { body: { ids: ids.slice(0, MODELS) } })).rows;
    },
  });
  const folders = (libraries.data ?? []).flatMap((l) => l.folders.map((f) => ({ library: l.folders.length > 1 ? `${l.name} (${f.name})` : l.name, root: f.root })));
  const found = debounced.length >= 2 && debounced === query.trim() ? (models.data ?? []) : [];
  const items = paletteItems(user.role, query, folders, found.map((r) => ({ id: r.id, title: r.title ?? "", creator: r.creator })));

  const run = async (r: PaletteRun) => {
    if ("go" in r) location.hash = r.go;
    else if ("model" in r) location.hash = modelHash(r.model);
    else {
      try {
        const job = unwrap(await api.POST("/api/jobs", { body: r.job }));
        queryClient.setQueryData<Job[]>(["jobs"], (old) => addJob(old, job));
        notifications.show({ title: r.title, message: "Started: follow it on the Jobs page." });
      } catch (err) {
        notifications.show({ color: "red", title: "Could not start", message: (err as Error).message });
      }
    }
  };
  const action = (i: PaletteItem): SpotlightActionData => ({
    id: i.id,
    label: i.label,
    description: i.description,
    onClick: () => void run(i.run),
    rightSection: i.keys ? (
      <Badge variant="default" size="sm" radius="sm">
        {i.keys}
      </Badge>
    ) : undefined,
  });
  const groups: SpotlightActionGroupData[] = (["Pages", "Actions", "Search", "Models"] as const)
    .map((g) => ({ group: g, actions: items.filter((i) => i.group === g).map(action) }))
    .filter((g) => g.actions.length > 0);

  return (
    <Spotlight
      actions={groups}
      query={query}
      onQueryChange={setQuery}
      // palette.ts already matched them: the models by the server's search, the rest by words.
      filter={(_, actions) => actions}
      shortcut={PALETTE_KEY}
      limit={40}
      scrollable
      maxHeight={480}
      highlightQuery
      nothingFound={
        <Group justify="center" gap="xs">
          <Text size="sm" c="dimmed">
            Nothing matches
          </Text>
        </Group>
      }
      searchProps={{ leftSection: <IconSearch size={18} />, placeholder: "Go to a page, run an action, or find a model…" }}
    />
  );
}
