# APP-123 and APP-124: acceptance boxes matched to evidence, 2026-12-02

Both tickets were built on 2026-10-31 and are on `main`, but their acceptance boxes had never been matched to evidence. This record says what was checked on 2026-12-02 and what was not. No code changed.

## What was run on 2026-12-02

Tree: `main` at `9e5ccd77` plus board files (the app code is `main`'s).

| Command, in `app/admin` | Result |
| --- | --- |
| `npx tsx --test test/canvas-cards.test.ts test/canvas-from-data.test.ts` | 30 of 30 passed |
| `npm test` (the whole admin suite) | 353 of 353 passed |
| `npx tsc --noEmit` | exit 0 |

The test dependencies were installed for the run and removed afterwards.

## What was read, not run

- **The pitch campaign** (`storage::query_qualification::pitch_campaign::native_pitch_campaign`, body in `app/src/storage/pitch_qualification.rs`). It runs in CI in the Pitch campaigns workflow. On `main` at `9e5ccd77` the push run 47022560266 succeeded. Its check "cards made by you (APP-123)" asserts the server half of APP-123.
- **The box campaign** (`storage::box_campaign::native_box_campaign`). It is **not in CI**: it needs Docker and the sealed parser (`scripts/dev/campaigns.tsv`). It was not run on 2026-12-02. Its last recorded passes are 2026-11-14 at the release B integration ("`just campaign box`, rerun alone: ok, 98 s", [review](../APP-194/review-integration-2026-11-14.md)) and 2026-11-02 ([APP-168 record](../APP-168/app-assistant-2026-11-02/README.md)). Its checks "Ask on a folder (APP-124)" and "Make a card (APP-124)" assert the server half of APP-124.
- **Unit test** `composer::cards::tests::stored_specs_are_judged_against_the_schema_fields` (in `cargo test --lib`, which CI runs).

## APP-123

| Box | Evidence |
| --- | --- |
| 1. Make it a card opens a Shape preview; nothing is added without a click | Admin test "Make it a card opens a Shape preview of the answer's records; nothing is added without a click (APP-123)". |
| 2. A "made by you" card persists, is invisible to others, a foreign organization gets the uniform 404, the owner's add for everyone is audited | Pitch campaign: the card persisted into a new session, was invisible to the teammate, a foreign organization's member, an anonymous caller and a forged session got the uniform 404 on every card route, and the owner's add wrote one audited `card.shared`. |
| 3. `@expenses.total` scopes an Ask; removing the chip scopes it to the canvas | Admin test "@expenses.ledger scopes an Ask; removing the chip scopes it to the canvas (APP-123)". The test's address is `expenses.ledger`, not the clause's example `expenses.total`; the behaviour is the same for any card address. |
| 4. `/forma`, `/q3` and `/folder:q3` | Admin tests "/forma <words> is exactly a plain sentence (APP-123)" and "/q3 <words> and /folder:q3 <words> run formation; verbs and apps answer first (APP-123)". |
| 5. A pinned answer persists, is read-only, is removable; a receipt storage never issued is refused | Admin test "a pinned answer is read-only: its text and receipts, labeled with the question and time; it never runs again (APP-123)". Pitch campaign: the pinned answer stored exactly Ask's text and storage receipts (audited `answer.pinned`, no model call), a forged receipt version was refused 422 `unknown_receipt`, and removing is a soft delete by the maker (two audited `card.removed`). |
| 6. A stored spec naming an unknown field, or carrying `"receipts": false`, is refused server-side | Pitch campaign: such specs were refused 422 and stored nothing; the unit test above. |

Not recorded: the dev-stand browser walk that APP-123's Verification section names. The look is Victor's.

## APP-124

| Box | Evidence |
| --- | --- |
| 1, as amended on 2026-12-02 ([CANVAS-WINDOWS](../../docs/architecture/CANVAS-WINDOWS.md#amendment-2026-12-02-app-124s-first-acceptance-clause-follows-the-file-card-decision)) | Admin tests "the empty canvas offers \"Drop files or upload\": a spreadsheet becomes a file, other files make a folder (APP-124)", "a spreadsheet dropped with another file stays a file, and the other file makes a folder" and "several spreadsheet uploads make individual file cards without starting a bulk app". |
| 2. A folder with files shows Ask, Make a card and Make an app; the Make buttons are the owner's and send nothing before their confirm | Admin tests "a folder with files offers Ask, Make a card and Make an app; Make waits for its confirm (APP-124)" and "the Make buttons are the owner's; a folder without files offers none of the three (APP-124)". |
| 3. Ask on a folder | Admin test "Ask on a folder posts the question to the folder; its answer is exactly text and file rows (APP-124)". Box campaign check "Ask on a folder (APP-124)": a READ ONLY snapshot under the folder's own authorization, exactly `{text, references}`, a reply citing a row it was not shown or carrying a chart refused, the uniform 404 with no model call for anyone who cannot read the folder, no audit row written. Last recorded pass 2026-11-14; not run on 2026-12-02. |
| 4. Make a card | Box campaign check "Make a card (APP-124)": a minimal app with exactly one card, its source file in the lineage, saved under a free name. Last recorded pass 2026-11-14; not run on 2026-12-02. |

## Limits

- The box campaign is the only proof of the server half of APP-124's boxes 3 and 4, and it is not in CI. The ticks rest on its recorded passes of 2026-11-02 and 2026-11-14 and on the checks being unchanged in the code read today; a fresh run needs Docker and the sealed parser.
- No browser ran anything here.

## Correction and fresh run, 2026-12-02 (review of PR #176)

The first Limits bullet above is incomplete. It says APP-124's boxes 3 and 4 rest on the campaign's recorded passes "and on the checks being unchanged in the code read today". The checks were unchanged, but the code they test was not: four commits on `main` changed it after the last recorded pass of 2026-11-14 (`f9e64421`): `2a48d53b` (parser concurrency), `3db613ce` (the per-member AI allowance), `2fcca114` (typed model-call callers) and `18961326` (organization roles, with one line of `box_campaign.rs`). Recorded passes older than those commits are not evidence for the current tree.

The campaign was therefore run once on the current tree: **ok, 20 of 20 checks**, including "Ask on a folder (APP-124)" and "Make a card (APP-124)". The record, with the tree, the commands and the two checks quoted in full, is [`evidence/APP-124/box-campaign-2026-12-02.md`](../APP-124/box-campaign-2026-12-02.md). Where the table and the lists above say the box campaign was "not run on 2026-12-02", read: not run in the first pass; run later the same day.
