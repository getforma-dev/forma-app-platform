"""Read the schema version during a held schema release (APP-201).

An operator command, never a workflow permission: `maintenance read-schema-version`.
It is the read step of the fix-forward path in docs/pitch/BETA-PROMOTION.md
("Failure and recovery"): after a schema release's migration ended without a known
commit outcome (the reserved exit 4, a signal, another code, an expired observation
or an unresolved start), it tells whether the database is at the release's `to`
version, its `from` version, or neither.

When it runs: only while an `executing` schema migration holds the lock, with a
journaled migration start, nothing after it, and both services stopped on the
candidate. It is bound to the exact reviewed state hash and refuses the workflow
roles and a GitHub Actions environment. Every other state refuses before any AWS
call; the original run and the boundary refuse before any RunTask.

What it does, in order:
1. proves the original workflow run ended (review of PR #168, MAJOR): its identity and
   `status` `completed`, read as the restore plan reads it. When the migration start is
   only an intent, the run's RunTask may have been accepted after its client gave up, so
   the read also waits out the 65-minute credential fence after the run ended
   (`terminal_proof`), as abandonment and the restore do;
2. proves the stack is on the candidate with both services stopped (the same
   boundary the restore plan reads);
3. proves the migration task STOPPED: DescribeTasks of the start receipt's task, where
   `MISSING` counts as stopped (a running task is never missing); or, for a start that
   is only an intent, ListTasks by `startedBy` `forma-schema-release` with both desired
   statuses, then DescribeTasks of each. A task that has not stopped refuses. It never
   stops a task: a task stopped from outside may stop on either side of its COMMIT;
4. runs the stack's `OperatorTaskDefinition` twice, with the documented overrides
   `verify-catalog` (the `to` catalog) and `verify-catalog-baseline` with `--version`
   set to the packet's `from` version. Each request is composed by
   infra/scripts/window_requests.py `run_task_request`, with client tokens derived from
   the promotion and the reviewed state hash, so a later attempt on the same state names
   the same tasks. Each RunTask has an intent receipt before it and a response receipt
   after it; an unknown outcome is recorded and never retried. Each task gets a bounded
   wait; its stopped observation, exit code and printed JSON become immutable receipts;
5. proves the migration stopped again, after both reads: no migration task may appear
   that the first proof did not see (a stopped one may age out of the listing), and
   every one is still STOPPED or MISSING;
6. classifies: `to` when only the `to` catalog matches, `from` when only the `from`
   catalog matches, `neither` when both refuse their catalog, and a refusal for anything
   else (both match, another refusal, no printed result, a task stopped from outside).

It never changes the lock, the phase, the journal or the stack, and starts no other
task. Its only writes are its receipts, under
`promotions/<promotion id>/schema-read-<attempt id>/`, each with If-None-Match. The
reads connect as `genui_migration`, read-only, and roll back.

It takes no lease and writes no state. The state hash is checked before the first
RunTask, between the reads and at the end, so a run that moved the state since the
operator's review refuses the outcome.

`fresh_read` names a previous attempt on the same reviewed state whose result is known
and unclassifiable (its outcome receipt says `unclassified`, or a RunTask response named
no single task). Only then the attempt's client tokens fold in that read id, so ECS
starts new read tasks instead of naming the failed ones again. An unknown RunTask
outcome or a task that did not stop in time never qualifies.
"""
import importlib.util
import json
import os
import re
import uuid

from . import schema_release
from .candidate import REPOSITORY, api
from .expiry_policy import operator_identity
from .github import run_identity
from .guards import ACCOUNT, IMAGE_KEYS, REGION
from .maintenance import operation_receipt, terminal_proof
from .runner import ROOT
from .schema_recovery import PREPARED, REQUIRED, read_receipt
from .state import Refused, digest, no_duplicates, now, require

