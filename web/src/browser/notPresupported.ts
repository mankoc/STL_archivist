// Files the presupport detection takes for presupported and someone says are not: what the
// Files tab's right-click menu offers for a file, or for all such files of a folder; and the
// `.stl` files that count as presupported, which the warning's button ticks.

/** A file of the archive as the server lists it (`archive-files`). */
export interface DetectedFile {
  name: string;
  /** It looks presupported. */
  presupported: boolean;
  /** It is marked as a false positive of that. */
  not_presupported: boolean;
}

/** The request the menu sends: the files, and whether they get the mark or lose it. */
export interface PresupportMark {
  names: string[];
  marked: boolean;
}

/** The `.stl` files that count as presupported, by name: not the slicer projects and pictures beside them. */
export function presupportedStl(files: DetectedFile[]): string[] {
  return files.filter((f) => f.presupported && !f.not_presupported && f.name.toLowerCase().endsWith(".stl")).map((f) => f.name).sort((a, b) => a.localeCompare(b, undefined, { sensitivity: "base", numeric: true }));
}

/** What can be done with the files `names`: mark those that look presupported, take the marks
 * away once all of them have it, or nothing (null) when none looks presupported. */
export function presupportMark(files: DetectedFile[], names: string[]): PresupportMark | null {
  const wanted = new Set(names);
  const chosen = files.filter((f) => wanted.has(f.name));
  const detected = chosen.filter((f) => f.presupported && !f.not_presupported);
  if (detected.length > 0) return { names: detected.map((f) => f.name), marked: true };
  const marked = chosen.filter((f) => f.not_presupported);
  return marked.length > 0 ? { names: marked.map((f) => f.name), marked: false } : null;
}

/** The menu item's text. */
export function markLabel({ names, marked }: PresupportMark): string {
  if (names.length === 1) return marked ? "Not presupported (false positive)" : "Detect as presupported again";
  return marked ? `${names.length} files are not presupported (false positives)` : `Detect ${names.length} files as presupported again`;
}
