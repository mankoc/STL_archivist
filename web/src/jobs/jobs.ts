// Job display helpers.
import type { Schemas } from "../api/client";

export type Job = Schemas["JobInfo"];
export type JobRequest = Schemas["JobRequest"];

/** The states of a job that has not ended. */
export const ACTIVE: Job["state"][] = ["queued", "running"];

/** Whether a job waits or runs. */
export function isActive(job: Job): boolean {
  return ACTIVE.includes(job.state);
}

/** Percent done, or null while the total is unknown. */
export function percent(job: Job): number | null {
  if (job.total <= 0) return job.state === "done" ? 100 : null;
  return Math.min(100, Math.round((job.done / job.total) * 100));
}

/** The colour of each state. */
export const STATE_COLOR: Record<Job["state"], string> = {
  queued: "gray",
  running: "blue",
  done: "green",
  failed: "red",
  cancelled: "orange",
};

/** Paused: a queued or running job that waits until it is resumed. */
export function isPaused(job: Job): boolean {
  return job.paused && isActive(job);
}

/** The badge: the state, or "paused". */
export function stateLabel(job: Job): string {
  return isPaused(job) ? "paused" : job.state;
}

/** A job's colour: its state's, or yellow while it is paused. */
export function stateColor(job: Job): string {
  return isPaused(job) ? "yellow" : STATE_COLOR[job.state];
}

const KIND_LABEL: Record<string, string> = {
  crawl: "Crawl",
  verify_archives: "Verify archives",
  recompute_dhashes: "Recompute image hashes",
  prune_images: "Prune images",
  remove_pdf_images: "Remove PDF images",
  render_previews: "Render missing previews",
  compact_database: "Compact database",
  compute_embeddings: "Compute embeddings",
  find_content_duplicates: "Find duplicate STL files",
  find_image_duplicates: "Find duplicate images",
  find_metadata_duplicates: "Find duplicate metadata",
  find_duplicate_entries: "Find duplicate entries",
  find_moved: "Find moved in DB",
  search_folder: "Search in folder",
  recheck_warnings: "Re-check warnings",
  generate_sidecars: "Rebuild sidecars",
  read_file_lists: "Read missing file lists",
  reread_links: "Re-read links and info.json",
  remove_sidecars: "Remove sidecars",
  clean_sidecars: "Clean sidecars",
  backup: "Backup",
  rescan: "Rescan",
  install_components: "Download components",
  remove_components: "Remove components",
  update_folders: "Update libraries",
  relocate_library: "Move library",
  clear_library: "Delete all records",
  generate_thumbnails: "Generate thumbnails",
  check_supports: "Check for supports",
  delete_files: "Delete files",
  remove_archive_files: "Remove files from an archive",
  remove_files_from_archives: "Remove files from archives",
  sort_files: "Sort files",
  rename_files: "Rename files",
  ai_suggest: "AI suggestion",
  ai_tag: "AI tagging",
  ai_fields: "AI data",
  ai_fill: "AI fill",
  ai_pattern: "Infer pattern",
  ai_check: "AI metadata check",
};

/** "Crawl D:/STL/Patreon", "Verify archives", … */
export function describe(job: Job, short: (path: string) => string = (p) => p): string {
  const label = KIND_LABEL[job.kind] ?? job.kind;
  const r = job.request as { folder?: string; root?: string; all?: boolean; keep?: number; warning?: string };
  if (r.folder) return `${label} ${short(r.folder)}`;
  if (r.root) return `${label} to ${short(r.root)}`;
  if (r.warning) return `${label} (${r.warning === "no_images" ? "images" : "presupport"})`;
  if (r.keep !== undefined) return `${label} (keep ${r.keep})`;
  if (r.all) return `${label} (all)`;
  return label;
}

/** Seconds as "45 s", "3 min 05 s", "2 h 07 min". */
export function duration(seconds: number): string {
  const s = Math.max(0, Math.round(seconds));
  if (s < 60) return `${s} s`;
  if (s < 3600) return `${Math.floor(s / 60)} min ${String(s % 60).padStart(2, "0")} s`;
  return `${Math.floor(s / 3600)} h ${String(Math.floor((s % 3600) / 60)).padStart(2, "0")} min`;
}

/** How long a job ran (or has been running). */
export function elapsed(job: Job, now: number): string | null {
  if (job.started_at == null) return null;
  return duration((job.finished_at ?? now) - job.started_at);
}

/** Seconds left at the rate so far, once there is enough to go by (5 s and one item). */
export function remaining(job: Job, now: number): number | null {
  if (job.state !== "running" || job.paused || job.started_at == null || job.total <= 0 || job.done <= 0) return null;
  const spent = now - job.started_at;
  if (spent < 5) return null;
  return (spent / job.done) * Math.max(0, job.total - job.done);
}

/** "1,234 / 8,000 (15%) · about 12 min left" for a running job with a total. */
export function progressText(job: Job, now: number): string | null {
  if (job.state !== "running" || job.total <= 0) return null;
  const count = `${job.done.toLocaleString()} / ${job.total.toLocaleString()} (${percent(job)}%)`;
  const left = remaining(job, now);
  return left == null ? count : `${count} · about ${duration(left)} left`;
}

/** A crawl's archives added, deleted and updated so far ("New: 3 · Deleted: 0 · Updated: 12"). */
export function countsText(job: Job): string | null {
  const c = job.counts;
  if (!c) return null;
  return `New: ${c.new.toLocaleString()} · Deleted: ${c.deleted.toLocaleString()} · Updated: ${c.updated.toLocaleString()}`;
}

export type JobChanges = Schemas["JobChanges"];

/** The changes view's text: each non-empty list under its heading, with what the server left out. */
export function changesText(counts: Job["counts"], changes: JobChanges | null | undefined): string {
  if (!counts || !changes) return "";
  const sections = (
    [
      ["New", counts.new, changes.new],
      ["Deleted", counts.deleted, changes.deleted],
      ["Updated", counts.updated, changes.updated],
    ] as const
  )
    .filter(([, n]) => n > 0)
    .map(([title, n, paths]) => {
      const more = n > paths.length ? [`… and ${(n - paths.length).toLocaleString()} more`] : [];
      return [`${title} (${n.toLocaleString()})`, ...paths.map((p) => `  ${p}`), ...more].join("\n");
    });
  return sections.length ? sections.join("\n\n") : "No archives added, deleted or updated.";
}

/** Newest first, with active jobs on top. */
export function sortJobs(jobs: Job[]): Job[] {
  return [...jobs].sort((a, b) => Number(isActive(b)) - Number(isActive(a)) || b.id - a.id);
}

/** Add a job just submitted to a cached list, unless its events got there
 *  first (a quick job can finish before the submit response arrives). */
export function addJob(old: Job[] | undefined, job: Job): Job[] {
  const list = old ?? [];
  return list.some((j) => j.id === job.id) ? list : [...list, job];
}
