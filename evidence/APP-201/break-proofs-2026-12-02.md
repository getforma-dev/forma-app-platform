# APP-201 break proofs (2026-12-02)

What ran: [`break_proofs.py`](break_proofs.py), from the repository root, on branch `ops/app-201-schema-read`. It breaks one guard of `ops/promotion/schema_read.py` at a time (an exact source fragment that occurs once), runs `python3 -m unittest ops.promotion.test_schema_read`, and restores the file's exact bytes afterwards. A mutation that leaves every test passing is a gap, and the script then exits 1.

## First run: two gaps

The first run broke 31 guards. 29 failed a test. Two passed while broken:

- **RunTask started one known task.** No test gave a RunTask response with failures, or a task from another starter.
- **State rechecked before each RunTask.** The only state-change test moved the state during the second read, which the final check also catches.

`test_a_run_task_that_did_not_start_one_known_task_refuses_without_waiting` and a second case of `test_a_state_change_during_the_read_refuses` (the state moves during the first read, so the second RunTask never runs) close them.

## Second run: no gaps

`python3 evidence/APP-201/break_proofs.py` → exit 0.

| # | guard broken | tests |
| --- | --- | --- |
| 1 | GitHub Actions environment refused | failed when broken |
| 2 | reviewed hash format | failed when broken |
| 3 | reviewed hash bound | failed when broken |
| 4 | phase executing | failed when broken |
| 5 | a migration, not a contract-only release | failed when broken |
| 6 | a journaled migration start required | failed when broken |
| 7 | nothing after the migration | failed when broken |
| 8 | no duplicate journal entries | failed when broken |
| 9 | only the migration start may be unresolved | failed when broken |
| 10 | non-workflow operator identity | failed when broken |
| 11 | start receipt names one task | failed when broken |
| 12 | stopped means STOPPED | failed when broken |
| 13 | MISSING is the only accepted failure | failed when broken |
| 14 | described tasks are the named ones | failed when broken |
| 15 | a paginated listing refuses | failed when broken |
| 16 | both desired statuses listed | failed when broken |
| 17 | listed tasks are described | failed when broken |
| 18 | intent receipt before RunTask | failed when broken |
| 19 | unknown RunTask outcome never retried | failed when broken |
| 20 | RunTask started one known task | failed when broken |
| 21 | bounded wait recorded | failed when broken |
| 22 | read task image | failed when broken |
| 23 | only the program's own exit counts | failed when broken |
| 24 | exact printed catalog line | failed when broken |
| 25 | catalog refusal is the exact line | failed when broken |
| 26 | state rechecked before each RunTask | failed when broken |
| 27 | state rechecked at the end | failed when broken |
| 28 | unclassified refuses | failed when broken |
| 29 | deterministic client tokens | failed when broken |
| 30 | from version in the baseline override | failed when broken |
| 31 | to/from classification | failed when broken |

After the run the source was restored and the tests passed: 31 mutations, 0 gaps.

## Not mutated here

The stopped-candidate boundary (`Runner.boundary(0, packet parameters, after=True)`) is the restore plan's existing guard, reused unchanged. `test_services_or_stack_off_the_held_boundary_refuse_before_any_run_task` shows it refusing a running service and drifted stack parameters before any RunTask. Breaking it in this file leaves no `outputs` to compose a request from, so a mutation would only show a crash.

## Limits

Everything here ran against the fake AWS of `ops/promotion/test_schema_release.py`. No AWS call was made. The independent Tier A review is still open.

## Review fixes of PR #168: third and fourth runs

The review fixes of 2026-12-02 added 15 mutations for the new guards (rows 32 to 46): the ended original run and its fence, the second migration-stopped proof, the log and observation receipts, the fresh read and the result types. The third run reported 2 gaps:

- **Bounded wait recorded** (row 21). Its fragment no longer existed, because the receipt call now records both an expired wait and a failed observation. The mutation now removes that receipt call.
- **Only the program's own exit counts** (row 23). Logs are now read only after the container exited by itself, so no end-to-end test reached `side_outcome` with another stop code and a printed result. `test_only_a_boolean_read_only_and_an_integer_version_match` now calls it directly with three other stop codes.

Fourth run: `python3 evidence/APP-201/break_proofs.py` → exit 0, 46 mutations, every one failed a test, 0 gaps.
