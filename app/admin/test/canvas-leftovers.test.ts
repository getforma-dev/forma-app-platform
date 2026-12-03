// APP-243: the canvas leftovers carried from APP-104/APP-105.
// - viewport-nearest loading (`nearest.ts`; the wiring into `runView` is in
//   `canvas-cards.test.ts`, beside the slot test it extends);
// - hover-scrub on a stack (`scrub.ts`; the Browse view's wiring is in
//   `app-view-controller.test.ts`);
// - the Library's "Shared with me" group (`shared-group.ts`) and the verified
//   inventory it is drawn from (`connected-authority.test.ts`).
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { gap, MAX_PASSES, nearest, nearestFirst } from '../src/canvas/nearest.ts';
import { bindScrub, scrubIndex, STEP_MS, type ScrubClock } from '../src/canvas/scrub.ts';
import { renderSharedWithMe, setSharedInventory, sharedInventory, syncSharedCategory } from '../src/canvas/shared-group.ts';

const settle = async () => { for (let n = 0; n < 20; n += 1) await Promise.resolve(); };

// --- Viewport-nearest loading ---

const VIEW = { left: 0, top: 0, right: 1000, bottom: 800 };
const box = (left: number, top: number, width = 400, height = 250) => ({ left, top, right: left + width, bottom: top + height });

test('the gap to the viewport is 0 on screen, grows with distance, and is infinite for a card with no box (APP-243)', () => {
  assert.equal(gap(VIEW, box(100, 100)), 0, 'inside');
  assert.equal(gap(VIEW, box(900, 700)), 0, 'partly inside');
  assert.equal(gap(VIEW, box(1000, 0)), 0, 'touching the edge');
  assert.equal(gap(VIEW, box(1300, 0)), 300 * 300, 'to the right');
  assert.equal(gap(VIEW, box(-700, 0)), 300 * 300, 'to the left (its right edge is 300 away)');
  assert.equal(gap(VIEW, box(1300, 1200)), 300 * 300 + 400 * 400, 'diagonal');
  assert.ok(gap(VIEW, box(1300, 0)) < gap(VIEW, box(2600, 0)));
  assert.equal(gap(VIEW, null), Infinity);
  assert.equal(gap(VIEW, { left: 0, top: 0, right: 0, bottom: 0 }), Infinity, 'a parked card has no box');
});

test('the nearest waiter is picked, and the earliest wins a tie (APP-243)', () => {
  assert.equal(nearest([]), -1);
  assert.equal(nearest([9, 4, 16]), 1);
  assert.equal(nearest([4, 4, 0, 0]), 2, 'the first of the two on-screen cards');
  assert.equal(nearest([Infinity, Infinity]), 0, 'parked cards keep the order they asked in');
  assert.equal(nearest([Infinity, NaN, 5]), 2);
});

test('a free slot goes to the waiting run nearest the viewport, read when the slot frees; never more than the limit run (APP-243)', async () => {
  const slot = nearestFirst(2);
  const started: string[] = [];
  const done = new Map<string, () => void>();
  let inFlight = 0;
  let most = 0;
  const gaps: Record<string, number> = { far: 900, near: 100, parked: Infinity, onscreen: 0, later: 0 };
  const run = (name: string) => slot(async () => {
    started.push(name);
    inFlight += 1;
    most = Math.max(most, inFlight);
    await new Promise<void>((resolve) => done.set(name, resolve));
    inFlight -= 1;
  }, () => gaps[name] ?? 0);
  const all = [run('a'), run('b'), run('far'), run('near'), run('parked'), run('onscreen'), run('later')];
  await settle();
  assert.deepEqual(started, ['a', 'b'], 'two run, five wait');
  done.get('a')!();
  await settle();
  assert.deepEqual(started, ['a', 'b', 'onscreen'], 'on screen first, though it asked fourth');
  // The member pans while the board loads: "far" is now on screen, "near" is not.
  gaps.far = 0;
  gaps.near = 400;
  gaps.later = 2500;
  done.get('b')!();
  await settle();
  assert.deepEqual(started, ['a', 'b', 'onscreen', 'far'], 'the gap is read when the slot frees');
  done.get('onscreen')!();
  await settle();
  done.get('far')!();
  await settle();
  assert.deepEqual(started, ['a', 'b', 'onscreen', 'far', 'near', 'later'], 'then by distance');
  // A run that asks while both slots are busy waits its turn too.
  const late = run('late');
  await settle();
  assert.equal(started.includes('late'), false);
  for (const name of ['near', 'later']) done.get(name)!();
  await settle();
  assert.deepEqual(started.slice(6), ['late', 'parked'], 'a card with a box before the parked one');
  for (const name of ['late', 'parked']) done.get(name)!();
  await Promise.all([...all, late]);
  assert.equal(most, 2, 'never more than two in flight');
});

