import { test } from 'node:test';
import assert from 'node:assert/strict';
import { INVENTORY_LEASE_MS, startConnectedApps } from '../src/shared/canvas-controller';

class Element extends EventTarget {
  dataset: Record<string, string> = {}; attributes: Record<string, string> = {}; children: Element[] = [];
  textContent = ''; parent: Element | null = null;
  constructor(readonly tag: string) { super(); }
  setAttribute(key: string, value: string) { this.attributes[key] = value; }
  append(...values: (Element | string)[]) { for (const value of values) if (typeof value === 'string') this.textContent += value; else { value.parent = this; this.children.push(value); } }
  remove() { if (this.parent) this.parent.children = this.parent.children.filter(node => node !== this); }
  replaceChildren() { this.children = []; this.textContent = ''; }
  querySelector(selector: string): Element | null {
    const matches = (node: Element) => selector.startsWith('[') ? Object.hasOwn(node.attributes, selector.slice(1, -1)) : selector.startsWith('.') ? node.attributes.class === selector.slice(1) : node.tag === selector;
    for (const node of this.children) { if (matches(node)) return node; const child = node.querySelector(selector); if (child) return child; } return null;
  }
}

test('inventory outage masks the original connected item and recovery keeps its geometry', async () => {
  const saved = new Map<string, PropertyDescriptor | undefined>();
  const replace = (name: string, value: unknown) => { saved.set(name, Object.getOwnPropertyDescriptor(globalThis, name)); Object.defineProperty(globalThis, name, { configurable: true, writable: true, value }); };
  const key = '00000000-0000-4000-8000-000000000001.00000000-0000-4000-8000-000000000002';
  const document_ = Object.assign(new EventTarget(), { visibilityState: 'visible', createElement: (tag: string) => new Element(tag) });
  const window_ = Object.assign(new EventTarget(), { setTimeout: () => 1, clearTimeout: () => {}, setInterval: () => 1, clearInterval: () => {} });
  const card = new Element('article'); card.dataset.connectedApp = key;
  const title = new Element('h2'); title.textContent = 'Original app'; card.append(title);
  const owner = new Element('p'); owner.attributes.class = 'connected-owner'; owner.textContent = 'Owner'; card.append(owner);
  const parts = new Element('div'); parts.attributes['data-shared-parts'] = ''; card.append(parts);
  const item = new Element('section'); item.dataset.x = '173'; item.dataset.y = '289'; item.append(card);
  let mounts = 0; let removes = 0; let healthy = false; const statuses: string[] = [];
  // APP-243: what the Library's "Shared with me" group is drawn from.
  const inventories: (readonly { id: string; title: string }[] | null)[] = [];
  const settle = async () => { for (let n = 0; n < 30; n += 1) await Promise.resolve(); };
  replace('window', window_); replace('navigator', { onLine: true });
  replace('fetch', (url: string) => {
    if (url.endsWith('/authority')) return new Promise(() => {});
    assert.equal(url, '/v1/shared');
    return Promise.resolve(new Response(JSON.stringify(healthy ? { apps: [{ id: key, href: `/s/${key}`, title: 'Original app', owner_label: 'Owner', can_add_to_canvas: true }] } : {}), { status: healthy ? 200 : 503, headers: { 'content-type': 'application/json' } }));
  });
  try {
    startConnectedApps({ document: document_ as unknown as Document, mount() { mounts += 1; return item as unknown as HTMLElement; }, remove() { removes += 1; }, status(message) { statuses.push(message); }, inventory(entries) { inventories.push(entries); } }, [card as unknown as HTMLElement]);
    await settle();
    assert.deepEqual(inventories, [null], 'an inventory that cannot be verified names nothing');
    assert.equal(mounts, 1); assert.equal(removes, 0); assert.equal(card.querySelector('[data-shared-parts]'), null);
    assert.equal(title.textContent, 'Private app');
    assert.match(card.querySelector('[data-connected-loading]')?.textContent ?? '', /could not be verified/);
    healthy = true; document_.dispatchEvent(new Event('forma:connected-refresh')); await settle();
    assert.equal(mounts, 1); assert.equal(removes, 0);
    assert.deepEqual([item.dataset.x, item.dataset.y], ['173', '289']);
    assert.ok(statuses.some(message => message.startsWith('1 connected app')));
    assert.deepEqual(inventories.at(-1)?.map(entry => [entry.id, entry.title]), [[key, 'Original app']], 'the verified inventory reaches the Library');
  } finally { for (const [name, descriptor] of saved) { if (descriptor) Object.defineProperty(globalThis, name, descriptor); else Reflect.deleteProperty(globalThis, name); } }
});

// --- APP-243 review: what the Library's "Shared with me" group may list ---

