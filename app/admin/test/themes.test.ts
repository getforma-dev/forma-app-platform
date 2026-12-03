import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import ts from 'typescript';

const ROLES = [
  '--role-shell', '--role-canvas', '--role-surface', '--role-sunken', '--role-text', '--role-muted', '--role-faint',
  '--role-edge', '--role-line', '--role-hairline', '--role-rule', '--role-accent', '--role-on-accent', '--role-accent-soft',
  '--role-mark', '--role-on-mark', '--role-mark-edge', '--role-mark-hover', '--role-seal', '--role-seal-soft',
  '--role-chart', '--role-chart-peak', '--role-chart-fill', '--role-busy', '--role-bad', '--role-grid',
  '--role-shadow', '--role-shadow-lift', '--role-describe', '--role-describe-edge', '--role-describe-hover',
];

function lin(channel: number): number {
  const c = channel / 255;
  return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
}
function lum(hex: string): number {
  const n = Number.parseInt(hex.slice(1), 16);
  return 0.2126 * lin((n >> 16) & 255) + 0.7152 * lin((n >> 8) & 255) + 0.0722 * lin(n & 255);
}
function contrast(a: string, b: string): number {
  const [hi, lo] = lum(a) > lum(b) ? [lum(a), lum(b)] : [lum(b), lum(a)];
  return (hi + 0.05) / (lo + 0.05);
}

function block(css: string, start: string): string {
  const at = css.indexOf(start);
  assert.ok(at >= 0, start);
  const open = css.indexOf('{', at);
  const close = css.indexOf('}', open);
  return css.slice(open + 1, close);
}

function decl(body: string, name: string): string {
  const found = body.match(new RegExp(`${name}:\\s*([^;]+);`));
  assert.ok(found, name);
  return found[1].trim();
}

test('a judged app theme maps onto one data-theme name', async () => {
  const { themeName } = await import('../src/canvas/talk-view.ts');
  assert.equal(themeName({ density: 'comfortable' }, 'light'), null);
  assert.equal(themeName({ accent: 'default', mode: 'default' }, 'dark'), null);
  assert.equal(themeName({ mode: 'dark' }, 'light'), 'site-dark');
  assert.equal(themeName({ mode: 'light' }, 'dark'), 'site');
  assert.equal(themeName({ accent: 'crimson' }, 'light'), 'crimson');
  assert.equal(themeName({ accent: 'crimson' }, 'dark'), 'crimson-dark');
  assert.equal(themeName({ accent: 'crimson', mode: 'light' }, 'dark'), 'crimson');
  assert.equal(themeName({ accent: 'slate', mode: 'dark' }, 'light'), 'slate-dark');
  assert.equal(themeName({ accent: 'harbor' }, 'dark'), 'harbor-dark');
  assert.equal(themeName({ accent: 'grove', mode: 'light' }, 'dark'), 'grove');
  assert.equal(themeName({}, 'dark'), null);
});

