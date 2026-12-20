// Highlighting rows by their stored warnings (Settings → Appearance), and why a warning is raised.
import { formatSize } from "../format";

/** The per-user setting (`/api/me/settings`): highlight rows with warnings. */
export const HIGHLIGHT_WARNINGS = "highlight_warnings";

/** `stl_core::storage::crawl::WARNING_UNREADABLE`. */
export const UNREADABLE = "Unreadable archive";

export type Tone = "unreadable" | "warning";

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

/** Why a warning is raised, from the files that trigger it: how many, how large together
 * and what share of the archive (`archiveSize`) that is, when their sizes are known. */
export function whyText(files: { size?: number | null }[], archiveSize?: number): string {
  if (files.length === 0) return "raised by something the archive lacks, not by a file";
  const count = `${files.length} file${files.length === 1 ? "" : "s"}`;
  const sizes = files.map((f) => f.size).filter((s): s is number => s != null);
  if (sizes.length === 0) return `${count}, marked below`;
  const total = sizes.reduce((a, b) => a + b, 0);
  const share = archiveSize && archiveSize > 0 ? ` (${Math.round((total / archiveSize) * 100)}% of the archive)` : "";
  return `${count}, ${formatSize(total)}${share}, marked below`;
}
