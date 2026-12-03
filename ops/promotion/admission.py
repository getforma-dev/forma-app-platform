"""Operator back office for the real-user trial organization (the 2026-11-14 decisions, W3).

One organization, Victor's, on the beta. Every command here runs with an authorized
non-workflow operator identity against the reviewed canonical state, proves the stack
carries the operator task and the provider-management binding, and then either runs one
documented operator-task override (app/operator/overrides.json) through ECS RunTask or
acts with the operator's own credentials where no task can (S3 object versions, the
service restart). Every AWS mutation leaves an immutable receipt in the state bucket;
nothing is retried, replayed or forced.

issue           mint N codes locally (the task never sees a secret), write the one-shot
                OperatorInvitationInput secret, run one `admission issue --code-digest
                --provider-input-from-secret --note` task per code, wait for each, and
                ALWAYS empty the secret afterwards, even on failure. The codes go only
                to the new private 0600 --output file. One restart (`restart`) then
                hands every capability issued so far to the service, up to 128.
list            codes, status, notes and redemptions of the organization (identifiers only).
revoke          revoke one code by id; the task drops its capability and provider invitation.
set-role        one member's organization role (ADR-021: owner, admin, manager, member or
                viewer); needs migration 0025 in the database. grant-admin and revoke-admin
                remain as the runbook's aliases for `set-role admin` and `set-role member`.
grant-reviewer  a member's record_review on one app's saved work (a helper who reviews
                every entry); needs release B's migration 0024 in the database.
revoke-reviewer remove that row and advance the member's epoch (W4 review M1).
delete-uploads  list one member's uploaded box files through the task, then delete every
                S3 version and delete marker of those keys with the operator's identity.
restart         force a new deployment of the service, behind --announced: the service
                reloads the capability secret at task start, and sessions sign out.
suspend         step one of the end-of-trial purge: the organization's status becomes
                suspended (no sign-in, no share reads); reversible only by a reviewed change.
purge           step two, behind --confirm <organization>: stats, the operator's
                purge-organization task (every content row, in one transaction, keeping the
                audit chains), stats again proving zero, then every S3 version and delete
                marker under o/<org>/ (box files and source objects), with an intent first.
extend-entitlement  one member's (--principal) or every active member's (--all-active)
                entitlements moved later to --until (RFC 3339 UTC), never earlier; a lapsed
                member comes back; needs migration 0026 (APP-229). One receipt pair per task.
                With --plan-length instead of --until (migration 0027, APP-239) the date is
                the database's now() plus the organization's membership_days allowance.
set-allowance   the organization's value for one allowance key (--key, with --value <n> or
                --default to remove the organization's row); one allowance.set event per
                change; needs migration 0027 (APP-222 part B). For ai_calls_per_day the
                result warns when the value is above the deployment ceiling: that needs a
                release. One receipt pair.
list-allowances every allowance key with its value or where its default lives, and the
                deployment ceiling; read-only; needs migration 0027. One receipt pair.
erase-member    deletion on request (APP-230, migration 0026), behind --confirm <principal>,
                for a member already removed: the erase-member task first (the member's apps,
                folders, files, sources, sessions, tokens, links, cards, labels, grants and
                shares in one transaction; the principal, membership, consent, redemption and
                audit rows stay, as does every entry made in someone else's app, nameless),
                and only once it has committed every S3 version its result names (every file
                the member uploaded or kept in their folders, the normalized objects of the
                deleted sources), with an intent first: a refused task deletes no object, and
                a task that would name more than 100 objects refuses before its commit. The
                key list goes into an erase-objects-manifest receipt as soon as the task's
                result is read: if the sweep stops after the commit (an S3 error, a key the
                check refuses, an unread result), --resume-receipt <that receipt's key> sweeps
                from it without running the task again (a repeat of the task would name no
                key: the rows are gone). The result's `next` is the fAuth deletion of the
                member's sign-in account (runbook §10a): the task does not call fAuth, because
                the hard delete of a user crosses a second trust boundary and is recorded with
                stats before and after by the operator's own identity, as the purge does.

Not here: changing the organization's display name (the operator has only `provision
--display-name`, which creates), membership removal (the in-product Admin page), and
anything the workflow roles do. The expected state hash binds the command to the state
the operator reviewed; a deployment holding the lock refuses.
"""
import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import secrets
import sys
import uuid

from .aws import AWS
from .expiry_policy import operator_identity, reviewed_state
from .guards import ROLE_KEYS
from . import guards
from .runner import ROOT, Runner
from .state import Refused, Store, digest, encoded, require

OVERRIDES = ROOT / 'app/operator/overrides.json'
WINDOW_REQUESTS = ROOT / 'infra/scripts/window_requests.py'
EMPTY_INPUT = '{}'
PROVIDER_ROLE = 'user'
# ADR-021 (migration 0025): the organization roles set-role may name.
ROLES = ('owner', 'admin', 'manager', 'member', 'viewer')
# APP-229 (migration 0026): extend-entitlement's --until, RFC 3339 UTC to the second (the task bounds it).
UNTIL_RE = re.compile(r'[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z')
# APP-222 part B (migration 0027): an allowance key's format and a value's digits; the task holds the
# closed key list and each key's range and refuses before any connection (admission_operator.ALLOWANCE_KEYS).
ALLOWANCE_KEY_RE = re.compile(r'[a-z][a-z0-9_]{2,62}')
ALLOWANCE_VALUE_RE = re.compile(r'0|[1-9][0-9]{0,15}')
TASK_WAIT_SECONDS = 900
RESTART_WAIT_SECONDS = 900
LOG_EVENT_BYTES_MAX = 1024 * 1024
# The stack must carry these for any operator task (infra/src/stack.ts: the operator task
# definition exists only with OperatorImageDigest; the managed invitation path needs the
# attached management secret and its URL; the clean trial names its organization).
REQUIRED_PARAMETERS = ('OperatorImageDigest', 'ProviderManagementSecretArn', 'ProviderManagementUrl', 'CleanTrialOrganizationId')
REQUIRED_OUTPUTS = ('OperatorTaskDefinition', 'ClusterName', 'ServiceName', 'TaskDefinition', 'PublicTaskSubnets', 'TaskSecurityGroup',
                    'OperatorInvitationInputSecretArn', 'ProviderCapabilitySecretArn', 'EvidenceBucket')
