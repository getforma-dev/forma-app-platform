# APP-161: what runs while idle, and the sleep/wake decision

Date: 2026-12-03. Owner: GenUI. Status: decision for review. Victor asked the coordinator to make product and design calls and record them; this is one, and he can reverse it. It authorizes no implementation, no migration and no release. Ticket: [APP-161](../../Tickets/3-in-review/APP-161.md). Source read at `c201b242` (the tip of `integration/2026-12-03-b`, on `main` as `14a5cd03`). Measurement: [evidence/APP-161](../../evidence/APP-161/idle-wake-2026-12-03.md). Cost input: the 2026-11-15 audit ([APP-216](../../Tickets/0-backlog/APP-216.md), [follow-ups A15–A18](POST-CLASS-FOLLOW-UPS.md)).

## Short answer

- **A saved app is rows and files.** It has no process, no connection and no timer of its own. Nothing about one app runs while it is idle, so there is nothing of one app to put to sleep.
- **What does run with nobody signed in is the shared service's own loop**, mainly readiness every 15 seconds. That was measured: it is 5 to 7 times what the idle database otherwise does on the local fixture, and a third of its catalog comparisons are repeats.
- **The decision: keep the shared runtime, and keep expensive work in short-lived children and, later, durable jobs.** The unit that starts and stops is the job. No unit for each app, work or organization. No sleeping state, no wake button, no stored preview.
- **The wake rules still earn their keep in one place:** the first query after the service restarts, which fetches its data once more. That fetch gets one fetch for each revision, a fence, a bound and no work before authority ([APP-249](../../Tickets/0-backlog/APP-249.md)).
- **Money:** nothing measured here lowers the bill by itself. The task and the database are billed for their size, not their use. The bill comes down through the task's size ([APP-216](../../Tickets/0-backlog/APP-216.md) part 2) and through parking the whole environment (APP-216 part 3, [APP-232](APP-232-PRODUCTION-MOVE-DECISION.md)).

## 1. What runs while idle

Nothing in this table belongs to one app. Every row is the shared service, one of its short-lived children, or an open browser page.

