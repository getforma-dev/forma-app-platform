// APP-150 review (2026-12-02): the Favorites menu's DOM wiring, driven over
// the small fake canvas page. Removing a mark keeps the menu open and moves
// focus to the next row, even though re-rendering the list detaches the ×
// that was pressed; changes made in another tab are kept. (Its own process:
// `startSections` wires once per page.)
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { Document_, install, MEMBER, Node_, page } from './fake-canvas-page.ts';

const APP = '11111111-1111-4111-8111-111111111111';
const WORK = '22222222-2222-4222-8222-222222222222';
const SECTIONS = `forma.canvas.sections.v1:${MEMBER}`;
const mark = (id: string, name: string, panX: number) => ({ id, kind: 'view', name, panX, panY: 0, zoom: 1 });

type Listener = (event: unknown) => void;

function node(document_: Document_, parent: Node_, tag: string, attributes: Record<string, string>): Node_ {
  const child = document_.createElement(tag);
  for (const [name, value] of Object.entries(attributes)) child.setAttribute(name, value);
  parent.append(child);
  return child;
}

test('× removes one mark, keeps the menu open and moves focus to the next row (APP-150 review)', async () => {
  const store = new Map<string, string>([[SECTIONS, JSON.stringify([mark('aaaa1111', 'Canvas view 1', 1), mark('bbbb2222', 'Canvas view 2', 2)])]]);
  const document_ = page(APP, true, { [WORK]: 'app' });
  install(document_, store, async () => { throw new Error('no request expected'); });
  const listeners = new Map<string, Listener[]>();
  document_.addEventListener = ((type: string, listener: Listener) => { listeners.set(type, [...(listeners.get(type) ?? []), listener]); }) as never;
  const proto = Node_.prototype as unknown as Record<string, unknown>;
  proto.replaceChildren = function (this: Node_, ...nodes: Node_[]) {
    for (const child of this.children) child.parentElement = null;
    this.children = [];
    this.append(...nodes);
  };
  const matches = Node_.prototype.matches;
  proto.matches = function (this: Node_, selector: string) {
    return selector.startsWith('#') ? this.attributes.get('id') === selector.slice(1) : matches.call(this, selector);
  };
  proto.focus = function (this: Node_) { this.ownerDocument.activeElement = this; };
  let toggles = 0;
  proto.click = function (this: Node_) { if (this.dataset.tool === 'favorites-menu') toggles += 1; };

  const zoom = node(document_, document_.body, 'div', { class: 'cv-zoom cv-favorites' });
  const toggle = node(document_, zoom, 'button', { 'data-tool': 'favorites-menu' });
  const menu = node(document_, zoom, 'div', { id: 'cv-favorites-menu', class: 'cv-zoom-menu' });
  const list = node(document_, menu, 'div', { id: 'cv-favorites-list' });
  node(document_, menu, 'button', { 'data-section-mark': 'view' });

  const { startSections } = await import('../src/canvas/section-menu.ts');
  const { pressedInside } = await import('../src/canvas/controls.ts');
  startSections(document_ as unknown as Document);
  const goRows = () => list.querySelectorAll('[data-section-go]').map((row) => row.dataset.sectionGo);
  assert.deepEqual(goRows(), ['aaaa1111', 'bbbb2222']);

  const click = (target: Node_) => {
    const path: Node_[] = [];
    for (let at: Node_ | null = target; at; at = at.parentElement) path.push(at);
    const event = { target, composedPath: () => path };
    for (const listener of listeners.get('click') ?? []) listener(event);
    return event;
  };

  // Another tab marks a view; opening the menu shows it.
  store.set(SECTIONS, JSON.stringify([...JSON.parse(store.get(SECTIONS)!), mark('cccc3333', 'Canvas view 3', 3)]));
  click(toggle);
  assert.deepEqual(goRows(), ['aaaa1111', 'bbbb2222', 'cccc3333'], 'the menu shows the list as stored now');

  // Yet another tab removes the last one; this tab's stale list does not bring it back.
  store.set(SECTIONS, JSON.stringify(JSON.parse(store.get(SECTIONS)!).slice(0, 2)));
  const remove = list.querySelectorAll('[data-section-remove]').find((row) => row.dataset.sectionRemove === 'aaaa1111')!;
  const event = click(remove);
  assert.deepEqual(JSON.parse(store.get(SECTIONS)!).map((row: { id: string }) => row.id), ['bbbb2222'], 'only that mark is removed; nothing removed elsewhere comes back');
  assert.deepEqual(goRows(), ['bbbb2222']);
  assert.equal(document_.activeElement?.dataset.sectionGo, 'bbbb2222', 'focus moves to the next row');
  assert.equal(toggles, 0, 'the menu stays open');
  assert.match(document_.getElementById('cv-activity')!.textContent, /Canvas view 1 is no longer a favorite/);

  // The pressed × is now detached, yet the toolbar's outside-click check still
  // counts the click as inside the menu, whichever listener ran first.
  assert.equal(remove.closest('.cv-zoom'), null, 'the × was detached by the re-render');
  assert.equal(pressedInside(event as unknown as Event, '.cv-zoom'), true);
  const outside = node(document_, document_.body, 'div', { class: 'cv-dock' });
  assert.equal(pressedInside({ target: outside, composedPath: () => [outside, document_.body] } as unknown as Event, '.cv-zoom'), false);
});
