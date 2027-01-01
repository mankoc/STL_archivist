import { describe, expect, it } from "vitest";

import { emptyKind } from "./empty";

describe("emptyKind", () => {
  it("blames the filters first", () => {
    expect(emptyKind(0, true)).toBe("filtered");
    expect(emptyKind(undefined, true)).toBe("filtered");
  });
  it("does not offer a limited user to add libraries", () => {
    expect(emptyKind(0, false, true)).toBe("limited");
    expect(emptyKind(0, true, true)).toBe("filtered");
  });
  it("tells a new server from libraries not crawled yet", () => {
    expect(emptyKind(0, false)).toBe("no-libraries");
    expect(emptyKind(2, false)).toBe("no-models");
    expect(emptyKind(undefined, false)).toBe("loading");
  });
});
