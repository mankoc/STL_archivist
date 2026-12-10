// How many archives' names are not the ones the path pattern being typed gives (or, without
// a folder, the stored patterns of every library), with a few examples.
import { Code, Stack, Text } from "@mantine/core";
import { useDebouncedValue } from "@mantine/hooks";
import { useQuery } from "@tanstack/react-query";

import { api, unwrap } from "../api/client";
import { nameCheckText } from "./patterns";

export function NameCheck({ folder, pattern = "", below = false }: { folder?: string; pattern?: string; below?: boolean }) {
  const [typed] = useDebouncedValue(pattern.trim(), 250);
  const q = useQuery({
    queryKey: ["name-check", folder ?? null, typed, below],
    queryFn: async () =>
      unwrap(await api.GET("/api/libraries/name-check", { params: { query: folder === undefined ? {} : { folder, pattern: typed, below } } })),
    placeholderData: (previous) => previous,
    retry: false,
  });
  if (!q.data) return null;
  return (
    <Stack gap={4} data-testid="name-check">
      <Text size="xs" c={q.data.mismatched + q.data.missing > 0 ? "orange" : "dimmed"}>{nameCheckText(q.data)}</Text>
      {folder !== undefined && q.data.examples.map((e) => (
        <Text key={e.path} size="xs" c="dimmed" style={{ overflowWrap: "anywhere" }}>
          <Code>{e.path}</Code> should be named <Code>{e.expected}</Code>
        </Text>
      ))}
      {folder !== undefined && !q.data.enabled && q.data.checked > 0 && (
        <Text size="xs" c="dimmed">No warnings are raised: the file name check is off in Settings → Library → Warnings.</Text>
      )}
    </Stack>
  );
}
