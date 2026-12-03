# APP-203: independent Tier A review

- **Reviewer:** Fable (Claude Fable 5.2), independent of the builder, 2026-12-02.
- **Verdict:** **NO_GO.** One blocker and two majors. Acceptance item 5 stays unticked.
- **Source reviewed:** `origin/main` at `9e5ccd77b6f3af1107d48216f39b3a933958c074`.
- **Ticket text:** `Tickets/0-backlog/APP-203.md` on `origin/board/truth-2026-12-02` (`fcc4bb16`).

## What this code is

APP-203 was built in `0f557305` (branch `release/c-b1-rules`). It reached main in the merge of PR #131, `ffba79bd`, which has been live on beta as `beta/20261114-ffba79b` since 2026-11-14.

One later commit inside that merge changes the same rule: `34645237` (APP-213, the replace guard). Between `ffba79bd` and `9e5ccd77` only `app/src/commands/routes.rs` changed among APP-203's files (the viewer refusal and the per-member command window). The storage files are byte-identical, so what is reviewed here is what runs on beta.

## Scope

- One entry per person per key (ADR-020 §5) and "open while" guards with server time (ADR-020 §6).
- Focus: uniqueness under concurrent submissions, retries with the same idempotency key, replace semantics with APP-213, clock source, tenant isolation, the D7 write path and audit.
- Whether each ticked acceptance item has real evidence.

Files read on main:

- `app/src/storage/commands.rs`, `rules.rs`, `actions.rs` (dry run), `authorization.rs` (`own_rows`, `SCOPED`, the bypass), `record_query.rs`, `definitions.rs` (`fresh`), `pool.rs` (timeouts), `data_copy.rs`, `participation_campaign.rs`
- `app/src/commands/routes.rs`, `app/src/commands/mod.rs`
- `app/src/admission/validate.rs` (keyed-schema and `initial` rules), `app/src/admission/canonical.rs`
- ADR-020 §§5, 6, 14, 17
- `evidence/APP-203/*`, `evidence/APP-213/break-and-restore-2026-11-14.md`, `evidence/APP-209/release-2026-11-14.md`

Not reviewed: the admin TypeScript beyond the two copy strings, the APP-205 picker, `validate.py` parity, how MCP and Slack reach the commit (there is one production caller of `commit_record_until`, `commands/routes.rs:532`), and promotion.

## Method

1. Read the ticket, the ADR and the builder's evidence.
2. Read the code path statement by statement, for the commit and the dry run.
3. Ran the owning tests and campaigns at `9e5ccd77` in a scratch detached worktree.
4. Ran a scratch probe for three suspicions the reading raised.

The probe was appended to `participation_campaign.rs` in the scratch worktree only, so it could reuse the campaign's helpers. It asserts nothing and prints what storage answers. The file was restored byte for byte, the worktree was removed, and nothing was committed, pushed or deployed. No AWS or live model calls were made.

## Checks run

All at `9e5ccd77`, with `CARGO_INCREMENTAL=0` and debug info off to save disk. The admin bundle was copied from a sibling worktree whose admin sources equal main's.

| Check | Result |
| --- | --- |
| `cargo test --locked -p forma-app-platform --lib -- storage::rules storage::commands::tests commands::tests storage::tests::every_record_statement storage::participation_campaign::tests storage::actions` | ok: 43 passed, 1 ignored. Includes `every_record_statement_carries_own_rows`, the `now` literal tests and APP-213's replace test. |
| `scripts/dev/campaigns.sh run participation`, first run | **Failed** in check 19 (25 members × 50 items) with `Err(UnknownOutcome)` on one concurrent commit. Load average was above 50 from other builds. Checks 1–18 had passed. See finding 5. |
| `scripts/dev/campaigns.sh run participation`, one rerun | ok: 20 of 20 checks, 148 s. Scale check: 1,275 key matches; match statement p50 4,947 µs, p95 9,827 µs, max 42,435 µs; budget 2,000,000 µs. |
| `scripts/dev/campaigns.sh run race` | ok, 55 s. |
| `scripts/dev/campaigns.sh run composer` | ok, 51 s. Includes APP-213's check on a scored homework entry. |
| Review probe (scratch, Docker) | Ran to the end. Output quoted under findings 1–3. |

