// Table selection as in a desktop list: click selects one row, Ctrl/Cmd+click
// toggles a row, Shift+click selects the range from the anchor; a right-click
// acts on the selection it falls in, or on its own row.

/** The models selected in the table or the grid. */
export interface Selection {
  ids: Set<number>;
  /** The row Shift+click extends from (the last plain or Ctrl click). */
  anchor: number | null;
  /** The row whose details are shown (the last clicked). */
  current: number | null;
}

/** Nothing selected. */
export const NONE: Selection = { ids: new Set(), anchor: null, current: null };

/** The selection after a click on row `id`: Ctrl toggles it, Shift extends to it. */
export function click(sel: Selection, order: number[], id: number, mods: { ctrl: boolean; shift: boolean }): Selection {
  if (mods.shift && sel.anchor != null) {
    const a = order.indexOf(sel.anchor);
    const b = order.indexOf(id);
    if (a >= 0 && b >= 0) {
      const [lo, hi] = a < b ? [a, b] : [b, a];
      const range = order.slice(lo, hi + 1);
      const ids = mods.ctrl ? new Set([...sel.ids, ...range]) : new Set(range);
      return { ids, anchor: sel.anchor, current: id };
    }
  }
  if (mods.ctrl) {
    const ids = new Set(sel.ids);
    if (ids.has(id)) ids.delete(id);
    else ids.add(id);
    if (ids.has(id)) return { ids, anchor: id, current: id };
    // The row just deselected leaves the detail pane.
    return { ids, anchor: id, current: sel.current === id ? null : sel.current };
  }
  return { ids: new Set([id]), anchor: id, current: id };
}

/** Every row selected; the detail pane keeps its row (else shows the first). */
export function selectAll(sel: Selection, order: number[]): Selection {
  const current = sel.current ?? order[0] ?? null;
  return { ids: new Set(order), anchor: sel.anchor ?? current, current };
}

/** How much of the table is selected (the select-all checkbox). */
export function coverage(sel: Selection, order: number[]): "none" | "some" | "all" {
  if (sel.ids.size === 0) return "none";
  return order.length > 0 && order.every((i) => sel.ids.has(i)) ? "all" : "some";
}

/** Keep only ids still in the table (after a filter or a delete). */
export function prune(sel: Selection, order: number[]): Selection {
  const present = new Set(order);
  const ids = new Set([...sel.ids].filter((i) => present.has(i)));
  if (ids.size === sel.ids.size) return sel;
  return {
    ids,
    anchor: sel.anchor != null && present.has(sel.anchor) ? sel.anchor : null,
    current: sel.current != null && present.has(sel.current) ? sel.current : null,
  };
}

/**
 * `prune` after the list changed under the same filters (an edit took models out of
 * it): when the open model is gone and nothing else stays selected, the next model
 * of `previous` still in the list opens instead (else the one before it), so that
 * fixing models one after another does not close the details each time.
 */
export function pruneTo(sel: Selection, order: number[], previous: number[]): Selection {
  const kept = prune(sel, order);
  if (sel.current == null || kept.current != null || kept.ids.size > 0) return kept;
  const at = previous.indexOf(sel.current);
  if (at < 0) return kept;
  const present = new Set(order);
  const next = [...previous.slice(at + 1), ...previous.slice(0, at).reverse()].find((i) => present.has(i));
  return next == null ? kept : { ids: new Set([next]), anchor: next, current: next };
}

/**
 * A right-click on row `id`: the selection after it and the rows its menu acts
 * on, in table order. Inside the selection it acts on the whole selection; on
 * any other row that row is selected alone first, as in a file manager.
 */
export function contextClick(sel: Selection, order: number[], id: number): { selection: Selection; ids: number[] } {
  if (sel.ids.has(id)) return { selection: sel, ids: order.filter((i) => sel.ids.has(i)) };
  return { selection: click(sel, order, id, { ctrl: false, shift: false }), ids: [id] };
}
