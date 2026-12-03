// APP-026: the command lane is inert unless a command matches. An unknown
// `/name` creates nothing and sends nothing but the read of the member's own
// commands; navigating to an app (`/expenses`, `/app:expenses`, an alias,
// typed and run with Enter or picked from the menu) places it without any
// model or write request, and names the same app id as its Library row;
// and keys typed in a note or a formula field never reach the canvas keys, so
// typing there does not open the pane, switch tools or start Ask.
import assert from 'node:assert/strict';
import { test } from 'node:test';

const EXPENSE_APP = '00000000-0000-4000-8000-000000001681';
const PTO_APP = '00000000-0000-4000-8000-000000001701';
const SAVED_APP = '00000000-0000-4000-8000-0000000000a1';
const SAVED_WORK = '00000000-0000-4000-8000-0000000000a2';
const SERVER = {
  commands: [
    { slug: 'expenses', aliases: ['expense', 'claim'], title: 'Expenses', purpose: 'File and decide expenses', kind: 'library', app_id: EXPENSE_APP, record: true,
      hint: 'file a claim or approve one', examples: ['/expenses'] },
    { slug: 'time-off', aliases: ['pto'], title: 'Time off', purpose: 'Book time off', kind: 'library', app_id: PTO_APP, record: true, hint: 'dates and reason', examples: ['/time-off'] },
    { slug: 'big-claims', aliases: [], title: 'Big claims', purpose: 'Saved app: Big claims', kind: 'saved', app_id: SAVED_APP, work_id: SAVED_WORK, record: true,
      hint: 'what to show', examples: ['/big-claims'] },
  ],
};

/** Every request the page sends, as `METHOD url`; only the commands read is answered. */
const sent: string[] = [];
function installFetch(): void {
  (globalThis as { fetch?: unknown }).fetch = async (url: string, init?: { method?: string }) => {
    sent.push(`${(init?.method ?? 'GET').toUpperCase()} ${url}`);
    if (url === '/v1/commands') return { ok: true, json: async () => SERVER };
    return { ok: false, status: 500, json: async () => ({}) };
  };
}

const ran: string[] = [];
async function seeded() {
  installFetch();
  const registry = await import('../src/canvas/command-registry.ts');
  const slash = await import('../src/canvas/slash.ts');
  const library = await import('../src/canvas/library.ts');
  const widgets = await import('../src/canvas/widgets/index.ts');
  const spy = (slug: string) => ({ slug, aliasOf: 'widget', title: slug, purpose: `A ${slug}`, run: (text: string) => { ran.push(`${slug}:${text}`); } });
  registry.registerCommands([
    library.APPS_COMMAND, library.CARD_COMMAND, library.APP_COMMAND, library.FOCUS_COMMAND,
    widgets.WIDGET_VERB, spy('weather'), spy('calculator'), spy('clock'), { ...spy('note'), aliases: ['notes'] },
    { slug: 'folder', aliases: ['storage', 'box'], title: 'Make an app from a folder', purpose: 'Formation builds an app from a folder', run: (text: string) => { ran.push(`folder:${text}`); } },
    slash.COMMANDS,
  ]);
  registry.setAddresses(slash.parseCommands(SERVER).map(slash.serverAddress));
  const placed: string[] = [];
  slash.setAppPlacer(async (address) => { placed.push(address.slug); return true; });
  return { registry, slash, placed };
}