| What | When it runs | What it does and holds | Source |
| --- | --- | --- | --- |
| Page modules and renderers | Once, at start | The FMIR modules are loaded once and bound to the shared member and guest renderers. One query engine and one Work service serve every app. | `app/src/main.rs:184`, `:300`–`:305` |
| Readiness loop | Every 15 s; within 1 s of a rewritten credential file; when `/health/ready` asks | Two checks side by side. The service's own: each of four role pools leases a connection and checks the session baseline, identity, the catalog comparison and the schema version. The helper: a new Python process that opens four more database connections, then lists S3 and encrypts and decrypts with KMS for each organization. A success counts for 45 s. | `app/src/readiness.rs:28`–`:37`, `:123`–`:157`, `:206`–`:217`, `:239`; `app/src/storage/pool.rs:977`–`:994`; `app/runtime/runtime.py:746`–`:767` |
| Catalog comparison | Every readiness run; every new connection; a reused connection once its last one is 30 s old | The database hashes its catalog document and the service compares 32 bytes (ADR-004 A5 and A6). | `pool.rs:33`, `:457`–`:475`, `:528`–`:539` |
| Role pools | Always open | Four roles, at most two TLS connections each. An idle service holds four (measured). A connection made under an older credential file is refused at reuse and replaced. | `pool.rs:512`–`:516`, `:943` |
| Credential supervisor | Every 240 s | `runtime.py serve` rewrites the credential file; readiness then rechecks at once. | `runtime.py:1101`; `readiness.rs:1`–`:13` |
| Session sweep | Every 60 s | Two workspace-role transactions end idle and expired sessions and revoke their provider tokens. | `main.rs:390`–`:403`; `app/src/auth/mod.rs:498`–`:520` |
| Refresh-token vault | Process memory | At most 10,000 sealed entries. A restart empties it and members sign in again (ADR-007 D7.11). | `app/src/auth/vault.rs:1`–`:10`, `:22` |
| Event hub | While a page holds a stream | One broadcast channel in the process. For each open stream: a heartbeat every 15 s, one read every 30 s that the member is still current, and an end after an hour. At most 4 for a member and 256 for the process. | `app/src/events/mod.rs:80`–`:92`, `:505`–`:516` |
| Rate limits, drafts | Process memory | Rate-limit windows, and MCP and Slack drafts that live 600 s. | `app/src/http/limits.rs:199`; `app/src/mcp/drafts.rs:22`; `app/src/slack/mod.rs:81` |
| Query engine | Only for a request | One confined child for each query: two running for an organization, four for the task, twenty waiting for an organization, 1.8 s to answer and a kill at 5 s. The child exits. What stays is the revision cache on the task's disk. | `app/src/query/worker.rs:63`–`:88`, `:151`, `:433`–`:492`, `:499`–`:515` |
| Parser hosts | Only for an import | One confined child for each import, watched every 100 ms while it runs, ended at 120 s. | `app/src/supervise.rs:21`; `app/src/imports/sandbox.rs:43` |
| Model calls | Only for a request | Budgets inside the request: 12 s to route, 32 s for an attempt, 120 s for the whole compose. | `app/src/composer/mod.rs:90`–`:101` |
| Slack flows | After a slash command | A spawned task that answers through the response URL. A restart loses it. | `app/src/slack/flows.rs:110`–`:121` |
| Guest page in a browser | While visible and online | An authority poll every 2 s and a refresh every 3 s. A hidden or offline page stops and masks its data. The authority route runs two short transactions inside 2 s and never starts a query. | `app/admin/src/shared/authority.ts:3`–`:6`, `:45`, `:76`; `app/admin/src/shared/document.ts:119`, `:191`; `app/src/sharing/live.rs:840`–`:862` |
| Member page in a browser | While open | The event stream, and one check every 30 s. | `app/admin/src/work/document.ts:253` |
| The task | Always, until the stop date | One task of 2 vCPU and 8 GiB, replaced stop-then-start. Its container health check starts a `python3` every 30 s. The balancer asks `/health/ready` every 30 s and needs two passes before it sends traffic. A one-time schedule sets the service to zero on the stop date: the whole environment, not an app. | `infra/src/stack.ts:336`, `:371`, `:412`–`:419`, `:427`, `:429`–`:447` |
| Invitation broker | Its own service | A separate 0.25 vCPU, 512 MiB task with no database role, declared at a count of zero in the stack. Its running count is an operator setting that this spike did not read. | `infra/src/shared-broker.ts:63`, `:81` |

Three things in that table are held in the one process and would be lost or split by a second task or a sleeping one: the vault, the event hub and the rate-limit windows. ADR-007 D7.18's single task is what makes them well defined, and [APP-061](../../Tickets/0-backlog/APP-061.md) owns changing that.

## 2. What was measured

One probe, `just campaign idle-wake`, run twice on the local Docker fixture. Method, both raw reports, the environment and every limit are in the [evidence](../../evidence/APP-161/idle-wake-2026-12-03.md). The ranges below are the two runs.

| Measured | Result |
| --- | --- |
| Open pools, nobody calling, 20 s | No catalog comparison, 330 bytes, 4 connections held |
| Readiness at its 15 s cadence: database CPU | 325 to 483 ms a tick; 1,854 to 2,715 s a day; 5 to 7 times the quiet window |
| … catalog comparisons on each tick | 4, 4, 8, 4, 8, 4, 8, 4 (both runs): every second tick compares each pool twice |
| … bytes a day | about 190 MB sent by the database, about 625 MB received |
| One readiness run, back to back (60 samples) | p50 193 ms, p95 201 to 207 ms, p99 302 to 314 ms |
| Suspend: close the stores | No database connection left within 3 ms |
| Wake: new stores and a first readiness (20 samples) | p50 489 to 496 ms, p95 502 to 574 ms, p99 543 to 740 ms; 450 to 482 ms of database CPU |
| 32 first callers, each waking for itself | 19 to 22 answered, 10 to 13 refused at the 5 s deadline; p50 3.8 to 4.1 s; 5.1 to 5.2 s of database CPU |
| 32 first callers sharing one wake | 32 answered in 504 to 647 ms; 0.47 to 0.62 s of database CPU |
| The readiness helper's start (interpreter and client libraries, no call) | 159 to 162 ms of CPU a start; 915 to 931 s a day at 5,760 starts |

