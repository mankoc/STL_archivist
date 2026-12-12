// Paths as people know them: the library's name and the folder inside it
// ("Minis › Aradia/Dragon.zip"), the full path on hover and when copied.
import { useQuery } from "@tanstack/react-query";
import { useCallback } from "react";

import { api, unwrap } from "./api/client";

export interface Root {
  library: string;
  root: string;
}

/** Every library folder's root, with its library's name. */
export function rootsOf(libraries: { name: string; folders: { root: string }[] }[]): Root[] {
  return libraries.flatMap((l) => l.folders.filter((f) => f.root).map((f) => ({ library: l.name, root: f.root })));
}

const slashes = (p: string) => p.replace(/\\/g, "/");
/** Windows paths (a drive letter, or `//server`) compare without regard to case. */
const windows = (p: string) => /^[a-zA-Z]:/.test(p) || p.startsWith("//");

/** `path` below the deepest library folder holding it: its library, that folder's root (`/` separators, no
 * trailing one) and the rest. */
export function libraryPath(path: string, roots: Root[]): { library: string; root: string; rel: string } | null {
  const p = slashes(path);
  let best: { library: string; rel: string; depth: number } | null = null;
  for (const r of roots) {
    const base = slashes(r.root).replace(/\/+$/, "");
    if (!base) continue;
    const fold = windows(base) ? (s: string) => s.toLowerCase() : (s: string) => s;
    const inside = fold(p) === fold(base) || fold(p).startsWith(`${fold(base)}/`);
    if (inside && (!best || base.length > best.depth)) best = { library: r.library, rel: p.slice(base.length + 1), depth: base.length };
  }
  return best && { library: best.library, root: p.slice(0, best.depth), rel: best.rel };
}

/** "Library › folder/file", or the path itself outside every library. */
export function shortPath(path: string | null | undefined, roots: Root[]): string {
  if (!path) return "";
  const at = libraryPath(path, roots);
  if (!at) return path;
  return at.rel ? `${at.library} › ${at.rel}` : at.library;
}

/** `shortPath` with the server's libraries. */
export function useShortPath(): (path: string | null | undefined) => string {
  const libs = useQuery({ queryKey: ["libraries"], queryFn: async () => unwrap(await api.GET("/api/libraries")) });
  const data = libs.data;
  return useCallback((path) => shortPath(path, data ? rootsOf(data) : []), [data]);
}
