// APP-150: favorite sections, and a way to go to one. The marks are this
// member's view layout in this browser; going to one moves the view and
// changes no data; unmarking keeps the section; the APP-141 template
// favorites are a different list.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import {
  addSection, editSections, goToSection, loadSections, MAX_SECTIONS, newSectionId, nextViewName, partAfterPress, removeSection, sameSection, saveSections, sectionsKey,
  type FavoriteSection, type SectionNavigator,
} from '../src/canvas/section-favorites.ts';
import { readFavorites, writeFavorites } from '../src/canvas/create-app.ts';
import { Document_, Node_ } from './fake-canvas-page.ts';

const FIRST = '0123456789abcdef';
const SECOND = 'fedcba9876543210';
const APP = '11111111-1111-4111-8111-111111111111';
const WORK = '22222222-2222-4222-8222-222222222222';
const CARD = `w-${WORK}-ledger`;

const view = (id: string, name = 'Canvas view 1', panX = 10): FavoriteSection => ({ id, kind: 'view', name, panX, panY: -40, zoom: 0.75 });
const part = (id: string, card = CARD, name = 'Expenses · Ledger'): FavoriteSection => ({ id, kind: 'part', name, app: APP, work: WORK, card });

function withStorage(run: (stored: Map<string, string>) => void): void {
  const stored = new Map<string, string>();
  const original = Object.getOwnPropertyDescriptor(globalThis, 'localStorage');
  Object.defineProperty(globalThis, 'localStorage', { configurable: true, value: {
    getItem: (key: string) => stored.get(key) ?? null,
    setItem: (key: string, value: string) => stored.set(key, value),
  } });
  try {
    run(stored);
  } finally {
    if (original) Object.defineProperty(globalThis, 'localStorage', original);
    else delete (globalThis as { localStorage?: unknown }).localStorage;
  }
}

test('a mark is this member’s, in this browser, and appears in the favorites list (APP-150)', () => {
  withStorage((stored) => {
    let list: FavoriteSection[] = [];
    ({ sections: list } = addSection(list, view('aaaa1111')));
    ({ sections: list } = addSection(list, part('bbbb2222')));
    saveSections(FIRST, list);
    assert.deepEqual(loadSections(FIRST), list, 'a board view and an app part are both listed, in marking order');
    assert.deepEqual(loadSections(SECOND), [], 'another member in the same browser sees none of them');
    saveSections('', list);
    assert.deepEqual(loadSections(''), [], 'no member, no marks');
    assert.deepEqual([...stored.keys()], [sectionsKey(FIRST)], 'one key, for this member only');
    assert.ok(!(stored.get(sectionsKey(FIRST)!) ?? '').match(/"(value|receipt|record|query|grant|role)"/), 'ids, numbers and names only');
  });
});

test('a place is marked once, bad rows are dropped and the list is capped (APP-150)', () => {
  let list: FavoriteSection[] = [];
  ({ sections: list } = addSection(list, part('bbbb2222')));
  const again = addSection(list, part('cccc3333', CARD, 'Another name'));
  assert.equal(again.added, false, 'the same app part is not added twice');
  assert.equal(addSection(list, part('dddd4444', '')).added, true, 'the whole page is a different place from one of its parts');
  assert.equal(addSection(list, { ...view('eeee5555'), zoom: Number.NaN }).added, false);
  assert.equal(addSection(list, { ...part('ffff6666'), app: 'not-a-uuid' }).added, false);
  assert.equal(addSection(list, { ...part('gggg7777'), card: '../x' }).added, false);
  for (let index = 0; index < MAX_SECTIONS + 3; index += 1) ({ sections: list } = addSection(list, view(`v${String(index).padStart(5, '0')}`, `Canvas view ${index + 1}`, index)));
  assert.equal(list.length, MAX_SECTIONS, 'a full list drops its oldest mark');
  withStorage((stored) => {
    stored.set(sectionsKey(FIRST)!, JSON.stringify([view('ok001111'), { id: 'x', kind: 'view', name: 'bad id', panX: 0, panY: 0, zoom: 1 }, { ...part('ok002222'), kind: 'app' }, 'nope', view('ok001111', 'Duplicate')]));
    assert.deepEqual(loadSections(FIRST).map((row) => row.id), ['ok001111']);
    stored.set(sectionsKey(FIRST)!, '{not json');
    assert.deepEqual(loadSections(FIRST), []);
  });
  assert.equal(nextViewName([view('aaaa1111', 'Canvas view 1'), view('aaaa2222', 'Canvas view 3', 2)]), 'Canvas view 2');
  assert.match(newSectionId(), /^[a-z0-9]{10}$/);
});

test('blocked storage is harmless (APP-150)', () => {
  const original = Object.getOwnPropertyDescriptor(globalThis, 'localStorage');
  Object.defineProperty(globalThis, 'localStorage', { configurable: true, get() { throw new Error('blocked'); } });
  try {
    assert.deepEqual(loadSections(FIRST), []);
    assert.doesNotThrow(() => saveSections(FIRST, [view('aaaa1111')]));
  } finally {
    if (original) Object.defineProperty(globalThis, 'localStorage', original);
    else delete (globalThis as { localStorage?: unknown }).localStorage;
  }
});

