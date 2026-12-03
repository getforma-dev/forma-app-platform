# Linked views at one filter epoch: checks (APP-025; 2026-12-03)

Branch `feat/app-025-linked-epochs`, worktree `forma-l2`, on `integration/2026-12-03` `3c7340d6`
(PR #188). Local Docker only. Nothing was deployed; no migration, contract edition or published lock
changed; no live model call.

## What changed

- `app/src/query/scope.rs` (new): the `scope` member the query route adds beside each view's receipt:
  the filter epoch, the effective window (the window parameter or the view's own), the destination,
  every result column's declared unit, any ratio's denominator, and the three lines the canvas shows
  (`scope_text`, `units_text`, `denominator_text`). Five unit tests.
- `app/src/query/routes.rs`: `run_released` adds `scope`. The receipt is unchanged.
- `app/admin/src/canvas/linked.ts` (new): one filter epoch per saved work; `mismatch` compares a
  receipt with the run it answers (epoch, organization, app, work, view, destination, window).
- `app/admin/src/canvas/queries.ts`: `runView` takes the run's link, sends `filter_epoch`, drops an
  answer once the work's epoch moved and shows no number for a receipt of another context;
  `runLinked` runs every view of a work at its epoch.
- `app/admin/src/canvas/board.ts`: the work's refresh and a later-placed card use `runLinked`; a card
  showing an earlier epoch runs again; a destination button or "Clear destination" sets the work's
  destination and refreshes every view.
- `app/admin/src/canvas/render.ts`, `styles/canvas.css`: the scope, units and denominator lines and
  the destination buttons on a linked view.
- `app/src/storage/query_qualification.rs`: the route campaign's
  `linked_views_answer_at_one_filter_epoch` check and the report's `linked_refresh`.
- `.dockerignore`, `app/qualification/Dockerfile.dockerignore`, `app/src/storage/managed_qualification.rs` `SOURCES`: the new source files admitted.

## Checks (this worktree)

| Command | Result |
| --- | --- |
| `cd app/admin && npx tsx --test test/linked-views.test.ts` | 7/7 pass |
| same, with the epoch guard (`link?.current()`) and the receipt comparison (`mismatch`) removed from `queries.ts` (reverted) | tests 3 and 5 fail, 5/7 pass |
| `just check admin` (typecheck, `npm test`, build) | clean; 429/429 tests |
| `cargo test --locked -p forma-app-platform --lib query::scope` | 5/5 pass |
| `just check fmt clippy` | clean |
| `just campaign query` | pass (1 test, 76 s); report `.cache/reports/query.json` `passed: true`, `routes.linked_refresh` holds the four answers (epoch 3: total `900000`, timeline 2 rows; epoch 4: total `1140000`, timeline 5 rows) |
| `cargo test --locked -p forma-app-platform --lib query` | 67 pass, 1 fail: `query::tests::the_dispatch_log_names_identities_never_parameters`, which passes alone and fails the same way under this filter on the base `3c7340d6` without this change (62 pass, 1 fail) |
| `just campaign canvas` | pass (1 test, 20 s), report `passed: true` |
| `cargo test --locked -p forma-app-platform` (`just check test`) | first run: 1 fail, `source_bundle_covers_every_compiled_source` (the new `query/scope.rs` was missing from `managed_qualification.rs` `SOURCES`); after adding it, 563 + 17 + 3 pass, 0 fail |

## What the tests show

- Test 3: the table's epoch-0 run is held; the member selects `198.51.100.7` (epoch 1) for the two
  views on the board; both answer at epoch 1 and show `Scope: … · destination 198.51.100.7`,
  `Units: total bytes in bytes` and the denominator line; the requests carried epochs 0, 1, 1. The
  held epoch-0 answer (1,140,000) is released after the switch and never appears.
- Test 4: the same view run twice; the newer answer arrives first, the older one is dropped.
- Test 5: after a first answer pins the organization, an answer naming another organization is
  shown as no access ("Reload the page") and one naming another work as failed; neither shows its
  number.
- Test 6: clearing the destination shows the exact 1,140,000 with `all destinations` and no
  "Clear destination"; loading, empty (with its scope), denied (404) and failed (503) differ and the
  receipt inspector stays with the number.
- Test 7: destination cells of a linked view are buttons with a spoken label; a view whose input
  has no destination field (`scope.filterable` false) and a card outside a canvas work keep plain
  cells.
- Review fixes (2026-12-03), tests 8–10:
  - Test 8: three views the server rendered from the run cookie at the default filter; the first
    client run (a destination, only two views shown) carries epoch 1, and the third view, shown
    again later, is due to run. Fails with the server-filter seed removed.
  - Test 9: a server-rendered view is stamped with the epoch of the filter it shows and is not run
    again at that filter; a ready view of an unknown filter runs again.
  - Test 10: two first-epoch views race; after one answer pins the organization, the other naming
    another organization shows no number. Fails when the pin is read at dispatch.
- Query campaign: through `POST /v1/work/{app}/{work}/queries/{view}` as a signed-in member,
  destination `198.51.100.7` at epoch 3 gives total 900,000 and a timeline of that destination only;
  each receipt pins epoch 3, the organization, the work, its view and the destination; each `scope`
  names `2026-10-22, 10:00–10:10 UTC (10 minutes)`, the destination, the units and the denominator.
  Cleared at epoch 4, the total is the exact 1,140,000 with `all destinations`.

## Limits

- First-paint cards and the `/w/{app}/{work}` page do not show the scope line yet.
- The engine runs no ratio (APP-020, APP-021): the window-minutes denominator is unit-tested only.
- Northstar's `destinations` lookup view is refused by the engine (APP-020); the Outbound traffic
  library app has the clickable destination tables.
- No browser ran this; the browser and screen-reader look is on APP-235. N3's p99 was not measured.
