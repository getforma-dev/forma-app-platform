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
