// The browser table: every matching id in display order (one request), rows
// fetched in blocks as they scroll into view, virtualised rendering. Sorting
// runs on the server (`/api/models/ids`), ties ordered by id.
import { Anchor, Box, Center, Checkbox, Group, HoverCard, Image, Loader, Text, Tooltip, UnstyledButton } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import { IconAlertTriangle, IconChevronDown, IconChevronUp, IconGripVertical, IconPhotoOff } from "@tabler/icons-react";
import { type QueryClient, useQueries, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  type ColumnDef,
  type ColumnSizingState,
  flexRender,
  getCoreRowModel,
  useReactTable,
} from "@tanstack/react-table";
import { useVirtualizer } from "@tanstack/react-virtual";
import { type CSSProperties, type ReactNode, useEffect, useMemo, useRef, useState } from "react";

import { api, type Schemas, unwrap } from "../api/client";
import { baseName, formatDate, formatSize } from "../format";
import type { FilterSpec } from "./filters";
import { stars } from "./printing";
import { type ColumnChoice, visible } from "./columns";
import { rowTone, warningLines } from "./warnings";
import { type SavedCell, savedText, shownPath, webHref, withRow } from "./cells";
import { CELL_CHOICES } from "./suggest";
import { SuggestInput } from "./SuggestInput";
import { blockIds, blocksFor } from "./rowBlocks";
import type { Selection } from "./selection";
import classes from "./ModelTable.module.css";

export type Row = Schemas["Row"];
export interface Sort {
  column: string;
  descending: boolean;
}
export interface Query {
  filter: FilterSpec;
  search: string;
  /** The search's fields and matching (`search.ts`). */
  searchFields: string[];
  fuzzy: boolean;
  sort: Sort | null;
}

/** How cells show their values (the user's choices), and what they show besides rows. */
interface CellOptions {
  /** The Path column shows paths below their library folder. */
  relativePaths: boolean;
  /** Each model's first thumbnail (loaded only while the Image column shows). */
  thumbs: Map<number, string | null>;
}

interface Column {
  id: string;
  header: string;
  size: number;
  /** The server's sort column, when the column can be sorted. */
  sortKey?: string;
  render: (row: Row, options: CellOptions) => ReactNode;
  /** The cell-edit field (`PATCH /api/models/cells`) and the text to start from. */
  field?: string;
  text?: (row: Row) => string;
  /** Off until the user turns it on (Columns → More columns). */
  optional?: boolean;
}

/** `2026-10-18 14:02:08.62` → `2026-10-18 14:02`. */
const stamp = (s: string | null | undefined) => (s ? s.slice(0, 16) : null);

const text = (key: keyof Row) => (r: Row) => String(r[key] ?? "");

/** The Image column's id: its rows are taller. */
export const THUMB_COLUMN = "thumb";

