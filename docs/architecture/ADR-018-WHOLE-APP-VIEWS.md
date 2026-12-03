# ADR-018: Whole apps, independent cards and presentation views

Status: Accepted by Victor's November 2 redesign request; frontend implementation underway.

An app is one saved work and one canvas object. Its App Card is the entry point; Stack and Open are alternate presentations of that same object. Focus temporarily presents its components. The standalone member page is `/w/{app}/{work}` and opens in a new tab. Sharing retains its authorized `/s` URL and existing invitation/access rules.

The Library has Apps, Widgets and Cards. Apps expose Add (App Card), Stack and Open, with whole-object Remove. Components inside an app remain part of that app and cannot be separately placed from the Library or removed from its expanded view. Legacy Fan Out/Spread commands cannot extract them. Only Open exposes resize. A component remains a trusted renderer with its existing query, record, form and receipt logic; no replacement backend is introduced.

One controller owns all component nodes of each exact app/work, serializes asynchronous placements and reuses one canvas frame. Switching views replaces the presentation instead of creating a second owner. Old united frames migrate to Open, same-work stacks to Stack and older loose component subsets to App Card. Authorized metadata is required before restoration. Transient failure retains references without rendering cached private content. Removal cancels pending placement and clears view placement, not saved data.

The existing `/v1/cards` inventory already distinguishes saved Shape cards and pinned Ask answers by their own card IDs. The Library Cards section also lists these artifacts, reusing their existing governed rendering and historical-answer labels. They are not inferred from, or reclassified as, their source app/work.

For saved works produced by Make a card/Keep data versus Make an app, the backend has no durable artifact-kind distinction. Do not infer one from title, slug or component count. Successful explicit Make a card and Keep data creation records exact app/work intent in member-scoped local storage. A reversible personal Library control permits classification of an existing whole work. Ambiguous works remain Apps. APP-169 owns durable classification and a later compatibility-reviewed cleanup of legacy placement. Cards may contain more than one internal renderer but remain atomic.

Published component hiding is not admitted by the existing schema. Optional personal hiding must say “Hide in my views on this browser”, store bounded IDs for an exact app/work and stay outside publication requests. It applies to local member views, not guest projection or grants. It is appearance, not authorization. APP-170 owns durable/published visibility, including action/dialog reachability. The current backend components and data model are retained. APP-171 evaluates an optional desktop icon view later.

The common app toolbar retains Focus, Edit and Share where authorized, Open page and Remove from canvas. Inner component remove/focus controls and redundant successful Ready badges are suppressed; loading, errors, stale state and receipts remain. An app's live behavior, generic actions and record forms continue using the existing controller and server routes.

APP-168 carries implementation and qualification. This decision supersedes older fan-out/per-app-subcard UX instructions without rewriting their historical evidence. Deployment is explicitly held for the redesign PR. Local qualification does not claim AWS release.

## Amendment, 2026-11-12: canvas fences are dropped

Decided by Claude (Opus 5.5) under Victor's delegation of 2026-11-12 ("Make your best judgement and answer for yourself based on the product and continue with tickets"), for [APP-177](../../Tickets/4-done/APP-177.md). Victor can reverse it.

**The question.**
- **What a fence is.** A fence is a labeled canvas region that items drop into and move with, and a double-click rolls it up.
- **History.** Fences were planned on 2026-10-30 in APP-104, beside stacks, and never built. The same APP-104 box already said `/arrange` covered arranging by app.
- **What would be left.** ADR-018 makes each app one canvas object whose components cannot be placed loose. A fence could therefore only group whole apps and widgets into named, member-made regions.
- **What has no equivalent today.** Nothing on the canvas gives members named groups. `/arrange` is an automatic tidy that places whole apps left to right and wraps them at the viewport edge (`arrangeAppViews`). Library categories are fixed and live in the pane. Folders hold files.

**The decision.** Fences are dropped. No code is written, and no fence entry is stored in the view layout.

