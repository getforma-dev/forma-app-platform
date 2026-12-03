#!/usr/bin/env python3
"""APP-201 break proofs: break each guard of ops/promotion/schema_read.py and see a test fail.

Each mutation replaces one exact source fragment (it must occur once), runs
`python3 -m unittest ops.promotion.test_schema_read`, and restores the file's exact
bytes afterwards, even on interruption. A mutation that leaves every test passing is a
gap and makes this script exit 1. Run from the repository root:

    python3 evidence/APP-201/break_proofs.py
"""
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
SOURCE = ROOT / 'ops/promotion/schema_read.py'
TEST = ['python3', '-m', 'unittest', 'ops.promotion.test_schema_read']

MUTATIONS = [
    ('GitHub Actions environment refused', "require(os.environ.get('GITHUB_ACTIONS', '').lower() != 'true', 'the schema read", "require(True, 'the schema read"),
    ('reviewed hash format', "re.fullmatch(r'[0-9a-f]{64}', expected_state_sha256), 'exact", "True, 'exact"),
    ('reviewed hash bound', "require(digest(state) == expected_state_sha256, 'state changed since", "require(True, 'state changed since"),
    ('phase executing', "active.get('phase') == 'executing' and release", "active.get('phase') and release"),
    ('a migration, not a contract-only release', "and release and schema_release.migrates(release),", "and release,"),
    ('a journaled migration start required', "and 'schema-migrate' in names\n", "\n"),
    ('nothing after the migration', "all(name in REQUIRED or name == 'schema-migrate' or PREPARED.fullmatch(name) for name in names)", "True"),
    ('no duplicate journal entries', "len(names) == len(set(names)) and set(REQUIRED)", "set(REQUIRED)"),
    ('only the migration start may be unresolved',
     "require(all(x['status'] == 'confirmed' or (x['name'] == 'schema-migrate' and x['status'] == 'intent') for x in journal),",
     "require(True,"),
    ('non-workflow operator identity', "    operator_identity(identity, state)\n", "\n"),
    ('start receipt names one task', "require(isinstance(tasks, list) and len(tasks) == 1 and not started.get('failures')",
     "require(isinstance(tasks, list) and len(tasks) >= 0"),
    ('stopped means STOPPED', "all(t.get('lastStatus') == 'STOPPED' for t in tasks)", "True"),
    ('MISSING is the only accepted failure', "all(f.get('reason') == 'MISSING' for f in failures)", "True"),
    ('described tasks are the named ones', "sorted(seen) == sorted(arns) and len(set(seen)) == len(seen)", "True"),
    ('a paginated listing refuses', "require(not listed.get('nextToken') and", "require("),
    ('both desired statuses listed', "for status in ('RUNNING', 'STOPPED'):", "for status in ('STOPPED',):"),
    ('listed tasks are described', "    if arns:\n        observed = runner.read('ecs', 'describe_tasks', cluster=cluster, tasks=arns)",
     "    if False:\n        observed = runner.read('ecs', 'describe_tasks', cluster=cluster, tasks=arns)"),
    ('intent receipt before RunTask', "        self.receipt(side + '-run-intent', {'request': request})\n", "\n"),
    ('unknown RunTask outcome never retried', "            raise Refused('RunTask outcome unknown; recorded, never retried') from None",
     "            response = aws.call('ecs', 'run_task', **request)"),
    ('RunTask started one known task', "require(not response.get('failures') and len(tasks) == 1 and task_arn(",
     "require(len(tasks) == 1 or task_arn("),
    ('bounded wait recorded', "                self.receipt(side + '-outcome', {", "                (lambda *_: None)(side + '-outcome', {"),
    ('read task image', "require(containers[0].get('image') == image and containers[0].get('imageDigest') in digests,",
     "require(containers[0].get('image') == image,"),
    ('only the program\'s own exit counts', "if read['stop_code'] != 'EssentialContainerExited' or", "if"),
    ('exact printed catalog line', "read['result'] == {'command': 'verify-catalog', 'catalog_version': version, 'read_only': True}",
     "isinstance(read['result'], dict) and read['result'].get('read_only')"),
    ('catalog refusal is the exact line', "read['exit_code'] == 1 and read['result'] == CATALOG_REFUSED", "read['exit_code'] != 0"),
    ('state rechecked before each RunTask', "        attempt.unchanged('state changed during the schema read; review it again')\n", "\n"),
    ('state rechecked at the end', "require(after == expected_state_sha256, 'state changed during", "require(True, 'state changed during"),
    ('unclassified refuses', "require(outcome is not None, 'the read cannot", "require(True, 'the read cannot"),
    ('deterministic client tokens', "token_id = str(uuid.uuid5(uuid.NAMESPACE_URL, 'forma:schema-read:' + active['promotion_id'] + ':' + expected_state_sha256))",
     "token_id = str(uuid.uuid4())"),
    ('from version in the baseline override', "[('--version', str(from_version))]", "[('--version', '1')]"),
    ('to/from classification', "('match', 'differs'): 'to', ('differs', 'match'): 'from'", "('match', 'differs'): 'from', ('differs', 'match'): 'to'"),
    # Review of PR #168 (2026-12-02).
    ('original run read and ended', "    original_run_ended(run, active, migrate, runner.clock())\n", "\n"),
    ('an intent waits out the credential fence', "    if migrate['status'] == 'intent':", "    if False:"),
    ('a confirmed start needs a completed run', "        require(run.get('status') == 'completed', 'original workflow must be terminal')", "        pass"),
    ('second proof describes again', "        again = migration_stopped(runner, store, active, migrate, outputs['ClusterName'])", "        again = proof"),
    ('no migration task appears between the proofs', "require(set(again['task_arns']) <= set(proof['task_arns']),", "require(True,"),
    ('a missing log stream is retried', "retry_codes=LOG_RETRY_CODES, ", ""),
    ('a failed log read is unknown, not an error', "        except Exception:\n            return None", "        except Refused:\n            return None"),
    ('logs read only after the container exited by itself', "if task.get('stopCode') == 'EssentialContainerExited' else None", "if True else None"),
    ('a failed observation is recorded', "        except Exception as error:\n            expired = isinstance(error, Refused)",
     "        except Refused as error:\n            expired = isinstance(error, Refused)"),
    ('read_only is a boolean', "and type(read['result']['read_only']) is bool", "and True"),
    ('catalog version is an integer', "type(read['result']['catalog_version']) is int", "True"),
    ('fresh read only after an unclassified outcome', "require(outcome.get('status') == 'unclassified',", "require(True,"),
    ('fresh read only after a RunTask that named no task', "(response.get('failures') or len(response.get('tasks') or []) != 1)", "True"),
    ('fresh read on the same reviewed state', "\n                and value.get('reviewed_state_sha256') == expected_state_sha256,", ","),
    ('fresh read folds into the client tokens', "\n                                  + ':fresh:' + fresh['read_id']", ""),
]


def run():
    return subprocess.run(TEST, cwd=ROOT, capture_output=True, text=True).returncode


def main():
    original = SOURCE.read_bytes()
    text = original.decode()
    require_clean = run()
    if require_clean != 0:
        print('unmutated tests fail; fix them first'); return 1
    gaps = 0
    print('| # | guard broken | tests |'); print('| --- | --- | --- |')
    try:
        for index, (name, old, new) in enumerate(MUTATIONS, 1):
            if text.count(old) != 1:
                print(f'| {index} | {name} | fragment not found exactly once |'); gaps += 1; continue
            SOURCE.write_text(text.replace(old, new))
            code = run()
            SOURCE.write_bytes(original)
            failed = code != 0
            gaps += not failed
            print(f'| {index} | {name} | {"failed when broken" if failed else "PASSED WHILE BROKEN (gap)"} |')
    finally:
        SOURCE.write_bytes(original)
    restored = run()
    print(f'\nrestored source: tests {"pass" if restored == 0 else "FAIL"}; mutations {len(MUTATIONS)}, gaps {gaps}')
    return 0 if gaps == 0 and restored == 0 else 1


if __name__ == '__main__':
    sys.exit(main())
