"""Pins the APP-071 operations runbooks (docs/operations/OWNERSHIP-AND-ESCALATION.md, INCIDENT-RUNBOOK.md,
KEYS-MIGRATIONS-ASSETS.md, LIMITS-AND-BUDGET.md) to what they cite: every `file:line` citation names an existing file
and lines it has, and those lines still hold the citation's anchor phrase in operations_runbook_anchors.json (so a line
inserted above a cited passage fails here instead of leaving the citation pointing at other text), every alarm the monitoring templates create has exactly one row in the incident runbook (and no row
names an alarm that does not exist), every `ops.promotion` command they name is one the module's parser accepts, and
the docs index lists each page. Reads repository files only.

When a citation fails its anchor, find where the anchored text moved, correct the line numbers in the page and the key
in the anchors file, and keep the phrase. A new citation gets its phrase from
`python3 -m ops.promotion.test_operations_runbooks --add-missing-anchors`, which writes only citations without one;
read each added phrase against the page's claim before committing."""
import ast
import json
from pathlib import Path
import re
import sys
import unittest

ROOT = Path(__file__).resolve().parents[2]
OPERATIONS = ROOT / 'docs' / 'operations'
PAGES = ['OWNERSHIP-AND-ESCALATION.md', 'INCIDENT-RUNBOOK.md', 'KEYS-MIGRATIONS-ASSETS.md', 'LIMITS-AND-BUDGET.md']
INCIDENT = OPERATIONS / 'INCIDENT-RUNBOOK.md'
ANCHORS = Path(__file__).resolve().with_name('operations_runbook_anchors.json')
# The APP-076 trial record of deny-all run live on beta (2026-10-30).
DENY_ALL_RECORD = 'evidence/APP-076/trial/README.md:12'
DENY_ALL_MATRIX = ROOT / 'evidence' / 'APP-076' / 'trial' / 'matrix-rollback.json'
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


def citations():
    """Yields (where, path, start, end) for every `file:line` citation on the pages, bare `:n` resolved."""
    for page in PAGES:
        for number, line in enumerate(text(page).splitlines(), 1):
            last = None
            for match in CITATION.finditer(line):
                path = match.group(1) or last
                yield f'{page}:{number}: {match.group(0)}', path, int(match.group(2)), int(match.group(3) or match.group(2))
                last = path


def key(path, start, end):
    return f'{path}:{start}' if start == end else f'{path}:{start}-{end}'


def normalized(lines):
    return ' '.join(' '.join(lines).split())


def cited_lines(path, start, end):
    return (ROOT / path).read_text().splitlines()[start - 1:end]


def first_phrase(lines):
    """The first line of the range with some words in it, whitespace collapsed, at most 60 characters."""
    for line in lines:
        if len(re.findall(r'[A-Za-z0-9]', line)) >= 12:
            return normalized([line])[:60].strip()
    return normalized(lines)[:60].strip()


def load_anchors():
    return json.loads(ANCHORS.read_text())


def add_missing_anchors():
    anchors = load_anchors()
    added = 0
    for _, path, start, end in citations():
        name = key(path, start, end)
        if name not in anchors:
            anchors[name] = first_phrase(cited_lines(path, start, end))
            print(f'{name}: {anchors[name]}')
            added += 1
    ANCHORS.write_text(json.dumps(dict(sorted(anchors.items())), indent=2, ensure_ascii=False) + '\n')
    print(f'{added} added')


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
        for where, path, start, end in citations():
            self.assertIsNotNone(path, where + ' continues no path')
            target = ROOT / path
            self.assertTrue(target.is_file(), where + ' names no file')
            self.assertTrue(1 <= start <= end <= len(target.read_text().splitlines()), where + ' is past the end')
            checked += 1
        self.assertGreater(checked, 100)

    def test_every_citation_still_holds_its_anchor_phrase(self):
        anchors = load_anchors()
        used = set()
        for where, path, start, end in citations():
            name = key(path, start, end)
            used.add(name)
            self.assertIn(name, anchors, where + ' has no anchor phrase (see the module docstring)')
            phrase = anchors[name]
            self.assertGreaterEqual(len(phrase), 8, name + ' anchor is too short to pin anything')
            held = normalized(cited_lines(path, start, end))
            self.assertIn(phrase, held, f'{where} no longer holds "{phrase}"; the cited lines now read: {held[:200]}')
        self.assertEqual(sorted(set(anchors) - used), [], 'anchors for citations no page makes')
        self.assertGreater(len(used), 80)

    def test_deny_all_row_cites_the_live_trial_record(self):
        # Deny-all ran live on beta in the APP-076 trial; while that record exists the row must not claim none.
        row = next(line for line in INCIDENT.read_text().splitlines() if line.startswith('| Deny-all on beta |'))
        if DENY_ALL_MATRIX.is_file():
            self.assertNotIn('No record', row)
            self.assertNotIn('not run', row.replace('Not run on the current stack', ''))
            self.assertIn(f'`{DENY_ALL_RECORD}`', row)
            self.assertIn('`evidence/APP-076/trial/matrix-rollback.json`', row)
            self.assertIn('Not run on the current stack', row)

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
    if sys.argv[1:] == ['--add-missing-anchors']:
        add_missing_anchors()
    else:
        unittest.main()
