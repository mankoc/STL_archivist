import { describe, expect, it } from "vitest";

import { editingId, type Overlay, overlayReducer, shown } from "./overlays";

describe("the Library page's overlays", () => {
  it("open one at a time", () => {
    let s = overlayReducer(null, { type: "open", overlay: { kind: "massEdit" } });
    s = overlayReducer(s, { type: "open", overlay: { kind: "shortcuts" } });
    expect(s).toEqual({ kind: "shortcuts" });
    expect(shown(s, "massEdit")).toBeNull();
    expect(overlayReducer(s, { type: "reset" })).toBeNull();
  });

  it("close only what is open: a menu's close after its item opened a dialog keeps the dialog", () => {
    const menu: Overlay = { kind: "menu", x: 1, y: 2, ids: [5] };
    let s = overlayReducer(menu, { type: "open", overlay: { kind: "confirmRemove" } });
    s = overlayReducer(s, { type: "close", kind: "menu" });
    expect(s).toEqual({ kind: "confirmRemove" });
    expect(overlayReducer(s, { type: "close", kind: "confirmRemove" })).toBeNull();
  });

  it("open the editor over the AI check, and return to it", () => {
    let s = overlayReducer(null, { type: "open", overlay: { kind: "aiCheck", ids: [1, 2] } });
    s = overlayReducer(s, { type: "edit", id: 2 });
    expect(editingId(s)).toBe(2);
    expect(shown(s, "aiCheck")?.ids).toEqual([1, 2]);
    s = overlayReducer(s, { type: "close", kind: "editor" });
    expect(s).toEqual({ kind: "aiCheck", ids: [1, 2] });
    expect(editingId(s)).toBeNull();
    s = overlayReducer(null, { type: "edit", id: 7 });
    expect(s).toEqual({ kind: "editor", id: 7 });
    expect(overlayReducer(s, { type: "close", kind: "editor" })).toBeNull();
  });
});