export const COLUMNS: Column[] = [
  { id: THUMB_COLUMN, header: "Image", size: 84, render: (r, o) => <ThumbCell url={o.thumbs.get(r.id)} title={r.title ?? baseName(r.archive_path)} /> },
  { id: "title", header: "Title", size: 280, sortKey: "title", render: (r) => <TitleCell row={r} />, field: "title", text: text("title") },
  { id: "creator", header: "Creator", size: 140, sortKey: "creator", render: (r) => r.creator, field: "creator", text: text("creator") },
  { id: "source", header: "Type", size: 110, sortKey: "source", render: (r) => r.source, field: "source", text: text("source") },
  { id: "date", header: "Date", size: 80, sortKey: "release_date", render: (r) => formatDate(r.release_year, r.release_month), field: "date", text: (r) => formatDate(r.release_year, r.release_month) },
  { id: "sculptor", header: "Sculptor", size: 130, sortKey: "sculptor_name", render: (r) => r.sculptor, field: "sculptor", text: text("sculptor") },
  { id: "collection", header: "Collection", size: 130, sortKey: "collection_name", render: (r) => r.collection, field: "collection", text: text("collection") },
  { id: "subcollection", header: "Subcollection", size: 130, sortKey: "subcollection_name", render: (r) => r.subcollection, field: "subcollection", text: text("subcollection") },
  { id: "category", header: "Category", size: 110, sortKey: "category_name", render: (r) => r.category, field: "category", text: text("category") },
  { id: "release", header: "Release", size: 120, sortKey: "release_name", render: (r) => r.release, field: "release", text: text("release") },
  { id: "scales", header: "Scale", size: 90, render: (r) => r.scales, field: "scale", text: text("scales") },
  { id: "tags", header: "Tags", size: 200, render: (r) => r.tags, field: "tags", text: text("tags") },
  { id: "presupports", header: "Presupports", size: 110, sortKey: "presupports", render: (r) => r.presupports, field: "presupports", text: text("presupports") },
  { id: "size", header: "File Size", size: 90, sortKey: "archive_size", render: (r) => formatSize(r.archive_size) },
  {
    id: "path", header: "Path", size: 360, sortKey: "archive_path",
    render: (r, o) => <span title={o.relativePaths ? r.archive_path ?? undefined : undefined}>{shownPath(r.archive_path, r.rel_path, o.relativePaths)}</span>,
  },
  { id: "library", header: "Library", size: 140, sortKey: "library_name", render: (r) => r.library },
  // Optional columns.
  { id: "warning", header: "Warning", size: 220, optional: true, render: (r) => r.warning?.split("\n").join("; ") },
  { id: "sequence", header: "Sequence", size: 90, sortKey: "sequence", optional: true, render: (r) => r.sequence, field: "sequence", text: (r) => String(r.sequence ?? "") },
  { id: "images", header: "Images", size: 80, optional: true, render: (r) => r.images },
  { id: "compression", header: "Compression", size: 110, sortKey: "compression_rate", optional: true, render: (r) => (r.compression_rate == null ? null : `${Math.round(r.compression_rate * 100)} %`) },
  { id: "to_print", header: "To print", size: 80, optional: true, render: (r) => (r.to_print ? "✓" : null) },
  { id: "rating", header: "Rating", size: 90, sortKey: "rating", optional: true, render: (r) => stars(r.rating) || null },
  { id: "prints", header: "Prints", size: 70, sortKey: "printed_count", optional: true, render: (r) => r.printed_count || null },
  { id: "last_printed", header: "Last printed", size: 110, sortKey: "last_printed", optional: true, render: (r) => r.last_printed },
  { id: "needs_check", header: "To check", size: 80, optional: true, render: (r) => (r.needs_check ? "●" : null) },
  { id: "missing", header: "Missing", size: 80, optional: true, render: (r) => (r.is_missing ? "missing" : null) },
  { id: "added", header: "Added", size: 140, sortKey: "created_at", optional: true, render: (r) => stamp(r.created_at) },
  { id: "updated", header: "Updated", size: 140, optional: true, render: (r) => stamp(r.updated_at) },
  { id: "url", header: "URL", size: 240, optional: true, render: (r) => <UrlCell url={r.url} /> },
  { id: "description", header: "Description", size: 300, optional: true, render: (r) => r.description },
  { id: "folder", header: "Folder", size: 300, optional: true, render: (r) => r.archive_folder },
  { id: "hash", header: "Archive hash", size: 200, optional: true, render: (r) => r.archive_hash },
];

const ROW_HEIGHT = 30;
/** The ids while they load (one array, so that effects keep still). */
const NO_IDS: number[] = [];
/** Rows with the Image column: room for a thumbnail. */
const THUMB_ROW_HEIGHT = 48;

/** A model's first thumbnail, larger while pointed at. */
function ThumbCell({ url, title }: { url: string | null | undefined; title: string }) {
  if (url === undefined) return null;
  if (url === null) return <IconPhotoOff size={16} className={classes.noThumb} aria-label="No image" />;
  return (
    <HoverCard openDelay={250} closeDelay={0} position="right" shadow="md" withinPortal>
      <HoverCard.Target>
        <img src={url} alt="" className={classes.thumb} loading="lazy" draggable={false} />
      </HoverCard.Target>
      <HoverCard.Dropdown p={6}>
        <Image src={url} w={260} radius="sm" alt={title} />
      </HoverCard.Dropdown>
    </HoverCard>
  );
}

