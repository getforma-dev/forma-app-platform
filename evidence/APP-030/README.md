# APP-030 — general forms and commands keep the transaction invariants

Run 2026-12-03 UTC (the session began 2026-12-02). Base `94369e2f` (main); branch `test/app-030-acceptance`. Local only: disposable PostgreSQL 16.15 in Docker over verified TLS, rustc 1.93.1 (01f6ddf75 2026-02-11), Node v22.21.0. No browser ran, no hosted or managed run, no model call. The ticket is [APP-030](../../Tickets/0-backlog/APP-030.md).

## What was missing, and what this adds

The command route, the record form with its per-render key, and the conflict, stale and unknown-outcome answers existed (APP-013, APP-014) and were proven on the seeded Spend Review fixture only. This slice adds the proof on a general definition, and one fix the proof found.

| Piece | Where |
| --- | --- |
| A general definition: a shared `places` list and an `entries` list with one field of every kind a form can carry (text, enum, date, timestamp, boolean, integer, decimal, money, reference, multi-select), a create (`log`, state starts `open`), an update (`revise`) and one declared transition (`settle`, open → closed) | `general_forms_definition` in `app/src/storage/command_qualification.rs` |
| The form parity vector: three forms of that definition as the record page renders them (`pages.rs`), and the one `command_request` each must become | `FORM_PARITY` in the same file |
| The route's form parse of what a browser posts equals its JSON parse of that request, with one payload identity; the vector is the record page's form, and the canvas card and app page form (`query::canvas::form_card`, the form that activates) has the same premise, names, order and spec echoes, with a select where the record page has a text box for a declared enum | `commands::tests::a_general_form_is_one_request_posted_natively_or_sent_by_the_activated_page`, `commands::tests::the_parity_vector_is_the_form_the_server_renders_for_the_general_definition` |
| The canvas client builds exactly that request from the same form, before and after its controls are frozen, and with its enums as selects | `app/admin/test/form-parity.test.ts` (18 tests) |
| Both submit handlers, run for real over a stand-in form and a scripted `fetch`: the answer and the lookup are lost (unconfirmed), then the record is busy through four waits, then a conflict. Six posts per form, the same bytes under the same key each time. The app page then thaws the form; the canvas card keeps it frozen and offers "New record" | the six `… handler resends the same request …` tests in the same file |
| Both orders commit once on PostgreSQL | `general_forms` in the command campaign (8 checks named `APP-030: …`) |
| The record page tells the states apart | binary test `record_page_tells_absent_pending_committed_failed_unknown_and_conflict_apart` |

## The defect the proof found

Both submit handlers of the activated page (`wireCommand` in `app/admin/src/canvas/board.ts`, the form handler in `app/admin/src/work/document.ts`) disabled every input of the form and then built the request. Since APP-205 (2026-11-14), `commandRequest` leaves a disabled control out, as a browser does, so that a reference with nothing to choose is not posted. Together the two sent `"values": []`: a different payload from the one the browser posts, so a retry after activation under the same key was a conflict, and a first submit from the activated page carried no values.

Reproduced before the fix with the page's own function (a form with one text field; every control disabled as the handlers did): `before freeze [{"field_id":"title","value":{"type":"text","value":"hello"}}]`, `after freeze []`.

The fix: `freezeControls` marks only the controls it disables (`data-command-frozen`); `commandRequest` still reads those, and still leaves out a control the server rendered disabled; `thawControls` re-enables only what was frozen (before, it also re-enabled the "Nothing to choose yet" select). The test `controls disabled without the freeze mark are left out` keeps the old behaviour on record, and `both submit handlers freeze through freezeControls before they build the request` reads the wiring in the source. The handler tests above run it: with the old disabling put back in either handler they fail (tried 2026-12-03 UTC: 7 of 18 fail, the source-text test and the six handler tests).

## Commands and results

