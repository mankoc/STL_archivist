import { describe, expect, it } from "vitest";

import { packageLabel, restoredMessage } from "./removed";

describe("restoredMessage", () => {
  it("counts what came back and what did not", () => {
    expect(restoredMessage({ restored: [4, 5], skipped: [] })).toBe("2 models restored.");
    expect(restoredMessage({ restored: [4], skipped: ["a/b.zip"] })).toBe(
      "1 model restored; 1 archive not: in the library again or its library is gone (kept in the package).",
    );
  });
});

describe("packageLabel", () => {
  it("names when, who, how many and some of them", () => {
    const p = { id: "1-abcd", created: Date.UTC(2026, 11, 26, 10, 30) / 1000, user: "ann", models: 4, sample: ["Knight", "Orc", "Elf"] };
    const label = packageLabel(p, "en-GB");
    expect(label).toContain("2026");
    expect(label).toContain(" · ann · 4 records (Knight, Orc, Elf, …)");
    expect(packageLabel({ ...p, models: 1, sample: ["Knight"] }, "en-GB")).toMatch(/ · ann · 1 record \(Knight\)$/);
  });
});
