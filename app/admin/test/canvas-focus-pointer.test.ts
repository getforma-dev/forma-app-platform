import assert from 'node:assert/strict';
import {fileURLToPath} from 'node:url';
import {test} from 'node:test';
import {readFileSync} from 'node:fs';
import {build} from 'esbuild';
import {MIDDLE_CLICK_EVENT, relayMiddleClick} from '../src/canvas/middle-click';

// APP-151: the real `focus.ts` runs over a small fake page. The board, unite,
// stacks and presentation are stand-ins for one app with three components
// (Trip, Notes without controls, Budget) and one weather widget; every focus
// decision (middle click, Tab across parts, arrows, Esc) is the module's own.
const FOCUSABLE = 'a[href], button:not([disabled]), input:not([type="hidden"]):not([disabled]), select:not([disabled]), textarea:not([disabled]), summary, [tabindex]:not([tabindex="-1"])';
const camel = (name: string) => name.replace(/^data-/, '').replace(/-([a-z])/g, (_, letter: string) => letter.toUpperCase());

type Listener = (event: any) => void;
class Node_ {
  dataset: Record<string, string> = {};
  attributes = new Map<string, string>();
  classes = new Set<string>();
  children: Node_[] = [];
  parentElement: Node_ | null = null;
  hidden = false; disabled = false; textContent = ''; title = ''; offsetHeight = 120;
  style: Record<string, string> = {};
  classList = {
    add: (...names: string[]) => names.forEach(name => this.classes.add(name)),
    remove: (...names: string[]) => names.forEach(name => this.classes.delete(name)),
    contains: (name: string) => this.classes.has(name),
  };
  constructor(readonly ownerDocument: Document_, readonly tagName = 'div') {}
  get isConnected(): boolean { return this === this.ownerDocument.body || (this.parentElement?.isConnected ?? false); }
  setAttribute(name: string, value: string) {
    if (name.startsWith('data-')) this.dataset[camel(name)] = value;
    else if (name === 'class') this.classes = new Set(value.split(/\s+/).filter(Boolean));
    else if (name === 'hidden') this.hidden = true;
    else this.attributes.set(name, value);
    if (name === 'id') this.ownerDocument.ids.set(value, this);
  }
  getAttribute(name: string) { return name.startsWith('data-') ? this.dataset[camel(name)] ?? null : this.attributes.get(name) ?? null; }
  hasAttribute(name: string) { return name === 'hidden' ? this.hidden : this.getAttribute(name) !== null; }
  removeAttribute(name: string) {
    if (name.startsWith('data-')) delete this.dataset[camel(name)];
    else if (name === 'hidden') this.hidden = false;
    else this.attributes.delete(name);
  }
  append(...nodes: (Node_ | string)[]) {
    for (const node of nodes) {
      if (typeof node === 'string') { this.textContent += node; continue; }
      node.remove(); node.parentElement = this; this.children.push(node);
    }
  }
  remove() {
    if (this.parentElement) this.parentElement.children = this.parentElement.children.filter(child => child !== this);
    this.parentElement = null;
  }
  replaceWith(node: Node_) {
    const parent = this.parentElement!;
    node.remove();
    parent.children.splice(parent.children.indexOf(this), 1, node);
    node.parentElement = parent; this.parentElement = null;
  }
  replaceChildren(...nodes: Node_[]) { for (const child of [...this.children]) child.remove(); this.append(...nodes); }
  contains(node: unknown): boolean { return node === this || this.children.some(child => child.contains(node)); }
  matches(selector: string): boolean { return selector.split(',').some(part => chain(this, part.trim().split(/\s*>\s*/))); }
  querySelectorAll(selector: string): Node_[] {
    return this.children.flatMap(child => [...(child.matches(selector) ? [child] : []), ...child.querySelectorAll(selector)]);
  }
  querySelector(selector: string): Node_ | null { return this.querySelectorAll(selector)[0] ?? null; }
  closest(selector: string): Node_ | null { return this.matches(selector) ? this : this.parentElement?.closest(selector) ?? null; }
  focus() { this.ownerDocument.activeElement = this; }
  getClientRects() {
    for (let node: Node_ | null = this; node; node = node.parentElement) if (node.hidden) return [];
    return this.isConnected ? [{}] : [];
  }
  scrollIntoView() {}
  addEventListener() {}
}
/** `a > b > c`: the last compound on the node, the ones before on its parents. */
function chain(node: Node_, parts: string[]): boolean {
  if (!compound(node, parts[parts.length - 1]!)) return false;
  return parts.length === 1 || (node.parentElement !== null && chain(node.parentElement, parts.slice(0, -1)));
}
/** One compound selector: tag, #id, .class, [attr], [attr="v"] and :not(...). */
function compound(node: Node_, selector: string): boolean {
  let rest = selector;
  const nots: string[] = [];
  rest = rest.replace(/:not\(([^)]*\))\)|:not\(([^)]*)\)/g, (_, a?: string, b?: string) => { nots.push((a ?? b)!); return ''; });
  const tag = rest.match(/^[a-z]+/)?.[0];
  if (tag && node.tagName !== tag) return false;
  for (const [, kind, name] of rest.matchAll(/([.#])([\w-]+)/g)) {
    if (kind === '.' && !node.classes.has(name!)) return false;
    if (kind === '#' && node.getAttribute('id') !== name) return false;
  }
  for (const [, name, value] of rest.matchAll(/\[([\w-]+)(?:="([^"]*)")?\]/g)) {
    const actual = name === 'disabled' ? (node.disabled ? '' : null) : node.getAttribute(name!);
    if (actual === null || (value !== undefined && actual !== value)) return false;
  }
  return nots.every(inner => !compound(node, inner));
}
class Document_ {
  ids = new Map<string, Node_>();
  listeners = new Map<string, Listener[]>();
  body: Node_ = new Node_(this, 'body');
  activeElement: Node_ | null = null;
  createElement(tag: string) { return new Node_(this, tag); }
  createElementNS(_namespace: string, tag: string) { return new Node_(this, tag); }
  createTextNode(text: string) { return text; }
  getElementById(id: string) { const node = this.ids.get(id); return node?.isConnected ? node : null; }
  querySelector(selector: string) { return this.body.matches(selector) ? this.body : this.body.querySelector(selector); }
  addEventListener(type: string, listener: Listener) { this.listeners.set(type, [...this.listeners.get(type) ?? [], listener]); }
  dispatchEvent(event: Event) { for (const listener of this.listeners.get(event.type) ?? []) listener(event); return true; }
  key(key: string, shiftKey = false) {
    const event = {key, shiftKey, altKey: false, ctrlKey: false, metaKey: false, isComposing: false, defaultPrevented: false,
      preventDefault() { this.defaultPrevented = true; }, stopImmediatePropagation() {}};
    for (const listener of this.listeners.get('keydown') ?? []) listener(event);
    return event;
  }
}

const APP = 'aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee', WORK = '11111111-2222-4333-8444-555555555555';
let serial = 0;

async function fixture() {
  const document = new Document_();
  const make = (tag: string, attributes: Record<string, string> = {}, ...children: (Node_ | string)[]) => {
    const node = document.createElement(tag);
    for (const [name, value] of Object.entries(attributes)) node.setAttribute(name, value);
    node.append(...children);
    return node;
  };
  const shell = make('div', {id: 'cv-shell'});
  const canvas = make('main', {id: 'cv-canvas'});
  document.body.append(shell); shell.append(canvas);
  // Three components of one app, each in its own canvas item, admitted in this order.
  const trip = make('article', {class: 'cv-card', 'data-card': 'c-trip', 'aria-label': 'Trip'},
    make('button', {'data-test': 'trip-first'}), make('input', {type: 'text', 'data-test': 'trip-last'}));
  const notes = make('article', {class: 'cv-card', 'data-card': 'c-notes', 'aria-label': 'Notes'}, make('p'));
  const budget = make('article', {class: 'cv-card', 'data-card': 'c-budget', 'aria-label': 'Budget'},
    make('select', {'data-test': 'budget-first'}), make('button', {'data-test': 'budget-last'}));
  const cards = [trip, notes, budget];
  for (const card of cards) canvas.append(make('div', {class: 'widget-instance', 'data-group': WORK, 'data-instance-id': card.dataset.card!}, card));
  // A weather widget: a canvas item with a card of its own, but no app.
  const weather = make('article', {class: 'cv-card cv-widget', 'data-kind': 'widget', 'data-widget': 'weather'}, make('button', {'data-test': 'weather-ask'}));
  canvas.append(make('div', {class: 'widget-instance', 'data-instance-id': 'w-weather'}, weather));

  // Stand-ins for the unite module; a test points them at a whole-app view.
  const unite = {appViewOf: (_item: Node_): unknown => null, selectedAppCard: (_item: Node_): Node_ | null => null};
  const group = {app: APP, work: WORK, title: 'Trip planner', cards, items: []};
  const writes: string[] = [];
  const mocks: Record<string, Record<string, unknown>> = {
    './board': {
      stackBoard: {
        findCard: (id: string) => { const card = cards.find(node => node.dataset.card === id); return card ? {group, card, item: card.parentElement} : null; },
        park: (card: Node_) => writes.push(`park ${card.dataset.card}`),
        show: () => undefined,
        workOf: () => WORK,
        group: () => group,
        announce: () => undefined,
      },
      isOnBoard: (id: string) => cards.some(card => card.dataset.card === id),
      onBoardSettled: () => undefined,
      paneKind: (kind: string) => kind || 'card',
    },
    './render': {el: (_document: unknown, tag: string, attributes: Record<string, string>, ...children: (Node_ | string)[]) => make(tag, attributes, ...children)},
    './stacks': {stackCardsOf: () => null},
    './unite': {
      appViewOf: (item: Node_) => unite.appViewOf(item), frameCardsOf: () => null, isUniteItem: (item: Node_) => item.classList.contains('cv-item-unite'),
      keepScroll: () => () => undefined, selectedAppCard: (item: Node_) => unite.selectedAppCard(item),
    },
    '../presentation/presentation': {appComponentVisible: () => true},
    '../canvas-vendor/index': {eventOriginatesInTextEntry: () => false},
  };
  const key = `__focusPointer${serial++}`;
  (globalThis as any)[key] = mocks;
  const entry = fileURLToPath(new URL('../src/canvas/focus.ts', import.meta.url));
  const result = await build({entryPoints: [entry], bundle: true, format: 'esm', platform: 'node', write: false,
    plugins: [{name: 'focus-boundaries', setup(builder) {
      builder.onResolve({filter: /.*/}, args => args.importer === entry && args.path in mocks ? {path: args.path, namespace: 'focus-stand-in'} : undefined);
      builder.onLoad({filter: /.*/, namespace: 'focus-stand-in'}, args => ({loader: 'js', contents:
        Object.keys(mocks[args.path]!).map(name => `export const ${name} = globalThis[${JSON.stringify(key)}][${JSON.stringify(args.path)}][${JSON.stringify(name)}];`).join('\n')}));
    }}],
  });
  const saved = {location: (globalThis as any).location, history: (globalThis as any).history, fetch: globalThis.fetch};
  const location = {hash: '', pathname: '/canvas', search: ''};
  (globalThis as any).location = location;
  (globalThis as any).history = {state: null, replaceState: (_state: unknown, _title: string, url: string) => { location.hash = url.startsWith('#') ? url : ''; writes.push(`url ${url}`); }};
  const requests: unknown[] = [];
  (globalThis as any).fetch = (...args: unknown[]) => { requests.push(args); throw new Error('focus must not call the server'); };
  const api = await import('data:text/javascript;base64,' + Buffer.from(result.outputFiles[0]!.text).toString('base64'));
  api.startFocus(document);
  const dialog = () => document.getElementById('cv-focus');
  const inStage = () => dialog()?.querySelector('[data-focus-stage]')?.children[0]?.dataset.card ?? null;
  const byTest = (name: string) => document.body.querySelector(`[data-test="${name}"]`)!;
  return {
    api, document, cards, trip, notes, budget, weather, writes, requests, dialog, inStage, byTest, location, make, canvas, unite,
    // The same relay the board hands the canvas as `onMiddleClick`.
    middle: (target: Node_) => {
      assert.equal(document.listeners.get(MIDDLE_CLICK_EVENT)?.length, 1, 'focus listens for the board’s middle clicks');
      relayMiddleClick(document as unknown as Document)(target as unknown as Element);
    },
    cleanup: () => {
      delete (globalThis as any)[key];
      Object.assign(globalThis, {location: saved.location, history: saved.history, fetch: saved.fetch});
    },
  };
}

test('Tab crosses to the next or previous part only at the edge of a part, and never past the app', async () => {
  const f = await fixture();
  try {
    const {partStep} = f.api;
    const [card, first, last] = ['card', 'first', 'last'];
    assert.equal(partStep([first, last], last, card, false, 0, 3), 1, 'Tab past the last control: next part');
    assert.equal(partStep([first, last], first, card, false, 0, 3), 0, 'Tab between controls stays in the part');
    assert.equal(partStep([first, last], card, card, false, 0, 3), 0, 'Tab from the part itself enters its controls');
    assert.equal(partStep([], card, card, false, 1, 3), 1, 'a part without controls is one stop');
    assert.equal(partStep([first, last], first, card, true, 1, 3), -1, 'Shift+Tab before the first control: previous part');
    assert.equal(partStep([first, last], card, card, true, 1, 3), -1);
    assert.equal(partStep([first, last], last, card, true, 1, 3), 0);
    assert.equal(partStep([first, last], last, card, false, 2, 3), 0, 'the last part hands Tab to the dialog');
    assert.equal(partStep([first, last], first, card, true, 0, 3), 0, 'the first part hands Shift+Tab to the dialog');
    assert.equal(partStep([], card, card, false, 0, 1), 0, 'a single card has no other part');
  } finally { f.cleanup(); }
});

test('a middle click on an app component opens the existing focus on it, and Esc closes it', async () => {
  const f = await fixture();
  try {
    assert.equal(f.dialog(), null);
    f.middle(f.byTest('budget-first'));
    assert.equal(f.dialog()?.hidden, false);
    assert.equal(f.inStage(), 'c-budget');
    assert.equal(f.dialog()?.querySelector('[data-focus-pos]')?.textContent, '3 / 3');
    assert.equal(f.document.activeElement, f.budget, 'keyboard focus starts on the clicked component');
    assert.equal(f.document.getElementById('cv-canvas')?.getAttribute('inert'), '', 'the canvas behind is the same dimmed, inert focus');
    assert.equal(f.location.hash, '#focus=c-budget');
    assert.equal(f.api.focusFromPointer(f.trip), false, 'a second middle click while focus is open does nothing');
    const escape = f.document.key('Escape');
    assert.equal(escape.defaultPrevented, true);
    assert.equal(f.dialog()?.hidden, true);
    assert.equal(f.budget.parentElement?.classList.contains('widget-instance'), true, 'the component is back in its spot');
    assert.equal(f.budget.getAttribute('tabindex'), null, 'the temporary keyboard stop is removed');
    assert.equal(f.location.hash, '');
    assert.deepEqual(f.requests, [], 'the zoom is a view change: nothing reaches the server');
    assert.deepEqual(f.writes.filter(entry => !entry.startsWith('url ')), []);
  } finally { f.cleanup(); }
});

test('Tab and Shift+Tab walk only this app’s components, in admitted order', async () => {
  const f = await fixture();
  try {
    f.middle(f.trip);
    assert.equal(f.inStage(), 'c-trip');
    const thumbs = f.dialog()!.querySelectorAll('[data-thumb]').map(thumb => thumb.dataset.thumb);
    assert.deepEqual(thumbs, ['c-trip', 'c-notes', 'c-budget'], 'the weather widget is not part of the app');
    // Inside a component, Tab is the browser's own: the app's controls keep working.
    f.byTest('trip-first').focus();
    assert.equal(f.document.key('Tab').defaultPrevented, false);
    f.byTest('trip-last').focus();
    let tab = f.document.key('Tab');
    assert.equal(tab.defaultPrevented, true);
    assert.equal(f.inStage(), 'c-notes');
    assert.equal(f.document.activeElement, f.notes, 'a component without controls is still a stop');
    f.document.key('Tab');
    assert.equal(f.inStage(), 'c-budget');
    assert.equal(f.document.activeElement, f.byTest('budget-first'));
    f.document.key('Tab', true);
    assert.equal(f.inStage(), 'c-notes');
    assert.equal(f.document.activeElement, f.notes);
    f.document.key('Tab', true);
    assert.equal(f.inStage(), 'c-trip');
    assert.equal(f.document.activeElement, f.byTest('trip-last'), 'Shift+Tab lands on the previous component’s last control');
    // At the app's ends Tab stays with the focus dialog; it never reaches another item.
    f.byTest('trip-first').focus();
    tab = f.document.key('Tab', true);
    assert.equal(tab.defaultPrevented, false);
    assert.equal(f.inStage(), 'c-trip');
    f.middle(f.weather);
    assert.equal(f.inStage(), 'c-trip');
  } finally { f.cleanup(); }
});

test('the arrow keys still walk the cards and wrap, as APP-106 says', async () => {
  const f = await fixture();
  try {
    f.middle(f.notes);
    assert.equal(f.document.key('ArrowRight').defaultPrevented, true);
    assert.equal(f.inStage(), 'c-budget');
    f.document.key('ArrowRight');
    assert.equal(f.inStage(), 'c-trip');
    f.document.key('ArrowLeft');
    assert.equal(f.inStage(), 'c-budget');
    f.document.key('Escape');
    assert.equal(f.dialog()?.hidden, true);
  } finally { f.cleanup(); }
});

test('a middle click on a widget or on empty canvas does not open app focus', async () => {
  const f = await fixture();
  try {
    f.middle(f.byTest('weather-ask'));
    f.middle(f.weather);
    assert.equal(f.api.focusFromPointer(f.weather.parentElement), false);
    assert.equal(f.api.focusFromPointer(f.document.getElementById('cv-canvas')), false);
    assert.equal(f.dialog(), null, 'focus was never built');
    assert.equal(f.api.isFocusOpen(), false);
  } finally { f.cleanup(); }
});

test('a middle click on an app item outside its cards opens its component: whole-app view, unite frame, stack, group item', async () => {
  const f = await fixture();
  try {
    // A whole-app view: the click lands on its chrome, focus opens the selected component.
    const chrome = f.make('header', {'data-test': 'app-chrome'});
    const appItem = f.make('div', {class: 'widget-instance cv-item-app'}, chrome);
    f.canvas.append(appItem);
    f.unite.appViewOf = (item) => item === appItem ? {} : null;
    f.unite.selectedAppCard = (item) => item === appItem ? f.budget : null;
    f.middle(chrome);
    assert.equal(f.inStage(), 'c-budget', 'the whole app opens on its selected component');
    f.document.key('Escape');
    assert.equal(f.dialog()?.hidden, true);
    // A unite frame's chrome opens its first card.
    const frameChrome = f.make('div', {'data-test': 'frame-chrome'});
    f.canvas.append(f.make('div', {class: 'widget-instance cv-item-unite'}, frameChrome, f.make('article', {class: 'cv-card', 'data-card': 'c-trip'})));
    f.middle(frameChrome);
    assert.equal(f.inStage(), 'c-trip');
    f.document.key('Escape');
    // A stack opens its top card.
    const stackChrome = f.make('div', {'data-test': 'stack-chrome'});
    f.canvas.append(f.make('div', {class: 'widget-instance cv-item-stack'}, stackChrome,
      f.make('div', {class: 'cv-stack-top'}, f.make('article', {class: 'cv-card', 'data-card': 'c-notes'}))));
    f.middle(stackChrome);
    assert.equal(f.inStage(), 'c-notes', 'a stack opens on its top card');
    f.document.key('Escape');
    // A group item's own frame (outside the card) opens that item's component.
    f.middle(f.trip.parentElement!);
    assert.equal(f.inStage(), 'c-trip');
    f.document.key('Escape');
    assert.equal(f.dialog()?.hidden, true);
  } finally { f.cleanup(); }
});

test('Tab follows the browser’s order inside a part: editable text, media and a positive tabindex are stops too', async () => {
  const f = await fixture();
  try {
    // Trip ends with editable text after its last field; a -1 stop is skipped like the browser does.
    const editable = f.make('div', {contenteditable: 'true', 'data-test': 'trip-notes'});
    f.trip.append(editable, f.make('button', {tabindex: '-1'}), f.make('div', {contenteditable: 'false'}));
    // Budget has its focus button in the header and a positive tabindex after its controls: that one comes first.
    const focusButton = f.make('button', {'data-focus-card': ''});
    const early = f.make('button', {tabindex: '2', 'data-test': 'budget-early'});
    const video = f.make('video', {controls: '', 'data-test': 'budget-video'});
    f.budget.children.unshift(focusButton); focusButton.parentElement = f.budget;
    f.budget.append(early, video);
    f.middle(f.trip);
    f.byTest('trip-last').focus();
    assert.equal(f.document.key('Tab').defaultPrevented, false, 'the editable text after the last field is still in Trip');
    editable.focus();
    assert.equal(f.document.key('Tab').defaultPrevented, true, 'past the editable text: the next part');
    assert.equal(f.inStage(), 'c-notes');
    f.document.key('Tab');
    assert.equal(f.inStage(), 'c-budget');
    assert.equal(f.document.activeElement, early, 'the positive tabindex is the browser’s first stop');
    f.byTest('budget-last').focus();
    assert.equal(f.document.key('Tab').defaultPrevented, false, 'the video controls after it are still in Budget');
    f.byTest('budget-first').focus();
    assert.equal(f.document.key('Tab', true).defaultPrevented, false, 'the positive tabindex comes before the first field');
    early.focus();
    assert.equal(f.document.key('Tab', true).defaultPrevented, true);
    assert.equal(f.inStage(), 'c-notes');
    f.document.key('Tab');
    assert.equal(f.document.activeElement, early);
    // Without it, the first stop in page order is the focus button: landing skips it for the content.
    early.remove();
    f.byTest('budget-first').focus();
    assert.equal(f.document.key('Tab', true).defaultPrevented, false, 'the focus button is still Budget’s first stop');
    focusButton.focus();
    assert.equal(f.document.key('Tab', true).defaultPrevented, true);
    assert.equal(f.inStage(), 'c-notes');
    f.document.key('Tab');
    assert.equal(f.inStage(), 'c-budget');
    assert.equal(f.document.activeElement, f.byTest('budget-first'), 'landing skips the part’s focus button');
  } finally { f.cleanup(); }
});

test('the board hands the canvas the relay, and the relay sends the middle-click event with its target', () => {
  const target = new EventTarget();
  const seen: unknown[] = [];
  target.addEventListener(MIDDLE_CLICK_EVENT, (event) => seen.push((event as CustomEvent).detail.target));
  const clicked = {tag: 'card'};
  relayMiddleClick(target as unknown as Document)(clicked as unknown as Element);
  assert.deepEqual(seen, [clicked]);
  const board = readFileSync(new URL('../src/canvas/board.ts', import.meta.url), 'utf8');
  const options = board.slice(board.indexOf('canvas = new WidgetCanvas(surface.elements, {'));
  assert.match(options.slice(0, 600), /onMiddleClick: relayMiddleClick\(document_\)/, 'the canvas reports middle clicks to focus');
  const focus = readFileSync(new URL('../src/canvas/focus.ts', import.meta.url), 'utf8');
  assert.match(focus, /addEventListener\(MIDDLE_CLICK_EVENT,/, 'focus listens on the same event name');
});
