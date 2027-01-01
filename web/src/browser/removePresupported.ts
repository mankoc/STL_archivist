// The presupported files of several archives, to remove them in one go: the dialog's tree
// (archives, and the files in each), which are ticked at first, and what the job is asked.
import type { Schemas } from "../api/client";

/** An archive with presupported `.stl` files. */
export type PresupportedArchive = Schemas["PresupportedArchive"];

/** A file's tick, and its row in the tree. */
export const fileKey = (id: number, name: string) => `${id}/${name}`;

/** The ticks of all of an archive's files. */
export const fileKeys = (a: PresupportedArchive) => a.files.map((f) => fileKey(a.id, f.name));

/** Ticked at first: every file, except in archives whose model files are all presupported: nothing to
 * print without them. */
export function firstTicks(archives: PresupportedArchive[]): Set<string> {
  return new Set(archives.filter((a) => !a.only_presupported).flatMap(fileKeys));
}

/** What the job is asked to remove: the ticked files still listed; how many, and their size. */
export function toRemove(archives: PresupportedArchive[], ticked: ReadonlySet<string>) {
  const chosen = archives.map((a) => ({ ...a, files: a.files.filter((f) => ticked.has(fileKey(a.id, f.name))) })).filter((a) => a.files.length > 0);
  const files = chosen.flatMap((a) => a.files);
  return {
    archives: chosen.map((a) => ({ id: a.id, names: a.files.map((f) => f.name) })),
    paths: chosen.map((a) => a.archive_path),
    files: files.length,
    size: files.reduce((n, f) => n + (f.size ?? 0), 0),
  };
}
