# IAM: Identity and access

Authenticated principals, tenant boundaries and service authority.

| Order | Ticket | Phase | Sprint | Category | Priority | Size | Status | Depends on |
|---|---|---|---|---|---|---|---|---|
| 6 | [APP-006: Revalidate fAuth contract and integration prerequisites](../4-done/APP-006.md) | [PH01](../phases/PH01.md) | S01 | IAM | P0 | M | Done | APP-001 |
| 8 | [APP-008: Establish tenant-bearing schema, database roles and deny-by-default authorization](../4-done/APP-008.md) | [PH01](../phases/PH01.md) | S02 | IAM | P0 | L | Done | APP-007 |
| 9 | [APP-073: Establish bounded invite and trial admission with owner-issued codes](../4-done/APP-073.md) | [PH01](../phases/PH01.md) | S02 | IAM | P0 | L | Done | APP-008 |
| 10 | [APP-009: Implement fAuth-backed session lifecycle](../4-done/APP-009.md) | [PH01](../phases/PH01.md) | S02 | IAM | P0 | L | Done | APP-008, APP-073 |
| 11 | [APP-074: Qualify invite-only signup and public beta entry locally](../4-done/APP-074.md) | [PH01](../phases/PH01.md) | S02 | IAM | P0 | L | Done | APP-006, APP-009, APP-073 |
| 63 | [APP-060: Authenticate service calls with constrained role identities](../0-backlog/APP-060.md) | [PH05](../phases/PH05.md) | S11 | IAM | P0 | L | Backlog | APP-059 |
| 76 | [APP-075: Finish the managed qualification entry, image and supervisor](../4-done/APP-075.md) | [PH01](../phases/PH01.md) | S02 | IAM | P0 | L | Done | APP-008 |
| 77 | [APP-077: Package the operator image and tools](../4-done/APP-077.md) | [PH01](../phases/PH01.md) | S02 | IAM | P0 | L | Done | APP-008 |
| 78 | [APP-078: Prove tenant isolation and role bindings on managed RDS (managed qualification verdict)](../2-in-progress/APP-078.md) | [PH01](../phases/PH01.md) | S02 | IAM | P0 | L | In progress | APP-075, APP-077 |
| 80 | [APP-079: Hosted identity acceptance deferred from Phase 1](../9-blocked/APP-079.md) | [PH06](../phases/PH06.md) | S12 | IAM | P1 | L | Blocked | APP-076 |
| 82 | [APP-082: Prove route-level admission races and provider faults on the local public entry (deferred from APP-074)](../4-done/APP-082.md) | [PH07](../phases/PH07.md) | S13 | IAM | P1 | M | Done | APP-074 |
| 84 | [APP-084: Close the admission and provider review residuals (APP-073 reviews)](../4-done/APP-084.md) | [PH07](../phases/PH07.md) | S13 | IAM | P1 | M | Done | APP-073 |
| 117 | [APP-117: Readable organization addresses: sign-in alias (done), organization in every URL, subdomains](../0-backlog/APP-117.md) | [PH08](../phases/PH08.md) | S14 | IAM | P1 | L | Backlog | APP-096 |
| 162 | [APP-162: Workspace name/link entry and explicit switch on sign-in](../4-done/APP-162.md) | [PH08](../phases/PH08.md) | S14 | IAM | P0 | M | Done | APP-009 |
| 163 | [APP-163: Find my workspaces after verified email discovery](../9-blocked/APP-163.md) | [PH08](../phases/PH08.md) | S14 | IAM | P1 | L | Blocked | APP-162 |
| 164 | [APP-164: Authenticated workspace chooser and safe session switching](../0-backlog/APP-164.md) | [PH08](../phases/PH08.md) | S14 | IAM | P1 | L | Backlog | APP-162, APP-163 |
| 165 | [APP-165: Deliver workspace-aware membership and shared-app invitations](../0-backlog/APP-165.md) | [PH08](../phases/PH08.md) | S14 | IAM | P1 | M | Backlog | APP-162, APP-154 |
| 174 | [APP-174: Detach the Northstar management secret, rotate its key and clean up the invitation input secret](../9-blocked/APP-174.md) | [PH07](../phases/PH07.md) | S13 | IAM | P1 | S | Blocked | APP-084 |
| 227 | [APP-225: Organization roles, management and migration](../4-done/APP-225.md) | [PH09](../phases/PH09.md) | S15 | IAM | P1 | L | Done | APP-188 |
| 228 | [APP-226: Viewer read-only enforcement on every path](../4-done/APP-226.md) | [PH09](../phases/PH09.md) | S15 | IAM | P1 | M | Done | APP-225 |
| 229 | [APP-227: Beta notice v2 and the charter amendment: keep everyone by default](../0-backlog/APP-227.md) | [PH09](../phases/PH09.md) | S15 | IAM | P1 | S | Backlog | APP-223 |
| 231 | [APP-229: `extend-entitlement`: an audited, bulk, never-lowering operator extension](../0-backlog/APP-229.md) | [PH09](../phases/PH09.md) | S15 | IAM | P1 | M | Backlog | APP-225 |
| 232 | [APP-230: Per-member deletion on request (`erase-member`)](../0-backlog/APP-230.md) | [PH09](../phases/PH09.md) | S15 | IAM | P1 | L | Backlog | APP-212, APP-229 |
| 240 | [APP-238: "Sign out everywhere" also revokes the member's live guest shares](../0-backlog/APP-238.md) | [PH09](../phases/PH09.md) | S15 | IAM | P1 | S | Backlog | APP-215 |
| 242 | [APP-239: Membership length as plan data, a plan-length renewal, and a warning before a lapse](../0-backlog/APP-239.md) | [PH09](../phases/PH09.md) | S15 | IAM | P1 | M | Backlog | APP-222, APP-229 |
| 249 | [APP-240: Remove an erased member's guest identity (`genui_identity.accounts`)](../0-backlog/APP-240.md) | [PH09](../phases/PH09.md) | S15 | IAM | P2 | M | Backlog | APP-230 |
| 252 | [APP-246: Erase follow-ups outside the database: the note in task results and the invitation input secret's two puts](../0-backlog/APP-246.md) | [PH09](../phases/PH09.md) | S15 | IAM | P1 | S | Backlog | APP-230 |
