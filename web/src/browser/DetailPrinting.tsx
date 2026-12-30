// The details' printing row: the rating, the print queue and the prints made.
import { ActionIcon, Badge, Button, Group, Rating, Text, Tooltip } from "@mantine/core";
import { IconCheck, IconPrinter, IconX } from "@tabler/icons-react";
import { useQueryClient } from "@tanstack/react-query";

import { type PrintChange, setPrintMarks } from "./marks";
import { localDay, printedText } from "./printing";
import { type Fields } from "./detail";

export function DetailPrinting({ id, fields: f, editor }: { id: number; fields: Fields; editor: boolean }) {
  const queryClient = useQueryClient();
  // Shown at once by the refreshed details, no notification.
  const mark = (change: PrintChange) => void setPrintMarks(queryClient, [id], change, true);
  return (
    <Group gap="xs" wrap="wrap" data-testid="detail-printing">
      <Rating
        size="sm"
        value={typeof f.rating === "number" ? f.rating : 0}
        readOnly={!editor}
        onChange={(v) => mark({ rating: v })}
        aria-label="Rating"
      />
      {editor && typeof f.rating === "number" && (
        <Tooltip label="Clear the rating">
          <ActionIcon size="xs" variant="subtle" color="gray" onClick={() => mark({ rating: 0 })} aria-label="Clear the rating">
            <IconX size={12} />
          </ActionIcon>
        </Tooltip>
      )}
      {editor && (
        <>
          <Button
            size="compact-xs"
            variant={f.to_print === 1 ? "filled" : "light"}
            leftSection={<IconPrinter size={12} />}
            onClick={() => mark({ queue: f.to_print === 1 ? "remove" : "add" })}
            data-testid="detail-print-queue"
          >
            {f.to_print === 1 ? "In the print queue" : "Add to print queue"}
          </Button>
          <Button size="compact-xs" variant="light" leftSection={<IconCheck size={12} />} onClick={() => mark({ printed_on: localDay() })} data-testid="detail-printed">
            Printed
          </Button>
        </>
      )}
      {!editor && f.to_print === 1 && (
        <Badge variant="light" tt="none" leftSection={<IconPrinter size={12} />}>
          In the print queue
        </Badge>
      )}
      <Text size="xs" c="dimmed">
        {printedText(typeof f.printed_count === "number" ? f.printed_count : 0, typeof f.last_printed === "string" ? f.last_printed : null)}
      </Text>
    </Group>
  );
}
