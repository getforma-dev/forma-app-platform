# APP-027 acceptance record

Date: 2026-12-02. Branch `feat/app-027-canvas-grouping`, from `main` at `94369e2f`. Ran on macOS (Darwin 25.1.0), Node v22.21.0, `@getforma/core` 3.2.0, esbuild and tsx from `app/admin/package-lock.json`. No server, database, model call or browser ran.

## What this ticket still needed

The board audit of 2026-12-02 found the canvas already had pan, zoom, drag, fit, a navigator, keyboard navigation, the pointer resize, the Card, Browse, Open and Focus views, and a layout kept per app in this browser. Three things were not built or not proven, and there was no acceptance record. Reading the code for them found two real gaps.

| Found | Before | Now |
| --- | --- | --- |
| A new app could land on another one | An app added with no spot named went to `x 64, y 64 + 420 × (apps on the canvas)`. An Open app is 680 tall, so the next app landed on it. After the first of two apps was taken off, the next one landed exactly on the one left. | It takes the first free place in reading order and keeps the usual gap (`freeSpot` in `app/admin/src/canvas/page.ts`, used by `unite.ts`). |
| Resize had no keyboard path | The resize corner was a button that only a pointer drag could use. | Arrow keys on the focused corner resize the app, 16 units a press and 64 with Shift, with the same limits and the same saved size as the drag. The new size is announced. |

## Decisions made here

Made by Claude under Victor's 2026-11-28 delegation of product and design calls. Victor can reverse any of them.

1. **"Group" means the whole app.** [ADR-018](../../docs/architecture/ADR-018-WHOLE-APP-VIEWS.md) makes an app one canvas object whose components cannot be placed apart, and its 2026-11-12 amendment dropped named, member-made groups (fences). So "group" in this ticket is that one object in its Card, Browse and Open views. No new grouping feature was built. The tests prove the one-object behavior in numbers.
2. **A new app takes the first free place in reading order**: the top row first, left to right, then the next row down, from the same corner, with the same gap and the same right edge as Arrange. Only when no spot is named and none is saved: a drop still goes where it is dropped, and a reload still restores the saved place.
3. **Keyboard resize uses the Move rail's steps** (16 units, 64 with Shift) on the resize corner, in Open view only, down to 320 by 280 and up to the window.
4. **What a reload restores**: each app's place, view (Card, Browse, Open), Open size and Browse position, and the camera. The Move or Hand tool and the selection start fresh, as they did before. The palette and light or dark choice were already kept and tested.
5. **Dropped premises** (from the audit): porting the donor prototype's code, and the 28,100 B route budget.

## Commands and results

| Command | Result |
| --- | --- |
| `just check admin py-qualification` | `admin`: typecheck clean, `# tests 359`, `# pass 359`, `# fail 0`, strict SSR build wrote the manifest. `py-qualification`: `Ran 16 tests`, `OK`. |
| `npx tsx --test test/canvas-acceptance.test.ts` (in `app/admin`) | `# tests 6`, `# pass 6`, `# fail 0`. |
| `npx tsx --test test/canvas-acceptance.test.ts` with the corner's pan switched off (review fix of 2026-12-02) | Test 3 fails: the corner is at `x 1780, y 1160` on screen instead of `1584, 944`. The other five pass. The source was then restored. |
| The same six tests with the old placement (`y = 64 + 420 × n`) put back and the corner keys switched off | Tests 1, 2, 3 and 5 fail (Travel at `y 484` instead of `792`; the keyboard run stays at 1240 by 680). Tests 4 and 6 pass. The source was then restored byte for byte. |

`main` had 353 admin tests; the six new ones are the difference.

## Each acceptance clause

The tests are in `app/admin/test/canvas-acceptance.test.ts`. They run the shipped canvas engine, whole-app controller, canvas keys, Focus view, app window and browser layout store. The DOM and `board.ts` are test doubles (see Limits).

### 1. "Pan/zoom/move/resize/group/fit/reset and adding a non-obscuring card operate on one real app/work layout with numeric geometry."

Test 1, *pan, zoom, move, resize, group, fit, reset and a non-obscuring add work on one app layout, in numbers*, on the app "Expenses" in a 1600 by 1000 window:

| Step | Geometry read back (x, y, width, height) |
| --- | --- |
| Add (Card view) | 64, 64, 400, 300 |
| Open | 64, 64, 1240, 680 |
| Move: drag the Move rail by (32, 64) | 96, 128, 1240, 680 |
| Resize: drag the corner by (−32, −64) | 96, 128, 1208, 616 |
| Group: Browse view, next component | 96, 128, 460, 620; one canvas item; component 2 of 3 on top |
| Open again | 96, 128, 1208, 616 |
| Pan: one wheel step down | camera moves (0, −64); the app does not move |
| Zoom in | zoom × 1.25; the middle of the window stays put; the app does not move |
| Fit | the app is wholly inside the window |
| Reset zoom | zoom 1 |
| Add "Travel" with no spot named | Travel at 64, 792, 400, 300, under Expenses and touching nothing (it was `y 484` before) |
| Reset layout | Expenses 64, 64, 1208, 616 (Open); Travel 64, 728, 400, 300 (Card) |

