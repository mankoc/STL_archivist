// One dialog at a time in a page or card: a discriminated union (`{ kind: "rename", … }`)
// instead of a flag per dialog, so that opening one closes the other.
import { useCallback, useState } from "react";

/** `state` as dialog `kind`, if it is the one open. */
export function dialogOf<D extends { kind: string }, K extends D["kind"]>(state: D | null, kind: K): Extract<D, { kind: K }> | null {
  return state?.kind === kind ? (state as Extract<D, { kind: K }>) : null;
}

/** `state` after dialog `kind` closed: unchanged when another one is open. */
export function closed<D extends { kind: string }>(state: D | null, kind: D["kind"]): D | null {
  return state?.kind === kind ? null : state;
}

/** One dialog at a time: the open one, and functions to open one and to close one by its kind. */
export function useDialog<D extends { kind: string }>() {
  const [dialog, setDialog] = useState<D | null>(null);
  const close = useCallback((kind: D["kind"]) => setDialog((d) => closed(d, kind)), []);
  return { dialog, open: setDialog, close };
}
