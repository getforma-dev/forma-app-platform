# APP-015 design: durable jobs, leases and cancellation

Date: 2026-12-02. Owner: GenUI. Status: design for review. It authorizes no implementation, no migration and no release. Ticket: [APP-015](../../Tickets/0-backlog/APP-015.md). Source read at `main` `9e5ccd77`; PR #163 (migration 0026) read at `ce53e359` and still changing.

Controlling records: [ADR-009](../architecture/ADR-009-PHASE-2-DATA-PLANE.md) D9.4 with its [amendment ledger](../architecture/ADR-009-AMENDMENTS.md), [ADR-004](../architecture/ADR-004-TENANT-TRANSACTIONS.md) (pool and transaction bounds), [ADR-007](../architecture/ADR-007-PHASE-1-WRITE-AUTHORITY.md) (D7.8 audit chains, D7.9 lock classification, D7.12 catalog budget, D7.18 one task) and [ADR-021](../architecture/ADR-021-ORGANIZATION-ROLES.md) (roles). D9.4 was written on 2026-10-29, before folders, the composer, organization roles and the class beta existed. This design keeps D9.4's core and amends it where the code has moved. Each amendment is labelled J1–J12, listed in §2 and recorded in the ledger's 2026-12-02 section.

Victor delegated product and design calls to the coordinator (2026-11-28). The decisions here were made under that delegation. What stays his is in §12.

## 1. What exists today

| Fact | Where |
| --- | --- |
| No job table, queue or lease exists. No migration mentions jobs. | `app/migrations/0001`–`0025` |
| `genui_worker` is a login role with a pool, and holds only CONNECT, schema USAGE and `SELECT` on `organizations`. Storage refuses it at every member check. | `0001_role_foundation.sql:10`, `0002_tenant_foundation.sql:223-225`, `app/src/storage/authorization.rs:556`, `:582`, `:613` |
| The pools are two connections per role and eight in all; 5 s acquire, 3 s transaction, 2 s cleanup. | `app/src/storage/pool.rs:25-27`, `:198-199` |
| A CSV or XLSX is parsed inside the HTTP request. Two process-wide parser slots, a 10 s wait, then `parse_busy`; a 30 s parse deadline. Nothing survives a restart. | `app/src/boxes/inspect.rs:18`, `:26`, `:31-32`, `:149` |
| Each parser child has a 2.5 GiB resident-set kill line, so two parsers set the task's 6 GiB floor. | `app/src/imports/sandbox.rs:39`; POST-CLASS-FOLLOW-UPS A16 |
| Normalization to Parquet also runs in the request (60 s, 1.5 GiB), and the workspace role writes the revision. | `app/src/boxes/register.rs:27-28`, `:174`; `app/src/storage/boxes.rs:683` |
| The composer waits on the model inside the request for up to 120 s. Tailoring runs in an unsupervised `tokio::spawn`: no state, no cancel, lost on restart. | `app/src/composer/mod.rs:101`, `app/src/composer/routes.rs:237`, `:1289` |
| Model calls are capped in process memory: 1,000 a day for the app, 80 a day per member. A restart forgets the counts. | `app/src/composer/model.rs:86`, `:94` |
| Queries run in the request under an in-process admission: 2 per organization, 4 per task, 20 waiting, 1.8 s deadline. | `app/src/query/worker.rs:63-69` |
| The process has no shutdown handler. `axum::serve` runs until the task is killed. | `app/src/main.rs:424` |
| Authority is the member's organization role plus resource grants. `organization_permissions` was dropped in 0025. | `app/src/storage/authorization.rs:17-83`; `0025_organization_roles.sql:1-7` |
| Entitlement is judged by the database clock in the statement that reads it. | `app/src/storage/authorization.rs:719-720` |
| Audit has five chains per organization: workspace, control, data, admission, operator. | `0003_admission.sql:103`, `:109` |
| The contract already carries `job_state_v2` (states with `cancelled`, `cancel_requested`, `queue_position`, `expected_wait_seconds`) in edition `impl-2026-11-14.2`. | `contracts/schema.json`, `contracts/README.md:162` |
| The catalog snapshot is 602,085 bytes at v25 and 628,977 bytes at v26, against a guard of 629,145 (80 % of 786,432). | `app/runtime/runtime.py:55`, `app/src/storage/catalog.rs:18`; PR #163 description |
| 0026 adds `erase_member`. Its proof refuses the erasure if any foreign-key column to `memberships` outside a closed keep-set still names the member. | PR #163 `app/runtime/admission_operator.py:208-215`, `:1558-1563` |
| The live beta is one organization with 25 students, one task, stop-then-start deploys. | task brief; ADR-007 D7.18 |

Three consequences shape the design:

1. **The organization is not the unit of fairness on the live system.** With one organization of 25 people, a per-organization cap is the global cap. A per-member cap is the only one that separates people.
2. **D9.4's `import_source` permission cannot be built.** Its table is gone. Job authority must come from the role.
3. **The jobs migration cannot fit the catalog guard.** The bound must rise in the same migration.

## 2. Decisions

Each row is a decision, its reason and its cost. "J" rows amend ADR-009; the others confirm it.

