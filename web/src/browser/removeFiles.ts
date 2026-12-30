// Choosing files of an archive to remove: ticking files and folders in the Files tab's tree,
// and what the confirmation says.
import type { ArchiveEntry } from "./fileTree";

/** `chosen` with `names` ticked, or without them when all of them were. */
export function toggleFiles(chosen: ReadonlySet<string>, names: string[]): Set<string> {
  const out = new Set(chosen);
  const all = names.every((n) => out.has(n));
  for (const n of names) {
    if (all) out.delete(n);
    else out.add(n);
  }
  return out;
}

/** A folder's checkbox: whether all of its files are ticked, or some. */
export function folderTick(chosen: ReadonlySet<string>, names: string[]): "all" | "some" | "none" {
  const n = names.filter((name) => chosen.has(name)).length;
  return n === 0 ? "none" : n === names.length ? "all" : "some";
}

/** The ticked files still in the archive, by name, their size together, and whether they are all of its files. */
export function chosenFiles<F extends ArchiveEntry>(files: F[], chosen: ReadonlySet<string>): { files: F[]; size: number; everything: boolean } {
  const real = files.filter((f) => !f.name.endsWith("/"));
  const picked = real.filter((f) => chosen.has(f.name)).sort((a, b) => a.name.localeCompare(b.name, undefined, { sensitivity: "base", numeric: true }));
  return { files: picked, size: picked.reduce((n, f) => n + (f.size ?? 0), 0), everything: picked.length > 0 && picked.length === real.length };
}

/** The folder that keeps the whole archive as it was; null when none is set, and nothing can be removed. */
export function trashFolder(settings: { trash_folder_path: string }): string | null {
  return settings.trash_folder_path.trim() || null;
}
