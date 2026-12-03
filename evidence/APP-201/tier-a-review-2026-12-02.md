# APP-201: independent Tier A review and recheck of PR #168

Copied verbatim on 2026-12-03 from the coordinator's review record (the structured result of the review workflow that built, reviewed, fixed and rechecked PR #168 on 2026-12-02). Each reviewer was an independent agent that did not build the change. The text under each heading is the reviewer's own field, unedited: verdict, findings (severity, where, what, fix), checks run and summary. Only the headings and the head line are added here.

What followed each verdict is in [APP-201](../../Tickets/4-done/APP-201.md)'s Log: the 2026-12-02 entry "Review findings on PR #168 applied" answers the review, and the 2026-12-03 entries record the recheck's open MINOR and two NITs.

## 1. Tier A review, 2026-12-02

- **PR:** #168
- **Head reviewed:** `2c64ba11` (`ops/app-201-schema-read`, the builder's head)
- **Verdict:** **NO_GO**

### Findings

#### 1. MAJOR

**Where:** ops/promotion/schema_read.py:272-290 (read) and :153-170 (migration_stopped, intent branch)

**What:** There is no check that the original workflow run has finished. Without one, the intent-branch proof that the migration stopped is not sound. The PR's Limits section asks the reviewer to rule on exactly this. `Store.operation` (state.py:133-138) writes the `schema-migrate` intent and then calls RunTask. With read_timeout 60 s and total_max_attempts 1, that call can take up to about 65 s, and if it raises, the intent stays in place (state.py:136-137). Failing scenario: during an ECS API brownout (the very condition that produces intents), the operator runs `inspect` while the workflow is still alive inside that window, then runs `read-schema-version` with that hash. Both ListTasks calls return nothing, because the task is not created yet or is not visible yet, so the proof passes. The workflow's RunTask then times out on the client side after ECS has accepted it. The intent is never confirmed, so the state hash never changes. The two read tasks run while the migration task is still being provisioned. The `from` read rolls back before the migration commits, and the command reports `from` with every hash check passing. That answer is wrong, and it leads the operator to a 'restore or migrate again' delivery on a database that has moved. The end-of-read hash check (line 313) only helps when the workflow manages to write its confirmation. `restore-after-failed-migration` (schema_recovery.py:111-113) and `abandon` both fence on the run with `terminal_proof` for this reason.

**Fix:** Before the stopped proof, read the original run the way `schema_recovery.plan` does (`read_run=api`, `run_identity` plus `status == 'completed'`). Add the 65-minute `terminal_proof` at least when the migration start is an intent, since the runbook already accepts waiting as safe. As a second check, repeat `migration_stopped` after both reads and require the same set of task ARNs, all stopped, before classifying. Add a test where a listed migration task appears between the two proofs, and one where the run is not completed. Both must refuse before or instead of the outcome.

#### 2. MINOR

**Where:** ops/promotion/schema_read.py:248-252 (Read.result) and :210-215

**What:** Real AWS failures escape as non-Refused errors and skip the receipts the acceptance promises. `aws.wait` re-raises any ClientError not listed in `retry_codes` (aws.py:31-35). The logs wait passes none, so `get_log_events` on a log stream that does not exist raises `ResourceNotFoundException` instead of returning None. That happens whenever the container never started, such as a Fargate `TaskFailedToStart` from an ENI or image-pull failure, or a CannotPull error. The `<side>-stopped` and `outcome.json` receipts are then never written, and the private file holds no reason. Likewise, a single throttled DescribeTasks during the 600 s wait (botocore retries are off) leaves no `<side>-outcome` receipt. The fake AWS always returns log events (test_schema_read.py:131-135), so no test covers this. The command still refuses, so it is safe today, but the acceptance clause 'records the stopped observations ... and reports a refusal for anything it cannot classify' with receipts does not hold on these paths.

**Fix:** Pass `retry_codes={'ResourceNotFoundException'}` to the logs wait, and catch any other exception there as None. Skip the log read when `stopCode != 'EssentialContainerExited'`. Wrap the DescribeTasks wait so that any exception writes the `<side>-outcome` receipt before refusing. Add a fake case where `get_log_events` raises ResourceNotFoundException and assert that `outcome.json` is `unclassified`.

#### 3. MINOR

**Where:** ops/promotion/schema_read.py:296-298

**What:** The client tokens are fixed per reviewed state hash, and the operator cannot change the state. So when a read task genuinely fails (TaskFailedToStart, a RESOURCE failure in the RunTask response, or a task stopped from outside), every retry gets the same failed task back for as long as ECS remembers the token. The fix-forward read is then blocked during the outage, with no supported way to take a fresh read. The PR's Limits section discusses replaying the token only after an unknown outcome, not after a known failure.

**Fix:** Add a reviewed escape: for example `--fresh-read <previous read id>`, accepted only when that attempt's `outcome.json`, or its `<side>-run` receipt, records a known non-classifiable result (not an unknown RunTask outcome). Fold that read id into the token. Document it in the runbook's step 3.

#### 4. MINOR

**Where:** ops/promotion/maintenance.py:478-485 and :496-503; schema_read.py:291

**What:** On any refusal after receipts were written, neither the private `--output` file nor stderr names the attempt's `read_id`, and the read id is a random uuid4. The instruction says 'Inspect the ... read receipts', but the operator has to list `promotions/<id>/schema-read-*/` and guess which attempt is theirs, during an outage and possibly with several attempts.

**Fix:** Generate the read id in `maintenance.main`, pass it to `read(..., read_id=...)`, and write it, with the receipt prefix, into both the failure and the success documents.

#### 5. NIT

**Where:** ops/promotion/schema_read.py:259

**What:** The printed result is compared with Python equality, so JSON `"read_only": 1` matches `True`, and `"catalog_version": true` would match version 1. The operator never prints these values, so this is not reachable today.

**Fix:** Also require `type(result['read_only']) is bool` and `type(result['catalog_version']) is int`, or compare the canonical JSON encodings.

### Checks run

Static review from the read-only worktree: `git fetch`, `gh pr view 168`, and `git diff origin/main...origin/ops/app-201-schema-read`. I read schema_read.py in full, plus the maintenance.py changes, the runbook diff, ticket APP-201, and the context code (schema_recovery.plan/terminal_proof, runner.boundary/migrate_schema, state.Store.operation, aws.wait, window_requests.run_task_request/client_token, app/operator/operator.py verify_catalog). I exported the PR tree with `git archive` to the scratchpad (nothing checked out or edited) and ran `python3 -m unittest ops.promotion.test_schema_read`: 16 tests OK. I also ran `python3 evidence/APP-201/break_proofs.py`: 31 mutations, 0 gaps, source restored. I grepped for pinned maintenance error strings: no existing test was loosened. `gh pr checks 168`: all CI jobs were still pending at review time (Socket checks pass). I did not wait for them.

### Summary

Tier A core is solid. The only mutations are two RunTasks of the boundary-verified `OperatorTaskDefinition`. The command is pinned to the exact `['verify-catalog']` and `['verify-catalog','--version',from]`, and `operator.parse` checks it, so a migration can never be started. The candidate operator connects with `default_transaction_read_only=on` and rolls back. No StopTask is ever called. Receipts use If-None-Match. The lock, phase, journal and stack are untouched. The state hash is rechecked before each RunTask and at the end. Workflow roles and GitHub Actions refuse. Classification uses only `EssentialContainerExited` with the exact printed line. Acceptance items 1-4 have tests that would fail if the change were reverted, backed by 31 break proofs with 0 gaps. The runbook and ticket are kept true, and the ticket stays in Backlog for the documented board-link reason, with item 5 left open for this review. One MAJOR finding blocks a GO. The command does not check that the original workflow run has finished. When the migration start is only an intent and the workflow is still inside its RunTask call (up to about 65 s), the ListTasks proof can pass before the migration task is visible. If that RunTask then fails on the client side after ECS accepted it, the hash never changes and the command can report a wrong `from`. The fix is small: reuse the restore's run-completed / `terminal_proof` check (at least for intents) and repeat the stopped proof after the reads. Three MINOR findings: a missing log stream or a throttled wait escapes without the outcome receipts; fixed client tokens can block a fresh read after a genuinely failed read task; refusals do not name the read id. One NIT on the bool/int equality in the result comparison. The command has never run against real AWS; IAM for logs:GetLogEvents and the awslogs stream naming are unverified, as the PR itself states.

## 2. Tier A recheck after the fixes, 2026-12-02

- **PR:** #168
- **Head reviewed:** `a45c33d3` (the head named in the recheck's checks; the fix commit `2c64ba11..a45c33d3`)
- **Verdict:** **GO_WITH_NITS**

### Findings

#### 1. MINOR

**Where:** ops/promotion/schema_read.py:382-389 (second migration_stopped after both reads)

**What:** The new second proof catches only `Refused`. `runner.read` (runner.py:100-101) passes AWS exceptions through unchanged. So a throttled ListTasks or DescribeTasks, or a failed S3 read of the start receipt in `operation_receipt`, raises a botocore error after both read tasks have run. In that case no `outcome.json` and no `migration-stopped-after.json` are written. The command still refuses safely: maintenance writes its failure file with the read id, and a plain re-run sends the same tokens and names the same tasks. This is the same receipt gap the earlier MINOR fixed for the DescribeTasks wait, now in new code. The attempt's receipt folder ends after `from-stopped.json` and gives no reason.

**Fix:** Use `except Exception as error:` around the second proof. Write the outcome receipt with status 'migration-not-proved-stopped' and the reason: `str(error)` for a Refused, `type(error).__name__` otherwise. Then raise a Refused, keeping the never-hide-the-original-failure guard the run() path uses. Extend test_a_migration_task_that_appears_or_runs_during_the_reads_refuses_the_outcome with a case where list_tasks or describe_tasks raises a non-Refused error on the second proof.

#### 2. NIT

**Where:** Tickets/0-backlog/APP-201.md acceptance evidence (lines ~60, ~72) and PR #168 body lines 17 and 24

**What:** The acceptance evidence still says `16 tests OK` and `31 mutations, 0 gaps`. The PR's original Checks and Files sections still say 16 tests. After the fixes there are 22 tests and 46 break proofs. The new Log entry gives 46 mutations but not 22 tests, and the acceptance evidence for the migration-stopped clause does not name the new run-ended and second-proof tests.

**Fix:** Update the evidence lines to 22 tests and 46 mutations (or add 'updated 2026-12-02' notes). Add test_the_original_run_must_have_ended_before_any_run_task and test_a_migration_task_that_appears_or_runs_during_the_reads_refuses_the_outcome to the second acceptance clause's evidence.

#### 3. NIT

**Where:** ops/promotion/maintenance.py (failure document, `receipt_prefix='promotions/<promotion id>/schema-read-'+read_id+'/'`)

**What:** On refusal, the private file's receipt_prefix contains the literal placeholder `<promotion id>` instead of the real promotion id. The operator has to fill it in by hand to find the receipts. The success document gives the real prefix.

**Fix:** When the state was loaded, put the real promotion id in the failure document, for example by reading `store.load()['active']['promotion_id']` inside a try. Otherwise keep the placeholder, or simply say that the folder is under the promotion's prefix.

### Checks run

git fetch; gh pr view 168 (head a45c33d3, OPEN); gh pr checks 168: Socket checks pass, every other job pending (not waited on). Read the full schema_read.py at the head and the diffs of maintenance.py, BETA-PROMOTION.md and APP-201.md (fix commit 2c64ba11..a45c33d3). Cross-checked maintenance.terminal_proof, schema_recovery.read_receipt and plan, runner.read and clock, aws.wait (it accepts retry_codes), and window_requests.run_task_request: the read tasks' startedBy is 'app078-schema-read-*', which differs from 'forma-schema-release', so the second listing cannot see the read tasks. Extracted the head with git archive into a scratch folder; no checkout. There, `python3 -m unittest ops.promotion.test_schema_read` ran 22 tests OK. A full `unittest discover -s ops/promotion` ran 306 tests, with 2 errors in test_schema_release (unchanged by this PR). Both errors are `TestCase.enterContext` missing, because I ran /usr/bin/python3 (3.9) on a restricted PATH, not the project's Python. Reviewed all 15 new mutations in evidence/APP-201/break_proofs.py; I did not re-run the script.

### Summary

The MAJOR is fixed. Before any task proof, read() now reads the original workflow run with the same calls the restore plan uses. A confirmed start needs run_identity and status 'completed'. An intent start also needs the 65-minute terminal_proof fence. Every refusal comes before any ListTasks, DescribeTasks, RunTask or receipt. After both reads, migration_stopped runs a second time. A migration task the first proof did not list, or one that is no longer STOPPED or MISSING, refuses with an outcome.json of 'migration-not-proved-stopped' instead of an answer. The fixer accepts a subset rather than the same set, and that is sound. After the 65-minute fence, a task the workflow started is either still listed or has already stopped (ECS ages out only stopped tasks). The read tasks cannot pollute the listing because their startedBy is different. The tests cover a run still in progress, a rerun, an intent that ended 30 minutes ago, a stopped or running task that appears during the reads, the start task running again, and a task that ages out. The four MINORs and the NIT are also fixed. Logs are retried on ResourceNotFoundException and read only after EssentialContainerExited, and a failed observation is recorded. --fresh-read is accepted only when the named attempt is on the same reviewed state and has a known unclassifiable result, and that read id is folded into the client tokens. Maintenance now picks the read id and prints it on both success and refusal. side_outcome now checks the types of read_only and catalog_version. All 22 tests in the PR's test file pass on the head commit. Nothing new is a blocker or a MAJOR. One small new gap: the second proof catches only Refused, so a raw AWS error there leaves no outcome receipt. The command still refuses safely in that case. Two NITs remain: test and mutation counts in the ticket and the PR body are out of date, and the failure file's receipt prefix contains a literal placeholder. Tier A holds: the command is read-only, refuses on every guard mismatch, never starts a migration and never stops a task. Verdict: GO_WITH_NITS.