| Id | Decision | Reason | Cost |
| --- | --- | --- | --- |
| K1 | Keep D9.4's shape: a scoped `genui.jobs` record with FORCE RLS, scheduling relations in `genui_private` reached only through `genui_jobs` definer functions, and short separate transactions fenced by `claim_sequence` (B2, B7). | Reviewed twice. No transaction spans a job's work, which ADR-004's 3 s bound requires. | A job costs at least four transactions (enqueue, claim, start, finish). |
| K2 | Keep `WorkerScope` with the one-retake fence rule and the one-transaction refused recheck (B9, ledger R-m3). | It is the reviewed answer to the sign-out race. | None new. |
| K3 | Keep the worker as the writer of a commit job's domain rows, inside the fenced finish transaction (B8). | A finished job must not depend on the member coming back to deliver it. | The worker role gains write grants per commit kind. Each consumer's migration adds them with a RESTRICTIVE policy bound to the job (§4.5). |
| J1 | **Authority is the role capability the kind names** (`Write` for imports, `Build` for composer kinds), read from the member's current role at enqueue, start and finish. Replaces `import_source`. | `organization_permissions` was dropped (0025). The role is the one capability ceiling (ADR-021). | A member lowered to viewer loses their queued and running jobs (`authority_revoked`). That is the intended reading of acceptance sentence 4. |
| J2 | **`kind` is an identifier grammar in the database and a closed registry in Rust.** Each kind names its class, capability, attempt limit, size limits and deadline. Replaces `CHECK (kind IN ('import','normalize'))`. | A new kind must not need a schema release, which is a 10–15 minute outage and one of Victor's approvals. | The database no longer refuses an unknown kind. The registry refuses it at enqueue, and a build claims only the kinds it knows. |
| J3 | **Slots are counted per class under a class row lock.** Two classes: `heavy` (a confined child with a large memory line) and `light` (network waits). Replaces the unique index on `state = 'running'`. | One global slot would park every import behind a 120 s model call. Two parsers already run at once in production (APP-215). The class row lock serializes claimers, so the 23505 race of R-m6 cannot occur, and the rule still holds with two tasks (APP-061). | Every claim takes one more row lock, for a few milliseconds. |
| J4 | **Caps are data** in `genui_private.job_classes`: running, per-organization running, per-organization queue, global queue and lease seconds. Seed: heavy 2 / 1 / 30 / 60 / 120 s; light 4 / 2 / 30 / 60 / 120 s. A member may hold 8 open jobs in a class. Replaces queue 5 and 20. | A queue of 5 refuses 20 of 25 students who upload in the same minute. Data caps give a release-free pause (`running_cap = 0`) and let APP-216 right-size the task without a migration. | Caps are not in the catalog, so the catalog proof does not pin them. A CHECK bounds each, and the operator command records its receipt. |
| J5 | **The per-organization running cap is work-conserving.** An organization may pass it while no other organization has an eligible queued job of that class. Organizations are served round-robin. | With one organization, a hard cap of 1 would idle a slot. Same rule as queries (B3). | An organization that fills both slots holds them until one job ends; a newly waiting organization gets the next free slot, not an immediate one. |
| J6 | **Seven functions**, adding `requeue_job` (retry with delay, and release at shutdown) and `job_queue_position`. Replaces "five functions". | Without `requeue_job`, every deploy leaves running jobs waiting out a 120 s lease and burns an attempt. Without `job_queue_position`, the poll must count other members' rows, which J8 forbids. | About 6 KB more catalog. |
| J7 | **A job may carry a result of at most 256 KiB** in `genui.jobs.result`, covered by `result_digest` and cleared 7 days after the job ends. Kinds are *proposal* kinds (the result is the output; the member accepts it through a normal request) or *commit* kinds (the finish transaction writes domain rows). Extends B8. | The first consumers produce proposals: an inspection the member must confirm (APP-018) and a composed definition the member must accept (APP-044). A proposal needs no worker grant on any domain table. | Row storage: 20 inspections a day at the 64 KiB kind cap for 25 members is 32 MiB a day at worst. The 7-day clearing bounds it at about 220 MiB; composer results add up to 256 KiB each within the 80-call allowance. |
| J8 | **Only the job's principal reads or cancels a job**, enforced by a RESTRICTIVE policy, not only in Rust. Narrows ledger R-m5, which also admitted `source_read` holders. | The payload and result can hold member text and sample rows. Other members see the domain row (the source, the draft), not the job. | A shared folder cannot show another member's job progress from the job route. Its own read must carry that state if it is wanted. |
| J9 | **The browser gets a `job.changed` hint on the existing event stream and polls every 5 s as the fallback.** Replaces the 500 ms poll. | A poll is a workspace transaction through two connections. 25 members polling twice a second is 50 transactions a second, the load shape that produced the refresh-herd 503s (POST-CLASS-FOLLOW-UPS A5). | The events hub gains a principal-addressed announcement (§6). |
| J10 | **Attempts are limited per kind** (default 3, composer kinds 2). Generalizes the fourth-claim rule. | A reclaimed composer job repeats its model call. Two attempts bound the repeat to one. | A composer job that crashes twice fails `worker_lost` and the member resubmits. |
| J11 | **The process handles SIGTERM**: stop claiming, stop handlers, requeue held claims without counting the attempt, then exit. | Deploys are the common crash. ECS gives 30 s between SIGTERM and SIGKILL. | A new shutdown path in `main.rs`. No infrastructure change. |
| J12 | **The migration replaces `erase_member` to delete the member's jobs, adds the sixth chain to the erase proof, and raises the catalog bound to 1,048,576** (guard 838,860). It does not create `entitlement_limits`, the permission subcommands or B22's CHECK, which the Phase 2 plan had bundled into it. | Job rows hold member content, so deletion on request must reach them; the foreign key makes the proof fail closed until it does. The bound is spent. The bundled items belong to APP-222 part B, the existing operator and APP-022. | The migration rewrites a 0026 function, so it must follow 0026's final text. |

Not decided here: who may see a failed job's parser refusal detail (APP-019), job retention past 90 days (APP-064), the operator's full jobs view (APP-066), rolling deployment (APP-061).

## 3. The job model

### 3.1 States

`queued`, `running`, `done`, `failed`, `cancelled`. The last three are terminal and never change. A row in `genui.jobs` is what the member sees. A row in `genui_private.job_queue` exists only while the job is `queued` or `running`, and is the scheduler's truth.

| Transition | Who commits it | Transaction | Audit event (chain) |
| --- | --- | --- | --- |
| none → `queued` | workspace role, the member's request | enqueue | `job.enqueued` (workspace) |
| `queued` → `cancelled` | workspace role, the member's cancel | cancel | `job.cancelled` (workspace) |
| `queued` → `running` | worker | start | none (the claim sequence is in the result event) |
| `queued` or `running` → `failed` | worker | start or finish | `job.failed` (worker) |
| `running` → `done` | worker | finish | `job.completed` (worker) |
| `running` → `cancelled` | worker, after a cancel request | finish | `job.cancel_requested` (workspace), then `job.cancelled` (worker) |

A claimed job reads `queued` until its start commits. A requeued job (retry or shutdown) keeps reading `running`: it is still in progress, and flipping it back would cost a scoped transaction during shutdown and show the member a state that moves backwards.

`failed` never carries `failure_code = 'cancelled'` (ledger E11). The platform's own codes are `worker_lost`, `authority_revoked`, `resource_limit`, `kind_unknown` and `deadline`. A handler's code passes through verbatim under the contract's identifier grammar.

### 3.2 Kinds and classes

The registry in `app/src/jobs/registry.rs` is the only place a kind is defined:

```rust
pub struct KindSpec {
    pub name: &'static str,          // "import.inspect"
    pub class: Class,                // Heavy | Light
    pub capability: Capability,      // storage::Capability the member's role must hold
    pub output: Output,              // Proposal | Commit
    pub max_attempts: u8,            // 1..=5
    pub payload_limit: usize,        // <= 16 KiB
    pub result_limit: usize,         // <= 256 KiB
    pub deadline: Duration,          // the handler's own bound
}
```

APP-015 ships the registry with one test-only kind. Consumers add theirs (§7). A kind's class decides which cap row it draws from; a heavy handler also takes the process's parser semaphore (`boxes/inspect.rs:32`), so the database cap bounds the deployment and the semaphore bounds the process while request-path parsing still exists.

### 3.3 The seven steps

Every step is its own transaction inside ADR-004's bounds. Nothing retries a mutation automatically.