test('a gap that cannot be read counts as far away, and a failed run still frees its slot (APP-243)', async () => {
  const slot = nearestFirst(1);
  const started: string[] = [];
  let release: () => void = () => undefined;
  const first = slot(() => new Promise<void>((resolve) => { release = resolve; }));
  const broken = slot(async () => { started.push('broken'); throw new Error('refused'); }, () => { throw new Error('gone'); });
  const fine = slot(async () => { started.push('fine'); }, () => 50);
  await settle();
  release();
  await first;
  await assert.rejects(broken, /refused/);
  await fine;
  assert.deepEqual(started, ['fine', 'broken']);
});

test('no run waits without limit: one passed over the limit of times starts next, whatever its distance (APP-243 review)', async () => {
  const slot = nearestFirst(1);
  const started: string[] = [];
  const gates = new Map<string, () => void>();
  const run = (name: string, distance: number) => slot(() => {
    started.push(name);
    return new Promise<void>((resolve) => gates.set(name, resolve));
  }, () => distance);
  const runs = [run('holder', 0)];
  // Asked first, with no box (a hidden Browse component, a parked card): infinitely far.
  runs.push(run('far', Infinity));
  // On-screen cards keep re-running: each time the slot frees there is a nearer waiter than `far`.
  for (let turn = 0; turn < MAX_PASSES; turn += 1) {
    runs.push(run(`near ${turn}`, 0));
    await settle();
    gates.get(started.at(-1)!)!();
    await settle();
    assert.equal(started.at(-1), `near ${turn}`, 'the nearer waiter goes first while the limit is not reached');
  }
  assert.equal(started.includes('far'), false);
  runs.push(run('later', 0));
  await settle();
  gates.get(started.at(-1)!)!();
  await settle();
  assert.equal(started.at(-1), 'far', `passed over ${MAX_PASSES} times: it starts now, ahead of the nearer one that asked later`);
  gates.get('far')!();
  await settle();
  assert.equal(started.at(-1), 'later');
  gates.get('later')!();
  await Promise.all(runs);
  assert.equal(started.length, MAX_PASSES + 3, 'every run started exactly once');
  assert.equal(new Set(started).size, started.length);
});

test('one pick measures every waiter against one reading of the viewport (APP-243 review)', async () => {
  const slot = nearestFirst(1);
  const seenBy: object[] = [];
  let release = () => {};
  const holder = slot(() => new Promise<void>((resolve) => { release = resolve; }));
  const waiters = [1, 2, 3].map((distance) => slot(async () => {}, (seen) => { seenBy.push(seen); return distance; }));
  await settle();
  assert.deepEqual(seenBy, [], 'nothing is measured until a slot frees');
  release();
  await Promise.all([holder, ...waiters]);
  // Three waiters at the first pick, two at the second, one at the third.
  assert.equal(seenBy.length, 6);
  assert.equal(new Set(seenBy.slice(0, 3)).size, 1, 'the first pick shared one reading');
  assert.equal(new Set(seenBy.slice(3, 5)).size, 1);
  assert.equal(new Set(seenBy).size, 3, 'each pick reads afresh, so it follows a pan');
});