test('an unknown command creates nothing and sends nothing but the read of the member\'s commands (APP-026)', async () => {
  const { registry, slash, placed } = await seeded();
  const messages: string[] = [];
  const report = (message: string) => { messages.push(message); };
  sent.length = 0;
  ran.length = 0;
  const unknown = ['/teapot', '/teapot build me an expense tracker', '/crm add Acme as a customer', '/app:nosuch', '/app:nosuch file $40', '/teapot:x hello', '/expensesx'];
  for (const text of unknown) await slash.runSlash(text, report);
  assert.deepEqual(placed, [], 'nothing was placed');
  assert.deepEqual(ran, [], 'no widget, note or folder was made');
  assert.ok(sent.every((request) => request === 'GET /v1/commands'), `only the commands read: ${sent.join(', ')}`);
  assert.equal(messages.length, unknown.length, 'one plain answer per unknown command');
  for (const [i, text] of unknown.entries()) {
    const name = text.slice(1).split(/\s/)[0]!.toLowerCase();
    assert.equal(registry.findCommand(name), undefined, name);
    assert.equal(messages[i], `There is no /${name} command. Type / to see yours, or /commands for the list.`);
  }
  // Text that is not a command name is answered, never sent anywhere.
  await slash.runSlash('/ ', report);
  await slash.runSlash('/!!', report);
  assert.deepEqual(messages.slice(-2), ['Type / to see your commands.', 'Type / to see your commands.']);
  // An unknown widget kind makes no widget.
  await slash.runSlash('/widget teapot', report);
  assert.match(messages.at(-1) ?? '', /There is no teapot widget/);
  assert.deepEqual(ran, []);
  assert.ok(sent.every((request) => request === 'GET /v1/commands'));
});

test('the bar\'s submit sends an unknown /command to the slash lane, never to the action path or the model (APP-026)', async () => {
  const { slash, placed } = await seeded();
  const actions = await import('../src/canvas/actions.ts');
  (globalThis as { document?: unknown }).document = { getElementById: () => null };
  sent.length = 0;
  const messages: string[] = [];
  await actions.submitUtterance('/teapot build me a customer tracker', (message) => { messages.push(message); });
  assert.deepEqual(messages, ['There is no /teapot command. Type / to see yours, or /commands for the list.']);
  assert.deepEqual(placed, []);
  assert.ok(sent.every((request) => request === 'GET /v1/commands'), `no compose, act or ask request: ${sent.join(', ')}`);
  void slash;
});

test('navigating to an app by slash form places it, names the Library row\'s app id and invokes no model (APP-026)', async () => {
  const { registry, slash, placed } = await seeded();
  sent.length = 0;
  const report = () => undefined;
  for (const text of ['/expenses', '/expense', '/claim', '/app:expenses', '/app:expense', '/pto', '/time-off']) await slash.runSlash(text, report);
  assert.deepEqual(placed, ['expenses', 'expenses', 'expenses', 'expenses', 'expenses', 'time-off', 'time-off']);
  // Every form names the same stable app id.
  for (const name of ['expenses', 'expense', 'claim', 'app:expenses', 'app:expense']) {
    assert.equal((registry.findCommand(name) as { app?: string } | undefined)?.app, EXPENSE_APP, name);
  }
  // The Library row (the click path) reads the same address, so a click places the same app id:
  // its row, and a row rendered before a rename, both resolve to app `…1681`.
  const { rowAddress } = await import('../src/canvas/library.ts');
  assert.equal(rowAddress({ slug: 'expenses', work: 'seeded' }, registry.addressList())?.app, EXPENSE_APP);
  assert.equal(rowAddress({ slug: 'expense', work: 'seeded' }, registry.addressList())?.app, EXPENSE_APP);
  assert.equal(rowAddress({ slug: 'time-off', work: 'seeded' }, registry.addressList())?.app, PTO_APP);
  assert.ok(sent.every((request) => request === 'GET /v1/commands'), `no compose, act or ask request: ${sent.join(', ')}`);
});

