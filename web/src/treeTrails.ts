// What a tree's lines (TreeLines.tsx) need to know of each row: at which levels more rows follow.

/** For each level above a row, whether the line there goes on below it: the folder of that level
 * on the row's way (at last the row itself) is not the last one in its own. Empty at the top. */
export type Trail = readonly boolean[];

/** The top level's. */
export const TOP: Trail = [];

/** The trails of rows listed as they are drawn, by their depths. */
export function rowTrails(depths: readonly number[]): Trail[] {
  const out = new Array<Trail>(depths.length);
  // By depth: whether a row follows in the same folder.
  const more: boolean[] = [];
  for (let i = depths.length - 1; i >= 0; i--) {
    const depth = depths[i];
    out[i] = Array.from({ length: depth }, (_, k) => more[k + 1] ?? false);
    more.length = Math.min(more.length, depth + 1);
    more[depth] = true;
  }
  return out;
}

interface Node {
  value: string;
  children?: Node[];
}

/** The trails of a tree's nodes, by value. */
export function nodeTrails(data: readonly Node[]): Map<string, Trail> {
  const out = new Map<string, Trail>();
  const below = (nodes: readonly Node[], above: Trail) =>
    nodes.forEach((n, i) => {
      const trail = [...above, i < nodes.length - 1];
      out.set(n.value, trail);
      below(n.children ?? [], trail);
    });
  for (const n of data) {
    out.set(n.value, TOP);
    below(n.children ?? [], TOP);
  }
  return out;
}
