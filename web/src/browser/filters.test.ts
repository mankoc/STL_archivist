import {
  EMPTY,
  countOf,
  cycleGroup,
  cycleValue,
  folderTree,
  groupByLetter,
  letterOf,
  libraryFolderTree,
  shownFolders,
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

describe("folder tree", () => {
  it("nests folders under their drive", () => {
    const t = folderTree(["F:/lib/Bob", "F:/lib/Alice", "E:/x", "F:/lib/Bob/sub"]);
    expect(t.map((n) => n.name)).toEqual(["E:", "F:"]);
    const lib = t[1].children[0];
    expect(lib.path).toBe("F:/lib");
    expect(lib.children.map((n) => n.name)).toEqual(["Alice", "Bob"]);
    expect(lib.children[1].children[0].path).toBe("F:/lib/Bob/sub");
  });

  it("keeps POSIX roots", () => {
    const t = folderTree(["/srv/stl/a"]);
    expect(t[0].path).toBe("/");
    expect(t[0].children[0].path).toBe("/srv");
  });

  it("groups folders as library, then folder, then sub-folders", () => {
    const libs = [
      { id: 1, name: "Minis", folders: [{ root: "D:\\STL" }, { root: "/srv/more/" }, { root: "E:\\empty" }] },
      { id: 2, name: "Gambody", folders: [{ root: "D:\\STL\\Gambody" }] },
      { id: 3, name: "Unused", folders: [{ root: "/nowhere" }] },
    ];
    const folders = ["D:/STL", "D:/STL/Studio/A", "D:/STL/Gambody/Dragon", "/srv/more/x", "F:/loose/y", "D:/STLX/z"];
    const t = libraryFolderTree(folders, libs);
    expect(t.libraries.map((l) => l.name)).toEqual(["Minis", "Gambody"]);
    const [stl, more] = t.libraries[0].roots;
    expect([stl.name, stl.path, more.name, more.path]).toEqual(["STL", "D:/STL", "more", "/srv/more"]);
    expect(stl.children.map((n) => n.path)).toEqual(["D:/STL/Studio"]);
    expect(stl.children[0].children[0].path).toBe("D:/STL/Studio/A");
    expect(more.children[0].path).toBe("/srv/more/x");
    // The deepest root wins.
    expect(t.libraries[1].roots[0].children.map((n) => n.path)).toEqual(["D:/STL/Gambody/Dragon"]);
    // Folders under no root, and look-alike prefixes, stay plain.
    expect(t.other.map((n) => n.name)).toEqual(["D:", "F:"]);
  });
});

describe("shownFolders", () => {
  const tree = (folders: string[], scoped?: string[]) => ({ folders, scoped_folders: scoped }) as unknown as Parameters<typeof shownFolders>[0];

  it("lists the folders other filters leave, which the server sends apart", () => {
    expect(shownFolders(tree([], ["D:/a"]), EMPTY)).toEqual(["D:/a"]);
    expect(shownFolders(tree(["D:/a", "D:/b"]), EMPTY)).toEqual(["D:/a", "D:/b"]);
  });

  it("keeps a selected folder, so that it can be cleared", () => {
    expect(shownFolders(tree([], ["D:/a"]), { ...EMPTY, include: { path: ["D:/b"] } })).toEqual(["D:/a", "D:/b"]);
    expect(shownFolders(tree([], ["D:/a"]), { ...EMPTY, exclude: { path: ["D:/a"] } })).toEqual(["D:/a"]);
  });
});
