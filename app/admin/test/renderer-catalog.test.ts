import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { renderReadOnlyRegions, renderRegions, type DocumentProps, type ReadOnlyProps } from '../src/work/render.ts';

// APP-028: the adoption half of the renderer catalog proof. The fixture is the
// work document route's JSON (`Accept: application/json`) for one page that
// places every registered renderer kind with hostile text everywhere; the Rust
// test `renderer_catalog_renders_every_kind_escaped_on_native_ssr` (main.rs)
// renders the same props on native SSR and fails when they drift from this
// file. Here the island's renderer must lay out each kind from those props as
// a closed DOM vocabulary: text stays text, no markup sink is ever reached.
const fixture = new URL('./fixtures/renderer-catalog.json', import.meta.url);
const KINDS = ['summary', 'table', 'detail', 'timeline', 'chart', 'filter', 'form', 'note', 'status',
  'records_list', 'record_summary', 'record_trend', 'record_ranking', 'record_budget', 'countdown'];
const TAGS = new Set(['a', 'article', 'button', 'code', 'dd', 'details', 'div', 'dl', 'dt', 'fieldset', 'figcaption',
  'figure', 'form', 'h2', 'input', 'label', 'legend', 'li', 'ol', 'option', 'p', 'pre', 'section', 'select', 'small',
  'span', 'strong', 'summary', 'table', 'tbody', 'td', 'th', 'thead', 'tr',
  'svg:svg', 'svg:line', 'svg:text', 'svg:rect', 'svg:title', 'svg:path']);
const SVG = 'http://www.w3.org/2000/svg';
const NUMBER = /^-?\d+(?:\.\d+)?$/;

// A closed DOM spy: no HTML parsing exists, and every markup sink throws.
class Element {
  attributes: Record<string, string> = {};
  children: (Element | string)[] = [];
  dataset: Record<string, string> = {};
  constructor(readonly tag: string) {}
  setAttribute(name: string, value: string) { this.attributes[name] = String(value); }
  append(...children: (Element | string)[]) { this.children.push(...children); }
  set textContent(value: string) { this.children = [String(value)]; }
  set className(value: string) { this.attributes.class = value; }
  set innerHTML(_: string) { throw new Error('innerHTML sink'); }
  set outerHTML(_: string) { throw new Error('outerHTML sink'); }
  insertAdjacentHTML() { throw new Error('insertAdjacentHTML sink'); }
}
const document = {
  createElement: (tag: string) => new Element(tag),
  createElementNS: (ns: string, tag: string) => { assert.equal(ns, SVG); return new Element(`svg:${tag}`); },
  createTextNode: (text: string) => String(text),
} as unknown as Document;
const all = (node: Element): Element[] => [node, ...node.children.flatMap(child => typeof child === 'string' ? [] : all(child))];
const text = (node: Element): string => node.children.map(child => typeof child === 'string' ? child : text(child)).join('');
const strings = (node: Element): string[] => all(node).flatMap(element => [
  ...element.children.filter((child): child is string => typeof child === 'string'),
  ...Object.values(element.attributes), ...Object.values(element.dataset),
  ...['value', 'title', 'type'].map(key => (element as unknown as Record<string, unknown>)[key]).filter((v): v is string => typeof v === 'string'),
]);
const load = () => JSON.parse(readFileSync(fixture, 'utf8')) as DocumentProps & { parts: (NonNullable<DocumentProps['parts']>[number] & { kind: string })[] };

/** Every hostile string the fixture carries (any string with markup, an entity or a bidi control). */
function hostile(value: unknown, out: string[] = []): string[] {
  if (typeof value === 'string' && /[<>&‪-‮⁦-⁩‏]/.test(value)) out.push(value);
  else if (Array.isArray(value)) value.forEach(item => hostile(item, out));
  else if (value && typeof value === 'object') Object.values(value).forEach(item => hostile(item, out));
  return out;
}

function closed(root: Element) {
  for (const node of all(root)) {
    assert.ok(TAGS.has(node.tag), `tag ${node.tag}`);
    for (const [name, value] of Object.entries(node.attributes)) {
      assert.ok(/^(?:[a-z][a-z-]*|viewBox|x[12]|y[12])$/.test(name) && !name.startsWith('on'), `attribute ${name}`);
      assert.ok(!/^\s*javascript:/i.test(value), `${name}=${value}`);
    }
    if (node.tag.startsWith('svg:')) {
      for (const name of ['x', 'y', 'x1', 'x2', 'y1', 'y2', 'width', 'height', 'rx']) {
        if (name in node.attributes) assert.match(node.attributes[name]!, name === 'width' && node.tag === 'svg:rect' && node.attributes.class === 'record-bar' ? /^(?:100|[0-9]{1,2})%$/ : NUMBER, `${node.tag} ${name}`);
      }
      if ('d' in node.attributes) assert.match(node.attributes.d!, /^[MLZ0-9 .,-]+$/);
      if ('viewBox' in node.attributes) assert.ok(node.attributes.viewBox!.split(' ').every(part => NUMBER.test(part)));
    }
  }
}

