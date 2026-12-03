"""APP-087: the parser release record in the activation preflight, and the cold parser build.

Offline. The real `scripts/check-parser-record.py` runs only where it answers
before any GitHub call (a manifest with no record). No test passes
`--github-api-fixture` through the gate, because the gate cannot.
"""
import hashlib
import inspect
import json
from pathlib import Path
import re
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from ops.promotion import build, guards, parser_record
from ops.promotion.runner import Runner
from ops.promotion.state import Refused, Store
from ops.promotion.test_artifacts import bundle
from ops.promotion.test_runner import FakeAWS, NOW, fixture
from ops.promotion.test_state import MemoryS3

ROOT = Path(__file__).resolve().parents[2]
GUEST, HOST = 'a' * 64, 'b' * 64
RUN_URL = 'https://github.com/getforma-dev/forma-app-platform/actions/runs/47022560148/attempts/1'
ADMITTED = {'admitted': True, 'wasm_sha256': GUEST, 'host_sha256': HOST, 'record': 'evidence/APP-017/parser-records/' + GUEST + '.json',
            'origin_verification': 'github-api', 'reasons': [], 'run_url': RUN_URL}
# Lines of parser-release.yml run 47022560148 ("Build the runtime image"), and what a cached parser stage prints.
COLD = """#35 [parser 5/5] RUN --mount=type=cache,id=genui-cargo-registry,target=/usr/local/cargo/registry,sharing=locked python3 verify_vendor.py
#35 27.23    Compiling parser-guest v0.1.0 (/source/parser/guest)
#35 224.3    Compiling parser-host v0.1.0 (/source/parser/host)
#35 DONE 601.4s
"""
CACHED = """#35 [parser 5/5] RUN --mount=type=cache,id=genui-cargo-registry,target=/usr/local/cargo/registry,sharing=locked python3 verify_vendor.py
#35 CACHED
"""
STALE_TARGET = """#35 [parser 5/5] RUN --mount=type=cache,id=genui-cargo-registry,target=/usr/local/cargo/registry,sharing=locked python3 verify_vendor.py
#35 1.204     Finished `release` profile [optimized] target(s) in 0.31s
#35 1.611     Finished `release` profile [optimized] target(s) in 0.38s
#35 DONE 2.0s
"""
# What Buildx prints through a docker-container builder with build.py's own flags (two exporters, output to a
# file), captured 2026-12-02 from a probe build whose RUN step echoed cargo's two lines (Buildx v0.37.2,
# BuildKit v0.35.1). The promotion's qualify job uses that driver; its own log is first seen on a promotion.
CONTAINER_DRIVER = """#6 [stage-0 2/2] RUN --mount=type=cache,id=app087-probe,target=/c,sharing=locked sh -c 'echo "   Compiling parser-guest v0.1.0 (/source/parser/guest)" >&2; sleep 1; echo "   Compiling parser-host v0.1.0 (/source/parser/host)" >&2; echo "    Finished \\`release\\` profile [optimized] target(s) in 1.00s" >&2'
#6 0.043    Compiling parser-guest v0.1.0 (/source/parser/guest)
#6 1.053    Compiling parser-host v0.1.0 (/source/parser/host)
#6 1.053     Finished `release` profile [optimized] target(s) in 1.00s
#6 DONE 1.1s

#7 exporting to oci image format
#7 exporting layers 0.0s done
#7 sending tarball 0.1s done
#7 DONE 0.1s

#9 importing to docker
#9 DONE 0.0s
"""


class Completed:
    def __init__(self, document, returncode=0):
        self.stdout = document if isinstance(document, bytes) else json.dumps(document).encode()
        self.returncode = returncode


def answering(document, returncode=0, seen=None):
    def run(command, **options):
        if seen is not None:
            seen.append((command, options))
        return Completed(document, returncode)
    return run


