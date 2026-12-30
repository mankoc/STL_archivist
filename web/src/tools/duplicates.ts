// Duplicate finders: which job's result to show, and how to label it.
import type { Schemas } from "../api/client";

export type Job = Schemas["JobInfo"];
export type JobResult = Schemas["JobResult"];
/** The three duplicate finders, each a tab. */
export type Finder = "content" | "images" | "metadata";

/** Each finder's kind of job. */
export const FINDER_KIND: Record<Finder, string> = {
  content: "find_content_duplicates",
  images: "find_image_duplicates",
  metadata: "find_metadata_duplicates",
};

/** The columns the metadata finder can compare, with their labels. */
export const METADATA_COLUMNS = [
  ["title", "Title"], ["creator", "Creator"], ["source", "Source"], ["sculptor", "Sculptor"], ["collection", "Collection"],
  ["subcollection", "Subcollection"], ["category", "Category"], ["release", "Release"], ["scale", "Scale"],
].map(([value, label]) => ({ value, label }));

/** The newest job of a finder: the one whose progress or result is shown. */
export function latestJob(jobs: Job[] | undefined, finder: Finder): Job | undefined {
  return (jobs ?? []).filter((j) => j.kind === FINDER_KIND[finder]).reduce<Job | undefined>((a, j) => (!a || j.id > a.id ? j : a), undefined);
}

/** "3 bits differ" / "similarity 0.962" / "100 %". */
export function scoreLabel(method: string, best: number): string {
  if (method !== "dhash") return `similarity ${best.toFixed(3)}`;
  if (best === 0) return "identical";
  return best === 1 ? "1 bit differs" : `${best} bits differ`;
}

/** A share (0 to 1) as a percentage with at most one decimal. */
export function percentLabel(fraction: number): string {
  return `${Math.round(fraction * 1000) / 10} %`;
}

/** Rows whose titles or paths contain every word of `text` (case-insensitive). */
export function matches(text: string, ...fields: (string | null | undefined)[]): boolean {
  const words = text.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return true;
  const hay = fields.map((f) => f ?? "").join("\n").toLowerCase();
  return words.every((w) => hay.includes(w));
}

/** How a pair list is ordered: as found (most shared first), or by the larger
 *  archive of each pair; pairs of unknown size go last. */
export type PairSort = "found" | "largest" | "smallest";

/** The pairs by the size of their larger archive, those without a size last; `found` keeps the order. */
export function sortPairs<T extends { size_a?: number | null; size_b?: number | null }>(rows: T[], sort: PairSort): T[] {
  if (sort === "found") return rows;
  const size = (p: T) => Math.max(p.size_a ?? -1, p.size_b ?? -1);
  const sign = sort === "largest" ? -1 : 1;
  return [...rows].sort((x, y) => {
    const [a, b] = [size(x), size(y)];
    if (a < 0 || b < 0) return (a < 0 ? 1 : 0) - (b < 0 ? 1 : 0);
    return sign * (a - b);
  });
}

/** How many results a page lists. */
export const PAGE_SIZE = 100;

/** How many pages `n` results take (at least one). */
export function pageCount(n: number, size = PAGE_SIZE): number {
  return Math.max(1, Math.ceil(n / size));
}

/** Page `page` (1-based) of `rows`, clamped to the last page. */
export function pageOf<T>(rows: T[], page: number, size = PAGE_SIZE): T[] {
  const p = Math.min(Math.max(1, page), pageCount(rows.length, size));
  return rows.slice((p - 1) * size, p * size);
}

/** What became of an archive deleted from a result list, by its delete_files
 *  job (`undefined` until the job list has it). */
export type Deletion = { state: "deleting" | "deleted" | "failed"; message?: string };

/** What became of a deletion, from its job. */
export function deletion(job: Job | undefined): Deletion {
  if (!job || job.state === "queued" || job.state === "running") return { state: "deleting" };
  if (job.state === "done") return { state: "deleted" };
  return { state: "failed", message: job.message || job.state };
}

