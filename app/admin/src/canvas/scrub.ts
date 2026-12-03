// APP-243 (an APP-104 leftover): hover-scrub on a stack.
//
// Under ADR-018 the stack is an app's Browse view: one component at a time,
// with ‹ › and ←/→. The scrub strip under that row has one segment per
// component. Moving a mouse or pen across it shows the component under the
// pointer; leaving it puts back the one that was showing; a click (or a tap)
// keeps the one under the pointer. It is a second way to do what ‹ ›, ←/→ and
// the keyboard already do, so the strip is not a focus stop.
//
// A hover is a look. The host shows it without changing the kept component,
// which is the only one it saves, so a look can never be stored, and a step
// by ← / → during a look is the new kept component: leaving does not undo it.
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
  /** The component showing now: the looked-at one during a look, otherwise the kept one. */
  current(): number;
  /**
   * Looks at a component: it shows until `end`, and nothing is saved. The
   * kept component (the one a reload shows) is the host's to remember, by
   * the component and not by its place on the strip; the scrub holds no copy.
   */
  show(index: number): void;
  /** Ends the look, if there is one: the kept component shows again. */
  end(): void;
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
  /** Where the pointer last was on the strip. */
  let x = NaN;
  let last = -Infinity;
  let timer: unknown = null;
  // The segment is read from the position each time it is needed, and what
  // is showing is asked of the host each time: a step by ← / →, or a
  // component hidden while the pointer rests here, is never undone or
  // mistaken for another component from something remembered earlier.
  const at = (clientX: number): number => {
    const box = track.getBoundingClientRect();
    return scrubIndex(clientX, box.left, box.width, host.count());
  };
  const cancel = () => {
    if (timer !== null) clock.clear(timer);
    timer = null;
  };
  const show = () => {
    cancel();
    last = clock.now();
    if (host.count() < 2) return;
    const index = at(x);
    if (index !== host.current()) host.show(index);
  };
  const move = (event: Pointer) => {
    // A held button is a drag (the Move tool moves the app from here, the Hand tool pans): not a scrub.
    if (event.pointerType === 'touch' || event.buttons || host.count() < 2) return;
    x = event.clientX;
    if (at(x) === host.current()) {
      cancel();
      return;
    }
    const wait = STEP_MS - (clock.now() - last);
    if (wait <= 0) show();
    else if (timer === null) timer = clock.set(() => { timer = null; show(); }, wait);
  };
  const leave = () => {
    cancel();
    last = -Infinity;
    host.end();
  };
  track.addEventListener('pointerenter', (event) => {
    // A fresh scrub: a change left waiting by an earlier one (the strip was
    // hidden under the pointer by a change of view, so no leave came) is dropped.
    cancel();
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
    host.keep(at((event as MouseEvent).clientX));
  });
}
