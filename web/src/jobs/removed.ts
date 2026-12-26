// Restore packages ("Remove from library" keeps the removed records 30 days): texts.
import type { Schemas } from "../api/client";
import { count } from "../plural";

export type RemovedPackage = Schemas["RemovedPackage"];
export type RestoredModels = Schemas["RestoredModels"];

/** What a restore did, for its notice. */
export function restoredMessage(r: RestoredModels): string {
  const parts = [`${count(r.restored.length, "model")} restored`];
  if (r.skipped.length) {
    parts.push(`${count(r.skipped.length, "archive")} not: in the library again or its library is gone (kept in the package)`);
  }
  return `${parts.join("; ")}.`;
}

/** A package's line in the list: when, by whom, how many, which. */
export function packageLabel(p: RemovedPackage, locale?: string): string {
  const when = new Date(p.created * 1000).toLocaleString(locale, { dateStyle: "medium", timeStyle: "short" });
  const which = p.sample.join(", ") + (p.models > p.sample.length ? ", …" : "");
  return `${when} · ${p.user || "?"} · ${count(p.models, "record")}${which ? ` (${which})` : ""}`;
}
