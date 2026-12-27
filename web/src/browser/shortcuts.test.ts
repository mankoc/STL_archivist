import { describe, expect, it } from "vitest";

import { keyLabel, keyOf, PAGE_KEYS, SHORTCUTS, shortcutRows, step } from "./shortcuts";

describe("shortcuts", () => {
  it("give each key one feature", () => {
    const keys = [...SHORTCUTS.map((s) => s.hotkey.toLowerCase()), ...PAGE_KEYS.map((p) => p.hotkey)];
    expect(new Set(keys).size).toBe(keys.length);
  });
  it("leave the browser's own keys alone", () => {
    for (const k of ["mod+R", "mod+S", "mod+shift+A", "mod+shift+S", "mod+1", "mod+T", "mod+W", "mod+N"]) {
      expect(SHORTCUTS.map((s) => s.hotkey.toLowerCase())).not.toContain(k.toLowerCase());
    }
  });
  it("read as people write keys", () => {
    expect(keyLabel("mod+shift+O")).toBe("Ctrl+Shift+O");
    expect(keyLabel("shift+?")).toBe("?");
    expect(keyLabel("shift+Delete")).toBe("Shift+Del");
    expect(keyLabel("ArrowUp")).toBe("↑");
    expect(keyLabel("V")).toBe("V");
    expect(keyOf("massEdit")).toBe("Ctrl+M");
  });
  it("list a feature with two keys once", () => {
    const rows = shortcutRows();
    expect(rows.filter((r) => r.label === "Search")).toEqual([{ label: "Search", keys: "/" }]);
    expect(rows.at(-2)).toEqual({ label: "Go to Settings", keys: "Alt+5" });
    expect(rows.at(-1)).toEqual({ label: "Command palette: pages, actions, models", keys: "Ctrl+K" });
  });
  it("step through the rows, stopping at the ends", () => {
    expect(step([4, 5, 6], null, 1)).toBe(4);
    expect(step([4, 5, 6], null, -1)).toBe(6);
    expect(step([4, 5, 6], 5, 1)).toBe(6);
    expect(step([4, 5, 6], 6, 1)).toBe(6);
    expect(step([4, 5, 6], 4, -1)).toBe(4);
    expect(step([], 4, 1)).toBeNull();
  });
});
