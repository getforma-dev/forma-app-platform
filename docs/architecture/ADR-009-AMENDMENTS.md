# ADR-009 amendments kept outside the locked ADR file

Owner: GenUI. Status: accepted implementation direction for Phase 2 preparation. It authorizes no Phase 2 implementation and no runtime result. Each section is dated and append-only.

**Why this file exists.** `contracts/lock.py` hashes [ADR-009](ADR-009-PHASE-2-DATA-PLANE.md) and [ADR-002](ADR-002-CONTRACT-EDITION.md) whole into `contracts/implementation-lock.json` (edition `impl-2026-11-01.2`). ADR-002 forbids rewriting a published edition's lock in place. One byte added to either ADR therefore fails `lock.py check`, a required workflow, until a new contract edition opens. So amendments to ADR-009 live here.

From its date, a section here controls over the ADR-009 text it names. When the next contract edition opens, its owner copies each section into ADR-009 as a dated amendment, and the edition decisions (E5, E6, E7 and E11) and R-m4's poll-time `queue_position` wording into `contracts/README.md`. Whichever ticket opens that edition carries the copy, even if it is not APP-018. Re-locking without the copy loses nothing, because this record stays indexed and controls by its own rule. The copy keeps ADR-009 readable on its own. That edition then writes its own lock, and this file keeps a pointer to the copy.

Line numbers such as "ADR-009:82" refer to the locked file, SHA-256 `8a52d3cb7efa6e8451633de44634c3f3fcd3107044be4c6c94b8cf85c765172f`, unchanged since `29b6ff6`.

## 2026-11-12: re-review residuals and edition-two decisions (APP-088)

Victor selected APP-088 on 2026-11-12. The sources are the [re-review](../../evidence/APP-015/adr-009-review.md) (section "Re-review (2026-10-29)", which read ADR-009 at `2057fbc`) and items 5, 6, 7 and 11 of the [contract-edition review](../../evidence/APP-015/contract-edition/independent-review.md). [ADR-010](ADR-010-NOV-2-MVP-CUT.md) filed both as APP-088.

**What ADR-009 already holds.** Commit `3f5ec2a` (2026-10-29) applied the re-review's fixes in place, before ADR-010 filed APP-088. It replaced the claim cell, extended the grants, added B19–B23 and wrote a "Re-review dispositions" table (ADR-009:226–237). The replaced wording survives in `2057fbc` and in the re-review's quotations. This section checks each fix against the re-review and APP-088. It confirms what holds, and completes or supersedes what falls short, citing the line.

### R-M1: the running row is the only claim candidate (D9.4)

**Holds:** the `claim_next_job` cell (ADR-009:82). If a `running` row exists, it is the only candidate. If its lease is unexpired, the call returns nothing. If expired, the row is locked `FOR UPDATE SKIP LOCKED` and reclaimed. Only when no running row exists does the call pick the queued, available row of the organization with the oldest `last_claimed_at`.

**Added**, so that no reading leaves an expired row unreclaimed:
- The existence test reads the running row without `SKIP LOCKED`. A running row locked by a concurrent claimer still exists, so that call returns nothing. It never falls through to a queued row, which would collide on the unique running index.
- The running row is the candidate whatever its `kind`. `p_kinds` filters only the queued pick.
- A reclaim does what a first claim does: `claim_sequence` + 1, `attempts` + 1, a new 120 s lease, and a stamp on that organization's cursor. Step 3's fourth-claim dead letter (ADR-009:92) still applies.
- So the first claim after a lease expires reclaims the job. No operator is needed, and no queued row is set `running` while any running row exists.

**Superseded:** no current ADR-009 line. The wording R-M1 refuted was "picks … the eligible row (queued and available, or running with an expired lease) of the organization with the oldest `last_claimed_at`" (ADR-009:76 at `2057fbc`, quoted in the re-review). `3f5ec2a` replaced it, and this amendment confirms the replacement. On 2026-11-12 a search of `docs/`, the active ticket folders and the Phase 2 plan found no other `claim_next_job` text that leaves an expired running row unreclaimed.

**Test** (APP-015, plan Task A1): `expired_running_row_is_the_only_claim_candidate_across_two_organizations`. Organization B's job is `running` with an expired lease (the crash). Organization A has queued jobs and the older cursor. The first claim returns B's job with `claim_sequence` 2 and `attempts` 2. B's old worker's `release_job` with sequence 1 releases nothing. After B's job is released, the next claim returns A's oldest queued job.

