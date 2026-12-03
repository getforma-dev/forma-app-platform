# APP-232: what runs after Jan 15 — the decision memo for Jan 1

Written 2026-12-02 at `main` `9e5ccd77` for [APP-232](../../Tickets/0-backlog/APP-232.md). It prepares the decision Victor takes **by 2027-01-01**; it decides nothing and changes no service. The ADR-013 amendment in the appendix is a draft and is not applied.

Every dollar figure is from the 2026-11-15 cost audit as recorded in [APP-216](../../Tickets/0-backlog/APP-216.md) and [POST-CLASS-FOLLOW-UPS.md](POST-CLASS-FOLLOW-UPS.md) A14–A18, or from the reservation model in [ADR-019](../architecture/ADR-019-MAIN-TRUNK-AND-RESERVATION-CAP.md) amendment 2. Figures marked **(derived)** are this memo's arithmetic on those figures, not measurements. No Cost Explorer call was made for this memo (each costs $0.01 and the task allowed none).

## 1. The decision in one page

After release H the beta stops by itself at **2027-01-15T14:00Z** (ADR-019:59, "The stop is a backstop, not a renewal"). Twenty-five class members were told by notice v2 that their accounts, apps and data "continue on Forma's free plan" ([CLASS-CONTINUATION-PLAN.md](CLASS-CONTINUATION-PLAN.md) §3). Three things can happen on Jan 15 (a fourth, tearing it down, is ruled out in §3.D):

| | A. Park | B. Renew to Feb 15 | C. Production |
| --- | --- | --- | --- |
| What it is | Final snapshots; delete the instances, the load balancer and the WAF; keep the keys; an "ended" page | One more renewal release, executed between Jan 2 and Jan 14 14:00Z; stop becomes 2027-02-15T14:00Z | A second stack, `GenuiProduction`, takes the beta's digests; data moves; DNS cuts over; the beta is parked |
| Members on Jan 15 | Sign-in, apps, MCP and shared links stop. Data is kept. | Nothing changes | A new address, one sign-in again, agent tokens re-issued; a cutover outage of hours |
| January bill (derived) | about $105–110 | about $195–210 | about $195–210 plus the production stack from the day it stands |
| February bill (derived) | about $15–20 (about $40–45 if the load balancer stays for the page, §3.A) | about $100–110 if parked on Feb 15; about $195–210 if renewed again | Production alone: about $194–210 in the beta's shape, about $165–185 in the shape §4 advises if row 1 is also taken (about $173–193 without it), about $90–100 on one host (§4 rows 3 to 5, advised against). Each plus $15–20 for the parked beta: about $210–230, $180–205 and $105–120 |
| Work | M: the park and unpark procedure, rehearsed (APP-216 part 3) | S: two pins (merged only after release H has executed, §3.B), an ADR-019 amendment, the operator order, one release | L: no production code exists yet (§3.C) |
| Main risk | It stretches "Keep everyone by default"; deletion requests need an unpark | It is the class mechanism again; another one is due by Feb 14 | It cannot be built, rehearsed and cut over by Jan 14 without cutting review |

**If nobody decides and nobody acts**, the services stop on Jan 15 and everything else keeps billing: about **$105 a month** (APP-216.md:32) while members see a load-balancer error and the `NoRunningTask` and `UnhealthyTargets` alarms fire by design ([runbook §6](../operations/TRIAL-RUNBOOK.md), line 354). That is the worst of the options: the cost of half a beta and the experience of none.

**Recommendation: B, renew once to 2027-02-15T14:00Z**, build and rehearse the park procedure in January whatever is chosen, and fix the production shape on paper now (§4) but stand production up only when public sign-up or the first paid plan has a date. Reason and cost in §5. The one condition that flips it to A is real use: if fewer than 3 of the 25 members sign in between Dec 14 and Dec 28, park on Jan 15.

## 2. The figures every option uses

### 2.1 The 2026-11-15 audit

