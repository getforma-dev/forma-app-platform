// APP-142: the united app is a page in this browser. The size is view layout.

export const PAGE_MIN_WIDTH = 320;
export const PAGE_MIN_HEIGHT = 280;
const PAGE_MAX_STORED = 4000;

/** Clamps a dragged page to the header-plus-one-part minimum and the viewport. */
export function pageSize(
  asked: { width: number; height: number },
  viewport: { width: number; height: number },
): { width: number; height: number } {
  const maxWidth = Math.max(PAGE_MIN_WIDTH, viewport.width);
  const maxHeight = Math.max(PAGE_MIN_HEIGHT, viewport.height);
  return {
    width: Math.min(maxWidth, Math.max(PAGE_MIN_WIDTH, asked.width)),
    height: Math.min(maxHeight, Math.max(PAGE_MIN_HEIGHT, asked.height)),
  };
}

/** A stored size this browser may restore. Anything else is omitted. */
export function storedPageSize(width: unknown, height: unknown): { width?: number; height?: number } {
  const size: { width?: number; height?: number } = {};
  if (typeof width === 'number' && Number.isFinite(width) && width >= PAGE_MIN_WIDTH && width <= PAGE_MAX_STORED) size.width = width;
  if (typeof height === 'number' && Number.isFinite(height) && height >= PAGE_MIN_HEIGHT && height <= PAGE_MAX_STORED) size.height = height;
  return size;
}

// APP-027: non-obscuring placement and the keyboard twin of the resize drag.

/** A canvas item's place and size, in canvas units. */
export type Box = { x: number; y: number; width: number; height: number };
/** Where the first app goes, and the space kept between apps (Arrange uses the same two numbers). */
export const PLACE_ORIGIN = 64;
export const PLACE_GAP = 48;
/** One arrow press on an Open app's resize corner, and with Shift (the Move rail's steps). */
export const PAGE_KEY_STEP = 16;
export const PAGE_KEY_STEP_LARGE = 64;

/**
 * Where a newly added app goes when the member named no spot: the first place
 * in reading order (top row first, left to right) where it covers nothing
 * already on the canvas and keeps `gap` clear around it. A row ends at
 * `right`, the edge Arrange wraps at. Below everything is always free, so
 * this always answers.
 */
export function freeSpot(
  taken: readonly Box[],
  size: { width: number; height: number },
  right: number,
  origin = PLACE_ORIGIN,
  gap = PLACE_GAP,
): { x: number; y: number } {
  const boxes = taken.filter((box) => [box.x, box.y, box.width, box.height].every(Number.isFinite) && box.width > 0 && box.height > 0);
  const xs = new Set([origin]);
  const ys = new Set([origin]);
  for (const box of boxes) {
    if (box.x + box.width + gap > origin) xs.add(box.x + box.width + gap);
    if (box.y + box.height + gap > origin) ys.add(box.y + box.height + gap);
  }
  const limit = Math.max(right, origin + size.width);
  const clear = (x: number, y: number) => boxes.every((box) =>
    x + size.width + gap <= box.x || box.x + box.width + gap <= x || y + size.height + gap <= box.y || box.y + box.height + gap <= y);
  const rows = [...ys].sort((a, b) => a - b);
  const columns = [...xs].sort((a, b) => a - b);
  for (const y of rows) {
    for (const x of columns) {
      if (x + size.width <= limit && clear(x, y)) return { x, y };
    }
  }
  return { x: origin, y: rows[rows.length - 1] ?? origin };
}
