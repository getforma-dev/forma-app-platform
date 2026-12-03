"""Fake-AWS campaign for the trial back office: every refusal, the always-cleared secret, receipts."""
import os
from pathlib import Path
# APP-237: these fixtures are written for the deployment pins in infra/test/fixtures/pins.json.
os.environ.update(GENUI_PINS_FILE=str(Path(__file__).resolve().parents[2] / "infra/test/fixtures/pins.json"),
                  GENUI_AWS_ACCOUNT="", GENUI_RDS_HOST="", GENUI_RDS_RESOURCE_ID="")
import copy
import json
import os
from pathlib import Path
import stat
import tempfile
import unittest
from unittest.mock import patch

from ops.promotion import admission, guards
from ops.promotion.admission import Trial
from ops.promotion.state import Refused, Store, digest, encoded
from ops.promotion.test_runner import FakeAWS, fixture
from ops.promotion.test_state import MemoryS3

ORG = '7f2a9c4e-1b3d-4a5e-8f60-123456789abc'
OTHER_ORG = '00000000-0000-4000-8000-0000000000e1'
PRINCIPAL = '2b1c3d4e-5f60-4718-9a2b-abcdef012345'
SECRETS = 'arn:aws:secretsmanager:%s:%s:secret:' % (guards.REGION, guards.ACCOUNT)
INPUT_ARN, CAPABILITY_ARN, MANAGEMENT_ARN = SECRETS + 'input-AbCdEf', SECRETS + 'capabilities-GhIjKl', SECRETS + 'management-MnOpQr'
BUCKET = 'evidence-bucket-fixture'
DIGEST = 'sha256:' + '0' * 64


def capability(n):
    hexn = '%012x' % n
    organization, invitation = ORG, '11111111-2222-4333-8444-' + hexn
    return organization + '.' + invitation, {
        'format': 'forma:fauth-invite-capability:v1', 'organization_id': organization, 'invitation_id': invitation,
        'remote_invitation_id': 'tinv_aaaaaaaa-bbbb-cccc-dddd-' + hexn, 'provider_expires_at': '2026-12-31T00:00:00Z',
        'invite_token': 'tinv_eeeeeeee-ffff-0000-1111-' + hexn}


class TrialAWS(FakeAWS):
    """FakeAWS plus the operator channel: secrets, RunTask, task logs, object versions, a forced deployment."""

    def __init__(self, state, s3, manifest):
        super().__init__(state, s3, manifest)
        self.phase = 'operator'
        self.secrets = {INPUT_ARN: '{}', CAPABILITY_ARN: '{}'}
        self.puts = []
        # Secrets Manager's staging labels: a put makes the new version AWSCURRENT, moves the old AWSCURRENT to
        # AWSPREVIOUS and leaves the old AWSPREVIOUS with no label (deprecated); describe_secret lists only staged versions.
        self.stages = {arn: {'AWSCURRENT': 'v0-' + arn.rsplit('-', 1)[-1]} for arn in self.secrets}
        self.extra_staged = {}  # arn -> {version: [labels]} a describe_secret also reports (a version the front did not write)
        self.tasks = {}
        self.results = []  # (exit_code, printed result) per RunTask, in order
        self.run_requests = []
        self.objects = {}  # (bucket, key) -> [version ids]
        self.deleted = []
        self.forced = 0
        self.fail_delete_after = None  # delete_object raises once this many versions are gone (an S3 error mid-sweep)
        self.page_size = None
        self.account = guards.ACCOUNT

    def identity(self):
        return {'Account': self.account, 'Arn': 'arn:aws:sts::%s:assumed-role/%s/fixture' % (self.account, self.phase)}

    def _call(self, s, o, a):
        if s == 'secretsmanager':
            if o == 'get_secret_value':
                return {'SecretString': self.secrets[a['SecretId']]}
            if o == 'put_secret_value':
                self.puts.append((a['SecretId'], a['SecretString']))
                self.secrets[a['SecretId']] = a['SecretString']
                version, stages = 'v%d' % len(self.puts), self.stages.setdefault(a['SecretId'], {})
                if 'AWSCURRENT' in stages:
                    stages['AWSPREVIOUS'] = stages['AWSCURRENT']
                stages['AWSCURRENT'] = version
                return {'VersionId': version}
            if o == 'describe_secret':
                staged = {}
                for label, version in self.stages.get(a['SecretId'], {}).items():
                    staged.setdefault(version, []).append(label)
                staged.update(self.extra_staged.get(a['SecretId'], {}))
                return {'ARN': a['SecretId'], 'VersionIdsToStages': staged}
        if s == 'ecs' and o == 'run_task':
            self.run_requests.append(copy.deepcopy(a))
            if not self.results:
                return {'tasks': [], 'failures': [{'reason': 'synthetic capacity'}]}
            exit_code, result = self.results.pop(0)
            arn = 'arn:aws:ecs:%s:%s:task/beta/%032x' % (guards.REGION, guards.ACCOUNT, len(self.tasks) + 1)
            self.tasks[arn] = (exit_code, result, a['overrides']['containerOverrides'][0]['command'])
            # As ECS does, the response echoes the task's overrides, the command with them.
            return {'tasks': [{'taskArn': arn, 'lastStatus': 'PROVISIONING', 'overrides': copy.deepcopy(a['overrides'])}], 'failures': []}
        if s == 'ecs' and o == 'describe_tasks' and a['tasks'][0] in self.tasks:
            exit_code, _, _ = self.tasks[a['tasks'][0]]
            return {'tasks': [{'taskArn': a['tasks'][0], 'lastStatus': 'STOPPED', 'stopCode': 'EssentialContainerExited',
                               'containers': [{'name': 'operator', 'exitCode': exit_code}]}], 'failures': []}
        if s == 'logs':
            task = next(arn for arn in self.tasks if a['logStreamName'].endswith(arn.rsplit('/', 1)[-1]))
            _, result, _ = self.tasks[task]
            return {'events': [{'message': 'not json'}, {'message': json.dumps(result)}]}
        if s == 's3' and o == 'list_object_versions':
            rows = sorted((key, v) for (bucket, key), versions in self.objects.items() if bucket == a['Bucket'] and key.startswith(a['Prefix']) for v in versions)
            start = 0
            if a.get('KeyMarker'):
                start = rows.index((a['KeyMarker'], a['VersionIdMarker'])) + 1
            page = rows[start:start + self.page_size] if self.page_size else rows[start:]
            truncated = start + len(page) < len(rows)
            result = {'IsTruncated': truncated, 'Versions': [{'Key': k, 'VersionId': v} for k, v in page if not v.startswith('dm-')],
                      'DeleteMarkers': [{'Key': k, 'VersionId': v} for k, v in page if v.startswith('dm-')]}
            if truncated:
                result.update(NextKeyMarker=page[-1][0], NextVersionIdMarker=page[-1][1])
            return result
        if s == 's3' and o == 'delete_objects':
            intents = [k for k in self.s3.objects if k.endswith('/purge-objects-intent.json')]
            assert intents, 'delete_objects before the intent receipt'
            intent = json.loads(self.s3.objects[intents[-1]])
            for item in a['Delete']['Objects']:
                assert any(o2['Key'] == item['Key'] and o2['VersionId'] == item['VersionId'] for o2 in intent['objects']), 'deletion outside the intent'
                self.deleted.append((a['Bucket'], item['Key'], item['VersionId']))
                self.objects[a['Bucket'], item['Key']].remove(item['VersionId'])
            return {'Deleted': [{'Key': i['Key'], 'VersionId': i['VersionId']} for i in a['Delete']['Objects']]}
        if s == 's3' and o == 'delete_object':
            # m1: the intent receipt names every key and version before the first deletion (delete-uploads'
            # intent, or erase-member's second sweep after it; the latest one written governs).
            intents = [k for k in self.s3.objects if k.endswith(('/delete-uploads-intent.json', '/erase-objects-intent.json'))]
            assert intents, 'delete_object before the intent receipt'
            intent = json.loads(self.s3.objects[intents[-1]])
            assert any(f['key'] == a['Key'] and any(v['VersionId'] == a['VersionId'] for v in f['versions']) for f in intent['files']), 'deletion outside the intent'
            if intents[-1].endswith('/erase-objects-intent.json'):
                # PR #163 recheck MAJOR-2: the same run's manifest receipt (the full key list) is written before its intent.
                assert intents[-1].replace('erase-objects-intent', 'erase-objects-manifest') in self.s3.objects, 'erasure sweep before its manifest receipt'
            if self.fail_delete_after is not None and len(self.deleted) >= self.fail_delete_after:
                raise RuntimeError('synthetic S3 failure')
            self.deleted.append((a['Bucket'], a['Key'], a['VersionId']))
            self.objects[a['Bucket'], a['Key']].remove(a['VersionId'])
            return {}
        if s == 'ecs' and o == 'update_service' and a.get('forceNewDeployment'):
            # m2: the intent receipt precedes the one mutation.
            assert any(k.endswith('/restart-intent.json') for k in self.s3.objects), 'update_service before the intent receipt'
            self.forced += 1
            return {'service': {'deployments': [{'id': 'ecs-svc/1', 'rolloutState': 'IN_PROGRESS'}]}}
        return super()._call(s, o, a)


