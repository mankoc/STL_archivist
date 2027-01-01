import { describe, expect, it } from "vitest";

import { fileKeys, firstTicks, type PresupportedArchive, toRemove } from "./removePresupported";

const archive = (id: number, names: string[], only_presupported = false): PresupportedArchive => ({
  id,
  archive_path: `D:/stl/${id}.zip`,
  files: names.map((name) => ({ name, size: 10 })),
  only_presupported,
});

describe("removing the presupported files of several archives", () => {
  const archives = [archive(1, ["sup/a.stl", "sup/b.stl"]), archive(2, ["sup/a.stl"], true), archive(12, ["c_sup.stl"])];

  it("ticks every file at first, but not where nothing else is left to print", () => {
    expect(toRemove(archives, firstTicks(archives))).toEqual({
      archives: [{ id: 1, names: ["sup/a.stl", "sup/b.stl"] }, { id: 12, names: ["c_sup.stl"] }],
      paths: ["D:/stl/1.zip", "D:/stl/12.zip"],
      files: 3,
      size: 30,
    });
  });

  it("asks for the ticked files only, each in its own archive", () => {
    const ticked = new Set([...fileKeys(archives[1]), "1/sup/b.stl", "1/gone.stl"]);
    expect(toRemove(archives, ticked).archives).toEqual([{ id: 1, names: ["sup/b.stl"] }, { id: 2, names: ["sup/a.stl"] }]);
    expect(toRemove(archives, new Set()).files).toBe(0);
  });
});
