// What the Library page's keys do (shortcuts.ts lists them).
import { useHotkeys } from "@mantine/hooks";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import type { RefObject } from "react";

import { canManage, useUser } from "../auth/user";
import { SETTINGS_QUERY } from "../settings/librarySettings";
import { setPrintMarks } from "./marks";
import { localDay } from "./printing";
import { click, NONE, selectAll, type Selection } from "./selection";
import { SHORTCUTS, type ShortcutId, step } from "./shortcuts";
import { queueJob } from "./useModelActions";
import type { Overlays } from "./useOverlays";

/** What the keys act on. */
interface Context {
  /** The page shows. */
  active: boolean;
  /** Editors change models; viewers only move and look. */
  editor: boolean;
  /** The listed models, in table order. */
  order: number[];
  selection: Selection;
  /** The selected models, in table order. */
  selected: number[];
  setSelection: (change: (s: Selection) => Selection) => void;
  overlays: Overlays;
  searchRef: RefObject<HTMLInputElement | null>;
  /** Show the open model in the model viewer. */
  onView: () => void;
}

/** Bind the page's keys while it shows and nothing floats over it. */
export function useBrowserKeys({ active, editor, order, selection, selected, setSelection, overlays, searchRef, onView }: Context): void {
  const { overlay, open, edit } = overlays;
  const queryClient = useQueryClient();
  const settings = useQuery(SETTINGS_QUERY);
  const moves = settings.data?.file_sorting_enabled === true;
  const deletes = settings.data?.allow_file_delete === true;
  // Editing keys work for editors, on at least one selected model.
  const edits = editor && selected.length > 0;
  const manages = canManage(useUser()) && selected.length > 0;
  const move = (by: 1 | -1, shift: boolean) => {
    const next = step(order, selection.current, by);
    if (next != null) setSelection((s) => click(s, order, next, { ctrl: false, shift }));
  };
  const rate = (rating: number) => () => edits && void setPrintMarks(queryClient, selected, { rating });
  const keys: Record<ShortcutId, () => void> = {
    up: () => move(-1, false),
    down: () => move(1, false),
    extendUp: () => move(-1, true),
    extendDown: () => move(1, true),
    toggle: () => {
      const id = selection.current ?? step(order, null, 1);
      if (id != null) setSelection((s) => click(s, order, id, { ctrl: true, shift: false }));
    },
    selectAll: () => setSelection((s) => selectAll(s, order)),
    clear: () => setSelection(() => NONE),
    search: () => searchRef.current?.focus(),
    edit: () => editor && selection.current != null && edit(selection.current),
    massEdit: () => edits && open({ kind: "massEdit" }),
    view: () => selection.current != null && onView(),
    rename: () => manages && moves && open({ kind: "rename" }),
    sort: () => manages && moves && open({ kind: "sort" }),
    rescan: () => manages && void queueJob({ kind: "rescan", ids: selected }, "Rescan"),
    aiTagger: () => manages && open({ kind: "aiTagger" }),
    aiCheck: () => manages && open({ kind: "aiCheck", ids: selected }),
    remove: () => manages && open({ kind: "confirmRemove" }),
    deleteFiles: () => manages && deletes && open({ kind: "confirmDelete" }),
    printQueue: () => edits && void setPrintMarks(queryClient, selected, { queue: "toggle" }),
    printed: () => edits && void setPrintMarks(queryClient, selected, { printed_on: localDay() }),
    rate1: rate(1),
    rate2: rate(2),
    rate3: rate(3),
    rate4: rate(4),
    rate5: rate(5),
    rate0: rate(0),
    help: () => open({ kind: "shortcuts" }),
  };
  // A key that closed a dialog or menu (Esc) still reaches the page after it closed: not for the page.
  const fromPage = (fn: () => void) => (e: KeyboardEvent) => {
    if (e.target instanceof Element && e.target.closest("[role=dialog], [role=menu], [role=listbox]")) return;
    fn();
  };
  useHotkeys(active && overlay == null ? SHORTCUTS.map((s) => [s.hotkey, fromPage(keys[s.id])]) : []);
}
