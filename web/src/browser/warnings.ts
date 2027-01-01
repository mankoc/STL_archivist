// Highlighting rows by their stored warnings (Settings → Appearance), and why a warning is raised.
import { formatSize } from "../format";
import type { FilterSpec } from "./filters";

/** The per-user setting (`/api/me/settings`): highlight rows with warnings. */
export const HIGHLIGHT_WARNINGS = "highlight_warnings";

/** `stl_core::storage::crawl::WARNING_UNREADABLE`. */
export const UNREADABLE = "Unreadable archive";

/** How a row with warnings is highlighted. */
export type Tone = "unreadable" | "warning";

/** `stl_core::storage::warnings::CODES`: the warning filter's values, in its order, and their names. */
export const WARNING_LABELS: Record<string, string> = {
  presupported: "Models with presupported stl",
  no_images: "Archive without images",
  nested: "Nested archives",
  no_printable: "Archive without printable files",
  low_compression: "Archive with low compression rate",
  unreadable: "Unreadable archive",
  name_mismatch: "File name does not match the pattern",
  name_needs: "File name pattern needs fields",
};

/** A warning filter value's name: a code's, or the value (a filter saved before codes). */
export function warningLabel(value: string): string {
  return WARNING_LABELS[value] ?? value;
}

/** The warning filter's values: the known codes in their order, then any other the tree has. */
export function warningCodes(counted: string[]): string[] {
  const known = Object.keys(WARNING_LABELS);
  return [...known.filter((c) => counted.includes(c)), ...counted.filter((c) => !known.includes(c)).sort()];
}

/** The warnings `filter` asks for (all of them for "any warning"): what the Warning importance
 * column is about (`FilterSpec::warning_codes` in stl-core). */
export function filteredWarnings(filter: FilterSpec): string[] {
  const chosen = filter.include?.warning;
  if (chosen) return chosen.filter((v) => typeof v === "string");
  return filter.has_value?.includes("warning") ? Object.keys(WARNING_LABELS) : [];
}

/** A row's colour from its warnings (one per line): red for an unreadable archive, else yellow. */
export function rowTone(warning: string | null | undefined): Tone | null {
  const lines = warningLines(warning);
  if (lines.length === 0) return null;
  return lines.some((l) => l.startsWith(UNREADABLE)) ? "unreadable" : "warning";
}

/** The warnings each archive member triggers, from Warning details' sections. */
export function warningsByFile(sections: { warning: string; members: { name: string }[] }[]): Map<string, string[]> {
  const out = new Map<string, string[]>();
  for (const s of sections) {
    for (const m of s.members) out.set(m.name, [...(out.get(m.name) ?? []), s.warning]);
  }
  return out;
}

/** A model's warnings, one per line (empty lines left out). */
export function warningLines(warning: string | null | undefined): string[] {
  return (warning ?? "").split("\n").map((l) => l.trim()).filter(Boolean);
}

/** The warnings that files raise: with none, the warning is older than the rules or the file list. */
const BY_FILES = [WARNING_LABELS.presupported, WARNING_LABELS.nested];

/** Why `warning` is raised, from the files that trigger it: how many, how large together
 * and what share of the archive (`archiveSize`) that is, when their sizes are known. */
export function whyText(warning: string, files: { size?: number | null }[], archiveSize?: number): string {
  if (files.length === 0) return BY_FILES.includes(warning) ? "out of date: no file matches it now; Rescan clears it" : "about the archive as a whole, not a file in it";
  const count = `${files.length} file${files.length === 1 ? "" : "s"}`;
  const sizes = files.map((f) => f.size).filter((s): s is number => s != null);
  if (sizes.length === 0) return `${count}, marked below`;
  const total = sizes.reduce((a, b) => a + b, 0);
  const share = archiveSize && archiveSize > 0 ? ` (${Math.round((total / archiveSize) * 100)}% of the archive)` : "";
  return `${count}, ${formatSize(total)}${share}, marked below`;
}
