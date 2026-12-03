# Incident runbook

What to do when the beta at `beta.getforma.dev` breaks, leaks or degrades. Written 2026-12-03 for [APP-071](../../Tickets/0-backlog/APP-071.md). This page puts the existing tools in one order and adds no command of its own. Every command it names lives in the [trial runbook](TRIAL-RUNBOOK.md), [promotion](../pitch/BETA-PROMOTION.md) or the [deploy runbook](../pitch/DEPLOY-RUNBOOK.md). Run each one from there, with that section's setup block (`$PY`, `out`, `$CLUSTER`, `$SERVICE`, `$LOG_GROUP`; `docs/operations/TRIAL-RUNBOOK.md:7-19`, `:662-668`).

Owners and addresses are in [OWNERSHIP-AND-ESCALATION.md](OWNERSHIP-AND-ESCALATION.md). Every mutation below is Victor's (`docs/operations/TRIAL-RUNBOOK.md:5`). An agent reads, prepares and drafts. It runs nothing here unless Victor has given his word for that step on that day.

## Severity

Decided 2026-12-03 by the coordinator and recorded in APP-071's Log.

| Level | What it is | Examples | First action | Who |
| --- | --- | --- | --- | --- |
| **S1: exposure** | Data reaches someone who should not see it, or authority outlives its revocation | One member sees another's entries. An export leaks. A session survives removal (`docs/operations/TRIAL-RUNBOOK.md:390`). A credential is exposed. A security-event mail Victor did not cause | **Deny-all now**, then investigate | Victor |
| **S2: outage** | Nobody can use the app, or nobody can sign in | `-app-unreachable`, `-no-running-task`, `-fauth-unreachable` outside a promotion. A migration failed with beta down | Find the cause from the alarm's row. Do not restart before reading the logs | Victor; FormaStack for fAuth |
| **S3: degraded** | It works, but worse | Model provider failing, AI allowance used up, slow median, one route answering 5xx, parser kills, a database resource alarm, a WAF block burst | The alarm's row | Victor |
| **S4: minor** | One member, cosmetic, or a wish | A bug report with steps | A ticket from the feedback pile | An agent files it |

## The first ten minutes

