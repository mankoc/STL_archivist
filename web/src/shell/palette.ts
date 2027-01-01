// The command palette (Ctrl+K): pages, frequent actions and models found by the search
// box's text, as one list. What each entry does is data here; `CommandPalette` runs it.
import { EMPTY } from "../browser/filters";
import { keyLabel, PAGE_KEYS } from "../browser/shortcuts";
import { EMPTY_STATE, encodeLibrary } from "../browser/urlState";
import type { JobRequest } from "../jobs/jobs";
import { hasPage, pageFromHash } from "./route";

/** What choosing an entry does: go to an address, start a job, or open a model. */
export type PaletteRun =
  | { go: string }
  | { job: JobRequest; title: string }
  | { model: number };

/** An entry of the command palette. */
export interface PaletteItem {
  id: string;
  group: "Search" | "Models" | "Pages" | "Actions";
  label: string;
  description?: string;
  /** Its keyboard shortcut as people read it (`Alt+1`). */
  keys?: string;
  /** More words it is found by. */
  keywords?: string[];
  run: PaletteRun;
}

type Role = "viewer" | "editor" | "admin";

const at = (role: Role, least: Role) => ["viewer", "editor", "admin"].indexOf(role) >= ["viewer", "editor", "admin"].indexOf(least);

const pageKey = (page: string) => {
  const k = PAGE_KEYS.find((p) => p.page === page);
  return k ? keyLabel(k.hotkey) : undefined;
};

/** The pages and settings tabs `role` may open (`limited`: with part of the library only). */
function pages(role: Role, limited: boolean): PaletteItem[] {
  const allowed = (id: string) => hasPage(pageFromHash(`#/${id}`), limited) && !(limited && id.startsWith("settings/"));
  const page = (id: string, label: string, go: string, keywords: string[] = [], least: Role = "viewer"): PaletteItem[] =>
    at(role, least) && allowed(id) ? [{ id: `page:${id}`, group: "Pages", label, run: { go }, keys: pageKey(id), keywords }] : [];
  return [
    ...page("library", "Library", "#/library", ["models", "browse", "table"]),
    ...page("libraries", "Libraries", "#/libraries", ["folders", "crawl", "patterns"]),
    ...page("jobs", "Jobs", "#/jobs", ["progress", "queue"]),
    ...page("find", "Find by image", "#/find", ["similar", "picture"]),
    ...page("duplicates", "Duplicates", "#/duplicates", ["same", "copies"]),
    ...page("stats", "Statistics", "#/stats", ["counts", "charts"]),
    ...page("settings", "Settings", "#/settings", ["preferences"]),
    ...page("settings/account", "Settings: account", "#/settings/account", ["password", "theme", "colour"]),
    ...page("settings/library", "Settings: library", "#/settings/library", ["thumbnails", "warnings", "ai"]),
    ...page("settings/archives", "Settings: archive files", "#/settings/archives", ["trash", "delete", "sort", "rename"]),
    ...page("settings/tags", "Settings: tags and lookups", "#/settings/tags", ["creators", "collections", "merge"]),
    ...page("settings/maintenance", "Settings: maintenance", "#/settings/maintenance", ["missing", "removed", "restore"]),
    ...page("settings/backups", "Settings: backups", "#/settings/backups", ["export", "import", "restore"], "admin"),
    ...page("settings/users", "Settings: users", "#/settings/users", ["accounts"], "admin"),
    ...page("help", "Help", "#/help", ["guide", "manual"]),
  ];
}

/** A library folder that can be crawled. */
export interface CrawlTarget {
  library: string;
  root: string;
}

/** Jobs started from the palette: a crawl of each library folder (editors), a backup (admins). */
function actions(role: Role, folders: CrawlTarget[]): PaletteItem[] {
  const out: PaletteItem[] = [];
  if (at(role, "editor")) {
    for (const f of folders) {
      out.push({
        id: `crawl:${f.root}`,
        group: "Actions",
        label: `Crawl ${f.library}`,
        description: f.root,
        keywords: ["scan", "update", "new"],
        // No pattern: the crawl uses the one stored for the folder.
        run: { job: { kind: "crawl", folder: f.root }, title: `Crawl ${f.library}` },
      });
    }
  }
  if (at(role, "admin")) {
    out.push({ id: "backup", group: "Actions", label: "Back up now", keywords: ["backup", "save"], run: { job: { kind: "backup" }, title: "Backup" } });
  }
  return out;
}

/** Whether every word of `query` is in the item's label, description or keywords. */
export function matches(item: PaletteItem, query: string): boolean {
  const text = [item.label, item.description ?? "", ...(item.keywords ?? [])].join(" ").toLowerCase();
  return query.toLowerCase().split(/\s+/).filter(Boolean).every((w) => text.includes(w));
}

/** The palette's entries for `query`: the library search for it, the models the server found
 *  for it (already matched), then the pages and actions whose words it has. */
export function paletteItems({ role, limited }: { role: Role; limited: boolean }, query: string, folders: CrawlTarget[], models: { id: number; title: string; creator?: string | null }[]): PaletteItem[] {
  const q = query.trim();
  const search: PaletteItem[] = q
    ? [{ id: "search", group: "Search", label: `Search the library for “${q}”`, run: { go: encodeLibrary({ ...EMPTY_STATE, filter: EMPTY, search: q }) } }]
    : [];
  const found: PaletteItem[] = q
    ? models.map((m) => ({ id: `model:${m.id}`, group: "Models", label: m.title || `Model ${m.id}`, description: m.creator ?? undefined, run: { model: m.id } }))
    : [];
  const rest = [...pages(role, limited), ...(limited ? [] : actions(role, folders))].filter((i) => !q || matches(i, q));
  // A page or action the words name comes first (Enter on "jobs" opens Jobs); otherwise Enter searches.
  return [...rest, ...search, ...found];
}

/** The address that opens model `id` in the Library. */
export function modelHash(id: number): string {
  return encodeLibrary({ ...EMPTY_STATE, model: id });
}
