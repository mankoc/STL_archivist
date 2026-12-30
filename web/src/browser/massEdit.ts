// The mass editor's form and the request it becomes (`POST /api/models/mass-edit`),
// following the desktop dialog: typed manual fields apply, cleared ones become
// null, find & replace only with a find text and target fields.
import type { Schemas } from "../api/client";

export type MassEdit = Schemas["MassEdit"];

/** The fields that take a typed value or a template, with their labels. */
export const MANUAL = [
  ["title", "Title"],
  ["creator", "Creator"],
  ["source", "Type"],
  ["release_date", "Date"],
  ["url", "URL"],
] as const;
/** One of the `MANUAL` fields. */
export type ManualField = (typeof MANUAL)[number][0];

/** The fields *Find and replace* works in. */
export const FIND_FIELDS = ["title", "creator", "source", "url"] as const;

/** What the mass edit drawer holds while it is filled in. */
export interface MassForm {
  pattern: string;
  overwrite: boolean;
  manual: Record<ManualField, string>;
  clear: Record<ManualField, boolean>;
  scale: string;
  /** "" = no change, "(clear)" = clear, else the value. */
  presupports: string;
  release: string;
  collection: string;
  subcollection: string;
  category: string;
  sculptor: string;
  tags: string;
  /** Remove the models' tags first (the typed ones are then added). */
  clearTags: boolean;
  find: string;
  replace: string;
  findCase: boolean;
  findRegex: boolean;
  findFields: string[];
  trim: boolean;
}

/** The presupports choice that clears them. */
export const CLEAR_PRESUPPORTS = "(clear)";

/** The form's presupports choice as sent: no change (null), cleared ("") or the value. */
function presupportsValue(choice: string): string | null {
  if (choice === "") return null;
  return choice === CLEAR_PRESUPPORTS ? "" : choice;
}

/** What a parsed value does to its model: replaces a value it has (`replace`), is left out because the model
 * has one and nothing is overwritten (`kept`), or fills an empty field (`fill`). */
export function parsedEffect(filled: readonly string[], field: string, overwrite: boolean): "replace" | "kept" | "fill" {
  if (!filled.includes(field)) return "fill";
  return overwrite ? "replace" : "kept";
}

/** A form that changes nothing. */
export function emptyForm(): MassForm {
  const blank = Object.fromEntries(MANUAL.map(([k]) => [k, ""])) as Record<ManualField, string>;
  const off = Object.fromEntries(MANUAL.map(([k]) => [k, false])) as Record<ManualField, boolean>;
  return {
    pattern: "", overwrite: true, manual: blank, clear: off, scale: "", presupports: "", release: "",
    collection: "", subcollection: "", category: "", sculptor: "", tags: "", clearTags: false, find: "", replace: "",
    findCase: false, findRegex: false, findFields: [], trim: false,
  };
}

/** The path pattern Mass edit starts with: the one it is given (*Set pattern* → *Save and apply*),
 * else the one the models' folders share, else none. */
export function startPattern(given: string | undefined, shared: string | null | undefined): string {
  return given ?? shared ?? "";
}

/** The request the filled-in form means, for the models `ids`. */
export function toRequest(form: MassForm, ids: number[]): MassEdit {
  const manual: Record<string, string | null> = {};
  for (const [k] of MANUAL) {
    if (form.clear[k]) manual[k] = null;
    else if (form.manual[k].trim()) manual[k] = form.manual[k].trim();
  }
  const find =
    form.find.trim() && form.findFields.length
      ? { find: form.find, replace: form.replace, case: form.findCase, regex: form.findRegex, fields: form.findFields }
      : null;
  return {
    ids,
    pattern: form.pattern.trim(),
    overwrite: form.overwrite,
    manual,
    clearing: [...MANUAL.filter(([k]) => form.clear[k]).map(([k]) => k as string), ...(form.clearTags ? ["tags"] : [])],
    scale: form.scale.trim(),
    presupports: presupportsValue(form.presupports),
    release: form.release.trim(),
    collection: form.collection.trim(),
    subcollection: form.subcollection.trim(),
    category: form.category.trim(),
    sculptor: form.sculptor.trim(),
    tags: form.tags,
    find,
    trim: form.trim,
  };
}
