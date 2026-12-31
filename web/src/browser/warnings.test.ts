import { rowTone, warningCodes, warningLabel, warningLines, warningsByFile, whyText } from "./warnings";

describe("warning codes", () => {
  it("names codes and keeps older values", () => {
    expect(warningLabel("no_images")).toBe("Archive without images");
    expect(warningLabel("Archive with supports")).toBe("Archive with supports");
    expect(warningCodes(["zzz", "unreadable", "presupported"])).toEqual(["presupported", "unreadable", "zzz"]);
  });
});

describe("rowTone", () => {
  it("colours rows by their warnings", () => {
    expect(rowTone(null)).toBeNull();
    expect(rowTone(" \n")).toBeNull();
    expect(rowTone("Archive without images")).toBe("warning");
    expect(rowTone("Archive without images\nUnreadable archive")).toBe("unreadable");
  });
});

describe("warningsByFile", () => {
  it("gathers each file's warnings", () => {
    const map = warningsByFile([
      { warning: "Nested archives", members: [{ name: "a/inner.zip" }] },
      { warning: "Archive without images", members: [] },
      { warning: "Models with presupported stl", members: [{ name: "a/inner.zip" }, { name: "b.stl" }] },
    ]);
    expect(map.get("a/inner.zip")).toEqual(["Nested archives", "Models with presupported stl"]);
    expect(map.get("b.stl")).toEqual(["Models with presupported stl"]);
    expect(map.size).toBe(2);
  });
});

describe("warningLines", () => {
  it("lists the warnings without blank lines", () => {
    expect(warningLines(" A \n\nB")).toEqual(["A", "B"]);
    expect(warningLines(null)).toEqual([]);
  });
});

describe("whyText", () => {
  it("says how many files raise a warning, how large they are and their share of the archive", () => {
    const why = (files: { size: number | null }[], archiveSize?: number) => whyText("Models with presupported stl", files, archiveSize);
    expect(why([])).toBe("out of date: no file matches it now; Rescan clears it");
    expect(whyText("Archive without images", [])).toBe("about the archive as a whole, not a file in it");
    expect(why([{ size: null }])).toBe("1 file, marked below");
    expect(why([{ size: 1024 * 1024 }, { size: 1024 * 1024 }], 8 * 1024 * 1024)).toBe("2 files, 2.0 MB (25% of the archive), marked below");
    expect(why([{ size: 2048 }])).toBe("1 file, 2.0 KB, marked below");
  });
});
