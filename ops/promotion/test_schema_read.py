"""APP-201: the read-only, lock-aware schema-version read during a held schema release.

Runs the real execute path to a held schema release in the fake AWS of
test_schema_release (as test_schema_recovery does), then the real read: its
guards, the migration-stopped proof, the two verify-catalog RunTasks composed by
window_requests, the receipts and the to/from/neither outcome.
"""
import copy
from datetime import timedelta
import json
import os
from pathlib import Path
import stat
import tempfile
import unittest
import uuid
from unittest.mock import patch

from ops.promotion import guards, schema_read, schema_release
from ops.promotion import test_schema_release as schema_tests
from ops.promotion.maintenance import main as maintenance_main
from ops.promotion.state import Refused, digest
from ops.promotion.test_github import run as workflow_run
from ops.promotion.test_runner import NOW, fixture as runner_fixture

LOGS = {'logDriver': 'awslogs', 'options': {'awslogs-group': '/forma/operator', 'awslogs-region': guards.REGION,
                                             'awslogs-stream-prefix': 'operator'}}
CLUSTER = f'arn:aws:ecs:{guards.REGION}:{guards.ACCOUNT}:cluster/beta'
READ_ID = '3c4d5e6f-7081-4a92-b3c4-d5e6f7081a92'
OTHER_READ_ID = '9a8b7c6d-5e4f-4a3b-9c2d-1e0f9a8b7c6d'
# The original workflow run ended, its credentials expired: the restore plan's fence.
FINISHED = dict(workflow_run(), status='completed', updated_at=(NOW - timedelta(minutes=66)).isoformat())
# Every AWS operation the read may call; anything else is a mutation it must never make.
READS = {'get_caller_identity', 'describe_stacks', 'get_template', 'describe_task_definition', 'describe_services', 'list_tasks',
         'describe_tasks', 'get_schedule', 'describe_target_health', 'get_log_events'}


def with_operator_logs(manifest):
    """The synthetic state, with the operator task definition's container named and logged as the stack's is."""
    state = runner_fixture(manifest)
    container = state['baseline']['definitions']['OperatorTaskDefinition']['containerDefinitions'][0]
    container.update(name='operator', logConfiguration=copy.deepcopy(LOGS))
    return state


def catalog(version):
    return {'command': 'verify-catalog', 'catalog_version': version, 'read_only': True}


REFUSED = {'refused': 'catalog_refused'}