Not rerun: the `command`, `private-entries`, `workflows`, `actions`, `mcp` and `slack` campaigns. Their evidence is the builder's table at `0f557305` and the release record ("on main at `ffba79bd`, every required push workflow succeeded").

CI: the last green `tenant-foundation` run on main is 43808742967 at `d2a62387` (2026-11-16), which contains `ffba79bd`. Run 47022560233 for `9e5ccd77` was still in progress during this review.

## What holds

- **Uniqueness under concurrent creates.** A command is one READ COMMITTED transaction. Every commit of the organization queues on `organization_sequences … FOR UPDATE` (`commands.rs:1573`) before the key match (`commands.rs:1664–1705`), so the second of two submissions sees the first's committed row and replaces it. The matched row is locked after the sequence lock, in the D7.9 order. Campaign checks 16 and 17 pass at main: 25 simultaneous creates leave one entry, and both locks are held at the pause point. The `race` campaign is green.
- **No other writer.** The only other code that inserts record rows is the data-copy import. It accepts only definitions with source inputs, no record schemas and no commands (`data_copy.rs:47–52`), so it cannot write a keyed collection.
- **Retries with the same idempotency key.** The claim is inserted right after the precheck. A second request with the same key waits on the claim and answers `in_flight`, or finds the stored outcome and answers `Replayed`, without judging or writing again. The outcome names the replaced entry. A refusal rolls back and releases the claim, so the same key is judged again later. Outcomes are scoped by organization, principal, app, work, command and key, and the retry horizon uses `clock_timestamp()` on the database.
- **Clock source.** The only clock is the database's `now()`, read once per transaction (`definitions.rs:341`, `commands.rs:1030`). The `set_now` stamps, the `now` guards and `committed_at` all use that one value. A client cannot supply it: a stamped field is never writable (admission, and `compose` refuses a supplied value), and the `now` literal exists only in the stored declaration. The campaign proves the 30 s window on the database's real clock. See NIT 8 for the exact bound.
- **Tenant isolation.** Every statement of the path is bound to the organization of the trusted request, then app, work and collection. The key match adds `creator_id = scoped principal` and `own_rows`. The `via` read resolves the input through this work's bindings and reads with `own_rows`; an unreadable, absent or foreign record is the uniform 404, and that outranks `requirement_not_met`. The bypass exists in test builds only. Nothing found crosses organizations. Finding 1 is a cross-member failure inside one organization.
- **D7 write path and audit.** A replace writes the next revision of the matched entry with the original creator and the committer as updater, the version pointer with its premise, the source dependencies, one `command.committed` event naming the written record, the advanced sequence and the outcome, all in one transaction. A refusal writes nothing, like any denial.
- **Dry run parity.** `Data::dry_run_command` runs the same `compose`, `judge_requires`, key match (without the lock) and APP-213 guard.
- **Refusal codes.** `unchanged` speaks only of the committer's own entry. `requirement_not_met` speaks only of a record the committer may read, after the member fence. JSON mode answers 422 with the code alone, and the client copy matches the ADR.

## Findings

### 1. BLOCKER: one member can stop every keyed create in a collection

**Where:** `commands.rs:1221` (the key-match statement), `commands.rs:798` (text values), `commands/routes.rs:218` (body parsing).

**What happens:**
- A text value may hold U+0000. The JSON route decodes the body with the canonical parser, which accepts the escape `\u0000`, and `compatible` accepts any string.
- It is stored as the six characters `\u0000`.
- The key match casts each current row of the collection with `convert_from(v.canonical_values,'UTF8')::jsonb`. PostgreSQL's jsonb refuses that escape.
- The cast is evaluated on other members' rows too, so the statement errors for everyone.

**Proof (probe, sessions app of the campaign, keyed `checkins` with a text `note`):**

```
P1.1 Ana's first check-in (plain note): Ok(Committed(..))
P1.2 Ben's check-in whose note holds U+0000: Ok(Committed(..))
P1.2b stored check-in revisions whose bytes hold the escape \u0000: 1
P1.3 Ben's dry run for another session: Err(Unavailable)
P1.4 Ben's commit for another session: Err(Unavailable)
P1.5 Ana's commit for another session: Err(Unavailable)
P1.6 Ana's dry run: Err(Unavailable)
P1.7 the reviewer's own check-in: Err(Unavailable)
P1.8 the owner's own check-in: Err(Unavailable)
```

