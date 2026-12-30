import { chosenFiles, fateOfOld, folderTick, toggleFiles } from "./removeFiles";

describe("choosing files to remove", () => {
  it("ticks files and folders, and unticks a folder ticked whole", () => {
    const one = toggleFiles(new Set(), ["a/x.stl"]);
    expect(folderTick(one, ["a/x.stl", "a/y.stl"])).toBe("some");
    const both = toggleFiles(one, ["a/x.stl", "a/y.stl"]);
    expect([...both]).toEqual(["a/x.stl", "a/y.stl"]);
    expect(folderTick(both, ["a/x.stl", "a/y.stl"])).toBe("all");
    expect(folderTick(toggleFiles(both, ["a/x.stl", "a/y.stl"]), ["a/x.stl", "a/y.stl"])).toBe("none");
  });

  it("lists the ticked files that the archive still has", () => {
    const files = [{ name: "a/" }, { name: "a/x10.stl", size: 5 }, { name: "a/x9.stl", size: 7 }, { name: "b.png", size: null }];
    const some = chosenFiles(files, new Set(["a/x10.stl", "a/x9.stl", "gone.stl"]));
    expect(some.files.map((f) => f.name)).toEqual(["a/x9.stl", "a/x10.stl"]);
    expect(some).toMatchObject({ size: 12, everything: false });
    expect(chosenFiles(files, new Set(["a/x10.stl", "a/x9.stl", "b.png"])).everything).toBe(true);
    expect(chosenFiles([], new Set()).everything).toBe(false);
  });

  it("says whether the files can be got back", () => {
    expect(fateOfOld({ use_trash_folder: true, trash_folder_path: "D:/Trash" })).toMatch(/trash folder, so/);
    expect(fateOfOld({ use_trash_folder: true, trash_folder_path: "" })).toMatch(/gone for good/);
    expect(fateOfOld({ use_trash_folder: false, trash_folder_path: "D:/Trash" })).toMatch(/gone for good/);
  });
});
