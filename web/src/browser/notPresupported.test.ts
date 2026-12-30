import { describe, expect, it } from "vitest";

import { markLabel, presupportedFiles, presupportMark } from "./notPresupported";

const file = (name: string, presupported: boolean, not_presupported = false) => ({ name, presupported, not_presupported });
const files = [file("sup/a.stl", true), file("sup/b.stl", true, true), file("c.stl", false), file("d.stl", false, true)];

describe("presupportedFiles", () => {
  it("lists the files behind the warning by name, without the false positives", () => {
    expect(presupportedFiles([file("sup/a10.stl", true), file("sup/a9.stl", true), ...files])).toEqual(["sup/a.stl", "sup/a9.stl", "sup/a10.stl"]);
    expect(presupportedFiles([file("c.stl", false), file("b.stl", true, true)])).toEqual([]);
  });
});

describe("presupportMark", () => {
  it("marks a detected file, and takes the mark of a marked one away", () => {
    expect(presupportMark(files, ["sup/a.stl"])).toEqual({ names: ["sup/a.stl"], marked: true });
    expect(presupportMark(files, ["sup/b.stl"])).toEqual({ names: ["sup/b.stl"], marked: false });
    expect(presupportMark(files, ["d.stl"])).toEqual({ names: ["d.stl"], marked: false });
  });

  it("offers nothing for a file that does not look presupported", () => {
    expect(presupportMark(files, ["c.stl"])).toBeNull();
  });

  it("marks a folder's files not marked yet, and says how many", () => {
    expect(presupportMark(files, ["sup/a.stl", "sup/b.stl", "c.stl"])).toEqual({ names: ["sup/a.stl"], marked: true });
    expect(markLabel({ names: ["a", "b"], marked: true })).toBe("2 files are not presupported (false positives)");
    expect(markLabel({ names: ["a"], marked: false })).toBe("Detect as presupported again");
  });
});
