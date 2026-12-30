// The lines of a tree: from a folder's arrow down to each row in it, with a short curved branch to
// the row, all dotted. The rows touch, so the lines run on from row to row.
import classes from "./TreeLines.module.css";
import type { Trail } from "./treeTrails";

/** A level's indent in every tree, in pixels. */
export const TREE_STEP = 18;

/** The lines of one row, which is positioned (`position: relative`). `start`: the middle of the arrow
 * of a row that is not indented; `reach`: how far beyond its own indent the branch goes, up to
 * what the row begins with. In pixels. */
export function TreeLines({ trail, start, reach }: { trail: Trail; start: number; reach: number }) {
  const left = (level: number) => start + level * TREE_STEP;
  const own = trail.length - 1;
  return (
    <>
      {trail.map((more, level) => more && <span key={level} aria-hidden className={classes.down} style={{ left: left(level) }} />)}
      {own >= 0 && <span aria-hidden className={classes.branch} style={{ left: left(own), width: TREE_STEP - start + reach }} />}
    </>
  );
}
