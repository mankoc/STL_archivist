// The browser table: every matching id in display order (one request), rows
// fetched in blocks as they scroll into view, virtualised rendering. Sorting
// runs on the server (`/api/models/ids`), ties ordered by id.
import { Anchor, Box, Center, Checkbox, HoverCard, Image, Loader, Text, Tooltip } from "@mantine/core";
import { IconAlertTriangle, IconPhotoOff } from "@tabler/icons-react";
import { useQueries, useQuery, useQueryClient } from "@tanstack/react-query";
import { type ColumnDef, type ColumnSizingState, getCoreRowModel, useReactTable } from "@tanstack/react-table";
import { useVirtualizer } from "@tanstack/react-virtual";
import { type CSSProperties, type ReactNode, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";

import { api, type Schemas, unwrap } from "../api/client";
import { baseName, formatDate, formatSize } from "../format";
import type { FilterSpec } from "./filters";
import { stars } from "./printing";
import { type ColumnChoice, IMPORTANCE_COLUMN, visible } from "./columns";
import { filteredWarnings, rowTone, warningLines } from "./warnings";
import { type SavedCell, savedText, shownPath, webHref } from "./cells";
import { loadWidth, saveWidth, THUMB_COLUMN_WIDTH, thumbSize } from "./paneWidth";
import { blockIds, blocksFor } from "./rowBlocks";
import type { Selection } from "./selection";
import classes from "./ModelTable.module.css";
import { showError } from "../notify";
import { CellEditor, saveCell, useCellChoices } from "./CellEditor";
import { CHECK_WIDTH, type SelectAll, TableHeader } from "./TableHeader";

export type Row = Schemas["Row"];
/** The table's order. */
export interface Sort {
  column: string;
  descending: boolean;
}
/** What the table lists. */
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

/** A column of the table. */
export interface Column {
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

/** Every column, in the default order. */
export const COLUMNS: Column[] = [
  { id: THUMB_COLUMN, header: "Image", size: THUMB_COLUMN_WIDTH.fallback, render: (r, o) => <ThumbCell url={o.thumbs.get(r.id)} title={r.title ?? baseName(r.archive_path)} /> },
  { id: "title", header: "Title", size: 280, sortKey: "title", render: (r) => <TitleCell row={r} />, field: "title", text: text("title") },
  { id: IMPORTANCE_COLUMN, header: "Warning importance", size: 200, sortKey: "warning_importance", render: (r) => r.warning_importance != null && formatSize(r.warning_importance) },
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

const DEFAULT_CHOICE: ColumnChoice = { hidden: [], shown: [], order: [] };

/** The columns the table shows, in order: the user's choice, for what `filter` lists. */
export function shownColumns(filter: FilterSpec, choice = DEFAULT_CHOICE): Column[] {
  return visible(COLUMNS, choice).filter((c) => c.id !== IMPORTANCE_COLUMN || filteredWarnings(filter).length > 0);
}

const ROW_HEIGHT = 30;
/** The ids while they load (one array, so that effects keep still). */
const NO_IDS: number[] = [];
/** What a row with the Image column is higher than its thumbnail. */
const THUMB_MARGIN = 8;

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

/** The ids of the models `query` finds, in order. The rows load as they scroll into view. */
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
  checkboxes?: SelectAll;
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

export function ModelTable({ query, onSort, selection, onRowClick, onRowContextMenu, editable, choice, highlightWarnings, onMoveColumn, checkboxes, relativePaths = false, corner }: Props) {
  const queryClient = useQueryClient();
  const [editing, setEditing] = useState<{ id: number; column: number } | null>(null);
  // Their cells show the new text already.
  const [saving, setSaving] = useState<SavedCell[]>([]);
  const ids = useModelIds(query);
  const all = ids.data ?? NO_IDS;
  const scrollRef = useRef<HTMLDivElement>(null);
  const [sizing, setSizing] = useState<ColumnSizingState>(() => ({
    [THUMB_COLUMN]: loadWidth(THUMB_COLUMN_WIDTH.key, THUMB_COLUMN_WIDTH.fallback, THUMB_COLUMN_WIDTH.min),
  }));

  const shown = useMemo(() => shownColumns(query.filter, choice), [query.filter, choice]);
  const warnings = shown.some((c) => c.id === IMPORTANCE_COLUMN) ? filteredWarnings(query.filter) : [];
  const withThumbs = shown.some((c) => c.id === THUMB_COLUMN);
  // Columns past the right edge: a shadow there says so.
  const [moreRight, setMoreRight] = useState(false);
  const checkRight = () => {
    const el = scrollRef.current;
    if (el) setMoreRight(el.scrollLeft + el.clientWidth < el.scrollWidth - 1);
  };
  const cellChoices = useCellChoices(editing ? shown[editing.column]?.field : undefined, editing != null);
  const columns = useMemo<ColumnDef<number>[]>(
    () => shown.map((c) => ({ id: c.id, header: c.header, size: c.size, minSize: THUMB_COLUMN_WIDTH.min, maxSize: c.id === THUMB_COLUMN ? THUMB_COLUMN_WIDTH.max : undefined, enableResizing: true })),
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
  // The Image column's width sets the thumbnails' size, and that the rows' height.
  const thumbWidth = withThumbs ? table.getColumn(THUMB_COLUMN)!.getSize() : null;
  const thumb = thumbWidth == null ? 0 : thumbSize(thumbWidth);
  const rowHeight = thumbWidth == null ? ROW_HEIGHT : thumb + THUMB_MARGIN;
  useEffect(() => {
    if (thumbWidth != null) saveWidth(thumbWidth, THUMB_COLUMN_WIDTH.key);
  }, [thumbWidth]);

  const virtualizer = useVirtualizer({
    count: all.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => rowHeight,
    overscan: 20,
  });
  // Rows of another height: lay them out again, with the same one at the top.
  const laidOut = useRef(rowHeight);
  useLayoutEffect(() => {
    virtualizer.measure();
    if (scrollRef.current) scrollRef.current.scrollTop *= rowHeight / laidOut.current;
    laidOut.current = rowHeight;
  }, [rowHeight, virtualizer]);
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
        queryKey: ["rows", blockIdList, warnings],
        queryFn: async () => unwrap(await api.POST("/api/models/rows", { body: { ids: blockIdList, warnings } })).rows,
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
    <div ref={scrollRef} className={classes.scroll} data-testid="model-table" onScroll={checkRight} style={{ "--row-height": `${rowHeight}px`, "--thumb-size": `${thumb}px` } as CSSProperties}>
      <TableHeader
        headers={table.getHeaderGroups()[0].headers}
        columns={shown}
        width={width}
        sort={query.sort}
        onSort={onSort}
        onMoveColumn={onMoveColumn}
        checkboxes={checkboxes}
        corner={corner}
      />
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
                            showError(err, "Could not save");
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
