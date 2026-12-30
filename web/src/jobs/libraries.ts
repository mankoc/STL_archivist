// Libraries (the Libraries page): how a library's folders, their state, their
// removal and a relocation check are described.
import type { Schemas } from "../api/client";
import { count } from "../plural";

export type LibraryInfo = Schemas["LibraryInfo"];
export type LibraryFolder = Schemas["LibraryFolder"];
export type Relocation = Schemas["Relocation"];

/** A library folder's sub-folder patterns by pattern: the most used first, folders in name order. */
export function patternGroups(subfolders: { folder: string; pattern: string }[]): { pattern: string; folders: string[] }[] {
  const groups = new Map<string, string[]>();
  for (const s of subfolders) groups.set(s.pattern, [...(groups.get(s.pattern) ?? []), s.folder]);
  return [...groups]
    .map(([pattern, folders]) => ({ pattern, folders: folders.sort((a, b) => a.localeCompare(b, undefined, { sensitivity: "base" })) }))
    .sort((a, b) => b.folders.length - a.folders.length || a.pattern.localeCompare(b.pattern));
}

/** When something was, roughly: "just now", "5 minutes ago", "yesterday", "3 days ago", then the date. `at` is
 * the server's UTC text ("2026-12-13 08:15:00.000000") or ISO 8601. */