| Step | Role, scope | What it does |
| --- | --- | --- |
| **Enqueue** | workspace, the member's `TrustedRequest` | Role capability check, `precheck`, member fence, entitlement. Insert `genui.jobs` (`queued`). `enqueue_job` locks the organization's cursor row for the class, applies the member, organization and global caps, inserts the queue row, clears up to 20 expired results of the organization, and returns `queued` with the position, or which cap refused. Audit `job.enqueued`. A refusal rolls the whole transaction back. A repeated `Idempotency-Key` with the same payload digest returns the existing job; with a different digest, 409. The consumer's own rows (an upload, a request for a draft) are written in the same transaction through `enqueue_in`, so a job never exists without the row that explains it, and the reverse. |
| **Claim** | worker, no scope | `claim_next_job(kinds, classes)`: lock the class rows; reclaim the oldest expired running row of those classes if one exists; otherwise, for a class with a free slot, take the oldest eligible queued row of the organization that is next in round-robin. `claim_sequence + 1`, `attempts + 1`, a lease of `lease_seconds`. A lock wait past `lock_timeout` (55P03) is "nothing claimed". |
| **Start** | worker, `WorkerScope` | `renew_job` with the claim's sequence (a stale claim rolls back). Recheck authority (§3.6). Copy `claim_sequence`, `attempts` and `running` into `genui.jobs`. If the claim carries a cancel request, or `attempts` exceeds the kind's limit, or the recheck is refused, or the kind is unknown: release the queue row and write `cancelled`, or `failed` with `worker_lost`, `authority_revoked` or `kind_unknown`, with one worker-chain event, in this one transaction. |
| **Heartbeat** | worker, no scope | One task for the process renews each held claim every `lease_seconds / 4`. `renew_job` returns `(renewed, cancel_requested)`. A refused renewal means the lease is lost: the handler is stopped and its result dropped. |
| **Finish** | worker, `WorkerScope` | Recheck authority. `release_job` with the claim's sequence: it locks the queue row, compares, deletes. If it released nothing, roll back: a newer claim owns the job and this result is refused. If it reports a cancel request, write `cancelled` and nothing else. Otherwise write the result or run the kind's `DomainCommit`, set `done` or `failed`, write one worker-chain event, commit. |
| **Requeue** | worker, no scope | `requeue_job(org, job, claim, delay_seconds, count_attempt)`: fenced by the claim's sequence; the queue row returns to `queued` with `available_at = clock + delay`. A handler asks for it on a transient failure (the attempt counts). Shutdown asks for it with delay 0 (the attempt does not count). |
| **Cancel** | workspace, the member's `TrustedRequest` | `request_job_cancel`: a queued, unclaimed row is deleted and the job becomes `cancelled` now. A claimed row gets `cancel_requested`. A terminal job is returned unchanged. |

Lock order, the same in every step: member fence (the membership row), `job_classes`, `job_queue` row, `job_cursor` row, `genui.jobs` row, `audit_heads` row. Enqueue takes the cursor before it inserts its queue row; a new row has no waiter, so the order holds.

### 3.4 Fencing and leases

- **The fencing token is `claim_sequence`**, a counter per job that only grows. `renew_job`, `release_job` and `requeue_job` compare it under the queue row's lock. Start is fenced by its `renew_job`; finish by its `release_job`.
- **Every committed effect of a job is in the transaction that consumes the claim.** If `release_job` releases nothing, the transaction rolls back and nothing of the stale result exists. The fence needs no clock.
- **Effects outside the database carry the claim in their name.** An object a job writes goes to `o/{org}/staging/j/{job}/{claim_sequence}/…`. Only the finish transaction makes it reachable, by the row that names it. A stale attempt's objects are never referenced and expire with the staging prefix (2 days, D9.3).
- **A model call cannot be fenced.** If a worker dies after the provider answered and before finish, the reclaim repeats the call. J10 bounds that to one repeat. The member's allowance is charged for each call sent, and is not refunded.
- **Lease timestamps are written and compared only by the database clock** (`clock_timestamp()`), as the entitlement check already does. The worker never compares its wall clock with a stored time.
- **The worker stops itself before the database would reclaim.** It records a monotonic instant just before it sends each renewal. When `lease_seconds − lease_seconds / 6` (100 s of 120 s) has passed since the last renewal that succeeded, it kills the handler and its child. The database set the expiry after that instant, so the worker's own stop comes first for any clock that runs at a sane rate.
- **Reclaim needs no operator.** The first claim after a lease expires reclaims that job before any queued job (ledger R-M1, kept). A reclaim does not take a new slot: the row already holds one.

### 3.5 Slots, caps and the busy answer

`claim_next_job`, with the class rows locked:

1. Reclaim: the running row of the requested classes with the oldest `lease_expires_at < clock_timestamp()`, `FOR UPDATE SKIP LOCKED`, whatever its kind. If found, return it with `reclaimed = true`.
2. For each requested class whose running count is below `running_cap`: among organizations that have a queued row of that class and of a requested kind with `available_at <= clock_timestamp()`, prefer those whose running count is below `organization_running_cap`, then the oldest `last_claimed_at` (never-claimed first). Take that organization's row with the smallest `(available_at, job_id)`, `FOR UPDATE SKIP LOCKED`.
3. Stamp the organization's cursor for the class. Return at most one row per call.

The runner passes only the classes in which it has a free local slot, and loops until a call returns nothing.

`enqueue_job`, with the organization's cursor row locked, refuses in this order:

| Cap | Count | Seed | Answer |
| --- | --- | --- | --- |
| Member | the member's jobs of the class in `queued` or `running` | 8 | 409 `busy` with `Retry-After` (D7.9's code; the contract's five `limit` names have no member entry, and adding one needs a contract edition) |
| Organization queue | the organization's `queued` rows of the class | 30 | 429 `limit_exceeded`, `limit: organization_queue` |
| Global queue | all `queued` rows of the class | 60 | 429 `limit_exceeded`, `limit: task_queue` |