class ReadTests(unittest.TestCase):
    def setUp(self):
        environment = patch.dict('os.environ', {'GITHUB_ACTIONS': 'false'}); environment.start(); self.addCleanup(environment.stop)

    def held(self, kind='exit 4', to=(0, None), source=(1, REFUSED)):
        """A schema release whose outage started and whose migration ended without a known commit outcome."""
        patcher = patch.object(schema_tests, 'fixture', with_operator_logs); patcher.start(); self.addCleanup(patcher.stop)
        self.fixture = schema_tests.SchemaLifecycleTests('test_reviewed_release_snapshots_migrates_then_activates_and_admits_the_baseline')
        self.fixture.setUp(); self.addCleanup(self.fixture.doCleanups)
        fixture = self.fixture; fixture.prepared(); aws = fixture.aws
        if kind == 'exit 4':
            aws.migration.update(exitCode=4)
        elif kind == 'killed':
            aws.migration.update(exitCode=143, stopCode='UserInitiated')
        elif kind == 'unobserved':
            aws.migration.update(lastStatus='RUNNING')
        elif kind == 'lost start':
            aws.fail = 'run_task'
        elif kind == 'start failure':
            aws.run_failures = [{'reason': 'RESOURCE:ENI'}]
        elif kind == 'committed then refused':
            aws.migration.update(exitCode=0, stopCode='TaskFailedToStart')
        elif kind == 'not started':
            fixture.use_fake_time(); aws.durations = [720, 900, 1200, 200]
        with self.assertRaises((Refused, TimeoutError)):
            fixture.run_execute()
        if kind == 'unobserved':
            aws.migration.update(lastStatus='STOPPED', exitCode=4)  # It stopped after the workflow's wait expired.
        self.store, self.aws, self.s3 = fixture.store, aws, fixture.s3
        self.runner = fixture.runner
        self.state = self.store.load(); self.promotion = self.state['active']['promotion_id']
        self.assertEqual(self.state['active']['phase'], 'executing'); self.assertEqual(aws.counts, {'main': 0, 'broker': 0})
        self.from_version = self.state['active']['packet']['schema_release']['from_version']
        self.to_version = self.state['active']['packet']['schema_release']['to_version']
        self.results = {'to': (to[0], catalog(self.to_version) if to[1] is None else to[1]),
                        'from': (source[0], catalog(self.from_version) if source[1] is None else source[1])}
        self.stop_code = {'to': 'EssentialContainerExited', 'from': 'EssentialContainerExited'}
        self.task_status = {'to': 'STOPPED', 'from': 'STOPPED'}
        self.run_error = set(); self.image_digest = None; self.listed = {'RUNNING': [], 'STOPPED': []}
        self.listed_status = {}; self.migration_answer = None; self.list_token = None; self.on_run = None
        self.tasks = {}; self.run_requests = []; self.run_answer = None
        self.run = FINISHED; self.run_reads = []; self.log_error = set(); self.describe_error = set()
        aws.phase = 'operator'; self.install(); self.offset = len(aws.calls)
        self.state_bytes = self.s3.objects['beta/state.json']; self.keys = set(self.s3.objects)

    def install(self):
        aws = self.aws; original = aws._call
        def transport(s, o, a):
            live = aws.state['live']
            if s == 'ecs' and o == 'run_task':
                assert a['taskDefinition'] == live['outputs']['OperatorTaskDefinition'], 'only the operator task may run'
                assert aws.counts == {'main': 0, 'broker': 0} and aws.persisted()['active']['phase'] == 'executing'
                assert any(k.endswith('/migration-stopped.json') for k in self.s3.objects), 'RunTask before the stopped proof'
                command = a['overrides']['containerOverrides'][0]['command']
                side = 'from' if '--version' in command else 'to'
                assert any(k.endswith('/' + side + '-run-intent.json') for k in self.s3.objects), 'RunTask before its intent receipt'
                self.run_requests.append(copy.deepcopy(a))
                if self.on_run: self.on_run(side)
                if side in self.run_error: raise TimeoutError('synthetic lost RunTask response')
                if self.run_answer: return self.run_answer(a)
                arn = f'arn:aws:ecs:{guards.REGION}:{guards.ACCOUNT}:task/beta/' + ('b2' if side == 'to' else 'c3') * 16
                self.tasks[arn] = side
                return {'tasks': [{'taskArn': arn, 'taskDefinitionArn': a['taskDefinition'], 'clusterArn': CLUSTER,
                                   'startedBy': a['startedBy'], 'lastStatus': 'PROVISIONING'}], 'failures': []}
            if s == 'ecs' and o == 'describe_tasks' and a['tasks'][0] in self.tasks:
                side = self.tasks[a['tasks'][0]]; status = self.task_status[side]
                if side in self.describe_error: raise TimeoutError('synthetic throttled DescribeTasks')
                code, _ = self.results[side]
                container = {'name': 'operator', 'image': live['parameters']['OperatorImageDigest'],
                             'imageDigest': self.image_digest or self.fixture.manifest['images']['operator']['index_digest'],
                             'lastStatus': status, **({'exitCode': code} if status == 'STOPPED' else {})}
                return {'tasks': [{'taskArn': a['tasks'][0], 'taskDefinitionArn': live['outputs']['OperatorTaskDefinition'],
                                   'clusterArn': CLUSTER, 'lastStatus': status, 'startedBy': 'app078-schema-read-' + side,
                                   **({'stopCode': self.stop_code[side], 'stoppedReason': 'Essential container in task exited'}
                                      if status == 'STOPPED' else {}),
                                   'containers': [container]}], 'failures': []}
            if s == 'ecs' and o == 'list_tasks' and 'startedBy' in a:
                assert a['startedBy'] == schema_release.STARTED_BY and a['cluster'] == 'beta'
                return {'taskArns': list(self.listed[a['desiredStatus']]), **({'nextToken': self.list_token} if self.list_token else {})}
            if s == 'ecs' and o == 'describe_tasks' and a['tasks'][0] == schema_tests.MIGRATION_TASK and self.migration_answer:
                return copy.deepcopy(self.migration_answer)
            if s == 'ecs' and o == 'describe_tasks' and self.listed_status and a['tasks'][0] in self.listed_status:
                return {'tasks': [dict(aws.migration_task(self.listed_status[arn]), taskArn=arn) for arn in a['tasks']
                                  if self.listed_status[arn] != 'MISSING'],
                        'failures': [{'arn': arn, 'reason': 'MISSING'} for arn in a['tasks'] if self.listed_status[arn] == 'MISSING']}
            if s == 'logs' and o == 'get_log_events':
                assert a['logGroupName'] == '/forma/operator' and a['logStreamName'].startswith('operator/operator/')
                side = next(v for k, v in self.tasks.items() if a['logStreamName'].endswith(k.rsplit('/', 1)[-1]))
                if side in self.log_error:
                    error = RuntimeError('synthetic missing log stream')
                    error.response = {'Error': {'Code': 'ResourceNotFoundException'}}
                    raise error
                _, result = self.results[side]
                return {'events': [{'message': 'starting'}] + ([{'message': json.dumps(result)}] if result is not None else [])}
            return original(s, o, a)
        aws._call = transport

    def read(self, expected=None, read_id=READ_ID, fresh_read=None):
        def read_run(path):
            self.run_reads.append(path)
            return self.run
        return schema_read.read(self.runner, expected or digest(self.store.load()), read_id=read_id, read_run=read_run, fresh_read=fresh_read)

    def calls(self):
        return self.aws.calls[self.offset:]

    def mutations(self):
        return [(s, o) for s, o, _ in self.calls() if o not in READS]

    def new_keys(self):
        return sorted(set(self.s3.objects) - self.keys)

    def receipt(self, name, read_id=READ_ID):
        return json.loads(self.s3.objects['beta/promotions/' + self.promotion + '/schema-read-' + read_id + '/' + name])

    def assert_held_unchanged(self):
        # The canonical state (lock, phase, journal) is byte-identical; only this read's receipts are new.
        self.assertEqual(self.s3.objects['beta/state.json'], self.state_bytes)
        prefix = 'beta/promotions/' + self.promotion + '/schema-read-' + READ_ID + '/'
        self.assertTrue(all(k.startswith(prefix) for k in self.new_keys()), self.new_keys())
        self.assertEqual(self.aws.counts, {'main': 0, 'broker': 0})

    def assert_refused_before_aws(self, reason, call=None):
        with self.assertRaisesRegex(Refused, reason): (call or self.read)()
        self.assertEqual(self.calls(), []); self.assertEqual(self.new_keys(), [])
        self.assertEqual(self.s3.objects['beta/state.json'], self.state_bytes)

    def expected_requests(self):
        wr = schema_read.window_requests()
        document = json.loads(Path(schema_read.OVERRIDES).read_text())
        outputs = self.aws.state['live']['outputs']
        token_id = str(uuid.uuid5(uuid.NAMESPACE_URL, 'forma:schema-read:' + self.promotion + ':' + digest(self.state)))
        return [wr.run_task_request(outputs, 'OperatorTaskDefinition', wr.compose_operator_command(document, 'verify-catalog', [], []),
                                    token_id, 'schema-read-to'),
                wr.run_task_request(outputs, 'OperatorTaskDefinition',
                                    wr.compose_operator_command(document, 'verify-catalog-baseline', [('--version', str(self.from_version))], []),
                                    token_id, 'schema-read-from')]

    # --- outcomes -------------------------------------------------------------------------

    def test_reads_to_from_or_neither_with_exactly_two_reviewed_run_tasks(self):
        for outcome, to, source in [('to', (0, None), (1, REFUSED)), ('from', (1, REFUSED), (0, None)), ('neither', (1, REFUSED), (1, REFUSED))]:
            for kind in ['exit 4', 'killed', 'unobserved', 'committed then refused']:
                with self.subTest(outcome=outcome, kind=kind):
                    self.held(kind, to, source)
                    result = self.read()
                    self.assertEqual(result['public']['outcome'], outcome)
                    self.assertEqual(result['public']['status'], 'read')
                    self.assertEqual((result['public']['from_version'], result['public']['to_version']), (self.from_version, self.to_version))
                    # The only mutations: two RunTasks of the operator task, exactly as window_requests composes them.
                    self.assertEqual(self.mutations(), [('ecs', 'run_task'), ('ecs', 'run_task')])
                    self.assertEqual(self.run_requests, self.expected_requests())
                    commands = [r['overrides']['containerOverrides'][0]['command'] for r in self.run_requests]
                    self.assertEqual(commands, [['verify-catalog'], ['verify-catalog', '--version', str(self.from_version)]])
                    self.assertTrue(all(r['clientToken'] == schema_read.window_requests().client_token(
                        str(uuid.uuid5(uuid.NAMESPACE_URL, 'forma:schema-read:' + self.promotion + ':' + digest(self.state))), step)
                        for r, step in zip(self.run_requests, ['schema-read-to', 'schema-read-from'])))
                    self.assert_held_unchanged()
                    # The migration proof precedes the reads; each RunTask has its intent, response and stopped receipts.
                    self.assertEqual(self.receipt('migration-stopped.json')['proof'], 'describe-start-task')
                    for side in ['to', 'from']:
                        self.assertEqual(self.receipt(side + '-run-intent.json')['request'], self.run_requests[0 if side == 'to' else 1])
                        self.assertEqual(self.receipt(side + '-run.json')['response']['tasks'][0]['startedBy'], 'app078-schema-read-' + side)
                        stopped = self.receipt(side + '-stopped.json')
                        self.assertEqual((stopped['exit_code'], stopped['result']), self.results[side])
                        self.assertEqual(stopped['observation']['tasks'][0]['lastStatus'], 'STOPPED')
                    outcome_receipt = self.receipt('outcome.json')
                    self.assertEqual(outcome_receipt['outcome'], outcome)
                    self.assertEqual(outcome_receipt['before_state_sha256'], digest(self.state))
                    self.assertEqual(outcome_receipt['after_state_sha256'], digest(self.state))
                    self.assertIn('outcome.json', result['public']['receipts'][-1])

    def test_an_unresolved_start_is_proved_stopped_by_listing_both_statuses(self):
        stopped = f'arn:aws:ecs:{guards.REGION}:{guards.ACCOUNT}:task/beta/' + 'd4' * 16
        gone = f'arn:aws:ecs:{guards.REGION}:{guards.ACCOUNT}:task/beta/' + 'e5' * 16
        for listed, statuses in [({'RUNNING': [], 'STOPPED': []}, {}),
                                 ({'RUNNING': [], 'STOPPED': [stopped]}, {stopped: 'STOPPED'}),
                                 ({'RUNNING': [gone], 'STOPPED': [stopped]}, {stopped: 'STOPPED', gone: 'MISSING'})]:
            with self.subTest(listed=listed):
                self.held('lost start')
                self.assertEqual(self.state['active']['journal'][-1]['status'], 'intent')
                self.listed, self.listed_status = listed, statuses
                self.assertEqual(self.read()['public']['outcome'], 'to')
                proof = self.receipt('migration-stopped.json')
                self.assertEqual(proof['proof'], 'list-started-by')
                self.assertEqual(sorted(proof['task_arns']), sorted(set(listed['RUNNING'] + listed['STOPPED'])))
                lists = [a for _, o, a in self.calls() if o == 'list_tasks' and 'startedBy' in a]
                # Both proofs, before the reads and again after them, list both desired statuses.
                self.assertEqual([a['desiredStatus'] for a in lists], ['RUNNING', 'STOPPED'] * 2)
                self.assertEqual(self.receipt('migration-stopped-after.json')['proof'], 'list-started-by')
                self.assertEqual(self.mutations(), [('ecs', 'run_task'), ('ecs', 'run_task')])
                self.assert_held_unchanged()

    def test_a_missing_start_task_counts_as_stopped(self):
        self.held('exit 4')
        self.migration_answer = {'tasks': [], 'failures': [{'arn': schema_tests.MIGRATION_TASK, 'reason': 'MISSING'}]}
        self.assertEqual(self.read()['public']['outcome'], 'to')
        self.assertEqual(self.receipt('migration-stopped.json')['missing'], [schema_tests.MIGRATION_TASK])

    # --- refusals before any AWS call ------------------------------------------------------

    def test_every_other_state_refuses_before_any_aws_call(self):
        def tampered(update):
            def run():
                self.store.load(); self.store.change(update)
                self.state_bytes = self.s3.objects['beta/state.json']
            return run
        executing = 'only an executing schema migration holds a schema read'
        journal = 'schema read requires the held migration'
        def contract_only(d):
            d['active']['packet']['schema_release']['to_version'] = d['active']['packet']['schema_release']['from_version']
        cases = [
            ('stale review', None, lambda: self.read('0' * 64), 'state changed since operator review'),
            ('malformed hash', None, lambda: self.read('A' * 64), 'exact reviewed state hash required'),
            ('idle lock', tampered(lambda d: d.update(active=None)), None, executing),
            ('prepared', tampered(lambda d: d['active'].update(phase='prepared')), None, executing),
            ('activation intended', tampered(lambda d: d['active'].update(phase='activation-intended')), None, executing),
            ('restoring', tampered(lambda d: d['active'].update(phase='restoring')), None, executing),
            ('no release', tampered(lambda d: d['active']['packet'].update(schema_release=None)), None, executing),
            ('contract-only release', tampered(contract_only), None, executing),
            ('activation journaled', tampered(lambda d: d['active']['journal'].append({'name': 'activate-broker', 'status': 'confirmed'})), None, journal),
            ('restore journaled', tampered(lambda d: d['active']['journal'].append({'name': 'restore-changeset-create', 'status': 'confirmed'})), None, journal),
            ('duplicate stop', tampered(lambda d: d['active']['journal'].append(copy.deepcopy(
                next(x for x in d['active']['journal'] if x['name'] == 'stop-main')))), None, journal),
            ('no change set executed', tampered(lambda d: d['active'].update(
                journal=[x for x in d['active']['journal'] if x['name'] != 'changeset-execute'])), None, journal),
            ('no migration journaled', tampered(lambda d: d['active'].update(
                journal=[x for x in d['active']['journal'] if x['name'] != 'schema-migrate'])), None, journal),
            ('another unresolved operation', tampered(lambda d: next(x for x in d['active']['journal'] if x['name'] == 'stop-main').update(status='intent')),
             None, 'only the migration start may be unresolved'),
        ]
        for name, mutate, call, reason in cases:
            with self.subTest(name=name):
                self.held('exit 4')
                if mutate: mutate()
                self.assert_refused_before_aws(reason, call)

    def test_a_migration_that_never_started_refuses_before_any_aws_call(self):
        self.held('not started')
        self.assert_refused_before_aws('schema read requires the held migration')

    def test_a_workflow_identity_or_environment_refuses_before_any_aws_call(self):
        self.held('exit 4')
        with patch.dict('os.environ', {'GITHUB_ACTIONS': 'true'}):
            self.assert_refused_before_aws('not a workflow operation')
        for role in ['execute', 'prepare', 'restricted-cfn']:
            with self.subTest(role=role):
                self.aws.phase = role
                with self.assertRaisesRegex(Refused, 'workflow and execution roles'): self.read()
                self.assertEqual([o for _, o, _ in self.calls() if o != 'get_caller_identity'], [])
                self.assertEqual(self.new_keys(), [])

    # --- refusals before any RunTask --------------------------------------------------------

    def test_services_or_stack_off_the_held_boundary_refuse_before_any_run_task(self):
        for name, mutate, reason in [
            ('a service running', lambda: self.aws.counts.update(main=1), 'desired count differs'),
            ('stack parameters differ', lambda: self.aws.state['live']['parameters'].update(MonthlyBudgetUsd='999'), 'parameters drifted'),
        ]:
            with self.subTest(name=name):
                self.held('exit 4'); mutate()
                with self.assertRaisesRegex(Refused, reason): self.read()
                self.assertEqual(self.mutations(), []); self.assertEqual(self.new_keys(), [])
                self.assertEqual(self.s3.objects['beta/state.json'], self.state_bytes)

    def test_a_migration_not_proved_stopped_refuses_before_any_run_task_and_never_stops_it(self):
        running = f'arn:aws:ecs:{guards.REGION}:{guards.ACCOUNT}:task/beta/' + 'f6' * 16
        def start_running():
            self.aws.migration.update(lastStatus='RUNNING')
        def answer(value):
            return lambda: setattr(self, 'migration_answer', value)
        def listed(statuses, token=None):
            def run():
                self.listed = {'RUNNING': [a for a, s in statuses.items() if s == 'RUNNING'], 'STOPPED': [a for a, s in statuses.items() if s != 'RUNNING']}
                self.listed_status = statuses; self.list_token = token
            return run
        cases = [
            ('start task running', 'exit 4', start_running, 'migration task has not stopped'),
            ('start task described with another reason', 'exit 4',
             answer({'tasks': [], 'failures': [{'arn': schema_tests.MIGRATION_TASK, 'reason': 'ACCESS_DENIED'}]}), 'migration task has not stopped'),
            ('start task described as another task', 'exit 4',
             answer({'tasks': [{'taskArn': running, 'lastStatus': 'STOPPED'}], 'failures': []}), 'migration task has not stopped'),
            ('a listed task running', 'lost start', listed({running: 'RUNNING'}), 'migration task has not stopped'),
            # Listed as stopped, but described as running: the description decides.
            ('a listed task described running', 'lost start',
             lambda: (listed({running: 'RUNNING'})(), self.listed.update(RUNNING=[], STOPPED=[running])), 'migration task has not stopped'),
            ('listing paginated', 'lost start', listed({}, token='more'), 'too many schema-release tasks'),
            ('start that named no task', 'start failure', None, 'migration start is not one known task'),
        ]
        for name, kind, mutate, reason in cases:
            with self.subTest(name=name):
                self.held(kind)
                if mutate: mutate()
                with self.assertRaisesRegex(Refused, reason): self.read()
                self.assertEqual(self.mutations(), [])
                self.assertFalse(any(o == 'stop_task' for _, o, _ in self.calls()))
                self.assertFalse(any(k.endswith('/migration-stopped.json') for k in self.new_keys()))
                self.assertEqual(self.s3.objects['beta/state.json'], self.state_bytes)

    # --- the original run and the second proof (review of PR #168, MAJOR) ---------------------

    def test_the_original_run_must_have_ended_before_any_run_task(self):
        running = dict(FINISHED, status='in_progress')
        recent = dict(FINISHED, updated_at=(NOW - timedelta(minutes=30)).isoformat())
        rerun = dict(FINISHED, run_attempt=2)
        cases = [
            ('confirmed start, run still running', 'exit 4', running, 'original workflow must be terminal'),
            ('confirmed start, rerun', 'exit 4', rerun, 'foreign, rerun or untrusted'),
            # An intent: the run's RunTask may have been accepted after its client gave up.
            ('intent, run still running', 'lost start', running, 'original workflow must be terminal'),
            ('intent, run ended 30 minutes ago', 'lost start', recent, 'credentials are expired'),
            ('intent, rerun', 'lost start', rerun, 'foreign, rerun or untrusted'),
        ]
        for name, kind, run, reason in cases:
            with self.subTest(name=name):
                self.held(kind); self.run = run
                with self.assertRaisesRegex((Refused, ValueError), reason): self.read()
                self.assertEqual(self.run_reads, ['repos/getforma-dev/forma-app-platform/actions/runs/42'])
                self.assertEqual(self.mutations(), [])
                self.assertFalse(any(o in ('list_tasks', 'describe_tasks') for _, o, _ in self.calls()))
                self.assertEqual(self.new_keys(), [])
                self.assertEqual(self.s3.objects['beta/state.json'], self.state_bytes)
        # A known start task needs only the ended run, not the credential fence.
        self.held('exit 4'); self.run = recent
        self.assertEqual(self.read()['public']['outcome'], 'to')
        self.assertEqual(self.receipt('migration-stopped.json')['original_run'], recent)

    def test_a_migration_task_that_appears_or_runs_during_the_reads_refuses_the_outcome(self):
        appeared = f'arn:aws:ecs:{guards.REGION}:{guards.ACCOUNT}:task/beta/' + 'a7' * 16
        def appear(status):
            def run(side):
                if side == 'from':
                    self.listed[status if status == 'RUNNING' else 'STOPPED'].append(appeared)
                    self.listed_status[appeared] = status
            return run
        def restart(side):
            if side == 'from': self.aws.migration.update(lastStatus='RUNNING')
        cases = [
            ('a stopped task appears', 'lost start', appear('STOPPED'), 'a migration task appeared'),
            ('a running task appears', 'lost start', appear('RUNNING'), 'migration task has not stopped'),
            ('the start task is no longer stopped', 'exit 4', restart, 'migration task has not stopped'),
        ]
        for name, kind, on_run, reason in cases:
            with self.subTest(name=name):
                self.held(kind); self.on_run = on_run
                with self.assertRaisesRegex(Refused, reason): self.read()
                self.assertEqual(self.mutations(), [('ecs', 'run_task'), ('ecs', 'run_task')])
                outcome = self.receipt('outcome.json')
                self.assertEqual((outcome['status'], outcome['outcome']), ('migration-not-proved-stopped', None))
                self.assertFalse(any(k.endswith('/migration-stopped-after.json') for k in self.new_keys()))
                self.assert_held_unchanged()
        # A stopped task that ages out of the listing between the proofs still proves nothing ran.
        gone = f'arn:aws:ecs:{guards.REGION}:{guards.ACCOUNT}:task/beta/' + 'd4' * 16
        self.held('lost start'); self.listed = {'RUNNING': [], 'STOPPED': [gone]}; self.listed_status = {gone: 'STOPPED'}
        self.on_run = lambda side: side == 'from' and self.listed.update(STOPPED=[])
        self.assertEqual(self.read()['public']['outcome'], 'to')
        self.assertEqual(self.receipt('migration-stopped-after.json')['task_arns'], [])

    # --- receipts on AWS failures and reviewed fresh reads (review of PR #168, MINORs) ----------

    def test_a_missing_log_stream_or_a_failed_observation_still_leaves_receipts(self):
        self.held('exit 4'); self.log_error = {'to'}
        with self.assertRaisesRegex(Refused, 'cannot be classified'): self.read()
        self.assertEqual(self.receipt('outcome.json')['status'], 'unclassified')
        self.assertIsNone(self.receipt('to-stopped.json')['result'])
        self.assertTrue(all(w[2] == schema_read.LOG_RETRY_CODES for w in self.aws.waits if w[0] == 'get_log_events'))
        self.assert_held_unchanged()
        # A container that did not exit by itself printed nothing: its log is not read.
        self.held('exit 4'); self.stop_code['to'] = 'TaskFailedToStart'
        with self.assertRaisesRegex(Refused, 'cannot be classified'): self.read()
        logs = [a['logStreamName'] for _, o, a in self.calls() if o == 'get_log_events']
        self.assertEqual(len(logs), 1); self.assertTrue(logs[0].endswith('c3' * 16))
        # A DescribeTasks failure during the wait is recorded before the refusal.
        self.held('exit 4'); self.describe_error = {'to'}
        with self.assertRaisesRegex(Refused, 'could not be observed'): self.read()
        self.assertEqual(self.receipt('to-outcome.json')['status'], 'observation-failed')
        self.assertEqual(self.mutations(), [('ecs', 'run_task')])
        self.assert_held_unchanged()

    def test_a_fresh_read_replaces_only_a_known_unclassifiable_attempt(self):
        def tokens():
            return [r['clientToken'] for r in self.run_requests]
        # An unclassifiable attempt (a read task that failed to start) qualifies: new tokens, new tasks.
        self.held('exit 4'); self.stop_code['to'] = 'TaskFailedToStart'
        with self.assertRaisesRegex(Refused, 'cannot be classified'): self.read()
        first = tokens(); self.stop_code['to'] = 'EssentialContainerExited'
        result = self.read(read_id=OTHER_READ_ID, fresh_read=READ_ID)
        self.assertEqual(result['public']['outcome'], 'to')
        self.assertEqual(len(set(tokens())), 4); self.assertEqual(tokens()[:2], first)
        self.assertEqual(self.receipt('outcome.json', OTHER_READ_ID)['fresh_read']['status'], 'unclassified')
        # A RunTask response that named no task qualifies too.
        self.held('exit 4'); self.run_answer = lambda a: {'tasks': [], 'failures': [{'reason': 'RESOURCE:ENI'}]}
        with self.assertRaisesRegex(Refused, 'did not start as one known task'): self.read()
        self.run_answer = None
        self.assertEqual(self.read(read_id=OTHER_READ_ID, fresh_read=READ_ID)['public']['outcome'], 'to')
        self.assertEqual(self.receipt('migration-stopped.json', OTHER_READ_ID)['fresh_read']['status'], 'run-task-failed')
        # Anything else refuses before any RunTask: an unknown RunTask outcome, a task not stopped in time,
        # a classified read, an attempt that does not exist and a malformed id.
        for name, setup, fresh, reason in [
            ('unknown RunTask outcome', lambda: self.run_error.add('to'), READ_ID, 'no known unclassifiable result'),
            ('not stopped in time', lambda: self.task_status.update(to='RUNNING'), READ_ID, 'no known unclassifiable result'),
            ('classified read', 'classified', READ_ID, 'no known unclassifiable result'),
            ('no such attempt', None, OTHER_READ_ID, 'no known unclassifiable result'),
            ('malformed id', None, 'not-a-read', 'invalid previous read id'),
        ]:
            with self.subTest(name=name):
                self.held('exit 4')
                if setup == 'classified':
                    self.assertEqual(self.read()['public']['outcome'], 'to')
                elif setup:
                    setup()
                    with self.assertRaises(Refused): self.read()
                    self.run_error = set(); self.task_status['to'] = 'STOPPED'
                runs = len(self.run_requests)
                with self.assertRaisesRegex(Refused, reason): self.read(read_id='5b6c7d8e-9fa0-4b1c-8d2e-3f4a5b6c7d8e', fresh_read=fresh)
                self.assertEqual(len(self.run_requests), runs)
                self.assertEqual(self.s3.objects['beta/state.json'], self.state_bytes)

    def test_a_fresh_read_refuses_an_attempt_on_another_reviewed_state(self):
        self.held('exit 4'); self.stop_code['to'] = 'TaskFailedToStart'
        with self.assertRaisesRegex(Refused, 'cannot be classified'): self.read()
        self.store.load(); self.store.change(lambda d: d.update(note='reviewed again'))
        runs = len(self.run_requests)
        with self.assertRaisesRegex(Refused, 'another reviewed state'): self.read(read_id=OTHER_READ_ID, fresh_read=READ_ID)
        self.assertEqual(len(self.run_requests), runs)

    def test_only_a_boolean_read_only_and_an_integer_version_match(self):
        def side(result):
            return schema_read.side_outcome({'stop_code': 'EssentialContainerExited', 'exit_code': 0, 'result': result}, 1)
        self.assertEqual(side(catalog(1)), 'match')
        self.assertIsNone(side(dict(catalog(1), read_only=1)))
        self.assertIsNone(side(dict(catalog(1), catalog_version=True)))
        self.assertIsNone(side(dict(catalog(1), catalog_version=1.0)))
        # Only the program's own exit counts, even with the exact printed line (logs are read only then).
        for stop_code in ['UserInitiated', 'TaskFailedToStart', None]:
            self.assertIsNone(schema_read.side_outcome({'stop_code': stop_code, 'exit_code': 0, 'result': catalog(1)}, 1))

    # --- unknown, slow or unclassifiable reads ------------------------------------------------

    def test_an_unknown_run_task_outcome_is_recorded_and_never_retried(self):
        for side in ['to', 'from']:
            with self.subTest(side=side):
                self.held('exit 4'); self.run_error = {side}
                with self.assertRaisesRegex(Refused, 'RunTask outcome unknown'): self.read()
                self.assertEqual(self.mutations(), [('ecs', 'run_task')] * (1 if side == 'to' else 2))
                self.assertEqual(self.receipt(side + '-run-outcome.json')['status'], 'outcome-unknown')
                self.assertNotIn('beta/promotions/' + self.promotion + '/schema-read-' + READ_ID + '/' + side + '-run.json', self.s3.objects)
                self.assert_held_unchanged()

    def test_a_read_task_that_does_not_stop_in_time_is_recorded_and_never_stopped(self):
        self.held('exit 4'); self.task_status['to'] = 'RUNNING'
        with self.assertRaisesRegex(Refused, 'did not stop within its bound'): self.read()
        self.assertEqual(self.mutations(), [('ecs', 'run_task')])
        self.assertEqual(self.receipt('to-outcome.json')['status'], 'not-stopped-in-time')
        waits = [w for w in self.aws.waits if w[0] == 'describe_tasks' and w[1] == schema_read.READ_WAIT_SECONDS]
        self.assertEqual(len(waits), 1)
        self.assert_held_unchanged()

    def test_a_read_that_cannot_be_classified_refuses_with_its_receipts(self):
        cases = [
            ('both match', (0, None), (0, None), {}, None),
            ('another refusal', (1, {'refused': 'schema_version_refused'}), (1, REFUSED), {}, None),
            ('no printed result', (0, False), (1, REFUSED), {}, None),
            ('wrong catalog version', (0, {'command': 'verify-catalog', 'catalog_version': 99, 'read_only': True}), (1, REFUSED), {}, None),
            ('extra result field', (0, dict(catalog(0), extra=1)), (1, REFUSED), {}, None),
            ('stopped from outside', (0, None), (1, REFUSED), {'to': 'UserInitiated'}, None),
            ('signal exit', (137, REFUSED), (1, REFUSED), {}, None),
        ]
        for name, to, source, stop_codes, _ in cases:
            with self.subTest(name=name):
                self.held('exit 4', to, source)
                if to[1] is False: self.results['to'] = (0, None)
                if name == 'extra result field': self.results['to'] = (0, dict(catalog(self.to_version), extra=1))
                self.stop_code.update(stop_codes)
                with self.assertRaisesRegex(Refused, 'cannot be classified'): self.read()
                self.assertEqual(self.mutations(), [('ecs', 'run_task'), ('ecs', 'run_task')])
                self.assertEqual(self.receipt('outcome.json')['status'], 'unclassified')
                self.assertIsNone(self.receipt('outcome.json')['outcome'])
                self.assert_held_unchanged()

    def test_a_read_task_of_another_image_or_identity_refuses(self):
        self.held('exit 4'); self.image_digest = 'sha256:' + '9' * 64
        with self.assertRaisesRegex(Refused, 'read task ran another image'): self.read()
        self.assertEqual(self.mutations(), [('ecs', 'run_task')])
        self.assert_held_unchanged()

    def test_a_state_change_during_the_read_refuses(self):
        # A change during the first read stops the second RunTask; one during the second refuses the outcome.
        for moved_at, runs in [('to', 1), ('from', 2)]:
            with self.subTest(moved_at=moved_at):
                self.held('exit 4')
                def moved(side):
                    if side == moved_at:
                        self.store.load(); self.store.change(lambda d: d.update(note='moved'))
                self.on_run = moved
                with self.assertRaisesRegex(Refused, 'state changed during the schema read'): self.read()
                self.assertEqual(self.mutations(), [('ecs', 'run_task')] * runs)

    def test_a_run_task_that_did_not_start_one_known_task_refuses_without_waiting(self):
        def failures(a):
            return {'tasks': [], 'failures': [{'reason': 'RESOURCE:ENI'}]}
        def partial(a):
            arn = f'arn:aws:ecs:{guards.REGION}:{guards.ACCOUNT}:task/beta/' + 'b2' * 16
            return {'tasks': [{'taskArn': arn, 'taskDefinitionArn': a['taskDefinition'], 'clusterArn': CLUSTER, 'startedBy': a['startedBy']}],
                    'failures': [{'reason': 'RESOURCE:ENI'}]}
        def other_starter(a):
            arn = f'arn:aws:ecs:{guards.REGION}:{guards.ACCOUNT}:task/beta/' + 'b2' * 16
            return {'tasks': [{'taskArn': arn, 'taskDefinitionArn': a['taskDefinition'], 'clusterArn': CLUSTER,
                               'startedBy': schema_release.STARTED_BY}], 'failures': []}
        for name, answer in [('failures', failures), ('a task and failures', partial), ('another starter', other_starter)]:
            with self.subTest(name=name):
                self.held('exit 4'); self.run_answer = answer
                with self.assertRaisesRegex(Refused, 'did not start as one known task'): self.read()
                self.assertEqual(self.mutations(), [('ecs', 'run_task')])
                self.assertFalse(any(o == 'describe_tasks' and 'b2' * 16 in a['tasks'][0] for _, o, a in self.calls()))
                self.assertIn('response', self.receipt('to-run.json'))
                self.assert_held_unchanged()

    def test_the_composed_overrides_are_the_documented_ones(self):
        document = json.loads(Path(schema_read.OVERRIDES).read_text())
        names = {item['name']: item['overrides']['containerOverrides'][0]['command'] for item in document['overrides']}
        self.assertEqual(names['verify-catalog'], ['verify-catalog'])
        self.assertEqual(names['verify-catalog-baseline'][:2], ['verify-catalog', '--version'])
        self.assertEqual(schema_read.compose(24)[1], ['verify-catalog', '--version', '24'])
        for bad in [0, -1, True, '24', None]:
            with self.subTest(bad=bad), self.assertRaises(Refused):
                schema_read.compose(bad)

    # --- the operator entry point -------------------------------------------------------------

    def test_maintenance_entry_writes_a_private_result_and_refuses_without_its_arguments(self):
        self.held('exit 4')
        directory = tempfile.TemporaryDirectory(); self.addCleanup(directory.cleanup)
        output = Path(directory.name) / 'read.json'
        self.aws.client = lambda name: self.s3
        with patch('ops.promotion.maintenance.AWS', lambda: self.aws), \
             patch('ops.promotion.maintenance.Store', lambda s3, bucket, prefix: self.store), \
             patch('ops.promotion.maintenance.Runner', lambda aws, store: self.runner), \
             patch.object(schema_read, 'new_read_id', lambda: READ_ID), \
             patch.object(schema_read, 'api', lambda _: FINISHED), \
             patch('sys.stdout') as stdout:
            code = maintenance_main(['read-schema-version', '--state-bucket', 'bucket', '--expected-state-sha256', digest(self.state),
                                     '--output', str(output)])
        self.assertEqual(code, 0)
        self.assertEqual(stat.S_IMODE(os.stat(output).st_mode), 0o600)
        written = json.loads(output.read_text())
        self.assertEqual(written['public']['outcome'], 'to')
        self.assertEqual(written['public']['read_id'], READ_ID)
        self.assertEqual(written['public']['receipt_prefix'], 'promotions/' + self.promotion + '/schema-read-' + READ_ID + '/')
        printed = json.loads(''.join(c.args[0] for c in stdout.write.call_args_list if c.args[0].strip()))
        self.assertEqual(printed['outcome'], 'to')
        with patch('sys.stderr'), self.assertRaises(SystemExit):
            maintenance_main(['read-schema-version', '--state-bucket', 'bucket', '--output', str(output) + '2'])
        with patch('ops.promotion.maintenance.AWS', lambda: self.aws), patch('sys.stderr'):
            self.assertEqual(maintenance_main(['read-schema-version', '--state-bucket', 'bucket', '--expected-state-sha256', digest(self.state),
                                               '--output', str(output)]), 1)  # Never overwrites an earlier attempt.
        # Inside GitHub Actions the entry point refuses before it builds any AWS client.
        built = []
        with patch('ops.promotion.maintenance.AWS', lambda: built.append(1)), patch('sys.stderr'), \
             patch.dict('os.environ', {'GITHUB_ACTIONS': 'true'}):
            self.assertEqual(maintenance_main(['read-schema-version', '--state-bucket', 'bucket', '--expected-state-sha256', digest(self.state),
                                               '--output', str(output) + '-actions']), 1)
        self.assertEqual(built, [])
        self.assertEqual(json.loads(Path(str(output) + '-actions').read_text())['reason'], 'the schema read is not a workflow operation')
        # A refusal after receipts names the attempt and its receipt prefix, in the private file and on stderr.
        self.run = dict(FINISHED, status='in_progress')
        with patch('ops.promotion.maintenance.AWS', lambda: self.aws), \
             patch('ops.promotion.maintenance.Store', lambda s3, bucket, prefix: self.store), \
             patch('ops.promotion.maintenance.Runner', lambda aws, store: self.runner), \
             patch.object(schema_read, 'new_read_id', lambda: OTHER_READ_ID), \
             patch.object(schema_read, 'api', lambda _: self.run), patch('sys.stderr') as stderr:
            self.assertEqual(maintenance_main(['read-schema-version', '--state-bucket', 'bucket', '--expected-state-sha256',
                                               digest(self.state), '--output', str(output) + '-refused']), 1)
        failure = json.loads(Path(str(output) + '-refused').read_text())
        self.assertEqual((failure['read_id'], failure['receipt_prefix']),
                         (OTHER_READ_ID, 'promotions/<promotion id>/schema-read-' + OTHER_READ_ID + '/'))
        self.assertEqual(failure['reason'], 'original workflow must be terminal')
        self.assertIn(OTHER_READ_ID, ''.join(c.args[0] for c in stderr.write.call_args_list))
        with patch('sys.stderr'), self.assertRaises(SystemExit):
            maintenance_main(['inspect', '--state-bucket', 'bucket', '--fresh-read', READ_ID])


if __name__ == '__main__':
    unittest.main()
