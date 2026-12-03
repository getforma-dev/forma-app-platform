// APP-243 (an APP-104 leftover): viewport-nearest loading.
//
// The island runs two views at a time (`queries.ts`). Before this module the
// ones that waited started in the order they asked, top rows first, wherever
// the member was looking. Now a free slot goes to the waiting card nearest to
// what the member sees at that moment: a card on screen first, then the
// closest one off screen. The distance is read when the slot frees, not when
// the card asked, so a pan while the board loads changes what loads next.
// Cards the same distance away keep the order they asked in.
//
// Nothing here reads data or changes how a view is authorized: it only picks
// which already-requested run starts next.

export type Box = { left: number; top: number; right: number; bottom: number };

/**
 * How far `box` is from `view`: 0 when they touch or overlap, otherwise the
 * squared gap between them. A card with no box (parked in the hidden board,
 * or removed) is infinitely far: it waits behind every card that has one.
 */
export function gap(view: Box, box: Box | null): number {
  if (!box || !(box.right - box.left > 0 || box.bottom - box.top > 0)) return Infinity;
  const dx = Math.max(view.left - box.right, box.left - view.right, 0);
  const dy = Math.max(view.top - box.bottom, box.top - view.bottom, 0);
  return dx * dx + dy * dy;
}

/** The index of the smallest gap; the earliest wins a tie. -1 for none. */
export function nearest(gaps: readonly number[]): number {
  let best = -1;
  for (let index = 0; index < gaps.length; index += 1) {
    const value = Number.isNaN(gaps[index]) ? Infinity : gaps[index]!;
    if (best < 0 || value < (Number.isNaN(gaps[best]) ? Infinity : gaps[best]!)) best = index;
  }
  return best;
}

export type Slots = <T>(run: () => Promise<T>, gapNow?: () => number) => Promise<T>;

/**
 * At most `max` runs at a time. A run that has to wait gives `gapNow`, its
 * distance from the viewport, read each time a slot frees; the nearest
 * waiter gets the slot. A freed slot passes straight to that waiter, so the
 * count in flight never goes over `max`.
 */
export function nearestFirst(max: number): Slots {
  let inFlight = 0;
  const waiting: { start: () => void; gap: () => number }[] = [];
  const read = (gapNow: () => number): number => {
    try {
      return gapNow();
    } catch {
      return Infinity;
    }
  };
  return async function slot<T>(run: () => Promise<T>, gapNow: () => number = () => 0): Promise<T> {
    if (inFlight >= max) await new Promise<void>((resolve) => waiting.push({ start: resolve, gap: gapNow }));
    else inFlight += 1;
    try {
      return await run();
    } finally {
      const next = waiting.length ? waiting.splice(nearest(waiting.map((waiter) => read(waiter.gap))), 1)[0] : undefined;
      if (next) next.start();
      else inFlight -= 1;
    }
  };
}
