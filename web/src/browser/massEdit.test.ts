import { CLEAR_PRESUPPORTS, emptyForm, parsedEffect, toRequest, startPattern } from "./massEdit";

describe("mass edit request", () => {
  it("sends nothing for an untouched form", () => {
    const r = toRequest(emptyForm(), [1, 2]);
    expect(r.ids).toEqual([1, 2]);
    expect(r.manual).toEqual({});
    expect(r.clearing).toEqual([]);
    expect(r.presupports).toBeNull();
    expect(r.find).toBeNull();
  });

  it("applies typed fields and clears ticked ones", () => {
    const f = emptyForm();
    f.manual.creator = "  Onicron ";
    f.manual.title = "ignored";
    f.clear.title = true;
    f.presupports = CLEAR_PRESUPPORTS;
    const r = toRequest(f, [1]);
    expect(r.manual).toEqual({ creator: "Onicron", title: null });
    expect(r.clearing).toEqual(["title"]);
    expect(r.presupports).toBe("");
  });

  it("clears tags when ticked, with or without new ones", () => {
    const f = emptyForm();
    f.clearTags = true;
    expect(toRequest(f, [1]).clearing).toEqual(["tags"]);
    f.clear.title = true;
    f.tags = "a, b";
    const r = toRequest(f, [1]);
    expect(r.clearing).toEqual(["title", "tags"]);
    expect(r.tags).toBe("a, b");
  });

  it("sends find & replace only with a find text and fields", () => {
    const f = emptyForm();
    f.find = "x";
    expect(toRequest(f, [1]).find).toBeNull();
    f.findFields = ["title"];
    f.findRegex = true;
    expect(toRequest(f, [1]).find).toEqual({ find: "x", replace: "", case: false, regex: true, fields: ["title"] });
  });
});

describe("parsed values", () => {
  it("overwrite by default", () => expect(emptyForm().overwrite).toBe(true));
  it("replace, keep or fill", () => {
    expect(parsedEffect(["title"], "title", true)).toBe("replace");
    expect(parsedEffect(["title"], "title", false)).toBe("kept");
    expect(parsedEffect(["title"], "creator", true)).toBe("fill");
  });
});

describe("the pattern Mass edit starts with", () => {
  it("is the one given, else the one the models share, else none", () => {
    expect(startPattern("{title}", "{sculptor}/{title}")).toBe("{title}");
    expect(startPattern(undefined, "{sculptor}/{title}")).toBe("{sculptor}/{title}");
    expect(startPattern(undefined, null)).toBe("");
    expect(startPattern("", "{title}"), "an empty one given stays empty").toBe("");
  });
});
