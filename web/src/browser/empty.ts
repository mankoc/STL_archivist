// What the Library page says when no model is listed.

/** Why the Library page has nothing to list. */
export type EmptyKind = "loading" | "no-libraries" | "no-models" | "filtered" | "limited";

/** Why nothing is listed: no library yet, libraries without models, or filters
 * and search that match nothing (`libraries` is undefined while loading); or none of the models
 * are for a user `limited` to part of the library. */
export function emptyKind(libraries: number | undefined, filtered: boolean, limited = false): EmptyKind {
  if (filtered) return "filtered";
  if (limited) return "limited";
  if (libraries === undefined) return "loading";
  return libraries === 0 ? "no-libraries" : "no-models";
}