const KEY = '00000000-0000-4000-8000-000000000001.00000000-0000-4000-8000-000000000002';
const listing = () => new Response(JSON.stringify({ apps: [{ id: KEY, href: `/s/${KEY}`, title: 'Original app', owner_label: 'Owner', can_add_to_canvas: true }] }), { status: 200, headers: { 'content-type': 'application/json' } });
type Timer = { run: () => void; ms: number; cleared: boolean };
/**
 * The connected-apps controller on spies: a clock the test moves, the timers
 * it set, and an inventory read the test answers (`shared`) or leaves hanging.
 */
async function stage(run: (stage: {
  document: EventTarget & { visibilityState: string }; window: EventTarget; navigator: { onLine: boolean };
  clock: { now: number }; timers: Timer[]; lease(): Timer[];
  shared: { answer: () => Promise<Response> }; authority: { answer: () => Promise<Response> };
  listed(): string[] | null; inventories: (readonly { id: string }[] | null)[];
  mounts(): number; removes(): number; statuses: string[]; button: { dataset: Record<string, string>; disabled: boolean };
  settle(): Promise<void>; refresh(): Promise<void>;
}) => Promise<void>, authorityAnswer: () => Promise<Response> = () => new Promise<Response>(() => {})): Promise<void> {
  const saved = new Map<string, PropertyDescriptor | undefined>();
  const replace = (name: string, value: unknown) => { saved.set(name, Object.getOwnPropertyDescriptor(globalThis, name)); Object.defineProperty(globalThis, name, { configurable: true, writable: true, value }); };
  const button = { dataset: { connectedRemove: KEY }, disabled: false };
  // A click's target here is the document itself: it answers `closest` with the card's "Remove from canvas".
  const document_ = Object.assign(new EventTarget(), { visibilityState: 'visible', createElement: (tag: string) => new Element(tag), closest: () => button });
  const timers: Timer[] = [];
  const window_ = Object.assign(new EventTarget(), {
    setTimeout: (run: () => void, ms: number) => { const timer = { run, ms, cleared: false }; timers.push(timer); return timer; },
    clearTimeout: (timer?: Timer) => { if (timer) timer.cleared = true; },
    setInterval: () => 1, clearInterval: () => {},
  });
  const navigator_ = { onLine: true };
  const clock = { now: 1000 };
  const shared = { answer: () => Promise.resolve(listing()) };
  const authority = { answer: authorityAnswer };
  const inventories: (readonly { id: string }[] | null)[] = [];
  const statuses: string[] = [];
  let mounts = 0; let removes = 0;
  const settle = async () => { for (let n = 0; n < 40; n += 1) await Promise.resolve(); };
  replace('window', window_); replace('navigator', navigator_); replace('performance', { now: () => clock.now });
  replace('fetch', (url: string, init?: { method?: string }) => {
    if (url.endsWith('/authority')) return authority.answer();
    if (init?.method === 'DELETE') return Promise.resolve(new Response(null, { status: 204 }));
    assert.equal(url, '/v1/shared');
    return shared.answer();
  });
  try {
    startConnectedApps({ document: document_ as unknown as Document,
      mount() { mounts += 1; return new Element('section') as unknown as HTMLElement; }, remove() { removes += 1; },
      status(message) { statuses.push(message); }, inventory(entries) { inventories.push(entries); } });
    await settle();
    assert.equal(statuses.includes('A connected app could not be placed. Refresh to try again.'), false, 'the card was placed');
    await run({ document: document_, window: window_, navigator: navigator_, clock, timers, shared, authority, inventories, statuses, button, settle,
      lease: () => timers.filter(timer => !timer.cleared && timer.ms > 0 && timer.ms <= INVENTORY_LEASE_MS && timer.run.toString().includes('verified')),
      listed: () => inventories.at(-1)?.map(entry => entry.id) ?? null,
      mounts: () => mounts, removes: () => removes,
      refresh: async () => { document_.dispatchEvent(new Event('forma:connected-refresh')); await settle(); } });
  } finally { for (const [name, descriptor] of saved) { if (descriptor) Object.defineProperty(globalThis, name, descriptor); else Reflect.deleteProperty(globalThis, name); } }
}

