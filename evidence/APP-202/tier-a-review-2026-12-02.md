# APP-202: independent Tier A review of contract edition impl-2026-11-14.2

- Reviewer: Fable (independent; took no part in building APP-202), 2026-12-02.
- Verdict: **GO with nits.** No blocker and no major finding. One minor finding and four nits, all for a follow-up ticket.

## Source reviewed

- `origin/main` at `9e5ccd77b6f3af1107d48216f39b3a933958c074` (2026-12-02).
- APP-202's commits, all on `release/c-participation`, merged to `main` by PR #131 as `ffba79bd` (2026-11-14 22:57 UTC) and live on beta as `beta/20261114-ffba79b`:
  - `57747132` opens the edition (schema, both validators, fixtures, lock, README, ADR-002 note).
  - `deafefb8` records ADR-020 section 17, items 1 to 8.
  - `ff8198ee` adds the 57th negative vector.
- Nothing has touched the owned files since: `git diff ff8198ee origin/main -- contracts app/src/admission docs/architecture/ADR-002-CONTRACT-EDITION.md` is empty. The code reviewed is the code on beta.
- The ticket was read from `origin/board/truth-2026-12-02` (`fcc4bb16`), `Tickets/3-in-review/APP-202.md`.
- The brief named `evidence/APP-202/integration-2026-11-14.md`. That file does not exist. The integration record is `evidence/APP-209/integration-2026-11-14.md`; `evidence/APP-202/` held only the break-and-restore record.

## Scope