OVERRIDES = ROOT / 'app/operator/overrides.json'
WINDOW_REQUESTS = ROOT / 'infra/scripts/window_requests.py'
# verify-catalog proves its catalog in seconds; the rest is Fargate provisioning.
READ_WAIT_SECONDS = 600
# CloudWatch Logs can lag the task's stop by a few seconds.
LOG_WAIT_SECONDS = 60
LOG_EVENT_BYTES_MAX = 1024 * 1024
LIST_MAX = 100
STEPS = {'to': 'schema-read-to', 'from': 'schema-read-from'}
CATALOG_REFUSED = {'refused': 'catalog_refused'}
READ_ID = re.compile(r'[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}\Z')
# A log stream that does not exist yet (or ever: the container never started) is not an error.
LOG_RETRY_CODES = frozenset({'ResourceNotFoundException'})


def new_read_id():
    return str(uuid.uuid4())


def window_requests():
    """The request composer, loaded by path (never installed), as admission.py does."""
    spec = importlib.util.spec_from_file_location('genui_window_requests', WINDOW_REQUESTS)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def compose(from_version, composer=None):
    """The two documented overrides and their commands: (to overrides, from command, from overrides, to command)."""
    require(type(from_version) is int and 0 < from_version <= 10000, 'invalid schema version')
    composer = composer or window_requests()
    document = json.loads(OVERRIDES.read_text(), object_pairs_hook=composer.no_duplicates)
    to = composer.compose_operator_command(document, 'verify-catalog', [], [])
    source = composer.compose_operator_command(document, 'verify-catalog-baseline', [('--version', str(from_version))], [])
    operator = composer.operator_module()
    commands = []
    for overrides in (to, source):
        command = overrides['containerOverrides'][0]['command']
        parsed = operator.parse(command)
        require(parsed.command == 'verify-catalog', 'only verify-catalog runs here')
        commands.append(command)
    require(commands == [['verify-catalog'], ['verify-catalog', '--version', str(from_version)]], 'documented overrides differ')
    return to, commands[1], source, document['container']


def held_release(state):
    """Pure: the held schema migration this read applies to, or Refused. No AWS call."""
    active = state.get('active')
    packet = (active or {}).get('packet') or {}
    release = packet.get('schema_release')
    require(active and active.get('phase') == 'executing' and release and schema_release.migrates(release),
            'only an executing schema migration holds a schema read')
    journal = active['journal']
    names = [x['name'] for x in journal]
    require(len(names) == len(set(names)) and set(REQUIRED) <= set(names) and 'schema-migrate' in names
            and all(name in REQUIRED or name == 'schema-migrate' or PREPARED.fullmatch(name) for name in names),
            'schema read requires the held migration: the stopped execution, a journaled migration start and nothing after it')
    require(all(x['status'] == 'confirmed' or (x['name'] == 'schema-migrate' and x['status'] == 'intent') for x in journal),
            'only the migration start may be unresolved; reconcile the other operation')
    migrate = next(x for x in journal if x['name'] == 'schema-migrate')
    require(journal[-1] is migrate or migrate['status'] == 'confirmed', 'only the migration start may be unresolved; reconcile the other operation')
    return active, release, migrate


def original_run_ended(run, active, migrate, clock):
    """The original workflow run can no longer start a migration task the proofs cannot see."""
    if migrate['status'] == 'intent':
        # Its RunTask may have been accepted after the client timed out: wait out its credentials.
        terminal_proof(run, active, clock)
    else:
        run_identity(run, active['authorization']['run_id'], active['candidate_sha'])
        require(run.get('status') == 'completed', 'original workflow must be terminal')


