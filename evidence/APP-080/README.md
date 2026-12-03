# APP-080 — tenant races, drift and recovery on managed RDS

## Box 1: the two-process race coordinator, local (2026-12-03)

Status: built and qualified **locally**. Not an RDS run and not IAM. One independent review has read it (see [Review](#review-2026-12-03)); the recheck of its one major finding is owed. Boxes 2 to 5 need a live RDS window and have not run.

### What ran

| Item | Value |
| --- | --- |
| Source | commit `27ca9660` on `feat/app-080-two-process` (PR #205 against `main`; the branch was cut from `integration/2026-12-03-b` at `c201b242`, which is in `main` since PR #195 merged) |
| Coordinator | [`app/src/storage/race_coordinator.rs`](../../app/src/storage/race_coordinator.rs), SHA-256 `ed8c04eca2acbeb42f1a8276191748200ba2e1108ce88aa4919b4d16c0cfb640` |
| Command | `just campaign race-coordinator` |
| Result | 1 passed, 25.12 s: 6 cases and 9 fault runs ([report](race-coordinator-local-2026-12-03.json)) |
| Database | disposable Docker PostgreSQL 16.15 (the fixture's pinned image), verified TLS, synthetic password authentication |
| Host | macOS, Docker 29.8.2, rustc 1.93.1, test profile; other builds were running on the host |
| Repeats | three passing runs in a row at this commit on this host (25.12 to 25.40 s), the retained one last; two more passed earlier on the same logic before its last diagnostic line was added (31.60 and 32.63 s, while the host was busier) |
| Other checks | `just check fmt clippy clippy-dev test catalog py-qualification msrv bash-n`: all ok (library tests 576 passed, the nine protocol unit tests among them) |

The report replaces the first one of the same name (commit `cfa29ccd`, 6 cases and 8 fault runs), which the review found could not tell a fence from a foreign-key lock.

### How it works

Two separate processes of the test executable work one named case against one database. Nothing but that database carries their coordination.

- **Application actor.** Builds the production `Stores`. Reserves one workspace lease for coordination. The tested S05 record command runs on its own normal data lease.
- **Operator actor.** Two `genui_migration` connections over verified TLS: a writer and an observer. The writer runs the named mutation in the operator channel's order (`SET LOCAL ROLE genui_owner` under explicit organization scope; organization, then member, then work).
- **Beacons.** Session advisory locks. The key class comes from the canonical run UUID; the key is the campaign's case number, the actor and the phase. A beacon says "I reached this phase" and nothing else.
- **Fence probes (application first).** While the application's `Entered` beacon is held and before the writer asks for anything, the observer asks for each fenced row (organization, member, work) `FOR NO KEY UPDATE NOWAIT` and `FOR UPDATE NOWAIT`. Each probe is its own transaction of the operator channel and is rolled back at once. `FOR NO KEY UPDATE` conflicts with a fence's `FOR SHARE` and not with a foreign key's `FOR KEY SHARE`. So 55P03 on that probe means a fence is held, and 55P03 on `FOR UPDATE` alone means only a foreign-key lock is there. The case goes on only when all three rows are fenced and exactly one other session of the database holds a transaction id, of the role `genui_data`. Otherwise the operator refuses with `fence_not_held` before its writer begins.
- **Lock observations.** The observer then proves contention with `pg_blocking_pids` and `pg_locks`: exactly one waiter in the database, every blocker holds a granted lock on the very object waited for, and the waiter asked for the row-lock strength the case names (read from the mode of the tuple lock it holds while it waits). Application first, the blocker must be the same backend that held the fences.
- **Barriers.** Both actors are armed and idle before any timed transaction begins. Every step waits for an observed beacon or an observed lock wait inside a short deadline. No sleep and no process start is a barrier.
- **Refusals.** An actor stops and refuses on a deadline, a lost beacon, an owner other than the armed peer, a pre-existing owner of its own key, a phase out of the fixed order, a fence that is not held, or a lost connection. The operator commits only after the application's `Finished` beacon. The application judges its result only after the operator's `Committed` beacon. A vanished peer therefore never reads as success.
- **Private identities.** Backend process ids stay inside the actors and the parent test. The report carries the comparisons only.

### Results

| Case | Application first | Writer first |
| --- | --- | --- |
| Membership revocation | All three fences probed held. The writer's `FOR UPDATE` then waited on `genui.memberships` behind the transaction that held them, and the command committed; 45 ms held, 84 ms transaction. Old epoch then Denied. | The command waited at its claim insert (the foreign-key check of the member row, `FOR KEY SHARE`), which comes before the fences. The writer committed, and the fence's re-read after the wait refused the command: Denied; 27 ms. |
| Organization suspension | All three fences probed held. The writer waited on `genui.organizations`, and the command committed; 37 ms held, 76 ms. Old premise then Denied. | The command waited at its member fence (`FOR SHARE` of the organization row), then Denied; 28 ms. |
| Saved-work version change | All three fences probed held. The writer waited on `genui.saved_work`, and the command committed on version N; 35 ms held, 76 ms. Old pin then Stale naming N+1. | The command waited at its claim insert (the foreign-key check of the work row), before the fences. The work fence's re-read after the wait then answered Stale naming N+1; 39 ms. |

- **What the application-first wait proves, and what it does not.** `genui.command_claims` has foreign keys to `genui.memberships` and `genui.saved_work` (`app/migrations/0007_command_outcomes.sql`), and the command inserts its claim before its fences. That insert alone blocks a writer's `FOR UPDATE`. The lock wait therefore does not name the fence. The fence probes do: they ran before the writer began, in every application-first case, on all three rows.
- **What the writer-first wait proves.** For revocation and the work version the observed wait is the claim's foreign-key check, not a fence. The refusal still comes from the fence: it re-reads the row after the wait and finds the new epoch or version. Only for suspension is the wait itself the fence, because nothing references the organization from the claim.
- The probes kept the application paused for 17 to 24 ms. The first report held the fence 11 to 12 ms; this one holds it longer because the probes run inside the pause.
- Epochs and versions only moved forward. The member epoch went 1 → 2 → 3 and 3 → 4 → 5 across the two revocation cases (revoke, then restore, each plus one). The work version went 1 → 2 → 3 and was never set back. Suspension left the epoch where it was.
- After each restoration the application committed again on the advanced premise. For revocation the old epoch stayed Denied.
- Every case: the contended backend was one of the application's two data backends, each actor named the other's coordination backend, and the five backends were distinct.
- After every case and every fault run: no actor backend, no advisory lock and no lock waiter was left in the database.

Fault runs:

| Fault | What was done | Result |
| --- | --- | --- |
| Application lost | The application was told to stop under its held fence. The parent ended it (SIGKILL) once the operator's `Observed` beacon was held. | Operator: `beacon_lost`, mutation rolled back, cleanup proven. Organization, member and work unchanged. The application's record was not written (asserted: 0 revisions, 0 outcomes, 0 events). |
| Operator lost | The operator was told to stop with its locks held. The parent ended it once its `Observed` beacon was held. | Application: `beacon_lost`, cleanup proven. Epoch, state and work version unchanged. **The application's record did commit** (asserted: 1 revision, 1 outcome, 1 event): the dead writer's lock was released and the command's authority was still current. The actor still refused the case. |
| Fences not held | The application was told to pause after its claim and before its fences, and to raise `Entered` there. The operator was told nothing. | Operator: `fence_not_held` before its writer began. Its probes found nothing on the organization row and only a foreign-key lock on the member and work rows (`FOR UPDATE NOWAIT` refused, `FOR NO KEY UPDATE NOWAIT` taken). Application: `beacon_lost`. Nothing was written. |
| No peer | Each actor alone, 1.5 s arming deadline. | `timeout`. No transaction began. |
| Own key already owned | A foreign session held the actor's own `Armed` key. | `conflicting_owner`. |
| Peer key owned by another role | A foreign `postgres` session held the peer's `Armed` key. | `unexpected_owner`. |

### Planted faults in the production code

Each fault was planted in the working tree, the campaign was run once, and the file was restored with `git checkout`. Nothing planted is committed.

| Plant | First coordinator (`cfa29ccd`) | This coordinator (`27ca9660` source) |
| --- | --- | --- |
| `self.lock_member(request)` skipped in `Transaction::fence` (`app/src/storage/authorization.rs`) | The reviewer's run in a scratch copy: both revocation cases **passed**. The campaign failed only at `suspension_application_first` (planted for application first) and at `suspension_writer_first` (planted for writer first, where the command committed). | Failed at the first case, `revocation_application_first`: operator `fence_not_held`, application `beacon_lost`. Probes: organization none, member foreign-key lock only, work fenced. |
| The work fence replaced by a read of `genui.saved_work` without a lock (`app/src/storage/commands.rs`, the `lock_work_revision` call) | Not run. By the same foreign key the review expected the work-version cases to pass. | Failed at the first case, `revocation_application_first`: operator `fence_not_held`, application `beacon_lost`. Probes: organization fenced, member fenced, work foreign-key lock only. |

Every application-first case probes all three rows, so a missing fence stops the first such case, whichever writer it names.

The fences-not-held fault run reproduces the same state in every campaign run without touching production code. The protocol unit tests cover the judgment with no database: `a_fence_is_held_only_when_for_no_key_update_is_refused_on_every_row` and `a_wait_is_expected_only_as_the_case_names_it`.

Writer first with a member or work plant is not covered by a probe: the command is blocked at its claim before it reaches the fence, and the observer cannot probe a fence that is not taken yet. There the proof is the outcome. The refusal after the wait can only come from the fence's re-read, and the reviewer's writer-first plant shows a missing member fence lets a suspended organization's command commit, which fails `suspension_writer_first`.

### Review (2026-12-03)

An independent review read commit `95d84c0a`: one major finding, three minor, two nits. No blocker.

| Finding | What was done |
| --- | --- |
| Major: the lock observation could not tell the authority fence from the claim's foreign-key lock, in four of six cases | Fence probes before the writer's mutation; the blocker must be the fence holder; the waiter's requested strength is read and asserted; a fences-not-held fault run; the writer-first evidence reworded; both plants above. Recheck owed. |
| Minor: the peer-loss wording said nothing was committed | The parent now asserts the record tally in both peer-loss runs (none when the application is lost, one when the operator is lost). Wording corrected here, in the ticket and in the PR. |
| Minor: no evidence cited for the beta engine version | [APP-172](../../Tickets/4-done/APP-172.md) (Done): its first acceptance box and its Log of 2026-11-04 record the beta database on 16.15. `infra/README.md` and the CDK source still say 16.13 on purpose (APP-172's fourth box). Nothing under `infra/` changes here. |
| Minor: CI unread, PR on the old base | PR #205 now targets `main`. Reading tenant-foundation on the final head is the coordinator's one blocking watch before merge; it is not done here. |
| Nit: no `Drop` for a started actor | `Running` now ends and reaps its child when dropped. |
| Nit: literal evidence values, no unit test of the wait judgment | The transport cap is `pool::TRANSPORTS`; the connection count, TLS and "every blocker holds the waited object" are read values; the unit tests above were added. |

### Decisions made while building (Victor delegated product and design calls)

1. **PostgreSQL 16.15, not 16.13.** The clause names 16.13, the engine when ADR-008 wrote it. The repository's pinned fixture image is 16.15, and so is the beta database since 2026-11-04 ([APP-172](../../Tickets/4-done/APP-172.md)). The campaign runs on the pinned fixture image.
2. **The application operation is the S05 record command** (`commit_record`), the same operation the APP-014 race campaign uses. It gives all three refusals the clause names: Denied on current state and Stale on a moved pin.
3. **The pause under the held fence is the test executable's `record_lock` checkpoint.** It sits after both fences. The hold is bounded at 2 s, below the 3 s transaction deadline.
4. **Writers are closed named cases in Rust**, not the Python operator commands. A writer must hold its locks across a beacon, which the one-shot commands cannot do. They use the real migration identity, TLS and lock order. They do not append the operator's audit event.
5. **One fresh pair of processes per case.** Each actor runs exactly one named case from a private, closed manifest.
6. **The campaign is in the tenant-foundation workflow.** It is a regression gate for the coordinator, not managed evidence.
7. **The fence is proved by a probe, not by the wait** (review fix). All three fenced rows are probed in every application-first case, not only the case's own row, so one missing fence stops the first case. The fences-not-held fault run uses the test executable's `outcome` checkpoint, which sits after the claim and before the fences.

### The preparation record's coordinator items, as far as local evidence goes

These belong to box 6. The local run answers two of them in part.

- **Cross-process timing under the transaction deadlines.** Locally, on a loaded host, the fence was held 35 to 45 ms and the whole transaction took 76 to 84 ms against the 3 s deadline. Writer first, the command waited 27 to 39 ms against the 1 s `lock_timeout`. Both actors share one host here. Timing between two ECS tasks and RDS is unmeasured. The probes add about 36 round trips inside the pause, which will cost more over a network.
- **Lock visibility under the approved RDS roles.** The coordinator needs `pg_locks`, `pg_blocking_pids`, `pg_stat_activity.usename` and `datname`, and the right to lock the three rows in the operator channel. Locally `genui_migration` could not see another role's `wait_event` (the report records `wait_event_visible_to_the_observer: false` when the waiter is `genui_data`), and the coordinator does not depend on it. Whether the approved RDS roles see the same is unproven until the window.
- **The drift-trial target.** Not addressed. It is box 5's.

### Limits

- Local Docker PostgreSQL with synthetic passwords. This qualifies the coordinator and the code. It does not pass the managed race obligation.
- Both actors are processes of one test executable on one host. The managed run uses two tasks with separate identities.
- Peer loss is an injected stop plus SIGKILL, named as such. The fences-not-held run is an injected pause at a test checkpoint, named as such.
- Writer first, a missing member or work fence is not caught by a probe (see above).
- A writer-first case must be observed and committed inside the application's 1 s `lock_timeout`. A slow runner fails the case closed; it cannot pass it wrongly.
- Organization suspension and both restorations are fixture SQL in the operator channel's order.
- The recheck of the major finding has not happened yet.
