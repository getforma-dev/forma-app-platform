# APP-206: independent Tier A review (authorization)

- **Reviewer:** Fable, independent of the builder, 2026-12-02.
- **Verdict:** GO with nits. No blocker and no major finding. Acceptance item 4 of the ticket can be ticked.

## Source reviewed

- Code as it stands on `origin/main` at `9e5ccd77b6f3af1107d48216f39b3a933958c074`.
- APP-206's commits: `0fe9a072`, `ddfa8c2e`, `86ff3ef3` (branch `release/c-b4-approvers`), the evidence commit `5dd2b3f8`, merged into Release C at `6843db0f` and to main in PR #131 (`ffba79bd`), live on beta as `beta/20261114-ffba79b`.
- Ticket text from `origin/board/truth-2026-12-02` (`fcc4bb16`), `Tickets/3-in-review/APP-206.md`.
- Decision: [ADR-020](../../docs/architecture/ADR-020-PARTICIPATION-PRIMITIVES.md) §8 (candidate A), §14.5 and §17 items 16 to 21. Roles: [ADR-021](../../docs/architecture/ADR-021-ORGANIZATION-ROLES.md).
- Builder's record: [break-and-restore](break-and-restore-2026-11-14.md). Integration: [APP-209 integration](../APP-209/integration-2026-11-14.md), [release](../APP-209/release-2026-11-14.md).

The APP-206 logic has not changed since `86ff3ef3`. What changed underneath it is ADR-021 (`18961326`, `817555a7`, 2026-11-15): `reviewer_clause` and the `record_write` clause now exclude a member whose organization role is viewer. This review reads the code with that change in place.

## Scope

The approver step for a filer who cannot share:

- who can be reached, and under whose authority;
- that the step gives the filer no share authority they lack;
- the filer naming themselves; a revoked approver; organization roles (ADR-021);
- the race between the standing read and the action;
- what is recorded of each decision;
- that refusals look alike;
- whether each ticked acceptance item has real evidence.

Files read: `app/src/storage/sharing.rs` (`approver_standing`, `standing_in`, `share_work`, `members`), `app/src/storage/authorization.rs` (the clauses and `precheck`), `app/src/actions/resolve.rs`, `app/src/actions/routes.rs`, `app/src/mcp/tools.rs`, `app/src/slack/flows.rs`, `app/admin/src/canvas/actions.ts`, `app/src/sharing/mod.rs` (the `/share/add` route), the authority part of `genui_private.share_work` in `app/migrations/0024_private_entries_and_roles.sql`, and the APP-206 sections of the `actions`, `mcp` and `slack` campaigns.

## Method

Read the decision, then the code on main line by line, then the tests, then ran the tests that own the behavior. Nothing was edited, so the builder's break-and-restore was not repeated; its table was checked against the code instead (each guard it names exists where it says).

## Checks run

Scratch detached worktree at `9e5ccd77` (removed afterwards), local macOS, Docker 29.8.2, admin bundle built from the same tree.

| Check | Result |
| --- | --- |
| `cargo test --locked -p forma-app-platform --lib actions::tests::` | 10 passed, 1 ignored (the real-model smoke) |
| `... --lib mcp::tests::` | 14 passed |
| `... --lib slack::tests::` | 11 passed |
| `npx --prefix app/admin tsx --test app/admin/test/canvas-approvers.test.ts` | 5 passed |
| campaign `actions` | passed, 20 checks, 3 of them APP-206 (75 s) |
| campaign `mcp` | passed, 15 checks, 1 APP-206 (54 s) |
| campaign `slack` | passed, 12 checks, 1 APP-206 (86 s) |
| campaign `share-routes` | passed, 17 checks (72 s) |
| campaign `sharing` | passed, 12 checks (17 s) |
| campaign `private-entries` | passed, 60 checks (73 s) |
| campaign `org-roles` | passed, 10 checks (86 s) |
| CI at the release merge `ffba79bd` | Pitch campaigns run 43650778305 success; Tenant foundation qualification run 43650778219 success |
| CI at today's main `9e5ccd77` | Pitch campaigns run 47022560266 success; Tenant foundation still running when read |

The first start of the local run failed to compile because `app/admin/dist` did not exist in the fresh worktree. It was stopped, the bundle was built, and the whole run was started again; the results above are from that second run.

Not run: break-and-restore, any browser, any live model call.

## What holds

