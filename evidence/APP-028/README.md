# APP-028 — the trusted renderer catalog on native SSR and after adoption

Run 2026-12-03 UTC. Base `3c7340d6` (`integration/2026-12-03`, PR #188); branch `feat/app-028-renderer-proofs`. Local only: Apple M1 Pro, rustc 1.93.1 (01f6ddf75 2026-02-11), Node v22.21.0, `@getforma/core` 3.2.0. No browser ran, no database, no hosted run, no model call. The ticket is [APP-028](../../Tickets/0-backlog/APP-028.md).

## What was missing, and what this adds

The 2026-12-02 board audit found the 15 registered renderer kinds (`admission/validate.rs` `RENDERERS`), their SSR props and the numeric inline SVG chart in place, but no complete native SSR plus adoption render for detail, filter and timeline, no hostile-label suite across every renderer, and no measured route and props budget with every primitive imported. This slice adds those as tests and measurements. No product code changed.

| Piece | Where |
| --- | --- |
| One work document with every registered kind placed once (the nine launch kinds and the six records kinds), every title, label, value, column name, note, form field, choice, filter, record cell, group, budget line and receipt hostile. The catalog must equal `RENDERERS` at `RENDERER_VERSION` 1, so a new kind fails until it has its renderer, its admission contract and its place here | binary test `renderer_catalog_renders_every_kind_escaped_on_native_ssr` in `app/src/main.rs` |
| Native SSR through the real `work` FMIR (`admin/dist`): each kind's part has its own content (summary/status/detail as values, table/filter/timeline/chart as tables with their receipt, chart bars, the timeline's line, the form posting to its command route, the note, the records list's table and filters, the summary metric, trend/ranking groups, the budget, the countdown timer) | same test |
| Escaping on SSR: no hostile string appears raw; each dangerous fragment appears exactly as many times escaped as at all; entities are re-escaped; bidi controls stay verbatim; the only comments are the renderer's `f:` hydration anchors; the only scripts are the island entry and its data-free state; chart geometry (view box, bars, grid, ticks, line and area paths) is numbers only | same test |
| The adoption contract: the same props serialized as the document route serializes them for the island (`Accept: application/json`, `work_page` in `query/routes.rs`) must equal the committed fixture | `app/admin/test/fixtures/renderer-catalog.json` (rewrite with `GENUI_RENDERER_CATALOG_FIXTURE=write`) |
| After adoption: the island's renderer (`renderRegions`, and `renderReadOnlyRegions` for shared readers) lays out every kind from that fixture, detail, filter and timeline included; every created element and attribute is in a closed vocabulary, no `on*` attribute or `javascript:` value, SVG geometry numeric, every markup sink of the DOM double throws, and every hostile string arrives verbatim as text or an attribute value. Two strings are outside the replaced regions on purpose: the page title (the document head) and a records component's `population`, which neither renderer shows | `app/admin/test/renderer-catalog.test.ts` (4 tests) |
| Neither adoption renderer source contains a markup sink (`innerHTML`, `outerHTML`, `insertAdjacentHTML`, `DOMParser`, `createContextualFragment`, `document.write`, `eval(`, `Function(`) | same file |

## Measured budgets (every primitive imported)

The `/w/{app}/{work}` route bundle carries every renderer: the native work page and its one island import the view cards, the chart, forms, notes and `RecordComponents`.

| Measure | Value | Source |
| --- | --- | --- |
| Route assets, brotli (`work.ee0c5622.js`, `app.6ee112e5.css`, `sharing.b917e6ea.css`, the font) | 80,916 B against the build's 200,000 B warning threshold | `admin/dist/manifest.json` `routes["/w/{app}/{work}"].total_size_br` |
| Island entry `work.js` | 155,762 B raw, 50,563 B gzip, 44,891 B brotli | `admin/dist` |
| Work page IR `work.ir` | 23,689 B | `admin/dist` |
| Catalog page HTML (15 kinds, hostile text, three 2,000-character values) | 120,812 B | test report |
| Catalog document JSON (the island's refresh body) | 134,380 B | test report |
| Build props, render the complete `PageResponse` and read its body, 200 runs, release | p50 1.76 ms, p95 1.92 ms, max 2.14 ms | [render-timings-release-2026-12-03.json](render-timings-release-2026-12-03.json) |
| Build props and serialize the document JSON, 200 runs, release | p50 0.19 ms, p95 0.22 ms, max 0.24 ms | same file |
| The same two, debug | page p50 6.72 ms, p95 7.00 ms; JSON p50 2.73 ms, p95 2.82 ms | [render-timings-debug-2026-12-03.json](render-timings-debug-2026-12-03.json) |

Decision (Claude, under Victor's 2026-11-28 delegation): these figures are the recorded baseline; no new hard budget is enforced. The build's existing 200,000 B route warning stays the route budget, and the test's 1 MiB body read caps the catalog page.

## Commands and results

| Command | Result |
| --- | --- |
| `cargo test --locked -p forma-app-platform --bin forma-app-platform renderer_catalog` | 1 passed |
| `GENUI_RENDERER_CATALOG_MEASURE=… cargo test --locked -p forma-app-platform --bin forma-app-platform renderer_catalog` (and with `--release`) | passed; wrote the two timing files |
| `cargo test --locked -p forma-app-platform --bin forma-app-platform` | 18 passed |
| `npx tsx --test test/renderer-catalog.test.ts` (in `app/admin`) | 4 passed |
| `just check fmt admin` | ok (426 of 426 admin tests, strict build) |
| `cargo clippy --locked -p forma-app-platform --all-targets -- -D warnings` | ok |

## Break checks

| Change put in, then reverted | Result |
| --- | --- |
| `page.rs` `card`: `detail` no longer shown as a one-row summary | the SSR test fails (detail has no `<dl`) |
| `work/render.ts`: the island skips the timeline's chart | 2 of 4 adoption tests fail |

## Limits

- No browser or Playwright run: the adoption proof runs the island's renderer over a DOM double, not a browser, and the SSR proof reads the HTML as text.
- Timings are in-process (props, render, body; props, JSON). They leave out authentication, the database, the query engine and the network, which the route also spends.
- The records components' props are built directly in the test, not from a records run through `record_components::props`; their builder has its own tests and campaign (`record-components`).
- No keyboard or screen-reader pass; accessibility qualification is the following ticket.
