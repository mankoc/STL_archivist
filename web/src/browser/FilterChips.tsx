// The active filters above the table, each with ×; a click on its text opens
// its section in the filter pane. No row while nothing is filtered.
import { Button, CloseButton, Group, Text, Tooltip, UnstyledButton } from "@mantine/core";

import type { Chip } from "./chips";
import classes from "./FilterChips.module.css";

export function FilterChips({ chips, onRemove, onOpen, onClearAll }: {
  chips: Chip[];
  onRemove: (chip: Chip) => void;
  /** Open the chip's section in the filter pane (the search chip focuses the search). */
  onOpen: (chip: Chip) => void;
  onClearAll: () => void;
}) {
  if (chips.length === 0) return null;
  return (
    <Group gap={6} px="xs" py={6} className={classes.row} data-testid="filter-chips">
      {chips.map((c) => (
        <span key={c.key} className={classes.chip} data-tone={c.tone} data-testid="filter-chip">
          <Tooltip label={c.section ? "Show in the filter pane" : "Edit the search"} openDelay={500}>
            <UnstyledButton className={classes.text} onClick={() => onOpen(c)}>
              <Text span size="xs" className={classes.field}>
                {c.field}:
              </Text>{" "}
              <Text span size="xs" fw={600}>
                {c.value}
              </Text>
            </UnstyledButton>
          </Tooltip>
          <CloseButton size="xs" variant="transparent" className={classes.close} onClick={() => onRemove(c)} aria-label={`Remove the filter ${c.field}: ${c.value}`} />
        </span>
      ))}
      <Button size="compact-xs" variant="subtle" onClick={onClearAll} data-testid="chips-clear">
        Clear all
      </Button>
    </Group>
  );
}
