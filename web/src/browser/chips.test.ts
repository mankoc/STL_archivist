import { describe, expect, it } from "vitest";

import { activeSections, chipsOf, removeValue, setGroup, valueLabel } from "./chips";
import { EMPTY, type FilterSpec, type FilterTree } from "./filters";

const tree = {
  libraries: [], sculptors: [{ id: 3, name: "Leandro" }], collections: [{ id: 1, name: "Busts" }], categories: [], releases: [], scales: [],
  subcollections: [{ id: 1, subcollections: [{ id: 9, name: "Heroes" }] }],
} as unknown as FilterTree;

const spec: FilterSpec = {
  ...EMPTY,
  include: { creator: ["Aradia"], sculptor: [3], date: [{ year: 2025, month: 3 }], path: ["C:/lib/Minis/Aradia"] },
  exclude: { tag: ["undead"], subcollection: [9] },
  has_value: ["warning"],
  no_value: ["tag"],
};

describe("filter chips", () => {
  it("show the To check mark, and remove it", () => {
    const marked = setGroup(EMPTY, "check", "has");
    const chips = chipsOf(marked, tree, "");
    expect(chips.map((c) => `${c.field}: ${c.value}`)).toEqual(["To check: yes"]);
    expect(chips[0].remove(marked).has_value).toEqual([]);
  });

  it("list the search, then each filter in the pane's order", () => {
    const chips = chipsOf(spec, tree, " dragon ");
    expect(chips.map((c) => `${c.field}: ${c.value}`)).toEqual([
      "Search: dragon",
      "Creator: Aradia",
      "Tag: has none",
      "Tag: not undead",
      "Date: 2025-03",
      "Sculptor: Leandro",
      "Subcollection: not Heroes",
      "Warning: has a value",
      "Path: Minis › Aradia",
    ]);
    expect(chips.find((c) => c.field === "Subcollection")?.section).toBe("collection");
  });

  it("remove just their own filter", () => {
    const chips = chipsOf(spec, tree, "");
    const tag = chips.find((c) => c.value === "not undead")!;
    expect(tag.remove(spec).exclude).toEqual({ subcollection: [9] });
    const none = chips.find((c) => c.value === "has none")!;
    expect(none.remove(spec).no_value).toEqual([]);
    expect(none.remove(spec).has_value).toEqual(["warning"]);
  });

  it("show nothing for no filter", () => {
    expect(chipsOf(EMPTY, tree, "  ")).toEqual([]);
    expect(activeSections(spec)).toEqual(new Set(["creator", "tag", "date", "sculptor", "collection", "warning", "path"]));
  });

  it("set a section's mark, replacing the other", () => {
    expect(setGroup(spec, "tag", "has")).toMatchObject({ has_value: ["warning", "tag"], no_value: [] });
    expect(setGroup(spec, "warning", undefined).has_value).toEqual([]);
    expect(removeValue(spec, "creator", "Aradia").include?.creator).toBeUndefined();
  });

  it("name unknown ids by number", () => {
    expect(valueLabel(tree, "category", 4)).toBe("#4");
    expect(valueLabel(tree, "date", { year: 2024 })).toBe("2024");
  });
});
