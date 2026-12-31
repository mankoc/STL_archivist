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

/** The table's Image column. */
export const THUMB_COLUMN_WIDTH = { key: "stl.thumbColumnWidth", fallback: 84, min: 50, max: 320 };

/** The side of the thumbnails in an Image column `width` wide: 40 px at the width it starts with (its header needs
 * more room than they do), growing twice as fast as the column until they fill it. */
export function thumbSize(width: number): number {
  return Math.min(width - 16, Math.max(40, 40 + 2 * (width - THUMB_COLUMN_WIDTH.fallback)));
}

/** The part of the details pane above its tabs: its least height, and what it leaves the tabs. */
export const DETAIL_TOP = { key: "stl.detailTop", min: 60, below: 160 };

/** `height` of the upper part of a pane `paneHeight` high, whose content is `content` high. */
export function clampHeight(height: number, paneHeight: number, content: number): number {
  const max = Math.max(DETAIL_TOP.min, Math.min(paneHeight - DETAIL_TOP.below, content));
  return Math.round(Math.min(Math.max(height, DETAIL_TOP.min), max));
}

/** The height a key pressed on the edge below a part asks for, before `clampHeight`; null for any other key. */
export function keyedHeight(key: string, shift: boolean, height: number): number | null {
  const step = shift ? BIG_STEP : STEP;
  return key === "ArrowDown" ? height + step : key === "ArrowUp" ? height - step : null;
}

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

/** What a pane's edge is to assistive technology: a focusable separator with the pane's width (or height). */
export function separatorProps(label: string, width: number, min: number, max: number, orientation: "vertical" | "horizontal" = "vertical") {
  return {
    role: "separator",
    "aria-orientation": orientation,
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
