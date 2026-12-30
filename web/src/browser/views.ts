// Saved views: a name for the Library page's search, filters, sort and tab (its address,
// without the model open) and the table's columns, kept per user (`/api/me/settings` key
// `saved_views`).
import { type ColumnChoice, idsFrom } from "./columns";
import { encodeLibrary, type LibraryState } from "./urlState";

/** The per-user setting (`/api/me/settings`) that holds the views. */
export const SAVED_VIEWS_KEY = "saved_views";
/** Views a user keeps at most. */
export const MAX_VIEWS = 50;
/** The longest name of a view, in characters. */
export const MAX_NAME = 80;

/** A filter, search, order and choice of columns, saved under a name. */
export interface SavedView {
  name: string;
  /** The Library page's address (`#/library?…`). */
  hash: string;
  columns: ColumnChoice;
}

const isText = (v: unknown): v is string => typeof v === "string";

/** The stored setting as views (entries that are not one are skipped). */
export function viewsFrom(stored: unknown): SavedView[] {
  if (!Array.isArray(stored)) return [];
  return stored.flatMap((v: unknown) => {
    if (typeof v !== "object" || v == null) return [];
    const { name, hash, columns } = v as Record<string, unknown>;
    if (!isText(name) || !name.trim() || !isText(hash) || !hash.startsWith("#/library")) return [];
    const c = (columns ?? {}) as Record<string, unknown>;
    const order = Array.isArray(c.order) ? c.order.filter(isText) : [];
    return [{ name, hash, columns: { hidden: idsFrom(c.hidden), shown: idsFrom(c.shown), order } }];
  });
}

/** A view of `state` and `columns` named `name` (the model open is not part of it). */
export function viewOf(name: string, state: LibraryState, columns: ColumnChoice): SavedView {
  return { name: name.trim().slice(0, MAX_NAME), hash: encodeLibrary({ ...state, model: null }), columns };
}

/** `views` with `view`, replacing one of the same name (case aside), sorted by name. */
export function withView(views: SavedView[], view: SavedView): SavedView[] {
  const same = (v: SavedView) => v.name.toLocaleLowerCase() === view.name.toLocaleLowerCase();
  return [...views.filter((v) => !same(v)), view].sort((a, b) => a.name.localeCompare(b.name));
}

/** The views without the one named `name`. */
export function withoutView(views: SavedView[], name: string): SavedView[] {
  return views.filter((v) => v.name !== name);
}
