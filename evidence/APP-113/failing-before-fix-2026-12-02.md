# APP-113 boxes 1 and 2: the regression tests fail before the fix

Branch `test/app-113-failing-before-fix`, from `main` at `94369e2f`, 2026-12-02.

Box 1 says that the filer rule, the non-ASCII panic and the modal shortcut each have a regression test that fails before the fix. Box 2 asks for a regression test, or an explicit carry with a reason, for every High and Medium finding; the review of PR #187 found canvas findings 4, 7 and 10 without one, so they gained tests here (patches 4, 7, 10a and 10b). For each fix, a patch in `reverts/` takes the fix out again, either by restoring the pre-fix lines or, for the guard, by planting a fault. `run-failing-before-fix.sh` applies each patch to a clean tree and runs the test, which must fail. It then reverses the patch and runs the test again, which must pass. Each run's command and full output are in `logs/<patch>.reverted.txt` and `logs/<patch>.restored.txt`. The script writes the local checkout path in the logs as `<checkout>`, so a rerun changes only timings and build lines.

```sh
evidence/APP-113/run-failing-before-fix.sh
```

```
OK          filer cannot decide         reverted: exit 101 (expect non-zero)  restored: exit 0 (expect 0)
OK          non-ASCII amount            reverted: exit 101 (expect non-zero)  restored: exit 0 (expect 0)
OK          non-ASCII phrase_after      reverted: exit 101 (expect non-zero)  restored: exit 0 (expect 0)
OK          modal shortcut (handler)    reverted: exit 1 (expect non-zero)  restored: exit 0 (expect 0)
OK          modal shortcut (guard)      reverted: exit 1 (expect non-zero)  restored: exit 0 (expect 0)
OK          canvas 4: superseded run    reverted: exit 1 (expect non-zero)  restored: exit 0 (expect 0)
OK          canvas 7: one decision      reverted: exit 1 (expect non-zero)  restored: exit 0 (expect 0)
OK          canvas 10: records offline  reverted: exit 1 (expect non-zero)  restored: exit 0 (expect 0)
OK          canvas 10: ledger offline   reverted: exit 1 (expect non-zero)  restored: exit 0 (expect 0)
```

After the run, `git diff --quiet -- app` passed, so the tree was clean.

| Patch | What it takes out | Test | Failure with the patch applied |
| --- | --- | --- | --- |
| `1-filer-rule.patch` | `require(!(fired && by_filer))?;` in `storage::commands::compose` (`becf1031`) | `storage::commands::tests::the_filer_cannot_decide_their_own_record` | `commands.rs:2129` `left: None, right: Some(Denied)`: the filer's own decision went through |
| `2a-non-ascii-amount.patch` | the `is_char_boundary` skip in `rehearsed::amount` (`98b10c26`) | `actions::tests::the_rehearsed_parser_answers_the_four_scenario_utterances_and_nothing_else` | panic at `rehearsed.rs:91`: "byte index 13 is not a char boundary; it is inside 'é' (bytes 12..14) of `Lunch at Café`" |
| `2b-non-ascii-phrase-after.patch` | `phrase_after` back on indices of `text.to_lowercase()` (`98b10c26`) | `actions::workflows::tests::phrases_after_a_marker_survive_non_ascii_text` | `workflows.rs:658` `left: Some("he offsite"), right: Some("the offsite")`. "İ" lengthens when lowercased, so the slice lands one byte late. Other text slices mid-character and panics. |
| `3a-modal-shortcut-handler.patch` | `modalOwnsKeys` in `controls.ts` `onKey`, which restores the pre-fix `if (isFocusOpen()) return;` (`617aeaa3`) | `the canvas key handler does nothing while a modal is open (finding 2, at the handler)` in `app/admin/test/canvas-review.test.ts` (new on this branch) | `expected: false, actual: true`: H was taken behind an open file viewer |
| `3b-modal-shortcut-guard.patch` | a planted fault, `modalOwnsKeys` always answering `false` | `shortcuts stand down while another modal owns the keyboard (finding 2)` | `expected: true, actual: false` |
| `4-view-superseded-in-slot.patch` | the `current()` re-check inside the slot in `queries.ts` `runView` (a run superseded while it waited fetches anyway) | `a view run superseded while it waits for a slot never fetches (APP-113 canvas finding 4)` in `app/admin/test/canvas-cards.test.ts` | `expected: 1, actual: 2`: the superseded run of the third card fetched |
| `7-decision-in-flight.patch` | `deciding.add(id)` in `records.ts` `decideRecord` (no in-flight set per record) | `a live refresh during a decision keeps the record’s buttons off: one decision, not two (APP-113 canvas finding 7)` | `expected: true, actual: false`: the redrawn Approve button was enabled during the decision |
| `10a-records-network-error.patch` | the `try`/`catch` around the read in `records.ts` `refreshRecords` | `a network error shows the failed state, not "Loading…" (APP-113 canvas finding 10)` | `TypeError: Failed to fetch` escapes; the card stays on "Loading…" |
| `10b-ledger-network-error.patch` | the same `try`/`catch` in `ledger.ts` `refreshLedger` | the same test, its ledger half | `TypeError: Failed to fetch` escapes from the ledger refresh |

## Why the modal test is new

The 2026-10-30 test calls `modalOwnsKeys` directly. That function did not exist before the fix. Taking the guard out of `onKey`, which is how the pre-fix code behaved, leaves that test green. The new test drives the real `onKey` through `startControls` on a fake page. With a `[data-modal-above]` layer open, H must not be taken and must not switch to the hand tool. With the layer closed, H must switch to the hand tool. Patch 3a shows that this test catches the reverted handler.

## Limits

- The Rust runs use `cargo test --locked -p forma-app-platform --lib <path> -- --exact`. The admin runs use `npx tsx --test --test-name-pattern '<pattern>' test/<file>`, with the whole pattern passed as one argument, so each run selects exactly one test (each log shows one `# Subtest`). The first record (2026-12-02, before the review) passed only the first word of the pattern, so the handler run also selected the live-stream test; the logs were regenerated.
- Box 2 carries, with their reasons, in the ticket's Log and in APP-097: canvas findings 1, 6 and 9 and server finding 8 are fixed but have no regression test here.
- No browser was used. The 2026-10-30 browser walk in the ticket's Log covers the modal behavior on the pitch stand.
