// The folder tree: the Path section of the filter pane, and the Folders tab. Only the rows on
// screen are drawn; which rows there are is worked out in folderRows.ts.
import { TextInput } from "@mantine/core";
import { useQuery } from "@tanstack/react-query";
import { defaultRangeExtractor, type Range, useVirtualizer } from "@tanstack/react-virtual";
import { type MouseEvent, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";

import { countOf, cycleValue, type FilterSpec, type FilterTree, markOf } from "./filters";
import classes from "./FilterPane.module.css";
import { folderRows, type FolderRow, lostFolders, wayTo } from "./folderRows";
import { ValueRow } from "./ValueRow";
import { rowTrails, type Trail } from "../treeTrails";
import { LIBRARIES_QUERY } from "../jobs/queries";

interface Props {
  tree: FilterTree;
  spec: FilterSpec;
  onChange: (spec: FilterSpec) => void;
  /** A folder was right-clicked (none: the browser's own menu). */
  onFolderMenu?: (folder: string, e: MouseEvent) => void;
  /** The Folders tab: a click on a folder chooses it (and opens it) instead of filtering. */
  pick?: Pick;
  /** Only the folders whose name has this (lower case), and those above them. */
  search?: string;
}

interface Pick {
  chosen: string | null;
  onChoose: (folder: string) => void;
}

/** The Folders tab: the tree at full height, narrowed by the filters (with their counts); a click
 * on a folder shows its archives and opens it, a right-click its menu. */
export function FoldersTree({ tree, spec, onFolderMenu, ...pick }: Omit<Props, "onChange" | "pick" | "search"> & Pick) {
  const [search, setSearch] = useState("");
  return (
    <>
      <TextInput
        size="xs"
        px="xs"
        pb={4}
        placeholder="Find a folder"
        aria-label="Find a folder"
        value={search}
        onChange={(e) => setSearch(e.currentTarget.value)}
      />
      <div className={classes.pane} data-testid="folders-tree">
        <FolderTree tree={tree} spec={spec} onChange={() => {}} onFolderMenu={onFolderMenu} pick={pick} search={search.trim().toLowerCase()} />
      </div>
    </>
  );
}

/** What the user opened (true) and closed. */
type Opened = ReadonlyMap<string, boolean>;
const NONE: Opened = new Map();

/** `opened`, with the folders above `folder` open. */
const openTo = (opened: Opened, folder: string | null): Opened => new Map([...opened, ...wayTo(folder).map((k) => [k, true] as const)]);

const paneOf = (el: HTMLElement | null) => el?.closest<HTMLElement>(`.${classes.pane}`) ?? null;

/** The libraries, the roots of their folders and the folders below them. It scrolls with the
 * `.pane` it is in, of whose first child it is a part. */
export function FolderTree({ tree, spec, onChange, onFolderMenu, pick, search = "" }: Props) {
  const libraries = useQuery(LIBRARIES_QUERY).data;
  const chosen = pick?.chosen ?? null;
  // The way to the chosen folder is open (a link to the Folders tab).
  const [opened, setOpened] = useState(() => openTo(NONE, chosen));
  const [last, setLast] = useState(chosen);
  if (chosen !== last) {
    setLast(chosen);
    setOpened(openTo(opened, chosen));
  }
  // What is opened among the results of a search counts for that search only.
  const [found, setFound] = useState({ search: "", opened: NONE });
  const shown = search === "" ? opened : found.search === search ? found.opened : NONE;
  const rows = useMemo(() => {
    const rows = folderRows(libraries ?? [], tree.folders, (key) => shown.get(key), search);
    return search ? rows : [...rows, ...lostFolders(tree.folders, spec)];
  }, [libraries, tree.folders, spec, shown, search]);
  const trails = useMemo(() => rowTrails(rows.map((r) => r.depth)), [rows]);
  const setOpen = (key: string, open: boolean) => {
    const next = new Map(shown).set(key, open);
    if (search) setFound({ search, opened: next });
    else setOpened(next);
  };

  // Where the tree begins in the pane that scrolls: the sections above it open and close.
  const box = useRef<HTMLDivElement>(null);
  const [top, setTop] = useState(0);
  useLayoutEffect(() => {
    const el = box.current;
    const pane = paneOf(el);
    if (!el || !pane?.firstElementChild) return;
    const measure = () => setTop(el.getBoundingClientRect().top - pane.getBoundingClientRect().top + pane.scrollTop);
    const observer = new ResizeObserver(measure);
    observer.observe(pane.firstElementChild);
    measure();
    return () => observer.disconnect();
  }, []);

  // The row with the keyboard focus stays, also when it is scrolled out of sight.
  const focused = useRef<string | null>(null);
  const rangeExtractor = (range: Range) => {
    const drawn = defaultRangeExtractor(range);
    const at = focused.current === null ? -1 : rows.findIndex((r) => r.key === focused.current);
    return at < 0 || drawn.includes(at) ? drawn : [...drawn, at].sort((a, b) => a - b);
  };
  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => paneOf(box.current),
    estimateSize: () => 24,
    getItemKey: (i) => rows[i].key,
    overscan: 15,
    scrollMargin: top,
    rangeExtractor,
  });
  // The chosen folder comes into view: chosen by a link, and after a search.
  const brought = useRef("");
  useEffect(() => {
    const want = `${search}\n${chosen}`;
    const at = brought.current === want || chosen === null ? -1 : rows.findIndex((r) => r.path === chosen);
    if (at < 0) return;
    brought.current = want;
    virtualizer.scrollToIndex(at, { align: "auto" });
  }, [chosen, search, rows, virtualizer]);

  const row = ({ key, label, count, open, path, library }: FolderRow, trail: Trail) => {
    const isLibrary = library !== undefined;
    const [facet, value] = isLibrary ? (["library", library] as const) : (["path", key] as const);
    const toggle = open === undefined ? undefined : () => setOpen(key, !open);
    return (
      <ValueRow
        label={isLibrary ? <b>{label}</b> : <span title={key}>{label}</span>}
        count={isLibrary ? countOf(tree, "library", String(library)) : count}
        trail={trail}
        mark={markOf(spec, facet, value)}
        onClick={() => onChange(cycleValue(spec, facet, value))}
        onContextMenu={onFolderMenu && path !== null && (pick || !isLibrary) ? (e) => onFolderMenu(path, e) : undefined}
        expand={toggle && { open: open!, onToggle: toggle }}
        onChoose={
          pick &&
          (() => {
            if (path === null) return toggle?.();
            pick.onChoose(path);
            if (open === false) setOpen(key, true);
          })
        }
        chosen={pick !== undefined && path !== null && chosen === path}
      />
    );
  };

  return (
    <div
      ref={box}
      style={{ height: virtualizer.getTotalSize(), position: "relative" }}
      onFocus={(e) => (focused.current = e.target.closest<HTMLElement>("[data-key]")?.dataset.key ?? null)}
      onBlur={() => (focused.current = null)}
    >
      {virtualizer.getVirtualItems().map((item) => (
        <div
          key={item.key}
          ref={virtualizer.measureElement}
          data-index={item.index}
          data-key={rows[item.index].key}
          style={{ position: "absolute", top: item.start - top, left: 0, right: 0 }}
        >
          {row(rows[item.index], trails[item.index])}
        </div>
      ))}
    </div>
  );
}
