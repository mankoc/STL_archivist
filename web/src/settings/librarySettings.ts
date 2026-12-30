// The library settings query, shared by the Library tab and the sidecar card,
// and saving changes to them.
import { api, ApiError, type Schemas, unwrap } from "../api/client";

export type LibrarySettings = Schemas["Settings"];

/** The revision (`ETag`) of the settings the query last read or saved. */
let revision: string | null = null;

/** The library settings; it notes their revision, which a save sends back. */
export const SETTINGS_QUERY = {
  queryKey: ["settings"],
  queryFn: async (): Promise<LibrarySettings> => {
    const r = await api.GET("/api/settings/library");
    const data = unwrap(r);
    revision = r.response.headers.get("ETag");
    return data;
  },
};

/** The fields of `form` whose values differ from `saved`: what a save sends. */
export function changedFields(saved: LibrarySettings, form: LibrarySettings): Partial<LibrarySettings> {
  const out: Record<string, unknown> = {};
  for (const k of Object.keys(form) as (keyof LibrarySettings)[]) {
    if (JSON.stringify(form[k]) !== JSON.stringify(saved[k])) out[k] = form[k];
  }
  return out as Partial<LibrarySettings>;
}

/**
 * Change the fields in `patch` and return the settings saved. With `checked`, the
 * change is refused (412, {@link changedElsewhere}) when the settings were changed
 * since the query read them: for a form that shows them all.
 */
export async function saveSettings(patch: Partial<LibrarySettings>, checked: boolean): Promise<LibrarySettings> {
  const header = checked && revision ? { "If-Match": revision } : undefined;
  const r = await api.PATCH("/api/settings/library", { params: { header }, body: patch });
  const saved = unwrap(r);
  revision = r.response.headers.get("ETag");
  return saved;
}

/** Whether a save was refused because the settings were changed elsewhere meanwhile. */
export const changedElsewhere = (err: unknown) => err instanceof ApiError && err.status === 412;

/** The presupport patterns as typed, one per line. */
export const patternLines = (text: string) => text.split("\n").map((p) => p.trim()).filter(Boolean);

/** The form to save: what is shown, with the patterns' text as a list. */
export const formBody = (form: LibrarySettings, patterns: string): LibrarySettings => ({ ...form, presupport_patterns: patternLines(patterns) });

/** Whether the form differs from the saved settings. */
export function unsaved(saved: LibrarySettings | undefined, form: LibrarySettings | null, patterns: string): boolean {
  if (!saved || !form) return false;
  return JSON.stringify(formBody(form, patterns)) !== JSON.stringify(saved);
}
