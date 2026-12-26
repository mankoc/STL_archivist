import { describe, expect, it } from "vitest";

import { EMPTY_STATE } from "./urlState";
import { viewOf, viewsFrom, withoutView, withView } from "./views";

const columns = { hidden: ["source"], shown: ["rating"], order: [] };

describe("saved views", () => {
  it("keep the address without the open model", () => {
    const v = viewOf("  To print  ", { ...EMPTY_STATE, search: "dragon", model: 12 }, columns);
    expect(v.name).toBe("To print");
    expect(v.hash.startsWith("#/library")).toBe(true);
    expect(v.hash).toContain("dragon");
    expect(v.hash).not.toContain("12");
  });

  it("replace one of the same name and stay sorted", () => {
    const a = viewOf("b", EMPTY_STATE, columns);
    const b = viewOf("A", EMPTY_STATE, columns);
    const c = viewOf("a", { ...EMPTY_STATE, search: "x" }, columns);
    expect(withView(withView([a], b), c).map((v) => v.name)).toEqual(["a", "b"]);
    expect(withoutView([a, b], "b").map((v) => v.name)).toEqual(["A"]);
  });

  it("read back what was stored, skipping what is not a view", () => {
    const stored = [viewOf("ok", EMPTY_STATE, columns), { name: "", hash: "#/library" }, { name: "x", hash: "#/jobs" }, 7];
    expect(viewsFrom(JSON.parse(JSON.stringify(stored))).map((v) => v.name)).toEqual(["ok"]);
    expect(viewsFrom(null)).toEqual([]);
  });
});