class AdmissionTests(unittest.TestCase):
    def setUp(self):
        environment = patch.dict('os.environ', {'GITHUB_ACTIONS': 'false'})
        environment.start(); self.addCleanup(environment.stop)
        manifest = {'source': {'schema_manifest_sha256': 'a' * 64, 'deployment_contract_sha256': 'b' * 64}}
        self.state = fixture(manifest)
        live = self.state['live']
        live['outputs'].update(PublicTaskSubnets='subnet-0123456789abcdef0,subnet-0123456789abcdef1', TaskSecurityGroup='sg-0123456789abcdef0',
                               OperatorInvitationInputSecretArn=INPUT_ARN, ProviderCapabilitySecretArn=CAPABILITY_ARN, EvidenceBucket=BUCKET)
        live['parameters'].update(ProviderManagementSecretArn=MANAGEMENT_ARN, ProviderManagementUrl='https://auth.example.test',
                                  CleanTrialOrganizationId=ORG)
        live['config']['clean_trial_organization_id'] = ORG
        operator = self.state['baseline']['definitions']['OperatorTaskDefinition']['containerDefinitions'][0]
        operator['name'] = 'operator'
        operator['logConfiguration'] = {'logDriver': 'awslogs', 'options': {'awslogs-group': '/genui/operator', 'awslogs-stream-prefix': 'genui-operator'}}
        self.s3 = MemoryS3(self.state)
        self.store = Store(self.s3, 'bucket', 'beta')
        self.aws = TrialAWS(self.state, self.s3, manifest)
        self.expected = digest(self.state)
        self.tmp = tempfile.TemporaryDirectory(); self.addCleanup(self.tmp.cleanup)
        self.output = Path(self.tmp.name) / 'result.json'
        fd = os.open(self.output, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600); os.close(fd)
        self.recipients = [{'email': 'ada@example.test', 'note': 'Ada L.'}, {'email': 'bob@example.test', 'note': 'Bob M.'}]
        self.identifiers = {'jwt_iss': 'https://auth.example.test/tenant', 'tenants': [
            {'genui_org_uuid': ORG, 'tenant_id': 'ten_trial', 'slug': 'trial', 'client_id': 'c1'}]}

    def replace_state(self):
        self.s3.objects['beta/state.json'] = encoded(self.state)
        self.aws.state = copy.deepcopy(self.state)
        self.expected = digest(self.state)

    def trial(self, expected=None, organization=ORG, run_id='00000000-0000-4000-8000-00000000aaaa'):
        return Trial(self.aws, self.store, expected or self.expected, organization, run_id=run_id)

    def issue_results(self, count):
        return [(0, {'code_id': '00000000-0000-4000-8000-0000000000c%d' % n, 'code_digest': None, 'kind': 'member_invite', 'expires_at': '2026-12-12T00:00:00Z',
                     'provider_invitation': {'state': 'confirmed'}}) for n in range(count)]

    def receipts(self):
        return {k: json.loads(v) for k, v in self.s3.objects.items() if k.startswith('beta/promotions/admission-')}

    def assert_nothing_mutated(self):
        self.assertEqual(self.aws.puts, [])
        self.assertEqual(self.aws.run_requests, [])
        self.assertEqual(self.aws.deleted, [])
        self.assertEqual(self.aws.forced, 0)
        self.assertEqual(self.receipts(), {})
        self.assertEqual(self.s3.objects['beta/state.json'], encoded(self.state))

    # --- issue -------------------------------------------------------------------------------

    def run_issue(self, count=2, with_notes=True, recipients=None, identifiers=None, expires_days=14):
        trial = self.trial()
        # The digests are drawn inside; bind each scripted result to the request it answers.
        results = self.issue_results(count)
        original = self.aws._call
        def bind(s, o, a):
            if s == 'ecs' and o == 'run_task' and self.aws.results:
                command = a['overrides']['containerOverrides'][0]['command']
                self.aws.results[0][1]['code_digest'] = command[command.index('--code-digest') + 1]
                if '--note' in command:  # APP-230 item 8: as an operator image before APP-230 item 8 prints it, the note echoed
                    self.aws.results[0][1]['note'] = command[command.index('--note') + 1]
            return original(s, o, a)
        self.aws._call = bind
        self.aws.results = results
        return trial, trial.issue(recipients if recipients is not None else self.recipients, identifiers or self.identifiers, count, with_notes, expires_days, self.output)

    def test_issue_mints_locally_writes_then_clears_the_input_and_runs_one_noted_task_per_code(self):
        trial, public = self.run_issue()
        self.assertEqual((public['status'], public['issued'], public['failed'], public['not_issued']), ('issued', 2, 0, 0))
        self.assertEqual((public['capabilities_before'], public['capabilities_max'], public['input_cleared']), (0, 128, True))
        # The one-shot input: written once with both entries, then the empty document twice (ADR-003, APP-230 item 8), in that order.
        self.assertEqual([arn for arn, _ in self.aws.puts], [INPUT_ARN, INPUT_ARN, INPUT_ARN])
        written = json.loads(self.aws.puts[0][1])
        self.assertEqual(written['format'], 'forma:operator-invitation-input:v1')
        self.assertEqual([e['email'] for e in written['invitations']], ['ada@example.test', 'bob@example.test'])
        self.assertTrue(all(e['role'] == 'user' and e['issuer'] == self.identifiers['jwt_iss'] and e['tenant'] == 'ten_trial' and e['organization_id'] == ORG
                            for e in written['invitations']))
        self.assertEqual((self.aws.puts[1][1], self.aws.puts[2][1]), ('{}', '{}'))
        self.assertEqual(self.aws.secrets[INPUT_ARN], '{}')
        # The address-bearing version (v1) carries no staging label any more: only the two empty versions do.
        self.assertEqual(self.aws.stages[INPUT_ARN], {'AWSCURRENT': 'v3', 'AWSPREVIOUS': 'v2'})
        staged = next(v for k, v in self.receipts().items() if k.endswith('/invitation-input-staged.json'))
        self.assertEqual((staged['staged_versions'], staged['cleared_versions']), (['v2', 'v3'], ['v2', 'v3']))
        # One task per code, the documented override with only its flag values replaced, in the documented request shape.
        self.assertEqual(len(self.aws.run_requests), 2)
        for index, request in enumerate(self.aws.run_requests):
            command = request['overrides']['containerOverrides'][0]['command']
            self.assertEqual(command[:2], ['admission', 'issue'])
            self.assertEqual(command[command.index('--organization') + 1], ORG)
            self.assertEqual(command[command.index('--code-digest') + 1], written['invitations'][index]['code_digest'])
            self.assertEqual(command[command.index('--note') + 1], self.recipients[index]['note'])
            self.assertEqual(command[command.index('--expires-days') + 1], '14')
            self.assertIn('--provider-input-from-secret', command); self.assertIn('--authoring-only', command)
            self.assertNotIn('ada@example.test', json.dumps(request)); self.assertNotIn('bob@example.test', json.dumps(request))
            self.assertEqual((request['cluster'], request['launchType'], request['count'], request['enableExecuteCommand']), ('beta', 'FARGATE', 1, False))
            self.assertEqual(request['taskDefinition'], self.state['live']['outputs']['OperatorTaskDefinition'])
        # The codes went only to the private file; the public result and receipts carry digests, never codes or addresses.
        record = json.loads(self.output.read_bytes())
        self.assertEqual(stat.S_IMODE(self.output.stat().st_mode), 0o600)
        self.assertEqual((record['status'], record['issued'], record['input_cleared']), ('issued', 2, True))
        self.assertEqual([c['outcome'] for c in record['codes']], ['issued', 'issued'])
        for entry, invitation in zip(record['codes'], written['invitations']):
            self.assertEqual(entry['code_digest'], invitation['code_digest'])
            raw = trial.admission.normalize_code(entry['code'])
            self.assertEqual(trial.admission.code_digest(raw), entry['code_digest'])
            self.assertTrue(entry['code_id'].startswith('00000000-0000-4000-8000-0000000000c'))
        everything = json.dumps(public) + json.dumps(self.receipts())
        for private in [c['code'] for c in record['codes']] + ['ada@example.test', 'bob@example.test']:
            self.assertNotIn(private, everything)
        names = sorted(k.rsplit('/', 1)[-1] for k in self.receipts())
        self.assertEqual(names, ['invitation-input-cleared-2.json', 'invitation-input-cleared.json', 'invitation-input-staged.json',
                                 'invitation-input-written.json', 'issue-1-run.json', 'issue-1-stopped.json',
                                 'issue-2-run.json', 'issue-2-stopped.json', 'issue-summary.json'])
        self.assertEqual(public['code_digests'], [i['code_digest'] for i in written['invitations']])
        self.assertEqual(self.s3.objects['beta/state.json'], encoded(self.state))  # the canonical state is never changed
        # Recheck 2 of PR #163: the note ("who it is for", a person's name) reaches the task and never a receipt. Both
        # receipts of every issued code carry the command with the note's value redacted: the RunTask request, the
        # response's echo of the overrides, and the stopped receipt's command. Everything else of the command is as sent.
        receipts = self.receipts()
        notes = [r['note'] for r in self.recipients]
        self.assertTrue(all(isinstance(n, str) and len(n) >= 3 for n in notes), notes)
        for note in notes:
            self.assertNotIn(note, json.dumps(receipts))
        for index, request in enumerate(self.aws.run_requests):
            sent = request['overrides']['containerOverrides'][0]['command']
            redacted = [admission.NOTE_REDACTED if i and sent[i - 1] == '--note' else v for i, v in enumerate(sent)]
            self.assertNotEqual(sent, redacted)
            run = next(v for k, v in receipts.items() if k.endswith('issue-%d-run.json' % (index + 1)))
            stopped = next(v for k, v in receipts.items() if k.endswith('issue-%d-stopped.json' % (index + 1)))
            self.assertEqual(run['request']['overrides']['containerOverrides'][0]['command'], redacted)
            self.assertEqual(run['response']['tasks'][0]['overrides']['containerOverrides'][0]['command'], redacted)
            self.assertEqual(stopped['command'], redacted)
            self.assertEqual(dict(run['request'], overrides=None), dict(request, overrides=None))
            # APP-230 item 8: the task's printed result echoed the note (the fake prints it as the operator did); the stopped
            # receipt keeps the result with that one value redacted and every other field as printed.
            printed = self.aws.tasks[stopped['task_arn']][1]
            self.assertEqual(printed['note'], notes[index])
            self.assertEqual(stopped['result'], dict(printed, note=admission.NOTE_REDACTED))
        # The helper alone: both flag forms, at any depth, and nothing else touched (the input is not changed).
        raw = {'a': [['admission', 'issue', '--note', 'Ada L.', '--expires-days', '14'], {'command': ['--note=Bob K.', '--note']}], 'note': 'kept: not a flag'}
        self.assertEqual(admission.redact_notes(raw), {'a': [['admission', 'issue', '--note', '[redacted]', '--expires-days', '14'],
                                                             {'command': ['--note=[redacted]', '--note']}], 'note': 'kept: not a flag'})
        self.assertEqual(raw['a'][0][3], 'Ada L.')
        # And the result helper: every `note` key with a string value, at any depth; null, other keys and the input untouched.
        result = {'note': 'Ada L.', 'codes': [{'code_id': 'c1', 'note': 'Bob K.'}, {'code_id': 'c2', 'note': None}], 'notes': 'x', 'code_notes_cleared': 1}
        self.assertEqual(admission.redact_result_notes(result), {'note': '[redacted]', 'codes': [{'code_id': 'c1', 'note': '[redacted]'},
                         {'code_id': 'c2', 'note': None}], 'notes': 'x', 'code_notes_cleared': 1})
        self.assertEqual((result['note'], result['codes'][0]['note']), ('Ada L.', 'Bob K.'))
        self.assertIsNone(admission.redact_result_notes(None))

    def test_issue_without_notes_uses_the_unnoted_override_and_ignores_notes(self):
        _, public = self.run_issue(with_notes=False, recipients=[{'email': 'ada@example.test'}, {'email': 'bob@example.test', 'note': 'x'}])
        self.assertEqual(public['status'], 'issued')
        for request in self.aws.run_requests:
            self.assertNotIn('--note', request['overrides']['containerOverrides'][0]['command'])

    def test_a_failed_task_stops_the_wave_and_still_clears_the_input(self):
        trial = self.trial()
        self.aws.results = [(1, {'refused': 'note_unsupported'})]
        with self.assertRaises(Refused):
            trial.issue(self.recipients, self.identifiers, 2, True, 14, self.output)
        self.assertEqual(len(self.aws.run_requests), 1)
        self.assertEqual(self.aws.secrets[INPUT_ARN], '{}')
        self.assertEqual([arn for arn, _ in self.aws.puts], [INPUT_ARN, INPUT_ARN, INPUT_ARN])
        self.assertEqual(self.aws.stages[INPUT_ARN], {'AWSCURRENT': 'v3', 'AWSPREVIOUS': 'v2'})
        record = json.loads(self.output.read_bytes())
        self.assertEqual((record['status'], record['issued'], record['failed'], record['input_cleared']), ('incomplete', 0, 1, True))
        self.assertEqual([c['outcome'] for c in record['codes']], ['failed', 'not-issued'])
        self.assertEqual(record['codes'][0]['refused'], 'note_unsupported')
        self.assertTrue(all('code' in c for c in record['codes']))  # the minted codes are kept for the record

    def test_a_lost_run_task_or_clear_failure_keeps_the_codes_and_reports_the_secret(self):
        trial = self.trial()
        self.aws.results = []  # RunTask answers with a failure and no task
        with self.assertRaises(Refused):
            trial.issue(self.recipients, self.identifiers, 2, True, 14, self.output)
        self.assertEqual(self.aws.secrets[INPUT_ARN], '{}')
        self.assertEqual(json.loads(self.output.read_bytes())['input_cleared'], True)
        # The clear itself failing: the file says so and the command refuses.
        self.setUp()
        trial = self.trial()
        self.aws.results = self.issue_results(2)
        original = self.aws._call
        def failing_clear(s, o, a):
            if s == 'secretsmanager' and o == 'put_secret_value' and a['SecretString'] == '{}':
                raise TimeoutError('lost')
            return original(s, o, a)
        self.aws._call = failing_clear
        with self.assertRaises(Refused):
            trial.issue(self.recipients, self.identifiers, 2, True, 14, self.output)
        record = json.loads(self.output.read_bytes())
        self.assertFalse(record['input_cleared'])
        self.assertNotEqual(self.aws.secrets[INPUT_ARN], '{}')
        self.assertEqual(len(record['codes']), 2)

    def test_one_empty_put_is_not_a_clear_the_address_bearing_version_must_leave_every_stage(self):
        """APP-230 item 8 (ADR-003): emptying the input takes two puts, because one only moves the address-bearing version
        to AWSPREVIOUS. A lost second put, or a staged version the front did not write, leaves `input_cleared` false
        and the command refuses, with the codes kept in the private file."""
        trial = self.trial()
        self.aws.results = self.issue_results(2)
        original, empties = self.aws._call, []
        def second_clear_lost(s, o, a):
            if s == 'secretsmanager' and o == 'put_secret_value' and a['SecretString'] == '{}':
                empties.append(a['ClientRequestToken'])
                if len(empties) == 2:
                    raise TimeoutError('lost')
            return original(s, o, a)
        self.aws._call = second_clear_lost
        with self.assertRaises(Refused) as refused:
            trial.issue(self.recipients, self.identifiers, 2, True, 14, self.output)
        self.assertIn('not confirmed empty', str(refused.exception))
        self.assertEqual(len(set(empties)), 2)  # each put has its own client request token
        self.assertEqual(self.aws.secrets[INPUT_ARN], '{}')  # the current value is empty ...
        self.assertIn('ada@example.test', self.aws.puts[0][1])
        self.assertEqual(self.aws.stages[INPUT_ARN]['AWSPREVIOUS'], 'v1')  # ... and the addresses are still AWSPREVIOUS
        record = json.loads(self.output.read_bytes())
        self.assertEqual((record['input_cleared'], len(record['codes'])), (False, 2))
        # Both puts land, but describe_secret shows another staged version (one the front did not write): not a clear.
        self.setUp()
        trial = self.trial()
        self.aws.extra_staged[INPUT_ARN] = {'v-foreign': ['custom-label']}
        with self.assertRaises(Refused):
            self.aws.results = self.issue_results(2)
            trial.issue(self.recipients, self.identifiers, 2, True, 14, self.output)
        self.assertEqual(self.aws.stages[INPUT_ARN], {'AWSCURRENT': 'v3', 'AWSPREVIOUS': 'v2'})
        self.assertFalse(json.loads(self.output.read_bytes())['input_cleared'])
        staged = next(v for k, v in self.receipts().items() if k.endswith('/invitation-input-staged.json'))
        self.assertEqual((staged['staged_versions'], staged['cleared_versions']), (['v-foreign', 'v2', 'v3'], ['v2', 'v3']))

    def test_a_denied_stage_check_after_both_empty_puts_refuses_with_its_own_text(self):
        """APP-230 item 8 review: an operator identity without secretsmanager:DescribeSecret on the input. Both empty
        puts land, `input_cleared` is false and the refusal says the stages are unconfirmed, not that a leftover exists."""
        trial = self.trial()
        self.aws.results = self.issue_results(2)
        original = self.aws._call
        def denied_describe(s, o, a):
            if s == 'secretsmanager' and o == 'describe_secret':
                raise PermissionError('AccessDeniedException')
            return original(s, o, a)
        self.aws._call = denied_describe
        with self.assertRaises(Refused) as refused:
            trial.issue(self.recipients, self.identifiers, 2, True, 14, self.output)
        self.assertIn('staging labels could not be read', str(refused.exception))
        self.assertIn('DescribeSecret', str(refused.exception))
        self.assertEqual([text for _, text in self.aws.puts][1:], ['{}', '{}'])
        self.assertEqual(self.aws.stages[INPUT_ARN], {'AWSCURRENT': 'v3', 'AWSPREVIOUS': 'v2'})
        record = json.loads(self.output.read_bytes())
        self.assertEqual((record['input_cleared'], record['input_stage_check'], len(record['codes'])), (False, 'unreadable', 2))
        staged = next(v for k, v in self.receipts().items() if k.endswith('/invitation-input-staged.json'))
        self.assertEqual((staged['staged_versions'], staged['cleared_versions'], staged['check_error']), (None, ['v2', 'v3'], 'PermissionError'))

    def test_the_clear_needs_two_distinct_version_ids_and_an_empty_current_value(self):
        """APP-230 item 8 review: each conjunct of the clear's verdict is proven. A put response without a VersionId,
        or two puts answering one id, with describe_secret showing nothing staged, is not a clear; nor is a clean
        stage map whose current value is not the empty document."""
        def run(patch_call):
            self.setUp()
            trial = self.trial()
            self.aws.results = self.issue_results(2)
            original, empties = self.aws._call, []
            self.aws._call = lambda s, o, a: patch_call(original, empties, s, o, a)
            with self.assertRaises(Refused) as refused:
                trial.issue(self.recipients, self.identifiers, 2, True, 14, self.output)
            self.assertIn('not confirmed empty', str(refused.exception))
            self.assertEqual(len(empties), 2)
            self.assertFalse(json.loads(self.output.read_bytes())['input_cleared'])

        def no_version_id(original, empties, s, o, a):
            response = original(s, o, a)
            if s == 'secretsmanager' and o == 'put_secret_value' and a['SecretString'] == '{}':
                empties.append(a['ClientRequestToken'])
                return {} if len(empties) == 2 else response
            if s == 'secretsmanager' and o == 'describe_secret':
                return {'ARN': a['SecretId'], 'VersionIdsToStages': {}}
            return response
        run(no_version_id)

        def one_id_twice(original, empties, s, o, a):
            response = original(s, o, a)
            if s == 'secretsmanager' and o == 'put_secret_value' and a['SecretString'] == '{}':
                empties.append(a['ClientRequestToken'])
                return {'VersionId': 'v-same'}
            if s == 'secretsmanager' and o == 'describe_secret':
                return {'ARN': a['SecretId'], 'VersionIdsToStages': {'v-same': ['AWSCURRENT']}}
            return response
        run(one_id_twice)

        def current_not_empty(original, empties, s, o, a):
            if s == 'secretsmanager' and o == 'put_secret_value' and a['SecretString'] == '{}':
                empties.append(a['ClientRequestToken'])
            if s == 'secretsmanager' and o == 'get_secret_value' and a['SecretId'] == INPUT_ARN and len(empties) == 2:
                return {'SecretString': '{"invitations": []}'}
            return original(s, o, a)
        run(current_not_empty)

    def test_a_written_put_whose_receipt_fails_is_still_cleared(self):
        """APP-230 item 8 review: the input put lands but its receipt write fails. The addresses would stay AWSCURRENT;
        the put sits inside the try, so the finally empties the secret twice and the command still refuses."""
        trial = self.trial()
        self.aws.results = self.issue_results(2)
        immutable = self.store.immutable
        def failing_written(key, value):
            if key.endswith('/invitation-input-written.json'):
                raise TimeoutError('receipt lost')
            return immutable(key, value)
        self.store.immutable = failing_written
        with self.assertRaises(TimeoutError):
            trial.issue(self.recipients, self.identifiers, 2, True, 14, self.output)
        self.assertIn('ada@example.test', self.aws.puts[0][1])
        self.assertEqual([text for _, text in self.aws.puts][1:], ['{}', '{}'])
        self.assertEqual(self.aws.secrets[INPUT_ARN], '{}')
        self.assertEqual(self.aws.run_requests, [])
        record = json.loads(self.output.read_bytes())
        self.assertEqual((record['status'], record['input_cleared'], len(record['codes'])), ('incomplete', True, 2))

    def test_list_keeps_every_note_out_of_its_receipts_and_gives_them_to_the_caller(self):
        """APP-230 item 8 (final recheck of PR #163, MINOR 1): every code in a list result carries its note beside the
        redeemer's principal id. The caller's output keeps the notes; the list's stopped receipt carries every one
        as `[redacted]`, and a code with no note keeps its null."""
        trial = self.trial()
        codes = [{'code_id': '00000000-0000-4000-8000-0000000000c1', 'status': 'redeemed', 'note': 'Ada L.',
                  'redemptions': [{'principal_id': PRINCIPAL}]},
                 {'code_id': '00000000-0000-4000-8000-0000000000c2', 'status': 'active', 'note': 'Bob M.', 'redemptions': []},
                 {'code_id': '00000000-0000-4000-8000-0000000000c3', 'status': 'active', 'note': None, 'redemptions': []}]
        self.aws.results = [(0, {'organization_id': ORG, 'codes': copy.deepcopy(codes), 'truncated': False})]
        listed = trial.list_codes()
        self.assertEqual(listed['codes'], codes)
        receipts = self.receipts()
        self.assertEqual(sorted(k.rsplit('/', 1)[-1] for k in receipts), ['list-1-run.json', 'list-1-stopped.json'])
        for name in ['Ada L.', 'Bob M.']:
            self.assertNotIn(name, json.dumps(receipts))
        stopped = next(v for k, v in receipts.items() if k.endswith('/list-1-stopped.json'))
        self.assertEqual([c['note'] for c in stopped['result']['codes']], ['[redacted]', '[redacted]', None])
        self.assertEqual([dict(c, note=None) for c in stopped['result']['codes']], [dict(c, note=None) for c in codes])

    def test_every_precondition_refuses_before_any_write(self):
        cases = []
        def wrong_account(): self.aws.account = '111111111111'
        def wrong_stack_organization(): self.state['live']['parameters']['CleanTrialOrganizationId'] = OTHER_ORG; self.replace_state()
        def wrong_config_organization(): self.state['live']['config']['clean_trial_organization_id'] = OTHER_ORG; self.replace_state()
        def stale_hash(): self.expected = '0' * 64
        def held_lock(): self.state['active'] = {'owner': 'x', 'promotion_id': 'p'}; self.replace_state()
        def workflow_identity(): self.aws.phase = 'execute'
        def input_not_cleared(): self.aws.secrets[INPUT_ARN] = json.dumps({'format': 'forma:operator-invitation-input:v1', 'invitations': []})
        def too_many_capabilities(): self.aws.secrets[CAPABILITY_ARN] = json.dumps(dict(capability(n) for n in range(127)))
        def no_task_definition(): del self.state['live']['outputs']['OperatorTaskDefinition']; self.replace_state()
        def no_operator_image(): self.state['live']['parameters']['OperatorImageDigest'] = ''; self.replace_state()
        def no_management_secret(): self.state['live']['parameters']['ProviderManagementSecretArn'] = ''; self.replace_state()
        def no_management_url(): self.state['live']['parameters']['ProviderManagementUrl'] = ''; self.replace_state()
        def no_input_secret_output(): del self.state['live']['outputs']['OperatorInvitationInputSecretArn']; self.replace_state()
        def github_actions(): os.environ['GITHUB_ACTIONS'] = 'true'
        for name, prepare in [('wrong account', wrong_account), ('wrong stack organization', wrong_stack_organization),
                              ('wrong canonical organization', wrong_config_organization), ('stale state hash', stale_hash), ('held lock', held_lock),
                              ('workflow identity', workflow_identity), ('input secret not cleared', input_not_cleared),
                              ('too many capabilities', too_many_capabilities), ('no task definition', no_task_definition),
                              ('no operator image', no_operator_image), ('no management secret', no_management_secret),
                              ('no management url', no_management_url), ('no input secret output', no_input_secret_output),
                              ('github actions', github_actions)]:
            with self.subTest(case=name):
                self.setUp(); prepare()
                with self.assertRaises(Refused):
                    trial = self.trial()
                    self.aws.results = self.issue_results(2)
                    trial.issue(self.recipients, self.identifiers, 2, True, 14, self.output)
                self.assert_nothing_mutated()
                cases.append(name)
        self.assertEqual(len(cases), 14)
        # 126 existing plus 2 fits exactly; 127 plus 2 refused above.
        self.setUp(); self.aws.secrets[CAPABILITY_ARN] = json.dumps(dict(capability(n) for n in range(126)))
        _, public = self.run_issue()
        self.assertEqual((public['capabilities_before'], public['issued']), (126, 2))

    def test_recipient_and_argument_refusals_write_nothing(self):
        bad = [
            ('count differs', dict(count=3)),
            ('zero', dict(count=0, recipients=[])),
            ('repeated address', dict(recipients=[{'email': 'ada@example.test', 'note': 'a'}, {'email': 'ADA@example.test', 'note': 'b'}])),
            ('malformed address', dict(recipients=[{'email': 'ada example.test', 'note': 'a'}, {'email': 'bob@example.test', 'note': 'b'}])),
            ('missing note', dict(recipients=[{'email': 'ada@example.test'}, {'email': 'bob@example.test', 'note': 'b'}])),
            ('long note', dict(recipients=[{'email': 'ada@example.test', 'note': 'x' * 201}, {'email': 'bob@example.test', 'note': 'b'}])),
            ('unknown field', dict(recipients=[{'email': 'ada@example.test', 'note': 'a', 'phone': '1'}, {'email': 'bob@example.test', 'note': 'b'}])),
            ('expiry out of range', dict(expires_days=31)),
            ('no tenant for organization', dict(identifiers={'jwt_iss': 'https://auth.example.test/t', 'tenants': []})),
            ('two tenants', dict(identifiers={'jwt_iss': 'i', 'tenants': [{'genui_org_uuid': ORG, 'tenant_id': 'a'}, {'genui_org_uuid': ORG, 'tenant_id': 'b'}]})),
        ]
        for name, overrides in bad:
            with self.subTest(case=name):
                self.setUp()
                with self.assertRaises(Refused):
                    self.run_issue(**overrides)
                self.assert_nothing_mutated()
        with self.assertRaises(Refused):
            self.setUp(); self.aws.results = self.issue_results(65)
            self.trial().issue([{'email': 'u%d@example.test' % n, 'note': 'n%d' % n} for n in range(65)], self.identifiers, 65, True, 14, self.output)
        self.assert_nothing_mutated()

    # --- the task commands ----------------------------------------------------------------------

    def test_list_revoke_and_grant_admin_run_exactly_their_documented_overrides(self):
        trial = self.trial()
        code = '00000000-0000-4000-8000-0000000000c1'
        self.aws.results = [(0, {'organization_id': ORG, 'codes': [{'code_id': code, 'status': 'active', 'note': 'Ada L.'}], 'truncated': False}),
                            (0, {'code_id': code, 'status': 'revoked', 'changed': True, 'provider_revocations_pending': 1, 'capability_phase': 'completed'}),
                            (0, {'principal_id': PRINCIPAL, 'role': 'admin', 'role_before': 'member', 'changed': True, 'membership_epoch': 2})]
        listed = trial.list_codes()
        self.assertEqual((listed['status'], listed['count'], listed['by_status']), ('listed', 1, {'active': 1}))
        self.assertEqual(self.aws.run_requests[0]['overrides']['containerOverrides'][0]['command'], ['admission', 'list', '--organization', ORG])
        revoked = trial.revoke(code)
        self.assertEqual((revoked['status'], revoked['changed'], revoked['capability_phase']), ('revoked', True, 'completed'))
        self.assertEqual(self.aws.run_requests[1]['overrides']['containerOverrides'][0]['command'], ['admission', 'revoke', '--organization', ORG, '--code-id', code])
        granted = trial.grant_admin(PRINCIPAL)
        self.assertEqual((granted['status'], granted['role'], granted['role_before']), ('granted', 'admin', 'member'))
        self.assertEqual(self.aws.run_requests[2]['overrides']['containerOverrides'][0]['command'],
                         ['admission', 'set-role', '--organization', ORG, '--principal', PRINCIPAL, '--role', 'admin'])
        self.aws.results = [(0, {'principal_id': PRINCIPAL, 'role': 'member', 'role_before': 'admin', 'changed': True, 'membership_epoch': 3})]
        ungranted = trial.revoke_admin(PRINCIPAL)
        self.assertEqual((ungranted['status'], ungranted['role'], ungranted['membership_epoch']), ('revoked-admin', 'member', 3))
        self.assertEqual(self.aws.run_requests[3]['overrides']['containerOverrides'][0]['command'],
                         ['admission', 'set-role', '--organization', ORG, '--principal', PRINCIPAL, '--role', 'member'])
        # ADR-021: set-role names any of the five roles; the task's answer must carry the role asked for.
        self.aws.results = [(0, {'principal_id': PRINCIPAL, 'role': 'viewer', 'role_before': 'member', 'changed': True, 'membership_epoch': 4})]
        viewer = trial.set_role(PRINCIPAL, 'viewer')
        self.assertEqual((viewer['status'], viewer['role'], viewer['membership_epoch']), ('role-set', 'viewer', 4))
        self.assertEqual(self.aws.run_requests[4]['overrides']['containerOverrides'][0]['command'],
                         ['admission', 'set-role', '--organization', ORG, '--principal', PRINCIPAL, '--role', 'viewer'])
        self.assertEqual(self.aws.puts, [])  # none of these touches the input secret
        for request in self.aws.run_requests:
            self.assertEqual(request['startedBy'][:7], 'app078-')
            self.assertEqual(len(request['clientToken']), 64)
        self.assertEqual(len({r['clientToken'] for r in self.aws.run_requests}), 5)
        # A failed task, a refused role change, a malformed id, an unknown role and a foreign organization in the override refuse.
        self.aws.results = [(1, {'refused': 'code_unknown'}), (1, {'refused': 'last_owner'})]
        with self.assertRaises(Refused): trial.revoke(code)
        with self.assertRaises(Refused): trial.set_role(PRINCIPAL, 'member')
        with self.assertRaises(Refused): trial.revoke('not-a-uuid')
        with self.assertRaises(Refused): trial.grant_admin(PRINCIPAL.upper())
        with self.assertRaises(Refused): trial.revoke_admin('x')
        with self.assertRaises(Refused): trial.set_role(PRINCIPAL, 'teacher')
        with self.assertRaises(Refused): trial.compose('admission-list-northstar', [])
        with self.assertRaises(Refused): trial.compose('migrate', [])
        self.assertEqual(len(self.aws.run_requests), 7)

    def test_grant_and_revoke_reviewer_run_their_documented_overrides(self):
        trial = self.trial()
        app, work = '0000000a-0000-4000-8000-000000000065', '0000000b-0000-4000-8000-00000000006c'  # letters, so .upper() is not the same id
        self.aws.results = [(0, {'principal_id': PRINCIPAL, 'permission': 'record_review', 'changed': True, 'membership_epoch': 1}),
                            (0, {'principal_id': PRINCIPAL, 'permission': 'record_review', 'changed': True, 'membership_epoch': 2})]
        granted = trial.grant_reviewer(PRINCIPAL, app, work)
        self.assertEqual((granted['status'], granted['permission']), ('granted-reviewer', 'record_review'))
        self.assertEqual(self.aws.run_requests[0]['overrides']['containerOverrides'][0]['command'],
                         ['admission', 'grant-permission', '--organization', ORG, '--principal', PRINCIPAL, '--permission', 'record_review', '--app', app, '--work', work])
        revoked = trial.revoke_reviewer(PRINCIPAL, app, work)
        self.assertEqual((revoked['status'], revoked['membership_epoch']), ('revoked-reviewer', 2))
        self.assertEqual(self.aws.run_requests[1]['overrides']['containerOverrides'][0]['command'],
                         ['admission', 'revoke-permission', '--organization', ORG, '--principal', PRINCIPAL, '--permission', 'record_review', '--app', app, '--work', work])
        self.assertEqual(len({r['clientToken'] for r in self.aws.run_requests}), 2)
        self.assertEqual(self.aws.puts, [])
        # A pre-0024 database refuses the grant in the task; malformed ids refuse before any task.
        self.aws.results = [(1, {'refused': 'permission_unsupported'})]
        with self.assertRaises(Refused): trial.grant_reviewer(PRINCIPAL, app, work)
        for bad in [(PRINCIPAL, 'x', work), (PRINCIPAL, app, work.upper()), ('x', app, work)]:
            with self.assertRaises(Refused): trial.revoke_reviewer(*bad)
            with self.assertRaises(Refused): trial.grant_reviewer(*bad)
        self.assertEqual(len(self.aws.run_requests), 3)

    def test_delete_uploads_removes_every_version_of_the_listed_keys_only(self):
        trial = self.trial()
        box, files = '33333333-4444-4555-8666-777777777777', ['aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeee%d' % n for n in range(2)]
        keys = ['o/%s/b/%s/f/%s' % (ORG, box, f) for f in files]
        self.aws.objects = {(BUCKET, keys[0]): ['v1', 'v2', 'dm-1'], (BUCKET, keys[1]): ['v3']}
        self.aws.results = [(0, {'organization_id': ORG, 'principal_id': PRINCIPAL, 'count': 2, 'truncated': False, 'files': [
            {'box_id': box, 'file_id': files[0], 'object_key': keys[0], 'byte_length': 10, 'content_digest': 'sha256:' + 'a' * 64, 'kind': 'pdf'},
            {'box_id': box, 'file_id': files[1], 'object_key': keys[1], 'byte_length': 20, 'content_digest': 'sha256:' + 'b' * 64, 'kind': 'csv'}]})]
        result = trial.delete_uploads(PRINCIPAL)
        self.assertEqual((result['status'], result['files'], result['versions'], result['keys']), ('deleted', 2, 4, keys))
        self.assertEqual(sorted(self.aws.deleted), sorted([(BUCKET, keys[0], 'v1'), (BUCKET, keys[0], 'v2'), (BUCKET, keys[0], 'dm-1'), (BUCKET, keys[1], 'v3')]))
        self.assertEqual(self.aws.run_requests[0]['overrides']['containerOverrides'][0]['command'],
                         ['admission', 'list-box-files', '--organization', ORG, '--principal', PRINCIPAL])
        receipts = self.receipts()
        self.assertEqual(sorted(k.rsplit('/', 1)[-1] for k in receipts),
                         ['delete-%s.json' % files[0], 'delete-%s.json' % files[1], 'delete-uploads-intent.json', 'list-box-files-1-run.json', 'list-box-files-1-stopped.json'])
        intent = next(v for k, v in receipts.items() if k.endswith('delete-uploads-intent.json'))
        self.assertEqual((intent['bucket'], intent['principal_id'], intent['versions'], [f['key'] for f in intent['files']]), (BUCKET, PRINCIPAL, 4, keys))
        self.assertEqual([v['VersionId'] for v in intent['files'][0]['versions']], ['v1', 'v2', 'dm-1'])
        # A key outside this organization's box files, a truncated listing or a failed task deletes nothing.
        for name, files_result in [
            ('foreign organization', (0, {'files': [{'box_id': box, 'file_id': files[0], 'object_key': 'o/%s/b/%s/f/%s' % (OTHER_ORG, box, files[0])}], 'truncated': False})),
            ('source object', (0, {'files': [{'box_id': box, 'file_id': files[0], 'object_key': 'o/%s/s/%s' % (ORG, files[0])}], 'truncated': False})),
            ('key names another file', (0, {'files': [{'box_id': box, 'file_id': files[1], 'object_key': keys[0]}], 'truncated': False})),
            ('file id not a uuid', (0, {'files': [{'box_id': box, 'file_id': '../x', 'object_key': keys[0]}], 'truncated': False})),
            ('box id missing', (0, {'files': [{'file_id': files[0], 'object_key': keys[0]}], 'truncated': False})),
            ('truncated', (0, {'files': [], 'truncated': True})),
            ('failed task', (1, {'refused': 'member_unknown'}))]:
            with self.subTest(case=name):
                self.aws.deleted = []; self.aws.results = [files_result]
                self.aws.objects = {(BUCKET, 'o/%s/b/%s/f/%s' % (OTHER_ORG, box, files[0])): ['v9'], (BUCKET, 'o/%s/s/%s' % (ORG, files[0])): ['v8'],
                                    (BUCKET, keys[0]): ['v7']}
                before = len(self.receipts())
                with self.assertRaises(Refused): trial.delete_uploads(PRINCIPAL)
                self.assertEqual(self.aws.deleted, [])
                self.assertFalse(any(k.endswith('delete-uploads-intent.json') for k in list(self.receipts())[before:]))

    def test_purge_runs_stats_purge_stats_then_deletes_every_object_under_the_prefix_with_an_intent(self):
        trial = self.trial()
        box, file = '33333333-4444-4555-8666-777777777777', 'aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeee1'
        keys = ['o/%s/b/%s/f/%s' % (ORG, box, file), 'o/%s/s/%s/r/abc.csv' % (ORG, file), 'o/%s/s/plain' % ORG]
        foreign = 'o/%s/b/%s/f/%s' % (OTHER_ORG, box, file)
        self.aws.objects = {(BUCKET, keys[0]): ['v1', 'dm-1'], (BUCKET, keys[1]): ['v2'], (BUCKET, keys[2]): ['v3', 'v4'], (BUCKET, foreign): ['v9']}
        self.aws.page_size = 2  # five versions over three pages
        zero = {t: 0 for t in ('principals', 'memberships', 'box_files')}
        self.aws.results = [(0, {'organization_id': ORG, 'schema_version': 23, 'counts': {'principals': 2, 'memberships': 2, 'box_files': 1}, 'audit_heads': {}}),
                            (0, {'organization_id': ORG, 'status': 'purged', 'tables': 60, 'rows_deleted': 40, 'audit_events_kept': 12, 'kept': ['organizations']}),
                            (0, {'organization_id': ORG, 'schema_version': 23, 'counts': zero, 'audit_heads': {}})]
        with self.assertRaises(Refused): trial.purge(OTHER_ORG)
        self.assertEqual(self.aws.run_requests, [])
        result = trial.purge(ORG)
        self.assertEqual((result['status'], result['rows_deleted'], result['audit_events_kept'], result['objects_deleted']), ('purged', 40, 12, 5))
        self.assertEqual((result['counts_before']['principals'], result['counts_after']), (2, zero))
        self.assertEqual([r['overrides']['containerOverrides'][0]['command'][1] for r in self.aws.run_requests], ['stats', 'purge-organization', 'stats'])
        self.assertEqual(sorted(self.aws.deleted), sorted([(BUCKET, keys[0], 'v1'), (BUCKET, keys[0], 'dm-1'), (BUCKET, keys[1], 'v2'), (BUCKET, keys[2], 'v3'), (BUCKET, keys[2], 'v4')]))
        self.assertEqual(self.aws.objects[BUCKET, foreign], ['v9'])  # another organization's prefix is never listed or touched
        receipts = self.receipts()
        intent = next(v for k, v in receipts.items() if k.endswith('purge-objects-intent.json'))
        self.assertEqual((intent['prefix'], intent['count'], sorted(o['Key'] for o in intent['objects'])), ('o/%s/' % ORG, 5, sorted(keys + keys[:1] + keys[2:])))
        done = next(v for k, v in receipts.items() if k.endswith('purge-objects-done.json'))
        self.assertEqual((done['deleted'], done['remaining']), (5, []))
        self.assertEqual(len([k for k in receipts if '-run.json' in k]), 3)
        # Refusals that delete nothing: content rows remaining after the task, a failed purge task, a foreign key under the prefix.
        for name, results, objects in [
            ('rows remain', [self.aws.results and None] and [(0, {'counts': {'a': 1}}), (0, {'organization_id': ORG, 'status': 'purged'}), (0, {'counts': {'principals': 1}})], {}),
            ('purge refused', [(0, {'counts': {'a': 1}}), (1, {'refused': 'active_memberships_remain'})], {}),
            ('stats failed', [(1, {'refused': 'organization_unknown'})], {}),
            ('foreign object under the prefix', [(0, {'counts': {'a': 1}}), (0, {'organization_id': ORG, 'status': 'purged'}), (0, {'counts': {'a': 0}})],
             {(BUCKET, 'o/%s/x/evil' % ORG): ['v1']}),
            ('traversal', [(0, {'counts': {'a': 1}}), (0, {'organization_id': ORG, 'status': 'purged'}), (0, {'counts': {'a': 0}})],
             {(BUCKET, 'o/%s/s/../other' % ORG): ['v1']})]:
            with self.subTest(case=name):
                self.setUp(); trial = self.trial(); self.aws.results = results; self.aws.objects = objects
                with self.assertRaises(Refused): trial.purge(ORG)
                self.assertEqual(self.aws.deleted, [])
                self.assertFalse(any(k.endswith('purge-objects-intent.json') for k in self.receipts()))

    def test_extend_entitlement_runs_the_documented_override_for_one_member_or_everyone(self):
        """APP-229 (migration 0026): --principal and --all-active each compose their documented override with the
        same --until; the task's answer must name the organization and the date asked for; refusals write nothing."""
        trial = self.trial()
        until = '2027-02-15T00:00:00Z'
        one = {'organization_id': ORG, 'until': until, 'members': 1, 'changed': 1, 'unchanged': 0,
               'entries': [{'principal_id': PRINCIPAL, 'changed': True, 'expires_at': until, 'expires_before': '2026-12-28T20:15:00Z'}]}
        everyone = dict(one, members=3, changed=2, unchanged=1, entries=one['entries'] + [
            {'principal_id': '00000000-0000-4000-8000-000000000067', 'changed': True, 'expires_at': until, 'expires_before': '2026-12-01T20:15:00Z'},
            {'principal_id': '00000000-0000-4000-8000-000000000068', 'changed': False, 'expires_at': None, 'expires_before': None}])
        self.aws.results = [(0, one), (0, everyone)]
        extended = trial.extend_entitlement(until, principal=PRINCIPAL)
        self.assertEqual((extended['status'], extended['changed'], extended['entries'][0]['expires_at']), ('extended', 1, until))
        self.assertEqual(self.aws.run_requests[0]['overrides']['containerOverrides'][0]['command'],
                         ['admission', 'extend-entitlement', '--organization', ORG, '--principal', PRINCIPAL, '--until', until])
        bulk = trial.extend_entitlement(until, all_active=True)
        self.assertEqual((bulk['status'], bulk['members'], bulk['changed'], bulk['unchanged']), ('extended', 3, 2, 1))
        self.assertEqual(self.aws.run_requests[1]['overrides']['containerOverrides'][0]['command'],
                         ['admission', 'extend-entitlement', '--organization', ORG, '--all-active', '--until', until])
        self.assertEqual(self.aws.puts, [])
        self.assertEqual(len({r['clientToken'] for r in self.aws.run_requests}), 2)
        # Refusals: a failed task, a task answering another date, a malformed date, both or neither target, a malformed id.
        self.aws.results = [(1, {'refused': 'until_too_far'}), (0, dict(one, until='2027-02-16T00:00:00Z'))]
        with self.assertRaises(Refused): trial.extend_entitlement(until, principal=PRINCIPAL)
        with self.assertRaises(Refused): trial.extend_entitlement(until, principal=PRINCIPAL)
        for bad in [dict(until='2027-02-15 00:00:00', principal=PRINCIPAL), dict(until=until, principal=PRINCIPAL, all_active=True), dict(until=until),
                    dict(until=until, principal='x'), dict(until='2027-02-15T00:00:00+00:00', all_active=True)]:
            with self.assertRaises(Refused): trial.extend_entitlement(**bad)
        self.assertEqual(len(self.aws.run_requests), 4)

    def test_erase_member_runs_the_task_first_then_sweeps_what_it_names_with_an_intent(self):
        """APP-230 (migration 0026, review MAJOR-3): the erase-member task decides behind --confirm; only after it
        has committed are the objects its result names swept (every file the member uploaded or kept in their
        folders, the deleted source's normalized objects), with an intent receipt; the result carries the fAuth
        follow-up for the subject the task printed; a refused task deletes no object at all and writes no manifest;
        a result the front refuses after the task's commit deletes no object either, and the manifest receipt
        written before that check holds the whole key list for a resume (recheck MAJOR-2)."""
        trial = self.trial()
        box, mine, theirs = '33333333-4444-4555-8666-777777777777', 'aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeee1', 'aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeee2'
        source, revision = 'bbbbbbbb-bbbb-4ccc-8ddd-eeeeeeeeeee3', 'cccccccc-bbbb-4ccc-8ddd-eeeeeeeeeee4'
        my_key, their_key = 'o/%s/b/%s/f/%s' % (ORG, box, mine), 'o/%s/b/%s/f/%s' % (ORG, box, theirs)
        prefix = 'o/%s/s/%s/r/%s/' % (ORG, source, revision)
        foreign = 'o/%s/b/%s/f/%s' % (OTHER_ORG, box, mine)
        self.aws.objects = {(BUCKET, my_key): ['v1', 'dm-1'], (BUCKET, their_key): ['v2'], (BUCKET, prefix + 'original'): ['v3'], (BUCKET, prefix + 'part.parquet'): ['v4'],
                            (BUCKET, foreign): ['v9']}
        erased = {'principal_id': PRINCIPAL, 'status': 'erased', 'changed': True, 'membership_epoch': 3, 'audit_event': '00000000-0000-4000-8000-0000000000ee',
                  'rows_deleted': 12, 'deleted': {'apps': 1}, 'apps': 1, 'boxes': 1, 'boxes_detached': 0, 'sources': 1, 'sources_kept': 0, 'live_shares': 0,
                  'object_keys': [my_key, their_key], 'source_revisions': [[source, revision]], 'agent_tokens_revoked': 0, 'agent_tokens_kept': 0,
                  'entitlements_revoked': 1, 'provider_subject': 'usr_abc', 'kept': ['principals'], 'audit_events_kept': 5}
        with self.assertRaises(Refused): trial.erase_member(PRINCIPAL, OTHER_ORG)
        self.assertEqual(self.aws.run_requests, [])
        self.aws.results = [(0, erased)]
        result = trial.erase_member(PRINCIPAL, PRINCIPAL)
        self.assertEqual((result['status'], result['changed'], result['rows_deleted'], result['provider_subject']), ('erased', True, 12, 'usr_abc'))
        self.assertEqual(result['objects'], {'files': 2, 'source_prefixes': 1, 'versions_deleted': 5})
        self.assertIn('POST /manage/users/usr_abc/revoke-sessions', result['next'])
        # One task only: no list-box-files, no deletion before the task's answer.
        self.assertEqual([r['overrides']['containerOverrides'][0]['command'] for r in self.aws.run_requests],
                         [['admission', 'erase-member', '--organization', ORG, '--principal', PRINCIPAL, '--confirm', PRINCIPAL]])
        self.assertEqual(sorted(self.aws.deleted), sorted([(BUCKET, my_key, 'v1'), (BUCKET, my_key, 'dm-1'), (BUCKET, their_key, 'v2'),
                                                           (BUCKET, prefix + 'original', 'v3'), (BUCKET, prefix + 'part.parquet', 'v4')]))
        self.assertEqual(self.aws.objects[BUCKET, foreign], ['v9'])
        receipts = self.receipts()
        self.assertEqual(sorted(k.rsplit('/', 1)[-1] for k in receipts), ['erase-member-1-run.json', 'erase-member-1-stopped.json', 'erase-objects-done.json', 'erase-objects-intent.json',
                                                                          'erase-objects-manifest.json'])
        # The manifest: the full key and revision lists and the subject, as the task printed them, with the task it came from.
        manifest_key, manifest = next((k, v) for k, v in receipts.items() if k.endswith('erase-objects-manifest.json'))
        self.assertEqual((manifest['principal_id'], manifest['organization_id'], manifest['bucket'], manifest['object_keys'], manifest['source_revisions'], manifest['provider_subject'],
                          manifest['result_read'], manifest['resumed_from'], manifest['audit_event']),
                         (PRINCIPAL, ORG, BUCKET, [my_key, their_key], [[source, revision]], 'usr_abc', True, None, erased['audit_event']))
        self.assertTrue(manifest['task_arn'].startswith('arn:aws:ecs:'))
        self.assertEqual((result['manifest_receipt'], result['resumed_from']), (manifest_key[len('beta/'):], None))
        intent = next(v for k, v in receipts.items() if k.endswith('erase-objects-intent.json'))
        self.assertEqual((intent['principal_id'], intent['versions'], sorted(f['key'] for f in intent['files']), intent['source_prefixes'], intent['audit_event']),
                         (PRINCIPAL, 5, sorted([my_key, their_key, prefix + 'original', prefix + 'part.parquet']), [prefix], erased['audit_event']))
        done = next(v for k, v in receipts.items() if k.endswith('erase-objects-done.json'))
        self.assertEqual((done['deleted'], done['remaining']), (5, []))
        # A repeat on an already erased member: the task answers changed false with nothing to sweep, no subject.
        self.setUp(); trial = self.trial()
        self.aws.results = [(0, dict(erased, changed=False, rows_deleted=0, object_keys=[], source_revisions=[], provider_subject=None, audit_event=None))]
        again = trial.erase_member(PRINCIPAL, PRINCIPAL)
        self.assertEqual((again['changed'], again['objects']['versions_deleted'], again['provider_subject']), (False, 0, None))
        self.assertIn('Already erased', again['next'])
        self.assertIn('--resume-receipt', again['next'])
        self.assertEqual(self.aws.deleted, [])
        # A refused task changed nothing in the database (it rolled back) and deletes no object (review MAJOR-3): no manifest, no intent.
        # The task itself refuses erase_too_many_objects before its commit (app/runtime/test_admission_operator.py).
        for name, task in [('member active', (1, {'refused': 'member_active'})), ('last owner', (1, {'refused': 'last_owner'})),
                           ('incomplete', (1, {'refused': 'erase_incomplete'})), ('too many, refused by the task', (1, {'refused': 'erase_too_many_objects'})),
                           ('no result', (1, None))]:
            with self.subTest(case=name):
                self.setUp(); trial = self.trial(); self.aws.objects = {(BUCKET, my_key): ['v1'], (BUCKET, their_key): ['v2']}
                self.aws.results = [task]
                with self.assertRaises(Refused) as refused: trial.erase_member(PRINCIPAL, PRINCIPAL)
                self.assertNotIn('--resume-receipt', str(refused.exception))
                self.assertEqual(self.aws.deleted, [])
                self.assertEqual(self.aws.objects[BUCKET, my_key], ['v1'])
                self.assertFalse(any(k.endswith(('erase-objects-intent.json', 'erase-objects-manifest.json')) for k in self.receipts()))
        # After the task committed (exit 0), a result this front refuses: the member's rows are already gone. No object is deleted and no
        # intent is written; the manifest receipt, written before the check, holds the lists exactly as the task printed them, and the
        # refusal names it for the resume. (More than 100 objects cannot come from the task, which refuses before its commit; this
        # front's own bound is the second layer.)
        too_many = ['o/%s/b/%s/f/%s' % (ORG, box, 'aaaaaaaa-bbbb-4ccc-8ddd-%012x' % n) for n in range(101)]
        for name, changed in [('foreign key', dict(object_keys=[foreign])), ('source key as file', dict(object_keys=[prefix + 'original'])),
                              ('malformed revision', dict(source_revisions=[[source, '../x']])), ('too many', dict(object_keys=too_many)),
                              ('lists missing', dict(object_keys=None))]:
            with self.subTest(case=name):
                self.setUp(); trial = self.trial(); self.aws.objects = {(BUCKET, my_key): ['v1'], (BUCKET, their_key): ['v2']}
                self.aws.results = [(0, dict(erased, **changed))]
                with self.assertRaises(Refused) as refused: trial.erase_member(PRINCIPAL, PRINCIPAL)
                self.assertEqual(self.aws.deleted, [])
                self.assertEqual(self.aws.objects[BUCKET, my_key], ['v1'])
                receipts = self.receipts()
                self.assertFalse(any(k.endswith('erase-objects-intent.json') for k in receipts))
                manifest_key, manifest = next((k, v) for k, v in receipts.items() if k.endswith('erase-objects-manifest.json'))
                expected = dict(erased, **changed)
                self.assertEqual((manifest['object_keys'], manifest['source_revisions'], manifest['provider_subject']), (expected['object_keys'], expected['source_revisions'], 'usr_abc'))
                self.assertIn('--resume-receipt ' + manifest_key[len('beta/'):], str(refused.exception))

    def test_erase_member_resumes_an_unfinished_sweep_from_its_manifest_receipt_without_running_the_task(self):
        """PR #163 recheck MAJOR-2: the erase-member task's commit is irreversible and a repeat of the task names no key, so an
        S3 failure in the middle of the sweep must not strand the bytes. The first run leaves the manifest and the intent and
        says how to resume; a plain repeat sweeps nothing (the trap the resume exists for); --resume-receipt deletes what is
        left without a RunTask, proves nothing remains and still carries the fAuth follow-up. A resume receipt for another
        member, another organization, or one that is not a manifest refuses before any deletion."""
        box, mine, theirs = '33333333-4444-4555-8666-777777777777', 'aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeee1', 'aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeee2'
        source, revision = 'bbbbbbbb-bbbb-4ccc-8ddd-eeeeeeeeeee3', 'cccccccc-bbbb-4ccc-8ddd-eeeeeeeeeee4'
        my_key, their_key = 'o/%s/b/%s/f/%s' % (ORG, box, mine), 'o/%s/b/%s/f/%s' % (ORG, box, theirs)
        prefix = 'o/%s/s/%s/r/%s/' % (ORG, source, revision)
        everything = [(BUCKET, my_key, 'v1'), (BUCKET, my_key, 'dm-1'), (BUCKET, their_key, 'v2'), (BUCKET, prefix + 'original', 'v3'), (BUCKET, prefix + 'part.parquet', 'v4')]
        erased = {'principal_id': PRINCIPAL, 'status': 'erased', 'changed': True, 'audit_event': '00000000-0000-4000-8000-0000000000ee', 'rows_deleted': 12,
                  'object_keys': [my_key, their_key], 'source_revisions': [[source, revision]], 'provider_subject': 'usr_abc'}
        second, third = '00000000-0000-4000-8000-00000000bbbb', '00000000-0000-4000-8000-00000000cccc'

        def world():
            self.setUp()
            self.aws.objects = {(BUCKET, my_key): ['v1', 'dm-1'], (BUCKET, their_key): ['v2'], (BUCKET, prefix + 'original'): ['v3'], (BUCKET, prefix + 'part.parquet'): ['v4']}
        def left():
            return sorted((b, k, v) for (b, k), versions in self.aws.objects.items() for v in versions)

        # 1. S3 fails after two versions: three are left, with no row in the database naming them.
        world(); self.aws.results = [(0, erased)]; self.aws.fail_delete_after = 2
        with self.assertRaises(Refused) as stopped: self.trial().erase_member(PRINCIPAL, PRINCIPAL)
        receipts = self.receipts()
        self.assertEqual(sorted(k.rsplit('/', 1)[-1] for k in receipts), ['erase-member-1-run.json', 'erase-member-1-stopped.json', 'erase-objects-intent.json', 'erase-objects-manifest.json'])
        manifest_key = next(k for k in receipts if k.endswith('erase-objects-manifest.json'))[len('beta/'):]
        self.assertIn('the erasure is committed and its object sweep is not finished', str(stopped.exception))
        self.assertIn('--resume-receipt ' + manifest_key, str(stopped.exception))
        self.assertEqual((len(self.aws.deleted), len(left())), (2, 3))
        # 2. A plain repeat: the task finds nothing to do and names no key, so nothing is swept. The result says how to resume.
        self.aws.fail_delete_after = None
        self.aws.results = [(0, dict(erased, changed=False, rows_deleted=0, object_keys=[], source_revisions=[], provider_subject=None, audit_event=None))]
        again = self.trial(run_id=second).erase_member(PRINCIPAL, PRINCIPAL)
        self.assertEqual((again['changed'], again['objects']['versions_deleted'], len(left())), (False, 0, 3))
        self.assertIn('--resume-receipt', again['next'])
        # 3. Refused resumes delete nothing: another member, a receipt that is not a manifest, a path that climbs, another organization's manifest.
        other_member = '2b1c3d4e-5f60-4718-9a2b-abcdef012346'
        self.s3.objects['beta/promotions/admission-%s/erase-objects-manifest.json' % third] = encoded(dict(receipts['beta/' + manifest_key], organization_id=OTHER_ORG))
        runs = len(self.aws.run_requests)
        for name, principal, key in [('another member', other_member, manifest_key), ('the intent receipt', PRINCIPAL, manifest_key.replace('manifest', 'intent')),
                                     ('a climbing path', PRINCIPAL, 'promotions/admission-%s/../erase-objects-manifest.json' % second),
                                     ('another organization', PRINCIPAL, 'promotions/admission-%s/erase-objects-manifest.json' % third)]:
            with self.subTest(case=name):
                with self.assertRaises(Refused): self.trial(run_id='00000000-0000-4000-8000-00000000dddd').erase_member(principal, principal, key)
                self.assertEqual((len(self.aws.deleted), len(left()), len(self.aws.run_requests)), (2, 3, runs))
        # 4. The resume: no task, the three remaining versions deleted behind a fresh intent, nothing remains, the subject is carried.
        resumed = self.trial(run_id='00000000-0000-4000-8000-00000000eeee').erase_member(PRINCIPAL, PRINCIPAL, manifest_key)
        self.assertEqual(len(self.aws.run_requests), runs)
        self.assertEqual((sorted(self.aws.deleted), left()), (sorted(everything), []))
        self.assertEqual((resumed['status'], resumed['resumed_from'], resumed['provider_subject'], resumed['objects']), ('erased', manifest_key, 'usr_abc',
                                                                                                           {'files': 2, 'source_prefixes': 1, 'versions_deleted': 3}))
        self.assertIn('DELETE /manage/users/usr_abc', resumed['next'])
        receipts = {k: v for k, v in self.receipts().items() if '00000000eeee' in k}
        self.assertEqual(sorted(k.rsplit('/', 1)[-1] for k in receipts), ['erase-objects-done.json', 'erase-objects-intent.json', 'erase-objects-manifest.json'])
        done = next(v for k, v in receipts.items() if k.endswith('erase-objects-done.json'))
        self.assertEqual((done['deleted'], done['remaining']), (3, []))
        self.assertEqual(next(v for k, v in receipts.items() if k.endswith('erase-objects-manifest.json'))['resumed_from'], manifest_key)
        # A second resume is harmless: nothing is left to delete.
        once_more = self.trial(run_id='00000000-0000-4000-8000-00000000ffff').erase_member(PRINCIPAL, PRINCIPAL, manifest_key)
        self.assertEqual((once_more['objects']['versions_deleted'], len(self.aws.deleted)), (0, 5))

        # 5. The task committed (exit 0) but its result line could not be read: the manifest names the task, and the resume reads
        # the line again from that task's log (no RunTask) and sweeps.
        world(); self.aws.results = [(0, None)]
        with self.assertRaises(Refused) as unread: self.trial().erase_member(PRINCIPAL, PRINCIPAL)
        receipts = self.receipts()
        manifest_key, manifest = next((k[len('beta/'):], v) for k, v in receipts.items() if k.endswith('erase-objects-manifest.json'))
        self.assertEqual((manifest['result_read'], manifest['object_keys'], self.aws.deleted), (False, None, []))
        self.assertIn('--resume-receipt ' + manifest_key, str(unread.exception))
        arn = manifest['task_arn']
        with self.assertRaises(Refused): self.trial(run_id=second).erase_member(PRINCIPAL, PRINCIPAL, manifest_key)  # the log still shows no result
        self.assertEqual(self.aws.deleted, [])
        self.aws.tasks[arn] = (0, erased, self.aws.tasks[arn][2])
        resumed = self.trial(run_id=third).erase_member(PRINCIPAL, PRINCIPAL, manifest_key)
        self.assertEqual((len(self.aws.run_requests), sorted(self.aws.deleted), left(), resumed['provider_subject']), (1, sorted(everything), [], 'usr_abc'))

    def test_erase_member_writes_a_done_receipt_only_for_a_run_that_named_objects_and_it_says_which(self):
        """PR #163 recheck 2 (resume leftover 1): a plain repeat after a failed sweep names no object, so it writes no
        intent and no done receipt (a `remaining: []` receipt beside bytes still in S3 was the trap); the done receipt of
        the run that named the objects, or of a resume from it, names the files, the source prefixes and what it resumed from."""
        box, mine = '33333333-4444-4555-8666-777777777777', 'aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeee1'
        source, revision = 'bbbbbbbb-bbbb-4ccc-8ddd-eeeeeeeeeee3', 'cccccccc-bbbb-4ccc-8ddd-eeeeeeeeeee4'
        my_key, prefix = 'o/%s/b/%s/f/%s' % (ORG, box, mine), 'o/%s/s/%s/r/%s/' % (ORG, source, revision)
        erased = {'principal_id': PRINCIPAL, 'status': 'erased', 'changed': True, 'audit_event': '00000000-0000-4000-8000-0000000000ee', 'rows_deleted': 12,
                  'object_keys': [my_key], 'source_revisions': [[source, revision]], 'provider_subject': 'usr_abc'}
        nothing = dict(erased, changed=False, rows_deleted=0, object_keys=[], source_revisions=[], provider_subject=None, audit_event=None)
        names = lambda run: sorted(k.rsplit('/', 1)[-1] for k in self.receipts() if run in k)
        # 1. The sweep fails after one version: a manifest and an intent, no done receipt.
        self.aws.objects = {(BUCKET, my_key): ['v1', 'v2'], (BUCKET, prefix + 'original'): ['v3']}
        self.aws.results = [(0, erased)]; self.aws.fail_delete_after = 1
        with self.assertRaises(Refused): self.trial().erase_member(PRINCIPAL, PRINCIPAL)
        manifest_key = next(k for k in self.receipts() if k.endswith('erase-objects-manifest.json'))[len('beta/'):]
        self.assertEqual(names('00000000aaaa'), ['erase-member-1-run.json', 'erase-member-1-stopped.json', 'erase-objects-intent.json', 'erase-objects-manifest.json'])
        # 2. The plain repeat: the task names nothing. No intent, no done receipt, nothing deleted; two versions are still there.
        self.aws.fail_delete_after = None; self.aws.results = [(0, nothing)]
        again = self.trial(run_id='00000000-0000-4000-8000-00000000bbbb').erase_member(PRINCIPAL, PRINCIPAL)
        self.assertEqual(names('00000000bbbb'), ['erase-member-1-run.json', 'erase-member-1-stopped.json', 'erase-objects-manifest.json'])
        self.assertEqual((again['objects'], len(self.aws.deleted), sum(len(v) for v in self.aws.objects.values())),
                         ({'files': 0, 'source_prefixes': 0, 'versions_deleted': 0}, 1, 2))
        self.assertFalse(any(k.endswith('erase-objects-done.json') for k in self.receipts()))
        self.assertIn('wrote no erase-objects-done receipt', again['next'])
        # 3. The resume: the one done receipt there is, and it names what it swept and the manifest it resumed from.
        self.trial(run_id='00000000-0000-4000-8000-00000000cccc').erase_member(PRINCIPAL, PRINCIPAL, manifest_key)
        done = [v for k, v in self.receipts().items() if k.endswith('erase-objects-done.json')]
        self.assertEqual(len(done), 1)
        self.assertEqual((done[0]['files'], done[0]['source_prefixes'], done[0]['resumed_from'], done[0]['deleted'], done[0]['remaining']),
                         ([my_key], [prefix], manifest_key, 2, []))
        self.assertEqual(sum(len(v) for v in self.aws.objects.values()), 0)
        # A first run that sweeps everything says so the same way, resumed from nothing.
        self.setUp(); self.aws.objects = {(BUCKET, my_key): ['v1'], (BUCKET, prefix + 'original'): ['v3']}; self.aws.results = [(0, erased)]
        self.trial().erase_member(PRINCIPAL, PRINCIPAL)
        done = next(v for k, v in self.receipts().items() if k.endswith('erase-objects-done.json'))
        self.assertEqual((done['files'], done['source_prefixes'], done['resumed_from'], done['deleted'], done['remaining']), ([my_key], [prefix], None, 2, []))

    def test_erase_member_keeps_the_key_list_of_an_erased_result_whatever_the_exit_code_and_resumes_from_it(self):
        """PR #163 recheck 2 (resume leftover 2): a result line that reads erased for this member was printed after the
        task's commit, so its key list goes into the manifest whatever the exit code is (missing or not 0). That run
        sweeps nothing and names the manifest; --resume-receipt sweeps from it without a task. When a run left no
        manifest at all, the resume starts from its erase-member-N-stopped receipt, under the same organization and
        member checks. A result that does not read erased for this member writes no manifest, whatever it carries."""
        box, mine = '33333333-4444-4555-8666-777777777777', 'aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeee1'
        my_key = 'o/%s/b/%s/f/%s' % (ORG, box, mine)
        erased = {'principal_id': PRINCIPAL, 'status': 'erased', 'changed': True, 'audit_event': '00000000-0000-4000-8000-0000000000ee', 'rows_deleted': 12,
                  'object_keys': [my_key], 'source_revisions': [], 'provider_subject': 'usr_abc'}
        other_member = '2b1c3d4e-5f60-4718-9a2b-abcdef012346'
        for exit_code in (1, 137, None):
            with self.subTest(exit_code=exit_code):
                self.setUp(); self.aws.objects = {(BUCKET, my_key): ['v1', 'v2']}; self.aws.results = [(exit_code, erased)]
                with self.assertRaises(Refused) as stopped: self.trial().erase_member(PRINCIPAL, PRINCIPAL)
                receipts = self.receipts()
                manifest_key, manifest = next((k[len('beta/'):], v) for k, v in receipts.items() if k.endswith('erase-objects-manifest.json'))
                self.assertEqual((manifest['result_read'], manifest['exit_code'], manifest['object_keys'], manifest['provider_subject']), (True, exit_code, [my_key], 'usr_abc'))
                self.assertIn('ended with exit code %s' % exit_code, str(stopped.exception))
                self.assertIn('--resume-receipt ' + manifest_key, str(stopped.exception))
                self.assertEqual(self.aws.deleted, [])
                self.assertFalse(any(k.endswith(('erase-objects-intent.json', 'erase-objects-done.json')) for k in receipts))
                resumed = self.trial(run_id='00000000-0000-4000-8000-00000000bbbb').erase_member(PRINCIPAL, PRINCIPAL, manifest_key)
                self.assertEqual((len(self.aws.run_requests), resumed['objects'], resumed['provider_subject'], resumed['resumed_from']),
                                 (1, {'files': 1, 'source_prefixes': 0, 'versions_deleted': 2}, 'usr_abc', manifest_key))
                self.assertEqual(self.aws.objects[BUCKET, my_key], [])
        # Not erased for this member: no manifest, no resume offered, nothing deleted (as before).
        for name, task in [('refused beside keys', (1, dict(erased, refused='erase_incomplete', status=None))), ('another member', (1, dict(erased, principal_id=other_member))),
                           ('another status', (1, dict(erased, status='unchanged')))]:
            with self.subTest(case=name):
                self.setUp(); self.aws.objects = {(BUCKET, my_key): ['v1']}; self.aws.results = [task]
                with self.assertRaises(Refused) as refused: self.trial().erase_member(PRINCIPAL, PRINCIPAL)
                self.assertNotIn('--resume-receipt', str(refused.exception))
                self.assertEqual(self.aws.deleted, [])
                self.assertFalse(any(k.endswith('erase-objects-manifest.json') for k in self.receipts()))
        # A run that left only its stopped receipt (no manifest): the resume builds the list from that receipt's result.
        self.setUp(); self.aws.objects = {(BUCKET, my_key): ['v1', 'v2']}; self.aws.results = [(1, erased)]
        with self.assertRaises(Refused): self.trial().erase_member(PRINCIPAL, PRINCIPAL)
        manifest_full = next(k for k in self.receipts() if k.endswith('erase-objects-manifest.json'))
        del self.s3.objects[manifest_full]
        stopped_key = next(k for k in self.receipts() if k.endswith('erase-member-1-stopped.json'))[len('beta/'):]
        runs = len(self.aws.run_requests)
        # Refused before any deletion: another member, another organization's stopped receipt, a stopped receipt of another command.
        foreign = 'promotions/admission-00000000-0000-4000-8000-00000000cccc/erase-member-1-stopped.json'
        self.s3.objects['beta/' + foreign] = encoded(dict(self.receipts()['beta/' + stopped_key], organization_id=OTHER_ORG))
        refusing = 'promotions/admission-00000000-0000-4000-8000-00000000cccc/erase-member-2-stopped.json'
        self.s3.objects['beta/' + refusing] = encoded(dict(self.receipts()['beta/' + stopped_key], result={'refused': 'member_active'}))
        for name, principal, key in [('another member', other_member, stopped_key), ('another organization', PRINCIPAL, foreign), ('no erased result', PRINCIPAL, refusing),
                                     ('another command', PRINCIPAL, stopped_key.replace('erase-member-1', 'issue-1'))]:
            with self.subTest(case=name):
                with self.assertRaises(Refused): self.trial(run_id='00000000-0000-4000-8000-00000000dddd').erase_member(principal, principal, key)
                self.assertEqual((self.aws.deleted, len(self.aws.run_requests)), ([], runs))
        resumed = self.trial(run_id='00000000-0000-4000-8000-00000000eeee').erase_member(PRINCIPAL, PRINCIPAL, stopped_key)
        self.assertEqual((len(self.aws.run_requests), resumed['objects']['versions_deleted'], resumed['provider_subject'], resumed['resumed_from'], self.aws.objects[BUCKET, my_key]),
                         (runs, 2, 'usr_abc', stopped_key, []))
        new = {k: v for k, v in self.receipts().items() if '00000000eeee' in k}
        self.assertEqual(sorted(k.rsplit('/', 1)[-1] for k in new), ['erase-objects-done.json', 'erase-objects-intent.json', 'erase-objects-manifest.json'])
        self.assertEqual(next(v for k, v in new.items() if k.endswith('erase-objects-done.json'))['resumed_from'], stopped_key)

    def test_suspend_runs_its_override(self):
        trial = self.trial()
        self.aws.results = [(0, {'organization_id': ORG, 'status': 'suspended', 'changed': True, 'audit_event': None})]
        self.assertEqual(trial.suspend()['changed'], True)
        self.assertEqual(self.aws.run_requests[0]['overrides']['containerOverrides'][0]['command'], ['admission', 'suspend-organization', '--organization', ORG])
        self.aws.results = [(1, {'refused': 'organization_unknown'})]
        with self.assertRaises(Refused): trial.suspend()

    def test_restart_needs_the_announcement_then_forces_one_deployment_and_proves_the_boundary(self):
        trial = self.trial()
        with self.assertRaises(Refused): trial.restart(False)
        self.assertEqual(self.aws.forced, 0)
        result = trial.restart(True)
        self.assertEqual((result['status'], result['service'], self.aws.forced), ('restarted', 'main', 1))
        update = [a for s, o, a in self.aws.calls if o == 'update_service']
        self.assertEqual(update, [{'cluster': 'beta', 'service': 'main', 'forceNewDeployment': True}])
        self.assertFalse(any(o in ['execute_change_set', 'create_change_set', 'run_task', 'put_secret_value'] for _, o, _ in self.aws.calls))
        self.assertEqual(sorted(k.rsplit('/', 1)[-1] for k in self.receipts()), ['restart-intent.json', 'restart-requested.json', 'restart-settled.json'])
        intent = next(v for k, v in self.receipts().items() if k.endswith('restart-intent.json'))
        self.assertEqual((intent['request'], intent['task_definition']), ({'cluster': 'beta', 'service': 'main', 'forceNewDeployment': True}, self.state['live']['outputs']['TaskDefinition']))
        self.assertEqual(self.s3.objects['beta/state.json'], encoded(self.state))
        # An unhealthy service after the restart refuses rather than reporting success.
        self.setUp(); trial = self.trial(); self.aws.running_health = 'UNHEALTHY'
        with self.assertRaises(Refused): trial.restart(True)

    def test_overrides_file_names_no_private_organization(self):
        document = json.loads(admission.OVERRIDES.read_text())
        trial_entries = [e for e in document['overrides'] if e['name'] in set(admission.ISSUE_OVERRIDES.values())
                         | {'admission-list-trial', 'admission-revoke-trial', 'admission-set-role', 'admission-issue-trial-viewer-invitation', 'admission-list-box-files',
                            'admission-stats', 'admission-suspend-organization', 'admission-purge-organization',
                            'admission-grant-reviewer', 'admission-revoke-reviewer'}]
        self.assertEqual(len(trial_entries), 12)
        for entry in trial_entries:
            command = entry['overrides']['containerOverrides'][0]['command']
            self.assertEqual(command[command.index('--organization') + 1], OTHER_ORG)  # the documented example id, never a real one
        text = admission.OVERRIDES.read_text()
        self.assertNotIn(ORG, text)

    def test_cli_reserves_the_output_and_refuses_cleanly(self):
        missing = Path(self.tmp.name) / 'new.json'
        with patch.object(admission, 'AWS', side_effect=AssertionError('no AWS here')):
            code = admission.main(['list', '--state-bucket', 'b', '--expected-state-sha256', self.expected, '--organization', ORG, '--output', str(missing)])
        self.assertEqual(code, 1)
        self.assertEqual(stat.S_IMODE(missing.stat().st_mode), 0o600)
        self.assertEqual(json.loads(missing.read_bytes())['status'], 'refused-or-outcome-unknown')
        # An existing output is never overwritten.
        code = admission.main(['list', '--state-bucket', 'b', '--expected-state-sha256', self.expected, '--organization', ORG, '--output', str(missing)])
        self.assertEqual(code, 1)
        self.assertEqual(json.loads(missing.read_bytes())['status'], 'refused-or-outcome-unknown')


if __name__ == '__main__':
    unittest.main()
