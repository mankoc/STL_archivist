import { EMPTY } from "./filters";
import { folderName, inFolder } from "./folders";

describe("the Folders tab", () => {
  it("narrows the filters to a folder, directly or with its subfolders", () => {
    const spec = { ...EMPTY, include: { tag: ["elves"], path: ["F:/lib/B"] } };
    expect(inFolder(spec, null, false)).toBe(spec);
    expect(inFolder(spec, "F:/lib/A", false).include).toEqual({ tag: ["elves"], path: ["F:/lib/B"], folder: ["F:/lib/A"] });
    expect(inFolder(spec, "F:/lib/A", true).include).toEqual({ tag: ["elves"], path: ["F:/lib/B"], subtree: ["F:/lib/A"] });
    expect(spec.include, "the filters stay as they were").toEqual({ tag: ["elves"], path: ["F:/lib/B"] });
  });

  it("names a folder by its last part", () => {
    expect(folderName("F:/lib/Elves")).toBe("Elves");
    expect(folderName("F:\\lib\\Elves\\")).toBe("Elves");
    expect(folderName("F:")).toBe("F:");
    expect(folderName("/")).toBe("/");
  });
});
