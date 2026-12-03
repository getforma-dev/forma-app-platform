"""Operator-only admission channel (ADR-007 D7.19, D7.1, D7.7, D7.8, D7.17; APP-073).

Never an HTTP, application or signup path. Closed subcommands only; no generic
SQL. Every command connects as the migration identity (session_user and
current_user must be genui_migration) over verify-full TLS using only the
libpq-style environment (PGHOST, PGPORT, PGUSER, PGPASSWORD, PGSSLROOTCERT,
PGDATABASE=genui), proves the reviewed latest catalog, then acts as
genui_owner under explicit organization scope in D7.1's lock order
(organization FOR SHARE, then the member or code row FOR UPDATE, then the
operator audit head) and appends to the `operator` audit chain.

Authority on apps and saved work (ADR-007 amendment of 2026-10-29, APP-010
review M2 and m7): `create-app` writes an app shell and its owner's
`edit_definition`; `grant-permission` and `revoke-permission` write one row of
the closed GRANTABLE set (a revocation advances the member's epoch);
`revoke-creator-authority` ends a saved work's creator authority. Each change
appends `permission.granted`, `permission.revoked` or
`creator_authority.revoked` to the operator chain.

Organization roles (ADR-021, migration 0025): `set-role` sets an active
member's role (owner, admin, manager, member or viewer), advances the member's
epoch and appends `membership.role_changed`; it refuses to demote the last
active owner. `issue --role` names the role a code admits with (member or
viewer). `list` shows each redeemer's role.

Membership lifecycle (CLASS-CONTINUATION-PLAN §2.2 and §2.3, migration 0026;
APP-229, APP-230): `extend-entitlement --until <RFC 3339 UTC> (--principal <id>
| --all-active)` moves one active member's, or every active member's, active
entitlements later, never earlier (a lapsed entitlement, active with a past
expires_at, comes back; a revoked one is untouched; no epoch advances), one
`entitlement.extended` event per changed member. `erase-member --principal <id>
--confirm <id>` is deletion on request for an already revoked member: the
genui_owner definer walks the member's own apps, folders, files, sources (unless
a surviving saved work created by someone else binds them), their own works in
other owners' apps that bind a source that goes, sessions, tokens, links, cards,
labels, grants and shares with the guests' links and flows (children before
parents), detaches someone else's folder for one of the member's apps, clears the
note of a single-use code they redeemed, scrubs their agent access log rows (no
label, no title; the hashes stay), revokes the entitlements, clears the name and
role and tombstones the provider subject, each only while not yet so; the command
then proves against pg_catalog that no content row names the member, their former
apps, folders, sources or removed works, that the chains did not move and that at
most 100 objects are named for the S3 sweep (erase_too_many_objects, before the
commit), and appends one `member.erased` event; a repeat changes nothing.
Both do their database work in migration 0026's SECURITY DEFINER functions,
owned by genui_owner under FORCE row-level security, and refuse kind_refused
below schema 26. The S3 objects of the deleted files and sources are
ops/promotion/admission.py's, from the keys the result names.

Source revisions and their saved work (APP-012; ADR-007 D7.10, ADR-009 D9.3;
APP-077 review M2): `register-source-revision --record` inserts one NEW
`source_revisions` row from `upload-sources`' printed record, with the real
digests of the objects already written at ADR-009 B1's keys; a revision is
never rewritten (an identical record is `unchanged`, a differing one refused).
`create-bound-work` writes a new saved work at version 1 that copies an
existing work's publication, context and bindings and binds one source input
to another live revision of the same source with the same contract; the old
work and its records are untouched. Each writes one operator-chain event
(`source_revision.registered`, `work.seeded`; ADR-007 D7.8 as amended by
APP-084), and an unchanged rerun writes none.

A new access code's secret (32 CSPRNG bytes, base32) is printed exactly once,
on standard output, after its transaction commits. It is never logged, stored
or written anywhere else; only its domain-separated digest is stored. In a
managed (ECS) task, whose standard output is CloudWatch Logs, the operator
instead mints the code on its own machine (infra/scripts/window_requests.py
mint-code) and passes `issue --code-digest` only: the task never sees the
secret and prints only the digest; a reused digest refuses (code_index primary
key), and a pre-minted code never carries a provider invitation. Listing
and audit show identifiers, status and counts only. Refusals print a fixed
reason code on standard error and never echo an argument value.

Provider invitations (APP-073 acceptance 6 and 7, ADR-003): `issue` with an
intended email and the explicit least-privilege role records a `pending` create
in the code's transaction, then, after COMMIT, sends exactly one server-only
create to fAuth's management API (provider_management.py) and records
`confirmed` with the remote invitation id, `failed`, or `unknown`; a create is
never repeated. The returned `invite_token` goes only into the environment's
provider capability secret in AWS Secrets Manager (ADR-003 amendment
2026-10-30), keyed by the invitation row; the operator host keeps no copy, and
the service receives it at its next task start. `revoke` commits the local
revocation first, removes the code's capability from the secret (with the
secret alone configured, as in the managed operator task) and then revokes
remotely; `reconcile` removes every capability that can no longer be handed off
and settles pending/unknown operations by inspecting the provider, one run per
organization at a time, attributing each remote invitation to at most one
create (see judge_creates). Provider settings come only from the environment
(GENUI_PROVIDER_*; the management key from a 0600 file or the environment,
never argv); the secret's ARN from GENUI_PROVIDER_CAPABILITY_SECRET_ID or
`--capability-secret-id`.

Managed invitations (ADR-003 amendment 2026-10-30, "managed invitations"; APP-076
gap G2): on RDS, reachable only from tasks, a redeemable code is issued by
`issue --code-digest <d> --provider-input-from-secret` in the managed operator
task. The task receives FormaStack's existing tenant-scoped management secret,
attached by ARN under approval A12 and never copied (its `management_key` and
`tenant_id` JSON keys, injected by ECS, beside the stack's non-secret
management URL; provider_management.management_configuration; the injected
tenant must equal the code's bound tenant before any provider call), and the
injected GENUI_OPERATOR_INVITATION_INPUT_JSON (a small document the operator
host writes immediately before the task and empties right after:
`{"format": ..., "invitations": [{organization_id, code_digest, email, role,
issuer, tenant}]}`, composed by infra/scripts/window_requests.py
invitation-input). The command takes the one entry whose organization and code
digest equal its arguments (refusing a missing or ambiguous entry before any
connection) and then runs exactly the invitation path above: `pending` in the
code's transaction, one server-only create after COMMIT, confirmed/failed/
unknown, the invite_token only into the capability secret. The intended address
lives only in the input secret and at the provider: never in an override,
argv, CloudTrail, the log or this command's output, which prints identifiers,
states and the digest only. `issue --provider-email` (the address in argv) stays
refused in a managed task; `reconcile` and `revoke` run there with the same
attached management secret.

Spend Review in Northstar (APP-076 gap G3, ADR-010 act 6): `seed-spend-review`
seeds the Spend Review fixture bundle (contracts/fixtures/impl-2026-10-28.1/
spend-review.json, the exact bytes and digests the operator seed places in the
second fixture organization) into the named fixture organization through
tenant_seed.seed itself, under organization scope and the organization FOR
SHARE, in one transaction: the app shell, the seeded definition revision with its
inputs and record schemas, the publication, the saved work, its collection and
bindings, the expenses source revision and the seeded EXP-002 outcome, labeled
"seeded definition" as the seed labels every fixture definition (ADR-010 §1,
demo R3). Exact-match idempotent (`changed: false` on a repeat; any differing
row refuses whole). A change writes one `app.seeded` operator-chain event (ADR-007
D7.8 as amended by APP-084); a repeat writes none. The
definition is not re-admitted through the service's whole-output admission
path (APP-010, Rust): that path is not reproducible from Python byte for byte,
so the seeded rows are used, exactly as the seed itself placed them.

The prebuilt library (ADR-011 pitch, APP-094): `seed-library` seeds every library
app of contracts/fixtures/library/ (the catalog sidecar names each fixture and its
digest; tenant_seed.make_library_bundles validates all of them before the first
write) into the named fixture organization through tenant_seed.seed, in one
transaction under the organization FOR SHARE, exactly as `seed-spend-review`
does for one bundle: app shell, definition revision with inputs and record
schemas, publication, saved work with its collection and bindings, the source
revision (its REAL normalized digest, the bytes `library_sources.py build`
places in the cache or the deploy uploads), the seeded decision record and the
author's grants. Exact-match idempotent (`changed: false` on a repeat; any
differing row refuses whole). It writes no audit event, unlike `seed-spend-review`:
D7.8 names no kind for the library seed or its author grants (an accepted limit,
APP-084). The output lists each app with its identities, so the retained JSON is the record.

Provider tenant bindings (APP-078 B1): `bind-provider-tenant` binds an existing
organization (the two seeded ones) to its real provider tenant for an issuer, the
row the callback's registry/database agreement needs (ADR-006; the seed binds only
the fixture issuer). Identifiers only, so it runs in the managed operator task.
A created binding writes one `provider_tenant.bound` operator-chain event (ADR-007
D7.8 as amended by APP-084); a repeat writes none. The seed's own bindings write none.

Sign-in handles (APP-009, ADR-006 §handle): `issue-handle` gives an organization
without one its first live handle (fresh, or an exact already-issued `--handle`
so one routing value serves every environment); `rotate-handle` adds a second
live handle; `retire-handle` stops the old one after FormaStack re-registers the
client's return_entry_url. Handles are non-secret routing and are printed.
"""
import argparse
import base64
import datetime
import hashlib
import json
import os
import re
import secrets
import sys
import time
import uuid

import provider_management as provider
import runtime

# ADR-007 D7.17, as enforced by migration 0003's CHECKs and definer bodies.
DEFAULTS = {
    "trial_entitlement_days": 30,
    "code_expiry_days_default": 14,
    "code_expiry_days_max": 30,
    "max_redemptions_default": 1,
    "max_redemptions_max": 10,
    "presignup_reservation_minutes": 10,
    "presignup_reservations_live_max": 10,
    "pending_admission_hours": 24,
    "list_rows_max": 100,
    "code_secret_bytes": 32,
    "handle_bytes": 16,
}
CHAINS = ("workspace", "control", "data", "admission", "operator")
# D7.8's closed operator kinds; the last three arrive with the ADR-007 amendment
# of 2026-10-29 (APP-010 review M2) and migration 0005's widened operator policy.
OPERATOR_KINDS = ("organization.provisioned", "handle.rotated", "code.issued", "code.revoked", "code.extended",
                  "membership.revoked", "entitlement.revoked", "permission.granted", "permission.revoked",
                  "creator_authority.revoked", "provider.invitation.created", "provider.invitation.reconciled",
                  "provider.invitation.revoked", "source_revision.registered", "work.seeded", "provider_tenant.bound",
                  "app.seeded", "membership.role_changed", "entitlement.extended", "member.erased", "allowance.set")
# Plans and allowances as data (docs/planning/RELEASE-I-PLANS-AND-ALLOWANCES.md, migration 0027;
# APP-222 part B, APP-231, APP-239): `allowance.set` arrives with 0027, as do
# genui.organization_allowances and the resolver genui_private.allowance. Below that version
# set-allowance, list-allowances and extend-entitlement --plan-length refuse allowance_unsupported
# and write nothing.
ALLOWANCE_SCHEMA_VERSION = 27
ALLOWANCE_DOMAIN = b"forma:allowance-set:v1"
# The closed key list (design D6: the table checks only a key's format). Per key: the least and the
# greatest value set-allowance accepts, the compiled default when there is one (a number the
# operator can print), else the service's deployment setting that holds the default (which the
# operator cannot read and therefore never prints as a number). app/src/http/allowances.rs holds
# the same list for the service; ALLOWANCE_KEYS and AllowanceKey are compared by a test.
ALLOWANCE_KEYS = {
    "ai_calls_per_member_per_day": (0, 100000, None, "GENUI_MODEL_DAILY_CALLS_PER_MEMBER"),
    "ai_calls_per_day": (0, 1000000, None, "GENUI_MODEL_DAILY_CALLS"),
    "mcp_calls_per_token_per_hour": (1, 100000, None, "GENUI_LIMIT_MCP_TOKEN_PER_HOUR"),
    "mcp_calls_per_member_per_hour": (1, 100000, None, "GENUI_LIMIT_MCP_MEMBER_PER_HOUR"),
    "agent_token_mints_per_member_per_hour": (1, 100000, None, "GENUI_LIMIT_AGENT_TOKEN_MINTS_PER_HOUR"),
    "agent_tokens_per_member": (0, 100, 10, None),
    "member_writes_per_hour": (1, 100000, 120, None),
    "command_writes_per_hour": (1, 100000, 300, None),
    "membership_days": (1, 400, 30, None),
}
# The two keys admit_model_call judges; for these the operator prints the deployment ceiling.
AI_ALLOWANCE_KEYS = ("ai_calls_per_member_per_day", "ai_calls_per_day")
# Membership lifecycle (CLASS-CONTINUATION-PLAN §2.2/§2.3, migration 0026; APP-229, APP-230): the two
# operator kinds above arrive with 0026, as do the genui_owner definers extend_entitlement and
# erase_member that do the database work. Below that version both commands refuse kind_refused and
# write nothing. `--until` is RFC 3339 UTC to the second, after now and at most 400 days ahead.
LIFECYCLE_SCHEMA_VERSION = 26
EXTEND_MAX_DAYS = 400
EXTEND_DOMAIN = b"forma:entitlement-extended:v1"
ERASE_DOMAIN = b"forma:member-erased:v1"
# erase-member's own statement timeout (connect() sets 5 s for every other command): the walk is one
# definer call over every table of the member's world; 120 s bounds it on a live database.
ERASE_STATEMENT_TIMEOUT = "120s"
# The most objects one erasure may name for the caller's S3 sweep (box-file keys plus source
# revisions): the same bound ops/promotion/admission.py applies. Above it the task refuses
# erase_too_many_objects before its commit, so nothing is deleted and nothing is left unswept
# (recheck MAJOR-2); raising it is a reviewed change to both files. The bound is also what keeps
# the task's result on ONE log line: the result names every key (about 120 bytes each), so at 100
# objects the line is roughly 14.6 KB, and the container log path may split a line at 16 KiB (not
# verified for Fargate 1.4.0). A split result line is unreadable on the first run and on every
# resume, which re-reads the same log. Before raising the bound, confirm the result line still
# arrives whole, or move the key list out of the log line (recheck 2 NIT).
ERASE_OBJECTS_MAX = 100
UNTIL = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z")
# Columns that may still name an erased member afterwards (every one a foreign key to principals or
# memberships, read from pg_catalog by erase_proofs): the identity and legal rows, and the authorship
# of entries, publications, copies, labels, folder work and shares in resources someone else owns,
# which stay with their owner and are attributed to the nameless principal (Victor, Q3). Any other
# key column still naming the member refuses erase_incomplete and rolls the erasure back.
# saved_work.created_by is listed for one case only, and erase_proofs counts it on its own: a work
# the member created that someone else has a stake in (ERASE_STAKE). Every other work of theirs is
# gone, whatever app held it (recheck 2 MAJOR). work_shares.sharer_id likewise: only a share the
# member made of such a kept work stays (so its grants keep their share record); erase_proofs
# counts every other one.
ERASE_KEEPS = frozenset({("principals", "principal_id"), ("memberships", "principal_id"), ("member_consents", "principal_id"),
                         ("entitlements", "principal_id"), ("agent_tokens", "principal_id"),
                         ("internal_record_revisions", "creator_id"), ("internal_record_revisions", "updater_id"),
                         ("publications", "author_id"), ("publications", "approver_id"), ("saved_work", "created_by"),
                         ("work_data_copies", "actor_principal_id"), ("app_labels", "updated_by"),
                         ("box_file_sources", "registered_by"), ("box_derivations", "created_by"), ("box_explanations", "created_by"),
                         ("box_briefs", "created_by"), ("box_shares", "granted_by"), ("box_file_grants", "granted_by"),
                         ("work_shares", "revoked_by"), ("work_shares", "sharer_id"), ("command_claims", "principal_id")})
# command_outcomes.principal_id is not listed: its key is the composite one to command_claims, not to
# memberships, so principal_columns() never names it; the claim row is the kept key it follows.
# code_redemptions.principal_id is not listed for the same reason (recheck NIT): its key's parent is
# entitlements, so principal_columns() never names it; the redemption row stays (the legal record).
# Tables with an app_id, box_id, source_id or work_id column that keep rows naming an erased member's
# former resources: the audit chain (identifiers and hashes). The agent access log has no such column
# (its ids are array columns); its labels are scrubbed and proven by erase_proofs.
ERASE_RESOURCE_KEEPS = frozenset({"audit_events"})
# 0027 (PR #163 recheck MINOR), restated here independently of the migration's own predicate: the
# single-use codes nobody redeemed whose invitation went to an address that an invitation of a
# single-use code the member (%(p)s) redeemed also went to. Read BEFORE the definer runs (it deletes
# the invitation rows, the only link). PR #193 review MAJOR: such a code is cleared only once it has
# ended (ERASE_SIBLING_ENDED); afterwards each ended one must carry no note and no invitation row,
# and while any is live (ERASE_LIVE_SIBLING_CODES) the definer must refuse sibling_code_live.
ERASE_SIBLINGS = """FROM genui.access_codes a WHERE a.organization_id=%(o)s AND a.max_redemptions=1
       AND NOT EXISTS (SELECT 1 FROM genui.code_redemptions d WHERE d.organization_id=a.organization_id AND d.code_id=a.code_id)
       AND EXISTS (SELECT 1 FROM genui.provider_invitations i WHERE i.organization_id=a.organization_id AND i.code_id=a.code_id
           AND i.intended_email_digest IN (SELECT j.intended_email_digest FROM genui.provider_invitations j
               JOIN genui.access_codes b ON b.organization_id=j.organization_id AND b.code_id=j.code_id
               JOIN genui.code_redemptions d ON d.organization_id=j.organization_id AND d.code_id=j.code_id
               WHERE j.organization_id=%(o)s AND b.max_redemptions=1 AND d.principal_id=%(p)s))"""
# Ended, here and at the provider: not redeemable (revoked, or past expires_at), and no invitation
# row of the code still open: every create failed or the code has a confirmed revoke (process_revoke
# and reconcile confirm one per code), and no revoke is unconfirmed. An open row is the only record
# through which `revoke` and `reconcile` can still reach the remote invitation.
ERASE_SIBLING_ENDED = """(a.status<>'active' OR a.expires_at<=now())
       AND NOT EXISTS (SELECT 1 FROM genui.provider_invitations i WHERE i.organization_id=a.organization_id AND i.code_id=a.code_id
           AND (i.operation='revoke' AND i.state<>'confirmed'
                OR i.operation='create' AND i.state<>'failed' AND NOT EXISTS (SELECT 1 FROM genui.provider_invitations r
                    WHERE r.organization_id=a.organization_id AND r.code_id=a.code_id AND r.operation='revoke' AND r.state='confirmed')))"""
ERASE_SIBLING_CODES = "SELECT a.code_id::text " + ERASE_SIBLINGS + " AND " + ERASE_SIBLING_ENDED + " ORDER BY 1"
ERASE_LIVE_SIBLING_CODES = "SELECT a.code_id::text " + ERASE_SIBLINGS + " AND NOT (" + ERASE_SIBLING_ENDED + ") ORDER BY 1"
# Someone else's stake in a saved work `w` the member (%(p)s) created, restated here independently of
# migration 0026's own predicate: a record revision another principal created or updated, a
# work_permissions row of another principal, or an unrevoked work_shares grant to a named other
# principal. Only such a work may still carry the member in created_by after the erasure.
ERASE_STAKE = """(EXISTS (SELECT 1 FROM genui.internal_record_revisions r WHERE r.organization_id=w.organization_id AND r.app_id=w.app_id
       AND r.work_id=w.work_id AND (r.creator_id<>%(p)s OR r.updater_id<>%(p)s))
   OR EXISTS (SELECT 1 FROM genui.work_permissions g WHERE g.organization_id=w.organization_id AND g.app_id=w.app_id
       AND g.work_id=w.work_id AND g.principal_id<>%(p)s)
   OR EXISTS (SELECT 1 FROM genui.work_shares g WHERE g.organization_id=w.organization_id AND g.app_id=w.app_id
       AND g.work_id=w.work_id AND g.revoked_at IS NULL AND g.grantee_id IS NOT NULL AND g.grantee_id<>%(p)s))"""
# ADR-007 amendment (APP-010 review M2, m7): what grant-permission/revoke-permission
# may write, and the resource each permission names. A closed subset of what the
# 0002 permission tables allow: never share_work or export (no Phase 1 path uses
# them). record_review (W4's work-level reviewer permission, in the
# work_permissions CHECK from migration 0024) is grantable and revocable from
# 2026-11-14 (W4 review M1: a personal reviewer grant must be revocable from the
# operator channel); a grant refuses permission_unsupported below schema 24, a
# revoke needs no gate. The organization's admin standing is no permission row
# since migration 0025 (ADR-021): it is the membership's role, set by `set-role`.
GRANTABLE = {"discover": "app", "run": "app", "edit_definition": "app", "review_publish": "app",
             "record_read": "work", "record_write": "work", "record_review": "work", "source_read": "source"}
# Permissions whose table CHECK admits them only from a schema version: a grant below it refuses.
GATED_PERMISSIONS = {"record_review": 24}
# The (app, work, source) arguments each resource takes, exactly.
RESOURCE_SHAPE = {"app": (True, False, False), "work": (True, True, False), "source": (False, False, True)}
# ADR-021 (migration 0025): the organization roles, highest first, and the two an
# access code may admit with (a manager, admin or owner is promoted after joining).
ROLES = ("owner", "admin", "manager", "member", "viewer")
CODE_ROLES = ("member", "viewer")
ROLE_SCHEMA_VERSION = 25
ROLE_DOMAIN = b"forma:member-role:v1"
# `issue --note`: the operator's own label for a code (who it is for), stored in
# access_codes.note once migration 0023 adds that column (the real-user trial, W1).
# Before it, a note refuses `note_unsupported` before any write. Never an address.
NOTE_BYTES_MAX = 200
CODE_DOMAIN = b"forma:access-code:v1"
HANDLE_DOMAIN = b"forma:signin-handle:v1"
EMAIL_DOMAIN = b"forma:intended-email:v1"
UUID = re.compile(r"[0-9a-f]{8}-[0-9a-f]{4}-[47][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}")
LABEL = re.compile(r"[a-z0-9][a-z0-9._@-]{0,63}")
# ADR-003:37 / APP-073 acceptance 6: the provider's least-privilege identity role only.
# FormaStack server_only built-in roles are role_admin and role_user (gatewasm 1bf5d3b,
# crates/server/src/handlers/management.rs:1694-1712); widen only by an APP-006-accepted
# contract, never by operator input. Independent review M1.
PROVIDER_ROLES = ("user",)
APP_PERMISSIONS = ("discover", "run", "edit_definition")
WORK_PERMISSIONS = ("record_read", "record_write", "share_work", "export")
# ADR-003 amendment 2026-10-30 (managed invitations): the OperatorInvitationInput secret, injected
# whole into the managed operator task only. `{}` is the empty document the operator host writes
# back right after the task; otherwise exactly this shape, every entry closed.
INVITATION_INPUT_ENV = "GENUI_OPERATOR_INVITATION_INPUT_JSON"
INVITATION_INPUT_FORMAT = "forma:operator-invitation-input:v1"
INVITATION_INPUT_BYTES_MAX = 65536
INVITATION_INPUT_ENTRIES_MAX = 64
INVITATION_KEYS = frozenset({"organization_id", "code_digest", "email", "role", "issuer", "tenant"})
# The fixture organization the Spend Review seed may target (tenant_seed.ORGANIZATIONS) and the
# retained fixture edition the seed reads (ADR-009 D9.3; tenant_seed.make_bundles).
SEED_EDITION = "impl-2026-10-28.1"