test('offline, a hidden page and a page put away list no shared app until the inventory is verified again (APP-243 review)', async () => {
  await stage(async s => {
    assert.deepEqual(s.listed(), [KEY]);
    // Offline: the event clears the rows at once, with no poll in between.
    s.navigator.onLine = false; s.window.dispatchEvent(new Event('offline'));
    assert.equal(s.listed(), null, 'offline names nothing');
    await s.refresh();
    assert.equal(s.listed(), null, 'and stays so while offline');
    assert.ok(s.statuses.at(-1)?.startsWith('You are offline'));
    s.navigator.onLine = true; s.window.dispatchEvent(new Event('online')); await s.settle();
    assert.deepEqual(s.listed(), [KEY], 'verified again');
    // Offline with no event seen (the poll finds it): the rows go on that poll.
    s.navigator.onLine = false; await s.refresh();
    assert.equal(s.listed(), null);
    s.navigator.onLine = true; await s.refresh();
    assert.deepEqual(s.listed(), [KEY]);
    // A hidden page checks nothing, so it names nothing.
    s.document.visibilityState = 'hidden'; s.document.dispatchEvent(new Event('visibilitychange'));
    assert.equal(s.listed(), null, 'hidden names nothing');
    s.document.visibilityState = 'visible'; s.document.dispatchEvent(new Event('visibilitychange')); await s.settle();
    assert.deepEqual(s.listed(), [KEY]);
    // A page put away (it may come back from the back/forward cache with its old rows).
    s.window.dispatchEvent(new Event('pagehide'));
    assert.equal(s.listed(), null, 'a page put away names nothing');
    s.window.dispatchEvent(Object.assign(new Event('pageshow'), { persisted: true })); await s.settle();
    assert.deepEqual(s.listed(), [KEY]);
  });
});

test('a poll that hangs or answers late lists no shared app past the card\'s display bound (APP-243 review)', async () => {
  assert.ok(INVENTORY_LEASE_MS < 5000, "inside ADR-002's 5,000 ms bound");
  await stage(async s => {
    assert.deepEqual(s.listed(), [KEY]);
    assert.deepEqual(s.lease().map(timer => timer.ms), [INVENTORY_LEASE_MS], 'the rows are leased from the start of the request (t = 1000)');
    const [lease] = s.lease();
    // The next poll hangs.
    let answer: (response: Response) => void = () => {};
    s.shared.answer = () => new Promise<Response>(resolve => { answer = resolve; });
    s.clock.now = 4000; await s.refresh();
    assert.deepEqual(s.listed(), [KEY], 'still inside the first answer\'s lease');
    assert.equal(lease!.cleared, false, 'a poll that has not answered does not extend it');
    s.clock.now = 1000 + INVENTORY_LEASE_MS; lease!.run();
    assert.equal(s.listed(), null, 'no verified answer within the bound: nothing is listed');
    assert.deepEqual(s.lease(), []);
    // The hung poll answers 5 s after it started: too old to name anything.
    s.clock.now = 9000; answer(listing()); await s.settle();
    assert.equal(s.listed(), null, 'a late answer does not bring the names back');
    assert.deepEqual(s.lease(), []);
    // A slow answer inside the bound lists for what is left of its lease, not a fresh 4.9 s.
    s.clock.now = 20000; await s.refresh();
    s.clock.now = 23000; answer(listing()); await s.settle();
    assert.deepEqual(s.listed(), [KEY]);
    assert.deepEqual(s.lease().map(timer => timer.ms), [INVENTORY_LEASE_MS - 3000]);
    // A failed read clears at once and leaves no lease behind.
    s.shared.answer = () => Promise.resolve(new Response('{}', { status: 503, headers: { 'content-type': 'application/json' } }));
    s.clock.now = 24000; await s.refresh();
    assert.equal(s.listed(), null);
    assert.deepEqual(s.lease(), []);
  });
});

test('a shared app is listed only while its card is on the canvas (APP-243 review)', async () => {
  await stage(async s => {
    assert.deepEqual(s.listed(), [KEY]); assert.equal(s.mounts(), 1);
    // "Remove from canvas": the row goes with the press, not with the next poll.
    const before = s.inventories.length;
    s.document.dispatchEvent(new Event('click'));
    assert.deepEqual(s.inventories.slice(before), [[]], 'not listed while it is being removed');
    assert.equal(s.button.disabled, true);
    // The inventory still names it until the server has dropped it; the card is gone, so no row.
    await s.settle();
    assert.equal(s.removes(), 1);
    assert.ok(s.statuses.includes('App removed from your canvas. Your invitation is unchanged.'));
  });
  // The share's own check says it may no longer be on the canvas, before the inventory drops it.
  await stage(async s => {
    assert.equal(s.mounts(), 1); assert.equal(s.removes(), 1, 'the card was taken off');
    assert.deepEqual(s.inventories.map(list => list?.map(entry => entry.id) ?? null), [[KEY], []],
      'listed while its card was up, then not: the inventory is verified, but no card is on the canvas');
    assert.equal(s.statuses.includes('A connected app could not be placed. Refresh to try again.'), false);
  }, () => Promise.resolve(new Response(JSON.stringify({ available: true, version: 1, can_add_to_canvas: false }), { status: 200, headers: { 'content-type': 'application/json' } })));
});
