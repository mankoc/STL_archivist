// Every icon-only button has a name a screen reader can say: a Tooltip gives none.
import { describe, expect, it } from "vitest";

/** The opening tag starting at `at` (`<Name …>`), braces and strings skipped. */
function openingTag(src: string, at: number): string {
  let depth = 0;
  let quote: string | null = null;
  for (let i = at + 1; i < src.length; i++) {
    const c = src[i];
    if (quote) {
      if (c === quote && src[i - 1] !== "\\") quote = null;
    } else if (c === '"' || c === "'" || c === "`") quote = c;
    else if (c === "{") depth++;
    else if (c === "}") depth--;
    else if (c === ">" && depth === 0) return src.slice(at, i + 1);
  }
  return src.slice(at);
}

/** The lines of the `<ActionIcon` tags of `src` without an `aria-label`. */
function unnamedIcons(src: string): number[] {
  const lines: number[] = [];
  for (const m of src.matchAll(/<ActionIcon\b(?!\.)/g)) {
    const tag = openingTag(src, m.index);
    if (!/\saria-label(ledby)?=/.test(tag)) lines.push(src.slice(0, m.index).split("\n").length);
  }
  return lines;
}

/** Every component's source, by path. */
const SOURCES: Record<string, string> = import.meta.glob("./**/*.tsx", { query: "?raw", import: "default", eager: true });

describe("icon buttons", () => {
  it("finds a tag without a name, across lines and inside braces", () => {
    expect(unnamedIcons('<ActionIcon onClick={() => a > b} aria-label="Go">')).toEqual([]);
    expect(unnamedIcons('<Tooltip label="Go">\n  <ActionIcon\n    onClick={() => go()}\n  >')).toEqual([2]);
    expect(unnamedIcons("<ActionIcon.Group>")).toEqual([]);
  });

  it("all have an aria-label", () => {
    expect(Object.keys(SOURCES).length).toBeGreaterThan(50);
    const missing = Object.entries(SOURCES).flatMap(([path, src]) => unnamedIcons(src).map((l) => `${path}:${l}`));
    expect(missing).toEqual([]);
  });
});
