#!/usr/bin/env python3
"""Tests for the board's acceptance-record rules (stdlib only).

Run: python3 -m unittest discover -s Tickets/_tools -p 'test_*.py' -v
"""
import importlib.util
import re
import tempfile
import unittest
from pathlib import Path

TOOLS = Path(__file__).resolve().parent
BOARD = TOOLS.parent
spec = importlib.util.spec_from_file_location('board', TOOLS / 'board.py')
board = importlib.util.module_from_spec(spec)
spec.loader.exec_module(board)

QA = BOARD / '0-backlog' / 'APP-235.md'
QA_LINE = re.compile(r'^- \[[ x]\] \[(APP-\d{3})\]\(([^)]+)\): (.+)$', re.M)
MOVED = '- Moved 2026-12-02 to [APP-235](../0-backlog/APP-235.md) (the box is there now): '


def minimal_ticket(checks):
    rows = '\n'.join(f'| {name} | {"Backlog" if name == "Status" else "1" if name == "Order" else "PH01" if name == "Phase" else "None"} |'
                     for name in board.FIELDS)
    sections = ''.join(f'## {s}\n\nText.\n\n' for s in ['Why', 'What changes', 'Verification', 'Migration and rollback', 'Log'])
    return f'# APP-001: Example\n\n| Field | Value |\n| --- | --- |\n{rows}\n\n## Acceptance tests\n\n{checks}\n\n{sections}'


def qa_clause(text):
    """A clause on the QA list, without the bracketed pointer that may follow it."""
    return re.sub(r' \([^()]*\)\.$', '.', text)


class SupersededMarker(unittest.TestCase):
    def read(self, checks):
        with tempfile.TemporaryDirectory() as tmp:
            (Path(tmp) / '0-backlog').mkdir()
            (Path(tmp) / '0-backlog' / 'APP-001.md').write_text(minimal_ticket(checks))
            saved, board.BOARD = board.BOARD, Path(tmp)
            try:
                return board.read_board()
            finally:
                board.BOARD = saved

    def test_a_superseded_clause_counts_toward_the_three_check_rule(self):
        self.assertEqual(len(self.read('- [x] a\n- [ ] b\n- [~] c — *Superseded 2026-12-02: why.*')), 1)

    def test_two_checks_are_still_refused(self):
        with self.assertRaisesRegex(ValueError, 'at least three acceptance checks'):
            self.read('- [x] a\n- [ ] b')

    def test_the_2026_12_02_superseded_clauses_are_not_ticked(self):
        for name in ['4-done/APP-096.md', '4-done/APP-140.md', '0-backlog/APP-105.md']:
            for line in (BOARD / name).read_text().splitlines():
                if 'Superseded 2026-12-02' in line or 'Carried 2026-12-02' in line:
                    self.assertFalse(line.startswith('- [x] '), f'{name}: {line[:80]}')


class MovedClauses(unittest.TestCase):
    def test_every_qa_clause_is_moved_verbatim_from_its_source(self):
        lines = QA_LINE.findall(QA.read_text())
        self.assertGreaterEqual(len(lines), 8)
        for ticket, link, text in lines:
            source = (QA.parent / link).resolve()
            self.assertTrue(source.is_file(), ticket)
            self.assertIn(MOVED + qa_clause(text), source.read_text(), ticket)

    def test_a_split_clause_quotes_its_full_original_in_the_log(self):
        for ticket, link, text in QA_LINE.findall(QA.read_text()):
            source = (QA.parent / link).resolve().read_text()
            original = re.search(r'The full original clause, for the record: "(.+)"$', source, re.M)
            if ticket in ('APP-187', 'APP-209', 'APP-211', 'APP-213'):
                self.assertIsNotNone(original, ticket)
                self.assertIn(qa_clause(text).rstrip('.'), original[1], ticket)

    def test_app_187_does_not_tick_a_test_notification_that_was_never_recorded(self):
        app187 = (BOARD / '4-done' / 'APP-187.md').read_text()
        ticked = [l for l in app187.splitlines() if l.startswith('- [x] ')]
        self.assertTrue(ticked)
        self.assertFalse(any('test notification' in l for l in ticked))
        self.assertIn('APP-187', [t for t, _, _ in QA_LINE.findall(QA.read_text())])


if __name__ == '__main__':
    unittest.main()
