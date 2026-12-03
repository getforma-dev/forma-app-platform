# APP-204: independent Tier A review — countdown, and the ranking by person scored against a reviewer-only key list

- **Reviewer:** Fable, independent (did not build or integrate this ticket), 2026-12-02.
- **Verdict:** GO with nits. **No blocker on the Tier A path** (D7, the receipt, the engine's bounds, the APP-211 interplay). One MAJOR follow-up on ranking semantics, outside that path, needs its own ticket.

## Source reviewed

- `origin/main` at `9e5ccd77b6f3af1107d48216f39b3a933958c074`, read today.
- The ticket as corrected on `origin/board/truth-2026-12-02` (`fcc4bb16`), `Tickets/0-backlog/APP-204.md`.
- The implementation: commit `57b2dbf3` ("Add the countdown and the ranking by creator to record components (APP-204)", 12 files, +1667 −36), an ancestor of main, merged in PR #131 (`ffba79bd`), live on beta as `beta/20261114-ffba79b`.
- Later commits on main that changed the same files, reviewed as part of today's code: `e828c87f` (APP-211, withhold a score whose key the viewer cannot read), `4eeb9084` and `b5005e08` (APP-208, multi-select), `2a48d53b` (neutral guest names), `2fcca114` (APP-222 part A), merge `dcada745`.
- Design: ADR-020 §3, §4, §7, §14, §15, §17.9–15 (APP-204) and §17.34–35 (APP-211).
- Records: `evidence/APP-204/` (checks and 19 break proofs, the 2026-11-14 campaign report), `evidence/APP-209/integration-2026-11-14.md` and `release-2026-11-14.md`. Note: the brief named `evidence/APP-202/integration-2026-11-14.md`; that file does not exist, the integration record is under APP-209.

## Scope

The files the ticket names, as they stand on main:
`app/src/storage/record_components.rs` (capture), `app/src/storage/record_components_campaign.rs`, `app/src/query/record_components.rs` (result parser, receipt, props), `app/src/query/record_routes.rs`, `app/runtime/record_engine.py`, `app/runtime/test_record_engine.py`, `app/admin/src/record-components/*`. Also read where they depend on it: `storage/authorization.rs` (`own_rows`, `hidden`, `reviewer_clause`, `BYPASS`), `storage/commands.rs` (who a revision's creator is), `query/worker.rs` and `runtime/query_engine.py` (how the child is launched and bounded), `admission/validate.rs` (`judge_matches`, the timestamp rule), `directory.rs` (labels), `composer/prompt.rs` (what the composer emits).

Focus, as asked: the D7 path, receipts for computed scores, the engine's bounds, that a viewer who cannot read the key never learns it, ranking correctness and ties, and whether each ticked acceptance item has real evidence.

## Method

Read the code at line level, then ran the tests that own the behaviour on a scratch worktree at `9e5ccd77`, then probed the engine directly with small payloads for the cases the tests do not pin (ties with equal labels, repeated answers, null and text equality, timestamp extremes, cost at the bounds). The worktree and its build output were removed afterwards.

## Checks run, with results

| Check | Result |
| --- | --- |
| `python -m unittest app/runtime/test_record_engine.py` | 27 tests OK |
| `cargo test --locked -p forma-app-platform --lib -- record_components record_routes` | 18 passed, 0 failed, 1 ignored (the campaign) |
| `cargo test … storage::tests::every_record_statement_carries_own_rows` | 1 passed |
| `tsx --test app/admin/test/record-components-controller.test.ts` | 4 passed |
| `just campaign record-components` | Runs 1 and 2 **failed** at `record_components_campaign.rs:1410`, `Failed(Deadline)`, in the APP-208 typed-query step, under load average 20–60; every APP-204 and APP-211 check had already passed in both. Run 3 **passed**: `passed: true`, 25 of 25 checks |
| `just campaign private-entries` | passed, 60 of 60 |
| `just campaign live-sharing` | passed, 18 of 18 |
| Engine probe (mine) | see findings |

Not run: the full `just check`, a real browser, the composer smoke. No live model call was made.

The three campaign reports, the probe script and the log of the failed run are in the session scratch folder `app204-evidence/` for the coordinator to commit beside this file if wanted.

## What holds

**D7 path.**
- One capture serves every reader. The canvas (`query/canvas.rs:1587`), the work page (`query/routes.rs:888`), the JSON refresh (`record_routes.rs:253`) and the shared page (`sharing/live.rs:712`, `837`) all go through `storage::record_components::capture`. MCP and Slack do not compute record components.
- Both capture statements (the aggregate bounds, line 454, and the rows, line 463) carry `authorization::own_rows` with the scoped principal, inside one read-only transaction. The key input a `matches` measure names is read by the same two statements. The only new SQL since APP-191 is the `creator_id` column and the one key test.
- The `creators` map is built only from rows the viewer captured (lines 474–477). The engine refuses a row whose creator is not in the map and emits labels only (`record_engine.py:160–170`, `285`). A guest gets the neutral handle.
- A revision keeps the record's original creator when a reviewer edits it (`commands.rs:1590`, `1720–1722`: `creator_id` carried forward, `updater_id` is the committer), so grading does not move a response to the reviewer.
- The three D7 checks hold as shipped and fail with `authorization::BYPASS` set (today's run, checks 24–26), and break B1 in the evidence shows the contributor's page listing everyone when `own_rows` is removed.

**A viewer who cannot read the key never learns it (APP-211).**
- The test is `own_rows`' own (`authorization::hidden`, which embeds `reviewer_clause`), asked once per key input in the capture's transaction, before any row is read (`record_components.rs:209–233`, `416–426`).
- A withheld component leaves the engine payload, so it is never computed. Its key input is not captured unless another, non-withheld component reads it, and then only under `own_rows` (zero rows for a contributor).
- What the contributor's browser receives for a withheld component is the id, title, kind, schema id, the state `withheld` and the fixed note (`withheld_props`, lines 523–540): no value, no count, no groups, no receipt. The note does not vary with the key's contents or size. A run with nothing left to compute answers the note without launching the engine (`record_routes.rs:194–196`).
- I looked for other ways out and found none: the result digest and the receipt do not cover withheld components; filter definitions that target only withheld components are never applied; no cache is shared between viewers; live hints for key rows go only to those who may open them and carry no values.

**Receipt.**
- Built from the run and the parsed result (`query/record_components.rs:285–302`). It lists, per captured input, record id, version and commit sequence; no field values; the viewer's own principal only. The owner's and reviewer's receipts list items, responses and the key (2, 5, 2 in the campaign); a contributor's lists no key revision.
- It names the countdown, admits in Rust and validates under the contract validator (today's check 20).
- `server_time` is stamped after the release check and is in neither the result nor the receipt, so digests do not depend on the clock. Labels change the result digest, not the snapshot digest (domain v2 covers the rows and their creators).

**Engine bounds.**
- Rows at most 2,000 and canonical bytes at most 524,288 across all captured inputs, judged by an aggregate before any row is materialised, then `LIMIT 2001` and a count equality.
- The payload is refused before launch above 1,000,000 bytes; the child reads at most 1,048,576, and the envelope plus parameters fit in the margin.
- The engine re-checks rows, an id-sorted duplicate-free creators array, a ranking page of at most 50, a label of at most 200 characters, an offset within one week.
- The parent kills the child at the 1.8 s deadline; output above 1 MiB or of the wrong shape is a failure; every failure state carries no values.

**Countdown.** Current record is the readable row with the highest commit sequence; target is timestamp plus offset; closed by the guard or a null target; "Nothing is open yet" when nothing is readable. The client counts from `server_time` on a monotonic clock and never reads the wall clock (test and break T1).

**Ranking and ties.** Groups sort by value descending, then label, then the hidden principal id; the order is deterministic and matches §7 and §17.13. A key with no rows scores everyone 0. A member with no display name shows the neutral handle.

## Acceptance items against evidence

| Item | Ticked | Evidence | Holds today |
| --- | --- | --- | --- |
| 1. Countdown | yes | Campaign checks 17–19 (empty, follows the newest item, `0:25` at the server's instant, Closed on the reviewer's close); client test "a browser clock an hour off changes nothing"; breaks E1, E6, E7, B6–B10, T1, T2 | Yes, except the last clause: "re-runs on the `record.committed` hint" has no test in this ticket. The path exists (`board.ts:1514–1520`); the builder left browser behaviour to Victor's QA |
| 2. Ranking | yes | Campaign check 20 (Ben 2, Ana 1, neutral member 1; limit-1 truncated and says so; receipt lists both inputs and validates); engine test with 51 creators | Owner and reviewer part: yes. The contributor part ("lists only that contributor with their own score computed from zero visible key rows") is **superseded** by ADR-020 §17.34: the component is now withheld. Current evidence is `evidence/APP-211/` and today's checks 21 and 24 |
| 3. D7 | yes | Three `judged!` checks fail under `BYPASS`; break B1; check 23 (labels, no principal id); campaigns green | Yes. The hint clause is proved by the delivery judgment, not open streams; `private-entries` (streams) passed today 60 of 60. `record-components` 25 of 25 on the third run, `live-sharing` 18 of 18 |
| 4. Tier A review | no | This file | No blocker found. Can be ticked when this file is committed |

The builder's `just check` had one red step (`py-promotion`, release A's schema binding) and the `query` campaign was red under load; the integration record (APP-209) shows `query` 26 of 26 and explains the `py-promotion` failure. Neither touches this ticket's path.

## Findings

### MAJOR

**M1. The score counts matching rows, and nothing ties a `matches` ranking to one entry per person.**
`record_engine.py:203–220`; `admission/validate.rs` `judge_matches`; `composer/prompt.rs:86`.
Probe on main's engine, key = two items with one right choice each:
- a member who files the same right answer five times scores 5 and tops the board;
- a member who files all four choices for both items scores 2, the same as a member who answered both right once.

Admission has no rule that the scored list declares `one_per_creator`, and the composer's leaderboard pattern adds it only when the member also says "once per". The code does exactly what ADR-020 §7 says, so this is a design gap, not a defect on the D7, receipt or bounds path. The composer's worked example carries `one_per_creator: ["item"]` and is not affected.
*Fix:* a follow-up ticket with an ADR-020 clarification: both validators refuse a `matches` measure unless the component's schema declares `one_per_creator` with every key field among the measure's fields; the composer's leaderboard pattern always emits it; a test with repeated and all-option submissions. That fix gets its own recheck.

### MINOR

**m1. One out-of-range countdown instant fails every record card of the work.** `record_engine.py:261–265`. Stored timestamps may be any year 1 to 9999. If the current record's timestamp plus the offset leaves that range (`9999-12-31T23:59:59Z` with +30; `0001-01-01T00:00:10Z` with −30) the engine refuses the whole batch, so every viewer who reads that record loses all cards until another commit becomes current. Any member whose command writes that field can cause it. *Fix:* treat an overflowing target as no target for that countdown (null, closed), with an engine test.

**m2. The reviewer's page hits the 2,000-row bound first, and fails whole.** `storage/record_components.rs:454–462`. The bound sums items, everyone's responses and the key. About 50 members × 40 items, or 30 × 65, passes it; the reviewer's leaderboard and countdown both stop while contributors' pages keep working. Correct (nothing partial) but unstated. *Fix:* say so in the class guide and composer guidance; decide later whether to raise the bound.

**m3. Acceptance item 2 ticks behaviour main no longer has.** See the table. The composer prompt line 86 also still says "Each person's own page ranks only themselves". *Fix:* amend the ticket text and that sentence.

**m4. After APP-211 no check covers a ranking by creator that a contributor actually sees.** All three scoring views in the campaign app are withheld for a contributor, so "at most their own row" is covered only indirectly. *Fix:* add a `count` ranking by creator to the campaign app and judge it under the bypass.

**m5. Two ticked clauses rest on reading, not a test here.** The hint re-run and real-browser ticking (item 1), and the hint delivery by judgment rather than streams (item 3). *Fix:* record Victor's QA in the ticket, or add a board test.

**m6. Members with the same display name are indistinguishable on the board.** Names are not unique; two "Ana Lima" rows appear with nothing to tell them apart. *Fix:* append the neutral handle when two captured creators share a label.

### NIT

- **n1.** Ties get different positions: equal scores sit in an ordered list in label order.
- **n2.** The truncation message counts records, not people.
- **n3.** Typed equality is exact bytes: a text answer differing in case, a trailing space or Unicode normal form scores 0; null equals null. As designed; keep `matches` fields to reference and enum.
- **n4.** The Rust parser accepts up to 2,000 groups; the limit of 50 is enforced by admission and the engine only.
- **n5.** The measure loops have no deadline check and match each row twice. At the bounds (32 rankings, 1,000 responses, 1,000 key rows) the engine took 1.02 s on a loaded machine against 1.8 s; it fails closed. Class size (50 × 20, one ranking): 8 ms.
- **n6.** The countdown display errs generous by up to about a second plus page-load time on first paint; acceptance is judged on the server and ADR-020 §4 accepts it. The database stamps `opened_at`; the binary reports `server_time`.
- **n7.** A `matches` key list declared shared is admitted; only the composer prompt forbids it. Not a leak past the declared visibility.
- **n8.** The record-components campaign is load-sensitive in its APP-208 typed-query step (two of three runs today). Owner: APP-208.
- **n9.** The neutral handle `Member <8 hex>` is the first eight hex digits of the principal id, so "labels, never principal ids" holds for whole ids. By ADR-020 §7 and §17.10; noted only.

## Verdict

**GO with nits.** The D7 path, the receipt and the engine's bounds are sound on main today, and the APP-211 rule closes the one way a contributor could have been misled about the key. Acceptance item 4 is met: no blocker. M1 should become its own ticket before a leaderboard is relied on in an app that lacks `one_per_creator`; the MINOR and NIT items can be batched into that ticket or the next round. Nothing here needs a second review of APP-204 itself.
