# Review fixes: checks (APP-026; 2026-12-02)

Branch `feat/app-026-home-recents` (PR #178), worktree `forma-srv`, on `main` `94369e2f`. Test and
board changes only: no app source, migration, contract or workflow change. Nothing was deployed.

## What changed

- `app/admin/test/command-inert.test.ts`: a new test drives the bar's command menu (`startSlash` on a
  small fake DOM). Enter on a typed `/claim`, `/expense`, `/app:expense` and `/pto` is taken by the
  menu, runs the text as typed and places `expenses` or `time-off`. A pick (mousedown) on the menu's
  `/expenses` row fills `/expenses ` and places `expenses`. The slash-form test also checks that the
  Library row (and a row rendered before a rename) resolves through `rowAddress` to the same app id.
  The `/app expenses` call with no assertion was removed. The canvas-keys test gained positive
  controls: on the canvas `l`, `v`, `h`, `f`, `u` are taken.
- `app/src/storage/query_qualification.rs`: the ungranted reviewer's `openable_works` is unwrapped
  (an error fails the campaign) and asserted empty, and its home is asserted empty.

## Checks (this worktree)

| Command | Result |
| --- | --- |
| `cd app/admin && npx tsx --test test/command-inert.test.ts` | 5/5 pass |
| same, with `slash.ts` changed so Enter runs `/teapot` instead of the typed text (reverted) | test 4 fails, 4/5 pass |
| `npm --prefix app/admin test` | 358/358 pass |
| `npm --prefix app/admin run typecheck` | clean |
| `just campaign query` | 1 passed, 107.98 s; prints the APP-026 check line |
| `python3 Tickets/_tools/board.py render && python3 Tickets/_tools/board.py check` | OK: 234 tickets |

## Limits

- The Library row click itself (`setAppView` from the row's own data) is not driven: the test shows
  the row reads the same address and app id that every slash form and Enter places.
- The look of the two lists on beta is Victor's check on APP-235.
