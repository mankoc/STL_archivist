// The browser's side panes' widths, dragged by their inner edges and remembered
// in this browser (paneWidth.ts).
import { type KeyboardEvent as ReactKeyboardEvent, type PointerEvent as ReactPointerEvent, type RefObject, useState } from "react";

import { NARROW_WIDTH } from "../shell/screen";
import { clampWidth, DEFAULT_WIDTH, FILTER_PANE, keyedWidth, loadWidth, MIN_WIDTH, NARROW_DETAIL, NARROW_FILTER, saveWidth, separatorProps, startWidth } from "./paneWidth";

/** The side panes. */
export type Pane = "filter" | "detail";

/** The panes' widths before they are dragged: narrower on a smaller screen. */
const detailStart = () => startWidth(window.innerWidth, DEFAULT_WIDTH, NARROW_DETAIL, NARROW_WIDTH);
const filterStart = () => startWidth(window.innerWidth, FILTER_PANE.fallback, NARROW_FILTER, NARROW_WIDTH);

/** The side panes' widths, and the props of the edges that drag them. */
export function usePaneWidths(layoutRef: RefObject<HTMLDivElement | null>) {
  const [detailWidth, setDetailWidth] = useState(() => loadWidth(undefined, detailStart()));
  const [filterWidth, setFilterWidth] = useState(() => loadWidth(FILTER_PANE.key, filterStart(), FILTER_PANE.min));
  const [dragging, setDragging] = useState<Pane | null>(null);
  const keep = (pane: Pane, width: number) => {
    if (pane === "filter") {
      setFilterWidth(width);
      saveWidth(width, FILTER_PANE.key);
    } else {
      setDetailWidth(width);
      saveWidth(width);
    }
  };
  const startDrag = (pane: Pane) => (e: ReactPointerEvent<HTMLDivElement>) => {
    e.preventDefault();
    const layout = layoutRef.current;
    if (!layout) return;
    const target = e.currentTarget;
    target.setPointerCapture(e.pointerId);
    setDragging(pane);
    let width = pane === "filter" ? filterWidth : detailWidth;
    // While dragging, only the layout's width variable changes: the panes are laid out
    // again, but not rendered again on every move. The state follows on release.
    const move = (ev: PointerEvent) => {
      const box = layout.getBoundingClientRect();
      if (pane === "filter") {
        width = clampWidth(ev.clientX - box.left, box.width, FILTER_PANE.maxShare, FILTER_PANE.min);
        layout.style.setProperty("--filter-width", `${width}px`);
      } else {
        width = clampWidth(box.right - ev.clientX, box.width);
        layout.style.setProperty("--detail-width", `${width}px`);
      }
    };
    const up = () => {
      target.removeEventListener("pointermove", move);
      target.removeEventListener("pointerup", up);
      setDragging(null);
      keep(pane, width);
    };
    target.addEventListener("pointermove", move);
    target.addEventListener("pointerup", up);
  };
  /** The arrow keys on a focused edge (`keyedWidth`). */
  const nudge = (pane: Pane) => (e: ReactKeyboardEvent<HTMLDivElement>) => {
    const filter = pane === "filter";
    const wanted = keyedWidth(e.key, e.shiftKey, filter ? filterWidth : detailWidth, filter ? "right" : "left");
    if (wanted === null) return;
    e.preventDefault();
    const page = layoutRef.current?.getBoundingClientRect().width ?? window.innerWidth;
    keep(pane, filter ? clampWidth(wanted, page, FILTER_PANE.maxShare, FILTER_PANE.min) : clampWidth(wanted, page));
  };
  /** The edge's role and value; the page's width stands for the layout's. */
  const edge = (pane: Pane) =>
    pane === "filter"
      ? separatorProps("Filter pane width", filterWidth, FILTER_PANE.min, Math.floor(window.innerWidth * FILTER_PANE.maxShare))
      : separatorProps("Details pane width", detailWidth, MIN_WIDTH, Math.floor(window.innerWidth * 0.6));
  /** Back to the default width (a double-click on the edge). */
  const reset = (pane: Pane) => keep(pane, pane === "filter" ? filterStart() : detailStart());
  return { detailWidth, filterWidth, dragging, startDrag, nudge, edge, reset };
}
