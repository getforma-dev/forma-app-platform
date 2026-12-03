# Independent review of the composed-app code on main, 2026-12-03

**Verdict: GO_WITH_NITS.** No blocker and no major finding. Three minor findings and four nits, none of which gives anyone a right they should not have.

- **Reviewer:** Claude (Fable 5.2). The composed-app code was written by Codex (PR #38, merged as `d10cf899`, live since `9ee4a01`) and extended by later releases. The reviewer wrote none of it. The reviewer did write the focused tests listed under "Tests added with this review", in the same pull request as this file.
- **Tree:** `main` at `14a5cd03` (the merge of PR #195). Line numbers below are at that commit.
- **Asked by:** APP-155 box 6, APP-160 box 9, and the Verification sections of APP-156, APP-157 and APP-159.
- **Tier:** this is the independent Tier A review the tickets ask for. It found no blocker or major, so no fix and re-check round follows; the minor findings are follow-ups.
- **The four questions:** who may make a button do something; who may read record lists and summaries, as a member and as a guest; whether an appearance token can give a right; whether refusals are uniform.

## How this was reviewed

Read in full: `app/src/composer/presentation.rs`, `app/src/storage/work_presentation.rs`, `app/src/storage/work_presentation_checks.rs`, `app/src/query/record_routes.rs`, `app/src/storage/record_components.rs` (to line 520), `app/src/storage/shared_reads.rs` (`guest_work_reads`, `guest_run_query`), `app/admin/src/presentation/presentation.ts`, and the presentation grammar in `app/src/admission/validate.rs` (1086–1215 and 2771–2830).

Read in part: `app/src/sharing/live.rs` (the router, `shared_app`, `guest_document`, `guest_view`, `record_components`, `authority`), `app/src/storage/shared_access.rs` (`check_guest`, the live clause, `resolve_guest_access`), `app/src/storage/authorization.rs` (the `edit_definition` branch and `not_viewer`), the three call sites of `presentation::project` (`query/page.rs:762`, `query/canvas.rs:1638`, `sharing/live.rs:734`), `app/src/query/routes.rs` (`storage_refusal`), `app/src/http/mod.rs` (the refusal helpers), `app/admin/src/record-components/controller.ts` (the request generation and filter epoch) and `app/admin/src/styles/presentation.css` (the tokens).

Not read: the result and receipt validation in `app/src/query/record_components.rs` (its tests were run), `app/runtime/record_engine.py` (its tests were run), the record-component grammar in `validate.rs` (1446–1700), and the Edit app dialog beyond its request builder. No browser was driven, nothing was checked on the hosted beta, and no screen reader was used.

## 1. Button actions

An action is data: an id, a label of 1 to 80 characters, one of two behaviors (`navigate`, `dialog`) and the id of a component of the same definition (`validate.rs:1183–1197`). Admission refuses an unknown key, an unknown behavior, an unknown target, two actions with one id, two actions of one behavior on one target, and a ninth action (`validate.rs:1099–1127`, `2771–2830`). A target is an id in the definition's own grammar, so it cannot name a URL, a script, another work or another app.

The server never runs an action. There is no action endpoint. In the browser an action moves an already released component into a dialog, or scrolls to it (`presentation.ts:200–242`). A button whose id is not in the released definition does nothing (`presentation.ts:203–205`), and an action whose target is not on the page gets no button and is never bound to another component (`presentation.ts:134–136`).

What a reader is released decides which actions they get:

- A member gets every action, except that the actions of forms are removed when the member cannot write (`page.rs:762–770`, `canvas.rs:1638–1646`).
- A guest gets only actions whose target is in the share's pinned views and is not a form (`live.rs:734–742`). The removed actions leave no id, label or target in the released JSON (`presentation.rs:60–62`).

Opening a form submits nothing. Submit goes to the ordinary audited command route, which a guest cannot reach: a guest has no member session, and `guest_work_reads` clears every command and every writable field before the page is built (`shared_reads.rs:87–94`).

Saving a design (`POST /v1/work/{app}/{work}/presentation`) is the one write. It needs a same-origin request, a member session, the member write limit, and then three things read in one fenced transaction: the caller owns the app, the publication's policy is and still is `owner_publish`, and the caller holds `edit_definition` (`work_presentation.rs:72–73`). The whole definition is admitted again before any draft is written (`presentation.rs:259` comes before `:267`), so a bad design leaves no partial save. Adoption checks the same authority again under a row lock, compares the stored content of both publications with the presentation removed, and refuses any other difference (`work_presentation.rs:107–132`).

## 2. Record lists and summaries

**Members.** `record_components` needs `record_read` on the exact work, reads every input under the member's own row rule in one `REPEATABLE READ` snapshot, and refuses before reading rows when the population is over 2,000 rows or 512 KiB (`record_components.rs:275–306`, `449–458`). After the engine runs, `release_record_components` checks `record_read` again and checks that the publication, digest, work version and policy epoch are unchanged; it runs even when the engine failed (`record_routes.rs:147–154`, `record_components.rs:332–363`). A run made for one member cannot be released by another (`record_components.rs:337–340`).

**Guests.** `resolve_guest_access` comes before the filter body is read (`live.rs:825–833`). `check_guest` binds the account, its epoch and session, the share's version, the sponsor and every pin (`shared_access.rs:301–304`). Capture then requires that the pins match the work, that every record component is one of the share's views, and that every collection read is one of the share's collections (`record_components.rs:398–410`, `441–443`). If any of these fails the guest gets the uniform 404 and no partial page. Release runs `check_guest` again (`record_components.rs:364–371`). The receipt names the guest's account and share, never the owner (`record_components.rs:140–149`). A guest sees the neutral handle for every creator, not a member's name (`record_components.rs:258–260`).

**Filters.** The filter body is closed and bounded and names no work, collection or source (`record_routes.rs:93–132`). It cannot widen what is read; it is applied by the confined engine to rows the caller was already allowed to read.

**The lease.** The authority poll never starts a data query and has its own 2 second limit (`live.rs:842–863`), so a slow summary cannot keep shared content on the screen.

## 3. Appearance tokens

A theme is four tokens from four closed lists: 3 modes, 9 accents, 4 densities, 2 fonts (`validate.rs:1128–1164`). Any other value, any extra key, and any string that looks like CSS or a URL refuses the whole definition. The browser checks the same lists again and treats anything else as no theme (`presentation.ts:54–58`). The tokens become four `data-app-*` attributes (`presentation.ts:72–73`); the colors themselves are in the product's own stylesheet.

Nothing that decides a right reads a token. `project` filters sections and actions by the released ids and copies the tokens through (`presentation.rs:48–62`, `74–91`). Adoption proves that a new publication differs from the old one only in `presentation` (`work_presentation.rs:132`), so a theme change cannot carry a change to data, commands or bindings. The new tests run 324 theme objects (216 distinct token combinations, plus the font left out) through admission and projection and through the browser dispatcher: the actions, sections and data content are the same every time, and losing authority clears the header and an open dialog every time.

One product gap, not a code defect: the Edit app dialog has no preview. It has a Save button only. The one preview in the product is the browser-local Shape theme, which applies only while the app has no published design (`presentation.ts:63–71`). APP-157's first acceptance clause asks for "previews and explicitly saves", so that box stays open.

## 4. Uniform refusals

`Error::Denied` is the uniform `404 not_found` everywhere in this code (`routes.rs:314–322`, `presentation.rs:163`, `:248`, `:295`). On the presentation route an unknown work, a foreign work, a work the member cannot read and a work the member can read but not edit all answer the same 404. The 409 `version_conflict` and the 422 `invalid_presentation` after admission are reachable only by a caller who already passed the edit check.

For a guest, a revoked, expired, wrong-account, paused or never-existing share is one `Denied` from `resolve_guest_access`, and so one 404 on the JSON routes. The anonymous page stays the neutral sign-in page with no content (`live.rs:584–611`).

A failed record computation is never a refusal that looks like data: the component is shown as `failed` with a message and no number (`record_routes.rs:189–221`, `225–230`).

## 5. Concurrency and contract drift

These are the other two subjects a Tier A review covers ([quality gates](../../docs/planning/QUALITY-GATES.md)).

**Concurrency.** Adoption locks the work row alone, rechecks the entitlement after the wait, and then compares the publication, digest, version and the work's bindings with the premises the caller read (`work_presentation.rs:109–119`). The loser of a race gets `version_conflict` and changes nothing. Draft, publication and adoption are three steps, not one transaction; a loser can leave an unused publication (nit n1). Every record run reads one snapshot and is released only if the work's pins are unchanged, so a command that commits during a run cannot mix into its result. In the browser a response is dropped unless it carries the current request generation and filter epoch (`controller.ts:144–171`).

**Contract drift.** The four token lists and the text bounds (description 1000, section title 120, action label 80, eight sections, eight actions) are the same in the Rust admission (`validate.rs:1099–1197`), the Python schema (`contracts/schema.py:121–136`) and the browser (`presentation.ts:5–8`, `37–60`). The contract edition's fixtures are untouched by this pull request, and CI's Contract qualification passed on the reviewed commit.

## Findings

### Minor

**m1. The presentation save does not make the viewer role check first.** ADR-021 says every write route refuses `viewer_read_only` before any resource grant is judged (`authorization.rs:164–169`). `save` does not call `member.can(Capability::Build)`. A viewer's save is still refused, and nothing is written: `edit_definition` carries `not_viewer` (`authorization.rs:740–744`), so `can_edit` is false and the answer is the uniform 404 (`presentation.rs:247–248`). The viewer is not offered the Edit app button either. The only difference is the code: 404 where the rule says 403 `viewer_read_only`. Fix: one line after the session is resolved, with a test. Not changed in this pull request.

**m2. No automated test calls the presentation route over HTTP.** Its refusals (404, 403 `cross_site`, 409, 413, 415, 422, 429) are exercised only by the browser journeys in `app/scripts/`, which are not in CI. The storage authority behind the route is tested by the composer campaign: a stale premise, a sibling work, another organization, a policy change after publishing, and an entitlement that ends while waiting for the row lock. This pull request adds a member of the same organization who is not the owner. Suggested: a route-level check in a routes campaign.

**m3. No campaign adopts a design on a work that has an accepted share and then reads as the guest.** The two halves are each proven. Adoption writes the work's `publication_id` and `version` (`work_presentation.rs:136`), and a share is live only while both equal its pins (`shared_access.rs:279–281`). The live-sharing campaign changes a shared work's version and sees the guest's release denied and the share reported as paused (`shared_campaign.rs:407–422`). Suggested: one check that joins the halves.

### Nits

**n1.** A lost adoption race leaves an unused, audited, immutable publication. This is documented in `evidence/APP-155/composed-contract-2026-11-01/README.md`. Only the member write limit bounds how many a member can leave.

**n2.** `save` answers 415, 413 and 422 for a bad body before it reads the work, and 404 after. A member with no access can learn that a body is malformed, and nothing about the work. No change needed.

**n3.** The native header always renders an empty `.app-actions` element; CSS hides it when it is empty (`presentation.css:39`). An empty element is not a button, so the "no pretend button" rule holds.

**n4.** When a guest's record computation fails with anything other than 404, the page lists each record component by title as failed (`live.rs:716–718`). The titles come from the share's own pinned definition, which the guest may already read.

## Tests run for this review

All on the reviewed tree plus this pull request's test additions.

- `cargo test --lib --locked -- composer::presentation composer::templates query::record_components query::record_routes commands:: storage::record_components::tests storage::work_presentation`: 71 passed, 0 failed.
- `npx tsx --test` on `presentation`, `presentation-editor`, `record-components-controller`, `command-outcome`, `money-form`, `themes`, `authority`, `connected-authority`, `live-refresh` and `work-render`: 65 passed, 0 failed.
- `python3 -m unittest test_record_engine` in `app/runtime`: 27 tests, OK.
- Before the commit, once: `just check fmt clippy` passed; the library's 571 unit tests passed (44 ignored, the campaigns); the binary's 17 page tests passed after the admin bundle was rebuilt (a stale git-ignored bundle from the worktree's previous branch failed one of them first); the admin suite's 434 tests and its typecheck passed. Doctests were not run.
- `just campaign composer` (real PostgreSQL in Docker): see "The composer campaign" below.
- CI on the reviewed commit `14a5cd03`: Pitch campaigns, Contract qualification, Bounded query qualification, Released baseline and Planning integrity ended in success. Tenant foundation qualification, which runs the `record-components`, `live-sharing` and `share-routes` campaigns, was still running on that commit when this was written; its last finished run on `main`, on `0488e030` the same day, ended in success (run 47074836288). The eight record-campaign checks that the tickets cite from the 2026-11-01 report are still in `app/src/storage/record_components_campaign.rs` under the same names.

## Tests added with this review

In `app/src/composer/presentation.rs` (real admission and real projection over the catalog's templates):

- `presentation_admission_refuses_unknown_versions_keys_tokens_and_excess_as_a_whole`
- `a_definition_without_presentation_admits_and_keeps_every_part_in_the_default_rendering`
- `two_unrelated_apps_take_relabelled_and_retargeted_actions_through_one_path`
- `appearance_tokens_change_no_action_section_or_data_content`

In `app/admin/test/presentation.test.ts` (the browser dispatcher):

- "a definition without presentation keeps every component in place and shows no action"
- "one dispatcher serves two unrelated apps from their definitions alone"
- "a forged button and a reader projection open nothing and send nothing"
- "no theme combination changes the actions, the dialog or the invalidation"
- "reduced motion and the narrow layout cover the composed app and its dialog whatever the theme"
- "accent text, refusals and muted text keep 4.5:1 on the page and the panel for every accent and mode"

In `app/src/storage/work_presentation_checks.rs` (the composer campaign): an active member of the same organization who does not own the app. With no grant on the work that member is refused at the record-read gate. Shared in as a contributor (added in the corrections below), the member reads the presentation, is not offered the editor and cannot adopt a publication with the owner's exact premises or with their own; the work is read back unchanged.

Each new test was shown to fail once. Seven deliberate breaks were made, one at a time, and then restored:

| Break | Tests that failed |
| --- | --- |
| `project` keeps every action | 3 Rust tests: the guest projection, the two apps, the tokens |
| A ninth action is admitted | the Rust admission test |
| An unlisted accent is admitted | the Rust admission test |
| The browser accepts an unlisted mode | "no theme combination changes…" |
| Invalidation leaves the dialog open | "no theme combination changes…" and the existing lease test |
| An unknown button falls back to the first action | "a forged button and a reader projection…" |
| A button is drawn for a missing target | the existing "removed action closes dialog…" test |

## The composer campaign

`just campaign composer` passed on this tree with the added check: 26 checks, `passed: true`, 30.06 seconds, against a disposable PostgreSQL container. It was run again with the corrected assertions described below: 26 checks, `passed: true`, 65.90 seconds on a loaded machine. The committed [report](composer-campaign-2026-12-03.json) is that second run. The three presentation checks are in it. The added assertions run inside the first of them ("APP-155/157: two admitted presentation publications race for one exact work…"); its name is unchanged, so the count of checks is unchanged.

The first version of the added assertions never reached a presentation rule, and this paragraph first gave the wrong reason for not breaking them. The member used (`AUTHOR`) had no grant on the template member's work, so both `work_presentation` and `adopt_presentation` refused at their first gate, the `RecordRead` precheck (`work_presentation.rs:64` and `:105`), a fourth rule that comes before the three named here. The assertion also accepted a refusal where it claimed to see `can_edit` false.

Corrected the same day (review of PR #209): the campaign keeps the no-grant case as an exact `Denied`, then the owner shares the work with that member as a contributor (`share_work`, `Audience::Member(AUTHOR)`, as `composer_qualification.rs:780` does). The read now answers, with `can_edit` false and the owner's publication, version and digest, and adoption is `Denied` for both candidate publications, with the owner's premises and with the member's own honest read. `just campaign composer` passed with them: 26 checks, `passed: true`, 65.90 seconds on a loaded machine, against a disposable PostgreSQL container.

These assertions were not broken on purpose. The answered read shows the record-read gate was passed. After it, the editor is withheld by the owner comparison before `edit_definition` is asked (`work_presentation.rs:72–73`), and adoption is refused by `edit_definition` (`:107`), then the owner comparison (`:117`), then the publication's author (`:124`), so removing one rule would not make the adoption assertions fail.

## Corrections after the review of PR #209 (2026-12-03)

- **Which rule refused the unrelated member.** See "The composer campaign" above: the record-read gate, not the three presentation rules. The campaign now covers the stronger case of a member who can read the work and does not own it.
- **"All 324 token combinations" overcounted.** The grammar has 3 modes, 9 accents, 4 densities and 2 fonts: 216 distinct combinations. The tests also run each with the font left out, which projects to `default`, so 324 theme objects are run. Section 3 now says so.
- **A late record result for another work or account had no test.** APP-159 box 6 was ticked on the prior-filter case alone. Two tests were added to `app/admin/test/record-components-controller.test.ts`; they run the real controller and renderer on a small element tree, with a `fetch` that answers only when told and ignores the abort signal, so only the controller's own fence can stop the answer:
  - "a result for one work never replaces another work's views, and a closed work's late result is dropped"
  - "a late result is dropped once the account's access is lost, and no old value stays on screen"

  Two deliberate breaks, one at a time, then restored:

  | Break | Tests that failed |
  | --- | --- |
  | The work scope check (`belongs`) answers yes for every work | the first |
  | The generation fence after the response is removed | both |

  Limit: these are unit tests at the browser controller. No browser run delays a response across another work or account.

## The retained results, failures and fixes

APP-160 box 9 asks for a review of the retained result, its failures and their fixes. The four packets of 2026-11-01 (`member-browser`, `guest-browser`, `keyboard-canvas`, `palette`) and `evidence/APP-155/composed-contract-2026-11-01/` were read: their reports, their retained failures and their limits. Each retained product failure's fix was then looked for on `main`:

| Retained failure | Fix on `main` | Checked today |
| --- | --- | --- |
| Tab left the dialog (`prior-tab-escape.json`) | the wrap in `presentation.ts:222–234` | "Tab and Shift+Tab wrap visible controls without leaving the component dialog" passes |
| White-on-white cards, and near-white labels on a white Focus card (`prior-focus-contrast.png`) | the token rules in `presentation.css:2–37` | the two contrast tests and the 3:1 card-edge test pass |
| $86.00 shown as $8,600.00 (the money boundary) | human decimals are converted only in `form_typed_value` (`app/src/commands/routes.rs:332`) | the `commands::` tests and `money-form.test.ts` pass; CI's Pitch campaigns, which hold the actions campaign, passed on `14a5cd03` |
| An adoption race read the former publication after a lock wait | the work row is locked alone (`work_presentation.rs:109–111`) | the composer campaign passed today |
| An impossible calendar day was stored and then refused by the engine | `date_and_timestamp_values_require_real_calendar_days_and_utc_clock_times` (`app/src/storage/commands.rs:2052`) | passes |

The other retained items were test-oracle corrections (the no-JavaScript connected inventory, a read query counted as a write, a Focus button that is a thumbnail strip). They changed tests, not the product, and their corrected expectations match the code read here. One retained event has no explanation and no fix: the HTTP 503 at the first canvas load of the `final6` guest run, whose cause the packet calls unproven.

The packets bind build `e4f3f4839e09` by source hashes. This review did not rebuild that tree. It reviewed `main`, which holds that code and every change since.

## Limits

This review read code and ran tests. It did not repeat the browser journeys of 2026-11-01, check the hosted beta, or use a screen reader. The guest journey in `evidence/APP-160/guest-browser-2026-11-01/` used a synthetic local owner and guest; the hosted guest page is APP-234's. The manual screen-reader passes are on APP-235.
