import { describe, expect, it } from "vitest";

import { ApiError } from "../api/client";
import { changedElsewhere, changedFields, formBody, type LibrarySettings, patternLines, unsaved } from "./librarySettings";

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

describe("a save of the library settings", () => {
  it("sends only the fields that changed", () => {
    expect(changedFields(saved, { ...saved })).toEqual({});
    expect(changedFields(saved, { ...saved, max_thumbnails: 6 })).toEqual({ max_thumbnails: 6 });
  });
  it("compares lists by their items", () => {
    expect(changedFields(saved, formBody(saved, "sup\n lys "))).toEqual({});
    expect(changedFields(saved, formBody(saved, "lys\nsup"))).toEqual({ presupport_patterns: ["lys", "sup"] });
  });
  it("knows a refusal for settings changed elsewhere", () => {
    expect(changedElsewhere(new ApiError(412, "changed"))).toBe(true);
    expect(changedElsewhere(new ApiError(403, "forbidden"))).toBe(false);
    expect(changedElsewhere(new Error("network"))).toBe(false);
  });
});
