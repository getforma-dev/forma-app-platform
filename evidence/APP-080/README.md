# APP-080 — tenant races, drift and recovery on managed RDS

## Box 1: the two-process race coordinator, local (2026-12-03)

Status: built and qualified **locally**. Not an RDS run, not IAM, no independent review yet. Boxes 2 to 5 need a live RDS window and have not run.

### What ran

| Item | Value |
| --- | --- |
| Source | commit `cfa29ccd` on `feat/app-080-two-process` (base `integration/2026-12-03-b` at `c201b242`) |
| Coordinator | [`app/src/storage/race_coordinator.rs`](../../app/src/storage/race_coordinator.rs), SHA-256 `e7c17c767fd780a4206c8befd9736768e32e28d2d71a5b4b2e0d2b480c96264d` |
| Command | `just campaign race-coordinator` |
| Result | 1 passed, 23.71 s: 6 cases and 8 fault runs ([report](race-coordinator-local-2026-12-03.json)) |
| Database | disposable Docker PostgreSQL 16.15 (the fixture's pinned image), verified TLS, synthetic password authentication |
| Host | macOS, Docker 29.8.2, rustc 1.93.1, test profile |
| Repeats | four passing runs in a row on this host before the retained one (23.5 to 24.5 s each); the first two attempts failed in the parent's reading of the child's result line, before any case was judged, and that parser was fixed |
| Other checks | `just check fmt clippy clippy-dev admin test catalog py-qualification py-promotion py-ops msrv bash-n`: all ok (library tests 573 passed, the six protocol unit tests among them) |

### How it works

Two separate processes of the test executable work one named case against one database. Nothing but that database carries their coordination.

- **Application actor.** Builds the production `Stores`. Reserves one workspace lease for coordination. The tested S05 record command runs on its own normal data lease.
- **Operator actor.** Two `genui_migration` connections over verified TLS: a writer and an observer. The writer runs the named mutation in the operator channel's order (`SET LOCAL ROLE genui_owner` under explicit organization scope; organization, then member, then work).
- **Beacons.** Session advisory locks. The key class comes from the canonical run UUID; the key is the campaign's case number, the actor and the phase. A beacon says "I reached this phase" and nothing else.
- **Observations.** Each actor reads its peer's beacons in `pg_locks`. The observer proves contention with `pg_blocking_pids` and `pg_locks`: exactly one waiter in the database, and every blocker holds a granted lock on the very object waited for.
- **Barriers.** Both actors are armed and idle before any timed transaction begins. Every step waits for an observed beacon or an observed lock wait inside a short deadline. No sleep and no process start is a barrier.
- **Refusals.** An actor stops and refuses on a deadline, a lost beacon, an owner other than the armed peer, a pre-existing owner of its own key, a phase out of the fixed order, or a lost connection. The operator commits only after the application's `Finished` beacon. The application judges its result only after the operator's `Committed` beacon. A vanished peer therefore never reads as success.
- **Private identities.** Backend process ids stay inside the actors and the parent test. The report carries the comparisons only.

### Results

| Case | Application first | Writer first |
| --- | --- | --- |
| Membership revocation | Command committed under its held fences while the writer waited on `genui.memberships`; 11 ms held, 55 ms transaction. Old epoch then Denied. | Command waited on the writer's member lock, the writer committed, command Denied; 28 ms. |
| Organization suspension | Committed while the writer waited on `genui.organizations`; 11 ms held, 51 ms. Old premise then Denied. | Waited on the writer's organization lock, then Denied; 28 ms. |
| Saved-work version change | Committed on version N while the writer waited on `genui.saved_work`; 12 ms held, 52 ms. Old pin then Stale naming N+1. | Waited on the writer's work lock, then Stale naming N+1; 30 ms. |

- Epochs and versions only moved forward. The member epoch went 1 → 2 → 3 and 3 → 4 → 5 across the two revocation cases (revoke, then restore, each plus one). The work version went 1 → 2 → 3 and was never set back. Suspension left the epoch where it was.
- After each restoration the application committed again on the advanced premise. For revocation the old epoch stayed Denied.
- Every case: the contended backend was one of the application's two data backends, each actor named the other's coordination backend, and the five backends were distinct.
- After every case and every fault run: no actor backend, no advisory lock and no lock waiter was left in the database.

Fault runs:

| Fault | What was done | Result |
| --- | --- | --- |
| Application lost | The application was told to stop under its held fence. The parent ended it (SIGKILL) once the operator's `Observed` beacon was held. | Operator: `beacon_lost`, mutation rolled back, cleanup proven. Database unchanged, no record written. |
| Operator lost | The operator was told to stop with its locks held. The parent ended it once its `Observed` beacon was held. | Application: `beacon_lost`, cleanup proven. Epoch and state unchanged. The application's command did commit its record (the lock was released by the dead writer and its authority was still current), and the actor still refused the case. |
| No peer | Each actor alone, 1.5 s arming deadline. | `timeout`. No transaction began. |
| Own key already owned | A foreign session held the actor's own `Armed` key. | `conflicting_owner`. |
| Peer key owned by another role | A foreign `postgres` session held the peer's `Armed` key. | `unexpected_owner`. |

### Decisions made while building (Victor delegated product and design calls)

1. **PostgreSQL 16.15, not 16.13.** The clause names 16.13, the engine when ADR-008 wrote it. The repository's fixture image and the beta database are 16.15 now. The campaign runs on the pinned fixture image.
2. **The application operation is the S05 record command** (`commit_record`), the same operation the APP-014 race campaign uses. It gives all three refusals the clause names: Denied on current state and Stale on a moved pin.
3. **The pause under the held fence is the test executable's `record_lock` checkpoint.** It sits after both fences. The hold is bounded at 2 s, below the 3 s transaction deadline.
4. **Writers are closed named cases in Rust**, not the Python operator commands. A writer must hold its locks across a beacon, which the one-shot commands cannot do. They use the real migration identity, TLS and lock order. They do not append the operator's audit event.
5. **One fresh pair of processes per case.** Each actor runs exactly one named case from a private, closed manifest.
6. **The campaign is in the tenant-foundation workflow.** It is a regression gate for the coordinator, not managed evidence.

### The preparation record's coordinator items, as far as local evidence goes

These belong to box 6. The local run answers two of them in part.

- **Cross-process timing under the transaction deadlines.** Locally the fence was held 11 to 12 ms and the whole transaction took 51 to 55 ms against the 3 s deadline. Writer first, the command waited 28 to 30 ms against the 1 s `lock_timeout`. Both actors share one host here. Timing between two ECS tasks and RDS is unmeasured.
- **Lock visibility under the approved RDS roles.** The coordinator needs only `pg_locks`, `pg_blocking_pids` and `pg_stat_activity.usename`. Locally `genui_migration` could not see another role's `wait_event` (the report records `wait_event_visible_to_the_observer: false` when the waiter is `genui_data`), and the coordinator does not depend on it. Whether the approved RDS roles see the same is unproven until the window.
- **The drift-trial target.** Not addressed. It is box 5's.

### Limits

- Local Docker PostgreSQL with synthetic passwords. This qualifies the coordinator and the code. It does not pass the managed race obligation.
- Both actors are processes of one test executable on one host. The managed run uses two tasks with separate identities.
- Peer loss is an injected stop plus SIGKILL, named as such.
- Organization suspension and both restorations are fixture SQL in the operator channel's order.
- No independent review has read this yet.