Contract drift between the Python validator (`contracts/schema.py`, `validate.py`) and Rust admission (`app/src/admission/validate.rs`, `record_receipt.rs`) for the participation grammar; compatibility with stored definitions of older editions; the refusal list; that the edition was added without rewriting a published edition (ADR-002, `contracts/lock.py`); and whether each ticked acceptance item has real evidence. Runtime behaviour (the replacing create, `requires` at the transaction's instant, the countdown, the ranking) belongs to APP-203 to APP-208 and is outside this review, except where a grammar rule depends on it.

## Method

1. Read the ticket, ADR-020 (sections 2 to 11 and 17), the ADR-002 edition note, the README's edition section, the break-and-restore record, and the APP-209 integration and release records.
2. Read the whole edition diff of `schema.py`, `validate.py`, `lock.py`, the lock, `record_components_contract.py`, `validate.rs`, `record_receipt.rs` and `mod.rs`, and the test lists in `tests.rs` and `test_contracts.py`.
3. Ran the owning checks in a scratch detached worktree at `9e5ccd77` (removed afterwards, with its build output).
4. Ran 5,568 documents through three judges and compared the verdicts: the current `validate.py`, the previous edition's `validate.py` (from `692ce826`, `main` just before PR #131) and Rust `admit_definition` / `admit_problem` / `admit_record_components_receipt`. Rust was reached through a review-only test appended to `tests.rs` in the scratch tree; it reads documents from a file and prints one verdict each. It was never committed.
   - 168 hand-written documents: the edges of every new rule, plus 35 older stored definitions (each retained edition's northstar and spend-review, the stored expense-claims vector, all 20 library apps).
   - 5,400 seeded mutants (seed 202): 900 each from the worked example at versions 2 and 1, the multi-select definition, northstar, the library's time-off app and the stored expense-claims definition, with one or two random edits biased toward the edition's members.
5. Checked the retained edition against git history, not only against the lock.
6. Re-ran seven of the builder's 76 break-and-restore rows.

## Checks run and results

| Check | Result |
| --- | --- |
| `contracts/.venv/bin/python -m unittest discover -s contracts -p 'test_*.py'` | 50 tests, OK |
| `node contracts/verify_vectors.mjs` | 6 edition-one and 13 edition-two vectors match |
| `contracts/.venv/bin/python contracts/lock.py check` | "Contract edition impl-2026-11-14.2 lock matches 76 artifacts, 27 artifacts of 5 retained editions and both frozen source identities" |
| `contracts/.venv/bin/python contracts/make_library.py --check` | 40 files, 20 apps, unchanged |
| `schema.json` regenerated from `schema.py` | byte-identical; `$id` is `.../impl-2026-11-14.2/schema.json` |
| `cargo test --locked -p forma-app-platform --lib admission::` | all 23 committed tests pass (19 `admission::tests`, 4 `storage::admission::tests`) |
| The 57 authored vectors, re-judged by my own loop in Python | every base valid before the edit; all 57 refused after it: 38 with the exact message, 16 at the schema step, 3 problem bodies with the stated message |
| ADR-020 section 11's named vectors | all 19 are among the 57 |
| Python against Rust, 5,568 documents | **0 disagreements** (559 admitted by both, 5,009 refused by both); no Rust panic; no Python error other than a contract refusal |
| Digests | Rust recomputed and accepted the Python digest of all 559 admitted documents |
| Messages | of 773 documents Python refuses at a reference rule, Rust gives the same message for 748; the other 25 are refused earlier by Rust's closed walk of the per-kind member set (the README says so for two vectors) |
| Previous validator against current, 5,568 documents | **0 documents admitted before and refused now**; 296 admitted by both; 263 newly admitted, every one refused before at the schema step because it uses a new member |
| 35 older stored definitions | all admitted by the previous validator, the current validator and Rust |
| Seven break rows (P1, P11, P16, P24, S3, R16, R30) | each matches the builder's record: the same failing tests and counts (4, 3, 6, 5, 8 failures; three failed Rust tests each, first panic on the named vector) |

Build notes for the Rust run: debug info was switched off to save disk, and an empty stub `app/admin/dist/` was created in the scratch tree so that the campaign modules' embedded-asset derive compiles. The admission tests do not read it.

### Retention, checked against git

- `main` before PR #131 (`692ce826`) had `EDITION = "impl-2026-11-14.1"`. The sha256 of its lock file is `a9f19dd1...989f9`, which is the `lock_sha256` that `lock.py` records for the retained edition.
- All seven files under `contracts/fixtures/impl-2026-11-14.1/` are the same git blobs as the files that edition published.
- The current `canonical-vectors`, `command-recovery`, `northstar`, `spend-review`, shared receipt and stored vector are unchanged from 14.1. `negative-vectors.json` was only extended: PR #131's diff of it is 1,041 added lines and none removed, and its first 87 entries equal the retained list.
- The four older retained editions are unchanged in `lock.py` and in the lock, and their folders, the library and the stored vector are unchanged between `692ce826` and `main`.
- No file of the published edition was rewritten in place. ADR-002 is met.

### CI

- On `ffba79bd` all 13 push workflows succeeded, including Contract qualification, Tenant foundation qualification and Foundation preparation. Foundation preparation runs `cargo test --locked -p forma-app-platform` whole (`scripts/check-foundation.py`), so the Rust parity tests are in CI. The ticket's "CI green on main at `ffba79bd`" holds.
- PR #131's own run had one failed check (tenant-foundation, the refresh-herd gate flake that the release record describes). It is unrelated to this ticket.
- On `9e5ccd77` Contract qualification and Foundation preparation are green; Tenant foundation was still running when I looked.

### Not run

- The `participation` and `record-components` campaigns. They belong to APP-203, APP-204 and APP-208, the host was at a load of about 75, and CI ran them green at `ffba79bd`.
- The full `just check`.
- The other 69 break rows.

## Findings

### MINOR 1. A key can move after filing, in two admitted shapes

Both validators agree on these, so this is a gap in the refusal list, not drift.

**(a) A decision command.** The rule "every create on a keyed schema writes every key field" applies to every create, including a create with transitions. That is the library's shape for a decision: expense-claims `decide` is a create with two transitions, writable `[status, note]`. On a keyed schema that shape is refused ("a create on a keyed schema must write every key field"). It is admitted once it lists the key fields as writable, and storage then lets it change them: `compose` applies every supplied writable value on an existing record (`app/src/storage/commands.rs` 921 to 1023), and the key match runs only for a record that does not exist yet (`commands.rs` 1664). A reviewer deciding an entry can therefore move it to another key, including one the creator already holds, which leaves two entries on one key. The storage half is read from the code; I did not run it in a campaign.

**(b) A stamped key.** An update whose `set_now` names a timestamp key field is admitted, and it re-stamps the key on every run.

ADR-020 section 5 gives "a key never moves" as the reason for its update rule; neither shape is covered. The exposure is small: nothing shipped has either shape (the worked example and the composer use updates without transitions), only a reviewer can do (a) because a filer never fires a transition on their own entry, and storage is defensive (the newest match wins).

Fix: one follow-up ticket for the next edition. It narrows, so ADR-002 asks for a new edition. Apply "writes every key field" to filing creates only (no transitions); refuse a create with transitions, and any update, that writes or stamps a key field; add a negative vector for each, reproduced by Rust. Before narrowing, confirm that no stored definition on beta has the shape.

### NIT 2. `initial` on a key field

ADR-020 section 5, storage step 1, says `initial` never forms part of a key. Both validators admit a key field that also has an `initial` rule, and the server then chooses that part of the key. Either refuse it in the same follow-up or correct the sentence.

### NIT 3. `multi_enum` on a source input

Both validators admit it, while the query engine accepts `multi_enum` only on a records input (`app/runtime/query_engine.py` line 75; ADR-020 section 17.39). Such a definition is admitted and then refused when its query runs. Refuse it at admission in the follow-up edition, or record the late refusal as accepted.

### NIT 4. The break results are not in the repo

The break-and-restore record cites `breaks.py`, `breaks.log` and `breaks-all.json`, none of which is committed (APP-203, 204, 207 and 208 committed theirs). The seven rows I re-ran matched. Commit the script and results if they still exist, or point the record at this review.

### NIT 5. The ticket's "Nothing else"

The edition commits also changed `contracts/lock.py`, the new `contracts/fixtures/participation.json`, `app/qualification/Dockerfile.dockerignore`, `app/src/storage/managed_qualification.rs` and ADR-020 section 17. ADR-020 section 17.8 records this, and I confirmed the two list files changed mechanically only (eight fixture entries, 227 to 235, and the validator pin). Add "plus the files of ADR-020 section 17.8" when the ticket is closed.

### Observations, not findings

- `lock.py check` records each retained edition's `lock_sha256` but cannot re-check it, because the old lock file is no longer in the tree. It was verified here from git.
- The section 9 refusals for `multi_enum` are complete: guard, typed filter (also with a null literal on a nullable field), record filter, key, `matches` field, list order and transition are all refused by both validators. Grouping and sorting it in a typed query are admitted by design (section 17.39).
- Rust admission did not panic on any of the 5,568 documents, including malformed ones.

## Acceptance items

| # | Item | Evidence | Holds |
| --- | --- | --- | --- |
| 1 | The worked example validates in Python and admits in Rust, identically, at versions 1 and 2 | `test_the_worked_example_validates_at_both_versions` and `participation_grammar_admits_with_validate_py_identities`, both run here and green; my baseline probes admit in both with the same digest | yes |
| 2 | At least fourteen authored negative vectors, each reproduced by `admission::tests` | 57 authored, all 19 ADR names present; `release_c_vectors_match_validate_py` names all 57 in order and `canonical_vectors_match_contracts_lock` covers the file; both green here; re-judged independently in Python | yes |
| 3 | Retained editions keep bytes, verdicts and digests; stored vector and library keep their verdict; `just check contracts` and `just check test` green; lock check passes | retention verified against git; the four commands of `just check contracts` run green here; the old-against-new run found no changed verdict; `just check test` rests on the builder's record and on CI's Foundation preparation (green at `ffba79bd` and `9e5ccd77`); here only the admission tests were run | yes |
| 4 | Each meaning has one encoding, a test per case | `test_each_meaning_has_one_encoding` and `each_meaning_has_one_encoding_in_both_validators` (11 named vectors, plus five extra Python cases), green here; breaks P1, P11, P16, P24, S3, R16 and R30 show those tests fail when the rule is removed | yes |
| 5 | An independent review finds no blocker; the file is in `evidence/APP-202/` | this file | yes, once committed |

For item 3: the builder's record says the full `just check` failed its `py-promotion` step on the branch, for a release-record reason outside this ticket that APP-210 resolved before the merge. The item names only the `contracts` and `test` steps, and both were green.

## Verdict

**GO with nits.** The two validators agree on every one of 5,568 documents, no older document changed verdict, the published edition was retained and not rewritten, and each ticked acceptance item is backed by a test that I ran or by CI. Item 5 can be ticked when this file is committed as `evidence/APP-202/tier-a-review-2026-12-02.md`. Open one follow-up ticket for finding 1 and batch nits 2 and 3 into it. No recheck of APP-202 is needed.

The probe generator, the judges, the break script and the verdict files are in the review session's scratch folder (`app202-probe/`); they are not committed. The run is reproducible from seed 202 as described under Method.
