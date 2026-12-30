// The Path section and the Folders tab as rows: each library, the roots of its folders and the
// folders below them, as far as they are open. The server sends a library folder's folders as a
// walk through them meets them (name, depth, count); the rows are made from those lists, so that a
// library of thousands of folders costs no more than what is open (and the page draws only the
// rows on screen, FolderTree.tsx).
import type { FilterSpec, FilterTree } from "./filters";

/** The folders below the root of one library folder (`libraries.id` on the server). */
export type FolderList = FilterTree["folders"][number];

/** A library as `/api/libraries` lists it. */
export interface Library {
  id: number;
  name: string;
  folders: { id: number }[];
}

/** A row of the folder tree: a library or a folder. */
export interface FolderRow {
  /** Names the row: its folder's path, or {@link libraryKey}. */
  key: string;
  label: string;
  depth: number;
  /** Archives in the folder and below it; none on a library's row (the Library facet counts them). */
  count?: number;
  /** Whether what is below it shows; undefined when nothing is. */
  open?: boolean;
  /** The folder it stands for; null for a library of several folders. */
  path: string | null;
  /** The library, on its own row. */
  library?: number;
}

/** The key of a library's row. */
export const libraryKey = (id: number) => `library:${id}`;

/** A list with what is asked of it again and again. */
interface Walk {
  list: FolderList;
  /** The path of the root, ending with `/`. */
  base: string;
  /** For each folder, where the folders below it end. */
  ends: Int32Array;
  /** The folders directly in one, by name (−1: in the root), once asked for. */
  children: Map<number, number[]>;
}

const walks = new WeakMap<FolderList, Walk>();
const byName = new Intl.Collator().compare;

function walkOf(list: FolderList): Walk {
  let walk = walks.get(list);
  if (!walk) {
    const { depths } = list;
    const ends = new Int32Array(depths.length);
    const above: number[] = [];
    depths.forEach((depth, i) => {
      while (above.length > depth) ends[above.pop()!] = i;
      above.push(i);
    });
    for (const i of above) ends[i] = depths.length;
    walk = { list, base: list.root.endsWith("/") ? list.root : `${list.root}/`, ends, children: new Map() };
    walks.set(list, walk);
  }
  return walk;
}

/** The folders directly in folder `at` (−1: the root), by name. */
function childrenOf(walk: Walk, at: number): number[] {
  let children = walk.children.get(at);
  if (!children) {
    const { names } = walk.list;
    children = [];
    const end = at < 0 ? names.length : walk.ends[at];
    for (let i = at + 1; i < end; i = walk.ends[i]) children.push(i);
    children.sort((a, b) => byName(names[a], names[b]));
    walk.children.set(at, children);
  }
  return children;
}

/** Whether the list has a folder of this path (or it is its root). */
function has(walk: Walk, path: string): boolean {
  if (path === walk.list.root) return true;
  if (!path.startsWith(walk.base)) return false;
  let at = -1;
  for (const part of path.slice(walk.base.length).split("/")) {
    const next = childrenOf(walk, at).find((i) => walk.list.names[i] === part);
    if (next === undefined) return false;
    at = next;
  }
  return true;
}

/** The folders above `path`: the way to it. */
export function wayTo(path: string | null): string[] {
  const way: string[] = [];
  for (let i = path?.indexOf("/") ?? -1; path != null && i >= 0; i = path.indexOf("/", i + 1)) way.push(path.slice(0, i) || "/");
  return way;
}

/**
 * The rows that show. `isOpen` says which rows the user opened or closed (libraries are open and
 * folders closed until then). With a `search` (lower case) only the folders whose name has it,
 * those above them, and what the user opened among them.
 */
export function folderRows(libraries: Library[], lists: FolderList[], isOpen: (key: string) => boolean | undefined, search = ""): FolderRow[] {
  const byId = new Map(lists.map((list) => [list.id, list]));
  const rows: FolderRow[] = [];
  for (const library of libraries) {
    const folders = library.folders.flatMap((f) => byId.get(f.id) ?? []).map((list) => ({ walk: walkOf(list), hits: hitsOf(list, search) }));
    if (!folders.length) continue;
    // A library with one folder stands for that folder's root: choosing it shows the root's own archives.
    const single = folders.length === 1;
    const shown = search ? folders.filter(({ walk, hits }) => inside(hits) || (!single && matches(rootName(walk.list.root), search))) : folders;
    if (!shown.length && !matches(library.name, search)) continue;
    const key = libraryKey(library.id);
    const empty = single && !folders[0].walk.list.names.length;
    const open = empty ? undefined : (isOpen(key) ?? (shown.length > 0));
    rows.push({ key, label: library.name, depth: 0, open, path: single ? folders[0].walk.list.root : null, library: library.id });
    if (!open) continue;
    for (const { walk, hits } of search && !shown.length ? folders : shown) {
      if (single) {
        addBelow({ rows, walk, isOpen, hits: inside(hits) ? hits : null }, -1, walk.base, 1);
        continue;
      }
      const { root, names, count } = walk.list;
      const chosen = isOpen(root);
      const open = names.length ? (chosen ?? inside(hits)) : undefined;
      rows.push({ key: root, label: rootName(root), depth: 1, count, open, path: root });
      if (open) addBelow({ rows, walk, isOpen, hits: inside(hits) ? hits : null }, -1, walk.base, 2);
    }
  }
  return rows;
}

function rootName(root: string): string {
  return root.slice(root.lastIndexOf("/") + 1) || root;
}

function matches(name: string, search: string): boolean {
  return name.toLowerCase().includes(search);
}

/** How many of the names before each folder match the search, and how many in all; null without one. */
function hitsOf({ names }: FolderList, search: string): Int32Array | null {
  if (!search) return null;
  const hits = new Int32Array(names.length + 1);
  names.forEach((name, i) => (hits[i + 1] = hits[i] + (matches(name, search) ? 1 : 0)));
  return hits;
}

/** Whether any of the folders from `from` to `end` match the search. */
function inside(hits: Int32Array | null, from = 0, end = (hits?.length ?? 1) - 1): boolean {
  return hits != null && hits[end] > hits[from];
}

interface Listing {
  rows: FolderRow[];
  walk: Walk;
  isOpen: (key: string) => boolean | undefined;
  /** Show only the folders that match, and those above them. */
  hits: Int32Array | null;
}

/** The rows of the folders in folder `at` (−1: the root), whose path is `base`. */
function addBelow(to: Listing, at: number, base: string, depth: number) {
  const { rows, walk, isOpen, hits } = to;
  const { names, counts } = walk.list;
  for (const i of childrenOf(walk, at)) {
    const end = walk.ends[i];
    if (hits && !inside(hits, i, end)) continue;
    const path = base + names[i];
    const below = inside(hits, i + 1, end);
    const open = end > i + 1 ? (isOpen(path) ?? below) : undefined;
    rows.push({ key: path, label: names[i], depth, count: counts[i], open, path });
    // One that matches only by its own name shows everything in it when the user opens it.
    if (open) addBelow(below ? to : { ...to, hits: null }, i, `${path}/`, depth + 1);
  }
}

/** The folders the filter names that no list has (other filters leave none of their archives): rows
 * of their own, so that they can be cleared. */
export function lostFolders(lists: FolderList[], spec: FilterSpec): FolderRow[] {
  const named = [...(spec.include?.path ?? []), ...(spec.exclude?.path ?? [])].filter((p): p is string => typeof p === "string");
  return [...new Set(named)].filter((path) => !lists.some((list) => has(walkOf(list), path))).map((path) => ({ key: path, label: path, depth: 0, count: 0, path }));
}
