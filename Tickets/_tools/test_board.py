#!/usr/bin/env python3
"""Tests for the board's acceptance-record rules (stdlib only).

Run: python3 -m unittest discover -s Tickets/_tools -p 'test_*.py' -v
"""
import datetime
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


def ticket(name):
    """A ticket's file, wherever its status folder is today."""
    hits = [p for folder in board.STATES for p in (BOARD / folder).glob(f'{name}.md')]
    assert len(hits) == 1, f'{name}: found in {len(hits)} status folders'
    return hits[0]


QA_LINE = re.compile(r'^- \[[ x]\] \[(APP-\d{3})\]\(([^)]+)\): (.+)$', re.M)
# The lists that hold clauses moved out of other tickets, and the tickets whose moved clause
# was one half of a split clause (each quotes its full original in its Log).
MOVED_LISTS = ['APP-235', 'APP-241']
SPLIT = ('APP-187', 'APP-188', 'APP-205', 'APP-209', 'APP-211', 'APP-213', 'APP-099')
# The tickets whose superseded, carried or dropped clauses were re-marked '- [~]'.
REMARKED = ['APP-096', 'APP-140', 'APP-105', 'APP-097', 'APP-124', 'APP-193']


# The day a clause moved: any well-formed ISO date (YYYY-MM-DD), not one pass's date. The
# pattern admits a day such as 2026-02-31; MovedClauses parses every date on the board as a real day.
ISO_DATE = r'\d{4}-(?:0[1-9]|1[0-2])-(?:0[1-9]|[12]\d|3[01])'


def moved(target, clause):
    """The line a source ticket keeps where a clause left for `target`, in any status folder:
    "- Moved <date> to [target](…) (the box is there now): clause", or the clause itself marked
    "- [~] clause — *Carried <date> to [target](…", with <date> any ISO date.
    """
    link = r'\[' + target + r'\]\((?:\.\./\d-[a-z-]+/)?' + target + r'\.md\)'
    return re.compile(r'^(?:- Moved ' + ISO_DATE + ' to ' + link + r' \(the box is there now\): ' + re.escape(clause) + '$'
                      + r'|- \[~\] ' + re.escape(clause) + r' — \*Carried ' + ISO_DATE + ' to ' + link + ')', re.M)


def minimal_ticket(checks):
    rows = '\n'.join(f'| {name} | {"Backlog" if name == "Status" else "1" if name == "Order" else "PH01" if name == "Phase" else "None"} |'
                     for name in board.FIELDS)
    sections = ''.join(f'## {s}\n\nText.\n\n' for s in ['Why', 'What changes', 'Verification', 'Migration and rollback', 'Log'])
    return f'# APP-001: Example\n\n| Field | Value |\n| --- | --- |\n{rows}\n\n## Acceptance tests\n\n{checks}\n\n{sections}'


def qa_clause(text):
    """A clause on the QA list, without the bracketed pointer that may follow it."""
    text = re.sub(r' \([^()]*\.\)$', '', text)      # "clause (a pointer sentence.)"
    return re.sub(r' \([^()]*\)\.$', '.', text)     # "clause (pointer)."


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

    def test_a_superseded_clause_without_a_dated_note_is_refused(self):
        for bare in ['- [~] c', '- [~] c — *no longer needed.*', '- [~] c — *Superseded: why.*',
                     '- [~] c — *2026-12-02: gone.*']:
            with self.assertRaisesRegex(ValueError, 'needs a dated Superseded, Carried or Dropped note'):
                self.read('- [x] a\n- [ ] b\n' + bare)
        for noted in ['- [~] c — *Carried 2026-12-02 to APP-002.*', '- [~] c — *Dropped 2026-11-12: not built.*',
                      '- [~] c — *Superseded here 2026-12-02: it stays on APP-002.*']:
            self.assertEqual(len(self.read('- [x] a\n- [ ] b\n' + noted)), 1)

    def test_a_superseded_carried_or_dropped_clause_is_never_a_tick(self):
        for name in REMARKED:
            for line in ticket(name).read_text().splitlines():
                # A dated Superseded, Carried or Dropped note, or the older "date: dropped" and
                # "Closed: dropped" forms, on a ticked box.
                note = line.partition(' — ')[2]
                marked = board.SUPERSEDED_NOTE.search(note) or re.search(
                    r'(\d{4}-\d{2}-\d{2}|Closed): (dropped|superseded|carried)\b', note)
                if line.startswith('- [x] ') and marked:
                    self.fail(f'{name}: {line[:80]}')


