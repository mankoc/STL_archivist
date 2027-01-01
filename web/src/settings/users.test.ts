import { describe, expect, it } from "vitest";

import { decodeLibrary } from "../browser/urlState";
import { accessHash, sees } from "./users";

const user = { id: 2, name: "kid", role: "viewer" as const, disabled: false, limited: false, can_download: true, access: null, access_broken: false };

describe("what an account sees", () => {
  it("is everything without a limit", () => {
    expect(sees(user)).toBe("all");
    expect(sees({ ...user, limited: true })).toBe("part");
    expect(sees({ ...user, limited: true, access_broken: true })).toBe("broken");
  });
  it("opens in the Library", () => {
    const filter = { include: { library: [2], subtree: ["D:/STL/Kids"] }, exclude: { tag: ["orcs"] }, has_value: [], no_value: ["check"], ids: null };
    const state = decodeLibrary(accessHash({ filter, search: "dragon", search_fields: [], fuzzy: false, sort: null }));
    expect(state.filter).toEqual(filter);
    expect(state.search).toBe("dragon");
  });
});
