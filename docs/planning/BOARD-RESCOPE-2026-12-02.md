# Board re-scope, 2026-12-02

This record answers [POST-CLASS-FOLLOW-UPS](POST-CLASS-FOLLOW-UPS.md) row A8. The coordinator made these calls under Victor's 2026-11-28 instruction to make planning calls and record them. The Nov 2 pitch is over (Victor, 2026-11-04; [board README](../../Tickets/README.md)), and Victor does browser QA himself.

Every closure below rests on evidence that was checked again on 2026-12-02: merged pull requests, commits on `main`, release records and review files. Each ticket's Log names its evidence. No code, migration, contract or deployment changed.

## Why

The board refuses Done while any listed predecessor is not Done. Most trial-era work runs through APP-181 → APP-139. APP-139's owner journey was proven on the hosted beta, but its recipient journey and recording never finished, so finished, live work (release B, the operator back office, contract-only releases) could not close.

## What moved where

**Rule 1: the A8 re-scope.**

- [APP-139](../../Tickets/4-done/APP-139.md): items 1–3 are proven by the genuine hosted owner journey (2026-11-01). Items 4–8 (the hosted recipient journey, the click log and recording, the share-binding review, the live recipient view, in-product provider signup) moved verbatim to the new [APP-234](../../Tickets/0-backlog/APP-234.md). Done.
- [APP-140](../../Tickets/4-done/APP-140.md): items 3–8 stay proven by the hosted activation and release records. Items 1–2 (the local pitch profile, and a reset of the `4010` clean twin starting empty with demo mode off) moved verbatim to APP-234. Items 9–11 (panel accounts and the pitch recordings) are superseded because the pitch is over. Done.
- [APP-181](../../Tickets/4-done/APP-181.md): its own acceptance was complete (PR #115). Done.

**Rule 2: tickets that were done except for the chain.** These closed in dependency order, with boxes ticked from evidence: APP-182, APP-183, APP-184, APP-185, APP-186, APP-187 (one half-clause moved to APP-235, see Rule 3), APP-190, APP-191, APP-192, APP-193, APP-195, APP-198, APP-200, APP-194, APP-210.

These are done in substance but still blocked, each with a Log line that names the blocker:

| Ticket | Remaining blocker |
| --- | --- |
| APP-123 | APP-097 (the post-pitch umbrella; it waits on APP-076, APP-078, APP-086, APP-089 and APP-090). Its boxes are also not yet mapped to evidence. |
| APP-124 | APP-123. Clause 1 also needs an amendment to the Nov 2 File Card decision. |
| APP-129 | APP-107 and APP-113, which wait on APP-099 and APP-100. |
| APP-207 | APP-202's independent review file. |
| APP-208 | APP-202 to APP-204 review files, and APP-205's beta smoke. |
| APP-212, APP-225 | APP-188: the runbook lacks the capacity statement. |
| APP-215 | APP-189: the class build day, rehearsal and go/no-go were never recorded. |

**Rule 3: Victor's own checks.** The new [APP-235](../../Tickets/0-backlog/APP-235.md) holds eight clauses, one from each of APP-187, APP-209, APP-211, APP-213, APP-217, APP-223, APP-224 and APP-226. Each source ticket's other boxes are ticked from CI, review and release evidence.

Four of the eight are one half of a split clause: APP-187, APP-209, APP-211 and APP-213. The moved half is verbatim; the half that stays ticked in the source is lightly reworded, and each source ticket's Log quotes the full original clause once, so the original wording can be recovered. APP-187's half ("a test notification reaches him") was added after review of PR #166: no test notification through the alarm or SNS path was ever recorded, and the subscription confirmation email is not one. APP-187 stays Done on its other evidence.

Apart from APP-187, none of the source tickets could close yet, because of predecessors:

- APP-211 and APP-213 wait on APP-203, APP-204, APP-205 and APP-207. All of those come back to APP-202's missing review file.
- APP-209's first item still needs APP-202 to APP-207 to be Done.
- APP-217, APP-223 and APP-224 wait on APP-215, which waits on APP-189.
- APP-226 waits on APP-225, which waits on APP-188.

**Rule 4: partly done class and pitch tickets.** None of these had only QA left, or only a live check that a merged release record already proves. All 30 stay open. Their `Branch / PR` fields now state the truth, and each has a dated 2026-12-02 Log line that says what exists and what remains: APP-085, APP-087, APP-089, APP-090, APP-097, APP-098, APP-107, APP-110, APP-113, APP-115, APP-117, APP-135, APP-155, APP-156, APP-157, APP-158, APP-159, APP-160, APP-188, APP-197, APP-202, APP-203, APP-204, APP-205, APP-206, APP-214, APP-218, APP-219, APP-222, APP-227.

**Rule 5: superseded tickets.**

- [APP-096](../../Tickets/4-done/APP-096.md) closed as superseded: the pitch rehearsal on the live beta will not run.
- APP-105's boxes are marked superseded or carried. Its APP-104 leftovers and DS-68 moved to APP-097, and the OpenAI smoke stays on APP-099. APP-105 stays in Backlog, because the board refuses Done while APP-099 and APP-100 are not Done.

**Convention.** A superseded or carried clause is shown as `- [~]` with its note. It counts toward the board's three-check rule (`Tickets/_tools/board.py`) but is never evidence that the clause passed; only `- [x]` with evidence is. The 12 clauses marked on 2026-12-02 use `- [~]`. Older Done tickets (for example APP-101, APP-104, APP-106, APP-120, APP-142 and APP-144) still show some superseded or carried clauses as `- [x]` with a note; read those notes the same way.

## Counts

- **Closed: 19.** APP-096, APP-139, APP-140, APP-181, APP-182, APP-183, APP-184, APP-185, APP-186, APP-187, APP-190, APP-191, APP-192, APP-193, APP-194, APP-195, APP-198, APP-200 and APP-210.
- **New tickets: 2.** APP-234 holds 7 clauses (5 from APP-139 and 2 from APP-140). APP-235 holds 8 clauses, one from each of 8 tickets.
- **Superseded or carried clauses: 13.** These are APP-140 items 9–11, APP-096's 4 items and APP-105's 6 items (5 marked on 2026-12-02, plus the Fences item already dropped on 2026-11-12).
- **Still open: 46 of the tickets processed.** That is 8 chain tickets, 7 QA tickets, 30 partly done tickets and APP-105.

## What unblocks the most

Five open roots hold almost everything that is still open:

- APP-202's independent review file, and the review files for APP-203, APP-204 and APP-206.
- APP-205's beta Playwright smoke.
- APP-188's runbook capacity text.
- APP-189's class record.
- APP-099 and APP-100: the pitch-era live acts. One option is to supersede these as well.
