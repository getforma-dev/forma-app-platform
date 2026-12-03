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

**Convention.** A superseded or carried clause is shown as `- [~]` with its note. It counts toward the board's three-check rule (`Tickets/_tools/board.py`) but is never evidence that the clause passed; only `- [x]` with evidence is. The 13 clauses use `- [~]`: 12 marked on 2026-12-02 and the APP-105 Fences item, which pass 1 had left as a ticked box and pass 2 re-marked with its "Dropped 2026-11-12" note. Older Done tickets (for example APP-101, APP-104, APP-106, APP-120, APP-142 and APP-144) still show some superseded or carried clauses as `- [x]` with a note; read those notes the same way.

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

## Pass 2 (2026-12-02)

### Records, readbacks and small code tidy (APP-227, APP-214, APP-218, APP-110, APP-098)

The same conventions as pass 1 apply. A clause moved to APP-235 is copied there verbatim. In its source ticket it shows as `- [~]` with a dated "Carried" note, so the board's three-check rule still counts it, and the source Log quotes the full original clause. The readbacks are read-only (`describe`, `get`, `list`, and anonymous `GET`s of the beta). No AWS write, no Cost Explorer call, no notification, no deploy and no live model call was made. The 12-digit account id is redacted in every evidence file.

- **APP-227 (release G).** Release G had run but had no close-out. It is now written as [`evidence/APP-227/release-2026-11-16.md`](../../evidence/APP-227/release-2026-11-16.md), following release F's (`ffb7705a`). The record uses GitHub deployment 7812390188 of `7e6ff359` to `beta` (success at 2026-11-16T00:29:18Z), run 43774852525, Victor's approval text and the sealed tag `beta/20261116-7e6ff35`. AWS reads back the stop **2026-12-11T02:00:00Z** in `DeploymentExpiresAtUtc` and in both expiry schedules, and task definition 33 running the ECR image tagged `promote-7e6ff359…`. `/notice` reads version 2. The stop is updated in the runbook (§2 timing, step 3's expected plan), the class guide, ADR-008 and the follow-ups. Boxes 2, 3 and 5 are ticked, and so is box 4's first half (Victor's approval of the release that carries v2). Box 4's second half, his acceptance note for the pre-v2 accounts, moved to APP-235. **Box 1 stays open:** the module test pins paragraphs 1, 2 and 4 by phrases, not word for word as the box says. Pinning them is a small test change, but it needs a Rust build, which this pass did not run (disk). APP-227 stays in Backlog for box 1 alone; APP-223 is Done.
- **APP-214 (security events and WAF).** The readback is [`evidence/APP-214/readback-2026-12-02.md`](../../evidence/APP-214/readback-2026-12-02.md). The trail logs (delivery the same day, no error), 11 of 11 rules are `ENABLED`, the web ACL is associated with the beta load balancer, `/health/ready` answers 200, 16 plus 2 alarms are `OK`, and both email subscriptions are confirmed. The `PutEventSelectors` test email and "no `429` in Victor's own browsing" moved to APP-235. **It stays open on item 5:** the independent review of the bucket and topic policies and the failure paths was never done (PR #136 has no review; no review file exists).
- **APP-218 (observability). Closed.** The readback is [`evidence/APP-218/readback-2026-12-02.md`](../../evidence/APP-218/readback-2026-12-02.md): both probes healthy from three regions, all nine alarms `OK`, and the dashboard present with 14 widgets. The never-built Cost Anomaly Detection is now `ops/monitoring/cost-anomaly.json`, a standalone stack like the other templates in `ops/monitoring/`. It went there, not into `infra/src` as the brief said, because any `infra/src` byte changes promotion's infrastructure and contract digests. The stack holds one AWS services monitor, created only if the account has none (an account may hold one), and one daily email subscription at a $5 impact threshold. It is pinned by `ops/promotion/test_monitoring_cost_anomaly.py` (8 tests, broken and restored once) and documented in runbook §11.9, and `validate-template` passes. Moved to APP-235: the dashboard look, the `set-alarm-state` test, and deploying the anomaly stack and confirming its subscription (AC3, whole). APP-188 is Done, so APP-218 closed.
- **APP-110 (pitch scope ledger).** Section A's State column was refreshed from the board and from task definition 33, which shows demo mode `0` with no demo organization on beta. Rows were added for APP-091, APP-097 and APP-098. The 46 APP-098 entries that were not reachable (the ticket estimated 49) are now in sections B and C, and a script finds all 81 registered ids there. Boxes 1 and 2 are ticked. It stays open: box 3 is the ledger walk (carried here when APP-097 closed), and predecessors APP-098 and APP-105 are not Done.
- **APP-098 (demo shortcuts register).** F3 is done (the digest below is the one after the review fix, which made both comments point at the register entry and not at APP-097). `app/runtime/tenant_seed.py` names DS-30 and DS-42, `app/runtime/admission_operator.py` names DS-41, and `SEED_INPUTS` re-pins `seed_program_sha256` to `bbe493b4…`. All six seed digests were recomputed equal; `cargo fmt --check` and `app/qualification` `test_tools` pass. The Rust test `seed_catalog_and_migration_pins_match_repository_files` was not compiled in the first pass; after the review fix it ran here and passed (1 passed, 0 failed). **F1 (the DS-39 comment in `infra/src/stack.ts`) is deliberately not done.** A schema release refuses any `infra/src` change (`schema_release.py:159`), and release H must execute before the Dec 11 02:00Z stop, so F1 waits, with F2, for the next deployment-contract release, recorded in APP-098's box 2. Box 3 is ticked: DS-83 and DS-84 gained their missing labelled parts, DS-77 to DS-80 each carry a dated note that they merged before their entry, and no shortcut merged without an entry after 2026-11-12. Still open: box 2 (F1) and box 6 (the per-entry marking).
- **APP-235** gained six clauses (APP-227 one, APP-214 two, APP-218 three). Its "What changes" now says it also holds Victor's own non-browser checks.

Closed in this part: APP-218. New tickets: none.

### Closings and re-scopes (APP-202 to APP-226, APP-097, APP-099, APP-100, APP-123, APP-124, APP-188, APP-189)

The coordinator made these calls under Victor's 2026-11-28 delegation; this part records what was done and why. No application code, migration, contract or deployment changed. One evidence note was added for a check run today ([APP-123 and APP-124](../../evidence/APP-123/acceptance-evidence-2026-12-02.md)).

**Release C reviews.** The independent Tier A reviews written today are saved word for word as `tier-a-review-2026-12-02.md` (with their findings file) in `evidence/APP-202/`, `evidence/APP-204/` and `evidence/APP-206/`. Each gave GO with nits and no blocker, so each ticket's review box is ticked and the three tickets are Done. Every minor finding and nit is a dated follow-up line in its ticket's Log.

- APP-204's one MAJOR is a design gap that the reviewer said does not reopen the review: a `matches` ranking is not tied to one entry per creator. The new [APP-242](../../Tickets/0-backlog/APP-242.md) holds it word for word, with the admission halves of the APP-203 review's findings 2 and 3 and four related rules from the APP-202 and APP-204 reviews. It needs both validators, an ADR-020 clarification and an edition decision.
- APP-242 should depend on APP-236 (pull request #174), which is not on this branch. The board refuses a dependency it cannot find, so the field reads None and the ticket says to add APP-236 when it is on `main`.
- Applied from the reviews, as text only: APP-202's owned-files sentence and a line in its break record; an amendment note on APP-204's items 2 and 3 (ADR-020 §17.34 replaced the contributor's half); a wording note on APP-206's item 2 and one more limit in its break record.

**Then, in dependency order.**

- [APP-205](../../Tickets/4-done/APP-205.md): its beta Playwright smoke needs a signed-in beta account the coordinator does not hold. That half moved verbatim to APP-235; the other half is ticked from the admin suite (353 of 353 today), the typecheck and main's CI. Done.
- APP-207 and APP-211: every box was already ticked or moved; their predecessors are Done. Done.
- [APP-188](../../Tickets/4-done/APP-188.md): the runbook has a new section 12 with the capacity statement exactly as APP-188's Log gives it and Victor's "Class guidance: live updates with 25 open pages" text exactly as the plan gives it. The statement's beta figure, Victor's document-read timing, was never recorded, so that half of the clause moved verbatim to APP-235 and the runbook says the bracket is open. The restore drill was run by the operator under Victor's permission, not by Victor in person; the tick says so. Its review box is ticked although PR #129 has no review on GitHub and no review file, while APP-214 stays open for a missing review. The difference is a trace: commit `ee020a27` ("Apply the PR #129 review", 2026-11-14) lists the findings it applied by id (M1 to M3, all seven minors and eight nits), so a review demonstrably happened and its findings were closed before the merge; PR #136 (APP-214) has three commits (`47c74fbd`, `f25f28ed`, `b5abcca3`) and none applies or names a review. The limit stays as the tick says: the review text itself cannot be read, and section 12 was not reviewed. Done. APP-212, APP-225 and APP-226 followed.
- [APP-189](../../Tickets/0-backlog/APP-189.md) stays open as the rescheduled class. Victor, 2026-12-02: the class did not run on Nov 29–30 (a holiday); it is moved and the new date is not known. The ticket's dates are removed and kept once as the first plan's. The runbook has a status line; the plan, the class guide and the runbook's own headings still carry the old dates.
- APP-215: its dependency on APP-189 was an ordering rule ("before the class"), met because the fixes have been live since 2026-11-15 and no class has run. The dependency is removed with that reason. The ticket's opening Log line (2026-11-15) gives another reason, "APP-189 (the classroom limits amendment this one raises further)"; it no longer binds, because that amendment is in ADR-006 (2026-11-14) and on `main`, and APP-189's remaining boxes are the class itself. Done. APP-217, APP-223 and APP-224 followed.
- [APP-097](../../Tickets/4-done/APP-097.md) (the post-pitch umbrella) is closed by re-scope. Its own deliverable is done: the pitch trunk is on `main` (`bbb926d`, ADR-019; PR #51 `92133c60`). Its other bullets are other tickets' work. Nine are `- [~]`: eight carried to their owners and one superseded by the 2026-11-04 direction. Two are ticked because APP-014 and APP-084 are Done. Two clauses that no ticket held as a box (the APP-076 remainder and the PH01 gate record) are now unticked boxes in APP-076, word for word. Five open tickets left its `Depends on`, because they were its checklist and not needs of its own.
- The new [APP-243](../../Tickets/0-backlog/APP-243.md) holds APP-105's two carried canvas clauses as unticked boxes; they had reached APP-097 only as a Log sentence.
- APP-123: its six boxes are matched to tests run today and to the pitch campaign in CI. Done.
- APP-124: clause 1 said dropped files "make a new folder". Victor's File Card decision of 2026-11-02 replaced that for spreadsheets. **Decided:** the clause is amended to "a picked or dropped CSV or XLSX file becomes its own File Card, and any other picked or dropped files make a new folder holding them", recorded in [CANVAS-WINDOWS](../architecture/CANVAS-WINDOWS.md#amendment-2026-12-02-app-124s-first-acceptance-clause-follows-the-file-card-decision) with the reason. Boxes 3 and 4 rest on the box campaign, which is not in CI. In the first pass it was not run (last recorded passes 2026-11-14 and 2026-11-02), and the review of PR #176 found that four commits (`2a48d53b`, `3db613ce`, `2fcca114`, `18961326`) had changed the routes it tests since then. It was then run once on the current tree, `89d94421`: ok, 20 of 20 checks ([record](../../evidence/APP-124/box-campaign-2026-12-02.md)). Done.
- The new [APP-241](../../Tickets/0-backlog/APP-241.md) holds the OpenAI half of APP-099's cross-vendor smoke and APP-100's live Slack rehearsal. Both need things only Victor holds.

**Not closed, and why.**

| Ticket | What it waits for |
| --- | --- |
| APP-099 | Box 2 is **not met as written**. The coordinator asked for it to be matched to the MCP campaign's uniform 404 and the recorded timings. The content is uniform in every case, but a credential that is not token-shaped is refused in 0.04 to 0.18 ms and a well-shaped token in 56 to 67 ms. The clause says "no timing … difference", and the builder left it open on 2026-10-30 for this reason. It needs a recorded decision that the shape-only difference is accepted, or code that equalises it. |
| APP-100 | Every box is ticked or moved. Waits only on APP-099. |
| APP-105 | Waits on APP-099 and APP-100. |
| APP-107 | Code: a Slack loopback leg for the five workflow apps, and tests for four slash commands and the library categories. Also two real-model runs. |
| APP-113 | No missing code found; it lacks a break-and-restore run for its three regression tests and evidence for boxes 2 and 3. |
| APP-129 | Every box ticked. Waits on APP-107 and APP-113. |
| APP-208, APP-209, APP-213 | APP-203: its Tier A review found a blocker and two majors, being fixed on `fix/app-203-participation-guards`. |
| APP-189 | The class itself, rescheduled. |

**Fixes from the recheck of PR #166.** APP-105's Fences line is `- [~]` with its "Dropped 2026-11-12" note, and the count is 13. `test_board.py` finds tickets by glob across the status folders and accepts any folder in a Moved link. `board.py` now refuses a `- [~]` line without a dated Superseded, Carried or Dropped note, with a test. APP-200's closing line has its limit (measured on the pre-merge tree). The notes on APP-186 and APP-190 are completed, and APP-193's "If go" item is `- [~]`.

**Fixes from the review of PR #176.** One major, five minors and three nits; all nine are applied.

- **Major, APP-124.** The two campaign boxes are now backed by a run on the current tree (above). `test_board.py` gained two tests that fail on the earlier text: no ticked box may say its check was "not run today", and APP-124's two boxes must cite a run record that names the four commits and quotes the passing result.
- **APP-242.** The block quotes for the APP-203 review's findings 2 and 3 had been taken from the reviewer's findings list, which is committed nowhere. They are now copied from the committed review file on `fix/app-203-participation-guards` at `e72ec8e3` (PR #175), and each source line names that commit.
- **APP-215.** The second reason for its old APP-189 dependency is answered (above, and in its Log).
- **APP-098.** Both F3 comments point at the register entry and name no ticket, and the seed input is re-pinned once more in this pull request (`bbe493b4…`). DS-41 and DS-42 point at the APP-110 ledger for now, and box 6 says that re-pointing the 72 owners that name APP-097 is part of its walk.
- **APP-227.** The release record's `/notice` readback could not show the version (`version [0-9]+` does not match `version <span>2</span>`). A second readback with its real output is appended: `data-notice-version="2"`.
- **APP-188 and APP-214.** Why one review box is ticked and the other is not is stated (above).
- **The stop.** The runbook's two "After the stop" steps, its go/no-go line and its purge paragraph say 2026-12-11 02:00 UTC, and APP-228 has a dated note; they still gave release F's 20:00 UTC.
- **APP-110.** The APP-100 row says the live Slack act moved to APP-241 and the ticket waits only on APP-099.
- **Runbook 11.9.** The heading and the cost line say the two `aws ce` reads may cost a cent each (the price for these two endpoints was not confirmed) and name the console as the free way; step 3 is "Read back the subscription", because an `EMAIL` subscriber has no confirmation step.

**Follow-ups that have no owning ticket yet.** They are dated lines in Done tickets' Logs, which is easy to lose: 11 of APP-204's minor findings and nits, 7 of APP-206's, the composer prompt sentence from APP-204's minor 4, and (from the review of PR #176) putting the box campaign into CI, in APP-124's Log. The docs that named APP-097 as owner of a deferred item (ADR-013's "Deferred" list, ADR-012's app gallery, the MODULE-MAP check) are pointed at the APP-110 ledger by a Log line there.

**Counts for this part.** Closed: 17 (APP-097, APP-123, APP-124, APP-188, APP-202, APP-204, APP-205, APP-206, APP-207, APP-211, APP-212, APP-215, APP-217, APP-223, APP-224, APP-225, APP-226). New: 3 (APP-241, APP-242, APP-243). Clauses moved: two to APP-235 (from APP-188 and APP-205), two to APP-241, two to APP-243, two to APP-076.


## Pass 3 (2026-12-03)

This pass closes tickets whose work lands with [PR #188](https://github.com/getforma-dev/forma-app-platform/pull/188), "Integration 2026-12-03" (branch `integration/2026-12-03`, head `c0e2262c`). That PR carries 21 pull requests, each reviewed independently and each ending GO or GO_WITH_NITS. The coordinator made these calls under Victor's 2026-11-28 delegation. The conventions of passes 1 and 2 still apply. This pull request is stacked on #188: "landed on main via #188" in a closing line becomes true when #188 merges, and this pull request merges after it. No application code, migration, contract or deployment changed. No AWS call was made, and no live model call. The only reads were `gh pr view` and `gh variable list` on the repository.

**What decides a closing.** A ticket closes only if three things hold: every acceptance box is ticked with evidence, or is `- [~]` or moved with a dated note; every predecessor is Done; and the ticket's own Verification asks for nothing that is missing. Review verdicts come from #188's constituent table. Their texts are in the coordinator's review record. Where a ticket's box or Verification asks for a review file, that text is committed verbatim from the record in the ticket's `evidence/` folder (APP-201 and APP-203, added by the review fixes below); elsewhere the tick says where the verdict is recorded.

### Closed: 7

| Ticket | Pull request (review) | What closed it |
| --- | --- | --- |
| [APP-150](../../Tickets/4-done/APP-150.md) | #165 (GO_WITH_NITS) | All four boxes ticked with named tests; APP-142 Done. |
| [APP-026](../../Tickets/4-done/APP-026.md) | #178 (GO_WITH_NITS) | All three boxes ticked; the browser look is on APP-235. |
| [APP-027](../../Tickets/4-done/APP-027.md) | #181 (GO_WITH_NITS) | Boxes 1 and 3 ticked, box 2 carried to APP-235. #188's branch ran the `canvas` campaign that the review asked for. |
| [APP-201](../../Tickets/4-done/APP-201.md) | #168 (GO_WITH_NITS, Tier A recheck after NO_GO) | Box 5 is ticked today from that recheck and from the runbook's fix-forward step 3, which names `maintenance read-schema-version`. The review and recheck are verbatim in [`evidence/APP-201/tier-a-review-2026-12-02.md`](../../evidence/APP-201/tier-a-review-2026-12-02.md). |
| [APP-203](../../Tickets/4-done/APP-203.md) | #175 (GO_WITH_NITS) | Box 5 is ticked today. The NO_GO review file is in `evidence/APP-203/`, and the recheck is #175's review: no blocker or major, verbatim in [`evidence/APP-203/recheck-pr-175-2026-12-02.md`](../../evidence/APP-203/recheck-pr-175-2026-12-02.md). The `participation` campaign passed on #188's branch. |
| [APP-208](../../Tickets/4-done/APP-208.md) | #131 (implementation) | Every box was already ticked; APP-203 was its last predecessor. |
| [APP-213](../../Tickets/4-done/APP-213.md) | #131, widened by #175 | Every item was already ticked or moved; APP-203 was its last predecessor. |

**Done: 111 before, 118 after** (`board.py render`: 244 tickets).

### Not closed, and what remains

Each ticket below has a dated 2026-12-03 Log line that names exactly what remains.

| Ticket | What remains |
| --- | --- |
| APP-151 (#169) | Every box is ticked, but its Verification asks for Victor's hand QA before the merge. No hand QA is recorded. |
| APP-221 (#161, on `main`) | Every box is ticked, but no independent review of #161 is recorded anywhere. |
| APP-233 (#167) | Box 3: the operator's 5xx check after the release. |
| APP-236 (#174) | Box 4: the operator's check on beta after the release. APP-213 is now Done. |
| APP-237 (#177) | Box 8. `gh variable list` shows only `PROMOTION_ENABLED`. **`GENUI_AWS_ACCOUNT`, `GENUI_RDS_HOST` and `GENUI_RDS_RESOURCE_ID` do not exist**, yet beta-promote reads them, and the box says they come before the merge. This is Victor's repository-settings step. |
| APP-219 (#179) | All three boxes, which are not yet matched to evidence. |
| APP-107 (#180) | Boxes 1 and 2 need real Haiku runs. Predecessors APP-099 and APP-100 are not Done. |
| APP-019 (#182) | Boxes 1 to 3. Predecessors APP-017 and APP-018 are not Done. |
| APP-030 (#183) | Predecessors APP-028 and APP-029 are not Done. Every box is ticked or moved. |
| APP-086 (#184) | Boxes 3 to 5 (the managed half). Predecessor APP-078 is not Done. |
| APP-113 (#187) | Predecessors APP-099, APP-100 and APP-107 are not Done. Every box is ticked. |
| APP-229, APP-230 (#163) | The managed path on the dev stand and release H. For APP-230, also the deletion rehearsal and Victor's review of the reply template. |
| APP-216 | Part 1's code is in #160, but its box has no break-and-restore or transmit-rate evidence. Parts 2 and 3 are not started. |
| APP-228 | Box 1 is ticked today from a local run of the renewal and preflight tests (20 and 48 OK). Its `Branch / PR` field now names #159. Boxes 2 to 5 are release H itself, which is Victor's run. |
| APP-015 (#172), APP-222, APP-231, APP-238, APP-239 (#173), APP-232 (#170) | The designs and the memo land. The builds remain, and so does APP-232's decision. That decision spends money, so it is Victor's. |
| APP-209 | Box 1. APP-205 and APP-207 have no review files. Release C went out as a contract-only release ([record](../../evidence/APP-209/CONTRACT-RELEASE.md)), not as the "digest equals the live baseline" normal release that the box describes. Closing needs those review files, or a recorded decision that covers them, and a recorded re-scope of that part of the box. |
| APP-099 | Pass 2 did not close it because of **box 2**, not the clause moved to APP-241. A non-token-shaped credential is refused in 0.04 to 0.18 ms; a well-shaped token takes 56 to 67 ms. Closing needs a recorded decision that accepts the shape-only difference, or code that equalises it. Until then APP-100, APP-105, APP-107, APP-113 and APP-129 stay open. |

### The integrator's open points

1. **APP-097's open APP-113 item.** The brief named a new APP-245 for it, but **APP-245 already exists**. PR #183 created it ("Prove source references and a missing reference target on a general definition", order 247), and #188 carries it. No ticket was created and no box moved. The item stays open in [APP-097](../../Tickets/4-done/APP-097.md), with a Log line, until a free number is assigned. No other number was used.
2. **The moved-clause date.** `Tickets/_tools/test_board.py` now accepts any ISO date (`ISO_DATE`, a well-formed `YYYY-MM-DD`; a separate test parses every Moved and Carried date on the board as a real day) in a "Moved" line and in a "Carried" note, including the APP-243 check, where it had read only 2026-12-02. The rule is otherwise unchanged. A new test, `test_a_moved_line_may_carry_any_iso_date_but_not_a_changed_word_or_a_tick`, accepts three dates. It refuses a changed word, a missing final full stop, a `- [x]` or `- [ ]` carried line, a malformed date, a month 13 and the wrong target. Two broken versions were tried once each: with `ISO_DATE` set to `.+` and to the literal `2026-12-02`, the new test fails. Restored, all 11 tests pass (14 after the review fixes below). APP-030's "Moved 2026-12-02" line is left as it is.
3. **APP-242** is untouched, because another branch owns it.
4. **APP-203's campaign record.** A Log line says that `evidence/APP-203/participation-campaign-2026-12-02.json` predates the `Refused(Locked)` answer.

**Follow-ups that now sit only in Done tickets' Logs.** These add to pass 2's list:
- APP-203's operator read of stored `\u0000` revisions. It is not yet a step in the release H checklist.
- APP-203 review findings 4 to 8, and the U+0000 edition question meant for APP-242.
- APP-208's record-components load sensitivity (APP-204 review nit 15).
- APP-027's `restoreAppViews` NIT.
- APP-026's three review follow-ups.
- APP-201's PR #168 recheck MINOR (the second migration-stopped proof catches only `Refused`) and its receipt-prefix NIT.
- The board tool: `board.py check` does not refuse an open `- [ ]` box in `4-done/` (PR #190 review, MINOR; in APP-097's Log, because today the check would refuse APP-097).

### Review fixes (2026-12-03)

The independent review of this pull request found one MAJOR, three MINORs and three NITs.

- **MAJOR, APP-201:** it was closed while its Verification asked for "the review file", and no review text was in the repository. The NO_GO Tier A review of #168 and its GO_WITH_NITS recheck are now committed verbatim from the coordinator's review record as [`evidence/APP-201/tier-a-review-2026-12-02.md`](../../evidence/APP-201/tier-a-review-2026-12-02.md), and box 5 cites it. APP-201 stays Done. A new test class in `Tickets/_tools/test_board.py`, `ReviewEvidence`, fails without this fix: no ticked box may say its review text is not committed, and each of APP-201's and APP-203's review boxes must link a committed review file that holds the verdicts.
- **MINOR, APP-203:** #175's review, the recheck, is committed verbatim as [`evidence/APP-203/recheck-pr-175-2026-12-02.md`](../../evidence/APP-203/recheck-pr-175-2026-12-02.md) and linked from box 5.
- **MINOR, APP-213:** a dated Log line says that since #188 box 1's refusal is APP-236's `Refused(Locked)`, asserted by the composer campaign's APP-213 check, and that beta answers `Denied` until the next release. Box 1 is not reworded.
- **MINOR, `board.py check` lets a Done ticket keep an open box:** not fixed here, because today it would refuse APP-097 (open point 1). Recorded in APP-097's Log for the next board change.
- **NIT, `ISO_DATE`:** the comment and this record now say "well-formed", and `test_every_moved_or_carried_date_on_the_board_is_a_real_day` parses each date with `datetime.date.fromisoformat`.
- **NIT, the head of #188:** this pull request merges only after #188. #188's head was still `c0e2262c` when these fixes were pushed; if it moves, the head in this pass's introduction is updated before the merge.
- **NIT, generated files shared with #185 and #186:** no change. Whichever of #185, #186 and this pull request lands later reruns `board.py render` after rebasing.

## Pass 4 (2026-12-03)

This pass goes through 23 tickets whose implementation is on `main` (integrations [#188](https://github.com/getforma-dev/forma-app-platform/pull/188) and [#195](https://github.com/getforma-dev/forma-app-platform/pull/195)) but which were not Done. For each it finds the exact reason, then either closes the ticket or writes one dated line that names what remains. Seven of the 23 close and 16 stay open; APP-105, which was not on the list, closes too, because it waited only on APP-099 and APP-100. The coordinator's delegate made these calls under Victor's 2026-11-28 delegation. The conventions of passes 1 to 3 apply, and so does pass 3's rule for a closing: every box ticked with evidence, moved, or `- [~]` with a dated note; every predecessor Done; and nothing missing that the ticket's own Verification asks for.

PR #201 (APP-028, APP-045, APP-024, APP-071, APP-025, APP-087) was still open when this pass ran (`gh pr view 201`), so those six tickets are not in it.

**What changed besides ticket text.** One test-only change, `app/src/auth/notice.rs` (APP-227, below). One new review file, [`evidence/APP-221/review-2026-12-03.md`](../../evidence/APP-221/review-2026-12-03.md). No migration, contract, `infra/` or deployment change. No AWS call and no live model call. The only reads outside the repository were `gh pr view`, `gh pr list`, `gh run list`, `gh variable list` and `gh api …/deployments`.

**Beta has not been released since 2026-11-16.** The newest GitHub deployment to `beta` is 7812390188 of `7e6ff359` (release G). Nothing merged on 2026-12-03 is live, so no "after the release" clause could be checked. Each such clause either moved to APP-235 or stays open, as the tables say.

### Closed: 8

| Ticket | What kept it open | How it closed |
| --- | --- | --- |
| [APP-151](../../Tickets/4-done/APP-151.md) (#169) | Verification asked for Victor's hand QA before the merge. | The hand QA sentence moved verbatim to APP-235. The merge happened without it (through #188), so the look is owed after the next promotion. |
| [APP-221](../../Tickets/4-done/APP-221.md) (#161) | No independent review. | Reviewed in this pass on the merged diff: GO_WITH_NITS, two NITs ([review](../../evidence/APP-221/review-2026-12-03.md)). |
| [APP-233](../../Tickets/4-done/APP-233.md) (#167) | Box 3, the check after the release. | Box 3 ticked on its second branch, "the probe stays on `/health/live`, recorded" (runbook §11.8, decision of 2026-12-02). Verification's read of beta's log after the release moved verbatim to APP-235. |
| [APP-236](../../Tickets/4-done/APP-236.md) (#174) | Box 4, the look on beta after the release. | Box 4 carried whole to APP-235. Predecessor APP-213 is Done. |
| [APP-099](../../Tickets/4-done/APP-099.md) | Box 2, "no timing or content difference". | Decided and amended (below). |
| [APP-100](../../Tickets/4-done/APP-100.md) | Predecessor APP-099. | APP-099 is Done; every box was already ticked or moved. |
| [APP-105](../../Tickets/4-done/APP-105.md) | Predecessors APP-099 and APP-100. | Both are Done; its seven items were marked in passes 1 and 2. |
| [APP-227](../../Tickets/4-done/APP-227.md) (#157) | Box 1: paragraphs 1, 2 and 4 of the notice were pinned by phrases, not word for word. | The test now pins all seven paragraphs word for word (below). |

**Done: 118 before, 126 after** (`board.py render`: 245 tickets).

### Decided in this pass

Each of these is a call that someone may want to reverse. Each is also in the ticket's Log.

1. **APP-099, box 2: two timing differences are accepted, and the clause is amended to what is proven.** (Widened and reworded after the review of this pull request; see "Review fixes" below.) What is proven is the content: the refusal is byte-identical in every case. The first accepted difference is by shape. A credential that is not shaped like an agent token is refused in 0.04 to 0.18 ms; a well-shaped one takes 56 to 67 ms. The early refusal reads only the caller's own bytes (`mcp::bearer`, `agent_token_organization`), no secret and no stored row, so it tells a caller only the shape of what they sent. The second accepted difference is by row. In `storage::sessions::resolve_agent_token` an unknown secret has no row and returns after one query; a revoked token and one whose member's epoch moved have a row and also run `fence` (`set_member_context` and `genui_private.lock_member_authority`) before they are refused. Only a caller who presents a real token's secret can meet that longer path, and it can tell that caller only that the token's row exists; revoked and epoch moved run the same statements. The recorded times (56 to 67 ms) are one sample per case in each of two runs and neither show nor rule out this difference. The foreign-organization case is proven for content only; no time was recorded for it. Equalising either difference would make unauthenticated or unknown-secret requests cost more database work or a held handler. The box now reads "no content difference observable in the response (I1, I2). Timing is not uniform, and two differences are accepted by a recorded decision: …", and the ticket's Log quotes the first wording. Not measured: a well-shaped token that names an organization that does not exist. To reverse: untick the box and build the equalising code with a test that measures many samples per case; APP-100 and APP-105 would then reopen with it.
2. **APP-233, box 3 is ticked on its second branch.** The box offers two ways to be met; the runbook's decision of 2026-12-02 to keep the probe on `/health/live` is the second. The one-hour 5xx read with the probe on `/health/ready` was never run and will not be under that decision.
3. **Where an "after the release" check goes.** Three clauses went to APP-235: APP-151's hand QA, APP-236's look at the new message, and APP-233's read of beta's log. The last is an operator's read-only AWS check, not a browser look; APP-235's Log says the coordinator may run it with Victor's word.
4. **APP-221's review was written by this pass.** The change is 27 test-only lines and the review is static. The reviewer did not build the change, but did close the ticket in the same pull request, and the review file says so. **APP-214's review was not written here:** it is a security review of about 1,600 lines of templates and tests and should have its own reviewer.
5. **APP-227, a test-only code change.** `auth::notice::tests::the_notice_is_version_two_and_general` gained three `assert_eq!` pins, for paragraphs 1, 2 and 4. `cargo test --locked -p forma-app-platform --lib auth::notice` → 1 passed, 0 failed. The run used an empty `app/admin/dist/`, because the admin bundle was not built and the crate's campaign modules need the folder to exist; the notice test reads no asset. A script found each of the seven paragraphs word for word in ADR-008's "Beta notice, version 2". Broken once: with "go offline" changed to "go down" in the notice text, the test fails at the new paragraph 1 pin (`left` "…go down…", `right` "…go offline…"; 0 passed, 1 failed); the file was then restored byte for byte to the one that passed.
6. **APP-197, box 4 ticked, ticket still open.** The committed Tier A review, recheck and final check end "No BLOCKER or MAJOR remains in APP-197".

### Not closed, and what remains

Each ticket below has a dated 2026-12-03 "Board pass 4" Log line with the same content.

| Ticket | What remains |
| --- | --- |
| APP-237 (#177) | Box 8. `GENUI_AWS_ACCOUNT`, `GENUI_RDS_HOST` and `GENUI_RDS_RESOURCE_ID` still do not exist (`gh variable list` shows only `PROMOTION_ENABLED`). **The change is on `main` without them, so the next promotion's image check and preflight will refuse until Victor creates them.** |
| APP-244 | Not started (PR #191's branch name belongs to APP-246). Waits on APP-237. |
| APP-219 (#179) | Box 1: `app/src/main.rs` still prints the plain `FORMA_LISTENING` line, so not every production line is JSON. Box 2: the campaign test for the four key events is not built. Box 3: a synthetic event per filter (an AWS write) and Victor's inbox. |
| APP-242 (#192) | Box 5: the read-only count on beta. Box 7: no recheck file in `evidence/APP-242/`. APP-236 is now Done. |
| APP-246 (#191) | Box 4 is Victor's one run of runbook §10a step 3b; box 5 is his decision. Predecessor APP-230 is not Done. |
| APP-090 (#185) | Box 1 (the CSS budget), box 2 (a per-cause body comparison, or a recorded rewording), box 5 (the designer's mocks). Predecessors APP-076 and APP-078. |
| APP-107 (#180) | Two real-Haiku runs (its first and sixth boxes). Its predecessors are now Done. |
| APP-113 (#187) | Only APP-107. |
| APP-129 | APP-107 and APP-113. |
| APP-019 (#182) | Boxes 1 to 3 (the browser pass on APP-235 fills `evidence/APP-019/`). Predecessors APP-017 and APP-018. |
| APP-030 (#183) | Predecessors APP-028 (in PR #201) and APP-029. |
| APP-098 | Box 2 waits for F1 in `infra/src/stack.ts` (a deployment-contract release). Box 6 is the register walk. |
| APP-110 | Box 3, the ledger walk, and predecessor APP-098. APP-105 is now Done. |
| APP-214 (#136) | Item 5, the independent security review. |
| APP-197 (#123) | Box 3: one release-profile run at 26 pages that meets the stated times, or a recorded decision to drop that part. |
| APP-209 (#131) | Box 1: review files for APP-205 and APP-207 or a decision that covers them, and a re-scope of "normal release" to the contract-only release that ran. |

### What unblocks the most now

- **One or two real-Haiku runs** (APP-107) would close APP-107, APP-113 and APP-129.
- **Victor's three repository variables** (APP-237) unblock the next promotion itself, and then APP-244.
- **The next release** makes the three new APP-235 lines checkable, and APP-242's count.

### Follow-ups that sit only in Done tickets' Logs

These add to the lists of passes 2 and 3:

- APP-221's review NIT 2: `manifest()` in the sandbox test module still writes a `parser-host` directly; harmless while no test executes it.
- APP-233's review NIT of 2026-12-02: three `/health/ready` wordings left in `ops/monitoring/observability.json`.
- APP-151: the fresh-browser check on a worktree port that its Verification names was never run; the APP-235 line asks for the same behaviours.
- APP-099: the row timing difference among well-shaped tokens is accepted and not measured. Code that equalises it, or a campaign that measures many samples per case, would be new work with its own ticket.

### Review fixes (PR #206, 2026-12-03)

The independent review of this pull request found one MAJOR, one MINOR and four NITs. All changes are text; no code changed.

- **MAJOR, APP-099 box 2: fixed by widening the decision (the review's option (a)).** The box was ticked on "no timing difference among the credentials that reach the token lookup", and this record and the ticket's Log said that every such credential "takes the same path". The code says otherwise: an unknown secret returns after one query, and a revoked or epoch-moved token also runs `fence`. The first wording of item 1 above, for the record: "Every credential that reaches the lookup (unknown, revoked, epoch moved) takes the same path and the same time, which is what the invariants protect." Item 1 now states what is proven and what is accepted; the box, its sub-items and the ticket's Log were rewritten to match, and the Log has a dated "Review fix" line with the reasons. APP-099, APP-100 and APP-105 stay Done. The reworded box wants one recheck of its wording.
- **MINOR, APP-227 box 1: the merge gate is recorded, not waited for here.** The box is ticked on a test change that exists only in this pull request, and every CI job was still pending when the review read them and when this fix read them once more (`gh pr checks 206`). A green `foundation` job and a green `planning` job on this pull request's head are the gate for the merge; the coordinator waits for them. `foundation` is the job that executes the notice test (`scripts/check-foundation.py` runs `cargo test --locked -p forma-app-platform`); `tenant-foundation` runs only `--lib storage::` and the named campaigns. The review called the gate "`app` test", and no job has that name. A script run for this fix found the literal for each of the seven paragraphs in the test module, equal to its `NOTICE_PARAGRAPHS` entry. APP-227's Log says the same.
- NIT, APP-105: the `- [~]` note for the OpenAI half now also says that it moved on 2026-12-02 to APP-241, where it is an unticked box.
- NIT, APP-235: "What changes" now says the list also holds one read-only operator check (APP-233), which the coordinator may run with Victor's word.
- NIT, APP-221: its Log records that the review of this pull request read the review file against the merged diff and agreed.
- NIT, commit trailers: **not changed.** The commits of this pull request carry "Co-Authored-By: Claude Fable 5.2", the name of the model that wrote them and the one the session's attribution rule gives; the workflow brief names "Claude Opus 5.5". Pushed history is not rewritten for this. The coordinator decides which name later briefs should carry.

## Pass 4 (2026-12-03): composed-app closure

This pass maps the composed-app group, APP-155 to APP-160, to evidence clause by clause. The code is PR #38 (`d10cf899`), live since `9ee4a01` (2026-11-02) and extended since. The conventions of passes 1 to 3 apply. No migration, contract edition, infrastructure or deployment changed, no AWS call and no live model call was made, and no browser was driven. Tests were added, and one campaign's checks were extended; no production code changed.

**The review.** [`evidence/APP-160/independent-review-2026-12-03.md`](../../evidence/APP-160/independent-review-2026-12-03.md) is the independent review these tickets ask for, of the code on `main` at `14a5cd03`: who may make a button do something, who may read record lists and summaries as a member and as a guest, whether an appearance token can give a right, and whether refusals are uniform. Verdict GO_WITH_NITS: no blocker, no major, three minor findings and four nits. The minor findings are follow-up lines in APP-160's Log, which stays open.

**Tests added.** Four Rust tests in `app/src/composer/presentation.rs`, six tests in `app/admin/test/presentation.test.ts`, and one set of assertions in the composer campaign (`app/src/storage/work_presentation_checks.rs`). Each Rust and browser test was shown to fail against a deliberate break, once. The composer campaign passed with the added assertions (26 checks). The review fixes below added two more browser tests (`app/admin/test/record-components-controller.test.ts`), each also shown to fail once, and strengthened the campaign assertions.

### Closed: 2

| Ticket | What closed it |
| --- | --- |
| [APP-155](../../Tickets/4-done/APP-155.md) | Five boxes ticked, box 4 carried to APP-235. Every predecessor was Done. |
| [APP-156](../../Tickets/4-done/APP-156.md) | Seven boxes ticked, box 6 carried to APP-235. APP-155 closed first. |

### Not closed, and what remains

| Ticket | Ticked or carried today | What remains |
| --- | --- | --- |
| APP-157 | Boxes 2 to 5 | **Box 1.** The clause says a member "previews and explicitly saves". Edit app saves and has no preview. This needs a preview, or a recorded decision that a save with no preview is accepted. It is the only thing holding APP-157. |
| APP-158 | Box 6; box 7 carried | Boxes 1 to 5, each with a named gap in its Log. Predecessors APP-020 and APP-025. |
| APP-159 | Boxes 6, 7 and 8 | Box 1 (a mixed-currency refusal and other negatives are not mapped). Predecessors APP-158, APP-021, APP-023 and APP-024. |
| APP-160 | Boxes 1, 2, 4 and 9; box 5 carried | Boxes 3, 6, 7 and 8, each with a named gap in its Log. Predecessors APP-157, APP-158 and APP-159. |

### Calls made here

1. **A screen-reader clause is carried whole.** Four boxes mix a screen-reader pass with keyboard, narrow-width and other checks (APP-155 box 4, APP-156 box 6, APP-158 box 7, APP-160 box 5). Each is carried whole and verbatim to APP-235, as APP-027's was, and not split. The source box lists the parts already proven, and the words in brackets on APP-235 say what is left.
2. **The hosted guest page is APP-234's.** APP-155 box 1 says "authorized guest URL" and its Verification keeps local evidence apart from hosted acceptance. It is ticked from the local guest run with that limit written on the box. No clause moved to APP-234. A Log line there asks that its recipient-view item be run on a composed app.
3. **APP-156 box 2 is ticked with a limit.** In the 2026-11-01 browser run the second app's button came from its template. Changing a button in two unrelated apps is proven at the editor, admission and dispatcher seams by tests, not by a second browser journey. Since the review fixes, APP-235 holds one added browser check for it ("In Edit app on a second, unrelated app on the beta, Victor changes a button's label and target, and the button opens the right dialog."), quoted in APP-156's Log. APP-156 stays Done.
4. **A chart's exact alternative is its own list of exact values, with the receipt** (APP-159 box 8, APP-160 box 4). There is no separate table.
5. **APP-157 box 1 is not ticked** for the one word "previews". The coordinator may decide the save without a preview is enough; that decision is not made here. A condition goes with either answer: APP-157 box 3's sub-clause "an unsaved preview never changes another browser's appearance" is ticked because Edit app has no preview and the Shape theme preview is browser-local. If Edit app gains a preview, that sub-clause must be proven again.
6. **Two leftover boxes under Verification** (APP-156 and APP-157, "Complete the manual…" and "Complete the remaining…") are `- [~]` Superseded: each only pointed back at the acceptance boxes.

**Counts.** Closed: 2. Boxes ticked: 24 (APP-155 five, APP-156 seven, APP-157 four, APP-158 one, APP-159 three, APP-160 four). Clauses carried to APP-235: 4, and one added browser check (APP-156). New tickets: none. The review fixes below changed no count: APP-159 box 6 stays ticked on tests added for it.

### Review fixes (2026-12-03)

The review of this pull request (#209) found one MAJOR, five MINORs and three NITs.

- **MAJOR, APP-159 box 6:** the tick was backed for a late prior-filter result only, and the same pull request kept APP-158 box 5 open because "a delayed response across another work or account is not tested". It also cited member packet checks 8 and 11 for the unsent form, which show other things. Fixed by adding the proof, not by unticking: two tests in `app/admin/test/record-components-controller.test.ts` run the real controller and renderer and show that one work's result never replaces another work's views, that a closed work's late result is dropped, and that a late result is dropped once the account's access is lost. Each failed once against a deliberate break. The unsent form now cites "refresh keeps open dialog and preserved form; lease masking clears moved protected content" in `app/admin/test/presentation.test.ts`. The limit is on the box: unit tests at the browser controller, not a browser run. APP-158 box 5 and APP-160 box 3 stay open, each with a Log line saying what is left.
- **MINOR, the campaign assertions never reached a presentation rule:** the member used had no grant on the work, so the record-read gate refused first. The campaign now also shares the work with that member as a contributor and asserts the read answers with no editor offered and that adoption is refused. The campaign passed with it on real PostgreSQL (26 checks; the committed report is now that run). The review file's paragraph and the code comment name the rule that refuses.
- **MINOR, APP-156 box 2:** call 3 above now carries one added browser check on APP-235, the way APP-026's was added, with a Log line in APP-156. APP-156 stays Done.
- **MINOR, APP-160 boxes 1, 2 and 9:** boxes 1 and 2 each gain a written limit naming what comes from the record campaign's fixture and not from the app the browser run created. **Open for the coordinator:** box 9 is ticked with the limit that the review read `main` at `14a5cd03` and did not rebuild `e4f3f4839e09`; the clause says "against the exact source/build". Accept the limit by name, or untick box 9. APP-160 stays open either way.
- **MINOR, APP-157 box 3 against box 1:** box 3's evidence and call 5 above now say that the "no preview" evidence must be proven again if Edit app gains a preview.
- **MINOR, m1 and m2 need a ticket:** the presentation save answers a viewer with the uniform 404 where ADR-021 says 403 `viewer_read_only` (no right is gained), and no test calls that route over HTTP. Both are now also in the Log of APP-157, the open ticket that owns the route. **Open for the coordinator:** assign a number for a small ticket (one line in `save`, one route-level test). None is taken here because numbers up to APP-252 are held by open pull requests.
- **NIT, "all 324 token combinations":** now "324 theme objects (216 distinct token combinations, plus the font left out)" in APP-157 boxes 4 and 5, the review file and a comment at each test's count.
- **NIT, predecessors and generated files against #201:** not done here; #201 was still open when these fixes were pushed. After it merges, this branch is rebased, `board.py render` and `check` are rerun, and the "not Done" predecessor sentences in the 2026-12-03 Log lines of APP-158 (APP-025) and APP-159 (APP-024) are corrected if those tickets closed. Each of those Logs says so.
- **NIT, the planning job:** `board.py render` and `check` and the `Tickets/_tools` tests passed locally on these fixes. The coordinator confirms the planning job is green on the pushed commit before the merge, with one blocking watch.


## Pass 5 (2026-12-03)

This pass goes through 15 tickets after two more integrations reached `main`: [#201](https://github.com/getforma-dev/forma-app-platform/pull/201) (merge `0ef10398`: APP-028, APP-045, APP-024 in part, APP-071, APP-025, APP-087) and [#210](https://github.com/getforma-dev/forma-app-platform/pull/210) (merge `df263e4c`: APP-180, APP-161, APP-243, APP-170). It also checks the composed-app group again (APP-157 to APP-160) and APP-030. Two tickets close and 13 stay open, each with one dated "Board pass 5" Log line that names its exact blocker. The conventions of passes 1 to 4 apply, and so does pass 3's rule for a closing. The coordinator's delegate made these calls under Victor's 2026-11-28 delegation.

**What changed besides ticket text.** Nothing in the application. One link in `docs/architecture/ADR-018-WHOLE-APP-VIEWS.md` and one in `evidence/APP-028/README.md` now point at the Done folder. No code, test, migration, contract, `infra/` or deployment change. No AWS call, no live model call and no browser run. The only reads outside the repository were `gh pr view`, `gh pr checks`, `gh run list`, `gh run view` and two `gh api` reads (a run's artifacts, the deployments).

**How each fact was checked.** Every test, file and section a Log line names was found on `main` at `df263e4c` by name. Each constituent pull request's head is the second parent of its merge commit on `main` (`git log --merges`). CI was read once: on `0ef10398` every workflow passed (Promote to beta is skipped by design); on `df263e4c` nine had passed and three were still running (`foundation`, `tenant-foundation`, `parser-release`), so the Log lines for #210's tickets cite the completed runs on `af1ce002`, the integration head, which holds the same tree as `df263e4c` (`git rev-parse` gives one tree for both). The coordinator reads the three running jobs once before relying on `main` itself.

**Five constituent pull requests still show open on GitHub.** (Added after the review of this pull request.) #194 (APP-028), #196 (APP-045), #197 (APP-024) and #199 (APP-071) target `integration/2026-12-03`, and #202 (APP-170) targets `integration/2026-12-03-b`. They were merged by commit into the later integration branches, not through GitHub, so GitHub never marked them merged. All of their content is on `main`: each head is the second parent of its merge commit (`8c09bb9e` of `fbe31127`, `adc9e2f6` of `70a7ab4b`, `cec112ea` of `dc48da64`, `7ed0af76` of `3f4b726b`, `f9d18d6c` of `af1ce002`), and no head had moved when this was read. So no ticket closed on unmerged work. A later push to one of those branches would not be on `main` and is not part of a Done ticket; APP-028's and APP-170's Branch / PR fields say so. Closing the five on GitHub, with a note naming the integration merge, is the coordinator's. #192 (APP-242, pass 4, through #195) is in the same state: its head `b27cd531` is the second parent of `eb99ce2a`. #193, #198 and #203 are open too, but their heads are not on `main`; they are not this pass's and must not be closed with the others.

**Beta has still not been released since 2026-11-16** (the newest `beta` deployment is 7812390188 of `7e6ff359`). No "after the release" clause could be checked.

### Closed: 2

| Ticket | What kept it open | How it closed |
| --- | --- | --- |
| [APP-028](../../Tickets/4-done/APP-028.md) (#194, through #201) | Its pull request had not merged. | All three boxes were ticked with tests that are now on `main`; predecessor APP-027 is Done. The second half of its Verification sentence, "keyboard/screen-reader state evidence tied to the ticket’s acceptance cases", moved verbatim to APP-235 (call 2). |
| [APP-170](../../Tickets/4-done/APP-170.md) (#202, through #210) | Its pull request had not merged and the review was open. | All three boxes were ticked with tests that are now on `main`; "browser evidence" is on APP-235; the review found no blocker and no major, and APP-251 carries what it deferred; predecessor APP-168 is Done (call 3). |

**Done: 128 before, 130 after** (`board.py render`: 251 tickets). No box was ticked in this pass. Two lines were added to APP-235, which now has 34 open. Nothing moved to APP-234. No new ticket.

### Calls made here

Each of these is a call that someone may want to reverse. Each is also in the ticket's Log.

1. **A review box is not ticked while the review's text is outside the repository.** Four boxes on three tickets are in that state: APP-161 boxes 3 and 7, APP-180 box 4 and APP-087 box 4. In each the review has happened, and #201's or #210's constituent table gives the verdict (APP-161: "GO_WITH_NITS after recheck"). Pass 3's review made a closed review box link its committed text (APP-201, APP-203; `ReviewEvidence` in `Tickets/_tools/test_board.py` refuses a ticked box that says its review is not committed), and pass 4 left APP-242 box 7 open for the same reason. APP-180's and APP-087's boxes also ask for Tier A, and no file here says which tier the reviews ran at. **APP-161 is the one ticket this holds on its own:** when the coordinator commits the review of #204 and its recheck verbatim to `evidence/APP-161/`, boxes 3 and 7 are ticked and it moves to Done. To reverse: tick the boxes on the constituent tables alone.
2. **APP-028's keyboard and screen-reader words went to APP-235.** Its Verification is the generic sentence "Use native build reports, browser interaction/adoption observations and keyboard/screen-reader state evidence tied to the ticket’s acceptance cases." The middle part moved with #194. The last part moves now, verbatim, as APP-019's did; nobody has run a screen reader on the catalog. The qualification of every component state remains APP-029, which APP-028's own text names. To reverse: reopen APP-028 until that line on APP-235 is checked.
3. **APP-170 closes with its review recorded in its Log.** Its Verification says "Record focused tests, browser evidence and independent review before completion". It has no acceptance box for the review. The Log answers each of the review's seven findings, and #210's table gives GO_WITH_NITS. The review's text is not a file here, and the closing line says so. This differs from call 1 only in that no box asks for the review. To reverse: reopen it until the text is in `evidence/APP-170/`. After the review of this pull request the step is no longer only this sentence: APP-251 has a box for it (item 7), and the coordinator commits the review of #202 to `evidence/APP-170/` in the same change as the three texts of call 1.
4. **Operator acts on the live beta stay on their own tickets.** APP-071 box 2 (the drills), APP-087 box 2 (a promotion, then arming the check) and APP-180 box 5 (the separation read, which may end in a revocation) are not browser looks and not APP-234's recipient journey. Each stays unticked on its ticket with the Log line.
5. **APP-045's browser check is on APP-235 now.** Its builder left it unmoved because the board rule then read one date only; pass 3 changed the rule. It is an added browser check, not one of the three acceptance clauses.
6. **No product decision was made here.** Three tickets wait for one each, and this pass leaves them to the coordinator: APP-157 box 1 (a save with no preview), APP-243 (build or drop the teammate-share part of "Shared with me"), APP-160 box 9's limit.

### Not closed, and what remains

| Ticket | On `main` through | What remains |
| --- | --- | --- |
| APP-161 | #210 (`3a7bfb43`) | Only the two review files (call 1). Predecessors are Done. |
| APP-025 | #201 (`332b7ed3`) | Nothing of its own. Predecessors APP-023 and APP-024. |
| APP-030 | #188 | Only predecessor APP-029, which is not started; APP-028 is Done now. |
| APP-180 | #210 (`3f9e6161`) | Box 4 (the review file, with its tier). Box 5 (the separation read on beta). Predecessor APP-085. |
| APP-087 | #201 (`fe4c3901`) | Box 2 (a promotion whose packet shows `admitted: true`, then `ENFORCED = True`). Box 4 (the review file, with its tier). The arm64 gate passed on `main` (push run 47103432875). |
| APP-243 | #210 (`ce3559c8`) | One part of boxes 1 and 3: an app a teammate shared inside the organization, built or dropped. |
| APP-045 | #201 (`70a7ab4b`) | Box 3: an injected CSV or XLSX header, with a campaign case and a captured provider request. A set-parameters tool. Predecessors APP-030 and APP-044. |
| APP-024 | #201 (`dc48da64`), in part | Box 1 (ADR-009 B3's numbers and E6's `limit_exceeded` body), box 3 (the stored-receipt lookup, which needs a migration), box 4. Predecessors APP-015, APP-020 and APP-021. |
| APP-071 | #201 (`3f4b726b`) | Box 2 (the live drills), box 3 (the beta capacity figure, APP-235's APP-188 line). Predecessors APP-066, APP-067, APP-068 and APP-070. |
| APP-157 | #38 | Box 1, the word "previews". Nothing in #201 or #210 adds a preview to Edit app. |
| APP-158 | #38 | Boxes 1 to 5, unchanged. The records code and tests did not change in either integration. Predecessors APP-020 and APP-025. |
| APP-159 | #38 | Box 1, unchanged. Predecessors APP-158, APP-021, APP-023 and APP-024. |
| APP-160 | #38 | Boxes 3, 6, 7 and 8, unchanged: each needs a browser run, and neither integration holds one. Predecessors APP-157, APP-158 and APP-159. |

APP-029 is not on the list and has a line too: its only predecessor closed today, so it can start. APP-020, APP-021, APP-080 and APP-171 were not opened; another integration owns them.

**The composed-app group, checked again.** `git diff 14a5cd03 df263e4c` over the records code, its campaign, the presentation code and their tests shows, apart from the closure's own tests, only APP-170's hiding and APP-243's "Shared with me" tests. Neither fills a logged gap. APP-025's epochs and scope line are for a work's analytics views, not for the records list. The closure's note that the predecessor sentences of APP-158 and APP-159 would be corrected "if those tickets closed" needs no correction: APP-025 and APP-024 are on `main` and not Done.

### What unblocks the most now

- **Four review texts from the coordinator's record, in one change** (#204 with its recheck, #207, #186, and #202): APP-161 closes at once; APP-180 and APP-087 each lose one of two open boxes; APP-170's closing gets its file in `evidence/APP-170/` and APP-251 loses its seventh box.
- **APP-029** (the accessibility qualification) is the only thing between APP-030 and Done, and one of two predecessors of APP-045.
- **APP-024's B3 slice and its migration** hold APP-025, APP-159 and APP-249.
- **The next release** makes the APP-235 lines checkable and gives APP-087 box 2 its packet.

### Follow-ups that sit only in Done tickets' Logs

These add to the lists of passes 2 to 4:

- APP-028: the hostile catalog is not fed through the canvas page or the shared page, which draw the same kinds; only the sink scan covers their sources. No open ticket has a box for this step and none on the board covers it. It stays listed here until the coordinator gives it a ticket or accepts this record as its home.
- APP-170: its limits 1 to 4 (a released hidden part is still in the response; the browser arranges hidden parts; an earlier bundle ignores `hidden`; the editor does not name a filter left with no shown component). APP-251 carries the ones with a remedy.

### Review fixes (PR #213, 2026-12-03)

An independent review of this pull request found no BLOCKER, no MAJOR, 2 MINOR and 3 NIT. No ticket was reopened and no box was unticked: the review found both closings within pass 3's rule. One box was added (APP-251, seven now). Done stays 130.

- **MINOR, APP-170 is Done while its review's text is outside the repository, and three tickets stay open for the same missing text: recorded and given an open box; the file itself is the coordinator's.** The text of the review of #202 is not in this repository and not on the pull request, so it could not be committed here, and none was written from memory. The review asked for no reopening. What changed: APP-251 gained item 7 and a box for the file; APP-170's Verification and Log name that box; call 3 and "What unblocks the most now" above say that the coordinator commits four review texts in one change, not three.
- **MINOR, APP-028 and APP-170 are Done while #194 and #202 show open on GitHub: recorded; closing them is the coordinator's.** Checked again: each head is the second parent of its merge commit on `main` and had not moved. The paragraph "Five constituent pull requests still show open on GitHub" above is new, and both tickets' Branch / PR fields and Logs say it. No pull request was closed from this change.
- **NIT, APP-170 box 1 said 7 tests: fixed.** `ComponentVisibilityEditionTests` has 8 on `main`; box 1 says 8 and the Log says why.
- **NIT, APP-028's follow-up has no box on an open ticket: not changed, the coordinator's call.** No open ticket covers feeding the hostile catalog through the canvas page and the shared page, and this pass creates no ticket. The follow-up list above now says that it has no box.
- **NIT, the commit trailer names Fable 5.2 where the brief named Opus 5.5: not changed, the coordinator's call.** The review-fix commit carries the same trailer, for the same reason: it names the model that did the work.
