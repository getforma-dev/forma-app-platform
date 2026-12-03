import assert from 'node:assert/strict';
import { test } from 'node:test';
import { countdownText, matchingBatch, recordComponentsFor, remainingSeconds, tickCountdowns } from '../src/record-components/controller.ts';

const component = { id: 'total', state: 'ready', filters: [], rows: [], columns: [], groups: [], has_receipt: true, message: 'All records' };
test('a dashboard replacement requires the current filter generation and the whole exact component set', () => {
  const ids = new Set(['total', 'trend']);
  const batch = { filter_epoch: 3, components: [component, { ...component, id: 'trend' }] };
  assert.equal(matchingBatch(batch, 3, ids), true);
  assert.equal(matchingBatch(batch, 4, ids), false, 'late older filter result');
  assert.equal(matchingBatch({ ...batch, components: [component] }, 3, ids), false, 'never replace only some linked metrics');
  assert.equal(matchingBatch({ ...batch, components: [component, component] }, 3, ids), false);
  assert.equal(matchingBatch({ ...batch, components: [component, { ...component, id: 'foreign' }] }, 3, ids), false);
});

// ADR-020 C1 (APP-204): the countdown counts from the server's instant plus the
// monotonic time since the response, never from the browser's wall clock.
test('the countdown text is m:ss, h:mm:ss from an hour, and Closed at zero', () => {
  assert.equal(countdownText(25), '0:25');
  assert.equal(countdownText(600), '10:00');
  assert.equal(countdownText(3599), '59:59');
  assert.equal(countdownText(3600), '1:00:00');
  assert.equal(countdownText(0), 'Closed');
  assert.equal(countdownText(-3), 'Closed');
});
test('remaining time is the target minus the server instant and the elapsed monotonic time', () => {
  assert.equal(remainingSeconds('2026-11-29T15:05:30Z', '2026-11-29T15:05:05Z', 0), 25);
  assert.equal(remainingSeconds('2026-11-29T15:05:30Z', '2026-11-29T15:05:05Z', 10_400), 15, 'a partial second still shows');
  assert.equal(remainingSeconds('2026-11-29T15:05:30Z', '2026-11-29T15:05:05Z', 25_000), 0);
  assert.equal(remainingSeconds('2027-01-01T00:00:20Z', '2026-12-31T23:59:50Z', 0), 30, 'across a year');
  assert.equal(remainingSeconds('', '2026-11-29T15:05:05Z', 0), null);
  assert.equal(remainingSeconds('2026-11-29T15:05:30Z', 'not a time', 0), null);
  assert.equal(remainingSeconds('2026-11-29T15:05:30Z', '2026-11-29T15:05:05Z', -1), null);
});
test('a browser clock an hour off changes nothing', () => {
  const realNow = Date.now;
  try {
    const before = remainingSeconds('2026-11-29T15:05:30Z', '2026-11-29T15:05:05Z', 2_000);
    Date.now = () => realNow() + 3_600_000;
    assert.equal(remainingSeconds('2026-11-29T15:05:30Z', '2026-11-29T15:05:05Z', 2_000), before);
    // The ticker reads only the timer's data and the monotonic clock it is given.
    const timer = { dataset: { countdown: 'open', countdownTarget: '2026-11-29T15:05:30Z', serverTime: '2026-11-29T15:05:05Z' } as Record<string, string>, textContent: '0:25' };
    const seen = new WeakMap<object, number>();
    tickCountdowns([timer], seen, 1_000);
    assert.equal(timer.textContent, '0:25', 'first sight anchors at the given instant');
    tickCountdowns([timer], seen, 6_500);
    assert.equal(timer.textContent, '0:20');
    tickCountdowns([timer], seen, 40_000);
    assert.equal(timer.textContent, 'Closed');
    const closed = { dataset: { countdown: 'closed', countdownTarget: '2026-11-29T15:05:30Z', serverTime: '2026-11-29T15:05:05Z' } as Record<string, string>, textContent: 'Closed' };
    tickCountdowns([closed], seen, 2_000);
    assert.equal(closed.textContent, 'Closed', 'a closed countdown never restarts');
  } finally {
    Date.now = realNow;
  }
});