// --- Hover-scrub ---

type Handler = (event: Record<string, unknown>) => void;
function strip(left = 100, width = 300) {
  const handlers = new Map<string, Handler>();
  const track = {
    addEventListener: (type: string, handler: Handler) => handlers.set(type, handler),
    getBoundingClientRect: () => ({ left, width }),
  };
  let stopped = 0;
  const fire = (type: string, clientX = 0, pointerType = 'mouse', buttons = 0) => handlers.get(type)!({ clientX, pointerType, buttons, stopPropagation: () => { stopped += 1; } });
  return { track: track as unknown as HTMLElement, fire, stopped: () => stopped };
}
function clock(): ScrubClock & { advance(ms: number): void } {
  let now = 1000;
  let pending: { at: number; run: () => void } | null = null;
  return {
    now: () => now,
    set: (run, ms) => { pending = { at: now + ms, run }; return pending; },
    clear: (handle) => { if (pending === handle) pending = null; },
    advance(ms) {
      now += ms;
      if (pending && pending.at <= now) { const due = pending; pending = null; due.run(); }
    },
  };
}
/**
 * The Browse view as the scrub sees it: `kept` is the component that is
 * saved, `look` the one a hover shows meanwhile. `end` is recorded only when
 * there was a look to end, as the real host does nothing otherwise.
 */
function host(count = 5, kept = 1) {
  const calls: string[] = [];
  const state = { count, kept, look: null as number | null, get current() { return this.look ?? this.kept; } };
  return {
    calls, state,
    host: {
      count: () => state.count,
      current: () => state.current,
      show: (index: number) => { calls.push(`show ${index}`); state.look = index; },
      end: () => { if (state.look === null) return; calls.push('end'); state.look = null; },
      keep: (index: number) => { calls.push(`keep ${index}`); state.kept = index; state.look = null; },
    },
  };
}

test('the pointer position maps to one segment of the strip, clamped at both ends (APP-243)', () => {
  assert.equal(scrubIndex(100, 100, 300, 5), 0);
  assert.equal(scrubIndex(159, 100, 300, 5), 0);
  assert.equal(scrubIndex(160, 100, 300, 5), 1);
  assert.equal(scrubIndex(399, 100, 300, 5), 4);
  assert.equal(scrubIndex(400, 100, 300, 5), 4, 'the right edge is the last segment');
  assert.equal(scrubIndex(-50, 100, 300, 5), 0);
  assert.equal(scrubIndex(9999, 100, 300, 5), 4);
  assert.equal(scrubIndex(200, 100, 0, 5), 0, 'a strip with no width');
  assert.equal(scrubIndex(200, 100, 300, 0), 0);
  // Every segment of every count is reachable, and only those.
  for (let count = 1; count <= 12; count += 1) {
    const seen = new Set<number>();
    for (let x = 100; x <= 400; x += 1) seen.add(scrubIndex(x, 100, 300, count));
    assert.deepEqual([...seen], Array.from({ length: count }, (_, index) => index));
  }
});

test('moving across the strip shows the component under the pointer; leaving puts back the one that was showing (APP-243)', () => {
  const { track, fire } = strip();
  const time = clock();
  const { calls, state, host: scrub } = host(5, 1);
  bindScrub(track, scrub, time);
  fire('pointerenter', 110);
  assert.deepEqual(calls, ['show 0']);
  fire('pointermove', 115);
  assert.deepEqual(calls, ['show 0'], 'the same segment shows nothing again');
  time.advance(STEP_MS);
  fire('pointermove', 390);
  assert.deepEqual(calls, ['show 0', 'show 4']);
  assert.equal(state.kept, 1, 'a look does not change the kept component');
  fire('pointerleave');
  assert.deepEqual(calls, ['show 0', 'show 4', 'end'], 'the look ended');
  assert.equal(state.current, 1, 'back to the component that was showing');
  // Entering on the showing segment and leaving again changes nothing.
  fire('pointerenter', 170);
  fire('pointerleave');
  assert.equal(calls.length, 3);
});

