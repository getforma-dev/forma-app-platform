# Keys, migrations and compatible assets

How to rotate each credential the beta uses, how a schema migration reaches beta, and which client and asset versions run together. Written 2026-12-03 for [APP-071](../../Tickets/0-backlog/APP-071.md) from the stack source and the procedures already in force. Each fact names its source as `file:line`, and `ops/promotion/test_operations_runbooks.py` checks those lines and the `ops.promotion` commands named here.

**None of the rotations below has been exercised on beta** ([incident runbook](INCIDENT-RUNBOOK.md#what-has-been-exercised)). Each is put together from steps that have run on their own: the secret put of the pitch deploy and the announced restart of the trial. Each is marked with what it costs. Every step is Victor's (`docs/operations/TRIAL-RUNBOOK.md:5`). The commands use the trial runbook header's `out`, `$PY` and state variables (`docs/operations/TRIAL-RUNBOOK.md:7-19`).

## The credentials

| Credential | Where it lives | Who writes it | How it reaches the service | Rotation |
| --- | --- | --- | --- | --- |
| **Anthropic API key** | Secret `ComposerModel`, under its own KMS key (`infra/src/stack.ts:311-323`); output `ComposerModelSecretArn` | Victor, piped from the checkout's `.env` (`docs/pitch/DEPLOY-RUNBOOK.md:179-186`) | ECS injects it at task start, into the service container only (`infra/src/stack.ts:364-370`) | [The service secret procedure](#rotating-a-credential) |
| **Slack bot token and signing secret** | Secret `SlackApp`, `{"bot_token","signing_secret"}` (`infra/src/stack.ts:324-335`); output `SlackAppSecretArn` | Victor (`docs/pitch/DEPLOY-RUNBOOK.md:195-201`) | The same, as two variables | The same, with `--object` |
| **Hosted sign-in configuration** (auth origin, issuer, audience, public client ids, tenant routing; private, though not secret) | Secret `AuthConfiguration` (`infra/src/stack.ts:292-310`); output `AuthConfigurationSecretArn` | Victor, from `window_requests.py auth-configuration` (`docs/pitch/CLEAN-TRIAL-DEPLOY.md:99`) | At task start | Only when FormaStack changes a client. Compose, put, announced restart |
| **Provider invitation capabilities** | Secret `ProviderCapabilities` (`infra/src/stack.ts:285-291`) | The `admission issue` and `revoke` commands, never by hand | At task start (at most 128 entries) | Not rotated. Revoke and reissue codes (`docs/operations/TRIAL-RUNBOOK.md:284`) |
| **fAuth management secret** | FormaStack's own secret, attached by ARN through `ProviderManagementSecretArn` (`infra/src/stack.ts:541-551`) | **FormaStack** | The operator task, at each task start | FormaStack rotates the value in place, and the next operator task reads it. A new ARN is a stack parameter change, which needs a separately reviewed operator delivery (`docs/pitch/BETA-PROMOTION.md:17`) |
| **One-shot invitation input** | Secret `OperatorInvitationInput` | `admission issue`, which always empties it afterwards (`docs/operations/TRIAL-RUNBOOK.md:284`) | The operator task | Nothing stays in it to rotate. If it is ever found not empty, put `{}` back twice: one put only moves the addresses to `AWSPREVIOUS` (`docs/operations/TRIAL-RUNBOOK.md:304`) |
| **Database, application roles** | No password. IAM tokens bound to the instance, refreshed by the runtime supervisor every 240 s (`docs/operations/TRIAL-RUNBOOK.md:656`, `:1015`) | — | — | Nothing to rotate |
| **Database, `genui_migration`** (the master user; the operator and migration tasks sign in with it) | Secret `MigrationSecret` (`infra/src/stack.ts:212-218`). No rotation schedule | — | `PGPASSWORD` at each operator or migration task start | [No exercised procedure](#the-migration-password) |
| **KMS keys** of the secrets, the bucket and the organizations | `enableKeyRotation: true` on each (`infra/src/stack.ts:285-286`, `:225-227`) | AWS, yearly | — | Automatic |
| **Sessions** | Opaque cookies whose state lives in server records (`app/src/auth/cookies.rs:1-4`). The run cookie is tagged under a key held by the process (`app/src/auth/cookies.rs:6-11`) | — | — | Ending every session is an announced restart. For one member: removal, or their sign-out everywhere |
| **GitHub to AWS** | OIDC roles. No long-lived key is stored in GitHub (`docs/architecture/ADR-017-BETA-PROMOTION.md:11`) | — | — | Nothing to rotate |
| **Victor's operator access key** (`user/victor`) | IAM | Victor | His machine | Standard IAM key rotation. The security-event rules mail `CreateAccessKey`, and that mail is expected (`docs/operations/TRIAL-RUNBOOK.md:922`) |

## Rotating a credential

This covers the Anthropic key and the Slack secrets: a secret that the service reads once, at task start.

**What it costs.** One announced restart signs every member out (`ops/promotion/admission.py:28-29`). A release would also load the new value, but each release takes 18 hours off the stop (`docs/architecture/ADR-019-MAIN-TRUNK-AND-RESERVATION-CAP.md:40`). Use the restart.

1. **Get the new value** from the provider:
   - Anthropic: create a new key in the console.
   - Slack: regenerate the signing secret, or reinstall the app for a new bot token, in the app's settings.

   Keep the old one working until step 5.
2. **Put it in the checkout's gitignored `.env`.** `read_env.py` reads it and refuses a duplicate name, an empty value or a control character. It never prints a value to a terminal (`app/scripts/read_env.py:1-23`).
3. **Write the secret** with your operator identity, from the repository root:

   ```sh
   python3 -I app/scripts/read_env.py --raw ANTHROPIC_API_KEY | wc -c        # a byte count > 0; nothing else is printed
   python3 -I app/scripts/read_env.py --raw ANTHROPIC_API_KEY \
     | aws secretsmanager put-secret-value --secret-id "$(out ComposerModelSecretArn)" --secret-string file:///dev/stdin --query VersionId
   # Slack: --object bot_token=SLACK_BOT_TOKEN signing_secret=SLACK_SIGNING_SECRET, and --secret-id "$(out SlackAppSecretArn)"
   ```

   Expected: one `VersionId` (a UUID). Record it, never the value. The service still runs on the old value.
4. **Announce, then restart.** Tell the members first, then run:

   ```sh
   $PY -m ops.promotion.admission restart --state-bucket "$PROMOTION_STATE_BUCKET" --state-prefix "$PROMOTION_STATE_PREFIX" \
     --expected-state-sha256 "<fresh hash from maintenance inspect>" --organization "$TRIAL_ORG" \
     --output "$TRIAL/restart-rotate-$(date -u +%Y%m%dT%H%M%S).json" --announced
   ```

   Expected: `{"status": "restarted", ...}` once the forced deployment settles and the boundary is proved again (`docs/operations/TRIAL-RUNBOOK.md:316-323`). The boundary compares the configured set of secrets, not their values (`docs/pitch/DEPLOY-RUNBOOK.md:236`), so a new version does not refuse.
5. **Verify, then retire the old value.**
   - `/health/ready` answers 200.
   - Victor builds one app on the canvas (Slack: `/forma what's waiting for my approval`).
   - The `model.call_failed` filter of `docs/operations/TRIAL-RUNBOOK.md:1002-1004` shows no 401 or 403 in the next 30 minutes.

   Only then revoke the old key in the Anthropic console (Slack: retire the old token and signing secret in the app's settings).
6. **Undo, before step 5's revoke.** Move `AWSCURRENT` back to the previous version, then restart again:

   ```sh
   aws secretsmanager update-secret-version-stage --secret-id "$(out ComposerModelSecretArn)" --version-stage AWSCURRENT \
     --move-to-version-id <the previous VersionId> --remove-from-version-id <the new VersionId>
   # Slack: the same with --secret-id "$(out SlackAppSecretArn)"
   ```

**An exposed key** is S1. Revoke it at the provider **first**: building and Ask, or Slack, stop until the new value is in. Then run steps 1–5 without waiting for a quiet hour.

**Another model provider** is not a rotation. The service calls one provider, and changing it is a code change and a release ([known limitations](LIMITS-AND-BUDGET.md#known-limitations)).

## The migration password

`genui_migration` is the database's master user, and its password lives in `MigrationSecret` (`infra/src/stack.ts:212-218`). There is no rotation schedule, and **no procedure has been written or exercised**. Only the operator and migration tasks use the password, and they read it at task start. The service is not affected, because its roles sign in with IAM tokens (`docs/operations/TRIAL-RUNBOOK.md:656`). If the password is exposed (S1):

1. Deny-all is not needed. The database is not public (`infra/src/stack.ts:220`), and only the task security group reaches it (`infra/src/stack.ts:210`).
2. Run no operator or migration task, and no schema release, until the password is rotated.
3. The rotation itself needs both the master password on the instance and the secret's `password` field changed together. It is a separately reviewed operation with Victor's word. Rehearse it first on the scratch copy of the restore drill (`docs/operations/TRIAL-RUNBOOK.md:414-455`). [APP-071](../../Tickets/0-backlog/APP-071.md) keeps it open as an unexercised procedure.

## Migrations

A migration reaches beta only inside a **reviewed schema release**, through the one approval ([ADR-017 amendment](../architecture/ADR-017-BETA-PROMOTION.md#amendment-2026-11-06-reviewed-schema-releases), `docs/architecture/ADR-017-BETA-PROMOTION.md:21-27`).

1. **Author it.** Add one new `app/migrations/NNNN_*.sql` with its `catalog-vN.json` pin, the manifest and the other pins. Never edit an applied migration (`app/AGENTS.md:19-21`). `just check schema-pins` refuses a partial pin update.
2. **Lockstep, not expand and contract.** Each build checks the database against the catalog it embeds and refuses another version at startup (`docs/pitch/DEPLOY-RUNBOOK.md:281`, `app/src/storage/catalog.rs:17`). Once a migration commits, no earlier image starts. The release order is fixed: the image and its migration go out together.
3. **The record pull request.** It holds `ops/promotion/schema-release.json` and `evidence/<ticket>/SCHEMA-RELEASE.md`, with every value also pinned in `ops/promotion/schema_release.py`. Preparation refuses a release that does not match the baseline, the candidate and the unchanged infrastructure digest (`docs/pitch/BETA-PROMOTION.md:35-43`).
4. **Approve** outside 05:00–05:45 UTC, the database backup window (`docs/pitch/BETA-PROMOTION.md:47`). Check the packet's `schema_release`, `preserved.schema` and `sequence` (`docs/pitch/BETA-PROMOTION.md:45`).
5. **Execution:**
   1. a manual snapshot while beta still serves;
   2. the rechecks;
   3. stop both services;
   4. the change set;
   5. the migration task once;
   6. activate.

   (`docs/pitch/BETA-PROMOTION.md:49-56`)
6. **Failure:**
   - Exit 1, or a migration that never started: `maintenance restore-after-failed-migration`.
   - Exit 0 followed by a later failure, exit 4, or any other code: fix forward after `maintenance read-schema-version`.

   (`docs/pitch/BETA-PROMOTION.md:62-125`; `ops/promotion/maintenance.py:446`)
7. **After:** remove `schema-release.json` in a close-out pull request (`docs/pitch/BETA-PROMOTION.md:133`).

Exercised: releases A (20 → 22) and B (22 → 24) on 2026-11-14 and F (24 → 25) on 2026-11-15 (`evidence/APP-175/release-2026-11-14.md`, `evidence/APP-194/release-2026-11-14.md`, `evidence/APP-225/release-2026-11-15.md`). The failure path has never run on beta.

## Compatible client and assets

- **The canvas and page assets ship inside the service image.** The admin bundle is embedded at build time (`app/src/main.rs:14-16`), loaded through its manifest at start (`app/src/main.rs:161`) and served from `/_assets/` (`app/src/main.rs:452`). There is no separate asset deployment and no CDN. A release replaces the service and its assets in one step. Pages answer `Cache-Control: no-store` (`app/src/main.rs:607`), so the next page load picks up the new bundle.
- **Open tabs after a release.** Every release (`docs/pitch/BETA-PROMOTION.md:11`) and every announced restart (`ops/promotion/admission.py:28-29`) signs everyone out. The member signs in again and gets the new page and assets. Tell members in the announcement: "reload the page and sign in again".
- **The images that run together.** Each release qualifies three ARM64 images (service, qualification, operator) from one exact source commit (`docs/pitch/BETA-PROMOTION.md:7`). Recovery uses compatible qualified images through a reviewed release (`docs/pitch/BETA-PROMOTION.md:153`). A replaced task definition is INACTIVE, so an older revision is never a rollback (`docs/pitch/DEPLOY-RUNBOOK.md:277-279`). The only other revision that is ACTIVE is deny-all, which runs on the same image.
- **Saved apps across contract editions.** Saved work pins its publication, and a new publication does not reinterpret it (`docs/architecture/ADR-002-CONTRACT-EDITION.md:11`). A change creates a new edition and keeps every earlier valid vector (`docs/architecture/ADR-002-CONTRACT-EDITION.md:21`, `:47`). A published edition and its lock never change in place. `just check contracts` verifies the lock.
- **Which rollback works when:**

  | When | What works |
  | --- | --- |
  | Before a migration commits | Abandon a prepared release, or restore after a failed migration (`docs/pitch/BETA-PROMOTION.md:159-183`, `:100-123`) |
  | After a migration commits | Fix forward only |
  | Exposure on the live build | Deny-all, then fix forward |

## Backup, restore and deletion

| Procedure | Where | Exercised |
| --- | --- | --- |
| Automated backups (7 days) and a manual snapshot per schema release | `infra/src/stack.ts:220`; `docs/pitch/BETA-PROMOTION.md:51` | Snapshots taken by releases A, B and F |
| Restore drill (snapshot, scratch copy, identical organization stats from the operator task) | `docs/operations/TRIAL-RUNBOOK.md:414-455` | 2026-11-15 (`evidence/APP-188/restore-drill-2026-11-15.md`) |
| Restoring the live database (new instance, stopped service, endpoint and IAM re-pointed) | `docs/pitch/DEPLOY-RUNBOOK.md:291` | Never |
| Per-member erasure on request | `docs/operations/TRIAL-RUNBOOK.md:537` | Not yet on beta (release H) |
| Removing a member and their uploads | `docs/operations/TRIAL-RUNBOOK.md:327-342` | Code paths tested; no beta record |
| Organization purge (documented, not planned) | `docs/operations/TRIAL-RUNBOOK.md:457-459` | Not on beta |