p99 is the largest sample at these sizes (60 and 20 samples, nearest rank), so read it as the worst run seen, not as a tail estimate.

The two herd rows are an illustration of the rule, not of a path a request takes today. No request runs `Stores::readiness`: only the one background loop does, and `/health/ready` only wakes that loop (`app/src/readiness.rs:116`–`:158`, `:198`–`:228`). "Each waking for itself" is what 32 uncoordinated callers would do, and its refusals are the readiness call's own five-second deadline (`pool.rs:984`), not a bound a person meets.

**Measured on the beta, by the 2026-11-15 audit, not by this spike:** the idle task used 3.4% of its 2 vCPU and about 160 MB; readiness was about 9% of the database's CPU and 372 KB/s of traffic before the digest; the bill was about $208 a month, of which the main task is $69, two RDS instances $39, six public addresses $22, the balancer $17, KMS $17, the fAuth host $14, cross-zone traffic $9, Secrets Manager $8 and the WAF $7.

**Read from source constants, not measured:** a visible guest page makes 30 authority polls and 20 refreshes a minute; an open member stream costs the server two reads a minute; a hidden page makes none.

**Not measured, and so unproven:** any saving in dollars; what one helper run costs on the task with its connections and AWS calls ([APP-248](../../Tickets/0-backlog/APP-248.md) clause 1); how long a revision takes to fetch; how long a task takes to start. By its settings alone, a newly started task gets traffic only after two passing health checks 30 seconds apart.

The ticket also asks for four things the probe did not read, and they are unproven too:

- **Working set.** The probe read CPU, bytes and latency, never memory. The only figure is the audit's 160 MB for the idle task on the beta. [APP-069](../../Tickets/0-backlog/APP-069.md).
- **CPU under load.** Every CPU figure here is an idle one, or one readiness run or one wake. No query, import, render or model call ran. APP-069.
- **Revision-cache occupancy.** How much of the task's disk the cache holds was not read, and nothing bounds it today. [APP-249](../../Tickets/0-backlog/APP-249.md) clause 8.
- **Model, query and job activity.** Their volume is not measured here; the page and stream figures above are read from constants. APP-069, with [APP-067](../../Tickets/0-backlog/APP-067.md)'s telemetry.

## 3. The three options

| | A. Keep the shared runtime, clean up what it does while idle | B. Expensive work behind an execution pool | C. A unit that can be suspended, for each app, work or organization |
| --- | --- | --- | --- |
| What it is here | Today's service. | Already how queries and imports run: a confined child for each request, with a bound for each organization and the task. Durable jobs ([APP-015](APP-015-DURABLE-JOBS-DESIGN.md)) add leases and a queue. | A process or task of its own that holds its own pools and stops when unused. |
| What is idle | The readiness loop, the sweep and open pages. Measured above. | Nothing. A child exits when its request ends. The revision cache stays on disk. | Each awake unit runs its own readiness loop and holds 4 to 8 database connections: the measured idle cost once for each unit. |
| What a wake costs | No wake. | A child start, already inside the 1.8 s budget, and the first fetch of a revision after a restart. | At least the measured half second and 0.45 s of database CPU for the database-facing part, then a process or a task start on top. A task start is 30 seconds or more by the balancer's settings. |
| What it can save | Database CPU and helper starts while idle (measured). Dollars: unproven. | Nothing while idle; it is already empty. | Nothing that was measured. A saved app has no compute to release, and the fixed costs (database, balancer, addresses, keys: about two thirds of the bill) do not sleep with an app. |
| What it breaks | Nothing. | Nothing. | The authority route must answer inside 2 s for the five-second lease (ADR-014), so it cannot live in a unit that sleeps. Sign-in, the vault, the hub and the rate limits are in one process (ADR-006, ADR-007 D7.11 and D7.18). Take those out of the unit and what is left is the execution, which is option B. |
| Verdict | **Chosen.** | **Chosen, as it already is.** | **Rejected.** |