test('a click keeps the component under the pointer; leaving afterwards leaves it there (APP-243)', () => {
  const { track, fire, stopped } = strip();
  const time = clock();
  const { calls, state, host: scrub } = host(5, 1);
  bindScrub(track, scrub, time);
  fire('pointerenter', 300);
  fire('click', 300);
  fire('pointerleave');
  assert.deepEqual(calls, ['show 3', 'keep 3']);
  assert.equal(state.current, 3);
  assert.equal(stopped(), 1, 'the click does not reach the canvas');
  // A tap (no hover before it) keeps too: the strip is also a direct jump.
  fire('click', 110, 'touch');
  assert.deepEqual(calls.slice(2), ['keep 0']);
  fire('pointerleave');
  assert.equal(state.current, 0);
});

test('a fast sweep shows at most one component per step, and the last position always lands (APP-243)', () => {
  const { track, fire } = strip();
  const time = clock();
  const { calls, state, host: scrub } = host(5, 0);
  bindScrub(track, scrub, time);
  fire('pointerenter', 170);
  // 1 → 2 → 3 → 4 within one step.
  time.advance(10); fire('pointermove', 230);
  time.advance(10); fire('pointermove', 290);
  time.advance(10); fire('pointermove', 390);
  assert.deepEqual(calls, ['show 1'], 'the crossed components were not shown (or run)');
  time.advance(STEP_MS);
  assert.deepEqual(calls, ['show 1', 'show 4'], 'the last position landed');
  // Coming back to the showing segment cancels a waiting change.
  time.advance(10); fire('pointermove', 230);
  fire('pointermove', 390);
  time.advance(STEP_MS * 2);
  assert.deepEqual(calls, ['show 1', 'show 4']);
  // Leaving cancels a waiting change and puts the first one back.
  time.advance(10); fire('pointermove', 230);
  assert.deepEqual(calls, ['show 1', 'show 4', 'show 2'], 'a step has passed: shown at once');
  time.advance(10); fire('pointermove', 290);
  fire('pointerleave');
  time.advance(STEP_MS * 2);
  assert.deepEqual(calls, ['show 1', 'show 4', 'show 2', 'end'], 'the waiting 3 never showed');
  assert.equal(state.current, 0, 'the first one is back');
});

test('entering the strip starts afresh: a scrub that ended with no leave (the view changed under the pointer) puts nothing stale back (APP-243)', () => {
  const { track, fire } = strip();
  const { calls, state, host: scrub } = host(5, 1);
  bindScrub(track, scrub, clock());
  fire('pointerenter', 390);
  assert.deepEqual(calls, ['show 4']);
  // The app left Browse view (which ends the look) and came back on another component; no leave was seen.
  state.kept = 3;
  state.look = null;
  fire('pointerenter', 110);
  fire('pointerleave');
  assert.deepEqual(calls, ['show 4', 'show 0', 'end']);
  assert.equal(state.current, 3, 'back to the component showing when this scrub began, not the earlier one');
});

test('a step by ← / → while the pointer rests on the strip is the kept component: leaving does not undo it (APP-243 review)', () => {
  const { track, fire } = strip();
  const time = clock();
  const { calls, state, host: scrub } = host(5, 1);
  bindScrub(track, scrub, time);
  fire('pointerenter', 390);
  assert.deepEqual(calls, ['show 4']);
  // → from the looked-at component: the host keeps and saves it, and the look is over.
  state.kept = 0;
  state.look = null;
  fire('pointerleave');
  assert.deepEqual(calls, ['show 4'], 'nothing is put back over the step');
  assert.equal(state.current, 0, 'the view shows what was saved');
  // The pointer moves on the strip again after a step: a new look, which ends on the stepped component.
  fire('pointerenter', 390);
  state.kept = 2;
  state.look = null;
  time.advance(STEP_MS);
  fire('pointermove', 385);
  assert.deepEqual(calls, ['show 4', 'show 4', 'show 4'], 'the segment under the pointer shows again');
  fire('pointerleave');
  assert.equal(state.current, 2);
});

