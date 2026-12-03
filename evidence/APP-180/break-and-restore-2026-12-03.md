# Break-and-restore evidence: the drafter of an app is never its reviewer (APP-180; 2026-12-03)

Branch `feat/app-180-drafter-reviewer`, worktree `forma-ops3`, base `14a5cd03` (`main` with
integrations #188 and #195). The rule is the
[ADR-007 amendment of 2026-12-03](../../docs/architecture/ADR-007-PHASE-1-WRITE-AUTHORITY.md):
`require_separation` in `app/runtime/admission_operator.py`, called by `grant_permission`.

Each break edits the rule in place, runs the two tests that guard it, records the failing
assertions and restores the file. The file's SHA-256 is compared before the break and after the
restore. Logs are local only (`break.log` and `break-b.log` in the session scratchpad); the lines
quoted here are copied from them.

The two tests, in `app/runtime/test_admission_operator.py`:

- `PureTests.test_grant_keeps_the_drafter_and_the_reviewer_of_an_app_apart`: six cases against a
  recording connection. Three refuse (`separation_refused` both ways, `drafter_refused`) with no
  insert, no commit and no event; three grant.
- `DatabaseTests.test_grant_permission_separates_the_drafter_from_the_reviewer_of_an_app`: the
  real command over verify-full TLS against a disposable PostgreSQL 16 at the latest schema. Five
  members, two apps. Every refusal leaves `pg_dump --data-only` byte-identical. The test ends on
  the invariant itself (no holder of an app's `review_publish` holds its `edit_definition` or has a
  `definition.drafted` event for it) and on `verify`.

Command for both, each time:

```
app/runtime/.venv/bin/python -m unittest discover -s app/runtime -p 'test_admission_operator.py' \
  -k test_grant_keeps_the_drafter -k test_grant_permission_separates
```

With the rule in place: `Ran 2 tests`, `OK`.

## (a) The whole rule removed

Break: in `grant_permission`, the line
`require_separation(c, org, principal, args.app, args.permission)` becomes
`pass  # BREAK APP-180: …`.

`Ran 2 tests`, `FAILED (failures=4)`:

- The database test fails at its first refusal, `refused(editor, "review_publish", "separation_refused")`:
  `AssertionError: 0 != 1`. The command exits 0: a member who holds `edit_definition` on the app
  is granted its `review_publish`.
- The pure test fails in three subtests, each `AssertionError: Refused not raised`:
  `held=('edit_definition',), drafted=False, permission='review_publish'`;
  `held=('review_publish',), drafted=False, permission='edit_definition'`;
  `held=('discover', 'run'), drafted=True, permission='review_publish'`.

Restored: `grep -c "BREAK APP-180"` is 0 and the file's SHA-256 is `749e6537…78e8` before the
break and after the restore.

## (b) Only the drafter half removed

Break: in `require_separation`, `if permission == "review_publish":` becomes
`if False:  # BREAK APP-180 (b)`, so the workspace chain is never read. The pair check stays.

`Ran 2 tests`, `FAILED (failures=2)`:

- The database test passes its three `separation_refused` refusals and fails at
  `refused(former, "review_publish", "drafter_refused")`: `AssertionError: 0 != 1`. A member who
  drafted a revision of the app, and whose `edit_definition` was then revoked, is granted its
  `review_publish`.
- The pure test fails in one subtest, `AssertionError: Refused not raised`:
  `held=('discover', 'run'), drafted=True, permission='review_publish'`.

Restored: `grep -c "BREAK APP-180"` is 0 and the SHA-256 is again `749e6537…78e8`.

## Other runs on this branch

All on the restored tree (`admission_operator.py` SHA-256 `749e6537…78e8`), each run once:

- `just check py-runtime`: `Ran 250 tests in 312.879s`, `OK`.
- `just check py-ops`: `Ran 40 tests in 43.314s`, `OK`.
- `just campaign definition`: `test result: ok. 1 passed`; the report says `passed: true` with 20
  checks, among them "independent_review (review m4): under an independent_review policy the owner
  is refused even with review_publish, a member without review_publish is refused, nothing is
  written; a non-owner reviewer publishes the owner's revision as approver with the owner as
  author" and the APP-085 check.
- `just campaign composer`: `test result: ok. 1 passed`; `passed: true` with 26 checks.
- `cargo fmt --check -p forma-app-platform`: clean.

The definition campaign needed two setup changes, and the first run showed the second:

- It granted the owner `review_publish` through the operator, to prove the publication refuses an
  owner who holds the row. The operator now refuses that grant (the owner holds `edit_definition`
  and drafted the revision), so the campaign writes the owner's row as fixture SQL. The assertion
  that the owner is refused is unchanged.
- The operator chain therefore holds one `permission.granted` fewer. The campaign's exact counts
  follow: 14 operator events, not 15, and six leading `permission.granted`, not seven. The first
  run on this branch failed on the 15 (`left: Some(14)`, `right: Some(15)`), after the
  independent_review and APP-085 checks had passed.

## What this does not show

- No run against the beta. Whether a beta member already holds both rows on one app was not read.
- Of the campaigns, only `definition` and `composer` were run. The others were read, not run:
  `grep` over `app/src` finds an operator grant of `review_publish` only in the definition
  campaign, and of `edit_definition` only there and once in the pitch campaign, to a member who
  holds no `review_publish`. CI runs them all.
- clippy and the Rust library tests were not run locally; the Rust change is test setup in one
  campaign, which compiled and ran.
- The publication itself has no drafter check. The separation rests on `grant-permission` being
  the only writer of a member's `review_publish` row (the ADR amendment, "Why this closes it").
