// APP-027 acceptance: one app/work layout on the canvas, by pointer, by
// keyboard alone and through the Focus view, and the same layout after a
// reload. Every number is canvas geometry read back from the canvas.
//
// What runs for real: the vendored canvas engine (`WidgetCanvas`,
// `createCanvasItem`: camera, pan, zoom, fit, drag, the Move rail and the
// keyboard navigation), the whole-app view controller (`unite.ts`), the canvas
// keys (`controls.ts`), the Focus view (`focus.ts`), the app window, the
// presentation module and the browser layout store (`layout.ts`, `page.ts`).
//
// What is a test double: the DOM (a small event-dispatching one, below), and
// `board.ts`, which needs the server page. Its double hands the controller the
// real canvas, two authorized app groups, the board's own save step (the app
// views' save plus `saveCamera`, written once the page is idle, as the
// debounced `saveSoon` does) and its own "Reset layout" (the controller's
// Arrange, then fit). It is not a browser: what a member sees on beta is
// APP-235's.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { build } from 'esbuild';
import { fileURLToPath } from 'node:url';

// --- a small DOM with real event dispatch (capture, bubble, stop) ---------
type Listener = (event: any) => void;
class Target {
  listeners = new Map<string, Set<Listener>>();
  captures = new Set<Listener>();
  addEventListener(type: string, listener: Listener, options?: boolean | { signal?: AbortSignal; capture?: boolean }) {
    const settings = typeof options === 'boolean' ? { capture: options } : options;
    if (settings?.signal?.aborted) return;
    const entries = this.listeners.get(type) ?? new Set<Listener>();
    entries.add(listener); this.listeners.set(type, entries);
    if (settings?.capture) this.captures.add(listener);
    settings?.signal?.addEventListener('abort', () => this.removeEventListener(type, listener), { once: true });
  }
  removeEventListener(type: string, listener: Listener) { this.listeners.get(type)?.delete(listener); }
  dispatch(type: string, fields: Record<string, unknown> = {}) {
    const path: Target[] = [this];
    if (this instanceof El) {
      for (let parent = this.parentElement; parent; parent = parent.parentElement) path.push(parent);
      path.push(this.ownerDocument, this.ownerDocument.defaultView);
    } else if (this instanceof Doc) path.push(this.defaultView);
    let stopped = false, immediate = false;
    const event = {
      type, target: this, currentTarget: this as Target, defaultPrevented: false, isComposing: false, repeat: false,
      key: '', code: '', metaKey: false, ctrlKey: false, altKey: false, shiftKey: false, button: 0, detail: 1, ...fields,
      preventDefault() { this.defaultPrevented = true; }, stopPropagation() { stopped = true; },
      stopImmediatePropagation() { stopped = true; immediate = true; }, composedPath: () => path,
    };
    const invoke = (target: Target, capture: boolean) => {
      event.currentTarget = target;
      for (const listener of [...target.listeners.get(type) ?? []]) {
        if (target.captures.has(listener) === capture) listener(event);
        if (immediate) break;
      }
    };
    for (const target of [...path].reverse()) { invoke(target, true); if (stopped) return event; }
    for (const target of path) { invoke(target, false); if (stopped) break; }
    return event;
  }
}
class Classes {
  constructor(readonly owner: El) {}
  get values() { return new Set(this.owner.className.split(/\s+/).filter(Boolean)); }
  contains(name: string) { return this.values.has(name); }
  add(...names: string[]) { this.owner.className = [...new Set([...this.values, ...names])].join(' '); }
  remove(...names: string[]) { this.owner.className = [...this.values].filter(name => !names.includes(name)).join(' '); }
  toggle(name: string, force = !this.contains(name)) { if (force) this.add(name); else this.remove(name); return force; }
}
const camel = (name: string) => name.slice(5).replace(/-([a-z])/g, (_m, letter: string) => letter.toUpperCase());
const px = (value: unknown) => (typeof value === 'string' && value.endsWith('px') ? Number.parseFloat(value) : undefined);

