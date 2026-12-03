# Break-and-restore evidence: the recheck fixes of PR #163 (APP-229, APP-230; 2026-12-02)

Branch `feat/app-229-230-extend-erase`, worktree `forma-erase`, migration 0026 (not applied anywhere,
edited in place). The method is the one of [2026-11-15](break-and-restore-2026-11-15.md): each break
edits one rule in place with a script, runs the test that guards the rule, records the failing
assertion, and restores the exact bytes (compared by SHA-256 with the state before the break). A
break in the migration also repins the manifest and regenerates `catalog-v26.json` from the broken
SQL in the disposable PostgreSQL (`generate_schema_catalog.py`), so the break reaches the test and
not the catalog pin; the generator output for v1–v25 is compared with the committed files every
time and was byte-identical every time. Three scripts ran once each, unattended, in the session
scratchpad (`regen.py`, `breaks.py`, `breaks_rust.py`); the lines quoted here are copied from their
logs. The scripts and logs are not committed.

Before every break: `0026_member_lifecycle.sql` `14f0a295…9ae5`, `catalog-v26.json` `867413a9…b1e7`,
`manifest.json` `2d9f1b87…8f28`, `admission_operator.py` `1bf46feb…fc3b`, `ops/promotion/admission.py`
`7baddc4e…b126`, `app/src/storage/governance.rs` `33785d79…d3ab`.

The guarding tests:

- **erase test**: `LifecycleTests.test_erase_member_removes_their_own_world_keeps_their_entries_elsewhere_nameless_and_is_audited_once`
  (`app/runtime/test_admission_operator.py`).
- **bound test**: `LifecycleTests.test_erase_member_refuses_more_objects_than_the_sweep_takes_before_anything_is_written`.
- **front tests**: `AdmissionTests.test_erase_member_runs_the_task_first_then_sweeps_what_it_names_with_an_intent`
  and `AdmissionTests.test_erase_member_resumes_an_unfinished_sweep_from_its_manifest_receipt_without_running_the_task`
  (`ops/promotion/test_admission.py`).
- **campaign**: `just campaign member-lifecycle` (`app/src/storage/member_lifecycle_campaign.rs`).

## MAJOR-1: the name on the redeemed code

### (f) The single-use code's note is not cleared

Break: `UPDATE genui.access_codes a SET note=NULL …` becomes `SET note=a.note`, so the note
("Alice L.") stays on the code the member redeemed. Broken SQL `1bf9bebd…35f1`, broken catalog
`c2c160ac…e8a0`.

- The erase test fails at the erase call itself (`test_admission_operator.py:2234`):
  `AssertionError: 1 != 0 : {"refused": "erase_incomplete"}`. The operator's own proof counts
  single-use codes the member redeemed that still carry a note, refuses, and rolls the whole
  erasure back. Had the proof not refused, the test's next assertions pin the note (`None` on the
  single-use code, `Cohort B` kept on the multi-use one) and the admin overview row
  (`(None, "revoked", "member", None)`), and the campaign pins the same row through storage's
  `org_admin_overview` for a member admitted through the real admission path.

Restored: the catalog regenerated and the manifest repinned from the restored SQL; all three files
byte-identical to before; the test passes.

## MAJOR-2: a sweep that cannot be resumed

### (h) The task commits whatever the number of objects

Break: `require(len(keys) + len(revisions) <= ERASE_OBJECTS_MAX, "erase_too_many_objects")` in
`admission_operator.erase_member` becomes `pass`.

- The bound test fails at the erase of a member with 101 files (`test_admission_operator.py:2335`):
  `AssertionError: 0 != 1`: the command that must refuse succeeds and commits. With the guard it
  refuses `erase_too_many_objects`, the dump is byte for byte the one before it, the 101 file rows
  and the member's subject are still there, and with one file fewer the erasure goes through and
  names 100 keys.

Restored: `admission_operator.py` byte-identical; the test passes.

### (i) No manifest receipt before the sweep

Break: the `erase-objects-manifest` receipt is not written (`ops/promotion/admission.py`).

- The first front test errors at the first deletion: the fake S3 asserts
  `erasure sweep before its manifest receipt` (`test_admission.py:110`). The second front test
  fails where it lists the receipts after an S3 failure mid-sweep (`test_admission.py:629`):
  `Lists differ: [… 'erase-objects-intent.json'] != [… 'erase-objects-intent.json', 'erase-objects-manifest.json']`:
  three object versions are left in S3 with nothing to resume from.

