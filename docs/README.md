# Docs

Every Markdown file under `docs/` is in the table below. Read this index before the rest of the tree.

**Current** is a maintained procedure or the live direction. **Reference** is an ADR or other decision record still in force, or a design brief. **Historical** is a dated pitch-era note, a superseded plan, a rehearsal or pitch script, or a dated audit. The pitch ended on 2026-11-04. `main` is the trunk ([ADR-019](architecture/ADR-019-MAIN-TRUNK-AND-RESERVATION-CAP.md)).

| Doc | Status | Use it for | Superseded by |
| --- | --- | --- | --- |
| [AGENTS.md](AGENTS.md) | Current | How to work in this folder, and which check covers a docs change. | |
| [DEVELOPMENT.md](DEVELOPMENT.md) | Current | Setup, local instances, checks and the path to beta. | |
| [README.md](README.md) | Current | This index. | |
| [architecture/ADR-001-RELEASED-BASELINE.md](architecture/ADR-001-RELEASED-BASELINE.md) | Reference | The published Forma 3.2.0 pin this app uses. | |
| [architecture/ADR-002-CONTRACT-EDITION.md](architecture/ADR-002-CONTRACT-EDITION.md) | Reference | Contract-edition rules and the five-second revocation bound. | |
| [architecture/ADR-003-PUBLIC-BETA-ACCESS.md](architecture/ADR-003-PUBLIC-BETA-ACCESS.md) | Reference | The public beta origin and invite-first admission. | |
| [architecture/ADR-004-TENANT-TRANSACTIONS.md](architecture/ADR-004-TENANT-TRANSACTIONS.md) | Reference | Tenant transactions, pool ownership and the foundation slices. | |
| [architecture/ADR-005-PHASE-1-SEQUENCING.md](architecture/ADR-005-PHASE-1-SEQUENCING.md) | Reference | How Phase 1 split local proof from hosted proof. | |
| [architecture/ADR-006-SIGNIN-AND-VERIFICATION-PENDING.md](architecture/ADR-006-SIGNIN-AND-VERIFICATION-PENDING.md) | Reference | Sign-in, the verification-pending state and resend. | |
| [architecture/ADR-007-PHASE-1-WRITE-AUTHORITY.md](architecture/ADR-007-PHASE-1-WRITE-AUTHORITY.md) | Reference | Phase 1 write authority, schema layout and query execution. | |
| [architecture/ADR-008-YC-DEMO-AND-BETA-MVP.md](architecture/ADR-008-YC-DEMO-AND-BETA-MVP.md) | Reference | The YC demo plus an invite-first beta, and which hosted checks moved later. | |
| [architecture/ADR-009-PHASE-2-DATA-PLANE.md](architecture/ADR-009-PHASE-2-DATA-PLANE.md) | Reference | The Phase 2 data plane, job authority and workspace presentation. Read it with its amendment record below. | |
| [architecture/ADR-009-AMENDMENTS.md](architecture/ADR-009-AMENDMENTS.md) | Reference | Dated amendments to ADR-009, kept outside the ADR because the contract lock hashes it: the job queue and worker authority fixes and the edition-two decisions (APP-088), the 2026-12-02 durable-jobs amendments J1–J12 (APP-015 design), and the 2026-12-03 rule that a plain count of a field counts its known values (D9.7, APP-021). | |
| [architecture/ADR-010-NOV-2-MVP-CUT.md](architecture/ADR-010-NOV-2-MVP-CUT.md) | Reference | The November 2 MVP cut. ADR-011 superseded only its MVP definition for that date. | |
| [architecture/ADR-011-NOV-2-EMERGENCY-PIVOT.md](architecture/ADR-011-NOV-2-EMERGENCY-PIVOT.md) | Reference | The pitch pivot and the later clean-trial amendment. | |
| [architecture/ADR-012-DEVELOPER-WORKFLOW.md](architecture/ADR-012-DEVELOPER-WORKFLOW.md) | Reference | One dev profile, one command front door and deploy recipes in Git. | |
| [architecture/ADR-013-REPOSITORY-AND-DELIVERY.md](architecture/ADR-013-REPOSITORY-AND-DELIVERY.md) | Reference | One clone, the root workspace and the delivery ladder. ADR-019 replaces the freeze of `main`. | |
| [architecture/ADR-014-LIVE-APP-SHARING.md](architecture/ADR-014-LIVE-APP-SHARING.md) | Reference | Named live app sharing without making the recipient an organization member. | |
| [architecture/ADR-015-COMPOSED-APP-PRESENTATION.md](architecture/ADR-015-COMPOSED-APP-PRESENTATION.md) | Reference | One composed app across canvas, page and shared view. | |
| [architecture/ADR-016-WORKSPACE-SIGNIN.md](architecture/ADR-016-WORKSPACE-SIGNIN.md) | Reference | Workspace entry and verified workspace discovery. | |
| [architecture/ADR-017-BETA-PROMOTION.md](architecture/ADR-017-BETA-PROMOTION.md) | Reference | One-approval promotion. ADR-019 moves the deploy branch to `main`. | |
| [architecture/ADR-018-WHOLE-APP-VIEWS.md](architecture/ADR-018-WHOLE-APP-VIEWS.md) | Reference | An app is one object. Card, stack and open are views. | |
| [architecture/ADR-019-MAIN-TRUNK-AND-RESERVATION-CAP.md](architecture/ADR-019-MAIN-TRUNK-AND-RESERVATION-CAP.md) | Reference | `main` is the trunk, and the reservation ceiling is $210 / $248 since the 2026-11-14 amendment (the real-user trial; $180 / $218 before). | |
| [architecture/ADR-020-PARTICIPATION-PRIMITIVES.md](architecture/ADR-020-PARTICIPATION-PRIMITIVES.md) | Reference | Release C: the participation primitives (countdown, one entry per person per key, open-while guards with server time, a reviewer-page leaderboard, approver routing, multi-select) in contract edition `impl-2026-11-14.2` with no migration; the build partition. | |
| [architecture/ADR-021-ORGANIZATION-ROLES.md](architecture/ADR-021-ORGANIZATION-ROLES.md) | Reference | Organization roles (owner, admin, manager, member, viewer) on every membership, migration 0025: the capability ceiling under the share roles, helpers as members with Reviewer, the last-owner rule, who changes roles, the `membership.role_changed` audit, how tiers will gate roles and seats. | |
| [architecture/CANVAS-WINDOWS.md](architecture/CANVAS-WINDOWS.md) | Reference | The app-window shell and file cards decided on 2026-11-02. | |
| [architecture/CSV-APP-DATA.md](architecture/CSV-APP-DATA.md) | Reference | Editable data in an app built from a spreadsheet. | |
| [architecture/DECISIONS.md](architecture/DECISIONS.md) | Reference | Implementation decisions from 2026-10-28. Product order is DIRECTION.md. | |
| [architecture/FORMA-BRAND.md](architecture/FORMA-BRAND.md) | Current | The platform visual identity. | |
| [architecture/FRAMEWORK-BASELINE.md](architecture/FRAMEWORK-BASELINE.md) | Reference | Released Forma 3.2 behavior this repository binds. | |
| [architecture/MODULE-MAP.md](architecture/MODULE-MAP.md) | Current | Rust module layers, allowed dependencies and known leaks. | |
| [architecture/PITCH-JOIN.md](architecture/PITCH-JOIN.md) | Historical | The APP-091 seam note for canvas, matcher and composer, read against an old pitch commit. | [MODULE-MAP.md](architecture/MODULE-MAP.md) |
| [architecture/SPREADSHEET-VIEWING.md](architecture/SPREADSHEET-VIEWING.md) | Reference | Limits for viewing a large spreadsheet. | |
| [architecture/THEME-ROLES.md](architecture/THEME-ROLES.md) | Reference | Shared color roles for the canvas, native pages, apps and widgets. | |
| [design-brief/README.md](design-brief/README.md) | Reference | Designer brief dated 2026-10-30 for the invite-first beta screens. | |
| [operations/CLASS-GUIDE.md](operations/CLASS-GUIDE.md) | Current | Victor's class-prep pack for the Nov 29–30 class: the composer words for each class app and their helper checks, the rehearsal script, the students' known-issues list, the code email and what to watch during the class. | |
| [operations/INCIDENT-RUNBOOK.md](operations/INCIDENT-RUNBOOK.md) | Current | What to do when the beta breaks, leaks or degrades (APP-071, 2026-12-03): severities S1–S4, the first ten minutes, the containment tools (deny-all first for exposure), one row per alarm of the three monitoring stacks with its first check, degraded provider, key, store and fAuth conditions, telling people, the incident record, and which procedures have been exercised. | |
| [operations/KEYS-MIGRATIONS-ASSETS.md](operations/KEYS-MIGRATIONS-ASSETS.md) | Current | Every credential the beta uses with where it lives and how to rotate it (none exercised yet), the migration path through a reviewed schema release, which client, asset and image versions run together, and the backup, restore and deletion procedures with their evidence (APP-071, 2026-12-03). | |
| [operations/LIMITS-AND-BUDGET.md](operations/LIMITS-AND-BUDGET.md) | Current | No availability promise, what runs, planned interruptions, measured and configured limits, the budget policy and its stops versus notices, and the known limitations (APP-071, 2026-12-03). | |
| [operations/LIVE-SHARING.md](operations/LIVE-SHARING.md) | Current | Private live sharing and the separate invitation broker. | |
| [operations/OWNERSHIP-AND-ESCALATION.md](operations/OWNERSHIP-AND-ESCALATION.md) | Current | Who owns the beta (Victor as the one operator, the operator agent, FormaStack for fAuth, the providers), the support addresses and what each aims for, the escalation path, the clause-1 coverage table and access requests (APP-071, 2026-12-03). | |
| [operations/RELEASE-H-CHECKLIST.md](operations/RELEASE-H-CHECKLIST.md) | Current | The operator checklist for release H (Dec 2–9): reconcile December, reserve January, renew the expiry to the Jan 15 stop, promote the schema release 25 → 26, extend the entitlements, and the Dec 12 items; with expected values, refusals and undo, and the live state read on 2026-12-02. | |
| [operations/TRIAL-RUNBOOK.md](operations/TRIAL-RUNBOOK.md) | Current | The real-user trial (Nov 29–30 class): releases A and B, renewals, codes and restarts, member removal, entitlement extension, deny-all, feedback, the restore drill, and deletion on request (the organization purge is documented but no longer planned). | |
| [pitch/README.md](pitch/README.md) | Current | Why `docs/pitch/` still holds live procedures, and which file is which. | |
| [pitch/BETA-PROMOTION.md](pitch/BETA-PROMOTION.md) | Current | The one-approval path from a merge on `main` to beta. | |
| [pitch/CANVAS-RULES.md](pitch/CANVAS-RULES.md) | Reference | Canvas grammar. ADR-018 and CANVAS-WINDOWS override the older component-placement rules. | |
| [pitch/CLEAN-TRIAL-DEPLOY.md](pitch/CLEAN-TRIAL-DEPLOY.md) | Current | Clean-profile operator procedure. Its November 2 status block is behind the sealed release. | |
| [pitch/CONNECTIONS.md](pitch/CONNECTIONS.md) | Reference | How a person, an agent and the model each connect. Its definitions point to pitch/GUIDE.md, which is Historical. | |
| [pitch/DEPLOY-RUNBOOK.md](pitch/DEPLOY-RUNBOOK.md) | Current | Operator steps for schema and infrastructure. Laptop mutation recipes are blocked after the promotion cutover. | |
| [pitch/GUIDE.md](pitch/GUIDE.md) | Historical | Pitch-build tour, including the Northstar sign-in alias and the demo highlights. | [DEVELOPMENT.md](DEVELOPMENT.md) |
| [pitch/PITCH-SCRIPT.md](pitch/PITCH-SCRIPT.md) | Historical | Spoken script for the investor demo. | [planning/first-run/RECORDING.md](planning/first-run/RECORDING.md) |
| [pitch/RECORDING.md](pitch/RECORDING.md) | Historical | Shot list for the seeded YC demo. | [planning/first-run/RECORDING.md](planning/first-run/RECORDING.md) |
| [pitch/REHEARSAL-2026-10-31.md](pitch/REHEARSAL-2026-10-31.md) | Historical | Rehearsal log for the 2026-10-31 pitch script pass. | |
| [pitch/RELEASES.md](pitch/RELEASES.md) | Current | Beta release log. Operator code appends a row here. | |
| [pitch/SCENARIOS.md](pitch/SCENARIOS.md) | Historical | Seeded two-window choreography for the concept-car rehearsal. | [planning/first-run/README.md](planning/first-run/README.md) |
| [pitch/SLACK-SETUP.md](pitch/SLACK-SETUP.md) | Current | Slack app secrets for local development and beta. The checkout path in the steps is the old clone name. | |
| [planning/APP-015-DURABLE-JOBS-DESIGN.md](planning/APP-015-DURABLE-JOBS-DESIGN.md) | Reference | The APP-015 design (2026-12-02): the job model, the migration spec, the Rust layout, how imports and the composer use it, qualification, build slices and risks. It amends ADR-009 D9.4 as J1–J12. | |
| [planning/APP-129-GAP-MATRIX.md](planning/APP-129-GAP-MATRIX.md) | Historical | Contract-gap read against one pitch commit. | |
| [planning/APP-135-CLEAN-CUSTOMER-AUDIT.md](planning/APP-135-CLEAN-CUSTOMER-AUDIT.md) | Historical | Dated clean-customer audit. | |
| [planning/APP-135-FILES-FOLDERS-AUDIT.md](planning/APP-135-FILES-FOLDERS-AUDIT.md) | Historical | Dated files-and-folders audit. | |
| [planning/APP-161-SLEEP-WAKE-DECISION.md](planning/APP-161-SLEEP-WAKE-DECISION.md) | Reference | The APP-161 spike (2026-12-03): what the shared service does while nobody uses it, with source references; the local idle and wake measurement; the decision to keep the shared runtime with the job as the unit and no sleeping app; the cold-start contract and its qualification cases; follow-ups APP-247–250. | |
| [planning/APP-232-PRODUCTION-MOVE-DECISION.md](planning/APP-232-PRODUCTION-MOVE-DECISION.md) | Current | The decision memo for what runs after the Jan 15, 2027 stop (2026-12-02): park, renew to Feb 15 or stand up production, with costs from the 2026-11-15 audit, the A18 cheaper equivalents, a recommendation, what Victor decides, and a draft ADR-013 amendment (not applied). | |
| [planning/CANVAS-PRODUCT-SHOWCASE.md](planning/CANVAS-PRODUCT-SHOWCASE.md) | Historical | How to replay the local Spend and Jacket showcase branch. | |
| [planning/CLASS-CONTINUATION-PLAN.md](planning/CLASS-CONTINUATION-PLAN.md) | Current | Victor's 2026-11-15 continuation decisions: members stay on a free plan after the class (deletion on request replaces the Dec 14 purge), the beta renews to Jan 15, 2027, the free-plan AI allowance; the findings in code, the notice v2 draft, the work before Nov 28, by Dec 12 and by Jan 15, the release order (G, H) and the open policy questions. Tickets APP-227 to APP-232. | |
| [planning/COMPOSED-APP-IMPLEMENTATION-2026-11-01.md](planning/COMPOSED-APP-IMPLEMENTATION-2026-11-01.md) | Historical | Implementation record for the composed-app release `9ee4a01`. | |
| [planning/CONTINUATION-2026-10-31.md](planning/CONTINUATION-2026-10-31.md) | Historical | October 31 continuation. It still calls `pivot/pitch-mvp` the trunk. | [architecture/ADR-019-MAIN-TRUNK-AND-RESERVATION-CAP.md](architecture/ADR-019-MAIN-TRUNK-AND-RESERVATION-CAP.md) |
| [planning/CROSS-TEAM-HANDOFF.md](planning/CROSS-TEAM-HANDOFF.md) | Current | Which team owns framework and fAuth gates. Statuses inside the table are not the live board. | |
| [planning/DECISIONS-AND-RISKS.md](planning/DECISIONS-AND-RISKS.md) | Historical | October preparation risks attached to upstream gates. | [planning/CROSS-TEAM-HANDOFF.md](planning/CROSS-TEAM-HANDOFF.md) |
| [planning/DEFERRED.md](planning/DEFERRED.md) | Reference | Candidate journeys that are not tickets until their trigger is met. | |
| [planning/DEV-WORKFLOW-INVENTORY.md](planning/DEV-WORKFLOW-INVENTORY.md) | Historical | Measured workflow inventory that ADR-012 decided. | [DEVELOPMENT.md](DEVELOPMENT.md) |
| [planning/DEVELOPMENT-DRY-RUN-2026-10-31.md](planning/DEVELOPMENT-DRY-RUN-2026-10-31.md) | Historical | Dry run of the developer guide on 2026-10-31. | |
| [planning/DIRECTION.md](planning/DIRECTION.md) | Current | The November 1 product direction and its ticket order (APP-145 onward). The current next slices are named in the root README (APP-163 to APP-165). | |
| [planning/EXISTING-WORK.md](planning/EXISTING-WORK.md) | Historical | Audit of nearby repositories on 2026-10-28. | |
| [planning/FOUNDER-NOTES-AUDIT-2026-10-31.md](planning/FOUNDER-NOTES-AUDIT-2026-10-31.md) | Historical | Audit of the approved handoff moves on 2026-10-31. | |
| [planning/HANDOFF-2026-12-03.md](planning/HANDOFF-2026-12-03.md) | Current | Where the 2026-12-02/03 overnight ticket program left the board, Victor's release-H steps, what is held until H deploys, the delegated decisions and what is left. | [BOARD-RESCOPE-2026-12-02.md](planning/BOARD-RESCOPE-2026-12-02.md) |
| [planning/LATER.md](planning/LATER.md) | Current | Work that stays behind the current slices. | |
| [planning/MVP-GAPS-2026-11-01.md](planning/MVP-GAPS-2026-11-01.md) | Historical | Gap-completion record from 2026-11-01, behind later releases. | |
| [planning/MVP-NOV-2-PLAN.md](planning/MVP-NOV-2-PLAN.md) | Historical | Day-by-day plan for the November 2 cut. | [planning/DIRECTION.md](planning/DIRECTION.md) |
| [planning/PHASE-1-EXECUTION-PLAN.md](planning/PHASE-1-EXECUTION-PLAN.md) | Historical | Execution checklist from 2026-10-29. It says nothing in it was implemented yet. | [planning/DIRECTION.md](planning/DIRECTION.md) |
| [planning/PHASE-2-EXECUTION-PLAN.md](planning/PHASE-2-EXECUTION-PLAN.md) | Historical | Phase 2 task plan. Phases 2–6 are not the current queue. | [planning/DIRECTION.md](planning/DIRECTION.md) |
| [planning/PHASE-2-HANDOFF.md](planning/PHASE-2-HANDOFF.md) | Historical | Transfer note from 2026-10-29. The ticket statuses in it are stale. | |
| [planning/PIVOT-REVIEW-2026-11-01.md](planning/PIVOT-REVIEW-2026-11-01.md) | Historical | Review snapshot from 2026-11-01. | [planning/DIRECTION.md](planning/DIRECTION.md) |
| [planning/POST-CLASS-FOLLOW-UPS.md](planning/POST-CLASS-FOLLOW-UPS.md) | Current | What is left for Victor's class and what we return to after it, with dates, owners and costs (2026-11-15). Its P1 purge is replaced by deletion on request; see the continuation plan. | |
| [planning/RELEASE-I-PLANS-AND-ALLOWANCES.md](planning/RELEASE-I-PLANS-AND-ALLOWANCES.md) | Current | The design of release I, the schema release after H (2026-12-02): migration 0027 for a durable AI usage ledger, per-organization allowances with the audited `set-allowance`, membership length as plan data, the free-plan switch as one operator task, and sign-out everywhere revoking guest shares (APP-222 part B, APP-231, APP-238, APP-239). A design; it authorizes no build or release. | |
| [planning/SAAS-PATTERNS-2026-11-15.md](planning/SAAS-PATTERNS-2026-11-15.md) | Current | Research: how mature workspace SaaS structures domains, landing, workspaces, invites and outside pages, compared with Forma Canvas, with a timed priority table and five open questions for Victor. | |
| [planning/QUALITY-GATES.md](planning/QUALITY-GATES.md) | Current | Phase checks, trials and what counts as evidence. | |
| [planning/ROADMAP.md](planning/ROADMAP.md) | Current | Phase map. Current work is DIRECTION.md, not the old first-ticket queue. | |
| [planning/SOURCE-GUIDE.md](planning/SOURCE-GUIDE.md) | Current | Reading order for the frozen design and which later text outranks it. Some sentences describe the repository before the application existed. | |
| [planning/START-HERE.md](planning/START-HERE.md) | Current | Pointer to AGENTS.md, the README, DEVELOPMENT.md and this index. | |
| [planning/TRIAL-25-READINESS.md](planning/TRIAL-25-READINESS.md) | Current | Approved plan for the real live test with 25 real people (APP-181 to APP-201), with the Release C amendment (APP-202 to APP-209). | |
| [planning/SYNTHETIC-ENVIRONMENT-COST.md](planning/SYNTHETIC-ENVIRONMENT-COST.md) | Historical | APP-007 cost estimate, including the retired $100 plan. | [architecture/ADR-019-MAIN-TRUNK-AND-RESERVATION-CAP.md](architecture/ADR-019-MAIN-TRUNK-AND-RESERVATION-CAP.md) |
| [planning/TRIAL-25-READINESS.md](planning/TRIAL-25-READINESS.md) | Current | Approved plan for the real live test with 25 real people (APP-181 to APP-194). | |
| [planning/SYNTHETIC-ENVIRONMENT.md](planning/SYNTHETIC-ENVIRONMENT.md) | Historical | APP-007 operating record. Its current-operator section is the 2026-10-28 $100 decision. | [architecture/ADR-019-MAIN-TRUNK-AND-RESERVATION-CAP.md](architecture/ADR-019-MAIN-TRUNK-AND-RESERVATION-CAP.md) |
| [planning/app-model/app.md](planning/app-model/app.md) | Reference | What an app is. Sentences marked proposed are not in the code yet. | |
| [planning/app-model/box.md](planning/app-model/box.md) | Reference | A box is the folder widget. Formation can produce an app. | |
| [planning/app-model/components.md](planning/app-model/components.md) | Reference | A component is one part of an admitted app, on the board and on the page. | |
| [planning/app-model/composed-app.md](planning/app-model/composed-app.md) | Reference | The composed-app experience decided from the 2026-11-01 screenshots. | |
| [planning/app-model/library-pane.md](planning/app-model/library-pane.md) | Reference | The four library tabs stay, with contextual Ask. | |
| [planning/app-model/widget.md](planning/app-model/widget.md) | Reference | What a widget is, and which kinds exist. | |
| [planning/first-run/README.md](planning/first-run/README.md) | Current | The clean first-run trial. The seeded choreography is not that trial. | |
| [planning/first-run/RECORDING.md](planning/first-run/RECORDING.md) | Current | Capture plan for the clean trial. It is not a completed rehearsal. | |
