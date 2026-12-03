# APP-243: canvas performance harness, first recorded run (2026-12-03)

The harness is `app/scripts/canvas_perf_browser.mjs` (DS-68). This is its first run, by Claude (Fable 5.2) on the branch `feat/app-243-canvas-leftovers`, from `main` at `14a5cd03`, on the working tree that became the branch's first commit. The raw report is [`canvas-perf-2026-12-03.json`](canvas-perf-2026-12-03.json).

## What ran

```sh
PLAYWRIGHT_MODULE=<an installed playwright>/index.mjs node app/scripts/canvas_perf_browser.mjs --output=.cache/reports/canvas-perf --report-only
```

- 90 cards (ten columns by nine rows, each a card with a header and an eight-row table) mounted on the canvas this app ships: `app/admin/src/canvas-vendor/` bundled from source, with the stylesheets `/canvas` loads (`themes.css`, `app.css`, `canvas-vendor/canvas.css`, `canvas.css`, `app-window.css`).
- Headless Chrome 158.0.8127.91 through Playwright, window 1600 × 1000. No server, sign-in, data or network.
- The three interactions the earlier canvas's `performance-regression.ts` measured, with synthetic events as it did: 500 pan moves (the hand tool's drag), 500 moves of one card by its handle, 200 zoom steps (Ctrl + wheel). Each has two numbers: the time the events took to handle, and the time until two animation frames had passed after them (two `requestAnimationFrame` callbacks, the earlier script's wait: one fully drawn frame, so a settled number cannot go much below two frame intervals, about 33 ms at 60 Hz).
- One unmeasured warm-up run, then five measured runs. The number judged is the median of the five.
- The machine was busy with other builds: load average 8.9, 11.4, 12.2.

## Numbers

| Metric | Median of 5 | Budget (the earlier canvas's) | Verdict |
| --- | --- | --- | --- |
| `canvas_pan_500_events_ms` | 1.3 ms | 30 ms | within |
| `canvas_pan_settled_ms` | 35.2 ms | 140 ms | within |
| `canvas_drag_500_events_ms` | 7.2 ms | 100 ms | within |
| `canvas_drag_settled_ms` | 33.2 ms | 180 ms | within |
| `canvas_zoom_200_events_ms` | 2.9 ms | 30 ms | within |
| `canvas_zoom_settled_ms` | 33.5 ms | 120 ms | within |

Reported without a budget: 500 wheel pans (this canvas's everyday pan) took 1.6 ms to handle and 34 ms to settle.

The slowest single sample of the five was 1.4, 35.6, 8.0, 34.0, 3.2 and 34.5 ms for the six metrics, in table order.

## Proof that the canvas really moved

A run counts only when the canvas did what the events asked. In every run the pan moved the camera 499 px, the drag moved the card 499 px, the zoom ended at 1.82 times its start, and the wheel pan moved the camera 1000 px. After the pan, 74 of the 90 cards were parked (far-off cards skip rendering and keep their height), so the containment the harness is there to measure was in effect.

Review note, 2026-12-03 (PR #208): when this run was made the script reported the parked count but did not require it. It now does (`effects()` fails a run with no parked card); this run's 74 passes that check, so the run was not repeated. The raw report's `scope` line still says "two drawn frames", the script's wording at the time; the script now says "two animation frames".

## Limits

- It measures the canvas layer: camera moves, parking, containment and drag. It does not measure the board's data loading, its re-flow when results arrive, or an app window with live components. Those need a signed-in stand with data.
- It is not in CI. The admin suite (which CI runs) checks the budgets, the verdict, the moved-canvas proof and that the fixture page builds from source (`app/admin/test/canvas-perf-harness.test.ts`); the browser run needs an installed Playwright and Chrome, which the admin job does not have.
- One machine, one browser, synthetic events. The numbers are a baseline for this harness, not a claim about a member's device or about beta.
- Fonts are the browser's defaults (the page has no font files), so text widths differ slightly from the product's.
