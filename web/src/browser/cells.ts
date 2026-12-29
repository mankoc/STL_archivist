// Table cells that show more than a field's text: the path, the URL, and an edit being saved.

/** The per-user setting (`/api/me/settings`): the Path column shows paths below their library folder. */
export const RELATIVE_PATHS = "relative_paths";

/** The Path column's text: the absolute path, or the path below the library folder
 * (`rel_path`, `/` form) spelled with the absolute path's separator. */
export function shownPath(archivePath: string | null | undefined, relPath: string, relative: boolean): string {
  if (!relative) return archivePath ?? "";
  return archivePath?.includes("\\") ? relPath.split("/").join("\\") : relPath;
}

/** A cell whose new text is being saved. */
export interface SavedCell {
  id: number;
  column: string;
  text: string;
}

/** The text a cell shows while it is saved, the last one typed; undefined when nothing is. */
export function savedText(saving: SavedCell[], id: number, column: string): string | undefined {
  return saving.filter((c) => c.id === id && c.column === column).at(-1)?.text;
}

/** `rows` with `fresh` in the place of its model; the same array when it is not among them. */
export function withRow<R extends { id: number }>(rows: R[], fresh: R): R[] {
  return rows.some((r) => r.id === fresh.id) ? rows.map((r) => (r.id === fresh.id ? fresh : r)) : rows;
}

/** Where a URL cell links to: web addresses only (anything else stays plain text). */
export function webHref(url: string | null | undefined): string | null {
  const u = url?.trim();
  if (!u) return null;
  try {
    const parsed = new URL(u);
    return parsed.protocol === "http:" || parsed.protocol === "https:" ? parsed.href : null;
  } catch {
    return null;
  }
}
