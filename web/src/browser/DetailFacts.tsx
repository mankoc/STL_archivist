// The details' Details tab: the model's fields, tags, description, link and path.
import { Anchor, Badge, Box, Group, SimpleGrid, Spoiler, Stack, Text, Tooltip } from "@mantine/core";

import { webHref } from "./cells";
import { detailFacts, type Fields, middlePath } from "./detail";

export function DetailFacts({ fields: f, path }: { fields: Fields; path: string }) {
  const tags = String(f.tags ?? "")
    .split(",")
    .map((t) => t.trim())
    .filter(Boolean);
  const link = webHref(typeof f.url === "string" ? f.url : null);
  const description = String(f.description ?? "").trim();
  return (
    <Stack gap="sm" data-testid="detail-facts">
      <SimpleGrid cols={2} spacing="md" verticalSpacing={8}>
        {detailFacts(f).map(([label, value]) => (
          <Box key={label} miw={0}>
            <Text size="xs" c="dimmed" tt="uppercase" fw={500} style={{ letterSpacing: "0.03em" }}>
              {label}
            </Text>
            <Text size="sm" style={{ overflowWrap: "anywhere" }}>
              {value}
            </Text>
          </Box>
        ))}
      </SimpleGrid>
      {tags.length > 0 && (
        <Group gap={4}>
          {tags.map((t) => (
            <Badge key={t} variant="light" size="sm" tt="none">
              {t}
            </Badge>
          ))}
        </Group>
      )}
      {description && (
        <Spoiler maxHeight={64} showLabel="More" hideLabel="Less">
          <Text size="sm" style={{ whiteSpace: "pre-line" }}>
            {description}
          </Text>
        </Spoiler>
      )}
      {link && (
        <Anchor href={link} target="_blank" rel="noreferrer" size="sm" style={{ overflowWrap: "anywhere" }}>
          {link}
        </Anchor>
      )}
      <Group gap={6} wrap="nowrap" pt={6} style={{ borderTop: "1px solid var(--mantine-color-default-border)" }}>
        <Tooltip label={path} multiline maw={360}>
          <Text size="xs" c="dimmed" style={{ flex: 1, minWidth: 0 }}>
            {middlePath(path)}
          </Text>
        </Tooltip>
      </Group>
    </Stack>
  );
}