UUID_RE = re.compile(r'[0-9a-f]{8}-[0-9a-f]{4}-[47][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}')
# APP-230 (PR #163 recheck MAJOR-2). The most objects one erasure sweeps: the erase-member task's own
# ERASE_OBJECTS_MAX (app/runtime/admission_operator.py), which refuses above it before its commit; this
# is the second layer. The manifest receipt of an erasure, by which a sweep is resumed, and its bound.
# The bound also keeps the task's result on ONE log line: the result names every key (about 120 bytes
# each), so at 100 objects the line is roughly 14.6 KB, and the container log path may split a line
# at 16 KiB (not verified for Fargate 1.4.0). task_result reads whole lines only, so a split result
# line is unreadable on the first run and on every resume, which re-reads the same log. Before
# raising the bound, confirm the result line still arrives whole, or move the key list out of the
# log line (recheck 2 NIT).
ERASE_OBJECTS_MAX = 100
ERASE_MANIFEST = 'erase-objects-manifest'
ERASE_MANIFEST_KEY = re.compile(r'promotions/admission-' + UUID_RE.pattern + '/' + ERASE_MANIFEST + r'\.json')
# The erase-member task's own stopped receipt of a run: a resume may start from it when that run left
# no manifest (written by an earlier version of this front, or its manifest write failed).
ERASE_STOPPED_KEY = re.compile(r'promotions/admission-' + UUID_RE.pattern + r'/erase-member-[1-9][0-9]{0,3}-stopped\.json')
# Recheck 2 (PR #163): the operator's --note on a code is "who it is for", a person's name. It goes to
# the task and to the database (where the erasure clears it) and never into a receipt, which is immutable.
NOTE_REDACTED = '[redacted]'
ERASE_MANIFEST_BYTES_MAX = 256 * 1024
EMAIL_RE = re.compile(r'[^@\s]{1,64}@[^@\s]{1,255}')
ISSUE_OVERRIDES = {True: 'admission-issue-trial-invitation', False: 'admission-issue-trial-invitation-unnoted'}


def redact_notes(value):
    """A deep copy of a RunTask request, response or command with the value of every `--note` flag replaced
    (`--note <value>` and `--note=<value>`), wherever a command list sits in it."""
    if isinstance(value, dict):
        return {key: redact_notes(item) for key, item in value.items()}
    if isinstance(value, list):
        out, hide = [], False
        for item in value:
            if hide and isinstance(item, str):
                out.append(NOTE_REDACTED)
            elif isinstance(item, str) and item.startswith('--note='):
                out.append('--note=' + NOTE_REDACTED)
            else:
                out.append(redact_notes(item))
            hide = item == '--note'
        return out
    return value


def modules():
    """The request composer and the operator's own validators, loaded by path (never installed)."""
    spec = importlib.util.spec_from_file_location('genui_window_requests', WINDOW_REQUESTS)
    window_requests = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(window_requests)
    admission = window_requests.admission_operator()
    runtime = window_requests.runtime_module()
    operator = window_requests.operator_module()
    return window_requests, admission, runtime, operator


def stack_ready(stack, organization, state):
    """Read-only proof, before any RunTask, that the operator channel exists for this organization."""
    outputs = guards.outputs(stack)
    parameters = guards.parameters(stack)
    for key in REQUIRED_PARAMETERS:
        require(parameters.get(key), 'stack parameter missing or empty: ' + key)
    for key in REQUIRED_OUTPUTS:
        require(isinstance(outputs.get(key), str) and outputs[key], 'stack output missing: ' + key)
    require(parameters['CleanTrialOrganizationId'] == organization, 'organization differs from the stack\'s clean-trial organization')
    require(state['live']['config'].get('clean_trial_organization_id') == organization, 'organization differs from the canonical clean-trial organization')
    require(parameters == state['live']['parameters'], 'live stack parameters drifted')
    return outputs