The organization cap is exact. The global cap can be passed by one, because two organizations' enqueues do not share a lock and the workspace role has two connections (ADR-009:81, kept). `retry_after_seconds` is `queued rows ahead × the class's p50 run time ÷ running_cap`, held between 2 and 60. A refused enqueue writes nothing, so no job is lost: the member's request simply has no job yet and may be sent again with the same key.

`queue_position` is the job's 1-based place among its organization's queued rows of its class, ordered by `(available_at, job_id)`. `expected_wait_seconds` is `queue_position × p50 ÷ running_cap`. Both are estimates, travel together and only on a `queued` job (ledger R-m4, kept, with the division added because a class may run more than one job).

### 3.6 Authority: enqueue, claim and delivery

| Point | Check | Refused means |
| --- | --- | --- |
| **Enqueue** | A workspace session only. Role holds the kind's capability; organization active; membership active at the session's epoch under the fence; entitlement `active` and unexpired by the database clock, before and after the fence. | No job row, no queue row, no reservation. 404, 403 or 429 as for any member request. |
| **Claim → start** | `WorkerScope`: organization active; the job's principal has an active membership (current epoch read and fenced, one retake); the member's **current** role holds the kind's capability; entitlement active and unexpired; the kind's own resource recheck (for example, the file still exists and the member may still write to its folder). | `failed` / `authority_revoked`, queue row released, one `job.failed`, one transaction. |
| **Delivery, at commit** | The same `WorkerScope` checks at finish, before `release_job`. | The same. No result, no domain row. |
| **Delivery, at read** | `GET /v1/jobs/{job}` and `…/result` are ordinary member requests: session, `precheck`, entitlement, and the principal-only policy. The `job.changed` hint is sent only to the principal's own streams, which the hub closes when the member is no longer current (`app/src/events/mod.rs`). | The uniform 404. |

What follows:

- **Anonymous and pre-access requests create no job.** `enqueue_job` and `enqueue_in` take a `TrustedRequest` or a `Permit` built from one. A pre-access session and a guest of a shared app have neither. An agent token or a Slack link resolves to the member's `TrustedRequest` and acts as the member, under the same role and caps.
- **Sign-out does not stop a job.** The worker reads the member's current epoch; the enqueue epoch is stored for audit only (M2, kept).
- **An expired or revoked entitlement, a removed membership or a lowered role stops it** at the next of start and finish. A later `extend-entitlement` does not revive a failed job. The member submits again.
- **A stale lease gives no access.** A worker whose claim was reclaimed fails the fence in `release_job`, whatever the member's standing.
- **A refusal or a cancel releases the reservation.** The queue row is deleted in the same transaction that writes the terminal state, so the slot and the queue place are free at commit. The `genui.jobs` row, its audit events, any allowance already charged and any outcome already committed stay.

### 3.7 Cancellation

| When the cancel commits | What the member sees | What is kept |
| --- | --- | --- |
| Job `queued`, not claimed | `cancelled` at once | The job row; `job.enqueued` and `job.cancelled` on the workspace chain |
| Job claimed or `running`, before the handler's commit point | `cancel_requested: true`, then `cancelled` when the worker stops. The runner tells the handler in the same process at once; the heartbeat carries it within 30 s otherwise. The child is killed. | The job row; `job.cancel_requested` (workspace) and `job.cancelled` (worker). No result, no domain row. Model calls already sent stay charged. |
| Job `running`, after the commit point, before finish commits | `release_job` reports the request, and finish writes `cancelled` with no result and no domain row. Staged objects are left to expire. | As above. |
| After `done` or `failed` committed | The terminal state, unchanged. `cancel_requested_at` is stamped; nothing else changes. | Everything. The job reports completed, truthfully. |

The finish transaction is the one arbiter: a cancel that commits before it wins, and one that commits after it loses. The commit point (`JobControl::commit_point`) is where a handler declares its next step irreversible or expensive; after it the handler no longer checks for cancellation and goes straight to finish.

## 4. Migration spec

Numbered at landing (D7.12): 0027 if only 0026 precedes it, 0028 if APP-222 part B takes 0027. One file, additive except for the two replaced items named in 4.7. It moves every pin `scripts/check-schema-pins.py` lists and ships its `catalog-vN.json`.

### 4.1 `genui.jobs` (FORCE RLS, `tenant_scope`)

| Column | Type and rule |
| --- | --- |
| `organization_id`, `job_id` | `uuid NOT NULL`; primary key |
| `kind` | `text`, `^[a-z][a-z0-9_]{0,31}(\.[a-z][a-z0-9_]{0,31})?$` |
| `class` | `text`, `heavy` or `light` |
| `state` | `text`, one of the five |
| `principal_id` | `uuid NOT NULL`; `(organization_id, principal_id)` references `memberships` |
| `membership_epoch_at_enqueue` | `bigint NOT NULL`; audit only |
| `idempotency_key` | `text`, 32 lowercase hex (the shape of `storage/commands.rs:98`) |
| `payload_digest` | `genui.digest NOT NULL`: `digest("forma:job-payload:v1", canonical payload)` |
| `payload` | `jsonb NOT NULL`, at most 16,384 bytes as text |
| `claim_sequence` | `bigint NULL`; `attempts smallint NOT NULL DEFAULT 0` |
| `cancel_requested_at` | `timestamptz NULL` |
| `failure_code` | `text NULL`, the contract's identifier grammar; never `cancelled` |
| `result_digest` | `genui.digest NULL` |
| `result` | `bytea NULL`, at most 262,144 bytes; `result_expires_at timestamptz NULL` |
| `created_at`, `started_at`, `finished_at`, `updated_at` | `timestamptz` |

Checks: `failed` exactly when `failure_code` is set; `done` requires `result_digest`; `finished_at` is set exactly in a terminal state; `result` and `result_expires_at` are set or NULL together. `UNIQUE (organization_id, principal_id, idempotency_key)`.

Indexes: the primary key; the idempotency key; `(organization_id, principal_id, created_at DESC)` for a member's list and daily counts; partial `(organization_id, principal_id) WHERE state IN ('queued','running')` for the member cap; partial `(organization_id, result_expires_at) WHERE result IS NOT NULL` for clearing.

Policies beside `tenant_scope`, all RESTRICTIVE:

- `genui_workspace`, SELECT: `principal_id` is the transaction's principal (J8).
- `genui_workspace`, INSERT: `principal_id` is the transaction's principal, `state = 'queued'`, `claim_sequence IS NULL`, `result IS NULL`.
- `genui_worker`, SELECT and UPDATE: `job_id = current_setting('genui.job_id')`, which only `WorkerScope` sets. A worker transaction reaches the one job it claimed, as a database fact.

### 4.2 Scheduling relations in `genui_private` (owner `genui_owner`, no RLS, no principal, no payload)

`job_queue(organization_id, job_id, kind, class, state CHECK IN ('queued','running'), claim_sequence genui.safe_counter NULL, lease_expires_at NULL, available_at NOT NULL, attempts smallint, max_attempts smallint CHECK 1..5, cancel_requested boolean, enqueued_at)`; primary key `(organization_id, job_id)`, referencing `genui.jobs ON DELETE CASCADE`; `running` exactly when `lease_expires_at` is set. Indexes: partial `(class, organization_id, available_at, job_id) WHERE state = 'queued'`; partial `(class, lease_expires_at) WHERE state = 'running'`. No unique index on the running state (J3).

`job_cursor(organization_id, class, last_claimed_at NULL)`, primary key `(organization_id, class)`.

`job_classes(class PRIMARY KEY CHECK IN ('heavy','light'), running_cap smallint CHECK 0..8, organization_running_cap smallint CHECK 1..8, organization_queue_cap smallint CHECK 1..200, global_queue_cap smallint CHECK 1..400, member_open_cap smallint CHECK 1..32, lease_seconds smallint CHECK 2..600, last_claim_at NULL)`, seeded with J4's two rows. `last_claim_at` exists so `genui_jobs` can hold a column-level UPDATE grant, which `SELECT … FOR UPDATE` needs, without a grant on any cap.

These are the third, fourth and fifth relations outside RLS (B2 named two). None holds a principal, a payload or a name.

### 4.3 Role `genui_jobs` and its functions

`genui_jobs` is created as `genui_admit` was: NOLOGIN NOINHERIT, no attribute, no IAM or application-role membership, `GRANT genui_jobs TO genui_migration WITH INHERIT FALSE, SET TRUE`, temporary `CREATE ON SCHEMA genui_private` revoked at the end. `catalog-query.json` and `qualify_tenant_schema.py` normalize eight fixed roles (B11).

All seven functions are `SECURITY DEFINER`, `SET search_path = pg_catalog, pg_temp`, PUBLIC revoked. None sets scope or writes audit.

| Function | Runs | EXECUTE |
| --- | --- | --- |
| `enqueue_job(p_org uuid, p_job uuid, p_max_attempts smallint) RETURNS TABLE(outcome text, queue_position integer)`; outcomes `queued`, `full_member`, `full_organization`, `full_global`. Reads `kind`, `class` and `principal_id` from the scoped job row, so the caller cannot state them twice. | in the caller's scope; requires `genui.organization_id = p_org` | `genui_workspace` |
| `request_job_cancel(p_org uuid, p_job uuid) RETURNS text`: `cancelled`, `requested`, `terminal`, `absent` | in the caller's scope | `genui_workspace` |
| `job_queue_position(p_org uuid, p_job uuid) RETURNS integer`, STABLE; NULL when the job has no queued row | in the caller's scope | `genui_workspace` |
| `claim_next_job(p_kinds text[], p_classes text[]) RETURNS TABLE(organization_id uuid, job_id uuid, claim_sequence bigint, attempts smallint, max_attempts smallint, lease_seconds integer, cancel_requested boolean, reclaimed boolean)` | unscoped; touches only the three scheduling relations | `genui_worker` |
| `renew_job(p_org uuid, p_job uuid, p_claim bigint) RETURNS TABLE(renewed boolean, cancel_requested boolean)` | unscoped | `genui_worker` |
| `requeue_job(p_org uuid, p_job uuid, p_claim bigint, p_delay_seconds integer, p_count_attempt boolean) RETURNS boolean`; delay 0..3600 | unscoped | `genui_worker` |
| `release_job(p_org uuid, p_job uuid, p_claim bigint) RETURNS TABLE(released boolean, cancel_requested boolean)` | unscoped SQL, always called inside a `WorkerScope` transaction | `genui_worker` |

Review notes carried from the ledger: the reclaim's `SELECT … FOR UPDATE SKIP LOCKED` restates `lease_expires_at < clock_timestamp()`; a 55P03 in a claim is nothing claimed; a 55P03 inside the fence is not a refused recheck and falls back to lease reclaim.

### 4.4 Grants

| Role | Grants |
| --- | --- |
| `genui_jobs` | USAGE on `genui`, `genui_private`. `job_queue`: SELECT, INSERT, DELETE, UPDATE(`state`, `claim_sequence`, `lease_expires_at`, `available_at`, `attempts`, `cancel_requested`). `job_cursor`: SELECT, INSERT, UPDATE(`last_claimed_at`). `job_classes`: SELECT, UPDATE(`last_claim_at`). `genui.jobs`: SELECT(`organization_id`, `job_id`, `kind`, `class`, `state`, `principal_id`, `result_expires_at`), UPDATE(`state`, `cancel_requested_at`, `finished_at`, `updated_at`, `result`, `result_expires_at`). |
| `genui_workspace` | `genui.jobs`: SELECT, INSERT. No UPDATE: it changes a job only through `request_job_cancel`. EXECUTE on its three functions. |
| `genui_worker` | USAGE on `genui_private`. SELECT on `memberships`, `entitlements`, `genui.jobs` and its own `audit_heads` row. `genui.jobs`: UPDATE(`state`, `claim_sequence`, `attempts`, `failure_code`, `result_digest`, `result`, `result_expires_at`, `started_at`, `finished_at`, `updated_at`). INSERT on `audit_events`; UPDATE(`chain_sequence`, `head_hash`) on its own head. EXECUTE on its four functions and on `lock_member_authority`, issued under `SET LOCAL ROLE genui_lock` so the grantor is `genui_lock` (ledger R-m1). |
| `genui_control`, `genui_data` | Nothing. |

The schema campaign asserts these tuples with their grantors, and that no application role holds any privilege on the three scheduling relations.

### 4.5 What a consumer's migration adds for a commit kind

For each domain table a commit kind writes: INSERT for `genui_worker`, and a RESTRICTIVE `WITH CHECK` that binds the row to `current_setting('genui.job_id')` through a `job_id` column on the row. The worker can then insert only rows that name the job it is scoped to. APP-015 creates no such grant.

### 4.6 Audit

- The `writer_role` CHECK on `audit_heads` and `audit_events` gains `worker` (B12). The migration creates the `worker` genesis head for every organization under that organization's scope, with the genesis rule of `app/runtime/admission_operator.py:283-285`. Provisioning (`:802`, `:859`) creates six heads.
- `audit_events` gains `job_id uuid NULL`. It enters the canonical event bytes only when non-NULL (B21), so every existing hash verifies unchanged and the hand-built event text in the 0025 and 0026 definers stays correct.
- Kinds: workspace `job.enqueued`, `job.cancel_requested`, `job.cancelled`; worker `job.completed`, `job.failed`, `job.cancelled`. `outcome_digest` carries the payload digest on `job.enqueued` and the result digest on `job.completed`.
- A RESTRICTIVE insert policy binds `genui_worker` to `writer_role = 'worker'` and its three kinds, and its head update to its own row, as the other chains have.

### 4.7 The two replaced items

1. **`genui_private.erase_member`** (0026) is replaced with the same body plus `DELETE FROM genui.jobs WHERE organization_id = p_org AND principal_id = p_principal`; the queue rows cascade. The membership is already revoked when the function runs, so none of the member's jobs can start. `erase_proofs` then compares six chains. Until this lands, the foreign key from `genui.jobs` to `memberships` makes the proof refuse `erase_incomplete` for a member who has jobs, which is the safe failure.
2. **The catalog bound** moves from 786,432 to 1,048,576 in `catalog-query.json` (both the number and the SQL literal), `catalog.rs:18` and `runtime.py:55`, with the guard at 838,860. D7.12 moved it once before (0003). `purge-organization` (`admission_operator.py:1173`) deletes jobs before memberships.

### 4.8 Release

The migration is a schema release (`docs/pitch/BETA-PROMOTION.md`, "Schema releases"): snapshot, stop both services, run the migration task, activate. It is **not part of release H**, which carries 0026 and must execute by 2026-12-10T02:00Z. A migration file on `main` stops ordinary promotion until its release is reviewed (`AGENTS.md`, "Hashed folders"), so the migration slice merges only when a schema release is intended. The design changes nothing under `infra/`, which a schema release requires.

Rollback: before activation, abandon the release; the snapshot is the restore point. After activation, fix forward. The older build refuses the newer catalog. The new relations are unused by any existing route, so a forward fix can leave them in place and disable the runner (`running_cap = 0`).

## 5. Rust layout

```text
app/src/jobs/
  mod.rs        public types: JobState, JobView (job_state_v2), Limit, NewJob, EnqueueResult, CancelResult
  registry.rs   KindSpec, Class, Output; the closed list of kinds
  handler.rs    trait JobHandler, JobOutcome, DomainCommit handles
  control.rs    JobControl: cancel flag, commit_point(), deadline, the kill handle for a child
  runner.rs     claim loop, local slots per class, the heartbeat task, the local lease deadline, shutdown
  routes.rs     GET /v1/jobs/{job}, GET /v1/jobs/{job}/result, POST /v1/jobs/{job}/cancel
  metrics.rs    log lines, p50 run time per class
  tests.rs