class MovedClauses(unittest.TestCase):
    def lines(self, name):
        holder = ticket(name)
        return holder, QA_LINE.findall(holder.read_text())

    def test_every_moved_clause_is_verbatim_in_its_source(self):
        for name, least in (('APP-235', 10), ('APP-241', 2)):
            holder, lines = self.lines(name)
            self.assertGreaterEqual(len(lines), least, name)
            for source_id, link, text in lines:
                source = (holder.parent / link).resolve()
                self.assertEqual(source, ticket(source_id).resolve(), f'{name}: stale link to {source_id}')
                self.assertRegex(source.read_text(), moved(name, qa_clause(text)), source_id)

    def test_a_split_clause_quotes_its_full_original_in_the_log(self):
        seen = set()
        for name in MOVED_LISTS:
            holder, lines = self.lines(name)
            for source_id, link, text in lines:
                if source_id not in SPLIT:
                    continue
                seen.add(source_id)
                source = (holder.parent / link).resolve().read_text()
                original = re.search(r'The full original clause, for the record: "(.+)"$', source, re.M)
                self.assertIsNotNone(original, source_id)
                if source_id != 'APP-099':  # its moved half changes "each list" to "lists"; the Log says so
                    self.assertIn(qa_clause(text).rstrip('.'), original[1], source_id)
        self.assertEqual(seen, set(SPLIT))

    def test_every_clause_carried_from_app_105_is_verbatim_and_marked_there(self):
        holder, lines = self.lines('APP-243')
        self.assertEqual(len(lines), 2)
        source = ticket('APP-105').read_text()
        for source_id, _, text in lines:
            self.assertEqual(source_id, 'APP-105')
            self.assertRegex(source, re.compile(r'^- \[~\] ' + re.escape(text) + r' — \*Carried ' + ISO_DATE + r' to \[APP-243\]\(', re.M))

    def test_a_moved_line_may_carry_any_iso_date_but_not_a_changed_word_or_a_tick(self):
        clause = 'Victor sees the note on a student\'s page.'
        rule = moved('APP-235', clause)
        for date in ('2026-12-02', '2026-12-03', '2027-01-15'):
            self.assertRegex(f'- Moved {date} to [APP-235](../0-backlog/APP-235.md) (the box is there now): {clause}', rule)
            self.assertRegex(f'- [~] {clause} — *Carried {date} to [APP-235](APP-235.md) (the box is there now).*', rule)
        for line in [
            '- Moved 2026-12-03 to [APP-235](../0-backlog/APP-235.md) (the box is there now): Victor sees the note on a pupil\'s page.',
            '- Moved 2026-12-03 to [APP-235](../0-backlog/APP-235.md) (the box is there now): Victor sees the note on a student\'s page',
            f'- [x] {clause} — *Carried 2026-12-03 to [APP-235](APP-235.md) (the box is there now).*',
            f'- [ ] {clause} — *Carried 2026-12-03 to [APP-235](APP-235.md) (the box is there now).*',
            f'- Moved 2026-12-3 to [APP-235](../0-backlog/APP-235.md) (the box is there now): {clause}',
            f'- Moved 2026-13-03 to [APP-235](../0-backlog/APP-235.md) (the box is there now): {clause}',
            f'- Moved Dec 3 to [APP-235](../0-backlog/APP-235.md) (the box is there now): {clause}',
            f'- Moved 2026-12-03 to [APP-241](../0-backlog/APP-241.md) (the box is there now): {clause}',
        ]:
            self.assertNotRegex(line, rule, line)

    def test_every_moved_or_carried_date_on_the_board_is_a_real_day(self):
        dates = 0
        for folder in board.STATES:
            for path in sorted((BOARD / folder).glob('APP-*.md')):
                for match in re.finditer(r'^(?:- Moved (' + ISO_DATE + r') to |- \[~\] .* — \*Carried (' + ISO_DATE + r') to )',
                                         path.read_text(), re.M):
                    day = match[1] or match[2]
                    dates += 1
                    try:
                        datetime.date.fromisoformat(day)
                    except ValueError:
                        self.fail(f'{path.name}: {day} is not a real day')
        self.assertGreater(dates, 10)

    def test_app_187_does_not_tick_a_test_notification_that_was_never_recorded(self):
        ticked = [l for l in ticket('APP-187').read_text().splitlines() if l.startswith('- [x] ')]
        self.assertTrue(ticked)
        self.assertFalse(any('test notification' in l for l in ticked))
        self.assertIn('APP-187', [t for t, _, _ in self.lines('APP-235')[1]])


