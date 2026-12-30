// Pane widths: the filter pane's, dragged by its right edge, and the detail pane's
// and the mass editor's, dragged by their left edge. They are kept within limits, and
// remembered in this browser (they depend on the screen, not the account).

/** The detail pane's width in pixels before it is dragged. */
export const DEFAULT_WIDTH = 320;
/** The narrowest a pane gets, unless it has a limit of its own. */
export const MIN_WIDTH = 240;
const KEY = "stl.detailWidth";

/** The mass edit drawer (Mantine's `xl` drawer to begin with). */
export const MASS_EDIT = { key: "stl.massEditWidth", fallback: 780, min: 440, maxShare: 0.95 };

/** The filter pane. */
export const FILTER_PANE = { key: "stl.filterWidth", fallback: 280, min: 200, maxShare: 0.5 };

/** The side panes' widths before one is dragged, on a screen narrower than `NARROW_WIDTH`. */
export const NARROW_DETAIL = 260;
/** See `NARROW_DETAIL`. */
export const NARROW_FILTER = 230;

/** A pane's width before it is dragged: `wide`, or `narrow` on a screen narrower than `narrowBelow`. */
export function startWidth(screenWidth: number, wide: number, narrow: number, narrowBelow: number): number {
  return screenWidth < narrowBelow ? narrow : wide;
}

/** `width` kept between `min` and `maxShare` of the page's width. */
export function clampWidth(width: number, pageWidth: number, maxShare = 0.6, min = MIN_WIDTH): number {
  const max = Math.max(min, Math.floor(pageWidth * maxShare));
  return Math.round(Math.min(Math.max(width, min), max));
}

/** How far an arrow key moves a pane's edge (with Shift: `BIG_STEP`). */
export const STEP = 16;
/** See `STEP`. */
export const BIG_STEP = 64;

/**
 * The width a key pressed on a pane's edge asks for, before `clampWidth`: the arrow
 * towards the pane's outside widens it, the other narrows it. `edge` is the side of
 * the pane the edge is on. Null for any other key.
 */
export function keyedWidth(key: string, shift: boolean, width: number, edge: "left" | "right"): number | null {
  const step = shift ? BIG_STEP : STEP;
  const wider = edge === "right" ? "ArrowRight" : "ArrowLeft";
  const narrower = edge === "right" ? "ArrowLeft" : "ArrowRight";
  return key === wider ? width + step : key === narrower ? width - step : null;
}

/** What a pane's edge is to assistive technology: a focusable separator with the pane's width. */
export function separatorProps(label: string, width: number, min: number, max: number) {
  return {
    role: "separator",
    "aria-orientation": "vertical",
    "aria-label": label,
    "aria-valuenow": width,
    "aria-valuemin": min,
    "aria-valuemax": Math.max(min, max),
    tabIndex: 0,
  } as const;
}

/** The width remembered in this browser, or `fallback`. */
export function loadWidth(key = KEY, fallback = DEFAULT_WIDTH, min = MIN_WIDTH): number {
  try {
    const v = Number(localStorage.getItem(key));
    return Number.isFinite(v) && v >= min ? v : fallback;
  } catch {
    return fallback;
  }
}

/** Remember a pane's width in this browser. */
export function saveWidth(width: number, key = KEY): void {
  try {
    localStorage.setItem(key, String(width));
  } catch {
    /* a convenience only */
  }
}
