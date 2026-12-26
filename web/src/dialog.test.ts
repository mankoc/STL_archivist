import { describe, expect, it } from "vitest";

import { closed, dialogOf } from "./dialog";

type D = { kind: "rename"; name: string } | { kind: "remove"; id: number };

describe("one dialog at a time", () => {
  it("gives the open dialog by kind, and closes only that kind", () => {
    const rename: D = { kind: "rename", name: "a" };
    expect(dialogOf<D, "rename">(rename, "rename")?.name).toBe("a");
    expect(dialogOf<D, "remove">(rename, "remove")).toBeNull();
    expect(closed<D>(rename, "remove")).toBe(rename);
    expect(closed<D>(rename, "rename")).toBeNull();
    expect(closed<D>(null, "rename")).toBeNull();
  });
});
