import {
  appendPiece, fieldLabel, folderPlace, missingChoice, missingValue, nameCheckText, namedByFolders, patternPieces, renamePlan, savedPatterns, sortPattern, usedPatterns, withoutPattern, withPattern } from "./patterns";

const libraries = [
  {
    folders: [
      { id: 1, root: "D:\\STL", pattern: "{creator}/{title}", subfolder_patterns: [{ folder: "Packs", pattern: "{release}/{title}" }, { folder: "Packs/Old", pattern: "{title}" }] },
      { id: 2, root: "D:/STL/Inner", pattern: null, subfolder_patterns: [{ folder: "a", pattern: "{title}" }] },
    ],
  },
];

describe("folderPlace", () => {
  it("finds the library folder, and the folder's own pattern", () => {
    expect(folderPlace("D:/STL/Packs", libraries)).toEqual({ id: 1, root: "D:\\STL", rel: "Packs", own: "{release}/{title}", library: "{creator}/{title}" });
    expect(folderPlace("d:/stl/packs/old", libraries)?.own).toBe("{title}");
    expect(folderPlace("D:/STL/Inner/a", libraries)).toMatchObject({ id: 2, rel: "a", own: "{title}", library: "" });
    expect(folderPlace("D:/STL", libraries)).toMatchObject({ id: 1, rel: "", own: "{creator}/{title}" });
    expect(folderPlace("E:/elsewhere", libraries)).toBeNull();
    expect(folderPlace("D:/STL2", libraries)).toBeNull();
  });

  it("does not take the pattern of a folder above, as crawls do not", () => {
    expect(folderPlace("D:/STL/Packs/2024", libraries)).toMatchObject({ rel: "Packs/2024", own: "", library: "{creator}/{title}" });
  });
});

describe("sortPattern", () => {
  const at = (rel: string, own: string, library = "") => sortPattern({ id: 1, root: "D:/STL", rel, own, library });
  it("starts from the target's pattern, below the target", () => {
    expect(at("", "{creator}/{date} - {title}")).toBe("{creator}/{date} - {title}");
    expect(at("Sanix", "", "{creator}/{date} - {title}")).toBe("{date} - {title}");
    expect(at("Sanix/2024/x", "", "{creator}/{title}")).toBe("{title}");
    expect(at("Sanix", "{title}", "{creator}/{date}")).toBe("{title}");
  });

  it("has nothing to suggest without a usable one", () => {
    expect(sortPattern(null)).toBe("");
    expect(at("Sanix", "")).toBe("");
    expect(at("", "{collection}/*/{title}")).toBe("");
  });
});

describe("namedByFolders", () => {
  it("counts the files by the pattern that names them", () => {
    expect(namedByFolders([{ pattern: "a" }, { pattern: null }, {}, { pattern: "a" }, { pattern: "b" }])).toEqual([{ pattern: "a", files: 2 }, { pattern: "b", files: 1 }]);
  });
});

describe("usedPatterns", () => {
  it("lists each pattern once, the most used first", () => {
    expect(usedPatterns(libraries)).toEqual(["{title}", "{creator}/{title}", "{release}/{title}"]);
    expect(usedPatterns([])).toEqual([]);
  });
});

describe("nameCheckText", () => {
  it("says what the check finds", () => {
    expect(nameCheckText({ checked: 0, mismatched: 0, missing: 0 })).toContain("nothing to check");
    expect(nameCheckText({ checked: 1, mismatched: 0, missing: 0 })).toBe("File names: the archive fits the pattern.");
    expect(nameCheckText({ checked: 12, mismatched: 3, missing: 1 })).toBe("File names: 3 of 12 archives have another name; 1 lacks a field the name needs.");
    expect(nameCheckText({ checked: 2, mismatched: 0, missing: 2 })).toBe("File names: 2 of 2 archives lack a field the name needs.");
  });
});

