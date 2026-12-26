// The Library's Folders tab: the archives of one folder (directly in it, or with
// its subfolders), on top of the other filters.
import type { FilterSpec } from "./filters";

/** `spec` narrowed to `folder` (the Path section's spelling): the archives directly in it, or
 * with `subfolders` those below it too. Its own facets (`folder`, `subtree`), so that the Path
 * section's values still apply beside it. No folder: `spec` itself. */
export function inFolder(spec: FilterSpec, folder: string | null, subfolders: boolean): FilterSpec {
  if (folder == null) return spec;
  return { ...spec, include: { ...spec.include, [subfolders ? "subtree" : "folder"]: [folder] } };
}

/** The folder's last name, for the bar above its archives. */
export function folderName(folder: string): string {
  const parts = folder.replace(/\\/g, "/").replace(/\/+$/, "").split("/");
  return parts[parts.length - 1] || folder;
}
