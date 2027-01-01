// The Library page without models to list: first steps on a new server, the
// way to the Libraries page, or a way out of filters that match nothing.
import { Button, Center, Loader, Paper, Stack, Text, Title } from "@mantine/core";
import { IconFilterOff, IconFolderPlus, IconLibrary } from "@tabler/icons-react";

import type { EmptyKind } from "./empty";

export function EmptyState({ kind, editor, onClear }: { kind: EmptyKind; editor: boolean; onClear: () => void }) {
  if (kind === "loading") {
    return (
      <Center p="xl">
        <Loader size="sm" />
      </Center>
    );
  }
  if (kind === "filtered") {
    return (
      <Center p="xl" data-testid="empty-filtered">
        <Stack align="center" gap="sm">
          <Text c="dimmed">No models match the filters and the search.</Text>
          <Button size="xs" variant="light" leftSection={<IconFilterOff size={14} />} onClick={onClear} data-testid="empty-clear">
            Clear filters and search
          </Button>
        </Stack>
      </Center>
    );
  }
  if (kind === "limited") {
    return (
      <Center p="xl" data-testid="empty-limited">
        <Text c="dimmed">This account sees part of the library, and no model is in that part now. An administrator chooses it.</Text>
      </Center>
    );
  }
  const first = kind === "no-libraries";
  return (
    <Center p="xl" data-testid={first ? "welcome" : "empty-library"}>
      <Paper withBorder p="lg" maw={460}>
        <Stack gap="sm">
          <Title order={4}>{first ? "Welcome to StlArchivist" : "No models yet"}</Title>
          <Text size="sm">
            {first
              ? "A library is a folder of model archives (.zip, .7z, .rar). Add one, and StlArchivist reads each archive: its files, pictures and the creator, title and other details its path gives."
              : "The libraries have no models yet: crawl them on the Libraries page to read their archives."}
          </Text>
          {editor ? (
            <Button
              component="a"
              href={first ? "#/libraries/add" : "#/libraries"}
              leftSection={first ? <IconFolderPlus size={16} /> : <IconLibrary size={16} />}
              style={{ alignSelf: "flex-start" }}
              data-testid="empty-action"
            >
              {first ? "Add library" : "Open Libraries"}
            </Button>
          ) : (
            <Text size="sm" c="dimmed">
              An editor or administrator can {first ? "add a library" : "crawl them"}.
            </Text>
          )}
        </Stack>
      </Paper>
    </Center>
  );
}
