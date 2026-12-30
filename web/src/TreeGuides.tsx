// The vertical lines of a tree: on each row, one below the arrow of every folder the row is in.
// The rows touch, so the lines run on from row to row.
import classes from "./TreeGuides.module.css";

/** The lines of a row `depth` levels down; the row is positioned (`position: relative`). `step`: a
 * level's indent; `start`: the middle of the arrow of a row that is not indented. In pixels. */
export function TreeGuides({ depth, step, start }: { depth: number; step: number; start: number }) {
  return Array.from({ length: depth }, (_, i) => <span key={i} aria-hidden className={classes.guide} style={{ left: start + i * step }} />);
}
