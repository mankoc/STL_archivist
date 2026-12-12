import { describe, expect, it } from "vitest";

import { type LibrarySettings, patternLines, unsaved } from "./librarySettings";

const saved = { max_thumbnails: 5, presupport_patterns: ["sup", "lys"] } as unknown as LibrarySettings;

describe("unsaved library settings", () => {
  it("are none while loading or as loaded", () => {
    expect(unsaved(undefined, null, "")).toBe(false);
    expect(unsaved(saved, { ...saved }, "sup\nlys")).toBe(false);
  });
  it("ignore blank lines and spaces around the patterns", () => {
    expect(unsaved(saved, { ...saved }, " sup \n\nlys\n")).toBe(false);
    expect(patternLines(" a \n\n b")).toEqual(["a", "b"]);
  });
  it("show a changed field or pattern", () => {
    expect(unsaved(saved, { ...saved, max_thumbnails: 6 }, "sup\nlys")).toBe(true);
    expect(unsaved(saved, { ...saved }, "sup")).toBe(true);
  });
});
