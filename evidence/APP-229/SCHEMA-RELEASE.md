# Schema release 25 → 26 (release H: extend-entitlement and erase-member)

Reviewed scope: the membership lifecycle of [CLASS-CONTINUATION-PLAN §2.2 and §2.3](../../docs/planning/CLASS-CONTINUATION-PLAN.md), tickets [APP-229](../../Tickets/0-backlog/APP-229.md) and [APP-230](../../Tickets/0-backlog/APP-230.md), PR #163. Migration `0026_member_lifecycle.sql`:

- adds the operator audit kinds `entitlement.extended` and `member.erased`;
- adds the definers `genui_private.extend_entitlement` and `genui_private.erase_member` (owned by `genui_owner`, EXECUTE revoked from PUBLIC);
- adds four `genui_owner` policies, `operator_scope_select` and `operator_scope_delete` on `genui_identity.linked_apps` and on `genui_identity.shared_auth_flows`;
- adds `genui.agent_access_log.scrubbed_at` with its CHECK;
- raises both version CHECKs to 26.

It rewrites no existing row. It starts from release G, live since 2026-11-16 00:29 UTC (candidate `7e6ff359`, tag `beta/20261116-7e6ff35`; [record](../APP-227/release-2026-11-16.md)).

The procedure is [RELEASE-H-CHECKLIST](../../docs/operations/RELEASE-H-CHECKLIST.md) (steps 1–3 are the renewal, step 4 is this release) and [BETA-PROMOTION "Schema releases"](../../docs/pitch/BETA-PROMOTION.md#schema-releases).

**Reviews of migration 0026 (PR #163).** All four are in the tickets' logs ([APP-229](../../Tickets/0-backlog/APP-229.md), [APP-230](../../Tickets/0-backlog/APP-230.md)):

- 2026-11-15, an independent Tier A review: GO-after-fixes (three MAJORs on the erasure), applied on the branch;
- 2026-12-02, a recheck: NO_GO on the erasure (three MAJORs, five MINORs, two NITs), applied at `5cbeb12d`; `extend-entitlement` held on every point;
- 2026-12-03, a second recheck: NO_GO on the erasure (one new MAJOR, five MINORs, three NITs; the ten earlier findings held), applied at `d99d885d`;
- 2026-12-03, a third recheck at `d99d885d`: **GO_WITH_NITS** (PR #188's table, the row of #163). `0026_member_lifecycle.sql`, `catalog-v26.json` and `manifest.json` are byte-identical between `d99d885d` and `c0e2262c` (`git diff d99d885d c0e2262c` over the three paths is empty), so the reviewed bytes are the shipped bytes.

What the reviews left open is carried forward, not fixed in 0026 (0026 is final):

- the catalog's size guard (MINOR-1 of the first review; 1,246 bytes left) moves in migration 0027's slice ([release I design](../../docs/planning/RELEASE-I-PLANS-AND-ALLOWANCES.md), D10), which also restates `erase_member` (D8);
- the third recheck's nits are owned by [APP-230](../../Tickets/0-backlog/APP-230.md), the erasure's open ticket (its Log, 2026-12-03); what they change in `erase_member` goes in 0027 (D8). See Limits: their text is not in this repository yet.

## The record

| Field | Value |
| --- | --- |
| `from.database_version` | 25 |
| `from.schema_manifest_sha256` | `8e1e43b57e1bb41e4f3e5e4dfe54ef49bda51e7b7dcedb8172b74c7676d0eb9e` (release F's `to`; release G was a normal promotion) |
| `from.deployment_contract_sha256` | `bd3c6437682bcc295260b476e069fd6c49f21956ae383ea5acbe539df2c38d44` (the live baseline: release F's `to`, unchanged by release G) |
| `to.database_version` | 26 |
| `to.schema_manifest_sha256` | `6f57831457bc0266c22314ca8ecb452ffcd0a1638a5d1997a114ed48daad9521` |
| `to.deployment_contract_sha256` | `cb750f7ff2417b4f335c573b86629aac33906205827b9988c5545728af54c850` |
| `infrastructure_sha256` | `e74b620e4d9749b5eb47819a1546be1adc00765008f042abbb0b747d9e549da1` (unchanged) |
| `expires_at_utc` | `2026-12-10T02:00:00Z` (the checklist's "release H executed by" limit, 24 hours before the live stop) |
| file bytes | `7768279b074cff73336381c5494b54615cc79ff650e41d9f97a1590730beb8e5`, the approval summary's `spec_sha256` |

Migration 0026 itself:

| File | SHA-256 |
| --- | --- |
| `app/migrations/0026_member_lifecycle.sql` | `9d96f5f20e9fbb87971e9545d29e514120ac51319624d4d2576aa763fec4ffc2` |
| `app/migrations/catalog-v26.json` | `314c7f7b3dae86a43b6403e95a8cf9e7cda55f7f2b46d6072c2a008bf6660f25` |

Both are the values `app/migrations/manifest.json` pins, and `shasum -a 256` of the two files at `c0e2262c` prints the same.

**How the digests were computed.** With `ops.promotion.candidate` on 2026-12-03, from the repository root, at the live candidate and at the integration head (PR #188, `c0e2262c`):

```text
$ PYTHONPATH=. python3 - 7e6ff359ab7cc1972e8e5f16df8b8be9a06b2269 c0e2262c7aefc5d4c7d61409b5bde4ff5234af26 94369e2f779f23e2399b24c1a3dd53a305c738b6 <<'EOF'
import sys, hashlib, subprocess, json
from ops.promotion import candidate
for sha in sys.argv[1:]:
    m = subprocess.check_output(['git','show',sha+':app/migrations/manifest.json'])
    print(sha[:8], 'contract', candidate.deployment_contract_digest('.', sha))
    print(sha[:8], 'manifest', hashlib.sha256(m).hexdigest(), 'version', json.loads(m)['database_version'])
    print(sha[:8], 'infra   ', candidate.infrastructure_digest('.', sha))
EOF
7e6ff359 contract bd3c6437682bcc295260b476e069fd6c49f21956ae383ea5acbe539df2c38d44
7e6ff359 manifest 8e1e43b57e1bb41e4f3e5e4dfe54ef49bda51e7b7dcedb8172b74c7676d0eb9e version 25
7e6ff359 infra    e74b620e4d9749b5eb47819a1546be1adc00765008f042abbb0b747d9e549da1
c0e2262c contract cb750f7ff2417b4f335c573b86629aac33906205827b9988c5545728af54c850
c0e2262c manifest 6f57831457bc0266c22314ca8ecb452ffcd0a1638a5d1997a114ed48daad9521 version 26
c0e2262c infra    e74b620e4d9749b5eb47819a1546be1adc00765008f042abbb0b747d9e549da1
94369e2f contract bd3c6437682bcc295260b476e069fd6c49f21956ae383ea5acbe539df2c38d44
94369e2f manifest 8e1e43b57e1bb41e4f3e5e4dfe54ef49bda51e7b7dcedb8172b74c7676d0eb9e version 25
94369e2f infra    e74b620e4d9749b5eb47819a1546be1adc00765008f042abbb0b747d9e549da1
```

`94369e2f` is `main` before PR #188: still release G's contract, so `main` was a normal release until #188.

**The candidate.** The digests are computed at `c0e2262c`, the head of `integration/2026-12-03`. They are digests of file bytes at fixed paths, not of a commit, so they hold for every commit whose contract paths are byte-equal:

- `main`'s merge commit of PR #188 (`main` is `c0e2262c`'s merge base, so that merge has `c0e2262c`'s tree);
- this record's own merge commit, which is the commit release H promotes (as `d00b9395`, the merge of PR #155, was for release F). This record changes no contract path.

**Any later merge to `main` before this record merges needs a new look.**

- A merge that touches a contract path (the list below, or anything under `infra/src/`) changes `to.deployment_contract_sha256`. Then the file, the pin, this table and the `spec_sha256` must be refreshed and reviewed again. CI fails until they are: `CommittedReleaseTests` binds the `to` side to `HEAD`.
- A merge that touches no contract path keeps the digests, but its code ships in release H. The review of this record covers the tree at `c0e2262c`.

The contract paths that changed since `7e6ff359` (`git diff --name-status 7e6ff359 c0e2262c` over the paths of `candidate.deployment_contract_digest`):

- `.dockerignore`
- `app/migrations/0026_member_lifecycle.sql` (added)
- `app/migrations/catalog-v26.json` (added)
- `app/migrations/manifest.json`
- `app/operator/Dockerfile.dockerignore`
- `app/qualification/Dockerfile.dockerignore`
- `app/runtime/runtime.py`

`infra/src` and the four `infra/` project files are unchanged. Under `app/migrations/` the diff is those three files alone: 0001–0025 and catalogs v1–v25 are byte-identical.

## Before approving

- **The deployment pins exist, in the repository and on the operator checkout** (Victor's, an outside action), before `PROMOTION_ENABLED` is set true and before checklist step 1. PR #188 carries APP-237: `beta-promote.yml:17-21` reads `GENUI_AWS_ACCOUNT`, `GENUI_RDS_HOST` and `GENUI_RDS_RESOURCE_ID` from repository variables, and the operator commands read the same three from `infra/pins.local.json` or the environment ([infra/README "Deployment pins"](../../infra/README.md#deployment-pins)). Read on 2026-12-03: **none of the three exists.** `gh variable list` shows `PROMOTION_ENABLED` alone, and the `beta` and `beta-plan` environments hold only `PROMOTION_*` names. Line numbers below are at `c0e2262c`.
  - **Unset in the repository**, the run refuses in its qualify job, after the three image builds: `refused: aws_account is not set`, exit 2 (`app/qualification/check_image.py:283-286`). Beta keeps serving and nothing is locked (checklist step 4, row 1a), but the attempt is spent. A re-run cannot recover it, because the workflow admits a first attempt only (`run_attempt == 1`, `beta-promote.yml:24`); it takes another reviewed merge, inside the merge cutoff.
  - **A well-formed but wrong `GENUI_AWS_ACCOUNT`** is worse. Its first comparison is in `preflight.reserve` (`runner.py:233`, `infra/scripts/preflight.py:367`, `unexpected account or region`), after `prepare` has taken the lock (`runner.py:221`). That is checklist row 1c: the lock held and no command that releases it.
  - **Unset on the operator checkout**, checklist steps 1–3 refuse: `reconcile.py:92` and `:108`, `month_renewal.py:79` and `expiry_renewal.py:56` load `preflight.py`, which reads the account at `:66`. Loading it at `3cab50ba` with no pins raises `PinError: aws_account is not set`. `maintenance abandon` and `restore-after-failed-migration` load it too (`maintenance.py:430`, `schema_recovery.py:125`), so the failure paths need the pins as much as the renewal does.
  - **Readback, all of it before the variable is set true** (the commands are in checklist §0.2 item 6):
    - `gh variable list --repo getforma-dev/forma-app-platform` shows the three names;
    - `GENUI_AWS_ACCOUNT` equals `aws sts get-caller-identity --query Account --output text`;
    - `GENUI_RDS_HOST` equals the stack's `DatabaseEndpoint` output, and `GENUI_RDS_RESOURCE_ID` equals that instance's `DbiResourceId`. Both readbacks were run read-only on 2026-12-03 and return the values the qualification image's source carries (`app/src/storage/managed_qualification.rs`);
    - the operator checkout has the same three values: checklist §0.3 exports them from the repository variables, so the two cannot differ, and a different value in `infra/pins.local.json` refuses (`disagree; set one value; stop`).
- **The renewal steps come first** (checklist steps 1–3, Victor's): reconcile December, reserve January, renew the canonical expiry to `2027-01-16T08:00:00Z`. They decide the stop this release sets (next section).
- **The infrastructure is unchanged.** Computed: `infrastructure_sha256` is equal at `7e6ff359` and at `c0e2262c`. Read back on 2026-12-03T07:21Z with an operator identity (`user/victor`), read-only:
  - `cloudformation describe-stacks` on `GenuiSyntheticFoundation`: `UPDATE_COMPLETE`, last updated `2026-11-16T00:26:14Z` by change set `forma-promotion-cc0d78eb-…` (release G's execution; nothing has updated the stack since), `DeploymentExpiresAtUtc` `2026-12-11T02:00:00Z`, `ImageDigest` `genui-synthetic@sha256:0e529d32…` (release G's), 15 parameters, 39 outputs;
  - `cloudformation list-change-sets`: none;
  - `cloudformation get-template-summary`: 105 resources, 15 parameters, `CAPABILITY_IAM`;
  - `cloudformation get-template` (stage `Original`): 105 resources; SHA-256 of the body as canonical JSON (sorted keys, compact separators) `eae2264ecae5fc953d3270aa24ec30d9ac5a1067805ecf48674197af7ee11344`, recorded so the close-out can compare.
- **The execute role** was read back at the same time with `iam get-role`, `iam list-role-policies`, `iam list-attached-role-policies` and `iam get-role-policy`:
  - `forma-beta-promotion-execute`, created 2026-11-02, session limit 3600 seconds, last used `2026-11-16T00:29:13Z` (release G);
  - trust: GitHub's OIDC provider alone, `sub` `repo:getforma-dev@268000170/forma-app-platform@1437433309:environment:beta`, `aud` `sts.amazonaws.com`;
  - one inline policy of the same name (15 statements), no managed policy attached;
  - `rds:CreateDBSnapshot` and `rds:DescribeDBSnapshots` on the instance and on `snapshot:forma-schema-release-*`, and `rds:AddTagsToResource` on those snapshots alone. The name has no version in it, so release H's `forma-schema-release-<8 hex>-v26` is covered;
  - `ecs:RunTask` on `task-definition/GenuiSyntheticFoundationMigrationTask99B85AB9:*`, with `ecs:cluster` equal to the stack's cluster. The stack's `MigrationTaskDefinition` output is that family at revision 34;
  - `iam:PassRole` for two roles, with `iam:PassedToService` `ecs-tasks.amazonaws.com`. They are the stack's `MigrationRole55C404E5` and `MigrationExecutionRoleB6B10AD3` (`describe-stack-resources`);
  - the instance in the policy is the first label of the stack's `DatabaseEndpoint` output.

  This is the policy release F read back; the infrastructure and the bootstrap are unchanged since.
- **Approve outside 05:00–05:45 UTC**, because the pre-release snapshot refuses inside the RDS backup window.
- **Approve well before `2026-12-10T02:00:00Z`.** The record is rechecked at the start of execution and again after the snapshot (up to 12 minutes later). An approval that crosses the expiry there refuses with beta still serving, and the release is then abandoned (checklist step 4, "Snapshot refused or slow").
- **No data mapping.** 0026 adds kinds, functions, policies and one nullable column. Nothing on beta changes until an operator runs `extend-entitlement` or `erase-member`.
- `/health/ready` answered `200` on 2026-12-03T07:23Z (the pool requires schema 25).

## What the approval must show

- `schema_release: {from_version: 25, to_version: 26, spec_sha256: 7768279b074cff73…}`, `schema_version: 25` (the live policy version at preparation) and `preserved.schema: false`;
- the sequence: snapshot database, stop both services, execute reviewed change set, verify stopped boundaries, run reviewed migration, activate both services, verify health and images;
- `deployment_contract_sha256: cb750f7ff2417b4f…`;
- **the stop, `expires_at_utc`: `2027-01-15T14:00:00Z`;**
- plus the scan and cost rows of checklist step 4 item 3: `review.scan` with `introduced: 0` for each of the three roles, and the two cost fields under their caps. This list is not complete without them.

The stop is the canonical expiry less the policy's 18 hours (`ops/promotion/runner.py:227`), so it depends on checklist step 3:

| Canonical expiry at preparation | Stop the release sets | When |
| --- | --- | --- |
| `2027-01-16T08:00:00Z` | **`2027-01-15T14:00:00Z`** | Steps 1–3 applied: December reconciled within 24 hours, `2027-01` reserved (`month_renewal`), the expiry renewed (`expiry_renewal --apply`), and not reverted |
| `2026-12-11T02:00:00Z` (today's) | `2026-12-10T08:00:00Z` | Step 3 not applied, or reverted |

**If the summary reads `2026-12-10T08:00:00Z`, do not approve**: reject the deployment and follow the checklist's abandon path. Without step 3, preparation also refuses `reviewed renewal required before expiry` from `2026-12-09T08:00:00Z`, after it has taken the lock (checklist step 4, row 1c).

## What runs

As release F: the snapshot `forma-schema-release-<promotion id prefix>-v26`, the outage, the change set, the migration task (`runtime.py migrate`: exit 0 committed, 1 nothing committed, 4 unknown), activation, and health with the images. On success the baseline takes the `to` digests and `policy.schema_version` 26.

## Rollback

The database is never rolled back by the pipeline; the snapshot protects the data.
- **Exit 1** (nothing committed) or a migration that never started: `maintenance restore-after-failed-migration`, after the 65-minute fence. It needs the previous release's expiry more than an hour away.
- **Exit 4**: refused by the restore; read the version with `maintenance read-schema-version` (APP-201, in PR #188) and act on it.
- **After success**: fix forward.

## After the release

- `/health/ready` 200; it requires schema 26 on every connection.
- The stack parameter `DeploymentExpiresAtUtc` and the expiry schedule read `2027-01-15T14:00:00Z` (checklist step 4 item 6).
- The canonical `policy.schema_version` is 26.
- `PROMOTION_ENABLED` is false again.
- Checklist step 5: `admission extend-entitlement --all-active --until 2027-02-15T00:00:00Z` for the trial organization; its receipt goes in the private trial folder (APP-229's last acceptance box).
- The close-out pull request removes `ops/promotion/schema-release.json`, writes `evidence/APP-229/release-<date>.md` and marks runbook §2.1 done.

## Limits

- **The third recheck's nits are not listed in this repository.** The verdict (GO_WITH_NITS at `d99d885d`) is in the tickets' logs; the text of its remaining findings is in the coordinator's review record alone. APP-230 owns them as an open item until the coordinator lists them in its Log or names another ticket. They are nits by the verdict; none blocks this release.
- **The deployment pins are read back, not set.** No agent creates repository variables. Until Victor creates the three, the first item of "Before approving" is not met and this record's candidate cannot pass its own promotion run.
- **The expiry is a decision made here** (the coordinator's, under Victor's delegation): `2026-12-10T02:00:00Z` turns the checklist's 24-hour margin into a refusal. A release later than that needs a new reviewed record (two values: the file and the pin). The alternative was the live stop, `2026-12-11T02:00:00Z`. One consequence: once PR #188 is on `main`, every promotion needs this record, because `main`'s contract differs from the live baseline. So between `2026-12-10T02:00:00Z` and the live stop of `2026-12-11T02:00:00Z` nothing at all can promote without a new reviewed pin, and those last 24 hours are closed even to an emergency renewal.
- **The role was read, not simulated.** Release F ran `iam simulate-principal-policy`; this readback reads the policy document and compares its resources with the stack. Deny statements and permission boundaries were not evaluated (the role shows no boundary).
- **The live template was not compared with the CDK source.** The readback shows that nothing has changed the stack since release G; preparation proves the exact change set and template.
- **The canonical state was not read** (`maintenance inspect` is an operator command). `policy.schema_version` 25 and the baseline digests are release F's and release G's records plus `/health/ready`. Preparation refuses before the lock if they differ.
- **No scan was checked.** New scanner findings are known only when preparation refuses (checklist step 4 item 1); no disposition is committed.
- **`erase-member` ships without its rehearsal.** APP-230's box for the dev-stand rehearsal of "Deletion on request" against a fAuth staging user is open, and the fAuth deletion stays the operator's own step.
- `schema-release.json` and its pin are removed by the close-out after the release.
