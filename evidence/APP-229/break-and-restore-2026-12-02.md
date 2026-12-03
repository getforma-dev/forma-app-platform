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
