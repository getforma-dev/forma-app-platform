# Limits, budget and known limitations

What the beta can carry as measured, what it may cost, and what it does not do. Written 2026-12-03 for [APP-071](../../Tickets/0-backlog/APP-071.md). Each figure names its source as `file:line`, and `ops/promotion/test_operations_runbooks.py` checks those lines still exist. Owners are in [OWNERSHIP-AND-ESCALATION.md](OWNERSHIP-AND-ESCALATION.md).

## No availability promise

The beta has **no availability target, no service guarantee and no support commitment**. Members accept that it "may change, break or go offline without notice" (`app/src/auth/notice.rs:23`). Nothing in this repository supports an uptime figure. The hosting is one task, one single-AZ database and one fAuth host, and no failover has been tested. **Do not quote a percentage** in a page, an email or a sales conversation until a production decision ([APP-232](../planning/APP-232-PRODUCTION-MOVE-DECISION.md)) brings hosting, support and failure evidence that back one.

## What runs

| Part | Size | Source |
| --- | --- | --- |
| Service | One Fargate task, 2 vCPU and 8 GiB (`ServiceDesiredCount` 1) | `infra/src/stack.ts:336`, `:412` |
| Database | PostgreSQL 16 on `db.t4g.small`, 20 GiB gp3, encrypted, **single-AZ**, 7-day automated backups, deletion protection | `infra/src/stack.ts:214-223` |
| Data location | The United States (us-east-1) | `app/src/auth/notice.rs:25`; `docs/operations/RELEASE-H-CHECKLIST.md:53` |
| Sign-in | fAuth on one EC2 host (`FauthBetaHost`), run by FormaStack | `docs/operations/TRIAL-RUNBOOK.md:678` |

## Planned interruptions

- **Every release** stops both services, applies the change and starts them again: a brief outage, and every member is signed out (`docs/pitch/BETA-PROMOTION.md:11`). Release F's execution took 9 minutes (`docs/operations/RELEASE-H-CHECKLIST.md:37`). Releases go out in announced windows, never on a class day (`docs/operations/TRIAL-RUNBOOK.md:390`).
- **An announced restart** (codes, or a new secret) signs everyone out (`ops/promotion/admission.py:28-29`).
- **The scheduled stop.** The beta scales to zero at its expiry. Live stop: **2026-12-11 02:00 UTC**. Release H moves it to **2027-01-15 14:00 UTC** (`docs/operations/RELEASE-H-CHECKLIST.md:31`, `:3`). After that, the [production decision memo](../planning/APP-232-PRODUCTION-MOVE-DECISION.md) decides (`docs/architecture/ADR-019-MAIN-TRUNK-AND-RESERVATION-CAP.md:59`).

## Measured limits

| Limit | Value | Measured or set | Source |
| --- | --- | --- | --- |
| Open shared pages with live updates | 15 pages with a change every 5 s pass every criterion. At 26 pages with a change every 10 s, every page was current within 6.1 s, and 7–11 typed-view cards first answered "Busy" | **Measured** 2026-11-14 on a local release build with Docker PostgreSQL, **not RDS** | `docs/operations/TRIAL-RUNBOOK.md:1117` |
| The same on beta (RDS) | **Not measured.** Victor's document-read timing is open in [APP-235](../../Tickets/0-backlog/APP-235.md), and the scratch-RDS herd was decided not attempted | — | `docs/operations/TRIAL-RUNBOOK.md:1123-1124` |
| AI calls a day | 1,000 for the process, 80 for one member. Building and Ask pause until 00:00 UTC | Set | `app/src/composer/model.rs:86-96` |
| Requests from one address | 2000 in 5 minutes on any path, 30 on the model routes, then `429` | Set (WAF) | `docs/operations/TRIAL-RUNBOOK.md:923` |
| Requests from one member, per hour (in the service, then `429`) | Build (compose) 30; Ask 120 and shape 120; act 60, of which receipts 20; widget restyle 120, weather 240; box uploads 120, box explain 30; audited commands 300; other writes (folders, shares, notes, slash-command names) 120; MCP 120 per agent token and 240 per member across tokens; agent-token mints 10. MCP and mints can be changed by the `GENUI_LIMIT_*` settings | Set | `app/src/composer/routes.rs:64`; `app/src/composer/talk.rs:76-78`; `app/src/actions/routes.rs:74-77`; `app/src/widgets/routes.rs:47-49`; `app/src/boxes/routes.rs:71-72`; `app/src/http/limits.rs:84`, `:77`, `:88-98` |
| Sign-in and invitation from one address | Sign-in 40 a minute and 150 an hour; invitation codes 5 a minute and 100 a day; sign-in returns 45 a minute and 250 an hour; failed cookie lookups 15 a minute and 80 an hour. Across the service: sign-in 6,000 an hour, codes 2,000 a day, returns 8,000 an hour. Verification-mail resend: once a minute, 5 a day per account | Set | `app/src/http/limits.rs:37-71` |
| Invitation capabilities loaded | At most 128 | Set | `docs/operations/TRIAL-RUNBOOK.md:284` |
| Code expiry | 1 to 30 days | Set | `docs/operations/TRIAL-RUNBOOK.md:912` |
| Entitlement per redemption | 30 days, extendable by the operator | Set | `docs/operations/TRIAL-RUNBOOK.md:346` |
| Session | 12 hours absolute | Set | `app/src/storage/sessions.rs:51` |
| Database storage | 20 GiB. The alarm fires under 2 GiB free | Set | `infra/src/stack.ts:219`; `docs/operations/TRIAL-RUNBOOK.md:731` |
| Deletion on request | Confirmed within 7 days, done within 30. Backups expire about a week later | Promised to members | `app/src/auth/notice.rs:28` |

