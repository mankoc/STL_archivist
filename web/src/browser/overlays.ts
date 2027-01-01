// What floats over the Library page: one dialog, drawer or menu at a time, so that opening
// one closes the other and nothing is left open behind it. The editor alone can open over
// the AI check, whose list it returns to.
import type { FolderMenuAt } from "./FolderMenu";

/** What is open over the Library page, with what it needs. */
export type Overlay =
  | { kind: "editor"; id: number }
  | { kind: "massEdit" }
  /** *Set pattern* → *Save and apply…*: Mass edit on the archives that use the new pattern. */
  | { kind: "applyPattern"; ids: number[]; pattern: string }
  /** *Set pattern…* for a folder (the Folders tab's bar, the Path section's menu). */
  | { kind: "setPattern"; folder: string }
  | { kind: "aiTagger" }
  /** The models the AI check is about; `editing`: the editor open over it. */
  | { kind: "aiCheck"; ids: number[]; editing?: number }
  | { kind: "confirmRemove" }
  | { kind: "confirmDelete" }
  /** The presupported files of the selected models' archives, to remove them. */
  | { kind: "removePresupported" }
  | { kind: "sort" }
  | { kind: "rename" }
  /** The right-click menu: where, and the models it acts on. */
  | { kind: "menu"; x: number; y: number; ids: number[] }
  /** The Path section's right-click menu. */
  | { kind: "folderMenu"; at: FolderMenuAt }
  | { kind: "shortcuts" }
  /** Export the models `ids` (a selection), or let the dialog offer every model listed. */
  | { kind: "export"; ids: number[] | null };

/** The kinds of overlay. */
export type OverlayKind = Overlay["kind"];

/** What can happen to the overlay. */
export type OverlayAction =
  | { type: "open"; overlay: Overlay }
  /** Close `kind` if it is what is open: a menu closing after one of its items opened a dialog leaves the dialog. */
  | { type: "close"; kind: OverlayKind }
  /** The editor: over the AI check when that is open, else on its own. */
  | { type: "edit"; id: number }
  /** Everything (the page is left). */
  | { type: "reset" };

/** The overlay open after `action`. */
export function overlayReducer(state: Overlay | null, action: OverlayAction): Overlay | null {
  switch (action.type) {
    case "open":
      return action.overlay;
    case "edit":
      return state?.kind === "aiCheck" ? { ...state, editing: action.id } : { kind: "editor", id: action.id };
    case "close":
      if (action.kind === "editor" && state?.kind === "aiCheck") return { kind: "aiCheck", ids: state.ids };
      return state?.kind === action.kind ? null : state;
    case "reset":
      return null;
  }
}

/** The overlay of `kind`, if it is the one open. */
export function shown<K extends OverlayKind>(state: Overlay | null, kind: K): Extract<Overlay, { kind: K }> | null {
  return state?.kind === kind ? (state as Extract<Overlay, { kind: K }>) : null;
}

/** The model the editor is open on (alone, or over the AI check). */
export function editingId(state: Overlay | null): number | null {
  if (state?.kind === "editor") return state.id;
  if (state?.kind === "aiCheck") return state.editing ?? null;
  return null;
}
