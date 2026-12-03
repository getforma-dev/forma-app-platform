// APP-243 (an APP-104 leftover): hover-scrub on a stack.
//
// Under ADR-018 the stack is an app's Browse view: one component at a time,
// with ‹ › and ←/→. The scrub strip under that row has one segment per
// component. Moving a mouse or pen across it shows the component under the
// pointer; leaving it puts back the one that was showing; a click (or a tap)
// keeps the one under the pointer. It is a second way to do what ‹ ›, ←/→ and
// the keyboard already do, so the strip is not a focus stop.
//
// Only a hover scrubs. A press that becomes a drag moves the app (Move) or
// pans the canvas (Hand) as it does anywhere on the app's background, and
// the canvas already swallows the click that ends a drag.
//
// A fast sweep does not show (and so does not run) every component it
// crosses: at most one change per `STEP_MS`, and the last position always
// lands.

/** The least time between two components shown while scrubbing. */
export const STEP_MS = 120;

/** The segment under `x` on a strip `width` wide starting at `left`, of `count` segments. */
export function scrubIndex(x: number, left: number, width: number, count: number): number {
  if (!(count > 0) || !(width > 0) || !Number.isFinite(x)) return 0;
  return Math.min(count - 1, Math.max(0, Math.floor(((x - left) / width) * count)));
}

export type ScrubHost = {
  /** How many components the strip covers now. */
  count(): number;
  /** The component showing now. */
  current(): number;
  /** Shows a component for as long as the pointer is on the strip. */
  show(index: number): void;
  /** Keeps a component: it stays, and is saved, after the pointer leaves. */
  keep(index: number): void;
};
export type ScrubClock = {
  now(): number;
  set(run: () => void, ms: number): unknown;
  clear(handle: unknown): void;
};
type Pointer = { clientX: number; pointerType?: string; buttons?: number };

const browserClock: ScrubClock = {
  now: () => performance.now(),
  set: (run, ms) => setTimeout(run, ms),
  clear: (handle) => clearTimeout(handle as ReturnType<typeof setTimeout>),
};

/** Wires one scrub strip (once, when its app window is built). */
export function bindScrub(track: HTMLElement, host: ScrubHost, clock: ScrubClock = browserClock): void {
  /** The component to go back to when the pointer leaves; null while no scrub is under way. */
  let origin: number | null = null;
  let shown = -1;
  let wanted = -1;
  let last = -Infinity;
  let timer: unknown = null;
  const at = (event: Pointer): number => {
    const box = track.getBoundingClientRect();
    return scrubIndex(event.clientX, box.left, box.width, host.count());
  };
  const cancel = () => {
    if (timer !== null) clock.clear(timer);
    timer = null;
  };
  const show = (index: number) => {
    cancel();
    last = clock.now();
    if (index === shown) return;
    shown = index;
    host.show(index);
  };
  const move = (event: Pointer) => {
    // A held button is a drag (the Move tool moves the app from here, the Hand tool pans): not a scrub.
    if (event.pointerType === 'touch' || event.buttons || host.count() < 2) return;
    if (origin === null) {
      origin = host.current();
      shown = origin;
    }
    wanted = at(event);
    if (wanted === shown) {
      cancel();
      return;
    }
    const wait = STEP_MS - (clock.now() - last);
    if (wait <= 0) show(wanted);
    else if (timer === null) timer = clock.set(() => { timer = null; show(wanted); }, wait);
  };
  const leave = () => {
    cancel();
    const back = origin;
    origin = null;
    if (back !== null && back !== shown && back < host.count()) host.show(back);
    shown = -1;
    last = -Infinity;
  };
  track.addEventListener('pointerenter', (event) => {
    // A fresh scrub: whatever an earlier one left behind (the strip was hidden
    // under the pointer by a change of view, so no leave came) is forgotten.
    cancel();
    origin = null;
    shown = -1;
    last = -Infinity;
    move(event as PointerEvent);
  });
  track.addEventListener('pointermove', (event) => move(event as PointerEvent));
  track.addEventListener('pointerleave', leave);
  track.addEventListener('pointercancel', leave);
  track.addEventListener('click', (event) => {
    if (host.count() < 2) return;
    event.stopPropagation();
    cancel();
    const index = at(event as MouseEvent);
    host.keep(index);
    // Kept: leaving the strip now leaves it where it is.
    if (origin !== null) origin = index;
    shown = index;
  });
}
