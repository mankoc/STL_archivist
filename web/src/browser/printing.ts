// The print queue, the prints made and the rating, as the details pane, the table and the
// filter pane show them.

/** A rating as stars ("★★★☆☆"); empty without one. */
export function stars(rating: number | null | undefined): string {
  if (!rating) return "";
  const n = Math.max(1, Math.min(5, Math.round(rating)));
  return "★".repeat(n) + "☆".repeat(5 - n);
}

/** Today in this computer's calendar, as `YYYY-MM-DD` (the day a print is recorded). */
export function localDay(now: Date = new Date()): string {
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
}

/** "Printed twice, last on 2026-12-26"; "Not printed yet". */
export function printedText(count: number, last: string | null | undefined): string {
  if (count <= 0) return "Not printed yet";
  const times = count === 1 ? "once" : count === 2 ? "twice" : `${count} times`;
  return last ? `Printed ${times}, last on ${last}` : `Printed ${times}`;
}

/** Mass edit's choice that leaves the queue or the rating as it is. */
export const LEAVE = "leave";

/** The request body for a mass change: what to do with the queue and the rating (`LEAVE`: nothing). */
export function massPrintChange(queue: string, rating: string): { queue?: "add" | "remove"; rating?: number } | null {
  const out: { queue?: "add" | "remove"; rating?: number } = {};
  if (queue === "add" || queue === "remove") out.queue = queue;
  if (/^[0-5]$/.test(rating)) out.rating = Number(rating);
  return Object.keys(out).length ? out : null;
}
