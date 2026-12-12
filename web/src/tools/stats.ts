// Statistics: the filters a tile opens the Library page with.
import { EMPTY, type FilterSpec } from "../browser/filters";

const has = (group: string): FilterSpec => ({ ...EMPTY, has_value: [group] });

/** Counts of names: their tile shows the models that have one. */
const NAMES: Record<string, string> = {
  total_sculptors: "sculptor",
  total_collections: "collection",
  total_categories: "category",
  total_releases: "release",
  total_scales: "scale",
  total_tags: "tag",
};

/** The Library's filters for a statistic's models, and what they show; null for figures that are no set of
 * models (sizes, images, links). */
export function statFilter(key: string): { spec: FilterSpec; hint: string } | null {
  if (NAMES[key]) return { spec: has(NAMES[key]), hint: `Show the models with a ${NAMES[key]}` };
  switch (key) {
    case "total_models":
      return { spec: EMPTY, hint: "Show every model" };
    case "presupported":
      return { spec: { ...has("presupports"), exclude: { presupports: ["No"] } }, hint: "Show the presupported models" };
    case "with_warnings":
      return { spec: has("warning"), hint: "Show the models with warnings" };
    case "no_images":
      return { spec: { ...EMPTY, include: { warning: ["Archive without images"] } }, hint: "Show the archives without images" };
    default:
      return null;
  }
}
