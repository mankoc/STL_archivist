// Path patterns: the tokens Sort files fills and path parsing reads, and the
// patterns a user saved (the `/api/me/settings` keys `SAVED_PATTERNS` and
// `PARSE_PATTERNS`).

import { pathKey, relativeTo } from "../jobs/libraries";

/** Tokens and their aliases, as `path_pattern::token_field` and `sort_files::values` know them. */
export const TOKENS: { token: string; aliases: string[]; field: string }[] = [
  { token: "creator", aliases: ["author"], field: "Creator" },
  { token: "source", aliases: ["type"], field: "Type (shop or platform)" },
  { token: "title", aliases: ["name"], field: "Title" },
  { token: "date", aliases: ["month"], field: "Date: YYYY-MM, or YYYY" },
  { token: "sculptor", aliases: [], field: "Sculptor" },
  { token: "collection", aliases: ["category"], field: "Collection" },
  { token: "subcollection", aliases: ["subcategory"], field: "Subcollection" },
  { token: "release", aliases: [], field: "Release" },
  { token: "sequence", aliases: [], field: "Position in a series" },
  { token: "url", aliases: [], field: "URL" },
];

/** The pieces the chips under a pattern field add: separators, then the tokens (and, when
 * reading paths, `*` for a folder level to skip). */
export function patternPieces(mode: "sort" | "parse"): { piece: string; label: string; hint: string }[] {
  return [
    { piece: "/", label: "/", hint: "A folder level" },
    { piece: " - ", label: "-", hint: "A dash between two parts" },
    ...(mode === "parse" ? [{ piece: "*", label: "*", hint: "A folder level to skip" }] : []),
    ...TOKENS.map((t) => ({ piece: `{${t.token}}`, label: t.token, hint: t.field })),
  ];
}

/** `pattern` with `piece` added at its end; a `/` never starts it or doubles one. */
export function appendPiece(pattern: string, piece: string): string {
  if (piece === "/" && (pattern === "" || pattern.endsWith("/"))) return pattern;
  return pattern + piece;
}

/** What Sort files does with fields without a value. */
export type MissingMode = "unknown" | "empty" | "text";
/** The choice, and the text for `text`. */
export interface MissingChoice {
  mode: MissingMode;
  text: string;
}

/** A remembered choice (anything else: the default, `unknown`). */
export function missingChoice(value: unknown): MissingChoice {
  const v = value as Partial<MissingChoice> | null | undefined;
  const mode = v?.mode === "empty" || v?.mode === "text" ? v.mode : "unknown";
  return { mode, text: typeof v?.text === "string" ? v.text : "" };
}

/** The request's `missing` (left out: the server's `_unknown`). */
export function missingValue({ mode, text }: MissingChoice): string | undefined {
  return mode === "unknown" ? undefined : mode === "empty" ? "" : text;
}

/** Sort files' patterns. */
export const SAVED_PATTERNS = "sort_patterns";
/** Patterns that parse values out of paths (mass edit). */
export const PARSE_PATTERNS = "parse_patterns";

interface PatternFolder {
  id: number;
  root: string;
  pattern?: string | null;
  subfolder_patterns: { folder: string; pattern: string }[];
}

/** Where a folder lies: its library folder, its path below the root (`""`: the root), and the patterns there. */
export interface FolderPlace {
  id: number;
  root: string;
  rel: string;
  /** Its own pattern (the root's: the library folder's), else `""`. */
  own: string;
  /** The library folder's. */
  library: string;
}

/** The library folder holding `folder` (the deepest one), or null outside every library. */
export function folderPlace(folder: string, libraries: { folders: PatternFolder[] }[]): FolderPlace | null {
  const target = pathKey(folder);
  const holder = libraries
    .flatMap((l) => l.folders)
    .filter((f) => f.root && (target === pathKey(f.root) || target.startsWith(`${pathKey(f.root)}/`)))
    .sort((a, b) => pathKey(b.root).length - pathKey(a.root).length)[0];
  if (!holder) return null;
  const rel = relativeTo(holder.root, folder) ?? "";
  const library = holder.pattern ?? "";
  // A folder's pattern is for the archives directly in it: not the one of a folder above.
  const own = rel ? holder.subfolder_patterns.find((s) => pathKey(`${holder.root.replace(/[\\/]+$/, "")}/${s.folder}`) === target)?.pattern ?? "" : library;
  return { id: holder.id, root: holder.root, rel, own, library };
}

/** The pattern Sort files starts from for the target folder `place`: the one used there, without
 * the levels the target already is in. `""`: none to suggest (no pattern, or a `*` in it, which names nothing). */
