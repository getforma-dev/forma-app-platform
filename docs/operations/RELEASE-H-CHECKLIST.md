# Release H operator checklist (renewal to Jan 15, schema 25 → 26)

The steps Victor runs to move the beta's automatic stop from **2026-12-11T02:00:00Z** to **2027-01-15T14:00:00Z** and to ship migration 0026. It is the runnable form of [CLASS-CONTINUATION-PLAN §2.5, §4.2 items 5–9 and §5](../planning/CLASS-CONTINUATION-PLAN.md) and of [runbook §2.1](TRIAL-RUNBOOK.md#21-renewal-to-jan-15-before-release-h-dec-29) (the same commands as the Nov renewal in runbook §2). Written 2026-12-02 against `main` `9e5ccd77`, which carries the pins of PR #159. Every command name and flag below was checked against that code ([Appendix B](#appendix-b-how-the-commands-were-checked)); the state the steps start from was read the same day ([Appendix A](#appendix-a-state-read-on-2026-12-02)).

Where this checklist and runbook §2.1 differ, this one is right; the three differences are listed in [§7](#7-where-this-differs-from-runbook-21).

## At a glance

| Step | What | Who | Writes | Undo |
| --- | --- | --- | --- | --- |
| 0 | Prerequisites, the window, today's state | anyone (read-only) | nothing | – |
| 1 | Reconcile December (`reconcile observe`, `apply`) | **Victor: money** (the assessment) | one ledger month, one receipt; about $0.02 of Cost Explorer | none: recorded money never goes down |
| 2 | Reserve January (`month_renewal`, plan then apply) | **Victor: money** (the January reservation, $120 / $158 ceiling) | one ledger month, one receipt | none; a re-run re-assesses, never lower |
| 3 | Renew the canonical expiry (`expiry_renewal`, plan then apply) | Victor, or the operator agent on his word for this step | one config field, one receipt | `--revert` |
| 4 | `PROMOTION_ENABLED` true, merge the record PR, approve the packet, `PROMOTION_ENABLED` false | **Victor: outside actions** | the release | before approval: reject, fence, `maintenance abandon`; after: BETA-PROMOTION's failure sections |
| 5 | `extend-entitlement --all-active --until 2027-02-15T00:00:00Z` | Victor, or the operator agent on his word for this step | entitlement dates, one audit event per changed member | none: it only moves dates later |
| 6 | Dec 12 and Jan 1 items | Victor | nothing on Dec 12 | – |

No agent holds a standing permission for any step here ([runbook header](TRIAL-RUNBOOK.md): "Every step below is Victor's"; its section 11 list does not include release H). "On his word" means Victor says so for that step, that day.

## 0. Prerequisites and the time window

### 0.1 The window

All times UTC. The class's local evening of Dec 2 is already Dec 3 UTC.

| Limit | Value | Why |
| --- | --- | --- |
| Earliest | passed (Dec 2) | `reconcile observe` needs a completed December day (`reconcile.py:39`); the 45-day bound admits a Jan 15 14:00Z stop from Dec 1 14:00Z (`infra/scripts/preflight.py:92`, `:374`) |
| **Release H executed by** | **2026-12-10T02:00:00Z** | 24 hours before the live stop. The plan's rule (§2.5). Do not run the release inside the last 24 hours |
| Live stop | 2026-12-11T02:00:00Z | The expiry schedule scales both services to zero; only the next successful release restarts them |
| Steps 1 → 4 | **within 24 hours**, counted from step 1's `reconcile apply` | Preparation, the execution recheck and activation each require every month the new window touches to be reconciled within 24 hours (`preflight.py:447`, called at `runner.py:233`, `:380`, `:441`) |
| Step 1 observe → apply | within 1 hour, on the same UTC day | `reconcile.py:55`; apply repeats the query, whose end date is today's UTC date, and requires it equal (`:40`, `:116-118`) |
| Approval | not between 05:00 and 05:45 | The RDS backup window is 05:10–05:40; a refused snapshot leaves beta serving and costs a new merge |
| Last day to start step 1 | **Dec 8** | Leaves Dec 9 for one full retry before the Dec 10 02:00Z limit |

Release F took 49 minutes from merge to the approval request and 9 minutes to execute ([record](../../evidence/APP-225/release-2026-11-15.md)). Plan steps 1–3 for one sitting of about an hour, then the merge straight after; do not leave a night between step 3 and the merge.

What the code itself enforces, so nothing here is a surprise:

- After step 3, `prepare`'s 24-hour refusal (`runner.py:227-228`, "reviewed renewal required before expiry") is measured against the **new** stop, so it does not fire on Dec 10. The Dec 10 02:00Z limit is the plan's margin, not a code refusal. The real cliff is the live stop.
- Without step 3 (or after a `--revert`), the next release would stop at 2026-12-10T08:00Z and `prepare` refuses from **2026-12-09T08:00:00Z**. A reverted renewal is therefore not a way to buy time.

### 0.2 What must be true before step 1

1. **PR #163 (migration 0026) is merged to `main`** after its review reads GO, with `PROMOTION_ENABLED` false. The merge promotes nothing while the variable is false (`.github/workflows/beta-promote.yml:19`). After it, any promotion refuses until the record of item 2 exists ([BETA-PROMOTION "Schema releases"](../pitch/BETA-PROMOTION.md#schema-releases)).
2. **The release-H record PR is open, reviewed and green, not merged.** It follows PR #155 (release F): `ops/promotion/schema-release.json` with `from` version 25 and `to` version 26 and their four digests, the same values pinned in `ops/promotion/schema_release.py` (`REVIEWED_SCHEMA_RELEASE`), and `evidence/<ticket>/SCHEMA-RELEASE.md`. Its own `expires_at_utc` must be later than the planned approval. The digests are computed on `main` after item 1, so the record cannot be written before PR #163 merges; 0026 is still changing, which is why this checklist names no digest.
3. **A `main` checkout at or after `9e5ccd77`** with its own venv (`just setup`, or the runtime venv alone). The commands read the checkout: an older one plans the spent December pin. Run them **from the repository root, without `-I`** (`python -I` drops the current directory and fails with `No module named 'ops'`).
4. **An operator identity, not a workflow role**: `aws sts get-caller-identity` shows `arn:aws:iam::877573132739:user/...` (or an assumed role that is not the prepare, execute or execution role; `expiry_policy.py:28-38`). Region `us-east-1`.
5. **Beta healthy and idle**: `curl -sS -o /dev/null -w '%{http_code}\n' https://beta.getforma.dev/health/ready` prints `200`, and `maintenance inspect` (§0.5) prints `"active": null`. Step 3 reads the live boundary and refuses on drift or an unsettled service.

If PR #163 is not GO by **Dec 8**, stop and decide the vehicle: the renewal needs a release that changes a runtime path (a documentation-only merge does not promote, `beta-promote.yml:56-57`), and the entitlement extension then waits for the 0026 release. Students' entitlements lapse on **Dec 28**, so that later release must land before then, preceded by steps 1–3 again or it takes 18 hours off the Jan 15 stop. This is an open item for Victor, not something the checklist decides.

### 0.3 Environment

The runbook's variables, unchanged, and where each value comes from:

```sh
cd <the main checkout>
export PY=app/runtime/.venv/bin/python
export REPO=getforma-dev/forma-app-platform
export AWS_REGION=us-east-1
# The two GitHub environment variables of `beta` and `beta-plan` (gh variable list --repo $REPO --env beta):
export PROMOTION_STATE_BUCKET=forma-beta-promotion-877573132739-us-east-1
export PROMOTION_STATE_PREFIX=beta
# Your private operator directory, the one that holds trial/reconcile-*.json from November. Any 0700 directory outside the repository works.
export PRIVATE_RECONCILIATION=<private directory>
umask 077; mkdir -p "$PRIVATE_RECONCILIATION/trial"; export TRIAL="$PRIVATE_RECONCILIATION/trial"
# The trial organization (step 5):
export TRIAL_ORG=$(aws cloudformation describe-stacks --stack-name GenuiSyntheticFoundation \
  --query "Stacks[0].Parameters[?ParameterKey=='CleanTrialOrganizationId'].ParameterValue" --output text)
```

Output files are created new (mode 0600) and never overwritten. A second attempt needs a new name: add `-2`. A file left by a refused attempt holds `{"status": "refused-or-outcome-unknown", ...}`; keep it.

### 0.4 What a refusal looks like, and how to read its reason

`reconcile`, `month_renewal` and `expiry_renewal` print **one fixed line** on any refusal and exit 1; the reason is not printed and is not in the output file (`reconcile.py:181`, `month_renewal.py:184`, `expiry_renewal.py:168`):

```
Reconciliation refused or write outcome unknown. Inspect private evidence and canonical state before retry.
Month renewal refused or write outcome unknown. Inspect the immutable intent and canonical state before retry; nothing was repeated.
Expiry renewal refused or write outcome unknown. Inspect the immutable intent and canonical state before retry; nothing was repeated.
```

Any of these lines means **stop**. Then:

1. Run `maintenance inspect` (§0.5). If `revision` and `state_sha256` are unchanged from before the command, nothing was written. If they changed after an `--apply`, the write landed and only the readback failed: do not repeat the apply; continue from the new hash.
2. For a refused **plan** of step 2 or 3, read the reason by calling the same read-only `plan()` the command calls. It writes nothing; the last line of the traceback is the reason:

   ```sh
   HASH=<the state hash you passed> $PY - <<'EOF'
   import os
   from ops.promotion import expiry_renewal, month_renewal
   from ops.promotion.aws import AWS
   from ops.promotion.runner import Runner
   from ops.promotion.state import Store
   aws = AWS()
   runner = Runner(aws, Store(aws.client('s3'), os.environ['PROMOTION_STATE_BUCKET'], os.environ['PROMOTION_STATE_PREFIX']))
   # Step 3 (add True as a third argument for a --revert plan):
   print(expiry_renewal.plan(runner, os.environ['HASH'])[0]['public'])
   # Step 2 instead:
   # print(month_renewal.plan(runner, os.environ['HASH'], month_renewal.read(os.environ['TRIAL'] + '/january.json'))[0]['public'])
   EOF
   ```

   Checked on 2026-12-02 with a wrong hash: it ends `ops.promotion.state.Refused: state changed since operator review`.
3. Match the reason in the step's refusal table. A reason not in the table: stop and ask; do not change a number to get past it.

### 0.5 Read the state (read-only, repeat before every hash-bound command)

```sh
$PY -m ops.promotion.maintenance inspect --state-bucket "$PROMOTION_STATE_BUCKET" --state-prefix "$PROMOTION_STATE_PREFIX"
```

Reads one S3 object. Prints `{"state_sha256": "<64 hex>", "revision": N, "active": null}`. On 2026-12-03T03:03Z: revision 10526, `active` null. `active` not null means a promotion holds the lock: stop ([BETA-PROMOTION "Deployment state and failures"](../pitch/BETA-PROMOTION.md#deployment-state-and-failures)).

## 1. Reconcile December (Victor: money)

**Reads** Cost Explorer for Dec 1 to the last completed UTC day (twice, about $0.01 each) and the canonical state. **Writes** December's ledger entry (four amounts, a timestamp, the basis text) and one immutable receipt `promotions/reconciliation-<uuid>/assessment.json`. It changes no window, cap, expiry or AWS resource. This starts the 24-hour clock.

```sh
$PY -m ops.promotion.reconcile observe --state-bucket "$PROMOTION_STATE_BUCKET" --state-prefix "$PROMOTION_STATE_PREFIX" \
  --output "$TRIAL/observe-h.json"
```

Expected: `{"status": "observed"}`. Copy the template out and read the bill:

```sh
$PY -c "import json,sys; t=json.load(open(sys.argv[1]))['assessment_template']; print(json.dumps(t, indent=1))" \
  "$TRIAL/observe-h.json" > "$TRIAL/assessment-h.json"
cat "$TRIAL/assessment-h.json"
```

The template reads `"month": "2026-12"`, the two hashes, `"account_total_usd": "<month to date>"`, `"rationale": ""`, `"billing_lag_and_query_cost_covered": false` and the amounts as recorded today: `prior_extra_spend_cents` 0, `variable_reserve_cents` 1500, `auth_spent_or_reserved_cents` 3800, `unallocated_cents` 0.

Edit `$TRIAL/assessment-h.json`, three things only:

1. `rationale`: one line, 40 to 600 characters, saying what the total is and why the reserves cover it.
2. `billing_lag_and_query_cost_covered`: `true`, once you have judged it so.
3. `amounts`: keep each, or raise it. Never lower one; leave the two hashes, the month and `account_total_usd` as written.

**The judgment.** `account_total_usd` is the whole account through the last completed day. The model's pace is about **$6.90 per completed day** ($6.86 by the December reservation, $6.95 by the 2026-11-15 audit). A total near that pace needs no raise. A total well above it (more than about $8 a day): stop and find the cause before any release.

**The one-way door.** A recorded amount can never be lowered (`reconcile.py:92`), and `reconcile apply` checks December only against the **live** window, not against release H's. Release H's December reservation is 5589 (retained core) + about 10389 (compute to Jan 1, read 2026-12-03) + `prior_extra_spend_cents` + `variable_reserve_cents`, against the 21000 cap. So before you apply:

> `prior_extra_spend_cents` + `variable_reserve_cents` must stay at or under **5000** (the exact bound on 2026-12-03 is 5022: 3522 above today's 0 + 1500).

Above that, `reconcile apply` still succeeds, step 3 then refuses `budget exceeded for 2026-12`, and the only way forward is a cap raise (a code constant merge, then `reservation_cap`; ADR-019). If the bill says December needs more than $35 of extra spend, **stop before applying** and take the cap decision first.

Apply within the hour, on the same UTC day:

```sh
$PY -m ops.promotion.reconcile apply --state-bucket "$PROMOTION_STATE_BUCKET" --state-prefix "$PROMOTION_STATE_PREFIX" \
  --observation "$TRIAL/observe-h.json" --assessment "$TRIAL/assessment-h.json" --output "$TRIAL/reconcile-h.json"
```

Expected: `{"status": "reconciled"}`. The file holds `"month": "2026-12"`, `"windows_preserved": 44` and the `ledger_sha256` step 2 needs:

```sh
$PY -c "import json,sys; print(json.load(open(sys.argv[1]))['ledger_sha256'])" "$TRIAL/reconcile-h.json"
```

Note the time: **T0**. Everything through the end of step 4's execution happens before T0 + 24 h.

| Reason behind the refusal line | Cause | Do |
| --- | --- | --- |
| `no completed day in this month; use reviewed month renewal` | It is the 1st (UTC) | Not possible from Dec 2 |
| `fresh billing observation required` | More than an hour since `observe` | `observe` again to a new file, new assessment |
| `fresh AWS billing response differs; inspect it and reassess` | The bill moved between the two reads, or `observe` and `apply` straddled 00:00 UTC | Same |
| `assessment is stale or bound to different evidence` | A hash was edited, or the state changed since `observe` | Same |
| `operator must assess the observed account total, billing lag and query cost` | The flag is still `false`, or `account_total_usd` was edited | Fix the assessment file under a new name |
| `a substantive single-line reserve assessment is required` | Rationale under 40 or over 600 characters, or it has a line break | Same |
| `cannot reduce recorded money or exceed the existing cap` | An amount below the recorded one, or not an integer | Same |
| `deployment or recovery holds the canonical lock` | A promotion is active | Stop; §0.5 |
| `window identity already has different deployment inputs; do not overwrite an unknown outcome` | Step 3 was already applied and no release has consumed it | `--revert` (step 3), then start again at step 1 |
| `budget exceeded for 2026-12; ...` | December does not fit even the live window | Stop: a cap decision (ADR-019), not a different number |

**Undo:** none. The entry is evidence; a later `reconcile` refreshes it and may only raise it.

## 2. Reserve January (Victor: money)

This is the January reservation: the forward ledger entry for `2027-01`, with the ceiling **12000 cents GenUI / 15800 cents project** ($120 / $158) pinned in `MONTHS` (`ops/promotion/month_renewal.py:46`; ADR-019 amendment 2). No billing data exists for a month not begun, so the entry is Victor's forward reservation.

**Reads** the canonical state and the caller identity. **Writes** `ledger.months["2027-01"]` and one receipt `promotions/month-renewal-<state hash>-2027-01/intent.json`. It changes no window, cap, expiry or AWS resource.

Write `$TRIAL/january.json`, with the `ledger_sha256` printed at the end of step 1 (the digest **after** `reconcile apply`; the one in the assessment template is the pre-apply digest and refuses):

```json
{"month": "2027-01", "ledger_sha256": "<ledger_sha256 from $TRIAL/reconcile-h.json>",
 "rationale": "January forward reservation for the class continuation through the Jan 15 stop: no billing data yet; reserves cover probes, logs, secrets and billing lag.",
 "amounts": {"prior_extra_spend_cents": 0, "variable_reserve_cents": 1500, "auth_spent_or_reserved_cents": 3800, "unallocated_cents": 0}}
```

Inspect (§0.5), then plan, read, and apply against the same hash:

```sh
$PY -m ops.promotion.month_renewal --state-bucket "$PROMOTION_STATE_BUCKET" --state-prefix "$PROMOTION_STATE_PREFIX" \
  --expected-state-sha256 "<state_sha256 from inspect>" --assessment "$TRIAL/january.json" --output "$TRIAL/month-plan-h.json"
```

Expected plan, every value exact:

| Field | Value |
| --- | --- |
| `status` | `planned` |
| `month`, `created` | `2027-01`, `true` |
| `amounts` | the four you wrote: 0, 1500, 3800, 0 |
| `month_projection.retained_core_full_month_cents` | 5589 |
| `month_projection.release_compute_cents` | 4903 (Jan 1 to the stop, service and broker) |
| `month_projection.release_stop_utc` | `2027-01-15T14:00:00Z` |
| `month_projection.genui_total_cents` | 11992 |
| `month_projection.project_total_cents` | 15792 |
| `trial_ceiling_cents` | `{"genui": 12000, "project": 15800}` |
| `genui_cap_cents`, `project_cap_cents` | 21000, 24800 |
| `windows_preserved`, `windows_changed` | 44, `false` |

The four projection figures were recomputed on 2026-12-02 from the live ledger with the command's own function. If any differs, stop. If they match:

```sh
$PY -m ops.promotion.month_renewal --state-bucket "$PROMOTION_STATE_BUCKET" --state-prefix "$PROMOTION_STATE_PREFIX" \
  --expected-state-sha256 "<same hash>" --assessment "$TRIAL/january.json" --output "$TRIAL/month-result-h.json" --apply
```

Expected: the same fields with `"status": "applied"`, `"revision": N+1` and a new **`state_sha256`**. Step 3 takes that hash.

| Reason | Cause | Do |
| --- | --- | --- |
| `assessment is bound to another ledger` | The pre-apply `ledger_sha256`, or the ledger changed since step 1 | Use the value from `reconcile-h.json` |
| `state changed since operator review` | The hash is not the current state's | Inspect again |
| `only a pinned month is renewed here: 2026-12, 2027-01` | A typo in `month` | Fix the file |
| `the month has begun; reconcile owns it now` | It is January, or `month` is `2026-12` | December is step 1's |
| `a substantive single-line forward-reservation rationale is required` | Rationale length or a line break | Fix the file |
| `retain at least $10 for probes, secrets, storage, logs and requests` | `variable_reserve_cents` under 1000 | Use 1500 |
| `reserve FormaStack lean fAuth at its approved $33-38 figure` | `auth_spent_or_reserved_cents` outside 3300–3800 | Use 3800 |
| `cannot lower recorded money: <field>` | A re-run with a smaller amount | Keep or raise |
| `2027-01 reservation exceeds the 21000/24800 cent caps` | Amounts raised too far | Stop |
| `live window would refuse the updated ledger: window identity already has different deployment inputs; ...` | Step 3 was already applied | `--revert` (step 3), then steps 1 and 2 again |
| `an authenticated operator user or role is required` / `workflow and execution roles cannot change operator policy` | The wrong AWS identity | §0.2 item 4 |

**Undo:** none, and none is needed: the entry reserves a ceiling and spends nothing. A later run re-assesses it (new timestamp, never a lower amount). From Jan 1 the command refuses and `reconcile` owns the month.

## 3. Renew the canonical expiry

**Reads** the state, the caller identity, the live stack, task definitions and services (twice), and the stack's change sets. **Writes** one field, `live.config.deployment_expires_at_utc`, and one receipt `promotions/expiry-renewal-<state hash>-2027-01-16T080000Z/intent.json`. It changes no AWS schedule, stack parameter, reservation or cap: the beta's stop stays 2026-12-11T02:00:00Z until release H supersedes it. The pin is `RENEWED_EXPIRY = '2027-01-16T08:00:00Z'` (`ops/promotion/expiry_renewal.py:36`).

```sh
$PY -m ops.promotion.expiry_renewal --state-bucket "$PROMOTION_STATE_BUCKET" --state-prefix "$PROMOTION_STATE_PREFIX" \
  --expected-state-sha256 "<state_sha256 the month apply printed>" --output "$TRIAL/expiry-plan-h.json"
```

Expected plan:

| Field | Value |
| --- | --- |
| `status`, `operation` | `planned`, `renew-canonical-expiry` |
| `before_expiry` | `2026-12-11T02:00:00Z` |
| **`after_expiry`** | **`2027-01-16T08:00:00Z`** |
| `live_stop_unchanged` | `2026-12-11T02:00:00Z` |
| `shortening_hours` | 18 |
| **`next_release_expiry`** | **`2027-01-15T14:00:00Z`** |
| `cost_by_month["2026-12"]` | `genui_total_cents` about 17478 and `project_total_cents` about 21278, plus whatever step 1 raised; both under the caps |
| `cost_by_month["2027-01"]` | `genui_total_cents` 11992, `project_total_cents` 15792 |
| **`genui_cap_cents`, `project_cap_cents`** | **21000, 24800** |
| `windows_preserved` | 44 |
| `ledger_changed`, `live_parameters_changed` | `false`, `false` |

The December figure is release H's own reservation, projected and discarded; it moves by a few cents with the hour of the day. Apply only if `after_expiry`, `next_release_expiry` and the caps read exactly as above:

```sh
$PY -m ops.promotion.expiry_renewal --state-bucket "$PROMOTION_STATE_BUCKET" --state-prefix "$PROMOTION_STATE_PREFIX" \
  --expected-state-sha256 "<same hash>" --output "$TRIAL/expiry-result-h.json" --apply
```

Expected: the same fields with `"status": "applied"`, `"revision": N+1` and a new `state_sha256`. Go straight to step 4.

| Reason | Cause | Do |
| --- | --- | --- |
| `next release would refuse: ledger must be reconciled within the last 24 hours` | Step 1 or step 2 is more than 24 hours old | Steps 1 and 2 again, then this |
| `next release would refuse: missing reconciled ledger month 2027-01` | Step 2 was planned, not applied | Apply step 2 |
| `next release would refuse: budget exceeded for 2026-12; ...` | Step 1 recorded too much (the one-way door) | **Stop.** A cap decision (ADR-019), not a different number here |
| `next release would refuse: expiry must be 10 minutes to 45 days in the future` | Before Dec 1 14:00Z | Not possible now |
| `canonical config already differs from its window; inspect or --revert` | The renewal is already applied | Inspect; go to step 4, or `--revert` |
| `live window is not the ledger head` | A prepared release superseded the window | Stop; §0.5 and BETA-PROMOTION |
| `live parameters and the ledger window disagree on the expiry` | State inconsistency | Stop |
| `canonical policy caps differ from the code caps` | An old checkout | Use `main` at or after `9e5ccd77` |
| `live stack parameters drifted`, `pending change set requires explicit reconciliation`, a service not settled | The live boundary is not the reviewed one | Stop; beta must be healthy and untouched |
| `state changed since operator review` | The hash is not the month apply's | Inspect again |

**Undo: `--revert`.** It puts the config back to the window's recorded expiry (2026-12-11T02:00:00Z), with its own receipt. Inspect for the current hash, then plan and apply with new output names:

```sh
$PY -m ops.promotion.expiry_renewal --state-bucket "$PROMOTION_STATE_BUCKET" --state-prefix "$PROMOTION_STATE_PREFIX" \
  --expected-state-sha256 "<hash from inspect>" --output "$TRIAL/expiry-revert-plan-h.json" --revert
$PY -m ops.promotion.expiry_renewal --state-bucket "$PROMOTION_STATE_BUCKET" --state-prefix "$PROMOTION_STATE_PREFIX" \
  --expected-state-sha256 "<same hash>" --output "$TRIAL/expiry-revert-result-h.json" --revert --apply
```

Expected plan: `"operation": "revert-expiry-renewal"`, `"before_expiry": "2027-01-16T08:00:00Z"`, `"after_expiry": "2026-12-11T02:00:00Z"`, `"next_release_expiry": null`, `"cost_by_month": null`. It refuses `nothing to revert: the canonical config does not hold the renewed expiry` if step 3 was never applied or a release already consumed it.

**When to revert.** While the config is renewed and no release has consumed it, `reconcile apply` and `month_renewal` both refuse (`preflight.py:397`). So if release H will not execute before T0 + 24 h, the order is: `--revert`, then steps 1, 2 and 3 again the next day. There is no "repeat steps 1–3" without the revert. A revert is never the last move: after it, steps 1–3 run again on any day inside the limits of §0.1.

## 4. Promote release H (Victor: outside actions)

Three things here are Victor's alone: the repository variable, the merge that promotes, and the approval of the packet.

1. **Check the scan first.** If `main` carries new scanner findings, preparation refuses `new scan findings require separately reviewed disposition` before the approval: [runbook §8](TRIAL-RUNBOOK.md#8-scan-disposition-renewal-if-a-preparation-refuses-on-new-findings). That detour takes longer than the window; if it happens, `PROMOTION_ENABLED` false, the 65-minute fence, `maintenance abandon`, then `--revert` (step 3) and start again once the disposition is merged.
2. **Enable and merge**, immediately one after the other:

   ```sh
   gh variable set PROMOTION_ENABLED --body true --repo $REPO
   gh variable list --repo $REPO | grep PROMOTION_ENABLED        # PROMOTION_ENABLED  true
   gh pr merge <the release-H record pull request> --merge --repo $REPO
   gh run list --repo $REPO --workflow beta-promote.yml --limit 1
   ```

   The run waits for every required push workflow, builds and qualifies the images, prepares, then stops at **Review deployments** for the `beta` environment; GitHub notifies the reviewer. Release F reached that point 49 minutes after the merge. Do not re-check by hand in between.
3. **Read the preparation summary** (the `prepare` job's log prints it as one JSON object). Approve only if all of these hold:

   | Field | Must read |
   | --- | --- |
   | **`expires_at_utc`** | **`2027-01-15T14:00:00Z`** |
   | `review.schema_release` | `{"from_version": 25, "to_version": 26, "spec_sha256": <the record file's hash, as in its SCHEMA-RELEASE.md>}` |
   | `review.schema_version` | 25 |
   | `review.preserved.schema` | `false` |
   | `review.sequence` | starts with `snapshot database`; has `run reviewed migration` between `verify stopped boundaries` and `activate both services` |
   | `review.scan` | for each of the three roles, `"introduced": 0`; a nonzero count is acceptable only with a committed disposition, its names under `reviewed` |
   | `cost_genui_cents`, `cost_total_cents` | December's: step 3's `cost_by_month["2026-12"]` within a few cents, under 21000 and 24800 |

   **If `expires_at_utc` reads anything else, do not approve.** `2026-12-10T08:00:00Z` means step 3 was not applied or was reverted. Reject the deployment, then the abandon path below.
4. **The packet review**, as for release F: an independent review of the prepared packet reads GO before the approval.
5. **Approve** in the run's **Review deployments**, outside 05:00–05:45 UTC and before T0 + 24 h. Execution: snapshot, stop, change set, migration 0026, activate, health. Beta is down for a few minutes (release F: about 9 for the whole execution). One command waits for the end: `gh run watch <run id> --repo $REPO --interval 120 --exit-status`.
6. **Read back, then close the variable:**

   ```sh
   curl -sS -o /dev/null -w '%{http_code}\n' https://beta.getforma.dev/health/ready     # 200 (the pool requires schema 26, so this is the schema readback)
   gh run view <run id> --repo $REPO --json conclusion                                   # "success"
   gh variable set PROMOTION_ENABLED --body false --repo $REPO
   gh variable list --repo $REPO | grep PROMOTION_ENABLED                                # PROMOTION_ENABLED  false
   aws cloudformation describe-stacks --stack-name GenuiSyntheticFoundation \
     --query "Stacks[0].Parameters[?ParameterKey=='DeploymentExpiresAtUtc'].ParameterValue" --output text     # 2027-01-15T14:00:00Z
   aws cloudformation describe-stacks --stack-name GenuiSyntheticFoundation \
     --query "Stacks[0].Outputs[?OutputKey=='ScheduledExpiryUtc'].OutputValue" --output text                  # 2027-01-15T14:00:00Z
   $PY -m ops.promotion.maintenance inspect --state-bucket "$PROMOTION_STATE_BUCKET" --state-prefix "$PROMOTION_STATE_PREFIX"   # "active": null
   ```

   Set the variable to false whether the run succeeded or not. Record the two expiry readbacks, the run id, the snapshot name (`forma-schema-release-<8 hex>-v26`) and the tag in the release record.
7. **Close out** in a pull request, as release F's close-out did: remove `ops/promotion/schema-release.json`, write `evidence/<ticket>/release-<date>.md`, mark runbook §2.1 done. It promotes nothing (the variable is false).

**Undo and failures.**

| Where it stopped | State | Do |
| --- | --- | --- |
| Preparation refused before the approval | Beta serving, unchanged | `PROMOTION_ENABLED` false. Find the cause. If the fix takes past T0 + 24 h: `--revert` (step 3), then steps 1–3 again |
| Prepared, not approved (wrong stop, a defect found) | Beta serving; the run holds the lock | Reject the deployment or cancel the run, `PROMOTION_ENABLED` false, wait 65 minutes, `maintenance inspect` then `maintenance abandon --expected-state-sha256 <hash>` ([BETA-PROMOTION "Superseding a prepared release"](../pitch/BETA-PROMOTION.md#superseding-a-prepared-release)). Then `--revert` if the release will not be re-merged inside the window |
| Snapshot refused or slow | Beta serving | The same abandon path; merge again |
| Migration failed | **Beta down, lock held** | [BETA-PROMOTION "Schema releases"](../pitch/BETA-PROMOTION.md#schema-releases), "Restoring the previous release after a failed migration". Nothing is retried by hand |
| Succeeded | Schema 26, stop Jan 15 14:00Z | There is no rollback of an executed renewal and none is wanted. Any further release before Jan 15 takes 18 hours off the stop unless steps 1–3 run again before it |

## 5. After the release: extend the entitlements

Plan §4.2 item 9. Every redemption's entitlement is 30 days: Victor's Nov 1 account lapsed on **2026-12-01T20:15Z**, the students' lapse on **Dec 28**. One command moves every active member of the trial organization to **2027-02-15T00:00:00Z** (the stop plus the 30 days the entitlement had) and brings the Nov 1 account back.

**The command is PR #163's and is not on `main` yet.** As of its head `ce53e359` it reads as below. After PR #163 merges, confirm the flags before the window with `$PY -m ops.promotion.admission --help`: the command list must include `extend-entitlement`, with `--until` and `--all-active`. It needs schema 26 live (below it the task refuses `kind_refused`), so it runs only after step 4 succeeds.

**Reads** the state and the stack. **Writes** by running the operator task once in the cluster (a few cents of Fargate): `expires_at` on the active entitlements of active members, and one `entitlement.extended` event per changed member on the operator audit chain. It never moves a date earlier, never touches a revoked membership or entitlement, and advances no epoch.

```sh
$PY -m ops.promotion.maintenance inspect --state-bucket "$PROMOTION_STATE_BUCKET" --state-prefix "$PROMOTION_STATE_PREFIX"
$PY -m ops.promotion.admission extend-entitlement --state-bucket "$PROMOTION_STATE_BUCKET" --state-prefix "$PROMOTION_STATE_PREFIX" \
  --expected-state-sha256 "<state_sha256 from inspect>" --organization "$TRIAL_ORG" --all-active --until 2027-02-15T00:00:00Z \
  --output "$TRIAL/extend-all-h.json"
```

Expected: `{"status": "extended", "organization_id": "<the organization>", "until": "2027-02-15T00:00:00Z", "members": N, "changed": M, "unchanged": N-M, "entries": [{"principal_id": ..., "changed": true, "expires_at": "2027-02-15T00:00:00Z", "expires_before": ...}, ...], "receipts": [...]}`. Check: `members` is the organization's active membership count (the 25 students, the helpers and Victor's accounts), `changed` equals `members` on the first run, and the entry for Victor's Nov 1 principal (`c89d849d…`) shows `"expires_before"` of 2026-12-01 and `"changed": true`.

**The receipt.** `$TRIAL/extend-all-h.json` is the result, and its `receipts` list names the immutable receipt pair the task wrote under the state bucket. Keep the file; record `members`, `changed` and the receipt names in the release record. Then sign in with the Nov 1 account: it must reach the canvas.

Unlike the three ledger commands, `admission` prints its reason: `Admission refused or outcome unknown: <reason>. Inspect private receipts; nothing was repeated.` A refusal by the task reads `extend-entitlement task did not succeed: <code>`.

| Reason or code | Cause | Do |
| --- | --- | --- |
| `kind_refused` | The database is below schema 26 | Step 4 did not complete |
| `until_in_past`, `until_too_far`, `--until must be RFC 3339 UTC to the second, ...` | The date | Use `2027-02-15T00:00:00Z` exactly |
| `organization_inactive` | The organization is suspended | Stop |
| `state changed since operator review` | The hash | Inspect again |
| `refused or outcome unknown` (no reason) | The task's outcome is not known | Do not repeat blindly. Read the receipts; a second run is safe in effect (already-extended members report `"changed": false`) but run it only after reading them |

**Undo:** none exists and none is needed. The command only moves dates later. To end one member's access, use runbook §5 (remove the member).

## 6. Dec 12 (class end) and Jan 1

**Dec 12: nothing to run.**

- **The AI allowance stays 80 calls a day per member.** The switch to 10 a day (APP-231) is `set-allowance`, which needs APP-222 part B (the allowances table); part B is not in release H and ships in a later release. Until then the compiled default 80 holds, bounded by the process cap of 1,000 calls a day and the $1,000 Anthropic organization limit (plan §2.4, §6 Q4). Do not add an environment override: it would be a template change and its own release.
- **The AWS Budget stays 248.** Do not lower it to 118 as the alarm template's description says (plan §4.2 item 11). Read on 2026-12-02: stack `forma-beta-trial-alarms`, `MonthlyBudgetUsd` 248. Readback, no change:

  ```sh
  aws cloudformation describe-stacks --stack-name forma-beta-trial-alarms \
    --query "Stacks[0].Parameters[?ParameterKey=='MonthlyBudgetUsd'].ParameterValue" --output text     # 248
  ```

- **The release carrying part B**, when it comes before Jan 15, takes 18 hours off the stop unless steps 1–3 of this checklist run again before it (the same pin applies again: the config then reads 2027-01-15T14:00:00Z and renews to 2027-01-16T08:00:00Z).

**Jan 1** (plan §4.3 items 12–13; [runbook §2.1 step 5](TRIAL-RUNBOOK.md#21-renewal-to-jan-15-before-release-h-dec-29)): the production-move decision is due (APP-232); the budget amount becomes about 160 (the amount only, never the email); the January `reconcile` on Jan 2 takes over the month from the forward reservation. **Jan 15 14:00Z is a hard stop** unless APP-232 decides a further renewal, executed by Jan 14 14:00Z.

## 7. Where this differs from runbook §2.1

1. **The reason of a refusal is never printed** by `reconcile`, `month_renewal` or `expiry_renewal`. The runbook says "if it refuses with `budget exceeded for 2026-12`"; the terminal shows only the fixed line of §0.4. Read the reason as §0.4 describes.
2. **"Repeat steps 1–3 the next day" needs `--revert` first.** With the config renewed and unconsumed, `reconcile apply` and `month_renewal` refuse on the window binding (`preflight.py:397`; `expiry_renewal.py:11-13` says so for `reconcile`). Checked on 2026-12-02 against the live ledger in memory.
3. **December's amounts are a one-way door before step 3**, bounded at 5000 cents for the two GenUI amounts (§1). The runbook asks to stop only when `reconcile` reports December above the cap, but `reconcile` checks the live window, not release H's.

One reading note: the runbook's "release H must execute at least 24 hours before the live stop (`prepare` refuses a stop within 24 hours)" is right as a rule and wrong as a mechanism once step 3 is applied (§0.1).

## Appendix A: state read on 2026-12-02

Read-only, with the operator identity `user/victor`: `maintenance inspect`, one S3 read of the canonical state, three `describe-stacks`, one `get-schedule` and one public health probe, at **2026-12-03T03:03–03:06Z** (the evening of Dec 2 in class time). No Cost Explorer call was made (it costs money), so December's bill is not in this record. Nothing was planned or applied.

| What | Value |
| --- | --- |
| `maintenance inspect` | `{"state_sha256": "02f9cf0e38784c2d03c83e3d74dd2fcfebe33193d43b3b988421e70a76006d4a", "revision": 10526, "active": null}` |
| Live candidate | `7e6ff359` (release G, notice v2) |
| Policy | schema version **25**; caps 21000 / 24800; `shorten_expiry_hours` 18 |
| Live window | `cc0d78eb-bdaa-4e73-8425-7c756db42f3a`, created 2026-11-16T00:14:54Z, the ledger head; 44 windows in the ledger |
| Expiry | config, live parameter and ledger window all **`2026-12-11T02:00:00Z`** (not renewed) |
| Stack `GenuiSyntheticFoundation` | `UPDATE_COMPLETE`, last updated 2026-11-16T00:26:14Z; `DeploymentExpiresAtUtc` and output `ScheduledExpiryUtc` both `2026-12-11T02:00:00Z` |
| Expiry schedule | `at(2026-12-11T02:00:00)`, UTC, `ENABLED` |
| Months present | `2026-10`, `2026-11`, `2026-12`. **`2027-01` is absent** (step 2 creates it) |
| `2026-12` entry | 0 / 1500 / 3800 / 0, an operator forward reservation of 2026-11-15T13:14:23Z; never reconciled against a bill (step 1) |
| Last reconciliation | `2026-11`, observed 2026-11-15T13:13:26Z |
| Ledger hash | `bdd02ffbbac37adaeea34268cafc19ae49dff7d3ee5c3b8e7303a61ddd5acb09` (changes at step 1) |
| `/health/ready` | 200 |
| `PROMOTION_ENABLED` | `false` (set 2026-11-16T00:31:26Z) |
| Alarms stack budget | `MonthlyBudgetUsd` 248 |

Arithmetic done locally on that ledger with the code's own functions (`preflight.reserve`, `month_renewal.month_projection`), in memory, nothing written:

- January projection: 5589 / 4903 / 11992 / 15792, stop `2027-01-15T14:00:00Z`. It matches step 2's table.
- Release H's reservation with December's amounts as recorded: December 17478 GenUI / 21278 project (retained 5589, compute 10389), January 11992 / 15792, next stop `2027-01-15T14:00:00Z`. Both months fit the caps. December still fits with `prior_extra_spend_cents` at 3000 (20478 / 24278) and stops fitting above 3522.
- With the config set to the renewed expiry and the window unchanged, the refresh validator refuses `window identity already has different deployment inputs; do not overwrite an unknown outcome` (§7 item 2).
- With December as recorded today, the expiry plan would refuse `ledger must be reconciled within the last 24 hours`: step 1 is required, not optional.

## Appendix B: how the commands were checked

At `9e5ccd77`, from the repository root with the locked runtime venv:

| Command | Checked by | Flags confirmed |
| --- | --- | --- |
| `ops.promotion.maintenance inspect` | `--help`, `maintenance.py:441-466`, and one live read-only run | `--state-bucket` (required), `--state-prefix` (default `beta`) |
| `ops.promotion.reconcile observe` / `apply` | `--help`, `reconcile.py:148-184` | `--state-bucket`, `--state-prefix`, `--observation`, `--assessment`, `--output` (required). It takes **no** `--expected-state-sha256` |
| `ops.promotion.month_renewal` | `--help`, `month_renewal.py:153-186` | `--state-bucket`, `--state-prefix`, `--expected-state-sha256`, `--assessment`, `--output` (all required), `--apply`. No `--revert`, no `--month` |
| `ops.promotion.expiry_renewal` | `--help`, `expiry_renewal.py:139-170` | `--state-bucket`, `--state-prefix`, `--expected-state-sha256`, `--output` (all required), `--apply`, `--revert` |
| `ops.promotion.admission extend-entitlement` | PR #163 at `ce53e359`, `ops/promotion/admission.py:566-589` there; **not on `main`** | `--organization`, `--until`, `--all-active` or `--principal`, `--expected-state-sha256`, `--output` |
| `gh variable set`, `gh pr merge --merge`, `gh run list`, `gh run view --json conclusion` | The forms releases A to G used (runbook §1 step 5) | – |
| The summary fields of step 4 | `runner.py:273-287`, `ops/promotion/github.py:180-194` | `expires_at_utc`, `cost_genui_cents`, `cost_total_cents`, `review.*` |

Expected values were read from the code that prints them (`expiry_renewal.py:112-120`, `month_renewal.py:125-129`, `reconcile.py:140-141`) and, for the numbers, recomputed as Appendix A says. Refusal texts are the `require` strings at the lines cited in each step; they reach the operator only as §0.4 describes.
