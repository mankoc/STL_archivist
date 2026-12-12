// Other pages open the Library page with filters set (Statistics' tiles): an event
// the browser, which stays mounted, listens to.
import type { FilterSpec } from "../browser/filters";

export const OPEN_LIBRARY = "stl-open-library";

/** Go to the Library page with `spec` as its filters (the search is left alone). */
export function openLibrary(spec: FilterSpec) {
  window.dispatchEvent(new CustomEvent<FilterSpec>(OPEN_LIBRARY, { detail: spec }));
  location.hash = "";
}