/** A small fake DOM for the bar's command menu (`startSlash`): ids, attributes, children, listeners. */
class Node_ {
  attributes = new Map<string, string>();
  dataset: Record<string, string> = {};
  children: Node_[] = [];
  listeners = new Map<string, ((event: unknown) => void)[]>();
  hidden = false;
  value = '';
  text = '';
  constructor(public owner: Doc_, public tagName = 'div') {}
  get textContent(): string { return this.text + this.children.map((child) => child.textContent).join(''); }
  setAttribute(name: string, value: string) {
    if (name === 'hidden') this.hidden = true;
    this.attributes.set(name, value);
    if (name === 'id') this.owner.ids.set(value, this);
  }
  getAttribute(name: string) { return this.attributes.get(name) ?? null; }
  removeAttribute(name: string) { this.attributes.delete(name); }
  append(...nodes: (Node_ | string)[]) { for (const node of nodes) this.children.push(typeof node === 'string' ? this.owner.createTextNode(node) : node); }
  replaceChildren(...nodes: Node_[]) { this.children = []; this.append(...nodes); }
  addEventListener(type: string, listener: (event: unknown) => void) { this.listeners.set(type, [...(this.listeners.get(type) ?? []), listener]); }
  dispatch(type: string, extra: Record<string, unknown> = {}) {
    const event = { type, target: this, defaultPrevented: false, shiftKey: false, preventDefault() { this.defaultPrevented = true; }, stopPropagation() {}, ...extra };
    for (const listener of this.listeners.get(type) ?? []) listener(event);
    return event;
  }
  focus() { this.owner.activeElement = this; }
  setSelectionRange() {}
  scrollIntoView() {}
  all(): Node_[] { return [this, ...this.children.flatMap((child) => child.all())]; }
  querySelectorAll(selector: string) {
    const attr = selector.match(/^\[([a-z-]+)="([^"]*)"\]$/);
    return this.all().slice(1).filter((node) => Boolean(attr && node.attributes.get(attr[1]!) === attr[2]));
  }
}
class Doc_ {
  ids = new Map<string, Node_>();
  activeElement: Node_ | null = null;
  createElement(tag: string) { return new Node_(this, tag); }
  createTextNode(text: string) { const node = new Node_(this, '#text'); node.text = text; return node; }
  getElementById(id: string) { return this.ids.get(id) ?? null; }
}

test('Enter on a typed alias and a pick from the command menu place the same app id, with no model request (APP-026)', async () => {
  const { slash, placed } = await seeded();
  const doc = new Doc_();
  const form = doc.createElement('form');
  form.setAttribute('id', 'intent-form');
  const input = doc.createElement('input');
  input.setAttribute('id', 'intent-input');
  // The page's submit runs the bar's text through the slash lane, as `actions.submitUtterance` does.
  const runs: Promise<void>[] = [];
  const submitted: string[] = [];
  (form as unknown as { requestSubmit: () => void }).requestSubmit = () => {
    submitted.push(input.value);
    form.dispatch('submit');
    runs.push(slash.runSlash(input.value.trim(), () => undefined));
  };
  slash.startSlash(doc as unknown as Document);
  const type = async (text: string) => {
    input.value = text;
    input.dispatch('input');
    await slash.ensureCommands();
    await new Promise((resolve) => setTimeout(resolve, 0));
  };
  sent.length = 0;
  placed.length = 0;
  // Enter on each fully typed alias runs it as typed.
  for (const text of ['/claim', '/expense', '/app:expense', '/pto']) {
    await type(text);
    const enter = input.dispatch('keydown', { key: 'Enter' });
    assert.equal(enter.defaultPrevented, true, `${text}: Enter is taken by the menu`);
  }
  await Promise.all(runs);
  assert.deepEqual(submitted, ['/claim', '/expense', '/app:expense', '/pto']);
  assert.deepEqual(placed, ['expenses', 'expenses', 'expenses', 'time-off']);
  // A click (mousedown) on the menu's Expenses row fills its canonical name; submitting it places the same app.
  await type('/exp');
  const row = input.owner.getElementById('cv-slash') ?? null;
  const option = row?.querySelectorAll('[role="option"]').find((node) => node.textContent.startsWith('/expenses'));
  assert.ok(option, 'the menu lists /expenses');
  option!.dispatch('mousedown');
  assert.equal(input.value, '/expenses ');
  (form as unknown as { requestSubmit: () => void }).requestSubmit();
  await Promise.all(runs);
  assert.deepEqual(placed, ['expenses', 'expenses', 'expenses', 'time-off', 'expenses']);
  assert.ok(sent.every((request) => request === 'GET /v1/commands'), `no compose, act or ask request: ${sent.join(', ')}`);
});

