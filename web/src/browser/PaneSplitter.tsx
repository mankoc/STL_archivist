// The edge between the table and a side pane: drag it, use the arrow keys on it, or
// double-click it for the default width (usePaneWidths.ts).
import classes from "./BrowserPage.module.css";
import type { Pane, usePaneWidths } from "./usePaneWidths";

/** The inner edge of `pane`: the right one of the filters, the left one of the details. */
export function PaneSplitter({ pane, widths }: { pane: Pane; widths: ReturnType<typeof usePaneWidths> }) {
  const { dragging, startDrag, nudge, edge, reset } = widths;
  return (
    <div
      className={pane === "filter" ? `${classes.splitter} ${classes.splitterRight}` : classes.splitter}
      data-dragging={dragging === pane || undefined}
      {...edge(pane)}
      onPointerDown={startDrag(pane)}
      onKeyDown={nudge(pane)}
      onDoubleClick={() => reset(pane)}
      title="Drag to resize; double-click to reset"
      data-testid={`${pane}-splitter`}
    />
  );
}
