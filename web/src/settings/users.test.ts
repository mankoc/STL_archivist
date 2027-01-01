import { describe, expect, it } from "vitest";

import { inFolder } from "../browser/folders";
import { DEFAULT_FIELDS } from "../browser/search";
import { decodeLibrary } from "../browser/urlState";
import { accessHash, sees } from "./users";

const user = { id: 2, name: "kid", role: "viewer" as const, disabled: false, limited: false, can_download: true, access: null, sees_nothing: false };

describe("what an account sees", () => {
  it("is everything without a limit", () => {
    expect(sees(user)).toBe("all");
    expect(sees({ ...user, limited: true })).toBe("part");
    expect(sees({ ...user, limited: true, sees_nothing: true })).toBe("nothing");
  });
  it("opens in the Library", () => {
    const filter = { include: { library: [2], subtree: ["D:/STL/Kids"] }, exclude: { tag: ["orcs"] }, has_value: [], no_value: ["check"], ids: null };
    const state = decodeLibrary(accessHash({ filter, search: "dragon", search_fields: [], fuzzy: true, sort: null }));
    expect(state.search).toBe("dragon");
    expect(state.options, "not the options of the administrator's browser").toEqual({ fields: DEFAULT_FIELDS, fuzzy: true });
    expect(state, "the folder is where the page shows it").toMatchObject({ tab: "folders", folder: "D:/STL/Kids", subfolders: true });
    expect(state.filter.include).toEqual({ library: [2] });
    expect(inFolder(state.filter, state.folder, state.subfolders), "the same models").toEqual(filter);
  });
});