**Why.**
- **The work is elsewhere.** The direction (`docs/planning/DIRECTION.md`) is the app as a page within a clean first-run trial. A first-run member has a handful of apps, so named canvas groups do not serve that journey.
- **The cost is high for its value.** A container region adds canvas surface, drag and roll-up interactions, and a browser QA cost, for a need no ticket or trial has shown.
- **The closest request is a bookmark, not a container.** It is APP-150 (2026-11-01): sections of the board a member can mark and return to. That stays in `docs/planning/LATER.md`.

**Reopening.** If trial members ask to group apps, a new ticket should start from APP-150's marked sections and decide whether a section also holds what is inside it. A container would be a labeled region of the view layout holding App Cards and widgets, presentation only. APP-177's "if kept" scope is the starting point.

## Amendment, 2026-12-03: the canvas leftovers of APP-104

Decided by Claude (Fable 5.2) for [APP-243](../../Tickets/0-backlog/APP-243.md), under Victor's 2026-11-28 instruction to make product and design calls and record them. Victor can reverse any of it.

**The question.** Three canvas items were planned on 2026-10-30 in APP-104, before this ADR, and never built: a "Shared with me" group, hover-scrub on stacks, and viewport-nearest loading. APP-243 asks that each be checked against whole-app views, then built or dropped. The fourth item it carries is the canvas performance harness (APP-098 DS-68).

**The decisions.**
- **Hover-scrub is built on the Browse view.** A stack of an app's parts is the Browse view now, so the scrub is a strip under its ‹ › row, one segment per component. Moving across it is a look and saves nothing; leaving puts back the component that was showing; a click keeps it. ‹ ›, ← and → remain the keyboard path, so the strip is not a focus stop. The look is held apart from the kept component (the one that is saved), so no save made during a hover can store it, a step by ← or → during a hover is the kept component and is not undone on leaving, and the component to come back to is known by its identity, not its place on the strip. A look reads nothing while the pointer moves: a loaded component shows what it holds, and one not yet loaded is read after the pointer rests on it for 200 ms; only a click or a step reads at once (review of PR #208, 2026-12-03). The older stacks of loose cards (`stacks.ts`) get no scrub: under this ADR an app's components are never loose, so those stacks are reached only by old saved layouts.
- **"Shared with me" is a Library category of references, and it lists link-shared apps.** It is drawn from the inventory the connected cards are already mounted from (`GET /v1/shared`), verified the same way. A row opens the app at its `/s/{share}` address; nothing is placed, copied or removed from the row. The rows keep the connected card's freshness rule (ADR-002's 5,000 ms display bound): an inventory names its apps for 4.9 s from the start of the request that read it, and offline, a hidden page, a failed read or a read that hangs lists nothing. A row is drawn only while that app's card is on the canvas and is not being removed, so "On canvas" is said of a card and not of the inventory alone (review of PR #208, 2026-12-03). This keeps this ADR's rule that sharing retains its authorized `/s` URL and its access rules.
- **Teammate shares are not in the group yet.** An app shared inside the organization (APP-192) arrives in the member's ordinary listing, and that listing does not say who owns a work. Telling "mine" from "shared with me" needs that fact from the server (a member-scoped read beside the listing, checked by the canvas campaign); the browser must not guess it. Until then such an app stays under "My apps" and its arrival notice keeps saying so. APP-243 keeps this as its open part.
- **Viewport-nearest loading is built in the run queue.** Two views still run at a time. A freed slot now goes to the waiting card nearest the viewport, read at that moment, so it follows a pan. No request is added or dropped, and authorization is unchanged. A waiting run that has been passed over eight times starts next whatever its distance, so the old order's guarantee that every run starts is kept, and the viewport is measured once per freed slot (review of PR #208, 2026-12-03).
- **The harness is a fixture in a real browser, not a job in CI.** It mounts 90 cards on the shipped canvas source with the shipped stylesheets and judges the earlier canvas's six pan, drag and zoom budgets. It needs no server. Running it needs an installed Playwright and Chrome, which the admin CI job does not have; CI runs the harness's own checks (budgets, verdict, fixture build). Putting the browser run in CI is a workflow change for a later ticket.

**Why.** Each item is built where the canvas now has its counterpart, with no new route, permission, storage or migration. The one part that would need new server behavior is named and left open, not approximated in the browser.
