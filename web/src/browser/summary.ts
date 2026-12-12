// The details pane with several models selected: what they have in common.

export interface SummaryRow {
  creator?: string | null;
  warning?: string | null;
  archive_size?: number | null;
}

export interface Summary {
  /** Models with warnings. */
  warned: number;
  /** Their creators, most frequent first (models without one left out). */
  creators: string[];
  /** Models without a creator. */
  noCreator: number;
  /** Their archives' sizes added up. */
  size: number;
}

export function summarise(rows: SummaryRow[]): Summary {
  const byCreator = new Map<string, number>();
  let warned = 0;
  let noCreator = 0;
  let size = 0;
  for (const r of rows) {
    if ((r.warning ?? "").trim()) warned++;
    const c = (r.creator ?? "").trim();
    if (c) byCreator.set(c, (byCreator.get(c) ?? 0) + 1);
    else noCreator++;
    size += r.archive_size ?? 0;
  }
  const creators = [...byCreator.entries()].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0])).map(([c]) => c);
  return { warned, creators, noCreator, size };
}

/** Up to `max` names, then "and N more". */
export function someNames(names: string[], max = 3): string {
  if (names.length <= max) return names.join(", ");
  return `${names.slice(0, max).join(", ")} and ${names.length - max} more`;
}