The saved layout holds the same numbers. Every component of the app is inside its one item in every view, and the old split entry point answers "Apps stay together."

Test 6, *a new app never lands on another one, wherever the others are*, checks `freeSpot` directly: the empty canvas, the take-one-off case, row wrap, items dragged far away, an app wider than the window, and 300 generated layouts in which the answer never comes within the gap of anything.

Earlier browser evidence for the parts that already existed: the APP-168 run of 2026-11-02 dragged, opened and browsed one whole app in Chrome ([report](../APP-168/app-views-2026-11-02/canvas-browser.json)).

### 2. "The equivalent task can be completed through keyboard navigation and a structured/focused view using the same underlying work state."

- Test 2, *the keyboard alone does the same task and ends on the same layout and saved state*: the same task with keys only. Enter on the canvas picks the app, `U` opens it, `M` then arrows move it, arrows on the corner resize it, Ctrl/Cmd + `G` browses it, an arrow key on the canvas pans, Ctrl/Cmd + `=` zooms, Shift + `1` fits, Shift + `0` resets. Every step's geometry, the final layout and the saved rows are equal to the pointer run's. It also checks what is announced ("Expenses is 1208 wide and 616 tall.") and the corner's name and hint.
- Test 3, *arrow keys on the resize corner resize an Open app, stop at its limits and never move it*. Grown to the window's size (1600 by 1000 from `x 64, y 64`), the canvas pans so the corner sits at 1584, 944 on screen, inside the window, and the app has not moved (review fix of 2026-12-02; without the pan the corner is at 1780, 1160).
- Test 4, *the Focus view walks the same components by keyboard, keeps a draft and leaves the layout alone*: `F` opens Focus from the Card view, ← and → walk the app's three components (the same nodes, with the receipt), a value typed in Focus is in the same field in Open view afterwards, the canvas behind is inert, Esc returns, and the app's place, size and the camera are unchanged.

This clause is carried to [APP-235](../../Tickets/0-backlog/APP-235.md). The tests show the handlers and state agree. They cannot show that a person can do it in a real browser on beta: the Tab order, a visible focus ring, and a screen reader's own output. No keyboard run in a browser exists for this ticket.

### 3. "Reload restores permitted personal layout and display settings."

- Test 5, *a reload restores the layout, the views and the camera, and only for apps the member may still open*: after the task, a new document, canvas and controllers over the same browser storage show the same places, sizes, views, Browse position and camera. A third load without Travel on the page draws nothing for it and keeps its saved place.
- Display settings: `test/themes.test.ts`, *canvas palette persists ordinary choices but demo mode neither reads nor writes them* (already on `main`).
- Earlier browser evidence: the APP-168 Chrome run of 2026-11-02 records "Reload restores one Open frame, without loose components." ([report](../APP-168/app-views-2026-11-02/canvas-browser.json)).

## Limits

- **Not a browser.** The DOM in the test is a small event-dispatching one. Layout sizes are the numbers the code writes, not a browser's. No new Playwright run was made: the machine had more than 100 compiler processes from other work and under 30 GB free, so a Rust build and a dev stand were not started.
- **`board.ts` is a double.** It needs the server page. The double hands over the real canvas and two app groups, saves as `saveSoon` does (the app views, then `saveCamera`, once idle), and "Reset layout" calls the real Arrange and fit. The board's own lines that save and restore the camera, and its nudge of a pointer-made selection, are not run by these tests.
- **`just campaign canvas` was not run locally** for the same reason. It tests the server's canvas route, which this change does not touch. CI runs it on the pull request.
- **No manual screen-reader pass.**
- **Moving several selected items together** by dragging one of them is not built and is not what ADR-018 means by a group. Arrow keys already move a pointer-made selection together.
- **The first-free-place add has not been seen in a browser** (review of 2026-12-02). It reads the real height of what is on the canvas (`offsetHeight` in `takenBoxes` and `placeClear`), and the test's DOM gives the heights the code wrote. The APP-168 Chrome run covers drag, open, browse and reload only. Clause 1 is ticked on the test; the hint beside the APP-027 line on [APP-235](../../Tickets/0-backlog/APP-235.md) now asks Victor to add a second app while one is open and see that it lands clear of it. No dev stand was started for a scripted run: the disk had 25 GB free and other builds were running.
- **Clear of the others only when added.** A Card in a free place that is then opened grows where it is (400 by 300 to 1240 by 680) and can cover its neighbours. That was so before this ticket, and the clause asks for a non-obscuring add. Arrange puts everything clear again.
- **A remembered app with no saved place** (old saved data only) still restores at `x 64, y 64 + 420 × its row` in `restoreAppViews`, and it goes in as a restore, so it does not look for a free place and can land on an Open app. Not changed here; it is a follow-up in the ticket Log.
- **Widgets and notes keep their own placement rules.** The first-free-place rule is for apps; it does avoid widgets and notes that are already there.
