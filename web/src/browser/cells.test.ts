import { describe, expect, it } from "vitest";

import { savedText, shownPath, webHref, withRow } from "./cells";

describe("shownPath", () => {
  it("shows the absolute path, or the path below the library folder", () => {
    const abs = "F:\\STL\\00 - Kickstarters\\a.7z";
    expect(shownPath(abs, "00 - Kickstarters/a.7z", false)).toBe(abs);
    expect(shownPath(abs, "00 - Kickstarters/a.7z", true)).toBe("00 - Kickstarters\\a.7z");
    expect(shownPath("/srv/stl/x/a.7z", "x/a.7z", true)).toBe("x/a.7z");
    expect(shownPath(null, "a.7z", false)).toBe("");
  });
});

describe("savedText", () => {
  it("is the last text typed into the cell", () => {
    const saving = [
      { id: 1, column: "title", text: "first" },
      { id: 1, column: "title", text: "" },
      { id: 2, column: "title", text: "other" },
    ];
    expect(savedText(saving, 1, "title")).toBe("");
    expect(savedText(saving, 2, "title")).toBe("other");
    expect(savedText(saving, 1, "creator")).toBeUndefined();
  });
});

describe("withRow", () => {
  it("puts a row in the place of its model, and leaves other lists alone", () => {
    const rows = [{ id: 1, title: "a" }, { id: 2, title: "b" }];
    expect(withRow(rows, { id: 2, title: "c" })).toEqual([{ id: 1, title: "a" }, { id: 2, title: "c" }]);
    expect(withRow(rows, { id: 3, title: "c" })).toBe(rows);
  });
});

describe("webHref", () => {
  it("links web addresses only", () => {
    expect(webHref("https://www.kickstarter.com/projects/x")).toBe("https://www.kickstarter.com/projects/x");
    expect(webHref(" http://example.com ")).toBe("http://example.com/");
    expect(webHref("javascript:alert(1)")).toBe(null);
    expect(webHref("file:///C:/x")).toBe(null);
    expect(webHref("kickstarter.com/x")).toBe(null);
    expect(webHref("")).toBe(null);
    expect(webHref(null)).toBe(null);
  });
});