def fresh_basis(store, promotion, expected_state_sha256, fresh_read):
    """A previous attempt on this reviewed state with a known, unclassifiable result, or Refused."""
    require(isinstance(fresh_read, str) and READ_ID.fullmatch(fresh_read), 'invalid previous read id')
    prefix = 'promotions/' + promotion + '/schema-read-' + fresh_read + '/'
    def load(name):
        try:
            raw = read_receipt(store, prefix + name + '.json')
        except Refused:
            return None
        value = json.loads(raw, object_pairs_hook=no_duplicates)
        require(isinstance(value, dict) and value.get('read_id') == fresh_read
                and value.get('reviewed_state_sha256') == expected_state_sha256, 'previous read was on another reviewed state')
        return value
    outcome = load('outcome')
    if outcome is not None:
        require(outcome.get('status') == 'unclassified', 'previous read has no known unclassifiable result; read with the same tokens')
        return {'read_id': fresh_read, 'receipt': prefix + 'outcome.json', 'status': 'unclassified'}
    for side in ('to', 'from'):
        run = load(side + '-run')
        response = (run or {}).get('response')
        if isinstance(response, dict) and (response.get('failures') or len(response.get('tasks') or []) != 1):
            return {'read_id': fresh_read, 'receipt': prefix + side + '-run.json', 'status': 'run-task-failed'}
    raise Refused('previous read has no known unclassifiable result; read with the same tokens')


def task_arn(arn, cluster):
    return isinstance(arn, str) and re.fullmatch(r'arn:aws:ecs:%s:%s:task/%s/[0-9a-f]{32}' % (REGION, ACCOUNT, re.escape(cluster)), arn)


def stopped_or_missing(response, arns):
    """Every named task STOPPED, or MISSING (a running task is never missing); nothing else."""
    tasks = response.get('tasks') or []
    failures = response.get('failures') or []
    seen = [t.get('taskArn') for t in tasks] + [f.get('arn') for f in failures]
    require(sorted(seen) == sorted(arns) and len(set(seen)) == len(seen)
            and all(t.get('lastStatus') == 'STOPPED' for t in tasks)
            and all(f.get('reason') == 'MISSING' for f in failures),
            'migration task has not stopped; keep the lock, do not stop it, describe it again later')
    return [f['arn'] for f in failures]


def migration_stopped(runner, store, active, migrate, cluster):
    """Read-only proof that no migration task can still commit."""
    request = migrate['request']
    arguments = request.get('arguments') if isinstance(request, dict) else None
    require(migrate.get('request_sha256') == digest(request) and isinstance(arguments, dict)
            and request.get('service') == 'ecs' and request.get('operation') == 'run_task'
            and arguments.get('cluster') == cluster and arguments.get('startedBy') == schema_release.STARTED_BY,
            'migration start request differs')
    if migrate['status'] == 'confirmed':
        started = operation_receipt(store, migrate, active['promotion_id'], 'migration start')['response']
        tasks = started.get('tasks')
        require(isinstance(tasks, list) and len(tasks) == 1 and not started.get('failures')
                and task_arn(tasks[0].get('taskArn'), cluster), 'migration start is not one known task; reconcile')
        arns = [tasks[0]['taskArn']]
        observed = runner.read('ecs', 'describe_tasks', cluster=cluster, tasks=arns)
        missing = stopped_or_missing(observed, arns)
        return {'proof': 'describe-start-task', 'task_arns': arns, 'missing': missing, 'observations': [observed]}
    listings = []
    arns = []
    for status in ('RUNNING', 'STOPPED'):
        listed = runner.read('ecs', 'list_tasks', cluster=cluster, startedBy=schema_release.STARTED_BY, desiredStatus=status)
        require(not listed.get('nextToken') and len(listed.get('taskArns') or []) <= LIST_MAX, 'too many schema-release tasks to prove; reconcile')
        listings.append(listed)
        for arn in listed.get('taskArns') or []:
            require(task_arn(arn, cluster), 'unexpected schema-release task')
            if arn not in arns:
                arns.append(arn)
    observations = []
    missing = []
    if arns:
        observed = runner.read('ecs', 'describe_tasks', cluster=cluster, tasks=arns)
        missing = stopped_or_missing(observed, arns)
        require(all(t.get('startedBy') == schema_release.STARTED_BY for t in observed.get('tasks') or []), 'unexpected schema-release task')
        observations.append(observed)
    return {'proof': 'list-started-by', 'task_arns': arns, 'missing': missing, 'listings': listings, 'observations': observations}


