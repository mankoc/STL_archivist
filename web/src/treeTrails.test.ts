import { nodeTrails, rowTrails } from "./treeTrails";

describe("the trails of a tree's rows", () => {
  // a > (b > (c, d), e > f), g
  const depths = [0, 1, 2, 2, 1, 2, 0];
  const trails = [[], [true], [true, true], [true, false], [false], [false, false], []];

  it("say at which levels rows follow, from the rows' depths", () => {
    expect(rowTrails(depths)).toEqual(trails);
    expect(rowTrails([])).toEqual([]);
  });

  it("are the same from the nodes", () => {
    const n = (value: string, children?: { value: string }[]) => ({ value, children });
    const tree = [n("a", [n("b", [n("c"), n("d")]), n("e", [n("f")])]), n("g")];
    expect([...nodeTrails(tree).entries()]).toEqual([..."abcdefg"].map((v, i) => [v, trails[i]]));
  });

  it("do not join rows of two folders", () => {
    expect(rowTrails([0, 1, 2, 0, 1])).toEqual([[], [false], [false, false], [], [false]]);
  });
});