/** A minimal element for the canvas keys: a tag, an optional parent, and `matches` over tag lists. */
type El = { tagName: string; parent?: El; attributes: Record<string, string>; matches: (selector: string) => boolean };
function element(tagName: string, attributes: Record<string, string> = {}, parent?: El): El {
  return {
    tagName, parent, attributes,
    matches(selector: string) {
      return selector.split(',').some((part) => {
        const one = part.trim();
        if (one === tagName) return true;
        const attr = one.match(/^\[([a-z-]+)(?:='([^']*)')?\](?::not\(\[[a-z-]+='false'\]\))?$/);
        return Boolean(attr && attr[1]! in attributes && (attr[2] === undefined || attributes[attr[1]!] === attr[2]) && attributes[attr[1]!] !== 'false');
      });
    },
  };
}

test('keys typed in a note or a formula field never reach the canvas keys (APP-026)', async () => {
  const intent = { value: '', focus() {}, setSelectionRange() {}, dispatchEvent() { return true; } };
  const doc = {
    getElementById: (id: string) => (id === 'intent-input' ? intent : null),
    querySelector: () => null,
    querySelectorAll: () => [],
    activeElement: null,
  };
  (globalThis as { document?: unknown }).document = doc;
  (globalThis as { matchMedia?: unknown }).matchMedia = () => ({ matches: false });
  const controls = await import('../src/canvas/controls.ts');
  controls.startControls(doc as unknown as Document);
  const board = element('div', { class: 'forma-canvas-viewport' });
  const card = element('article', { 'data-kind': 'note' }, board);
  const note = element('textarea', { 'data-note-body': '' }, card);
  const noteTitle = element('input', { 'data-note-title': '' }, card);
  const formula = element('input', { 'aria-label': 'Formula' }, element('div', { class: 'cv-calculator' }, board));
  const editable = element('div', { contenteditable: 'true' }, board);
  const path = (target: El) => { const nodes: El[] = []; for (let node: El | undefined = target; node; node = node.parent) nodes.push(node); return nodes; };
  const key = (target: El, name: string, shiftKey = false) => {
    const event = {
      key: name, code: name === '?' ? 'Slash' : '', target, defaultPrevented: false, isComposing: false, shiftKey, metaKey: false, ctrlKey: false, altKey: false,
      composedPath: () => path(target), preventDefault() { this.defaultPrevented = true; }, stopPropagation() {}, stopImmediatePropagation() {},
    };
    controls.onKey(event as unknown as KeyboardEvent);
    return event.defaultPrevented;
  };
  // The canvas's single-letter keys, `?` (Ask), `/` and the edit keys, typed in each field.
  const keys: [string, boolean][] = [['/', false], ['?', true], ['l', false], ['v', false], ['h', false], ['f', false], ['u', false], ['Delete', false], ['Backspace', false], ['Enter', false], ['ArrowLeft', false]];
  for (const field of [note, noteTitle, formula, editable]) {
    for (const [name, shift] of keys) assert.equal(key(field, name, shift), false, `${field.tagName} ${name}`);
  }
  assert.equal(intent.value, '', 'Ask was not started from a note or a formula');
  // The same `?` on the canvas itself starts Ask, so the keys are wired.
  assert.equal(key(board, '?', true), true);
  assert.equal(intent.value, '? ');
  // Positive controls: on the canvas each single-letter key is taken (`l` twice leaves the pane as it was).
  // `/`, Delete, Backspace, Enter and ← are taken on the canvas only with a card selected, so above they
  // show only that a field keeps them.
  for (const name of ['l', 'l', 'v', 'h', 'f', 'u']) assert.equal(key(board, name), true, `board ${name}`);
});
