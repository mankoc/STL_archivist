// The Library's state in the address (`#/library?q=dragon&tag=elves&-tag=orcs&sort=-added&model=123`),
// so that a reload keeps it, it can be bookmarked or sent, and Back closes an open model.
// Each filter value is a parameter named after its facet (`-facet` excludes it); a value that is
// not a plain string (an id, a date) is JSON after `~`. The search options stay in localStorage; a
// link that needs its own says them (`fields=title,tags&fuzzy=1`).
import { EMPTY, type FilterSpec, type FilterValue } from "./filters";
import type { Sort } from "./ModelTable";
import { knownFields, type SearchOptions } from "./search";

/** What of the Library page its address holds. */
export interface LibraryState {
  filter: FilterSpec;
  search: string;
  /** How the search looks, when the link says it (null: as this browser remembers). */
  options: SearchOptions | null;
  sort: Sort | null;
  /** The open model (the selection's current one). */
  model: number | null;
  /** The side pane's tab, and in the Folders tab the folder shown (with its subfolders or not). */
  tab: "filters" | "folders";
  folder: string | null;
  subfolders: boolean;
}

/** The page without a filter, a search or an open model. */
export const EMPTY_STATE: LibraryState = { filter: EMPTY, search: "", options: null, sort: null, model: null, tab: "filters", folder: null, subfolders: false };

/** Parameters that are not facets. */
const RESERVED = new Set(["q", "fields", "fuzzy", "sort", "model", "has", "none", "ids", "tab", "in", "sub"]);

function encodeValue(v: FilterValue): string {
  return typeof v === "string" && !v.startsWith("~") ? v : `~${JSON.stringify(v)}`;
}

function decodeValue(s: string): FilterValue | undefined {
  if (!s.startsWith("~")) return s;
  try {
    const v: unknown = JSON.parse(s.slice(1));
    if (typeof v === "string" || typeof v === "number" || (typeof v === "object" && v !== null && !Array.isArray(v))) return v as FilterValue;
  } catch {
    // not JSON: left out
  }
  return undefined;
}

/** The address of `state` (`#/library?…`, or `#/library` when there is nothing to keep). */
export function encodeLibrary(state: LibraryState): string {
  const p = new URLSearchParams();
  if (state.search.trim()) {
    p.append("q", state.search);
    if (state.options) p.append("fields", state.options.fields.join(","));
    if (state.options?.fuzzy) p.append("fuzzy", "1");
  }
  const f = state.filter;
  for (const [facet, values] of Object.entries(f.include ?? {})) for (const v of values) p.append(facet, encodeValue(v));
  for (const [facet, values] of Object.entries(f.exclude ?? {})) for (const v of values) p.append(`-${facet}`, encodeValue(v));
  if (f.has_value?.length) p.append("has", f.has_value.join(","));
  if (f.no_value?.length) p.append("none", f.no_value.join(","));
  if (f.ids != null) p.append("ids", f.ids.join(","));
  if (state.sort) p.append("sort", `${state.sort.descending ? "-" : ""}${state.sort.column}`);
  if (state.tab === "folders") {
    p.append("tab", "folders");
    if (state.folder != null) p.append("in", state.folder);
    if (state.subfolders) p.append("sub", "1");
  }
  if (state.model != null) p.append("model", String(state.model));
  const query = p.toString().replace(/\+/g, "%20");
  return query ? `#/library?${query}` : "#/library";
}

const numbers = (s: string) => s.split(",").filter(Boolean).map(Number).filter((n) => Number.isInteger(n));

/** The state in `hash` (the Library's address; anything it does not understand is left out). */
export function decodeLibrary(hash: string): LibraryState {
  const at = hash.indexOf("?");
  if (at < 0) return EMPTY_STATE;
  const p = new URLSearchParams(hash.slice(at + 1));
  const include: Record<string, FilterValue[]> = {};
  const exclude: Record<string, FilterValue[]> = {};
  let ids: number[] | null = null;
  let hasValue: string[] = [];
  let noValue: string[] = [];
  let sort: Sort | null = null;
  let model: number | null = null;
  const fields = p.get("q") ? p.get("fields") : null;
  const tab = p.get("tab") === "folders" ? "folders" : "filters";
  for (const [name, raw] of p) {
    if (name === "has") hasValue = raw.split(",").filter(Boolean);
    else if (name === "none") noValue = raw.split(",").filter(Boolean);
    else if (name === "ids") ids = numbers(raw);
    else if (name === "sort" && raw.replace(/^-/, "")) sort = { column: raw.replace(/^-/, ""), descending: raw.startsWith("-") };
    else if (name === "model") model = numbers(raw)[0] ?? null;
    else if (!RESERVED.has(name) && name.replace(/^-/, "")) {
      const v = decodeValue(raw);
      if (v === undefined) continue;
      const map = name.startsWith("-") ? exclude : include;
      const facet = name.replace(/^-/, "");
      (map[facet] ??= []).push(v);
    }
  }
  return {
    filter: { include, exclude, has_value: hasValue, no_value: noValue, ids },
    search: p.get("q") ?? "",
    options: fields == null ? null : { fields: knownFields(fields.split(",")), fuzzy: p.get("fuzzy") === "1" },
    sort,
    model,
    tab,
    folder: tab === "folders" ? (p.get("in") || null) : null,
    subfolders: tab === "folders" && p.get("sub") === "1",
  };
}

/** Whether the change from `before` to `after` gets its own history entry: a model opening does
 * (Back closes it); typing, filtering, sorting and moving between models replace the entry. */
export function pushes(before: LibraryState | null, after: LibraryState): boolean {
  return before != null && before.model == null && after.model != null;
}

/** The address the Library last showed, for the shell's Library link and other pages' links into it. */
let last = "#/library";

/** The address the Library last showed. */
export function lastLibraryHash(): string {
  return last;
}

/** Note the address the Library shows now. */
export function rememberLibraryHash(hash: string) {
  last = hash;
}

/** A link to one model, for sending to someone. */
export function modelLink(id: number): string {
  return `${location.origin}${location.pathname}${encodeLibrary({ ...EMPTY_STATE, model: id })}`;
}
