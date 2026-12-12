import { describe, expect, it } from "vitest";

import { count } from "./plural";

describe("count", () => {
  it("uses the singular only for one", () => {
    expect(count(1, "model")).toBe("1 model");
    expect(count(0, "model")).toBe("0 models");
    expect(count(2, "archive pair")).toBe("2 archive pairs");
  });
  it("takes an irregular plural and groups thousands", () => {
    expect(count(3, "match", "matches")).toBe("3 matches");
    expect(count(1204, "file")).toBe(`${(1204).toLocaleString()} files`);
  });
});