**Impact:**
- After one request by one contributor, nobody can file a new entry in that list. The HTTP answer is 503.
- It persists. The row's creator cannot replace it, because their own creates fail too.
- Exposed: any keyed list with a text field, such as homework answers or attendance notes.
- Not exposed: ADR-020 §10's quiz `responses`, which holds only a reference and an enum.
- It needs a signed-in member with write access to the work.
- This code is live on beta.

**Fix:**
1. Refuse U+0000 in stored text values, in the `"text"` arm of `compatible`.
2. Make the match evaluate the cast only on the committer's own rows, in a way the planner cannot reorder (a `CASE` on the creator predicate, or a materialized subquery).
3. Add a campaign check: the NUL value is refused and another member's create still commits.
4. Have the operator count stored revisions containing `\u0000` on beta, read-only, and repair any found.
5. Recheck.

### 2. MAJOR: a resubmission still undoes a reviewer's transition (APP-213 gap)

**Where:** `commands.rs:1054–1072` (`untouched_fields_differ`), used at `commands.rs:1696` and in the dry run; `validate.rs:2376`; ADR-020 §17.43.

**What happens:**
- The guard compares only fields the create neither writes nor stamps.
- A status field with an `initial` value must be in the create's `writable_fields`; admission refuses it otherwise ("initial field is not writable").
- So the guard skips the status field.

**Proof (probe app):** a keyed own `submissions` list with these commands.

```
submit: create, writable [task, answer, status], initial status = filed
accept: create, writable [task, status], transition filed -> accepted, reviewer_only
```

```
P3.1 the reviewer accepts Ben's entry for T2: Ok(Committed(..))
P3.1b entry now: version 2, status accepted, answer two
P3.2 Ben's dry run of a resubmission for T2: Ok(Valid { .. replaces .. })
P3.3 Ben's resubmission for T2: Ok(Committed(..))
P3.3b entry now: version 3, status filed, answer changed after acceptance
```

**Impact:** the filer moves a decided entry back to its initial status and changes its content. No declared transition allows that move, and the filer may never take a transition on their own record. ADR-020 §17.43 says this case ("a status a reviewer moved by transition") is covered. Only the non-writable `score` case is covered, and only that case is tested. This is the same class as the Release C MAJOR-1.

**Fix:**
1. In `untouched_fields_differ`, also compare every field with a declared `initial` rule. The member can only compose the initial value there, so an entry whose status has moved is locked like a scored one.
2. Add a unit test and a campaign check for the commit and the dry run.
3. Correct §17.43.
4. Recheck.

### 3. MAJOR: a decision form can give one person two entries for one key

**Where:** `commands.rs:1664` (the key match runs only when the requested record is absent), `commands.rs:1017–1018` (`compose` on an existing record), `validate.rs:2319–2327`.

**What happens:**
- Admission requires every `create` on a keyed schema to list the key fields as writable. That includes a reviewer's transition create.
- On an existing record, a non-filer's transition create may change any writable non-enum field.
- The commit runs no key match for an existing record.

**Proof (same probe app):**

```
P2.1 the reviewer's accept of S1 that also moves its key from T1 to T2: Ok(Committed(..))
P2.2 Ben's current entries whose key is T2: 2
P2.3 Ben's current entries whose key is T1: 0
```

**Impact:**
- The ticket's headline invariant is broken through an ordinary form. The reviewer's accept form must offer the key field.
- There is no member-side repair. Listings, summaries and rankings count both entries.
- The actor is a reviewer or the owner, not a contributor.

**Fix:**
1. Admission, in Rust and `validate.py`: require key fields only of filing creates (no transitions), and refuse a key field in a transition create's `writable_fields`, as for updates.
2. Storage, defensively: refuse any commit that changes a key field of an existing record on a keyed schema.
3. Add an admission test and a campaign check.
4. This changes a rule of edition `impl-2026-11-14.2`; decide whether it needs an edition note.
5. Recheck.

### 4. MINOR: the key match's cost grows with the whole collection

ADR-020 §5 and §15 say the scan is "bounded to one creator's rows". Finding 1 shows the cast runs on other creators' rows, so that bound is wrong.

- Measured: p50 4.9 ms, max 42 ms at 1,250 rows.
- `statement_timeout` is 2 s (`pool.rs:823`). Past it, every create in the collection answers 503.