/** A canvas that records what going to a section did. */
function fakeCanvas(onCanvas: boolean, mode: 'face' | 'stack' | 'open' = 'open', shown = true, opens = true) {
  const calls: string[] = [];
  const item = { id: 'page' } as unknown as HTMLElement;
  let current = mode;
  const navigator: SectionNavigator = {
    restoreCamera: (camera) => calls.push(`camera ${camera.panX},${camera.panY},${camera.zoom}`),
    pageOf: (app, work) => onCanvas && app === APP && work === WORK ? { item, mode: current } : null,
    openPage: async () => { calls.push('open'); if (opens) current = 'open'; },
    centerItem: () => calls.push('center'),
    revealPart: (_item, card) => { calls.push(`reveal ${card}`); return shown; },
    flash: () => calls.push('flash'),
  };
  return { calls, navigator };
}

test('choosing a favorite moves the view and does not change records (APP-150)', async () => {
  const fetches: unknown[] = [];
  const realFetch = globalThis.fetch;
  globalThis.fetch = (async (...args: unknown[]) => { fetches.push(args); throw new Error('no request expected'); }) as typeof fetch;
  try {
    const board = fakeCanvas(true);
    assert.equal(await goToSection(view('aaaa1111'), board.navigator), 'Moved to Canvas view 1.');
    assert.deepEqual(board.calls, ['camera 10,-40,0.75']);

    const browsing = fakeCanvas(true, 'stack');
    assert.equal(await goToSection(part('bbbb2222'), browsing.navigator), 'Moved to Expenses · Ledger.');
    assert.deepEqual(browsing.calls, ['open', 'center', `reveal ${CARD}`, 'flash'], 'a part opens its page, centers it and scrolls to the part');

    const page = fakeCanvas(true, 'face');
    await goToSection(part('cccc3333', '', 'Expenses'), page.navigator);
    assert.deepEqual(page.calls, ['center', 'flash'], 'the whole page keeps its view and is centered');

    const hidden = fakeCanvas(true, 'open', false);
    assert.match(await goToSection(part('bbbb2222'), hidden.navigator), /not shown on its page now/);

    const absent = fakeCanvas(false);
    assert.match(await goToSection(part('bbbb2222'), absent.navigator), /not on your canvas now/);
    assert.deepEqual(absent.calls, [], 'an app that is not on the canvas is not placed or created');
    assert.equal(fetches.length, 0, 'going to a favorite sends no request');
  } finally {
    globalThis.fetch = realFetch;
  }
});