### R-m1: `genui_jobs` grants and the fence grantor (D9.4, B10)

**Holds:** ADR-009:87 grants `genui_jobs` USAGE on schemas `genui` and `genui_private` and `SELECT(kind)` on `genui.jobs`. ADR-009:98 issues the EXECUTE on `lock_member_authority` to `genui_worker` as `genui_lock`.

**Added:**
- APP-015's migration issues that grant under `SET LOCAL ROLE genui_lock`. `genui_lock` has owned the function since 0002:280. Issued as `genui_owner`, the grant fails with `permission denied for function lock_member_authority`.
- B10's catalog assertion includes these tuples, grantor included. That assertion is the schema campaign's check that the grant set equals D7.3 plus D7.1 plus B10 (ADR-009:178):
  - `genui_jobs` USAGE on schema `genui` and on schema `genui_private`;
  - `genui_jobs` SELECT(`organization_id`, `job_id`, `state`, `kind`) and UPDATE(`state`, `cancel_requested_at`, `updated_at`) on `genui.jobs`;
  - `genui_jobs`' privileges on `job_queue` and `job_cursor`, exactly as ADR-009:87 lists them;
  - `genui_worker` EXECUTE on `genui_private.lock_member_authority(uuid, uuid, bigint)`, grantor `genui_lock`.
- A comparison of grantee and privilege that ignores the grantor does not meet this.

**Superseded:** nothing.

**Test** (plan Task A1): `genui_jobs_role_attributes_and_grants_match_d9_4` and `grant_set_equals_d7_3_plus_d7_1_plus_b10` assert the tuples above.

### R-m2: labels, marks and the fixture exemption

**Holds:** B19–B23 are in the Amendments table (ADR-009:28–32). APP-088 names three of them by the row they extend:
- **B21** (ADR-009:30) is B12's canonical-bytes rule. Read B12's New column (ADR-009:21) as including it.
- **B22** (ADR-009:31) is the 0002:85 CHECK. It has its own row, as B13 (ADR-009:22) has for 0002's permission CHECK.
- **B23** (ADR-009:32) extends B9. Read B9's Old column (ADR-009:18) as citing ADR-004:13 and ADR-004:20–21.

**Added: marks at the points of change.** ADR-009:7 promises that each label is marked where it changes the text. From this date these sentences carry these labels:

| Label | Point of change |
| --- | --- |
| B8 | D9.4 step 5, "write the revision (normalize only)" (ADR-009:94); D9.4 Grants, `genui_worker` INSERT on `source_revisions` (ADR-009:100) |
| B12 | D9.5's `creator_authority.revoked` (ADR-009:108) and `permission.granted` / `permission.revoked` (ADR-009:110); D9.8's `revision.quarantined` (ADR-009:132); D9.12's `source.deleted` (ADR-009:148); D9.13's `limits.set` (ADR-009:152); B18's `organization.objects_purged` (ADR-009:171) |
| B19 | D9.9, "The route's deadline is its own" (ADR-009:136) |
| B20 | D9.1, "ships as a separate executable, `parser-host`" (ADR-009:41) |
| B21 | D9.4 Audit, "canonical event bytes include a new column only when it is non-NULL" (ADR-009:102) |
| B22 | D9.6, "their CHECK broadens to `≥ 1`" (ADR-009:114) |
| B23 | D9.4 step 2, "Claim (worker, no scope)" (ADR-009:91); step 4's unscoped `renew_job` (ADR-009:93); Worker authority (ADR-009:98) |

**Superseded:** ADR-009:35's reason "design A6 retention (D9.15 implements it)".

**New:** D9.3's lifecycle rules (ADR-009:69) and B18's purge (ADR-009:171) implement design A6, not D9.15. The two fixture organizations are exempt from the 90-day expiry of current objects. They hold operator-seeded synthetic content that the demo needs and a rerun rebuilds. Their staging objects still expire after 2 days, and their `s/` noncurrent versions after 30 days (ADR-009:69). The re-review accepted this exemption as reasonable.

### R-m3: a refused recheck ends the job in one transaction (D9.4)

