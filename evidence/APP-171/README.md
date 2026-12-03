# APP-171: App Card or desktop icon

Date 2026-12-03. Prepared by Claude, the coordinator's spike lane. Victor delegated product and design calls, so the decision below is the coordinator's. Victor still judges the looks himself: see the screenshots, and the APP-235 line.

## Decision: no-go. Keep the App Card.

We are not building the desktop icon presentation. The App Card stays the only entry point members see. No implementation ticket was filed.

The icon does work as an interaction. The browser run passed all 10 checks: one placement, the same frame, Focus, the new-tab page, and the keyboard, mouse and touch paths. We said no for these reasons:

1. **It saves almost no canvas space.** The icon takes 75% of the App Card's canvas area: 320×280 world px against 400×300. Three size floors cause this:
   - the page minimum of 320×280 (`app/admin/src/canvas/page.ts` `PAGE_MIN_WIDTH` and `PAGE_MIN_HEIGHT`);
   - the vendored canvas's item floor of 280×220 (`getItemState` in `app/admin/src/canvas-vendor/widget-canvas.ts`);
   - the item's 300 px minimum height (`createCanvasItem` `minHeight`, then `--widget-min-height`).

   The visible tile is only 128×100, so most of the item is empty. That empty space still blocks placement (`freeSpot`, `arrangeAppViews`), still takes taps, and carries the drag rail. In `screens/icon-phone.png` the rail floats over blank canvas. A real desktop icon grid would need those vendored floors changed (the APP-142 local changes). That is a bigger, riskier change than the presentation itself, and this ticket is P3.
2. **It shows less.** The App Card shows the app's description, what kind of parts it has (Metrics, Breakdown, Tables) and an Open app button. The icon shows only the title and a component count. The App Card already opens on double-click, so the icon adds no way in that the card lacks.
3. **On a phone it ends up nearly card-sized.** Touch has no hover, so the action row has to stay visible: Focus, Open page and Card. The icon then has nearly the same height as the card, without the card's explicit Open app button.
4. **It adds a choice.** A fourth view (Card, Icon, Browse, Open) would sit beside ADR-018's three whole-app views. The Library is already the compact list of apps.

**When to revisit.** If Victor prefers the icon after his look (APP-235), first open a ticket for a compact placement size in the canvas, i.e. lower item floors for one kind of placement. Then build the icon on top of the prototype below. Neither needs a schema change, and the icon stores nothing. If the no-go stands after his look, the coordinator lane removes the prototype in a small PR (the icon code in `app/admin/src/canvas/unite.ts`, its rules in `app/admin/src/styles/app-window.css`, the `labs` prop and `data-labs`, `labs()` in `app/src/query/canvas.rs`, the script and the two tests); the APP-235 line and APP-171's Log record that.

## Screenshots

These come from a scripted Playwright run on an owned dev stand. Victor compares them himself (APP-235).

| | App Card | Desktop icon |
| --- | --- | --- |
| Desktop 1440×900 | ![App Card, desktop](screens/card-desktop.png) | ![Icon, desktop](screens/icon-desktop.png) |
| Desktop, item only | ![App Card item](screens/card-desktop-item.png) | ![Icon item](screens/icon-desktop-item.png) |
| Desktop, keyboard | (Open app button focused, Enter opens) | ![Icon with keyboard focus on its actions](screens/icon-desktop-keyboard.png) |
| Phone 390×844, touch | ![App Card, phone](screens/card-phone.png) | ![Icon, phone](screens/icon-phone.png) |

| Measured ([browser.json](browser.json)) | App Card | Icon |
| --- | --- | --- |
| Desktop item, world px | 400×300 | 320×280 (the floors above) |
| Desktop visible tile, screen px | the whole card | 128×100 |
| Phone item, world px | 390×300 | 320×280 |
| Phone visible tile, screen px | the whole card | 132×103 |
| Icon area ÷ Card area | 1 | 0.75 |

## The prototype (dev only)

The prototype is in `app/admin/src/canvas/unite.ts` (`iconLab`, `renderIcon`, `restyle`) and `app/admin/src/styles/app-window.css`. The canvas page's `data-labs` text comes from `labs()` in `app/src/query/canvas.rs`.

- **Only on a dev stand.** `labs()` returns `"app-icons"` only in the `dev-stand` build, and only when `GENUI_DEV_APP_ICONS=1` is in the dev server's environment. The Dockerfile never enables `dev-stand`, so every release build renders `data-labs=""`. Members get no Icon choice. Two tests guard this: `icon_lab_is_absent_from_release_builds` (Rust) and `without the dev lab there is no Icon choice and Card mode is unchanged` (admin).
- **Same placement.** Icon is a way of drawing Card mode on the same frame, `setAppView(app, work, 'face')`: one canvas item, the same retained frame and component nodes, the same position, and the same per-work queue. Nothing is stored. The browser's saved layout keeps `mode: 'face'` and its existing keys, so after a reload the app shows as a Card again.
- **Same controls.** These reuse the window's own attributes and handlers:
  - Focus (`data-unite-focus`)
  - App settings (`data-edit-presentation`, only when the member may edit)
  - Share (`data-unite-share`, only when the member may share)
  - Open page, the same `/w/{app}/{work}` link with `target=_blank rel=noopener` as the window's Open in a new tab
  - Show as Card
