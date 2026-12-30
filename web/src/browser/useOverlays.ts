// The Library page's overlay (overlays.ts): which one is open, and where the focus returns.
import { useEffect, useReducer, useRef } from "react";

import { type Overlay, type OverlayKind, overlayReducer } from "./overlays";

/** What `useOverlays` returns. */
export type Overlays = ReturnType<typeof useOverlays>;

/** The one dialog, drawer or menu open over the page. Leaving the page (`active` false) closes it. */
export function useOverlays(active: boolean) {
  const [overlay, dispatch] = useReducer(overlayReducer, null);
  // What had the focus when the first overlay opened: it gets it back when the last closes.
  // Mantine's dialogs give it back themselves while they stay mounted; this covers the
  // ones mounted only while open, and menus opened at the pointer.
  const opener = useRef<HTMLElement | null>(null);
  const remember = () => {
    if (overlay == null && document.activeElement instanceof HTMLElement) opener.current = document.activeElement;
  };
  useEffect(() => {
    if (overlay != null) return;
    const el = opener.current;
    opener.current = null;
    if (el?.isConnected && (document.activeElement == null || document.activeElement === document.body)) el.focus();
  }, [overlay]);
  // Overlays are portals: hiding the page would leave them over the next one.
  useEffect(() => {
    if (!active) dispatch({ type: "reset" });
  }, [active]);
  return {
    overlay,
    open: (o: Overlay) => {
      remember();
      dispatch({ type: "open", overlay: o });
    },
    /** What closes `kind`, for an `onClose`; another overlay opened meanwhile stays. */
    close: (kind: OverlayKind) => () => dispatch({ type: "close", kind }),
    /** Open the editor, over the AI check when that is open. */
    edit: (id: number) => {
      remember();
      dispatch({ type: "edit", id });
    },
  };
}