test('every theme block assigns the full role set, and text clears 4.5:1', () => {
  const css = readFileSync(new URL('../src/styles/themes.css', import.meta.url), 'utf8');
  const canvas = readFileSync(new URL('../src/styles/canvas.css', import.meta.url), 'utf8');
  const site = block(css, ':root,\n[data-theme="site"]');
  const siteDark = block(css, '[data-theme="site-dark"]');
  const osDark = block(css, ':root:not([data-theme])');
  const ink = block(css, '[data-theme="ink"],');
  const inkDark = block(css, '[data-theme="ink-dark"],');
  for (const body of [site, siteDark, osDark, ink, inkDark]) {
    for (const role of ROLES) assert.match(body, new RegExp(`${role}:`), role);
  }
  for (const role of ROLES) assert.equal(decl(siteDark, role), decl(osDark, role), role);
  assert.equal(decl(site, '--role-shell'), '#f4f4ed');
  assert.equal(decl(site, '--role-mark'), '#c5f953');
  assert.equal(decl(siteDark, '--role-accent'), '#c5f953');
  assert.ok(contrast(decl(site, '--role-text'), decl(site, '--role-surface')) >= 4.5);
  assert.ok(contrast(decl(site, '--role-muted'), decl(site, '--role-surface')) >= 4.5);
  assert.ok(contrast(decl(site, '--role-on-mark'), decl(site, '--role-mark')) >= 4.5);
  assert.ok(contrast(decl(ink, '--role-text'), decl(ink, '--role-surface')) >= 4.5);
  assert.ok(contrast(decl(ink, '--role-muted'), decl(ink, '--role-surface')) >= 4.5);
  assert.ok(contrast(decl(ink, '--role-faint'), decl(ink, '--role-surface')) >= 4.5);
  assert.ok(contrast(decl(ink, '--role-on-accent'), decl(ink, '--role-accent')) >= 4.5);
  assert.ok(contrast(decl(inkDark, '--role-text'), decl(inkDark, '--role-canvas')) >= 4.5);
  assert.ok(contrast(decl(inkDark, '--role-muted'), decl(inkDark, '--role-canvas')) >= 4.5);
  assert.ok(contrast(decl(inkDark, '--role-edge'), decl(inkDark, '--role-canvas')) >= 3);
  assert.ok(contrast(decl(inkDark, '--role-on-accent'), decl(inkDark, '--role-accent')) >= 4.5);
  for (const name of ['green', 'crimson', 'amber', 'cyan', 'violet', 'rose', 'ice', 'slate']) {
    assert.match(css, new RegExp(`\\[data-theme="${name}"\\]`));
    assert.match(css, new RegExp(`\\[data-theme="${name}-dark"\\]`));
    const light = block(css, `[data-theme="${name}"] {`);
    const dark = block(css, `[data-theme="${name}-dark"] {`);
    assert.ok(contrast(decl(light, '--role-on-accent'), decl(light, '--role-accent')) >= 4.5, name);
    assert.ok(contrast(decl(dark, '--role-on-accent'), decl(dark, '--role-accent')) >= 4.5, `${name}-dark`);
  }
  assert.match(canvas, /data-theme-density="comfortable"/);
  assert.match(css, /--space-1:\s*0\.25rem/);
  assert.match(css, /--radius-1:\s*4px/);
  assert.match(css, /--control:\s*2\.5rem/);
  assert.match(canvas, /\.cv-create-form[\s\S]*background:\s*var\(--role-shell\)|\.cv-create \{[\s\S]*background:\s*var\(--role-shell\)/);
  assert.doesNotMatch(canvas, /--cv-paper|--cv-ink|#f7f4ee|#1c1915/);
  assert.doesNotMatch(canvas, /#18a974|#12805c|#d0343b/);
  assert.doesNotMatch(css, /data-theme="cupcake"|data-theme="cyberpunk"/);
  for (const name of ['harbor', 'stone', 'grove']) {
    const light = block(css, `[data-theme="${name}"] {`);
    const dark = block(css, `[data-theme="${name}-dark"] {`);
    for (const role of ROLES) {
      assert.match(light, new RegExp(`${role}:`), `${name} ${role}`);
      assert.match(dark, new RegExp(`${role}:`), `${name}-dark ${role}`);
    }
    assert.ok(contrast(decl(light, '--role-text'), decl(light, '--role-surface')) >= 4.5, name);
    assert.ok(contrast(decl(light, '--role-muted'), decl(light, '--role-surface')) >= 4.5, name);
    assert.ok(contrast(decl(light, '--role-on-accent'), decl(light, '--role-accent')) >= 4.5, name);
    assert.ok(contrast(decl(light, '--role-edge'), decl(light, '--role-shell')) >= 3, name);
    assert.ok(contrast(decl(dark, '--role-text'), decl(dark, '--role-canvas')) >= 4.5, `${name}-dark`);
    assert.ok(contrast(decl(dark, '--role-on-accent'), decl(dark, '--role-accent')) >= 4.5, `${name}-dark`);
    assert.ok(contrast(decl(dark, '--role-edge'), decl(dark, '--role-canvas')) >= 3, `${name}-dark`);
    for (const role of ['--role-busy', '--role-bad']) {
      assert.ok(contrast(decl(dark, role), decl(dark, '--role-sunken')) >= 4.5, `${name}-dark ${role}`);
      assert.ok(contrast(decl(light, role), decl(light, '--role-sunken')) >= 4.5, `${name} ${role}`);
    }
  }
});

test('a canvas palette is a closed name and follows the color scheme', async () => {
  const { paletteName, themeForPalette } = await import('../src/canvas/palette.ts');
  assert.equal(paletteName('harbor'), 'harbor');
  assert.equal(paletteName('cupcake'), 'site');
  assert.equal(paletteName(null), 'site');
  assert.equal(themeForPalette('site', 'light'), 'site');
  assert.equal(themeForPalette('site', 'dark'), 'site-dark');
  assert.equal(themeForPalette('stone', 'light'), 'stone');
  assert.equal(themeForPalette('grove', 'dark'), 'grove-dark');
  assert.equal(themeForPalette('nope', 'dark'), 'site-dark');
  const { schemeChoice, nextPalette } = await import('../src/canvas/palette.ts');
  assert.equal(nextPalette('site', 'ink'), 'ink');
  assert.equal(nextPalette('ink', 'ink'), 'site');
  assert.equal(nextPalette('harbor', 'grove'), 'harbor');
  assert.equal(schemeChoice('dark'), 'dark');
  assert.equal(schemeChoice('light'), 'light');
  assert.equal(schemeChoice('system'), null);
});

test('a stored app theme keeps only closed names', async () => {
  const { appThemesFromStorage } = await import('../src/canvas/shape.ts');
  const work = '00000000-0000-4000-8000-000000000001';
  assert.deepEqual(appThemesFromStorage({ [work]: { accent: 'harbor', mode: 'dark' } }), [[work, { accent: 'harbor', mode: 'dark' }]]);
  assert.deepEqual(appThemesFromStorage({ [work]: { accent: 'cupcake' }, bad: { accent: 'ink' } }), []);
});

test('Shape distinguishes default renderer tokens from an admitted presentation', async () => {
  const { acceptsAppTheme } = await import('../src/canvas/shape.ts');
  assert.equal(acceptsAppTheme({ dataset: { appMode: 'default', appPresentation: 'default' } }), true);
  assert.equal(acceptsAppTheme({ dataset: { appMode: 'dark', appPresentation: 'authored' } }), false);
  assert.equal(acceptsAppTheme({ dataset: { appMode: 'default', appPresentation: 'authored' } }), false);
  assert.equal(acceptsAppTheme({ dataset: { appMode: 'dark' } }), false);
  assert.equal(acceptsAppTheme({ dataset: {} }), true);
});

test('canvas palette persists ordinary choices but demo mode neither reads nor writes them', async () => {
  const { startPalette } = await import('../src/canvas/palette.ts');
  const prior = ['localStorage', 'HTMLButtonElement', 'matchMedia'].map(name => [name, Object.getOwnPropertyDescriptor(globalThis, name)] as const);
  class Button {
    attrs: Record<string, string> = {};
    constructor(public dataset: Record<string, string>) {}
    closest() { return this; }
    setAttribute(key: string, value: string) { this.attrs[key] = value; }
  }
  try {
    Object.defineProperty(globalThis, 'HTMLButtonElement', { configurable: true, value: Button });
    Object.defineProperty(globalThis, 'matchMedia', { configurable: true, value: () => ({matches: false, addEventListener() {}}) });
    for (const demo of [false, true]) {
      const storage = new Map([['forma.canvas.palette.v1', 'harbor'], ['forma.canvas.scheme.v1', 'dark']]);
      let reads = 0, writes = 0, click: (event: { target: Button }) => void = () => {};
      Object.defineProperty(globalThis, 'localStorage', { configurable: true, value: {
        getItem(key: string) { reads++; return storage.get(key) ?? null; },
        setItem(key: string, value: string) { writes++; storage.set(key, value); },
      }});
      const day = new Button({lookScheme:'light'}), dark = new Button({lookScheme:'dark'}), ink = new Button({lookPalette:'ink'});
      const document_ = {
        documentElement: {dataset: {} as Record<string, string>},
        getElementById() { return {dataset:{demo: demo ? 'on' : 'off'}}; },
        querySelector() { return {addEventListener(_name: string, handler: typeof click) {click=handler;}}; },
        querySelectorAll(selector: string) {return selector==='[data-look-scheme]' ? [day,dark] : [ink];},
      };
      startPalette(document_ as unknown as Document);
      assert.equal(document_.documentElement.dataset.theme, demo ? 'site' : 'harbor-dark');
      click({target:ink});click({target:day});
      assert.equal(document_.documentElement.dataset.theme,'ink');
      assert.equal(ink.attrs['aria-pressed'],'true');assert.equal(day.attrs['aria-pressed'],'true');
      assert.equal(reads,demo?0:2);assert.equal(writes,demo?0:2);
      if (demo) assert.equal(storage.get('forma.canvas.palette.v1'),'harbor');
    }
  } finally {
    for (const [name, descriptor] of prior) if (descriptor) Object.defineProperty(globalThis,name,descriptor); else Reflect.deleteProperty(globalThis,name);
  }
});

// APP-090 (designer brief §6): the native pages (sign-in, pending, denied,
// workspace, work, record, notice, about, the error page) read the site
// roles, light and dark. Text and the failed/denied red clear 4.5:1 on the
// page and on a card; input borders, card edges and the focus ring clear 3:1.
// The error page's own palette makes the same promise.
test('native pages meet 4.5:1 for text, 3:1 for edges and the focus ring, light and dark', () => {
  const css = readFileSync(new URL('../src/styles/themes.css', import.meta.url), 'utf8');
  const app = readFileSync(new URL('../src/styles/app.css', import.meta.url), 'utf8');
  const lab = readFileSync(new URL('../src/styles/error.css', import.meta.url), 'utf8');
  const themes = {
    site: block(css, ':root,\n[data-theme="site"]'),
    'site-dark': block(css, '[data-theme="site-dark"]'),
    'os-dark': block(css, ':root:not([data-theme])'),
  };
  for (const [name, body] of Object.entries(themes)) {
    for (const ground of ['--role-shell', '--role-surface', '--role-sunken']) {
      for (const ink of ['--role-text', '--role-muted', '--role-faint', '--role-accent', '--role-bad', '--role-busy', '--role-seal']) {
        const ratio = contrast(decl(body, ink), decl(body, ground));
        assert.ok(ratio >= 4.5, `${name} ${ink} on ${ground}: ${ratio.toFixed(2)}`);
      }
      // --role-edge is --border: inputs, selects, buttons, badges and the
      // card edges (the next test holds cards to it); --role-accent is the ring.
      for (const edge of ['--role-edge', '--role-accent']) {
        const ratio = contrast(decl(body, edge), decl(body, ground));
        assert.ok(ratio >= 3, `${name} ${edge} on ${ground}: ${ratio.toFixed(2)}`);
      }
    }
  }
  // The old failing values are gone: the 1.35:1 border and the dark #b3261e.
  assert.doesNotMatch(css + app, /#b3261e/i);
  const labLight = block(lab, ':root {');
  const labDark = block(lab, '@media (prefers-color-scheme: dark) {\n  :root {');
  for (const [name, body] of [['lab', labLight], ['lab-dark', labDark]] as const) {
    for (const ground of ['--lab-paper', '--lab-surface']) {
      for (const ink of ['--lab-ink', '--lab-muted', '--lab-accent']) {
        const ratio = contrast(decl(body, ink), decl(body, ground));
        assert.ok(ratio >= 4.5, `${name} ${ink} on ${ground}: ${ratio.toFixed(2)}`);
      }
      const ratio = contrast(decl(body, '--lab-edge'), decl(body, ground));
      assert.ok(ratio >= 3, `${name} --lab-edge on ${ground}: ${ratio.toFixed(2)}`);
    }
  }
  // One ring for every link, input, select, summary, text area and button.
  const ring = app.match(/(\n)(a:focus-visible[^{}]*)\{\s*outline:\s*2px solid var\(--accent\);/);
  assert.ok(ring, 'the shared focus ring');
  for (const tag of ['a', 'button', 'input', 'select', 'summary', 'textarea']) {
    assert.match(ring[2], new RegExp(`(^|[\\s,])${tag}:focus-visible`), tag);
  }
  assert.doesNotMatch(app + lab, /outline:\s*(none|0)\b/);
  // Buttons on every native page (sign-in, pending, denied, workspace
  // sign-out, record submit) are styled, not browser defaults.
  assert.match(app, /\.page button, \.page input, \.page select \{[^}]*border: 1px solid var\(--border\)/);
  assert.match(app, /\.page button \{[^}]*background: var\(--fg\);[^}]*color: var\(--bg\)/);
});

// APP-090 review: the 3:1 edge is the edge the page actually draws. Cards
// (the work page's view cards, the workspace list items, the error page's
// card) and every input, select, text area and button keep --border (the
// error page: --lab-edge); only separators (table row rules, the receipt's
// top rule, the footer and section rules) use the soft line. The error
// page's links get the themed ring, not the browser's default.
test('cards and controls draw the 3:1 edge, not the soft separator line', () => {
  const app = readFileSync(new URL('../src/styles/app.css', import.meta.url), 'utf8');
  const lab = readFileSync(new URL('../src/styles/error.css', import.meta.url), 'utf8');
  const rules = (css: string) =>
    [...css.replace(/\/\*[\s\S]*?\*\//g, '').matchAll(/([^{}]+)\{([^{}]*)\}/g)]
      .map(([, selectors, body]) => ({ selectors: selectors.split(',').map((x) => x.trim()), body }));
  const held = (selector: string) =>
    selector === '.view' || selector === '.openable > li' || selector === '.lab-card'
    || /(^|[\s>+~])(input|select|button|textarea)([.:\[][^\s>+~]*)?$/.test(selector);
  let cards = 0;
  for (const { selectors, body } of [...rules(app), ...rules(lab)]) {
    const subjects = selectors.filter(held);
    if (!subjects.length) continue;
    if (subjects.includes('.view') || subjects.includes('.openable > li') || subjects.includes('.lab-card')) cards += 1;
    assert.doesNotMatch(body, /var\(--(forma-line|role-rule|lab-line)\)/, `${subjects.join(', ')} draws the soft line`);
  }
  assert.ok(cards >= 3, 'the card rules were read');
  assert.match(app, /\n\.view \{[^}]*border: 1px solid var\(--border\)/);
  assert.match(app, /\n\.openable > li \{[^}]*border: 1px solid var\(--border\)/);
  assert.match(lab, /\n\.lab-card \{[^}]*border: 1px solid var\(--lab-edge\)/);
  assert.match(lab, /\n\.lab a:focus-visible, \.lab-button:focus-visible \{\s*outline: 2px solid var\(--lab-accent\);\s*outline-offset: 2px;/);
});

// APP-090 review round 2: the edge is measured where the page draws it. The
// work page (`/w/{app}/{work}`) and the shared page are composed apps: their
// view cards take their colors from the publication's finite app palette in
// presentation.css, which outranks app.css. So this test runs the cascade for
// a view card as each page nests it, over the style sheets the route loads in
// their bundle order, and measures the winning border color against the
// card's own background and the app's page behind it, in the light (default)
// and dark app modes. The round-1 test read the app.css rule, which a
// composed app never draws.
type Element_ = { tag: string; classes: string[]; attrs: Record<string, string> };
type Compound = { tag: string; classes: string[]; attrs: [string, string | undefined][] };
type Step = { combinator: ' ' | '>'; compound: Compound };

function compoundOf(text: string): Compound | null {
  const whole = text.match(/^([a-z][a-z0-9-]*)?((?:\.[\w-]+|\[[\w-]+(?:=(?:"[^"]*"|[\w-]+))?\])*)$/);
  if (!whole || !text) return null;
  const compound: Compound = { tag: whole[1] ?? '', classes: [], attrs: [] };
  for (const [, cls, name, , quoted, bare] of whole[2].matchAll(/\.([\w-]+)|\[([\w-]+)(=(?:"([^"]*)"|([\w-]+)))?\]/g)) {
    if (cls) compound.classes.push(cls);
    else compound.attrs.push([name, quoted ?? bare]);
  }
  return compound;
}
function stepsOf(selector: string): Step[] | null {
  const steps: Step[] = [];
  let combinator: ' ' | '>' = ' ';
  for (const token of selector.replace(/\s*>\s*/g, ' > ').trim().split(/\s+/)) {
    if (token === '>') { combinator = '>'; continue; }
    const compound = compoundOf(token);
    if (!compound) return null;
    steps.push({ combinator, compound });
    combinator = ' ';
  }
  return steps;
}
function fits(compound: Compound, element: Element_): boolean {
  return (!compound.tag || compound.tag === element.tag)
    && compound.classes.every((name) => element.classes.includes(name))
    && compound.attrs.every(([name, value]) => name in element.attrs && (value === undefined || element.attrs[name] === value));
}
function selects(steps: Step[], chain: Element_[], step = steps.length - 1, at = chain.length - 1): boolean {
  if (!fits(steps[step].compound, chain[at])) return false;
  if (step === 0) return true;
  if (steps[step].combinator === '>') return at > 0 && selects(steps, chain, step - 1, at - 1);
  for (let up = at - 1; up >= 0; up -= 1) if (selects(steps, chain, step - 1, up)) return true;
  return false;
}
/** The color the cascade leaves on the last element of `chain` for a border or a background. */
function drawn(sheets: string[], chain: Element_[], property: 'border' | 'background'): string {
  let winner = { weight: -1, value: '' };
  for (const sheet of sheets) {
    for (const [, selectors, body] of sheet.replace(/\/\*[\s\S]*?\*\//g, '').matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
      const colors = [...body.matchAll(new RegExp(`(?:^|;)\\s*${property}(?:-color)?:([^;]+)`, 'g'))]
        .map(([, value]) => value.match(/var\(--[\w-]+\)|#[0-9a-f]{3,8}\b/i)?.[0]).filter((x) => x !== undefined);
      if (!colors.length) continue;
      for (const selector of selectors.split(',').map((x) => x.trim())) {
        // Only rules whose subject is the card itself can color its edge.
        if (!/(^|[\s>])[a-z0-9-]*(\.[\w-]+|\[[^\]]*\])*\.view(?![\w-])\S*$/.test(selector)) continue;
        const steps = stepsOf(selector);
        assert.ok(steps, `teach this test the selector "${selector}"`);
        assert.doesNotMatch(body, /!important/, selector);
        if (!selects(steps, chain)) continue;
        const weight = steps.reduce((sum, { compound }) => sum + 100 * (compound.classes.length + compound.attrs.length) + (compound.tag ? 1 : 0), 0);
        if (weight >= winner.weight) winner = { weight, value: colors[colors.length - 1] };
      }
    }
  }
  assert.ok(winner.value, `a ${property} color for .${chain[chain.length - 1].classes.join('.')}`);
  return winner.value;
}

// The work page's view card edge (--app-control-line) on the card and on the
// app's page behind it, as recorded in evidence/APP-090/contrast-2026-12-02.md.
const EDGES = [
  'default --app-panel 4.55', 'default --app-bg 4.76',
  'light --app-panel 4.55', 'light --app-bg 4.76',
  'dark --app-panel 6.21', 'dark --app-bg 7.05',
];

test('a composed app draws its view cards with a 3:1 edge, light and dark', () => {
  const read = (name: string) => readFileSync(new URL(`../src/styles/${name}.css`, import.meta.url), 'utf8');
  const build = readFileSync(new URL('../build.ts', import.meta.url), 'utf8');
  // The sheets of `/w/{app}/{work}` and `/s/{share}`, in the order build.ts bundles and the routes load them.
  assert.match(build, /input: \['src\/styles\/themes\.css', 'src\/styles\/app\.css', 'src\/styles\/ask\.css', 'src\/styles\/presentation\.css', 'src\/styles\/presentation-editor\.css'\], outfile: 'app\.css'/);
  assert.match(build, /'\/w\/\{app\}\/\{work\}': \{ js: \['work'\], css: \['app', 'sharing'\] \}/);
  assert.match(build, /'\/s\/\{share\}': \{ js: \['shared'\], css: \['app', 'sharing'\] \}/);
  const presentation = read('presentation');
  const sheets = [read('themes'), read('app'), read('ask'), presentation, read('presentation-editor'), read('sharing')];
  const el = (tag: string, classes = '', attrs: Record<string, string> = {}): Element_ =>
    ({ tag, classes: classes.split(' ').filter(Boolean), attrs });
  // The pages as their TSX nests them (src/work/app.tsx, src/shared/app.tsx
  // with src/shared/parts.tsx, and the component dialog presentation.ts opens).
  const work = readFileSync(new URL('../src/work/app.tsx', import.meta.url), 'utf8');
  const shared = readFileSync(new URL('../src/shared/app.tsx', import.meta.url), 'utf8');
  assert.match(work, /<main class="page work composed-app" data-document="" data-presentation=\{[^}]+\} data-app-mode=\{/);
  assert.match(work, /<section class="view" data-view=\{card\.id\} data-state=\{card\.state\}/);
  assert.match(shared, /<main class="page work shared-page composed-app" data-shared-page="" data-presentation=\{[^}]+\} data-app-mode=\{/);
  const light = block(presentation, '.composed-app,[data-presentation] {');
  const dark = block(presentation, '[data-app-mode=dark] {');
  // The palette writes white as #fff; `contrast` reads six digits.
  const value = (body: string, fallback: string, name: string) => {
    const hex = new RegExp(`${name}:`).test(body) ? decl(body, name) : decl(fallback, name);
    assert.match(hex, /^#([0-9a-f]{3}|[0-9a-f]{6})$/i, `${name} is a plain color`);
    return hex.length === 4 ? `#${[...hex.slice(1)].map((c) => c + c).join('')}` : hex;
  };
  const measured: string[] = [];
  for (const [mode, palette] of [['default', light], ['light', light], ['dark', dark]] as const) {
    const app = { 'data-presentation': '{}', 'data-app-mode': mode, 'data-app-accent': 'default', 'data-app-density': 'default', 'data-app-font': 'default' };
    const root = [el('html'), el('body'), el('div', 'site')];
    const pages: [string, Element_[]][] = [
      ['work page view card', [...root, el('main', 'page work composed-app', { ...app, 'data-document': '' }), el('div', 'document-parts'), el('article', 'document-part'), el('section', 'view', { 'data-view': 'v', 'data-state': 'ready' })]],
      ['work page form card', [...root, el('main', 'page work composed-app', { ...app, 'data-document': '' }), el('div', 'document-parts'), el('article', 'document-part'), el('section', 'view document-form')]],
      ['work page records card', [...root, el('main', 'page work composed-app', { ...app, 'data-document': '' }), el('section', 'view document-records')]],
      ['work page dialog card', [...root, el('main', 'page work composed-app', { ...app, 'data-document': '' }), el('dialog', 'app-component-dialog'), el('div', 'app-dialog-body'), el('section', 'view')]],
      ['shared page view card', [...root, el('main', 'page work shared-page composed-app', { ...app, 'data-shared-page': '' }), el('div', 'shared-parts'), el('section', 'view', { 'data-view': 'v', 'data-state': 'ready' })]],
    ];
    for (const [name, chain] of pages) {
      const edge = drawn(sheets, chain, 'border');
      const ground = drawn(sheets, chain, 'background');
      assert.equal(edge, 'var(--app-control-line)', `${mode} ${name} edge`);
      assert.equal(ground, 'var(--app-panel)', `${mode} ${name} background`);
      for (const behind of ['--app-panel', '--app-bg']) {
        const ratio = contrast(value(palette, light, '--app-control-line'), value(palette, light, behind));
        assert.ok(ratio >= 3, `${mode} ${name} edge on ${behind}: ${ratio.toFixed(2)}`);
        if (name === 'work page view card') measured.push(`${mode} ${behind} ${ratio.toFixed(2)}`);
      }
    }
    // The soft line the cards drew before this round fails the same measure,
    // so this test cannot pass on a color that merely looks like an edge.
    assert.ok(contrast(value(palette, light, '--app-line'), value(palette, light, '--app-panel')) < 3, `${mode} --app-line is a separator`);
  }
  // The ratios recorded in evidence/APP-090/contrast-2026-12-02.md.
  assert.deepEqual(measured, EDGES);
});

// APP-090 review round 3: text, measured where the page draws it. Rounds 1 and
// 2 measured the site roles and the card edge; the work page (`/w/{app}/{work}`)
// and the shared page (`/s/{share}`) are composed apps, so their text sits on
// the publication's app palette (presentation.css), which does not follow the
// reader's light or dark setting while the site roles do. This test builds
// each page as its TSX and its client code nest it, runs the whole cascade of
// the sheets the routes load (media queries, specificity, order, !important,
// custom properties and inheritance) for `color`, `fill` and `background`,
// and measures every element that holds text against the background behind
// it: for a light and a dark reader, the three app modes, the nine accents,
// at rest and under the pointer. Review round 4 added the states a control's
// text is also read in: disabled (through every `opacity` above the text; a
// disabled control must state its own opacity, so no browser's own disabled
// look decides it) and an empty field's placeholder (the author's
// `::placeholder` color and opacity, never the browser's own).
type Rgba = [number, number, number, number];
type Simple = { kind: 'tag' | 'class' | 'id' | 'attr' | 'pseudo' | 'element'; name: string; op?: string; value?: string; args?: Complex[] };
type Complex = { compounds: Simple[][]; combinators: string[] };
type Rule_ = { selector: Complex; media: string; decls: { prop: string; value: string; important: boolean }[]; order: number; weight: number };
type Node_ = { tag: string; id: string; classes: string[]; attrs: Record<string, string>; text: boolean; parent: Node_ | null; children: Node_[]; label: string };
type Styles = { custom: Map<string, string>; color: string; fill: string; ground: Rgba | 'ua'; opacity: number | 'ua' };

function splitTop(text: string, separator: string): string[] {
  const parts: string[] = [];
  let depth = 0, from = 0;
  for (let at = 0; at < text.length; at += 1) {
    if (text[at] === '(' || text[at] === '[') depth += 1;
    else if (text[at] === ')' || text[at] === ']') depth -= 1;
    else if (text[at] === separator && depth === 0) { parts.push(text.slice(from, at)); from = at + 1; }
  }
  parts.push(text.slice(from));
  return parts.map((x) => x.trim()).filter(Boolean);
}
function closing(text: string, open: number): number {
  let depth = 1, at = open + 1;
  for (; at < text.length && depth; at += 1) depth += text[at] === '(' || text[at] === '{' ? 1 : text[at] === ')' || text[at] === '}' ? -1 : 0;
  assert.equal(depth, 0, text.slice(open, open + 40));
  return at - 1;
}
const PSEUDO_ELEMENTS = ['before', 'after', 'selection', 'backdrop', 'placeholder', 'marker', 'first-line', 'first-letter'];
function complexOf(text: string): Complex {
  const complex: Complex = { compounds: [], combinators: [] };
  let rest = text.trim();
  for (;;) {
    const compound: Simple[] = [];
    for (;;) {
      const m = rest.match(/^(?:([a-zA-Z][\w-]*|\*)|\.([\w-]+)|#([\w-]+)|\[([\w-]+)(?:([~|^$*]?=)(?:"([^"]*)"|'([^']*)'|([\w.-]+)))?\]|(::?)([\w-]+))/);
      if (!m) break;
      rest = rest.slice(m[0].length);
      if (m[1]) compound.push({ kind: 'tag', name: m[1].toLowerCase() });
      else if (m[2]) compound.push({ kind: 'class', name: m[2] });
      else if (m[3]) compound.push({ kind: 'id', name: m[3] });
      else if (m[4]) compound.push({ kind: 'attr', name: m[4], op: m[5], value: m[6] ?? m[7] ?? m[8] });
      else {
        let args: Complex[] | undefined;
        if (rest.startsWith('(')) {
          const close = closing(rest, 0);
          assert.ok(['not', 'is', 'where', 'has'].includes(m[10]), `teach this test :${m[10]}() in "${text}"`);
          args = splitTop(rest.slice(1, close), ',').map(complexOf);
          rest = rest.slice(close + 1);
        }
        compound.push({ kind: m[9] === '::' || PSEUDO_ELEMENTS.includes(m[10]) ? 'element' : 'pseudo', name: m[10], args });
      }
    }
    assert.ok(compound.length, `teach this test the selector "${text}"`);
    complex.compounds.push(compound);
    if (!rest) return complex;
    const gap = rest.match(/^\s*([>+~])\s*|^\s+/);
    assert.ok(gap, `teach this test the selector "${text}"`);
    complex.combinators.push(gap[1] ?? ' ');
    rest = rest.slice(gap[0].length);
  }
}
function weightOf(complex: Complex): number {
  let weight = 0;
  for (const simple of complex.compounds.flat()) {
    if (simple.kind === 'id') weight += 10000;
    else if (simple.kind === 'class' || simple.kind === 'attr') weight += 100;
    else if (simple.kind === 'tag') weight += simple.name === '*' ? 0 : 1;
    else if (simple.kind === 'element') weight += 1;
    else if (simple.name === 'where') weight += 0;
    else if (simple.args) weight += Math.max(...simple.args.map(weightOf));
    else weight += 100;
  }
  return weight;
}
/** The rules of the sheets, in order, that set a color, a background, a fill, an opacity or a custom property. */
function rulesOf(sheets: string[]): Rule_[] {
  const rules: Rule_[] = [];
  const walk = (css: string, media: string) => {
    for (let at = 0; ;) {
      const open = css.indexOf('{', at);
      if (open < 0) return;
      const close = closing(css, open);
      const prelude = css.slice(at, open).trim(), body = css.slice(open + 1, close);
      at = close + 1;
      if (prelude.startsWith('@media')) { walk(body, [media, prelude.slice(6).trim()].filter(Boolean).join(' and ')); continue; }
      if (prelude.startsWith('@')) continue;
      const decls = body.split(';').map((line) => {
        const colon = line.indexOf(':');
        const value = line.slice(colon + 1).trim();
        return { prop: line.slice(0, Math.max(colon, 0)).trim().toLowerCase(), value: value.replace(/\s*!important$/, ''), important: /!important$/.test(value) };
      }).filter(({ prop }) => /^(color|background|background-color|fill|opacity|--[\w-]+)$/.test(prop));
      if (!decls.length) continue;
      for (const selector of splitTop(prelude, ',')) {
        const complex = complexOf(selector);
        rules.push({ selector: complex, media, decls, order: rules.length, weight: weightOf(complex) });
      }
    }
  };
  for (const sheet of sheets) walk(sheet.replace(/\/\*[\s\S]*?\*\//g, ''), '');
  return rules;
}
/** A 1280px window with motion allowed; `dark` is the reader's own setting. */
function applies(media: string, dark: boolean): boolean {
  return media.split(/\band\b/).map((x) => x.trim()).filter(Boolean).every((part) => {
    if (/prefers-color-scheme:\s*dark/.test(part)) return dark;
    if (/prefers-color-scheme:\s*light/.test(part)) return !dark;
    if (/max-width/.test(part) || /prefers-reduced-motion/.test(part)) return false;
    if (/min-width/.test(part)) return true;
    return assert.fail(`teach this test the media query "${part}"`);
  });
}
function matchesCompound(compound: Simple[], node: Node_, hover: Node_ | null): boolean {
  return compound.every((simple) => {
    if (simple.kind === 'tag') return simple.name === '*' || simple.name === node.tag;
    if (simple.kind === 'class') return node.classes.includes(simple.name);
    if (simple.kind === 'id') return node.id === simple.name;
    if (simple.kind === 'element') return false;
    if (simple.kind === 'attr') {
      if (!(simple.name in node.attrs)) return false;
      assert.ok(simple.op === undefined || simple.op === '=', `teach this test [${simple.name}${simple.op}]`);
      return simple.op === undefined || node.attrs[simple.name] === simple.value;
    }
    switch (simple.name) {
      case 'root': return node.parent === null;
      case 'not': return !simple.args!.some((arg) => matchesComplex(arg, node, hover));
      case 'is': case 'where': return simple.args!.some((arg) => matchesComplex(arg, node, hover));
      case 'has': { const below = (up: Node_): boolean => up.children.some((child) => simple.args!.some((arg) => matchesComplex(arg, child, hover)) || below(child)); return below(node); }
      case 'hover': { for (let up = hover; up; up = up.parent) if (up === node) return true; return false; }
      case 'first-child': return node.parent?.children[0] === node;
      case 'last-child': return node.parent?.children[node.parent.children.length - 1] === node;
      case 'empty': return !node.text && !node.children.length;
      case 'disabled': return 'disabled' in node.attrs;
      case 'focus-visible': case 'focus': case 'focus-within': case 'active': case 'checked': case 'target': return false;
      default: return assert.fail(`teach this test :${simple.name}`);
    }
  });
}
function matchesComplex(complex: Complex, node: Node_, hover: Node_ | null, at = complex.compounds.length - 1): boolean {
  if (!matchesCompound(complex.compounds[at], node, hover)) return false;
  if (at === 0) return true;
  const how = complex.combinators[at - 1];
  if (how === '>') return node.parent !== null && matchesComplex(complex, node.parent, hover, at - 1);
  if (how === ' ') { for (let up = node.parent; up; up = up.parent) if (matchesComplex(complex, up, hover, at - 1)) return true; return false; }
  const before = node.parent ? node.parent.children.slice(0, node.parent.children.indexOf(node)) : [];
  return how === '+' ? before.length > 0 && matchesComplex(complex, before[before.length - 1], hover, at - 1) : before.some((sibling) => matchesComplex(complex, sibling, hover, at - 1));
}
function substitute(value: string, lookup: (name: string) => string | undefined): string {
  for (;;) {
    const at = value.lastIndexOf('var(');
    if (at < 0) return value;
    const close = closing(value, at + 3);
    const inner = value.slice(at + 4, close), comma = inner.indexOf(',');
    const held = lookup((comma < 0 ? inner : inner.slice(0, comma)).trim()) ?? (comma < 0 ? 'invalid' : inner.slice(comma + 1).trim());
    value = value.slice(0, at) + held + value.slice(close + 1);
  }
}
function rgbaOf(text: string): Rgba | null {
  const value = text.trim().toLowerCase();
  if (value === 'transparent' || value === 'none') return [0, 0, 0, 0];
  const hex = value.match(/^#([0-9a-f]{3,8})$/);
  if (hex) {
    const digits = hex[1].length <= 4 ? [...hex[1]].map((c) => c + c).join('') : hex[1];
    if (digits.length !== 6 && digits.length !== 8) return null;
    const byte = (at: number) => Number.parseInt(digits.slice(at, at + 2), 16);
    return [byte(0), byte(2), byte(4), digits.length === 8 ? byte(6) / 255 : 1];
  }
  const rgb = value.match(/^rgba?\(([^()]+)\)$/);
  if (rgb) {
    const [channels, slash] = rgb[1].split('/');
    const parts = channels.split(/[\s,]+/).filter(Boolean).map(Number);
    const alpha = slash === undefined ? parts[3] ?? 1 : slash.trim().endsWith('%') ? Number.parseFloat(slash) / 100 : Number.parseFloat(slash);
    return parts.length >= 3 && [...parts, alpha].every(Number.isFinite) ? [parts[0], parts[1], parts[2], alpha] : null;
  }
  const mix = value.match(/^color-mix\(in srgb,(.+)\)$/);
  if (mix) {
    const [a, b] = splitTop(mix[1], ',').map((part) => { const m = part.match(/^(.*?)(?:\s+([\d.]+)%)?$/)!; return { color: rgbaOf(m[1]), share: m[2] === undefined ? undefined : Number(m[2]) / 100 }; });
    if (!a?.color || !b?.color || a.color[3] !== 1 || b.color[3] !== 1) return null;
    const first = a.share ?? (b.share === undefined ? 0.5 : 1 - b.share), second = b.share ?? 1 - first;
    return [0, 1, 2].map((i) => (a.color![i] * first + b.color![i] * second) / (first + second)).concat(1) as Rgba;
  }
  return null;
}
const over = (top: Rgba, under: Rgba): Rgba => [0, 1, 2].map((i) => top[i] * top[3] + under[i] * (1 - top[3])).concat(1) as Rgba;
const light = ([r, g, b]: Rgba): number => 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
const UA_COLORED = ['button', 'input', 'select', 'textarea', 'dialog'];
const CONTROLS = ['button', 'input', 'select', 'textarea'];
/** What the cascade leaves on `node`: its custom properties, its text color, its SVG fill and the background behind its text. */
function stylesOf(rules: Rule_[], node: Node_, dark: boolean, hover: Node_ | null, memo: Map<Node_, Styles>): Styles {
  const known = memo.get(node);
  if (known) return known;
  const parent = node.parent ? stylesOf(rules, node.parent, dark, hover, memo) : null;
  const won = new Map<string, { rank: number[]; value: string }>();
  for (const rule of rules) {
    if (!applies(rule.media, dark) || !matchesComplex(rule.selector, node, hover)) continue;
    for (const decl of rule.decls) {
      const prop = decl.prop === 'background-color' ? 'background' : decl.prop;
      const rank = [decl.important ? 1 : 0, rule.weight, rule.order], held = won.get(prop)?.rank;
      if (!held || rank[0] > held[0] || (rank[0] === held[0] && (rank[1] > held[1] || (rank[1] === held[1] && rank[2] > held[2])))) won.set(prop, { rank, value: decl.value });
    }
  }
  const custom = new Map(parent?.custom);
  const resolve = (name: string, seen: string[]): string | undefined => {
    const own = won.get(name);
    if (!own) return parent?.custom.get(name);
    assert.ok(!seen.includes(name), `${name} refers to itself`);
    return substitute(own.value, (inner) => resolve(inner, [...seen, name]));
  };
  for (const name of won.keys()) if (name.startsWith('--')) custom.set(name, resolve(name, [])!);
  const value = (prop: string) => { const own = won.get(prop); return own ? substitute(own.value, (name) => custom.get(name)).trim() : undefined; };
  const inherits = (held: string | undefined) => held === undefined || /^(inherit|currentcolor)$/i.test(held);
  const color = inherits(value('color')) ? (value('color') === undefined && UA_COLORED.includes(node.tag) ? 'ua' : parent?.color ?? '#000') : value('color')!;
  const fill = value('fill') === undefined || /^inherit$/i.test(value('fill')!) ? parent?.fill ?? '#000' : /^currentcolor$/i.test(value('fill')!) ? color : value('fill')!;
  let ground: Rgba | 'ua' = parent?.ground ?? [255, 255, 255, 1];
  const background = value('background');
  if (background === undefined) { if (UA_COLORED.includes(node.tag)) ground = 'ua'; }
  else {
    const token = rgbaOf(background) ? background : background.match(/#[0-9a-f]{3,8}\b|rgba?\([^()]*\)|color-mix\((?:[^()]|\([^()]*\))*\)|\btransparent\b|\bnone\b/i)?.[0];
    const own = token === undefined ? null : rgbaOf(token);
    assert.ok(own, `teach this test the background "${background}" of ${node.label}`);
    ground = own[3] === 1 ? own : ground === 'ua' ? 'ua' : over(own, ground);
  }
  // A disabled control with no opacity of its own is left to the browser's own disabled look.
  const faded = value('opacity');
  const opacity = faded === undefined ? ('disabled' in node.attrs && CONTROLS.includes(node.tag) ? 'ua' : 1) : Number.parseFloat(faded);
  assert.ok(opacity === 'ua' || Number.isFinite(opacity), `teach this test the opacity "${faded}" of ${node.label}`);
  const styles = { custom, color, fill, ground, opacity };
  memo.set(node, styles);
  return styles;
}
const outranks = (rank: number[], held: number[] | undefined): boolean =>
  !held || rank[0] > held[0] || (rank[0] === held[0] && (rank[1] > held[1] || (rank[1] === held[1] && rank[2] > held[2])));
/** The color and opacity the author's `::placeholder` rules give `node`; undefined where the browser's own would show. */
function placeholderOf(rules: Rule_[], node: Node_, dark: boolean, hover: Node_ | null, styles: Styles): { color?: string; opacity?: number } {
  const won = new Map<string, { rank: number[]; value: string }>();
  for (const rule of rules) {
    const { compounds, combinators } = rule.selector;
    const last = compounds[compounds.length - 1];
    if (!last.some((simple) => simple.kind === 'element' && simple.name === 'placeholder') || !applies(rule.media, dark)) continue;
    if (!matchesComplex({ compounds: [...compounds.slice(0, -1), last.filter((simple) => simple.kind !== 'element')], combinators }, node, hover)) continue;
    for (const decl of rule.decls) {
      const rank = [decl.important ? 1 : 0, rule.weight, rule.order];
      if ((decl.prop === 'color' || decl.prop === 'opacity') && outranks(rank, won.get(decl.prop)?.rank)) won.set(decl.prop, { rank, value: decl.value });
    }
  }
  const of = (prop: string) => { const own = won.get(prop); return own ? substitute(own.value, (name) => styles.custom.get(name)).trim() : undefined; };
  const opacity = of('opacity');
  return { color: of('color'), opacity: opacity === undefined ? undefined : Number.parseFloat(opacity) };
}
type Reading = { ratio: number } | { said: string };
/** The ratio of a text (or an empty field's placeholder) to the ground behind it, through every opacity above it. */
function readingOf(rules: Rule_[], node: Node_, dark: boolean, hover: Node_ | null, memo: Map<Node_, Styles>, placeholder: boolean): Reading {
  const styles = stylesOf(rules, node, dark, hover, memo);
  let paint = node.tag === 'text' ? styles.fill : styles.color, fade = 1;
  if (placeholder) {
    const held = placeholderOf(rules, node, dark, hover, styles);
    if (held.color === undefined || held.opacity === undefined) return { said: 'draws the browser’s own placeholder' };
    [paint, fade] = [held.color, held.opacity];
  }
  const own = paint === 'ua' ? null : rgbaOf(paint);
  if (!own || styles.ground === 'ua') return { said: `draws ${own ? 'the browser’s own background' : `"${paint}"`}` };
  let ground: Rgba = styles.ground, ink = over([own[0], own[1], own[2], own[3] * fade], ground);
  for (let up: Node_ | null = node; up; up = up.parent) {
    const { opacity } = stylesOf(rules, up, dark, hover, memo);
    if (opacity === 'ua') return { said: 'takes the browser’s own disabled look' };
    if (opacity >= 1) continue;
    const behind = up.parent ? stylesOf(rules, up.parent, dark, hover, memo).ground : [255, 255, 255, 1] as Rgba;
    if (behind === 'ua') return { said: 'draws the browser’s own background' };
    [ink, ground] = [over([ink[0], ink[1], ink[2], opacity], behind), over([ground[0], ground[1], ground[2], opacity], behind)];
  }
  const [a, b] = [light(ink), light(ground)];
  return { ratio: (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05) };
}
type Memos = Map<Node_ | null, Map<Node_ | null, Map<Node_, Styles>>>;
/** Every state a text is read in: at rest and under the pointer, with its control enabled and disabled, and an empty field's placeholder. */
function eachReading(rules: Rule_[], node: Node_, dark: boolean, memos: Memos, visit: (reading: Reading, where: string) => void): void {
  let target: Node_ | null = node, control: Node_ | null = node;
  while (target && !['a', 'button', 'summary'].includes(target.tag)) target = target.parent;
  while (control && !CONTROLS.includes(control.tag)) control = control.parent;
  const holder = ['input', 'textarea'].includes(node.tag) && 'placeholder' in node.attrs;
  for (const off of control ? [null, control] : [null]) {
    if (off) off.attrs.disabled = '';
    try {
      const byHover = memos.get(off) ?? memos.set(off, new Map()).get(off)!;
      for (const hover of target ? [null, target] : [null]) {
        const memo = byHover.get(hover) ?? byHover.set(hover, new Map()).get(hover)!;
        for (const placeholder of holder ? [false, true] : [false]) {
          visit(readingOf(rules, node, dark, hover, memo, placeholder), `${node.label}${off ? ' (disabled)' : ''}${hover ? ' (pointer over)' : ''}${placeholder ? ' (placeholder)' : ''}`);
        }
      }
    } finally { if (off) delete off.attrs.disabled; }
  }
}
/** A page from an outline: two spaces a level, `tag.class#id[attr=value]`, and `"…"` when the element holds text of its own. */
function treeOf(outline: string): Node_ {
  const make = (tag: string, parent: Node_ | null): Node_ => ({ tag, id: '', classes: [], attrs: {}, text: false, parent, children: [], label: tag });
  const html = make('html', null);
  const stack: { indent: number; node: Node_ }[] = [{ indent: -1, node: html }];
  for (const line of outline.split('\n')) {
    if (!line.trim()) continue;
    const m = line.trim().match(/^([a-z][a-z0-9]*)((?:[.#][\w-]+|\[[\w-]+(?:=[^\]]*)?\])*)(\s+"[^"]*")?$/);
    assert.ok(m, `outline line: ${line}`);
    const indent = line.search(/\S/);
    while (stack[stack.length - 1].indent >= indent) stack.pop();
    const parent = stack[stack.length - 1].node;
    const node = make(m[1], parent);
    for (const [, kind, name, attr, , held] of m[2].matchAll(/([.#])([\w-]+)|\[([\w-]+)(=([^\]]*))?\]/g)) {
      if (kind === '.') node.classes.push(name);
      else if (kind === '#') node.id = name;
      else node.attrs[attr] = held ?? '';
    }
    node.text = m[3] !== undefined;
    const short = `${m[1]}${node.id ? `#${node.id}` : ''}${node.classes.map((name) => `.${name}`).join('')}${'data-state' in node.attrs ? `[data-state=${node.attrs['data-state']}]` : ''}`;
    node.label = [parent.parent ? parent.label.split(' > ').slice(-1)[0] : '', short].filter(Boolean).join(' > ');
    parent.children.push(node);
    stack.push({ indent, node });
  }
  return html;
}

const under = (indent: number, ...blocks: string[]): string =>
  blocks.join('\n').split('\n').filter((line) => line.trim()).map((line) => ' '.repeat(indent) + line).join('\n');
const BRAND = `
a.forma-brand
  span.forma-mark-tile
    span.forma-mark
  span "forma"
    span.forma-dot "."`;
const PRESENTATION_HEADER = `
div[data-app-presentation-header]
  p.app-description "The app's introduction"
  div.app-actions
    button.app-action[data-app-action=a] "An app button"`;
const NOTES = `
p.sample-note[data-sample-data] "Charts and tables here read sample data."
  span.badge "Sample data"
p.demo-note[data-demo-data] "The organization here is made up."
  span.badge "Synthetic data"`;
// src/record-components/parts.tsx. Its filter buttons start disabled until the
// script enables them; they are measured enabled, as a reader uses them.
const RECORD_COMPONENT = `
div.record-components
  section.record-component.view[data-record-component=r][data-state=ready]
    h2 "Title"
    form.record-filter-form[data-record-filters=r]
      fieldset.record-filter[data-record-filter=f]
        legend "Status"
        label "Contains"
          input[type=search][data-filter-value=f] "typed"
        label "Equals"
          select[data-filter-value=f] "All"
        div
          label "From"
            input[type=date][data-filter-start=f] "2026-12-03"
      button[type=submit][data-record-filter-enable] "Apply filters"
      button[type=button][data-record-filter-enable][data-record-filter-reset] "Reset filters"
      noscript "Filtering needs JavaScript."
    p.state[role=status] "12 records"
    p.record-metric.record-countdown[role=timer] "00:42"
    p.record-metric "1,250.00"
    div.record-budget
      p "Budget 5,000.00"
    figure.record-groups
      ol
        li
          span "Travel"
          strong "420.00"
          svg.record-bar-track
            rect.record-bar
      figcaption "Values cover all matching saved records."
    div.shared-table[role=region]
      table
        thead
          tr
            th[scope=col] "Column"
        tbody
          tr[data-record-version=1]
            td "Cell"
    details.receipt
      summary "Calculation details"
      code "sha256"
      pre "{}"`;
const STATES = ['ready', 'empty', 'failed', 'denied', 'loading', 'idle'];
/** A view card: `axis` is how the page nests the chart's labels, `wrap` the table's wrapper, `open` the receipt. */
const view = (state: string, axis: string, table: string, receipt: string) => `
section.view[data-view=v][data-state=${state}]
  h2 "Title"
  p.state[role=status] "The view's message"
    span.badge "${state}"
  dl.summary
    div
      dt "Label"
      dd.value "42"
  figure.document-chart
    svg.document-chart-svg
${under(6, axis)}
      g.cv-bars
        rect.cv-bar
      g.cv-series
        path.document-area
        path.document-line
    figcaption "Caption"
${under(2, table)}
  ${receipt}
    summary "Receipt"
      code "sha256"
    dl
      div
        dt "Label"
        dd
          code "value"
    pre "{}"`;
const TABLE = `
table
  thead
    tr
      th[scope=col] "Column"
  tbody
    tr
      td.value "Cell"`;
const FORM = `
section.view.document-form[data-document-form=f]
  h2 "Title"
  form[data-command=c]
    div.document-field
      label
        span "Label"
        input[type=text] "typed"
      label
        span "Label"
        select "Choice"
      fieldset.document-choices
        legend "Label"
        label.document-choice "Choice"
          input[type=checkbox]
      p "Label: held value"
    button[type=submit] "Save"
    p[role=status][data-command-status] "Saving…"`;
// The dialog src/presentation/presentation.ts opens inside the app for an app button.
const COMPONENT_DIALOG = `
dialog.app-component-dialog[data-modal-above]
  header.app-dialog-head
    h2 "An app button"
    button.app-dialog-close[type=button] "Close"
  div.app-dialog-body[data-app-dialog-body]
    article.document-part[data-component=c]
${under(6, view('ready', 'text.document-axis "10"', TABLE, 'details.receipt[open]'), FORM)}`;
const FOOTER = `
footer.site-footer
  nav.site-footer-nav
    div
      h2.site-footer-heading "Forma Canvas"
      ul
        li
          a "Home"
  p.site-footer-bottom
    span.site-footer-brand
      span.forma-mark-tile
        span.forma-mark
      span "forma"
        span.forma-dot "."
    span "© 2026 Forma"`;
// The panel src/ask/panel.ts mounts in the page's [data-document-ask].
const ASK = `
div.context-ask[data-document-ask]
  p.context-ask-label[role=status] "This app"
  form.context-ask-form
    input[type=text][placeholder] "A question"
    button[type=submit] "Ask"
  div.context-ask-output "Reading…"
    section.context-ask-answer
      p "The answer"
      details
        summary "Receipts (1)"
        ol
          li "A reference"
            pre "{}"`;
// The dialogs the work page's scripts append to <body>: src/sharing/dialog.ts and src/presentation/editor.ts.
const SHARE_DIALOG = `
dialog.share-dialog
  header.share-dialog-head
    h2#share-title "Share this app"
    button.share-close[type=button] "Close"
  p.share-app-title "Title"
  section.share-team
    h3#share-team-title "People in your organization"
    div.share-team-content
      p.share-description "Choose who can open this app."
      form.share-create.share-team-form
        label "Person"
          select[name=grantee] "Choose a person"
        label "Access"
          select[name=role] "Can view"
        button.share-primary[type=submit] "Share"
      p.share-status[role=status] "Shared."
      p.share-help.share-private-note "This app has private lists."
      h4.share-team-list-title "Shared with"
      div.share-people.share-team-list
        p.share-empty "Not shared with anyone yet."
        section.share-person.share-member
          div
            strong "A member"
            p.share-help "Can view"
          div.share-person-actions
            button.share-danger[type=button] "Remove access"
      div.share-everyone
        strong "Everyone in the organization"
        p.share-help "Not shared with everyone."
        div.share-everyone-actions
          label "Access for everyone"
            select[name=everyone_role] "Can view"
          button.share-secondary[type=button] "Share with everyone"
          button.share-danger.share-stop[type=button] "Stop sharing with everyone"
      button.share-secondary.share-retry[type=button] "Try again"
      div.share-confirm
        p.share-confirm-text "Stop sharing?"
        button.share-primary[type=button] "Stop sharing"
        button.share-secondary[type=button] "Cancel"
  h3.share-outside "Someone outside your organization"
  p.share-policy "Private link · Live data · View only"
  p.share-description "Only the named recipient can open this app."
  form.share-create
    label "Recipient email"
      input[type=email][name=recipient_email][placeholder] "typed"
    label "Access expires in"
      select[name=expires_in_days] "7 days"
    label.share-check
      input[type=checkbox][name=allow_add_to_canvas]
      span "Allow adding this app to their canvas"
    p.share-help "Adding creates a connected view."
    button.share-primary[type=submit] "Share app"
    p.share-status[role=status] "Copied."
      a "Open private link"
  h3 "People you’ve shared with"
  div.share-people
    p.share-empty "No named recipients yet."
    section.share-person
      div
        strong "someone@example.com"
        p.share-help "active · Expires"
      div.share-person-actions
        button.share-secondary[type=button] "Copy private link"
        button.share-danger[type=button] "Remove access"
  button.share-secondary[type=button] "Refresh access list"`;
const EDITOR_DIALOG = `
dialog.presentation-editor[data-presentation-editor]
  form.presentation-editor-form
    h2#presentation-editor-title "Design your app"
    p.presentation-editor-lead "Arrange components, choose a theme."
    p.presentation-editor-status[role=status] "Loading app settings…"
    div.presentation-editor-body
      label.presentation-editor-field
        span "App introduction"
        textarea "typed"
      fieldset.presentation-editor-theme
        legend "Appearance"
        label.presentation-editor-field
          span "Mode"
          select "Dark"
      h3 "Sections"
      div.presentation-editor-sections
        div.presentation-editor-section
          input[type=text] "typed"
          button[type=button] "↑"
          button[type=button] "Remove"
      button[type=button] "Add section"
      h3 "Components"
      div.presentation-editor-components
        div.presentation-editor-component
          span "A component"
          select "A section"
          button[type=button] "↑"
          label "Hide in my views on this browser"
            input[type=checkbox]
      p "Hidden components stay in the app."
      button[type=button] "Save my view preferences"
      p[role=status] "Saved."
      h3 "App buttons"
      div.presentation-editor-actions
        p "No app buttons yet."
        fieldset.presentation-editor-action
          legend "Button 1"
          label.presentation-editor-field
            span "Label"
            input[type=text] "typed"
          button[type=button] "Remove"
      button[type=button] "Add button"
      p.presentation-editor-note "Saving updates this app’s design."
    footer
      button[type=button] "Cancel"
      button.presentation-editor-save[type=submit] "Save app design"`;
const APP_ATTRS = '[data-presentation={}][data-app-mode=MODE][data-app-accent=ACCENT][data-app-density=default][data-app-font=default]';
// src/work/app.tsx, with what src/work/render.ts and the page's scripts add.
const WORK_PAGE = `
body
  div#app
    div.site
      main.page.work.composed-app[data-document]${APP_ATTRS}
${under(8, BRAND, '  span.forma-product "canvas"', 'h1[data-document-title] "Title"', PRESENTATION_HEADER, 'p.lede "Your app, connected to your canvas."', NOTES)}
        p
          a "Open on the canvas"
        div.document-actions
          button.share-primary[type=button][data-manage-share] "Share app"
          button[type=button][data-edit-presentation] "Edit app"
          button[type=button][data-ask-app] "Ask about this app"
${under(8, ASK)}
        p.document-status[role=status][data-document-status]
          span[data-document-state] "Updates connect when this page opens."
          button[type=button] "Refresh"
          a "Reload app"
        p "Changes appear here and on your canvas."
        section[aria-label=Records]
          h2 "Records"
          ul
            li
              a "A record"
        form.run
          div
            label "Window start (UTC, optional)"
            input#window_start[type=datetime-local] "2026-12-03T00:00:00"
          button[type=submit] "Run views"
        p.notice[role=alert] "The window was not accepted."
        div.document-parts[data-document-parts]
          section.app-section[data-app-section=s]
            h2.app-section-title "A section"
            div.app-section-grid
          article.document-part[data-document-part=p][data-component=p][data-view=p][data-kind=view]
${under(12, RECORD_COMPONENT)}
            section.view.document-note
              h2 "Title"
              p "A note"
            form.document-selection[data-document-selection]
              label
                span "Title: choose a record"
                select "A record"
              button[type=submit] "Open record in this form"
            p.document-form-message "A message"
${under(12, FORM, ...STATES.map((state) => view(state, 'g.document-grid\n  line\nline.document-grid\ng.document-axis\n  text "10"\ntext.document-axis "10"', TABLE, 'details.receipt[open]')))}
            button.document-ask-part[type=button][data-ask-card] "Ask about this part"
        div[data-document-records]
          section.view.document-records[data-collection=c]
            h2 "Title"
            p "A summary"
            table
              thead
                tr
                  th[scope=col] "Column"
              tbody
                tr
                  td "Cell"
                  td
                    a "Open record"
                    small "Revision 1"
          p.notice "Showing the newest records."
        div.document-forms[data-document-forms]
${under(10, FORM)}
        p
          a "Workspace"
${under(8, COMPONENT_DIALOG)}
${under(6, FOOTER)}
${under(2, SHARE_DIALOG, EDITOR_DIALOG)}`;
// src/shared/app.tsx with src/shared/parts.tsx.
const SHARED_PAGE = `
body
  div#app
    div.site
      main.page.work.shared-page.composed-app[data-shared-page]${APP_ATTRS}
${under(8, BRAND)}
        header.shared-page-head
          p.share-policy "Private · Live · View only"
          h1 "Title"
          p.shared-by "Shared by a member"
          p[data-shared-message] "A message"
${under(10, NOTES)}
        form.shared-actions
          button.share-primary[type=submit] "Sign in"
          button.share-secondary[type=submit] "Create account"
        div.shared-actions
          button.share-primary[type=button][data-share-accept] "Accept app invitation"
          a.share-secondary[data-share-open] "Open my connected apps"
          button.share-secondary[type=button] "Refresh"
          p[role=status][data-shared-status] "Added."
${under(8, PRESENTATION_HEADER)}
        div[data-shared-content]
          div.shared-parts[data-shared-parts]
            div.document-parts[data-document-parts]
              article.document-part[data-document-part=p][data-component=p]
${under(16, RECORD_COMPONENT)}
                section.view.document-note
                  h2 "Title"
                  p "A note"
                section.view
                  h2 "Title"
                  p.document-form-message "A message"
${under(16, ...STATES.map((state) => view(state, 'g\n  line.document-grid\n  text.document-axis "10"\ntext.document-axis "10"', `div.shared-table\n${under(2, TABLE)}`, 'details.receipt')))}
            div[data-document-records]
              section.view.document-records[data-collection=c]
                h2 "Title"
                p "A summary"
                div.shared-table
                  table
                    thead
                      tr
                        th[scope=col] "Saved"
                    tbody
                      tr
                        td "Cell"
                        td
                          small "Revision 1"
              p.notice "Showing the newest records."
        footer.shared-footnote "A connected view of the original app."
        form
          button.share-secondary[type=submit] "Sign out of shared apps"
${under(8, COMPONENT_DIALOG)}
${under(6, FOOTER)}`;
// The lowest text ratio in each region of the two pages, after the round-3 fix:
// inside the composed app, in the site footer under it, and in the two dialogs
// the work page appends to <body> (sharing, the design editor).
const TEXT_LOWEST = [
  ...['dark', 'default', 'light'].map((mode) => `a dialog on the page, dark reader, ${mode} app: 4.67 dialog.share-dialog > p.share-policy, default accent`),
  ...['dark', 'default', 'light'].map((mode) => `a dialog on the page, light reader, ${mode} app: 4.67 dialog.share-dialog > p.share-policy, default accent`),
  'the app, dark reader, dark app: 7.95 div.app-actions > button.app-action, crimson accent',
  'the app, dark reader, default app: 6.71 span > span.forma-dot, default accent',
  'the app, dark reader, light app: 6.71 span > span.forma-dot, default accent',
  'the app, light reader, dark app: 7.95 div.app-actions > button.app-action, crimson accent',
  'the app, light reader, default app: 6.71 span > span.forma-dot, default accent',
  'the app, light reader, light app: 6.71 span > span.forma-dot, default accent',
  ...['dark', 'default', 'light'].map((mode) => `the site footer, dark reader, ${mode} app: 9.21 div > h2.site-footer-heading, default accent`),
  ...['dark', 'default', 'light'].map((mode) => `the site footer, light reader, ${mode} app: 6.07 span > span.forma-dot, default accent`),
];
const ACCENTS = ['default', 'green', 'crimson', 'amber', 'cyan', 'violet', 'rose', 'ice', 'slate'];

test('the work page and the shared page draw every text at 4.5:1, light and dark', () => {
  const read = (name: string) => readFileSync(new URL(`../src/styles/${name}.css`, import.meta.url), 'utf8');
  // The same sheets, in the same order, as the card-edge test above reads from build.ts.
  const rules = rulesOf([read('themes'), read('app'), read('ask'), read('presentation'), read('presentation-editor'), read('sharing')]);
  // The outlines hold every class the pages' sources name, so a new element cannot go unmeasured.
  const source = (path: string) => readFileSync(new URL(`../src/${path}`, import.meta.url), 'utf8');
  const named = (text: string, pattern: RegExp) => [...text.matchAll(pattern)].flatMap(([, names]) => names.split(/\s+/).filter(Boolean));
  const outlined = (outline: string) => new Set([...outline.matchAll(/\.([\w-]+)/g)].map(([, name]) => name));
  const shared = ['record-components/parts.tsx', 'presentation/header.tsx', 'site/footer.tsx'];
  for (const [outline, paths] of [[`${WORK_PAGE}${SHARED_PAGE}`, ['work/render.ts']], [WORK_PAGE, ['work/app.tsx', 'sharing/dialog.ts', 'presentation/editor.ts', ...shared]], [SHARED_PAGE, ['shared/app.tsx', 'shared/parts.tsx', ...shared]]] as const) {
    const held = outlined(outline);
    for (const path of paths) {
      const names = named(source(path), /\bclass(?:=|: |Name = )["']([\w\s-]+)["']/g);
      assert.ok(names.length, `${path} names its classes`);
      for (const name of names) assert.ok(held.has(name), `${path}: .${name} is not in the page's outline`);
    }
  }
  for (const name of named(source('ask/panel.ts'), /'(context-ask[\w-]*)'/g)) assert.ok(outlined(WORK_PAGE).has(name), `ask/panel.ts: .${name}`);
  for (const name of named(source('presentation/presentation.ts'), /'(app-(?:component-dialog|dialog-[\w-]+|section[\w-]*))'/g)) assert.ok(outlined(WORK_PAGE).has(name), `presentation.ts: .${name}`);
  // No color changes with the window's width or the motion setting, so one window measures them all.
  assert.deepEqual(rules.filter(({ media }) => /max-width|min-width|prefers-reduced-motion/.test(media)).map(({ media }) => media), []);
  const misses = new Map<string, { ratio: number; said: string }>();
  const lowest = new Map<string, { ratio: number; where: string }>();
  let measured = 0;
  for (const [page, outline] of [['work', WORK_PAGE], ['shared', SHARED_PAGE]] as const) {
    for (const mode of ['default', 'light', 'dark']) {
      for (const accent of ACCENTS) {
        const html = treeOf(outline.replace('MODE', mode).replace('ACCENT', accent));
        const texts: Node_[] = [];
        const collect = (node: Node_) => { if (node.text) texts.push(node); node.children.forEach(collect); };
        collect(html);
        for (const dark of [false, true]) {
          const memos: Memos = new Map();
          for (const node of texts) {
            eachReading(rules, node, dark, memos, (reading, where) => {
              const scene = `${page} page, ${dark ? 'dark' : 'light'} reader, ${mode} app`;
              measured += 1;
              const miss = (ratio: number, said: string) => { if (ratio < (misses.get(`${scene}: ${where}`)?.ratio ?? 99)) misses.set(`${scene}: ${where}`, { ratio, said: `${scene}: ${where} ${said}` }); };
              if (!('ratio' in reading)) { miss(0, reading.said); return; }
              const { ratio } = reading;
              if (ratio < 4.5) miss(ratio, `at ${ratio.toFixed(2)}:1 (${accent} accent)`);
              let region = 'the site footer';
              for (let up: Node_ | null = node; up; up = up.parent) {
                if (up.classes.includes('composed-app')) region = 'the app';
                else if (up.tag === 'dialog' && up.parent?.tag === 'body') region = 'a dialog on the page';
              }
              const key = `${region}, ${dark ? 'dark' : 'light'} reader, ${mode} app`;
              if (ratio < (lowest.get(key)?.ratio ?? 99)) lowest.set(key, { ratio, where: `${where}, ${accent} accent` });
            });
          }
        }
      }
    }
  }
  assert.ok(measured > 20000, `the pages were read (${measured} measures)`);
  assert.deepEqual([...misses.values()].map(({ said }) => said), [], `${misses.size} texts under 4.5:1`);
  // The lowest ratio of each region, as recorded in evidence/APP-090/contrast-2026-12-02.md.
  assert.deepEqual([...lowest].map(([key, { ratio, where }]) => `${key}: ${ratio.toFixed(2)} ${where}`).sort(), TEXT_LOWEST);
});

// The other native pages are plain TSX with no script that adds elements, so
// their trees are read from the source itself: every JSX element as it nests,
// components followed through their imports, an element holding text when its
// JSX has words or a value in it. The same cascade then measures each page for
// a light and a dark reader. `/error` loads error.css beside the app's sheets.
function pageOf(entry: string): { html: Node_; unknown: string[] } {
  const components = new Map<string, ts.Node>();
  const unknown: string[] = [];
  let root: ts.Node | undefined;
  const load = (path: string) => {
    const file = ts.createSourceFile(path, readFileSync(new URL(`../src/${path}`, import.meta.url), 'utf8'), ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
    const visit = (node: ts.Node) => {
      if (ts.isFunctionDeclaration(node) && node.name && /^[A-Z]/.test(node.name.text) && node.body) components.set(node.name.text, node.body);
      if (ts.isImportDeclaration(node) && ts.isStringLiteral(node.moduleSpecifier) && node.moduleSpecifier.text.startsWith('.') && node.importClause && !node.importClause.isTypeOnly) {
        const base = new URL(node.moduleSpecifier.text, new URL(path, 'file:///src/')).pathname.replace(/^\/src\//, '');
        const found = [`${base}.tsx`, `${base}.ts`].find((candidate) => { try { readFileSync(new URL(`../src/${candidate}`, import.meta.url)); return true; } catch { return false; } });
        if (found?.endsWith('.tsx')) load(found);
      }
      if (path === entry && ts.isCallExpression(node) && ts.isIdentifier(node.expression) && node.expression.text === 'mount') root = node.arguments[0];
      ts.forEachChild(node, visit);
    };
    visit(file);
  };
  load(entry);
  assert.ok(root, `${entry} mounts a page`);
  const make = (tag: string, parent: Node_ | null): Node_ => ({ tag, id: '', classes: [], attrs: {}, text: false, parent, children: [], label: tag });
  const html = make('html', null);
  // An `h('tag', …)` call is an element too, written without JSX.
  const isH = (node: ts.Node): node is ts.CallExpression => ts.isCallExpression(node) && ts.isIdentifier(node.expression) && node.expression.text === 'h';
  const holdsJsx = (node: ts.Node): boolean => ts.isJsxElement(node) || ts.isJsxSelfClosingElement(node) || ts.isJsxFragment(node) || isH(node) || (ts.forEachChild(node, holdsJsx) ?? false);
  const literal = (node: ts.Expression | undefined) => node && (ts.isStringLiteral(node) || ts.isNoSubstitutionTemplateLiteral(node)) ? node.text : undefined;
  const add = (tag: string, attrs: [string, string | undefined][], parent: Node_): Node_ => {
    const node = make(tag, parent);
    for (const [name, value] of attrs) {
      if (name === 'class' && value === undefined) unknown.push(`${entry}: a <${tag}> whose class is computed`);
      if (name === 'class') node.classes = (value ?? '').split(/\s+/).filter(Boolean);
      else if (name === 'id') node.id = value ?? '';
      else node.attrs[name] = value ?? '';
    }
    // What a reader types or picks is text in the control's color.
    node.text = tag === 'select' || tag === 'textarea' || (tag === 'input' && !['hidden', 'checkbox', 'radio'].includes(node.attrs.type ?? 'text'));
    node.label = [parent.parent ? parent.label.split(' > ').slice(-1)[0] : '', `${tag}${node.id ? `#${node.id}` : ''}${node.classes.map((name) => `.${name}`).join('')}`].filter(Boolean).join(' > ');
    parent.children.push(node);
    return node;
  };
  const walk = (node: ts.Node, parent: Node_, depth: number) => {
    assert.ok(depth < 40, `${entry}: components nest without end`);
    if (ts.isJsxFragment(node)) { for (const child of node.children) walk(child, parent, depth); return; }
    if (ts.isJsxText(node)) { if (node.text.trim()) parent.text = true; return; }
    if (ts.isJsxExpression(node)) {
      if (!node.expression) return;
      if (holdsJsx(node.expression)) walk(node.expression, parent, depth);
      else if ((literal(node.expression) ?? 'x').trim()) parent.text = true;
      return;
    }
    if (ts.isJsxElement(node) || ts.isJsxSelfClosingElement(node)) {
      const opening = ts.isJsxElement(node) ? node.openingElement : node;
      const tag = opening.tagName.getText();
      if (/^[A-Z]/.test(tag)) {
        const body = components.get(tag);
        assert.ok(body, `${entry}: the component <${tag}>`);
        walk(body, parent, depth + 1);
        return;
      }
      const attrs = opening.attributes.properties.filter(ts.isJsxAttribute).map((attribute): [string, string | undefined] => {
        const held = attribute.initializer;
        return [attribute.name.getText(), !held ? '' : ts.isStringLiteral(held) ? held.text : ts.isJsxExpression(held) ? literal(held.expression) : undefined];
      });
      const made = add(tag, attrs, parent);
      if (ts.isJsxElement(node)) for (const child of node.children) walk(child, made, depth);
      return;
    }
    // `h('input', {…}, …children)`, and a component called as a function: `mount(() => Page({…}))`.
    // An h() child is text when it is words or a value, an element when it holds one.
    if (ts.isCallExpression(node) && ts.isIdentifier(node.expression)) {
      const tag = isH(node) ? literal(node.arguments[0]) : undefined;
      assert.ok(!isH(node) || tag !== undefined, `${entry}: an h() call whose tag is computed`);
      if (tag !== undefined) {
        const [, props, ...children] = node.arguments;
        const made = add(tag, props && ts.isObjectLiteralExpression(props) ? props.properties.filter(ts.isPropertyAssignment).map((p): [string, string | undefined] => [p.name.getText().replace(/['"]/g, ''), literal(p.initializer)]) : [], parent);
        for (const child of children) {
          if (holdsJsx(child)) walk(child, made, depth);
          else if (child.kind !== ts.SyntaxKind.NullKeyword && (literal(child) ?? 'x').trim()) made.text = true;
        }
        return;
      }
      const body = components.get(node.expression.text);
      if (body) { walk(body, parent, depth + 1); return; }
    }
    ts.forEachChild(node, (child) => walk(child, parent, depth));
  };
  walk(root, add('div', [['id', 'app']], add('body', [], html)), 0);
  return { html, unknown };
}

const NATIVE_PAGES: [string, string, string[]][] = [
  ['/', 'home/app.tsx', []], ['/about', 'about/app.tsx', []], ['/notice', 'notice/app.tsx', []], ['/invite', 'invite/app.tsx', []],
  ['/signin', 'signin/app.tsx', []], ['/auth/pending', 'pending/app.tsx', []], ['/auth/callback', 'denied/app.tsx', []],
  ['/error', 'error/app.tsx', ['error']], ['/workspace', 'workspace/app.tsx', []], ['/record', 'record/app.tsx', []],
];

const H_WRITTEN: Record<string, string[]> = {
  '/signin': ['form.entry.signin-entry > input#signin-workspace'],
  '/record': ['tr > th', 'tr > td', 'tr > td.muted', 'p.field > label', 'label > span.muted', 'p.field > input'],
};

test('the other native pages draw every text at 4.5:1 for a light and a dark reader', () => {
  const read = (name: string) => readFileSync(new URL(`../src/styles/${name}.css`, import.meta.url), 'utf8');
  const build = readFileSync(new URL('../build.ts', import.meta.url), 'utf8');
  const misses: string[] = [];
  let measured = 0;
  for (const [route, entry, extra] of NATIVE_PAGES) {
    assert.ok(build.includes(`'${route}': { js: ['${entry.split('/')[0] === 'home' ? 'home' : entry.split('/')[0]}'], css: [${['app', ...extra].map((name) => `'${name}'`).join(', ')}] }`), `${route} loads ${['app', ...extra].join(' and ')}`);
    const rules = rulesOf([read('themes'), read('app'), read('ask'), read('presentation'), read('presentation-editor'), ...extra.map(read)]);
    const { html, unknown } = pageOf(entry);
    assert.deepEqual(unknown, [], route);
    const texts: Node_[] = [];
    const collect = (node: Node_) => { if (node.text) texts.push(node); node.children.forEach(collect); };
    collect(html);
    assert.ok(texts.length >= 3, `${route} was read (${texts.length} texts)`);
    // Elements written as h() calls, not JSX, are read too (APP-090 review round 5).
    for (const label of H_WRITTEN[route] ?? []) assert.ok(texts.some((node) => node.label === label), `${route} reads ${label}, written with h()`);
    for (const dark of [false, true]) {
      const memos: Memos = new Map();
      for (const node of texts) {
        eachReading(rules, node, dark, memos, (reading, label) => {
          const where = `${route}, ${dark ? 'dark' : 'light'} reader: ${label}`;
          measured += 1;
          if (!('ratio' in reading)) misses.push(`${where} ${reading.said}`);
          else if (reading.ratio < 4.5) misses.push(`${where} at ${reading.ratio.toFixed(2)}:1`);
        });
      }
    }
  }
  assert.ok(measured > 600, `the pages were read (${measured} measures)`);
  assert.deepEqual(misses, [], `${misses.length} texts under 4.5:1`);
});

// APP-090 review round 5: the Ask button has no border, so a dashed border
// style draws nothing; its busy state shows as a dashed outline in its own
// text color, which already clears 4.5:1 on the button.
test('the borderless Ask button shows its busy state with a dashed line', () => {
  const ask = readFileSync(new URL('../src/styles/ask.css', import.meta.url), 'utf8');
  assert.match(ask, /\.context-ask-form button\s*\{[^}]*border:\s*0/, 'the Ask button is borderless');
  const busy = /\.context-ask-form button:disabled\s*\{([^}]*)\}/.exec(ask)?.[1] ?? '';
  assert.match(busy, /outline:\s*1px dashed currentColor/, 'a busy Ask button draws a dashed outline');
  assert.match(busy, /outline-offset:\s*-\d+px/, 'inside its edge');
});
