# Vendored canvas runtime (ADR-011, APP-092)

Source: `getforma-dev/forma-genui-runtime` (Victor's own repository; its `package.json` is `private`, license `UNLICENSED`), commit `93c3871` ("fix: keep routing byte decoding lint-clean").

Copied unchanged from that commit:

- `src/canvas/*.ts` → this folder: the camera, world coordinates, pan/zoom, drag, focus/fit, navigator and keyboard navigation (`widget-canvas.ts`, `canvas-surface.ts`, `canvas-item.ts`, `keyboard-shortcuts.ts`, `widget-chrome*.ts`, `canvas-capacity.ts`, `runtime-adapter.ts`, `index.ts`).
- `styles/canvas.css` → `canvas.css` (built as `canvas-vendor.css`; themed by `../styles/canvas.css`).

Two changes: `widget-canvas.ts` gains one public method, `moveItemTo(item, x, y)` (the private `#moveItem` plus a navigator render), so the board can re-flow its default layout as results arrive; and `runtime-adapter.ts` imports `WidgetVirtualizationPolicy` from the local `contracts.ts` (a one-type excerpt of the runtime's `src/contracts.ts`) instead of `../contracts`.

APP-104 local changes in `widget-canvas.ts` (DS-10), each marked "Local change (APP-104)" in the code:

- `#moveItem` asks for a visibility pass through `#requestVisibilityUpdate`, so a batch of moves inside `deferDerivedUpdates` runs one pass, not one per item (the board's re-flow reads every size first, then writes).
- Figma's input mapping: a plain wheel or two-finger scroll pans (Shift: sideways), Ctrl/Cmd + wheel and a trackpad pinch zoom toward the cursor (never a plain wheel); a scrollable region inside an item keeps the wheel even at its edges (`scrollsNatively`). Space temporarily pans outside interactive controls and from the Move/Hand toolbar buttons; text entry and native control activation retain their keys.
- The hand tool: `setPanMode(on)` makes a primary drag anywhere pan (`is-hand-tool`), and suspends selection and dragging.
- Move uses an arrow cursor and primary background drags do not pan. Headers and noninteractive item surfaces move the whole mounted item, including components inserted after mount. Controls and scroll regions retain their native pointer behavior. Capture starts after the drag threshold so stationary double-clicks keep their target. Touch background drag and middle-button pan remain available.
- Hand/Space pan is captured before item controls, preserves selection and suppresses generated clicks. Cursor styling no longer hides scroll targets through pointer-event shielding. Space release restores the selected tool; an ongoing pan finishes on pointer release, cancellation or blur.
- Public `zoomAt(factor, x, y)`, `panBy(dx, dy)` and `cancelGestures()` (the pitch's pinch and zoom keys, `../canvas/controls.ts`).

APP-106 local changes in `widget-canvas.ts` (DS-10), each marked "Local change (APP-106)" in the code:

- `#normalizedPlacement` accepts a preferred width up to 1440 px (was 720), for the unite frame (1240 px); every card and widget asks for 680 px or less (only the placement skeleton, 760 px, now shows at its asked width).
- `#bindDragHandle` ignores a press unless the item it was bound for is still mounted and still holds the handle. A card's header is bound once per item that adopts it; after a unite frame, a break apart or the focus view moved the card, the stale binding of the old item would otherwise take the drag.

APP-142 local change in `widget-canvas.ts`, marked "Local change (APP-142)" in the code:

- Public `resizeItem(item, width, height)` writes one item's window size through the same placement path as a move, so a page can be dragged larger and smaller and the navigator stays in step. The page clamps the size. Widgets do not call it.

APP-151 local change in `widget-canvas.ts`, marked "Local change (APP-151)" in the code:

- A middle press released within 4 px and 300 ms (`isMiddleClick`, `MIDDLE_CLICK_MAX_MOVE_PX`, `MIDDLE_CLICK_MAX_MS`) calls the new `onMiddleClick(target, x, y)` option instead of being a stationary pan; the canvas opens focus from it (`../canvas/focus.ts`). A middle drag pans exactly as before, and a cancelled press is never a click.

APP-113 local change in `widget-canvas.ts` (DS-10), marked "Local change (APP-113)" in the code:

- `#bindItemDrag` gives each mounted item its own `AbortController` for its drag-handle listeners (pointer and keyboard), aborted by `removeItem`, `clearItems` and `dispose`. A card header re-adopted by a new item (stacks, unite, focus) no longer keeps one listener per earlier mount on the canvas-wide signal.

Not vendored: the runtime's Forma 2.x widget host (`src/forma`), its contracts, persistence and vector routing. The pitch canvas mounts only server-rendered cards (`../canvas/board.ts`); it has no runtime host, so the canvas runs with `NO_RUNTIME_ADAPTER`.

Design D10 (one native canvas island, geometry and keyboard from genui-runtime) is the decision this follows. The look and interaction of the page (`../styles/canvas.css`, `../canvas/app.tsx`) adapt Forma Generative UI's canvas workspace (`forma-generative-ui` at `a108203`, `client/css/shell.css` and `client/html/shell.html`): top bar, bottom dock with the intent bar, materialize motion, empty state; not its planner, widget host or widgets. Re-vendoring is a copy of the same files from a newer commit, recorded here.
