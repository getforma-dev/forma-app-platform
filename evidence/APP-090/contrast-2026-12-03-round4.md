# APP-090 contrast, review round 4, 2026-12-03

The round-3 recheck found text under 4.5:1 in `app/admin/src/styles/sharing.css` and `presentation-editor.css`: the rules for the sharing dialog's buttons, its danger button, its email field and selects, and the design editor's fields and buttons. At rest every one of them clears 4.5:1 (the [round-3 record](contrast-2026-12-02.md) has those ratios). Two states the round-3 test did not read take them under:

1. **Disabled.** The scripts disable these controls while they wait (the dialog freezes its form while it creates access, the editor while it saves, the Ask panel while it asks), and the editor disables a first "↑" and a sole "Remove". The sheets faded a disabled button with `opacity: .55` (`.6` in the Ask panel). Fields and selects had no opacity of their own, so the browser's own disabled look decided them.
2. **Placeholder.** The sharing dialog's email field and the Ask panel's question field show a placeholder, drawn in the browser's own color.

Measured, a disabled button over its ground before this round (text and background both blended at the opacity over the dialog behind them):

| Control | Rule | At rest | Disabled, before |
| --- | --- | --- | --- |
| Close, secondary buttons, #36443b on #fff | sharing.css `.share-close,.share-secondary,.share-danger` | 10.26:1 | 2.96:1 |
| Danger buttons, #973e3a on #fff | sharing.css `.share-danger` | 6.85:1 | 2.61:1 |
| Primary buttons, #fff on #293f34 | sharing.css `.share-primary` | 11.32:1 | 3.11:1 |
| Editor buttons, #1b201a on #fff | presentation-editor.css `.presentation-editor button` | 16.56:1 | 3.79:1 |
| Editor save, #fff on #263d16 | presentation-editor.css `.presentation-editor-save` | 11.92:1 | 3.22:1 |
| Dialog and editor fields and selects | sharing.css `.share-create input[type=email],.share-create select`, `.share-everyone-actions select`; presentation-editor.css `.presentation-editor input, textarea, select` | 11.32:1, 16.56:1 | the browser's own disabled look |
| Email and Ask placeholders | none | | the browser's own placeholder color |

## Product calls (the coordinator's delegate, recorded in the APP-090 Log)

- A disabled or busy control keeps its text at full strength. It shows its state with a dashed edge and the cursor, and the status line beside it says what is happening. This holds for every control in a native page (`.page`), the sharing dialog, the design editor and the Ask panel. No text color changed.
- An empty field's placeholder is drawn by the page: #5d6a61 in the sharing dialog and in the Ask panel outside an app (5.68:1 on #fff), and the app's muted color inside a composed app (#49576b on a light app, #b4c2d0 on a dark one; the role muted on a default app).

## After

Every disabled control draws its enabled colors, so its ratio is its at-rest ratio. Placeholders: #5d6a61 on #fff is 5.68:1. Inside a composed app the placeholder reads `--app-muted` on `--app-bg`, which the round-3 table already holds at 4.5:1 or more. The lowest text ratio of each region is unchanged from round 3: 6.71:1 inside a light or default app, 7.95:1 inside a dark app, 4.67:1 in the dialogs, 6.07:1 in the site footer.

## The guard

`app/admin/test/themes.test.ts`, the two text tests, now read each text in more states. Every text under a button, input, select or text area is also measured with that control disabled, at rest and under the pointer, whether or not a script disables it today. Every field the sources give a placeholder is also measured by its placeholder. The cascade now carries `opacity`: a text is blended through every opacity above it, and a disabled control with no opacity of its own fails as "takes the browser's own disabled look". A placeholder with no author `::placeholder` color and opacity fails as "draws the browser's own placeholder". The parser learned `:has()`, which error.css uses in a rule that sets an opacity.

- "the work page and the shared page draw every text at 4.5:1, light and dark": 36,612 measures (29,970 in round 3). On the sheets before this round it failed with 512 texts under 4.5:1. They were the dialog's and the editor's faded buttons, the Ask button, the shared page's buttons, every field and select left to the browser's disabled look, and the two placeholders. It passes after.
- "the other native pages draw every text at 4.5:1 for a light and a dark reader": 968 measures (926 in round 3). Before, it failed with 44. They were the buttons and fields of the sign-in, invite, pending, denied, workspace and record pages read disabled, all left to the browser's disabled look, and the record page's read-only select, which its TSX renders disabled. It passes after.
- `just check admin`: ok, 427/427 tests, typecheck, build. The built `app.css` and `sharing.css` carry the new rules.

## Not measured

- The ratios are computed from the style sheets and the pages' sources. No browser look was taken.
- Text selection colors and a select's open list.
- The canvas pages and the organization admin page are not on this ticket's list. The Ask panel's sheet is shared with the canvas, so the canvas's Ask button no longer fades while it waits. The canvas's own disabled rules outrank the new ones and are unchanged. The organization admin page is a `.page`, so its disabled controls now take the dashed edge at full strength too.
- A `filter: brightness(.96)` on an app button under the pointer is not modeled. That button's lowest ratio is 7.95:1.
