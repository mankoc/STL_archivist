import { NONE, click, contextClick, coverage, prune, pruneTo, selectAll } from "./selection";

const order = [10, 20, 30, 40, 50];
const plain = { ctrl: false, shift: false };

describe("selection", () => {
  it("selects one row on a plain click", () => {
    const s = click(click(NONE, order, 20, plain), order, 40, plain);
    expect([...s.ids]).toEqual([40]);
    expect(s.current).toBe(40);
  });

  it("selects all and tells how much is selected", () => {
    expect(coverage(NONE, order)).toBe("none");
    const one = click(NONE, order, 30, plain);
    expect(coverage(one, order)).toBe("some");
    const all = selectAll(one, order);
    expect(coverage(all, order)).toBe("all");
    expect(all.current).toBe(30);
    expect(selectAll(NONE, order).current).toBe(10);
    expect(coverage(NONE, [])).toBe("none");
  });

  it("toggles with Ctrl", () => {
    let s = click(NONE, order, 20, plain);
    s = click(s, order, 40, { ctrl: true, shift: false });
    expect([...s.ids].sort()).toEqual([20, 40]);
    s = click(s, order, 20, { ctrl: true, shift: false });
    expect([...s.ids]).toEqual([40]);
  });

  it("keeps the detail pane on a selected row when Ctrl deselects", () => {
    const ctrl = { ctrl: true, shift: false };
    let s = click(NONE, order, 20, plain);
    s = click(s, order, 40, ctrl);
    expect(s.current).toBe(40);
    // Deselecting another row keeps the current one.
    s = click(s, order, 20, ctrl);
    expect(s.current).toBe(40);
    // Deselecting the current row leaves the pane empty.
    s = click(s, order, 40, ctrl);
    expect([...s.ids]).toEqual([]);
    expect(s.current).toBeNull();
  });

  it("selects a range with Shift, in either direction", () => {
    let s = click(NONE, order, 40, plain);
    s = click(s, order, 20, { ctrl: false, shift: true });
    expect([...s.ids]).toEqual([20, 30, 40]);
    expect(s.anchor).toBe(40);
    s = click(s, order, 50, { ctrl: false, shift: true });
    expect([...s.ids]).toEqual([40, 50]);
  });

  it("adds a range with Ctrl+Shift", () => {
    let s = click(NONE, order, 10, plain);
    s = click(s, order, 30, { ctrl: true, shift: false });
    s = click(s, order, 50, { ctrl: true, shift: true });
    expect([...s.ids].sort()).toEqual([10, 30, 40, 50]);
  });

  it("drops rows that left the table", () => {
    let s = click(NONE, order, 20, plain);
    s = click(s, order, 30, { ctrl: true, shift: false });
    const p = prune(s, [10, 20, 40]);
    expect([...p.ids]).toEqual([20]);
    expect(p.current).toBeNull();
    expect(prune(p, [10, 20, 40])).toBe(p);
  });

  it("right-clicks act on the selection they fall in, or on their own row", () => {
    const two = click(click(NONE, order, 20, plain), order, 40, { ctrl: true, shift: false });
    const inside = contextClick(two, order, 40);
    expect(inside.selection).toBe(two);
    expect(inside.ids).toEqual([20, 40]);
    const outside = contextClick(two, order, 30);
    expect(outside.ids).toEqual([30]);
    expect([...outside.selection.ids]).toEqual([30]);
    expect(outside.selection.current).toBe(30);
  });
});

describe("after an edit takes the open model out of the list", () => {
  const one = (id: number) => ({ ids: new Set([id]), anchor: id, current: id });
  it("opens the next model instead of closing", () => {
    expect(pruneTo(one(30), [10, 20, 40, 50], order)).toEqual(one(40));
    expect(pruneTo(one(50), [10, 20, 30, 40], order), "the last: the one before").toEqual(one(40));
    expect(pruneTo(one(30), [], order), "nothing left").toEqual({ ids: new Set(), anchor: null, current: null });
  });
  it("leaves a model still in the list, and a selection of several, as prune does", () => {
    const s = one(20);
    expect(pruneTo(s, [10, 20], order)).toBe(s);
    const several = { ids: new Set([20, 30]), anchor: 20, current: 30 };
    expect(pruneTo(several, [10, 20, 40], order)).toEqual(prune(several, [10, 20, 40]));
    expect(pruneTo(one(99), [10], order), "unknown before").toEqual(prune(one(99), [10]));
  });
});