test('a component hidden during a look: the segment is read again from the pointer, and the scrub restores nothing by position (APP-243 review)', () => {
  const { track, fire } = strip();
  const time = clock();
  const { calls, state, host: scrub } = host(5, 0);
  bindScrub(track, scrub, time);
  fire('pointerenter', 170);
  assert.deepEqual(calls, ['show 1']);
  // A change to the last segment waits for its step; meanwhile three components are hidden.
  time.advance(10); fire('pointermove', 390);
  state.count = 2;
  time.advance(STEP_MS);
  assert.deepEqual(calls, ['show 1'], 'x = 390 is segment 1 of 2 now, which is showing: segment 4 is not asked for');
  // What comes back is the host's kept component; the scrub names no index for it.
  fire('pointerleave');
  assert.deepEqual(calls, ['show 1', 'end']);
  // The strip shrank to one component under the pointer: nothing to scrub, and the look still ends on leave.
  fire('pointerenter', 390);
  assert.deepEqual(calls, ['show 1', 'end', 'show 1']);
  state.count = 1;
  fire('pointermove', 110);
  fire('pointerleave');
  assert.deepEqual(calls, ['show 1', 'end', 'show 1', 'end']);
});

test('a drag across the strip is not a scrub: a held button moves the app or pans, as anywhere on its background (APP-243)', () => {
  const { track, fire } = strip();
  const { calls, state, host: scrub } = host(5, 2);
  bindScrub(track, scrub, clock());
  fire('pointerenter', 110, 'mouse', 1);
  fire('pointermove', 390, 'mouse', 1);
  fire('pointerleave');
  assert.deepEqual(calls, []);
  assert.equal(state.current, 2);
});

test('touch never scrubs by moving, and a stack of one has nothing to scrub (APP-243)', () => {
  const touch = strip();
  const first = host(5, 2);
  bindScrub(touch.track, first.host, clock());
  touch.fire('pointerenter', 390, 'touch');
  touch.fire('pointermove', 110, 'touch');
  touch.fire('pointerleave');
  assert.deepEqual(first.calls, []);
  const single = strip();
  const one = host(1, 0);
  bindScrub(single.track, one.host, clock());
  single.fire('pointerenter', 390);
  single.fire('click', 390);
  single.fire('pointerleave');
  assert.deepEqual(one.calls, []);
});

// --- "Shared with me" ---

class Node_ {
  attributes = new Map<string, string>();
  dataset: Record<string, string> = {};
  children: Node_[] = [];
  parent: Node_ | null = null;
  text = '';
  title = '';
  hidden = false;
  /** How many times nodes were put into this one (a kept row must not be moved for nothing). */
  moves = 0;
  constructor(readonly ownerDocument: Document_, readonly tagName: string) {}
  get parentElement() { return this.parent; }
  get nextElementSibling() { const list = this.parent?.children ?? []; return list[list.indexOf(this) + 1] ?? null; }
  get textContent(): string { return this.text + this.children.map((child) => child.textContent).join(''); }
  set textContent(value: string) { this.text = value; this.children = []; }
  setAttribute(name: string, value: string) {
    if (name.startsWith('data-')) this.dataset[name.slice(5)] = value;
    this.attributes.set(name, value);
  }
  getAttribute(name: string) { return this.attributes.get(name) ?? null; }
  append(...nodes: Node_[]) {
    for (const node of nodes) { node.remove(); node.parent = this; this.children.push(node); this.moves += 1; }
  }
  remove() {
    if (this.parent) this.parent.children = this.parent.children.filter((node) => node !== this);
    this.parent = null;
  }
  all(): Node_[] { return this.children.flatMap((child) => [child, ...child.all()]); }
  matches(selector: string) { return (this.attributes.get('class') ?? '').split(/\s+/).includes(selector.slice(1)); }
  querySelector(selector: string) { return this.all().find((node) => node.matches(selector)) ?? null; }
  querySelectorAll(selector: string) { return this.all().filter((node) => node.matches(selector)); }
}
class Document_ {
  createElement(tag: string) { return new Node_(this, tag); }
  createTextNode(text: string) { const node = new Node_(this, '#text'); node.text = text; return node; }
}
const KEY_A = '00000000-0000-4000-8000-00000000a001.00000000-0000-4000-8000-00000000a002';
const KEY_B = '00000000-0000-4000-8000-00000000b001.00000000-0000-4000-8000-00000000b002';
const rows = (list: Node_) => list.children.map((row) => ({
  key: row.dataset.shared,
  title: row.querySelector('.cv-lib-app-title')?.textContent,
  status: row.querySelector('.cv-lib-on')?.textContent,
  href: row.querySelector('.cv-lib-all')?.getAttribute('href'),
  target: row.querySelector('.cv-lib-all')?.getAttribute('target'),
  rel: row.querySelector('.cv-lib-all')?.getAttribute('rel'),
  search: row.dataset.search,
}));

