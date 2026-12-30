// The Library page's address follows its state: replaced while typing or filtering, a new
// entry when a model opens (Back closes it). Another address for the Library (Back, a link,
// another page's link into it) sets the state through `apply`.
import { useEffect, useRef } from "react";

import { currentHash, pageFromHash } from "../shell/route";
import { decodeLibrary, encodeLibrary, type LibraryState, pushes, rememberLibraryHash } from "./urlState";

/** Keep the address and the page the same: `state` is written to it, and an address opened (a link, Back)
 * is given to `apply`. */
export function useLibraryAddress(active: boolean, state: LibraryState, apply: (s: LibraryState) => void): void {
  const address = encodeLibrary(state);
  const written = useRef<string | null>(null);
  useEffect(() => {
    if (!active) return;
    rememberLibraryHash(address);
    const now = currentHash(location.hash);
    if (now !== address && pageFromHash(now) === "library") {
      const before = written.current != null ? decodeLibrary(written.current) : null;
      if (pushes(before, decodeLibrary(address))) history.pushState(null, "", address);
      else history.replaceState(null, "", address);
    }
    written.current = address;
  }, [active, address]);
  // The latest `apply`, for the listener added once.
  const applyRef = useRef(apply);
  useEffect(() => {
    applyRef.current = apply;
  });
  useEffect(() => {
    const follow = () => {
      const hash = currentHash(location.hash);
      if (pageFromHash(hash) !== "library" || hash === written.current) return;
      const s = decodeLibrary(hash);
      written.current = encodeLibrary(s);
      applyRef.current(s);
    };
    window.addEventListener("hashchange", follow);
    window.addEventListener("popstate", follow);
    return () => {
      window.removeEventListener("hashchange", follow);
      window.removeEventListener("popstate", follow);
    };
  }, []);
}