# A refusal whose message is a fixed reason code, never a value (shared with provider_management).
Refused = provider.Refused


class RefusedWith(Refused):
    """A refusal whose printed line also carries identifiers the operator acts on (never a name,
    an address or a note): {"refused": reason, **extra}."""

    def __init__(self, reason, **extra):
        super().__init__(reason)
        self.extra = extra


def require(condition, reason="refused"):
    if not condition:
        raise Refused(reason)


# --- secrets, digests and canonical event bytes ------------------------------

def _b32(raw):
    return base64.b32encode(raw).decode("ascii").rstrip("=")


def _unb32(text, size):
    """Canonical unpadded RFC 4648 base32 only (trailing bits zero)."""
    if not re.fullmatch(r"[A-Z2-7]*", text) or len(text) != -(-size * 8 // 5):
        return None
    raw = base64.b32decode(text + "=" * (-len(text) % 8))
    return raw if len(raw) == size and _b32(raw) == text else None


def encode_code(raw):
    text = _b32(raw)
    return "-".join(text[i:i + 4] for i in range(0, len(text), 4))


def normalize_code(text):
    if not isinstance(text, str) or len(text) > 256:
        return None
    compact = "".join(c for c in text if c != "-" and c not in " \t\r\n\f\v").upper()
    return _unb32(compact, 32) if compact.isascii() else None


def code_digest(raw):
    return "sha256:" + hashlib.sha256(CODE_DOMAIN + b"\x00" + raw).hexdigest()


def encode_handle(raw):
    return _b32(raw).lower()


def normalize_handle(text):
    if not isinstance(text, str) or not re.fullmatch(r"[a-z2-7]{26}", text):
        return None
    return _unb32(text.upper(), 16)


def handle_digest(raw):
    return "sha256:" + hashlib.sha256(HANDLE_DOMAIN + b"\x00" + raw).hexdigest()


def email_digest(email):
    return "sha256:" + hashlib.sha256(EMAIL_DOMAIN + b"\x00" + email.strip().lower().encode("utf-8")).hexdigest()


def canonical(value):
    """forma-json-v1 bytes of a flat event object: ASCII-ordered keys, explicit nulls."""
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode("utf-8")


def genesis(organization, writer_role):
    """D7.8 genesis head; the genesis head holds chain_sequence 1, so a chain's first event is 2."""
    return "sha256:" + hashlib.sha256(b"forma:audit-genesis:v1\x00" + organization.encode() + b"\x00" + writer_role.encode()).hexdigest()


def event_hash(previous, body):
    return "sha256:" + hashlib.sha256(b"forma:audit-event:v1\x00" + previous.encode() + canonical(body)).hexdigest()


def command_digest(domain, fields):
    """sha256 of a canonical command or provider transition. The event stores this, not the fields."""
    return "sha256:" + hashlib.sha256(domain + canonical(fields)).hexdigest()


def timestamp(value):
    return value.astimezone(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


# --- arguments ----------------------------------------------------------------

def identifier(value):
    require(isinstance(value, str) and UUID.fullmatch(value) is not None, "malformed_identifier")
    return value


def parse_grant(text):
    """Closed (permission, app_id, work_id, source_id) template; never admin_policy or review_publish."""
    parts = text.split(":") if isinstance(text, str) else []
    require(len(parts) >= 2, "malformed_grant")
    permission, ids = parts[0], [identifier(p) for p in parts[1:]]
    if permission in APP_PERMISSIONS and len(ids) == 1:
        return (permission, ids[0], None, None)
    if permission in WORK_PERMISSIONS and len(ids) == 2:
        return (permission, ids[0], ids[1], None)
    if permission == "source_read" and len(ids) == 1:
        return (permission, None, None, ids[0])
    raise Refused("grant_refused")


class Parser(argparse.ArgumentParser):
    """Usage errors raise a fixed refusal; argparse would echo the offending value."""
    def error(self, message):
        raise Refused("usage")


def parser():
    p = Parser(description="APP-073 operator admission channel (closed subcommands).")
    sub = p.add_subparsers(dest="command", required=True)
    sub.add_parser("defaults")
    for name in ("backfill", "list", "verify", "reconcile"):
        q = sub.add_parser(name)
        q.add_argument("--organization", required=True)
        if name == "reconcile":
            q.add_argument("--capability-secret-id")
    q = sub.add_parser("provision")
    for arg in ("--organization", "--display-name", "--issuer", "--provider-tenant"):
        q.add_argument(arg, required=True)
    # APP-078 B1: an existing organization's binding to its real provider tenant. B1 review m5: in the
    # managed task the pair comes from the injected AuthConfiguration secret (`--from-auth-configuration`,
    # the secret's ARN from GENUI_AUTH_CONFIGURATION_SECRET_ID or `--auth-configuration-secret-id`), so no
    # identifier is on argv and the registry and the database agree by construction.
    q = sub.add_parser("bind-provider-tenant")
    q.add_argument("--organization", required=True)
    for arg in ("--issuer", "--provider-tenant", "--auth-configuration-secret-id"):
        q.add_argument(arg)
    q.add_argument("--from-auth-configuration", action="store_true")
    q = sub.add_parser("issue")
    q.add_argument("--organization", required=True)
    q.add_argument("--issued-by", required=True)
    q.add_argument("--kind", default="trial")
    q.add_argument("--max-redemptions", type=int, default=DEFAULTS["max_redemptions_default"])
    q.add_argument("--expires-days", type=int, default=DEFAULTS["code_expiry_days_default"])
    q.add_argument("--grant", action="append", default=[])
    q.add_argument("--authoring-only", action="store_true",
                   help="Explicitly admit an entitled member with no grants to existing resources; first compose creates their owned shell")
    # APP-078 managed channel: the operator mints the code on its own machine
    # (mint_access_code) and the task receives only its digest, so no secret
    # reaches a task override, CloudTrail or the awslogs group.
    q.add_argument("--code-digest")
    # ADR-003 amendment 2026-10-30: the capability secret's ARN (an identifier, never a value);
    # default GENUI_PROVIDER_CAPABILITY_SECRET_ID.
    for arg in ("--provider-email", "--provider-role", "--provider-issuer", "--provider-tenant", "--capability-secret-id"):
        q.add_argument(arg)
    # ADR-003 amendment 2026-10-30 (managed invitations): the invitation's address, role,
    # issuer and tenant come from the injected input secret's entry for this digest, so none
    # of them appears in argv, the override, CloudTrail or the log.
    q.add_argument("--provider-input-from-secret", action="store_true")
    # The real-user trial (W3): the operator's label for the code, kept in access_codes.note (0023).
    q.add_argument("--note")
    # ADR-021 (0025): the role the code admits with, member (default) or viewer.
    q.add_argument("--role", default="member")
    for name in ("revoke", "extend"):
        q = sub.add_parser(name)
        q.add_argument("--organization", required=True)
        q.add_argument("--code-id", required=True)
        if name == "extend":
            q.add_argument("--expires-days", type=int, required=True)
        else:
            q.add_argument("--capability-secret-id")
    for name in ("revoke-entitlement", "revoke-membership"):
        q = sub.add_parser(name)
        q.add_argument("--organization", required=True)
        q.add_argument("--principal", required=True)
    # ADR-021 (0025): an active member's organization role, audited on the operator chain.
    q = sub.add_parser("set-role")
    for arg in ("--organization", "--principal", "--role"):
        q.add_argument(arg, required=True)
    # Membership lifecycle (0026; APP-229): one member's, or every active member's, entitlement
    # moved later (never earlier) to --until; one entitlement.extended event per changed member.
    q = sub.add_parser("extend-entitlement")
    q.add_argument("--organization", required=True)
    # Exactly one of the two: a date, or (0027; APP-239) the organization's plan length from the
    # database's now(): its `membership_days` allowance, else 30.
    q.add_argument("--until")
    q.add_argument("--plan-length", action="store_true")
    q.add_argument("--principal")
    q.add_argument("--all-active", action="store_true")
    # Plans and allowances (0027; APP-222 part B): one organization's value for one allowance key,
    # audited (`allowance.set`); --default removes the organization's row. list-allowances is read-only.
    q = sub.add_parser("set-allowance")
    for arg in ("--organization", "--key"):
        q.add_argument(arg, required=True)
    q.add_argument("--value")
    q.add_argument("--default", action="store_true")
    sub.add_parser("list-allowances").add_argument("--organization", required=True)
    # Membership lifecycle (0026; APP-230): deletion on request, for one already revoked member;
    # the principal id typed a second time, as the purge's --confirm.
    q = sub.add_parser("erase-member")
    for arg in ("--organization", "--principal", "--confirm"):
        q.add_argument(arg, required=True)
    # ADR-007 amendment 2026-10-29 (APP-010 review M2, m7): app shells, their
    # grants and creator-authority revocation are operator actions in Phase 1.
    for name in ("grant-permission", "revoke-permission"):
        q = sub.add_parser(name)
        for arg in ("--organization", "--principal", "--permission"):
            q.add_argument(arg, required=True)
        for arg in ("--app", "--work", "--source"):
            q.add_argument(arg)
    q = sub.add_parser("create-app")
    for arg in ("--organization", "--app", "--space", "--owner"):
        q.add_argument(arg, required=True)
    q = sub.add_parser("revoke-creator-authority")
    for arg in ("--organization", "--app", "--work"):
        q.add_argument(arg, required=True)
    # ADR-006 sign-in handles (D7.19 operator channel; APP-009).
    for name in ("issue-handle", "rotate-handle", "retire-handle"):
        q = sub.add_parser(name)
        q.add_argument("--organization", required=True)
        q.add_argument("--handle", required=(name == "retire-handle"))
    q = sub.add_parser("register-source-revision")
    q.add_argument("--organization", required=True)
    # Exactly one: a local record file, or (the APP-078 managed channel, where
    # an override carries only the command) the same non-secret record inline.
    q.add_argument("--record")
    q.add_argument("--record-json")
    q = sub.add_parser("create-bound-work")
    for arg in ("--organization", "--app", "--from-work", "--work", "--creator", "--input", "--source", "--revision"):
        q.add_argument(arg, required=True)
    # APP-076 G3: the Spend Review fixture bundle seeded into a fixture organization (Northstar).
    sub.add_parser("seed-spend-review").add_argument("--organization", required=True)
    # ADR-011 library (APP-094): every library app seeded into a fixture organization.
    sub.add_parser("seed-library").add_argument("--organization", required=True)
    # ADR-011 pitch (APP-093 debt 1, APP-096): a demo member's library access and owned authoring app.
    # APP-098 DS-41: this one command stands in for persona provisioning. It is an operator command, not behind
    # GENUI_DEMO_MODE. The proper fix and its owner are in that register entry.
    q = sub.add_parser("grant-library-access")
    for arg in ("--organization", "--principal"):
        q.add_argument(arg, required=True)
    q.add_argument("--record-write", action="store_true")
    for arg in ("--authoring-app", "--space"):
        q.add_argument(arg)
    # The real-user trial (W3, deletion): the object keys of one member's uploaded box files,
    # read-only, so the operator's own identity can delete every S3 version of them.
    q = sub.add_parser("list-box-files")
    for arg in ("--organization", "--principal"):
        q.add_argument(arg, required=True)
    # The real-user trial (W3, restore drill and purge): row counts of the organization's tables, read-only.
    sub.add_parser("stats").add_argument("--organization", required=True)
    # The end-of-trial purge the charter promises (ADR-008 amendment; W3): suspend first, then delete every
    # content row of the organization in one transaction, keeping the hash-chained audit rows.
    for name in ("suspend-organization", "purge-organization"):
        sub.add_parser(name).add_argument("--organization", required=True)
    return p


def validate(args):
    """Every argument is checked before any connection is opened."""
    if hasattr(args, "organization"):
        identifier(args.organization)
    for name in ("code_id", "principal", "app", "work", "source", "space", "owner", "from_work", "creator", "revision", "authoring_app"):
        if getattr(args, name, None) is not None:
            identifier(getattr(args, name))
    if getattr(args, "capability_secret_id", None) is not None:
        require(provider.SECRET_ARN.fullmatch(args.capability_secret_id) is not None, "capability_secret_refused")
    if args.command in ("grant-permission", "revoke-permission"):
        resource = GRANTABLE.get(args.permission)
        require(resource is not None, "permission_refused")
        given = tuple(getattr(args, name) is not None for name in ("app", "work", "source"))
        require(given == RESOURCE_SHAPE[resource], "resource_refused")
    if args.command == "provision":
        require(1 <= len(args.display_name) <= 200 and args.display_name.isprintable(), "malformed_display_name")
        require(1 <= len(args.issuer) <= 512 and args.issuer.isascii() and args.issuer.isprintable(), "malformed_issuer")
        require(1 <= len(args.provider_tenant) <= 256 and args.provider_tenant.isascii() and args.provider_tenant.isprintable(), "malformed_provider_tenant")
    if args.command == "bind-provider-tenant":
        given = (args.issuer is not None, args.provider_tenant is not None)
        if args.from_auth_configuration:
            require(given == (False, False), "binding_source_refused")
            if args.auth_configuration_secret_id is not None:
                require(provider.SECRET_ARN.fullmatch(args.auth_configuration_secret_id) is not None, "auth_configuration_secret_refused")
        else:
            require(given == (True, True) and args.auth_configuration_secret_id is None, "binding_source_refused")
            check_binding(args)
    if args.command == "issue":
        require(LABEL.fullmatch(args.issued_by) is not None, "malformed_issued_by")
        require(args.kind in ("trial", "member_invite"), "kind_refused")
        require(1 <= args.max_redemptions <= DEFAULTS["max_redemptions_max"], "max_redemptions_out_of_range")
        require(1 <= args.expires_days <= DEFAULTS["code_expiry_days_max"], "expiry_out_of_range")
        require(bool(args.grant) != args.authoring_only, "grant_required" if not args.authoring_only else "authoring_only_with_grants_refused")
        args.templates = sorted({parse_grant(g) for g in args.grant}, key=str)
        invitation = (args.provider_email, args.provider_role, args.provider_issuer, args.provider_tenant)
        if args.provider_input_from_secret:
            # The managed form: the digest names the entry; every invitation field comes from it.
            require(args.code_digest is not None, "invitation_input_requires_code_digest")
            require(all(v is None for v in invitation), "invitation_input_with_flags_refused")
        # ADR-003/APP-073: an invitation needs the intended email, an explicit
        # least-privilege provider role and the exact provider tenant; an
        # omitted role is refused, never defaulted.
        require(all(v is None for v in invitation) or all(v is not None for v in invitation), "invitation_incomplete")
        if args.code_digest is not None:
            require(DIGEST.fullmatch(args.code_digest) is not None, "malformed_code_digest")
            # A pre-minted code takes its provider invitation only from the injected input
            # secret (managed invitations): the address never travels in argv beside the digest.
            require(args.provider_email is None, "code_digest_with_invitation_refused")
        if args.provider_email is not None:
            check_invitation(args)
        if args.note is not None:
            require(isinstance(args.note, str) and 1 <= len(args.note.encode("utf-8")) <= NOTE_BYTES_MAX
                    and args.note.isprintable() and args.note == args.note.strip(), "malformed_note")
        require(args.role in CODE_ROLES, "role_refused")
    if args.command == "set-role":
        require(args.role in ROLES, "role_refused")
    if args.command == "extend-entitlement":
        require((args.principal is not None) != args.all_active, "target_refused")
        # A date or the plan's length, never both and never neither (0027; APP-239).
        require((args.until is not None) != args.plan_length, "until_refused")
        args.until_at = None
        if not args.plan_length:
            require(isinstance(args.until, str) and UNTIL.fullmatch(args.until) is not None, "malformed_until")
            try:
                args.until_at = datetime.datetime.strptime(args.until, "%Y-%m-%dT%H:%M:%SZ").replace(tzinfo=datetime.timezone.utc)
            except ValueError:
                raise Refused("malformed_until")
            now = datetime.datetime.now(datetime.timezone.utc)
            require(args.until_at > now, "until_in_past")
            require(args.until_at <= now + datetime.timedelta(days=EXTEND_MAX_DAYS), "until_too_far")
    if args.command == "set-allowance":
        # Both refusals come before any connection (design section 7).
        require(args.key in ALLOWANCE_KEYS, "key_refused")
        require((args.value is not None) != args.default, "value_refused")
        args.allowance = None
        if not args.default:
            low, high = ALLOWANCE_KEYS[args.key][:2]
            require(isinstance(args.value, str) and re.fullmatch(r"0|[1-9][0-9]{0,15}", args.value) is not None, "value_refused")
            args.allowance = int(args.value)
            require(low <= args.allowance <= high, "value_refused")
    if args.command == "erase-member":
        require(args.confirm == args.principal, "confirm_mismatch")
    if args.command == "extend":
        require(1 <= args.expires_days <= DEFAULTS["code_expiry_days_max"], "expiry_out_of_range")
    if args.command in ("issue-handle", "rotate-handle", "retire-handle"):
        args.raw_handle = None
        if args.handle is not None:
            args.raw_handle = normalize_handle(args.handle)
            require(args.raw_handle is not None, "malformed_handle")
    if args.command == "register-source-revision":
        require((args.record is None) != (args.record_json is None), "record_refused")
        if args.record is not None:
            args.revision_record = source_record(args.record, args.organization)
        else:
            raw = args.record_json.encode("utf-8", errors="strict") if args.record_json.isascii() else b""
            args.revision_record = source_record_bytes(raw, args.organization)
    if args.command == "create-bound-work":
        require(LOCAL_ID.fullmatch(args.input) is not None, "malformed_input")
        require(args.work != args.from_work, "work_exists")
    if args.command == "grant-library-access":
        require(args.space is None or args.authoring_app is not None, "space_without_authoring_app")
    return args


def check_binding(args):
    """The registry's own bounds (storage/registry.rs `label`): a binding the closed registry could not
    name is useless. The issuer is the token's `iss` claim, the value the service compares (not
    necessarily the provider's origin URL)."""
    require(_graphic(args.issuer, 256), "malformed_issuer")
    require(_graphic(args.provider_tenant, 128), "malformed_provider_tenant")


def bind_from_auth_configuration(args, environ):
    """B1 review m5: take this organization's one (issuer, provider tenant) pair from the environment's
    AuthConfiguration secret, validated whole with the supervisor's reader (which, since review m2,
    admits exactly one binding per routed organization), before any database connection."""
    secret_id = args.auth_configuration_secret_id if args.auth_configuration_secret_id is not None else environ.get(provider.ENV_AUTH_CONFIGURATION_SECRET)
    require(secret_id is not None, "auth_configuration_secret_missing")
    try:
        text = provider.ManagedSecret(secret_id).read_text()
    except provider.Refused as refusal:
        raise Refused("auth_configuration_secret_refused" if str(refusal) == "secret_id_refused" else "auth_configuration_unavailable") from None
    try:
        files = runtime.auth_configuration(text)
    except (runtime.Refused, ValueError, TypeError):
        raise Refused("auth_configuration_malformed") from None
    require(files is not None, "auth_configuration_unconfigured")
    bindings = [b for b in json.loads(files[runtime.IDENTITY_REGISTRY_FILE_NAME])["bindings"] if b["organization_id"] == args.organization]
    require(len(bindings) == 1, "organization_not_routed")
    args.issuer, args.provider_tenant = bindings[0]["issuer"], bindings[0]["provider_tenant_id"]
    check_binding(args)
    return args


def check_invitation(args):
    """The invitation fields of `issue`, whatever channel delivered them (argv or the input secret)."""
    email = args.provider_email.strip() if isinstance(args.provider_email, str) else ""
    require(3 <= len(email) <= 320 and email.count("@") == 1 and email.isascii() and email.isprintable(), "malformed_email")
    require(args.provider_role in PROVIDER_ROLES, "provider_role_refused")
    require(isinstance(args.provider_issuer, str) and isinstance(args.provider_tenant, str)
            and 1 <= len(args.provider_issuer) <= 512 and 1 <= len(args.provider_tenant) <= 256, "malformed_provider_tenant")


def _unique_object(pairs):
    keys = [key for key, _ in pairs]
    require(len(keys) == len(set(keys)), "invitation_input_malformed")
    return dict(pairs)


def invitation_input(text):
    """The injected OperatorInvitationInput secret, validated whole before any connection: `{}` gives
    [] (nothing to issue); otherwise the closed entries, each organization and digest named once.
    A refusal names a fixed reason and never a value (the address is in the value)."""
    require(isinstance(text, str) and len(text.encode("utf-8")) <= INVITATION_INPUT_BYTES_MAX, "invitation_input_malformed")
    try:
        value = json.loads(text, object_pairs_hook=_unique_object)
    except ValueError:
        raise Refused("invitation_input_malformed") from None
    require(isinstance(value, dict), "invitation_input_malformed")
    if not value:
        return []
    require(set(value) == {"format", "invitations"} and value["format"] == INVITATION_INPUT_FORMAT
            and isinstance(value["invitations"], list) and len(value["invitations"]) <= INVITATION_INPUT_ENTRIES_MAX,
            "invitation_input_malformed")
    entries, seen = [], set()
    for item in value["invitations"]:
        require(isinstance(item, dict) and set(item) == INVITATION_KEYS, "invitation_input_malformed")
        require(all(isinstance(item[key], str) for key in INVITATION_KEYS), "invitation_input_malformed")
        identifier(item["organization_id"])
        require(DIGEST.fullmatch(item["code_digest"]) is not None, "malformed_code_digest")
        probe = argparse.Namespace(provider_email=item["email"], provider_role=item["role"], provider_issuer=item["issuer"],
                                   provider_tenant=item["tenant"])
        check_invitation(probe)
        key = (item["organization_id"], item["code_digest"])
        require(key not in seen, "invitation_input_malformed")
        seen.add(key)
        entries.append(dict(item))
    return entries


def bind_invitation_input(args, environ):
    """`issue --provider-input-from-secret`: take this digest's one entry from the injected secret and
    bind its fields as if given, so `issue` runs its existing invitation path unchanged."""
    text = environ.get(INVITATION_INPUT_ENV)
    require(text is not None, "invitation_input_missing")
    matches = [e for e in invitation_input(text) if e["organization_id"] == args.organization and e["code_digest"] == args.code_digest]
    require(len(matches) == 1, "invitation_input_missing")
    entry = matches[0]
    args.provider_email, args.provider_role = entry["email"], entry["role"]
    args.provider_issuer, args.provider_tenant = entry["issuer"], entry["tenant"]
    check_invitation(args)
    return args


def _graphic(value, bound):
    """1..bound printable ASCII bytes with no space (the service's `label`/`bounded`)."""
    return isinstance(value, str) and 1 <= len(value) <= bound and all(0x21 <= ord(ch) <= 0x7E for ch in value)


LOCAL_ID = re.compile(r"[a-z][a-z0-9_]{0,63}")
DIGEST = re.compile(r"sha256:[0-9a-f]{64}")
RECORD_KEYS = {"organization_id", "source_id", "revision_id", "content_digest", "normalized_digest", "object_digest",
               "row_count", "contract_digest"}


def revision_id(organization, content_digest):
    """`upload-sources`' revision identity: uuid5(organization, content digest) re-stamped as version 4.

    The contract and every validator accept only version 4 or 7 UUIDs.
    """
    return str(uuid.UUID(bytes=uuid.uuid5(uuid.UUID(organization), content_digest).bytes, version=4))


def source_record(path, organization):
    """`upload-sources`' one printed record, closed and checked before any connection.

    `normalized_digest` is the SHA-256 of the uploaded `part.parquet` bytes
    (ADR-009 D9.3 M6), which the query cache verifies (D7.10); the record's
    `object_digest` names the same object and must agree, and `revision_id`
    must be the content-derived identity (`revision_id`).
    """
    try:
        with open(path, "rb") as stream:
            raw = stream.read(4097)
    except OSError:
        raise Refused("record_refused") from None
    return source_record_bytes(raw, organization)


def _closed_pairs(pairs):
    keys = [key for key, _ in pairs]
    require(len(keys) == len(set(keys)), "record_refused")
    return dict(pairs)


def source_record_bytes(raw, organization):
    """The same closed checks for a record given inline (``--record-json``)."""
    try:
        require(0 < len(raw) <= 4096, "record_refused")
        record = json.loads(raw, object_pairs_hook=_closed_pairs)
    except ValueError:
        raise Refused("record_refused") from None
    require(isinstance(record, dict) and set(record) == RECORD_KEYS, "record_refused")
    for key in ("organization_id", "source_id", "revision_id"):
        identifier(record[key])
    for key in ("content_digest", "normalized_digest", "object_digest", "contract_digest"):
        require(isinstance(record[key], str) and DIGEST.fullmatch(record[key]) is not None, "record_refused")
    require(record["organization_id"] == organization, "record_organization_refused")
    require(record["object_digest"] == record["normalized_digest"], "record_digest_refused")
    require(record["revision_id"] == revision_id(organization, record["content_digest"]), "record_revision_refused")
    require(type(record["row_count"]) is int and 0 <= record["row_count"] <= 9007199254740991, "record_refused")
    return record


# --- operator transaction -----------------------------------------------------

PGHOST_NAME = re.compile(r"[A-Za-z0-9](?:[A-Za-z0-9.-]{0,251}[A-Za-z0-9])?")


def connect():
    import psycopg
    # Always verify-full TLS: a Unix-socket host never uses TLS, and libpq would
    # prefer GSSAPI encryption over TLS when Kerberos credentials exist.
    # One DNS name or IPv4 address only, as app/operator/operator.py requires: libpq also
    # reads '@' as an abstract socket and ',' as a host list (APP-084 review).
    host = os.environ["PGHOST"]
    require(host and not host.startswith(("/", "@")), "socket_host_refused")
    require(PGHOST_NAME.fullmatch(host) is not None, "host_refused")
    return psycopg.connect(host=os.environ["PGHOST"], port=int(os.environ.get("PGPORT", "5432")),
                           dbname=os.environ.get("PGDATABASE", "genui"), user=os.environ["PGUSER"],
                           password=os.environ.get("PGPASSWORD"), sslmode="verify-full", gssencmode="disable",
                           sslrootcert=os.environ["PGSSLROOTCERT"], connect_timeout=5,
                           options="-c search_path=pg_catalog,pg_temp -c statement_timeout=5000 -c lock_timeout=3000")


def begin(c, organization):
    """Identity and catalog proof, then genui_owner under explicit organization scope."""
    require(not c.autocommit, "transaction_required")
    require(c.execute("SHOW session_replication_role").fetchone() == ("origin",), "replication_role_refused")
    c.execute("SET LOCAL search_path=pg_catalog, pg_temp")
    require(c.execute("SELECT session_user::text,current_user::text,current_database()").fetchone()
            == ("genui_migration", "genui_migration", "genui"), "operator_identity_refused")
    runtime.verify_schema_catalog(c, runtime.migration_directory())
    c.execute("SET LOCAL ROLE genui_owner")
    c.execute("SELECT set_config('genui.organization_id',%s,true),set_config('genui.principal_id','',true),"
              "set_config('genui.membership_epoch','',true)", (organization,))


def schema_version(c):
    """The database's version row, after begin() has proved the catalog is exactly that version's."""
    return c.execute("SELECT version FROM genui_meta.schema_version WHERE singleton").fetchone()[0]


def lock_organization(c, organization, active=False, lock=True):
    row = c.execute("SELECT status FROM genui.organizations WHERE organization_id=%s" + (" FOR SHARE" if lock else ""),
                    (organization,)).fetchone()
    require(row is not None, "organization_unknown")
    require(not active or row[0] == "active", "organization_inactive")


def append(c, organization, kind, code_id=None, actor=None, app=None, work=None, outcome=None):
    """D7.8 append on the operator chain: the head row lock serializes appenders."""
    require(kind in OPERATOR_KINDS, "kind_refused")
    head = c.execute("SELECT chain_sequence,head_hash FROM genui.audit_heads WHERE organization_id=%s AND writer_role='operator' FOR UPDATE",
                     (organization,)).fetchone()
    require(head is not None, "audit_chain_not_provisioned")
    sequence, previous = head[0] + 1, head[1]
    occurred = c.execute("SELECT date_trunc('second',now())").fetchone()[0]
    body = {"actor_principal_id": actor, "app_id": app, "chain_sequence": sequence, "code_id": code_id,
            "event_id": str(uuid.uuid4()), "kind": kind, "occurred_at": timestamp(occurred),
            "organization_id": organization, "outcome_digest": outcome, "previous_hash": previous,
            "record_id": None, "work_id": work, "writer_role": "operator"}
    digest = event_hash(previous, body)
    c.execute("""INSERT INTO genui.audit_events(organization_id,event_id,writer_role,chain_sequence,kind,actor_principal_id,app_id,
                 work_id,record_id,code_id,outcome_digest,occurred_at,previous_hash,hash)
                 VALUES (%s,%s,'operator',%s,%s,%s,%s,%s,NULL,%s,%s,%s,%s,%s)""",
              (organization, body["event_id"], sequence, kind, actor, app, work, code_id, outcome, occurred, previous, digest))
    c.execute("UPDATE genui.audit_heads SET chain_sequence=%s,head_hash=%s WHERE organization_id=%s AND writer_role='operator'",
              (sequence, digest, organization))
    return body["event_id"]


def note_invitation(c, org, kind, code_id, operation, state_before, state, remote_id, detail):
    """One operator event for a committed provider-invitation state change."""
    if state == state_before:
        return None
    return append(c, org, kind, code_id=code_id, outcome=command_digest(
        b"forma:provider-invitation-outcome:v1\x00",
        {"detail": detail, "operation": operation, "remote_invitation_id": remote_id,
         "state": state, "state_before": state_before}))


def claim_provider_tenants(c, org):
    """Own every active binding in the cross-organization index.

    Migration 0021 indexed every active binding, so a missing row here is a
    binding made since without a claim; it is claimed now. A row owned by
    another organization refuses. ON CONFLICT does not abort the transaction."""
    rows = c.execute("""SELECT issuer, provider_tenant_id FROM genui.provider_tenant_bindings
          WHERE organization_id=%s AND active ORDER BY issuer, provider_tenant_id""", (org,)).fetchall()
    for issuer, tenant in rows:
        c.execute("""INSERT INTO genui_private.provider_tenant_index(issuer, provider_tenant_id, organization_id)
              VALUES (%s,%s,%s) ON CONFLICT (issuer, provider_tenant_id) DO NOTHING""", (issuer, tenant, org))
        owner = c.execute("""SELECT organization_id::text FROM genui_private.provider_tenant_index
              WHERE issuer=%s AND provider_tenant_id=%s""", (issuer, tenant)).fetchone()
        require(owner is not None and owner[0] == org, "provider_tenant_bound_elsewhere")


def organization_sequence_row(c, organization):
    """D7.7 (migration 0007, APP-013): the organization's one commit-sequence row.

    Provisioning creates it at 1 in the organization's own transaction; the
    backfill for an existing organization inserts it under scope at
    1 + max(internal_record_revisions.commit_sequence) (1 when there is none)
    and reports an existing row unchanged. The row is written by this channel
    only (D7.19); a command that finds none writes nothing (Error::Configuration).
    """
    found = c.execute("SELECT next_commit_sequence FROM genui.organization_sequences WHERE organization_id=%s", (organization,)).fetchone()
    if found is not None:
        return {"organization_sequences": "existing", "next_commit_sequence": found[0]}
    following = c.execute("SELECT coalesce(max(commit_sequence),0)+1 FROM genui.internal_record_revisions WHERE organization_id=%s",
                          (organization,)).fetchone()[0]
    c.execute("INSERT INTO genui.organization_sequences(organization_id,next_commit_sequence) VALUES (%s,%s)", (organization, following))
    return {"organization_sequences": "created", "next_commit_sequence": following}


# --- commands -----------------------------------------------------------------

def provision(c, args):
    org = args.organization
    begin(c, org)
    require(c.execute("SELECT count(*) FROM genui.organizations WHERE organization_id=%s", (org,)).fetchone() == (0,), "organization_exists")
    c.execute("INSERT INTO genui.organizations(organization_id,display_name,status) VALUES (%s,%s,'active')", (org, args.display_name))
    c.execute("INSERT INTO genui.provider_tenant_bindings(organization_id,issuer,provider_tenant_id,active) VALUES (%s,%s,%s,true)",
              (org, args.issuer, args.provider_tenant))
    claim_provider_tenants(c, org)
    # A real first member has no seeded app or grants. The first explicit
    # compose still needs an organization space and an owner-publish policy;
    # these empty defaults are operator-owned, in the same provision commit.
    # Existing organizations refuse above, so their settings are never replaced.
    c.execute("INSERT INTO genui.spaces(organization_id,space_id,display_name) VALUES (%s,%s,'Workspace')",
              (org, str(uuid.uuid4())))
    c.execute("INSERT INTO genui.publication_policies(organization_id,policy_id,policy_version,kind) VALUES (%s,%s,1,'owner_publish')",
              (org, str(uuid.uuid4())))
    for chain in CHAINS:
        c.execute("INSERT INTO genui.audit_heads(organization_id,writer_role,chain_sequence,head_hash) VALUES (%s,%s,1,%s)",
                  (org, chain, genesis(org, chain)))
    sequence = organization_sequence_row(c, org)
    raw = secrets.token_bytes(DEFAULTS["handle_bytes"])
    c.execute("INSERT INTO genui_private.handle_index(handle_digest,organization_id,retired_at) VALUES (%s,%s,NULL)", (handle_digest(raw), org))
    lock_organization(c, org, active=True)
    append(c, org, "organization.provisioned")
    c.commit()
    # The handle is non-secret routing (ADR-006); it is still shown only here.
    return {"organization_id": org, "handle": encode_handle(raw), "audit_heads": list(CHAINS), "sequence": sequence}


def bind_provider_tenant(c, args):
    """APP-078 B1: bind an existing organization to its real provider tenant for `issuer`, so the
    callback's registry/database agreement (ADR-006) can hold for the hosted sign-in. Idempotent:
    an identical active row is reported `existing`; an inactive one refuses (reactivation is a
    separate decision). A created binding writes one `provider_tenant.bound` event."""
    org = args.organization
    begin(c, org)
    lock_organization(c, org, active=True)
    row = lock_binding(c, org, args.issuer, args.provider_tenant)
    if row is None:
        require(not bound_elsewhere(c, org, args.issuer, args.provider_tenant), "provider_tenant_bound_elsewhere")
        c.execute("INSERT INTO genui.provider_tenant_bindings(organization_id,issuer,provider_tenant_id,active) VALUES (%s,%s,%s,true)",
                  (org, args.issuer, args.provider_tenant))
        claim_provider_tenants(c, org)
        state = "created"
    else:
        require(row == (True,), "provider_binding_inactive")
        state = "existing"
    event = None
    if state == "created":
        event = append(c, org, "provider_tenant.bound", outcome=command_digest(
            b"forma:provider-tenant-binding:v1\x00",
            {"issuer": args.issuer, "provider_tenant_id": args.provider_tenant}))
    active = c.execute("SELECT count(*) FROM genui.provider_tenant_bindings WHERE organization_id=%s AND active", (org,)).fetchone()[0]
    c.commit()
    return {"organization_id": org, "binding": state, "active_bindings": active, "audit_event": event,
            "source": "auth_configuration" if args.from_auth_configuration else "arguments"}


def bound_elsewhere(c, org, issuer, tenant):
    """B1 review m6, closed by APP-084: the private index names the one organization for this tenant."""
    owner = c.execute("""SELECT organization_id::text FROM genui_private.provider_tenant_index
          WHERE issuer=%s AND provider_tenant_id=%s""", (issuer, tenant)).fetchone()
    return owner is not None and owner[0] != org


def backfill(c, args):
    org = args.organization
    begin(c, org)
    lock_organization(c, org)
    created, existing = [], []
    for chain in CHAINS:
        if c.execute("SELECT 1 FROM genui.audit_heads WHERE organization_id=%s AND writer_role=%s", (org, chain)).fetchone():
            existing.append(chain)
        else:
            c.execute("INSERT INTO genui.audit_heads(organization_id,writer_role,chain_sequence,head_hash) VALUES (%s,%s,1,%s)",
                      (org, chain, genesis(org, chain)))
            created.append(chain)
    sequence = organization_sequence_row(c, org)
    # D7.8's operator kinds are closed and name no backfill event; the genesis
    # heads themselves are the record (verify recomputes them), and so is the
    # sequence row (D7.7).
    c.commit()
    return {"organization_id": org, "created": created, "existing": existing, "sequence": sequence}


def note_column_present(c):
    """True once migration 0023's access_codes.note exists (the catalog proof in begin() already
    bound the whole schema; this only chooses the statement). Read from pg_catalog, never from
    the untrusted information_schema views."""
    return c.execute("""SELECT 1 FROM pg_catalog.pg_attribute a JOIN pg_catalog.pg_class t ON t.oid=a.attrelid
                        JOIN pg_catalog.pg_namespace n ON n.oid=t.relnamespace
                        WHERE n.nspname='genui' AND t.relname='access_codes' AND a.attname='note' AND NOT a.attisdropped""").fetchone() is not None


def role_column_present(c):
    """True once migration 0025's memberships.role exists (the catalog proof in begin() already
    bound the whole schema; this only chooses the statement). Read from pg_catalog."""
    return c.execute("""SELECT 1 FROM pg_catalog.pg_attribute a JOIN pg_catalog.pg_class t ON t.oid=a.attrelid
                        JOIN pg_catalog.pg_namespace n ON n.oid=t.relnamespace
                        WHERE n.nspname='genui' AND t.relname='memberships' AND a.attname='role' AND NOT a.attisdropped""").fetchone() is not None


def access_code_insert(with_note, with_role=False):
    """The one INSERT of a new code, with or without the 0023 note and 0025 role columns; parameters follow issue()."""
    columns = ("organization_id,code_id,code_digest,kind,status,destination_organization_id,max_redemptions,"
               "redeemed_count,issued_at,expires_at,trial_days,issued_by,revoked_at")
    values = "%s,%s,%s,%s,'active',%s,%s,0,now(),now()+make_interval(days=>%s),%s,%s,NULL"
    if with_note:
        columns += ",note"
        values += ",%s"
    if with_role:
        columns += ",role"
        values += ",%s"
    return "INSERT INTO genui.access_codes(" + columns + ") VALUES (" + values + ")"


def issue(c, args):
    org = args.organization
    invited = args.provider_email is not None
    client = None
    note = getattr(args, "note", None)
    begin(c, org)
    # Before any lock or write: a note needs 0023's column, or the command refuses whole.
    with_note = note is not None and note_column_present(c)
    require(note is None or with_note, "note_unsupported")
    # Likewise a role other than the default needs 0025's column (ADR-021).
    with_role = role_column_present(c)
    require(args.role == "member" or with_role, "role_unsupported")
    if invited:
        # After the operator identity proof and before any lock or write: the
        # management key's tenant must be the code's bound, invite-only provider
        # tenant (GET /manage/config, read-only), so a wrong key never creates an
        # invitation in another tenant.
        client = provider.Client(args.provider_config)
        client.require_tenant(args.provider_tenant)
    lock_organization(c, org, active=True)
    claim_provider_tenants(c, org)
    if invited:
        # The binding row lock serializes invitation-bearing issuance per provider tenant,
        # and against a running reconcile (whose guard holds it, review M1(b)).
        require(lock_binding(c, org, args.provider_issuer, args.provider_tenant) == (True,), "provider_binding_refused")
        # fAuth's create revokes every earlier pending invitation for the same
        # address (management.rs:1722-1733): a second one would silently disable a
        # live code's invitation, so it waits until that code no longer admits.
        require(c.execute("""SELECT count(*) FROM genui.provider_invitations p JOIN genui.access_codes a
              ON a.organization_id=p.organization_id AND a.code_id=p.code_id
              WHERE p.organization_id=%s AND p.issuer=%s AND p.provider_tenant_id=%s AND p.intended_email_digest=%s
              AND p.operation='create' AND p.state<>'failed' AND a.status='active' AND a.expires_at>now()
              AND NOT EXISTS (SELECT 1 FROM genui.provider_invitations r WHERE r.organization_id=p.organization_id
                              AND r.code_id=p.code_id AND r.operation='revoke')""",
                          (org, args.provider_issuer, args.provider_tenant, email_digest(args.provider_email))).fetchone() == (0,),
                "provider_invitation_exists")
    # Pre-minted (APP-078 managed channel): only the digest is known here and
    # the secret is never printed; otherwise draw it now and print it once.
    raw = None if args.code_digest is not None else secrets.token_bytes(DEFAULTS["code_secret_bytes"])
    digest = args.code_digest if raw is None else code_digest(raw)
    code_id = str(uuid.uuid4())
    c.execute("INSERT INTO genui_private.code_index(code_digest,organization_id) VALUES (%s,%s)", (digest, org))
    c.execute(access_code_insert(with_note, with_role),
              (org, code_id, digest, args.kind, org, args.max_redemptions, args.expires_days,
               DEFAULTS["trial_entitlement_days"], "genui_migration:" + args.issued_by)
              + ((note,) if with_note else ()) + ((args.role,) if with_role else ()))
    for permission, app, work, source in args.templates:
        c.execute("""INSERT INTO genui.code_grant_templates(organization_id,code_id,permission,app_id,work_id,source_id)
                     VALUES (%s,%s,%s,%s,%s,%s)""", (org, code_id, permission, app, work, source))
    invitation_id = str(uuid.uuid4())
    if invited:
        # The durable record of the intended create precedes any remote call.
        c.execute("""INSERT INTO genui.provider_invitations(organization_id,invitation_id,issuer,provider_tenant_id,remote_invitation_id,
                     intended_email_digest,provider_role,delivery_mode,operation,state,code_id,created_at,updated_at)
                     VALUES (%s,%s,%s,%s,NULL,%s,%s,'server_only','create','pending',%s,now(),now())""",
                  (org, invitation_id, args.provider_issuer, args.provider_tenant, email_digest(args.provider_email),
                   args.provider_role, code_id))
    append(c, org, "code.issued", code_id=code_id)
    expires = c.execute("SELECT expires_at FROM genui.access_codes WHERE organization_id=%s AND code_id=%s", (org, code_id)).fetchone()[0]
    c.commit()
    # Only after the commit succeeded: the one and only appearance of the secret
    # (printed by main once the provider phase below has finished).
    result = {"code_id": code_id, "kind": args.kind, "max_redemptions": args.max_redemptions, "expires_at": timestamp(expires)}
    if with_note:
        result["note"] = note
    if with_role:
        result["role"] = args.role
    if raw is None:
        result["code_digest"] = digest
    else:
        result["code"] = encode_code(raw)
    if invited:
        # Review m5: the code committed above is printed whatever happens in the provider phase,
        # including an interrupt; an unrecorded outcome is left to reconcile.
        try:
            result["provider_invitation"] = create_remote(c, org, invitation_id, code_id, args.provider_email, args.provider_role, client)
        except (Exception, KeyboardInterrupt):
            _rollback(c)
            result["provider_invitation"] = operation_result(invitation_id, "create", None, None, "provider_phase_incomplete",
                                                             capability_stored=None)
    return result


def lock_binding(c, org, issuer, tenant):
    import psycopg
    try:
        return c.execute("""SELECT active FROM genui.provider_tenant_bindings WHERE organization_id=%s AND issuer=%s
              AND provider_tenant_id=%s FOR UPDATE""", (org, issuer, tenant)).fetchone()
    except psycopg.errors.LockNotAvailable:
        raise Refused("provider_tenant_busy") from None


def list_codes(c, args):
    org = args.organization
    begin(c, org)
    # The 0023 note, when the column exists; NULL before it, so the listing's shape never changes.
    note = "a.note" if note_column_present(c) else "NULL::text"
    rows = c.execute("""SELECT a.code_id::text,a.kind,CASE WHEN a.status='active' AND a.expires_at<=now() THEN 'expired' ELSE a.status END,
          a.max_redemptions,a.redeemed_count,
          (SELECT count(*) FROM genui.code_reservations r WHERE r.organization_id=a.organization_id AND r.code_id=a.code_id
            AND r.kind='pending' AND r.state='live' AND r.expires_at>now()),
          (SELECT count(*) FROM genui.code_reservations r WHERE r.organization_id=a.organization_id AND r.code_id=a.code_id
            AND r.kind='presignup' AND r.state='live' AND r.expires_at>now()),
          a.issued_at,a.expires_at,a.revoked_at,
          -- Review m3(b), ADR-006:43: this listing is the reconciliation record for
          -- pending admissions that lapsed with no later sign-in (still 'live'
          -- in storage, never counted) and for those already denied.
          (SELECT count(*) FROM genui.code_reservations r WHERE r.organization_id=a.organization_id AND r.code_id=a.code_id
            AND r.kind='pending' AND r.state='live' AND r.expires_at<=now()),
          (SELECT count(*) FROM genui.code_reservations r WHERE r.organization_id=a.organization_id AND r.code_id=a.code_id
            AND r.kind='pending' AND r.state='denied_for_reconciliation'),""" + note + """
        FROM genui.access_codes a WHERE a.organization_id=%s ORDER BY a.issued_at DESC,a.code_id LIMIT %s""",
                     (org, DEFAULTS["list_rows_max"] + 1)).fetchall()
    invitations = {}
    for invitation, code, operation, state, remote in c.execute("""SELECT invitation_id::text,code_id::text,operation,state,remote_invitation_id
          FROM genui.provider_invitations WHERE organization_id=%s ORDER BY created_at,operation,invitation_id""", (org,)).fetchall():
        invitations.setdefault(code, []).append({"invitation_id": invitation, "operation": operation, "state": state,
                                                 "remote_invitation_id": remote})
    # APP-076 G5: who redeemed each code, by identifier, so `revoke-entitlement` and
    # `revoke-membership` can name the redeemer; with the member's and entitlement's
    # current status (never a provider subject, address or token). APP-078 review M5: LEFT
    # JOINs, so a redemption is never hidden; an absent row shows as a null status.
    # ADR-021 (0025): the member's organization role, NULL before the column exists.
    role = "m.role" if role_column_present(c) else "NULL::text"
    redemptions = {}
    for code, redemption, principal, entitlement, committed, member_status, entitlement_status, member_role in c.execute("""SELECT d.code_id::text,
          d.redemption_id::text,d.principal_id::text,d.entitlement_id::text,d.committed_at,m.status,e.status,""" + role + """
          FROM genui.code_redemptions d LEFT JOIN genui.memberships m ON m.organization_id=d.organization_id AND m.principal_id=d.principal_id
          LEFT JOIN genui.entitlements e ON e.organization_id=d.organization_id AND e.principal_id=d.principal_id AND e.entitlement_id=d.entitlement_id
          WHERE d.organization_id=%s ORDER BY d.committed_at,d.redemption_id""", (org,)).fetchall():
        redemptions.setdefault(code, []).append({"redemption_id": redemption, "principal_id": principal, "entitlement_id": entitlement,
                                                 "redeemed_at": timestamp(committed), "membership_status": member_status,
                                                 "membership_role": member_role, "entitlement_status": entitlement_status})
    c.commit()
    codes = [{"code_id": r[0], "kind": r[1], "status": r[2], "max_redemptions": r[3], "redeemed_count": r[4],
              "live_pending_admissions": r[5], "lapsed_pending_admissions": r[10], "denied_for_reconciliation": r[11],
              "live_reservations": r[6], "issued_at": timestamp(r[7]),
              "expires_at": timestamp(r[8]), "revoked_at": timestamp(r[9]) if r[9] else None,
              "provider_invitations": invitations.get(r[0], []), "redemptions": redemptions.get(r[0], []), "note": r[12]}
             for r in rows[:DEFAULTS["list_rows_max"]]]
    return {"organization_id": org, "codes": codes, "truncated": len(rows) > DEFAULTS["list_rows_max"]}


def list_box_files(c, args):
    """The object keys of every box file one member uploaded (read-only; identifiers, sizes and
    digests only). The operator's own identity then deletes every S3 version of each key; the
    rows stay until the end-of-trial purge, so a listing after the deletion still names them."""
    org, principal = args.organization, args.principal
    begin(c, org)
    lock_organization(c, org, lock=False)
    require(c.execute("SELECT 1 FROM genui.memberships WHERE organization_id=%s AND principal_id=%s", (org, principal)).fetchone() is not None,
            "member_unknown")
    rows = c.execute("""SELECT f.box_id::text,f.file_id::text,f.object_key,f.byte_length,f.content_digest::text,f.kind
          FROM genui.box_files f WHERE f.organization_id=%s AND f.uploaded_by=%s ORDER BY f.created_at,f.box_id,f.file_id LIMIT %s""",
                     (org, principal, DEFAULTS["list_rows_max"] + 1)).fetchall()
    c.commit()
    files = [{"box_id": r[0], "file_id": r[1], "object_key": r[2], "byte_length": r[3], "content_digest": r[4], "kind": r[5]}
             for r in rows[:DEFAULTS["list_rows_max"]]]
    return {"organization_id": org, "principal_id": principal, "files": files, "count": len(files),
            "truncated": len(rows) > DEFAULTS["list_rows_max"]}


# The closed list of organization-scoped content tables `stats` counts: what a restore drill compares
# between the live database and a restored snapshot, and what the end-of-trial purge proves empty.
# The audit chain is counted apart: the purge keeps it (PURGE_KEEPS). member_consents is 0023's consent
# record (release B integration review, NIT-5); begin() proves the latest catalog, so it always exists here.
STATS_TABLES = ("principals", "memberships", "member_consents", "entitlements", "access_codes",
                "code_redemptions", "provider_invitations", "spaces", "apps", "app_permissions", "definition_revisions",
                "publications", "saved_work", "work_permissions", "work_shares", "live_work_shares", "sources",
                "source_permissions", "boxes", "box_files", "internal_records", "member_cards", "sessions")
# 0027's three tenant tables, counted from schema 27 only (stats also runs below it: the restore
# drill's diff must cover the allowance rows and the usage ledger, design section 9 step 6).
STATS_TABLES_27 = ("organization_allowances", "model_usage_org_daily", "model_usage_daily")


# The end-of-trial purge keeps exactly these: the organization row (suspended), its provider binding,
# the record sequence and the hash-chained audit heads and events (identifiers and hashes, no content).
# Every other genui table with an organization_id column is content and is emptied for the organization;
# the set comes from pg_catalog, so a later migration's table is purged too. In genui_private, the
# organization's code digests go; its sign-in handle and provider tenant routing stay with the row.
PURGE_KEEPS = frozenset({"organizations", "provider_tenant_bindings", "organization_sequences", "audit_heads", "audit_events"})
PURGE_PRIVATE = ("code_index",)
# genui_identity (0017) holds guest accounts, never the organization's: its rows that name an organization
# are the sign-in flows of its shares (deleted outright) and guests' linked_apps and share_events; linked_apps'
# non-deferrable key reaches the organization's live_work_shares (share_events' key did until migration
# 0024 dropped it), which in turn reach saved_work, publications and memberships. Any other table outside
# genui that references a purged table is unknown and refuses (purge_foreign_children_unknown).
IDENTITY_FLOWS = "genui_identity.shared_auth_flows"
IDENTITY_LINKS = "genui_identity.linked_apps"
IDENTITY_EVENTS = "genui_identity.share_events"
IDENTITY_GUEST_ROWS = (IDENTITY_LINKS, IDENTITY_EVENTS)
IDENTITY_TABLES = (IDENTITY_FLOWS,) + IDENTITY_GUEST_ROWS
# The purge's guest-row gate, the GATED_PERMISSIONS pattern (ADR-008 "Guest shares"; APP-212): from the schema
# version named, the purge deletes the organization's rows of that guest table under the lifted FORCE, as
# genui_owner, before the live_work_shares their key reaches. linked_apps from 24, when 0024 has dropped
# share_events' key: share_events has no gate and is never deleted, because those identifier-only rows (no
# content) are each guest account's hash chain and must keep verifying. Below the gate a guest's link or
# accepted share refuses guest_linked_shares_present (APP-185 recheck R1) and nothing is deleted.
GATED_PURGE_DELETIONS = {IDENTITY_LINKS: 24}
RELNAME = re.compile(r"[a-z][a-z0-9_]{0,62}")


def content_tables(c):
    """Every genui table with an organization_id column, by catalog name, minus PURGE_KEEPS."""
    rows = c.execute("""SELECT t.relname FROM pg_catalog.pg_class t JOIN pg_catalog.pg_namespace n ON n.oid=t.relnamespace
                        JOIN pg_catalog.pg_attribute a ON a.attrelid=t.oid
                        WHERE n.nspname='genui' AND t.relkind='r' AND a.attname='organization_id' AND NOT a.attisdropped
                        ORDER BY t.relname""").fetchall()
    tables = [r[0] for r in rows]
    require(all(RELNAME.fullmatch(t) for t in tables) and PURGE_KEEPS <= set(tables), "purge_catalog_refused")
    return [t for t in tables if t not in PURGE_KEEPS]


def foreign_keys(c):
    """(child, parent) for every non-deferrable foreign key whose parent is a genui table, from every schema:
    a genui child by its bare name, any other child schema-qualified. Deferrable keys are checked at commit."""
    rows = c.execute("""SELECT n.nspname,child.relname,parent.relname FROM pg_catalog.pg_constraint k
          JOIN pg_catalog.pg_class child ON child.oid=k.conrelid JOIN pg_catalog.pg_class parent ON parent.oid=k.confrelid
          JOIN pg_catalog.pg_namespace n ON n.oid=child.relnamespace JOIN pg_catalog.pg_namespace pn ON pn.oid=parent.relnamespace
          WHERE k.contype='f' AND NOT k.condeferrable AND pn.nspname='genui' ORDER BY 1,2,3""").fetchall()
    return [((child if schema == "genui" else schema + "." + child), parent) for schema, child, parent in rows]


def foreign_children(tables, edges):
    """Tables outside the purged set that reference one of them with a non-deferrable key."""
    return sorted({child for child, parent in edges if parent in tables and child not in tables})


def lift_identity_rls(c, forced):
    """The migration-0021 precedent, inside the transaction: genui_owner has no BYPASSRLS and the guest tables'
    policies are account-scoped, so FORCE is lifted to read and delete by organization and restored before
    anything else runs. A rolled-back transaction restores it by itself."""
    for table in IDENTITY_TABLES:
        c.execute("ALTER TABLE " + table + (" FORCE" if forced else " NO FORCE") + " ROW LEVEL SECURITY")


def identity_forced(c):
    rows = c.execute("""SELECT t.relforcerowsecurity FROM pg_catalog.pg_class t JOIN pg_catalog.pg_namespace n ON n.oid=t.relnamespace
                        WHERE n.nspname='genui_identity' AND t.relname IN ('shared_auth_flows','linked_apps','share_events')""").fetchall()
    return len(rows) == len(IDENTITY_TABLES) and all(r[0] for r in rows)


def guest_row_counts(c, organization):
    """The organization's rows per guest table; readable only under the lifted FORCE (lift_identity_rls)."""
    return {table: c.execute("SELECT count(*) FROM " + table + " WHERE organization_id=%s", (organization,)).fetchone()[0]
            for table in IDENTITY_GUEST_ROWS}


def deletion_order(tables, edges):
    """Children before parents: a table is emptied only after every table that references it is."""
    remaining, order = set(tables), []
    children = {t: {child for child, parent in edges if parent == t and child != t} for t in tables}
    while remaining:
        ready = sorted(t for t in remaining if not (children[t] & remaining))
        require(ready, "purge_order_cycle")
        order += ready
        remaining -= set(ready)
    return order


def suspend_organization(c, args):
    """Step one of the purge, reversible only by a reviewed operator change: no sign-in, no sharing read."""
    org = args.organization
    begin(c, org)
    row = c.execute("SELECT status FROM genui.organizations WHERE organization_id=%s FOR UPDATE", (org,)).fetchone()
    require(row is not None, "organization_unknown")
    if row[0] == "suspended":
        c.commit()
        return {"organization_id": org, "status": "suspended", "changed": False}
    c.execute("UPDATE genui.organizations SET status='suspended' WHERE organization_id=%s", (org,))
    c.commit()
    # D7.8 names no organization.suspended kind; the operator's receipt is the record (ADR-007 D7.19 amendment).
    return {"organization_id": org, "status": "suspended", "changed": True, "audit_event": None}


def purge_organization(c, args):
    """The end-of-trial purge: every content row of a suspended organization with no active member, in one
    transaction, children before parents; the organization row, its binding, its sequence and the audit
    chains stay, and so do its guests' share_events; their links go from schema 24 (GATED_PURGE_DELETIONS).
    The S3 objects under o/<org>/ are the caller's (ops/promotion/admission.py purge)."""
    org = args.organization
    begin(c, org)
    version = schema_version(c)
    row = c.execute("SELECT status FROM genui.organizations WHERE organization_id=%s FOR UPDATE", (org,)).fetchone()
    require(row is not None, "organization_unknown")
    require(row[0] == "suspended", "organization_not_suspended")
    require(c.execute("SELECT count(*) FROM genui.memberships WHERE organization_id=%s AND status='active'", (org,)).fetchone() == (0,),
            "active_memberships_remain")
    tables = content_tables(c)
    require(set(STATS_TABLES) <= set(tables), "purge_tables_differ")
    edges = foreign_keys(c)
    require(set(foreign_children(tables, edges)) <= set(IDENTITY_TABLES), "purge_foreign_children_unknown")
    events = c.execute("SELECT count(*) FROM genui.audit_events WHERE organization_id=%s", (org,)).fetchone()[0]
    # Guest rows first, under the lifted FORCE: the organization's sign-in flows go, and from the gate
    # (GATED_PURGE_DELETIONS) its guests' links, here, before the shares their key reaches. Below the gate a
    # guest's link or accepted share stops the purge before any row is deleted: the refusal rolls back.
    require(identity_forced(c), "purge_rls_state_refused")
    lift_identity_rls(c, forced=False)
    guest_rows = guest_row_counts(c, org)
    flows = c.execute("DELETE FROM " + IDENTITY_FLOWS + " WHERE owner_organization_id=%s OR provider_organization_id=%s", (org, org)).rowcount
    gated = [table for table, gate in GATED_PURGE_DELETIONS.items() if version >= gate]
    links = {table: c.execute("DELETE FROM " + table + " WHERE organization_id=%s", (org,)).rowcount for table in gated}
    lift_identity_rls(c, forced=True)
    require(identity_forced(c), "purge_rls_not_restored")
    require(gated or not any(guest_rows.values()), "guest_linked_shares_present")
    deleted = {IDENTITY_FLOWS: flows, **links}
    for table in deletion_order(tables, edges):
        deleted[table] = c.execute("DELETE FROM genui." + table + " WHERE organization_id=%s", (org,)).rowcount
    for table in PURGE_PRIVATE:
        deleted["genui_private." + table] = c.execute("DELETE FROM genui_private." + table + " WHERE organization_id=%s", (org,)).rowcount
    remaining = {t: c.execute("SELECT count(*) FROM genui." + t + " WHERE organization_id=%s", (org,)).fetchone()[0] for t in tables}
    require(not any(remaining.values()), "purge_incomplete")
    # The guest tables after, read under the lifted FORCE once more: no link of the organization remains, and
    # its guests' chain rows (share_events, never gated) are exactly as many as before.
    lift_identity_rls(c, forced=False)
    guest_after = guest_row_counts(c, org)
    lift_identity_rls(c, forced=True)
    require(identity_forced(c), "purge_rls_not_restored")
    require(not any(guest_after[table] for table in gated), "purge_guest_links_remain")
    require(all(guest_after[table] == guest_rows[table] for table in IDENTITY_GUEST_ROWS if table not in gated), "purge_guest_chains_changed")
    require(c.execute("SELECT count(*) FROM genui.audit_events WHERE organization_id=%s", (org,)).fetchone()[0] == events
            and c.execute("SELECT count(*) FROM genui.audit_heads WHERE organization_id=%s", (org,)).fetchone()[0] == len(CHAINS),
            "purge_audit_changed")
    c.commit()
    return {"organization_id": org, "status": "purged", "tables": len(tables), "rows_deleted": sum(deleted.values()), "deleted": deleted,
            "kept": sorted(PURGE_KEEPS) + ["genui_private.handle_index", "genui_private.provider_tenant_index",
                                           "genui_identity.accounts", "genui_identity.shared_sessions"],
            "identity": {"shared_auth_flows_deleted": flows, "guest_rows": guest_rows,
                         "linked_apps_deleted": links.get(IDENTITY_LINKS, 0), "share_events_kept": guest_after[IDENTITY_EVENTS]},
            "audit_events_kept": events, "audit_event": None}


def stats(c, args):
    """Row counts per table for one organization, and the schema version proved by begin(): identifiers and counts only."""
    org = args.organization
    begin(c, org)
    lock_organization(c, org, lock=False)
    version = schema_version(c)
    counts = {}
    for table in STATS_TABLES + (STATS_TABLES_27 if version >= ALLOWANCE_SCHEMA_VERSION else ()):
        counts[table] = c.execute("SELECT count(*) FROM genui." + table + " WHERE organization_id=%s", (org,)).fetchone()[0]
    heads = c.execute("SELECT writer_role,chain_sequence FROM genui.audit_heads WHERE organization_id=%s ORDER BY writer_role", (org,)).fetchall()
    events = c.execute("SELECT count(*) FROM genui.audit_events WHERE organization_id=%s", (org,)).fetchone()[0]
    c.commit()
    return {"organization_id": org, "schema_version": version, "counts": counts,
            "audit_heads": {role: sequence for role, sequence in heads}, "audit_events": events}


def lock_code(c, org, code_id):
    lock_organization(c, org)
    row = c.execute("""SELECT status,expires_at>now(),issued_at FROM genui.access_codes WHERE organization_id=%s AND code_id=%s FOR UPDATE""",
                    (org, code_id)).fetchone()
    require(row is not None, "code_unknown")
    return row


def revoke(c, args):
    org, code_id = args.organization, args.code_id
    begin(c, org)
    status, _, _ = lock_code(c, org, code_id)
    if status == "revoked":
        c.commit()
        return {"code_id": code_id, "status": "revoked", "changed": False, "provider_revocations_pending": 0}
    c.execute("UPDATE genui.access_codes SET status='revoked',revoked_at=now() WHERE organization_id=%s AND code_id=%s", (org, code_id))
    # ADR-003: code revocation stops new handoff now and requires the remote
    # revocation of its provider invitation; record that operation as pending.
    revocations = record_revocations(c, org, code_id, lock=False)  # the code row is already held
    append(c, org, "code.revoked", code_id=code_id)
    c.commit()
    result = {"code_id": code_id, "status": "revoked", "changed": True, "provider_revocations_pending": len(revocations)}
    # The local revocation above is final whatever happens remotely; a failed or
    # unknown remote revocation never restores it.
    config, store = args.provider_config, getattr(args, "capability_store", None)
    result.update(provider_phase="not_configured", capability_phase="not_configured", capabilities_destroyed=None,
                  provider_revocations=[])
    # ADR-003 amendment 2026-10-30: the capability leaves the environment's secret first
    # (the service drops it at its next task start; the code already refuses).
    if store is not None:
        try:
            result["capabilities_destroyed"] = destroy_code_capabilities(c, org, code_id, store)
            result["capability_phase"] = "completed"
        except Refused as refusal:
            _rollback(c)
            result["capability_phase"] = str(refusal)  # reconcile's sweep removes it later
        except Exception:
            _rollback(c)
            result["capability_phase"] = "incomplete"
    if config is None:
        return result
    try:
        result["provider_revocations"], result["provider_phase"] = [], "completed"
        if revocations:
            client = provider.Client(config)
            try:
                client.require_tenant(revocations[0][1])
            except Refused as refusal:
                result["provider_phase"] = str(refusal)
                return result
            result["provider_revocations"] = [process_revoke(c, org, invitation, client) for invitation, _ in revocations]
    except Exception:
        _rollback(c)
        result["provider_phase"] = "incomplete"
    return result


def extend(c, args):
    org, code_id = args.organization, args.code_id
    begin(c, org)
    status, live, _ = lock_code(c, org, code_id)
    # Only a live, active code is extended; an expired, revoked or exhausted
    # code is reissued instead, so expiry never resurrects a code.
    require(status == "active" and live, "code_not_extendable")
    later, within = c.execute("""SELECT now()+make_interval(days=>%s)>expires_at,now()+make_interval(days=>%s)<=issued_at+interval '30 days'
          FROM genui.access_codes WHERE organization_id=%s AND code_id=%s""", (args.expires_days, args.expires_days, org, code_id)).fetchone()
    # Review m5: extension only ever moves the expiry later; shortening is revocation's job.
    require(later, "expiry_not_extended")
    require(within, "expiry_beyond_issuance_maximum")
    c.execute("UPDATE genui.access_codes SET expires_at=now()+make_interval(days=>%s) WHERE organization_id=%s AND code_id=%s",
              (args.expires_days, org, code_id))
    append(c, org, "code.extended", code_id=code_id)
    expires = c.execute("SELECT expires_at FROM genui.access_codes WHERE organization_id=%s AND code_id=%s", (org, code_id)).fetchone()[0]
    c.commit()
    return {"code_id": code_id, "changed": True, "expires_at": timestamp(expires)}


def lock_member(c, org, principal):
    lock_organization(c, org)
    row = c.execute("SELECT status,membership_epoch FROM genui.memberships WHERE organization_id=%s AND principal_id=%s FOR UPDATE",
                    (org, principal)).fetchone()
    require(row is not None, "member_unknown")
    return row


def revoke_entitlement(c, args):
    """Entitlement revocation: org FOR SHARE, member FOR UPDATE, status, epoch + 1, one event."""
    org, principal = args.organization, args.principal
    begin(c, org)
    _, epoch = lock_member(c, org, principal)
    count = c.execute("""UPDATE genui.entitlements SET status='revoked',revoked_at=now()
          WHERE organization_id=%s AND principal_id=%s AND status='active'""", (org, principal)).rowcount
    if count == 0:
        c.commit()
        return {"principal_id": principal, "changed": False, "entitlements_revoked": 0, "membership_epoch": epoch}
    epoch = c.execute("""UPDATE genui.memberships SET membership_epoch=membership_epoch+1 WHERE organization_id=%s AND principal_id=%s
          RETURNING membership_epoch""", (org, principal)).fetchone()[0]
    append(c, org, "entitlement.revoked", actor=principal)
    c.commit()
    return {"principal_id": principal, "changed": True, "entitlements_revoked": count, "membership_epoch": epoch}


def revoke_membership(c, args):
    org, principal = args.organization, args.principal
    begin(c, org)
    status, epoch = lock_member(c, org, principal)
    if status == "revoked":
        c.commit()
        return {"principal_id": principal, "changed": False, "membership_epoch": epoch}
    epoch = c.execute("""UPDATE genui.memberships SET status='revoked',membership_epoch=membership_epoch+1
          WHERE organization_id=%s AND principal_id=%s RETURNING membership_epoch""", (org, principal)).fetchone()[0]
    append(c, org, "membership.revoked", actor=principal)
    c.commit()
    return {"principal_id": principal, "changed": True, "membership_epoch": epoch}


def lock_active_member(c, org, principal):
    """Organization (active) FOR SHARE, then the member FOR UPDATE; the member must be active."""
    lock_organization(c, org, active=True)
    status, epoch = lock_member(c, org, principal)
    require(status == "active", "member_inactive")
    return epoch


def set_role(c, args):
    """ADR-021 (0025): an active member's organization role from the operator channel.

    Organization (active) FOR SHARE, the member FOR UPDATE, the role, membership_epoch + 1
    (every session re-reads authority at its next request) and one
    `membership.role_changed` event whose digest is recomputable from the member id and
    the roles before and after. The same role again changes nothing and is not audited.
    The organization never loses its last active owner (`last_owner`); the operator is
    not a member, so the in-product management ladder does not apply to it.
    """
    org, principal, role = args.organization, args.principal, args.role
    begin(c, org)
    require(schema_version(c) >= ROLE_SCHEMA_VERSION, "role_unsupported")
    epoch = lock_active_member(c, org, principal)
    before = c.execute("SELECT role FROM genui.memberships WHERE organization_id=%s AND principal_id=%s", (org, principal)).fetchone()[0]
    if before == role:
        c.commit()
        return {"principal_id": principal, "role": role, "changed": False, "membership_epoch": epoch}
    if before == "owner":
        # The last-owner rule, serialized with the in-product definers (0025, review MAJOR-1):
        # owner transitions of the organization queue on one advisory lock before the check.
        c.execute("SELECT pg_advisory_xact_lock(hashtextextended(%s,0))", ("forma:owner-change:" + org,))
        others = c.execute("""SELECT count(*) FROM genui.memberships WHERE organization_id=%s AND role='owner' AND status='active'
              AND principal_id<>%s""", (org, principal)).fetchone()[0]
        require(others > 0, "last_owner")
    epoch = c.execute("""UPDATE genui.memberships SET role=%s,membership_epoch=membership_epoch+1 WHERE organization_id=%s AND principal_id=%s
          RETURNING membership_epoch""", (role, org, principal)).fetchone()[0]
    outcome = "sha256:" + hashlib.sha256(ROLE_DOMAIN + b"\x00" + principal.encode() + b"\x00" + before.encode() + b"\x00" + role.encode()).hexdigest()
    append(c, org, "membership.role_changed", actor=principal, outcome=outcome)
    c.commit()
    return {"principal_id": principal, "role": role, "role_before": before, "changed": True, "membership_epoch": epoch}


def extend_entitlement(c, args):
    """Membership lifecycle (0026; APP-229): a never-lowering, audited entitlement extension.

    Organization (active) FOR SHARE, then each target membership FOR UPDATE inside the
    genui_owner definer `genui_private.extend_entitlement`, which moves the member's active
    entitlements to greatest(expires_at, until): a date only ever moves later, a member already
    past `until` is `changed: false`, a revoked entitlement is untouched and a lapsed one (active,
    expires_at in the past) comes back. One `entitlement.extended` event per changed member on the
    operator chain, the actor the member and the outcome the digest of the new expires_at under
    EXTEND_DOMAIN. No epoch advances: an extension revokes nothing. Refusals (`kind_refused`
    below schema 26, `organization_inactive`, `member_unknown`, `member_inactive`,
    `no_active_entitlement` for one named member, `until_refused` by the database clock) roll the
    whole run back; with --all-active, every active membership in principal order in one transaction,
    a member without an active entitlement reported `changed: false`.

    --plan-length (0027; APP-239) instead of --until: the target is the database's now() plus the
    organization's `membership_days` allowance (through genui_private.allowance, the one resolver),
    else ALLOWANCE_KEYS' default of 30 days; the same never-lowering definer and the same events.
    It refuses `allowance_unsupported` below schema 27 and `allowance_out_of_range` when the stored
    value is outside the key's range (only something other than set-allowance could have written it).
    """
    org = args.organization
    begin(c, org)
    version = schema_version(c)
    require(version >= LIFECYCLE_SCHEMA_VERSION, "kind_refused")
    lock_organization(c, org, active=True)
    plan_days = None
    if args.plan_length:
        require(version >= ALLOWANCE_SCHEMA_VERSION, "allowance_unsupported")
        low, high, default, _ = ALLOWANCE_KEYS["membership_days"]
        stored = c.execute("SELECT genui_private.allowance(%s,'membership_days')", (org,)).fetchone()[0]
        plan_days = default if stored is None else stored
        require(low <= plan_days <= high, "allowance_out_of_range")
        args.until_at = c.execute("SELECT date_trunc('second',now()+make_interval(days => %s))", (plan_days,)).fetchone()[0]
        args.until = timestamp(args.until_at)
    if args.all_active:
        targets = [r[0] for r in c.execute("SELECT principal_id::text FROM genui.memberships WHERE organization_id=%s AND status='active' ORDER BY principal_id",
                                           (org,)).fetchall()]
    else:
        targets = [args.principal]
    members, changed = [], 0
    for principal in targets:
        row = c.execute("SELECT outcome,changed,expires_at,expires_before FROM genui_private.extend_entitlement(%s,%s,%s)",
                        (org, principal, args.until_at)).fetchone()
        require(row is not None, "scope_refused")
        outcome, did, expires, before = row
        require(outcome in ("changed", "unchanged") or (args.all_active and outcome == "no_active_entitlement"), outcome)
        if did:
            digest = "sha256:" + hashlib.sha256(EXTEND_DOMAIN + b"\x00" + principal.encode() + b"\x00" + timestamp(expires).encode()).hexdigest()
            append(c, org, "entitlement.extended", actor=principal, outcome=digest)
            changed += 1
        members.append({"principal_id": principal, "changed": bool(did), "expires_at": None if expires is None else timestamp(expires),
                        "expires_before": None if before is None else timestamp(before)})
    c.commit()
    result = {"organization_id": org, "until": args.until, "members": len(members), "changed": changed, "unchanged": len(members) - changed,
              "entries": members}
    if plan_days is not None:
        result["plan_length_days"] = plan_days
    return result


def deployment_ceiling(c):
    """The limit the service passed on the newest day's latest admission (design D3), with its day, or
    None before the first model call at schema 27. The operator cannot read the service's settings;
    this row is where it learns the ceiling. Read as the table's owner; never an authority."""
    row = c.execute("SELECT day::text,ceiling FROM genui_private.model_usage_deployment_daily ORDER BY day DESC LIMIT 1").fetchone()
    return None if row is None else {"day": row[0], "ceiling": row[1]}


# set-allowance's per-organization, per-key transaction advisory lock (the text is hashed by
# hashtextextended; 'forma:owner-change:' is 0025's, so the prefix keeps the two apart).
ALLOWANCE_LOCK = "forma:allowance:"


def allowance_digest(key, before, after):
    """sha256(domain 0x00 key 0x00 before 0x00 after); a missing row is the word `default`."""
    word = lambda value: b"default" if value is None else str(value).encode()
    return "sha256:" + hashlib.sha256(ALLOWANCE_DOMAIN + b"\x00" + key.encode() + b"\x00" + word(before) + b"\x00" + word(after)).hexdigest()


def set_allowance(c, args):
    """Plans and allowances (0027; APP-222 part B): one organization's value for one allowance key.

    The organization (active) FOR SHARE, a transaction advisory lock on the organization and key
    (ALLOWANCE_LOCK; PR #193 review MINOR: the row lock alone holds nothing while no row exists, so
    two runs for a new key both read `default`), the organization's row for the key FOR UPDATE, then the
    upsert (or, for --default, the delete), one `allowance.set` event on the operator chain whose
    digest is recomputable from the key and the values before and after (allowance_digest), and the
    row's set_event_id naming that event, all in one transaction. The same value again, or --default
    with no row, commits nothing and writes no event (`changed: false`). `key_refused` and
    `value_refused` come before any connection; `allowance_unsupported` below schema 27.

    The AI limits read the row inside admit_model_call and change at once; the hourly windows follow
    within 60 seconds (the service's reload). For the two AI keys the result names the deployment
    ceiling, and warns when ai_calls_per_day is set above it: such a value has no effect, because
    the ceiling changes only with a release. The warning does not refuse (a later release may raise it).
    """
    org, key, after = args.organization, args.key, args.allowance
    begin(c, org)
    require(schema_version(c) >= ALLOWANCE_SCHEMA_VERSION, "allowance_unsupported")
    lock_organization(c, org, active=True)
    # Before `before` is read: the second of two concurrent runs waits here and then reads the
    # first's committed row (READ COMMITTED takes a new snapshot per statement), so its event's
    # `before` is right and the same value again writes no event.
    c.execute("SELECT pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended(%s,0))", (ALLOWANCE_LOCK + org + ":" + key,))
    row = c.execute("SELECT value FROM genui.organization_allowances WHERE organization_id=%s AND key=%s FOR UPDATE", (org, key)).fetchone()
    before = None if row is None else row[0]
    result = {"organization_id": org, "key": key, "value": after, "value_before": before, "changed": before != after, "audit_event": None}
    if key in AI_ALLOWANCE_KEYS:
        ceiling = deployment_ceiling(c)
        result["deployment_ceiling"] = "not yet recorded" if ceiling is None else ceiling
        if key == "ai_calls_per_day" and ceiling is not None and after is not None and after > ceiling["ceiling"]:
            result["warning"] = ("ai_calls_per_day %d is above the deployment ceiling %d and will have no effect; "
                                 "the ceiling changes only with a release." % (after, ceiling["ceiling"]))
    if before == after:
        c.commit()
        return result
    event = append(c, org, "allowance.set", outcome=allowance_digest(key, before, after))
    if after is None:
        c.execute("DELETE FROM genui.organization_allowances WHERE organization_id=%s AND key=%s", (org, key))
    else:
        c.execute("""INSERT INTO genui.organization_allowances(organization_id,key,value,set_event_id,set_at) VALUES (%s,%s,%s,%s,now())
                     ON CONFLICT (organization_id,key) DO UPDATE SET value=EXCLUDED.value,set_event_id=EXCLUDED.set_event_id,set_at=EXCLUDED.set_at""",
                  (org, key, after, event))
    c.commit()
    result["audit_event"] = event
    return result


def list_allowances(c, args):
    """Read-only: every allowance key of the closed list for one organization, through
    genui_private.allowance (the one resolver). For each key: the organization's value when it has
    one (`source: organization`); else the compiled default as a number (`source: default`); else,
    for the five keys whose default is a GENUI_* setting of the service, the words
    `deployment setting` and the setting's name, never a number the operator cannot know. Also the
    deployment ceiling as set-allowance prints it, any stored key outside the closed list (readers
    ignore it), and whether every row's set_event_id is an `allowance.set` event of this
    organization's operator chain (the set check of design 4.1)."""
    org = args.organization
    begin(c, org)
    require(schema_version(c) >= ALLOWANCE_SCHEMA_VERSION, "allowance_unsupported")
    lock_organization(c, org, lock=False)
    entries = []
    for key, (low, high, default, setting) in ALLOWANCE_KEYS.items():
        stored = c.execute("SELECT genui_private.allowance(%s,%s)", (org, key)).fetchone()[0]
        entry = {"key": key, "minimum": low, "maximum": high}
        if stored is not None:
            entry.update(value=stored, source="organization", in_range=low <= stored <= high)
        elif default is not None:
            entry.update(value=default, source="default")
        else:
            entry.update(value=None, source="deployment setting", setting=setting)
        entries.append(entry)
    rows = c.execute("SELECT key,set_event_id::text FROM genui.organization_allowances WHERE organization_id=%s ORDER BY key", (org,)).fetchall()
    known = {r[0] for r in c.execute("""SELECT event_id::text FROM genui.audit_events WHERE organization_id=%s AND writer_role='operator'
                                        AND kind='allowance.set'""", (org,)).fetchall()}
    ceiling = deployment_ceiling(c)
    c.commit()
    return {"organization_id": org, "allowances": entries, "organization_rows": len(rows),
            "unknown_keys": [key for key, _ in rows if key not in ALLOWANCE_KEYS],
            "set_events_known": all(event in known for _, event in rows),
            "deployment_ceiling": "not yet recorded" if ceiling is None else ceiling}


def principal_columns(c):
    """(table, column) for every genui foreign key whose parent is principals or memberships: the columns
    that can name a member. From pg_catalog, so a later migration's table is judged too."""
    rows = c.execute("""SELECT child.relname,a.attname FROM pg_catalog.pg_constraint k
          JOIN pg_catalog.pg_class child ON child.oid=k.conrelid JOIN pg_catalog.pg_namespace n ON n.oid=child.relnamespace
          JOIN pg_catalog.pg_class parent ON parent.oid=k.confrelid JOIN pg_catalog.pg_namespace pn ON pn.oid=parent.relnamespace
          JOIN pg_catalog.pg_attribute a ON a.attrelid=child.oid AND a.attnum=ANY(k.conkey)
          WHERE k.contype='f' AND n.nspname='genui' AND pn.nspname='genui' AND parent.relname IN ('principals','memberships')
          AND a.attname<>'organization_id' ORDER BY 1,2""").fetchall()
    require(all(RELNAME.fullmatch(t) and RELNAME.fullmatch(col) for t, col in rows), "erase_catalog_refused")
    return [(t, col) for t, col in rows]


def columned_tables(c, column):
    """Every genui table carrying `column`, by catalog name."""
    rows = c.execute("""SELECT t.relname FROM pg_catalog.pg_class t JOIN pg_catalog.pg_namespace n ON n.oid=t.relnamespace
                        JOIN pg_catalog.pg_attribute a ON a.attrelid=t.oid
                        WHERE n.nspname='genui' AND t.relkind='r' AND a.attname=%s AND NOT a.attisdropped ORDER BY t.relname""", (column,)).fetchall()
    tables = [r[0] for r in rows]
    require(all(RELNAME.fullmatch(t) for t in tables), "erase_catalog_refused")
    return tables


def erase_proofs(c, org, principal, report, siblings=(), lifecycle_27=False, live=()):
    """After the definer: no row of any genui table still names the member's former apps, folders,
    sources or removed works (pg_catalog, minus the audit chain), no key column names the member
    outside ERASE_KEEPS, no active entitlement, no name, no role, a tombstoned subject, no pending
    reservation still carrying the subject the definer reported, no note on a single-use code the
    member redeemed, no agent log row of theirs that is not scrubbed. Recheck 2: no saved work
    the member created is left unless someone else has a stake in it (ERASE_STAKE), and the number
    left is the number the definer reported kept, and no share the member made is left on any
    other work; no agent log row of anyone still carries a title
    while it names one of the member's former apps, folders or removed works; no provider_invitations row
    (the digest of the member's address) is left for a single-use code the member redeemed. Any
    remainder refuses erase_incomplete and rolls everything back."""
    remaining = {}
    for column, key in (("app_id", "app_ids"), ("box_id", "box_ids"), ("source_id", "source_ids"), ("work_id", "work_ids")):
        ids = report.get(key) or []
        require(all(isinstance(i, str) and UUID.fullmatch(i) for i in ids), "erase_catalog_refused")
        for table in columned_tables(c, column):
            if table in ERASE_RESOURCE_KEEPS or not ids:
                continue
            count = c.execute("SELECT count(*) FROM genui." + table + " WHERE organization_id=%s AND " + column + "=ANY(%s::uuid[])",
                              (org, ids)).fetchone()[0]
            if count:
                remaining[table + "." + column] = count
    for table, column in principal_columns(c):
        if (table, column) in ERASE_KEEPS:
            continue
        count = c.execute("SELECT count(*) FROM genui." + table + " WHERE organization_id=%s AND " + column + "=%s", (org, principal)).fetchone()[0]
        if count:
            remaining[table + "." + column] = count
    # The subject the definer reported it replaced (NULL on a repeat, which then matches no row): a
    # pending reservation still carrying it would be the member's sign-in id left behind (recheck NIT).
    subject = report.get("provider_subject")
    require(subject is None or isinstance(subject, str), "erase_report_refused")
    member = c.execute("""SELECT m.status,m.display_name,m.role,p.provider_subject,
          (SELECT count(*) FROM genui.entitlements e WHERE e.organization_id=m.organization_id AND e.principal_id=m.principal_id AND e.status='active'),
          (SELECT count(*) FROM genui.agent_tokens t WHERE t.organization_id=m.organization_id AND t.principal_id=m.principal_id AND (t.revoked_at IS NULL OR t.label<>'erased')),
          (SELECT count(*) FROM genui.code_reservations r WHERE r.organization_id=m.organization_id AND r.kind='pending'
             AND r.issuer=p.issuer AND r.provider_tenant_id=p.provider_tenant_id AND r.provider_subject=%s),
          (SELECT count(*) FROM genui.access_codes a WHERE a.organization_id=m.organization_id AND a.note IS NOT NULL AND a.max_redemptions=1
             AND EXISTS (SELECT 1 FROM genui.code_redemptions d WHERE d.organization_id=a.organization_id AND d.code_id=a.code_id AND d.principal_id=m.principal_id)),
          (SELECT count(*) FROM genui.agent_access_log l WHERE l.organization_id=m.organization_id AND l.principal_id=m.principal_id
             AND (l.scrubbed_at IS NULL OR l.resource_label IS NOT NULL OR l.agent_label<>'erased'))
          FROM genui.memberships m JOIN genui.principals p ON p.organization_id=m.organization_id AND p.principal_id=m.principal_id
          WHERE m.organization_id=%s AND m.principal_id=%s""", (subject, org, principal)).fetchone()
    # Recheck 2 MAJOR: the member's own works are gone from every app; the only ones left are those
    # someone else has a stake in, and the definer counted exactly those.
    own_left, own_unstaked = c.execute("SELECT count(*),count(*) FILTER (WHERE NOT " + ERASE_STAKE + """)
          FROM genui.saved_work w WHERE w.organization_id=%(o)s AND w.created_by=%(p)s""", {"o": org, "p": principal}).fetchone()
    kept_works = report.get("works_kept_with_stake")
    stray_shares = c.execute("""SELECT count(*) FROM genui.work_shares s WHERE s.organization_id=%s AND s.sharer_id=%s AND NOT EXISTS (
          SELECT 1 FROM genui.saved_work w WHERE w.organization_id=s.organization_id AND w.app_id=s.app_id AND w.work_id=s.work_id
          AND w.created_by=s.sharer_id)""", (org, principal)).fetchone()[0]
    require(isinstance(kept_works, int) and not isinstance(kept_works, bool), "erase_report_refused")
    # Recheck 2 MINOR: a title on anyone's log row over the member's former apps or removed works,
    # and the address digest on the invitation rows of a single-use code the member redeemed.
    gone = report.get("gone_work_ids")
    require(isinstance(gone, list) and all(isinstance(i, str) and UUID.fullmatch(i) for i in gone)
            and set(report.get("work_ids") or []) <= set(gone), "erase_report_refused")
    titled = c.execute("""SELECT count(*) FROM genui.agent_access_log l WHERE l.organization_id=%s AND l.resource_label IS NOT NULL
          AND (l.touched_apps && %s::uuid[] OR l.touched_works && %s::uuid[] OR l.touched_folders && %s::uuid[])""",
                       (org, report.get("app_ids") or [], gone, report.get("box_ids") or [])).fetchone()[0]
    invitations = c.execute("""SELECT count(*) FROM genui.provider_invitations i JOIN genui.access_codes a
          ON a.organization_id=i.organization_id AND a.code_id=i.code_id WHERE i.organization_id=%s AND a.max_redemptions=1
          AND EXISTS (SELECT 1 FROM genui.code_redemptions d WHERE d.organization_id=a.organization_id AND d.code_id=a.code_id AND d.principal_id=%s)""",
                            (org, principal)).fetchone()[0]
    # 0027 (PR #163 recheck MINORs), judged only where the restated definer exists. (1) No card or
    # pinned answer of ANYONE still cites one of the member's former apps or a work that went (the
    # arrays read_apps and read_works, which the scalar walk above never sees), and none still names
    # in its spec a file that went (a file answer keeps its file_source only there). (2) No
    # single-use code issued for the same person that nobody redeemed (read before the definer,
    # ERASE_SIBLING_CODES) still carries its note or an invitation row, and the definer's own list
    # of codes covers every one of them. (3) PR #193 review MAJOR: no such code was live when the
    # definer ran (ERASE_LIVE_SIBLING_CODES, read before it), since a live one must refuse
    # sibling_code_live with nothing written; an erasure past one is incomplete.
    cards = stale_codes = 0
    if lifecycle_27:
        files, codes = report.get("file_ids"), report.get("code_ids")
        require(all(isinstance(ids, list) and all(isinstance(i, str) and UUID.fullmatch(i) for i in ids) for ids in (files, codes))
                and set(siblings) <= set(codes), "erase_report_refused")
        cards = c.execute("""SELECT count(*) FROM genui.member_cards k WHERE k.organization_id=%s AND (k.read_apps && %s::uuid[] OR k.read_works && %s::uuid[]
              OR EXISTS (SELECT 1 FROM unnest(%s::uuid[]) f WHERE position(convert_to(f::text,'UTF8') IN k.spec)>0))""",
                          (org, report.get("app_ids") or [], gone, files)).fetchone()[0]
        stale_codes = c.execute("""SELECT count(*) FROM genui.access_codes a WHERE a.organization_id=%s AND a.code_id=ANY(%s::uuid[])
              AND (a.note IS NOT NULL OR EXISTS (SELECT 1 FROM genui.provider_invitations i WHERE i.organization_id=a.organization_id AND i.code_id=a.code_id))""",
                                (org, list(siblings))).fetchone()[0]
    require(member is not None and member[0] == "revoked" and member[1] is None and member[2] == "member" and member[3] == "erased:" + principal
            and all(count == 0 for count in member[4:]) and not remaining
            and own_unstaked == 0 and own_left == kept_works and stray_shares == 0 and titled == 0 and invitations == 0
            and cards == 0 and stale_codes == 0 and not live, "erase_incomplete")


def erase_member(c, args):
    """Membership lifecycle (0026; APP-230): deletion on request for one already revoked member.

    The genui_owner definer `genui_private.erase_member` does the table walk in this transaction
    (children before parents; see migration 0026's header for what goes and what stays and why);
    then erase_proofs reads pg_catalog and refuses erase_incomplete if any content row still names
    the member, their former apps, folders, sources or removed works, if a saved work they created
    is left that nobody else has a stake in, if a single-use code they redeemed still carries its
    note or its invitation rows (the digest of their address), if a row of theirs in the agent
    access log is not scrubbed, or if anyone's row over what went still carries a title;
    the five audit chains must not have moved (erase_audit_changed); a result naming more than
    ERASE_OBJECTS_MAX objects refuses erase_too_many_objects, before the commit, so nothing is
    deleted; a single-use code issued for the same address that nobody redeemed and that is still
    live (redeemable, or an invitation of it not settled) refuses sibling_code_live with its
    `code_ids` and nothing written (0027; PR #193 review MAJOR); then one `member.erased` event on the operator chain (actor the member, outcome the
    digest of the principal id under ERASE_DOMAIN). A repeat finds nothing to do and writes no
    event (`changed: false`). The S3 objects of the deleted files and sources are the caller's
    (ops/promotion/admission.py erase-member): the report names every key, and that sweep can be
    resumed from its own receipt.
    """
    org, principal = args.organization, args.principal
    begin(c, org)
    version = schema_version(c)
    require(version >= LIFECYCLE_SCHEMA_VERSION, "kind_refused")
    # The walk is one statement (the definer) under connect()'s 5-second statement timeout, which a
    # member with thousands of entries would outrun: this transaction alone gets ERASE_STATEMENT_TIMEOUT.
    # Bounded, so a runaway statement still ends; the 3-second lock timeout stays, so a row another
    # member's transaction holds fails closed instead of queueing (review MINOR-5).
    c.execute("SELECT set_config('statement_timeout',%s,true)", (ERASE_STATEMENT_TIMEOUT,))
    lock_organization(c, org)
    events = c.execute("SELECT count(*) FROM genui.audit_events WHERE organization_id=%s", (org,)).fetchone()[0]
    heads = c.execute("SELECT writer_role,chain_sequence,head_hash FROM genui.audit_heads WHERE organization_id=%s ORDER BY 1", (org,)).fetchall()
    # Before the definer: the unredeemed codes issued for the same person (0027), by the operator's own
    # statement; the definer deletes the invitation rows that are the only link to them.
    lifecycle_27 = version >= ALLOWANCE_SCHEMA_VERSION
    siblings = [r[0] for r in c.execute(ERASE_SIBLING_CODES, {"o": org, "p": principal}).fetchall()] if lifecycle_27 else []
    live = [r[0] for r in c.execute(ERASE_LIVE_SIBLING_CODES, {"o": org, "p": principal}).fetchall()] if lifecycle_27 else []
    row = c.execute("SELECT outcome,changed,report FROM genui_private.erase_member(%s,%s)", (org, principal)).fetchone()
    require(row is not None, "scope_refused")
    outcome, changed, report = row
    if outcome == "sibling_code_live":
        # Nothing was written (the definer refuses before its first write). The refusal names the
        # codes, which the definer and this file judged live alike, for the runbook to revoke and
        # reconcile before the erasure is run again.
        codes = report.get("code_ids") if isinstance(report, dict) else None
        require(isinstance(codes, list) and sorted(codes) == live, "erase_report_refused")
        raise RefusedWith("sibling_code_live", code_ids=live)
    require(outcome in ("erased", "unchanged"), outcome)
    require(isinstance(report, dict) and isinstance(report.get("deleted"), dict), "erase_report_refused")
    erase_proofs(c, org, principal, report, siblings, lifecycle_27, live)
    keys, revisions = report.get("object_keys"), report.get("source_revisions")
    require(isinstance(keys, list) and isinstance(revisions, list), "erase_report_refused")
    # Before the commit: the caller sweeps at most this many, and a committed erasure it then
    # refused to sweep would leave the bytes behind with no row naming them (recheck MAJOR-2).
    require(len(keys) + len(revisions) <= ERASE_OBJECTS_MAX, "erase_too_many_objects")
    require(c.execute("SELECT count(*) FROM genui.audit_events WHERE organization_id=%s", (org,)).fetchone()[0] == events
            and c.execute("SELECT writer_role,chain_sequence,head_hash FROM genui.audit_heads WHERE organization_id=%s ORDER BY 1", (org,)).fetchall() == heads,
            "erase_audit_changed")
    event = None
    if changed:
        digest = "sha256:" + hashlib.sha256(ERASE_DOMAIN + b"\x00" + principal.encode()).hexdigest()
        event = append(c, org, "member.erased", actor=principal, outcome=digest)
    epoch = c.execute("SELECT membership_epoch FROM genui.memberships WHERE organization_id=%s AND principal_id=%s", (org, principal)).fetchone()[0]
    c.commit()
    deleted = report["deleted"]
    return {"principal_id": principal, "status": "erased", "changed": bool(changed), "membership_epoch": epoch, "audit_event": event,
            "rows_deleted": sum(int(v) for v in deleted.values()), "deleted": deleted,
            "apps": len(report.get("app_ids") or []), "boxes": len(report.get("box_ids") or []), "sources": len(report.get("source_ids") or []),
            "sources_kept": report.get("sources_kept"), "works_removed": len(report.get("work_ids") or []),
            "works_kept_with_stake": report.get("works_kept_with_stake"),
            "boxes_detached": report.get("boxes_detached"), "live_shares": len(report.get("share_ids") or []),
            "object_keys": keys, "source_revisions": revisions,
            "agent_tokens_revoked": report.get("agent_tokens_revoked"), "agent_tokens_kept": report.get("agent_tokens_kept"),
            "agent_log_scrubbed": report.get("agent_log_scrubbed"), "code_notes_cleared": report.get("code_notes_cleared"),
            "entitlements_revoked": report.get("entitlements_revoked"), "provider_subject": report.get("provider_subject"),
            "unredeemed_codes_cleared": siblings,
            "kept": ["principals (provider_subject erased:<id>)", "memberships (revoked, no name, role member)", "member_consents", "code_redemptions",
                     "access_codes (a single-use code's note cleared, also on an ended code issued for the same address that nobody redeemed; "
                     "a multi-use code's note names a group and stays; a code issued with no invitation, or to another address, "
                     "is not linked to the member and is the runbook's by-hand step)",
                     "model_usage_org_daily (the organization's day totals; the member's own usage rows are deleted)",
                     "code_reservations (subject erased)", "entitlements (revoked)", "audit_events",
                     "agent_access_log (scrubbed: ids, tool, outcome, codes, times and hashes; no label, no title; "
                     "another member's row over what went keeps that member's own token label and loses the title)",
                     "agent_tokens (revoked, label erased)",
                     "entries, publications, copies, labels, folder work and shares in resources someone else owns (authored by the nameless principal)",
                     "saved works the member created that someone else has a stake in: another member's entry or a grant to another member "
                     "(works_kept_with_stake; every other work of theirs is deleted, whatever app held it)",
                     "sources a surviving saved work binds (sources_kept)",
                     "someone else's folder for one of the member's apps, detached (boxes_detached)"],
            "audit_events_kept": events}


def permission_statements(args):
    """The fixed (exists, insert, delete) statements of one closed permission; never caller SQL."""
    org, principal, permission = args.organization, args.principal, args.permission
    resource = GRANTABLE[permission]
    if resource == "app":
        return (("SELECT 1 FROM genui.apps WHERE organization_id=%s AND app_id=%s", (org, args.app)),
                ("""INSERT INTO genui.app_permissions(organization_id,principal_id,app_id,permission) VALUES (%s,%s,%s,%s)
                    ON CONFLICT DO NOTHING""", (org, principal, args.app, permission)),
                ("""DELETE FROM genui.app_permissions WHERE organization_id=%s AND principal_id=%s AND app_id=%s AND permission=%s""",
                 (org, principal, args.app, permission)))
    if resource == "work":
        return (("SELECT 1 FROM genui.saved_work WHERE organization_id=%s AND app_id=%s AND work_id=%s", (org, args.app, args.work)),
                ("""INSERT INTO genui.work_permissions(organization_id,principal_id,app_id,work_id,permission) VALUES (%s,%s,%s,%s,%s)
                    ON CONFLICT DO NOTHING""", (org, principal, args.app, args.work, permission)),
                ("""DELETE FROM genui.work_permissions WHERE organization_id=%s AND principal_id=%s AND app_id=%s AND work_id=%s
                    AND permission=%s""", (org, principal, args.app, args.work, permission)))
    return (("SELECT 1 FROM genui.sources WHERE organization_id=%s AND source_id=%s", (org, args.source)),
            ("""INSERT INTO genui.source_permissions(organization_id,principal_id,source_id,permission) VALUES (%s,%s,%s,%s)
                ON CONFLICT DO NOTHING""", (org, principal, args.source, permission)),
            ("""DELETE FROM genui.source_permissions WHERE organization_id=%s AND principal_id=%s AND source_id=%s AND permission=%s""",
             (org, principal, args.source, permission)))


def grant_permission(c, args):
    """ADR-007 amendment (APP-010 review M2): org FOR SHARE, member FOR UPDATE, the row, one event.

    Adding authority advances no epoch; an existing grant changes nothing and is not audited again.
    """
    org, principal = args.organization, args.principal
    begin(c, org)
    if args.permission in GATED_PERMISSIONS:
        # Before any lock or write: the permission's CHECK exists only from this schema version.
        require(schema_version(c) >= GATED_PERMISSIONS[args.permission], "permission_unsupported")
    epoch = lock_active_member(c, org, principal)
    exists, insert, _ = permission_statements(args)
    require(c.execute(*exists).fetchone() is not None, "resource_unknown")
    changed = c.execute(*insert).rowcount == 1
    if changed:
        append(c, org, "permission.granted", actor=principal, app=args.app, work=args.work)
    c.commit()
    return {"principal_id": principal, "permission": args.permission, "changed": changed, "membership_epoch": epoch}


def revoke_permission(c, args):
    """Revocation (D7.1 order): org FOR SHARE, member FOR UPDATE, delete, membership_epoch + 1, one event."""
    org, principal = args.organization, args.principal
    begin(c, org)
    _, epoch = lock_member(c, org, principal)
    _, _, delete = permission_statements(args)
    if c.execute(*delete).rowcount == 0:
        c.commit()
        return {"principal_id": principal, "permission": args.permission, "changed": False, "membership_epoch": epoch}
    epoch = c.execute("""UPDATE genui.memberships SET membership_epoch=membership_epoch+1 WHERE organization_id=%s AND principal_id=%s
          RETURNING membership_epoch""", (org, principal)).fetchone()[0]
    append(c, org, "permission.revoked", actor=principal, app=args.app, work=args.work)
    c.commit()
    return {"principal_id": principal, "permission": args.permission, "changed": True, "membership_epoch": epoch}


def create_app(c, args):
    """An app shell and its owner's edit_definition grant in one transaction.

    D7.8 names no operator app-creation kind, so the owner's `permission.granted`
    event (with the app id) is the audited record of the creation.
    """
    org, app, owner = args.organization, args.app, args.owner
    begin(c, org)
    lock_active_member(c, org, owner)
    require(c.execute("SELECT count(*) FROM genui.apps WHERE organization_id=%s AND app_id=%s", (org, app)).fetchone() == (0,), "app_exists")
    require(c.execute("SELECT 1 FROM genui.spaces WHERE organization_id=%s AND space_id=%s", (org, args.space)).fetchone() is not None,
            "space_unknown")
    c.execute("INSERT INTO genui.apps(organization_id,app_id,space_id,owner_principal_id) VALUES (%s,%s,%s,%s)", (org, app, args.space, owner))
    c.execute("INSERT INTO genui.app_permissions(organization_id,principal_id,app_id,permission) VALUES (%s,%s,%s,'edit_definition')",
              (org, owner, app))
    append(c, org, "permission.granted", actor=owner, app=app)
    c.commit()
    return {"app_id": app, "owner_principal_id": owner, "granted": ["edit_definition"]}


def revoke_creator_authority(c, args):
    """ADR-007 amendment (APP-010 review M2): ends a saved work's creator authority.

    ADR-004 order: org FOR SHARE, the creator's membership FOR UPDATE, then the
    work's creator_revoked_at, membership_epoch + 1 and one event. The creator
    column is immutable (no application UPDATE), so reading it first is safe.
    """
    org, app, work = args.organization, args.app, args.work
    begin(c, org)
    lock_organization(c, org)
    row = c.execute("SELECT created_by::text FROM genui.saved_work WHERE organization_id=%s AND app_id=%s AND work_id=%s",
                    (org, app, work)).fetchone()
    require(row is not None, "work_unknown")
    require(row[0] is not None, "creator_unknown")
    creator = row[0]
    _, epoch = lock_member(c, org, creator)
    result = {"work_id": work, "creator_principal_id": creator, "changed": False, "membership_epoch": epoch}
    if c.execute("""UPDATE genui.saved_work SET creator_revoked_at=now() WHERE organization_id=%s AND app_id=%s AND work_id=%s
          AND creator_revoked_at IS NULL""", (org, app, work)).rowcount == 0:
        c.commit()
        return result
    epoch = c.execute("""UPDATE genui.memberships SET membership_epoch=membership_epoch+1 WHERE organization_id=%s AND principal_id=%s
          RETURNING membership_epoch""", (org, creator)).fetchone()[0]
    append(c, org, "creator_authority.revoked", actor=creator, app=app, work=work)
    c.commit()
    return dict(result, changed=True, membership_epoch=epoch)


def register_source_revision(c, args):
    """One new immutable revision row with real digests; never a rewrite (ADR-009 D9.3).

    The envelope is the source's existing revision envelope with the same
    contract (its input contract, parser, mapping, format and time semantics),
    carrying the new identity, digests, row count and creation time; it must
    validate as a `source_revision` and reproduce the record's contract digest.
    """
    contracts = str(runtime.Path(runtime.__file__).resolve().parents[2] / "contracts")
    if contracts not in sys.path:
        sys.path.insert(0, contracts)
    from validate import canonical as contract_canonical, digest as contract_digest, validate as contract_validate
    record, org = args.revision_record, args.organization
    begin(c, org)
    lock_organization(c, org, active=True)
    require(c.execute("SELECT 1 FROM genui.sources WHERE organization_id=%s AND source_id=%s",
                      (org, record["source_id"])).fetchone() is not None, "source_unknown")
    existing = c.execute("""SELECT content_digest::text,normalized_digest::text,contract_digest::text,deleted_at IS NULL
          FROM genui.source_revisions WHERE organization_id=%s AND source_id=%s AND revision_id=%s""",
                         (org, record["source_id"], record["revision_id"])).fetchone()
    result = {"organization_id": org, "source_id": record["source_id"], "revision_id": record["revision_id"],
              "normalized_digest": record["normalized_digest"], "contract_digest": record["contract_digest"]}
    if existing is not None:
        require(tuple(existing) == (record["content_digest"], record["normalized_digest"], record["contract_digest"], True),
                "revision_exists_differs")
        c.commit()
        return dict(result, changed=False)
    template = c.execute("""SELECT canonical_envelope FROM genui.source_revisions WHERE organization_id=%s AND source_id=%s
          AND contract_digest=%s AND deleted_at IS NULL ORDER BY revision_id LIMIT 1""",
                         (org, record["source_id"], record["contract_digest"])).fetchone()
    require(template is not None, "contract_unknown")
    envelope = json.loads(bytes(template[0]))
    created = c.execute("SELECT now()").fetchone()[0]
    envelope.update({"revision_id": record["revision_id"], "content_digest": record["content_digest"],
                     "normalized_digest": record["normalized_digest"], "row_count": record["row_count"],
                     "created_at": timestamp(created)})
    try:
        contract_validate(envelope)
    except Exception:
        raise Refused("envelope_refused") from None
    require(envelope["organization_id"] == org and envelope["source_id"] == record["source_id"], "envelope_refused")
    require(contract_digest("input-contract", envelope["input_contract"]) == record["contract_digest"], "contract_refused")
    c.execute("""INSERT INTO genui.source_revisions(organization_id,source_id,revision_id,content_digest,normalized_digest,
          contract_digest,deleted_at,canonical_envelope) VALUES (%s,%s,%s,%s,%s,%s,NULL,%s)""",
              (org, record["source_id"], record["revision_id"], record["content_digest"], record["normalized_digest"],
               record["contract_digest"], contract_canonical(envelope)))
    event = append(c, org, "source_revision.registered", outcome=command_digest(
        b"forma:source-revision:v1\x00",
        {"normalized_digest": record["normalized_digest"], "revision_id": record["revision_id"],
         "source_id": record["source_id"]}))
    c.commit()
    return dict(result, changed=True, row_count=record["row_count"], created_at=envelope["created_at"], audit_event=event)


def create_bound_work(c, args):
    """A new saved work (version 1) rebinding one source input; nothing is rewritten.

    It copies `--from-work`'s publication, context and every binding, except
    that `--input` binds `--revision` of the same source, which must be live
    and carry the same contract digest. Each published record schema gets a
    new, empty collection. The creator must be an active member holding `run`
    on the app and `source_read` on every bound source, as the workspace's own
    `create_work` requires; the work records them as its creator (ADR-007
    amendment, review M2), so no work grant is written. A rerun with the same
    bindings is `unchanged`; any other existing work id is refused.
    """
    org, app, work, origin, creator = args.organization, args.app, args.work, args.from_work, args.creator
    begin(c, org)
    lock_active_member(c, org, creator)
    row = c.execute("SELECT publication_id::text,context FROM genui.saved_work WHERE organization_id=%s AND app_id=%s AND work_id=%s",
                    (org, app, origin)).fetchone()
    require(row is not None, "work_unknown")
    publication, context = row
    bindings = c.execute("""SELECT input_id::text,kind,contract_digest::text,source_id::text,source_revision_id::text,source_digest::text,
          schema_id::text,schema_version FROM genui.work_bindings WHERE organization_id=%s AND app_id=%s AND work_id=%s ORDER BY input_id""",
                         (org, app, origin)).fetchall()
    target = [b for b in bindings if b[0] == args.input]
    require(len(target) == 1 and target[0][1] == "source" and target[0][3] == args.source, "binding_refused")
    revision = c.execute("""SELECT normalized_digest::text FROM genui.source_revisions WHERE organization_id=%s AND source_id=%s
          AND revision_id=%s AND contract_digest=%s AND deleted_at IS NULL""", (org, args.source, args.revision, target[0][2])).fetchone()
    require(revision is not None, "revision_refused")
    planned = []
    for input_id, kind, contract, source, source_revision, source_digest, schema, version in bindings:
        if input_id == args.input:
            source_revision, source_digest = args.revision, revision[0]
        planned.append((input_id, kind, contract, source, source_revision, source_digest, schema, version))
    sources = sorted({b[3] for b in planned if b[1] == "source"})
    require(c.execute("SELECT 1 FROM genui.app_permissions WHERE organization_id=%s AND principal_id=%s AND app_id=%s AND permission='run'",
                      (org, creator, app)).fetchone() is not None, "creator_lacks_authority")
    for source in sources:
        require(c.execute("""SELECT 1 FROM genui.source_permissions WHERE organization_id=%s AND principal_id=%s AND source_id=%s
              AND permission='source_read'""", (org, creator, source)).fetchone() is not None, "creator_lacks_authority")
    result = {"work_id": work, "publication_id": publication, "version": 1, "creator_principal_id": creator,
              "bindings": [{"input_id": b[0], "kind": b[1], "source_id": b[3], "source_revision_id": b[4], "source_digest": b[5]}
                           for b in planned]}
    existing = c.execute("SELECT publication_id::text,created_by::text FROM genui.saved_work WHERE organization_id=%s AND app_id=%s AND work_id=%s",
                         (org, app, work)).fetchone()
    if existing is not None:
        current = c.execute("""SELECT input_id::text,source_id::text,source_revision_id::text,source_digest::text FROM genui.work_bindings
              WHERE organization_id=%s AND app_id=%s AND work_id=%s AND kind='source' ORDER BY input_id""", (org, app, work)).fetchall()
        require(tuple(existing) == (publication, creator)
                and [tuple(r) for r in current] == [(b[0], b[3], b[4], b[5]) for b in planned if b[1] == "source"], "work_exists")
        c.commit()
        return dict(result, changed=False)
    c.execute("""INSERT INTO genui.saved_work(organization_id,app_id,work_id,publication_id,version,context,created_by)
          VALUES (%s,%s,%s,%s,1,%s,%s)""", (org, app, work, publication, context, creator))
    collections = {}
    for schema, version in c.execute("""SELECT schema_id::text,schema_version FROM genui.publication_record_schemas
          WHERE organization_id=%s AND app_id=%s AND publication_id=%s ORDER BY schema_id,schema_version""", (org, app, publication)).fetchall():
        collections[(schema, version)] = str(uuid.uuid4())
        c.execute("""INSERT INTO genui.record_collections(organization_id,app_id,work_id,publication_id,collection_id,schema_id,schema_version)
              VALUES (%s,%s,%s,%s,%s,%s,%s)""", (org, app, work, publication, collections[(schema, version)], schema, version))
    for input_id, kind, contract, source, source_revision, source_digest, schema, version in planned:
        if kind == "source":
            c.execute("""INSERT INTO genui.work_bindings(organization_id,app_id,work_id,publication_id,input_id,kind,contract_digest,
                  source_id,source_revision_id,source_digest) VALUES (%s,%s,%s,%s,%s,'source',%s,%s,%s,%s)""",
                      (org, app, work, publication, input_id, contract, source, source_revision, source_digest))
            c.execute("""INSERT INTO genui.work_source_dependencies(organization_id,app_id,work_id,input_id,source_id,source_revision_id,
                  source_digest) VALUES (%s,%s,%s,%s,%s,%s,%s)""", (org, app, work, input_id, source, source_revision, source_digest))
        else:
            require((schema, version) in collections, "binding_refused")
            c.execute("""INSERT INTO genui.work_bindings(organization_id,app_id,work_id,publication_id,input_id,kind,contract_digest,
                  collection_id,schema_id,schema_version,revision_policy) VALUES (%s,%s,%s,%s,%s,'records',%s,%s,%s,%s,'committed_snapshot')""",
                      (org, app, work, publication, input_id, contract, collections[(schema, version)], schema, version))
    event = append(c, org, "work.seeded", app=app, work=work, outcome=command_digest(
        b"forma:bound-work:v1\x00",
        {"app_id": app, "publication_id": publication, "work_id": work}))
    c.commit()
    return dict(result, changed=True, audit_event=event)


def seed_spend_review(c, args):
    """APP-076 G3: the Spend Review fixture bundle in a fixture organization (Northstar), through the
    operator seed itself.

    tenant_seed.make_bundle rewrites the retained edition's bundle onto the organization exactly
    as the seed does for the second fixture organization, and tenant_seed.seed writes the same rows
    with the same `ON CONFLICT DO NOTHING` then equality check, so a repeat is `changed: false` and a
    differing row refuses whole. Lock order: the organization FOR SHARE first (D7.1), then the
    seed's own writes under scope. D7.7: the organization's commit sequence (if backfilled) must
    stay ahead of every seeded record revision, else nothing is kept. A seed that inserts rows
    writes one `app.seeded` event.
    """
    import tenant_seed
    org = args.organization
    require(org in tenant_seed.ORGANIZATIONS, "organization_refused")
    try:
        bundle = tenant_seed.make_bundle("spend-review", org)
    except Exception:
        raise Refused("seed_bundle_refused") from None
    begin(c, org)
    lock_organization(c, org, active=True)
    # tenant_seed.seed proves the migration identity itself and takes the owner role for its writes.
    c.execute("RESET ROLE")
    changes = []
    try:
        tenant_seed.seed(c, [bundle], changes)
    except ValueError:
        raise Refused("seed_refused") from None
    c.execute("SET LOCAL ROLE genui_owner")
    c.execute("SELECT set_config('genui.organization_id',%s,true)", (org,))
    sequence = c.execute("SELECT next_commit_sequence FROM genui.organization_sequences WHERE organization_id=%s", (org,)).fetchone()
    highest = c.execute("SELECT coalesce(max(commit_sequence),0) FROM genui.internal_record_revisions WHERE organization_id=%s", (org,)).fetchone()[0]
    require(sequence is None or sequence[0] > highest, "commit_sequence_mismatch")
    d, pub, w, outcome = bundle["definition"], bundle["publication"], bundle["work"], bundle["outcome"]
    event = None
    if changes:
        event = append(c, org, "app.seeded", app=d["app_id"], work=w["work_id"], outcome=command_digest(
            b"forma:app-seed:v1\x00",
            {"app_id": d["app_id"], "edition": SEED_EDITION, "work_id": w["work_id"]}))
    c.commit()
    return {"organization_id": org, "label": "seeded definition", "edition": SEED_EDITION, "app_id": d["app_id"],
            "definition_revision_id": d["revision_id"], "definition_digest": d["digest"], "publication_id": pub["publication_id"],
            "work_id": w["work_id"], "collection_ids": [item["id"] for item in w["record_collections"]],
            "sources": [{"source_id": s["source_id"], "revision_id": s["revision_id"]} for s in bundle["sources"]],
            "seeded_record": {"record_id": outcome["record_id"], "version": outcome["record_version"]},
            "author_principal_id": bundle["context"]["principal_id"], "approver_principal_id": pub["approver_id"],
            "changed": bool(changes), "rows_inserted": len(changes), "audit_event": event}


def seed_library(c, args):
    """ADR-011 library (APP-094): every library bundle in a fixture organization, through the operator seed itself.

    Same transaction shape and rules as `seed_spend_review`: the organization FOR SHARE first
    (D7.1), every bundle validated before any write, `tenant_seed.seed` writing with its
    `ON CONFLICT DO NOTHING` then equality check (a repeat is `changed: false`; a differing row
    refuses whole), D7.7's sequence check, no audit event (D7.8 names no kind): this output is the
    record. The source bytes are not placed here: `library_sources.py build` writes them into
    the revision cache (or the deploy uploads them) under the digests these rows pin.
    """
    import tenant_seed
    org = args.organization
    require(org in tenant_seed.ORGANIZATIONS, "organization_refused")
    try:
        bundles = tenant_seed.make_library_bundles(org)
    except Exception:
        raise Refused("seed_bundle_refused") from None
    begin(c, org)
    lock_organization(c, org, active=True)
    c.execute("RESET ROLE")
    changes = []
    try:
        tenant_seed.seed(c, bundles, changes)
    except ValueError:
        raise Refused("seed_refused") from None
    c.execute("SET LOCAL ROLE genui_owner")
    c.execute("SELECT set_config('genui.organization_id',%s,true)", (org,))
    sequence = c.execute("SELECT next_commit_sequence FROM genui.organization_sequences WHERE organization_id=%s", (org,)).fetchone()
    highest = c.execute("SELECT coalesce(max(commit_sequence),0) FROM genui.internal_record_revisions WHERE organization_id=%s", (org,)).fetchone()[0]
    require(sequence is None or sequence[0] > highest, "commit_sequence_mismatch")
    c.commit()
    apps = []
    for b in bundles:
        d, pub, w, outcome = b["definition"], b["publication"], b["work"], b["outcome"]
        apps.append({"title": d["content"]["title"], "app_id": d["app_id"], "definition_revision_id": d["revision_id"], "definition_digest": d["digest"],
                     "publication_id": pub["publication_id"], "work_id": w["work_id"], "collection_ids": [item["id"] for item in w["record_collections"]],
                     "sources": [{"input_id": s["input_contract"]["id"], "source_id": s["source_id"], "revision_id": s["revision_id"],
                                  "normalized_digest": s["normalized_digest"], "row_count": s["row_count"]} for s in b["sources"]],
                     "seeded_record": {"record_id": outcome["record_id"], "version": outcome["record_version"]}})
    return {"organization_id": org, "label": "seeded definition", "edition": tenant_seed.LIBRARY_EDITION, "synthetic": True, "apps": apps,
            "author_principal_id": bundles[0]["context"]["principal_id"], "changed": bool(changes), "rows_inserted": len(changes), "audit_event": None}


def grant_library_access(c, args):
    """ADR-011 pitch (APP-093 debt 1, APP-095, APP-096): what a freshly invited beta member needs to retrieve
    and to generate on the canvas, as one idempotent operator action.

    The library seed (`seed_library`) grants only the fixture author, and the composer drafts a generated or
    adapted definition only on an app the member **owns** with `edit_definition` and `run` (ADR-007 D7.3:
    app creation and grants stay operator actions). This command, in one transaction under the D7.1 order
    (organization active FOR SHARE, the member active FOR UPDATE):

    - grants the member `discover` and `run` on every seeded library app of the organization (the catalog's
      entries that exist here), `record_read` (and `record_write` with `--record-write`) on each library app's
      seeded work, and `source_read` on every source those works bind, so `GET /v1/library` lists the whole
      library and the composer may instantiate any entry (`retrieved`);
    - with `--authoring-app <uuid>`, creates that app owned by the member (`--space`, default the library's
      space) when it does not exist, refuses an existing app owned by someone else, and grants the member
      `discover`, `edit_definition` and `run` on it, so the composer may draft, owner-publish and save
      (`adapted`, `generated`) and the member's canvas lists what it saved there.

    Every row is `ON CONFLICT DO NOTHING` and every inserted row is one `permission.granted` event on the
    operator chain (exactly `grant_permission`'s record, with the app id and, for a work row, the work id);
    a repeat inserts nothing and writes no event. Adding authority advances no epoch. Nothing here reads a
    secret or a value: identifiers only, as every operator subcommand.
    """
    import tenant_seed
    org, principal = args.organization, args.principal
    begin(c, org)
    epoch = lock_active_member(c, org, principal)
    catalog = tenant_seed.library_catalog()
    granted, library, space_of_library = [], [], None
    def grant(table, columns, values, app=None, work=None):
        placeholders = ",".join(["%s"] * len(values))
        if c.execute("INSERT INTO genui.%s(%s) VALUES (%s) ON CONFLICT DO NOTHING" % (table, ",".join(columns), placeholders), values).rowcount == 1:
            append(c, org, "permission.granted", actor=principal, app=app, work=work)
            granted.append({"table": table, "permission": values[-1], "app_id": app, "work_id": work})
    for entry in catalog["apps"]:
        app, work = entry["app_id"], entry["work_id"]
        row = c.execute("SELECT space_id::text FROM genui.apps WHERE organization_id=%s AND app_id=%s", (org, app)).fetchone()
        if row is None or c.execute("SELECT 1 FROM genui.saved_work WHERE organization_id=%s AND app_id=%s AND work_id=%s",
                                    (org, app, work)).fetchone() is None:
            continue
        space_of_library = space_of_library or row[0]
        sources = [r[0] for r in c.execute("""SELECT DISTINCT source_id::text FROM genui.work_bindings WHERE organization_id=%s AND app_id=%s
              AND work_id=%s AND kind='source' ORDER BY 1""", (org, app, work)).fetchall()]
        for permission in ("discover", "run"):
            grant("app_permissions", ("organization_id", "principal_id", "app_id", "permission"), (org, principal, app, permission), app=app)
        for permission in ("record_read",) + (("record_write",) if args.record_write else ()):
            grant("work_permissions", ("organization_id", "principal_id", "app_id", "work_id", "permission"), (org, principal, app, work, permission),
                  app=app, work=work)
        for source in sources:
            grant("source_permissions", ("organization_id", "principal_id", "source_id", "permission"), (org, principal, source, "source_read"))
        library.append({"library_id": entry["library_id"], "app_id": app, "work_id": work, "sources": sources})
    require(library, "library_not_seeded")
    authoring = None
    if args.authoring_app is not None:
        app = args.authoring_app
        owner = c.execute("SELECT owner_principal_id::text FROM genui.apps WHERE organization_id=%s AND app_id=%s", (org, app)).fetchone()
        created = False
        if owner is None:
            space = args.space or space_of_library
            require(c.execute("SELECT 1 FROM genui.spaces WHERE organization_id=%s AND space_id=%s", (org, space)).fetchone() is not None,
                    "space_unknown")
            c.execute("INSERT INTO genui.apps(organization_id,app_id,space_id,owner_principal_id) VALUES (%s,%s,%s,%s)", (org, app, space, principal))
            created = True
        else:
            require(owner[0] == principal, "app_owner_mismatch")
        # edit_definition and run: draft, owner-publish and save; discover: the works the composer
        # saves on it are listed on the member's canvas (openable_works needs discover on the app).
        for permission in ("discover", "edit_definition", "run"):
            grant("app_permissions", ("organization_id", "principal_id", "app_id", "permission"), (org, principal, app, permission), app=app)
        authoring = {"app_id": app, "created": created, "owner_principal_id": principal}
    c.commit()
    return {"organization_id": org, "principal_id": principal, "library_apps": library, "record_write": bool(args.record_write),
            "authoring_app": authoring, "granted": granted, "changed": bool(granted), "membership_epoch": epoch}


def verify(c, args):
    """SR10: recompute every chain of the organization in chain_sequence order; the tail equals the head."""
    import psycopg
    org = args.organization
    # Review m1: every head and event read shares one snapshot, so an admission
    # appended concurrently is either wholly visible or wholly absent; verify
    # writes and locks nothing.
    c.isolation_level = psycopg.IsolationLevel.REPEATABLE_READ
    c.read_only = True
    begin(c, org)
    lock_organization(c, org, lock=False)
    chains = {}
    for chain in CHAINS:
        head = c.execute("SELECT chain_sequence,head_hash FROM genui.audit_heads WHERE organization_id=%s AND writer_role=%s", (org, chain)).fetchone()
        require(head is not None, "audit_chain_not_provisioned")
        previous, sequence = genesis(org, chain), 1
        events = c.execute("""SELECT organization_id::text,event_id::text,writer_role,chain_sequence,kind,actor_principal_id::text,app_id::text,
              work_id::text,record_id::text,code_id::text,outcome_digest::text,occurred_at,previous_hash,hash FROM genui.audit_events
              WHERE organization_id=%s AND writer_role=%s ORDER BY chain_sequence""", (org, chain)).fetchall()
        names = ("organization_id", "event_id", "writer_role", "chain_sequence", "kind", "actor_principal_id", "app_id", "work_id",
                 "record_id", "code_id", "outcome_digest", "occurred_at", "previous_hash")
        for row in events:
            body = dict(zip(names, row[:13]))
            require(row[3] == sequence + 1 and row[12] == previous and body["occurred_at"].microsecond == 0, "audit_chain_mismatch")
            body["occurred_at"] = timestamp(body["occurred_at"])
            computed = event_hash(previous, body)
            require(computed == row[13], "audit_chain_mismatch")
            previous, sequence = computed, row[3]
        require(head == (sequence, previous), "audit_chain_mismatch")
        chains[chain] = {"events": len(events), "head_sequence": sequence}
    # Review m5: the dropped code_redemptions.audit_event_id foreign key is
    # covered here: every redemption names its own admission.redeemed event.
    orphans = c.execute("""SELECT count(*) FROM genui.code_redemptions d WHERE d.organization_id=%s AND NOT EXISTS (
          SELECT 1 FROM genui.audit_events e WHERE e.organization_id=d.organization_id AND e.event_id=d.audit_event_id
          AND e.writer_role='admission' AND e.kind='admission.redeemed' AND e.code_id=d.code_id
          AND e.actor_principal_id=d.principal_id AND e.outcome_digest=d.payload_digest)""", (org,)).fetchone()[0]
    require(orphans == 0, "redemption_audit_mismatch")
    # APP-013 (0007): command_outcomes.audit_event_id carries no foreign key
    # (D7.8); every outcome names its own command.committed event with the
    # record and the payload digest, and the organization's sequence row is
    # ahead of every committed revision (D7.7).
    outcomes = c.execute("""SELECT count(*), count(*) FILTER (WHERE NOT EXISTS (
          SELECT 1 FROM genui.audit_events e WHERE e.organization_id=o.organization_id AND e.event_id=o.audit_event_id
          AND e.writer_role='data' AND e.kind='command.committed' AND e.record_id=o.record_id AND e.work_id=o.work_id
          AND e.actor_principal_id=o.principal_id AND e.outcome_digest=o.payload_digest))
          FROM genui.command_outcomes o WHERE o.organization_id=%s""", (org,)).fetchone()
    require(outcomes[1] == 0, "command_audit_mismatch")
    sequence = c.execute("SELECT next_commit_sequence FROM genui.organization_sequences WHERE organization_id=%s", (org,)).fetchone()
    highest = c.execute("SELECT coalesce(max(commit_sequence),0) FROM genui.internal_record_revisions WHERE organization_id=%s", (org,)).fetchone()[0]
    require(sequence is None or sequence[0] > highest, "commit_sequence_mismatch")
    c.commit()
    return {"organization_id": org, "verified": True, "chains": chains, "command_outcomes": outcomes[0],
            "next_commit_sequence": None if sequence is None else sequence[0]}


# --- provider invitation operations (APP-073 acceptance 6 and 7) -------------------
#
# State machine of genui.provider_invitations (0003): a `create` row is written
# `pending` in the code's own transaction; a `revoke` row is written `pending`
# when the code is revoked, or when reconcile finds the code expired or
# exhausted, or when a create proves unusable. Each remote call runs while its
# row is held FOR UPDATE (SKIP LOCKED everywhere else), and its outcome is
# recorded in the same short transaction. A create moves once to `confirmed`
# (with the remote id), `failed` (definitively not created) or `unknown`; it is
# never sent again. Reconcile judges pending/unknown creates only by inspecting
# the provider's invitation list, and only once they are older than the grace
# period. Revocation is idempotent upstream, so pending/unknown/failed revokes
# are simply sent again. Provider operation state is not an audit event: D7.8's
# operator kinds are closed and name none (review m8: needs an ADR-007 amendment
# and a migration).
#
# `updated_at` of a pending create is its send deadline once create_remote has
# recorded it (committed before the request leaves); after an outcome it is the
# outcome's time. Either way no request for the row reaches the provider after
# it, which bounds reconcile's attribution window above (review M1).

def _rollback(c):
    try:
        c.rollback()
    except Exception:
        pass


def _close(c):
    """Every command commits its own work; whatever is left open is discarded."""
    _rollback(c)
    try:
        c.close()
    except Exception:
        pass


def record_revocations(c, org, code_id, lock=True):
    """One pending `revoke` per non-failed create of the code, unless one exists; (invitation, tenant) pairs.

    Every writer of revoke rows holds the code row FOR UPDATE first (D7.1 order:
    organization FOR SHARE, then the code), so NOT EXISTS cannot race."""
    if lock:
        lock_code(c, org, code_id)
    return [(r[0], r[1]) for r in c.execute("""INSERT INTO genui.provider_invitations(organization_id,invitation_id,issuer,provider_tenant_id,
          remote_invitation_id,intended_email_digest,provider_role,delivery_mode,operation,state,code_id,created_at,updated_at)
          SELECT organization_id,gen_random_uuid(),issuer,provider_tenant_id,remote_invitation_id,intended_email_digest,provider_role,
          delivery_mode,'revoke','pending',code_id,now(),now() FROM genui.provider_invitations p
          WHERE p.organization_id=%s AND p.code_id=%s AND p.operation='create' AND p.state<>'failed'
          AND NOT EXISTS (SELECT 1 FROM genui.provider_invitations r WHERE r.organization_id=p.organization_id AND r.code_id=p.code_id
                          AND r.operation='revoke')
          RETURNING invitation_id::text,provider_tenant_id""", (org, code_id)).fetchall()]


# ADR-003 amendment 2026-10-30: every change to the environment's capability secret is a
# read and a whole-map PutSecretValue, so operator commands that change it take this
# transaction-scoped advisory lock first (one per database, so one per environment). Only
# create_remote takes it while holding rows. Since APP-084, a holder may also take the
# operator audit head (`note_invitation` -> `append`, audit_heads FOR UPDATE) under it; no
# path takes this lock while already holding that head, so it still adds no wait cycle to
# D7.1's order (APP-084 review). The pair keeps runtime.py's lock class.
CAPABILITY_LOCK = (1819409017, 74)


def capability_lock(c):
    c.execute("SELECT pg_catalog.pg_advisory_xact_lock(%s, %s)", CAPABILITY_LOCK)


def destroy_code_capabilities(c, org, code_id, store):
    """Revocation ends the code's capabilities in the secret first, whatever the provider answers."""
    begin(c, org)
    invitations = [r[0] for r in c.execute("""SELECT invitation_id::text FROM genui.provider_invitations
          WHERE organization_id=%s AND code_id=%s AND operation='create'""", (org, code_id)).fetchall()]
    capability_lock(c)
    removed = store.remove([(org, invitation) for invitation in invitations])
    c.commit()
    return removed


def stored_capabilities(store):
    """A snapshot of the secret's map, or None when it cannot be read (fixed reasons only)."""
    try:
        return store.read()
    except Refused:
        return None


def operation_result(invitation_id, operation, state, remote, detail, **extra):
    return dict({"invitation_id": invitation_id, "operation": operation, "state": state, "remote_invitation_id": remote,
                 "detail": detail}, **extra)


def open_revocations(c, org, code_id):
    """The code's revoke rows that still need a remote call."""
    begin(c, org)
    rows = [r[0] for r in c.execute("""SELECT invitation_id::text FROM genui.provider_invitations WHERE organization_id=%s AND code_id=%s
          AND operation='revoke' AND state IN ('pending','unknown','failed') ORDER BY created_at,invitation_id""", (org, code_id)).fetchall()]
    c.commit()
    return rows


def create_remote(c, org, invitation_id, code_id, email, role, client):
    """Record the send deadline, send the one create while holding the row, record the outcome.

    Review M1: the deadline (`updated_at` of a pending create, committed before anything is
    sent) closes reconcile's attribution window above: no request for this row can reach the
    provider after it. Review m1: the outcome transaction locks the code (D7.1: organization,
    then the code) and writes the capability only if the code can still admit and no
    revocation is recorded; otherwise the invitation is revoked at once. It takes those locks
    while holding its own invitation row, outside D7.1's stated order: no writer holds a code
    row and then waits on a create row, so there is no wait cycle (review n7). Review m5:
    nothing after the outcome's COMMIT can stop the committed code from being printed."""
    limits = provider.PROVIDER_DEFAULTS
    store = client.config.capability_store
    margin = limits["create_send_margin_seconds"]
    try:
        begin(c, org)
        held = c.execute("""SELECT 1 FROM genui.provider_invitations WHERE organization_id=%s AND invitation_id=%s
              AND operation='create' AND state='pending' AND updated_at=created_at FOR UPDATE SKIP LOCKED""", (org, invitation_id)).fetchone()
        if held is None:
            _rollback(c)
            return operation_result(invitation_id, "create", "pending", None, "busy", capability_stored=False)
        started = time.monotonic()
        # The request's own deadline starts within `margin` of `started`, so it ends before this one.
        c.execute("""UPDATE genui.provider_invitations SET updated_at=clock_timestamp()+make_interval(secs=>%s)
              WHERE organization_id=%s AND invitation_id=%s""", (limits["request_deadline_seconds"] + margin, org, invitation_id))
        c.commit()
        begin(c, org)
        held = c.execute("""SELECT 1 FROM genui.provider_invitations WHERE organization_id=%s AND invitation_id=%s
              AND operation='create' AND state='pending' FOR UPDATE SKIP LOCKED""", (org, invitation_id)).fetchone()
        if held is None:
            _rollback(c)
            return operation_result(invitation_id, "create", "pending", None, "busy", capability_stored=False)
        if time.monotonic() - started > margin:
            # Too late to fit inside the recorded deadline: never sent, so definitively not created.
            c.execute("""UPDATE genui.provider_invitations SET state='failed',updated_at=clock_timestamp()
                  WHERE organization_id=%s AND invitation_id=%s""", (org, invitation_id))
            note_invitation(c, org, "provider.invitation.created", code_id, "create", "pending", "failed", None, "send_window_passed")
            c.commit()
            return operation_result(invitation_id, "create", "failed", None, "send_window_passed", capability_stored=False)
        outcome = client.create(email, role)
        status, live, _ = lock_code(c, org, code_id)
        revoking = c.execute("""SELECT count(*) FROM genui.provider_invitations WHERE organization_id=%s AND code_id=%s
              AND operation='revoke'""", (org, code_id)).fetchone()[0]
        stored, detail = False, outcome.detail
        if outcome.usable and not (status == "active" and live and revoking == 0):
            detail = "code_no_longer_usable"  # revoked, expired or exhausted while the create was in flight
        elif outcome.usable:
            # The secret's entry precedes the database update: a crash in between
            # leaves a pending row that reconcile confirms from the entry. It records
            # the code's stored digest so the service's invitation entry (APP-074)
            # can find this capability for a validated code. A refused or ambiguous
            # write is not stored: the invitation is revoked below, and reconcile's
            # sweep removes an entry that the ambiguous write did make.
            digest = c.execute("SELECT code_digest FROM genui.access_codes WHERE organization_id=%s AND code_id=%s",
                               (org, code_id)).fetchone()[0]
            capability_lock(c)
            try:
                store.add(org, invitation_id, outcome.remote_id, outcome.token, timestamp(outcome.expires_at), code_digest=digest)
                stored = True
            except Refused:
                detail = "capability_unwritable"
        c.execute("""UPDATE genui.provider_invitations SET state=%s,remote_invitation_id=%s,updated_at=clock_timestamp()
              WHERE organization_id=%s AND invitation_id=%s""", (outcome.state, outcome.remote_id, org, invitation_id))
        if outcome.state == "confirmed" and not stored:
            # It exists remotely but can never be handed off: record its revocation
            # (unless the code's revocation already is); the operator revokes or keeps the code.
            record_revocations(c, org, code_id, lock=False)  # the code row is already held
        note_invitation(c, org, "provider.invitation.created", code_id, "create", "pending", outcome.state, outcome.remote_id, detail)
        c.commit()
    except Exception:
        _rollback(c)
        snapshot = stored_capabilities(store)
        return operation_result(invitation_id, "create", "pending", None, "outcome_unrecorded",
                                capability_stored=None if snapshot is None else provider.capability_present(snapshot, org, invitation_id))
    result = operation_result(invitation_id, "create", outcome.state, outcome.remote_id, detail, capability_stored=stored)
    if outcome.provider_error:
        result["provider_error"] = outcome.provider_error
    if outcome.state == "confirmed" and not stored:
        try:
            sent = [process_revoke(c, org, revocation, client) for revocation in open_revocations(c, org, code_id)]
            result["revocation"] = sent[0] if sent else operation_result(None, "revoke", None, outcome.remote_id, "settled")
        except Exception:
            # The revocation row is committed; reconcile sends it.
            _rollback(c)
            result["revocation"] = operation_result(None, "revoke", "pending", outcome.remote_id, "provider_phase_incomplete")
    return result


def process_revoke(c, org, invitation_id, client):
    """Send (again) the revocation of one revoke row's remote invitation while holding the row."""
    begin(c, org)
    row = c.execute("""SELECT state,code_id::text FROM genui.provider_invitations WHERE organization_id=%s AND invitation_id=%s
          AND operation='revoke' AND state IN ('pending','unknown','failed') FOR UPDATE SKIP LOCKED""", (org, invitation_id)).fetchone()
    if row is None:
        state = c.execute("""SELECT state FROM genui.provider_invitations WHERE organization_id=%s AND invitation_id=%s""",
                          (org, invitation_id)).fetchone()
        c.commit()
        return operation_result(invitation_id, "revoke", state[0] if state else None, None, "busy" if state and state[0] != "confirmed" else "settled")
    state_before, code_id = row
    create = c.execute("""SELECT state,remote_invitation_id FROM genui.provider_invitations WHERE organization_id=%s AND code_id=%s
          AND operation='create'""", (org, code_id)).fetchone()
    if create is None or create[0] == "failed":
        c.execute("""UPDATE genui.provider_invitations SET state='confirmed',detail='nothing_to_revoke',updated_at=now()
              WHERE organization_id=%s AND invitation_id=%s""", (org, invitation_id))
        note_invitation(c, org, "provider.invitation.revoked", code_id, "revoke", state_before, "confirmed", None, "nothing_to_revoke")
        c.commit()
        return operation_result(invitation_id, "revoke", "confirmed", None, "nothing_to_revoke")
    if create[0] != "confirmed":
        c.commit()
        return operation_result(invitation_id, "revoke", state_before, None, "awaiting_create_reconciliation")
    try:
        outcome = client.revoke(create[1])
    except Refused:
        _rollback(c)
        return operation_result(invitation_id, "revoke", state_before, create[1], "provider_contract_mismatch")
    c.execute("""UPDATE genui.provider_invitations SET state=%s,remote_invitation_id=%s,detail=%s,updated_at=now()
          WHERE organization_id=%s AND invitation_id=%s""", (outcome.state, create[1], outcome.detail, org, invitation_id))
    note_invitation(c, org, "provider.invitation.revoked", code_id, "revoke", state_before, outcome.state, create[1], outcome.detail)
    c.commit()
    result = operation_result(invitation_id, "revoke", outcome.state, create[1], outcome.detail)
    if outcome.provider_error:
        result["provider_error"] = outcome.provider_error
    return result


def inspect(scan, client, not_before):
    """The provider's invitations created at or after `not_before`: one list scan per reconcile,
    repeated only when an older bound is needed. None once the scan has failed."""
    if "error" in scan:
        return None
    if "invites" in scan and scan["not_before"] <= not_before:
        return scan["invites"]
    not_before = min(not_before, scan.get("want", not_before))
    try:
        scan["invites"], scan["not_before"] = client.scan(not_before), not_before
    except Refused as refusal:
        scan["error"] = str(refusal)
        return None
    return scan["invites"]


def judge_creates(c, org, client, tenant, scan):
    """Settle pending/unknown creates past the grace; never by creating again (review M1, m2, m3).

    Every held row is judged together, while held (FOR UPDATE SKIP LOCKED), under reconcile's
    tenant guard:
    1. a row whose capability file exists takes its remote id from the file, which was
       written from a 201 that met the contract (M1(d));
    2. a row whose recorded deadline is more than the provider's invitation lifetime (72 h,
       GenUI never sends `expires_in_hours`, gatewasm management.rs:1715) plus the skew in the
       past is closed `failed` / `expired_unconfirmed`: nothing it made can still be pending (m3);
    3. otherwise only the provider's list decides. A remote invitation is eligible when no
       operation already holds its id and it was created through the management API
       (`invited_by_user_id` null, M1(c)). Each unresolved create of the tenant has a window
       [created_at - skew, deadline + skew], where the deadline is `updated_at` (the send
       deadline or the recorded outcome) and is open above only for a create not held here that
       has not recorded one yet. A row is `confirmed` with the one eligible invitation in its
       window only if no other unresolved create's window holds that invitation (one-to-one,
       M1(a)); `failed` (`not_found`) if its window holds none; otherwise it stays as it was
       (`ambiguous_remote_match`).
    A create confirmed without its capability can never be handed off, so its revocation is
    recorded at once (m2), and sent with the other revocations."""
    limits = provider.PROVIDER_DEFAULTS
    skew = datetime.timedelta(seconds=limits["reconcile_clock_skew_seconds"])
    lifetime = limits["provider_invitation_hours_default"] * 3600 + limits["reconcile_clock_skew_seconds"]
    store = client.config.capability_store
    begin(c, org)
    held = c.execute("""SELECT invitation_id::text,state,intended_email_digest,provider_role,created_at,updated_at,code_id::text,
          updated_at<=now()-make_interval(secs=>%s) FROM genui.provider_invitations
          WHERE organization_id=%s AND provider_tenant_id=%s AND operation='create' AND state IN ('pending','unknown')
          AND updated_at<=now()-make_interval(secs=>%s) ORDER BY created_at,invitation_id LIMIT %s FOR UPDATE SKIP LOCKED""",
                     (lifetime, org, tenant, limits["reconcile_grace_seconds"], limits["reconcile_operations_max"])).fetchall()
    if not held:
        _rollback(c)
        return []
    known = {r[0] for r in c.execute("""SELECT remote_invitation_id FROM genui.provider_invitations
          WHERE organization_id=%s AND remote_invitation_id IS NOT NULL""", (org,)).fetchall()}
    decided, waiting = {}, {}
    # One read of the secret serves the whole judgment; unreadable, nothing is judged from it
    # and the rows wait for the next run.
    snapshot = stored_capabilities(store)
    if snapshot is None:
        _rollback(c)
        return [operation_result(r[0], "create", r[1], None, "capability_secret_unavailable", state_before=r[1], capability_stored=None)
                for r in held]
    for invitation, _, _, _, _, _, _, lapsed in held:
        record = provider.capability_record(snapshot, org, invitation)
        if record is not None:
            decided[invitation] = ("confirmed", record["remote_invitation_id"], "capability_record")
            known.add(record["remote_invitation_id"])
        elif lapsed:
            decided[invitation] = ("failed", None, "expired_unconfirmed")
    rest = [r for r in held if r[0] not in decided]
    if rest:
        invites = inspect(scan, client, min(r[4] for r in rest) - skew)
        if invites is None:
            waiting = {r[0]: scan["error"] for r in rest}
        else:
            held_ids = {r[0] for r in held}
            unresolved = [u for u in c.execute("""SELECT invitation_id::text,intended_email_digest,provider_role,created_at,updated_at
                  FROM genui.provider_invitations WHERE organization_id=%s AND provider_tenant_id=%s AND operation='create'
                  AND state IN ('pending','unknown')""", (org, tenant)).fetchall() if u[0] not in decided]

            def holds(row, invite):
                upper = row[4] + skew if row[0] in held_ids or row[4] != row[3] else None
                return (email_digest(invite.email) == row[1] and invite.role_name == row[2] and invite.created_at >= row[3] - skew
                        and (upper is None or invite.created_at <= upper))
            eligible = [i for i in invites if i.remote_id not in known and i.invited_by is None]
            for row in rest:
                matches = [i for i in eligible if holds((row[0],) + row[2:6], i)]
                if not matches:
                    decided[row[0]] = ("failed", None, "not_found")
                elif len(matches) == 1 and [u[0] for u in unresolved if holds(u, matches[0])] == [row[0]]:
                    decided[row[0]] = ("confirmed", matches[0].remote_id, "found")
                else:
                    waiting[row[0]] = "ambiguous_remote_match"
    held_by = {row[0]: row for row in held}
    for invitation, (state, remote, detail) in decided.items():
        row = held_by[invitation]
        c.execute("""UPDATE genui.provider_invitations SET state=%s,remote_invitation_id=%s,updated_at=now()
              WHERE organization_id=%s AND invitation_id=%s""", (state, remote, org, invitation))
        note_invitation(c, org, "provider.invitation.reconciled", row[6], "create", row[1], state, remote, detail)
    c.commit()
    entries, unusable = [], []
    for invitation, state_before, _, _, _, _, code_id, _ in held:
        if invitation in waiting:
            entries.append(operation_result(invitation, "create", state_before, None, waiting[invitation], state_before=state_before,
                                            capability_stored=False))
            continue
        state, remote, detail = decided[invitation]
        stored = state == "confirmed" and provider.capability_present(snapshot, org, invitation)
        if state == "confirmed" and not stored:
            unusable.append(code_id)
        entries.append(operation_result(invitation, "create", state, remote, detail, state_before=state_before, capability_stored=stored))
    for code_id in unusable:
        begin(c, org)
        record_revocations(c, org, code_id)
        c.commit()
    return entries


def ended_remotely(c, org, client, tenant, scan):
    """Review m7: confirmed invitations of codes that can still admit, which fAuth already ended.

    Revoked (another create for the address, the console) or expired (its sweeper) upstream, or
    older than the provider lifetime: the revocation is recorded `confirmed` (no pending
    invitation with that id remains, the same postcondition as a 404 on revoke) and the
    capability ends. Accepted (the invitee registered): the token is spent, so the capability
    ends; the ledger keeps the confirmed create."""
    limits = provider.PROVIDER_DEFAULTS
    skew = datetime.timedelta(seconds=limits["reconcile_clock_skew_seconds"])
    lifetime = limits["provider_invitation_hours_default"] * 3600 + limits["reconcile_clock_skew_seconds"]
    store = client.config.capability_store
    begin(c, org)
    rows = c.execute("""SELECT p.invitation_id::text,p.code_id::text,p.remote_invitation_id,p.created_at,
          p.updated_at<=now()-make_interval(secs=>%s) FROM genui.provider_invitations p JOIN genui.access_codes a
          ON a.organization_id=p.organization_id AND a.code_id=p.code_id
          WHERE p.organization_id=%s AND p.provider_tenant_id=%s AND p.operation='create' AND p.state='confirmed'
          AND p.remote_invitation_id IS NOT NULL AND a.status='active' AND a.expires_at>now()
          AND NOT EXISTS (SELECT 1 FROM genui.provider_invitations r WHERE r.organization_id=p.organization_id
                          AND r.code_id=p.code_id AND r.operation='revoke')
          ORDER BY p.created_at,p.invitation_id LIMIT %s""", (lifetime, org, tenant, limits["reconcile_operations_max"])).fetchall()
    c.commit()
    ended, spent = {}, []
    recent = [r for r in rows if not r[4]]
    invites = inspect(scan, client, min(r[3] for r in recent) - skew) if recent else []
    statuses = {i.remote_id: i.status for i in invites or []}
    for invitation, code_id, remote, _, lapsed in rows:
        if lapsed:
            ended[invitation] = (code_id, remote, "provider_lifetime_ended")
        elif statuses.get(remote) in ("revoked", "expired"):
            ended[invitation] = (code_id, remote, "remote_" + statuses[remote])
        elif statuses.get(remote) == "accepted":
            spent.append((invitation, remote))
    entries = []
    for invitation, (code_id, remote, detail) in ended.items():
        begin(c, org)
        recorded = record_revocations(c, org, code_id)
        for revocation, _ in recorded:
            c.execute("""UPDATE genui.provider_invitations SET state='confirmed',detail=%s,updated_at=now()
                  WHERE organization_id=%s AND invitation_id=%s""", (detail, org, revocation))
            note_invitation(c, org, "provider.invitation.revoked", code_id, "revoke", "pending", "confirmed", remote, detail)
        c.commit()
        entries += [operation_result(revocation, "revoke", "confirmed", remote, detail, state_before=None) for revocation, _ in recorded]
    # Every ended or spent capability leaves the secret in one write.
    removing = [invitation for invitation in ended] + [invitation for invitation, _ in spent]
    destroyed, gone = 0, set()
    if removing:
        begin(c, org)
        capability_lock(c)
        try:
            current = store.read()
            gone = {invitation for invitation in removing if provider.capability_present(current, org, invitation)}
            destroyed = store.remove([(org, invitation) for invitation in gone])
        except Refused:
            gone = set()  # the next reconcile's sweep removes them; the code side already refuses
        c.commit()
    for invitation, remote in spent:
        if invitation in gone:
            entries.append(operation_result(invitation, "create", "confirmed", remote, "remote_accepted", state_before="confirmed",
                                            capability_stored=False))
    return entries, destroyed


def sweep_capabilities(c, org, store):
    """End every capability of this organization in the secret that can no longer be handed off:
    its code is revoked, expired or exhausted, a revocation is recorded, its create failed or is
    unknown to the ledger, or the provider's own invitation expiry has passed. One write at most,
    under the capability lock."""
    begin(c, org)
    capability_lock(c)
    now, ending = datetime.datetime.now(datetime.timezone.utc), []
    current = store.read()
    for invitation in provider.capability_invitations(current, org):
        row = c.execute("""SELECT p.state<>'failed' AND a.status='active' AND a.expires_at>now() AND NOT EXISTS (
              SELECT 1 FROM genui.provider_invitations r WHERE r.organization_id=p.organization_id AND r.code_id=p.code_id
              AND r.operation='revoke') FROM genui.provider_invitations p JOIN genui.access_codes a
              ON a.organization_id=p.organization_id AND a.code_id=p.code_id
              WHERE p.organization_id=%s AND p.invitation_id=%s AND p.operation='create'""", (org, invitation)).fetchone()
        expiry = provider.capability_expiry(current, org, invitation)
        if not (row == (True,) and expiry is not None and expiry > now):
            ending.append((org, invitation))
    destroyed = store.remove(ending)
    c.commit()
    return destroyed


def reconcile_guard(org):
    """Review M1(b): one reconcile at a time per organization and its provider tenant.

    A second connection, after the same identity and catalog proof, holds the organization's
    provider_tenant_bindings rows FOR NO KEY UPDATE NOWAIT for the whole run. That conflicts
    with another reconcile's guard and with `issue`'s FOR UPDATE of the binding (which then
    refuses `provider_tenant_busy`), but not with the FOR KEY SHARE that foreign-key checks
    take (pending admissions and invitation rows reference the binding), so admission and this
    run's own writes proceed. NOWAIT: the guard never waits, so it is in no wait cycle."""
    import psycopg
    guard = connect()
    try:
        begin(guard, org)
        guard.execute("SELECT 1 FROM genui.provider_tenant_bindings WHERE organization_id=%s FOR NO KEY UPDATE NOWAIT", (org,)).fetchall()
    except psycopg.errors.LockNotAvailable:
        _close(guard)
        raise Refused("reconcile_in_progress") from None
    except BaseException:
        _close(guard)
        raise
    return guard


def reconcile(c, args):
    guard = reconcile_guard(args.organization)
    try:
        return _reconcile(c, args.organization, args.provider_config)
    finally:
        _close(guard)


def _reconcile(c, org, config):
    limits = provider.PROVIDER_DEFAULTS
    client = provider.Client(config)
    # 1. Propagate code expiry, exhaustion and any revocation without a recorded
    #    remote revocation (D7.1 order: organization FOR SHARE, then the codes).
    begin(c, org)
    lock_organization(c, org)
    codes = c.execute("""SELECT a.code_id::text FROM genui.access_codes a WHERE a.organization_id=%s
          AND (a.status<>'active' OR a.expires_at<=now())
          AND EXISTS (SELECT 1 FROM genui.provider_invitations p WHERE p.organization_id=a.organization_id AND p.code_id=a.code_id
                      AND p.operation='create' AND p.state<>'failed')
          AND NOT EXISTS (SELECT 1 FROM genui.provider_invitations p WHERE p.organization_id=a.organization_id AND p.code_id=a.code_id
                          AND p.operation='revoke')
          ORDER BY a.code_id LIMIT %s FOR UPDATE OF a""", (org, limits["reconcile_operations_max"])).fetchall()
    recorded = sum(len(record_revocations(c, org, code, lock=False)) for (code,) in codes)
    c.commit()
    # 2. End capabilities in the secret before any provider call (ADR-003 amendment 2026-10-30).
    try:
        destroyed, capability_phase = sweep_capabilities(c, org, config.capability_store), "completed"
    except Refused as refusal:
        _rollback(c)
        destroyed, capability_phase = 0, str(refusal)
    # 3. Inventory: what needs the provider.
    begin(c, org)
    # Operations past the provider lifetime are settled without inspection, so they never widen the scan.
    lifetime = limits["provider_invitation_hours_default"] * 3600 + limits["reconcile_clock_skew_seconds"]
    creates = c.execute("""SELECT provider_tenant_id,updated_at<=now()-make_interval(secs=>%s),created_at,
          updated_at<=now()-make_interval(secs=>%s) FROM genui.provider_invitations
          WHERE organization_id=%s AND operation='create' AND state IN ('pending','unknown') ORDER BY created_at,invitation_id LIMIT %s""",
                        (limits["reconcile_grace_seconds"], lifetime, org, limits["reconcile_operations_max"] + 1)).fetchall()
    revokes = c.execute("""SELECT count(*) FROM genui.provider_invitations WHERE organization_id=%s AND operation='revoke'
          AND state IN ('pending','unknown','failed')""", (org,)).fetchone()[0]
    live, recent = c.execute("""SELECT count(*),min(p.created_at) FILTER (WHERE p.updated_at>now()-make_interval(secs=>%s))
          FROM genui.provider_invitations p JOIN genui.access_codes a
          ON a.organization_id=p.organization_id AND a.code_id=p.code_id WHERE p.organization_id=%s AND p.operation='create'
          AND p.state='confirmed' AND a.status='active' AND a.expires_at>now() AND NOT EXISTS (SELECT 1 FROM genui.provider_invitations r
          WHERE r.organization_id=p.organization_id AND r.code_id=p.code_id AND r.operation='revoke')""", (lifetime, org)).fetchone()
    c.commit()
    truncated = len(creates) > limits["reconcile_operations_max"] or revokes > limits["reconcile_operations_max"]
    creates = creates[:limits["reconcile_operations_max"]]
    result = {"organization_id": org, "revocations_recorded": recorded, "capabilities_destroyed": destroyed, "operations": [],
              "deferred": sum(1 for r in creates if not r[1]), "truncated": truncated, "provider_phase": "completed",
              "capability_store": "secrets_manager", "capability_phase": capability_phase}
    ready = [r for r in creates if r[1]]
    if not ready and not revokes and not live:
        return result
    try:
        tenant = client.tenant()
    except Refused as refusal:
        result["provider_phase"] = str(refusal)
        result["deferred"] += len(ready)
        return result
    skew = datetime.timedelta(seconds=limits["reconcile_clock_skew_seconds"])
    bounds = [r[2] for r in ready if r[0] == tenant and not r[3]] + ([recent] if recent is not None else [])
    scan = {"want": min(bounds) - skew} if bounds else {}
    # 4. Creates first, so a revocation can follow a confirmed create.
    judged = judge_creates(c, org, client, tenant, scan)
    result["operations"] += judged
    result["deferred"] += max(0, len(ready) - len(judged))
    # 5. Confirmed invitations the provider already ended (review m7).
    ended, swept = ended_remotely(c, org, client, tenant, scan)
    result["operations"] += ended
    result["capabilities_destroyed"] += swept
    # 6. Revocations (idempotent upstream), including those recorded above.
    begin(c, org)
    rows = c.execute("""SELECT invitation_id::text,provider_tenant_id,state FROM genui.provider_invitations
          WHERE organization_id=%s AND operation='revoke' AND state IN ('pending','unknown','failed')
          ORDER BY created_at,invitation_id LIMIT %s""", (org, limits["reconcile_operations_max"])).fetchall()
    c.commit()
    for invitation, provider_tenant, state_before in rows:
        if provider_tenant != tenant:
            result["deferred"] += 1
            continue
        entry = process_revoke(c, org, invitation, client)
        if entry["detail"] in ("busy", "settled"):
            result["deferred"] += 1
        else:
            result["operations"].append(dict(entry, state_before=state_before))
    if "error" in scan:
        result["provider_phase"] = scan["error"]
    return result


# --- sign-in handles (ADR-006 §handle; D7.2, D7.19; APP-009) ----------------------
#
# A handle is 16 CSPRNG bytes shown as 26 lowercase base32 characters; only its
# domain-separated digest is stored, in genui_private.handle_index. It is
# non-secret routing (it appears in https://beta.getforma.dev/signin/{handle}
# and in fAuth's client return_entry_url) and grants nothing. Every handle
# operation locks the organization FOR SHARE and then the organization's
# operator audit head FOR UPDATE, which serializes handle changes per
# organization, and appends one `handle.rotated` event (D7.8's only handle kind).

def live_handles(c, org):
    return c.execute("""SELECT count(*) FROM genui_private.handle_index WHERE organization_id=%s
          AND (retired_at IS NULL OR retired_at>now())""", (org,)).fetchone()[0]


def lock_handles(c, org):
    lock_organization(c, org, active=True)
    require(c.execute("SELECT 1 FROM genui.audit_heads WHERE organization_id=%s AND writer_role='operator' FOR UPDATE",
                      (org,)).fetchone() is not None, "audit_chain_not_provisioned")


def add_handle(c, org, raw):
    raw = raw if raw is not None else secrets.token_bytes(DEFAULTS["handle_bytes"])
    require(c.execute("SELECT count(*) FROM genui_private.handle_index WHERE handle_digest=%s",
                      (handle_digest(raw),)).fetchone() == (0,), "handle_taken")
    c.execute("INSERT INTO genui_private.handle_index(handle_digest,organization_id,retired_at) VALUES (%s,%s,NULL)",
              (handle_digest(raw), org))
    append(c, org, "handle.rotated")
    return raw


def issue_handle(c, args):
    """The first live handle of an organization that has none (one created before
    handles existed, such as the two fixture organizations). `--handle` installs an
    exact, already-issued handle, so one routing value can be registered with fAuth
    once and installed in each environment; otherwise a fresh handle is drawn."""
    org = args.organization
    begin(c, org)
    # D7.1 order: the organization FOR SHARE, then the index claim, then the operator
    # audit head that lock_handles takes (APP-084 review).
    lock_organization(c, org, active=True)
    claim_provider_tenants(c, org)
    lock_handles(c, org)
    require(live_handles(c, org) == 0, "handle_exists")
    raw = add_handle(c, org, args.raw_handle)
    c.commit()
    return {"organization_id": org, "handle": encode_handle(raw), "live_handles": 1}


def rotate_handle(c, args):
    """Rotation step 1: a new live handle beside the current one; both route
    until FormaStack re-registers return_entry_url and `retire-handle` runs."""
    org = args.organization
    begin(c, org)
    lock_handles(c, org)
    live = live_handles(c, org)
    require(live == 1, "handle_missing" if live == 0 else "rotation_in_progress")
    raw = add_handle(c, org, args.raw_handle)
    c.commit()
    return {"organization_id": org, "handle": encode_handle(raw), "live_handles": 2}


def retire_handle(c, args):
    """Rotation step 2: the named handle stops routing; never the last live one."""
    org = args.organization
    begin(c, org)
    lock_handles(c, org)
    row = c.execute("""SELECT organization_id::text,retired_at IS NULL OR retired_at>now() FROM genui_private.handle_index
          WHERE handle_digest=%s FOR UPDATE""", (handle_digest(args.raw_handle),)).fetchone()
    require(row is not None and row[0] == org, "handle_unknown")
    require(row[1], "handle_retired")
    live = live_handles(c, org)
    require(live >= 2, "last_live_handle")
    c.execute("UPDATE genui_private.handle_index SET retired_at=now() WHERE handle_digest=%s", (handle_digest(args.raw_handle),))
    append(c, org, "handle.rotated")
    c.commit()
    return {"organization_id": org, "retired": True, "live_handles": live - 1}


COMMANDS = {"provision": provision, "bind-provider-tenant": bind_provider_tenant, "backfill": backfill, "issue": issue, "list": list_codes, "revoke": revoke,
            "extend": extend, "revoke-entitlement": revoke_entitlement, "revoke-membership": revoke_membership, "set-role": set_role, "verify": verify,
            "extend-entitlement": extend_entitlement, "erase-member": erase_member,
            "set-allowance": set_allowance, "list-allowances": list_allowances,
            "reconcile": reconcile, "grant-permission": grant_permission, "revoke-permission": revoke_permission,
            "create-app": create_app, "revoke-creator-authority": revoke_creator_authority,
            "issue-handle": issue_handle, "rotate-handle": rotate_handle, "retire-handle": retire_handle,
            "register-source-revision": register_source_revision, "create-bound-work": create_bound_work,
            "seed-spend-review": seed_spend_review, "seed-library": seed_library, "grant-library-access": grant_library_access,
            "list-box-files": list_box_files, "stats": stats, "suspend-organization": suspend_organization,
            "purge-organization": purge_organization}


def provider_configuration(args):
    """Validated before any connection: required (with the capability secret) to create or
    reconcile, optional to revoke."""
    secret_id = getattr(args, "capability_secret_id", None)
    if args.command == "issue" and args.provider_email is not None or args.command == "reconcile":
        return provider.load_config(os.environ, required=True, secret_id=secret_id)
    if args.command == "revoke":
        return provider.load_config(os.environ, required=False, secret_id=secret_id)
    return None


def capability_store(args):
    """The capability secret: the provider configuration's, or for `revoke` the secret alone, so a
    revocation with no provider settings (the managed OperatorTask) still ends the code's capability."""
    if args.provider_config is not None:
        return args.provider_config.capability_store
    if args.command == "revoke":
        return provider.load_store(os.environ, getattr(args, "capability_secret_id", None))
    return None


def main(argv=None):
    try:
        args = validate(parser().parse_args(argv))
        if getattr(args, "provider_input_from_secret", False):
            # Managed invitations: the entry is bound before the provider configuration is
            # loaded, so a missing or mismatched entry refuses before any connection or call.
            bind_invitation_input(args, os.environ)
        if getattr(args, "from_auth_configuration", False):
            bind_from_auth_configuration(args, os.environ)
        args.provider_config = provider_configuration(args)
        args.capability_store = capability_store(args)
        if args.command == "defaults":
            result = dict(DEFAULTS, provider=dict(provider.PROVIDER_DEFAULTS))
        else:
            # Not `with connect()`: its exit COMMITs and would raise on a broken
            # connection after `issue` committed, hiding the code (review m5).
            connection = connect()
            try:
                result = COMMANDS[args.command](connection, args)
            finally:
                _close(connection)
    except Refused as refusal:
        print(json.dumps(dict(getattr(refusal, "extra", {}), refused=str(refusal))), file=sys.stderr)
        return 1
    except Exception:
        print(json.dumps({"refused": "admission_operator_refused"}), file=sys.stderr)
        return 1
    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == "__main__":
    sys.exit(main())
