# Release H operator checklist (renewal to Jan 15, schema 25 → 26)

The steps Victor runs to move the beta's automatic stop from **2026-12-11T02:00:00Z** to **2027-01-15T14:00:00Z** and to ship migration 0026. It is the runnable form of [CLASS-CONTINUATION-PLAN §2.5, §4.2 items 5–9 and §5](../planning/CLASS-CONTINUATION-PLAN.md) and of [runbook §2.1](TRIAL-RUNBOOK.md#21-renewal-to-jan-15-before-release-h-dec-29) (the same commands as the Nov renewal in runbook §2). Written 2026-12-02 against `main` `9e5ccd77`, which carries the pins of PR #159; revised the same day after its review (cutoffs, the lock, the fallback vehicle). Revised 2026-12-03 for PR #188 and the release record (PR #189): the deployment pins of APP-237 (§0.2 item 6, §0.3) and the record's expiry (§0.1, step 4's failure table); the lines added that day cite `c0e2262c`. Every command name and flag below was checked against that code ([Appendix B](#appendix-b-how-the-commands-were-checked)); the state the steps start from was read the same day ([Appendix A](#appendix-a-state-read-on-2026-12-02)).

Where this checklist and runbook §2.1 differ, this one is right; the four differences are listed in [§7](#7-where-this-differs-from-runbook-21).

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
| Steps 1 → 4 | **execution finished within 24 hours** of step 1's `reconcile apply` (T0). Working cutoffs: **merge by T0 + 20 h, approve by T0 + 22 h** | Preparation, the recheck before the outage and activation each require every month the new window touches to be reconciled within 24 hours (`preflight.py:447`, called at `runner.py:233`, `:380`, `:441`). The first check runs after `prepare` has taken the lock; the third runs inside the outage, after the migration. A breach at either is not a plain refusal (the two bullets below, and step 4 item 5) |
| Step 1 observe → apply | within 1 hour, on the same UTC day | `reconcile.py:55`; apply repeats the query, whose end date is today's UTC date, and requires it equal (`:40`, `:116-118`) |
| Approval | not between 05:00 and 05:45 | The RDS backup window is 05:10–05:40; a refused snapshot leaves beta serving and costs a new merge |
| Last day to start step 1 | **Dec 8** | Leaves Dec 9 for one full retry before the Dec 10 02:00Z limit |

Release F took 49 minutes from merge to the approval request and 9 minutes to execute ([record](../../evidence/APP-225/release-2026-11-15.md)). Plan steps 1–3 for one sitting of about an hour, then the merge straight after; do not leave a night between step 3 and the merge.

What the code itself enforces, so nothing here is a surprise:

- After step 3, `prepare`'s 24-hour refusal (`runner.py:227-228`, "reviewed renewal required before expiry") is measured against the **new** stop, so it does not fire on Dec 10. For a renewal without 0026 (§0.2, "The vehicle") the Dec 10 02:00Z limit is the plan's margin, not a code refusal, and the real cliff is the live stop.
- **For release H the Dec 10 02:00Z limit is a code refusal.** The release record expires at `2026-12-10T02:00:00Z` (`ops/promotion/schema-release.json:3`, pinned at `schema_release.py:52`). From that moment preparation, the start of execution and the recheck after the snapshot each refuse `schema or deployment contract changed; separate reviewed release required` (step 4, failure table). And once PR #188 is on `main`, every promotion needs the record, so nothing at all promotes between Dec 10 02:00Z and the live stop without a new reviewed record.
- Without step 3 (or after a `--revert`), the next release would stop at 2026-12-10T08:00Z and `prepare` refuses from **2026-12-09T08:00:00Z**. That refusal comes **after** `prepare` has taken the lock (`runner.py:221`, then `:228`) and leaves it held with no command that releases it (step 4, failure table, row 1c). A reverted renewal is therefore not a way to buy time, and from 2026-12-09T08:00Z nothing merges with `PROMOTION_ENABLED` true unless step 3 is applied.
- **The merge cutoff.** The freshness rule fires in `prepare` at `runner.py:233`, also after the lock, with the same result. Between the merge and that line the run may spend the CI wait (up to 60 minutes, `candidate.py:146`), qualification (job bound 120 minutes, `beta-promote.yml:63`) and the prepare job's own setup (job bound 60, `:130`). So **merge the record PR only while at least 4 hours remain before T0 + 24 h**. Past that, do not merge: `--revert` (step 3), then steps 1–3 again (the state is idle, so both work), then merge.
- **The approval cutoff.** Approve no later than **T0 + 22 h** (step 4 item 5 says why).

### 0.2 What must be true before step 1

Items 1 and 2 are for release H as planned (with migration 0026). The renewal itself does not need them: read "The vehicle" below the list before PR #163 is merged.

1. **PR #163 (migration 0026) is merged to `main`** after its review reads GO, with `PROMOTION_ENABLED` false. The merge promotes nothing while the variable is false (`.github/workflows/beta-promote.yml:19`). After it, any promotion refuses until the record of item 2 exists ([BETA-PROMOTION "Schema releases"](../pitch/BETA-PROMOTION.md#schema-releases)).
2. **The release-H record PR is open, reviewed and green, not merged.** It follows PR #155 (release F): `ops/promotion/schema-release.json` and `evidence/<ticket>/SCHEMA-RELEASE.md`. Every value in the file is also pinned in `ops/promotion/schema_release.py` (`REVIEWED_SCHEMA_RELEASE`, `:50-60`), and the record PR's reviewer checks each one in both places: the evidence path; the `from` version 25 and the `to` version 26; their four digests (schema manifest and deployment contract, on each side); the infrastructure digest (unchanged: 0026 may not touch `infra/src/`); and `expires_at_utc`, which must be later than the planned approval. The digests are computed on `main` after item 1, so the record cannot be written before PR #163 merges; 0026 is still changing, which is why this checklist names no digest.
3. **A `main` checkout at or after `9e5ccd77`** with its own venv (`just setup`, or the runtime venv alone). The commands read the checkout: an older one plans the spent December pin. Run them **from the repository root, without `-I`** (`python -I` drops the current directory and fails with `No module named 'ops'`).
4. **An operator identity, not a workflow role**: `aws sts get-caller-identity` shows `arn:aws:iam::877573132739:user/...` (or an assumed role that is not the prepare, execute or execution role; `expiry_policy.py:28-38`). Region `us-east-1`.
5. **Beta healthy and idle**: `curl -sS -o /dev/null -w '%{http_code}\n' https://beta.getforma.dev/health/ready` prints `200`, and `maintenance inspect` (§0.5) prints `"active": null`. Step 3 reads the live boundary and refuses on drift or an unsettled service.
6. **The deployment pins exist, in the repository and on this checkout** (Victor: an outside action; needed from the moment PR #188 is on `main`, whichever vehicle is used). `beta-promote.yml:17-21` reads the repository variables `GENUI_AWS_ACCOUNT`, `GENUI_RDS_HOST` and `GENUI_RDS_RESOURCE_ID` (APP-237), and steps 1–3 and the failure paths read the same three from the environment or from `infra/pins.local.json` ([infra/README "Deployment pins"](../../infra/README.md#deployment-pins)). On 2026-12-03 (read again at 14:35Z) none of the three variables exists. Create them **before step 1 and before `PROMOTION_ENABLED` is set true**.

   The three variables and their exact values. They are `main`'s former source pins, removed by APP-237 (PR #177, commit `f3ac0e36`); `git show f3ac0e36^:<file>` prints each one:

   | Repository variable | Value | Where it was pinned before PR #177 |
   | --- | --- | --- |
   | `GENUI_AWS_ACCOUNT` | `877573132739` | `infra/scripts/common.py:8`, `ACCOUNT` |
   | `GENUI_RDS_HOST` | `genuisyntheticfoundation-databaseb269d8bb-pta9s49jelmg.cg58i06y2r4e.us-east-1.rds.amazonaws.com` | `app/qualification/local_harness.py:52`, `HOST` |
   | `GENUI_RDS_RESOURCE_ID` | `db-KW4LRMTPI5YXHZXF4LELQZKTAU` | `app/qualification/local_harness.py:53`, `RESOURCE_ID` |

   Paste the three commands; do not retype a value:

   ```sh
   gh variable set GENUI_AWS_ACCOUNT --repo getforma-dev/forma-app-platform --body 877573132739
   gh variable set GENUI_RDS_HOST --repo getforma-dev/forma-app-platform --body genuisyntheticfoundation-databaseb269d8bb-pta9s49jelmg.cg58i06y2r4e.us-east-1.rds.amazonaws.com
   gh variable set GENUI_RDS_RESOURCE_ID --repo getforma-dev/forma-app-platform --body db-KW4LRMTPI5YXHZXF4LELQZKTAU
   ```

   Then set `REPO` and `AWS_REGION`, run §0.3's block in full and read back, in the same shell (read-only; every line must hold). The readback compares each variable with what AWS reports, so a value that no longer matches the account or the instance is caught here and not after the lock. On 2026-12-03T14:35Z AWS reported the three values of the table.

   ```sh
   out() { aws cloudformation describe-stacks --stack-name GenuiSyntheticFoundation --query "Stacks[0].Outputs[?OutputKey=='$1'].OutputValue" --output text; }
   gh variable list --repo $REPO | grep -c '^GENUI_'                                                             # 3: the three names above
   [ "$(gh variable get GENUI_AWS_ACCOUNT --repo $REPO)" = "$(aws sts get-caller-identity --query Account --output text)" ] && echo account ok
   [ "$(gh variable get GENUI_RDS_HOST --repo $REPO)" = "$(out DatabaseEndpoint)" ] && echo host ok
   [ "$(gh variable get GENUI_RDS_RESOURCE_ID --repo $REPO)" = "$(aws rds describe-db-instances --query "DBInstances[?Endpoint.Address=='$(out DatabaseEndpoint)'].DbiResourceId" --output text)" ] && echo resource ok
   $PY -c "import ops.promotion.runner as r; r.preflight(); print('pins ok')"                                    # this checkout; a PinError names what is missing
   ```

   On this checkout, §0.3 exports the three from the repository variables. A checkout that already has `infra/pins.local.json` may keep it: set both ways, the two must agree, or every command refuses `disagree; set one value; stop` (`infra/scripts/common.py:66-67`).

   Why it is a prerequisite and not a detail (lines at `c0e2262c`; at `main` `c55d9a89` the `runner.py` statements sit 10 lines further down, `:221` at `:231` and `:233` at `:243`, and the other files are unchanged):

   - **Unset in the repository**, the run refuses in its qualify job after the three image builds: `refused: aws_account is not set`, exit 2 (`app/qualification/check_image.py:283-286`). That is row 1a of step 4 (nothing locked), but the attempt is spent: a re-run does nothing, because the workflow admits a first attempt only (`beta-promote.yml:24`), so it costs another reviewed merge inside the merge cutoff.
   - **Well-formed but wrong**, `GENUI_AWS_ACCOUNT` is first compared in `preflight.reserve` (`runner.py:233`, `preflight.py:367`, `unexpected account or region`), after the lock (`runner.py:221`): row 1c, the lock held and no command that releases it. This is why the value is compared with `aws sts get-caller-identity` in the readback.
   - **Unset on this checkout**, steps 1–3 refuse (`reconcile.py:92` and `:108`, `month_renewal.py:79`, `expiry_renewal.py:56` load `preflight.py`, which reads the account at `:66`), and so do `maintenance abandon` (`maintenance.py:430`) and `restore-after-failed-migration` (`schema_recovery.py:125`).

**The vehicle: the renewal does not depend on PR #163.** Two facts, read on 2026-12-02 at `main` `9e5ccd77`:

- **Any merge to `main` promotes while `PROMOTION_ENABLED` is true, documentation-only included.** The selection (`candidate.py:216-218`) promotes when a runtime path changed in the push *or anywhere since the last sealed beta tag*. Since `beta/20261116-7e6ff35`, `main` carries 15 unpublished runtime paths (`app/src/imports/sandbox.rs`, `app/src/storage/catalog.rs`, `app/src/storage/qualification.rs`, `ops/promotion/reconcile.py`, `infra/scripts/preflight.py` and ten more; list them with `git diff --name-only beta/20261116-7e6ff35 origin/main`, less the `.md` files). The "Documentation-only outcome" of `beta-promote.yml:55-57` is reached only when that list is empty, which it will not be until a release is sealed.
- **`main` as it stands is a normal release.** The diff over the deployment-contract paths (`candidate.py:187-191`) between `7e6ff359` and `9e5ccd77` is empty, and no `ops/promotion/schema-release.json` is on `main`. Promoting it needs no record, no snapshot and no migration. What couples the renewal to 0026 is the merge of PR #163: after it, every promotion refuses until the record exists.

So the choice of vehicle is made **before PR #163 is merged**, not on the last start day. The rule this checklist recommends (the merge and the approval stay Victor's):

> If PR #163 is not GO **with its record PR green** by the end of **Dec 6** (UTC), leave #163 unmerged and renew on `main` as it is. Run steps 1–4 with any reviewed PR as the merge of step 4 item 2.

Reason: Dec 6 leaves Dec 7 and Dec 8 as start days and Dec 9 for a retry, and an unmerged #163 keeps `main` promotable without a record. Cost: a second outage of a few minutes when 0026 ships, a second round of steps 1–3 before it (two more Cost Explorer calls, about $0.02), and step 5 waits for that release, so the Nov 1 account stays lapsed until then.

In that case the summary of step 4 item 3 reads differently, and these are the values to approve on:

| Field | Must read (renewal without 0026) |
| --- | --- |
| **`expires_at_utc`** | **`2027-01-15T14:00:00Z`** (the same) |
| `review.schema_release` | `null` |
| `review.schema_version` | 25 |
| `review.preserved.schema` | `true` |
| `review.sequence` | the five steps `stop both services`, `execute reviewed change set`, `verify stopped boundaries`, `activate both services`, `verify health and images` (`runner.py:55`); no `snapshot database`, no `run reviewed migration` |
| `review.scan`, the two cost fields | as in step 4 item 3 |

No snapshot is taken, so the 05:00–05:45 rule does not apply. `/health/ready` 200 then proves schema 25, and step 5 is not run. Migration 0026 ships afterwards as its own schema release, **before Dec 28** (the students' entitlements lapse that day), preceded by steps 1–3 again or it takes 18 hours off the Jan 15 stop; on that second round step 2 reads as a retry (step 3, "When to revert").

### 0.3 Environment

The runbook's variables, unchanged, and where each value comes from:

```sh
cd <the main checkout>
export PY=app/runtime/.venv/bin/python
export REPO=getforma-dev/forma-app-platform
export AWS_REGION=us-east-1
# The two GitHub environment variables of `beta` and `beta-plan`, read from the configured environment, not retyped:
export PROMOTION_STATE_BUCKET=$(gh variable get PROMOTION_STATE_BUCKET --env beta --repo $REPO)
export PROMOTION_STATE_PREFIX=$(gh variable get PROMOTION_STATE_PREFIX --env beta --repo $REPO)
# The deployment pins (§0.2 item 6), read from the repository variables so this checkout and the workflow cannot differ.
# An empty value here means the variable does not exist yet: stop and do §0.2 item 6 first.
export GENUI_AWS_ACCOUNT=$(gh variable get GENUI_AWS_ACCOUNT --repo $REPO)
export GENUI_RDS_HOST=$(gh variable get GENUI_RDS_HOST --repo $REPO)
export GENUI_RDS_RESOURCE_ID=$(gh variable get GENUI_RDS_RESOURCE_ID --repo $REPO)
# Your private operator directory, the one that holds trial/reconcile-*.json from November. Any 0700 directory outside the repository works.
export PRIVATE_RECONCILIATION=<private directory>
umask 077; mkdir -p "$PRIVATE_RECONCILIATION/trial"; export TRIAL="$PRIVATE_RECONCILIATION/trial"
# The trial organization (step 5):
export TRIAL_ORG=$(aws cloudformation describe-stacks --stack-name GenuiSyntheticFoundation \
  --query "Stacks[0].Parameters[?ParameterKey=='CleanTrialOrganizationId'].ParameterValue" --output text)
```

Output files are created new (mode 0600) and never overwritten. A second attempt needs a new name: add `-2`. **A name that already exists is itself a refusal**, with the same fixed line as any other (`reconcile.py:158`, `month_renewal.py:164`, `expiry_renewal.py:149`): after a refused plan left its file, check this first. `month_renewal` and `expiry_renewal` create the file before they do anything, so a refused attempt leaves `{"status": "refused-or-outcome-unknown", ...}`; keep it. `reconcile` opens its file only on success (`reconcile.py:177`), so a refused `observe` or `apply` leaves no file.

### 0.4 What a refusal looks like, and how to read its reason

`reconcile`, `month_renewal` and `expiry_renewal` print **one fixed line** on any refusal and exit 1; the reason is not printed and is not in the output file (`reconcile.py:181`, `month_renewal.py:184`, `expiry_renewal.py:168`):

```
Reconciliation refused or write outcome unknown. Inspect private evidence and canonical state before retry.
Month renewal refused or write outcome unknown. Inspect the immutable intent and canonical state before retry; nothing was repeated.
Expiry renewal refused or write outcome unknown. Inspect the immutable intent and canonical state before retry; nothing was repeated.
```

Any of these lines means **stop**. Then:

1. Run `maintenance inspect` (§0.5). If `revision` and `state_sha256` are unchanged from before the command, nothing was written. If they changed after an `--apply`, the write landed and only the readback failed: do not repeat the apply; continue from the new hash.

   One exception to "nothing was written": a refused `--apply` of step 2 or 3 may have written its intent receipt and not the state. The receipt goes first (`month_renewal.py:139`, `expiry_renewal.py:129`), under a key fixed by the state hash, and is never overwritten (`state.py:124-125`). A second apply against the same hash then refuses every time at the receipt. So after a refused apply with the state unchanged, **do not repeat it with the same hash**. Run step 2 again as a re-assessment (a new `january-2.json` with the current `ledger_sha256`, new output names): it gives the entry a new timestamp and so a new state hash. Then plan and apply against that hash.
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
3. For a refused **step 1** (`reconcile apply`), the same idea with the two functions `apply` calls. It reads the state and the two files and makes **no Cost Explorer call**:

   ```sh
   $PY - <<'EOF'
   import os
   from datetime import datetime, timezone
   from pathlib import Path
   from ops.promotion import reconcile
   from ops.promotion.aws import AWS
   from ops.promotion.state import Store
   aws = AWS(); clock = datetime.now(timezone.utc); trial = Path(os.environ['TRIAL'])
   state = Store(aws.client('s3'), os.environ['PROMOTION_STATE_BUCKET'], os.environ['PROMOTION_STATE_PREFIX']).load()
   assessment = reconcile.read(trial / 'assessment-h.json')
   observation = reconcile.read(trial / 'observe-h.json')['observation']
   print('lock held' if state.get('active') else 'idle')
   ledger = reconcile.assessed_ledger(state, assessment, observation, clock)
   checked, _ = reconcile.refresh_validator(state['live']['config'], ledger, clock)
   print('no refusal from the assessment or the live window' if checked == ledger else 'reconciliation would change a deployment window')
   EOF
   ```

   The last line of the traceback is the reason. It covers every row of step 1's table except three: `no completed day` (a refused `observe`, which can only mean the 1st), `fresh AWS billing response differs` (only the second billing read shows it; if this reproducer prints no refusal and the lock is not held, that is the reason, or the output name exists) and the existing output file. The two calls and their signatures were checked on 2026-12-02 against a stub state (`reconcile.py:76`, `:101`; a short assessment ends `ops.promotion.state.Refused: assessment fields differ`); it was not run against a live observation, because none exists before step 1.
4. Match the reason in the step's refusal table. A reason not in the table: stop and ask; do not change a number to get past it.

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

> `prior_extra_spend_cents` + `variable_reserve_cents` + `unallocated_cents` must stay at or under **4800**, and `auth_spent_or_reserved_cents` stays 3800.

Both caps bind with the same headroom, read 2026-12-03: 21000 − 17478 = 3522 for GenUI and 24800 − 21278 = 3522 for the project. The project total is the GenUI total plus `auth_spent_or_reserved_cents` and `unallocated_cents` (`preflight.py:462-463`), so a raise of either counts against it too, and `reconcile apply` accepts any of the four up to the cap (`reconcile.py:92`). The exact bound for the three amounts is 5022 (3522 above today's 0 + 1500 + 0). 4800 leaves about 220 cents, because each abandoned attempt of step 4 keeps its used compute plus two task-hours on December (`preflight.py:297-298`): about 50 cents an attempt (compute is about 15 cents an hour: 10389 cents over the 29 days to Jan 1), so a bound used in full would fail on the retry.

Above that, `reconcile apply` still succeeds, step 3 then refuses `budget exceeded for 2026-12`, and the only way forward is a cap raise (a code constant merge, then `reservation_cap`; ADR-019). If the bill says December needs more than $33 of extra spend (4800 less the 1500 reserve), **stop before applying** and take the cap decision first.

Apply within the hour, on the same UTC day:

```sh
$PY -m ops.promotion.reconcile apply --state-bucket "$PROMOTION_STATE_BUCKET" --state-prefix "$PROMOTION_STATE_PREFIX" \
  --observation "$TRIAL/observe-h.json" --assessment "$TRIAL/assessment-h.json" --output "$TRIAL/reconcile-h.json"
```

Expected: `{"status": "reconciled"}`. The file holds `"month": "2026-12"`, `"windows_preserved": 44` (one more per abandoned attempt of step 4) and the `ledger_sha256` step 2 needs:

```sh
$PY -c "import json,sys; print(json.load(open(sys.argv[1]))['ledger_sha256'])" "$TRIAL/reconcile-h.json"
```

Note the time: **T0**. Step 4's execution must have **finished** before T0 + 24 h. The working cutoffs are: merge by T0 + 20 h, approve by T0 + 22 h (§0.1).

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
| (any, or none found) | The `--output` name already exists, for instance left by a refused attempt | A new name (`-2`); never delete the old file |

Read which one fired with §0.4 item 3.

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

Expected plan, every value exact on a first attempt (on a retry day `created` and `windows_preserved` differ: step 3, "When to revert"):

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
| `deployment or recovery holds the canonical lock` | A promotion is active | Stop; §0.5 |
| (any, or none found) | The `--output` name already exists, for instance left by a refused attempt | A new name (`-2`); never delete the old file |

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
| `deployment or recovery holds the canonical lock` | A promotion is active (`expiry_policy.py:44`); `--revert` refuses the same way | Stop; §0.5 |
| (any, or none found) | The `--output` name already exists, for instance left by a refused attempt | A new name (`-2`); never delete the old file |

**Undo: `--revert`.** It puts the config back to the window's recorded expiry (2026-12-11T02:00:00Z), with its own receipt. Inspect for the current hash, then plan and apply with new output names:

```sh
$PY -m ops.promotion.expiry_renewal --state-bucket "$PROMOTION_STATE_BUCKET" --state-prefix "$PROMOTION_STATE_PREFIX" \
  --expected-state-sha256 "<hash from inspect>" --output "$TRIAL/expiry-revert-plan-h.json" --revert
$PY -m ops.promotion.expiry_renewal --state-bucket "$PROMOTION_STATE_BUCKET" --state-prefix "$PROMOTION_STATE_PREFIX" \
  --expected-state-sha256 "<same hash>" --output "$TRIAL/expiry-revert-result-h.json" --revert --apply
```

Expected plan: `"operation": "revert-expiry-renewal"`, `"before_expiry": "2027-01-16T08:00:00Z"`, `"after_expiry": "2026-12-11T02:00:00Z"`, `"next_release_expiry": null`, `"cost_by_month": null`. It refuses `nothing to revert: the canonical config does not hold the renewed expiry` if step 3 was never applied or a release already consumed it.

**When to revert.** While the config is renewed and no release has consumed it, `reconcile apply` and `month_renewal` both refuse (`preflight.py:397`). So if release H will not be merged by T0 + 20 h or approved by T0 + 22 h (§0.1), the order is: `--revert`, then steps 1, 2 and 3 again the next day. There is no "repeat steps 1–3" without the revert. A revert is never the last move: after it, steps 1–3 run again on any day inside the limits of §0.1. `--revert` needs the state idle: with the lock held it refuses like every other command here (step 4, failure table).

**What reads differently on a retry.** The expected values above are a first attempt's. On any second run of step 2, `created` is `false` (`month_renewal.py:125`), because `2027-01` already exists; keep the amounts or raise them. After an abandoned attempt of step 4 the ledger keeps the abandoned window (`preflight.py:295-298`), so `windows_preserved` reads **44 plus one per abandoned attempt** in steps 1, 2 and 3, and December's `cost_by_month` is higher by that attempt's kept compute (about 50 cents). Neither is a reason to stop.

## 4. Promote release H (Victor: outside actions)

Three things here are Victor's alone: the repository variable, the merge that promotes, and the approval of the packet.

**Freeze `main` first.** From the moment `PROMOTION_ENABLED` reads true until it reads false again, nothing else merges to `main`. Before item 2, tell the coordinator and every agent, and check that no open pull request has auto-merge on:

```sh
gh pr list --repo $REPO --state open --json number,autoMergeRequest --jq '.[] | select(.autoMergeRequest != null) | .number'     # prints nothing
```

Reason: the run refuses `candidate superseded on trunk; no promotion` (`candidate.py:122-123`, `:135-136`) if `main` moves between the record merge and the end of execution. The check runs in `prepare` (`runner.py:214`, `:244`), before the outage (`:387`) and in the workflow before preparation and after approval (`beta-promote.yml:159`, `:222`). That window is about an hour (release F: 49 minutes to the approval request, 9 to execute), and four pull requests were merged to `main` by agents on 2026-12-02 alone. A stray merge costs the attempt, and while the variable is true it also starts its own promotion of a different candidate (§0.2). The failure table has the recovery.

1. **If preparation refuses on new scan findings.** Nothing checks the scan beforehand: new findings are known only when preparation refuses. If `main` carries new scanner findings, preparation refuses `new scan findings require separately reviewed disposition` before the approval: [runbook §8](TRIAL-RUNBOOK.md#8-scan-disposition-renewal-if-a-preparation-refuses-on-new-findings). That detour takes longer than the window; if it happens, `PROMOTION_ENABLED` false, the 65-minute fence, `maintenance abandon`, then `--revert` (step 3) and start again once the disposition is merged.
2. **Enable and merge**, immediately one after the other, and only inside the merge cutoff: at least 4 hours remain before T0 + 24 h, and step 3 is applied (§0.1). Past the cutoff do not merge; `--revert`, then steps 1–3 again.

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

   For a renewal without 0026 the schema rows read as in §0.2, "The vehicle".

   **If `expires_at_utc` reads anything else, do not approve.** `2026-12-10T08:00:00Z` means step 3 was not applied or was reverted. Reject the deployment, then the abandon path below.
4. **The packet review**, as for release F: an independent review of the prepared packet reads GO before the approval.
5. **Approve** in the run's **Review deployments**, outside 05:00–05:45 UTC and **no later than T0 + 22 h**. The freshness rule is checked a third time at `runner.py:441`, after both services are stopped (`:423`), the change set is executed (`:426`) and migration 0026 has run (`:436`). An approval that passes the checks before the outage and crosses T0 + 24 h during it refuses there: beta down, the database at schema 26, phase `executing`, the lock held, and no restore, because the previous image's pool needs schema 25. Two hours cover the execute job's bound of 75 minutes (`beta-promote.yml:186`; the runner step is bounded at 55, `runner.py:80`). Past T0 + 22 h: reject the deployment, then the row "Prepared, not approved" below, `--revert`, and steps 1–3 again. Execution: snapshot, stop, change set, migration 0026, activate, health. Beta is down for a few minutes (release F: about 9 for the whole execution). One command waits for the end: `gh run watch <run id> --repo $REPO --interval 120 --exit-status`.
6. **Read back, then close the variable:**

   ```sh
   curl -sS -o /dev/null -w '%{http_code}\n' https://beta.getforma.dev/health/ready     # 200 (the pool requires schema 26, so this is the schema readback)
   gh run view <run id> --repo $REPO --json conclusion                                   # "success"
   gh variable set PROMOTION_ENABLED --body false --repo $REPO
   gh variable list --repo $REPO | grep PROMOTION_ENABLED                                # PROMOTION_ENABLED  false
   aws cloudformation describe-stacks --stack-name GenuiSyntheticFoundation \
     --query "Stacks[0].Parameters[?ParameterKey=='DeploymentExpiresAtUtc'].ParameterValue" --output text     # 2027-01-15T14:00:00Z
   out() { aws cloudformation describe-stacks --stack-name GenuiSyntheticFoundation --query "Stacks[0].Outputs[?OutputKey=='$1'].OutputValue" --output text; }
   SCHEDULE=$(out DeploymentExpiryScheduleArn)
   aws scheduler get-schedule --group-name "$(out DeploymentExpiryGroup)" --name "${SCHEDULE##*/}" \
     --query '[ScheduleExpression,State]' --output text                                                       # at(2027-01-15T14:00:00)  ENABLED
   $PY -m ops.promotion.maintenance inspect --state-bucket "$PROMOTION_STATE_BUCKET" --state-prefix "$PROMOTION_STATE_PREFIX"   # "active": null
   ```

   The second readback is the schedule itself. The stack output `ScheduledExpiryUtc` is the parameter echoed (`infra/src/stack.ts:667`) and would only repeat the first. Run read-only on 2026-12-02, the two commands printed `2026-12-11T02:00:00Z` and `at(2026-12-11T02:00:00)  ENABLED`.

   Set the variable to false whether the run succeeded or not. Record the two expiry readbacks, the run id, the snapshot name (`forma-schema-release-<8 hex>-v26`) and the tag in the release record.
7. **Close out** in a pull request, as release F's close-out did: remove `ops/promotion/schema-release.json`, write `evidence/<ticket>/release-<date>.md`, mark runbook §2.1 done. It promotes nothing (the variable is false).

**Undo and failures.**

| Where it stopped | State | Do |
| --- | --- | --- |
| Preparation refused before the approval | Beta serving. Whether the lock is held depends on where it refused | `PROMOTION_ENABLED` false, then **`maintenance inspect` first**; its output picks row 1a, 1b or 1c |
| 1a. `"active": null` | Refused before the lock: `main` moved (`runner.py:214`), the release record (`:216`), CI, or an unset or malformed deployment pin in the qualify job (`check_image.py:283-286`, `refused: aws_account is not set`; §0.2 item 6). Nothing is held | Fix the cause and merge again inside the merge cutoff; past it, `--revert` (step 3), then steps 1–3 again. For a pin: create the variable and read it back first. A re-run of the failed run does nothing (`beta-promote.yml:24`) |
| 1a, the record expired: preparation refused `schema or deployment contract changed; separate reviewed release required` at or after `2026-12-10T02:00:00Z` | Refused before the lock (`runner.py:216`, the expiry at `schema_release.py:52`). Nothing is held and there is nothing to abandon. Beta serves only until the live stop | **A new merge alone cannot help**: every promotion from `main` needs the record. Only a new reviewed record does: a pull request that changes `expires_at_utc` in `ops/promotion/schema-release.json` and in the pin (the record's table and its `spec_sha256` change with it), reviewed, then merged as the promoting merge inside the merge cutoff; past the cutoff, `--revert` (step 3) and steps 1–3 again before that merge |
| 1b. `active.phase` is `preparing`, refused after the image uploads: the scan findings (`runner.py:242`), or a stray merge seen at `:244` | Lock held, with a reservation and a journal of uploads | Wait 65 minutes after the run ended, `maintenance inspect`, then `maintenance abandon --expected-state-sha256 <hash>`. It succeeds for this state. Then `--revert` and steps 1–3 again |
| 1c. `active.phase` is `preparing`, refused at the 24-hour stop check or the reservation (`runner.py:228`, `:233`: `reviewed renewal required before expiry`, `ledger must be reconciled within the last 24 hours`, `missing reconciled ledger month`, `budget exceeded`, or `unexpected account or region` for a wrong `GENUI_AWS_ACCOUNT`, §0.2 item 6), or anything else between `:221` and `:234` | **Lock held with no reservation and an empty journal.** Beta serves only until the live stop. `--revert` (`expiry_policy.py:44`), `reconcile apply` (`reconcile.py:113`), `month_renewal` and every later merge (`PROMOTION_LOCK_HELD`) refuse | `maintenance abandon` refuses this state: it needs `active.config`, `active.reservation` and a non-empty journal (`maintenance.py:40-45`, called at `:392`). **No documented command releases it** ([BETA-PROMOTION](../pitch/BETA-PROMOTION.md#deployment-state-and-failures): "there is no force-unlock command"). Stop, keep `PROMOTION_ENABLED` false, and reconcile the state by hand with Victor. The merge cutoff exists to keep out of this row |
| Prepared, not approved (wrong stop, a defect found, past T0 + 22 h, a stray merge after preparation) | Beta serving; the run holds the lock | Reject the deployment or cancel the run, `PROMOTION_ENABLED` false, wait 65 minutes, `maintenance inspect` then `maintenance abandon --expected-state-sha256 <hash>` ([BETA-PROMOTION "Superseding a prepared release"](../pitch/BETA-PROMOTION.md#superseding-a-prepared-release)). Then `--revert` and steps 1–3 again, unless a new merge still fits the merge cutoff. "Merge again" means any reviewed pull request: the record PR is already merged, and any merge promotes (§0.2) |
| Another merge landed on `main` during the run | The run refuses `candidate superseded` at its next check; the stray merge has started its own run | `PROMOTION_ENABLED` false. Cancel the stray run while it is in `candidate` or `qualify` (`gh run cancel <id> --repo $REPO`); if it has reached `prepare`, let it stop and reject it. Then `maintenance inspect`: row 1a, 1b or 1c if the first run refused in preparation, the row above if it was already prepared. A merge that lands between `runner.py:221` and `:234` is row 1c |
| Snapshot refused or slow | Beta serving; phase `prepared` | The same abandon path; then merge again (any reviewed pull request, as above) |
| The record expired after preparation: execution refused `schema or deployment contract changed; separate reviewed release required` at its start, or after the snapshot (up to 12 minutes later) | Beta serving; phase `prepared`; the run holds the lock. Nothing was stopped | The abandon path of "Prepared, not approved". Then a new reviewed record, as in the expired row above; a plain new merge refuses before the lock |
| The third freshness check refused (`runner.py:441`): approved too late | **Beta down, schema 26, phase `executing`, lock held** | Do not run `restore-after-failed-migration`: the previous image's pool requires schema 25. Fix forward by hand: [BETA-PROMOTION "Schema releases"](../pitch/BETA-PROMOTION.md#schema-releases), the item "a failure after a successful migration". The T0 + 22 h cutoff exists to keep out of this row |
| Migration failed | **Beta down, lock held** | [BETA-PROMOTION "Schema releases"](../pitch/BETA-PROMOTION.md#schema-releases), "Restoring the previous release after a failed migration". Nothing is retried by hand |
| Succeeded | Schema 26, stop Jan 15 14:00Z | There is no rollback of an executed renewal and none is wanted. Any further release before Jan 15 takes 18 hours off the stop unless steps 1–3 run again before it |

**Telling 1b from 1c.** `maintenance inspect` prints the same for both: `phase` `preparing` and `unresolved_operations` 0 (that field counts operations still unconfirmed, not uploads; `maintenance.py:465`). Two things separate them. Time: 1c refuses within seconds of the prepare step starting, before any image is published; 1b refuses after the uploads, minutes later. And, after the 65-minute fence, `maintenance abandon` itself: it reads and proves before it writes, and for 1c it refuses at `maintenance.py:392`, before its first write, with `Maintenance refused or outcome unresolved. Keep the lock and inspect private receipts.` That refusal changes nothing and means row 1c.

## 5. After the release: extend the entitlements

Plan §4.2 item 9. Every redemption's entitlement is 30 days: Victor's Nov 1 account lapsed on **2026-12-01T20:15Z**, the students' lapse on **Dec 28**. One command moves every active member of the trial organization to **2027-02-15T00:00:00Z** (the stop plus the 30 days the entitlement had) and brings the Nov 1 account back.

**The command is PR #163's and is not on `main` yet.** As of its head `5cbeb12d` (read 2026-12-02; the branch moved from `ce53e359` that day and may move again) it reads as below. After PR #163 merges, confirm the flags before the window with `$PY -m ops.promotion.admission --help`: the command list must include `extend-entitlement`, with `--until` and `--all-active`. It needs schema 26 live (below it the task refuses `kind_refused`), so it runs only after step 4 succeeds.

**Reads** the state and the stack. **Writes** by running the operator task once in the cluster (a few cents of Fargate): `expires_at` on the active entitlements of active members, and one `entitlement.extended` event per changed member on the operator audit chain. It never moves a date earlier, never touches a revoked membership or entitlement, and advances no epoch.

```sh
$PY -m ops.promotion.maintenance inspect --state-bucket "$PROMOTION_STATE_BUCKET" --state-prefix "$PROMOTION_STATE_PREFIX"
$PY -m ops.promotion.admission extend-entitlement --state-bucket "$PROMOTION_STATE_BUCKET" --state-prefix "$PROMOTION_STATE_PREFIX" \
  --expected-state-sha256 "<state_sha256 from inspect>" --organization "$TRIAL_ORG" --all-active --until 2027-02-15T00:00:00Z \
  --output "$TRIAL/extend-all-h.json"
```

Expected: `{"status": "extended", "organization_id": "<the organization>", "until": "2027-02-15T00:00:00Z", "members": N, "changed": M, "unchanged": N-M, "entries": [{"principal_id": ..., "changed": true, "expires_at": "2027-02-15T00:00:00Z", "expires_before": ...}, ...], "receipts": [...]}`. Check: `members` is the organization's active membership count (the 25 students, the helpers and Victor's accounts), `changed + unchanged == members`, and the entry for Victor's Nov 1 principal (`c89d849d…`) shows `"expires_before"` of 2026-12-01 and `"changed": true`. A `changed` lower than `members` is not a failure: with `--all-active` the task accepts a member who has no active entitlement (`no_active_entitlement`, `app/runtime/admission_operator.py:1519` at that head), and such a member counts in `members` and not in `changed`. Read every entry with `"changed": false` and say why for each: no active entitlement (`"expires_at": null`), or a date already at or past the target. Re-check this against the merged code together with the flags.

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
3. **December's amounts are a one-way door before step 3**, bounded at 4800 cents for the three amounts that can be raised, with the fAuth amount left at 3800 (§1). The runbook asks to stop only when `reconcile` reports December above the cap, but `reconcile` checks the live window, not release H's.

4. **"Within the same 24 hours" is not enough for the merge and the approval.** The freshness rule refuses after `prepare` has taken the lock and again inside the outage, so the checklist sets a merge cutoff (4 hours before T0 + 24 h) and an approval cutoff (T0 + 22 h), freezes `main` for the run, and says which refused preparation has no command to release it (§0.1; step 4).

Two smaller points: the fallback when PR #163 is late (§0.2, "The vehicle") is not in the runbook; and the runbook's sections 6 and 11.1 said to redeploy the alarms with `MonthlyBudgetUsd=118` on Dec 1, which the plan's §4.2 item 11 superseded (the budget stays 248; corrected in the runbook together with this checklist).

Added 2026-12-03, newer than the runbook: the deployment pins of APP-237 (§0.2 item 6, §0.3). The runbook names neither the three repository variables nor the checkout's pins; its "`main` checkout that carries the pins" means the source pins of PR #159.

One reading note: the runbook's "release H must execute at least 24 hours before the live stop (`prepare` refuses a stop within 24 hours)" is right as a rule and wrong as a mechanism once step 3 is applied (§0.1). For release H the rule has a mechanism of its own since 2026-12-03: the release record's expiry (§0.1).

## Appendix A: state read on 2026-12-02

Read-only, with the operator identity `user/victor`: `maintenance inspect`, one S3 read of the canonical state, three `describe-stacks`, one `get-schedule` and one public health probe, at **2026-12-03T03:03–03:06Z** (the evening of Dec 2 in class time). No Cost Explorer call was made (it costs money), so December's bill is not in this record. Nothing was planned or applied. The state hash, the ledger hash and the live window's identifier are private runtime state and are not written here (the repository is public; root `AGENTS.md`); each run of §0.5 prints the current hash.

| What | Value |
| --- | --- |
| `maintenance inspect` | `{"state_sha256": "<64 hex>", "revision": 10526, "active": null}` |
| Live candidate | `7e6ff359` (release G, notice v2) |
| Policy | schema version **25**; caps 21000 / 24800; `shorten_expiry_hours` 18 |
| Live window | created 2026-11-16T00:14:54Z, the ledger head; 44 windows in the ledger |
| Expiry | config, live parameter and ledger window all **`2026-12-11T02:00:00Z`** (not renewed) |
| Stack `GenuiSyntheticFoundation` | `UPDATE_COMPLETE`, last updated 2026-11-16T00:26:14Z; `DeploymentExpiresAtUtc` `2026-12-11T02:00:00Z` (the output `ScheduledExpiryUtc` echoes it) |
| Expiry schedule | `at(2026-12-11T02:00:00)`, UTC, `ENABLED` |
| Months present | `2026-10`, `2026-11`, `2026-12`. **`2027-01` is absent** (step 2 creates it) |
| `2026-12` entry | 0 / 1500 / 3800 / 0, an operator forward reservation of 2026-11-15T13:14:23Z; never reconciled against a bill (step 1) |
| Last reconciliation | `2026-11`, observed 2026-11-15T13:13:26Z |
| `/health/ready` | 200 |
| `PROMOTION_ENABLED` | `false` (set 2026-11-16T00:31:26Z) |
| Alarms stack budget | `MonthlyBudgetUsd` 248 |

Arithmetic done locally on that ledger with the code's own functions (`preflight.reserve`, `month_renewal.month_projection`), in memory, nothing written:

- January projection: 5589 / 4903 / 11992 / 15792, stop `2027-01-15T14:00:00Z`. It matches step 2's table.
- Release H's reservation with December's amounts as recorded: December 17478 GenUI / 21278 project (retained 5589, compute 10389), January 11992 / 15792, next stop `2027-01-15T14:00:00Z`. Both months fit the caps. December still fits with `prior_extra_spend_cents` at 3000 (20478 / 24278) and stops fitting when the raises of `prior_extra_spend_cents`, `variable_reserve_cents` and `unallocated_cents` together pass 3522 (both caps have that headroom).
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
| `ops.promotion.admission extend-entitlement` | PR #163 at `5cbeb12d`, `ops/promotion/admission.py:625-648` and `:345-359` there; **not on `main`** | `--organization`, `--until`, `--all-active` or `--principal`, `--expected-state-sha256`, `--output` |
| `gh variable set`, `gh pr merge --merge`, `gh run list`, `gh run view --json conclusion` | The forms releases A to G used (runbook §1 step 5) | – |
| The summary fields of step 4 | `runner.py:273-287`, `ops/promotion/github.py:180-194` | `expires_at_utc`, `cost_genui_cents`, `cost_total_cents`, `review.*` |

Added with the review fixes of 2026-12-02, all read-only: the selection rule and the 15 unpublished runtime paths (`candidate.py:216-218`, `git diff --name-only beta/20261116-7e6ff35 origin/main`); the empty deployment-contract diff between `7e6ff359` and `9e5ccd77`; `gh variable get ... --env beta` for the two state variables; the schedule readback of step 4 item 6; ten open pull requests, none with auto-merge; the step-1 reproducer's two calls against a stub state.

Expected values were read from the code that prints them (`expiry_renewal.py:112-120`, `month_renewal.py:125-129`, `reconcile.py:140-141`) and, for the numbers, recomputed as Appendix A says. Refusal texts are the `require` strings at the lines cited in each step; they reach the operator only as §0.4 describes.
