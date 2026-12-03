// APP-243 (DS-68): the canvas performance harness.
//
// Ninety cards on the canvas this app ships (the vendored canvas in
// `app/admin/src/canvas-vendor/` with the app's own stylesheets), in a real
// headless browser, measured the way the earlier canvas's
// `performance-regression.ts` measured its three canvas interactions: the
// time 500 pan moves, 500 card-drag moves and 200 zoom steps take to handle,
// and the time until two animation frames have passed after each (two
// `requestAnimationFrame` callbacks, that script's wait: one fully drawn
// frame, so a settled time cannot go much below two frame intervals). The
// six budgets are that script's canvas budgets, unchanged.
//
// It needs no server, sign-in or data: the page is built here from source
// with esbuild and loaded with `setContent`. So it measures the canvas layer
// (camera moves, parking, containment, drag), not the board's data loading
// or its re-flow after results arrive.
//
//   PLAYWRIGHT_MODULE=/absolute/path/to/playwright/index.mjs \
//     node app/scripts/canvas_perf_browser.mjs --output=.cache/reports/canvas-perf
//
// Use an installed Playwright and Chrome, as the other browser scripts here
// do (`COMPOSED-BROWSER.md`); nothing is downloaded. `--report-only` writes
// the report and exits 0 even over budget (a loaded machine). `--runs=N`
// sets how many times each interaction is measured (default 5; the median is
// judged). `--channel=chromium` uses Playwright's own browser, not Chrome.
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { loadavg } from 'node:os';
import { dirname, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const HERE = dirname(fileURLToPath(import.meta.url));
const ADMIN = resolve(HERE, '../admin');

/** The fixture: ten columns by nine rows of cards. */
export const CARDS = 90;
export const VIEWPORT = { width: 1600, height: 1000 };
/** The earlier canvas's budgets for the same three interactions (milliseconds). */
export const BUDGETS = [
  { metric: 'canvas_pan_500_events_ms', maximum: 30 },
  { metric: 'canvas_pan_settled_ms', maximum: 140 },
  { metric: 'canvas_drag_500_events_ms', maximum: 100 },
  { metric: 'canvas_drag_settled_ms', maximum: 180 },
  { metric: 'canvas_zoom_200_events_ms', maximum: 30 },
  { metric: 'canvas_zoom_settled_ms', maximum: 120 },
];
/** The stylesheets `/canvas` loads that shape a card on the canvas, in page order. */
export const STYLES = ['src/styles/themes.css', 'src/styles/app.css', 'src/canvas-vendor/canvas.css', 'src/styles/canvas.css', 'src/styles/app-window.css'];

export function median(samples) {
  const sorted = [...samples].sort((left, right) => left - right);
  if (!sorted.length) return NaN;
  const middle = Math.floor(sorted.length / 2);
  return sorted.length % 2 ? sorted[middle] : (sorted[middle - 1] + sorted[middle]) / 2;
}

const rounded = (value) => Math.round(value * 100) / 100;

/** Each budget against the report's value: a missing or non-finite value is over budget. */
export function judge(metrics, budgets = BUDGETS) {
  return budgets.map(({ metric, maximum }) => {
    const value = metrics[metric];
    return { metric, value: Number.isFinite(value) ? value : null, maximum, ok: Number.isFinite(value) && value <= maximum };
  });
}

/** The medians of `samples` (one object per run) as the report's metrics. */
export function summarize(samples) {
  const metrics = {};
  for (const key of Object.keys(samples[0] ?? {})) metrics[key] = rounded(median(samples.map((sample) => sample[key])));
  return metrics;
}

/** The page's script: mounts the fixture on the real canvas and exposes one measured run. */
export const FIXTURE_ENTRY = `
import { WidgetCanvas, createCanvasItem, createCanvasSurface } from './canvas-vendor/index';
const CARDS = ${CARDS};
const KINDS = ['summary', 'chart', 'table', 'status', 'timeline', 'records'];
const host = document.getElementById('cv-canvas');
const surface = createCanvasSurface(host, { className: 'cv-surface', navigatorLabel: 'Canvas navigator' });
const canvas = new WidgetCanvas(surface.elements, { maxItems: CARDS + 10 });
const node = (tag, attributes = {}, ...children) => {
  const element = document.createElement(tag);
  for (const [name, value] of Object.entries(attributes)) element.setAttribute(name, value);
  element.append(...children);
  return element;
};
for (let index = 0; index < CARDS; index += 1) {
  const kind = KINDS[index % KINDS.length];
  const rows = Array.from({ length: 8 }, (_, row) => node('tr', {},
    node('td', {}, 'Vendor ' + (row + 1)), node('td', {}, kind), node('td', {}, '$' + (1200 + index * 37 + row * 11))));
  const card = node('article', { class: 'cv-card cv-view', 'data-card': 'c-perf-' + index, 'data-kind': kind, 'data-state': 'ready' },
    node('header', { class: 'cv-card-head', 'data-canvas-drag-handle': '' }, node('h3', {}, 'Card ' + (index + 1)), node('span', { class: 'badge' }, kind)),
    node('div', { class: 'cv-card-body', 'data-body': '' },
      node('div', { class: 'cv-table' }, node('table', {}, node('thead', {}, node('tr', {}, node('th', {}, 'Vendor'), node('th', {}, 'Kind'), node('th', {}, 'Total'))), node('tbody', {}, ...rows)))));
  const item = createCanvasItem({ instanceId: 'perf-' + index, displayName: 'Card ' + (index + 1), preferredWidth: 400, minHeight: 250, content: card });
  item.classList.add('cv-item');
  canvas.mountItem(item, { x: 64 + (index % 10) * 440, y: 64 + Math.floor(index / 10) * 360 }, { focus: false });
}
const frames = async (count = 2) => { for (let n = 0; n < count; n += 1) await new Promise((resolve) => requestAnimationFrame(() => resolve())); };
const viewport = surface.elements.viewport;
const parked = () => document.querySelectorAll('.cv-item[data-attention-state="parked"]').length;
window.__canvasPerf = {
  cards: () => document.querySelectorAll('.cv-item').length,
  parked,
  async run() {
    canvas.restoreCamera({ panX: 0, panY: 0, zoom: 1 });
    await frames(4);
    const checks = {};

    // Pan: the hand tool's drag, 500 moves.
    canvas.setPanMode(true);
    let before = canvas.getCamera();
    viewport.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, button: 0, clientX: 40, clientY: 80, pointerId: 1 }));
    const panStarted = performance.now();
    for (let index = 0; index < 500; index += 1) {
      window.dispatchEvent(new PointerEvent('pointermove', { bubbles: true, clientX: 40 + index, clientY: 80 + (index % 90), pointerId: 1 }));
    }
    window.dispatchEvent(new PointerEvent('pointerup', { bubbles: true, pointerId: 1 }));
    const panEventsMs = performance.now() - panStarted;
    await frames();
    const panSettledMs = performance.now() - panStarted;
    canvas.setPanMode(false);
    checks.pan_moved_px = Math.round(canvas.getCamera().panX - before.panX);
    checks.parked_after_pan = parked();

    // Drag: one card by its handle, 500 moves.
    canvas.restoreCamera({ panX: 0, panY: 0, zoom: 1 });
    await frames(4);
    const dragged = document.querySelector('.cv-item');
    const handle = dragged.querySelector('.widget-drag-handle') ?? dragged.querySelector('[data-canvas-drag-handle]');
    const place = canvas.getItemState(dragged);
    handle.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, button: 0, buttons: 1, clientX: 240, clientY: 160, pointerId: 2 }));
    const dragStarted = performance.now();
    for (let index = 0; index < 500; index += 1) {
      handle.dispatchEvent(new PointerEvent('pointermove', { bubbles: true, buttons: 1, clientX: 240 + index, clientY: 160 + (index % 70), pointerId: 2 }));
    }
    handle.dispatchEvent(new PointerEvent('pointerup', { bubbles: true, clientX: 739, clientY: 160 + (499 % 70), pointerId: 2 }));
    const dragEventsMs = performance.now() - dragStarted;
    await frames();
    const dragSettledMs = performance.now() - dragStarted;
    checks.drag_moved_px = Math.round(canvas.getItemState(dragged).x - place.x);
    canvas.moveItemTo(dragged, place.x, place.y);

    // Zoom: 200 steps toward the pointer (Ctrl + wheel on this canvas).
    await frames(4);
    before = canvas.getCamera();
    const zoomStarted = performance.now();
    for (let index = 0; index < 200; index += 1) {
      viewport.dispatchEvent(new WheelEvent('wheel', { bubbles: true, cancelable: true, ctrlKey: true, clientX: 320, clientY: 240, deltaY: index % 2 === 0 ? -2 : 1 }));
    }
    const zoomEventsMs = performance.now() - zoomStarted;
    await frames();
    const zoomSettledMs = performance.now() - zoomStarted;
    checks.zoom_ratio = Math.round((canvas.getCamera().zoom / before.zoom) * 1000) / 1000;

    // Reported without a budget of its own: this canvas's everyday pan, the wheel.
    canvas.restoreCamera({ panX: 0, panY: 0, zoom: 1 });
    await frames(4);
    before = canvas.getCamera();
    const wheelStarted = performance.now();
    for (let index = 0; index < 500; index += 1) {
      viewport.dispatchEvent(new WheelEvent('wheel', { bubbles: true, cancelable: true, clientX: 320, clientY: 240, deltaX: 1, deltaY: 2 }));
    }
    const wheelEventsMs = performance.now() - wheelStarted;
    await frames();
    const wheelSettledMs = performance.now() - wheelStarted;
    checks.wheel_moved_px = Math.round(before.panY - canvas.getCamera().panY);

    return {
      timings: {
        canvas_pan_500_events_ms: panEventsMs, canvas_pan_settled_ms: panSettledMs,
        canvas_drag_500_events_ms: dragEventsMs, canvas_drag_settled_ms: dragSettledMs,
        canvas_zoom_200_events_ms: zoomEventsMs, canvas_zoom_settled_ms: zoomSettledMs,
        canvas_wheel_pan_500_events_ms: wheelEventsMs, canvas_wheel_pan_settled_ms: wheelSettledMs,
      },
      checks,
    };
  },
};
`;

/** The fixture page as one HTML document: the app's stylesheets and the bundled script, inline. */
export async function fixturePage() {
  const require_ = createRequire(resolve(ADMIN, 'package.json'));
  const { build } = require_('esbuild');
  const bundle = await build({
    stdin: { contents: FIXTURE_ENTRY, resolveDir: resolve(ADMIN, 'src'), loader: 'ts' },
    bundle: true, write: false, format: 'iife', platform: 'browser', target: 'es2022', logLevel: 'silent',
  });
  const styles = await Promise.all(STYLES.map((path) => readFile(resolve(ADMIN, path), 'utf8')));
  // A closing tag inside the inline script or style would end it early.
  const script = bundle.outputFiles[0].text.replaceAll('</script', '<\\/script');
  const css = styles.join('\n').replaceAll('</style', '<\\/style');
  return `<!doctype html><html lang="en"><head><meta charset="utf-8"><title>Canvas performance fixture</title><style>${css}</style></head>`
    + `<body><main id="cv-canvas" class="cv-canvas is-canvas" style="position:fixed;inset:0"></main><script>${script}</script></body></html>`;
}

/**
 * What a run must show for its timings to mean anything: the canvas really
 * moved, and the pan parked cards (the containment the harness measures was
 * in effect; with parking broken the timings would be of another canvas).
 */
export function effects(checks) {
  const problems = [];
  if (!(Math.abs(checks.pan_moved_px) >= 400)) problems.push(`the pan moved the camera ${checks.pan_moved_px} px, not about 499`);
  if (!(Math.abs(checks.drag_moved_px) >= 400)) problems.push(`the drag moved the card ${checks.drag_moved_px} px, not about 499`);
  if (!(checks.zoom_ratio > 1.05)) problems.push(`the zoom changed by ${checks.zoom_ratio}, not a zoom in`);
  if (!(Math.abs(checks.wheel_moved_px) >= 900)) problems.push(`the wheel moved the camera ${checks.wheel_moved_px} px, not about 1000`);
  if (!(checks.parked_after_pan > 0)) problems.push(`${checks.parked_after_pan} cards were parked after the pan, so far-off cards were not skipped`);
  return problems;
}

async function main(argv) {
  const args = Object.fromEntries(argv.map((argument) => { const [name, value = 'true'] = argument.replace(/^--/, '').split('='); return [name, value]; }));
  if (args.help) {
    console.log('PLAYWRIGHT_MODULE=/absolute/path/to/playwright/index.mjs node app/scripts/canvas_perf_browser.mjs [--output=.cache/reports/canvas-perf] [--runs=5] [--channel=chrome|chromium] [--report-only]');
    return 0;
  }
  const runs = Math.max(1, Math.min(25, Number(args.runs) || 5));
  const output = resolve(args.output || '.cache/reports/canvas-perf');
  if (!process.env.PLAYWRIGHT_MODULE) throw new Error('Set PLAYWRIGHT_MODULE to an installed playwright/index.mjs (see app/scripts/COMPOSED-BROWSER.md).');
  const { chromium } = await import(pathToFileURL(resolve(process.env.PLAYWRIGHT_MODULE)).href);
  const html = await fixturePage();
  const channel = args.channel || 'chrome';
  const browser = await chromium.launch({ headless: true, ...(channel === 'chromium' ? {} : { channel }) });
  const errors = [];
  let samples = [];
  let facts = {};
  try {
    const page = await (await browser.newContext({ viewport: VIEWPORT })).newPage();
    page.on('pageerror', (error) => errors.push(error.message));
    await page.setContent(html, { waitUntil: 'load' });
    await page.waitForFunction(() => window.__canvasPerf?.cards() > 0);
    facts = { cards: await page.evaluate(() => window.__canvasPerf.cards()), user_agent: await page.evaluate(() => navigator.userAgent), browser_version: browser.version() };
    // One unmeasured run first: the first pass through each handler compiles it.
    await page.evaluate(() => window.__canvasPerf.run());
    for (let run = 0; run < runs; run += 1) samples.push(await page.evaluate(() => window.__canvasPerf.run()));
  } finally {
    await browser.close();
  }
  const metrics = summarize(samples.map((sample) => sample.timings));
  const verdicts = judge(metrics);
  const problems = [...new Set(samples.flatMap((sample) => effects(sample.checks)))];
  if (facts.cards !== CARDS) problems.push(`${facts.cards} cards mounted, not ${CARDS}`);
  if (errors.length) problems.push(`page errors: ${errors.join('; ')}`);
  const report = {
    scope: 'The vendored canvas with the app stylesheets and a 90-card fixture in a headless browser. No server, sign-in, data or network. Synthetic pointer and wheel events; times are handler cost and two animation frames, medians over the measured runs.',
    cards: CARDS, viewport: VIEWPORT, runs, channel, ...facts,
    load_average: loadavg().map(rounded),
    metrics, budgets: verdicts,
    checks: samples.at(-1)?.checks ?? {},
    samples: samples.map((sample) => Object.fromEntries(Object.entries(sample.timings).map(([key, value]) => [key, rounded(value)]))),
    problems,
    passed: problems.length === 0 && verdicts.every((verdict) => verdict.ok),
  };
  await mkdir(output, { recursive: true });
  await writeFile(resolve(output, 'canvas-perf.json'), `${JSON.stringify(report, null, 2)}\n`);
  for (const verdict of verdicts) console.log(`${verdict.ok ? 'ok  ' : 'OVER'} ${verdict.metric}: ${verdict.value} ms (budget ${verdict.maximum})`);
  console.log(`     canvas_wheel_pan_500_events_ms: ${metrics.canvas_wheel_pan_500_events_ms} ms, settled ${metrics.canvas_wheel_pan_settled_ms} ms (no budget)`);
  for (const problem of problems) console.log(`PROBLEM ${problem}`);
  console.log(`report: ${resolve(output, 'canvas-perf.json')}`);
  // A run whose canvas did not move measured nothing: that fails even with --report-only.
  if (problems.length) return 1;
  return report.passed || args['report-only'] ? 0 : 1;
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  main(process.argv.slice(2)).then((code) => { process.exitCode = code; }, (error) => { console.error(error.message ?? error); process.exitCode = 2; });
}