test('unmarking removes it from the list; the section remains (APP-150)', async () => {
  const list = [view('aaaa1111'), part('bbbb2222')];
  const after = removeSection(list, 'bbbb2222');
  assert.deepEqual(after.map((row) => row.id), ['aaaa1111']);
  assert.equal(list.length, 2, 'the list given is not changed in place');
  const board = fakeCanvas(true);
  assert.equal(await goToSection(part('cccc3333', '', 'Expenses'), board.navigator), 'Moved to Expenses.', 'the app page is still there to go to');
  const source = readFileSync(new URL('../src/canvas/section-menu.ts', import.meta.url), 'utf8');
  assert.ok(!/fetch\(|removeCards|removeWork|removeAppView|setStandaloneWork/.test(source), 'the menu never takes anything off the canvas or writes data');
});

test('template favorites in the create-app modal are a different list (APP-150, APP-141)', () => {
  withStorage((stored) => {
    writeFavorites(FIRST, ['reading-list']);
    saveSections(FIRST, [part('bbbb2222')]);
    assert.deepEqual(readFavorites(FIRST), ['reading-list'], 'marking a section leaves template favorites alone');
    assert.deepEqual(loadSections(FIRST).map((row) => row.id), ['bbbb2222'], 'a template favorite is not mixed into the sections');
    assert.equal(stored.size, 2);
    assert.notEqual(sectionsKey(FIRST), `forma.canvas.create-favorites.v1:${FIRST}`);
  });
  const menu = readFileSync(new URL('../src/canvas/section-menu.ts', import.meta.url), 'utf8');
  const model = readFileSync(new URL('../src/canvas/section-favorites.ts', import.meta.url), 'utf8');
  assert.ok(!/from '\.\/create-app'/.test(menu + model), 'neither module reads the template favorites');
});

test('the toolbar has the Favorites menu and the Shortcuts tab teaches it (APP-150)', () => {
  const page = readFileSync(new URL('../src/canvas/app.tsx', import.meta.url), 'utf8');
  for (const needle of ['data-tool="favorites-menu"', 'id="cv-favorites-menu"', 'id="cv-favorites-list"', 'data-section-mark="view"', 'data-section-mark="part"', 'startSections(document);'])
    assert.ok(page.includes(needle), needle);
  const controls = readFileSync(new URL('../src/canvas/controls.ts', import.meta.url), 'utf8');
  assert.match(controls, /'favorites-menu': 'cv-favorites-menu'/, 'the menu opens and closes like the zoom and ⋯ menus');
  const shortcuts = readFileSync(new URL('../src/canvas/shortcut-tab.ts', import.meta.url), 'utf8');
  assert.ok(shortcuts.includes('☆ Favorites → Favorite this view'));
});

// Review fixes (2026-12-02).
test('a mark made in another tab survives a change in this tab (APP-150 review)', () => {
  withStorage(() => {
    saveSections(FIRST, [view('aaaa1111')]);
    const tabA = loadSections(FIRST);
    const tabB = loadSections(FIRST);
    const mark = (current: FavoriteSection[], section: FavoriteSection) => {
      const { sections, added } = addSection(current, section);
      return { sections: added ? sections : null, value: added };
    };
    // Tab B marks a view and saves; then tab A, still holding its old list, marks a part.
    editSections(FIRST, tabB, (current) => mark(current, view('bbbb2222', 'Canvas view 2', 99)));
    const afterA = editSections(FIRST, tabA, (current) => mark(current, part('cccc3333')));
    assert.deepEqual(loadSections(FIRST).map((row) => row.id), ['aaaa1111', 'bbbb2222', 'cccc3333'], 'both marks survive');
    assert.deepEqual(afterA.sections.map((row) => row.id), ['aaaa1111', 'bbbb2222', 'cccc3333'], 'tab A now shows tab B’s mark too');
    // Tab B removes the first view; a remove in stale tab A does not bring it back.
    editSections(FIRST, tabB, (current) => ({ sections: removeSection(current, 'aaaa1111'), value: null }));
    editSections(FIRST, tabA, (current) => ({ sections: removeSection(current, 'cccc3333'), value: null }));
    assert.deepEqual(loadSections(FIRST).map((row) => row.id), ['bbbb2222']);
  });
  // With storage blocked there is nothing to re-read: the list this tab holds is kept.
  const original = Object.getOwnPropertyDescriptor(globalThis, 'localStorage');
  Object.defineProperty(globalThis, 'localStorage', { configurable: true, get() { throw new Error('blocked'); } });
  try {
    const held = [view('aaaa1111')];
    const next = editSections(FIRST, held, (current) => ({ sections: addSection(current, part('bbbb2222')).sections, value: null }));
    assert.deepEqual(next.sections.map((row) => row.id), ['aaaa1111', 'bbbb2222']);
  } finally {
    if (original) Object.defineProperty(globalThis, 'localStorage', original);
    else delete (globalThis as { localStorage?: unknown }).localStorage;
  }
});

test('a press on an app’s header or page background selects the whole app again (APP-150 review)', () => {
  const document_ = new Document_();
  const node = (parent: Node_, attributes: Record<string, string>) => {
    const child = document_.createElement('div');
    for (const [name, value] of Object.entries(attributes)) child.setAttribute(name, value);
    parent.append(child);
    return child;
  };
  const app = node(document_.body, { class: 'cv-item cv-item-unite' });
  const header = node(app, { class: 'cv-item-head' });
  const pageArea = node(app, { 'data-app-view-open': '' });
  const card = node(pageArea, { class: 'cv-card', 'data-card': CARD });
  const inner = node(card, { class: 'cv-row' });
  const outside = node(document_.body, { class: 'cv-dock' });
  const press = (target: Node_, last: unknown) => partAfterPress(target as unknown as Element, last as HTMLElement | null) as unknown;
  assert.equal(press(inner, null), card, 'a press inside a part selects that part');
  assert.equal(press(header, card), null, 'the app header means the whole app');
  assert.equal(press(pageArea, card), null, 'the page background means the whole app');
  assert.equal(press(outside, card), card, 'a press outside every app keeps the part');
  assert.equal(partAfterPress(null, card as unknown as HTMLElement), card);
});

test('a sub-pixel pan is the same view, not a new mark (APP-150 review)', () => {
  const list = [view('aaaa1111')];
  assert.ok(sameSection(list, { kind: 'view', panX: 10.3, panY: -39.8, zoom: 0.7502 }), 'pan to whole pixels, zoom to hundredths');
  assert.equal(sameSection(list, { kind: 'view', panX: 12, panY: -40, zoom: 0.75 }), null);
  assert.equal(sameSection(list, { kind: 'view', panX: 10, panY: -40, zoom: 0.76 }), null);
});

test('a page that could not be opened is named as the cause (APP-150 review)', async () => {
  const closed = fakeCanvas(true, 'stack', true, false);
  const message = await goToSection(part('bbbb2222'), closed.navigator);
  assert.match(message, /its page could not be opened/);
  assert.doesNotMatch(message, /not shown on its page now/);
  assert.deepEqual(closed.calls, ['open', 'center', 'flash'], 'nothing is revealed on a page that is not open');
});
