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
export function chosenFiles(files: ArchiveEntry[], chosen: ReadonlySet<string>): { files: ArchiveEntry[]; size: number; everything: boolean } {
  const real = files.filter((f) => !f.name.endsWith("/"));
  const picked = real.filter((f) => chosen.has(f.name)).sort((a, b) => a.name.localeCompare(b.name, undefined, { sensitivity: "base", numeric: true }));
  return { files: picked, size: picked.reduce((n, f) => n + (f.size ?? 0), 0), everything: picked.length > 0 && picked.length === real.length };
}

/** What becomes of the archive as it is now, by the library's trash folder settings. */
export function fateOfOld(settings: { use_trash_folder: boolean; trash_folder_path: string } | undefined): string {
  return settings?.use_trash_folder && settings.trash_folder_path
    ? "The archive as it is now goes to the trash folder, so the files can be got back from there."
    : "No trash folder is set in the library settings: the files are gone for good.";
}
