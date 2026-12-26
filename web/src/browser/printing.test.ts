import { describe, expect, it } from "vitest";

import { LEAVE, localDay, massPrintChange, printedText, stars } from "./printing";

describe("printing", () => {
  it("shows a rating as stars", () => {
    expect(stars(3)).toBe("★★★☆☆");
    expect(stars(null)).toBe("");
    expect(stars(9)).toBe("★★★★★");
  });

  it("records a print on this computer's day", () => {
    expect(localDay(new Date(2026, 0, 5, 23, 59))).toBe("2026-01-05");
  });

  it("says how often a model was printed", () => {
    expect(printedText(0, null)).toBe("Not printed yet");
    expect(printedText(1, "2026-12-26")).toBe("Printed once, last on 2026-12-26");
    expect(printedText(3, null)).toBe("Printed 3 times");
  });

  it("turns Mass edit's choices into a request", () => {
    expect(massPrintChange(LEAVE, LEAVE)).toBeNull();
    expect(massPrintChange("add", LEAVE)).toEqual({ queue: "add" });
    expect(massPrintChange(LEAVE, "0")).toEqual({ rating: 0 });
    expect(massPrintChange("remove", "4")).toEqual({ queue: "remove", rating: 4 });
  });
});
