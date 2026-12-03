// APP-030: a server-rendered form is one command whichever way it is sent.
// Before the page's script runs, the browser posts the form (the route's form
// parse); once the page is active, `commandRequest` builds the JSON request
// from the same form and `postCommand` sends it under the same key. The form
// parity vector (`FORM_PARITY` in app/src/storage/command_qualification.rs)
// holds three forms of a general definition and the one `command_request`
// each must become. The Rust unit tests hold the route's form parse to that
// request, this file holds the canvas client to it, and the command campaign
// commits it both ways on PostgreSQL. Here too: the controls the submit
// handlers freeze while a command is unresolved keep their values in the
// request, so a retry sends the same bytes.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';

type Control = { name: string; type: 'hidden' | 'text' | 'checkbox' | 'select'; value?: string; json?: unknown; checked?: boolean; disabled?: boolean };
type Case = { name: string; command: string; controls: Control[]; request: Record<string, unknown> };
type Vector = { app: string; work: string; cases: Case[] };

// `commandRequest` tells controls apart with `instanceof`; these stand in for
// the two DOM classes it names.
class FakeInput {
  type = 'text'; name = ''; value = ''; checked = false; disabled = false;
  dataset: Record<string, string | undefined> = {};
}
class FakeSelect {
  name = ''; value = ''; disabled = false;
  dataset: Record<string, string | undefined> = {};
}
Object.assign(globalThis, { HTMLInputElement: FakeInput, HTMLSelectElement: FakeSelect });

const { commandRequest, freezeControls, thawControls } = await import('../src/canvas/commands.ts');