**Superseded:** ADR-009:98, "The epoch is read and the fence taken in one statement, so a sign-out between them cannot stop the job spuriously (R-m3)." One statement narrows the race but does not close it:
- `lock_member_authority` is a VOLATILE plpgsql definer. It returns nothing unless the installed `genui.membership_epoch` equals its argument (0002:247–249).
- It reads the membership `FOR SHARE` in its own statement (0002:252–254). Under READ COMMITTED that statement sees a sign-out that committed after the outer statement began.
- The epoch comparison then fails although the member is still active.

**New:**
- `WorkerScope` installs the organization, reads the job's principal and that member's current epoch under scope, installs them, and takes the fence.
- On a fence miss, it re-reads the membership under scope in the same transaction. If the membership is active, it installs the epoch just read and takes the fence once more. This is a read inside one transaction, not a mutation retry, so ADR-004's rule against automatic mutation retries is unchanged.
- A second miss, an inactive membership, or a failed `precheck` (organization, membership, entitlement, `import_source`) is a refused recheck. The fence's first attempt takes `FOR SHARE` on the membership row (0002:252–254) and holds it to the end of the transaction. No second epoch advance can therefore commit before the retake, so the retake succeeds while the membership is active. A lock timeout (55P03) inside the fence aborts the transaction; that is not a refused recheck, and the job falls back to lease reclaim. In short, the rule allows one retake, not a loop.
- A refused recheck at start (step 3, ADR-009:92) or at result (step 5, ADR-009:94) commits all of the following in that step's one transaction:
  - `release_job` with the claim's sequence, which deletes the queue row;
  - `genui.jobs.state = 'failed'` with `failure_code = 'authority_revoked'`;
  - no revision;
  - exactly one `job.failed` event on the `worker` chain.
- If `release_job` releases nothing (a newer claim owns the job), the transaction rolls back and writes nothing.
- A refused recheck never rolls back and leaves the row `running` until its lease expires. That path would end, after reclaims, as a misleading `worker_lost` dead letter.
- `authority_revoked` is the one code for every refused recheck. Edition two's open `failure_code` grammar already carries it (E11).

This completes ADR-009:98's failure sentence, which named the code and the event but not the single transaction.

**Tests** (plan Task A2): `signout_keeps_job_running_but_revoked_entitlement_fails_it_authority_revoked` (existing), `fence_miss_with_active_membership_retakes_once`, and `refused_recheck_fails_releases_and_writes_one_job_failed_in_one_transaction`.

### R-m4: `queue_position` is an organization-local estimate (D9.2, D9.4)

The re-review offered two fixes. This takes the first, which edition two's contract already states: `queue_position` is "the organization position `enqueue_job` returns, 1-based" (`contracts/README.md`, edition `impl-2026-10-29.2`).

- `queue_position` is the job's 1-based place among its organization's jobs that have not started.
- Within an organization, the claim takes the queued row with the smallest `(available_at, job_id)`. At enqueue `available_at` is the job's `created_at`, so the claim order and the position order agree.
- `enqueue_job` returns it with `queued`. It counts the organization's queued `job_queue` rows, this one included, under its cursor lock.
- Each poll of `GET /v1/jobs/{job}` recomputes it from `genui.jobs`: 1 + the organization's rows in state `queued` created earlier (ordered by `created_at`, then `job_id`). The workspace reads those rows under its RLS scope, so the poll needs no new definer function.
- `expected_wait_seconds` = `queue_position` × the in-process p50 job duration (D9.2, ADR-009:45), at enqueue and on every poll.
- Both are estimates. As edition two requires, they travel together and only on a `queued` job. They ignore other organizations' queued work, which round-robin interleaves. A poll may also count a claimed job whose start has not committed, so it can read one higher than `enqueue_job`'s count.

**Superseded:** ADR-009:104's "and the task-wide count ahead". No contract field carries it, and a poll could not recompute it. `genui_jobs` keeps five functions. ADR-009:77, the Consequences (ADR-009:178) and the campaign's reachability assertion are unchanged.

**Test** (plan Task A2): `states_queued_running_failed_done_cancelled_readable_with_position_and_wait` checks that the upload response and a later poll agree. It also checks that the position drops by one when an earlier job of the same organization starts or is cancelled.

### R-m5: who can read a job (D9.4)

**Superseded:** ADR-009:104's "or by a member holding `import_source` on the organization".