class Read:
    """One attempt: its receipts and the reviewed state it is bound to."""

    def __init__(self, runner, expected_state_sha256, read_id):
        self.runner, self.store, self.expected = runner, runner.store, expected_state_sha256
        self.read_id = read_id
        self.receipts = []

    def prefix(self):
        return 'promotions/' + self.promotion + '/schema-read-' + self.read_id + '/'

    def receipt(self, name, value):
        key = self.prefix() + name + '.json'
        sha = self.store.immutable(key, dict(value, observed_at_utc=now(), read_id=self.read_id, reviewed_state_sha256=self.expected))
        self.receipts.append({'key': key, 'sha256': sha})
        return sha

    def unchanged(self, reason):
        require(digest(self.store.load()) == self.expected, reason)

    def run(self, side, request, container, image, digests, definition):
        aws = self.runner.aws
        self.receipt(side + '-run-intent', {'request': request})
        try:
            response = aws.call('ecs', 'run_task', **request)
        except Exception as error:
            # Never retried: the task may have started. A later attempt on the same reviewed
            # state sends the same client token, so ECS names that task instead of a new one.
            try:
                self.receipt(side + '-run-outcome', {'status': 'outcome-unknown', 'error': type(error).__name__})
            except Exception:
                pass  # Never hide the original failure behind a receipt failure.
            raise Refused('RunTask outcome unknown; recorded, never retried') from None
        self.receipt(side + '-run', {'request': request, 'response': response})
        tasks = response.get('tasks') or []
        cluster_arn = f'arn:aws:ecs:{REGION}:{ACCOUNT}:cluster/{request["cluster"]}'
        require(not response.get('failures') and len(tasks) == 1 and task_arn(tasks[0].get('taskArn'), request['cluster'])
                and tasks[0].get('taskDefinitionArn') == request['taskDefinition'] and tasks[0].get('clusterArn') == cluster_arn
                and tasks[0].get('startedBy') == request['startedBy'], 'read task did not start as one known task; reconcile')
        arn = tasks[0]['taskArn']
        try:
            observed = aws.wait('ecs', 'describe_tasks', lambda r: len(r.get('tasks') or []) == 1 and r['tasks'][0].get('lastStatus') == 'STOPPED',
                                timeout=READ_WAIT_SECONDS, cluster=request['cluster'], tasks=[arn])
        except Exception as error:
            expired = isinstance(error, Refused)
            try:
                self.receipt(side + '-outcome', {'status': 'not-stopped-in-time' if expired else 'observation-failed',
                                                 'task_arn': arn, **({} if expired else {'error': type(error).__name__})})
            except Exception:
                pass  # Never hide the original failure behind a receipt failure.
            raise Refused('read task did not stop within its bound; it is never stopped, read again later' if expired
                          else 'read task could not be observed; it is never stopped, read again later') from None
        task = observed['tasks'][0]
        containers = task.get('containers') or []
        require(not observed.get('failures') and task.get('taskArn') == arn and task.get('taskDefinitionArn') == request['taskDefinition']
                and len(containers) == 1 and containers[0].get('name') == container, 'read task differs; reconcile')
        require(containers[0].get('image') == image and containers[0].get('imageDigest') in digests, 'read task ran another image; reconcile')
        exit_code = containers[0].get('exitCode')
        # Only a container that ran and exited by itself can have printed a result.
        result = self.result(arn, definition) if task.get('stopCode') == 'EssentialContainerExited' else None
        self.receipt(side + '-stopped', {'task_arn': arn, 'command': request['overrides']['containerOverrides'][0]['command'],
                                         'stop_code': task.get('stopCode'), 'stopped_reason': task.get('stoppedReason'),
                                         'exit_code': exit_code, 'result': result, 'observation': observed})
        return {'task_arn': arn, 'stop_code': task.get('stopCode'), 'exit_code': exit_code, 'result': result}

    def result(self, arn, definition):
        """The last JSON object the task printed (stdout or stderr) in its log stream, or None."""
        container = definition['containerDefinitions'][0]
        options = (container.get('logConfiguration') or {}).get('options') or {}
        group, prefix = options.get('awslogs-group'), options.get('awslogs-stream-prefix')
        require(group and prefix, 'operator task definition has no awslogs configuration')
        stream = prefix + '/' + container['name'] + '/' + arn.rsplit('/', 1)[-1]
        def last(response):
            value = None
            for event in response.get('events') or []:
                message = event.get('message')
                if not isinstance(message, str) or len(message.encode()) > LOG_EVENT_BYTES_MAX:
                    continue
                try:
                    parsed = json.loads(message)
                except ValueError:
                    continue
                if isinstance(parsed, dict):
                    value = parsed
            return value
        try:
            return last(self.runner.aws.wait('logs', 'get_log_events', lambda r: last(r) is not None, timeout=LOG_WAIT_SECONDS,
                                             retry_codes=LOG_RETRY_CODES, logGroupName=group, logStreamName=stream, startFromHead=True))
        except Exception:
            return None  # Classified as unknown below; a later attempt reads the same tasks' logs again.