/** The title, after a ⚠ naming the model's warnings (red for an unreadable archive). */
function TitleCell({ row }: { row: Row }) {
  const title = row.title ?? baseName(row.archive_path);
  const lines = warningLines(row.warning);
  if (lines.length === 0) return title;
  return (
    <span className={classes.titleCell}>
      <Tooltip label={<span style={{ whiteSpace: "pre-line" }}>{lines.join("\n")}</span>} openDelay={200} multiline maw={360}>
        <IconAlertTriangle
          size={15}
          className={classes.warnIcon}
          data-tone={rowTone(row.warning)}
          aria-label={`Warnings: ${lines.join("; ")}`}
          data-testid="row-warning"
        />
      </Tooltip>
      <span className={classes.titleText}>{title}</span>
    </span>
  );
}

/** A web address opens in a new tab; anything else is shown as text. */
function UrlCell({ url }: { url: string | null | undefined }) {
  const href = webHref(url);
  if (!href) return url;
  return (
    <Anchor href={href} target="_blank" rel="noopener noreferrer" size="sm" title={href} onClick={(e) => e.stopPropagation()}>
      {url}
    </Anchor>
  );
}

export function useModelIds(query: Query) {
  return useQuery({
    queryKey: ["ids", query],
    queryFn: async () =>
      unwrap(await api.POST("/api/models/ids", {
        body: { filter: query.filter, search: query.search, search_fields: query.searchFields, fuzzy: query.fuzzy, sort: query.sort },
      }))
        .ids,
    placeholderData: (previous) => previous,
  });
}

interface Props {
  query: Query;
  onSort: (sort: Sort | null) => void;
  selection: Selection;
  onRowClick: (id: number, mods: { ctrl: boolean; shift: boolean }) => void;
  /** A row was right-clicked (none: the browser's own menu). */
  onRowContextMenu?: (id: number, e: React.MouseEvent) => void;
  /** Cells can be edited (double-click). */
  editable: boolean;
  /** Which columns to show, in which order. */
  choice?: ColumnChoice;
  /** Colour rows with warnings (`warnings.ts`). */
  highlightWarnings?: boolean;
  /** A column's header was dragged onto another's (none: headers do not move). */
  onMoveColumn?: (from: string, to: string) => void;
  /** A checkbox column: how much is selected, and select all or none. */
  checkboxes?: { coverage: "none" | "some" | "all"; onAll: (all: boolean) => void };
  /** The Path column shows paths below their library folder. */
  relativePaths?: boolean;
  /** At the header's right end, kept in view (the Columns menu). */
  corner?: ReactNode;
}

/** Thumbnails of the shown blocks' models (`/api/views/grid`), while the Image column shows. */
function useThumbs(all: number[], blocks: number[], enabled: boolean): Map<number, string | null> {
  const queries = useQueries({
    queries: blocks.map((b) => {
      const blockIdList = blockIds(all, b);
      return {
        queryKey: ["grid", "thumbs", blockIdList],
        queryFn: async () => unwrap(await api.POST("/api/views/grid", { body: { ids: blockIdList } })),
        staleTime: 30_000,
        enabled,
      };
    }),
  });
  const out = new Map<number, string | null>();
  for (const q of queries) for (const c of q.data ?? []) out.set(c.id, c.thumbnail ?? null);
  return out;
}

const CHECK_WIDTH = 34;
const CORNER_WIDTH = 32;

/** Save one cell (`PATCH /api/models/cells`), and put the row as it is then into the table: the
 * views are loaded again a moment later (`api/events.ts`), and tags and names may be saved in
 * another form than typed. */
async function saveCell(queryClient: QueryClient, id: number, field: string, value: string) {
  unwrap(await api.PATCH("/api/models/cells", { body: { edits: [{ id, field, value }] } }));
  // It is saved also when this fails.
  const fresh = await api.POST("/api/models/rows", { body: { ids: [id] } }).catch(() => undefined);
  for (const row of fresh?.data?.rows ?? []) queryClient.setQueriesData<Row[]>({ queryKey: ["rows"] }, (old) => old && withRow(old, row));
}

/** The values a cell of `field` suggests (`suggest.ts`), and whether it is a list. */
function useCellChoices(field: string | undefined, enabled: boolean): { options: string[]; list: boolean } {
  const choices = useQuery({
    queryKey: ["lookups", "choices"],
    queryFn: async () => unwrap(await api.GET("/api/editor/choices")) as Record<string, string[]>,
    enabled,
  });
  const c = field ? CELL_CHOICES[field] : undefined;
  if (!c) return { options: [], list: false };
  if ("values" in c) return { options: c.values, list: false };
  return { options: choices.data?.[c.key] ?? [], list: c.list ?? false };
}

