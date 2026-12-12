import { describe, expect, it } from "vitest";

import { libraryPath, rootsOf, shortPath } from "./paths";

const roots = rootsOf([
  { name: "Minis", folders: [{ root: "D:\\STL\\Minis" }, { root: "" }] },
  { name: "Busts", folders: [{ root: "D:\\STL\\Minis\\Busts" }] },
  { name: "NAS", folders: [{ root: "/mnt/nas/stl/" }] },
]);

describe("library paths", () => {
  it("name the deepest library folder holding a path", () => {
    expect(shortPath("D:\\STL\\Minis\\Aradia\\Dragon.zip", roots)).toBe("Minis › Aradia/Dragon.zip");
    expect(shortPath("D:/STL/Minis/Busts/Conan.7z", roots)).toBe("Busts › Conan.7z");
    expect(shortPath("/mnt/nas/stl/a/b.zip", roots)).toBe("NAS › a/b.zip");
  });
  it("ignore case on Windows only", () => {
    expect(libraryPath("d:/stl/minis/x.zip", roots)).toEqual({ library: "Minis", root: "d:/stl/minis", rel: "x.zip" });
    expect(libraryPath("/mnt/NAS/stl/x.zip", roots)).toBeNull();
  });
  it("leave other paths whole, and a root as its library", () => {
    expect(shortPath("D:/STL/Minis2/x.zip", roots)).toBe("D:/STL/Minis2/x.zip");
    expect(shortPath("D:\\STL\\Minis", roots)).toBe("Minis");
    expect(shortPath(null, roots)).toBe("");
  });
});