def side_outcome(read, version):
    """'match', 'differs' or None: only the program's own exit, with its exact printed line, counts."""
    if read['stop_code'] != 'EssentialContainerExited' or type(read['exit_code']) is not int:
        return None
    if read['exit_code'] == 0 and read['result'] == {'command': 'verify-catalog', 'catalog_version': version, 'read_only': True} \
            and type(read['result']['read_only']) is bool and type(read['result']['catalog_version']) is int:
        return 'match'
    if read['exit_code'] == 1 and read['result'] == CATALOG_REFUSED:
        return 'differs'
    return None


OUTCOMES = {('match', 'differs'): 'to', ('differs', 'match'): 'from', ('differs', 'differs'): 'neither'}
NEXT = {'to': 'The migration committed. Fixing forward onto the candidate is a separately reviewed operator delivery; keep the lock.',
        'from': 'The commit did not take effect. Restoring or migrating again is a separately reviewed operator delivery; keep the lock.',
        'neither': 'The database is in no reviewed state. Activate nothing and keep the lock; restoring the snapshot is a separately reviewed operation.'}


def read(runner, expected_state_sha256, read_id=None, read_run=None, fresh_read=None):
    """The reviewed read: guards, the ended run, the migration-stopped proofs, two verify-catalog tasks and the outcome."""
    require(os.environ.get('GITHUB_ACTIONS', '').lower() != 'true', 'the schema read is not a workflow operation')
    require(isinstance(expected_state_sha256, str) and re.fullmatch(r'[0-9a-f]{64}', expected_state_sha256), 'exact reviewed state hash required')
    store = runner.store
    state = store.load()
    require(digest(state) == expected_state_sha256, 'state changed since operator review')
    active, release, migrate = held_release(state)
    packet = active['packet']
    composer = window_requests()
    to_overrides, from_command, from_overrides, container = compose(release['from_version'], composer)
    identity = runner.aws.identity()
    operator_identity(identity, state)
    run = (read_run or api)(f'repos/{REPOSITORY}/actions/runs/{active["authorization"]["run_id"]}')
    original_run_ended(run, active, migrate, runner.clock())
    promotion = schema_release.promotion_identity(active['promotion_id'])
    fresh = None if fresh_read is None else fresh_basis(store, promotion, expected_state_sha256, fresh_read)
    # The stack is on the candidate, both services stopped, every boundary exact.
    stopped = runner.boundary(0, packet['parameters'], after=True)
    outputs = stopped['outputs']
    definition = stopped['definitions']['OperatorTaskDefinition']
    require(definition['containerDefinitions'][0]['name'] == container, 'operator task container differs from the documented overrides')
    proof = migration_stopped(runner, store, active, migrate, outputs['ClusterName'])
    attempt = Read(runner, expected_state_sha256, read_id or new_read_id())
    require(READ_ID.fullmatch(attempt.read_id) and attempt.read_id != fresh_read, 'invalid read id')
    attempt.promotion = promotion
    attempt.receipt('migration-stopped', dict(proof, identity_arn=identity['Arn'], schema_release=release,
                                              stopped_boundary_services=stopped['services'], original_run=run, fresh_read=fresh))
    # Stable for this promotion and reviewed state: a later attempt names the same tasks. A reviewed
    # fresh read (a previous attempt with a known unclassifiable result) folds in that attempt's id.
    token_id = str(uuid.uuid5(uuid.NAMESPACE_URL, 'forma:schema-read:' + active['promotion_id'] + ':' + expected_state_sha256))
    if fresh:
        token_id = str(uuid.uuid5(uuid.NAMESPACE_URL, 'forma:schema-read:' + active['promotion_id'] + ':' + expected_state_sha256
                                  + ':fresh:' + fresh['read_id']))
    requests = {'to': composer.run_task_request(outputs, 'OperatorTaskDefinition', to_overrides, token_id, STEPS['to']),
                'from': composer.run_task_request(outputs, 'OperatorTaskDefinition', from_overrides, token_id, STEPS['from'])}
    image = packet['parameters'][IMAGE_KEYS['operator']]
    operator = packet['registry']['operator']
    digests = [operator['manifest_digest'], operator['index_digest']]
    reads = {}
    for side in ('to', 'from'):
        attempt.unchanged('state changed during the schema read; review it again')
        reads[side] = attempt.run(side, requests[side], container, image, digests, definition)
    # Again after both reads: a migration task the first proof did not see, or one no longer
    # stopped, refuses instead of an outcome. A stopped task may age out of the listing.
    try:
        again = migration_stopped(runner, store, active, migrate, outputs['ClusterName'])
        require(set(again['task_arns']) <= set(proof['task_arns']),
                'a migration task appeared during the schema read; keep the lock, do not stop it, reconcile')
    except Refused as error:
        attempt.receipt('outcome', {'status': 'migration-not-proved-stopped', 'outcome': None, 'reason': str(error),
                                    'promotion_id': active['promotion_id'], 'before_state_sha256': expected_state_sha256, 'reads': reads})
        raise
    attempt.receipt('migration-stopped-after', again)
    outcome = OUTCOMES.get((side_outcome(reads['to'], release['to_version']), side_outcome(reads['from'], release['from_version'])))
    after = digest(store.load())
    record = {'status': 'read' if outcome else 'unclassified', 'outcome': outcome, 'promotion_id': active['promotion_id'],
              'from_version': release['from_version'], 'to_version': release['to_version'],
              'before_state_sha256': expected_state_sha256, 'after_state_sha256': after,
              'reads': reads, 'fresh_read': fresh}
    attempt.receipt('outcome', record)
    require(after == expected_state_sha256, 'state changed during the schema read; review it again')
    require(outcome is not None, 'the read cannot be classified as to, from or neither; inspect the receipts and read again')
    public = {'status': 'read', 'outcome': outcome, 'promotion_id': active['promotion_id'], 'from_version': release['from_version'],
              'to_version': release['to_version'], 'state_sha256': expected_state_sha256, 'read_id': attempt.read_id,
              'receipt_prefix': attempt.prefix(), 'receipts': [r['key'] for r in attempt.receipts], 'next': NEXT[outcome]}
    return {'receipt': record, 'public': public, 'receipts': attempt.receipts}