**Fix:** restrict rows to the creator before the cast (finding 1's second step helps), correct the ADR, and record one measurement at a larger size.

### 5. MINOR: the participation campaign is load-sensitive

The first run failed in check 19 with `Err(UnknownOutcome)`; the rerun passed. `admitted_commit` (`participation_campaign.rs:299–317`) retries `Unavailable`, `InFlight` and `Busy`, but does not read the outcome by key as a client does after a lost commit answer.

**Fix:** on `UnknownOutcome`, read the outcome by the same key and accept a committed one. Batch it with the next change to that file.

### 6. MINOR: three ticked acceptance items say a little more than is proved

- Item 1 says "the reviewer's summary counts one entry per creator per key". Check 7 proves the reviewer's listing. The composer campaign covers a ranking after a replace.
- Item 4 says "every check also fails with `BYPASS`". That is true of the four D7 checks (5, 6, 12, 15), not all 20.
- Check 9's "an id outside the work" is a nonexistent id and a collection id, not a real record of another work or organization. It cannot resolve by construction, but it is untested.
- The 422 bodies are proved at the route's answer function, not over a served route. The builder said so.
- The committed evidence is from `0f557305`, before APP-213, APP-208 and APP-211 changed these files.

**Fix:** reword items 1 and 4, add one check with a real record of a second work, and cite this review's rerun at `9e5ccd77`.

### 7. NIT: the comment on `key_document` contradicts the ADR

`commands.rs:1159–1161` says `initial` and `set_now` values take part in a key; ADR-020 §5.1 says they never do. A stamped field can never be a key. An enum with an `initial` value can, which gives one entry per creator in total. Make the two agree.

### 8. NIT: server time is the transaction's start, truncated to the second

A commit that waits on the sequence lock (up to 1 s `lock_timeout`, inside the 5 s handler deadline) is judged at its start. A 30 s window is effectively 30 to 31 s, and `committed_at` is not strictly ordered by commit sequence. This matches ADR-020 §3 and favours the member. No fix needed; one sentence in §6 would make the bound explicit.

## Acceptance items

| Item | Ticked | Evidence |
| --- | --- | --- |
| 1. Replace, `unchanged`, two creators, 25 × 50 within budget, one entry per creator per key | yes | Backed: checks 3, 4, 5, 7, 19, rerun green at `9e5ccd77`. Wording gap on "summary" (finding 6). The invariant has the hole in finding 3. |
| 2. 25 simultaneous creates leave one entry; D7.9 lock order | yes | Backed: checks 16 and 17, rerun green; `race` green. |
| 3. `requires` over the referenced item: open, closed, window, own-list 404, reopen, dry run | yes | Backed: checks 8, 9, 10, 12, 13 and 18, rerun green. |
| 4. Checks fail under bypass; scan test keeps the statements; other campaigns green | yes | Backed for the four D7 checks and the scan test (run here). Other campaigns: builder's table and the release CI; `race` and `composer` rerun here. Wording gap on "every check" (finding 6). |
| 5. Independent Tier A review and recheck find no blocker | no | This review finds one blocker and two majors. Stays unticked. |

## Verdict

**NO_GO.** The concurrency design, idempotency, clock source, tenant scoping and the audited write path are sound and their evidence is real. Three problems must be fixed first:

- one member can stop a keyed list for everyone (finding 1);
- APP-213's guard misses the status-with-initial case it claims to cover (finding 2);
- a decision create can duplicate a key (finding 3).

Findings 1 to 3 each need a recheck after the fix. Findings 4 to 8 can be batched into the same change or a follow-up ticket. Finding 1 is live on beta and should be fixed first.

## Scratch evidence

Session scratch, not committed:

- Logs: `/private/tmp/claude-501/-Users-victorvillacis-dev/c226e5b2-c0a4-47c8-a2b7-38376f2b01dc/scratchpad/app203-logs/` (`unit.log`, `campaign-participation.log` for the passing rerun, `campaign-race.log`, `campaign-composer.log`, `probe.log`).
- Probe source: `/private/tmp/claude-501/-Users-victorvillacis-dev/c226e5b2-c0a4-47c8-a2b7-38376f2b01dc/scratchpad/app203-probe.rs` (sha256 begins `38ccaf9baa8f2863`).

The scratchpad can be cleared, so the probe's definitions and outputs are quoted above in full.