class VerdictTests(unittest.TestCase):
    def test_a_verified_record_admits_and_the_call_is_the_live_api_form(self):
        seen = []
        result = parser_record.verdict(Path('/bundle/parser-manifest-service.json'), run=answering(ADMITTED, seen=seen))
        self.assertEqual(result, {'admitted': True, 'reasons': [], 'wasm_sha256': GUEST, 'host_sha256': HOST, 'run_url': RUN_URL})
        (command, options), = seen
        self.assertEqual(command[1:], ['-I', str(ROOT / 'scripts/check-parser-record.py'), '--manifest', '/bundle/parser-manifest-service.json'])
        self.assertNotIn('--github-api-fixture', command)
        self.assertTrue(options['capture_output'] and options['timeout'] == parser_record.TIMEOUT_SECONDS)

    def test_the_gate_has_no_way_to_answer_from_recorded_api_files(self):
        self.assertNotIn('--github-api-fixture', inspect.getsource(parser_record.verdict))
        self.assertNotIn('--github-api-fixture', inspect.getsource(parser_record.gate))
        self.assertEqual(set(inspect.signature(parser_record.gate).parameters), {'manifest', 'records', 'run', 'enforced'})

    def test_an_answer_not_verified_through_the_github_api_never_admits(self):
        for change in ({'origin_verification': 'recorded-fixture'}, {'origin_verification': None}, {'run_url': None},
                       {'run_url': 'https://github.com/someone-else/fork/actions/runs/42/attempts/1'}, {'admitted': 'true'},
                       {'reasons': ['no_record']}, {'reasons': 'none'}):
            with self.subTest(change=change):
                result = parser_record.verdict(Path('m.json'), run=answering(dict(ADMITTED, **change)))
                self.assertFalse(result['admitted'])
                self.assertTrue(result['reasons'])
        self.assertEqual(parser_record.verdict(Path('m.json'), run=answering(dict(ADMITTED, origin_verification='recorded-fixture')))['reasons'],
                         ['origin_not_github_api'])

    def test_a_failed_or_unreadable_check_never_admits(self):
        self.assertEqual(parser_record.verdict(Path('m.json'), run=answering(ADMITTED, returncode=1))['reasons'], ['check_not_admitted'])
        self.assertEqual(parser_record.verdict(Path('m.json'), run=answering(b'Traceback (most recent call last):', 1))['reasons'], ['check_output_unreadable'])
        self.assertEqual(parser_record.verdict(Path('m.json'), run=answering(b'[]'))['reasons'], ['check_output_unreadable'])

        def timed_out(command, **options):
            raise subprocess.TimeoutExpired(command, options['timeout'])

        def missing(command, **options):
            raise FileNotFoundError(command[0])
        for run in (timed_out, missing):
            result = parser_record.verdict(Path('m.json'), run=run)
            self.assertEqual((result['admitted'], result['reasons']), (False, ['check_unavailable']))

    def test_only_public_safe_fields_leave_the_check(self):
        noisy = dict(ADMITTED, admitted=False, wasm_sha256='arn:aws:private', host_sha256=7, reasons=['no_record', 'arn:aws:iam::1:role/x', 3],
                     record='/home/runner/secret', private='x')
        result = parser_record.verdict(Path('m.json'), run=answering(noisy, 1))
        self.assertEqual(result, {'admitted': False, 'reasons': ['check_reason_unreadable', 'no_record'], 'wasm_sha256': None,
                                  'host_sha256': None, 'run_url': RUN_URL})