## 4. The decision

1. **The unit is the job.** A query child, a parser host, a model call, and a durable job's claim once APP-015 is built. An app, a saved work and an organization are not units that start or stop. Two works of one app, a shared source and several viewers need no rule about who is idle, because nothing of theirs is running between requests.
2. **Keep the shared runtime (A) and the execution pool as it is (B).** This is a measured no-change outcome for the architecture. Token custody, the single task and the five-second lease do not change, so ADR-006, ADR-007 and ADR-014 need no amendment.
3. **No sleeping state, no wake button, no stored preview.** An idle app is ready. The page tells the truth about the waits that do exist, with one set of states on the member page, the shared view and the canvas card ([APP-250](../../Tickets/0-backlog/APP-250.md)):

   | State | When | What the page shows |
   | --- | --- | --- |
   | Ready | Always, between requests | The app. |
   | Getting ready | A query or a first fetch has started | That work has started and for how long. No old number. |
   | Try again | A bounded refusal (429 with `Retry-After`) | When it will retry. No old number. |
   | Access is being checked | The lease is being renewed | Data masked, as ADR-014 says. |
   | Access ended | Refusal, expiry, removal | Ended access. Never shown as a wait. |
   | Offline | The browser is offline or the page was hidden | Data masked until access is confirmed again. |
   | The service is restarting | The service does not answer | That, and a bounded retry. This is an outage, named as one. When the same process answers again the page returns to ready by itself. After a real restart it does not: a member page goes to sign in again, and a guest page to whatever its authority check then says. |
| Sign in again | The service answers again and the member's session cannot be renewed. A restart empties the vault (ADR-007 D7.11), and a deployment "signs members out" (`infra/src/stack.ts:418`) | That the person must sign in again, and the way to do it. Data masked. Said only once the service has answered, never guessed during the outage, and never called a wait. |

4. **Targets, taken from the bounds that exist and the measurements.** The authority route answers inside 2 s and never starts work. A query answers inside 1.8 s or gives the try-again answer. A first fetch finishes inside 10 s, once for each revision. No page waits for a process to start. No instant wake is promised, because nothing wakes. A restart is an outage of 30 seconds or more and the page says so; after it a member signs in again, and the page says that too.
5. **Stable URLs.** `/w/{app}/{work}` and `/s/{share}` do not change and never name compute, as ADR-015 decision 9 says.
6. **Background work.** A page becoming hidden suspends nothing, because nothing is suspended. An import runs to its end or its 120 s bound. The session sweep and readiness always run. Slack commands are answered by the shared service; a flow in progress is lost by a restart today, and requeue at shutdown is APP-015's (J11). Commands keep their transaction, their audit row and their idempotency key exactly as now: no command waits for a wake.
7. **Limits.** The existing ones stand: two running queries for an organization, four for the task, twenty waiting, 256 event streams, the rate limits, and the AI allowance of [APP-222](../../Tickets/0-backlog/APP-222.md). The follow-ups add one fetch for each revision and a cache size, and they keep the bound on running fetch children that today's worker has. A fetch child counts as a running child of its organization and of the task, in the same two and four as the engine children; a caller waiting for a fetch counts in the queue of twenty and gets the 429 past it; a fetch that has not started does not outlive its callers. No separate fetch pool: the task's memory was sized for four children, and four more of 512 MiB each need APP-069's numbers first ([APP-249](../../Tickets/0-backlog/APP-249.md) item 3). The first draft of APP-249 took the fetch out of the slot and named no bound in its place; the review of this pull request caught that.
8. **Turning the environment off is parking, not sleep.** The stop date sets the one service to zero; parking and unparking are APP-216 part 3 and [APP-232](APP-232-PRODUCTION-MOVE-DECISION.md). Setting the service to zero is not a way to sleep one app.
9. **The way back.** Nothing here changes the running system, so there is nothing to roll back. Each follow-up is a small change that reverts by itself.
10. **When to decide again.** A second task ([APP-061](../../Tickets/0-backlog/APP-061.md)), which first needs a shared hub and vault. Load results ([APP-069](../../Tickets/0-backlog/APP-069.md)) showing that children on one task cannot hold the execution, which would move the pool to its own tasks with APP-015's leases, the job still the unit. Or a plan that sells compute of its own to one customer, which is a new decision.