class Trial:
    """One reviewed operator session: identity, idle canonical state, stack outputs and receipts."""

    def __init__(self, aws, store, expected_state_sha256, organization, run_id=None):
        require(isinstance(organization, str) and UUID_RE.fullmatch(organization), 'organization must be a canonical UUID')
        self.aws, self.store, self.organization = aws, store, organization
        self.identity = aws.identity()
        self.state = reviewed_state(store, expected_state_sha256)
        operator_identity(self.identity, self.state)
        self.stack = aws.call('cloudformation', 'describe_stacks', StackName=self.state['authority']['stack_id'])['Stacks'][0]
        self.outputs = stack_ready(self.stack, organization, self.state)
        self.run_id = run_id or str(uuid.uuid4())
        self.window_requests, self.admission, self.runtime, self.operator = modules()
        self.document = json.loads(OVERRIDES.read_text(), object_pairs_hook=self.window_requests.no_duplicates)
        self.receipts = []
        self.task_runs = 0

    def receipt(self, name, value):
        key = 'promotions/admission-' + self.run_id + '/' + name + '.json'
        sha = self.store.immutable(key, dict(value, observed_at_utc=_now(), identity_arn=self.identity['Arn'],
                                             reviewed_state_sha256=digest(self.state), organization_id=self.organization))
        self.receipts.append({'key': key, 'sha256': sha})
        return sha

    # --- operator tasks -----------------------------------------------------------------

    def compose(self, override, sets):
        overrides = self.window_requests.compose_operator_command(self.document, override, sets, [])
        command = overrides['containerOverrides'][0]['command']
        parsed = self.operator.parse(command)
        require(parsed.command == 'admission', 'only admission overrides run here')
        checked = self.admission.validate(self.admission.parser().parse_args(parsed.rest))
        require(not self.operator.managed_form_refused(checked), 'this form is refused in a managed task')
        require(checked.organization == self.organization, 'override names another organization')
        return overrides, command

    def operator_task(self, override, sets, step):
        """RunTask one documented override, wait for it to stop, and read its one JSON result line. The task gets
        the command as composed; both receipts carry it with every --note value redacted (redact_notes)."""
        overrides, command = self.compose(override, sets)
        # One logical run, one client token and one pair of receipts: never reused within a session.
        self.task_runs += 1
        step = '%s-%d' % (step, self.task_runs)
        request = self.window_requests.run_task_request(self.outputs, 'OperatorTaskDefinition', overrides, self.run_id, step)
        response = self.aws.call('ecs', 'run_task', **request)
        tasks = response.get('tasks') or []
        self.receipt(step + '-run', redact_notes({'request': request, 'response': response}))
        require(not response.get('failures') and len(tasks) == 1 and isinstance(tasks[0].get('taskArn'), str), 'RunTask did not start exactly one task; reconcile before another run')
        arn = tasks[0]['taskArn']
        stopped = self.aws.wait('ecs', 'describe_tasks', lambda r: (r.get('tasks') or [{}])[0].get('lastStatus') == 'STOPPED',
                                timeout=TASK_WAIT_SECONDS, cluster=self.outputs['ClusterName'], tasks=[arn])
        task = stopped['tasks'][0]
        containers = task.get('containers') or []
        exit_code = containers[0].get('exitCode') if len(containers) == 1 else None
        result = self.task_result(arn)
        self.receipt(step + '-stopped', {'task_arn': arn, 'command': redact_notes(command), 'stop_code': task.get('stopCode'), 'stopped_reason': task.get('stoppedReason'),
                                         'exit_code': exit_code, 'result': result})
        return {'task_arn': arn, 'exit_code': exit_code, 'result': result, 'command': command}

    def task_result(self, arn):
        """The last JSON object the task printed (its result or its fixed refusal), from its log stream."""
        definition = self.aws.call('ecs', 'describe_task_definition', taskDefinition=self.outputs['OperatorTaskDefinition'])['taskDefinition']
        container = definition['containerDefinitions'][0]
        options = container.get('logConfiguration', {}).get('options', {})
        group, prefix = options.get('awslogs-group'), options.get('awslogs-stream-prefix')
        require(group and prefix, 'operator task definition has no awslogs configuration')
        stream = prefix + '/' + container['name'] + '/' + arn.rsplit('/', 1)[-1]
        events = self.aws.call('logs', 'get_log_events', logGroupName=group, logStreamName=stream, startFromHead=True)
        result = None
        for event in events.get('events') or []:
            message = event.get('message')
            if not isinstance(message, str) or len(message.encode()) > LOG_EVENT_BYTES_MAX:
                continue
            try:
                value = json.loads(message)
            except ValueError:
                continue
            if isinstance(value, dict):
                result = value
        return result

    # --- commands -----------------------------------------------------------------------

    def secret(self, arn):
        value = self.aws.call('secretsmanager', 'get_secret_value', SecretId=arn)
        text = value.get('SecretString')
        require(isinstance(text, str), 'secret has no string value')
        return text

    def put_secret(self, arn, text, name):
        response = self.aws.call('secretsmanager', 'put_secret_value', SecretId=arn, SecretString=text, ClientRequestToken=str(uuid.uuid4()))
        self.receipt(name, {'secret_arn': arn, 'bytes': len(text.encode()), 'sha256': hashlib.sha256(text.encode()).hexdigest(),
                            'version_id': response.get('VersionId')})

    def issue(self, recipients, identifiers, count, with_notes, expires_days, output):
        admission = self.admission
        require(type(count) is int and count == len(recipients), '--count must equal the number of recipients')
        require(1 <= count <= admission.INVITATION_INPUT_ENTRIES_MAX, 'a wave is 1 to %d codes' % admission.INVITATION_INPUT_ENTRIES_MAX)
        require(type(expires_days) is int and 1 <= expires_days <= admission.DEFAULTS['code_expiry_days_max'], 'expiry days out of range')
        emails = []
        for entry in recipients:
            require(isinstance(entry, dict) and set(entry) <= {'email', 'note'} and 'email' in entry, 'recipient fields are email and note')
            email = entry['email']
            require(isinstance(email, str) and email.isascii() and email.isprintable() and EMAIL_RE.fullmatch(email) and email == email.strip(),
                    'recipient address malformed')
            require(email.lower() not in emails, 'recipient address repeated')
            emails.append(email.lower())
            if with_notes:
                note = entry.get('note')
                require(isinstance(note, str) and 1 <= len(note.encode()) <= admission.NOTE_BYTES_MAX and note.isprintable() and note == note.strip(),
                        'every recipient needs a note (1 to %d printable bytes); use --without-notes before migration 0023' % admission.NOTE_BYTES_MAX)
        issuer, tenant = self.binding(identifiers)
        # Bounds before any write: the service loads at most 128 capabilities per task start,
        # and the one-shot input secret must be the empty document the last run left.
        capability_arn, input_arn = self.outputs['ProviderCapabilitySecretArn'], self.outputs['OperatorInvitationInputSecretArn']
        current = self.runtime.capability_map(self.secret(capability_arn))
        require(len(current) + count <= self.runtime.CAPABILITIES_MAX,
                'capability secret would exceed %d entries; revoke or reconcile first' % self.runtime.CAPABILITIES_MAX)
        require(json.loads(self.secret(input_arn)) == {}, 'invitation input secret is not empty; a previous run did not clear it: inspect and clear it first')
        minted = []
        for entry in recipients:
            raw = secrets.token_bytes(admission.DEFAULTS['code_secret_bytes'])
            minted.append({'email': entry['email'], 'note': entry.get('note') if with_notes else None,
                           'code': admission.encode_code(raw), 'code_digest': admission.code_digest(raw)})
        document = {'format': admission.INVITATION_INPUT_FORMAT, 'invitations': [
            {'organization_id': self.organization, 'code_digest': m['code_digest'], 'email': m['email'], 'role': PROVIDER_ROLE,
             'issuer': issuer, 'tenant': tenant} for m in minted]}
        text = json.dumps(document, indent=2, sort_keys=True) + '\n'
        require(len(admission.invitation_input(text)) == count, 'the composed input is not one the operator accepts')
        record = {'status': 'minted', 'organization_id': self.organization, 'run_id': self.run_id, 'count': count, 'with_notes': with_notes,
                  'expires_days': expires_days, 'codes': [dict(m, code_id=None, outcome='not-issued') for m in minted],
                  'input_cleared': None, 'capabilities_before': len(current),
                  'handling': 'Deliver each code privately once, by your own email. Never paste it into a task, log, ticket, chat or evidence.'}
        _write(output, record)  # The codes exist on disk before anything reaches AWS.
        issued = failed = 0
        self.put_secret(input_arn, text, 'invitation-input-written')
        try:
            for index, entry in enumerate(record['codes']):
                sets = [('--organization', self.organization), ('--code-digest', entry['code_digest']), ('--expires-days', str(expires_days))]
                if with_notes:
                    sets.append(('--note', entry['note']))
                outcome = self.operator_task(ISSUE_OVERRIDES[with_notes], sets, 'issue')
                result = outcome['result'] or {}
                entry.update(task_arn=outcome['task_arn'], exit_code=outcome['exit_code'])
                if outcome['exit_code'] == 0 and result.get('code_digest') == entry['code_digest']:
                    entry.update(outcome='issued', code_id=result.get('code_id'), expires_at=result.get('expires_at'),
                                 provider_invitation=result.get('provider_invitation'))
                    issued += 1
                else:
                    entry.update(outcome='failed', refused=result.get('refused'))
                    failed += 1
                    break  # The rest of the wave stays 'not-issued'; the secret is cleared below.
        finally:
            # Always: the input holds the addresses and must not outlive the wave.
            try:
                self.put_secret(input_arn, EMPTY_INPUT, 'invitation-input-cleared')
                record['input_cleared'] = json.loads(self.secret(input_arn)) == {}
            except Exception:
                record['input_cleared'] = False
            record['status'] = 'issued' if failed == 0 and issued == count else 'incomplete'
            record['issued'], record['failed'] = issued, failed
            _write(output, record)
        require(record['input_cleared'] is True, 'invitation input secret was not confirmed empty; clear it before anything else')
        require(failed == 0 and issued == count, 'wave incomplete: the private output names each code\'s outcome; issue the rest in a new wave')
        after = self.runtime.capability_map(self.secret(capability_arn))
        public = {'status': record['status'], 'issued': issued, 'failed': failed, 'not_issued': count - issued - failed,
                  'capabilities_before': len(current), 'capabilities_after': len(after), 'capabilities_max': self.runtime.CAPABILITIES_MAX,
                  'code_digests': [m['code_digest'] for m in minted], 'input_cleared': True, 'receipts': self.receipts,
                  'next': 'One announced `restart` hands every capability to the service.'}
        self.receipt('issue-summary', dict(public, receipts=None))
        return public

    def binding(self, identifiers):
        """The token issuer and the organization's provider tenant from FormaStack's private identifiers file."""
        require(isinstance(identifiers, dict) and isinstance(identifiers.get('jwt_iss'), str) and isinstance(identifiers.get('tenants'), list),
                'identifiers file lacks jwt_iss or tenants')
        tenants = [t for t in identifiers['tenants'] if isinstance(t, dict) and t.get('genui_org_uuid') == self.organization]
        require(len(tenants) == 1 and isinstance(tenants[0].get('tenant_id'), str), 'identifiers file binds no single tenant to this organization')
        return identifiers['jwt_iss'], tenants[0]['tenant_id']

    def list_codes(self):
        outcome = self.operator_task('admission-list-trial', [('--organization', self.organization)], 'list')
        require(outcome['exit_code'] == 0 and isinstance(outcome['result'], dict) and 'codes' in outcome['result'], 'list task did not succeed')
        codes = outcome['result']['codes']
        by_status = {}
        for code in codes:
            by_status[code['status']] = by_status.get(code['status'], 0) + 1
        return {'status': 'listed', 'count': len(codes), 'by_status': by_status, 'truncated': outcome['result'].get('truncated'),
                'codes': codes, 'receipts': self.receipts}

    def revoke(self, code_id):
        require(isinstance(code_id, str) and UUID_RE.fullmatch(code_id), 'code id must be a canonical UUID')
        outcome = self.operator_task('admission-revoke-trial', [('--organization', self.organization), ('--code-id', code_id)], 'revoke')
        require(outcome['exit_code'] == 0 and isinstance(outcome['result'], dict), 'revoke task did not succeed')
        return dict(outcome['result'], status='revoked', receipts=self.receipts)

    def set_role(self, principal, role):
        """ADR-021: one member's organization role through the documented set-role override."""
        require(isinstance(principal, str) and UUID_RE.fullmatch(principal), 'principal must be a canonical UUID')
        require(role in ROLES, 'role must be one of ' + ', '.join(ROLES))
        outcome = self.operator_task('admission-set-role', [('--organization', self.organization), ('--principal', principal), ('--role', role)], 'set-role')
        require(outcome['exit_code'] == 0 and isinstance(outcome['result'], dict) and outcome['result'].get('role') == role,
                'set-role task did not succeed: ' + str((outcome['result'] or {}).get('refused') or 'no result'))
        return dict(outcome['result'], status='role-set', receipts=self.receipts)

    def grant_admin(self, principal):
        """The runbook's alias: `set-role admin`."""
        return dict(self.set_role(principal, 'admin'), status='granted')

    def revoke_admin(self, principal):
        """The runbook's alias: `set-role member` (the reviewed undo of an admin grant to the wrong member)."""
        return dict(self.set_role(principal, 'member'), status='revoked-admin')

    def extend_entitlement(self, until=None, principal=None, all_active=False, plan_length=False):
        """APP-229 (migration 0026): one member's or every active member's entitlements moved later, never earlier.
        APP-239 (migration 0027): with plan_length instead of until, the task takes the date from the database's
        now() and the organization's membership_days allowance, and its answer names the days it used."""
        require((until is not None) != bool(plan_length), 'extend-entitlement takes exactly one of --until and --plan-length')
        require(plan_length or (isinstance(until, str) and UNTIL_RE.fullmatch(until)), '--until must be RFC 3339 UTC to the second, for example 2027-02-15T00:00:00Z')
        require((principal is not None) != bool(all_active), 'extend-entitlement takes exactly one of --principal and --all-active')
        sets = [('--organization', self.organization)] + ([] if plan_length else [('--until', until)])
        if all_active:
            override = 'admission-extend-entitlement-plan-length-all' if plan_length else 'admission-extend-entitlement-all'
        else:
            require(isinstance(principal, str) and UUID_RE.fullmatch(principal), 'principal must be a canonical UUID')
            override = 'admission-extend-entitlement-plan-length' if plan_length else 'admission-extend-entitlement'
            sets.insert(1, ('--principal', principal))
        outcome = self.operator_task(override, sets, 'extend-entitlement')
        result = outcome['result'] if isinstance(outcome['result'], dict) else {}
        if plan_length:
            days = result.get('plan_length_days')
            dated = isinstance(result.get('until'), str) and UNTIL_RE.fullmatch(result['until']) is not None \
                and isinstance(days, int) and not isinstance(days, bool) and 1 <= days <= 400
        else:
            dated = result.get('until') == until and 'plan_length_days' not in result
        require(outcome['exit_code'] == 0 and dated and result.get('organization_id') == self.organization
                and isinstance(result.get('entries'), list),
                'extend-entitlement task did not succeed: ' + str(result.get('refused') or 'no result'))
        return dict(result, status='extended', receipts=self.receipts)

    def set_allowance(self, key, value=None, default=False):
        """APP-222 part B (migration 0027): the organization's value for one allowance key, or with default the
        removal of its row. The task holds the closed key list and the ranges; its answer must name this
        organization, the key and the value asked for. A warning in the answer (ai_calls_per_day above the
        deployment ceiling) is carried to the caller, never hidden."""
        require(isinstance(key, str) and ALLOWANCE_KEY_RE.fullmatch(key), 'allowance key is malformed')
        require((value is not None) != bool(default), 'set-allowance takes exactly one of --value and --default')
        require(default or (isinstance(value, str) and ALLOWANCE_VALUE_RE.fullmatch(value)), '--value must be a whole number without sign or leading zero')
        if default:
            override, sets = 'admission-set-allowance-default', [('--organization', self.organization), ('--key', key)]
        else:
            override, sets = 'admission-set-allowance', [('--organization', self.organization), ('--key', key), ('--value', value)]
        outcome = self.operator_task(override, sets, 'set-allowance')
        result = outcome['result'] if isinstance(outcome['result'], dict) else {}
        require(outcome['exit_code'] == 0 and result.get('organization_id') == self.organization and result.get('key') == key
                and 'value' in result and result['value'] == (None if default else int(value)) and isinstance(result.get('changed'), bool),
                'set-allowance task did not succeed: ' + str(result.get('refused') or 'no result'))
        return dict(result, status='allowance-set', receipts=self.receipts)

    def list_allowances(self):
        """APP-222 part B (migration 0027): the organization's allowances and the deployment ceiling, read-only."""
        outcome = self.operator_task('admission-list-allowances', [('--organization', self.organization)], 'list-allowances')
        result = outcome['result'] if isinstance(outcome['result'], dict) else {}
        require(outcome['exit_code'] == 0 and result.get('organization_id') == self.organization and isinstance(result.get('allowances'), list)
                and 'deployment_ceiling' in result,
                'list-allowances task did not succeed: ' + str(result.get('refused') or 'no result'))
        return dict(result, status='listed', receipts=self.receipts)

    def erase_member(self, principal, confirm, resume_receipt=None):
        """APP-230 (migration 0026): deletion on request. The erase-member task decides first; only after it has
        committed are the objects it names swept (every file the member uploaded or kept in their folders, the
        deleted sources' normalized objects), behind an intent. A refusal deletes no object (review MAJOR-3).

        The sweep can be resumed (recheck MAJOR-2): the task's key and revision lists and the member's sign-in
        subject go into an erase-objects-manifest receipt as soon as its result is read, before any check here
        that can refuse, because the task's commit is irreversible and a repeat of the task names no key. With
        `resume_receipt` (that receipt's key) no task runs: the sweep starts from the receipt, deletes what is
        still there and proves nothing remains.

        Recheck 2: the manifest is written whenever the task's result line reads `erased` for this member,
        whatever the exit code (the line is printed after the commit); with an exit code that is not 0 the run
        then stops before the sweep and names the manifest, and the resume sweeps from it. A resume may also
        start from the run's own erase-member-N-stopped receipt when no manifest exists. A run whose manifest
        names no object writes no intent and no done receipt, so the only done receipts are those of a run
        that named objects or of a resume from one."""
        require(isinstance(principal, str) and UUID_RE.fullmatch(principal), 'principal must be a canonical UUID')
        require(confirm == principal, '--confirm must repeat the principal id exactly')
        bucket = self.outputs['EvidenceBucket']
        if resume_receipt is None:
            outcome = self.operator_task('admission-erase-member', [('--organization', self.organization), ('--principal', principal), ('--confirm', principal)], 'erase-member')
            result = outcome['result'] if isinstance(outcome['result'], dict) else {}
            refusal = 'erase-member task did not succeed: ' + str(result.get('refused') or 'no result')
            result_read = result.get('status') == 'erased' and result.get('principal_id') == principal
            # A task that exited 0 committed (or found nothing to do), whether or not its result line was read. A result
            # line that reads erased for this member was printed after the commit, whatever the exit code then was.
            clean = outcome['exit_code'] == 0 and not result.get('refused')
            require(clean or result_read, refusal)
            manifest = {'principal_id': principal, 'bucket': bucket, 'task_arn': outcome['task_arn'], 'resumed_from': None,
                        'exit_code': outcome['exit_code'], 'result_read': result_read,
                        **{field: result.get(field) for field in ('object_keys', 'source_revisions', 'provider_subject', 'changed', 'audit_event', 'rows_deleted')}}
        else:
            manifest = dict(self.erase_manifest(resume_receipt, principal), resumed_from=resume_receipt)
            if not manifest.get('result_read'):
                # The first run could not read the task's result line: read it again by the task it names. No task runs.
                result = self.task_result(manifest['task_arn']) if isinstance(manifest.get('task_arn'), str) else None
                result = result if isinstance(result, dict) else {}
                manifest.update({field: result.get(field) for field in ('object_keys', 'source_revisions', 'provider_subject', 'changed', 'audit_event', 'rows_deleted')},
                                result_read=result.get('status') == 'erased' and result.get('principal_id') == principal)
            result, refusal, clean = {}, 'the resume receipt holds no erase-member result and the task\'s log shows none', True
        fields = ('principal_id', 'bucket', 'task_arn', 'resumed_from', 'exit_code', 'result_read', 'object_keys', 'source_revisions', 'provider_subject', 'changed', 'audit_event', 'rows_deleted')
        self.receipt(ERASE_MANIFEST, {field: manifest.get(field) for field in fields})
        manifest_key = self.receipts[-1]['key']
        try:
            require(manifest.get('result_read') is True and isinstance(manifest.get('object_keys'), list) and isinstance(manifest.get('source_revisions'), list), refusal)
            # The result reads erased but the task did not end cleanly: nothing is swept by this run. The operator
            # looks at the task, then resumes from the manifest, which holds every key.
            require(clean, 'the erase-member task printed an erased result and ended with exit code %s; inspect the task' % manifest.get('exit_code'))
            keys, prefixes, deleted = self.erase_sweep(principal, bucket, manifest)
        except Exception as error:
            # Past the task's commit every stop is resumable, and says so with the key to resume from.
            reason = str(error) if isinstance(error, Refused) else 'the object sweep stopped on an error'
            raise Refused(reason + '; the erasure is committed and its object sweep is not finished: run erase-member again with --resume-receipt ' + manifest_key) from error
        subject = manifest.get('provider_subject')
        return {'status': 'erased', 'principal_id': principal, 'changed': manifest.get('changed'), 'audit_event': manifest.get('audit_event'),
                'rows_deleted': manifest.get('rows_deleted'), 'deleted': result.get('deleted'), 'kept': result.get('kept'),
                'apps': result.get('apps'), 'boxes': result.get('boxes'), 'boxes_detached': result.get('boxes_detached'),
                'sources': result.get('sources'), 'sources_kept': result.get('sources_kept'), 'works_removed': result.get('works_removed'),
                'works_kept_with_stake': result.get('works_kept_with_stake'),
                'agent_log_scrubbed': result.get('agent_log_scrubbed'), 'code_notes_cleared': result.get('code_notes_cleared'),
                'objects': {'files': len(keys), 'source_prefixes': len(prefixes), 'versions_deleted': deleted},
                'provider_subject': subject, 'manifest_receipt': manifest_key, 'resumed_from': manifest.get('resumed_from'), 'receipts': self.receipts,
                'next': ('Delete the sign-in account in fAuth with your own identity (runbook §10a): POST /manage/users/%s/revoke-sessions, '
                         'then DELETE /manage/users/%s, with /manage/stats before and after; record both with this receipt.' % (subject, subject))
                        if subject else ('Already erased on a previous run: nothing was swept here and this run wrote no erase-objects-done receipt. The sweep is '
                                         'finished only when the run that named the objects, or a resume from it, has an erase-objects-done receipt '
                                         'with nothing remaining. If it has none, run erase-member again with --resume-receipt '
                                         '<that run\'s erase-objects-manifest receipt key>. The fAuth user id is in that receipt (runbook §10a).')}

    def erase_manifest(self, key, principal):
        """An earlier run's erase-objects-manifest receipt, read from the state bucket: this organization's, this member's,
        this bucket's. Or, when that run left no manifest, its erase-member-N-stopped receipt: this organization's, with a
        result that reads erased for this member; the manifest is built from that result (the receipt names no bucket:
        the sweep runs in this stack's bucket and takes only this organization's keys)."""
        stopped = isinstance(key, str) and ERASE_STOPPED_KEY.fullmatch(key) is not None
        require(isinstance(key, str) and (stopped or ERASE_MANIFEST_KEY.fullmatch(key)),
                '--resume-receipt must be the key of an erase-objects-manifest receipt (or of the erase-member stopped receipt) of an earlier run')
        raw = self.store.s3.get_object(Bucket=self.store.bucket, Key=self.store.prefix + '/' + key)['Body'].read(ERASE_MANIFEST_BYTES_MAX + 1)
        require(len(raw) <= ERASE_MANIFEST_BYTES_MAX, 'resume receipt exceeds its bound')
        manifest = json.loads(raw)
        if stopped:
            result = manifest.get('result') if isinstance(manifest, dict) else None
            require(isinstance(result, dict) and manifest.get('organization_id') == self.organization and result.get('status') == 'erased'
                    and result.get('principal_id') == principal, 'resume receipt names another organization or member, or holds no erased result: refused')
            return {'principal_id': principal, 'bucket': self.outputs['EvidenceBucket'], 'task_arn': manifest.get('task_arn'), 'exit_code': manifest.get('exit_code'),
                    'result_read': True, **{field: result.get(field) for field in ('object_keys', 'source_revisions', 'provider_subject', 'changed', 'audit_event', 'rows_deleted')}}
        require(isinstance(manifest, dict) and manifest.get('organization_id') == self.organization and manifest.get('principal_id') == principal
                and manifest.get('bucket') == self.outputs['EvidenceBucket'], 'resume receipt names another organization, member or bucket: refused')
        return manifest

    def erase_sweep(self, principal, bucket, manifest):
        """Every version and delete marker of the manifest's objects, behind an intent; safe to run again over a partly swept
        list. A manifest that names no object (a repeat on an already erased member) writes no intent and no done receipt,
        so a done receipt always belongs to a run that named objects; it says which (files, source_prefixes, resumed_from)."""
        # Every key must be exactly this organization's box-file key; every source revision a pair of UUIDs.
        file_pattern = re.compile(r'o/' + re.escape(self.organization) + r'/b/' + UUID_RE.pattern + r'/f/' + UUID_RE.pattern)
        keys = []
        for key in manifest['object_keys']:
            require(isinstance(key, str) and file_pattern.fullmatch(key), 'object key outside this organization\'s box files: refused')
            keys.append(key)
        prefixes = []
        for pair in manifest['source_revisions']:
            require(isinstance(pair, list) and len(pair) == 2 and all(isinstance(v, str) and UUID_RE.fullmatch(v) for v in pair), 'source revision ids malformed: refused')
            prefixes.append('o/%s/s/%s/r/%s/' % (self.organization, pair[0], pair[1]))
        require(len(keys) + len(prefixes) <= ERASE_OBJECTS_MAX, 'more than %d objects named by the task; inspect its result before sweeping' % ERASE_OBJECTS_MAX)
        if not keys and not prefixes:
            return keys, prefixes, 0
        planned = [{'key': key, 'versions': self.versions(bucket, key)} for key in keys]
        for prefix in prefixes:
            for item in self.prefix_versions(bucket, prefix):
                planned.append({'key': item['Key'], 'versions': [{'VersionId': item['VersionId'], 'kind': item['kind']}]})
        # The intent, in the journal pattern, before the first deletion: what will be deleted and why.
        self.receipt('erase-objects-intent', {'bucket': bucket, 'principal_id': principal, 'files': planned, 'source_prefixes': prefixes,
                                              'versions': sum(len(f['versions']) for f in planned), 'rows_deleted': manifest.get('rows_deleted'),
                                              'audit_event': manifest.get('audit_event')})
        deleted = 0
        for plan in planned:
            for version in plan['versions']:
                self.aws.call('s3', 'delete_object', Bucket=bucket, Key=plan['key'], VersionId=version['VersionId'])
                deleted += 1
        remaining = [k for k in keys if self.versions(bucket, k)] + [p for p in prefixes if self.prefix_versions(bucket, p)]
        self.receipt('erase-objects-done', {'bucket': bucket, 'principal_id': principal, 'files': keys, 'source_prefixes': prefixes,
                                            'resumed_from': manifest.get('resumed_from'), 'deleted': deleted, 'remaining': remaining})
        require(not remaining, 'object versions remain after the erasure sweep: inspect the receipt')
        return keys, prefixes, deleted

    def reviewer(self, grant, principal, app, work):
        for value in (principal, app, work):
            require(isinstance(value, str) and UUID_RE.fullmatch(value), 'principal, app and work must be canonical UUIDs')
        override = 'admission-grant-reviewer' if grant else 'admission-revoke-reviewer'
        sets = [('--organization', self.organization), ('--principal', principal), ('--app', app), ('--work', work)]
        outcome = self.operator_task(override, sets, 'grant-reviewer' if grant else 'revoke-reviewer')
        require(outcome['exit_code'] == 0 and isinstance(outcome['result'], dict) and outcome['result'].get('permission') == 'record_review',
                ('grant' if grant else 'revoke') + '-reviewer task did not succeed: ' + str((outcome['result'] or {}).get('refused') or 'no result'))
        return dict(outcome['result'], status='granted-reviewer' if grant else 'revoked-reviewer', receipts=self.receipts)

    def grant_reviewer(self, principal, app, work):
        return self.reviewer(True, principal, app, work)

    def revoke_reviewer(self, principal, app, work):
        return self.reviewer(False, principal, app, work)

    def delete_uploads(self, principal):
        """Every S3 version and delete marker of the member's box-file keys, with the operator's identity."""
        require(isinstance(principal, str) and UUID_RE.fullmatch(principal), 'principal must be a canonical UUID')
        outcome = self.operator_task('admission-list-box-files', [('--organization', self.organization), ('--principal', principal)], 'list-box-files')
        listed = outcome['result']
        require(outcome['exit_code'] == 0 and isinstance(listed, dict) and isinstance(listed.get('files'), list), 'list-box-files task did not succeed')
        require(listed.get('truncated') is False, 'more files than one listing shows; delete in several passes is not supported, inspect first')
        bucket = self.outputs['EvidenceBucket']
        pattern = re.compile(r'o/' + re.escape(self.organization) + r'/b/' + UUID_RE.pattern + r'/f/' + UUID_RE.pattern)
        planned = []
        for entry in listed['files']:
            key, box_id, file_id = entry.get('object_key'), entry.get('box_id'), entry.get('file_id')
            # The key must be exactly this organization's box-file key for the listed box and file ids,
            # which also proves both ids are the UUIDs the receipt name and the pattern use.
            require(isinstance(key, str) and pattern.fullmatch(key) and key == 'o/%s/b/%s/f/%s' % (self.organization, box_id, file_id),
                    'object key outside this organization\'s box files, or ids that do not name it: refused')
            planned.append({'key': key, 'box_id': box_id, 'file_id': file_id, 'versions': self.versions(bucket, key)})
        # The intent, in the journal pattern, before the first deletion: what will be deleted and why.
        self.receipt('delete-uploads-intent', {'bucket': bucket, 'principal_id': principal, 'files': planned,
                                               'versions': sum(len(f['versions']) for f in planned)})
        deleted = []
        for plan in planned:
            key = plan['key']
            for version in plan['versions']:
                self.aws.call('s3', 'delete_object', Bucket=bucket, Key=key, VersionId=version['VersionId'])
            remaining = self.versions(bucket, key)
            self.receipt('delete-' + plan['file_id'], {'bucket': bucket, 'key': key, 'deleted_versions': plan['versions'], 'remaining': remaining})
            require(not remaining, 'object versions remain after deletion: ' + key)
            deleted.append({'key': key, 'versions': len(plan['versions'])})
        return {'status': 'deleted', 'principal_id': principal, 'files': len(deleted), 'versions': sum(d['versions'] for d in deleted),
                'keys': [d['key'] for d in deleted], 'receipts': self.receipts,
                'note': 'The box_files rows stay until the end-of-trial purge; the bytes are gone.'}

    def versions(self, bucket, key):
        response = self.aws.call('s3', 'list_object_versions', Bucket=bucket, Prefix=key)
        require(not response.get('IsTruncated'), 'object version listing truncated; inspect before deleting')
        found = []
        for group in ('Versions', 'DeleteMarkers'):
            for item in response.get(group) or []:
                if item.get('Key') == key:
                    require(isinstance(item.get('VersionId'), str) and item['VersionId'], 'object version without an id')
                    found.append({'VersionId': item['VersionId'], 'kind': group})
        return found

    def suspend(self):
        outcome = self.operator_task('admission-suspend-organization', [('--organization', self.organization)], 'suspend')
        require(outcome['exit_code'] == 0 and isinstance(outcome['result'], dict) and outcome['result'].get('status') == 'suspended',
                'suspend task did not succeed')
        return dict(outcome['result'], receipts=self.receipts)

    def purge(self, confirm):
        """The end-of-trial purge the charter promises: the rows through the task, the objects with this identity."""
        require(confirm == self.organization, '--confirm must repeat the organization id exactly')
        before = self.operator_task('admission-stats', [('--organization', self.organization)], 'stats-before')
        require(before['exit_code'] == 0 and isinstance(before['result'], dict) and isinstance(before['result'].get('counts'), dict), 'stats task did not succeed')
        purged = self.operator_task('admission-purge-organization', [('--organization', self.organization)], 'purge')
        result = purged['result'] if isinstance(purged['result'], dict) else {}
        require(purged['exit_code'] == 0 and result.get('status') == 'purged' and result.get('organization_id') == self.organization,
                'purge task did not succeed: ' + str(result.get('refused') or 'no result'))
        after = self.operator_task('admission-stats', [('--organization', self.organization)], 'stats-after')
        counts = after['result'].get('counts') if isinstance(after['result'], dict) else None
        require(after['exit_code'] == 0 and isinstance(counts, dict) and counts and all(v == 0 for v in counts.values()),
                'content rows remain after the purge task; inspect before deleting any object')
        bucket, prefix = self.outputs['EvidenceBucket'], 'o/%s/' % self.organization
        objects = self.prefix_versions(bucket, prefix)
        self.receipt('purge-objects-intent', {'bucket': bucket, 'prefix': prefix, 'count': len(objects), 'objects': objects,
                                              'rows_deleted': result.get('rows_deleted'), 'audit_events_kept': result.get('audit_events_kept')})
        batches = 0
        for start in range(0, len(objects), 1000):
            batch = objects[start:start + 1000]
            response = self.aws.call('s3', 'delete_objects', Bucket=bucket,
                                     Delete={'Objects': [{'Key': o['Key'], 'VersionId': o['VersionId']} for o in batch], 'Quiet': True})
            require(not response.get('Errors'), 'object deletion reported errors; inspect the receipt and retry the purge')
            batches += 1
        remaining = self.prefix_versions(bucket, prefix)
        self.receipt('purge-objects-done', {'bucket': bucket, 'prefix': prefix, 'deleted': len(objects), 'batches': batches, 'remaining': remaining})
        require(not remaining, 'object versions remain under the prefix after the purge')
        return {'status': 'purged', 'organization_id': self.organization, 'rows_deleted': result.get('rows_deleted'), 'tables': result.get('tables'),
                'audit_events_kept': result.get('audit_events_kept'), 'kept': result.get('kept'), 'counts_before': before['result']['counts'],
                'counts_after': counts, 'objects_deleted': len(objects), 'receipts': self.receipts,
                'next': 'Delete the manual snapshots (forma-schema-release-*, the drill) by hand; automated backups lapse after their 7-day retention.'}

    def prefix_versions(self, bucket, prefix):
        """Every version and delete marker under the organization's prefix, bounded and exactly shaped."""
        pattern = re.compile(r'o/' + re.escape(self.organization) + r'/(b/' + UUID_RE.pattern + r'/f/' + UUID_RE.pattern + r'|s/[A-Za-z0-9._/-]+)')
        found, markers, seen = [], {}, set()
        for _ in range(200):
            response = self.aws.call('s3', 'list_object_versions', Bucket=bucket, Prefix=prefix, **markers)
            for group in ('Versions', 'DeleteMarkers'):
                for item in response.get(group) or []:
                    key = item.get('Key')
                    require(isinstance(key, str) and pattern.fullmatch(key) and '..' not in key.split('/'), 'object outside the organization\'s box and source keys: refused')
                    require(isinstance(item.get('VersionId'), str) and item['VersionId'], 'object version without an id')
                    require((key, item['VersionId']) not in seen, 'object version listed twice')
                    seen.add((key, item['VersionId']))
                    found.append({'Key': key, 'VersionId': item['VersionId'], 'kind': group})
            if not response.get('IsTruncated'):
                return found
            markers = {'KeyMarker': response.get('NextKeyMarker'), 'VersionIdMarker': response.get('NextVersionIdMarker')}
            require(all(isinstance(v, str) and v for v in markers.values()), 'object listing continuation incomplete')
        raise Refused('object listing exceeds the bounded read; inspect the prefix')

    def restart(self, announced):
        require(announced is True, 'a restart signs every member out: announce it first, then pass --announced')
        cluster, service = self.outputs['ClusterName'], self.outputs['ServiceName']
        runner = Runner(self.aws, self.store)
        self.store.load()
        before = runner.boundary(1)
        main_before = next(r for r in before['services']['services'] if r.get('serviceName') == service)
        # The intent, before the one mutation: the service, its task definition and the proved boundary.
        self.receipt('restart-intent', {'cluster': cluster, 'service': service, 'task_definition': main_before.get('taskDefinition'),
                                        'request': {'cluster': cluster, 'service': service, 'forceNewDeployment': True}})
        response = self.aws.call('ecs', 'update_service', cluster=cluster, service=service, forceNewDeployment=True)
        self.receipt('restart-requested', {'cluster': cluster, 'service': service, 'deployment_id': (response.get('service') or {}).get('deployments', [{}])[0].get('id')})
        def settled(result):
            rows = [r for r in result.get('services') or [] if r.get('serviceName') == service]
            return not result.get('failures') and len(rows) == 1 and len(rows[0].get('deployments') or []) == 1 \
                and rows[0]['deployments'][0].get('rolloutState') == 'COMPLETED' and rows[0].get('runningCount') == rows[0].get('desiredCount') == 1
        self.aws.wait('ecs', 'describe_services', settled, timeout=RESTART_WAIT_SECONDS, cluster=cluster, services=[service])
        after = runner.boundary(1)  # The same images, template, parameters and schedules; healthy targets.
        main_after = next(r for r in after['services']['services'] if r.get('serviceName') == service)
        self.receipt('restart-settled', {'before_task_definition': main_before.get('taskDefinition'),
                                         'after': {k: main_after.get(k) for k in ('taskDefinition', 'runningCount', 'desiredCount')}})
        return {'status': 'restarted', 'service': service, 'receipts': self.receipts}