class RealCheckTests(unittest.TestCase):
    """The shipped script, offline: a release manifest that no committed record names."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.directory = Path(self.tmp.name)
        self.records = self.directory / 'records'
        self.records.mkdir()
        self.manifest = self.directory / 'parser-manifest-service.json'
        self.manifest.write_text(json.dumps({'schema': 'genui-parser-manifest/1',
            'guest': {'path': '/app/parser/parser_guest.wasm', 'sha256': GUEST, 'bytes': 1},
            'host': {'path': '/app/parser/parser-host', 'sha256': HOST, 'bytes': 1},
            'source': {'sources_sha256': 'c' * 64, 'cargo_lock_sha256': 'd' * 64}}))

    def test_an_image_whose_manifest_has_no_record_is_refused_when_enforced(self):
        with self.assertRaises(Refused) as refusal:
            parser_record.gate(self.manifest, records=self.records, enforced=True)
        self.assertEqual(str(refusal.exception), 'parser record refused: no_record')

    def test_the_same_image_is_reported_and_continues_while_the_switch_is_off(self):
        with patch('sys.stderr') as stderr:
            result = parser_record.gate(self.manifest, records=self.records, enforced=False)
        self.assertEqual(result, {'admitted': False, 'reasons': ['no_record'], 'wasm_sha256': GUEST, 'host_sha256': HOST,
                                  'run_url': None, 'enforced': False})
        self.assertIn('PARSER_RECORD_NOT_ENFORCED', ''.join(call.args[0] for call in stderr.write.call_args_list))

    def test_an_unreadable_manifest_is_refused_when_enforced(self):
        self.manifest.write_text('{"guest": {}}')
        with self.assertRaises(Refused) as refusal:
            parser_record.gate(self.manifest, records=self.records, enforced=True)
        self.assertEqual(str(refusal.exception), 'parser record refused: manifest_unreadable')

    def test_the_switch_is_off_until_a_first_record_is_admitted(self):
        # Arming is a reviewed change with a record-refresh duty (the module docstring); it also
        # needs every Runner in these suites to be given an admitting check.
        self.assertIs(parser_record.ENFORCED, False)
        self.assertEqual(parser_record.gate(self.manifest, records=self.records, run=answering(ADMITTED))['enforced'], False)
        with patch.object(parser_record, 'ENFORCED', True):
            self.assertEqual(parser_record.gate(self.manifest, records=self.records, run=answering(ADMITTED)),
                             {'admitted': True, 'reasons': [], 'wasm_sha256': GUEST, 'host_sha256': HOST, 'run_url': RUN_URL, 'enforced': True})
            with self.assertRaises(Refused):
                parser_record.gate(self.manifest, records=self.records)


class PreflightTests(unittest.TestCase):
    """`prepare` is the activation preflight: the check runs there, on the exact service image's manifest."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.directory = Path(self.tmp.name)
        self.manifest = bundle(self.directory)
        self.initial = fixture(self.manifest)
        self.s3 = MemoryS3(self.initial)
        self.store = Store(self.s3, 'bucket', 'beta')
        self.aws = FakeAWS(self.initial, self.s3, self.manifest)
        self.request = dict(candidate_sha=self.manifest['candidate_sha'],
            qualified_artifact_manifest_sha256=hashlib.sha256((self.directory / 'manifest.json').read_bytes()).hexdigest(),
            authorization=dict(actor='fixture', run_id='42', run_attempt='1', repository=guards.REPOSITORY, workflow_ref=guards.WORKFLOW))
        current = patch('ops.promotion.candidate.check_current')
        current.start()
        self.addCleanup(current.stop)

    def runner(self, check=None):
        return Runner(self.aws, self.store, clock=lambda: NOW, probes=lambda: {'synthetic': True}, parser_record=check)

    def test_a_refused_record_stops_prepare_before_the_lease_and_any_change(self):
        seen = []

        def refusing(manifest):
            seen.append(manifest)
            return parser_record.gate(manifest, records=self.directory / 'no-records', enforced=True)
        with self.assertRaises(Refused) as refusal:
            self.runner(refusing).prepare(self.request, self.directory)
        self.assertTrue(str(refusal.exception).startswith('parser record refused: '))
        self.assertEqual(seen, [self.directory / 'parser-manifest-service.json'])
        self.assertIsNone(self.store.load()['active'])
        self.assertEqual([o for _, o, _ in self.aws.calls if o in ('create_change_set', 'put_object', 'update_service', 'put_image')], [])

    def test_the_verdict_is_part_of_the_prepared_packet(self):
        verdict = {'admitted': True, 'reasons': [], 'wasm_sha256': GUEST, 'host_sha256': HOST, 'run_url': RUN_URL, 'enforced': True}
        result = self.runner(lambda manifest: verdict).prepare(self.request, self.directory)
        active = self.store.load()['active']
        self.assertEqual(active['packet']['parser_record'], verdict)
        self.assertEqual(active['packet_sha256'], result['packet_sha256'])

    def test_the_default_check_is_the_shipped_gate_and_reports_while_unenforced(self):
        with patch('sys.stderr'):
            self.runner().prepare(self.request, self.directory)
        record = self.store.load()['active']['packet']['parser_record']
        self.assertEqual((record['enforced'], record['admitted']), (False, False))
        self.assertTrue(record['reasons'])

    def test_the_default_check_refuses_once_the_switch_is_on(self):
        with patch.object(parser_record, 'ENFORCED', True), self.assertRaises(Refused):
            self.runner().prepare(self.request, self.directory)
        self.assertIsNone(self.store.load()['active'])