app/src/storage/
  jobs.rs            the SQL of the seven steps; Workspace and Worker methods
  worker_scope.rs    WorkerScope: built only from a Claim, inside storage
  jobs_campaign.rs   #[ignore] tests on a disposable database
app/runtime/jobs_operator.py, test_jobs_operator.py   `jobs --stuck`, `jobs set-caps`
```

Interfaces a consumer depends on:

```rust
pub struct NewJob { pub kind: &'static KindSpec, pub idempotency_key: String, pub payload: serde_json::Value }
pub enum EnqueueResult { Queued(JobView), Replayed(JobView), Conflict, MemberBusy { retry_after_seconds: u32 },
                         Busy { limit: Limit, retry_after_seconds: u32 } }
impl Workspace {
    pub async fn enqueue_job(&self, request: &TrustedRequest, job: &NewJob) -> Result<EnqueueResult>;
    pub async fn read_job(&self, request: &TrustedRequest, job: &str) -> Result<JobView>;
    pub async fn read_job_result(&self, request: &TrustedRequest, job: &str) -> Result<Vec<u8>>;
    pub async fn cancel_job(&self, request: &TrustedRequest, job: &str) -> Result<CancelResult>;
}
// inside storage, for a consumer's own fenced transaction:
pub(super) async fn enqueue_in(permit: &Permit<'_, '_>, job: &NewJob) -> Result<EnqueueResult>;

#[async_trait]
pub trait JobHandler: Send + Sync {
    async fn run(&self, job: &WorkerJob, control: &JobControl) -> JobOutcome;
}
pub enum JobOutcome {
    Proposal { result: Vec<u8> },                 // canonical forma-json-v1, <= kind.result_limit
    Commit { result_digest: String, commit: DomainCommit },
    Failed { failure_code: String },
    Retry { after: Duration },
}
pub fn spawn(stores: Arc<Stores>, handlers: Handlers, shutdown: Shutdown) -> JoinHandle<()>;
```

`DomainCommit` is a closed enum owned by `storage`. APP-015 ships it empty; each commit kind adds a variant with its migration. `WorkerScope` is `pub(super)`: nothing outside `storage` can build one, and it is never a `TrustedRequest`.

Runner behavior:

- One claim loop. It is woken by an in-process notification when this process enqueues, requeues or frees a slot, and otherwise polls every 5 s. A 250 ms idle poll would be eight worker transactions a second for nothing.
- Local slots mirror the class caps it last read. It never claims a class it cannot run.
- One heartbeat task for all held claims, so the worker pool's two connections serve claim, start, finish and renewals in turn.
- On SIGTERM: stop claiming; cancel every handler and kill its child; `requeue_job(…, 0, false)` for each claim; exit within 20 s. `axum::serve` gets `with_graceful_shutdown` from the same signal.
- A finish whose outcome is unknown (connection lost at commit) is not sent again. The runner reads the job once to log which case it was. If the finish did not commit, the lease expires and the job runs again.

Module map: `jobs` is a layer-2 module that names `storage`, `auth`, `http` and `events`. Consumers (`boxes`, `composer`) name `jobs` and register their handlers; `product` and `main` compose them. `jobs` names no consumer, so it adds no cycle. The slice that adds the module updates `MODULE-MAP.md` from `scripts/dev/deps.py`.

## 6. HTTP surface and visibility

| Route | Answer |
| --- | --- |
| `GET /v1/jobs/{job}` | 200 `job_state_v2`, or the uniform 404 |
| `GET /v1/jobs/{job}/result` | 200 with the kind's result document while one is held; 404 otherwise (not the principal, not `done`, a commit kind, or cleared after 7 days) |
| `POST /v1/jobs/{job}/cancel` | same-origin and synchronizer token; 200 `job_state_v2`, or the uniform 404 |

No route lists another member's jobs, and none enqueues: enqueue belongs to the consumer's route (an upload, a compose request).

After each transition this process commits, the runner or the route announces `job.changed` on the hub with the organization, the principal and the job. The hub delivers `{"kind":"job.changed","job_id":"…","at":"…"}` only to streams of that principal in that organization, and the client then reads the job. A client with no stream, or one that reconnects, polls every 5 s while the job is not terminal and its card is visible. "Visible within 1 s" (D9.4) is met by the hint at p50; the poll is the floor.

The contract needs no change: `job_state_v2`, `limit_exceeded` and `busy` exist in edition `impl-2026-11-14.2`. No file is added under `contracts/`.

## 7. How the consumers use it

### APP-017 — import jobs

Kind `import.inspect`: heavy, `Write`, proposal, 3 attempts, 30 s deadline, result at most 64 KiB.

- **Enqueue.** The upload route keeps D9.9's order: authorize, store the original, verify digest and length, then one transaction that inserts the file row and calls `enqueue_in` with `{box_id, file_id, content_digest, byte_length, format, sheet?}`. The response carries the job state. A file is never stored without its job, or the reverse.
- **Run.** The handler takes a parser permit, streams the original to `sandbox::parse_with` (`imports/sandbox.rs:303`) under `supervise::run_confined`, and builds the inspection: header, inferred types, at most 20 sample rows, accepted and rejected counts, parser identity digests.
- **Finish.** `Proposal { result }`. A parser refusal is `Failed` with `inspect::refusal_code`'s value (`boxes/inspect.rs:127`); a resident-set kill is `resource_limit`.
- **Cancel or crash.** The runner kills the child. Inspection writes no domain row, so there is no partial revision to admit. A crashed parser fails that job only; the slot is free at the finish commit and the next claim proceeds.
- **Retired:** the request-path wait and `parse_busy` (`boxes/inspect.rs:31-41`). The process semaphore stays as the local guard.

### APP-018 — interpretation and normalization

- **Confirm.** The member's confirm request is an ordinary workspace command. It carries the mapping and the digest of the inspection it confirms, and enqueues `import.normalize` (heavy, `Write`, commit, 3 attempts, 120 s) with `{box_id, file_id, content_digest, sheet, mapping, mapping_digest, inspection_digest}`. No kind accepts a mapping from anything but that route, so a suggestion cannot confirm itself. A model-made suggestion, if one is built, is its own light proposal kind.
- **Run.** Re-parse, type the rows in Rust, run the normalize child (`boxes/register.rs:174`), write the Parquet object under the attempt's staging key, call `commit_point()`.
- **Finish.** `Commit { DomainCommit::Revision(..) }`: copy to the final key, then insert `sources`, `source_revisions` and the folder's registration row in the fenced transaction (object before row). APP-016 and APP-018 own that variant and the worker grants of §4.5.
- **Re-import** with a changed mapping is a new job and a new revision; nothing is rewritten.

### APP-044 — composer jobs

Kinds `compose.propose`, `compose.adapt`, `compose.tailor`: light, `Build`, proposal, 2 attempts, 120 s, result at most 256 KiB.

- **Enqueue.** The compose route enqueues with the member's words (bounded as today) and the identifiers of the context (app, work, folders). It returns the job state at once. The 120 s request (`composer/routes.rs:237`) and the unsupervised tailoring task (`:1289`) go away.
- **Run.** The handler builds the prompt and calls the model through the existing chokepoint. `model.rs` gains a `Caller` built from the job's principal beside `Caller::member` (`:345`), so the member allowance and the process cap apply unchanged. `commit_point()` precedes each call: a cancel before it sends nothing. Whole-output admission runs in the handler.
- **Finish.** `Proposal { result }`: the admitted candidate with its label (retrieval, adaptation or generation), or an abstention naming the missing capability. A partial stream never reaches the row: the result is written whole, once, in the fenced finish.
- **Accept** is a workspace command. It reads the result, admits it again (the rules may have changed) and creates a draft. It never publishes.
- **Provider failure.** `Retry { after: 15 s }` once, then `Failed { provider_unavailable }`. A reached allowance is `Failed { daily_limit }`.
- **Restart.** Queued and running composer jobs survive. A job that was mid-call repeats the call once at most (J10).

### Not jobs

- **Queries** (APP-024) stay in the request under `query::worker`'s admission. A 1.8 s read gains nothing from four transactions. APP-024 shares the 429 shape and limit names only.
- **Slack and MCP action flows** (`slack/flows.rs`) stay as they are. They are candidates once the composer kinds exist.

## 8. Crash, restart and clock

| Event | What happens | Bound |
| --- | --- | --- |
| The worker process is killed mid-job | The queue row stays `running`. The first claim after the lease expires reclaims it with `claim_sequence + 1`. In Fargate the child dies with the task. | Lease (120 s) plus one poll (5 s) |
| The old worker returns after a reclaim (a long pause, a partition) | Its renewal is refused and it stops. If it reaches finish, `release_job` releases nothing and the transaction rolls back. | Never committed |
| Deploy, stop-then-start | SIGTERM requeues held claims uncounted. The new task claims them on its first loop. | Seconds |
| The database is unreachable | Renewals fail; the handler is stopped at 100 s. After recovery the job is reclaimed. No job is lost: the rows are durable. | Outage plus lease |
| The connection drops at a finish commit | Outcome unknown. Not resent. If it committed, the job is terminal and nothing is reclaimed. If not, the job runs again. | One extra run |
| A job crashes its worker every time | Each claim counts. Past the kind's limit, start writes `failed` / `worker_lost`. | 3 claims (2 for composer kinds) |
| A build meets a kind it does not know (after a rollback) | It does not claim queued rows of that kind; they wait and show in `jobs --stuck` after 10 minutes. A reclaimed running row of that kind is failed `kind_unknown`, so it cannot hold a slot. | — |
| The database clock steps forward | Leases expire early; jobs are reclaimed while the first worker still runs. The fence refuses the loser. Work is repeated; state is not corrupted. | Duplicate work only |
| The database clock steps back | Reclaim and delayed retries are late by the step. | Liveness only |
| The app clock is wrong | No effect. The worker uses a monotonic timer for durations and never compares wall clocks. | — |
| Two tasks share the database (not today; APP-061) | Claims serialize on the class row. Caps hold across both. The in-process wake-up no longer reaches the other task, so it relies on the 5 s poll. | Stated limitation |
| Schema release while jobs are queued | Both services stop, rows persist, the new build claims them. | Outage length |

## 9. Observability and operations

Log lines follow the existing convention (`event = "model.call"`, `"parser.killed"` at `imports/sandbox.rs:112`). Fields are identifiers, counts and durations: organization, job, kind, class, claim sequence, attempts, `queue_ms`, `run_ms`, the failure code. No line carries a payload, a result, a name or a file name.

| Event | When |
| --- | --- |
| `job.enqueued`, `job.refused` (with the cap) | enqueue |
| `job.started`, `job.finished` (state, code, durations) | start, finish |
| `job.reclaimed`, `job.dead_lettered` | a claim with `reclaimed = true`; start past the limit |
| `job.fenced` | a renew, release or requeue refused for a stale sequence |
| `job.lease_lost` | the local lease deadline stopped a handler |
| `job.authority_revoked` | a refused recheck, with the step |
| `job.runner` | every 60 s: queued and running per class, the oldest queued age, reclaims since the last line |

`job.fenced`, `job.reclaimed` and `job.dead_lettered` are the lines to alarm on. They are the evidence that the fence and the lease did their work. No metric filter exists in `infra/` today and this design adds none.

Operator, in `app/runtime/jobs_operator.py` with entries in `app/operator/overrides.json`:

- `jobs --stuck` (read-only): running rows with an expired lease, and queued rows older than 10 minutes, by organization, kind and age (B15, kept).
- `jobs set-caps --class <heavy|light> [--running N] [--organization-running N] [--organization-queue N] [--global-queue N] [--member-open N]`: updates `job_classes` within its CHECKs and prints the before and after as its receipt. `--running 0` pauses a class without a release. Running it against beta is an operator action and needs Victor's approval like any other.

Readiness does not depend on the queue. A stuck queue must not take the site out of the load balancer.

## 10. Qualification

A new campaign row `jobs` in `scripts/dev/campaigns.tsv`, in the tenant-foundation workflow, running `storage/jobs_campaign.rs` against a disposable PostgreSQL 16.13. The campaign sets `lease_seconds = 2` in its own database so that lease expiry is real elapsed time, not a mocked clock. Evidence goes to `evidence/APP-015/qualification/`, with exact commands, pins and results.

Cases, by acceptance sentence:

1. **Atomic enqueue and claim, fence.** `enqueue_and_claim_with_finite_lease_and_claim_sequence`; `enqueue_rolls_back_with_its_domain_row`; `reclaimed_job_refuses_old_worker_result` (old worker's finish after a reclaim commits nothing: no result, no event, head unmoved); `expired_running_row_is_reclaimed_before_any_queued_row_across_two_organizations` (R-M1); `concurrent_claimers_never_exceed_the_class_cap`; `lock_timeout_in_claim_is_nothing_claimed`; `same_key_same_payload_replays_and_different_payload_conflicts`.
2. **Slots, caps, states, busy.** `organization_and_global_queue_caps_answer_429_naming_the_limit_and_lose_no_job`; `member_open_cap_answers_409_busy`; `one_organization_alone_uses_every_slot_and_a_second_takes_the_next_free_one`; `heavy_cap_does_not_block_light`; `running_cap_zero_pauses_the_class`; `states_are_readable_with_position_and_wait`; `claims_past_the_attempt_limit_fail_worker_lost`.
3. **Cancellation.** `cancel_queued_is_cancelled_at_once_and_frees_its_place`; `cancel_running_before_commit_point_stops_and_writes_no_result`; `cancel_after_commit_point_before_finish_writes_cancelled`; `cancel_after_done_reports_done_and_changes_no_history`; `no_job_is_ever_failed_with_code_cancelled`.
4. **Authority.** `anonymous_pre_access_and_guest_requests_create_no_job`; `expired_or_revoked_entitlement_denied_at_enqueue_start_and_finish_in_both_orders`; `removed_member_and_lowered_role_fail_authority_revoked`; `signout_keeps_the_job_running`; `fence_miss_with_active_membership_retakes_once`; `refused_recheck_fails_releases_and_writes_one_event_in_one_transaction`; `extended_entitlement_does_not_revive_a_failed_job`; `job_and_result_are_404_for_every_other_principal`; `refusal_and_cancel_release_the_queue_row_and_keep_audit`.

Schema cases in `qualify_tenant_schema.py`: RLS, FORCE and the three RESTRICTIVE policies on `genui.jobs`; the scheduling relations reachable only through `genui_jobs`; the grant tuples of §4.4 with grantors; six chains with their policies; existing chains verify unchanged; the migration is additive against the previous catalog except the two items of §4.7; `erase_member` removes a member's jobs and the proof passes.

Process drills, each a script kept in `evidence/APP-015/qualification/`:

- Kill the server with SIGKILL while a test handler holds a claim; start it again; the job is reclaimed and finishes once.
- Send SIGTERM in the same position; the job is requeued with its attempt uncounted and finishes on the next start.
- Stop PostgreSQL for longer than the lease while a job runs; start it; the handler was stopped locally, the job is reclaimed, and one result exists.
- Suspend the worker process (SIGSTOP) past the lease, let a second worker reclaim, then resume it: the first worker's finish is refused.

Break-and-restore, by the method of `evidence/APP-229/break-and-restore-2026-11-15.md` (edit one rule, show the guarding test fail, restore byte-identical, show it pass):

| Break | Guarding case |
| --- | --- |
| `release_job` stops comparing `claim_sequence` | `reclaimed_job_refuses_old_worker_result` |
| The reclaim drops `lease_expires_at < clock_timestamp()` | `expired_running_row_is_reclaimed_before_any_queued_row…` (a live job is stolen) |
| `claim_next_job` stops locking the class row | `concurrent_claimers_never_exceed_the_class_cap` |
| `enqueue_job` drops the organization queue count | `organization_and_global_queue_caps_answer_429…` |
| Start skips the entitlement recheck | `expired_or_revoked_entitlement_denied_at_enqueue_start_and_finish…` |
| Finish ignores `cancel_requested` from `release_job` | `cancel_after_commit_point_before_finish_writes_cancelled` |
| The workspace principal policy on `genui.jobs` is dropped | `job_and_result_are_404_for_every_other_principal` |
| An application role is granted SELECT on `job_queue` | the scheduling-relations reachability case |
| The idempotency UNIQUE is dropped | `same_key_same_payload_replays…` |
| `erase_member` loses its jobs DELETE | the erase case (`erase_incomplete`) |

Limits to record with the evidence: the campaign runs one process and one database; it does not measure the beta task's memory with two heavy jobs and four light ones, which the first consumer (APP-017) must measure on the task.

## 11. Build slices, in order

Each slice is one PR with its own review. Tier A applies to slices 1 and 2 (definers, grants, policies, authority). They stack on one branch until a schema release is intended (§4.8).

| # | Slice | Contents | Done when |
| --- | --- | --- | --- |
| 1 | Schema | The migration of §4, catalog and bound, the eight-role normalization, the schema cases, the SQL-level campaign cases (caps, claim, reclaim, fence, cancel), `erase_member` and purge. Rebased on 0026's merged text. | Schema qualifier and campaign pass; fresh and upgrade catalogs are byte-identical; independent SQL review and recheck. About 3 days. |
| 2 | Storage and runner | `storage/jobs.rs`, `worker_scope.rs`, the `Role::Worker` path in `authorization.rs`, `jobs/` without routes, SIGTERM handling, a test-only kind and handler. | Acceptance cases 1–4 pass through the Rust API; the four process drills pass; independent review and recheck. About 3 days. |
| 3 | Surface and operations | The three routes, the `job.changed` hint, the log lines, `jobs_operator.py`, `MODULE-MAP.md`. | Route tests, operator tests and `just check` pass; one review. About 2 days. |
| 4 | Evidence | Break-and-restore, the campaign row in CI, `evidence/APP-015/qualification/README.md`, the ticket's acceptance record. | The ten breaks are recorded; CI is green on the exact commit. About 1–2 days. |

Total: 9–10 focused days. The ticket is sized L (3–5 days) and says to split past five. It should be split at selection into the schema slice and the runtime slices; the coordinator assigns the new number.

Nothing ships to members until a consumer registers a kind: after slices 1–4 the runner is live and idle.

## 12. Risks and what stays open

| Risk | Effect | Mitigation |
| --- | --- | --- |
| PR #163 changes `erase_member` after slice 1 copies it | The replaced function drops a 0026 fix | Slice 1 starts after #163 merges; a schema case diffs the function body against 0026's plus the one DELETE |
| The migration lands on `main` before release H executes | H's packet no longer matches; promotion stops | Slices stack off `main` until H has executed (by 2026-12-10T02:00Z) |
| Catalog growth is larger than estimated | The generator refuses the candidate | The bound rises by a third; slice 1 records the measured size first |
| Six concurrent jobs plus heartbeats on a two-connection worker pool | Start and finish wait on acquire (5 s) | One heartbeat task, short transactions; slice 2 measures acquire waits at both caps full; lower `light.running_cap` if needed (data, no release) |
| The class row lock becomes a hot spot | Claims queue | Claims are a few a second at most on one task; the lock is held for one short transaction |
| Two heavy jobs and request-path parsing together exceed the task | Parser killed at its line | Heavy handlers share the existing two-permit semaphore until APP-017 removes the request path |
| A composer job repeats a model call after a crash | One extra call charged to the member | J10; logged as `job.reclaimed` with the kind |
| Results hold member text in the database | More to erase and to protect | Principal-only policy, deletion in `erase_member`, 7-day clearing, no payload or result in any log or audit event |
| The allowance counters are in process memory | A restart resets them; jobs do not change that | APP-222 part B makes allowances data; out of scope here |
| A proposal expires before the member accepts it | The member runs the job again | 7 days; the job state still shows `done` with its digest |
| Data caps are set wrongly by hand | A class paused or oversubscribed | CHECK bounds; `set-caps` prints before and after; `job.runner` shows the effective caps |

For Victor (his, not the coordinator's):

1. **The schema release for the jobs migration.** It is an outage of about 10–15 minutes and one approval, after release H. Nothing here asks for it yet.
2. **Any `set-caps` run against beta**, like every operator action there.

For the coordinator:

1. Split APP-015 at selection and assign the new ticket number (§11).
2. Confirm APP-222 part B's migration number before slice 1 is numbered.
3. APP-064 must clear job rows after 90 days; this design only clears results.

## 13. Acceptance mapping

| APP-015 sentence | Where it is met |
| --- | --- |
| 1. Atomic enqueue and claim, finite lease, claim sequence; an old worker's result after a reclaim is refused | §3.3, §3.4; campaign group 1; drills 1 and 4 |
| 2. Per-organization and global slots and queue caps, visible states, an actionable busy answer, no lost job | §3.5, §4.2, §6; campaign group 2 |
| 3. Cancel before irreversible work and after a recorded outcome; stopped versus completed reported truthfully; slots freed, history kept | §3.7; campaign group 3 |
| 4. Membership and entitlement rechecked at enqueue, claim and delivery; no job for anonymous or pre-access requests; a refusal releases its reservation and keeps charged and committed outcomes | §3.6; campaign group 4 |
