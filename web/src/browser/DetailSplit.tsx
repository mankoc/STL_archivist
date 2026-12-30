// The details pane in two parts that scroll on their own: the model (cover, title, actions,
// warnings) above, the tabs below. The edge between them is dragged up and down, moved with
// the arrow keys, or double-clicked for the automatic height (paneWidth.ts).
import { type KeyboardEvent as ReactKeyboardEvent, type PointerEvent as ReactPointerEvent, type ReactNode, useRef, useState } from "react";

import classes from "./DetailPane.module.css";
import { clampHeight, DETAIL_TOP, keyedHeight, loadWidth, saveWidth, separatorProps } from "./paneWidth";

/** `top` above `children`, with the edge that divides the pane's height between them. */
export function DetailSplit({ top, children }: { top: ReactNode; children: ReactNode }) {
  const paneRef = useRef<HTMLDivElement>(null);
  const topRef = useRef<HTMLDivElement>(null);
  // The most the upper part takes, in pixels; 0 until it is dragged (the style sheet's share).
  const [height, setHeight] = useState(() => loadWidth(DETAIL_TOP.key, 0, DETAIL_TOP.min));
  const [dragging, setDragging] = useState(false);
  const keep = (h: number) => {
    setHeight(h);
    saveWidth(h, DETAIL_TOP.key);
  };
  /** `wanted` within the pane, and no more than the upper part has to show. */
  const within = (wanted: number) => clampHeight(wanted, paneRef.current?.clientHeight ?? 0, topRef.current?.scrollHeight ?? wanted);
  const startDrag = (e: ReactPointerEvent<HTMLDivElement>) => {
    e.preventDefault();
    const box = topRef.current;
    if (!box) return;
    const target = e.currentTarget;
    target.setPointerCapture(e.pointerId);
    setDragging(true);
    const from = box.offsetHeight - e.clientY;
    let moved = 0;
    // Only the style changes while dragging; the state follows on release.
    const move = (ev: PointerEvent) => {
      moved = within(from + ev.clientY);
      box.style.maxHeight = `${moved}px`;
    };
    const end = () => {
      target.removeEventListener("pointermove", move);
      target.removeEventListener("pointerup", end);
      target.removeEventListener("pointercancel", end);
      setDragging(false);
      if (moved) keep(moved);
    };
    target.addEventListener("pointermove", move);
    target.addEventListener("pointerup", end);
    target.addEventListener("pointercancel", end);
  };
  const nudge = (e: ReactKeyboardEvent<HTMLDivElement>) => {
    const wanted = keyedHeight(e.key, e.shiftKey, topRef.current?.offsetHeight ?? height);
    if (wanted === null) return;
    e.preventDefault();
    keep(within(wanted));
  };
  return (
    <div className={classes.pane} ref={paneRef} data-testid="detail-pane">
      <div className={classes.top} ref={topRef} style={height ? { maxHeight: height } : undefined} data-testid="detail-top">
        {top}
      </div>
      <div
        className={classes.split}
        data-dragging={dragging || undefined}
        {...separatorProps("Height of the part above the tabs", height, 0, window.innerHeight, "horizontal")}
        onPointerDown={startDrag}
        onKeyDown={nudge}
        onDoubleClick={() => keep(0)}
        title="Drag to resize; double-click to reset"
        data-testid="detail-split"
      />
      {children}
    </div>
  );
}