class ColdBuildTests(unittest.TestCase):
    """m1: a release image's parser is compiled in the release build, never taken from a cache."""

    def test_only_a_log_that_compiles_both_parser_crates_is_cold(self):
        self.assertTrue(parser_record.compiled_cold(COLD))
        for name, log in (('cached layer', CACHED), ('stale target directory', STALE_TARGET), ('empty', ''),
                          ('guest only', COLD.replace('parser-host', 'other-host')),
                          ('host only', COLD.replace('parser-guest', 'other-guest')),
                          ('outside the image paths', COLD.replace('(/source/parser/host)', '(/home/runner/work/parser/host)')),
                          ('mentioned, not compiled', COLD.replace('Compiling', 'Fresh'))):
            with self.subTest(name=name):
                self.assertFalse(parser_record.compiled_cold(log))

    def test_a_docker_container_builder_log_is_read_the_same_way(self):
        self.assertTrue(parser_record.compiled_cold(CONTAINER_DRIVER))
        # The step's own command line quotes both crates; only cargo's output lines count.
        echoed = CONTAINER_DRIVER.splitlines()[0] + '\n#6 DONE 1.1s\n'
        self.assertIn('Compiling parser-guest', echoed)
        self.assertFalse(parser_record.compiled_cold(echoed))
        for name in ('guest', 'host'):
            with self.subTest(missing=name):
                kept = '\n'.join(line for line in CONTAINER_DRIVER.splitlines()
                                 if not re.fullmatch(r'#6 [\d.]+\s+Compiling parser-%s .*' % name, line))
                self.assertFalse(parser_record.compiled_cold(kept))

    def test_the_release_build_refuses_a_service_log_without_both_compiling_lines(self):
        with tempfile.TemporaryDirectory() as directory:
            logs = Path(directory)
            for name, log in (('cached layer', CACHED), ('stale target directory', STALE_TARGET), ('empty', '')):
                with self.subTest(name=name):
                    (logs / 'build-service.log').write_text(log)
                    with self.assertRaisesRegex(ValueError, "the service image's parser was not compiled in this build"):
                        build.require_cold(logs)
            for name, log in (('plain docker build', COLD), ('docker-container builder', CONTAINER_DRIVER)):
                with self.subTest(name=name):
                    (logs / 'build-service.log').write_text(log)
                    build.require_cold(logs)
            # Only the service image's log proves the build; a cold operator log beside a cached service log does not.
            (logs / 'build-service.log').write_text(CACHED)
            (logs / 'build-operator.log').write_text(COLD)
            with self.assertRaises(ValueError):
                build.require_cold(logs)

    def test_the_release_build_requires_the_cold_log_before_qualifying_images(self):
        source = inspect.getsource(build.build)
        self.assertIn('require_cold(logs)', source)
        self.assertLess(source.index('require_cold(logs)'), source.index('qualify_image.py'))

    def test_the_release_build_imports_no_cache(self):
        self.assertNotRegex(inspect.getsource(build), r'cache-from|cache-to|--cache')
        workflow = (ROOT / '.github/workflows/beta-promote.yml').read_text()
        start = workflow.index('\n  qualify:\n')
        job = workflow[start:start + 1 + re.search(r'\n  [a-z-]+:\n', workflow[start + 1:]).start()]
        self.assertIn('\n    runs-on: ubuntu-24.04-arm\n', job)
        self.assertIn('driver: docker-container', job)
        self.assertNotRegex(job, r'actions/cache|cache-from|cache-to|self-hosted')

    def test_the_record_is_composed_for_the_platform_the_release_builds(self):
        self.assertIn('"--platform", "linux/arm64"', inspect.getsource(build.build))
        release = (ROOT / '.github/workflows/parser-release.yml').read_text()
        self.assertEqual(set(re.findall(r'--platform (linux/\w+)', release)), {'linux/arm64'})


if __name__ == '__main__':
    unittest.main()
