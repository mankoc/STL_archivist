// The Library page's keyboard shortcuts: one list for the key handlers, the
// keys shown in the menus and the shortcuts dialog (`?`). Keys the browser keeps
// for itself (Ctrl+R, Ctrl+S, Ctrl+Shift+A, Ctrl+1…9) are not used.

/** What a shortcut does. */
export type ShortcutId =
  | "up" | "down" | "extendUp" | "extendDown" | "toggle" | "selectAll" | "clear" | "search"
  | "edit" | "massEdit" | "view" | "rename" | "sort" | "rescan" | "aiTagger" | "aiCheck"
  | "remove" | "deleteFiles" | "printQueue" | "printed" | "rate1" | "rate2" | "rate3" | "rate4" | "rate5" | "rate0" | "help";

/** A keyboard shortcut of the Library page. */
export interface Shortcut {
  id: ShortcutId;
  /** Mantine's `useHotkeys` spelling (`mod` = Ctrl, or ⌘ on a Mac). */
  hotkey: string;
  label: string;
}

/** Every shortcut, in the order the help lists them. */
export const SHORTCUTS: Shortcut[] = [
  { id: "up", hotkey: "ArrowUp", label: "Previous model" },
  { id: "down", hotkey: "ArrowDown", label: "Next model" },
  { id: "extendUp", hotkey: "shift+ArrowUp", label: "Extend the selection up" },
  { id: "extendDown", hotkey: "shift+ArrowDown", label: "Extend the selection down" },
  { id: "toggle", hotkey: "space", label: "Select or unselect the model" },
  { id: "selectAll", hotkey: "mod+A", label: "Select all" },
  { id: "clear", hotkey: "Escape", label: "Clear the selection" },
  { id: "search", hotkey: "/", label: "Search" },
  { id: "edit", hotkey: "Enter", label: "Edit model" },
  { id: "massEdit", hotkey: "mod+M", label: "Mass edit" },
  { id: "view", hotkey: "V", label: "View model" },
  { id: "rename", hotkey: "F2", label: "Rename to match pattern" },
  { id: "sort", hotkey: "mod+shift+O", label: "Sort files" },
  { id: "rescan", hotkey: "R", label: "Rescan" },
  { id: "aiTagger", hotkey: "mod+I", label: "AI tagger" },
  { id: "aiCheck", hotkey: "mod+shift+I", label: "AI metadata check" },
  { id: "remove", hotkey: "Delete", label: "Remove from library" },
  { id: "deleteFiles", hotkey: "shift+Delete", label: "Delete files" },
  { id: "printQueue", hotkey: "P", label: "Add to or remove from the print queue" },
  { id: "printed", hotkey: "shift+P", label: "Mark printed" },
  { id: "rate1", hotkey: "1", label: "Rate ★" },
  { id: "rate2", hotkey: "2", label: "Rate ★★" },
  { id: "rate3", hotkey: "3", label: "Rate ★★★" },
  { id: "rate4", hotkey: "4", label: "Rate ★★★★" },
  { id: "rate5", hotkey: "5", label: "Rate ★★★★★" },
  { id: "rate0", hotkey: "0", label: "Clear the rating" },
  { id: "help", hotkey: "shift+?", label: "This list" },
];

/** Opens the command palette on every page (`shell/CommandPalette`). */
export const PALETTE_KEY = "mod+K";

/** The page keys (Shell): Alt and the page's number. */
export const PAGE_KEYS: { hotkey: string; label: string; page: string }[] = [
  { hotkey: "alt+1", label: "Library", page: "library" },
  { hotkey: "alt+2", label: "Libraries", page: "libraries" },
  { hotkey: "alt+3", label: "Jobs", page: "jobs" },
  { hotkey: "alt+4", label: "Tools", page: "tools" },
  { hotkey: "alt+5", label: "Settings", page: "settings" },
];

const NAMES: Record<string, string> = {
  mod: "Ctrl", shift: "Shift", alt: "Alt", arrowup: "↑", arrowdown: "↓", escape: "Esc", delete: "Del", space: "Space", enter: "Enter",
};

/** A hotkey as people read it: `mod+shift+O` → `Ctrl+Shift+O`, `shift+?` → `?`. */
export function keyLabel(hotkey: string): string {
  const parts = hotkey.split("+");
  if (parts.length === 2 && parts[0] === "shift" && parts[1] === "?") return "?";
  return parts.map((p) => NAMES[p.toLowerCase()] ?? (p.length === 1 ? p.toUpperCase() : p)).join("+");
}

/** The key shown beside a feature (menus), by id. */
export function keyOf(id: ShortcutId): string {
  const s = SHORTCUTS.find((x) => x.id === id);
  return s ? keyLabel(s.hotkey) : "";
}

/** The dialog's rows: shortcuts with the same label share one row. */
export function shortcutRows(): { label: string; keys: string }[] {
  const rows: { label: string; keys: string[] }[] = [];
  for (const s of SHORTCUTS) {
    const row = rows.find((r) => r.label === s.label);
    if (row) row.keys.push(keyLabel(s.hotkey));
    else rows.push({ label: s.label, keys: [keyLabel(s.hotkey)] });
  }
  return [
    ...rows.map((r) => ({ label: r.label, keys: r.keys.join(" or ") })),
    ...PAGE_KEYS.map((p) => ({ label: `Go to ${p.label}`, keys: keyLabel(p.hotkey) })),
    { label: "Command palette: pages, actions, models", keys: keyLabel(PALETTE_KEY) },
  ];
}

/** The step of ↑/↓ from `current` in `order` (none current: the first or last row). */
export function step(order: number[], current: number | null, by: 1 | -1): number | null {
  if (order.length === 0) return null;
  const at = current == null ? -1 : order.indexOf(current);
  if (at < 0) return by > 0 ? order[0] : order[order.length - 1];
  return order[Math.min(order.length - 1, Math.max(0, at + by))];
}