def _now():
    from .state import now
    return now()


def _write(path, value):
    with open(path, 'r+b') as output:
        output.seek(0); output.truncate()
        output.write(encoded(value)); output.flush(); os.fsync(output.fileno())


def read_json(path):
    return json.loads(Path(path).read_text(), object_pairs_hook=lambda pairs: _unique(pairs))


def _unique(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, 'duplicate JSON field')
        result[key] = value
    return result


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('command', choices=['issue', 'list', 'revoke', 'set-role', 'grant-admin', 'revoke-admin', 'grant-reviewer', 'revoke-reviewer',
                                            'delete-uploads', 'restart', 'suspend', 'purge', 'extend-entitlement', 'erase-member',
                                            'set-allowance', 'list-allowances'])
    parser.add_argument('--state-bucket', required=True)
    parser.add_argument('--state-prefix', default='beta')
    parser.add_argument('--expected-state-sha256', required=True)
    parser.add_argument('--organization', required=True, help='the trial organization UUID (must equal the stack\'s CleanTrialOrganizationId)')
    parser.add_argument('--output', type=Path, required=True, help='new private 0600 result file; for issue it holds the codes; never overwritten')
    parser.add_argument('--count', type=int, help='issue: the number of codes, equal to the recipients in --notes-file')
    parser.add_argument('--notes-file', type=Path, help='issue: private JSON {"recipients": [{"email": ..., "note": ...}]}')
    parser.add_argument('--identifiers', type=Path, help="issue: FormaStack's private identifiers JSON (jwt_iss and the tenant of this organization)")
    parser.add_argument('--expires-days', type=int, default=14, help='issue: code expiry, 1 to 30 days')
    parser.add_argument('--without-notes', action='store_true', help='issue: before migration 0023 (no access_codes.note column)')
    parser.add_argument('--code', help='revoke: the code id')
    parser.add_argument('--principal', help='set-role, grant-admin, revoke-admin, grant-reviewer, revoke-reviewer, delete-uploads: the member\'s principal id')
    parser.add_argument('--role', help='set-role: owner, admin, manager, member or viewer')
    parser.add_argument('--app', help='grant-reviewer, revoke-reviewer: the app id')
    parser.add_argument('--work', help='grant-reviewer, revoke-reviewer: the saved work id')
    parser.add_argument('--announced', action='store_true', help='restart: the members were told the service restarts now')
    parser.add_argument('--confirm', help='purge: the organization id again; erase-member: the principal id again, typed, for the irreversible deletion')
    parser.add_argument('--until', help='extend-entitlement: the new expiry, RFC 3339 UTC, for example 2027-02-15T00:00:00Z')
    parser.add_argument('--all-active', action='store_true', help='extend-entitlement: every active member of the organization instead of --principal')
    parser.add_argument('--plan-length', action='store_true', help="extend-entitlement: instead of --until, now plus the organization's membership_days allowance")
    parser.add_argument('--key', help='set-allowance: the allowance key, for example ai_calls_per_member_per_day')
    parser.add_argument('--value', help='set-allowance: the new value, a whole number')
    parser.add_argument('--default', action='store_true', help="set-allowance: remove the organization's row instead of --value")
    parser.add_argument('--resume-receipt', help='erase-member: the key of an earlier run\'s erase-objects-manifest receipt; sweeps the objects it names without running the task again')
    args = parser.parse_args(argv)
    if args.command == 'extend-entitlement' and not ((bool(args.until) != args.plan_length) and (bool(args.principal) != args.all_active)):
        parser.error('extend-entitlement needs exactly one of --until and --plan-length, and exactly one of --principal and --all-active')
    if args.plan_length and args.command != 'extend-entitlement':
        parser.error('--plan-length belongs to extend-entitlement')
    if args.command == 'set-allowance' and not (args.key and ((args.value is not None) != args.default)):
        parser.error('set-allowance needs --key and exactly one of --value and --default')
    if (args.key or args.value is not None or args.default) and args.command != 'set-allowance':
        parser.error('--key, --value and --default belong to set-allowance')
    if args.command == 'erase-member' and not (args.principal and args.confirm):
        parser.error('erase-member needs --principal and --confirm <principal>')
    if args.resume_receipt and args.command != 'erase-member':
        parser.error('--resume-receipt belongs to erase-member')
    if args.command == 'issue' and not (args.count and args.notes_file and args.identifiers):
        parser.error('issue needs --count, --notes-file and --identifiers')
    if args.command == 'revoke' and not args.code:
        parser.error('revoke needs --code')
    if args.command in ('set-role', 'grant-admin', 'revoke-admin', 'delete-uploads') and not args.principal:
        parser.error(args.command + ' needs --principal')
    if args.command == 'set-role' and not args.role:
        parser.error('set-role needs --role')
    if args.command in ('grant-reviewer', 'revoke-reviewer') and not (args.principal and args.app and args.work):
        parser.error(args.command + ' needs --principal, --app and --work')
    if args.command == 'purge' and not args.confirm:
        parser.error('purge needs --confirm <organization>')
    output = None
    try:
        # Reserve the private output before any AWS work; never overwrite an attempt.
        fd = os.open(args.output, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600)
        os.close(fd)
        output = args.output
        require(os.environ.get('GITHUB_ACTIONS', '').lower() != 'true', 'admission is not a workflow operation')
        aws = AWS()
        store = Store(aws.client('s3'), args.state_bucket, args.state_prefix)
        trial = Trial(aws, store, args.expected_state_sha256, args.organization)
        if args.command == 'issue':
            recipients = read_json(args.notes_file)
            require(isinstance(recipients, dict) and set(recipients) == {'recipients'} and isinstance(recipients['recipients'], list),
                    'notes file must hold exactly a "recipients" list')
            result = trial.issue(recipients['recipients'], read_json(args.identifiers), args.count, not args.without_notes, args.expires_days, output)
        elif args.command == 'list':
            result = trial.list_codes()
        elif args.command == 'revoke':
            result = trial.revoke(args.code)
        elif args.command == 'set-role':
            result = trial.set_role(args.principal, args.role)
        elif args.command == 'grant-admin':
            result = trial.grant_admin(args.principal)
        elif args.command == 'revoke-admin':
            result = trial.revoke_admin(args.principal)
        elif args.command == 'grant-reviewer':
            result = trial.grant_reviewer(args.principal, args.app, args.work)
        elif args.command == 'revoke-reviewer':
            result = trial.revoke_reviewer(args.principal, args.app, args.work)
        elif args.command == 'delete-uploads':
            result = trial.delete_uploads(args.principal)
        elif args.command == 'suspend':
            result = trial.suspend()
        elif args.command == 'purge':
            result = trial.purge(args.confirm)
        elif args.command == 'extend-entitlement':
            result = trial.extend_entitlement(args.until, args.principal, args.all_active, args.plan_length)
        elif args.command == 'set-allowance':
            result = trial.set_allowance(args.key, args.value, args.default)
        elif args.command == 'list-allowances':
            result = trial.list_allowances()
        elif args.command == 'erase-member':
            result = trial.erase_member(args.principal, args.confirm, args.resume_receipt)
        else:
            result = trial.restart(args.announced)
        if args.command != 'issue':
            _write(output, result)
        public = {k: v for k, v in result.items() if k not in ('codes',)}
        print(json.dumps(public, sort_keys=True, default=str))
        return 0
    except Exception as error:
        if output is not None and args.command != 'issue':
            try:
                _write(output, {'status': 'refused-or-outcome-unknown', 'instruction': 'Inspect the receipts and the task before any retry; nothing is repeated automatically.'})
            except OSError:
                pass
        reason = str(error) if type(error).__name__ == 'Refused' else 'refused or outcome unknown'
        print('Admission refused or outcome unknown: ' + reason + '. Inspect private receipts; nothing was repeated.', file=sys.stderr)
        return 1


if __name__ == '__main__':
    raise SystemExit(main())
