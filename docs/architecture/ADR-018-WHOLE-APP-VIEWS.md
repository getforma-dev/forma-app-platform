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

## Amendment, 2026-12-03: published component visibility (APP-170)

Decided by Claude (Fable 5.2) under Victor's delegation of product and design calls of 2026-11-28, for [APP-170](../../Tickets/0-backlog/APP-170.md). Victor can reverse any item. The contract change is edition `impl-2026-12-03.2` ([ADR-002](ADR-002-CONTRACT-EDITION.md#edition-note-2026-12-03-impl-2026-12-032-app-170)).

**The question.** This ADR left published hiding to APP-170: how an owner hides a component for everyone, what happens to sections, buttons and dialogs that name it, and how that stays apart from the browser-local personal preference.

**The decisions.**

1. **Where it lives.** Hiding for everyone is part of the saved design: the definition's `presentation` gains `hidden`, a list of view IDs. It is saved by Save app design, through the same fenced adoption as a theme or a section change (owner only, exact work, presentation-only difference). Nothing is stored per member, per device or per recipient, so the same design reaches every device and every allowed recipient.
2. **Hidden is not removed.** A hidden component stays a view of the app, keeps its layout position and stays in its section. The contract refuses a design that takes it out instead. Showing it again is the same design without the ID, and the component returns with its records.
3. **What must stay reachable.** Something is always shown. A button always opens a shown component: a design cannot hide a button's target, for a dialog or a navigation button. To hide a form a button opens, the owner removes the button and places the form in a section. A record filter always narrows at least one shown component. These are the "required" components: a thing the page still shows may not depend on a thing the design hides.
4. **Sections.** A section whose components are all hidden is left out with its heading. A section with some hidden components shows the rest.
5. **Every surface.** The server projection applies the design for the member page, the canvas views (Open, Stack, Focus), the shared page and a connected app. It runs after the response has decided what it releases, takes hidden IDs out of the sections and buttons, and names only the released hidden components so the page leaves their parts out of view. A recipient is never told of a hidden component their share does not include.
6. **Not security.** Hiding grants nothing and removes no access. Authorization, the share's view list and the shared-data projection are decided first and never read `hidden`. The hidden form's command still runs for whoever was allowed to run it. The editor says so in plain words beside the control.
7. **Personal hiding stays personal.** "Hide in my views on this browser" is unchanged: member views only, this browser only, never in a publication request. It adds to the design and cannot show what the design hides.
8. **Forms and drafts.** A hidden part stays in the page, out of view, so an unsent form keeps what was typed and its idempotency key until it is shown again. A dialog whose component becomes hidden closes and keeps the form.
9. **Old versions.** A design without `hidden` means what it always meant, and every stored definition keeps its digest. A work pinned to an earlier publication shows every component until its owner saves a design that hides one. A browser still running an earlier bundle does not know the member and falls back to the default arrangement of what the response released until it reloads; it never shows more than the response released. Rolling the service back past the edition needs the read-only statement in `contracts/README.md` (Rollback) to return no row: no saved work and no app's newest publication is still on a design with `hidden`.
10. **A recipient left with nothing (added 2026-12-03 after the review of pull request #202).** "Something is always shown" (decision 3) is judged on the whole definition: admission cannot know what each response will release. Two admitted designs therefore leave one recipient with an empty page: the only shown view is a form, which a read-only member and every guest never receive; or a share's view list holds only hidden views. Nothing widens and the owner can undo both. The rule stays. The remedy is a plain line on the page when the design leaves a response with no shown component, and it is [APP-251](../../Tickets/0-backlog/APP-251.md)'s; until then such a recipient sees an empty page with no explanation.

**What was not chosen.**
- **A rule that one shown view must not be a form** (for decision 10). It would need another contract edition, it would refuse a form-only app that works for every member who may write, and it does not cover a share of hidden views, because a share picks its views after the design is saved.
- **Removing the component from its section or the layout.** The contract requires both references, and removal would not be recoverable from the design alone.
- **Hiding per recipient or per role.** That is an access rule, not presentation, and belongs to grants and shares.
- **Hiding the button with its target.** One meaning would then have two encodings (a hidden target with a button, and no button). The design removes the button instead.
- **Leaving hidden components out of the server response.** The response still carries a released hidden component's part, out of view. Not sending it would be tighter and is a later step; it changes what is queried and released on three routes, and hiding is not a security control.

**Limits.** The arrangement of sections, buttons and hidden parts is applied in the browser by the one presentation controller, as sections and buttons already were; a page read without scripts shows the released components in layout order. So a released hidden part is visible in the server's HTML: it shows until the controller runs, on a page without scripts, and in a tab still on an earlier bundle, whose parser refuses the unknown `hidden` member and drops the whole design until the tab reloads. Marking those parts hidden in the server's HTML, so the first paint already matches, is [APP-251](../../Tickets/0-backlog/APP-251.md)'s. Browser evidence on beta is APP-235's.
