import { describe, expect, it } from "vitest";

import { rolledBack, withSetting } from "./prefs";

describe("user settings", () => {
  it("sets and removes a key without touching the others", () => {
    expect(withSetting(undefined, "a", 1)).toEqual({ a: 1 });
    const prefs = { a: 1, b: [2] };
    expect(withSetting(prefs, "a", undefined)).toEqual({ b: [2] });
    expect(prefs).toEqual({ a: 1, b: [2] });
  });

  it("rolls a failed write back, unless the key changed again since", () => {
    expect(rolledBack({ a: ["x"], b: 2 }, "a", ["x"], ["w"])).toEqual({ a: ["w"], b: 2 });
    expect(rolledBack({ a: true }, "a", true, undefined)).toEqual({});
    const later = { a: "z" };
    expect(rolledBack(later, "a", "y", "w")).toBe(later);
  });
});
