// Pages addressed by the URL hash (`#/jobs`), so they survive a reload and
// can be bookmarked; no router library needed for a handful of pages.
import { useEffect, useState } from "react";

import { lastLibraryHash } from "../browser/urlState";

/** The pages, by the name in their address. */
export const PAGES = ["library", "find", "duplicates", "libraries", "jobs", "stats", "settings", "help"] as const;
/** One of `PAGES`. */
export type Page = (typeof PAGES)[number];

/** The pages about the whole library: a user limited to part of it does not have them. */
const WHOLE_LIBRARY: ReadonlySet<Page> = new Set(["libraries", "jobs", "duplicates"]);

/** Whether a user has `page` (`limited`: they see part of the library only). */
export function hasPage(page: Page, limited: boolean): boolean {
  return !limited || !WHOLE_LIBRARY.has(page);
}

/** Pages (or settings tabs) that became something else: where their links lead now. */
const MOVED: Record<string, string> = {
  maintenance: "settings/maintenance",
  "settings/patterns": "libraries",
  lookups: "settings/tags",
  folders: "library?tab=folders",
};

/** `hash` with a moved page's address replaced by its new one (else unchanged). */
export function currentHash(hash: string): string {
  const path = hash.replace(/^#\/?/, "");
  const from = Object.keys(MOVED).find((m) => path === m || path.startsWith(`${m}/`));
  return from ? `#/${MOVED[from]}${path.slice(from.length)}` : hash;
}

/** The page an address means (the Library when unknown). */
export function pageFromHash(hash: string): Page {
  const name = currentHash(hash).replace(/^#\/?/, "").split(/[/?]/)[0];
  return (PAGES as readonly string[]).includes(name) ? (name as Page) : "library";
}

/** Rewrite a moved page's address in place (no new history entry). */
function redirect() {
  const to = currentHash(location.hash);
  if (to !== location.hash) history.replaceState(null, "", to);
}

/** The page shown, and a function that goes to another. */
export function usePage(): [Page, (p: Page) => void] {
  const [page, setPage] = useState<Page>(() => {
    redirect();
    return pageFromHash(location.hash);
  });
  useEffect(() => {
    const onHash = () => {
      redirect();
      setPage(pageFromHash(location.hash));
    };
    window.addEventListener("hashchange", onHash);
    return () => window.removeEventListener("hashchange", onHash);
  }, []);
  // The Library comes back with its search, filters and open model.
  return [page, (p) => (location.hash = p === "library" ? lastLibraryHash() : `#/${p}`)];
}