describe("saved sort patterns", () => {
  it("reads only text patterns", () => {
    expect(savedPatterns(undefined)).toEqual([]);
    expect(savedPatterns({ a: 1 })).toEqual([]);
    expect(savedPatterns(["{creator}/{title}", 3, " ", "{type}/{title}"])).toEqual(["{creator}/{title}", "{type}/{title}"]);
  });

  it("puts a saved pattern first, once", () => {
    expect(withPattern(["a", "b"], " b ")).toEqual(["b", "a"]);
    expect(withPattern(["a"], "c")).toEqual(["c", "a"]);
    expect(withPattern(["a"], "  ")).toEqual(["a"]);
    expect(withoutPattern(["a", "b"], "a")).toEqual(["b"]);
  });
});

describe("missing fields in Sort files", () => {
  it("reads a remembered choice", () => {
    expect(missingChoice({ mode: "text", text: "none" })).toEqual({ mode: "text", text: "none" });
    expect(missingChoice({ mode: "nope", text: 1 })).toEqual({ mode: "unknown", text: "" });
    expect(missingChoice(null)).toEqual({ mode: "unknown", text: "" });
  });

  it("gives the request's value", () => {
    expect(missingValue({ mode: "unknown", text: "x" })).toBeUndefined();
    expect(missingValue({ mode: "empty", text: "x" })).toBe("");
    expect(missingValue({ mode: "text", text: "x" })).toBe("x");
  });
});

describe("renamePlan", () => {
  it("separates what is renamed from what stays", () => {
    const pattern = "{date} - {title}";
    const plan = renamePlan([
      { id: 1, status: "OK", from: "D:\\STL\\a.zip", to: "D:\\STL\\2025 - a.zip", pattern },
      { id: 2, status: "COLLISION", from: "/stl/b.zip", to: "/stl/2025 - a_1.zip", pattern },
      { id: 3, status: "SAME", from: "/stl/c.zip", to: "/stl/c.zip", pattern },
      { id: 4, status: "SKIP", from: "/stl/d.zip", to: "the name needs: date", pattern },
      { id: 5, status: "ERROR", from: "model id=5", to: "not found in database" },
    ]);
    expect(plan.renames).toEqual([
      { id: 1, folder: "D:\\STL", from: "a.zip", to: "2025 - a.zip", pattern, numbered: false },
      { id: 2, folder: "/stl", from: "b.zip", to: "2025 - a_1.zip", pattern, numbered: true },
    ]);
    expect(plan.left.map((r) => [r.folder, r.from, r.to])).toEqual([["/stl", "d.zip", "the name needs: date"], ["", "model id=5", "not found in database"]]);
    expect(plan.summary).toBe("2 archives to rename, 1 archive with the right name already, 2 archives that cannot be renamed.");
    expect(renamePlan([]).summary).toBe("No archives.");
  });
});

describe("fieldLabel", () => {
  it("names a field for a person", () => {
    expect(fieldLabel("sculptor_name")).toBe("Sculptor");
    expect(fieldLabel("title")).toBe("Title");
    expect(fieldLabel("something_else")).toBe("something else");
  });
});

describe("pattern chips", () => {
  it("lists separators, then the tokens; * only when reading paths", () => {
    const sort = patternPieces("sort").map((p) => p.piece);
    expect(sort.slice(0, 3)).toEqual(["/", " - ", "{creator}"]);
    expect(sort).not.toContain("*");
    expect(patternPieces("parse").map((p) => p.piece)).toContain("*");
  });
  it("appends a piece, never a leading or doubled /", () => {
    expect(appendPiece("", "{creator}")).toBe("{creator}");
    expect(appendPiece("{creator}", "/")).toBe("{creator}/");
    expect(appendPiece("{creator}/", "/")).toBe("{creator}/");
    expect(appendPiece("", "/")).toBe("");
    expect(appendPiece("{date}", " - ")).toBe("{date} - ");
  });
});