export function ago(at: string, now: Date = new Date()): string {
  const iso = /[zZ]|[+-]\d\d:?\d\d$/.test(at) ? at.replace(" ", "T") : `${at.replace(" ", "T")}Z`;
  const t = new Date(iso);
  if (Number.isNaN(t.getTime())) return at;
  const minutes = Math.floor((now.getTime() - t.getTime()) / 60_000);
  if (minutes < 1) return "just now";
  if (minutes < 60) return `${count(minutes, "minute")} ago`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${count(hours, "hour")} ago`;
  const days = Math.floor(hours / 24);
  if (days === 1) return "yesterday";
  if (days < 30) return `${days} days ago`;
  return t.toLocaleDateString();
}

/** A folder's state in one line: "23 archives · 21 records · crawled 2 hours ago". */
export function folderStatus(f: LibraryFolder, now: Date = new Date()): string {
  const parts: string[] = [];
  if (f.archive_count != null) parts.push(count(f.archive_count, "archive"));
  parts.push(count(f.models, "record"));
  parts.push(f.last_crawled_at ? `crawled ${ago(f.last_crawled_at, now)}` : "never crawled");
  return parts.join(" · ");
}

const OPEN_GROUPS = "stl.openPatternGroups";

/** A pattern group's key among the open ones: its library folder and pattern. */
export const groupKey = (folderId: number, pattern: string) => `${folderId}:${pattern}`;

/** The pattern groups left open on the Libraries page (in this browser). */
export function loadOpenGroups(): Set<string> {
  try {
    const v: unknown = JSON.parse(localStorage.getItem(OPEN_GROUPS) ?? "[]");
    return new Set(Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : []);
  } catch {
    return new Set();
  }
}

/** Remember in this browser which libraries are unfolded. */
export function saveOpenGroups(open: Set<string>): void {
  try {
    localStorage.setItem(OPEN_GROUPS, JSON.stringify([...open]));
  } catch {
    /* a convenience only */
  }
}

/** `open` with `key` added (opened) or removed (folded). */
export function withGroup(open: Set<string>, key: string, opened: boolean): Set<string> {
  const next = new Set(open);
  if (opened) next.add(key);
  else next.delete(key);
  return next;
}

/** The badges a folder shows: `[colour, label]`. */
export function folderBadges(f: LibraryFolder): [string, string][] {
  const out: [string, string][] = [];
  if (!f.reachable) out.push(["red", "root not found"]);
  if (f.monitored) out.push(["blue", "monitored"]);
  if (f.origin === "migration") out.push(["gray", "made by the move to libraries"]);
  return out;
}

/** A root compared as paths are: `/` separators, no trailing one, letter case
 * ignored for Windows paths (a drive letter or `\`). */
export function pathKey(p: string): string {
  const windows = /^[a-z]:/i.test(p) || p.includes("\\");
  const s = p.replace(/\\/g, "/").replace(/\/+$/, "");
  return windows ? s.toLowerCase() : s;
}

/** `path` relative to `root` (`/` separators), or null when it is not below it. */
export function relativeTo(root: string, path: string): string | null {
  const r = pathKey(root);
  const p = path.replace(/\\/g, "/").replace(/\/+$/, "");
  if (!pathKey(p).startsWith(`${r}/`)) return null;
  return p.slice(r.length + 1);
}

/** Every folder of every library, with its library. */
export function allFolders(libs: LibraryInfo[]): { folder: LibraryFolder; library: LibraryInfo }[] {
  return libs.flatMap((library) => library.folders.map((folder) => ({ folder, library })));
}

/** The deepest other folder whose root contains `f`'s (it takes `f`'s records when `f` is removed). */
export function outerFolder(f: LibraryFolder, libs: LibraryInfo[]): { folder: LibraryFolder; library: LibraryInfo } | undefined {
  const me = pathKey(f.root);
  return allFolders(libs)
    .filter(({ folder: o }) => o.id !== f.id && o.root !== "" && me.startsWith(`${pathKey(o.root)}/`))
    .sort((a, b) => pathKey(b.folder.root).length - pathKey(a.folder.root).length)[0];
}

const records = (n: number) => `${n} record${n === 1 ? "" : "s"}`;

/** What removing the folder `f` of `lib` does, in words. */
export function folderRemovalText(f: LibraryFolder, lib: LibraryInfo, libs: LibraryInfo[]): string {
  const outer = outerFolder(f, libs);
  const last = lib.folders.length === 1 ? ` It is the only folder of ${lib.name}, so the library goes too.` : "";
  const what =
    f.models === 0
      ? "It has no records."
      : outer
        ? `Its ${records(f.models)} ${f.models === 1 ? "moves" : "move"} to the folder ${outer.folder.root} of ${outer.library.name}, which contains it.`
        : `Its ${records(f.models)} ${f.models === 1 ? "is" : "are"} deleted from the library, with tags and images.`;
  return `${what}${last} The archive files are not touched.`;
}

/** What removing the whole library `lib` does, in words. */
export function libraryRemovalText(lib: LibraryInfo, libs: LibraryInfo[]): string {
  const others = libs.filter((l) => l.id !== lib.id);
  const kept = lib.folders.filter((f) => outerFolder(f, others)).reduce((n, f) => n + f.models, 0);
  const folders = `${lib.folders.length} folder${lib.folders.length === 1 ? "" : "s"}`;
  if (lib.models === 0) return `Its ${folders} go; it has no records. The archive files are not touched.`;
  const gone = lib.models - kept;
  const parts = [];
  if (gone) parts.push(`${records(gone)} ${gone === 1 ? "is" : "are"} deleted from the library, with tags and images`);
  if (kept) parts.push(`${records(kept)} ${kept === 1 ? "moves" : "move"} to folders of other libraries around them`);
  return `Its ${folders} go: ${parts.join("; ")}. The archive files are not touched.`;
}

/** Where a folder of `lib` can move: the other libraries, as `Select` data. */
export function moveTargets(lib: LibraryInfo, libs: LibraryInfo[]): { value: string; label: string }[] {
  return libs.filter((l) => l.id !== lib.id).map((l) => ({ value: String(l.id), label: l.name }));
}

/** What moving a folder out of `lib` does, in words. */
export function folderMoveText(lib: LibraryInfo): string {
  const left = lib.folders.length === 1 ? ` It is the only folder of ${lib.name}, so that library goes.` : "";
  return `Its records go along with their edits, tags and thumbnails; nothing is re-read.${left}`;
}

/** The folder of `lib` at `path` (the one just added), else its last one. */
export function folderAt(lib: LibraryInfo, path: string): LibraryFolder | undefined {
  return lib.folders.find((f) => pathKey(f.root) === pathKey(path)) ?? lib.folders[lib.folders.length - 1];
}

/** A relocation check's outcome in one line. */
export function relocationText(r: Relocation): string {
  const parts = [`${r.found} of ${r.total} archive${r.total === 1 ? "" : "s"} found`];
  if (r.case_only) parts.push(`${r.case_only} with another letter case`);
  if (r.missing) parts.push(`${r.missing} missing`);
  if (r.inner) parts.push(`${r.inner} inner folder${r.inner === 1 ? " moves" : "s move"} along`);
  return parts.join(", ");
}