## 5. Proposed contract and qualification cases

### 5.1 A cold start of work

"Wake" in the ticket's sense happens here only when work starts cold: a query child, and above all the first fetch of a revision after a restart. These rules apply to any such start. The last column is where each is proven today, or which ticket must prove it.

| Case | Rule | Proven today | Gap |
| --- | --- | --- | --- |
| No work before authority | A refused request starts no fetch and no child. | The authority route never dispatches a query (`sharing/live.rs:840`). A request whose time is gone is refused before any query child is launched (`worker.rs:517`–`:520`, logged as `query.refused_before_dispatch`); a fetch child may already have run for it (`worker.rs:514`–`:516`), and that check is a deadline, not authority. | Member, foreign and revoked-guest requests start no fetch: APP-249 clause 5. |
| Authority before and after a wait | Authority is read when the request arrives and again before the result is released. | `just campaign live-sharing`: "revocation between query authorization and release blocks results and links", "policy epoch changes deny both guest query and final document release". After the queue wait: [APP-024](../../Tickets/0-backlog/APP-024.md), in flight as PR #197. | After a fetch wait: APP-249 clause 6. |
| Revocation, expiry, a source or definition change during the start | The start ends in a refusal with no rows and no receipt. | `live-sharing`: "source deletion during query and configuration version change deny release", "account epoch and session expiry deny cached access", the organization-shutdown and expired-invitation cases. | During a fetch: APP-249 clause 6. |
| The five-second lease | Slow work never extends it; the mask comes first. | The lease is counted from the request's start, and a late or superseded answer cannot renew it (`shared/authority.ts:11`–`:27`). | With a wait state on screen: APP-250 clause 3. |
| One start for each unit | Callers for the same cold thing share one start. | Not proven: nothing joins two first fetches. Illustrated one layer down by the probe's herd of 32 uncoordinated callers (10 to 13 refused apart, none together), which no request does today. | APP-249 clause 1. For jobs, the claim in APP-015. |
| A late or stale finish | A result that arrives late, or for something no longer bound, is not used. | `query::tests::a_late_answer_is_a_deadline_failure_not_rows`; the file's digest is checked before every spawn (`worker.rs:433`–`:453`). For jobs, `claim_sequence` in the APP-015 design. | A fetch for a revision no longer bound: APP-249 clause 6. A fetch that finishes after its source was deleted or its organization erased leaves no file, and cached revisions are removed on deletion and erasure, which nothing does today: APP-249 clause 9. |
| A crash and a retry | A killed start leaves nothing that blocks or misleads the next. | `query::tests::stale_fetch_temporaries_are_removed`, `worker_is_killed_at_deadline_and_reports_failed_not_zero`. | No stuck in-flight entry: APP-249 clause 4. |
| Bounded overload | Past the bound the answer is a refusal with a retry time, never a wait without end. | `query::tests::admission_bounds_two_per_organization_four_per_task_then_429`. A first fetch runs inside that bound today: `query::tests::fetch_children_are_bounded_two_per_organization_four_per_task_then_429` (28 distinct uncached revisions from one organization: two fetch children at a time, six refused at once with no fetch; four for the task across three organizations). With the fetch moved outside the slot that test fails with 28 alive at once. | The same bound once a fetch outlives its request, and fetch waiters counted in the queue of twenty: APP-249 clause 2. The fetch's own deadline: APP-249 clause 3. |
| Other apps and sessions | One organization's cold start does not refuse or sign out another. | `query::tests::one_organizations_full_queue_never_refuses_another_organization`. While one organization fetches at its bound, another's cached query is answered (the fetch-bound test above). | With fetch waiters: APP-249 clause 7. With more uncached revisions from one organization than its bound, after the fetch has left the request: APP-249 clause 2. |
| Command idempotency | A retry after a wait commits once, with one audit row. | `just campaign command`, `just campaign race`. Unchanged: no command waits for a wake. | None. |
| Background work | Queued work is neither lost nor repeated by a restart. | Not proven today; imports and Slack flows die with the task. | APP-015 (J11 requeue, fencing). |
| Readiness stays fail-closed | An idle cleanup never reports ready for something unchecked. | `just campaign postgres`, the readiness tests, `just check http-smoke`. | APP-247 clauses 2 and 3; APP-248 clauses 2, 4 and 5. |

