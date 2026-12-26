import { DEFAULT_THEME, luminance } from "@mantine/core";
import { describe, expect, it } from "vitest";

import { ACCENTS } from "./accent";
import { theme } from "./theme";

/** WCAG's relative luminance of a `#rrggbb` colour. */
function relative(hex: string): number {
  const [r, g, b] = [1, 3, 5]
    .map((i) => parseInt(hex.slice(i, i + 2), 16) / 255)
    .map((v) => (v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function contrast(a: string, b: string): number {
  const [hi, lo] = [relative(a), relative(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

describe("accent colours", () => {
  it("keep their filled buttons' text at a 3:1 contrast or more, in both colour schemes", () => {
    expect(theme.autoContrast).toBe(true);
    const threshold = DEFAULT_THEME.luminanceThreshold;
    // Mantine's filled shade: 6 in the light scheme, 8 in the dark one.
    for (const accent of ACCENTS) {
      for (const shade of [6, 8]) {
        const bg = DEFAULT_THEME.colors[accent][shade];
        // What `autoContrast` writes on it: black on a light colour, white otherwise.
        const text = luminance(bg) > threshold ? "#000000" : "#ffffff";
        expect(contrast(bg, text), `${accent}[${shade}]`).toBeGreaterThanOrEqual(3);
      }
    }
  });
});