test('"Shared with me" lists each shared app once, view only, opening at its own address in a new tab (APP-243)', () => {
  const list = new Document_().createElement('ul');
  renderSharedWithMe(list as unknown as HTMLElement, [{ id: KEY_A, title: 'Dining tracker' }, { id: KEY_B, title: 'Team <b>Budget</b>' }]);
  assert.deepEqual(rows(list), [
    { key: KEY_A, title: 'Dining tracker', status: 'On canvas · View only', href: `/s/${KEY_A}`, target: '_blank', rel: 'noopener', search: 'dining tracker shared with me' },
    { key: KEY_B, title: 'Team <b>Budget</b>', status: 'On canvas · View only', href: `/s/${KEY_B}`, target: '_blank', rel: 'noopener', search: 'team <b>budget</b> shared with me' },
  ]);
  // A title is text: it made no element.
  assert.equal(list.all().some((node) => node.tagName === 'b'), false);
  // Rows are whole-app rows of the Library (its search, count and styles apply) with no placement control.
  for (const row of list.children) {
    assert.equal(row.getAttribute('class'), 'cv-lib-app cv-lib-shared has-on');
    assert.equal(row.all().some((node) => node.tagName === 'button'), false);
  }
});

test('"Shared with me" follows the inventory: a renamed app is retitled in place, a removed one leaves, order is kept, other rows are untouched (APP-243)', () => {
  const document_ = new Document_();
  const list = document_.createElement('ul');
  const mine = document_.createElement('li');
  mine.setAttribute('class', 'cv-lib-app');
  list.append(mine);
  renderSharedWithMe(list as unknown as HTMLElement, [{ id: KEY_A, title: 'Dining tracker' }, { id: KEY_B, title: 'Budget' }]);
  const [, first, second] = list.children;
  renderSharedWithMe(list as unknown as HTMLElement, [{ id: KEY_B, title: 'Budget 2027' }, { id: KEY_A, title: 'Dining tracker' }]);
  assert.deepEqual(list.children, [mine, second, first], 'the same row nodes, in the new order');
  assert.equal(second!.querySelector('.cv-lib-app-title')?.textContent, 'Budget 2027');
  assert.equal(second!.dataset.search, 'budget 2027 shared with me');
  renderSharedWithMe(list as unknown as HTMLElement, [{ id: KEY_A, title: 'Dining tracker' }]);
  assert.deepEqual(list.children, [mine, first]);
  // The canvas polls: the same inventory again moves no row (a focused "Open" keeps its focus).
  const moves = list.moves;
  renderSharedWithMe(list as unknown as HTMLElement, [{ id: KEY_A, title: 'Dining tracker' }]);
  assert.equal(list.moves, moves);
  renderSharedWithMe(list as unknown as HTMLElement, [{ id: KEY_A, title: 'Dining tracker' }, { id: KEY_A, title: 'Dining tracker' }]);
  assert.deepEqual(list.children, [mine, first], 'a repeated id is one row');
  renderSharedWithMe(list as unknown as HTMLElement, [{ id: 'not-a-share-key', title: 'Forged' }]);
  assert.deepEqual(list.children, [mine], 'an id that is not a share key lists nothing');
});

