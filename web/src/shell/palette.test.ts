import { describe, expect, it } from "vitest";

import { matches, modelHash, paletteItems } from "./palette";

const folders = [{ library: "Minis", root: "D:/STL/Minis" }];

describe("paletteItems", () => {
  it("lists pages and actions by role", () => {
    const viewer = paletteItems("viewer", "", folders, []).map((i) => i.id);
    expect(viewer).toContain("page:library");
    expect(viewer).not.toContain("page:settings/users");
    expect(viewer.some((id) => id.startsWith("crawl:"))).toBe(false);
    const editor = paletteItems("editor", "", folders, []);
    expect(editor.find((i) => i.id === "crawl:D:/STL/Minis")?.run).toEqual({ job: { kind: "crawl", folder: "D:/STL/Minis" }, title: "Crawl Minis" });
    expect(editor.some((i) => i.id === "backup")).toBe(false);
    expect(paletteItems("admin", "", folders, []).some((i) => i.id === "backup")).toBe(true);
    expect(editor.find((i) => i.id === "page:library")?.keys).toBe("Alt+1");
  });

  it("puts what matches first, then the search and the models found", () => {
    const items = paletteItems("editor", "dragon", folders, [{ id: 7, title: "Red Dragon", creator: "Hexed Forge" }]);
    expect(items[0]).toMatchObject({ group: "Search", run: { go: "#/library?q=dragon" } });
    expect(items[1]).toMatchObject({ group: "Models", label: "Red Dragon", description: "Hexed Forge", run: { model: 7 } });
    expect(items).toHaveLength(2);
    const crawl = paletteItems("editor", "crawl min", folders, []);
    expect(crawl.map((i) => i.id)).toContain("crawl:D:/STL/Minis");
    const jobs = paletteItems("editor", "jobs", folders, []);
    expect(jobs[0].id).toBe("page:jobs");
    expect(jobs.at(-1)?.group).toBe("Search");
  });

  it("matches every word in label, description or keywords", () => {
    const item = { id: "x", group: "Pages" as const, label: "Settings: tags and lookups", keywords: ["merge"], run: { go: "#/settings/tags" } };
    expect(matches(item, "tags merge")).toBe(true);
    expect(matches(item, "TAGS")).toBe(true);
    expect(matches(item, "tags users")).toBe(false);
  });

  it("opens a model in the Library", () => {
    expect(modelHash(12)).toBe("#/library?model=12");
  });
});
