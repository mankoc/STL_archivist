// The library settings query, shared by the Library tab and the sidecar card.
import { api, type Schemas, unwrap } from "../api/client";

export type LibrarySettings = Schemas["Settings"];

export const SETTINGS_QUERY = {
  queryKey: ["settings"],
  queryFn: async (): Promise<LibrarySettings> => unwrap(await api.GET("/api/settings/library")),
};

/** The presupport patterns as typed, one per line. */
export const patternLines = (text: string) => text.split("\n").map((p) => p.trim()).filter(Boolean);

/** The form to save: what is shown, with the patterns' text as a list. */
export const formBody = (form: LibrarySettings, patterns: string): LibrarySettings => ({ ...form, presupport_patterns: patternLines(patterns) });

/** Whether the form differs from the saved settings. */
export function unsaved(saved: LibrarySettings | undefined, form: LibrarySettings | null, patterns: string): boolean {
  if (!saved || !form) return false;
  return JSON.stringify(formBody(form, patterns)) !== JSON.stringify(saved);
}