Spreadsheet viewing has its own limits in [SPREADSHEET-VIEWING.md](../architecture/SPREADSHEET-VIEWING.md).

## Budget policy

**Who decides.** Victor alone. Every reservation, renewal, cap change and reserve assessment is his (`docs/operations/RELEASE-H-CHECKLIST.md:12-13`). A merge never authorizes spending (`docs/pitch/BETA-PROMOTION.md:29`).

| Control | Value | Kind | Source |
| --- | --- | --- | --- |
| Reservation caps checked by every promotion | 21000 / 24800 cents a month ($210 GenUI, $248 with the $38 fAuth reserve) | **A stop**: preparation refuses above it | `docs/architecture/ADR-019-MAIN-TRUNK-AND-RESERVATION-CAP.md:34`, `:53` |
| Expected December 2026 (to the Jan 15 stop) | about $175 GenUI / $213 project | Model | `docs/architecture/ADR-019-MAIN-TRUNK-AND-RESERVATION-CAP.md:50` |
| Expected January 1–15, 2027 | about $120 / $158 | Model | `docs/architecture/ADR-019-MAIN-TRUNK-AND-RESERVATION-CAP.md:51` |
| Freshness | Each month a release touches must be reconciled against the bill within 24 hours | A stop | `docs/pitch/BETA-PROMOTION.md:29` |
| AWS Budget | $248 a month, with mail at 80% and 100% actual and at 100% forecast. It stays at 248 through December | **A notice, not a stop** | `docs/operations/TRIAL-RUNBOOK.md:374`, `:731` |
| Cost anomaly | Daily mail for an anomaly of $5 or more | A notice | `docs/operations/TRIAL-RUNBOOK.md:1080` |
| Anthropic | $1,000 a month spend limit in the console. The daily call caps are the working guard | A stop at the provider | `docs/operations/TRIAL-RUNBOOK.md:739` |
| Monitoring itself | Alarms about $0.80, WAF about $7.20, probes and log alarms about $5.60, security events about $0, cost anomaly free, each a month | Cost | `docs/operations/TRIAL-RUNBOOK.md:676`, `:923`, `:989`, `:922`, `:1078` |

## Known limitations

- **One human operator.** Only Victor can approve, deny-all, change the stack or spend. There is no on-call and no paging, and alerts are email to one inbox ([ownership](OWNERSHIP-AND-ESCALATION.md#who-owns-what)).
- **No availability target** ([above](#no-availability-promise)). The database is single-AZ, and no failover has been exercised.
- **Releases cost an outage and a sign-out**, and each takes 18 hours off the stop (`docs/architecture/ADR-019-MAIN-TRUNK-AND-RESERVATION-CAP.md:40`).
- **No image rollback after a migration.** Only fixing forward works (`docs/pitch/DEPLOY-RUNBOOK.md:281`). A restore of the live database has never been exercised (`docs/pitch/DEPLOY-RUNBOOK.md:291`).
- **No credential rotation has been exercised** ([keys](KEYS-MIGRATIONS-ASSETS.md)). The migration password has no procedure.
- **One model provider.** When Anthropic fails, building and Ask fail with a coded error until it recovers.
- **fAuth is one host.** When it is down, nobody new can sign in.
- **No data export.** A request for a copy is answered by hand.
- **Per-member erasure arrives with release H.** Until then, the interim of `docs/operations/TRIAL-RUNBOOK.md:459` applies.
- **Beta capacity on RDS is not measured** (APP-235).
- **`/health/ready` blips for up to 15 s after each 4-minute credential refresh** until APP-233 ships (`docs/operations/TRIAL-RUNBOOK.md:1015`).
- **An organization cannot be renamed** (`docs/operations/TRIAL-RUNBOOK.md:325`).
