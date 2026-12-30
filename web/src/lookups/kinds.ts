// The kinds of values a model can have from a list of their own, and what reads them again.
import { useQueryClient } from "@tanstack/react-query";

import { reloadAfterWrite } from "../api/events";

/** A kind, as the API names it. */
export type Kind = "tag" | "category" | "collection" | "subcollection" | "scale" | "sculptor" | "release";
/** The kinds with their tabs' names, in order. */
export const KINDS: { kind: Kind; label: string }[] = [
  { kind: "tag", label: "Tags" },
  { kind: "category", label: "Categories" },
  { kind: "collection", label: "Collections" },
  { kind: "subcollection", label: "Subcollections" },
  { kind: "scale", label: "Scales" },
  { kind: "sculptor", label: "Sculptors" },
  { kind: "release", label: "Releases" },
];

/** Load again what shows these values, after one was changed. */
export function useRefreshLookups() {
  const queryClient = useQueryClient();
  return async () => {
    await reloadAfterWrite(queryClient, ["lookups", "tree", "rows", "model"]);
  };
}
