# FND: Foundation

Released framework qualification, typed contracts and reproducible application structure.

| Order | Ticket | Phase | Sprint | Category | Priority | Size | Status | Depends on |
|---|---|---|---|---|---|---|---|---|
| 1 | [APP-001: Record the released Forma 3.2 baseline and amend design assumptions](../4-done/APP-001.md) | [PH01](../phases/PH01.md) | S01 | FND | P0 | M | Done | None |
| 2 | [APP-002: Freeze implementation contracts and unresolved decisions](../4-done/APP-002.md) | [PH01](../phases/PH01.md) | S01 | FND | P0 | M | Done | APP-001 |
| 7 | [APP-007: Scaffold reproducible browser/Rust workspace and one binary's role interfaces](../4-done/APP-007.md) | [PH01](../phases/PH01.md) | S02 | FND | P0 | L | Done | APP-001, APP-002 |
| 12 | [APP-010: Persist and admit a minimal typed definition and work binding](../4-done/APP-010.md) | [PH01](../phases/PH01.md) | S02 | FND | P0 | L | Done | APP-002, APP-008 |
| 85 | [APP-085: Close the definition and publication review residuals (APP-010 review)](../2-in-progress/APP-085.md) | [PH07](../phases/PH07.md) | S13 | FND | P2 | S | In progress | APP-010 |
| 091 | [APP-091: Pitch clone and join plan: canvas, planner and composer on the platform backbone](../4-done/APP-091.md) | [PH08](../phases/PH08.md) | S14 | FND | P0 | M | Done | APP-012, APP-074 |
| 097 | [APP-097: Post-November 2 revisit: land the pitch and close the deferred work](../4-done/APP-097.md) | [PH08](../phases/PH08.md) | S14 | FND | P0 | L | Done | APP-014, APP-084, APP-096 |
| 098 | [APP-098: Demo shortcuts register: every mock, hard-code and pitch limit behind GENUI_DEMO_MODE](../2-in-progress/APP-098.md) | [PH08](../phases/PH08.md) | S14 | FND | P0 | M | In progress | APP-091 |
| 105 | [APP-105: Ad hoc pitch work of 2026-10-30: deploy fixes, live operations, canvas additions and what remains](../0-backlog/APP-105.md) | [PH08](../phases/PH08.md) | S14 | FND | P0 | M | Backlog | APP-096, APP-099, APP-100, APP-101, APP-102, APP-103, APP-104 |
| 110 | [APP-110: Pitch scope ledger: what the demo ships, what is deferred, and what needs enterprise refinement](../0-backlog/APP-110.md) | [PH08](../phases/PH08.md) | S14 | FND | P0 | M | Backlog | APP-098, APP-105 |
| 113 | [APP-113: Code review of the pitch (2026-10-30): findings, fixes and deferrals](../0-backlog/APP-113.md) | [PH08](../phases/PH08.md) | S14 | FND | P0 | S | Backlog | APP-099, APP-100, APP-104, APP-107, APP-108 |
| 129 | [APP-129: Contract edition impl-2026-10-31.4: lock what the pitch ships (APP-107 amendment, authoring rules for new content, library)](../0-backlog/APP-129.md) | [PH08](../phases/PH08.md) | S14 | FND | P1 | S | Backlog | APP-107, APP-113 |
| 146 | [APP-140: Clean trial twin and panel accounts, with the sandbox kept off AWS](../4-done/APP-140.md) | [PH08](../phases/PH08.md) | S14 | FND | P0 | M | Done | APP-139 |
| 180 | [APP-180: Separate the drafter from the reviewer of an independently reviewed publication](../0-backlog/APP-180.md) | [PH07](../phases/PH07.md) | S13 | FND | P2 | S | Backlog | APP-085 |
| 182 | [APP-182: Require and record consent to the beta notice at invitation](../4-done/APP-182.md) | [PH09](../phases/PH09.md) | S15 | FND | P0 | M | Done | APP-181 |
| 184 | [APP-184: An app-wide daily cap on model calls, with a plain message](../4-done/APP-184.md) | [PH09](../phases/PH09.md) | S15 | FND | P0 | S | Done | APP-181 |
| 191 | [APP-191: Private entries and reviewer-only commands](../4-done/APP-191.md) | [PH09](../phases/PH09.md) | S15 | FND | P0 | L | Done | APP-181 |
| 193 | [APP-193: Spike: live interaction from general primitives](../4-done/APP-193.md) | [PH09](../phases/PH09.md) | S15 | FND | P2 | S | Done | APP-191 |
| 195 | [APP-195: Refresh herd: bounded waiting at the data pool and jittered live refreshes](../4-done/APP-195.md) | [PH09](../phases/PH09.md) | S15 | FND | P0 | M | Done | APP-181 |
| 198 | [APP-197: Catalog verification at most every 30 s per connection](../0-backlog/APP-197.md) | [PH09](../phases/PH09.md) | S15 | FND | P0 | M | Backlog | APP-195 |
| 199 | [APP-198: A stale record snapshot is never shown as "no access"](../4-done/APP-198.md) | [PH09](../phases/PH09.md) | S15 | FND | P1 | S | Done | APP-191 |
| 201 | [APP-199: Fewer transactions per read, and a server-advised refresh spread](../0-backlog/APP-199.md) | [PH09](../phases/PH09.md) | S15 | FND | P2 | M | Backlog | APP-191, APP-197 |
| 202 | [APP-200: Record snapshot capacity follows the query worker's admission](../4-done/APP-200.md) | [PH09](../phases/PH09.md) | S15 | FND | P1 | S | Done | APP-198 |
| 204 | [APP-202: Contract edition impl-2026-11-14.2: the participation grammar in both validators](../4-done/APP-202.md) | [PH09](../phases/PH09.md) | S15 | FND | P0 | M | Done | None |
| 205 | [APP-203: One entry per person per key, and "open while" guards with server time](../4-done/APP-203.md) | [PH09](../phases/PH09.md) | S15 | FND | P0 | L | Done | APP-202 |
| 206 | [APP-204: Countdown, and a ranking by person scored against a reviewer-only key list](../4-done/APP-204.md) | [PH09](../phases/PH09.md) | S15 | FND | P0 | M | Done | APP-202 |
| 207 | [APP-205: The reference picker in forms, and read-only stamped fields](../4-done/APP-205.md) | [PH09](../phases/PH09.md) | S15 | FND | P0 | S | Done | APP-202 |
| 210 | [APP-208: Multi-select fields (stretch): checkboxes with per-option counts](../4-done/APP-208.md) | [PH09](../phases/PH09.md) | S15 | FND | P2 | S | Done | APP-202, APP-203, APP-204, APP-205 |
| 213 | [APP-211: No misleading score for a viewer who cannot read the key; grading by name in the record chooser](../4-done/APP-211.md) | [PH09](../phases/PH09.md) | S15 | FND | P0 | S | Done | APP-204, APP-205 |
| 214 | [APP-213: A replacing entry keeps a reviewer's work; generated answer keys are private](../4-done/APP-213.md) | [PH09](../phases/PH09.md) | S15 | FND | P0 | S | Done | APP-203, APP-207 |
| 248 | [APP-236: Already graded: a distinct, plain refusal when a locked entry is changed](../0-backlog/APP-236.md) | [PH09](../phases/PH09.md) | S15 | FND | P1 | M | Backlog | APP-213 |
| 251 | [APP-242: Participation validation rules: matches rankings require one entry per creator; transition creates cannot write key fields](../0-backlog/APP-242.md) | [PH09](../phases/PH09.md) | S15 | FND | P1 | M | Backlog | APP-236 |
| 258 | [APP-252: Record the drafter on the definition revision and refuse a self-approval at publication](../0-backlog/APP-252.md) | [PH09](../phases/PH09.md) | S15 | FND | P2 | M | Backlog | APP-180, APP-222 |
