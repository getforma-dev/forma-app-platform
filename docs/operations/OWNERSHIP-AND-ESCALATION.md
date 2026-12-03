# Ownership, support and escalation

Who owns the beta at `beta.getforma.dev`, who answers which address, and where a problem goes next. Written 2026-12-03 for [APP-071](../../Tickets/0-backlog/APP-071.md) from the procedures already in force. Each fact names its source as `file:line`, and `ops/promotion/test_operations_runbooks.py` checks that those lines still exist. Nothing here adds a permission. The [trial runbook header](TRIAL-RUNBOOK.md) still says who may run each step.

The beta makes **no availability or support promise**. Every member accepts this text: "there is no service guarantee or support commitment" (`app/src/auth/notice.rs:23`). The response times below are what the owner aims for. They are not a contract. Measured limits, the budget and the known limitations are in [LIMITS-AND-BUDGET.md](LIMITS-AND-BUDGET.md). What to do when something breaks is in [INCIDENT-RUNBOOK.md](INCIDENT-RUNBOOK.md).

## Who owns what

| Role | Named | Holds | Does not hold |
| --- | --- | --- | --- |
| **Owner and operator** | Victor Villacis (`victor@getforma.dev`) | The AWS account and the one operator identity (`user/victor`, `docs/operations/RELEASE-H-CHECKLIST.md:503`). The one approval of every beta promotion (`docs/pitch/BETA-PROMOTION.md:9`, `:217`). The `PROMOTION_ENABLED` switch. Every money decision. Every irreversible step. The Anthropic console and the Slack app. Every alarm email. | — |
| **Operator agent** (Claude, on Victor's operator permission) | the coordinator session Victor names for that day | Only the steps that section 11 of the trial runbook marks "operator", such as the restore drill and read-only listings (`docs/operations/TRIAL-RUNBOOK.md:658`). It can also prepare request files for Victor's steps. | No standing permission for release H (`docs/operations/RELEASE-H-CHECKLIST.md:19`). It never approves, merges to `main`, sends email, spends money or runs deny-all on its own. |
| **Development agents** | sessions the coordinator starts | Code, tests, reviews, tickets and evidence records in pull requests. | No AWS API. No email. Nothing approved (`docs/operations/TRIAL-RUNBOOK.md:5`). |
| **FormaStack team** | the FormaStack lane on the Forma board | fAuth (hosted sign-in at `auth-staging.getforma.dev`, its host and the recreate runbook named in the `-fauth-status-check` alarm) and the Forma framework (`docs/planning/CROSS-TEAM-HANDOFF.md:3`). It also owns the provider management secret that is attached to the operator task by ARN (`infra/src/stack.ts:541-551`). | This repository and the beta stack. |
| **Providers** | Anthropic (the model), AWS (hosting, SES, Route 53), GitHub (CI and the promotion pipeline), Slack (optional) | Their own services and status pages. | Our data decisions. |

**Decision (2026-12-03, coordinator, recorded in APP-071's Log).** The beta has one human operator. If Victor cannot be reached, nobody else can approve a release, run deny-all or change the stack. The beta keeps serving until its scheduled stop (`docs/operations/RELEASE-H-CHECKLIST.md:31`), which is the backstop. This is recorded as a known limitation, not hidden. A second operator identity would be a new authority, and it is Victor's call ([LIMITS-AND-BUDGET.md](LIMITS-AND-BUDGET.md#known-limitations)).

## Addresses, who reads them, and the aim

| Address or channel | For | Read by | Aim (not a commitment) | Source |
| --- | --- | --- | --- | --- |
| `feedback@getforma.dev` (the app's feedback link) | Bugs, wishes, and security or data reports from members | Victor, daily while a class runs | An answer within a day. Three piles: *bug*, *wish*, *security or data* (deny-all first) | `docs/operations/TRIAL-RUNBOOK.md:390` |
| `privacy@getforma.dev` | Data requests: deletion, and questions about data | Victor | Confirm within 7 days and finish within 30. Backups expire about a week later | `app/src/auth/notice.rs:28` |
| `security@getforma.dev` (`/.well-known/security.txt`) | Outside security reports | Victor | Acknowledge within 2 working days, then triage as S1 if exposure is plausible (decision 2026-12-03) | `app/src/product.rs:29-34` |
| `support@getforma.dev` (the footer's Contact link) | Anything else | Victor | Best effort | `app/src/main.rs:1421` |
| Alarm, security-event, budget and cost-anomaly email | Measured alerts | Victor (subscribed on 2026-11-15) | See the [incident runbook](INCIDENT-RUNBOOK.md#every-alert-what-it-means-who-acts) | `docs/operations/TRIAL-RUNBOOK.md:674` |

No address pages anyone, and there is no on-call rotation. Alerts arrive by email to one inbox (`docs/operations/TRIAL-RUNBOOK.md:916-920`).

## Escalation

1. **The signal reaches Victor:** an alarm email, a member's email, or an agent's report.
2. **Victor sets the severity** with the [incident runbook](INCIDENT-RUNBOOK.md#severity). For **S1** (exposure: one member sees another's data, a session survives removal, an export leaks), deny-all comes first and the investigation second (`docs/operations/TRIAL-RUNBOOK.md:390`).
3. **A code fix:** Victor asks the coordinator. An agent writes the fix in a pull request with a test, an independent review reads it, Victor merges, and Victor approves the promotion packet (`docs/pitch/BETA-PROMOTION.md:7-11`). A fix lands in an announced window, never on a class day (`docs/operations/TRIAL-RUNBOOK.md:390`).
4. **fAuth or the Forma framework:** Victor files or updates the FORMA ticket on the FormaStack board, with the time, the alarm and the observed answer of `https://auth-staging.getforma.dev/health`. FormaStack owns the fix. GenUI changes nothing on the fAuth host (`docs/planning/CROSS-TEAM-HANDOFF.md:3`).
5. **A provider:**
   - Anthropic: the status page and the console's limits page. The spend limit is $1,000 a month (`docs/operations/TRIAL-RUNBOOK.md:739`).
   - AWS: a case in the AWS Support Center under Victor's account. Which support plan the account has is not recorded in this repository.
   - Slack: the app's settings page.
   Waiting is the fix for a provider outage (`docs/operations/TRIAL-RUNBOOK.md:1009`).
6. **Money:** a budget or cost-anomaly email goes to Victor alone. Every reservation, renewal or cap change is his ([LIMITS-AND-BUDGET.md](LIMITS-AND-BUDGET.md#budget-policy)).

## What the ownership covers (APP-071, clause 1)

| Condition | Owner | First procedure | Recovery |
| --- | --- | --- | --- |
| **Measured alerts** (27 CloudWatch alarms in three stacks, the budget, cost anomalies, 11 security-event rules) | Victor | [INCIDENT-RUNBOOK](INCIDENT-RUNBOOK.md#every-alert-what-it-means-who-acts), one row per alarm | The row's runbook section |
| **Incidents** (outage, exposure, a broken release, data loss) | Victor. Agents prepare fixes | [INCIDENT-RUNBOOK](INCIDENT-RUNBOOK.md#the-first-ten-minutes) | Deny-all, then fix forward. Restoring the database is a separate reviewed operation (`docs/pitch/DEPLOY-RUNBOOK.md:291`) |
| **Degraded provider** (the model failing or rate-limited) | Victor; Anthropic for the outage | [INCIDENT-RUNBOOK](INCIDENT-RUNBOOK.md#degraded-conditions) | Wait; check the spend limit |
| **Degraded key** (a key revoked, expired or exposed) | Victor | [KEYS-MIGRATIONS-ASSETS](KEYS-MIGRATIONS-ASSETS.md#rotating-a-credential) | Put the new value, then an announced restart |
| **Degraded store** (database storage, connections or memory; the object bucket) | Victor | [INCIDENT-RUNBOOK](INCIDENT-RUNBOOK.md#degraded-conditions) | Storage needs a reviewed infrastructure change. A restore is reviewed separately |
| **fAuth down** | FormaStack. Victor escalates | [INCIDENT-RUNBOOK](INCIDENT-RUNBOOK.md#degraded-conditions) | The FormaStack recreate runbook |
| **Access requests** | Victor | [Below](#access-requests) | — |
| **Recovery** (failed release or migration, held lock, restore) | Victor | [KEYS-MIGRATIONS-ASSETS](KEYS-MIGRATIONS-ASSETS.md#migrations) and `docs/pitch/BETA-PROMOTION.md:145-157` | Every step is fenced and hash-bound. Nothing is retried blindly |

## Access requests

- **A member asks for their data to be deleted** (privacy@): confirm within 7 days. Once release H is live, run the per-member erasure (`docs/operations/TRIAL-RUNBOOK.md:537`). Until then, remove the member and their uploads, delete their fAuth user, and run the full erasure within the 30 days (`docs/operations/TRIAL-RUNBOOK.md:459`). The reply names the date and what stayed.
- **A member asks for a copy of their data:** no export command exists. Victor answers by email within 30 days, and an agent files a ticket for the request with no address in it. This is a known limitation ([LIMITS-AND-BUDGET.md](LIMITS-AND-BUDGET.md#known-limitations)).
- **Someone asks to join an organization:** an invitation code issued by the operator (`docs/operations/TRIAL-RUNBOOK.md:280-325`). Nobody joins without one.
- **A member needs another role** (admin, manager, reviewer): `/admin` **Change role** for owners, admins and managers, audited as `membership.role_changed`. The operator channel's `set-role` and `grant-reviewer` cover the rest (`docs/operations/TRIAL-RUNBOOK.md:331`, `ops/promotion/admission.py:20-24`).
- **Remove access** (a member leaves, or a session is suspected stolen): [trial runbook §5](TRIAL-RUNBOOK.md#5-removing-a-member).
- **Operator access to stored data:** the notice tells members that "Forma's operators can access stored data to run and support the service" (`app/src/auth/notice.rs:24`). Only Victor's identity can, through the operator task. Each operator command writes the operator audit chain (`docs/operations/TRIAL-RUNBOOK.md:332`).
- **An agent asks for AWS or GitHub authority:** it gets none beyond Victor's word for one named step on one day (`docs/operations/RELEASE-H-CHECKLIST.md:19`).