export function sortPattern(place: FolderPlace | null): string {
  const parts = (place?.own || place?.library || "").replace(/\\/g, "/").split("/").filter(Boolean);
  const depth = place?.rel ? place.rel.split("/").length : 0;
  const left = parts.slice(Math.min(depth, parts.length - 1)).join("/");
  return left.includes("*") ? "" : left;
}

/** In a Sort files preview: how many files each folder's own pattern names, instead of the typed one. */
export function namedByFolders(rows: { pattern?: string | null }[]): { pattern: string; files: number }[] {
  const files = new Map<string, number>();
  for (const { pattern } of rows) if (pattern) files.set(pattern, (files.get(pattern) ?? 0) + 1);
  return [...files].map(([pattern, n]) => ({ pattern, files: n }));
}

/** "1 archive", "1,200 archives". */
export const archives = (n: number) => `${n.toLocaleString()} archive${n === 1 ? "" : "s"}`;

interface RenameLine {
  id: number;
  folder: string;
  from: string;
  /** The new name, or why the archive keeps its own. */
  to: string;
  pattern: string | null;
  /** The name was taken: a number was added. */
  numbered: boolean;
}

/** A rename preview as its dialog shows it: what is renamed, what cannot be, and a summary. */
export function renamePlan(rows: { id: number; status: string; from: string; to: string; pattern?: string | null }[]): { renames: RenameLine[]; left: RenameLine[]; summary: string } {
  const renames: RenameLine[] = [];
  const left: RenameLine[] = [];
  let same = 0;
  for (const r of rows) {
    if (r.status === "SAME") {
      same += 1;
      continue;
    }
    const moves = r.status === "OK" || r.status === "COLLISION";
    const name = (path: string) => path.slice(Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\")) + 1);
    const from = name(r.from);
    const line = { id: r.id, folder: r.from.slice(0, -from.length - 1), from, to: moves ? name(r.to) : r.to, pattern: r.pattern ?? null, numbered: r.status === "COLLISION" };
    (moves ? renames : left).push(line);
  }
  const parts = [
    renames.length > 0 && `${archives(renames.length)} to rename`,
    same > 0 && `${archives(same)} with the right name already`,
    left.length > 0 && `${archives(left.length)} that cannot be renamed`,
  ];
  return { renames, left, summary: `${parts.filter(Boolean).join(", ") || "No archives"}.` };
}

/** The patterns the libraries' folders use, the most used first. */
export function usedPatterns(libraries: { folders: PatternFolder[] }[]): string[] {
  const uses = new Map<string, number>();
  for (const f of libraries.flatMap((l) => l.folders)) {
    for (const p of [f.pattern, ...f.subfolder_patterns.map((s) => s.pattern)]) if (p) uses.set(p, (uses.get(p) ?? 0) + 1);
  }
  return [...uses].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0])).map(([p]) => p);
}

/** What the file name check finds, in one line. */
export function nameCheckText(c: { checked: number; mismatched: number; missing: number }): string {
  if (c.checked === 0) return "File names: nothing to check (the pattern's last part has no field, or there are no archives).";
  const of = `of ${c.checked.toLocaleString()} archive${c.checked === 1 ? "" : "s"}`;
  if (c.mismatched + c.missing === 0) return c.checked === 1 ? "File names: the archive fits the pattern." : `File names: all ${of.slice(3)} fit the pattern.`;
  const parts = [
    c.mismatched > 0 && `${c.mismatched.toLocaleString()} ${of} ${c.mismatched === 1 ? "has" : "have"} another name`,
    c.missing > 0 && `${c.missing.toLocaleString()} ${c.mismatched > 0 ? "" : `${of} `}${c.missing === 1 ? "lacks" : "lack"} a field the name needs`,
  ];
  return `File names: ${parts.filter(Boolean).join("; ")}.`;
}

/** A field as the crawl names it, for a person: `sculptor_name` is "Sculptor". */
export function fieldLabel(field: string): string {
  const name = field.replace(/_name$/, "");
  return TOKENS.find((t) => t.token === name || t.aliases.includes(name))?.field ?? name.replace(/_/g, " ");
}

/** The saved patterns in a settings value (anything else: none). */
export function savedPatterns(value: unknown): string[] {
  return Array.isArray(value) ? value.filter((p): p is string => typeof p === "string" && p.trim() !== "") : [];
}

/** `list` with `pattern` first (moved there when already saved). */
export function withPattern(list: string[], pattern: string): string[] {
  const p = pattern.trim();
  return p ? [p, ...list.filter((x) => x !== p)] : list;
}

/** The saved patterns without `pattern`. */
export function withoutPattern(list: string[], pattern: string): string[] {
  return list.filter((x) => x !== pattern);
}
