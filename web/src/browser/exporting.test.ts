import { describe, expect, it } from "vitest";

import { exportFields, fileName } from "./exporting";
import { COLUMNS } from "./ModelTable";

describe("export", () => {
  it("takes the visible columns' fields, after the id", () => {
    expect(exportFields(["thumb", "title", "date", "size", "path"])).toEqual(["id", "title", "release_year", "release_month", "archive_size", "archive_path"]);
  });

  it("knows every table column but the thumbnail", () => {
    const missing = COLUMNS.map((c) => c.id).filter((id) => id !== "thumb" && exportFields([id]).length === 1);
    expect(missing).toEqual([]);
  });

  it("names the file as the server does", () => {
    expect(fileName('attachment; filename="models.csv"', "x")).toBe("models.csv");
    expect(fileName(null, "models.json")).toBe("models.json");
  });
});