/** That, in words. */
export function deletionLabel(d: Deletion): string {
  return d.state === "deleting" ? "Deleting…" : d.state === "deleted" ? "Deleted" : `Not deleted: ${d.message}`;
}

/** The archives that pairs link, directly or through others: one group each, its members
 *  in the order the pairs name them, groups in the order of their first pair. */
export function groupsOfPairs(pairs: { id_a: number; id_b: number }[]): number[][] {
  const parent = new Map<number, number>();
  const root = (id: number): number => {
    let r = id;
    while (parent.get(r) !== r) r = parent.get(r)!;
    // Shorten the path for the next lookups.
    for (let n = id; n !== r; ) {
      const next = parent.get(n)!;
      parent.set(n, r);
      n = next;
    }
    return r;
  };
  const seen: number[] = [];
  for (const { id_a, id_b } of pairs) {
    for (const id of [id_a, id_b]) {
      if (!parent.has(id)) {
        parent.set(id, id);
        seen.push(id);
      }
    }
    const [a, b] = [root(id_a), root(id_b)];
    if (a !== b) parent.set(b, a);
  }
  const groups = new Map<number, number[]>();
  for (const id of seen) {
    const r = root(id);
    groups.set(r, [...(groups.get(r) ?? []), id]);
  }
  return [...groups.values()];
}

/** What a group member is judged by (a table row's fields). */
export type Member = Pick<Schemas["Row"], "id" | "archive_size" | "created_at" | "images" | "library_id" | "is_missing">;

/** Which one to keep of a group: the largest archive, the newest record, the one with the
 *  most images, or the one in a preferred library. */
export type KeepRule = "largest" | "newest" | "images" | "library";

/** The rules, with their labels. */
export const KEEP_RULES: { value: KeepRule; label: string }[] = [
  { value: "largest", label: "the largest archive" },
  { value: "newest", label: "the newest" },
  { value: "images", label: "the one with the most images" },
  { value: "library", label: "the one in a library" },
];

/** The member `rule` keeps (`library`: the one to prefer). An archive on disk beats a missing
 *  one; then the rule; then more images, a larger archive, the lower id. */
export function keeper(members: Member[], rule: KeepRule, library?: number | null): number | undefined {
  const score = (m: Member): number[] => {
    const first =
      rule === "largest" ? (m.archive_size ?? 0)
      : rule === "newest" ? Date.parse(m.created_at ?? "") || 0
      : rule === "images" ? m.images
      : m.library_id === library ? 1 : 0;
    return [m.is_missing ? 0 : 1, first, m.images, m.archive_size ?? 0, -m.id];
  };
  const better = (a: number[], b: number[]) => {
    for (let i = 0; i < a.length; i++) if (a[i] !== b[i]) return a[i] > b[i];
    return false;
  };
  let best: Member | undefined;
  for (const m of members) if (!best || better(score(m), score(best))) best = m;
  return best?.id;
}

/** A group's decision: the member kept and those to delete. */
export type Resolution = { keep: number; remove: number[] };

/** Each group resolved: the member chosen by hand (`chosen`, by the group's first id) or by
 *  `rule`. Groups whose members are not all known yet are left out. */
export function resolve(groups: number[][], members: ReadonlyMap<number, Member>, rule: KeepRule, library: number | null, chosen: ReadonlyMap<number, number>): Resolution[] {
  const out: Resolution[] = [];
  for (const g of groups) {
    const known = g.map((id) => members.get(id)).filter((m): m is Member => m != null);
    if (known.length !== g.length || g.length < 2) continue;
    const keep = chosen.get(g[0]) ?? keeper(known, rule, library)!;
    out.push({ keep, remove: g.filter((id) => id !== keep) });
  }
  return out;
}

/** Why the settings let no archive file be deleted; null: they do. */
export function deletionBlocked(s: { allow_file_delete: boolean; use_trash_folder: boolean; trash_folder_path: string }): string | null {
  if (!s.allow_file_delete) return "Deleting files is off: turn on “Allow Delete files” in Settings → Archive files";
  if (s.use_trash_folder && !s.trash_folder_path.trim()) return "No trash folder is set: choose one in Settings → Archive files, or turn it off there";
  return null;
}
