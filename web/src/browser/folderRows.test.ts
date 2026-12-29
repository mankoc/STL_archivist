import { describe, expect, it } from "vitest";

import { EMPTY } from "./filters";
import { type FolderList, folderRows, type FolderRow, type Library, lostFolders, wayTo } from "./folderRows";

/** The list the server sends for folders (relative, with how many archives are directly in each). */
function list(id: number, root: string, folders: Record<string, number>): FolderList {
  const parts = Object.entries(folders).map(([path, n]) => ({ parts: path === "" ? [] : path.split("/"), n }));
  const out: FolderList = { id, root, count: parts.reduce((a, p) => a + p.n, 0), names: [], depths: [], counts: [] };
  const walk = (depth: number, inside: typeof parts) => {
    const names = [...new Set(inside.filter((p) => p.parts.length > depth).map((p) => p.parts[depth]))].sort();
    for (const name of names) {
      const here = inside.filter((p) => p.parts[depth] === name);
      out.names.push(name);
      out.depths.push(depth);
      out.counts.push(here.reduce((a, p) => a + p.n, 0));
      walk(depth + 1, here);
    }
  };
  walk(0, parts);
  return out;
}

const minis = list(1, "D:/STL", { "": 1, "Studio/A": 2, "Studio/B/deep": 3, Zoo: 1, "älter": 1, "studio b": 4 });
const more = list(2, "/srv/more", { x: 5 });
const flat = list(3, "/", { srv: 1 });
const libraries: Library[] = [
  { id: 10, name: "Minis", folders: [{ id: 1 }, { id: 2 }, { id: 9 }] },
  { id: 11, name: "Flat", folders: [{ id: 3 }] },
  { id: 12, name: "Unused", folders: [{ id: 8 }] },
];
const show = (rows: FolderRow[]) => rows.map((r) => `${"  ".repeat(r.depth)}${r.open === undefined ? " " : r.open ? "-" : "+"} ${r.label}${r.count === undefined ? "" : ` ${r.count}`}`);
const opened = (...keys: string[]) => (key: string) => (keys.includes(key) ? true : undefined);
const closed = (...keys: string[]) => (key: string) => (keys.includes(key) ? false : undefined);

describe("folderRows", () => {
  it("shows the libraries open and their folders closed", () => {
    const rows = folderRows(libraries, [minis, more, flat], () => undefined);
    expect(show(rows)).toEqual(["- Minis", "  + STL 12", "  + more 5", "- Flat", "    srv 1"]);
    expect(rows.map((r) => r.path)).toEqual([null, "D:/STL", "/srv/more", "/", "/srv"]);
    expect(rows.map((r) => r.library)).toEqual([10, undefined, undefined, 11, undefined]);
    expect(rows.map((r) => r.key)).toEqual(["library:10", "D:/STL", "/srv/more", "library:11", "/srv"]);
  });

  it("lists what is in the open folders by name, with counts", () => {
    const rows = folderRows(libraries, [minis], opened("D:/STL/Studio", "D:/STL/Studio/B"));
    // One folder left of the library: its own folders come right below it.
    expect(show(rows)).toEqual([
      "- Minis",
      "    älter 1",
      "  - Studio 5",
      "      A 2",
      "    - B 3",
      "        deep 3",
      "    studio b 4",
      "    Zoo 1",
    ]);
    expect(rows[5].path).toBe("D:/STL/Studio/B/deep");
    expect(show(folderRows(libraries, [minis, flat], closed("library:10")))).toEqual(["+ Minis", "- Flat", "    srv 1"]);
    // Archives in its root alone: nothing to open.
    expect(show(folderRows(libraries, [list(3, "/", { "": 2 })], () => undefined))).toEqual(["  Flat"]);
  });

  it("finds folders by name, with those above them", () => {
    const find = (search: string, isOpen: (key: string) => boolean | undefined = () => undefined) => show(folderRows(libraries, [minis, more, flat], isOpen, search));
    expect(find("deep")).toEqual(["- Minis", "  - STL 12", "    - Studio 5", "      - B 3", "          deep 3"]);
    expect(find("studio")).toEqual(["- Minis", "  - STL 12", "    + Studio 5", "      studio b 4"]);
    expect(find("studio", opened("D:/STL/Studio"))).toEqual(["- Minis", "  - STL 12", "    - Studio 5", "        A 2", "      + B 3", "      studio b 4"]);
    expect(find("more")).toEqual(["- Minis", "  + more 5"]);
    expect(find("more", opened("/srv/more"))).toEqual(["- Minis", "  - more 5", "      x 5"]);
    expect(find("flat")).toEqual(["+ Flat"]);
    expect(find("flat", opened("library:11"))).toEqual(["- Flat", "    srv 1"]);
    expect(find("nothing")).toEqual([]);
  });

  it("walks a wide and a deep library only as far as it is open", () => {
    const n = 200_000;
    const wide: FolderList = { id: 1, root: "/w", count: n, names: Array.from({ length: n }, (_, i) => `f${i}`), depths: Array.from({ length: n }, (_, i) => (i === 0 ? 0 : 1)), counts: Array(n).fill(1) };
    const one = [{ id: 1, name: "One", folders: [{ id: 1 }] }];
    expect(folderRows(one, [wide], () => undefined)).toHaveLength(2);
    expect(folderRows(one, [wide], opened("/w/f0"))).toHaveLength(n + 1);
    const deep: FolderList = { ...wide, names: Array(500).fill("d"), depths: Array.from({ length: 500 }, (_, i) => i), counts: Array(500).fill(1) };
    expect(folderRows(one, [deep], () => true)).toHaveLength(501);
  });
});

describe("lostFolders", () => {
  it("are the filtered folders that no list has, so that they can be cleared", () => {
    const path = (...paths: string[]) => ({ ...EMPTY, include: { path: paths } });
    const lost = (spec: typeof EMPTY) => lostFolders([minis, flat], spec).map((r) => r.path);
    expect(lost(EMPTY)).toEqual([]);
    expect(lost(path("D:/STL", "D:/STL/Studio/B", "/", "/srv"))).toEqual([]);
    expect(lost({ ...path("D:/STL/Studio/C", "D:/ST"), exclude: { path: ["D:/STL/Studio/B/deep/er", "D:/ST"] } })).toEqual(["D:/STL/Studio/C", "D:/ST", "D:/STL/Studio/B/deep/er"]);
  });
});

describe("wayTo", () => {
  it("names the folders above one", () => {
    expect(wayTo("D:/STL/Studio/A")).toEqual(["D:", "D:/STL", "D:/STL/Studio"]);
    expect(wayTo("/srv/more")).toEqual(["/", "/srv"]);
    expect(wayTo(null)).toEqual([]);
  });
});