**Who can be reached.** `Workspace::approver_standing` (`sharing.rs:778-813`) is one read-only snapshot with no lock. It answers `reviewer` only when one statement finds the approver to be an active member with a live entitlement, with `discover`, with `record_read` on the work, and a reviewer by `reviewer_clause` (the app's owner, the work's unrevoked creator, a `record_review` holder, or any active member under a live organization-wide reviewer share). Otherwise it answers `shareable` only when the filer's own share standing offers a contributor share, and `unreachable` for everyone else. This is ADR-020 §8 as narrowed by §17.16.

**No share authority is lent.** The read writes nothing. `reviewer` and `unreachable` lead to no write on any path. `shareable` leads to the existing share, which judges the filer again twice: in Rust (`share_work`, `sharing.rs:328-407`: `record_read`, the member fence, `record_write` for a contributor) and in the definer (`0024`: unrevoked creator or `share_work` holder, with `run`, under the per-work advisory lock, copying only what the sharer holds). `share_work` is never copied. The campaigns prove it on rows: for every case of a filer without share authority, the counts of `app_permissions`, `work_permissions`, `work_shares` and `permission.granted` events are unchanged, on the canvas, MCP and Slack paths. With the MCP and Slack guards removed (the builder's breaks M2 and K1) the rows still did not change, because the definer refused.

**A forged standing does nothing.** The canvas shares only on the exact value `shareable` and the share route answers the uniform 404 for a filer without authority (`actions_campaign.rs:2658-2671`: two 404s, rows unchanged). MCP and Slack never read the held draft's standing; they judge again after the commit (`tools.rs:1197-1251`, `flows.rs:755-799`).

**The filer naming themselves.** Refused three times over: the members list leaves the caller out (`sharing.rs:276`), `approver_standing` answers `Denied` (`sharing.rs:786`), and `share_work` and its definer refuse a grantee who is the sharer. Ids are canonical lowercase UUIDs (`storage/mod.rs:179`), so the string comparison cannot be dodged by letter case. Deciding one's own record is a separate, older rule in storage (`commands.rs:911`), unchanged here.

**A revoked or outside approver.** The reviewer read requires an active membership in the scoped organization. A revoked member, a member of another organization and a never-member are `unreachable` for a filer who cannot share (campaign: `ROUTING_REVOKED`, `OUTSIDER`, `ROUTING_NOBODY`). For a filer who can share they are `shareable`, and the definer then refuses the inactive grantee, so nothing is granted and the standing does not reveal membership. Approvers come only from the active members list by name match; no route takes an approver id from a caller.

**Organization roles (ADR-021).** By reading: a viewer is never `reviewer` (`authorization.rs:959-961`), and a viewer filer is `Denied` because `record_write` carries `not_viewer` (`authorization.rs:821-833`); `/v1/act`, Slack's Confirm and MCP also gate on the role before this read. No APP-206 test names a viewer (finding 4).

**The race between the read and the action.** The read takes no lock, so it can be stale. Every stale outcome is safe:

- `reviewer` read, then the reviewer standing is revoked: nothing is written; the note is stale. On MCP and Slack the window is milliseconds; on the canvas it is the time the card waits (§17.19, accepted).
- `shareable` read, then the filer loses share authority, or the approver's membership ends: the definer judges under its lock and refuses; the filer reads "could not be shared" or "was refused".
- `shareable` read, then the approver becomes a reviewer: the share uses the additive mode, which never deletes a row, so nobody is demoted.
- `unreachable` read, then things improve: nothing is shared. Fails closed.

**Uniform refusals.** A filer who cannot write the work, a malformed id and the filer's own id all get `Denied` from the read (campaign asserts each). In `resolve` a `Denied` becomes the uniform not-found; a store failure fails the draft and never becomes a standing. A name match alone starts as `unreachable` (`resolve.rs:350`). The canvas treats a missing or unknown standing as `unreachable`.

**What is recorded.** Each share writes a `work_shares` row and a `permission.granted` event on the admission chain, in the definer. The record's own commit is on the audit chain. A `reviewer` or `unreachable` outcome writes nothing, by design (§14.5); see finding 3.

## Findings

No BLOCKER. No MAJOR.

1. **MINOR. `reviewer` means "can open", not "can decide".** `sharing.rs:795-800` uses the `record_read` clause only. Case, by reading (not run): a member shares their own work with everyone as viewer and names the app's owner as approver. The owner is a reviewer by the clause and opens the work through the organization-wide viewer share, so the standing is `reviewer` and nothing is shared. Before APP-206 the automatic contributor share gave her `record_write`. Now she sees the claim, but a decision needs `record_write` (`commands.rs:1314`, `:1445`) and is refused. It fails closed and widens nothing. Fix: record the choice as a §17 clarification; if an approver must be able to decide, add the `record_write` clause to the reviewer read so this approver falls to `shareable` for a filer who may share, and add the case to the campaign.
2. **MINOR. "Shared with X for approval" on a private list.** A contributor of an `own` list sees only their own entries, so a `shareable` approver who is not a reviewer cannot see the filed record. The campaign asserts exactly this (`actions_campaign.rs:2557-2560`). The same goes for an approver whose organization role is viewer. No authority effect; it is the APP-191 rule plus the automatic contributor share. Fix: add it to the builder's Limits and open a follow-up ticket (honest wording, or a decided and reviewed reviewer share on this path).
3. **MINOR. A `reviewer` or `unreachable` decision leaves no trace.** `action.drafted` logs only whether an approver was resolved (`routes.rs:698-711`); `slack.confirmed` logs no standing; only the MCP result carries it. Fix: one info-level log event per judged approver on the three paths (ids and standing, no labels), no chain write.
4. **MINOR. No test names a viewer on this path.** The ADR-021 behavior is correct by composition only. Fix: two lines in the actions campaign's storage matrix (a viewer approver under the organization-wide reviewer share is `unreachable` for Sam and `shareable` for Olive; a viewer filer is `Denied`).
5. **NIT. The disclosure statement predates ADR-021.** Under a live organization-wide reviewer share, `unreachable` now means "view-only or lapsed" for the named member, which `/admin` hides from ordinary members. One bit, about a member the filer named. Fix: one dated §17 line accepting it.
6. **NIT. Slack repeats the approver step on a replayed Confirm** (`flows.rs:755-799` is outside `fresh`; MCP guards with `first`, `tools.rs:1183`). So before APP-206 as well. The share only adds and the definer judges the filer each time. Fix: run it only on a fresh commit, in a follow-up.
7. **NIT. The unreachable note says "of this app"** where §17.16 reads "of this work". Optional wording.
8. **NIT. The positive share case does not assert the `permission.granted` event** (`actions_campaign.rs:2552-2556`). The `sharing` and `share-routes` campaigns own that proof and pass.
9. **NIT. Ticket item 2 says "the server recomputes it at commit".** True for MCP and Slack. On the canvas the share route judges the filer's own authority instead. The evidence file says it correctly.

Findings 1 to 4 can go in one batch or a follow-up ticket. None needs its own review cycle.

## Acceptance items

| Item | Ticked | Evidence found |
| --- | --- | --- |
| 1. Reviewer cases, the shareable case and the unreachable case, on the canvas path, MCP and Slack | yes | Real. `actions` campaign checks (storage matrix, canvas path, organization-wide reviewer share), `mcp` and `slack` campaign checks; all three pass on main today and passed in CI at `ffba79bd`. The canvas wording is proved by the node test with a stubbed `fetch`; no browser ran it (the builder says so). |
| 2. No path writes a grant for a filer without share authority; a forged standing is ignored | yes | Real. Rows-unchanged assertions in all three campaigns; forged draft gets two 404s; MCP and Slack judge again at the commit. Wording of the ticket line is loose (finding 9). |
| 3. The six campaigns stay green; "share was refused" never appears for a reviewer | yes | Real. The builder had not observed CI; this review found CI green at the merge commit and ran all six locally at today's main. The canvas test shows no request, and so no refusal wording, for a reviewer. |
| 4. Independent Tier A review finds no blocker; the file is in `evidence/APP-206/` | no | This file. No blocker found. |

## Limits of this review

- Read-only. No guard was broken and restored again; the builder's table stands on its own record.
- Findings 1 and 4 and the organization-role reading come from the code, not from a run.
- The share definers were Tier A reviewed under APP-192. Here only the authority part of `share_work` was read again.
- The canvas path in the campaign is an emulation of `shareWith` over HTTP; no browser ran.
- Beta itself was not inspected.

## Verdict

**GO with nits.** The step reaches only people who already review the work, or people the filer could share with anyway, and it lends the filer nothing. Nine findings: four minor, five nits, none blocking.
