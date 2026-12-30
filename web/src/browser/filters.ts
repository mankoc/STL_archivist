// The browser's filter model, as the desktop's filter pane: each value cycles
// off → include (+) → exclude (−) → off; a section is "any", "has a value"
// or "has no value" (`setGroup` in chips.ts). The state is the server's FilterSpecDto.
import type { Schemas } from "../api/client";

export type FilterSpec = Schemas["FilterSpecDto"];
export type FilterValue = Schemas["FilterValueDto"];
export type FilterTree = Schemas["FilterTree"];
/** How a value is filtered: only models with it, only those without it, or not at all. */
export type Mark = "include" | "exclude" | undefined;
/** How a section is filtered: only models with any value, only those with none, or not at all. */
export type GroupMark = "has" | "no" | undefined;

/** The filter that lets every model through. */
export const EMPTY: FilterSpec = { include: {}, exclude: {}, has_value: [], no_value: [], ids: null };

/** The groups the server filters by "has a value" / "none" (`queries::GROUPS` in stl-core); others, such as
 * the library every model has, get no such choice. */
export const VALUE_GROUPS: ReadonlySet<string> = new Set([
  "creator", "tag", "source", "date", "sculptor", "collection", "subcollection", "category", "release", "scale", "presupports", "rating", "warning", "path",
]);

const key = (v: FilterValue) => JSON.stringify(v);

function has(list: FilterValue[] | undefined, v: FilterValue): boolean {
  return (list ?? []).some((x) => key(x) === key(v));
}

function without(map: Record<string, FilterValue[]> | undefined, facet: string, v: FilterValue) {
  const next = { ...(map ?? {}) };
  const list = (next[facet] ?? []).filter((x) => key(x) !== key(v));
  if (list.length) next[facet] = list;
  else delete next[facet];
  return next;
}

function withValue(map: Record<string, FilterValue[]> | undefined, facet: string, v: FilterValue) {
  return { ...(map ?? {}), [facet]: [...((map ?? {})[facet] ?? []), v] };
}

/** How `v` is filtered in `spec`. */
export function markOf(spec: FilterSpec, facet: string, v: FilterValue): Mark {
  if (has(spec.include?.[facet], v)) return "include";
  if (has(spec.exclude?.[facet], v)) return "exclude";
  return undefined;
}

/**
 * What a click on a filter-pane row does. A row that expands (a folder, a year, a
 * collection with subcollections) opens or closes, and a double-click filters by it
 * (its second click closes it again, so the row stays as it was); the other rows
 * filter. `detail` is the click count (0 from the keyboard).
 */
export function rowClick(detail: number, expandable: boolean): "toggle" | "filter" | null {
  if (!expandable) return "filter";
  return detail <= 2 ? "toggle" : null;
}

/** The spec after clicking a value: off → include → exclude → off. */
export function cycleValue(spec: FilterSpec, facet: string, v: FilterValue): FilterSpec {
  const mark = markOf(spec, facet, v);
  const include = without(spec.include, facet, v);
  const exclude = without(spec.exclude, facet, v);
  if (mark === undefined) return { ...spec, include: withValue(include, facet, v), exclude };
  if (mark === "include") return { ...spec, include, exclude: withValue(exclude, facet, v) };
  return { ...spec, include, exclude };
}

/** How the section `group` is filtered in `spec`. */
export function groupMarkOf(spec: FilterSpec, group: string): GroupMark {
  if (spec.has_value?.includes(group)) return "has";
  if (spec.no_value?.includes(group)) return "no";
  return undefined;
}

/** A mark filtered as yes or no (`has_value` / `no_value`) shown as a value's include / exclude. */
export function markOfGroup(spec: FilterSpec, group: string): Mark {
  const mark = groupMarkOf(spec, group);
  return mark === "has" ? "include" : mark === "no" ? "exclude" : undefined;
}

/** The spec after clicking a section header: off → has a value → no value → off. */
export function cycleGroup(spec: FilterSpec, group: string): FilterSpec {
  const mark = groupMarkOf(spec, group);
  const hasValue = (spec.has_value ?? []).filter((g) => g !== group);
  const noValue = (spec.no_value ?? []).filter((g) => g !== group);
  if (mark === undefined) return { ...spec, has_value: [...hasValue, group], no_value: noValue };
  if (mark === "has") return { ...spec, has_value: hasValue, no_value: [...noValue, group] };
  return { ...spec, has_value: hasValue, no_value: noValue };
}

/** Whether `spec` lets every model through. */
export function isEmpty(spec: FilterSpec): boolean {
  return (
    !Object.keys(spec.include ?? {}).length &&
    !Object.keys(spec.exclude ?? {}).length &&
    !(spec.has_value ?? []).length &&
    !(spec.no_value ?? []).length &&
    spec.ids == null
  );
}

/**
 * The count shown beside a value: scoped by the other sections while a filter
 * is active. A section the server did not scope (the only active one: its own
 * selection does not narrow its own list) shows its unscoped counts.
 */
export function countOf(tree: FilterTree, kind: string, value: string): number | undefined {
  if (tree.scoped && kind in tree.scoped_counts) return tree.scoped_counts[kind]?.[value] ?? 0;
  return tree.counts[kind]?.[value];
}

/** How many models have any value in a section, under the other filters when those are counted. */
export function groupCount(tree: FilterTree, group: string): number | undefined {
  const scoped = tree.scoped ? tree.scoped_counts.group?.[group] : undefined;
  return scoped ?? tree.counts.group?.[group];
}

/** The group of names that start with a digit. */
export const DIGITS = "0-9";
/** The group of names with neither a letter nor a digit. */
export const NO_LETTER = "#";

/** The group of a long list a name goes in: its first letter (accents and leading
 * punctuation ignored), {@link DIGITS}, or {@link NO_LETTER} without either. */
export function letterOf(name: string): string {
  const first = name.normalize("NFD").match(/[\p{L}\p{N}]/u)?.[0];
  if (first === undefined) return NO_LETTER;
  return /\p{N}/u.test(first) ? DIGITS : [...first.toLocaleUpperCase()][0];
}

/** The items of a long list under one letter. */
export interface LetterGroup<T> {
  letter: string;
  items: T[];
}

/** `items` by {@link letterOf}, keeping their order: digits first, then letters, then the rest. */
export function groupByLetter<T>(items: T[], name: (item: T) => string): LetterGroup<T>[] {
  const groups = new Map<string, T[]>();
  for (const item of items) {
    const letter = letterOf(name(item));
    const list = groups.get(letter);
    if (list) list.push(item);
    else groups.set(letter, [item]);
  }
  const rank = (letter: string) => {
    if (letter === DIGITS) return 0;
    return letter === NO_LETTER ? 2 : 1;
  };
  return [...groups.entries()]
    .map(([letter, list]) => ({ letter, items: list }))
    .sort((a, b) => rank(a.letter) - rank(b.letter) || a.letter.localeCompare(b.letter));
}

/** The values' counts added up; undefined when none has a count. */
export function sumCounts(counts: (number | undefined)[]): number | undefined {
  const known = counts.filter((c) => c !== undefined);
  return known.length ? known.reduce((a, b) => a + b, 0) : undefined;
}