### (i2) The resume runs the task again

Break: the `--resume-receipt` branch calls the `erase-member` task before sweeping.

- The second front test errors at the resume (`test_admission.py:651`): a RunTask is requested where
  the test scripts none, and the resume refuses. With the fix the resume runs no task (the count of
  RunTask requests is unchanged), deletes the three versions that were left, and its
  `erase-objects-done` receipt lists nothing remaining.

Restored: `ops/promotion/admission.py` byte-identical; both tests pass.

## MAJOR-3: titles and the token label in the kept agent access log

### (g) The agent access log is not scrubbed

Break: the `UPDATE genui.agent_access_log SET resource_label=NULL,agent_label='erased',scrubbed_at=now()`
gets `WHERE false`, so the member's row keeps `Alice MacBook` and `Alice private budget 2026`.
Broken SQL `ee4af8b8…7fbe`, broken catalog `ae5acf4a…0019`.

- The erase test fails at the erase call (`test_admission_operator.py:2234`):
  `AssertionError: 1 != 0 : {"refused": "erase_incomplete"}`: the proof counts the member's log rows
  that are not scrubbed, refuses and rolls back. Behind it, the test pins the row
  (`("erased", None, True, [<app id>], <previous_hash>, <hash>)`) and that no row of the
  organization's log matches `Alice%`; the campaign pins the labels of a real three-row chain
  (`1:erased:<none>:true,2:their agent:Team plan:false,3:erased:<none>:true`) and that no hash moved.

### (j1) The verifier recomputes a scrubbed row like any other

Break: in `agent_access_chain_verifies` (`app/src/storage/governance.rs`) the scrubbed branch is
never taken.

- The campaign fails at the first verification after the erasure
  (`member_lifecycle_campaign.rs:543`): `left: (false, 1)`, `right: (true, 3)`: the first row was
  scrubbed, its stored hash covers labels it no longer has, and the chain stops there. With the fix
  the scrubbed row is checked for its sequence, its link and its scrubbed shape, and its stored hash
  is carried to the next row.

### (j2) The verifier recomputes no row

Break: the hash comparison of a row that is **not** scrubbed always holds.

- The campaign fails at the tamper check (`member_lifecycle_campaign.rs:557`): `left: (true, 3)`,
  `right: (false, 2)`: an edit to the other member's row (`Team plan` to `Team plan B`) goes
  unnoticed. With the fix every unscrubbed row recomputes exactly as before, so the edit fails at
  row 2; and an edit to a scrubbed row's hash fails at the next row's link (the campaign's next
  assertion). The MCP campaign's own tamper check over a 20-row chain guards the same line.

Restored: `governance.rs` byte-identical (`33785d79…d3ab`); the campaign passes, 10 checks.

## MINOR-4 and MINOR-5: which sources and works go

### (k) A work inside the erased member's own app keeps the source

Break: `AND NOT (b.app_id=ANY(v_apps))` is dropped from the keep rule. Broken SQL `93d21ebb…5559`,
broken catalog `ff4df8e7…3018`.

- The erase test fails on the report (`test_admission_operator.py:2238`):
  `Tuples differ: (1, 1, 1, 2, 2, 1, 1) != (1, 1, 1, 3, 1, 1, 1)`: two sources deleted and two
  "kept", where the second kept one is bound only by a work that went with the member's app: an
  orphan with its objects never swept. With the rule, three go and one stays, bound by a surviving
  work.

### (l) The member's own work over a deleted source is kept, unbound

Break: the list of the member's works to remove from other owners' apps is always empty. Broken SQL
`6c7721d5…1f8a`, broken catalog `7b76cf49…1103`.

- The erase test fails on the report (same line):
  `Tuples differ: (1, 1, 1, 3, 1, 0, 1) != (1, 1, 1, 3, 1, 1, 1)`: no work removed, so the member's
  work in the other owner's app is left with no binding. Behind it the test pins that the work, its
  collection, record, revision and grant are gone, that the member's other work there (over the
  kept source) stays bound, and that no saved work is left without its binding; the campaign pins
  the same over the seeded app and that its owner's listing and outline are unchanged.

