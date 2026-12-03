// APP-025: the linked views of one saved work refresh at one filter epoch.
// Selecting a destination starts the next epoch and every view answers for
// it with its scope, units and denominator shown; a late answer from an
// earlier epoch, another work or another organization never shows a
// number; clearing the destination brings back the full-scope totals.
import assert from 'node:assert/strict';
import { test } from 'node:test';

const ORG = '00000000-0000-4000-8000-0000000025a0';
const OTHER_ORG = '00000000-0000-4000-8000-0000000025a9';
const APP = '00000000-0000-4000-8000-0000000025a1';
const DESTINATION = '198.51.100.7';
let works = 0;
/** A fresh work id per test: the epochs live in the module, per work. */
const freshWork = () => `00000000-0000-4000-8000-0000000025${(0xb0 + works++).toString(16)}`;

// --- A small fake DOM: enough for `el()`, `renderReleased` and `renderNoValue` ---
class FakeNode {
  dataset: Record<string, string> = {};
  attributes = new Map<string, string>();
  children: FakeNode[] = [];
  classes = new Set<string>();
  text = '';
  classList = {
    add: (...names: string[]) => names.forEach((name) => this.classes.add(name)),
    remove: (...names: string[]) => names.forEach((name) => this.classes.delete(name)),
    contains: (name: string) => this.classes.has(name),
  };
  constructor(readonly ownerDocument: FakeDocument, readonly tagName = 'div') {}
  get textContent(): string { return this.text + this.children.map((child) => child.textContent).join(''); }
  set textContent(value: string) { this.text = value; this.children = []; }
  setAttribute(name: string, value: string) {
    if (name.startsWith('data-')) this.dataset[camel(name)] = value;
    else if (name === 'class') value.split(/\s+/).filter(Boolean).forEach((c) => this.classes.add(c));
    this.attributes.set(name, value);
  }
  getAttribute(name: string) { return name.startsWith('data-') ? this.dataset[camel(name)] ?? null : this.attributes.get(name) ?? null; }
  append(...nodes: (FakeNode | string)[]) {
    for (const node of nodes) this.children.push(typeof node === 'string' ? this.ownerDocument.createTextNode(node) : node);
  }
  replaceChildren(...nodes: FakeNode[]) { this.children = []; this.append(...nodes); }
  all(): FakeNode[] { return [this, ...this.children.flatMap((child) => child.all())]; }
  matches(selector: string): boolean {
    const attribute = selector.match(/^\[([\w-]+)(?:="([^"]*)")?\]$/);
    if (attribute) {
      const value = this.getAttribute(attribute[1]!);
      return value !== null && (attribute[2] === undefined || value === attribute[2]);
    }
    if (selector.startsWith('.')) return this.classes.has(selector.slice(1));
    return this.tagName === selector;
  }
  querySelector(selector: string): FakeNode | null { return this.all().slice(1).find((node) => node.matches(selector)) ?? null; }
  querySelectorAll(selector: string): FakeNode[] { return this.all().slice(1).filter((node) => node.matches(selector)); }
}
function camel(name: string): string { return name.slice(5).replace(/-([a-z])/g, (_m, c: string) => c.toUpperCase()); }
class FakeDocument {
  body = new FakeNode(this, 'body');
  createElement(tag: string) { return new FakeNode(this, tag); }
  createElementNS(_ns: string, tag: string) { return new FakeNode(this, tag); }
  createTextNode(text: string) { const node = new FakeNode(this, '#text'); node.text = text; return node; }
}

const document_ = new FakeDocument();
function viewCard(work: string, view: string, kind = 'summary'): FakeNode {
  const card = document_.createElement('article');
  card.setAttribute('class', 'cv-card cv-view');
  card.setAttribute('data-view', view);
  card.setAttribute('data-kind', kind);
  card.setAttribute('data-query', `/v1/work/${APP}/${work}/queries/${view}`);
  const badge = document_.createElement('span'); badge.setAttribute('class', 'badge');
  const body = document_.createElement('div'); body.setAttribute('data-body', '');
  card.append(badge, body);
  return card;
}

type Sent = { url: string; parameters: Record<string, unknown> };
type Held = { url: string; parameters: Record<string, unknown>; answer(body: unknown, status?: number): void };
/** A query route whose every answer the test releases by hand, in any order. */
function heldRoute() {
  const held: Held[] = [];
  const sent: Sent[] = [];
  const request = ((url: string, init: { body?: string } = {}) => new Promise((resolve) => {
    const parameters = (JSON.parse(init.body ?? '{}') as { parameters: Record<string, unknown> }).parameters;
    sent.push({ url, parameters });
    held.push({ url, parameters, answer: (body, status = 200) => resolve({ ok: status < 300, status, headers: { get: () => null }, json: async () => body }) });
  })) as never;
  const take = (view: string, epoch: number) => {
    const index = held.findIndex((h) => h.url.endsWith(`/queries/${view}`) && h.parameters.filter_epoch === epoch);
    assert.ok(index >= 0, `a request for ${view} at epoch ${epoch} is in flight`);
    return held.splice(index, 1)[0]!;
  };
  return { request, sent, held, take };
}
const settle = async () => { for (let i = 0; i < 20; i += 1) await new Promise((resolve) => setImmediate(resolve)); };

/** The query route's answer for `view` of `work` (`query::routes`), as the server words its scope. */
function answer(work: string, view: string, epoch: number, value: string, options: { destination?: string; organization?: string; column?: string; rows?: unknown[][]; filterable?: boolean } = {}) {
  const parameters = options.destination ? [{ field_id: 'destination', value: { type: 'text', value: options.destination } }] : [];
  const column = options.column ?? 'total_bytes';
  return {
    view_id: view,
    columns: [column],
    column_types: { [column]: { type: column === 'destination' ? 'text' : 'integer' } },
    rows: options.rows ?? [[value]],
    truncated_page: false,
    receipt: {
      digest: `sha256:${'d'.repeat(64)}`, result_digest: `sha256:${'e'.repeat(64)}`, kind: 'query_receipt',
      organization_id: options.organization ?? ORG, app_id: APP, work_id: work, view_id: view,
      filter_epoch: epoch, parameters, partial: false, truncated_page: false, total_scope: 'full_authorized_filtered_input',
    },
    scope: {
      filter_epoch: epoch, destination: options.destination ?? null, filterable: options.filterable ?? true, window: null, units: { total_bytes: 'byte' }, denominator: null,
      scope_text: `Scope: all time in the source · ${options.destination ? `destination ${options.destination}` : 'all destinations'}`,
      units_text: 'Units: total bytes in bytes',
      denominator_text: 'Denominator: none; totals cover every matching row in this scope',
    },
  };
}
const line = (card: FakeNode, which: string) => card.querySelector(`[data-scope-line="${which}"]`)?.textContent ?? null;

test('a work keeps its filter epoch for the same filter and starts the next on every change', async () => {
  const { epochFor, currentEpoch } = await import('../src/canvas/linked.ts');
  const work = freshWork();
  assert.equal(currentEpoch(work), 0);
  assert.equal(epochFor(work, {}), 0, 'the first filter is the epoch the server-rendered views ran at');
  assert.equal(epochFor(work, {}), 0, 'a live re-run of the same filter keeps the epoch');
  assert.equal(epochFor(work, { destination: DESTINATION }), 1, 'selecting a destination');
  assert.equal(epochFor(work, {}), 2, 'clearing it is another change, never a return to epoch 0');
  assert.equal(epochFor(work, { window: { start: '2026-10-22T10:00:00Z', end: '2026-10-22T10:10:00Z' } }), 3);
  assert.equal(epochFor(freshWork(), { destination: DESTINATION }), 0, 'each work has its own epoch');
});

test('a receipt for any other epoch, work, view, organization, destination or window does not belong to the run', async () => {
  const { mismatch } = await import('../src/canvas/linked.ts');
  const work = freshWork();
  const window = { start: '2026-10-22T10:00:00Z', end: '2026-10-22T10:10:00Z' };
  const link = { epoch: 2, app: APP, work, view: 'total', organization: () => ORG, destination: DESTINATION, window, current: () => true };
  const receipt = (patch: Record<string, unknown> = {}) => ({
    organization_id: ORG, app_id: APP, work_id: work, view_id: 'total', filter_epoch: 2,
    parameters: [
      { field_id: 'destination', value: { type: 'text', value: DESTINATION } },
      { field_id: 'window_end', value: { type: 'timestamp', value: window.end } },
      { field_id: 'window_start', value: { type: 'timestamp', value: window.start } },
    ],
    ...patch,
  });
  assert.equal(mismatch(link, receipt()), null);
  assert.equal(mismatch(link, receipt({ filter_epoch: 1 })), 'filter_epoch');
  assert.equal(mismatch(link, receipt({ work_id: freshWork() })), 'context');
  assert.equal(mismatch(link, receipt({ view_id: 'timeline' })), 'context');
  assert.equal(mismatch(link, receipt({ app_id: OTHER_ORG })), 'context');
  assert.equal(mismatch(link, receipt({ organization_id: OTHER_ORG })), 'organization');
  assert.equal(mismatch(link, receipt({ parameters: [] })), 'destination');
  assert.equal(mismatch(link, receipt({ parameters: receipt().parameters.slice(0, 2) })), 'window');
  assert.equal(mismatch({ ...link, organization: () => null }, receipt({ organization_id: OTHER_ORG })), null, 'no organization is pinned before a first answer');
  // A run sent with no window accepts only a receipt that ran with no window.
  const unwindowed = { ...link, window: null };
  assert.equal(mismatch(unwindowed, receipt({ parameters: receipt().parameters.slice(0, 1) })), null);
  assert.equal(mismatch(unwindowed, receipt()), 'window');
});

test('selecting a destination refreshes every linked view at one epoch with scope, units and denominator; a late earlier-epoch answer is dropped', async () => {
  const { runLinked } = await import('../src/canvas/queries.ts');
  const work = freshWork();
  const route = heldRoute();
  const [total, chart, hidden] = [viewCard(work, 'total'), viewCard(work, 'by_destination', 'chart'), viewCard(work, 'largest', 'table')];
  // Epoch 0: the full scope. The table's run is still in flight when the member selects a destination.
  const firstRuns = runLinked(APP, work, [hidden as never], {}, route.request);
  await settle();
  const late = route.take('largest', 0);
  // Epoch 1: the destination, for the two views on the board (the table is off the board and not re-run).
  const runs = runLinked(APP, work, [total as never, chart as never], { destination: DESTINATION }, route.request);
  await settle();
  route.take('total', 1).answer(answer(work, 'total', 1, '900000', { destination: DESTINATION }));
  await settle();
  route.take('by_destination', 1).answer(answer(work, 'by_destination', 1, '900000', { destination: DESTINATION }));
  await Promise.all(runs);
  for (const card of [total, chart]) {
    assert.equal(card.dataset.state, 'ready');
    assert.equal(card.dataset.filterEpoch, '1', 'every refreshed view answers from the same filter epoch');
    assert.equal(line(card, 'scope'), `Scope: all time in the source · destination ${DESTINATION}`);
    assert.equal(line(card, 'units'), 'Units: total bytes in bytes');
    assert.equal(line(card, 'denominator'), 'Denominator: none; totals cover every matching row in this scope');
    assert.ok(card.querySelector('[data-clear-destination]'), 'a selected destination can be cleared from any view');
  }
  assert.deepEqual(route.sent.map((s) => [s.url.split('/').pop(), s.parameters.filter_epoch, s.parameters.destination ?? null]),
    [['largest', 0, null], ['total', 1, DESTINATION], ['by_destination', 1, DESTINATION]]);
  // The epoch-0 answer for the table arrives after the switch: its full-scope total never appears.
  late.answer(answer(work, 'largest', 0, '1140000'));
  await Promise.all(firstRuns);
  assert.doesNotMatch(hidden.textContent, /1140000|1\.14|1,140,000/, 'no prior-epoch payload is shown');
  assert.notEqual(hidden.dataset.state, 'ready');
});

test('the same view run again for a new filter drops its own older answer, whichever arrives first', async () => {
  const { runLinked } = await import('../src/canvas/queries.ts');
  const work = freshWork();
  const route = heldRoute();
  const total = viewCard(work, 'total');
  const old = runLinked(APP, work, [total as never], {}, route.request);
  await settle();
  const current = runLinked(APP, work, [total as never], { destination: DESTINATION }, route.request);
  await settle();
  route.take('total', 1).answer(answer(work, 'total', 1, '900000', { destination: DESTINATION }));
  await Promise.all(current);
  route.take('total', 0).answer(answer(work, 'total', 0, '1140000'));
  await Promise.all(old);
  assert.equal(total.dataset.filterEpoch, '1');
  assert.match(total.textContent, /900/);
  assert.doesNotMatch(total.textContent, /1140000|1\.14/);
});

test('an answer for another work or another organization shows no number', async () => {
  const { runLinked } = await import('../src/canvas/queries.ts');
  const work = freshWork();
  const route = heldRoute();
  const total = viewCard(work, 'total');
  // The first accepted answer pins the work's organization.
  const first = runLinked(APP, work, [total as never], {}, route.request);
  await settle();
  route.take('total', 0).answer(answer(work, 'total', 0, '1140000'));
  await Promise.all(first);
  assert.equal(total.dataset.state, 'ready');
  // The session now answers for another organization: the late payload is refused, not shown.
  const switched = runLinked(APP, work, [total as never], { destination: DESTINATION }, route.request);
  await settle();
  route.take('total', 1).answer(answer(work, 'total', 1, '900000', { destination: DESTINATION, organization: OTHER_ORG }));
  await Promise.all(switched);
  assert.equal(total.dataset.state, 'denied');
  assert.match(total.textContent, /another organization/);
  assert.doesNotMatch(total.textContent, /900/);
  // An answer naming another saved work (a switched work) is refused the same way.
  const other = runLinked(APP, work, [total as never], {}, route.request);
  await settle();
  route.take('total', 2).answer(answer(freshWork(), 'total', 2, '1140000'));
  await Promise.all(other);
  assert.equal(total.dataset.state, 'failed');
  assert.match(total.textContent, /another filter or app/);
  assert.doesNotMatch(total.textContent, /1140000|1\.14/);
});

test('clearing the destination restores the exact full-scope total; empty, loading, failed and denied stay distinct', async () => {
  const { runLinked } = await import('../src/canvas/queries.ts');
  const work = freshWork();
  const route = heldRoute();
  const total = viewCard(work, 'total');
  const picked = runLinked(APP, work, [total as never], { destination: DESTINATION }, route.request);
  await settle();
  assert.equal(total.dataset.state, 'loading', 'a running view shows loading, never the old number');
  route.take('total', 0).answer(answer(work, 'total', 0, '900000', { destination: DESTINATION }));
  await Promise.all(picked);
  const cleared = runLinked(APP, work, [total as never], {}, route.request);
  await settle();
  route.take('total', 1).answer(answer(work, 'total', 1, '1140000'));
  await Promise.all(cleared);
  assert.equal(total.dataset.state, 'ready');
  assert.equal(total.querySelector('.cv-insight-value')?.getAttribute('title')?.startsWith('1,140,000'), true, 'the exact full-scope total');
  assert.equal(line(total, 'scope'), 'Scope: all time in the source · all destinations');
  assert.equal(total.querySelector('[data-clear-destination]'), null, 'nothing to clear at full scope');
  assert.ok(total.querySelector('.cv-receipt'), 'the receipt inspector stays with the number');
  // An empty answer is "empty" with its scope; a 404 is "denied"; a 503 is "failed".
  const empty = runLinked(APP, work, [total as never], { destination: '203.0.113.9' }, route.request);
  await settle();
  route.take('total', 2).answer(answer(work, 'total', 2, '', { destination: '203.0.113.9', rows: [[null]] }));
  await Promise.all(empty);
  assert.equal(total.dataset.state, 'empty');
  assert.match(line(total, 'scope') ?? '', /203\.0\.113\.9/);
  for (const [status, state] of [[404, 'denied'], [503, 'failed']] as const) {
    const run = runLinked(APP, work, [total as never], { destination: '203.0.113.9' }, route.request);
    await settle();
    route.take('total', 2).answer({ code: status === 404 ? 'not_found' : 'query_failed' }, status);
    await Promise.all(run);
    assert.equal(total.dataset.state, state);
  }
});

test('a destination cell of a linked view is a button that selects it; other cards keep plain cells', async () => {
  const { renderReleased } = await import('../src/canvas/render.ts');
  const work = freshWork();
  const table = viewCard(work, 'largest', 'table');
  const rows = [[DESTINATION], ['203.0.113.9']];
  renderReleased(table as never, answer(work, 'largest', 0, '', { column: 'destination', rows }) as never);
  const buttons = table.querySelectorAll('[data-select-destination]');
  assert.deepEqual(buttons.map((b) => b.dataset.selectDestination), [DESTINATION, '203.0.113.9']);
  assert.equal(buttons[0]!.tagName, 'button');
  assert.equal(buttons[0]!.getAttribute('aria-label'), `Show only destination ${DESTINATION} in every view of this app`);
  // A view whose input cannot be filtered by destination offers no button.
  const unfilterable = viewCard(work, 'largest', 'table');
  renderReleased(unfilterable as never, answer(work, 'largest', 0, '', { column: 'destination', rows, filterable: false }) as never);
  assert.equal(unfilterable.querySelectorAll('[data-select-destination]').length, 0, 'no destination filter on an unfilterable view');
  const plain = document_.createElement('article');
  plain.setAttribute('data-kind', 'table');
  renderReleased(plain as never, answer(work, 'largest', 0, '', { column: 'destination', rows }) as never);
  assert.equal(plain.querySelectorAll('[data-select-destination]').length, 0, 'a card outside the canvas work has no link controls');
});

test('a view the server rendered at the default filter runs again once the first client run moved the work to another filter', async () => {
  const { adoptServerViews, dueViews } = await import('../src/canvas/linked.ts');
  const { runLinked } = await import('../src/canvas/queries.ts');
  const work = freshWork();
  const route = heldRoute();
  // The server ran three views from the run cookie at the window form's default filter (no destination).
  const [total, chart, hidden] = [viewCard(work, 'total'), viewCard(work, 'by_destination', 'chart'), viewCard(work, 'largest', 'table')];
  for (const card of [total, chart, hidden]) card.dataset.state = 'ready';
  adoptServerViews(work, {}, [total, chart, hidden]);
  // The first client run: a destination selected while the table sits in a stack (only the shown views run).
  const runs = runLinked(APP, work, [total as never, chart as never], { destination: DESTINATION }, route.request);
  await settle();
  assert.deepEqual(route.sent.map((s) => s.parameters.filter_epoch), [1, 1], 'the server-rendered filter is epoch 0, so the first change is epoch 1');
  route.take('total', 1).answer(answer(work, 'total', 1, '900000', { destination: DESTINATION }));
  route.take('by_destination', 1).answer(answer(work, 'by_destination', 1, '900000', { destination: DESTINATION }));
  await Promise.all(runs);
  // The table is shown again: it still holds the server's full-scope numbers, so it runs at epoch 1.
  assert.deepEqual(dueViews(work, { destination: DESTINATION }, [total, chart, hidden]), [hidden]);
});

test('a ready view whose filter is unknown runs again; a server filter that is not the work’s current one stamps nothing', async () => {
  const { adoptServerViews, dueViews, epochFor } = await import('../src/canvas/linked.ts');
  const work = freshWork();
  epochFor(work, { destination: DESTINATION });
  const card = viewCard(work, 'total');
  card.dataset.state = 'ready';
  adoptServerViews(work, {}, [card]);
  assert.equal(card.dataset.filterEpoch, undefined);
  assert.deepEqual(dueViews(work, { destination: DESTINATION }, [card]), [card]);
  // Placed at the filter the server rendered with, a server-answered view is current: no extra run.
  const kept = freshWork();
  const current = viewCard(kept, 'total');
  current.dataset.state = 'ready';
  adoptServerViews(kept, {}, [current]);
  assert.equal(current.dataset.filterEpoch, '0');
  assert.deepEqual(dueViews(kept, {}, [current]), [], 'a server answer at the current filter is not run again');
  const invalid = viewCard(freshWork(), 'total');
  invalid.dataset.state = 'ready';
  adoptServerViews(invalid.dataset.view!, null, [invalid]);
  assert.equal(invalid.dataset.filterEpoch, undefined, 'an invalid server filter stamps nothing');
});

test('two first-epoch views race: once one answer pins the organization, the other naming another organization shows no number', async () => {
  const { runLinked } = await import('../src/canvas/queries.ts');
  const work = freshWork();
  const route = heldRoute();
  const [total, chart] = [viewCard(work, 'total'), viewCard(work, 'by_destination', 'chart')];
  // Both runs leave before any answer has pinned the work's organization.
  const runs = runLinked(APP, work, [total as never, chart as never], {}, route.request);
  await settle();
  route.take('total', 0).answer(answer(work, 'total', 0, '1140000'));
  await settle();
  route.take('by_destination', 0).answer(answer(work, 'by_destination', 0, '900000', { organization: OTHER_ORG }));
  await Promise.all(runs);
  assert.equal(total.dataset.state, 'ready');
  assert.equal(chart.dataset.state, 'denied');
  assert.match(chart.textContent, /another organization/);
  assert.doesNotMatch(chart.textContent, /900/);
});

test('a linked view with its own window is sent no window, and its receipt without one belongs to the run (APP-020 with APP-025)', async () => {
  const { runLinked } = await import('../src/canvas/queries.ts');
  const work = freshWork();
  const route = heldRoute();
  const window = { start: '2026-10-22T10:00:00Z', end: '2026-10-22T10:10:00Z' };
  const windowed = [
    { field_id: 'window_end', value: { type: 'timestamp', value: window.end } },
    { field_id: 'window_start', value: { type: 'timestamp', value: window.start } },
  ];
  const [total, rate] = [viewCard(work, 'total'), viewCard(work, 'rate')];
  rate.dataset.ownWindow = 'true';
  const runs = runLinked(APP, work, [total as never, rate as never], { window }, route.request);
  await settle();
  // Both run at the work's one filter epoch; only the view without its own window is sent the group's.
  assert.deepEqual(route.sent.map((s) => [s.url.split('/').pop(), s.parameters]),
    [['total', { window, filter_epoch: 0 }], ['rate', { filter_epoch: 0 }]]);
  const windowedTotal = answer(work, 'total', 0, '600000');
  windowedTotal.receipt.parameters = windowed;
  route.take('total', 0).answer(windowedTotal);
  // `routes::view_parameters`: the receipt of a view with its own window records no window parameter.
  route.take('rate', 0).answer(answer(work, 'rate', 0, '1140000'));
  await Promise.all(runs);
  for (const card of [total, rate]) {
    assert.equal(card.dataset.state, 'ready');
    assert.equal(card.dataset.filterEpoch, '0');
  }
  assert.match(rate.textContent, /has its own time range/);
  assert.doesNotMatch(total.textContent, /own time range/);
  // A receipt that ran over the group's window is not the run this card sent: no number.
  const again = runLinked(APP, work, [rate as never], { window }, route.request);
  await settle();
  const claimed = answer(work, 'rate', 0, '999000');
  claimed.receipt.parameters = windowed;
  route.take('rate', 0).answer(claimed);
  await Promise.all(again);
  assert.equal(rate.dataset.state, 'failed');
  assert.match(rate.textContent, /another filter or app/);
  assert.doesNotMatch(rate.textContent, /999/);
});