/** Splits at top level (outside brackets and parentheses) on any of `separators`. */
function splitTop(text: string, separators: string): { parts: string[]; marks: string[] } {
  const parts: string[] = [], marks: string[] = [];
  let depth = 0, current = '', quote = '';
  for (const char of text) {
    if (quote) { current += char; if (char === quote) quote = ''; continue; }
    if (char === '"' || char === "'") { quote = char; current += char; continue; }
    if (char === '[' || char === '(') depth += 1;
    if (char === ']' || char === ')') depth -= 1;
    if (depth === 0 && separators.includes(char)) {
      if (current.trim()) { parts.push(current.trim()); marks.push(char); }
      else if (char !== ' ' && marks.length) marks[marks.length - 1] = char;
      current = '';
    } else current += char;
  }
  if (current.trim()) parts.push(current.trim());
  return { parts, marks };
}
function compound(node: El, text: string, scope: El | null): boolean {
  let rest = text;
  const tag = rest.match(/^[a-zA-Z][\w-]*/)?.[0];
  if (tag) { if (node.tag !== tag.toLowerCase()) return false; rest = rest.slice(tag.length); }
  if (rest.startsWith('*')) rest = rest.slice(1);
  while (rest) {
    let match: RegExpMatchArray | null;
    if ((match = rest.match(/^#([\w-]+)/))) { if (node.getAttribute('id') !== match[1]) return false; }
    else if ((match = rest.match(/^\.([\w-]+)/))) { if (!node.classList.contains(match[1]!)) return false; }
    else if ((match = rest.match(/^\[([\w-]+)(?:=(?:"([^"]*)"|'([^']*)'|([^\]]*)))?\]/))) {
      const value = node.getAttribute(match[1]!);
      const wanted = match[2] ?? match[3] ?? match[4];
      if (value === null || (wanted !== undefined && value !== wanted)) return false;
    } else if (rest.startsWith(':not(')) {
      let depth = 0, end = 0;
      for (let index = 4; index < rest.length; index += 1) {
        if (rest[index] === '(') depth += 1;
        if (rest[index] === ')') { depth -= 1; if (depth === 0) { end = index; break; } }
      }
      if (node.matches(rest.slice(5, end))) return false;
      rest = rest.slice(end + 1);
      continue;
    } else if ((match = rest.match(/^:(disabled|focus-visible|focus|scope)/))) {
      if (match[1] === 'disabled' && !node.disabled) return false;
      if (match[1]!.startsWith('focus') && node.ownerDocument.activeElement !== node) return false;
      if (match[1] === 'scope' && node !== scope) return false;
    } else throw new Error(`the test DOM does not read the selector "${text}"`);
    rest = rest.slice(match[0].length);
  }
  return true;
}
function complex(node: El, selector: string, scope: El | null): boolean {
  return splitTop(selector, ',').parts.some((one) => {
    const { parts, marks } = splitTop(one, ' >');
    const from = (candidate: El, index: number): boolean => {
      if (!compound(candidate, parts[index]!, scope)) return false;
      if (index === 0) return true;
      if (marks[index - 1] === '>') return candidate.parentElement ? from(candidate.parentElement, index - 1) : false;
      for (let parent = candidate.parentElement; parent; parent = parent.parentElement) if (from(parent, index - 1)) return true;
      return false;
    };
    return from(node, parts.length - 1);
  });
}
class El extends Target {
  dataset: Record<string, string> = {};
  attributes: Record<string, string> = {};
  className = '';
  classList = new Classes(this);
  style: Record<string, any> = { setProperty(name: string, value: string) { this[name] = value; }, removeProperty(name: string) { delete this[name]; } };
  nodes: El[] = [];
  parentElement: El | null = null;
  hidden = false; inert = false; open = false; disabled = false; type = ''; value = ''; title = ''; tabIndex = -1; textContent = '';
  clientWidth = 1000; clientHeight = 800; scrollWidth = 1000; scrollHeight = 800; scrollTop = 0; scrollLeft = 0;
  overflowX = 'visible'; overflowY = 'visible';
  capture = new Set<number>();
  constructor(readonly ownerDocument: Doc, readonly tag = 'div') { super(); }
  get id() { return this.attributes.id ?? ''; }
  get children(): El[] { return this.nodes.filter(node => node.tag !== '#comment'); }
  get childElementCount() { return this.children.length; }
  get firstElementChild() { return this.children[0] ?? null; }
  // An absolutely placed canvas item is as large as the size written on it.
  get offsetWidth() { return px(this.style.width) ?? 0; }
  get offsetHeight() { return px(this.style.height) ?? px(this.style.minHeight) ?? 0; }
  get isConnected(): boolean { return this === this.ownerDocument.body || (this.parentElement?.isConnected ?? false); }
  append(...children: (El | string | null | undefined | false)[]) {
    for (const child of children) {
      if (typeof child === 'string') this.textContent += child;
      else if (child) { child.remove(); child.parentElement = this; this.nodes.push(child); }
    }
  }
  prepend(...children: El[]) { for (const child of [...children].reverse()) { child.remove(); child.parentElement = this; this.nodes.unshift(child); } }
  remove() { if (this.parentElement) this.parentElement.nodes = this.parentElement.nodes.filter(child => child !== this); this.parentElement = null; }
  replaceWith(node: El) {
    const parent = this.parentElement; if (!parent) return;
    node.remove();
    parent.nodes.splice(parent.nodes.indexOf(this), 1, node); node.parentElement = parent; this.parentElement = null;
  }
  replaceChildren(...children: (El | string)[]) { for (const child of [...this.nodes]) child.remove(); this.textContent = ''; this.append(...children); }
  contains(node: El | null): boolean { return node === this || this.nodes.some(child => child.contains(node)); }
  setAttribute(name: string, value: string) {
    if (name.startsWith('data-')) this.dataset[camel(name)] = value;
    else if (name === 'class') this.className = value;
    else if (name === 'hidden') this.hidden = true;
    else if (name === 'inert') this.inert = true;
    else if (name === 'disabled') this.disabled = true;
    else if (name === 'type') this.type = value;
    else if (name === 'title') this.title = value;
    else if (name === 'tabindex') this.tabIndex = Number(value);
    this.attributes[name] = value;
  }
  getAttribute(name: string): string | null {
    if (name.startsWith('data-')) return this.dataset[camel(name)] ?? null;
    if (name === 'class') return this.className || null;
    if (name === 'hidden') return this.hidden ? '' : null;
    if (name === 'inert') return this.inert ? '' : null;
    if (name === 'open') return this.open ? '' : null;
    if (name === 'disabled') return this.disabled ? '' : null;
    if (name === 'type') return this.type || this.attributes.type || null;
    if (name === 'title') return this.title || null;
    return this.attributes[name] ?? null;
  }
  hasAttribute(name: string) { return this.getAttribute(name) !== null; }
  removeAttribute(name: string) {
    if (name.startsWith('data-')) delete this.dataset[camel(name)];
    if (name === 'hidden') this.hidden = false;
    if (name === 'inert') this.inert = false;
    if (name === 'disabled') this.disabled = false;
    delete this.attributes[name];
  }
  matches(selector: string): boolean { return complex(this, selector, null); }
  all(): El[] { return this.children.flatMap(child => [child, ...child.all()]); }
  querySelectorAll(selector: string): El[] { return this.all().filter(node => complex(node, selector, this)); }
  querySelector(selector: string): El | null { return this.querySelectorAll(selector)[0] ?? null; }
  closest(selector: string): El | null { return this.matches(selector) ? this : this.parentElement?.closest(selector) ?? null; }
  getBoundingClientRect() {
    // The viewport is the whole window; anything else reads as inside it.
    const viewport = 'formaCanvasViewport' in this.dataset;
    const width = viewport ? this.clientWidth : 100, height = viewport ? this.clientHeight : 100, left = viewport ? 0 : 200, top = viewport ? 0 : 200;
    return { x: left, y: top, left, top, right: left + width, bottom: top + height, width, height };
  }
  getClientRects() { return this.isConnected && !this.closest('[hidden]') ? [{}] : []; }
  focus() { this.ownerDocument.activeElement = this; this.dispatch('focus'); }
  blur() { if (this.ownerDocument.activeElement === this) this.ownerDocument.activeElement = null; }
  click() { this.dispatch('click'); }
  scrollIntoView() {}
  showModal() { this.open = true; }
  close() { this.open = false; this.dispatch('close'); }
  setPointerCapture(id: number) { this.capture.add(id); }
  hasPointerCapture(id: number) { return this.capture.has(id); }
  releasePointerCapture(id: number) { this.capture.delete(id); this.dispatch('lostpointercapture', { pointerId: id }); }
}
class Win extends Target {
  AbortController = AbortController; HTMLElement = El; Element = El; HTMLButtonElement = El;
  ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };
  performance = { now: () => 1000 };
  devicePixelRatio = 1;
  getComputedStyle(element: El) { return { overflowX: element.overflowX, overflowY: element.overflowY }; }
  matchMedia() { return { matches: false, addEventListener() {}, removeEventListener() {} }; }
  frames = new Map<number, (time: number) => void>(); next = 1;
  requestAnimationFrame(callback: (time: number) => void) { const id = this.next++; this.frames.set(id, callback); return id; }
  cancelAnimationFrame(id: number) { this.frames.delete(id); }
  setTimeout() { return this.next++; }
  clearTimeout() {}
  /** Runs every pending animation frame; the clock moves on so camera easing finishes. */
  flush() {
    let time = 1000;
    for (let cycle = 0; this.frames.size; cycle += 1) {
      assert.ok(cycle < 400, 'the frame queue settles');
      const frames = [...this.frames]; this.frames.clear();
      time += 1000; this.performance.now = () => time;
      for (const [, callback] of frames) callback(time);
    }
  }
}
class Doc extends Target {
  defaultView = new Win();
  body = new El(this, 'body');
  activeElement: El | null = null;
  hidden = false; visibilityState = 'visible';
  createElement(tag: string) { return new El(this, tag.toLowerCase()); }
  createElementNS(_namespace: string, tag: string) { return new El(this, tag); }
  createComment(_text: string) { return new El(this, '#comment'); }
  createTextNode(text: string) { const node = new El(this, '#comment'); node.textContent = text; return node; }
  querySelectorAll(selector: string) { return this.body.querySelectorAll(selector); }
  querySelector(selector: string) { return this.body.querySelector(selector); }
  getElementById(id: string) { return this.body.all().find(node => node.attributes.id === id) ?? null; }
}
function el(document_: Doc, tag: string, attributes: Record<string, string> = {}, ...children: (El | string | null | undefined | false)[]): El {
  const node = document_.createElement(tag);
  for (const [name, value] of Object.entries(attributes)) node.setAttribute(name, value);
  node.append(...children);
  return node;
}
const settle = async () => { for (let i = 0; i < 20; i += 1) await new Promise(resolve => setImmediate(resolve)); };

// --- the bundle: real canvas modules around a board double ---------------
const stubs: Record<string, string> = {
  './board': `const f = () => globalThis.__app027;
    export const stackBoard = { canvas: () => f().canvas, group: work => f().groups.get(work) ?? null,
      findCard: id => { for (const group of f().groups.values()) { const card = group.cards.find(card => card.dataset.card === id); if (card) return { group, card, item: null }; } return null; },
      lift() {}, show: id => stackBoard.findCard(id)?.card ?? null, park: card => f().parked.append(card), pin() {}, changed: () => f().save(),
      member: () => f().member, flash() {}, announce: message => f().said.push(message), workOf: card => card.dataset.work ?? null, title: () => 'App' };
    export const canvasApi = () => f().canvas;
    export const ensureAppGroup = async (app, work) => { const group = f().groups.get(work); return group && group.app === app ? group : null; };
    export const rememberAppPlacement = () => {};
    export const isStandaloneWork = () => false;
    export const removeWork = () => 0;
    export const refreshGroupPresentation = async () => true;
    export const refreshGroupCapabilities = async () => true;
    export const runGroup = () => {};
    export const onLayoutSaved = listener => { f().viewsSave = listener; };
    export const setUniteHooks = hooks => { f().hooks = hooks; };
    export const isOnBoard = () => true;
    export const onBoardSettled = () => {};
    export const paneKind = kind => kind;
    export const itemKind = () => null;
    export const refreshZoomLabel = () => {};
    export const removeCards = () => {};
    export const removeUtilityItem = () => {};
    export const nudgeItems = (items, dx, dy) => { for (const item of items) { const state = f().canvas.getItemState(item); f().canvas.moveItemTo(item, state.x + dx, state.y + dy); } f().save(); };
    export const resetLayout = () => { f().hooks.arrange(); f().canvas.fitAll(); f().save(); };`,
  './render': `export const el = (...args) => globalThis.__app027.el(...args); export const announce = message => globalThis.__app027.said.push(message); export const originKind = () => '';`,
  './stacks': `export const releaseCards = () => []; export const stackCardsOf = () => null; export const collapseAll = () => false; export const dissolve = () => {}; export const expand = () => {}; export const isStackItem = () => false; export const shuffle = () => {}; export const stackOfItem = () => null; export const stackSelection = () => false;`,
  './library': `export const findApps = () => []; export const closeLibrary = () => {}; export const isLibraryOpen = () => false; export const toggleLibrary = () => {};`,
  './command-registry': `export const registerCommands = () => {};`,
  './slash': `export const registerCommands = () => {}; export const registerCompleter = () => {};`,
  './shortcut-tab': `export const openShortcuts = () => {};`,
  './widgets/index': `export const removeWidgets = () => false;`,
  './box-viewer': `export const isModalOpen = () => false;`,
  './notes': `export const isNoteItem = () => false; export const newNote = async () => ''; export const removeNoteItem = () => {};`,
  './timing': `export const toggleTimings = () => {};`,
  './address-chip': `export const primeAsk = () => {};`,
  './app-assistant': `export const showAppAssistant = () => {}; export const disposeAppAssistant = () => {};`,
  './shape': `export const addressOfWork = () => 'expenses';`,
  '../sharing/dialog': `export const dismissSharing = () => false; export const openSharing = () => {};`,
};
const admin = fileURLToPath(new URL('..', import.meta.url));
let bundle: Promise<string> | null = null;
function bundled(): Promise<string> {
  bundle ??= build({
    stdin: {
      contents: `export * as unite from './src/canvas/unite.ts'; export * as focus from './src/canvas/focus.ts'; export * as controls from './src/canvas/controls.ts';
        export * as layout from './src/canvas/layout.ts'; export { WidgetCanvas } from './src/canvas-vendor/index.ts';`,
      resolveDir: admin, loader: 'ts',
    },
    bundle: true, write: false, format: 'esm', platform: 'node', logLevel: 'silent',
    plugins: [{ name: 'app-027-board-double', setup(b) {
      b.onResolve({ filter: /.*/ }, args => (stubs[args.path] ? { path: args.path, namespace: 'double' } : null));
      b.onLoad({ filter: /.*/, namespace: 'double' }, args => ({ contents: stubs[args.path]!, loader: 'js' }));
    } }],
  }).then(result => result.outputFiles[0]!.text);
  return bundle;
}

const MEMBER = '0123456789abcdef';
const APP = 'aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee';
const EXPENSES = '11111111-2222-4333-8444-555555555555';
const TRAVEL = '22222222-2222-4333-8444-555555555555';
const UNITED = `forma.canvas.united.v1:${MEMBER}`;
let instance = 0;

/** One page load: a fresh document, canvas and controllers over `store` (this browser's saved layout). */
async function load(store: Map<string, string>, works: string[] = [EXPENSES, TRAVEL]) {
  const document_ = new Doc(), win = document_.defaultView;
  const shell = el(document_, 'div', { id: 'cv-shell' });
  const host = el(document_, 'main', { id: 'cv-canvas', 'data-member': MEMBER });
  const viewport = el(document_, 'div', { class: 'forma-canvas-viewport', 'data-forma-canvas-viewport': '' });
  viewport.clientWidth = 1600; viewport.clientHeight = 1000;
  const stage = el(document_, 'div'), zoomStatus = el(document_, 'button'), navigator = el(document_, 'div', { class: 'forma-canvas-navigator' });
  const navigatorItems = el(document_, 'div'), navigatorViewport = el(document_, 'div');
  navigator.append(navigatorItems, navigatorViewport); viewport.append(stage, zoomStatus, navigator); host.append(viewport);
  const tools = el(document_, 'div', { class: 'cv-tools' });
  const tool: Record<string, El> = {};
  for (const name of ['zoom-in', 'zoom-out', 'zoom-reset', 'fit', 'reset-layout']) { tool[name] = el(document_, 'button', { type: 'button', 'data-tool': name }); tools.append(tool[name]!); }
  const parked = el(document_, 'section', { id: 'cv-board', hidden: '' });
  shell.append(host, tools, parked); document_.body.append(shell);

  const said: string[] = [];
  const groups = new Map<string, any>();
  const part = (work: string, name: string, kind: string) => {
    const card = el(document_, 'article', { class: 'cv-card', 'data-card': `${name}-${work.slice(0, 4)}`, 'data-kind': kind, 'data-component': name, 'data-work': work });
    parked.append(card); return card;
  };
  const group = (work: string, title: string) => {
    const face = part(work, 'face', 'app'), total = part(work, 'total', 'summary'), claim = part(work, 'claim', 'form');
    const draft = el(document_, 'input', { type: 'text', name: 'value.amount' });
    const receipt = el(document_, 'details', { class: 'cv-receipt' }, 'Receipt 4f2a');
    claim.append(draft); total.append(receipt);
    const definition = { version: 1, description: 'Track team spending.', sections: [{ id: 'main', components: ['total'] }] };
    groups.set(work, { app: APP, work, title, cards: [face, total, claim], origins: [], canShare: false, canEditPresentation: false,
      presentation: JSON.stringify(definition), partLayout: '' });
    return { face, total, claim, draft, receipt };
  };
  const expenses = works.includes(EXPENSES) ? group(EXPENSES, 'Expenses') : null;
  if (works.includes(TRAVEL)) group(TRAVEL, 'Travel');

  const api = await import('data:text/javascript;base64,' + Buffer.from(`// load ${++instance}\n${await bundled()}`).toString('base64'));
  const state: any = { groups, parked, said, member: MEMBER, el, canvas: null, viewsSave: null, hooks: null, save: () => undefined };
  Object.assign(globalThis, {
    __app027: state, HTMLElement: El, document: document_, window: win,
    matchMedia: () => ({ matches: false }), requestAnimationFrame: (callback: (time: number) => void) => win.requestAnimationFrame(callback),
    cancelAnimationFrame: (id: number) => win.cancelAnimationFrame(id),
    localStorage: { getItem: (key: string) => store.get(key) ?? null, setItem: (key: string, value: string) => { store.set(key, value); }, removeItem: (key: string) => { store.delete(key); }, key: () => null, length: 0 },
  });
  const canvas = new api.WidgetCanvas({ viewport, stage, zoomStatus, navigator, navigatorItems, navigatorViewport } as any, {
    onCommit: () => state.save(), onChange: () => state.save(), onKeyboardNavigation: (message: string) => said.push(message),
  });
  state.canvas = canvas;
  // The board's save step (`saveSoon` in board.ts): asked for now, written once the page is idle.
  state.save = () => { state.dirty = true; };
  const write = () => { if (!state.dirty) return; state.dirty = false; state.viewsSave?.(); api.layout.saveCamera(canvas.getCamera()); };
  api.unite.startUnite(document_); api.focus.startFocus(document_); api.controls.startControls(document_);
  // What the board does once its first contents are in place: the saved app views, then the saved camera.
  await state.hooks.restore();
  const camera = api.layout.loadCamera();
  if (camera && stage.children.length) canvas.restoreCamera(camera);
  win.flush(); write();

  const item = (work: string): El | null => api.unite.appViewForWork(work)?.item ?? null;
  const box = (work: string) => { const s = canvas.getItemState(item(work)); return { x: s.x, y: s.y, width: s.width, height: s.height }; };
  const view = (work: string) => { const v = api.unite.appViewForWork(work); return v ? { ...box(work), mode: v.mode, top: v.top } : null; };
  const key = (target: Target, name: string, fields: Record<string, unknown> = {}) => target.dispatch('keydown', { key: name, code: name, ...fields });
  const pointer = (target: Target, type: string, x: number, y: number, fields: Record<string, unknown> = {}) =>
    target.dispatch(type, { pointerId: 7, pointerType: 'mouse', isPrimary: true, clientX: x, clientY: y, ...fields });
  const idle = async () => { await settle(); win.flush(); canvas.flushPendingChange(); write(); };
  return { api, document_, win, host, viewport, stage, tool, canvas, groups, said, store, expenses, item, box, view, key, pointer, idle,
    items: () => stage.children.filter(node => node.classList.contains('widget-instance')),
    stored: () => JSON.parse(store.get(UNITED) ?? '[]') as any[],
    snapshot: () => ({ expenses: view(EXPENSES), travel: view(TRAVEL), camera: canvas.getCamera() }) };
}
type Page = Awaited<ReturnType<typeof load>>;
const overlap = (a: { x: number; y: number; width: number; height: number }, b: typeof a) =>
  a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height;

/**
 * The one task, done with `how`: place Expenses, open it, move it by
 * (+32, +64), make it 32 narrower and 64 shorter, browse it one step and open
 * it again, pan, zoom in, fit, back to 100%, add Travel, then reset the
 * layout. Returns the geometry after each step.
 */
async function task(page: Page, how: 'pointer' | 'keyboard') {
  const { api, canvas, viewport, key, pointer, idle } = page;
  const steps: Record<string, any> = {};
  // Add: the Library's Add and `/app` both call this with no spot named.
  await api.unite.setAppView(APP, EXPENSES, 'face'); await idle();
  const item = page.item(EXPENSES)!;
  steps.card = page.view(EXPENSES);
  const handle = item.querySelector('.widget-drag-handle')!;
  assert.ok(handle, 'the app has a Move rail');

  // Open.
  if (how === 'pointer') item.querySelector('[data-app-view-mode="open"]')!.click();
  else {
    viewport.focus(); key(viewport, 'Enter');               // the nearest app becomes the active one
    assert.equal(canvas.activeItem(), item, 'Enter on the canvas selects the app');
    key(item, 'u');                                         // U opens it
  }
  await idle();
  steps.open = page.view(EXPENSES);

  // Move by (+32, +64) canvas units at 100%.
  canvas.resetZoom(); page.win.flush();
  if (how === 'pointer') {
    pointer(handle, 'pointerdown', 100, 100); pointer(handle, 'pointermove', 120, 130); pointer(handle, 'pointerup', 132, 164);
  } else {
    item.focus(); key(item, 'm');                           // M goes to the Move rail
    assert.equal(page.document_.activeElement, handle, 'M focuses the Move rail');
    key(handle, 'ArrowRight'); key(handle, 'ArrowRight');   // 16 each
    key(handle, 'ArrowDown', { shiftKey: true });           // 64
  }
  await idle();
  steps.moved = page.view(EXPENSES);

  // Resize by (-32, -64).
  const corner = item.querySelector('[data-unite-resize]')!;
  assert.equal(corner.hidden, false, 'an Open app shows its resize corner');
  if (how === 'pointer') {
    pointer(corner, 'pointerdown', 500, 500); pointer(page.document_, 'pointermove', 468, 436); pointer(page.document_, 'pointerup', 468, 436);
  } else {
    corner.focus();
    key(corner, 'ArrowLeft'); key(corner, 'ArrowLeft');     // 16 each
    key(corner, 'ArrowUp', { shiftKey: true });             // 64
  }
  await idle();
  steps.resized = page.view(EXPENSES);

  // Group: the app in Browse view, one component at a time, then Open again.
  if (how === 'pointer') item.querySelector('[data-app-view-mode="stack"]')!.click();
  else key(item, 'g', { code: 'KeyG', ctrlKey: true });     // Ctrl/Cmd + G
  await idle();
  const next = item.querySelector('[data-app-stack-step="1"]')!;
  if (how === 'keyboard') next.focus();
  next.click();                                             // a focused button's Enter or Space is its click
  await idle();
  steps.browse = page.view(EXPENSES);
  steps.browseItems = page.items().length;
  if (how === 'pointer') item.querySelector('[data-app-view-mode="open"]')!.click();
  else key(item, 'u');
  await idle();
  steps.reopened = page.view(EXPENSES);

  // Pan down one step, zoom in one step.
  const before = canvas.getCamera();
  if (how === 'pointer') viewport.dispatch('wheel', { deltaX: 0, deltaY: 64, deltaMode: 0, clientX: 800, clientY: 500 });
  else { viewport.focus(); key(viewport, 'ArrowDown'); }
  await idle();
  steps.pan = { x: canvas.getCamera().panX - before.panX, y: canvas.getCamera().panY - before.panY, zoom: canvas.getCamera().zoom / before.zoom };
  const centre = (camera: { panX: number; panY: number; zoom: number }) => ({ x: (800 - camera.panX) / camera.zoom, y: (500 - camera.panY) / camera.zoom });
  const held = centre(canvas.getCamera());
  if (how === 'pointer') page.tool['zoom-in']!.click();
  else key(viewport, '=', { code: 'Equal', ctrlKey: true });
  await idle();
  steps.zoom = { factor: canvas.getCamera().zoom / before.zoom, centreMoved: Math.hypot(centre(canvas.getCamera()).x - held.x, centre(canvas.getCamera()).y - held.y) };
  steps.afterCamera = page.view(EXPENSES);

  // Fit, then 100%.
  if (how === 'pointer') page.tool.fit!.click();
  else key(viewport, '!', { code: 'Digit1', shiftKey: true });
  await idle();
  steps.fit = canvas.getCamera();
  if (how === 'pointer') page.tool['zoom-reset']!.click();
  else key(viewport, ')', { code: 'Digit0', shiftKey: true });
  await idle();
  steps.reset = canvas.getCamera();

  // Add a second app with no spot named.
  await api.unite.setAppView(APP, TRAVEL, 'face'); await idle();
  steps.added = { expenses: page.box(EXPENSES), travel: page.box(TRAVEL), items: page.items().length };

  // Reset layout.
  if (how === 'keyboard') page.tool['reset-layout']!.focus();
  page.tool['reset-layout']!.click();
  await idle();
  steps.end = page.snapshot();
  steps.stored = page.stored();
  return steps;
}

test('pan, zoom, move, resize, group, fit, reset and a non-obscuring add work on one app layout, in numbers (APP-027)', async () => {
  const page = await load(new Map());
  try {
    const steps = await task(page, 'pointer');
    // Add: the first app takes the first free place, as an App Card.
    assert.deepEqual(steps.card, { x: 64, y: 64, width: 400, height: 300, mode: 'face', top: 0 });
    // Open: the same item grows in place.
    assert.deepEqual(steps.open, { x: 64, y: 64, width: 1240, height: 680, mode: 'open', top: 0 });
    // Move: the drag's distance, nothing else.
    assert.deepEqual(steps.moved, { ...steps.open, x: 96, y: 128 });
    // Resize: the corner's distance, the place unchanged.
    assert.deepEqual(steps.resized, { ...steps.moved, width: 1208, height: 616 });
    // Group: Browse is the same one item at the same place, showing the next component.
    assert.equal(steps.browseItems, 1, 'an app is one canvas item in every view');
    assert.deepEqual(steps.browse, { x: 96, y: 128, width: 460, height: 620, mode: 'stack', top: 1 });
    // Open again: the size the member chose is back.
    assert.deepEqual(steps.reopened, { ...steps.resized, top: 1 });
    // Pan and zoom move the camera, never an app.
    assert.deepEqual(steps.pan, { x: 0, y: -64, zoom: 1 });
    assert.equal(steps.zoom.factor, 1.25);
    assert.ok(steps.zoom.centreMoved < 1e-9, 'zoom keeps the middle of the canvas in place');
    assert.deepEqual(steps.afterCamera, steps.reopened);
    // Fit: every app is wholly inside the window.
    for (const box of [steps.added.expenses]) {
      const camera = steps.fit;
      assert.ok(camera.panX + box.x * camera.zoom >= 0 && camera.panX + (box.x + box.width) * camera.zoom <= 1600, 'fit shows the app left to right');
      assert.ok(camera.panY + box.y * camera.zoom >= 0 && camera.panY + (box.y + box.height) * camera.zoom <= 1000, 'fit shows the app top to bottom');
    }
    assert.equal(steps.reset.zoom, 1);
    // Add: Travel goes under Expenses with the usual gap, covering nothing. (It used to land at y 484, on top of Expenses.)
    assert.deepEqual(steps.added.travel, { x: 64, y: 792, width: 400, height: 300 });
    assert.equal(overlap(steps.added.expenses, steps.added.travel), false);
    assert.equal(steps.added.items, 2);
    // Reset layout: both apps back in rows from the corner, modes and sizes kept, all in view.
    assert.deepEqual(steps.end.expenses, { x: 64, y: 64, width: 1208, height: 616, mode: 'open', top: 1 });
    assert.deepEqual(steps.end.travel, { x: 64, y: 728, width: 400, height: 300, mode: 'face', top: 0 });
    // The saved layout is those numbers.
    assert.deepEqual(steps.stored.map((row: any) => [row.work, row.mode, row.x, row.y, row.width, row.height, row.top]),
      [[EXPENSES, 'open', 64, 64, 1208, 616, 1], [TRAVEL, 'face', 64, 728, 1240, 680, 0]]);
    // Group: every component of the app is inside its one item, and nothing takes one out.
    const item = page.item(EXPENSES)!;
    assert.ok(page.groups.get(EXPENSES).cards.every((card: El) => item.contains(card)));
    assert.equal(page.api.unite.splitFromItem(item), 'Apps stay together. Choose Card, Browse or Open view.');
  } finally { page.canvas.dispose(); }
});

test('the keyboard alone does the same task and ends on the same layout and saved state (APP-027)', async () => {
  const byPointer = await load(new Map());
  let pointerSteps: any;
  try { pointerSteps = await task(byPointer, 'pointer'); } finally { byPointer.canvas.dispose(); }
  const page = await load(new Map());
  try {
    const steps = await task(page, 'keyboard');
    for (const name of ['card', 'open', 'moved', 'resized', 'browse', 'browseItems', 'reopened', 'pan', 'afterCamera', 'added', 'end', 'stored']) {
      assert.deepEqual(steps[name], pointerSteps[name], `${name}: the keyboard and the pointer agree`);
    }
    assert.equal(steps.zoom.factor, 1.25);
    assert.deepEqual(steps.fit, pointerSteps.fit);
    assert.deepEqual(steps.reset, pointerSteps.reset);
    // What a screen reader is told along the way.
    assert.ok(page.said.includes('Expenses is on your canvas in Open view.'));
    assert.ok(page.said.includes('Expenses is 1224 wide and 680 tall.'));
    assert.ok(page.said.includes('Expenses is 1208 wide and 616 tall.'));
    assert.ok(page.said.includes('Expenses is on your canvas in Browse view.'));
    // The resize corner says what it is and how to use it.
    const corner = page.item(EXPENSES)!.querySelector('[data-unite-resize]')!;
    assert.equal(corner.tag, 'button');
    assert.equal(corner.getAttribute('aria-label'), 'Resize the app');
    assert.equal(corner.title, 'Drag to resize this app, or press the arrow keys');
  } finally { page.canvas.dispose(); }
});

test('arrow keys on the resize corner resize an Open app, stop at its limits and never move it (APP-027)', async () => {
  const page = await load(new Map());
  try {
    await page.api.unite.setAppView(APP, EXPENSES, 'open'); await page.idle();
    const item = page.item(EXPENSES)!, corner = item.querySelector('[data-unite-resize]')!;
    const start = page.box(EXPENSES);
    corner.focus();
    const event = page.key(corner, 'ArrowRight');
    assert.equal(event.defaultPrevented, true, 'the page does not scroll');
    assert.deepEqual(page.box(EXPENSES), { ...start, width: start.width + 16 });
    page.key(corner, 'ArrowDown', { shiftKey: true });
    assert.deepEqual(page.box(EXPENSES), { ...start, width: start.width + 16, height: start.height + 64 });
    assert.deepEqual(page.stored().map(row => [row.width, row.height]), [[1256, 744]], 'the new size is saved');
    // Growing to the window's size would push the corner past the window's edge. The canvas
    // pans just enough to keep the corner in view, and the app itself stays where it is.
    const cornerOnScreen = () => { const camera = page.canvas.getCamera(), box = page.box(EXPENSES);
      return { x: camera.panX + (box.x + box.width) * camera.zoom, y: camera.panY + (box.y + box.height) * camera.zoom }; };
    for (let press = 0; press < 8; press += 1) { page.key(corner, 'ArrowRight', { shiftKey: true }); page.key(corner, 'ArrowDown', { shiftKey: true }); }
    assert.deepEqual(page.box(EXPENSES), { ...start, width: 1600, height: 1000 }, 'as large as the window, and not moved');
    assert.deepEqual(cornerOnScreen(), { x: 1600 - 16, y: 1000 - 56 }, 'the corner is still inside the window');
    // The smallest app is 320 by 280; the keys stop there and say so.
    for (let press = 0; press < 40; press += 1) { page.key(corner, 'ArrowLeft', { shiftKey: true }); page.key(corner, 'ArrowUp', { shiftKey: true }); }
    assert.deepEqual(page.box(EXPENSES), { ...start, width: 320, height: 280 });
    assert.equal(page.said.at(-1), 'Expenses cannot change size any further that way.');
    // Keys that are not arrows, and arrows with Ctrl, Cmd or Alt, are left alone.
    assert.equal(page.key(corner, 'ArrowRight', { ctrlKey: true }).defaultPrevented, false);
    assert.equal(page.key(corner, 'a').defaultPrevented, false);
    assert.deepEqual(page.box(EXPENSES), { ...start, width: 320, height: 280 });
    // Card and Browse have one size: the corner is hidden and the function refuses.
    await page.api.unite.setAppView(APP, EXPENSES, 'face'); await page.idle();
    assert.equal(corner.hidden, true);
    assert.equal(page.api.unite.resizeAppViewBy(item, 16, 0), null);
    assert.deepEqual(page.box(EXPENSES), { ...start, width: 400, height: 300 });
  } finally { page.canvas.dispose(); }
});

test('the Focus view walks the same components by keyboard, keeps a draft and leaves the layout alone (APP-027)', async () => {
  const page = await load(new Map());
  try {
    const { api, canvas, viewport, key } = page;
    await api.unite.setAppView(APP, EXPENSES, 'face'); await page.idle();
    const item = page.item(EXPENSES)!, parts = page.expenses!;
    const before = page.view(EXPENSES), camera = canvas.getCamera();
    // In Card view the components are not shown; Focus is the structured way in.
    assert.ok(item.querySelector('[data-app-view-parking]')!.contains(parts.claim));
    viewport.focus(); key(viewport, 'Enter');
    assert.equal(canvas.activeItem(), item);
    key(item, 'f');                                         // F opens the Focus view
    const dialog = page.document_.getElementById('cv-focus')!;
    assert.equal(api.focus.isFocusOpen(), true);
    assert.equal(dialog.hidden, false);
    assert.equal(dialog.getAttribute('role'), 'dialog'); assert.equal(dialog.getAttribute('aria-modal'), 'true');
    assert.equal(page.host.inert, true, 'the canvas behind is inert');
    const stage = dialog.querySelector('[data-focus-stage]')!;
    const shown = () => stage.children[0]!;
    const position = () => dialog.querySelector('[data-focus-pos]')!.textContent;
    assert.equal(shown(), parts.face); assert.equal(position(), '1 / 3');
    // → walks the app's components in order: the very nodes the canvas holds, not copies.
    key(dialog, 'ArrowRight'); assert.equal(shown(), parts.total); assert.equal(position(), '2 / 3');
    assert.ok(shown().contains(parts.receipt), 'the receipt comes with its component');
    key(dialog, 'ArrowRight'); assert.equal(shown(), parts.claim); assert.equal(position(), '3 / 3');
    parts.draft.value = '86.00';                            // typed in Focus
    key(dialog, 'ArrowRight'); assert.equal(shown(), parts.face, 'the walk wraps');
    key(dialog, 'ArrowLeft'); assert.equal(shown(), parts.claim);
    assert.ok(page.said.some(message => /card 3 of 3\.$/.test(message)), 'each step is announced');
    // The canvas keys rest while Focus is open.
    key(dialog, ')', { code: 'Digit0', shiftKey: true }); key(dialog, 'u');
    assert.deepEqual(page.view(EXPENSES), before);
    // Esc returns to the canvas: the same item, place, size and camera.
    key(dialog, 'Escape');
    assert.equal(api.focus.isFocusOpen(), false); assert.equal(dialog.hidden, true); assert.equal(page.host.inert, false);
    assert.ok(item.contains(parts.claim), 'the component is back inside its app');
    assert.deepEqual(page.view(EXPENSES), before); assert.deepEqual(canvas.getCamera(), camera);
    assert.equal(page.items().length, 1);
    // The Open view shows that same field with what was typed in Focus.
    key(item, 'u'); await page.idle();
    assert.equal(page.view(EXPENSES)!.mode, 'open');
    const field = item.querySelector('[data-app-view-open]')!.querySelector('input');
    assert.equal(field, parts.draft); assert.equal(field!.value, '86.00');
  } finally { page.canvas.dispose(); }
});

test('a reload restores the layout, the views and the camera, and only for apps the member may still open (APP-027)', async () => {
  const store = new Map<string, string>();
  const first = await load(store);
  let end: any;
  try {
    await task(first, 'keyboard');
    // Leave the canvas somewhere particular: Travel moved and in Browse, zoomed and panned.
    await first.api.unite.setAppView(APP, TRAVEL, 'stack', { focus: false }); await first.idle();
    const handle = first.item(TRAVEL)!.querySelector('.widget-drag-handle')!;
    first.item(TRAVEL)!.focus(); first.key(handle, 'ArrowRight', { shiftKey: true });
    first.canvas.zoomBy(1.25); first.canvas.panBy(-120, 40); await first.idle();
    end = first.snapshot();
    assert.deepEqual(end.travel, { x: 128, y: 728, width: 460, height: 620, mode: 'stack', top: 0 });
    assert.notEqual(end.camera.zoom, 1);
  } finally { first.canvas.dispose(); }

  // Reload: a new document, canvas and controllers; only this browser's storage carries over.
  const again = await load(store);
  try {
    assert.deepEqual(again.snapshot(), end);
    assert.equal(again.items().length, 2);
    const item = again.item(EXPENSES)!;
    assert.ok(again.groups.get(EXPENSES).cards.every((card: El) => item.contains(card)), 'the app is whole again');
    // Back to Open, Travel keeps the Open size it never changed.
    await again.api.unite.setAppView(APP, TRAVEL, 'open', { focus: false }); await again.idle();
    assert.deepEqual(again.box(TRAVEL), { x: 128, y: 728, width: 1240, height: 680 });
  } finally { again.canvas.dispose(); }

  // Reload once more, now without Travel on the page (the member can no longer open it).
  const kept = JSON.parse(store.get(UNITED)!).find((row: any) => row.work === TRAVEL);
  const without = await load(store, [EXPENSES]);
  try {
    assert.equal(without.items().length, 1, 'nothing is drawn for an app the page did not authorize');
    assert.equal(without.item(TRAVEL), null);
    assert.deepEqual(without.view(EXPENSES), end.expenses);
    assert.deepEqual(without.stored().find(row => row.work === TRAVEL), kept, 'its place is kept in case it comes back');
  } finally { without.canvas.dispose(); }
});

test('a new app never lands on another one, wherever the others are (APP-027)', async () => {
  const { freeSpot } = await import('../src/canvas/page.ts');
  const card = { width: 400, height: 300 };
  assert.deepEqual(freeSpot([], card, 1536), { x: 64, y: 64 }, 'an empty canvas starts at the corner');
  // Two cards, the first then taken off: the next one used to land exactly on the one left at y 484.
  assert.deepEqual(freeSpot([{ x: 64, y: 484, ...card }], card, 1536), { x: 64, y: 64 });
  // A row fills left to right, then wraps under the tallest thing in it.
  const row = [{ x: 64, y: 64, ...card }, { x: 512, y: 64, ...card }, { x: 960, y: 64, width: 400, height: 500 }];
  assert.deepEqual(freeSpot(row.slice(0, 1), card, 1536), { x: 512, y: 64 });
  assert.deepEqual(freeSpot(row.slice(0, 2), card, 1536), { x: 960, y: 64 });
  assert.deepEqual(freeSpot(row, card, 1536), { x: 64, y: 412 });
  // Things dragged far up or left take no room; bad numbers are ignored.
  assert.deepEqual(freeSpot([{ x: -900, y: -900, ...card }, { x: Number.NaN, y: 0, ...card }], card, 1536), { x: 64, y: 64 });
  // Something wider than the window still gets a place of its own.
  assert.deepEqual(freeSpot([{ x: 64, y: 64, ...card }], { width: 2400, height: 300 }, 1536), { x: 64, y: 412 });
  // Many layouts: the answer never touches anything and keeps the gap.
  let seed = 27;
  const random = () => { seed = (seed * 1103515245 + 12345) % 2147483648; return seed / 2147483648; };
  for (let round = 0; round < 300; round += 1) {
    const taken = Array.from({ length: 1 + Math.floor(random() * 12) }, () => ({
      x: Math.round(random() * 2400 - 400), y: Math.round(random() * 2400 - 400), width: 280 + Math.round(random() * 960), height: 220 + Math.round(random() * 700) }));
    const size = { width: 280 + Math.round(random() * 960), height: 220 + Math.round(random() * 500) };
    const spot = freeSpot(taken, size, 1536);
    assert.ok(spot.x >= 64 && spot.y >= 64);
    for (const box of taken) {
      assert.equal(overlap({ x: spot.x - 48, y: spot.y - 48, width: size.width + 96, height: size.height + 96 }, box), false, `round ${round}`);
    }
  }
});
