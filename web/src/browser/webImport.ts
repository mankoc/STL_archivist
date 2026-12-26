// "From web page…" in the model editor: what a model's page says, offered field by field.
import type { Schemas } from "../api/client";
import type { EditorForm } from "./aiFields";

export type WebPage = Schemas["WebPage"];

/** A field the page has a value for: the form's value and the page's. */
export interface WebChoice {
  key: "title" | "creator" | "source" | "url" | "description" | "tags";
  label: string;
  current: string;
  found: string;
  /** Chosen unless the form already has a value (tags: always, they are added). */
  chosen: boolean;
}

const TEXT: [Exclude<WebChoice["key"], "tags">, string][] = [
  ["title", "Title"], ["creator", "Creator"], ["source", "Type"], ["url", "URL"], ["description", "Description"],
];

/** Values of `add` not in `have`, compared without case. */
function newTags(have: string[], add: string[]): string[] {
  const seen = new Set(have.map((t) => t.toLowerCase()));
  return add.filter((t) => {
    const k = t.toLowerCase();
    if (!t || seen.has(k)) return false;
    seen.add(k);
    return true;
  });
}

/** The fields the page gives a different value for. */
export function webChoices(form: EditorForm, page: WebPage): WebChoice[] {
  const out: WebChoice[] = [];
  for (const [key, label] of TEXT) {
    const found = (key === "url" ? page.url : (page[key] ?? "")).trim();
    const current = (form[key] as string).trim();
    if (found && found !== current) out.push({ key, label, current, found, chosen: current === "" });
  }
  const tags = newTags(form.tags, page.tags);
  if (tags.length) out.push({ key: "tags", label: "Tags", current: form.tags.join(", "), found: tags.join(", "), chosen: true });
  return out;
}

/** The form with the chosen fields taken from the page (tags added to the form's). */
export function applyWebChoices(form: EditorForm, page: WebPage, choices: WebChoice[]): EditorForm {
  const out = { ...form };
  for (const c of choices) {
    if (!c.chosen) continue;
    if (c.key === "tags") out.tags = [...form.tags, ...newTags(form.tags, page.tags)];
    else out[c.key] = c.found;
  }
  return out;
}