function CellEditor(props: { initial: string; options: string[]; list: boolean; onDone: (value: string | null) => void }) {
  const [value, setValue] = useState(props.initial);
  const done = useRef(false);
  const finish = (v: string | null) => {
    if (done.current) return;
    done.current = true;
    props.onDone(v !== null && v !== props.initial ? v : null);
  };
  return (
    <SuggestInput
      classNames={{ input: classes.editor }}
      variant="unstyled"
      size="xs"
      value={value}
      options={props.options}
      commaList={props.list}
      autoFocus
      onChange={setValue}
      // A single value is saved when picked; a list's item is added, and Enter saves.
      onPick={props.list ? undefined : finish}
      onKey={(key, v) => finish(key === "Enter" ? v : null)}
      onBlur={() => finish(value)}
      onClick={(e) => e.stopPropagation()}
      data-testid="cell-editor"
    />
  );
}

export function ModelTable({ query, onSort, selection, onRowClick, onRowContextMenu, editable, choice, highlightWarnings, onMoveColumn, checkboxes, relativePaths = false, corner }: Props) {
  const queryClient = useQueryClient();
  const [editing, setEditing] = useState<{ id: number; column: number } | null>(null);
  // Their cells show the new text already.
  const [saving, setSaving] = useState<SavedCell[]>([]);
  const ids = useModelIds(query);
  const all = ids.data ?? NO_IDS;
  const scrollRef = useRef<HTMLDivElement>(null);
  const [sizing, setSizing] = useState<ColumnSizingState>({});

  const shown = useMemo(() => visible(COLUMNS, choice ?? { hidden: [], shown: [], order: [] }), [choice]);
  const withThumbs = shown.some((c) => c.id === THUMB_COLUMN);
  const rowHeight = withThumbs ? THUMB_ROW_HEIGHT : ROW_HEIGHT;
  // Columns past the right edge: a shadow there says so.
  const [moreRight, setMoreRight] = useState(false);
  const checkRight = () => {
    const el = scrollRef.current;
    if (el) setMoreRight(el.scrollLeft + el.clientWidth < el.scrollWidth - 1);
  };
  const cellChoices = useCellChoices(editing ? shown[editing.column]?.field : undefined, editing != null);
  // Moving a column (dragged by its grip): the one dragged, and the one it would take the place of.
  const dragged = useRef<string | null>(null);
  const [dropOn, setDropOn] = useState<string | null>(null);
  const columns = useMemo<ColumnDef<number>[]>(
    () => shown.map((c) => ({ id: c.id, header: c.header, size: c.size, minSize: 50, enableResizing: true })),
    [shown],
  );
  const table = useReactTable({
    data: all,
    columns,
    getCoreRowModel: getCoreRowModel(),
    columnResizeMode: "onChange",
    state: { columnSizing: sizing },
    onColumnSizingChange: setSizing,
    manualSorting: true,
  });

  const virtualizer = useVirtualizer({
    count: all.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => rowHeight,
    overscan: 20,
  });
  // Taller rows with the Image column: lay them out again.
  useEffect(() => virtualizer.measure(), [rowHeight, virtualizer]);
  // The current row stays in view as the keys move it.
  const current = selection.current;
  useEffect(() => {
    const at = current == null ? -1 : all.indexOf(current);
    if (at >= 0) virtualizer.scrollToIndex(at, { align: "auto" });
  }, [current, all, virtualizer]);
  const items = virtualizer.getVirtualItems();
  const blocks = blocksFor(items[0]?.index ?? 0, items[items.length - 1]?.index ?? -1, all.length);
  const rowQueries = useQueries({
    queries: blocks.map((b) => {
      const blockIdList = blockIds(all, b);
      return {
        queryKey: ["rows", blockIdList],
        queryFn: async () => unwrap(await api.POST("/api/models/rows", { body: { ids: blockIdList } })).rows,
        staleTime: 30_000,
      };
    }),
  });
  const rows = new Map<number, Row>();
  for (const q of rowQueries) for (const r of q.data ?? []) rows.set(r.id, r);
  const thumbs = useThumbs(all, blocks, withThumbs);
  // Whether columns are past the right edge, after any change of width.
  useEffect(checkRight);

  const width = table.getTotalSize() + (checkboxes ? CHECK_WIDTH : 0);
  const sortOf = (c: Column) => (query.sort?.column === c.sortKey ? query.sort : null);
  const clickHeader = (c: Column) => {
    if (!c.sortKey) return;
    const current = sortOf(c);
    // ascending → descending → unsorted (id order)
    onSort(!current ? { column: c.sortKey, descending: false } : !current.descending ? { column: c.sortKey, descending: true } : null);
  };

  if (ids.isPending) {
    return (
      <Center h="100%">
        <Loader />
      </Center>
    );
  }
  if (ids.isError) {
    return (
      <Center h="100%">
        <Text c="red">{String(ids.error.message)}</Text>
      </Center>
    );
  }

  return (
    <div className={classes.frame} data-more-right={moreRight || undefined}>
    <div ref={scrollRef} className={classes.scroll} data-testid="model-table" onScroll={checkRight} style={{ "--row-height": `${rowHeight}px` } as CSSProperties}>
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
        {table.getHeaderGroups()[0].headers.map((h, i) => {
          const c = shown[i];
          const sort = sortOf(c);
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
                  {sort && (sort.descending ? <IconChevronDown size={14} /> : <IconChevronUp size={14} />)}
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
      <div style={{ height: virtualizer.getTotalSize(), width, position: "relative" }}>
        {items.map((item) => {
          const id = all[item.index];
          const row = rows.get(id);
          return (
            <Box
              key={id}
              className={classes.row}
              data-testid="row"
              data-selected={selection.ids.has(id) || undefined}
              data-current={selection.current === id || undefined}
              data-tone={(highlightWarnings && rowTone(row?.warning)) || undefined}
              style={{ transform: `translateY(${item.start}px)`, height: rowHeight, width }}
              // Shift+click selects a range of rows, not the text between two clicks.
              onMouseDown={(e) => e.shiftKey && e.preventDefault()}
              onClick={(e) => onRowClick(id, { ctrl: e.ctrlKey || e.metaKey, shift: e.shiftKey })}
              onContextMenu={onRowContextMenu && ((e) => {
                e.preventDefault();
                onRowContextMenu(id, e);
              })}
            >
              {checkboxes && (
                <div
                  className={`${classes.cell} ${classes.check}`}
                  style={{ width: CHECK_WIDTH }}
                  // The checkbox adds or takes out its row (Shift: the range), as Ctrl+click does.
                  onClick={(e) => {
                    e.stopPropagation();
                    onRowClick(id, { ctrl: true, shift: e.shiftKey });
                  }}
                >
                  <Checkbox size="xs" readOnly checked={selection.ids.has(id)} tabIndex={-1} aria-label="Select" data-testid="row-checkbox" />
                </div>
              )}
              {table.getHeaderGroups()[0].headers.map((h, i) => {
                const c = shown[i];
                const isEditing = editing?.id === id && editing.column === i && row;
                const saved = savedText(saving, id, c.id);
                return (
                  <div
                    key={h.id}
                    className={classes.cell}
                    style={{ width: h.getSize() }}
                    data-column={c.id}
                    onDoubleClick={editable && c.field && row ? () => setEditing({ id, column: i }) : undefined}
                  >
                    {isEditing ? (
                      <CellEditor
                        initial={c.text!(row)}
                        options={cellChoices.options}
                        list={cellChoices.list}
                        onDone={async (value) => {
                          setEditing(null);
                          if (value === null) return;
                          const cell = { id, column: c.id, text: value };
                          setSaving((s) => [...s, cell]);
                          try {
                            await saveCell(queryClient, id, c.field!, value);
                          } catch (err) {
                            notifications.show({ color: "red", title: "Could not save", message: String((err as Error).message) });
                          } finally {
                            setSaving((s) => s.filter((x) => x !== cell));
                          }
                        }}
                      />
                    ) : row && saved !== undefined ? (
                      // The title keeps the sign of its warnings.
                      c.id === "title" ? <TitleCell row={{ ...row, title: saved || null }} /> : saved
                    ) : row ? (
                      c.render(row, { relativePaths, thumbs })
                    ) : i === 0 ? (
                      "…"
                    ) : null}
                  </div>
                );
              })}
            </Box>
          );
        })}
      </div>
      {all.length === 0 && (
        <Center p="xl">
          <Text c="dimmed">No models match.</Text>
        </Center>
      )}
    </div>
    </div>
  );
}