Restored after (f), (g), (k) and (l): the catalog regenerated and the manifest repinned from the
restored SQL; `0026_member_lifecycle.sql` `14f0a295…9ae5`, `catalog-v26.json` `867413a9…b1e7` and
`manifest.json` `2d9f1b87…8f28`, byte-identical to before; the erase test passes.

## After the nine cycles

Every file named above has the hash it had before the first break (`all_identical: true` in the
script's last line; `grep -c BREAK` is 0 in each). The disposable generator containers were removed
by the generator itself. The catalog body is 627,039 bytes of the generator's 629,145-byte guard
(it was 626,599 before the recheck fixes; the walk's predicates lost their repeated organization
prefix to make room for the new column, the two extra policies and the new statements).

# Second recheck of PR #163 (recheck 2; runs finished 2026-12-03 UTC)

The second independent recheck found one new MAJOR, five MINORs and three NITs. This part records
the break-and-restore of its fixes: the MAJOR, every new proof, and every new rule in the front.
Same method as above. Two scripts ran unattended in the session scratchpad (`rc2/regen.py`,
`rc2/breaks.py`, four groups); the lines quoted are copied from their logs. The scripts and logs are
not committed. A break in the migration repins the manifest and regenerates `catalog-v26.json` from
the broken SQL in the disposable PostgreSQL; the generator's v1–v25 were compared with the committed
files on every one of the fourteen regenerations and were byte-identical every time.

Before every break: `0026_member_lifecycle.sql` `9d96f5f2…ffc2`, `catalog-v26.json` `314c7f7b…0f25`,
`manifest.json` `6f578314…9521`, `admission_operator.py` `cf02b12e…0906`, `ops/promotion/admission.py`
`68a55df5…9c92`, `app/src/storage/governance.rs` `311f5e76…87b4`. After every break the six files had
these hashes again (`restored_identical: true` on each of the 22 entries, `all_identical: true` per group).

The guarding tests:

- **erase test**: the same `LifecycleTests` test as above, whose fixture (`member_world`) now holds a
  library app with five works the erased member created (quick notes, a composer-placed work, three
  works someone else has a stake in, one per kind of stake), a share of someone else's work, six agent
  log rows of the other member, and the invitation rows of both codes.
- **issue test**: `AdmissionTests.test_issue_mints_locally_writes_then_clears_the_input_and_runs_one_noted_task_per_code`.
- **done-receipt test**: `AdmissionTests.test_erase_member_writes_a_done_receipt_only_for_a_run_that_named_objects_and_it_says_which`.
- **exit-code test**: `AdmissionTests.test_erase_member_keeps_the_key_list_of_an_erased_result_whatever_the_exit_code_and_resumes_from_it`.
- **campaign**: `just campaign member-lifecycle`, 11 checks (10 before).

## The MAJOR: the member's own saved works in someone else's app

| Break | What was broken | Caught by |
| --- | --- | --- |
| (a) | `v_works` gets `AND false`: no work the member created outside their own apps goes (the state before the fix for a work that binds nothing of theirs). SQL `a6b85ade`, catalog `3e6757e6`. | The operator's own proof. The erase test fails at the erase call: `AssertionError: 1 != 0 : {"refused": "erase_incomplete"}`. The proof restates the stake rule independently of the migration and counts four works of the member's that nobody else has a stake in; everything rolls back. |
| (p1) | Break (a) again, **and** the operator's `own_unstaked == 0` proof removed. | The test's own assertions, without the proof: `Tuples differ: (1, 1, 1, 2, 3, 0, 1) != (1, 1, 1, 3, 2, 4, 1)` (`works_removed` 0, not 4). The next assertions pin each work's seven tables at zero rows. |
| (ac) | In the campaign: `v_works` narrowed to works over the member's own upload, so the notes and the composer-placed work saved through storage in the library Notes app survive. SQL `8de76e5c`, catalog `90490f5e`. | The campaign: `operator command refused: erase-member: {"refused": "erase_incomplete"}`. |
| (b) | Stake leg 1 ignored (a revision another member updated). SQL `fee9dfe4`. | The erase test: `Tuples differ: (1, 1, 1, 4, 1, 5, 1) != (1, 1, 1, 3, 2, 4, 1)`: the work the other member wrote into is deleted and takes the fifth source with it (4 sources go, 1 stays, 5 works). The proof cannot see this one (it is an over-deletion, and the proof counts what is left); the test pins it. |
| (c) | Stake leg 2 ignored (a grant another member holds). SQL `3fc78066`. | The erase test: `(1, 1, 1, 3, 2, 5, 1) != (1, 1, 1, 3, 2, 4, 1)` (5 works go, not 4). |
| (d) | Stake leg 3 ignored (an unrevoked share naming another member). SQL `6d6746a0`. | The erase test: `(1, 1, 1, 3, 2, 5, 1) != (1, 1, 1, 3, 2, 4, 1)`. |
| (e) | The walk deletes every share the member made, the one of a kept work included (the predicate before the fix). SQL `0b85916c`. | The proof: `erase_incomplete`. The kept work's only stake was that share, so by the operator's restatement the work is now one of the member's with no stake. |
| (k) | The walk no longer deletes the shares the member made (`sharer_id` clause dropped): the share of someone else's work stays. SQL `2cfceaac`. | The proof: `erase_incomplete` (`stray_shares`: a share by the member on a work they did not create). |
| (l) | The definer reports `works_kept_with_stake` 0 while three works stay. SQL `c8fa9c3d`. | The proof: `erase_incomplete` (the number left must be the number reported). |

## The MINORs in the migration

| Break | What was broken | Caught by |
| --- | --- | --- |
| (f) | Only the member's own log rows are scrubbed (the state before the fix). SQL `5e8518c2`. | The proof: `erase_incomplete` (a title on a row over the member's former apps, folders or removed works). |
| (g) | Every scrubbed row gets `agent_label` `erased`, a grantee's too. SQL `0122458a`. | The erase test: `Lists differ: [(2, 'erased', None, True, …)] != [(2, 'Their agent', None, True, …)]`. The proof does not look at another member's label; the test and the campaign pin it row by row. |
| (h) | The member's own rows keep the label they typed (`agent_label=agent_label`); the relaxed CHECK no longer forces it. SQL `e8bcf653`. | The proof: `erase_incomplete` (a row of the member's whose label is not `erased`). This is the rule the CHECK used to carry. |
| (i) | The invitation rows of the single-use code are not deleted. SQL `6f226d4d`. | The proof: `erase_incomplete` (the digest of the address is still there). |
| (j) | The CHECK accepts a title on a scrubbed row (`… OR true`). SQL `83e7a599`, catalog `82454ae4`. | The campaign: `ERROR:  a scrubbed row took a title` (its probe writes a title onto a scrubbed row of each member and expects `check_violation`). |
| (t) | The test verifier demands the label `erased` on every scrubbed row again (`governance.rs` `ca3599af`). | The campaign, at `member_lifecycle_campaign.rs:657`: `left: (false, 4)`, `right: (true, 4)`: the chain stops verifying at the other member's scrubbed row. |