1. **Read the email.** The subject names the alarm. Find its row [below](#every-alert-what-it-means-who-acts).
2. **Is a promotion running?** `-unhealthy-targets`, `-no-running-task`, `-app-unreachable` and a brief `-load-balancer-5xx` fire **by design** during every promotion outage and at the scheduled stop (`docs/operations/TRIAL-RUNBOOK.md:372`). Check with `$PY -m ops.promotion.maintenance inspect --state-bucket "$PROMOTION_STATE_BUCKET" --state-prefix "$PROMOTION_STATE_PREFIX"`. An `active` phase of `executing`, or a run in GitHub's **Review deployments**, explains them. If no release is running, the alarm is real.
3. **Ask the service from outside.** Run `curl -sS -o /dev/null -w '%{http_code}\n' https://beta.getforma.dev/health/ready`, then the same for `/health/live` and `https://auth-staging.getforma.dev/health`. A `503` on ready means the service runs but is not ready. A `502`, a `504` or no answer means there is no healthy target (`docs/operations/TRIAL-RUNBOOK.md:995`).
4. **Set the severity.** For S1, go straight to [deny-all](#containment-tools). Do not wait to understand it first.
5. **Write down the time** and every command and answer in a private note. They go into the record [afterwards](#after-the-incident).

## Containment tools

| Tool | What it does | Undo | Where |
| --- | --- | --- | --- |
| **Deny-all** | Moves the service to the stack's own deny-all revision on the same image. Every sign-in fails and every protected route answers 404. Data is untouched. While it is on, every promotion and operator command refuses | The same call with the `TaskDefinition` output, then `/health/ready` should answer 200 | `docs/operations/TRIAL-RUNBOOK.md:376-384`; `docs/pitch/DEPLOY-RUNBOOK.md:290` |
| **Remove a member** | `/admin` **Remove** revokes the membership and the entitlement and advances the epoch, so the session ends at its next request | None for that sign-in identity (`already_member`) | `docs/operations/TRIAL-RUNBOOK.md:327-342` |
| **Revoke a code** | `admission revoke --code <code_id>` | Issue a new code | `docs/operations/TRIAL-RUNBOOK.md:313` |
| **End a share made "with everyone"** | The operator SQL of §10 step 2, with Victor's word | — | `docs/operations/TRIAL-RUNBOOK.md:334` |
| **Announced restart** | `admission restart --announced` forces a new deployment and re-proves the boundary. Every member is signed out. It also loads any newly written secret | — | `docs/operations/TRIAL-RUNBOOK.md:316-323`; `ops/promotion/admission.py:686-687` |
| **Stop promotions** | `gh variable set PROMOTION_ENABLED --body false`. A merge to `main` then promotes nothing | Set it back to `true` just before the merge that should promote | `docs/operations/TRIAL-RUNBOOK.md:396`; `.github/workflows/beta-promote.yml:24` |
| **The WAF limits** | Blocks an address past 2000 requests, or past 30 on the model routes, in five minutes | Parameters `FloodLimit` and `ModelRouteLimit` | `docs/operations/TRIAL-RUNBOOK.md:923` |
| **Rate of AI use** | The daily caps (1,000 calls a process, 80 a member) pause building and Ask until 00:00 UTC | Only a release raises a cap | `app/src/composer/model.rs:86-96` |

There is no "stop the service" switch apart from the scheduled stop. Deny-all is the fast way to contain a problem. Rolling back a release means fixing forward (`docs/operations/TRIAL-RUNBOOK.md:386`, `docs/pitch/DEPLOY-RUNBOOK.md:277-281`).

## Every alert, what it means, who acts

Every alert below mails Victor, the owner, who acts on it unless the row names someone else. The CloudWatch alarm names are exact, and `ops/promotion/test_operations_runbooks.py` fails if a template gains an alarm that this table does not list.

### Inside AWS: stack `forma-beta-trial-alarms` (`ops/monitoring/alarms.json`; thresholds at `docs/operations/TRIAL-RUNBOOK.md:731`)

| Alarm | Means | First check | Sev. |
| --- | --- | --- | --- |
| `forma-beta-trial-alarms-load-balancer-5xx` | The balancer answered 5xx itself: no healthy target, or a refused connection | Is a promotion running? Then the Health row of the dashboard and the ECS service events | S2 |
| `forma-beta-trial-alarms-target-5xx` | The service answered 5xx | The service log for `http.server_error` (the `-server-errors` row) | S3 |
| `forma-beta-trial-alarms-unhealthy-targets` | The balancer sees no healthy target (missing data counts as breaching) | Is a promotion or the stop under way? If not, the ECS service events and the service log | S2 |
| `forma-beta-trial-alarms-no-running-task` | No task is running | The same. Outside a release or the stop, this is an outage | S2 |
| `forma-beta-trial-alarms-database-free-storage` | Less than 2 GiB free of 20 GiB. A full volume stops writes | Plan storage: a reviewed infrastructure change, not a hand edit | S3 |
| `forma-beta-trial-alarms-load-balancer-4xx` | More than 100 of the balancer's own 4xx in 5 min. Browsers never cause these | The WAF's blocked count and the Traffic row | S3 |
| `forma-beta-trial-alarms-target-4xx` | More than 600 4xx from the service in 5 min: stuffing, scraping or many revoked pages | It may fire once in the minute after an announced restart. Otherwise the Traffic row and the WAF | S3 |
| `forma-beta-trial-alarms-service-cpu` | Service CPU above 80% for 10 min | The Saturation row, then `-slow-median` | S3 |
| `forma-beta-trial-alarms-service-memory` | Service memory above 85% for 10 min | The same, and `-parser-kills` | S3 |
| `forma-beta-trial-alarms-database-cpu` | Database CPU above 80% for 10 min | The Saturation row; a flood | S3 |
| `forma-beta-trial-alarms-database-connections` | More than 12 connections for 10 min. The service holds 8 | A stuck operator or migration task (`aws ecs list-tasks`) | S3 |
| `forma-beta-trial-alarms-database-freeable-memory` | Under 256 MiB freeable for 10 min | The Saturation row | S3 |
| `forma-beta-trial-alarms-email-bounce-rate` | SES bounce rate at 5%. SES reviews the account at 5% and pauses sending at 10%, and then no member gets a verification mail | Which addresses bounced (SES console). Stop issuing codes until it is clear | S3 |
| `forma-beta-trial-alarms-email-complaint-rate` | SES complaint rate at 0.1% | The same | S3 |
| `forma-beta-trial-alarms-fauth-status-check` | The fAuth host failed an EC2 status check, or sent no data. Sign-in is down | `https://auth-staging.getforma.dev/` answering means a stale `FauthInstanceId`: run 11.1 step 2a. Otherwise escalate to **FormaStack** (`docs/operations/TRIAL-RUNBOOK.md:733`) | S2 |
| `forma-beta-trial-alarms-fauth-cpu` | fAuth host CPU above 80% for 10 min | Escalate to **FormaStack** with the time | S3 |

### Outside in: stack `forma-beta-observability` (`ops/monitoring/observability.json`; meanings at `docs/operations/TRIAL-RUNBOOK.md:993-1011`)

| Alarm | Means | First check | Sev. |
| --- | --- | --- | --- |
| `forma-beta-observability-app-unreachable` | Route 53 got no healthy answer from `/health/live` for 3 minutes | Step 3 above. `curl` answering 200 while the alarm holds: `aws route53 get-health-check-status` | S2 |
| `forma-beta-observability-fauth-unreachable` | The same for fAuth's `/health`. Nobody can sign in | `-fauth-status-check`. Escalate to **FormaStack** | S2 |
| `forma-beta-observability-error-rate` | More than 2% of requests answered 5xx in 2 of 3 periods | The dashboard's Errors row tells target 5xx from balancer 5xx | S2 |
| `forma-beta-observability-slow-median` | Median response above 2 s for 15 min | The Saturation row, the Traffic row, the WAF | S3 |
| `forma-beta-observability-ai-usage-80` | Today's AI allowance reached 80% (organization or member) | `/admin`. Decide a cap change before the day runs out (a release) | S3 |
| `forma-beta-observability-ai-usage-100` | The allowance is used up. Building and Ask answer `429 daily_limit` until 00:00 UTC | `/admin`. A loop? `model.call` lines carry `source` | S3 |
| `forma-beta-observability-model-failures` | More than 5 failed model attempts in 5 min | The `model.call_failed` lines. A 429 is the rate limit or the spend limit. A 5xx or a timeout is the provider's outage, and waiting is the fix. A 401 is a [key problem](KEYS-MIGRATIONS-ASSETS.md#rotating-a-credential) | S3 |
| `forma-beta-observability-server-errors` | The service answered more than 5 requests with 5xx in 2 of 3 periods | The `http.server_error` lines. `route` names the page, and the lines just before it say why | S3 |
| `forma-beta-observability-parser-kills` | More than 3 import parsers killed in 5 min | `reason`: `deadline` after a release points at the release; `rss` or `output` in a burst points at one member's files | S3 |

### The web ACL: stack `forma-beta-waf` (`ops/monitoring/waf.json`; `docs/operations/TRIAL-RUNBOOK.md:923`)

| Alarm | Means | First check | Sev. |
| --- | --- | --- | --- |
| `forma-beta-waf-flood-blocked` | An address passed 2000 requests in 5 minutes and was answered 429 | Sampled requests in the web ACL. A class behind one NAT address can reach this: raise `FloodLimit` with Victor's word | S3 |
| `forma-beta-waf-model-routes-blocked` | An address passed 30 model-route requests in 5 minutes | Sampled requests. One member or agent looping? | S3 |

### Not CloudWatch alarms

| Signal | Means | First check | Sev. |
| --- | --- | --- | --- |
| Security-event email (`ops/monitoring/security-events.json`, 11 rules) | Root sign-in or a root mutation, a failed or MFA-less console sign-in, IAM or CloudTrail changes, a security-group opening, KMS key disable or deletion, S3 public-access changes, RDS delete or public, an Access Analyzer finding (`docs/operations/TRIAL-RUNBOOK.md:922`) | Did Victor or a reviewed release cause it? A release's change set mails one notice per changed resource. **If not: S1** | S1 or none |
| Budget email (`forma-beta-trial-alarms-monthly-cost`) | 80% or 100% of the month's $248 actual, or 100% forecast | [LIMITS-AND-BUDGET](LIMITS-AND-BUDGET.md#budget-policy). The budget is a notice, not a stop | S3 |
| Cost-anomaly email (`forma-beta-cost-anomaly`) | Today's spend is unusual by at least $5 | Cost Explorer for the service named in the email (`docs/operations/TRIAL-RUNBOOK.md:1080`) | S3 |
| The scheduled stop | The expiry schedule scales both services to zero, and only the next successful release restarts them | Expected. Read the stop with `aws scheduler get-schedule` (`docs/operations/RELEASE-H-CHECKLIST.md:31`) | — |
| A member's report | feedback@ or privacy@ | The three piles (`docs/operations/TRIAL-RUNBOOK.md:390`) | S1–S4 |

## Degraded conditions

- **The model provider fails or rate-limits.** Members see a coded error, never a stack trace. Check Anthropic's status page and the console's spend limit ($1,000 a month, `docs/operations/TRIAL-RUNBOOK.md:739`). Nothing needs a restart. There is no second provider ([LIMITS-AND-BUDGET](LIMITS-AND-BUDGET.md#known-limitations)).
- **The model key is refused** (every attempt fails with a 401 or 403 in `model.call_failed`): rotate it ([KEYS-MIGRATIONS-ASSETS](KEYS-MIGRATIONS-ASSETS.md#rotating-a-credential)). An exposed key is **S1**: revoke it in the Anthropic console first, then put the new one. Building and Ask stay down in between, and the rest of the app keeps working.
- **fAuth is down.** New sign-ins fail. Sessions last at most 12 hours (`app/src/storage/sessions.rs:51`), so a long outage signs everyone out over the day. FormaStack owns the fix. Tell members in plain words.
- **SES is paused or under review.** No verification mail goes out. Stop issuing codes. Look first for wrong addresses in the last wave file.
- **The database is short of storage, connections or memory.** No hand edit is allowed. Growing storage is a reviewed infrastructure change (`docs/pitch/BETA-PROMOTION.md:17`). If connections are stuck, stop the stray operator task by its ARN, with Victor's word.
- **A held promotion lock, or a promotion that stopped halfway.** Follow `docs/pitch/BETA-PROMOTION.md:145-157` and the failure table at `docs/operations/RELEASE-H-CHECKLIST.md:467-482`. Never delete the lock and never rerun a step blindly.
- **A release broke the app.** Deny-all if it exposes anything. Then fix forward through a new reviewed merge (`docs/operations/TRIAL-RUNBOOK.md:386`). The previous task definition is INACTIVE and is not a rollback (`docs/pitch/DEPLOY-RUNBOOK.md:277-279`).
- **A migration failed during a release.** Beta stays down with the lock held. Read the exit code and follow `docs/pitch/BETA-PROMOTION.md:62-125` (`restore-after-failed-migration` only for exit 1 or a migration that never started).
- **Data loss.** The pre-release snapshot and the 7-day automated backups hold the data. Restoring the live database is its own reviewed operation, with Victor's word for each step (`docs/pitch/DEPLOY-RUNBOOK.md:291`). The restore drill shows the mechanics (`docs/operations/TRIAL-RUNBOOK.md:414-455`).

## Telling people

- **Members:** Victor writes from his own mail, in plain words: what happened, what they may have seen, what to do. No internal names. Fixes land in an announced window, never on a class day (`docs/operations/TRIAL-RUNBOOK.md:390`).
- **An S1 that exposed someone's data:** Victor tells the affected members what was exposed and when. That is his decision and his words.
- **FormaStack:** through the FORMA ticket ([escalation](OWNERSHIP-AND-ESCALATION.md#escalation)).

## After the incident

1. An agent writes `evidence/<ticket>/incident-<yyyy-mm-dd>.md`, using the release records' format (`evidence/APP-227/release-2026-11-16.md`). It holds the timeline in UTC, the alerts, every command with its answer, the containment, the fix, and what members were told. It leaves out private state hashes, account identifiers and member addresses.
2. A ticket for each follow-up, and one for every alarm that fired falsely or fired late.
3. If the incident used a procedure for the first time, the record says so. It then counts as that procedure's exercised evidence ([below](#what-has-been-exercised)).

## What has been exercised

| Procedure | Exercised | Record |
| --- | --- | --- |
| Normal release (image only) | Release G, 2026-11-16 | `evidence/APP-227/release-2026-11-16.md` |
| Schema release with a migration | Releases A and B, 2026-11-14; release F (24 → 25), 2026-11-15 | `evidence/APP-175/release-2026-11-14.md`, `evidence/APP-194/release-2026-11-14.md`, `evidence/APP-225/release-2026-11-15.md` |
| Restore drill (snapshot, scratch restore, identical stats) | 2026-11-15, schema 24 | `evidence/APP-188/restore-drill-2026-11-15.md` |
| Alarm delivery (test publish received) | 2026-11-15 | `docs/operations/TRIAL-RUNBOOK.md:674` |
| Deny-all on beta | 2026-10-30, live on `https://beta.getforma.dev`, on the APP-078 candidate stack (service revision 4), before the promotion cutover (`docs/operations/TRIAL-RUNBOOK.md:376`) and before the clean-trial organization. It passed: `RollbackTaskDefinition:2` on the same image, sign-in a neutral 400, protected routes 404, the refusal matrix uniform (287 rows, 0 failures), then restored to `Task:4` and healthy. **Not run on the current stack**, so it is not recent evidence | `evidence/APP-076/trial/README.md:12`, `evidence/APP-076/trial/matrix-rollback.json` |
| Credential rotation | **Never** | — |
| Per-member erasure on beta | **Not yet.** It ships with release H | — |
| Restore of the live database | **Never** (only the drill) | — |
| An incident walked through end to end | **Never** | — |

The rows marked never or not yet, and deny-all on the current stack, are the drills APP-071 still needs before its second clause can be ticked.
