import { describe, expect, it } from "vitest";

import { EMPTY } from "../browser/filters";
import { statFilter } from "./stats";

describe("statistics tiles", () => {
  it("open the library on their models", () => {
    expect(statFilter("total_models")?.spec).toEqual(EMPTY);
    expect(statFilter("with_warnings")?.spec).toEqual({ ...EMPTY, has_value: ["warning"] });
    expect(statFilter("presupported")?.spec).toEqual({ ...EMPTY, has_value: ["presupports"], exclude: { presupports: ["No"] } });
    expect(statFilter("no_images")?.spec.include).toEqual({ warning: ["Archive without images"] });
    expect(statFilter("total_categories")).toEqual({ spec: { ...EMPTY, has_value: ["category"] }, hint: "Show the models with a category" });
  });
  it("leave sizes, images and links alone", () => {
    expect(statFilter("total_archive_size")).toBeNull();
    expect(statFilter("total_images")).toBeNull();
    expect(statFilter("with_url")).toBeNull();
  });
});
