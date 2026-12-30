// A row of the filter pane: a value with its count, its filter mark, and an arrow when it has
// values below it.
import { ActionIcon, Box, Group, Text, UnstyledButton } from "@mantine/core";
import { IconChevronDown, IconChevronRight, IconFilter, IconMinus, IconPlus } from "@tabler/icons-react";
import type { MouseEvent, ReactNode } from "react";

import { TREE_STEP, TreeLines } from "../TreeLines";
import { TOP, type Trail } from "../treeTrails";
import { type markOf, rowClick } from "./filters";
import classes from "./FilterPane.module.css";

/** A row's filter mark, clickable: + include, − exclude; a faint funnel on a row
 * with children (whose own click opens it) while it filters nothing. */
function MarkIcon({ mark, expandable, onClick }: { mark: ReturnType<typeof markOf>; expandable: boolean; onClick?: () => void }) {
  const icon =
    mark === "include" ? <IconPlus size={14} color="var(--mantine-color-green-6)" />
    : mark === "exclude" ? <IconMinus size={14} color="var(--mantine-color-red-6)" />
    : expandable ? <IconFilter size={12} />
    : null;
  if (!icon) return <Box w={14} />;
  return (
    <ActionIcon
      size={14}
      variant="transparent"
      color="gray"
      component="span"
      className={mark ? undefined : classes.unmarked}
      onClick={(e: MouseEvent) => {
        e.stopPropagation();
        onClick?.();
      }}
      onDoubleClick={(e: MouseEvent) => e.stopPropagation()}
      aria-label="Filter: include, exclude, off"
      title="Filter: include, exclude, off (or double-click the row)"
    >
      {icon}
    </ActionIcon>
  );
}

/** The indent of a row at the top, in pixels. */
const EDGE = 8;

export function ValueRow(props: {
  label: ReactNode;
  count: number | undefined;
  mark: ReturnType<typeof markOf>;
  /** Filter by the value (cycle its mark); none on a row that only opens. */
  onClick?: () => void;
  onContextMenu?: (e: MouseEvent) => void;
  /** Where the row is in a tree. */
  trail?: Trail;
  /** The row has children: whether they show, and showing or hiding them. */
  expand?: { open: boolean; onToggle: () => void };
  /** The Folders tab: a click chooses the row (no filter mark); `chosen` marks it. */
  onChoose?: () => void;
  chosen?: boolean;
}) {
  const { expand, trail = TOP } = props;
  // The branch ends at the arrow, or where the filter mark or the label begins.
  const reach = expand ? 0 : props.onChoose || props.mark ? 18 : 36;
  return (
    <UnstyledButton
      className={classes.value}
      data-mark={props.mark}
      data-chosen={props.chosen || undefined}
      onClick={(e: MouseEvent) => {
        if (props.onChoose) return props.onChoose();
        const action = rowClick(e.detail, expand != null);
        if (action === "toggle") expand?.onToggle();
        if (action === "filter") props.onClick?.();
      }}
      onDoubleClick={props.onChoose ? undefined : expand && props.onClick}
      onContextMenu={props.onContextMenu && ((e: MouseEvent) => {
        e.preventDefault();
        props.onContextMenu?.(e);
      })}
      style={{
        position: "relative",
        paddingLeft: EDGE + trail.length * TREE_STEP,
        background: props.chosen ? "var(--mantine-primary-color-light)" : undefined,
      }}
      aria-current={props.chosen || undefined}
    >
      <TreeLines trail={trail} start={EDGE + 8 /* half the arrow */} reach={EDGE + reach} />
      <Group gap={6} wrap="nowrap">
        {expand ? <Toggle open={expand.open} onClick={expand.onToggle} /> : <Box w={16} />}
        {!props.onChoose && <MarkIcon mark={props.mark} expandable={expand != null && props.onClick != null} onClick={props.onClick} />}
        <Text size="sm" truncate flex={1}>
          {props.label}
        </Text>
        {props.count !== undefined && (
          <Text size="xs" c="dimmed">
            {props.count}
          </Text>
        )}
      </Group>
    </UnstyledButton>
  );
}

function Toggle({ open, onClick }: { open: boolean; onClick: () => void }) {
  return (
    <ActionIcon
      size={16}
      variant="transparent"
      component="span"
      onClick={(e: MouseEvent) => {
        e.stopPropagation();
        onClick();
      }}
      onDoubleClick={(e: MouseEvent) => e.stopPropagation()}
      aria-label={open ? "Collapse" : "Expand"}
    >
      {open ? <IconChevronDown size={12} /> : <IconChevronRight size={12} />}
    </ActionIcon>
  );
}
