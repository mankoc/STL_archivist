// The active filters as chips above the table: one per filtered value, one per
// "has a value / has none" section, and the search. Each chip removes itself.
import { type FilterSpec, type FilterTree, type FilterValue, type GroupMark } from "./filters";
import { stars } from "./printing";
import { warningLabel } from "./warnings";

/** What a chip stands for, which gives its colour. */
export type ChipTone = "include" | "exclude" | "group" | "search";

/** One active filter. */
export interface Chip {
  key: string;
  /** What is filtered ("Creator"). */
  field: string;
  /** The value ("Aradia Miniatures", "not undead", "has none"). */
  value: string;
  tone: ChipTone;
  /** The filter pane section it is in (its group name), none for the search. */
  section?: string;
  /** The spec without this chip's filter (the search chip leaves the spec alone). */
  remove: (spec: FilterSpec) => FilterSpec;
}

/** The facets in the filter pane's order: chip label and section. */
export const FACETS: { facet: string; field: string; section: string }[] = [
  { facet: "library", field: "Library", section: "library" },
  { facet: "creator", field: "Creator", section: "creator" },
  { facet: "tag", field: "Tag", section: "tag" },
  { facet: "source", field: "Type", section: "source" },
  { facet: "date", field: "Date", section: "date" },
  { facet: "sculptor", field: "Sculptor", section: "sculptor" },
  { facet: "collection", field: "Collection", section: "collection" },
  { facet: "subcollection", field: "Subcollection", section: "collection" },
  { facet: "category", field: "Category", section: "category" },
  { facet: "release", field: "Release", section: "release" },
  { facet: "scale", field: "Scale", section: "scale" },
  { facet: "presupports", field: "Presupports", section: "presupports" },
  { facet: "rating", field: "Rating", section: "rating" },
  { facet: "warning", field: "Warning", section: "warning" },
  { facet: "filetype", field: "File type", section: "filetype" },
  { facet: "path", field: "Path", section: "path" },
];

/** The marks filtered as yes or no: their chip label and section (none: not in the pane). */
export const MARKS: { group: string; field: string; section?: string }[] = [
  { group: "check", field: "To check" },
  { group: "print", field: "To print", section: "printing" },
  { group: "printed", field: "Printed", section: "printing" },
];

const key = (v: FilterValue) => JSON.stringify(v);

function without(map: Record<string, FilterValue[]> | undefined, facet: string, v: FilterValue) {
  const next = { ...(map ?? {}) };
  const list = (next[facet] ?? []).filter((x) => key(x) !== key(v));
  if (list.length) next[facet] = list;
  else delete next[facet];
  return next;
}

/** The spec without value `v` of `facet` (included or excluded). */
export function removeValue(spec: FilterSpec, facet: string, v: FilterValue): FilterSpec {
  return { ...spec, include: without(spec.include, facet, v), exclude: without(spec.exclude, facet, v) };
}

/** The spec with a section's "has a value" mark set (undefined: any). */
export function setGroup(spec: FilterSpec, group: string, mark: GroupMark): FilterSpec {
  const hasValue = (spec.has_value ?? []).filter((g) => g !== group);
  const noValue = (spec.no_value ?? []).filter((g) => g !== group);
  return { ...spec, has_value: mark === "has" ? [...hasValue, group] : hasValue, no_value: mark === "no" ? [...noValue, group] : noValue };
}

/** A value as the filter pane shows it. */
export function valueLabel(tree: FilterTree | undefined, facet: string, v: FilterValue): string {
  if (typeof v === "object" && v !== null && "year" in v) {
    const d = v as { year: number; month?: number | null };
    return d.month != null ? `${d.year}-${String(d.month).padStart(2, "0")}` : String(d.year);
  }
  if (facet === "rating" && typeof v === "number") return stars(v);
  if (typeof v === "number") {
    const lists: Record<string, { id: number; name: string }[] | undefined> = {
      library: tree?.libraries, sculptor: tree?.sculptors, collection: tree?.collections, category: tree?.categories,
      release: tree?.releases, scale: tree?.scales,
      subcollection: tree?.subcollections.flatMap((c) => c.subcollections),
    };
    return lists[facet]?.find((x) => x.id === v)?.name ?? `#${v}`;
  }
  const text = String(v);
  // A folder: its last two parts (the whole path on hover).
  if (facet === "path") return text.split("/").filter(Boolean).slice(-2).join(" › ") || text;
  if (facet === "warning") return warningLabel(text);
  return text;
}

/** The chips for `spec` and the `search`, in the filter pane's order, search first. */
export function chipsOf(spec: FilterSpec, tree: FilterTree | undefined, search: string): Chip[] {
  const out: Chip[] = [];
  if (search.trim()) out.push({ key: "search", field: "Search", value: search.trim(), tone: "search", remove: (s) => s });
  if (spec.ids != null) out.push({ key: "ids", field: "Models", value: `${spec.ids.length} chosen`, tone: "include", remove: (s) => ({ ...s, ids: null }) });
  const groupLabel = (g: string) => FACETS.find((f) => f.section === g && f.facet === g)?.field ?? g;
  // The marks: yes or no (the Folders tab sets "To check", the Printing section the others).
  for (const m of MARKS) {
    const mark: GroupMark = spec.has_value?.includes(m.group) ? "has" : spec.no_value?.includes(m.group) ? "no" : undefined;
    if (mark) {
      out.push({
        key: `group:${m.group}`, field: m.field, value: mark === "has" ? "yes" : "no", tone: "group", section: m.section,
        remove: (s) => setGroup(s, m.group, undefined),
      });
    }
  }
  for (const f of FACETS) {
    const mark: GroupMark = spec.has_value?.includes(f.facet) ? "has" : spec.no_value?.includes(f.facet) ? "no" : undefined;
    if (mark) {
      out.push({
        key: `group:${f.facet}`, field: groupLabel(f.facet), value: mark === "has" ? "has a value" : "has none", tone: "group",
        section: f.section, remove: (s) => setGroup(s, f.facet, undefined),
      });
    }
    for (const [tone, list] of [["include", spec.include?.[f.facet]], ["exclude", spec.exclude?.[f.facet]]] as const) {
      for (const v of list ?? []) {
        const label = valueLabel(tree, f.facet, v);
        out.push({
          key: `${tone}:${f.facet}:${key(v)}`, field: f.field, value: tone === "exclude" ? `not ${label}` : label, tone,
          section: f.section, remove: (s) => removeValue(s, f.facet, v),
        });
      }
    }
  }
  return out;
}

/** The sections with an active filter (their titles stand out). */
export function activeSections(spec: FilterSpec): Set<string> {
  return new Set(chipsOf(spec, undefined, "").flatMap((c) => (c.section ? [c.section] : [])));
}