test('the fixture places every registered renderer kind once, with hostile text in every one', () => {
  const props = load();
  assert.deepEqual(props.parts.map(part => part.kind), KINDS);
  for (const part of props.parts) assert.ok(hostile(part).length > 0, part.kind);
  assert.ok(hostile(props).some(value => value.length >= 2000), 'a 2,000-character value');
});

test('each kind renders its content after adoption; detail, filter and timeline included', () => {
  const props = load();
  const regions = renderRegions(document, props);
  const parts = regions.parts as unknown as Element;
  const part = (kind: string) => {
    const found = all(parts).find(node => node.tag === 'article' && node.attributes['data-kind'] === kind);
    assert.ok(found, kind);
    return found;
  };
  for (const source of props.parts) {
    const node = part(source.kind);
    assert.equal(node.attributes.id, `part-${source.id}`);
    // The title is the exact hostile string, a text child of the heading.
    assert.ok(all(node).some(element => element.tag === 'h2' && element.children.includes(source.title)), source.kind);
  }
  for (const kind of ['summary', 'status', 'detail']) {
    const node = part(kind);
    const values = all(node).filter(element => element.tag === 'dd' && element.attributes.class === 'value');
    assert.ok(values.length >= 2, kind);
    assert.ok(!all(node).some(element => element.tag === 'table'), kind);
  }
  const detail = part('detail');
  assert.ok(text(detail).includes('W'.repeat(1975)) && text(detail).includes('42'));
  assert.equal(all(detail).find(element => element.tag === 'dd' && text(element) === '42')?.attributes.title, '42');
  for (const kind of ['table', 'filter', 'timeline', 'chart']) {
    const node = part(kind);
    assert.ok(all(node).some(element => element.tag === 'table'), kind);
    assert.ok(text(node).includes(`sha256:receipt-${kind}`), `${kind} receipt`);
  }
  const filter = part('filter');
  assert.equal(all(filter).filter(element => element.tag === 'tbody')[0]!.children.length, 2);
  assert.ok(text(filter).includes('W'.repeat(1975)));
  const timeline = part('timeline');
  assert.equal(all(timeline).filter(element => element.tag === 'tbody')[0]!.children.length, 30);
  assert.equal(all(timeline).filter(element => element.tag === 'svg:path').length, 2);
  assert.equal(all(part('chart')).filter(element => element.tag === 'svg:rect').length, 3);
  const form = all(part('form')).find(element => element.tag === 'form')!;
  assert.equal(form.attributes.action, '/v1/work/app/work/commands/file_claim');
  assert.equal(all(form).find(element => element.attributes.name === 'value.description')?.attributes.value, 'W'.repeat(1975) + '<script>alert(1)</script>');
  assert.ok(text(part('note')).includes('W'.repeat(1975)));
  for (const kind of KINDS.slice(9)) {
    assert.ok(all(part(kind)).some(element => element.tag === 'section' && element.dataset.recordComponent === kind), kind);
  }
  assert.ok(all(part('records_list')).some(element => element.tag === 'fieldset'));
  assert.ok(all(part('record_trend')).some(element => element.tag === 'svg:rect' && element.attributes.width === '40%'));
  assert.equal(all(part('countdown')).find(element => element.attributes.role === 'timer')?.dataset.countdownTarget, '2026-12-03T12:00:00Z');
});

test('hostile labels and values stay exact text in every region, member and read-only alike', () => {
  const props = load();
  const regions = renderRegions(document, props);
  const shared = renderReadOnlyRegions(document, props as unknown as ReadOnlyProps) as unknown as Element;
  for (const root of [...Object.values(regions) as unknown as Element[], shared]) closed(root);
  const shown = new Set([...Object.values(regions) as unknown as Element[], shared].flatMap(strings));
  // Every hostile string the server sent arrives verbatim (bidi controls and
  // the 2,000 characters included), as a text child or an attribute value.
  // Two are outside the replaced regions on purpose: the page title (the
  // document head, rendered by SSR) and a records component's `population`,
  // which neither the native nor the island renderer shows.
  const missing = hostile(props).filter(value => ![...shown].some(item => item.includes(value)));
  const population = props.parts.flatMap(part => (part.record_components ?? []).map(component => component.population));
  assert.deepEqual(missing.filter(value => value !== props.title && !population.includes(value)), []);
  assert.ok(missing.includes(props.title!) && missing.some(value => population.includes(value)));
});

test('the adoption renderers have no markup sink at all', () => {
  for (const file of ['../src/work/render.ts', '../src/record-components/render.ts']) {
    const source = readFileSync(new URL(file, import.meta.url), 'utf8');
    for (const sink of ['innerHTML', 'outerHTML', 'insertAdjacentHTML', 'DOMParser', 'createContextualFragment', 'document.write', 'eval(', 'Function(']) {
      assert.ok(!source.includes(sink), `${file}: ${sink}`);
    }
  }
});
