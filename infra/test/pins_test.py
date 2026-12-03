"""APP-237: the deployment pins are read at run time, never guessed.

The account and database identifiers come from environment variables or one
private JSON file. Set, they behave exactly as the old constants did; unset,
malformed or set two different ways, they are refused with a message that
names where to set them.
"""
import importlib.util
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

SCRIPTS = Path(__file__).resolve().parents[1] / 'scripts'
FIXTURE = Path(__file__).resolve().parent / 'fixtures' / 'pins.json'
EXAMPLE = Path(__file__).resolve().parents[1] / 'pins.example.json'


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


common = load('pins_test_common', SCRIPTS / 'common.py')
PINNED = json.loads(FIXTURE.read_text())
ENV = {'aws_account': 'GENUI_AWS_ACCOUNT', 'rds_host': 'GENUI_RDS_HOST', 'rds_resource_id': 'GENUI_RDS_RESOURCE_ID'}


class Pins(unittest.TestCase):
    def setUp(self):
        self.scratch = tempfile.TemporaryDirectory()
        self.addCleanup(self.scratch.cleanup)
        self.root = Path(self.scratch.name)
        # No developer file leaks in: the default path points at an empty scratch folder.
        self.default, common.DEFAULT_PINS_FILE = common.DEFAULT_PINS_FILE, self.root / 'pins.local.json'
        self.addCleanup(setattr, common, 'DEFAULT_PINS_FILE', self.default)

    def file(self, document, name='pins.json'):
        path = self.root / name
        path.write_text(json.dumps(document) if not isinstance(document, str) else document)
        return path

    def test_set_by_environment_returns_the_exact_value(self):
        for name, variable in ENV.items():
            self.assertEqual(common.pin(name, {variable: PINNED[name]}), PINNED[name])

    def test_set_by_the_named_file_or_the_default_file(self):
        named = self.file(PINNED)
        for name in ENV:
            self.assertEqual(common.pin(name, {'GENUI_PINS_FILE': str(named)}), PINNED[name])
        common.DEFAULT_PINS_FILE.write_text(json.dumps(PINNED))
        for name in ENV:
            self.assertEqual(common.pin(name, {}), PINNED[name])

    def test_environment_and_file_that_agree_are_accepted(self):
        named = self.file(PINNED)
        for name, variable in ENV.items():
            self.assertEqual(common.pin(name, {'GENUI_PINS_FILE': str(named), variable: PINNED[name]}), PINNED[name])

    def test_unset_is_refused_with_where_to_set_it(self):
        for name, variable in ENV.items():
            for environ in ({}, {variable: ''}, {'GENUI_PINS_FILE': str(self.file({}))}):
                with self.assertRaises(common.PinError) as caught:
                    common.pin(name, environ)
                message = str(caught.exception)
                for needle in (name + ' is not set', variable, 'pins.local.json', 'pins.example.json'):
                    self.assertIn(needle, message)

    def test_environment_and_file_that_disagree_are_refused(self):
        other = {'aws_account': '123456789012', 'rds_host': 'other-db.abcdefghijkl.us-east-1.rds.amazonaws.com',
                 'rds_resource_id': 'db-' + 'A' * 26}
        named = self.file(PINNED)
        for name, variable in ENV.items():
            with self.assertRaisesRegex(common.PinError, 'disagree'):
                common.pin(name, {'GENUI_PINS_FILE': str(named), variable: other[name]})

    def test_malformed_values_and_files_are_refused(self):
        bad = {'aws_account': ['87757313273', '8775731327390', 'abcdefghijkl', ' 877573132739'],
               'rds_host': ['db.example.com', PINNED['rds_host'].replace('us-east-1', 'eu-west-1'), PINNED['rds_host'] + '.'],
               'rds_resource_id': ['db-short', PINNED['rds_resource_id'].lower(), 'xx-' + 'A' * 26]}
        for name, values in bad.items():
            for value in values:
                with self.assertRaisesRegex(common.PinError, 'not a valid'):
                    common.pin(name, {ENV[name]: value})
            with self.assertRaisesRegex(common.PinError, 'not a valid'):
                common.pin(name, {'GENUI_PINS_FILE': str(self.file({name: 877573132739}))})
        for document in ('not json', '[]', json.dumps(dict(PINNED, extra='x'))):
            with self.assertRaises(common.PinError):
                common.pin('aws_account', {'GENUI_PINS_FILE': str(self.file(document))})
        with self.assertRaisesRegex(common.PinError, 'does not exist'):
            common.pin('aws_account', {'GENUI_PINS_FILE': str(self.root / 'missing.json')})

    def test_the_example_file_has_every_pin_and_only_placeholders(self):
        example = json.loads(EXAMPLE.read_text())
        self.assertEqual(set(example), set(common.PINS))
        for name in common.PINS:  # an unedited copy is refused, never used
            with self.assertRaisesRegex(common.PinError, 'not a valid'):
                common.pin(name, {'GENUI_PINS_FILE': str(EXAMPLE)})

    def test_the_private_file_is_ignored_by_git(self):
        result = subprocess.run(['git', 'check-ignore', '-q', 'infra/pins.local.json'], cwd=SCRIPTS.parents[1])
        self.assertEqual(result.returncode, 0)
        result = subprocess.run(['git', 'check-ignore', '-q', 'infra/pins.example.json'], cwd=SCRIPTS.parents[1])
        self.assertEqual(result.returncode, 1)

    def test_no_identifier_is_written_in_the_pinned_scripts(self):
        for path in (SCRIPTS / 'common.py', SCRIPTS / 'shared_broker_activation.py',
                     SCRIPTS.parents[1] / 'app' / 'qualification' / 'local_harness.py'):
            source = path.read_text()
            for value in PINNED.values():
                self.assertNotIn(value, source, path.name)

    def test_loading_the_module_needs_no_pin_and_account_reads_on_use(self):
        # REGION/STACK work with nothing set; ACCOUNT is refused until a pin exists.
        code = ('import importlib.util, sys; s = importlib.util.spec_from_file_location("c", sys.argv[1]); '
                'm = importlib.util.module_from_spec(s); s.loader.exec_module(m); print(m.REGION, m.STACK); m.ACCOUNT')
        result = subprocess.run([sys.executable, '-I', '-c', code, str(SCRIPTS / 'common.py')], capture_output=True, text=True,
                                env={'PATH': '/usr/bin:/bin', 'GENUI_PINS_FILE': str(self.file({}))})
        self.assertEqual(result.stdout.split(), ['us-east-1', 'GenuiSyntheticFoundation'])
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('aws_account is not set', result.stderr)
        result = subprocess.run([sys.executable, '-I', '-c', code.replace('m.ACCOUNT', 'print(m.ACCOUNT)'), str(SCRIPTS / 'common.py')],
                                capture_output=True, text=True, env={'PATH': '/usr/bin:/bin', 'GENUI_PINS_FILE': str(FIXTURE)})
        self.assertEqual((result.returncode, result.stdout.split()[-1]), (0, PINNED['aws_account']))


