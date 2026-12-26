import { EMPTY } from "./filters";
import { decodeLibrary, EMPTY_STATE, encodeLibrary, type LibraryState, pushes } from "./urlState";

const state = (over: Partial<LibraryState>): LibraryState => ({ ...EMPTY_STATE, ...over });

describe("the Library's address", () => {
  it("is bare when there is nothing to keep", () => {
    expect(encodeLibrary(EMPTY_STATE)).toBe("#/library");
    expect(decodeLibrary("#/library")).toEqual(EMPTY_STATE);
    expect(decodeLibrary("")).toEqual(EMPTY_STATE);
  });

  it("reads as plain words", () => {
    const s = state({
      search: "red dragon",
      filter: { ...EMPTY, include: { tag: ["elves"] }, exclude: { tag: ["orcs"] } },
      sort: { column: "added", descending: true },
      model: 123,
    });
    expect(encodeLibrary(s)).toBe("#/library?q=red%20dragon&tag=elves&-tag=orcs&sort=-added&model=123");
  });

  it("round-trips every kind of filter", () => {
    const s = state({
      search: "a&b=c ~ ü",
      filter: {
        include: { tag: ["elves", "~odd", "1"], sculptor: [7, 12], date: [{ year: 2024, month: 5 } as never], path: ["Minis/Elves & Co"] },
        exclude: { creator: ["Bob"] },
        has_value: ["tag", "scale"],
        no_value: ["source"],
        ids: [4, 5],
      },
      sort: { column: "title", descending: false },
      model: 9,
    });
    expect(decodeLibrary(encodeLibrary(s))).toEqual(s);
  });

  it("keeps a string that looks like a number a string, and an id a number", () => {
    const d = decodeLibrary(encodeLibrary(state({ filter: { ...EMPTY, include: { tag: ["12"], sculptor: [12] } } })));
    expect(d.filter.include).toEqual({ tag: ["12"], sculptor: [12] });
  });

  it("leaves out what it does not understand", () => {
    const d = decodeLibrary("#/library?model=abc&tag=~{broken&sort=&ids=1,x,3");
    expect(d.model).toBeNull();
    expect(d.filter.include).toEqual({});
    expect(d.sort).toBeNull();
    expect(d.filter.ids).toEqual([1, 3]);
  });
});

describe("history entries", () => {
  it("are pushed only when a model opens", () => {
    expect(pushes(state({}), state({ model: 1 }))).toBe(true);
    expect(pushes(state({ model: 1 }), state({ model: 2 }))).toBe(false);
    expect(pushes(state({ model: 1 }), state({}))).toBe(false);
    expect(pushes(state({}), state({ search: "x" }))).toBe(false);
    expect(pushes(null, state({ model: 1 })), "the first address of the page").toBe(false);
  });
});
