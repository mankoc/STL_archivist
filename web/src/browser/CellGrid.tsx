// A virtualised grid of model thumbnails (the image grid and the archive
// browser). Cells not loaded yet render as placeholders.
import { Box, Card, Image, Skeleton, Text, UnstyledButton } from "@mantine/core";
import { useVirtualizer } from "@tanstack/react-virtual";
import { useEffect, useRef, useState } from "react";

import type { Schemas } from "../api/client";
import { baseName } from "../format";
import { CARD_GAP, CARD_WIDTH, type CardInfo, cardLayout, cardMark, clickMods, columnsFor, infoLines } from "./grid";

export type Cell = Schemas["Cell"];

const CREATOR: readonly CardInfo[] = ["creator"];

/** The card styles of `cardMark`. */
const MARKS = {
  current: { outline: "2px solid var(--mantine-primary-color-filled)", background: "var(--mantine-primary-color-light)" },
  selected: { background: "var(--mantine-primary-color-light)", borderColor: "var(--mantine-primary-color-filled)" },
};

export function CellGrid({ count, cell, cardWidth = CARD_WIDTH, info = CREATOR, selected, marked, onOpen, onDoubleClick, onContextMenu, onRange }: {
  count: number;
  /** The lines below each card's title. */
  info?: readonly CardInfo[];
  /** A cell was double-clicked. */
  onDoubleClick?: (id: number) => void;
  /** Card width in pixels (images and rows scale with it). */
  cardWidth?: number;
  cell: (index: number) => Cell | undefined;
  /** The open model (outlined). */
  selected?: number | null;
  /** The other selected models (tinted). */
  marked?: ReadonlySet<number>;
  /** A cell was clicked, with Ctrl (or Cmd) and Shift as the table reads them. */
  onOpen: (id: number, mods: { ctrl: boolean; shift: boolean }) => void;
  /** A cell was right-clicked (none: the browser's own menu). */
  onContextMenu?: (id: number, e: React.MouseEvent) => void;
  /** Rows first..last are visible, in `cols` columns (to load their cells). */
  onRange?: (first: number, last: number, cols: number) => void;
}) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(800);
  useEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setWidth(el.clientWidth - 16));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  const cols = columnsFor(width, cardWidth);
  const rows = Math.ceil(count / cols);
  const layout = cardLayout(cardWidth, info.length);
  const virtualizer = useVirtualizer({ count: rows, getScrollElement: () => scrollRef.current, estimateSize: () => layout.row, overscan: 3 });
  // A new card size changes every row's height.
  useEffect(() => virtualizer.measure(), [virtualizer, layout.row]);
  const items = virtualizer.getVirtualItems();
  const first = items[0]?.index ?? 0;
  const last = items[items.length - 1]?.index ?? -1;
  useEffect(() => onRange?.(first, last, cols), [first, last, cols, onRange]);

  return (
    <div ref={scrollRef} style={{ height: "100%", overflowY: "auto", padding: 8 }} data-testid="cell-grid">
      <div style={{ height: virtualizer.getTotalSize(), position: "relative" }}>
        {items.map((row) => (
          <div key={row.key} style={{ position: "absolute", top: row.start, left: 0, right: 0, display: "flex", gap: CARD_GAP }}>
            {Array.from({ length: cols }, (_, c) => row.index * cols + c)
              .filter((i) => i < count)
              .map((i) => {
                const m = cell(i);
                const mark = m ? cardMark(m.id, selected, marked) : undefined;
                return (
                  <Box key={i} w={cardWidth}>
                    {m ? (
                      <UnstyledButton
                        onClick={(e) => onOpen(m.id, clickMods(e))}
                        // Shift+click selects a range of cards, not the text between them.
                        onMouseDown={(e) => e.shiftKey && e.preventDefault()}
                        aria-pressed={mark !== undefined}
                        onDoubleClick={onDoubleClick && (() => onDoubleClick(m.id))}
                        onContextMenu={onContextMenu && ((e) => {
                          e.preventDefault();
                          onContextMenu(m.id, e);
                        })}
                        w="100%"
                        data-testid="cell"
                      >
                        <Card withBorder p={6} style={mark && MARKS[mark]} data-mark={mark}>
                          {m.thumbnail ? (
                            <Image src={m.thumbnail} h={layout.image} fit="contain" radius="md" alt="" loading="lazy" />
                          ) : (
                            <Box h={layout.image} bg="var(--mantine-color-default-hover)" style={{ borderRadius: 4 }} />
                          )}
                          <Text size="sm" truncate mt={4}>{m.title || baseName(m.archive_path)}</Text>
                          {infoLines(m, info).map((line, k) => (
                            <Text key={k} size="xs" c="dimmed" truncate title={line}>{line || " "}</Text>
                          ))}
                        </Card>
                      </UnstyledButton>
                    ) : (
                      <Skeleton h={layout.row - 16} radius="md" />
                    )}
                  </Box>
                );
              })}
          </div>
        ))}
      </div>
    </div>
  );
}