const source = readFileSync(new URL('../../src/storage/command_qualification.rs', import.meta.url), 'utf8');
const between = source.slice(source.indexOf('// FORM-PARITY-VECTOR-BEGIN'), source.indexOf('// FORM-PARITY-VECTOR-END'));
const literal = between.match(/r##"([\s\S]*)"##;/);
assert.ok(literal, 'the vector literal is between its markers');
const vector = JSON.parse(literal[1]!) as Vector;

type FakeControl = FakeInput | FakeSelect;
type FakeForm = HTMLFormElement & { controls: FakeControl[] };

/** The form as the server renders it, holding what the member typed. */
function formOf(case_: Case): FakeForm {
  const controls: FakeControl[] = case_.controls.map((control) => {
    const value = control.json === undefined ? control.value ?? '' : JSON.stringify(control.json);
    if (control.type === 'select') return Object.assign(new FakeSelect(), { name: control.name, value, disabled: control.disabled === true });
    return Object.assign(new FakeInput(), { name: control.name, value, type: control.type, checked: control.checked === true, disabled: control.disabled === true });
  });
  const elements = Object.assign([...controls], { namedItem: (name: string) => controls.find((control) => control.name === name) ?? null });
  return {
    controls,
    elements,
    dataset: { command: case_.command },
    action: `/v1/work/${vector.app}/${vector.work}/commands/${case_.command}`,
    querySelectorAll: () => controls,
  } as unknown as FakeForm;
}

test('the vector holds the three general forms', () => {
  assert.deepEqual(vector.cases.map((case_) => [case_.name, case_.command]), [
    ['create_all_kinds', 'log'],
    ['create_empties', 'log'],
    ['update_revise', 'revise'],
  ]);
});

for (const case_ of vector.cases) {
  test(`${case_.name}: the activated page builds the request the posted form becomes`, () => {
    assert.deepEqual(commandRequest(formOf(case_), vector.app, vector.work), case_.request);
  });

  test(`${case_.name}: frozen controls keep their values, so a retry sends the same bytes`, () => {
    const form = formOf(case_);
    const before = JSON.stringify(commandRequest(form, vector.app, vector.work));
    const offered = form.controls.filter((control) => control.disabled);
    // What both submit handlers do before they send, and again on a retry.
    freezeControls(form);
    assert.ok(form.controls.every((control) => control.disabled), 'every control is frozen');
    assert.equal(JSON.stringify(commandRequest(form, vector.app, vector.work)), before);
    assert.deepEqual(commandRequest(form, vector.app, vector.work), case_.request);
    freezeControls(form);
    assert.equal(JSON.stringify(commandRequest(form, vector.app, vector.work)), before);
    // A control the server rendered disabled is never marked, never posted
    // and stays disabled when the form thaws.
    for (const control of offered) assert.equal(control.dataset.commandFrozen, undefined, control.name);
    thawControls(form);
    assert.deepEqual(form.controls.filter((control) => control.disabled), offered);
    assert.ok(form.controls.every((control) => control.dataset.commandFrozen === undefined));
    assert.equal(JSON.stringify(commandRequest(form, vector.app, vector.work)), before);
  });
}

test('the form that activates shows a declared enum as a select; it builds the same request', () => {
  // The record page (and so the vector) has a text box for an enum; the
  // canvas card and the app page have a select of the declared values
  // (`query::canvas::form_card`, held to the vector by the Rust test
  // `the_parity_vector_is_the_form_the_server_renders_for_the_general_definition`).
  let selects = 0;
  for (const case_ of vector.cases) {
    const enums = new Set(case_.controls
      .filter((control) => control.name.startsWith('spec.') && (control.json as { type?: string }).type === 'enum')
      .map((control) => `value.${control.name.slice('spec.'.length)}`));
    const controls = case_.controls.map((control): Control => {
      if (!enums.has(control.name)) return control;
      selects += 1;
      return { ...control, type: 'select' };
    });
    const form = formOf({ ...case_, controls });
    assert.deepEqual(commandRequest(form, vector.app, vector.work), case_.request, case_.name);
    freezeControls(form);
    assert.deepEqual(commandRequest(form, vector.app, vector.work), case_.request, case_.name);
  }
  // `log` writes two enums in each of its two cases; `revise` writes none.
  assert.equal(selects, 4);
});

test('a select the server disabled is not posted, frozen or not', () => {
  const empties = vector.cases.find((case_) => case_.name === 'create_empties')!;
  const form = formOf(empties);
  const place = form.controls.find((control) => control.name === 'value.place')!;
  assert.equal(place.disabled, true);
  const fields = () => (commandRequest(form, vector.app, vector.work)!.values as { field_id: string }[]).map((value) => value.field_id);
  assert.ok(!fields().includes('place'));
  freezeControls(form);
  assert.ok(!fields().includes('place'));
});

test('controls disabled without the freeze mark are left out, as a browser leaves them out', () => {
  // The defect this guards: disabling every control and then building the
  // request sent `values: []`, a different payload under the same key.
  const form = formOf(vector.cases[0]!);
  for (const control of form.controls) control.disabled = true;
  assert.deepEqual(commandRequest(form, vector.app, vector.work)!.values, []);
});

test('both submit handlers freeze through freezeControls before they build the request', () => {
  const read = (path: string) => readFileSync(new URL(path, import.meta.url), 'utf8');
  for (const [path, call] of [['../src/canvas/board.ts', 'submitCommand(form, group.app, group.work)'], ['../src/work/document.ts', 'submitCommand(form, app, work)']] as const) {
    const text = read(path);
    const freeze = text.indexOf('freezeControls(form);');
    const submit = text.indexOf(call);
    assert.ok(freeze > 0 && submit > freeze, `${path} freezes, then submits`);
    // No handler disables the form's inputs itself between the two.
    assert.ok(!text.slice(freeze, submit).includes('control.disabled = true'), path);
  }
  assert.ok(read('../src/work/document.ts').includes('thawControls(form);'));
});

// --- The two submit handlers, driven (APP-030 review) -----------------------
// The test above reads source text. These run the real handlers over the
// stand-in form and a scripted `fetch`: one form is submitted three times and
// every POST must carry the same bytes under the same key.
class FakeFormElement {}
Object.assign(globalThis, { HTMLFormElement: FakeFormElement });
type SubmitEvent_ = { target: unknown; preventDefault(): void };
type Submit = (event: SubmitEvent_) => unknown;
type Wired = FakeForm & { button: { disabled: boolean }; notice: { textContent: string }; submits: Submit[]; dataset: Record<string, string | undefined> };

function wiredForm(case_: Case): Wired {
  const button = { disabled: false };
  const notice = { textContent: '' };
  const submits: Submit[] = [];
  return Object.assign(new FakeFormElement(), formOf(case_), {
    button, notice, submits,
    querySelector: (selector: string) => (selector.startsWith('button') ? button : selector === '[data-command-status]' ? notice : null),
    addEventListener: (type: string, listener: Submit) => { if (type === 'submit') submits.push(listener); },
    matches: (selector: string) => selector === '[data-command]',
    closest: () => null,
  }) as unknown as Wired;
}

type Post = { path: string; key: string; body: string };
/** Answers each command POST from the script; every lookup by key fails; any other read is unavailable. */
function scriptedFetch(answers: (() => Response)[]) {
  const posts: Post[] = [];
  const lookups: string[] = [];
  const fetch_ = async (input: unknown, init?: RequestInit): Promise<Response> => {
    const url = String(input);
    if (url.includes('/outcomes/')) { lookups.push(url); throw new TypeError('offline'); }
    if (init?.method === 'POST' && url.includes('/commands/')) {
      posts.push({ path: url, key: (init.headers as Record<string, string>)['idempotency-key'] ?? '', body: String(init.body) });
      const next = answers.shift();
      assert.ok(next, 'an answer is scripted for every post');
      return next();
    }
    return Response.json({}, { status: 503 });
  };
  return { fetch_: fetch_ as unknown as typeof fetch, posts, lookups };
}

const lost = () => Response.json({ code: 'unknown_outcome' }, { status: 503 });
const inFlight = () => Response.json({ code: 'in_flight' }, { status: 409, headers: { 'retry-after': '1' } });
const conflict = () => Response.json({ code: 'conflict' }, { status: 409 });
/** Unconfirmed (the answer and the lookup both lost), then busy (four waits), then a conflict. */
const script = () => [lost, inFlight, inFlight, inFlight, inFlight, conflict];

/** Lets the handlers' promise chains run to idle. */
async function settled(): Promise<void> {
  for (let i = 0; i < 20; i += 1) await new Promise((resolve) => setImmediate(resolve));
}

/** Runs `body` with the page globals the handlers read, timers that never wait, and `fetch_`. */
async function onPage(fetch_: typeof fetch, extra: Record<string, unknown>, body: () => Promise<void>): Promise<void> {
  const names = ['fetch', 'setTimeout', 'setInterval', 'location', ...Object.keys(extra)];
  const prior = names.map((name) => [name, Object.getOwnPropertyDescriptor(globalThis, name)] as const);
  try {
    Object.assign(globalThis, {
      fetch: fetch_,
      setTimeout: ((run: () => void) => { run(); return 0; }) as unknown as typeof setTimeout,
      setInterval: (() => 0) as unknown as typeof setInterval,
      location: { href: 'https://forma.test/', origin: 'https://forma.test' },
      ...extra,
    });
    await body();
  } finally {
    for (const [name, descriptor] of prior) {
      if (descriptor) Object.defineProperty(globalThis, name, descriptor);
      else delete (globalThis as Record<string, unknown>)[name];
    }
  }
}

/** Every POST of the one form is the vector's request, byte for byte the same, under the form's key. */
function assertOneRequest(posts: Post[], case_: Case): void {
  assert.equal(posts.length, 6, 'one post, four while busy, one more');
  assert.deepEqual(JSON.parse(posts[0]!.body), case_.request);
  for (const post of posts) {
    assert.equal(post.body, posts[0]!.body, 'the same bytes on every retry');
    assert.equal(post.key, case_.request.idempotency_key, 'the same key on every retry');
    assert.equal(post.path, `/v1/work/${vector.app}/${vector.work}/commands/${case_.command}`);
  }
}

for (const case_ of vector.cases) {
  test(`${case_.name}: the app page's handler resends the same request after an unconfirmed and a busy answer, and thaws on a conflict`, async () => {
    const form = wiredForm(case_);
    const offered = form.controls.filter((control) => control.disabled);
    const { fetch_, posts, lookups } = scriptedFetch(script());
    const submits: Submit[] = [];
    const hides: ((event: { persisted: boolean }) => void)[] = [];
    const none = () => null;
    const root = {
      dataset: { app: vector.app, work: vector.work, path: `/w/${vector.app}/${vector.work}`, csrf: 'token' },
      querySelector: none, querySelectorAll: () => [], closest: none, contains: () => true,
      hasAttribute: () => false, getAttribute: none, classList: { add() {}, remove() {} },
      addEventListener: (type: string, listener: Submit) => { if (type === 'submit') submits.push(listener); },
      removeEventListener() {},
    };
    const page = {
      visibilityState: 'visible', activeElement: null,
      querySelector: (selector: string) => (selector === '[data-document]' ? root : null), querySelectorAll: () => [],
      addEventListener() {}, removeEventListener() {}, dispatchEvent: () => true,
    };
    Object.assign(root, { ownerDocument: page });
    const window_ = {
      setInterval: () => 0, clearInterval() {}, removeEventListener() {},
      addEventListener: (type: string, listener: (event: { persisted: boolean }) => void) => { if (type === 'pagehide') hides.push(listener); },
    };
    await onPage(fetch_, { document: page, window: window_ }, async () => {
      const { startDocument } = await import('../src/work/document.ts');
      startDocument();
      await settled();
      assert.ok(submits.length > 0, 'the page listens for submit');
      // As the browser does: every submit listener on the page hears the event.
      const submit = async () => { await Promise.all(submits.map((listener) => listener({ target: form, preventDefault() {} }))); };
      try {
        // 1. The answer is lost and so is the lookup by key: unconfirmed.
        await submit();
        assert.equal(posts.length, 1);
        assert.equal(lookups.length, 1);
        assert.match(form.notice.textContent, /could not be confirmed/);
        assert.ok(form.controls.every((control) => control.disabled), 'the values stay frozen');
        assert.equal(form.dataset.commandPending, 'true');
        assert.equal(form.button.disabled, false, 'the member may submit again');
        // 2. The same form again: the record is busy through every wait.
        await submit();
        assert.equal(posts.length, 5);
        assert.match(form.notice.textContent, /busy/);
        assert.ok(form.controls.every((control) => control.disabled));
        assert.equal(form.dataset.commandPending, 'true');
        // 3. And again: a conflict ends this command, and the form thaws.
        await submit();
        assertOneRequest(posts, case_);
        assert.match(form.notice.textContent, /Nothing was changed/);
        assert.equal(form.dataset.commandPending, undefined);
        assert.deepEqual(form.controls.filter((control) => control.disabled), offered, 'only what the server disabled stays disabled');
        assert.ok(form.controls.every((control) => control.dataset.commandFrozen === undefined));
        assert.equal(form.button.disabled, false);
      } finally {
        for (const hide of hides) hide({ persisted: false });
      }
    });
  });

  test(`${case_.name}: the canvas card's handler resends the same request after an unconfirmed and a busy answer`, async () => {
    const form = wiredForm(case_);
    const { fetch_, posts, lookups } = scriptedFetch(script());
    const said: unknown[] = [];
    const made: { tag: string; text: string }[] = [];
    const node = (tag: string) => {
      const made_ = { tag, text: '' };
      made.push(made_);
      return { setAttribute() {}, addEventListener() {}, append: (child: { textContent?: string }) => { made_.text += child.textContent ?? ''; } };
    };
    const outcome = {
      textContent: '', role: '',
      replaceChildren() { said.length = 0; },
      setAttribute(name: string, value: string) { if (name === 'role') this.role = value; },
      append: (...nodes: unknown[]) => { said.push(...nodes); },
    };
    const card = {
      dataset: {} as Record<string, string | undefined>,
      ownerDocument: { createElement: node, createTextNode: (text: string) => ({ textContent: text }) },
      querySelector: (selector: string) => (selector === '[data-outcome]' ? outcome : null),
    };
    await onPage(fetch_, {}, async () => {
      const { wireCommand } = await import('../src/canvas/board.ts');
      wireCommand(form, { app: vector.app, work: vector.work } as never, card as unknown as HTMLElement);
      assert.equal(form.submits.length, 1);
      const submit = async () => { form.submits[0]!({ target: form, preventDefault() {} }); await settled(); };
      await submit();
      assert.equal(posts.length, 1);
      assert.equal(lookups.length, 1);
      assert.equal(card.dataset.state, 'loading');
      assert.match(String(said[0]), /could not be confirmed/);
      assert.ok(form.controls.every((control) => control.disabled), 'the values stay frozen');
      assert.equal(form.dataset.commandPending, 'true');
      assert.equal(form.button.disabled, false, 'the member may submit again');
      await submit();
      assert.equal(posts.length, 5);
      assert.match(String(said[0]), /busy/);
      await submit();
      assertOneRequest(posts, case_);
      // The card's recovery is a fresh form, not this one thawed.
      assert.equal(card.dataset.state, 'failed');
      assert.equal(outcome.role, 'alert');
      assert.match(String(said[0]), /Nothing was changed/);
      assert.equal(form.dataset.commandPending, undefined);
      assert.ok(form.controls.every((control) => control.disabled), 'the card keeps this form frozen');
      assert.deepEqual(made.map((made_) => [made_.tag, made_.text]), [['button', 'New record']]);
    });
  });
}

test('each outcome the activated page reports is its own kind with its own words, and none speaks of a payment', async () => {
  const { postCommand } = await import('../src/canvas/commands.ts');
  const prior = globalThis.fetch;
  const priorTimer = globalThis.setTimeout;
  const outcome = { kind: 'command_outcome', state: 'committed', record_version: 1, work_version: 1, commit_sequence: 2, audit_event_id: 'a' };
  const answers: [string, () => Response][] = [
    ['committed', () => Response.json(outcome)],
    ['conflict', () => Response.json({ code: 'conflict' }, { status: 409 })],
    ['stale', () => Response.json({ code: 'stale' }, { status: 412 })],
    ['refused', () => Response.json({ code: 'not_found' }, { status: 404 })],
    // The answer was lost and the lookup by key fails too: never "nothing changed".
    ['unconfirmed', () => Response.json({ code: 'unknown_outcome' }, { status: 503 })],
    // Still pending after every wait the server asked for.
    ['busy', () => Response.json({ code: 'in_flight' }, { status: 409, headers: { 'retry-after': '2' } })],
    ['failed', () => Response.json({ code: 'too_many_requests' }, { status: 429 })],
  ];
  try {
    globalThis.setTimeout = ((fn: () => void) => { fn(); return 1; }) as unknown as typeof setTimeout;
    const messages: string[] = [];
    for (const [kind, answer] of answers) {
      globalThis.fetch = async () => answer();
      const result = await postCommand('/v1/work/a/w/commands/log', {}, 'k');
      assert.equal(result.kind, kind);
      if ('message' in result) messages.push(result.message);
    }
    assert.equal(messages.length, answers.length - 1);
    assert.equal(new Set(messages).size, messages.length, 'each state has its own words');
    for (const message of messages) assert.doesNotMatch(message, /pay|paid|charg|refund/i);
  } finally {
    globalThis.fetch = prior;
    globalThis.setTimeout = priorTimer;
  }
});
