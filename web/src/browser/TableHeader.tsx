// The model table's header: select all, and a cell for each column to sort by it, move it (its grip) or resize it.
import { Checkbox, Group, Text, Tooltip, UnstyledButton } from "@mantine/core";
import { IconChevronDown, IconChevronUp, IconGripVertical } from "@tabler/icons-react";
import { flexRender } from "@tanstack/react-table";
import { type ReactNode, useRef, useState } from "react";

import classes from "./ModelTable.module.css";
import type { Column, Sort } from "./ModelTable";
import type { Header } from "@tanstack/react-table";

/** The widths of the checkbox column and of the corner. */
export const CHECK_WIDTH = 34;
const CORNER_WIDTH = 32;

/** How much of the list is selected, and what selects all or none of it. */
export interface SelectAll {
  coverage: "none" | "some" | "all";
  onAll: (all: boolean) => void;
}

/** `columns` are the shown ones, in the order of `headers`; `width` is that of the rows. The rest as in `ModelTable`. */
export function TableHeader({ headers, columns, width, sort, onSort, onMoveColumn, checkboxes, corner }: {
  headers: Header<number, unknown>[];
  columns: Column[];
  width: number;
  sort: Sort | null;
  onSort: (sort: Sort | null) => void;
  onMoveColumn?: (from: string, to: string) => void;
  checkboxes?: SelectAll;
  corner?: ReactNode;
}) {
  // Moving a column (dragged by its grip): the one dragged, and the one it would take the place of.
  const dragged = useRef<string | null>(null);
  const [dropOn, setDropOn] = useState<string | null>(null);
  const sortOf = (c: Column) => (sort?.column === c.sortKey ? sort : null);
  const clickHeader = (c: Column) => {
    if (!c.sortKey) return;
    const current = sortOf(c);
    // ascending → descending → unsorted (id order)
    onSort(!current ? { column: c.sortKey, descending: false } : !current.descending ? { column: c.sortKey, descending: true } : null);
  };
  return (
    <div className={classes.header} style={{ width: width + (corner ? CORNER_WIDTH : 0), minWidth: "100%" }}>
      {checkboxes && (
        <div className={`${classes.headerCell} ${classes.check}`} style={{ width: CHECK_WIDTH }}>
          <Checkbox
            size="xs"
            aria-label={checkboxes.coverage === "all" ? "Select none" : "Select all"}
            checked={checkboxes.coverage === "all"}
            indeterminate={checkboxes.coverage === "some"}
            onChange={() => checkboxes.onAll(checkboxes.coverage !== "all")}
            data-testid="select-all-checkbox"
          />
        </div>
      )}
      {headers.map((h, i) => {
        const c = columns[i];
        const sorted = sortOf(c);
        return (
          <div
            key={h.id}
            className={classes.headerCell}
            style={{ width: h.getSize() }}
            data-drop={dropOn === c.id || undefined}
            onDragOver={(e) => {
              if (!dragged.current || dragged.current === c.id) return;
              e.preventDefault();
              setDropOn(c.id);
            }}
            onDragLeave={() => setDropOn((d) => (d === c.id ? null : d))}
            onDrop={(e) => {
              e.preventDefault();
              const from = dragged.current;
              dragged.current = null;
              setDropOn(null);
              if (from && from !== c.id) onMoveColumn?.(from, c.id);
            }}
            onDragEnd={() => {
              dragged.current = null;
              setDropOn(null);
            }}
          >
            {onMoveColumn && (
              <Tooltip label="Drag onto another column to move this one there" openDelay={400}>
                <span
                  className={classes.grip}
                  draggable
                  aria-label={`Move the ${c.header} column`}
                  data-testid="column-grip"
                  onDragStart={(e) => {
                    dragged.current = c.id;
                    e.dataTransfer.effectAllowed = "move";
                    e.dataTransfer.setData("text/plain", c.header);
                    // The whole header follows the pointer, not just the grip.
                    const cell = e.currentTarget.parentElement;
                    if (cell) e.dataTransfer.setDragImage(cell, 12, 12);
                  }}
                >
                  <IconGripVertical size={14} />
                </span>
              </Tooltip>
            )}
            <UnstyledButton className={classes.headerButton} onClick={() => clickHeader(c)} disabled={!c.sortKey}>
              <Group gap={4} wrap="nowrap">
                <Text size="xs" fw={600} tt="uppercase" truncate>
                  {flexRender(h.column.columnDef.header, h.getContext())}
                </Text>
                {sorted && (sorted.descending ? <IconChevronDown size={14} /> : <IconChevronUp size={14} />)}
              </Group>
            </UnstyledButton>
            <div
              onMouseDown={h.getResizeHandler()}
              onTouchStart={h.getResizeHandler()}
              className={classes.resizer}
              data-resizing={h.column.getIsResizing() || undefined}
            />
          </div>
        );
      })}
      {corner && (
        <div className={classes.corner} style={{ width: CORNER_WIDTH }}>
          {corner}
        </div>
      )}
    </div>
  );
}