// APP-159 box 6 (2026-12-03 review fix): a late result for another work, for a
// work that was closed, or for an account whose access was lost is discarded.
// A small element tree stands in for the page; the real controller and the
// real renderer run on it. The held `fetch` ignores the abort signal on
// purpose: the answer is one that had already left the server, so only the
// controller's own fence can stop it.
const dataKey = (name: string) => name.slice(5).replace(/-([a-z])/g, (_, c: string) => c.toUpperCase());
class El {
  children: El[] = []; parentElement: El | null = null; dataset: Record<string, string> = {}; attributes: Record<string, string> = {};
  textContent = ''; className = ''; disabled = false; title = '';
  constructor(readonly ownerDocument: Doc, readonly tag: string) {}
  append(...nodes: El[]) { for (const node of nodes) { node.remove(); this.children.push(node); node.parentElement = this; } }
  remove() { const parent = this.parentElement; if (parent) parent.children = parent.children.filter(node => node !== this); this.parentElement = null; }
  replaceWith(next: El) { const parent = this.parentElement; if (!parent) return; const at = parent.children.indexOf(this); next.remove(); parent.children.splice(at, 1, next); next.parentElement = parent; this.parentElement = null; }
  setAttribute(name: string, value: string) { if (name.startsWith('data-')) this.dataset[dataKey(name)] = value; else this.attributes[name] = value; }
  removeAttribute(name: string) { if (name.startsWith('data-')) delete this.dataset[dataKey(name)]; else delete this.attributes[name]; }
  hasAttribute(name: string) { return name.startsWith('data-') ? dataKey(name) in this.dataset : name in this.attributes; }
  matches(selector: string): boolean {
    return selector.split(',').some(one => {
      const tag = one.trim().match(/^[a-z0-9]+/)?.[0];
      return (!tag || tag === this.tag) && [...one.matchAll(/\[([^\]=]+)\]/g)].every(([, name]) => this.hasAttribute(name!));
    });
  }
  querySelectorAll(selector: string): El[] { const out: El[] = []; const walk = (parent: El) => { for (const child of parent.children) { if (child.matches(selector)) out.push(child); walk(child); } }; walk(this); return out; }
  closest(selector: string): El | null { return this.matches(selector) ? this : this.parentElement?.closest(selector) ?? null; }
  contains(node: El): boolean { return node === this || this.children.some(child => child.contains(node)); }
  addEventListener() {}
  dispatchEvent() { return true; }
  get text(): string { return this.textContent + this.children.map(child => child.text).join(' '); }
}
class Doc { activeElement: El | null = null; body = new El(this, 'body'); createElement(tag: string) { return new El(this, tag); } }
/** One record view titled `total`, as the native page delivers it, showing `value`. */
function view(doc: Doc, value: string): El {
  const section = doc.createElement('section'); section.dataset.recordComponent = 'total'; section.dataset.state = 'ready';
  const heading = doc.createElement('h2'); heading.textContent = 'Total';
  const metric = doc.createElement('p'); metric.textContent = value;
  section.append(heading, metric); return section;
}
function scope(doc: Doc, work: string, value: string): El {
  const card = doc.createElement('article'); card.dataset.app = 'app'; card.dataset.work = work; card.append(view(doc, value)); doc.body.append(card); return card;
}
const wire = (value: string) => ({ filter_epoch: 0, components: [{ ...component, title: 'Total', message: value, has_receipt: false }] });
type Held = { url: string; answer(batch: unknown): Promise<void> };
/** Replaces `fetch` with one that answers only when the test says so. */
async function withHeldFetch(run: (held: Held[]) => Promise<void>) {
  const real = globalThis.fetch, held: Held[] = [];
  globalThis.fetch = ((url: unknown) => new Promise(resolve => held.push({ url: String(url), answer: async batch => {
    resolve({ ok: true, status: 200, json: async () => batch } as unknown as Response);
    for (let turn = 0; turn < 5; turn++) await new Promise(next => setImmediate(next));
  } }))) as typeof fetch;
  try { await run(held); } finally { globalThis.fetch = real; }
}

test('a result for one work never replaces another work\'s views, and a closed work\'s late result is dropped', () => withHeldFetch(async held => {
  const doc = new Doc(), first = scope(doc, 'work-a', 'A old'), second = scope(doc, 'work-b', 'B old'), untouched = second.children[0]!;
  // The canvas gives every work its own controller on the one page body (canvas/board.ts).
  const a = recordComponentsFor(doc.body as unknown as HTMLElement, { app: 'app', work: 'work-a' });
  const b = recordComponentsFor(doc.body as unknown as HTMLElement, { app: 'app', work: 'work-b' });
  try {
    void a.refresh();
    assert.equal(held.length, 1);
    assert.equal(held[0]!.url, '/v1/work/app/work-a/record-components');
    assert.equal(second.children[0], untouched, 'work A\'s read does not mask work B');
    assert.equal(untouched.dataset.state, 'ready');
    await held[0]!.answer(wire('A new'));
    assert.ok(first.text.includes('A new'), 'the control: a current result does arrive');
    assert.ok(!first.text.includes('A old'));
    assert.equal(second.children[0], untouched, 'work A\'s result does not replace work B\'s view of the same id');
    assert.ok(second.text.includes('B old') && !second.text.includes('A new'));

    void b.refresh();
    assert.equal(held[1]!.url, '/v1/work/app/work-b/record-components');
    b.dispose(); // the work leaves the canvas (canvas/board.ts) or its page closes (work/document.ts)
    await held[1]!.answer(wire('B late'));
    assert.ok(!doc.body.text.includes('B late'), 'a closed work\'s late result is discarded');
    assert.ok(first.text.includes('A new'), 'and the other work keeps its own current result');
  } finally { a.dispose(); b.dispose(); }
}));

test('a late result is dropped once the account\'s access is lost, and no old value stays on screen', () => withHeldFetch(async held => {
  const doc = new Doc(); doc.body.append(view(doc, '45.00 old'));
  // A guest's shared page: the authority monitor calls invalidate() when the
  // signed-in account can no longer open the share (shared/document.ts).
  const shared = recordComponentsFor(doc.body as unknown as HTMLElement, { share: 'share-1' });
  try {
    void shared.refresh();
    assert.equal(held[0]!.url, '/v1/shared/share-1/record-components');
    shared.invalidate();
    await held[0]!.answer(wire('99.00 late'));
    assert.ok(!doc.body.text.includes('99.00 late'), 'the late result for the former account is discarded');
    assert.ok(!doc.body.text.includes('45.00 old'), 'the old value was already masked');
    assert.ok(doc.body.text.includes('This app is not available.'));
    // Nothing reads again until the page is authorized afresh.
    void shared.refresh();
    assert.equal(held.length, 1);
  } finally { shared.dispose(); }
}));
