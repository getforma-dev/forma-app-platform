# APP-090 contrast, review round 5, 2026-12-03

This record corrects the [round-4 record](contrast-2026-12-03-round4.md), which is left as it was. Round 4's section "The guard" said: "Every field the sources give a placeholder is also measured by its placeholder." That was not true. The review of round 4 was right.

## What the round-4 test did not read

The test "the other native pages draw every text at 4.5:1 for a light and a dark reader" builds each page's tree from its TSX (`pageOf` in `app/admin/test/themes.test.ts`). It followed JSX elements only. An element written as an `h('tag', props, ...children)` call inside a JSX expression was not visited, so the parent was marked as holding text and the element itself was never measured:

- `/signin`: the workspace field, `h('input', { ..., placeholder: 'Workspace name or sign-in link' })` (`app/admin/src/signin/app.tsx`). Neither its typed text nor its placeholder was measured. No author `::placeholder` rule reached it, so it drew the browser's own placeholder color (Firefox draws it at 0.54 opacity of the text color).
- `/record`: each field's label and its hint, `h('label', ..., h('span', { class: 'muted' }, row.options))`, the text field `h('input', ...)`, and the record table's rows `h('tr', null, h('th', ...), h('td', ...), h('td', { class: 'muted' }, ...))` (`app/admin/src/record/app.tsx`).

The work page's `h('input', ...)` (`app/admin/src/work/app.tsx`, the document field's text box) was already measured: that page's outline in the test is written by hand and holds `div.document-field > label > input[type=text]`.

## Fix

- The test: `pageOf` treats an `h('tag', ...)` call as an element. An expression that holds one is walked, and each child argument of the call is read: words or a value mark text, a nested `h()` call becomes a child element. An `h()` call whose tag is computed fails the test. The test also asserts that the sign-in field and the record page's `th`, `td`, `td.muted`, label, label hint and text field are read.
- On the sheets before this round the test failed with 4 misses, all "`/signin` ... `input#signin-workspace` (placeholder) draws the browser's own placeholder" (light and dark reader, enabled and disabled).
- Product call (the coordinator's delegate, recorded in the APP-090 Log): a native page draws an empty field's placeholder in its muted color, at full opacity: `.page input::placeholder, .page textarea::placeholder { color: var(--muted); opacity: 1; }` in `app/admin/src/styles/app.css`. The dialog's, the Ask panel's and a composed app's own placeholder rules come later in the bundle with the same specificity, so they still decide those fields.

## After

| Text | Light reader | Dark reader |
| --- | --- | --- |
| Sign-in field placeholder, `--muted` on `--forma-surface` (enabled and disabled) | 6.86:1 | 8.31:1 |
| Record label hint `label > span.muted`, record table `td`, `td.muted` | 15.42:1 | 15.43:1 |

The record hints and the table's kind column carry the class `muted`, but no rule in the sheets the record page loads colors `.muted`, so they draw the page's text color. That is what the browser draws too.

- "the other native pages draw every text at 4.5:1 for a light and a dark reader": 984 measures (968 in round 4). It passes.
- "the work page and the shared page draw every text at 4.5:1, light and dark": its outline is unchanged, and it passes.
- `just check admin`: ok, 428/428 tests, typecheck, build. The built `app.css` carries the new placeholder rule.

## The busy Ask button

Round 4's product call said a disabled or busy control "shows its state with a dashed edge and the cursor". The Ask button has `border: 0`, so a dashed border style drew nothing. On touch screens there is no cursor either, so a busy Ask button looked like an enabled one. Now a busy Ask button draws `outline: 1px dashed currentColor; outline-offset: -4px`, a dashed line inside its edge in its own text color (#fff on #263e30 outside an app, so 4.5:1 or more wherever the button's text clears it). A busy Ask field dashes its border (`ask.css`). A new test, "the borderless Ask button shows its busy state with a dashed line", checks the rule.

## WebKit's disabled field text

WebKit (Safari, iOS) gives a disabled field its own text treatment: `-webkit-text-fill-color` and an opacity. The author's `opacity: 1` already overrides the opacity. Every disabled rule from round 4 now also sets `-webkit-text-fill-color: currentColor` (`app.css` `.page`, `sharing.css`, `presentation-editor.css`, `ask.css`), so the text draws the author's color.

## Not measured

- No browser look was taken. The ratios are computed from the style sheets and the pages' sources.
- WebKit's own disabled field treatment is countered by the rules above but is not modeled by the test. The test assumes the author's color and opacity win, as they do in Chrome and Firefox.
- Text selection colors, a select's open list, and the hover `filter: brightness(.96)` on app buttons, as in round 4.
- The Ask button's dashed outline is checked by its rule, not by a ratio.