## The front (`ops/promotion/admission.py`)

| Break | What was broken | Caught by |
| --- | --- | --- |
| (m) | The run receipt is written without redaction. `12baaf8d`. | The issue test: `AssertionError: 'Ada L.' unexpectedly found in '{"beta/promotions/admission-…`. |
| (n) | The stopped receipt's `command` is written without redaction. `910462ea`. | The issue test, the same assertion. |
| (o) | A run that names no object writes its intent and `done` receipts again. `3fb2a6e6`. | The done-receipt test: `Lists differ: ['era[64 chars]ects-done.json', 'erase-objects-intent.json', …] != ['era[64 chars]ects-manifest.json']`. |
| (q) | The `done` receipt does not say what it resumed from. `953e4d60`. | The done-receipt test: `KeyError: 'resumed_from'`. |
| (r) | An erased result with an exit code other than 0 writes no manifest (the state before the fix). `403aee6e`. | The exit-code test, in each of its three exit codes (1, 137, none): no manifest receipt is found. |
| (s) | A run whose task did not end cleanly sweeps anyway. `a9c72f7b`. | The exit-code test: `AssertionError: Refused not raised`, three times. |
| (u) | A stopped receipt of another member is accepted for a resume. `d9580542`. | The exit-code test, case `another member`: `AssertionError: Refused not raised`, and the cases after it find objects deleted that must not be. |

## After the 22 cycles

Every file named above has the hash it had before the first break, and the erase test, the three
front tests and the campaign pass on the restored tree. The catalog body is 627,899 bytes of the
generator's 629,145-byte guard (627,039 before recheck 2): 1,246 bytes are left, so the next change
to a definer needs the bound moved first.
