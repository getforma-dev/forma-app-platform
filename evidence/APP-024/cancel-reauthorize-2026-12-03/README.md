# APP-024: cancellation, reauthorization after the queue wait, fairness (2026-12-03)

Branch `feat/app-024-query-cancel-cache`, stacked on `integration/2026-12-03` at `3c7340d6` (PR #188). Local macOS arm64 worktree, Docker 29.8.2, the checkout's pinned toolchains and venvs (DuckDB 2.0.0 runtime venv). Synthetic fixtures only; no live model call, no AWS.

## What changed

- `supervise::run_confined_until`: `run_confined` with a cancellation future. On cancellation the child is killed **and reaped** before it returns `None`. `run_confined` is unchanged for its callers (the parser path never cancels).
- `query::worker::Engine::dispatch`: every engine child (source queries and record projections) runs in its own task that owns the run's slot and scratch. When the caller's future is dropped (the browser aborted the request or closed the connection, the handler deadline passed, a page render was abandoned), the task kills and reaps the child, then removes the scratch with any spill, then frees the slot, counts `cancelled` and logs one `query.cancelled_after_dispatch` (or `record_components.cancelled_after_dispatch`) line.
- `Engine::execute_reauthorized` and `Executor::execute_reauthorized`: the run's authority is checked again **after** its wait for a slot and before any cached source reaches a child. The JSON query route, the MCP `forma_run_view` path (both through `run_released`) and the work page (`compute`) pass `routes::reauthorize`, which is `Data::release_result`'s fenced check (same member and epoch, current trial entitlement, grants, binding, dependencies; a record view's `Stale` is not a refusal here). A refusal frees the slot at once, launches nothing, logs `query.refused_before_dispatch` with `code="reauthorization_refused"` and answers as that refusal answers (the uniform 404 for `Denied`; the Denied card on the page).

## Commands and results

| Command | Result |
| --- | --- |
| `cargo test -p forma-app-platform --lib -- supervise::tests query::tests` | 29 passed, 1 ignored (the DuckDB child campaign), after one fix to the fairness test below |
| the five new tests, three times in a row | 5 passed each time (about 2 s) |
| `just check fmt clippy` | ok, ok |
| `just check test clippy-dev msrv catalog` | ok (563 lib tests passed, 44 ignored; 17 and 3 in the other targets), ok, ok, ok |
| `just campaign query` | ok in 84 s; [query.json](query.json) has the new check `trial_entitlement_at_admission_and_after_the_queue_wait` passed |
| `just campaign canvas`, `mcp`, `engine-child`, `pitch`, `refresh-herd` | each ok (20 s, 28 s, 8 s, 51 s, 95 s) |

New tests:

- `supervise::tests::a_cancelled_child_is_killed_and_reaped_before_returning`: a cancelled `sleep 30` returns `None` in under 2 s; a child that finished first returns its output.
- `query::tests::a_cancelled_query_kills_its_child_and_frees_scratch_and_slots`: two running children that each wrote `spill.tmp` into their scratch are cancelled by aborting their tasks; both process ids are gone (killed and reaped), the scratch root is empty, `running_now() == (0, 4)`, stats `launched 2, cancelled 2`, two `query.cancelled_after_dispatch` lines and no `query.failed_after_dispatch` line; the organization's next run is admitted at once.
- `query::tests::a_closed_connection_cancels_its_running_query`: end to end through axum 0.8/hyper on `127.0.0.1:0`. A raw HTTP/1.1 request starts a query; closing the TCP connection while it runs ends it: child gone, scratch empty, both permits free. This measures that hyper drops the handler future when the client's connection closes.
- `query::tests::a_run_revoked_while_waiting_never_launches`: with both organization slots held by 0.5 s children, a reauthorized run whose authority answers `Denied` is checked only after its wait (at least 250 ms later) and returns `Denied`; stats `launched 2, reauthorization_refused 1`, every slot free, one `reauthorization_refused` line. A current authority then runs and returns 1,140,000. A run refused `Busy` at a full queue never reaches its authority check.
- `query::tests::three_saturating_organizations_share_the_task_fairly`: three organizations each send 20 queries of 0.1 s at once on a four-thread runtime. None is refused (`rejected 0`), peaks are 4 per task and 2 per organization, every organization completes at least 5, and none completes more than twice another's count. The first version sent 22 per organization and failed with `Busy` for the 22nd: a request holding its organization's slot while waiting for a task slot counts as waiting, so under cross-tenant load an organization's queue admits 20 in all, not 2 running plus 20. That is the existing APP-012 rule; the test now sends 20 and says why.
- Query campaign, new check: a run authorized under an active trial waits behind two held slots; its trial is revoked while it waits (`UPDATE genui.entitlements ... status='revoked'` on the disposable database); once admitted, the recheck answers `Denied`, the engine's launch count does not move and the reauthorization counter rises. A revoked and an expired trial are refused by `Data::run_query`, before any slot. With the trial active again the same member's reauthorized run returns 1,140,000.

## Limits

- The stored-receipt lookup by digest (ADR-009 D9.7, the third acceptance sentence) is not built. `genui.query_receipts` (migration 0007) has no application grant and no app, work or principal column to reauthorize against; receipts are stored only by APP-023's citation path, which does not exist yet. The lookup needs a migration, and no new migration may land in this lane while 0027 is held in PR #193.
- The admission numbers are still APP-012's (2 running per organization, 4 per task, 20 waiting per organization, a plain 429 `too_many_requests`). ADR-009 B3 declares 2 per task, round-robin, 12 per organization and 20 per task, a supersede rule for older filter epochs, and E6's `limit_exceeded` body naming `organization_queue` or `task_queue`. None of that is built here, so fairness is proved under APP-012's limits, not B3's.
- Operator cancellation (D9.14) is not built. A request cancelled during a source fetch drops the fetch child through `kill_on_drop` without waiting for it; its `.fetch-*` temporary is removed as stale by the next fetch (APP-012 review m6).
- The reauthorization holds the run's engine slot for one fenced database transaction; the query campaign measured its authorized path, which does not include this recheck, at p50 188 ms over 20 samples.
- No browser check: the canvas's own request abort is not exercised here; the closed-connection test covers what the server does when any client goes away.
