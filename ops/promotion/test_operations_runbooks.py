"""Pins the APP-071 operations runbooks (docs/operations/OWNERSHIP-AND-ESCALATION.md, INCIDENT-RUNBOOK.md,
KEYS-MIGRATIONS-ASSETS.md, LIMITS-AND-BUDGET.md) to what they cite: every `file:line` citation names an existing file
and lines it has, every alarm the monitoring templates create has exactly one row in the incident runbook (and no row
names an alarm that does not exist), every `ops.promotion` command they name is one the module's parser accepts, and
the docs index lists each page. Reads repository files only."""
import ast
import json
from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parents[2]
OPERATIONS = ROOT / 'docs' / 'operations'
PAGES = ['OWNERSHIP-AND-ESCALATION.md', 'INCIDENT-RUNBOOK.md', 'KEYS-MIGRATIONS-ASSETS.md', 'LIMITS-AND-BUDGET.md']
INCIDENT = OPERATIONS / 'INCIDENT-RUNBOOK.md'
MONITORING = ROOT / 'ops' / 'monitoring'
# The stack each alarm template is deployed as (docs/operations/TRIAL-RUNBOOK.md 6, 11.7, 11.8). A new template that
# creates an alarm must be added here, and its alarms to the incident runbook.
ALARM_STACKS = {'alarms.json': 'forma-beta-trial-alarms', 'observability.json': 'forma-beta-observability', 'waf.json': 'forma-beta-waf'}
# `path/to/file.ext:12`, `path:12-30`, or a bare `:40` that continues the last path named earlier on the same line.
CITATION = re.compile(r'`(?:([A-Za-z0-9_./-]+\.[A-Za-z0-9]+))?:(\d+)(?:-(\d+))?`')
ALARM_ROW = re.compile(r'^\| `(forma-beta-[a-z0-9-]+)` \|', re.MULTILINE)
COMMAND = re.compile(r'(?:-m ops\.promotion\.|`)(admission|maintenance|reconcile) ([a-z][a-z-]*[a-z])')


def text(page):
    return (OPERATIONS / page).read_text()


def parser_commands(module):
    source = (ROOT / 'ops' / 'promotion' / (module + '.py')).read_text()
    match = re.search(r'add_argument\(\s*[\'"]command[\'"]\s*,\s*choices=([\[(].*?[\])])', source, re.DOTALL)
    return set(ast.literal_eval(match.group(1)))


def template_alarms():
    names = {}
    for path in sorted(MONITORING.glob('*.json')):
        resources = json.loads(path.read_text()).get('Resources', {})
        for key, resource in resources.items():
            if resource['Type'] != 'AWS::CloudWatch::Alarm':
                continue
            names.setdefault(path.name, set())
            sub = resource['Properties']['AlarmName']['Fn::Sub']
            names[path.name].add(sub.replace('${AWS::StackName}', ALARM_STACKS.get(path.name, '<unmapped>')))
    return names


class OperationsRunbookTests(unittest.TestCase):
    def test_every_citation_names_an_existing_file_and_lines_it_has(self):
        checked = 0
        for page in PAGES:
            for number, line in enumerate(text(page).splitlines(), 1):
                last = None
                for match in CITATION.finditer(line):
                    path, start, end = match.group(1), int(match.group(2)), int(match.group(3) or match.group(2))
                    path = path or last
                    where = f'{page}:{number}: {match.group(0)}'
                    self.assertIsNotNone(path, where + ' continues no path')
                    target = ROOT / path
                    self.assertTrue(target.is_file(), where + ' names no file')
                    self.assertTrue(1 <= start <= end <= len(target.read_text().splitlines()), where + ' is past the end')
                    last = path
                    checked += 1
        self.assertGreater(checked, 100)

    def test_every_monitoring_alarm_has_exactly_one_incident_row(self):
        alarms = template_alarms()
        self.assertEqual(set(alarms), set(ALARM_STACKS), 'a template with alarms needs its stack and rows here')
        expected = set().union(*alarms.values())
        self.assertEqual(len(expected), 27)
        rows = ALARM_ROW.findall(INCIDENT.read_text())
        self.assertEqual(sorted(rows), sorted(set(rows)), 'an alarm has two rows')
        self.assertEqual(set(rows), expected)

    def test_every_named_promotion_command_exists(self):
        named = set()
        for page in PAGES:
            named |= set(COMMAND.findall(text(page)))
        self.assertIn(('admission', 'restart'), named)
        self.assertIn(('maintenance', 'restore-after-failed-migration'), named)
        for module, command in sorted(named):
            self.assertIn(command, parser_commands(module), f'{module} {command}')

    def test_the_docs_index_lists_each_page(self):
        index = (ROOT / 'docs' / 'README.md').read_text()
        for page in PAGES:
            self.assertIn(f'| [operations/{page}](operations/{page}) | Current |', index)


if __name__ == '__main__':
    unittest.main()