- Running with nobody signed in: **about $6.95 a day, about $210 a month**; about **$208** after the A14 cleanup (APP-216.md:26; CLASS-CONTINUATION-PLAN.md:76).
- By part, per month (APP-216.md:26): main task $69, two RDS instances $39 (the stack's `Database`, `infra/src/stack.ts:214`, the only database instance in `infra/`, and fAuth's own RDS micro, about $14, POST-CLASS-FOLLOW-UPS.md:74, which belongs to FormaStack and is outside `GenuiSyntheticFoundation`), six public IPv4 addresses $22, load balancer $17, KMS $17, fAuth host $14, cross-zone traffic $9, Secrets Manager $8, WAF $7. These sum to $202; the other $8 is logs, S3, ECR and the monitoring stacks.
- Stopped, nothing deleted: **about $105 a month** (APP-216.md:32; POST-CLASS-FOLLOW-UPS.md:73 said $115 before the A14 cleanup).
- Parked: **about $15–20 a month** (APP-216.md:32; POST-CLASS-FOLLOW-UPS.md:73). The figure needs fAuth's host and fAuth's database gone too, which the GenUI stack cannot do (§3.A).
- The readiness digest (PR #160, on `main`, reaches the beta with release H) is expected to remove about **$14 a month** (APP-216.md:30). It is proven locally, not yet read on the beta. With it the running figure is about **$194 (derived)**. Sizing the main task (APP-216 part 2, not started) would remove a further $5–25 (APP-216.md:31).

So "running" below means **$194–210 a month**, about $6.40–6.95 a day.

### 2.2 The reservation model (what the ledger must hold)

From ADR-019:46-53 and `infra/scripts/preflight.py`: retained core 0.0645 $/h plus $4.30 and $3.60; compute 0.1388676 $/h for the service and the broker; a $15 variable reserve; a $38 fAuth reserve on the project side. The caps are **21000 / 24800 cents** (GenUI / project) and do not move under any option here.

| Month | GenUI | Project | Source |
| --- | --- | --- | --- |
| December 2026, whole month | 17449 | 21249 | ADR-019:50 |
| January 1–15 14:00Z (today's plan) | 11992 | 15792 | ADR-019:51 |
| January, whole month (option B or C) | 17449 | 21249 | (derived) same hours as December |
| February 1–15 14:00Z (option B) | 11528 | 15328 | (derived) 4335 + 430 + 360 retained; 353 h compute (350 h + 1 margin + 2 extra, as January at ADR-019:51) = 4903; 1500 reserve; + 3800 |
| February, whole month | 15985 | 19785 | (derived) 674 h compute (672 h + 2, as December at ADR-019:50) = 9360 |

All fit the caps. The measured account ran about $180 a month on the GenUI side against the model's $174 (ADR-019:53), so the model is about 3% low; the December `reconcile observe` is the check.

### 2.3 Inputs that do not exist yet

APP-232 item 2 requires these in the amendment. None is available on Dec 2; each is read once, by the operator, with a read-only command.

| Input | When it exists | How it is read |
| --- | --- | --- |
| The December `reconcile` total | First at the renewal before release H (Dec 2–9); final on Jan 2 | `reconcile observe` (runbook §2.1) |
| The beta's measured cost with the readiness digest live | Two full days after release H | Cost Explorer by usage type (APP-216 "Verification"), $0.01 a call |
| Members active, apps, and AI calls, Dec 1–28 | Dec 29 | `/admin` in Victor's organization |
| The new app builder's state | Dec 29 | POST-CLASS-FOLLOW-UPS "Before and during the class" |

The amendment draft has a slot for each.

## 3. The options

### A. Park the beta after Jan 15

**What is done.** At or after the stop: final snapshots of both RDS instances; delete the instances, the load balancer and the WAF (only one of the two instances is the GenUI stack's; the other is fAuth's, item 2 below); keep the KMS keys, the bucket and the secrets; show "The class beta has ended" (APP-216.md:32). An "unpark" restores it. Snapshots stay until Victor says otherwise (APP-216.md:54).

**Cost (derived).** January: 14.6 days running ($94–101) plus 16.4 days parked ($8–11) = **about $105–110**. February and each month after: **about $15–20**.

**Two things in the plan do not add up, and the park ticket must settle them:**

1. *The page and the deletion contradict each other.* APP-216.md:32 deletes the load balancer and also puts the "ended" page on the load balancer's listener as a fixed response. Without the load balancer there is no listener and `beta.getforma.dev` does not answer. Keeping the load balancer and its two addresses for the page costs about $24 a month (derived: $17 plus two of the six addresses at about $3.65), which makes the parked state **about $40–45**, not $15–20. My call: serve the page from a static bucket behind CloudFront on the same hostname and certificate (cents a month), and delete the load balancer. Cost: one small stack and a DNS change at park and at unpark.
2. *The $15–20 figure only holds if fAuth is parked too, and fAuth is not in this stack.* Twelve keys ($12) and about 18 secrets ($7) are already about $19 (derived from APP-216.md:32). The fAuth host ($14), its address and fAuth's own RDS micro (about $14) cannot stay inside that figure. APP-216's "delete both instances" therefore deletes FormaStack's database as well as ours: `infra/src/stack.ts:214` is the only database instance in `infra/`, so the second of the "two RDS instances" is fAuth's, outside `GenuiSyntheticFoundation`, and neither a stack mode nor a stack deletion (below) touches it. The $15–20 figure needs the fAuth host stopped and fAuth's database snapshotted and deleted **by FormaStack, in its own stack**, with its own unpark. Parking fAuth is consistent, since nobody can sign in to a parked beta, but `auth-staging.getforma.dev` is a shared sign-in host by name: the park ticket must first confirm that nothing but the beta depends on it (its OAuth clients and tenants, read from fAuth). If anything else does, fAuth stays up and the parked state is about $47–52 a month (derived: $15–20 plus the host and its database, about $28, and the address).

**Work and tickets.**

- APP-216 part 3 (exists, not started): the park and unpark procedure, a rehearsal on a scratch stack, the parked cost read back from Cost Explorer after a day (APP-216.md:46). Size M.
- A new park ticket (number from the coordinator) for the stop day: the checklist in the runbook, the check that no other consumer depends on `auth-staging` and FormaStack's park of the fAuth host and its database (item 2 above), the static page, the alarms stack removed or silenced (its no-running-task alarms fire forever otherwise), the AWS Budget lowered (amount only, A7).
- The stack is CDK-managed and the promotion boundary check refuses a drifted stack, so "delete three resources by hand" is not a procedure. The park must be a stack mode or a stack deletion that retains the keys and the bucket. This is the M in the size.

**What members experience.** From Jan 15 14:00Z: no sign-in, no apps, no MCP, guest and shared links dead, the "ended" page instead. Their data is kept. Notice v2 allows "go offline without notice" but also says accounts and apps "continue on Forma's free plan"; a parked beta keeps the data and stops the plan.

**Risks.**

- **It leans against a locked decision.** "Keep everyone by default" (2026-11-15) is Victor's. Parking keeps everyone's data and nobody's service. Only he can read his own decision that way; this memo does not.
- **Deletion requests.** The notice promises confirmation in 7 days and deletion in 30 (CLASS-CONTINUATION-PLAN.md §3). `erase-member` (PR #163, migration 0026, not yet merged) needs a running database and fAuth. While parked, each request means an unpark inside 30 days, about a day of running cost ($7) and an operator session each time.
- **Unpark is unproven.** A snapshot restore makes a new instance with a new endpoint and resource id; the load balancer gets a new name. Until the rehearsal passes, "parked" is not known to be reversible. Do not park the beta before the scratch rehearsal has unparked once.
- **Irreversible past the snapshots.** Deleting a final snapshot or a key ends the data (APP-216.md:54).

**Deadlines.** Decision by Jan 1. Rehearsal passed by Jan 8. Members told by Jan 8. Park on Jan 15–16; each day of delay costs about $2.80–3.00 (derived: $105 stopped less $15–20 parked, over 30 days).

### B. Renew again, to a February stop

**What is done.** The same mechanism as the renewal to Jan 15 (ADR-019 amendment 2; [runbook §2.1](../operations/TRIAL-RUNBOOK.md)), one month on.

- **The stop: 2027-02-15T14:00Z.** `RENEWED_EXPIRY` in `ops/promotion/expiry_renewal.py:36` moves from `2027-01-16T08:00:00Z` to `2027-02-16T08:00:00Z`; the release subtracts 18 hours.
- **The release window: 2027-01-02 to 2027-01-14T14:00Z.** The 45-day bound (`infra/scripts/preflight.py:92`, checked at `:374`) admits a Feb 15 14:00Z stop only from Jan 1 14:00Z. `reconcile observe` needs a completed January day, so Jan 2 is the first renewal day (the Dec 2 pattern, ADR-019:57). The last moment, Jan 14 14:00Z, is an operating rule and the scheduled stop, not a guard in code: the steps run "at least a day before the live stop" (ADR-019:57), and at Jan 15 14:00Z the schedule stops the services whatever is in flight. **No code refuses because the live stop is near.** `ops/promotion/runner.py:227-228` and `ops/promotion/expiry_renewal.py:84-85` check the *next* release's expiry (the config expiry less 18 hours); once the February `expiry_renewal` is applied that is Feb 15 14:00Z and both pass at any time before Feb 14 14:00Z, an hour before the Jan 15 stop included. The operator keeps the day; nothing keeps it for him. Aim for **Jan 5–9**: a refused step then has a week to be retried.
- **Why not the end of February.** A stop of Feb 28 14:00Z is only admitted from Jan 14 14:00Z, the same minute the window closes. Reaching it needs a wider bound or a second release. Feb 15 also matches the entitlement extension (below).
- **The ledger.** `MONTHS` in `ops/promotion/month_renewal.py:46` gains `'2027-02'` with a proposed ceiling of **11600 / 15400** (derived, §2.2: 11528 / 15328 rounded up as December's was). January becomes a whole month, about 17449 / 21249: above the 12000 / 15800 Victor confirmed for a half January, under the caps. **Both are money ceilings and Victor's to confirm** (ADR-019:46, "Ceilings Victor confirms"; `month_renewal.py:35-36`, "the ceiling Victor confirms at apply"): this memo proposes the figures and asks for them in §6.2; it does not set them. `month_renewal` refuses January once it has begun (`month_renewal.py:11`), so January is refreshed by `reconcile`, and the pin's January ceiling is only printed beside the projection (`:120`, `:127`), never enforced. The amendment still has to say the new January figure in words.
- **Operator order**, all within 24 hours: `reconcile observe/apply` for January; `month_renewal` for `2027-02`; `expiry_renewal` plan and apply, expecting `next_release_expiry 2027-02-15T14:00:00Z`; `PROMOTION_ENABLED` true; merge; approve the packet only if its stop reads that.
- **Entitlements.** The bulk extension after release H runs to `2027-02-15T00:00:00Z` (CLASS-CONTINUATION-PLAN.md:126), fourteen hours before a Feb 15 14:00Z stop. Any plan past Feb 15 needs a second `extend-entitlement` run first; it is an operator task, not a release.

**Cost (derived).** January whole: **about $195–210** (against $105–110 parked). February to the stop: **about $94–101**, then whatever Feb 15 brings: parked for the rest, about $7 more. Against parking on Jan 15, option B costs **about $177–200 more through the end of February** (derived: 31 more days running at $6.40–6.95, less the same 31 days parked at $15–20 a month). The AWS Budget parameter stays 248 for January instead of dropping to 160 (ADR-019:53), and is about 160 for February.

**Work and tickets.**

- A new renewal ticket (number from the coordinator), size S, on APP-228's pattern: the two pins and their tests, ADR-019 amendment 3, runbook §2.2, the release. The pins change no runtime path, so their merge costs no release (CLASS-CONTINUATION-PLAN.md:150).
- **The pins merge only after release H has executed and its packet's stop reads `2027-01-15T14:00:00Z`, and never between H's `expiry_renewal` apply and H's merge.** "The pins" are `RENEWED_EXPIRY`, the new `MONTHS` entry and their tests. Release H's own renewal reads the same constants from the checkout, and H is not ready (PR #163 is being fixed after a NO_GO), so a December yes could come before it. With `RENEWED_EXPIRY` already `2027-02-16T08:00:00Z` on `main`:
  - H's `expiry_renewal` takes it as the target (`expiry_renewal.py:71`), derives a next stop of Feb 15 14:00Z (`:84`) and projects it through `projected_reservation` (`:42-47`) into `preflight.reserve`, which refuses any expiry more than 45 days out (`preflight.py:374`, `max_expiry` at `:92`). On Dec 2–9 that stop is 68 to 75 days away, so the step refuses with "45 days" and H cannot be renewed.
  - H's `month_renewal` for `2027-01` projects from the same constant (`month_renewal.py:59`, `:64`), so January projects as a whole month, about 17449 / 21249, beside the 12000 / 15800 ceiling Victor confirmed.
  - Merged after H's `expiry_renewal` apply and before H's merge, the pin also disables the way back: `--revert` requires the canonical expiry to equal `RENEWED_EXPIRY` (`expiry_renewal.py:67`), the config holds `2027-01-16T08:00:00Z`, and the revert refuses "nothing to revert". H could still proceed, but could no longer be reverted if it does not merge in time.

  The first refuses H's renewal outright; the second misleads the operator at the ceiling; the third removes the way back. If the first is not noticed and undone in time, H misses 2026-12-10T02:00Z and the beta stops on Dec 11. The cost of the rule is nothing: the pins are not needed before Jan 2 (the operator commands read the checkout, so they must be on `main` before the January `month_renewal` step, ADR-019:57). The renewal ticket carries the rule as its first acceptance test, and the pins' pull request stays a draft until H's packet is recorded.
- The release itself should carry something, since each one costs a review: APP-216 part 2 (task size) or APP-222 part B if it missed H.

**What members experience.** Nothing, except the release's few minutes of outage in an announced window.

**Risks.**

- **Every other release moves the deadline.** Each release before the renewal takes 18 hours off the stop (CLASS-CONTINUATION-PLAN.md:130). One extra release in December makes the stop Jan 14 20:00Z and the last renewal moment Jan 13 20:00Z.
- **The steps are hash-bound and within 24 hours of each other.** Each refuses before writing and has `--revert`, but a missed window in the week of Jan 11 has no slack. Hence Jan 5–9.
- **It repeats.** On Feb 14 the same question returns. A stop that subtracts 18 hours a release and needs a monthly ceremony was built for a class, not for a standing free plan. Renewing buys time; it is not the answer.
- **Release H is a precondition, and this option must not endanger it.** If H does not execute by 2026-12-10T02:00Z, the beta stops on Dec 11 02:00Z and this memo's dates no longer apply. The February pins on `main` before H has executed would cause exactly that (Work, above).

**Deadlines.** Decision by Jan 1. An earlier yes lets the pins be reviewed early; they merge only after release H has executed with a packet stop of `2027-01-15T14:00:00Z` (Work, above). Release executed Jan 5–9, at the latest Jan 14 14:00Z. Second entitlement extension before Feb 15 00:00Z if anything runs past it. The next decision by Feb 1.

### C. Stand up `GenuiProduction`, promoted by digest

**What D13.7 already decides** (ADR-013:140-142): a second CloudFormation stack from the same `infra/` code with its own RDS, secrets, KMS keys and hostname; it receives the three digests of a beta `release.json` that passed `verify`, never a rebuild; its own `$PRIV/production/` ledger and window chain; the same approval gate. **First in the same AWS account, a separate account before the first paying customer.** The budget for two environments is Victor's.

**What exists today: nothing.** `GenuiProduction` appears in no code. What has to change, read at `9e5ccd77`:

- The stack name `GenuiSyntheticFoundation` is written into about 15 code and template files, tests aside, among them `infra/src/main.ts`, `infra/scripts/common.py`, `infra/scripts/preflight.py`, `ops/promotion/guards.py`, `ops/promotion/bootstrap.py` and the four monitoring templates under `ops/monitoring/`.
- The account is a safety pin: `infra/scripts/common.py:8` and `ops/promotion/guards.py:6` refuse any other (follow-up A4). An own account means these become configuration with the refuse-on-mismatch check kept.
- `beta.getforma.dev` is written into the service (`app/src/main.rs`, `app/src/product.rs`, `app/src/auth/csrf.rs`, `app/src/auth/mod.rs`, `app/src/http/mod.rs`) and the promotion runner (`ops/promotion/runner.py`).
- **The reservation model assumes a stop.** The only standing plan, `always-on-beta`, bounds every window to 45 days (`preflight.py:92`) and every release shortens the stop. Production must not stop itself. It needs its own plan and its own ADR: a monthly budget and alarms instead of an expiry.
- **The data move.** PostgreSQL by snapshot restore or dump and load, and the bucket's objects, which are encrypted under per-organization KMS keys with the object in the encryption context (APP-216.md:30). In the same account the keys can be granted to the new stack; in a new account every object is re-encrypted under new keys. Either way it needs a rehearsal with counts before and after, and a restore drill on the result.
- **Sign-in.** fAuth today is `auth-staging.getforma.dev` on one host. Production either shares it (a staging name behind a production service) or gets its own fAuth, about $33–38 a month (the fAuth reserve, `preflight.py:92-93`, ADR-019:48) and FormaStack's work. New OAuth clients and redirect addresses in both cases.
- **An own account adds:** the account itself and its root credentials (Victor's hands), SES production access requested again from AWS (an outside action, usually a day or more), a certificate, cross-account pulls of the beta's ECR digests, CloudTrail, the budget and the alarm stacks again.

**Cost (derived).**

- In the beta's shape, beta parked, fAuth shared: **about $210–230 a month** ($194–210 running plus $15–20 parked beta).
- While both run during the move: the second stack adds about $166–180 a month (the GenUI side, ADR-019:53, less the digest saving), so about **$12 a day of overlap** for both.
- Production alone in the shapes of §4: **about $165–185** in the Fargate shape §4 advises if row 1 is also taken, about $173–193 without it (about $180–205 and $188–213 with the parked beta); about $150–170 with fAuth's database folded in (row 3, advised against); **about $90–100** on one host (rows 3 to 5, advised against).
- The own account costs nothing by itself; it repeats the fixed monitoring items (about $7.20 and $5.60 a month, runbook §11.7 and §11.8).

**Work and tickets.** A production epic, not a ticket: (1) a production ADR (shape, plan without a stop, budget, account); (2) the stack and scripts parameterized by environment; (3) the promote-by-digest command and its `$PRIV/production/` ledger; (4) the data-move procedure and its rehearsal; (5) fAuth for production; (6) monitoring, WAF, budget and the restore drill; (7) the cutover runbook and the member message; (8) the beta's park (option A's work, needed here too). Size L, several releases and several reviews of new authority.

**What members experience.** A new address (for example `app.getforma.dev`), one new sign-in because cookies belong to the host, agent tokens and MCP addresses re-issued, shared links redirected or broken, and a cutover of hours with the service read-only or down. The notice's "data is stored in the United States" still holds.

**Risks.**

- **The date.** Six weeks, two of them holidays, for an environment whose code, budget model and data move do not exist. Meeting Jan 14 means skipping the rehearsals that make the data move safe. If C is chosen, it needs option B as its bridge, so C's real cost includes B's.
- **Paying twice with no revenue.** There is no billing and no paid tier (decision 3 of 2026-11-15: "Pro and paid tiers come later"). D13.7 asks for a separate account only "before the first paying customer". Production for 25 free members is the beta's bill under another name plus the move.
- **The product is still moving.** The app builder is being rebuilt; moving data between environments while its storage shape changes means moving it again.

**Deadlines.** Decision by Jan 1. If chosen: the production ADR by Jan 8, option B's release by Jan 9 as the bridge, the cutover inside the Feb 15 stop or a further renewal.

### D. Tear down (named by the sources, ruled out here)

ADR-019:59 ("park, tear down or renew once more"), CLASS-CONTINUATION-PLAN.md:76 and :148 and follow-up A17 (POST-CLASS-FOLLOW-UPS.md:73) name a fourth option: delete everything, the stack, the snapshots, the keys and the bucket, for **about $0 a month**. Members' data ends, after each has had an export or a confirmed deletion. That breaks "Keep everyone by default" (Victor, 2026-11-15) and notice v2's "accounts, apps and data continue", and deleting a key or a final snapshot cannot be taken back (APP-216.md:54). It saves $15–20 a month over parking. This memo does not offer it: it happens only on Victor's own word, as a new decision that replaces his Nov 15 one, with a notice to members first.

## 4. A18: the cheaper equivalents for production

These are choices for the production shape, not for the beta (APP-216.md:33-40; POST-CLASS-FOLLOW-UPS.md:74). Savings are the audit's; the trade-offs are read against this repository.

| # | Change | Saves a month | What it costs | My recommendation |
| --- | --- | --- | --- | --- |
| 1 | Secrets Manager → SSM Parameter Store SecureString | about $8.40 | No managed rotation, a 4 KB limit per value on the free tier, lower request limits. **Not a stack-only change:** the operator commands call Secrets Manager directly (`ops/promotion/admission.py:187`, `:193`, `get_secret_value` and `put_secret_value`); qualification and preflight bind Secrets Manager ARNs (`app/src/storage/admission_qualification.rs:349-353`; the `*_secret_arn` inputs, `infra/scripts/preflight.py:99-100`; the pattern at `infra/src/stack.ts:163`); the Slack secret is injected by JSON key (`stack.ts:368-369`), which ECS does only for Secrets Manager, so it becomes two parameters; and RDS creates its credential in Secrets Manager (`stack.ts:212`, used at `:459`), so that one stays. Operator code, app qualification and the ARN patterns change and are reviewed again. | **Consider it when production is built**, not before: $8.40 a month, less the secrets that stay, against a re-review of operator and qualification code. Not a settled line. |
| 2 | One KMS key for the per-environment configuration secrets; keep the per-organization keys | $1 per key folded | One key policy guards all configuration secrets instead of one each. Tenant isolation is untouched. | **Take it.** |
| 3 | fAuth's own RDS micro → a database on the main instance | about $14 | VPC peering; sign-in and the product share one failure, one maintenance window and one restore. A product restore would roll sign-in back too. | **No.** $14 buys a separate failure domain for sign-in. |
| 4 | One EC2 host with Caddy instead of Fargate plus the load balancer | about $75 (about $100 → about $25) | No rolling deploys. One host, one zone. OS patching becomes ours. The promotion pipeline, the scheduled stop, the deny-all revision (runbook §6) and the alarms are all built on ECS and the load balancer and would be rebuilt. AWS WAF would need CloudFront in front of the host, or #5. | **No, for now.** $900 a year does not pay for rebuilding and re-reviewing the delivery pipeline. Revisit when the bill, not the pipeline, is the constraint. |
| 5 | Cloudflare's free plan in front instead of AWS WAF | $7.20 | A second vendor terminates TLS and sees every request in clear. The zone's nameservers move to Cloudflare. The security-events stack (runbook §11.7) reads WAF logs and would be replaced. | **No.** $7.20 does not justify a new party in the data path of a product whose promise is who can see the data. |
| 6 | fAuth host on `t4g.small` | about $1.50 | Needs the arm64 image build. | Take it when the image builds; FormaStack's call. |
| 7 | Reserved instances or Savings Plans | a share of compute and RDS | A one-year commitment to a shape. | Only after production has run a month in its settled shape. |

With 1 and 2, the readiness digest and the task size (APP-216 parts 1 and 2), production in the Fargate shape is **about $165–185 a month (derived)**, up to $8 more if row 1 is not taken; adding 3 gives about $150–170; adding 4 and 5 gives about $90–100. These are production alone; the parked beta adds $15–20. Every row is money and a vendor or guarantee choice, so every row is Victor's; the last column is only my advice.

## 5. Recommendation

**Choose B: renew once, to 2027-02-15T14:00Z.** In order of weight:

1. **It is the only option that keeps the Nov 15 decision as the members read it.** They were told their accounts and apps continue. A parks the service six weeks after that notice; C moves them to a new address on a schedule that leaves no time to rehearse the move.
2. **C is not ready and has no customer yet.** No production code exists, the budget model assumes a stop, and D13.7 itself ties the separate account to the first paying customer. Building it against a Jan 14 deadline trades the review depth this pipeline was built for against a date nobody outside set.
3. **It is cheap to be wrong.** B costs about **$177–200 more than parking, through February**. If use turns out to be nil, the beta is parked on Feb 15 and that is the whole loss. Parking a beta people were using is harder to take back.
4. **It uses a mechanism already exercised**: the expiry renewal before release B, and the same again before release H, whose result is known by Dec 10. Its one release can carry the task-size saving.

**What B must not become:** a monthly habit. So, with it:

- **Build and rehearse park and unpark in January** (APP-216 part 3). Every option ends with the beta parked: A on Jan 15, B on some later stop, C at cutover. Today the procedure is unwritten and contradicts itself (§3.A).
- **Decide the production shape now, on paper** (§4), and open the production ADR, but build it only when public sign-up or the first paid plan has a date. That date, not Jan 15, is what production is for.
- **Replace the stop for a standing free plan.** The 18-hour-a-release stop belongs to a trial. If the beta is to stay up past Feb 15 without production, the February decision should be a standing budget and alarm in place of an expiry, as an ADR-019 successor, not a third renewal.

**The condition that changes this to A.** Read `/admin` on Dec 29. If fewer than 3 of the 25 members signed in between Dec 14 and Dec 28, park on Jan 15 and tell them how to ask for it back. Below that, $200 buys nothing anybody uses. The threshold is my call and Victor may set another.

## 6. What Victor must decide

It is his money and, for A, his own locked decision. Nothing below is decided by this memo.

1. **A, B or C**, by 2027-01-01. If B, a yes in December lets the pins be written and reviewed early. They merge only after release H has executed and its packet's stop reads `2027-01-15T14:00:00Z`, never between H's `expiry_renewal` apply and H's merge (§3.B, Work): merged sooner they refuse H's renewal and the beta stops on Dec 11.
2. **If B: the money, which includes two ledger ceilings.** January as a whole month, about $195–210 billed, reserved as about $175 GenUI / $213 project (17449 / 21249 cents): this replaces the 12000 / 15800 he confirmed for half a month. February to the 15th, about $100 billed: the new `MONTHS` entry `2027-02` at **11600 / 15400 cents**, about $116 / $154. Both ceilings are his to confirm, as ADR-019:46 and `month_renewal.py:35-36` say ("the ceiling Victor confirms at apply"); the figures here are proposals. The AWS Budget stays 248 for January.
3. **Whether the use threshold applies** (fewer than 3 of 25 active Dec 14–28 → park), or another number, or none.
4. **If A: whether parking fits "Keep everyone by default"**; how long the snapshots and keys are kept; whether fAuth's host and database are parked with it (FormaStack's resources, §3.A; without them the parked state is about $47–52, not $15–20); and whether the parked page may cost $24 a month on the load balancer or goes to a static page for cents (§3.A).
5. **If C: the account** (same account first, as D13.7 says, or an own account now); **the monthly budget for two environments**; **the hostname**; whether production gets its own fAuth; and each row of §4.
6. **The message to members**, sent by him as the organization's owner at least a week before Jan 15, so by **Jan 8** (APP-232's third acceptance test). It is an outside action; the draft comes with the option's ticket.

Not his, and made here or in the option's ticket: the February stop date and its release window, the `RENEWED_EXPIRY` value that follows from that date, the rule for when the pins merge, the operator order, the static-page design, the ticket breakdown. The `MONTHS` ceilings are money and are his (item 2). Tearing down (§3.D) is his alone and is not offered.

## 7. Dates

| When (UTC) | What |
| --- | --- |
| 2026-12-10 02:00 | Release H must have executed. Otherwise the beta stops 2026-12-11 02:00 and none of this applies. Until H has executed and its packet's stop reads 2027-01-15T14:00:00Z, the February pins stay off `main` (§3.B). |
| After H has executed | B: the earliest the February pins (`RENEWED_EXPIRY`, `MONTHS` `2027-02`, their tests) may merge. They must be on `main` before the Jan 2–9 operator steps. |
| 2026-12-29 | Read `/admin` for Dec 1–28 and the cost with the digest live; fill the amendment's slots. |
| 2027-01-01 | Victor's decision; the ADR-013 amendment is applied; the option's ticket opens the same day. |
| 2027-01-01 14:00 | The first moment a release may reserve a Feb 15 14:00 stop (45-day bound). |
| 2027-01-02 | The first day `reconcile observe` can read January. |
| 2027-01-05 to 01-09 | B: execute the renewal release. A: the park rehearsal passes. |
| 2027-01-08 | Members told what happens on Jan 15. |
| 2027-01-14 14:00 | The last moment a renewal release may execute, 18 hours earlier for each extra release since H. An operating rule (a day before the live stop, ADR-019:57); no code enforces it (§3.B). |
| 2027-01-15 14:00 | The stop. A: park that day or the next. |
| 2027-02-01 | B: the next decision is due. |
| 2027-02-15 00:00 | The entitlement extension ends; extend first if anything runs on. |
| 2027-02-15 14:00 | B: the stop. |

## Appendix: ADR-013 amendment, draft (not applied)

To be appended to [ADR-013](../architecture/ADR-013-REPOSITORY-AND-DELIVERY.md) on the day Victor decides, with the bracketed parts filled and the two options not chosen removed. Written for the recommended option; the other two follow.

> ## Amendment [date, by 2027-01-01]: what runs after the Jan 15 stop (APP-232)
>
> Victor, [date]: "[his words]". This amends D13.7 and settles follow-up A17. The inputs: the December reconcile recorded [$…] for the project against the 21249-cent model; the beta measured [$… a day] with the readiness digest live; between Dec 1 and Dec 28, [n] of 25 members signed in, [n] apps exist and [n] AI calls were made (`/admin`); the app builder is [state]. The memo is [APP-232-PRODUCTION-MOVE-DECISION.md](../planning/APP-232-PRODUCTION-MOVE-DECISION.md).
>
> **Decision: the beta is renewed once, to 2027-02-15 14:00 UTC.** One release executes between Jan 2 and Jan 14 14:00 UTC with the pins of ADR-019 amendment 3 (`RENEWED_EXPIRY` `2027-02-16T08:00:00Z`; `MONTHS` gains `2027-02` at [11600 / 15400] cents, the ceiling Victor confirmed on [date]). The pins were merged on [date], after release H executed on [date] with a packet stop of 2027-01-15T14:00:00Z. The caps stay 21000 / 24800. January is a whole month: about $[195–210] billed, 17449 / 21249 cents reserved, which Victor confirmed on [date] in place of the half-month 12000 / 15800 of ADR-019 amendment 2. February to the stop: about $[100] billed, 11528 / 15328 reserved. Members see no change on Jan 15. Their entitlements are extended past 2027-02-15T00:00Z before anything runs beyond it.
>
> **D13.7 is amended as follows.** Production remains a second stack promoted by digest, and is still not created: it is built when public sign-up or the first paid plan has a date, not for the class members' free plan. When it is built it keeps Fargate and the load balancer and AWS WAF, takes one KMS key for configuration secrets, and keeps fAuth's database separate [each as Victor decides, memo §4]. Secrets stay in Secrets Manager; SSM Parameter Store is weighed when production is built, since it changes operator commands and qualification as well as the stack (memo §4 row 1). It needs its own budget plan without an automatic stop, recorded in its own ADR before any resource exists. The account rule of D13.7 stands: the same account first, a separate account before the first paying customer.
>
> **The beta's end state is "parked", and it is rehearsed before it is needed.** Final snapshots, the instances, the load balancer and the WAF deleted, the keys, the bucket and the snapshots kept until Victor says otherwise, "The class beta has ended" served from a static page on the same hostname, about $15–20 a month with fAuth's host and database parked by FormaStack [or about $47–52 with fAuth left running]. The procedure and its unpark are APP-216 part 3 and pass on a scratch stack by [date].
>
> **Next decision by 2027-02-01:** park on Feb 15, or replace the trial's expiry with a standing budget (an ADR-019 successor). A third renewal by this mechanism is not planned.
>
> The work is [ticket], opened today.

If **park** is chosen, the decision paragraph reads:

> **Decision: the beta is parked after the Jan 15 14:00 UTC stop.** On [Jan 15 or 16] the operator runs the park procedure rehearsed on [date] (APP-216 part 3): a final snapshot of the stack's database, the instance, the load balancer and the WAF deleted, fAuth's host stopped and fAuth's database snapshotted and deleted by FormaStack after the check that nothing else uses `auth-staging` [or: fAuth left running], the keys, the bucket and the snapshots kept until [date or "Victor says otherwise"]. `beta.getforma.dev` answers "The class beta has ended" from [a static page / the load balancer's fixed response]. January costs about $[105–110]; February and each later month about $[15–20 / 40–45 / 47–52]. Members keep their data and lose the service; they were told on [date, by Jan 8]. A deletion request is honoured inside its 30 days by an unpark. D13.7 is otherwise unchanged.

If **production** is chosen:

> **Decision: `GenuiProduction` is created.** It runs in [account] at [hostname] under a budget of $[…] a month for both environments, with [its own / the shared] fAuth and the shape of memo §4 as Victor chose it. It receives the digests of the beta release of [date]. The beta is renewed once to 2027-02-15 14:00 UTC as the bridge (ADR-019 amendment 3), the data moves by the rehearsed procedure of [ticket], and the beta is parked after the cutover. January costs about $[…], February about $[…]. Members get a new address and sign in once more; they are told by [date]. D13.7's "not created" is replaced by this paragraph, and its account rule [stands / is replaced by "its own account from the start"].
