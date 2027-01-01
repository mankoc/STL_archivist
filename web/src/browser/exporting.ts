// Export to CSV or JSON (`POST /api/models/export`): the table's visible columns as the
// export's fields, and the download of the file the server streams.
import type { Schemas } from "../api/client";

export type ExportRequest = Schemas["ExportRequest"];

/** The export fields of each table column (the thumbnail has none). */
const FIELDS: Record<string, string[]> = {
  title: ["title"],
  creator: ["creator"],
  source: ["source"],
  date: ["release_year", "release_month"],
  sculptor: ["sculptor"],
  collection: ["collection"],
  subcollection: ["subcollection"],
  category: ["category"],
  release: ["release"],
  scales: ["scales"],
  tags: ["tags"],
  presupports: ["presupports"],
  size: ["archive_size"],
  path: ["archive_path"],
  library: ["library"],
  warning: ["warning"],
  warning_importance: ["warning_importance"],
  sequence: ["sequence"],
  images: ["images"],
  compression: ["compression_rate"],
  to_print: ["to_print"],
  rating: ["rating"],
  prints: ["printed_count"],
  last_printed: ["last_printed"],
  needs_check: ["needs_check"],
  missing: ["is_missing"],
  added: ["created_at"],
  updated: ["updated_at"],
  url: ["url"],
  description: ["description"],
  folder: ["archive_folder"],
  hash: ["archive_hash"],
};

/** The export fields of the table columns `ids` (in their order), after the model's id. */
export function exportFields(ids: string[]): string[] {
  return ["id", ...ids.flatMap((id) => FIELDS[id] ?? [])];
}

/** The file name in a `Content-Disposition` header, or `fallback`. */
export function fileName(disposition: string | null, fallback: string): string {
  return disposition?.match(/filename="([^"]+)"/)?.[1] ?? fallback;
}

/** Ask for the export and save the file the browser receives. */
export async function downloadExport(body: ExportRequest): Promise<void> {
  const resp = await fetch("/api/models/export", {
    method: "POST",
    credentials: "same-origin",
    headers: { "Content-Type": "application/json", "X-Requested-With": "stl-web" },
    body: JSON.stringify(body),
  });
  if (!resp.ok) {
    const err = (await resp.json().catch(() => null)) as { error?: string } | null;
    throw new Error(err?.error ?? `The export failed (${resp.status}).`);
  }
  const url = URL.createObjectURL(await resp.blob());
  const a = document.createElement("a");
  a.href = url;
  a.download = fileName(resp.headers.get("Content-Disposition"), `models.${body.format}`);
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}