test('the "Shared with me" category is made with the first shared app, stays last in Apps, counts its apps and hides when none is listed (APP-243)', () => {
  const document_ = new Document_();
  const group = document_.createElement('div');
  const mine = document_.createElement('section');
  mine.setAttribute('class', 'cv-lib-cat');
  group.append(mine);
  assert.equal(syncSharedCategory(group as unknown as HTMLElement, []), null, 'no empty category for a member nothing was shared with');
  assert.deepEqual(group.children, [mine]);
  const section = syncSharedCategory(group as unknown as HTMLElement, [{ id: KEY_A, title: 'Dining tracker' }]) as unknown as Node_;
  assert.deepEqual(group.children, [mine, section]);
  assert.equal(section.getAttribute('class'), 'cv-lib-cat cv-lib-cat-shared');
  assert.equal(section.dataset.category, 'shared');
  assert.equal(section.getAttribute('aria-label'), 'Shared with me');
  assert.equal(section.querySelector('.cv-lib-cat-title')?.textContent, 'Shared with me1 app');
  assert.equal(section.hidden, false);
  // A category made later (a new work adopted under "My apps") goes before it again.
  const later = document_.createElement('section');
  later.setAttribute('class', 'cv-lib-cat');
  group.append(later);
  const moves = group.moves;
  assert.equal(syncSharedCategory(group as unknown as HTMLElement, [{ id: KEY_A, title: 'Dining tracker' }, { id: KEY_B, title: 'Budget' }]), section);
  assert.deepEqual(group.children, [mine, later, section]);
  assert.equal(section.querySelector('.cv-lib-count')?.textContent, '2 apps');
  // Already last: not moved again.
  syncSharedCategory(group as unknown as HTMLElement, [{ id: KEY_A, title: 'Dining tracker' }, { id: KEY_B, title: 'Budget' }]);
  assert.equal(group.moves, moves + 1);
  // The inventory could not be verified, or the last app was removed: the category hides and names nothing.
  syncSharedCategory(group as unknown as HTMLElement, []);
  assert.equal(section.hidden, true);
  assert.equal(section.querySelectorAll('.cv-lib-shared').length, 0);
  assert.equal(section.querySelector('.cv-lib-count')?.textContent, '0 apps');
  syncSharedCategory(group as unknown as HTMLElement, [{ id: KEY_B, title: 'Budget' }]);
  assert.equal(section.hidden, false);
});

test('the shared inventory changes only when the list does, and an unverified read lists nothing (APP-243)', () => {
  setSharedInventory(null);
  assert.equal(setSharedInventory([{ id: KEY_A, title: 'Dining tracker' }]), true);
  assert.equal(setSharedInventory([{ id: KEY_A, title: 'Dining tracker' }]), false, 'the canvas polls: the same answer redraws nothing');
  assert.equal(setSharedInventory([{ id: KEY_A, title: 'Dining' }]), true, 'a rename is a change');
  assert.equal(setSharedInventory([{ id: KEY_A, title: 'Dining' }, { id: 'forged', title: 'X' }]), false, 'an id that is not a share key is dropped');
  assert.deepEqual(sharedInventory(), [{ id: KEY_A, title: 'Dining' }]);
  assert.equal(setSharedInventory(null), true, 'the inventory could not be verified');
  assert.deepEqual(sharedInventory(), [], 'no name is shown from an old answer');
  assert.equal(setSharedInventory(null), false);
});