### 5.2 If a preview is ever stored

None is, and this decision adds none. If one is proposed later, these are its rules, and each is a qualification case for that ticket:

- **Ownership and fields.** A preview belongs to the organization and the work, holds layout and labels only, and no record, number or receipt.
- **Binding.** It is bound to the publication and presentation version it was made from. A change to either removes it.
- **Authority first.** It is shown only after the same authority check as the page, for a member and for a guest. A share locator alone shows nothing. A refused request reads no preview and starts no work.
- **Honest label.** It names the time it was made and says it is not current. It never says Live and never stands in for a governed result.
- **No shared or lasting copy.** No public cache and no persistent browser cache. The five-second lease masks it like any other visible data.
- **Retention.** It is deleted with the work, with the share for a guest, and by an erasure.

## 6. What this spike did not do

- It changed no running system. The beta, the owner instances and the dev profiles were not started, stopped or changed. No AWS call was made.
- The review of this pull request is its independent review. It was read on 2026-12-03 and returned one major finding, six minor ones and four notes; the fixes are in this record and the tickets. The major one (a bound on running fetch children, section 4 item 7) is owed a recheck before the ticket's review clauses are ticked.
- It proves no saving in dollars and no runtime sleep or wake. The follow-up tickets carry their own acceptance.
- It timed no fetch, no task start, no query child and no page. The helper's network work is unmeasured.
- Line references are at `c201b242`. PR #197 (APP-024) is changing `query/worker.rs`.

## 7. Follow-up tickets

| Ticket | What | Amendment needed | Limit it sets or keeps |
| --- | --- | --- | --- |
| [APP-247](../../Tickets/0-backlog/APP-247.md) | Readiness compares each pool once a tick. | ADR-004, one paragraph after A6. | The 30 s window stays. |
| [APP-248](../../Tickets/0-backlog/APP-248.md) | Measure the readiness helper on a task; stop its duplicate database check. | Where APP-233's readiness rule is written, if the helper's shape changes. | Readiness stays bound to the credential generation. |
| [APP-249](../../Tickets/0-backlog/APP-249.md) | The first query after a restart: one fetch for each revision, its own deadline, a retry answer, a bounded cache. | None. | 10 s for a fetch; a declared cache size; the engine's two and four, which a running fetch child counts in; the queue of twenty, which a fetch waiter counts in. |
| [APP-250](../../Tickets/0-backlog/APP-250.md) | One set of honest wait states for an app page. | None; ADR-014 and ADR-015 govern. | The five-second lease. |

Already owned elsewhere, and not repeated: the task's size and parking (APP-216 parts 2 and 3), what runs after the stop (APP-232), durable jobs (APP-015), authority after the queue wait (APP-024), a second task (APP-061), load and budgets (APP-069), telemetry (APP-067).