**New:**
- `GET /v1/jobs/{job}` returns the job to its `principal_id`, or to a member who holds `source_read` on the job's source. Creator authority counts, because D9.5 makes it equal to `source_read` on that source (ADR-009:108).
- The shared precheck and the member fence run first.
- Everyone else, inside or outside the organization, gets the uniform 404, the same as for an absent job.
- The job's source is the `sources` row its enqueue inserted (an import, D9.4 step 1) or the source its normalize payload names (APP-018).
- `import_source` lets a member upload. It does not disclose other members' jobs or their upload metadata.

**Cancel authority (decided 2026-11-12, under Victor's delegation of that day):** only the job's principal may cancel it. Anyone else, including a `source_read` holder who may read the job, gets the uniform 404 from `POST /v1/jobs/{job}/cancel`. Cancel authority is thus never broader than read authority, so the cancel route cannot reveal a job that R-m5 hides.

**Test** (plan Task A2): `job_read_is_uniform_404_for_other_principals_without_source_read`, renamed from `…_without_import_source`.

### R-m6: a failed claim, and one running job per deployment (D9.4)

**Holds:** ADR-009:82 classifies a concurrent claimer's unique violation (23505) on the running index, and a lock wait past `lock_timeout` (55P03), as nothing claimed. The claim transaction rolls back and the runner polls again. This applies to `claim_next_job` only. D7.9's mapping of 55P03 to 409 `busy`/`in_flight` is unchanged everywhere else.

**Superseded:** ADR-009:75's "which makes 'one job running per task' (B6) a database fact".

**New:** "which makes one job running per deployment (one task under D7.18) a database fact".
- The unique partial index spans the database. It equals one per task only while D7.18 runs exactly one task.
- B6 (ADR-009:15) and D9.2's "one job runs per task and therefore per organization" (ADR-009:45) hold only under D7.18.
- **APP-061** (PH05) revisits this before two tasks share the database. D7.18 assigns it rolling deployment with shared state. It either keeps one job per deployment or replaces the index with a per-task slot.

**Test** (plan Task A2): `concurrent_claimers_classify_unique_violation_and_lock_timeout_as_nothing_claimed` (existing).

### Edition-two decisions (D9.6; contract-edition review items 5, 6, 7 and 11)

Edition `impl-2026-10-29.2` kept these items as "documented here" in `contracts/README.md`. That README and the edition are locked. Each item now has a decision, and the next edition copies it into its README.

**E5, derivable identity lists (item 5): kept.**
- The publication and receipt `operators`/`renderers` lists stay. Every registered version is 1, so today the lists are derivable from the definition.
- They carry information from the first edition that raises one operator's or renderer's version. That edition adds a vector whose list differs from the registry edition and retains every version-1 vector.
- `window_minutes` stays a denominator of definition schema version 2 with no `ratio` version change, because no version-1 definition can carry it.
- Any later change to what an existing definition computes raises that operator's version.
- Owner: APP-022, the versioned operator registry (plan Task B3).

**E6, `limit_exceeded` and the 429 scope (item 6): kept as decided.**
- `limit_exceeded` is the code of every 429 that the D9.2 job queues, the D9.7 query queues and the D9.13 limits produce. It names `limit` (one of the five) and `retry_after_seconds`, and only such a 429 carries them.
- 429s from ADR-006's HTTP-layer rate limits stay outside this definition.
- `organization_queue` and `task_queue` stay shared by the job queue (5 per organization, 20 per task) and the query queue (12 and 20). The route tells which: a job-creating route reports the job queue, and a `/v1/work/…/queries/…` route the query queue. No route reports both.
- Emitters: APP-015 and APP-019 for job and import limits, APP-024 for query limits (plan Tasks A2, A7 and B5).

**E7, row framing, row grammar and unknown values (item 7): framing kept, grammar assigned.**
- The array framing stands. `rows_digest` is the digest of one forma-json-v1 array of typed rows in sorted order, and the edition-two vectors pin it.
- APP-018 defines the typed row grammar and the representation of an unknown value (plan Task A6). D9.3 makes an integer outside int64 unknown with its original text, and the plan treats a missing value the same way.
- Decided here: an unknown value is distinguishable from every typed value, carries the original cell text verbatim, and contains no float.
- The grammar changes what a digested row may contain, so it enters the contract in the next edition (ADR-002). APP-018 opens that edition before any revision with a `rows_digest` is stored on a managed database. It adds Python, JavaScript and Rust vectors that contain an unknown value, and retains the edition-two `rows_digest` vectors.
- APP-016 stores the revision and refuses a worker insert without `rows_digest` or `original_bytes` (plan Task A3). It does not interpret rows.

**E11, the `failure_code` vocabulary (item 11): open in edition two.**
- `failure_code` stays the identifier grammar, not an enumeration.
- The platform itself writes `worker_lost` (the fourth claim), `authority_revoked` (R-m3) and `resource_limit` (the RSS kill of D9.2). Parser refusal reasons, `fuel_exhausted` among them (B24), pass through verbatim.
- APP-017 lists in its evidence the refusal reasons `parser-host` can emit (plan Task A5). Closing the vocabulary is a later edition's decision, once that list is stable.
- `cancelled` is a state, never a `failure_code`. The runtime never writes `failed` with `failure_code = 'cancelled'`, and APP-015 asserts that. Edition two still accepts the pair, so the next edition adds a negative vector that refuses it.
- Item 11's other points stand as accepted. The old lock file's identity is recorded and not retained. ADR-009 is locked on purpose because it controls the edition, and that lock is why this file exists.

### Consumers

APP-015 implements R-M1 and R-m1–R-m6 in its migration (numbered when it lands; 0008 is now `0008_sharing.sql`) (plan Task A1) and its runtime (Task A2). APP-016 (Task A3) and APP-018 (Task A6) implement E7, APP-017 (Task A5) and APP-015 E11, APP-019 and APP-024 E6, and APP-022 E5. The Phase 2 plan's tasks name this section. The edition-two review's unrun limitation, the Docker-backed campaign that seeds through `tenant_seed.py`, is closed by the run in [evidence/APP-015/residuals-2026-11-12](../../evidence/APP-015/residuals-2026-11-12/README.md).

## 2026-11-12: this record is ADR-009's amendment ledger (decision)

The open question in APP-088 was whether ADR-009 itself must carry the 2026-11-12 amendments now, or whether this file may stand as its ledger until the next contract edition. Victor delegated product calls on 2026-11-12 ("Make your best judgement and answer for yourself based on the product and continue with tickets"). Claude (Opus 5.5) decided:

**This file is ADR-009's controlling amendment ledger.**
- Its sections control over the ADR-009 lines they name, from their dates.
- The next contract edition, which APP-018 opens under decision E7, copies them into ADR-009 and `contracts/README.md`.

**Why.**
- Changing ADR-009 changes its lock hash. ADR-002 forbids rewriting a published edition's lock, so an edit needs a new edition.
- A new edition should not be cut while APP-175's schema release waits for its approval.
- An append-only, dated ledger is already the only text that consumers follow:
  - the Phase 2 plan's Spec line and its 2026-11-12 change note (the plan is classified Historical, so the durable routes are the next two);
  - the APP-015, 016 and 018 logs;
  - this file's row in `docs/README.md`, which tells a reader of ADR-009 to read it with this record.

Copying the ledger into the edition loses nothing.

**Also superseded (2026-11-12, review m3):** ADR-009:233–235, the re-review table's R-m3, R-m4 and R-m5 rows. They state the replaced fixes. The R-m3, R-m4 and R-m5 sections above control; the review file's copy is `evidence/APP-015/adr-009-review.md:638–640`.

## 2026-12-02: durable jobs after roles, folders and the composer (APP-015 design)

Victor delegated product and design calls on 2026-11-28. Claude decided these while designing APP-015 at `main` `9e5ccd77`. They take effect when the design's pull request merges. The reasons, costs and full text are in the [APP-015 design](../planning/APP-015-DURABLE-JOBS-DESIGN.md), section 2; this section names what each one supersedes. D9.4's shape is kept: the scoped `genui.jobs` record, scheduling relations reached only through `genui_jobs`, short transactions fenced by `claim_sequence` (B2, B7), `WorkerScope` (B9, R-m3) and the worker as writer of a commit job's rows (B8).

| Id | New | Supersedes |
| --- | --- | --- |
| J1 | Job authority is the role capability its kind names, read from the member's current role at enqueue, start and finish (ADR-021). | `import_source` in B13 and D9.5 as the job permission; ADR-009:98 "only for `import_source`". Migration 0025 dropped `organization_permissions`. |
| J2 | `kind` is an identifier grammar in the database and a closed registry in Rust. | ADR-009:73 `kind CHECK IN ('import','normalize')`. |
| J3 | Slots are counted per class (`heavy`, `light`) under a class row lock. A reclaim still precedes any queued claim (R-M1 holds). | ADR-009:75 and the ledger's R-m6: the unique partial index on `state = 'running'`, and with it the 23505 classification. B6's one slot. |
| J4 | Caps are rows of `genui_private.job_classes`: heavy 2 running, 1 per organization, queue 100 per organization and 200 in all, 3 open jobs per member; light 4, 2, 100, 200 and 4 per member; member stride 120 s; lease 120 s. 25 members at the member cap do not fill the organization queue. | ADR-009:45 and :81 (queue 5 and 20); E6's numbers (its limit names stand). |
| J5 | The per-organization running cap is work-conserving, with round-robin across organizations. Inside an organization a claim takes the smallest `(order_at, job_id)`, where `order_at` is the enqueue time plus the member stride for each job the member already has open, so members are interleaved and `job_queue` holds no principal. | D9.2's "one job runs per task and therefore per organization". The 2026-11-12 follow-up "claim order within an organization: `(available_at, job_id)`". |
| J6 | Seven functions: `requeue_job` and `job_queue_position` join the five. `claim_next_job` takes kinds and classes. | ADR-009:77 "five"; R-m4's "keeps five functions" and its poll-time count from `genui.jobs`. |
| J7 | `genui.jobs.result` (at most 256 KiB, refused by the route after 7 days and cleared after that). The payload is replaced by `{}` when the job ends. A kind is a proposal kind or a commit kind. | Extends B8; ADR-009:73 has `result_digest` only. |
| J8 | Only the job's principal reads, cancels or asks the position of a job. Read is enforced by a RESTRICTIVE SELECT policy for `genui_workspace`. Cancel and position are enforced inside `request_job_cancel` and `job_queue_position`, which run as `genui_jobs` and compare the job's `principal_id` with `genui.principal_id` and `p_org` with `genui.organization_id`. | R-m5's `source_read` reader on the job route. Cancel authority is unchanged: the enqueuing principal. |
| J9 | A `job.changed` hint on the event stream. The fallback is one read of the member's own open jobs every 5 s per open tab, never one per job. | ADR-009:104's 500 ms poll. |
| J10 | Attempts are limited per kind: 3 by default, 2 for composer kinds. A job's first run interrupted by a clean shutdown is not counted. | ADR-009:92's fixed fourth claim. |
| J11 | The process handles SIGTERM inside 20 s: it requeues its claims first, apart from the HTTP drain (bounded at 5 s). The supervisor's wait for the binary rises from 5 s to 25 s (`app/runtime/runtime.py:1108`), inside ECS's 30 s. A shutdown requeue has a 30 s delay; the first per job gives the attempt back and each later one counts, so a job that stops the task dead-letters. | New; D7.18 had no shutdown path. |
| J12 | The jobs migration replaces `erase_member` (0026) to delete the member's jobs and raises the catalog bound to 1,048,576. The replaced function refuses `jobs_running` while a job of the member holds a live claim, and reports the deleted jobs so the object sweep reaches their keys. It does not create `entitlement_limits`, the permission subcommands or B22's CHECK. | D7.12's 786,432; the Phase 2 plan's Task A1 scope. D9.13's override table moves to APP-222 part B. |

The ledger's "Cancel authority", R-M1, R-m1 and R-m3 sections and E11 are unchanged. J5 replaces the claim order within an organization.

Revised 2026-12-02, before merge, after an independent review of the design's pull request (#172): the J4, J5, J7, J8, J9, J10, J11 and J12 rows above carry the review's fixes. Three more rules sit in the design and supersede nothing here: a finish that fails on a constraint writes `failed` / `commit_refused` in a new fenced transaction, and a panic `handler_panic` (design §3.3); a key outside staging is minted per claim and a refused finish deletes it (§3.4); revoking an agent token stops the jobs it enqueued, and a composer handler rereads the member's standing before each model call (§3.6).

## 2026-12-02: B25, the import bound the parser's fuel keeps (APP-087)

Victor delegated product and design calls on 2026-11-28. Claude decided this while closing APP-087's parser residuals; the measurement and the reasoning are in the [record](../../evidence/APP-017/parser-packaging/residuals-2026-12-02.md), section 1. It takes effect when APP-087's pull request merges. It is labelled B25 so that the next contract edition copies it into ADR-009's Amendments table as the row after B24, with a "Fixed by B25" line under the review dispositions.

| Id | Was | Now | Supersedes |
| --- | --- | --- | --- |
| B25 | B24's promised bounds: CSV ≤ min(100,000, ⌊80,000 / columns⌋) records (16,000 for five columns); XLSX ≤ 50,000 cells | Fuel stays 5 × 10⁹ and the guest is unchanged, so nothing is requalified. The promise is the largest round cell count at which a file whose cells average 128 characters still parses: CSV ≤ min(100,000, ⌊50,000 / columns⌋) records (10,000 for five columns) and XLSX ≤ 40,000 cells. A larger or more text-heavy file still ends `failed` with `fuel_exhausted`, never a partial result. | The bounds in B24's row (ADR-009:33) and in D9.2's B24 sentence (ADR-009:45); the "Parser packaging review M4 (fuel)" disposition (ADR-009:237) keeps its history, and its bounds are B25's from this date. |

**Why.** B24's figures were the largest sizes seen to parse once, with one-character cells. Measured 2026-12-02: about 60,500 fuel per one-character CSV cell plus about 230 per further character, and about 85,000 plus about 260 for XLSX. 16,000 five-column records end `fuel_exhausted` once cells average 16 characters, and 50,000 XLSX cells do at 64. A promise ordinary content breaks is not a promise.

**Test.** `imports::sandbox::tests::csv_record_bound_is_fuel_derived` holds the CSV side against the actual parser; APP-017 Task A5's record bound test is written against B25.

**Why here and not in ADR-009.** As this file's opening says, one byte added to ADR-009 fails `contracts/lock.py check` until a new contract edition opens, and APP-087 opens none.

## 2026-12-03: a plain count of a field counts its known values (D9.7; APP-021, review of PR #212)

Victor delegated product and design calls on 2026-11-28. Claude decided this while applying the independent review of [APP-021](../../Tickets/0-backlog/APP-021.md)'s pull request (#212), which found that the engine and ADR-009 disagreed. It takes effect when that pull request merges.

**Amended:** ADR-009:120, "A sum, count or ratio over a column holding any unknown value is refused with `unknown_value_in_aggregate`, never computed over the rest (m9)."

**The rule from this date.**
- A `sum` over a column holding any unknown value is refused with `unknown_value_in_aggregate`, with or without a ratio.
- A `ratio` is refused with the same code when any measure it reads, a `count` or a `sum`, is over a column holding an unknown value.
- A plain `count` of a field, one that no ratio reads, is the number of rows whose value is known. It is not refused. `min` and `max` of a field are over its known values, as before.

**Why.**
- A sum that leaves a value out shows a total that treats the missing value as zero. That is a hidden assumption, so it refuses.
- A count of a field says how many values are known. It assumes nothing about the missing ones.
- A ratio divides one measure by another. If one of them left rows out, the two would describe different sets of rows, so a ratio refuses.
- Refusing a plain count would turn working cards into refusals: the pitch library's `incident-timeline` `totals` view counts `minutes_to_resolve`, which is empty for an open incident, and so would any member's card that counts an optional field.

**Cost.**
- The same `count(field)` runs alone and refuses when a ratio reads it.
- A card that counts an optional field does not say how many rows had no value. A definition that means "rows" counts a field that is never empty.

**The other choice, not taken:** keep D9.7's sentence, refuse every count over an unknown value, and change `incident-timeline` to count a field that is never empty. It changes a published library definition and every member card that counts an optional field, for no gain in truth: the count shown today is already exact for what it counts.

**Tests** (`app/runtime/test_query_worker.py`): `test_a_sum_over_an_unknown_value_is_refused_with_or_without_a_ratio` (the sum refuses alone, per group and beside a `max`; `count`, `min` and `max` of the same column are `1`, `5`, `5`) and `test_ratio_over_an_unknown_value_is_refused_never_computed_over_the_rest` (a count that a ratio reads refuses). `app/runtime/query_engine.py`, deviation 8, "Unknown values", cites this section.