| Command | Result |
| --- | --- |
| `just campaign command` | ok, 1 passed, 29 checks (21 from APP-013, 8 new); report [command-campaign.json](command-campaign.json) |
| `just check fmt admin test http-smoke catalog py-qualification` | all ok: admin 364 tests pass, 0 fail (rerun as `just check admin board` after the last test was added); library 536 passed, 42 ignored; binary 17 passed; catalog matches cargo, 42 ignored tests; qualification 16 tests |
| `just check clippy clippy-dev` | both ok |
| `npx --no-install tsx --test test/form-parity.test.ts` (in `app/admin`) | 11 pass, 0 fail |

Review fixes, 2026-12-03 UTC (the review of PR #183; no vector, campaign or handler logic changed, so the campaign was not run again):

| Command | Result |
| --- | --- |
| `just check fmt admin test clippy` | all ok: admin 371 tests pass, 0 fail; library 536 passed, 42 ignored; binary 17 passed |
| `cargo test --locked -p forma-app-platform --lib commands::tests::the_parity_vector` | 1 passed (it now also holds `query::canvas::form_card` to the vector) |
| `npx --no-install tsx --test test/form-parity.test.ts` (in `app/admin`) | 18 pass, 0 fail |
| The same, with the old disabling put back in both handlers in place of `freezeControls(form)` | 11 pass, 7 fail (the source-text test and the six handler tests); the change was then undone |
| `set -o pipefail; python3 Tickets/_tools/board.py render && python3 Tickets/_tools/board.py check` | OK, 235 tickets |

## Acceptance and evidence

| Clause | Evidence |
| --- | --- |
| Create/update forms enforce stable field types, constraints, per-work record identity, authorized source references and permitted transitions on the server | Campaign checks "on the general form the server refuses, with nothing written, …", "the general definition's one declared transition …" and "record identity and the idempotency key are per saved work …". Source references on a source-bound work are the APP-013 checks (the record's source dependencies) and the APP-014 race campaign, both on the seeded Spend Review fixture. Not proven on a general definition, and tracked in [APP-245](../../Tickets/0-backlog/APP-245.md): authorized source references on a source-bound general definition, and a well-formed reference to a missing or unreadable record. |
| Submit a server-rendered form before island activation and retry after activation; one intended outcome with the same idempotency semantics | Campaign checks "the general form posted by the browser before any script runs … commits record version 1 once; the activated page's retry … answers 200 with the stored outcome …", "in the other order …" and "the update form …": each one record or revision, one claim, one outcome, one `command.committed` event, and the operator recomputes the chain (14 events, sequence 16). The client side is `form-parity.test.ts`. |
| Authorized recovery without silently overwriting concurrent changes or implying an external payment | One value edited under the same key is a conflict through either body and writes nothing (campaign); a new key against a moved record conflicts with the authorized recovery view (APP-013 check); the record page shows each state's one message, keeps the record's current version in the form, offers no form to a reader, and no message speaks of a payment (binary test, `form-parity.test.ts` last test). |
| The UI distinguishes absent/pending/committed/failed/unknown/conflict states | The record page: the binary test above. The canvas card and the app page in a browser: moved to [APP-235](../../Tickets/0-backlog/APP-235.md). |

## Limits

- No browser ran. The browser's post and the activated page's request are sent by the campaign from the vector; that the client builds that request, and that both submit handlers resend it unchanged, are tests over a stand-in form and a scripted `fetch`, not a real DOM.
- The general app is records-only. A reference is judged for its target list and the shape of its record id; storage checks that the referenced record is open or readable only where a command declares a `requires` guard (ADR-020, APP-203).
- The campaign's record page is the test renderer; the real page is the binary test. The vector mirrors the record page's form. The form that activates (the canvas card and the app page) is held to the vector at the level of its props (`query::canvas::form_card`), not its rendered markup: same premise, names, order and spec echoes, a declared enum as a select. On that form a member cannot leave a declared enum empty (the first value is chosen), so the browser's post and the page's request both carry that value.
- The canvas card and the app page recover differently after an answer that ends a command (refused, conflict, stale): the app page thaws the same form, the card keeps it frozen and offers "New record". That was so before this slice and is unchanged; the handler tests record it.
- Synthetic identities and a test-minted session, as the rest of the command campaign.
- No migration, no contract edition, no new file under `app/src` or `app/admin/src`.
