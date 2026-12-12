import { describe, expect, it } from "vitest";

import { someNames, summarise } from "./summary";

describe("selection summary", () => {
  it("counts warnings, creators and sizes", () => {
    const s = summarise([
      { creator: "Sanix", warning: "Archive without images", archive_size: 10 },
      { creator: "Aradia", warning: "", archive_size: 5 },
      { creator: "Sanix", warning: null, archive_size: null },
      { creator: " ", warning: " \n", archive_size: 1 },
    ]);
    expect(s).toEqual({ warned: 1, creators: ["Sanix", "Aradia"], noCreator: 1, size: 16 });
  });
  it("names a few", () => {
    expect(someNames(["a", "b"])).toBe("a, b");
    expect(someNames(["a", "b", "c", "d", "e"])).toBe("a, b, c and 2 more");
  });
});