- **Open and accessibility.** The icon is a native button named by the app's title. Its description is "On canvas · N components. Double-click or press Enter to open."
  - A mouse click selects it; a double-click opens.
  - Enter or Space opens (keyboard activation).
  - One touch tap opens.
  - Every way of opening leaves the app open in place on the same frame.
- **To see it live:** `GENUI_DEV_APP_ICONS=1 just dev -d` in your own checkout. Then press Icon in an app's view picker.

## Browser run

`PLAYWRIGHT_MODULE=<installed playwright 1.66 index.mjs> node app/scripts/app_icon_browser.mjs --origin=http://127.0.0.1:5301 --output=<dir>`. The script refuses ports 4001–4010 and 48xx.

The run was against this worktree's pitch stand (port base 5300, Diego, synthetic Northstar library). The stand was started with `GENUI_DEV_APP_ICONS=1 just dev -d` and stopped afterwards; its data volume was kept. The source was branch `spike/app-171-desktop-icons` on `origin/main` `14a5cd03` (PR #195 merged), with this change in the working tree. Installed Chrome ran headless with reduced motion.

[browser.json](browser.json) lists 10 passed checks, no page errors and no failure:

- **Desktop App Card, keyboard.** Focusing Open app and pressing Enter opens the same frame.
- **Choosing Icon.** One canvas item stays, with the same retained frame node and canvas position (64, 64).
- **Desktop icon, keyboard.** Focus moves to the icon. Tab reaches its actions, Shift+Tab comes back, and Enter opens the same frame in place.
- **Desktop icon, mouse.** One click only selects; a double-click opens.
- **Icon Focus.** It opens the whole-app sequence and returns to the same icon.
- **Icon Open page.** It opens `/w/{app}/{work}` in a new tab.
- **Show as Card.** It returns the frame to the App Card.
- **Phone icon, touch.** The actions show without hover, and one tap opens.
- **Phone icon, Open page.** It opens the member page in a new tab.
- **Phone App Card, touch.** Open app opens the same frame.

## Checks on this source

- `just check fmt admin clippy clippy-dev test http-smoke` passed every step, exit 0:
  - admin typecheck, then `npm test`: 430 passed, 0 failed. That includes the two new APP-171 controller tests.
  - strict admin build.
  - `cargo test`: 568 library tests passed, 44 ignored. That includes `icon_lab_is_absent_from_release_builds`, and the binary SSR test now also asserts that a member's canvas carries no `app-icons`.
- `just check py-qualification bash-n catalog py-app-scripts` passed every step. The operator's `dockerignore` allowlist test passed. No new file under `app/admin/src` or `app/src`. The new browser script sits beside the other `app/scripts/*_browser.mjs` runners, which are not image inputs.
- `just campaign canvas` passed, exit 0: `native_canvas_campaign` 1 passed, on a local Docker database.
- `python3 Tickets/_tools/board.py render && python3 Tickets/_tools/board.py check` passed, and the board's 14 unit tests passed.

## Limits

- This was a loopback dev stand with synthetic personas. It makes no claim about hosted sign-in, beta or the cloud. Nothing was deployed and no live model was called.
- The library app on this stand grants Diego neither settings nor share, so the browser shows three icon actions and the script asserts only that the first Tab lands on Focus app. The admin controller test covers the five-action case, where both are granted: it checks the five controls and their labels, checks that settings carries the window's `data-edit-presentation`, `data-app` and `data-work`, and clicks Share app on the icon, which calls the window's `openSharing` for that app and work. Settings is not clicked from the icon in any test.
- `frame.face` stays `icon` after the app is opened from the icon. Only the picker's Card button and Show as Card reset it, so another route back to Card mode (the Library's Card view through `place()`, or `setAppView(..., 'face', {preserveMode})`) draws the icon again. Dev-only; a built icon would reset it whenever the mode leaves Card.
- The Rust test `icon_lab_is_absent_from_release_builds` only shows the cfg shape (without `dev-stand`, `labs()` is a literal empty string); the dev-stand path with `GENUI_DEV_APP_ICONS=1` is covered only by the Playwright run. A built icon would test a pure `labs_for(dev, value)` both ways.
- The Library row reads "Card view" while the icon is shown. A built icon would need its own label there.
- The look is Victor's call (APP-235). This page records the coordinator's go/no-go only.
