// @vitest-environment jsdom
import { ago, folderAt, folderBadges, folderStatus, groupKey, loadOpenGroups, saveOpenGroups, withGroup, patternGroups, relativeTo, folderMoveText, folderRemovalText, libraryRemovalText, moveTargets, outerFolder, relocationText, type LibraryFolder, type LibraryInfo } from "./libraries";

const folder = (id: number, root: string, over: Partial<LibraryFolder> = {}): LibraryFolder => ({
  id, uuid: `f${id}`, name: `F${id}`, root, models: 2, monitored: false, subfolder_patterns: [], excluded_folders: [], reachable: true, ...over,
});

const library = (id: number, folders: LibraryFolder[], over: Partial<LibraryInfo> = {}): LibraryInfo => ({
  id, uuid: `u${id}`, name: `L${id}`, folders, models: folders.reduce((n, f) => n + f.models, 0), ...over,
});

describe("open pattern groups", () => {
  it("are remembered", () => {
    localStorage.clear();
    expect(loadOpenGroups().size).toBe(0);
    const k = groupKey(3, "{creator}/{title}");
    saveOpenGroups(withGroup(loadOpenGroups(), k, true));
    expect(loadOpenGroups().has(k)).toBe(true);
    saveOpenGroups(withGroup(loadOpenGroups(), k, false));
    expect(loadOpenGroups().has(k)).toBe(false);
    localStorage.setItem("stl.openPatternGroups", "not json");
    expect(loadOpenGroups().size).toBe(0);
  });
});

describe("folder status", () => {
  const now = new Date("2026-12-13T12:00:00Z");
  it("says how long ago", () => {
    expect(ago("2026-12-13 11:59:40.000000", now)).toBe("just now");
    expect(ago("2026-12-13 11:55:00.000000", now)).toBe("5 minutes ago");
    expect(ago("2026-12-13T11:00:00Z", now)).toBe("1 hour ago");
    expect(ago("2026-12-12 10:00:00", now)).toBe("yesterday");
    expect(ago("2026-12-01 10:00:00", now)).toBe("12 days ago");
    expect(ago("2026-01-01 10:00:00", now)).toBe(new Date("2026-01-01T10:00:00Z").toLocaleDateString());
    expect(ago("not a date", now)).toBe("not a date");
  });
  it("counts archives and records, and the last crawl", () => {
    expect(folderStatus(folder(1, "D:/a", { archive_count: 23, models: 21, last_crawled_at: "2026-12-13 10:00:00" }), now)).toBe(
      "23 archives · 21 records · crawled 2 hours ago",
    );
    expect(folderStatus(folder(1, "D:/a", { models: 1 }), now)).toBe("1 record · never crawled");
  });
});

describe("patternGroups", () => {
  it("lists each pattern once, with its folders", () => {
    const dated = "{date} - {title}";
    const typed = "{creator}/{type}/{date} - {title}";
    const groups = patternGroups([
      { folder: "Busts/Patreon", pattern: typed },
      { folder: "b/Patreon", pattern: dated },
      { folder: "A/Patreon", pattern: dated },
      { folder: "Vyra/Patreon", pattern: typed },
      { folder: "Solo", pattern: "{title}" },
      { folder: "c", pattern: dated },
    ]);
    expect(groups).toEqual([
      { pattern: dated, folders: ["A/Patreon", "b/Patreon", "c"] },
      { pattern: typed, folders: ["Busts/Patreon", "Vyra/Patreon"] },
      { pattern: "{title}", folders: ["Solo"] },
    ]);
    expect(patternGroups([])).toEqual([]);
  });
});

describe("libraries", () => {
  it("makes a path relative to a root", () => {
    expect(relativeTo("D:\\STL", "d:\\stl\\Packs\\Old")).toBe("Packs/Old");
    expect(relativeTo("/srv/stl/", "/srv/stl/a/b")).toBe("a/b");
    expect(relativeTo("/srv/stl", "/srv/stl")).toBeNull();
    expect(relativeTo("/srv/stl", "/srv/stlx/a")).toBeNull();
    expect(relativeTo("/srv/stl", "/srv/STL/a")).toBeNull();
  });

  it("shows a folder's state", () => {
    expect(folderBadges(folder(1, "/a"))).toEqual([]);
    expect(folderBadges(folder(1, "/a", { reachable: false, monitored: true, origin: "migration" })).map((b) => b[1])).toEqual([
      "root not found", "monitored", "made by the move to libraries",
    ]);
  });

  it("finds the folder around another one, in any library", () => {
    const libs = [library(1, [folder(1, "D:\\STL"), folder(4, "/srv/stl")]), library(2, [folder(2, "d:/stl/Gambody"), folder(3, "D:/STLX")])];
    expect(outerFolder(libs[1].folders[0], libs)?.folder.id).toBe(1);
    expect(outerFolder(libs[1].folders[0], libs)?.library.id).toBe(1);
    expect(outerFolder(libs[1].folders[1], libs)).toBeUndefined();
    expect(outerFolder(folder(5, "/srv/stl/a/b"), [...libs, library(3, [folder(6, "/srv/stl/a")])])?.folder.id).toBe(6);
    expect(outerFolder(folder(7, "/SRV/stl/x"), libs)).toBeUndefined();
  });

  it("explains removing a folder", () => {
    const outer = library(1, [folder(1, "/stl")]);
    const two = library(2, [folder(2, "/stl/g"), folder(3, "/other")]);
    const libs = [outer, two];
    expect(folderRemovalText(two.folders[0], two, libs)).toContain("move to the folder /stl of L1");
    expect(folderRemovalText(two.folders[1], two, libs)).toContain("are deleted");
    expect(folderRemovalText(two.folders[1], two, libs)).not.toContain("library goes too");
    expect(folderRemovalText(outer.folders[0], outer, libs)).toContain("only folder of L1, so the library goes too");
    expect(folderRemovalText(folder(4, "/x", { models: 0 }), two, libs)).toContain("no records");
  });

  it("explains removing a library", () => {
    const outer = library(1, [folder(1, "/stl")]);
    const two = library(2, [folder(2, "/stl/g", { models: 1 }), folder(3, "/other", { models: 3 })]);
    expect(libraryRemovalText(two, [outer, two])).toBe(
      "Its 2 folders go: 3 records are deleted from the library, with tags and images; 1 record moves to folders of other libraries around them. The archive files are not touched.",
    );
    expect(libraryRemovalText(library(3, [folder(4, "/x", { models: 0 })]), [])).toContain("no records");
  });

  it("moves a folder to another library", () => {
    const one = library(1, [folder(1, "/a", { models: 1 })]);
    const two = library(2, [folder(2, "/b"), folder(3, "/c")]);
    expect(moveTargets(two, [one, two])).toEqual([{ value: "1", label: "L1" }]);
    expect(folderMoveText(one)).toBe(
      "Its records go along with their edits, tags and thumbnails; nothing is re-read. It is the only folder of L1, so that library goes.",
    );
    expect(folderMoveText(two)).not.toContain("goes");
  });

  it("finds the folder just added", () => {
    const lib = library(1, [folder(1, "/a"), folder(2, "D:\\B")]);
    expect(folderAt(lib, "d:/b/")?.id).toBe(2);
    expect(folderAt(lib, "/elsewhere")?.id).toBe(2);
  });

  it("explains a relocation check", () => {
    const r = { library: 1, root: "/n", total: 3, found: 1, case_only: 1, missing: 1, missing_examples: [], inner: 1, applied: false };
    expect(relocationText(r)).toBe("1 of 3 archives found, 1 with another letter case, 1 missing, 1 inner folder moves along");
  });
});
