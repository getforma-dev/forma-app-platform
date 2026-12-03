// APP-243 (DS-68): the canvas performance harness (`app/scripts/canvas_perf_browser.mjs`).
// The browser run itself is not part of this suite (it needs an installed
// Playwright and Chrome). This pins what makes its result mean something:
// the six budgets of the earlier canvas, the verdict, the proof that the
// canvas really moved, and that the 90-card fixture page builds from the
// canvas source this app ships.
import assert from 'node:assert/strict';
import { test } from 'node:test';
// @ts-expect-error a script, not a typed module
import { BUDGETS, CARDS, STYLES, effects, fixturePage, judge, median, summarize } from '../../scripts/canvas_perf_browser.mjs';

test('the harness judges the earlier canvas\'s six budgets, unchanged (DS-68)', () => {
  assert.equal(CARDS, 90);
  assert.deepEqual(BUDGETS, [
    { metric: 'canvas_pan_500_events_ms', maximum: 30 },
    { metric: 'canvas_pan_settled_ms', maximum: 140 },
    { metric: 'canvas_drag_500_events_ms', maximum: 100 },
    { metric: 'canvas_drag_settled_ms', maximum: 180 },
    { metric: 'canvas_zoom_200_events_ms', maximum: 30 },
    { metric: 'canvas_zoom_settled_ms', maximum: 120 },
  ]);
});

test('a value over its budget, or missing, fails; the median of the runs is what is judged (DS-68)', () => {
  assert.equal(median([9, 1, 5]), 5);
  assert.equal(median([4, 2]), 3);
  assert.ok(Number.isNaN(median([])));
  const within = Object.fromEntries(BUDGETS.map(({ metric, maximum }: { metric: string; maximum: number }) => [metric, maximum]));
  assert.ok(judge(within).every((verdict: { ok: boolean }) => verdict.ok), 'at the budget passes');
  const over = judge({ ...within, canvas_pan_500_events_ms: 30.01 });
  assert.deepEqual(over.filter((verdict: { ok: boolean }) => !verdict.ok), [{ metric: 'canvas_pan_500_events_ms', value: 30.01, maximum: 30, ok: false }]);
  const missing = judge({ ...within, canvas_zoom_settled_ms: undefined });
  assert.deepEqual(missing.filter((verdict: { ok: boolean }) => !verdict.ok), [{ metric: 'canvas_zoom_settled_ms', value: null, maximum: 120, ok: false }]);
  assert.equal(judge({}).some((verdict: { ok: boolean }) => verdict.ok), false, 'an empty report passes nothing');
  // One slow run of five does not decide it; three do.
  const runs = (slow: number) => Array.from({ length: 5 }, (_, index) => ({ canvas_pan_500_events_ms: index < slow ? 80 : 2 }));
  assert.equal(summarize(runs(1)).canvas_pan_500_events_ms, 2);
  assert.equal(summarize(runs(3)).canvas_pan_500_events_ms, 80);
});

test('timings count only when the canvas really moved (DS-68)', () => {
  const moved = { pan_moved_px: 499, drag_moved_px: 499, zoom_ratio: 1.82, wheel_moved_px: 1000, parked_after_pan: 74 };
  assert.deepEqual(effects(moved), []);
  assert.equal(effects({ ...moved, pan_moved_px: 0 }).length, 1, 'a pan that moved nothing measured nothing');
  assert.equal(effects({ ...moved, drag_moved_px: 3 }).length, 1);
  assert.equal(effects({ ...moved, zoom_ratio: 1 }).length, 1);
  assert.equal(effects({ ...moved, wheel_moved_px: undefined }).length, 1);
  // APP-243 review: the pan must have parked cards, or containment was not what was measured.
  assert.equal(effects({ ...moved, parked_after_pan: 0 }).length, 1, 'parking broken: the run does not count');
  assert.equal(effects({ ...moved, parked_after_pan: undefined }).length, 1);
  assert.equal(effects({}).length, 5);
});

test('the fixture page builds from the shipped canvas source and stylesheets (DS-68)', async () => {
  const html: string = await fixturePage();
  assert.match(html, /<main id="cv-canvas" class="cv-canvas is-canvas"/);
  // The real canvas, bundled: its viewport, its parking and its capacity error.
  for (const marker of ['forma-canvas-viewport', 'attentionState', 'canvas capacity exceeded', '__canvasPerf']) assert.ok(html.includes(marker), marker);
  // The app's own stylesheets, in page order; the containment rules the harness is there to measure.
  assert.deepEqual(STYLES, ['src/styles/themes.css', 'src/styles/app.css', 'src/canvas-vendor/canvas.css', 'src/styles/canvas.css', 'src/styles/app-window.css']);
  assert.match(html, /content-visibility:\s*hidden/);
  assert.equal((html.match(/<script>/g) ?? []).length, 1);
  assert.equal((html.match(/<\/script>/g) ?? []).length, 1, 'nothing in the bundle closes the script early');
  assert.equal((html.match(/<\/style>/g) ?? []).length, 1);
});