class RefuseOnMismatchUnchanged(unittest.TestCase):
    """The pinned account still gates every live read exactly as the old constant did."""

    def test_preflight_and_broker_refuse_another_account(self):
        environ = {'GENUI_PINS_FILE': str(FIXTURE)}
        code = '''import importlib.util, json, sys
from pathlib import Path
def load(n, p):
    s = importlib.util.spec_from_file_location(n, p); m = importlib.util.module_from_spec(s); s.loader.exec_module(m); return m
scripts = Path(sys.argv[1])
preflight = load("p", scripts / "preflight.py")
broker = load("b", scripts / "shared_broker_activation.py")
out = {"account": preflight.ACCOUNT}
for caller in ("%s", "123456789012"):
    try:
        broker.lifecycle({}, "stopped", lambda *a: {"Account": caller})
        out[caller] = "accepted"
    except ValueError as error:
        out[caller] = str(error)
print(json.dumps(out))
''' % PINNED['aws_account']
        result = subprocess.run([sys.executable, '-I', '-c', code, str(SCRIPTS)], capture_output=True, text=True,
                                env=dict(environ, PATH='/usr/bin:/bin'))
        self.assertEqual(result.returncode, 0, result.stderr)
        out = json.loads(result.stdout)
        self.assertEqual(out['account'], PINNED['aws_account'])
        self.assertEqual(out['123456789012'], 'shared broker: AWS account differs')
        # The pinned account passes the account check and reaches the next guard (topology).
        self.assertEqual(out[PINNED['aws_account']], 'shared broker: clean topology absent')


if __name__ == '__main__':
    unittest.main()
