import {
  EMPTY,
  countOf,
  cycleGroup,
  cycleValue,
  groupByLetter,
  letterOf,
  groupMarkOf,
  isEmpty,
  markOf,
  rowClick,
  sumCounts,
  type FilterTree,
  VALUE_GROUPS,
  markOfGroup,
} from "./filters";

describe("value groups", () => {
  it("are the server's, without the library", () => {
    expect(VALUE_GROUPS.has("warning")).toBe(true);
    expect(VALUE_GROUPS.has("library")).toBe(false);
    expect(markOfGroup({ ...EMPTY, has_value: ["print"] }, "print")).toBe("include");
    expect(markOfGroup({ ...EMPTY, no_value: ["print"] }, "print")).toBe("exclude");
    expect(markOfGroup(EMPTY, "print")).toBeUndefined();
  });
});

describe("letter groups", () => {
  it("takes the first letter, without case, accents or leading punctuation", () => {
    expect(letterOf("bob")).toBe("B");
    expect(letterOf("Émile")).toBe("E");
    expect(letterOf("\"Big\" Bob")).toBe("B");
    expect(letterOf(", - Anna")).toBe("A");
    expect(letterOf("ßeta")).toBe("S");
  });

  it("puts every digit in one group, and names without letters or digits in another", () => {
    expect(letterOf("3D Art")).toBe("0-9");
    expect(letterOf("28mm")).toBe("0-9");
    expect(letterOf("---")).toBe("#");
    expect(letterOf("")).toBe("#");
  });

  it("orders digits, letters, the rest, keeping each group's order", () => {
    const groups = groupByLetter(["zed", "!!", "9", "alba", "1", "Aaron"], (s) => s);
    expect(groups).toEqual([
      { letter: "0-9", items: ["9", "1"] },
      { letter: "A", items: ["alba", "Aaron"] },
      { letter: "Z", items: ["zed"] },
      { letter: "#", items: ["!!"] },
    ]);
  });

  it("adds up the counts it has", () => {
    expect(sumCounts([1, undefined, 2])).toBe(3);
    expect(sumCounts([undefined])).toBeUndefined();
    expect(sumCounts([0])).toBe(0);
  });
});

describe("row clicks", () => {
  it("expands a row that has children and filters the others", () => {
    expect(rowClick(1, true)).toBe("toggle");
    expect(rowClick(0, true)).toBe("toggle");
    expect(rowClick(1, false)).toBe("filter");
  });

  it("leaves an expandable row as it was after a double-click", () => {
    // The second click closes it again; the double-click itself filters.
    expect(rowClick(2, true)).toBe("toggle");
    expect(rowClick(3, true)).toBe(null);
  });
});

describe("value cycling", () => {
  it("goes off → include → exclude → off", () => {
    let s = cycleValue(EMPTY, "tag", "dragon");
    expect(s.include).toEqual({ tag: ["dragon"] });
    expect(markOf(s, "tag", "dragon")).toBe("include");
    s = cycleValue(s, "tag", "dragon");
    expect(s.include).toEqual({});
    expect(s.exclude).toEqual({ tag: ["dragon"] });
    s = cycleValue(s, "tag", "dragon");
    expect(isEmpty(s)).toBe(true);
  });

  it("keeps other values and compares dates by value", () => {
    let s = cycleValue(EMPTY, "date", { year: 2024, month: 3 });
    s = cycleValue(s, "date", { year: 2023 });
    expect(markOf(s, "date", { year: 2024, month: 3 })).toBe("include");
    s = cycleValue(s, "date", { year: 2024, month: 3 });
    expect(s.include).toEqual({ date: [{ year: 2023 }] });
    expect(s.exclude).toEqual({ date: [{ year: 2024, month: 3 }] });
  });
});

describe("group cycling", () => {
  it("goes off → has → no → off", () => {
    let s = cycleGroup(EMPTY, "tag");
    expect(groupMarkOf(s, "tag")).toBe("has");
    s = cycleGroup(s, "tag");
    expect(groupMarkOf(s, "tag")).toBe("no");
    expect(s.has_value).toEqual([]);
    s = cycleGroup(s, "tag");
    expect(isEmpty(s)).toBe(true);
  });
});

describe("counts", () => {
  const tree = {
    scoped: false,
    counts: { tag: { dragon: 2 } },
    scoped_counts: { tag: {} },
  } as unknown as FilterTree;

  it("uses the unscoped counts without a filter", () => {
    expect(countOf(tree, "tag", "dragon")).toBe(2);
    expect(countOf(tree, "tag", "elf")).toBeUndefined();
  });

  it("uses scoped counts (zero when missing) with a filter", () => {
    expect(countOf({ ...tree, scoped: true }, "tag", "dragon")).toBe(0);
  });

  it("falls back to unscoped counts for a section the server did not scope", () => {
    const sole = { ...tree, scoped: true, scoped_counts: { creator: { Alice: 1 } } } as unknown as FilterTree;
    expect(countOf(sole, "tag", "dragon")).toBe(2);
    expect(countOf(sole, "creator", "Bob")).toBe(0);
  });
});