# The commits that changed the code the box campaign tests after its last recorded pass before
# 2026-12-02 (2026-11-14, at f9e64421): boxes/inspect.rs, ask.rs, brief.rs, intent.rs, routes.rs
# and one line of the campaign itself.
BOX_CODE_CHANGES = ('2a48d53b', '3db613ce', '2fcca114', '18961326')
BOX_RUN_RECORD = 'evidence/APP-124/box-campaign-2026-12-02.md'


class RunEvidence(unittest.TestCase):
    """A tick says the check passed on a tree that holds the code it tests (PR #176 review, MAJOR)."""

    def test_no_ticked_box_says_its_check_was_not_run_today(self):
        for folder in board.STATES:
            for path in sorted((BOARD / folder).glob('APP-*.md')):
                for line in path.read_text().splitlines():
                    if line.startswith('- [x] ') and re.search(r'\bnot run today\b', line):
                        self.fail(f'{path.name}: a ticked box rests on a check that was not run: {line[:90]}')

    def test_app_124_campaign_boxes_rest_on_a_run_after_the_code_last_changed(self):
        path = ticket('APP-124')
        boxes = [l for l in path.read_text().splitlines()
                 if re.match(r'- \[[ x]\] (Ask on a folder reads|Make a card creates)', l)]
        self.assertEqual(len(boxes), 2)
        ticked = [l for l in boxes if l.startswith('- [x] ')]
        if not ticked:
            # Without a run on the current tree both boxes are open and the ticket is not Done.
            self.assertNotEqual(path.parent.name, '4-done')
            return
        self.assertEqual(len(ticked), 2)
        for line in ticked:
            self.assertIn(f'(../../{BOX_RUN_RECORD})', line)
        record = (BOARD.parent / BOX_RUN_RECORD).read_text()
        for commit in BOX_CODE_CHANGES:
            self.assertIn(commit, record)
        # The record quotes the run itself: the campaign's own test result line, and both checks by name.
        self.assertRegex(record, r'(?m)^test result: ok\. 1 passed; 0 failed')
        for check in ('Ask on a folder (APP-124)', 'Make a card (APP-124)'):
            self.assertIn(check, record)


# A Done ticket whose box asks for an independent review links the review's text, committed in the
# ticket's evidence folder, with the verdicts that box rests on (PR #190 review, MAJOR).
REVIEW_FILES = {
    'APP-201': ('evidence/APP-201/tier-a-review-2026-12-02.md', ('**NO_GO**', '**GO_WITH_NITS**', '- **PR:** #168')),
    'APP-203': ('evidence/APP-203/tier-a-review-2026-12-02.md', ('**NO_GO.**',)),
    'APP-203 recheck': ('evidence/APP-203/recheck-pr-175-2026-12-02.md', ('**GO_WITH_NITS**', '- **PR:** #175')),
}


class ReviewEvidence(unittest.TestCase):
    def test_no_ticked_box_says_its_review_text_is_not_committed(self):
        for folder in board.STATES:
            for path in sorted((BOARD / folder).glob('APP-*.md')):
                for line in path.read_text().splitlines():
                    if line.startswith('- [x] ') and re.search(r'review\b.*\bnot (?:committed|in `?evidence)', line):
                        self.fail(f'{path.name}: a ticked box rests on a review that is not committed: {line[:90]}')

    def test_each_closed_review_box_links_its_committed_review_file(self):
        for key, (record, verdicts) in REVIEW_FILES.items():
            path = ticket(key.split()[0])
            if path.parent.name != '4-done':
                continue
            boxes = [l for l in path.read_text().splitlines()
                     if l.startswith('- [x] An independent Tier A review')]
            self.assertEqual(len(boxes), 1, key)
            self.assertIn(f'(../../{record})', boxes[0], key)
            text = (BOARD.parent / record).read_text()
            for verdict in verdicts:
                self.assertIn(verdict, text, f'{key}: {record}')


if __name__ == '__main__':
    unittest.main()
