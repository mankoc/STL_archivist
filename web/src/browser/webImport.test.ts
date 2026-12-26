import { describe, expect, it } from "vitest";

import type { EditorForm } from "./aiFields";
import { applyWebChoices, type WebPage, webChoices } from "./webImport";

const form: EditorForm = {
  title: "knight", creator: "", source: "", date: "", presupports: "", url: "", description: "", sequence: 0,
  release: "", sculptor: "", collection: "", subcollection: "", category: "", scales: [], tags: ["Fantasy"],
};

const page: WebPage = {
  url: "https://cults3d.com/en/3d-model/knight", title: "Knight", creator: "Sculptor", source: "Cults3D",
  description: null, tags: ["fantasy", "knight"], images: [],
};

describe("webChoices", () => {
  it("offers what differs, choosing only fields the form leaves empty", () => {
    const c = webChoices(form, page);
    expect(c.map((x) => [x.key, x.chosen])).toEqual([
      ["title", false], ["creator", true], ["source", true], ["url", true], ["tags", true],
    ]);
    expect(c.find((x) => x.key === "tags")?.found).toBe("knight");
  });

  it("offers nothing the form already says", () => {
    const same = { ...form, title: "Knight", creator: "Sculptor", source: "Cults3D", url: page.url, tags: ["KNIGHT", "fantasy"] };
    expect(webChoices(same, page)).toEqual([]);
  });
});

describe("applyWebChoices", () => {
  it("takes the chosen fields and adds new tags", () => {
    const c = webChoices(form, page).map((x) => (x.key === "title" ? { ...x, chosen: true } : x.key === "source" ? { ...x, chosen: false } : x));
    const out = applyWebChoices(form, page, c);
    expect(out.title).toBe("Knight");
    expect(out.creator).toBe("Sculptor");
    expect(out.source).toBe("");
    expect(out.url).toBe(page.url);
    expect(out.tags).toEqual(["Fantasy", "knight"]);
  });
});
