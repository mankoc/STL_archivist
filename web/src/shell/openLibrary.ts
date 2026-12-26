// Other pages open the Library page with filters set (Statistics' tiles): through its
// address, which the browser (it stays mounted) follows.
import type { FilterSpec } from "../browser/filters";
import { decodeLibrary, encodeLibrary, lastLibraryHash } from "../browser/urlState";

/** Go to the Library page with `spec` as its filters (the search and sort are left alone). */
export function openLibrary(spec: FilterSpec) {
  location.hash = encodeLibrary({ ...decodeLibrary(lastLibraryHash()), filter: spec, model: null });
}
