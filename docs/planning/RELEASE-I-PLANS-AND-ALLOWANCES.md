# Release I: plans and allowances as data (migration 0027)

Written 2026-12-02 against `main` at `9e5ccd77` and PR #163 at `ce53e359` (migration 0026, still changing). Decided by Claude under Victor's delegation of 2026-12-02 (product and design calls are the coordinator's; money, outside actions and his locked decisions are his). Status: a design. It authorizes no build, merge or release. Victor can reverse any decision here.

Release I is the schema release after H. It carries one migration, 0027, and four pieces of work:

| Ticket | What | Needs 0027 |
| --- | --- | --- |
| [APP-222](../../Tickets/0-backlog/APP-222.md) part B | A durable, shared AI usage ledger; per-organization allowances with an audited operator `set-allowance`; every usage limit reading the organization's allowance; usage on `/admin` | Yes |
| [APP-231](../../Tickets/0-backlog/APP-231.md) | The free-plan AI switch: one operator task after release I | No (uses 0027) |
| [APP-238](../../Tickets/0-backlog/APP-238.md) | "Sign out everywhere" also revokes the member's live guest shares (follow-up A12) | **No** (section 2, fact 1) |
| [APP-239](../../Tickets/0-backlog/APP-239.md) | Membership length as plan data, a renewal path, and a warning before a lapse (follow-up A19) | Yes |

Follow-up A13's minimum is section 4.6: the allowance rows are the plan data, and a later tiers step adds named plans without moving anything 0027 creates. No billing is built.

## 1. Where this sits

- **H comes first.** H carries 0026 (PR #163: `entitlement.extended`, `member.erased`, `extend_entitlement`, `erase_member`) and the renewal. It must execute by 2026-12-10T02:00Z; after it the stop is 2027-01-15T14:00Z ([CLASS-CONTINUATION-PLAN.md](CLASS-CONTINUATION-PLAN.md) §2.5, §5).
- **I is 26 → 27.** If PR #163 misses H, I carries both migrations as 25 → 27. The pipeline already crossed two versions in one release (release B, 22 → 24; [BETA-PROMOTION.md](../pitch/BETA-PROMOTION.md#schema-releases)). Nothing in 0027 except the two restated functions of section 4.4 depends on 0026.
- **I costs 18 hours of stop**, like every release (`ops/promotion/runner.py:226`, per the continuation plan §2): 2027-01-15T14:00Z becomes **2027-01-14T20:00Z**, unless APP-232's decision renews the expiry first. The runner refuses a stop within 24 hours, so I must execute before 2027-01-13T20:00Z.
- **The Dec 12 switch date moves.** APP-231 assumed part B would be live in H. It is not. The switch runs one announced day after I is verified (section 9). Until then 80 a day per member stands, as APP-231 item 4 already says.

## 2. Facts checked in the code, and what they change

1. **There is no SQL function `sign_out_all`.** "Sign out everywhere" is the Rust method `sign_out_all` (`app/src/storage/sessions.rs:1166`). In one workspace transaction it calls the definer `genui_private.advance_member_epoch` with reason `session.sign_out_all` (`app/migrations/0003_admission.sql:442-477`) and deletes the member's sessions. The workspace role already holds `UPDATE(allow_add_to_canvas, version, revoked_at)` on `genui.live_work_shares` (`app/migrations/0017_live_sharing.sql:126`), and `share.revoked` is already a workspace-chain kind (`0017_live_sharing.sql:131`). So A12 needs **no migration**: the revoke is one more statement in that Rust transaction.
2. **The 1,000-a-day cap is the whole process's, not an organization's** (`app/src/composer/model.rs:13-16`, `:454`). "Reads the organization's allowance" therefore splits it in two: a per-organization cap and a deployment ceiling (decision D3).
3. **A failed model call keeps its slot today.** `MemberDailyCap::release` runs only when the process cap refuses after the member's slot was taken (`model.rs:768-771`). APP-222 §4 said a failed call releases its slot; the code never did, and this design keeps the code's behavior (D4).
4. **`daily_limit` and `too_many_requests` are outside the contract edition.** The contract's `problem.code` enum has neither (`contracts/schema.json`, `$defs.problem`); the 429 body is built by `http::problem_with` (`app/src/http/mod.rs:83`) and already carries the extra member `scope` since APP-215 (`model.rs:529-538`). Adding a member to that body needs no new edition.
5. **No client copy hard-codes 80.** The canvas and server texts say "your AI allowance" with no number (`app/admin/src/canvas/daily-limit.ts:5-9`, `model.rs:494-497`). APP-231 item 3 becomes "show the number", not "remove the 80".
6. **The catalog is at its size guard.** PR #163 reports the v26 catalog body at 626,599 bytes of the generator's 629,145-byte guard (80 % of the bound 786,432: `app/src/storage/catalog.rs:18`, `app/runtime/runtime.py:55`, `catalog-query.json` `max_output_bytes`). 0027 adds four relations and three functions, so it must move the bound (D10).
7. **The member's entitlement date is already readable.** `genui_workspace` holds `SELECT(organization_id, principal_id, entitlement_id, status, expires_at)` on `genui.entitlements` (`app/migrations/0004_entitlement_reads.sql:17`). The lapse warnings need no new definer.
8. **The purge finds new tables by itself; the erase does not.** `purge-organization` walks every `genui` table with an `organization_id` column, from the catalog (`app/runtime/admission_operator.py:1101-1108`). `erase_member` (0026) deletes from a closed list of relation and predicate pairs, and the operator's `erase_proofs` refuses `erase_incomplete` when a foreign-key column to `memberships` outside its closed keep set still names the member (PR #163). A new per-member table must join that list (D8).
9. **The 30 days are compiled into `admit_redemption`** (`app/migrations/0023_consent_names_org_admin.sql:311`: `now()+interval '30 days'`).

## 3. Decisions

Each has its reason and its cost.

**D1. One migration, 0027, for parts B and A19 together.** Reason: each schema release costs 18 hours of stop, a Tier A review and a snapshot; APP-239's schema need is one changed expression in `admit_redemption` that reads the table part B creates. Cost: APP-239's definer change is reviewed in part B's migration PR, so the two tickets share one review.

**D2. APP-238 has no schema and does not wait for 0027.** Reason: fact 1. It merges when reviewed and rides the next release that executes (I, or H if it merges first). Cost: none; it is listed here because it ships in the same window and changes a campaign this release also touches.

**D3. Three AI limits, checked in one database call.** The member's allowance (`ai_calls_per_member_per_day`), the organization's cap (`ai_calls_per_day`) and a deployment ceiling. Reason: fact 2. With one organization the organization cap and the ceiling are the same 1,000; with several, the ceiling is what still bounds the Anthropic bill. The ceiling is the existing `GENUI_MODEL_DAILY_CALLS` setting (default 1,000) and stays a deployment setting, not plan data. Cost: one deployment-wide counter row that every organization's admission touches for a few milliseconds (section 4.3).

**D4. No release function; an admitted call counts.** All three limits are judged in one transaction, so either every counter moves or none does, and nothing has to be given back. A call the provider then fails keeps its slot, as today (fact 3). Reason: a provider outage must not turn the allowance into free retries, and "give back" is where concurrent counters go wrong. Cost: a member can lose slots to provider failures; the retries inside one call are already not counted (`MAX_ATTEMPTS`, `model.rs:77`).

**D5. The definers belong to `genui_admit`, not a new role.** Reason: a new NOLOGIN role would change the fixed-role lists in `catalog-query.json` and the qualifier's normalization (ADR-007 D7.12 A3), touching the query that proves every earlier catalog, in the same release that already moves the catalog bound. Cost: `genui_admit` gains column-limited rights on the usage tables; that is recorded as debt with its other definers (ADR-007 amendments, APP-097). No function body here touches a permission, membership or audit row.

**D6. Allowance keys are a closed list in code, not in a CHECK.** The table checks only the key's format. The operator (`ALLOWANCE_KEYS`) and the service (`AllowanceKey`) hold the list and each key's range, and a test compares the two. Reason: a new key always comes with new code that reads it, which is a normal release; a CHECK would make every new key a schema release. Cost: the database accepts a well-formed unknown key if something other than the operator writes it; only `genui_owner` can write, the operator refuses unknown keys, and readers ignore them.

**D7. Only AI calls are counted durably. The hourly windows stay in memory and take only their limit from the allowance.** Reason: AI calls cost money and must survive restarts and a second task; the hourly windows (MCP, writes, commands) are abuse brakes on hot paths, a restart resetting one hour is harmless, and ADR-007 D7.18 keeps one task. A durable hourly window would add a database write to every command and MCP message. Cost: a restart still resets the hourly windows, the recorded D7.5 limitation.

**D8. An erased member's per-day usage rows are deleted; the organization's totals stay.** Reason: the per-member rows are behavioral data about a person; the organization totals are the billing record and name nobody. 0027 restates `erase_member` with one more pair (section 4.4). Cost: after an erase, the organization's total for a day is larger than the sum of the remaining member rows. That is intended and `/admin` reads the total from the organization row.

**D9. Renewal stays an operator task; no in-product "renew" button.** `extend-entitlement` (0026) gains `--plan-length`: the target date is the database's `now()` plus the organization's `membership_days`, through the same never-lowering definer and the same `entitlement.extended` event. Reason: A19 asks for exactly this; an admin button would be new in-product authority over the thing a plan sells, and in every later design renewal is driven by the plan (free plans roll, paid plans renew on payment), not by a click. Cost: every renewal is an operator task of a few minutes; a member whose access ended must be revived by the operator. A rolling "no lapse while active" rule is left to the tiers step, because whether free memberships lapse at all is a pricing decision.

**D10. The catalog bound moves once, to 1,048,576 bytes** (guard 838,860), in 0027's slice: `catalog-query.json` (`max_output_bytes` and the SQL `octet_length` literal), `BOUND` in `catalog.rs`, `CATALOG_BOUND` in `runtime.py`; `scripts/check-schema-pins.py` proves they agree. Reason: fact 6. The same coordinated move was made in 0003 and 0017 (ADR-007 D7.12). Cost: none at runtime since ADR-004 A6 (the database sends a digest, not the catalog); the embedded catalog grows by the new objects.

**D11. When the ledger cannot be reached, the model call is refused.** The answer is the route's existing 503 `unavailable`, never a 429 and never an uncounted call. Reason: every model route already needs the database for its own member transaction, so this adds no new outage; an uncounted call is unbounded spend. The in-memory process cap stays as a last breaker at the deployment ceiling: its count starts at zero with the process, so it is never ahead of the ledger's and never refuses a call the ledger admits. `MemberDailyCap` stops being an authority and becomes the test double. Cost: APP-222's "in-memory fallback behind a setting for one release" is dropped: a setting is a template change and therefore a release (APP-231 "Why"), so it would not be a faster way back than fixing forward.

**D12. No named-plan table in 0027.** Section 4.6. Reason: the only decided plan number is 10 a day, which is one organization row; a deployment-wide plan table needs a deployment-wide audited writer, and the operator chain is per organization (ADR-007 D7.8). Cost: giving a second organization the same bundle means one `set-allowance` per key until the tiers step.

**D13. Usage counting is not written to the audit chains.** Reason: up to 1,000 events a day would take the chain's head lock on every model call and bury the authority events. The per-call record stays the `model.call` log line (APP-222 part A); the audited events are the allowance changes. Cost: usage rows are counters, not hash-chained evidence.

## 4. Migration 0027

Sequenced after 0026's merged text. Header duties as every migration since 0003: both version CHECKs to `BETWEEN 1 AND 27` (D7.12), `SET LOCAL ROLE genui_owner`, executed only by the checksummed runner. The SQL below is the design; the file is written by APP-222's build, not here.

### 4.1 Tables

All three `genui` tables are organization-leading (D7.5), `ENABLE` and `FORCE ROW LEVEL SECURITY`, with the standard `tenant_scope` policy (`organization_id = nullif(current_setting('genui.organization_id',true),'')::uuid`, `USING` and `WITH CHECK`).

```sql
CREATE TABLE genui.organization_allowances (
 organization_id uuid NOT NULL REFERENCES genui.organizations,
 key text NOT NULL CHECK (key ~ '^[a-z][a-z0-9_]{2,62}$'),
 value bigint NOT NULL CHECK (value BETWEEN 0 AND 9007199254740991),
 set_event_id uuid NOT NULL,          -- the operator event that wrote this value; no FK (D7.8), checked as a set
 set_at timestamptz NOT NULL,
 PRIMARY KEY (organization_id, key)
);
CREATE TABLE genui.model_usage_org_daily (
 organization_id uuid NOT NULL REFERENCES genui.organizations,
 day date NOT NULL,                   -- UTC day by the database clock
 calls bigint NOT NULL CHECK (calls BETWEEN 0 AND 9007199254740991),
 input_tokens bigint NOT NULL DEFAULT 0 CHECK (input_tokens BETWEEN 0 AND 9007199254740991),
 output_tokens bigint NOT NULL DEFAULT 0 CHECK (output_tokens BETWEEN 0 AND 9007199254740991),
 PRIMARY KEY (organization_id, day)
);
CREATE TABLE genui.model_usage_daily (
 organization_id uuid NOT NULL, day date NOT NULL, principal_id uuid NOT NULL,
 source text NOT NULL CHECK (source ~ '^[a-z][a-z0-9_]{1,30}$'),
 calls bigint NOT NULL CHECK (calls BETWEEN 0 AND 9007199254740991),
 input_tokens bigint NOT NULL DEFAULT 0 CHECK (input_tokens BETWEEN 0 AND 9007199254740991),
 output_tokens bigint NOT NULL DEFAULT 0 CHECK (output_tokens BETWEEN 0 AND 9007199254740991),
 PRIMARY KEY (organization_id, day, principal_id, source),
 FOREIGN KEY (organization_id, day) REFERENCES genui.model_usage_org_daily,
 FOREIGN KEY (organization_id, principal_id) REFERENCES genui.memberships
);
CREATE TABLE genui_private.model_usage_deployment_daily (
 day date PRIMARY KEY,
 calls bigint NOT NULL CHECK (calls BETWEEN 0 AND 9007199254740991)
);
```

- `source` is format-checked for the same reason as `key` (D6); the closed list is `Source::ALL` (`model.rs:416`).
- The deployment row is in `genui_private` beside `code_index` and `handle_index`: it is not a tenant relation, no application role is granted anything on it, and only the admission definer reads or writes it. It holds one number per day and no identifier.
- Size: at most 8 sources per member per day. 25 members for a year is under 75,000 rows. No pruning is built; the purge removes an organization's rows with the rest (fact 8).

### 4.2 Grants

| Relation | `genui_admit` (definer owner) | `genui_workspace` | `genui_data`, `genui_control` | Writer |
| --- | --- | --- | --- | --- |
| `organization_allowances` | `SELECT(organization_id, key, value)` | none (reads go through the resolver, 4.3) | none | the operator as `genui_owner` (D7.19) |
| `model_usage_org_daily` | `SELECT`, `INSERT(organization_id, day, calls)`, `UPDATE(calls, input_tokens, output_tokens)` | `SELECT` | none | `genui_admit` definers only |
| `model_usage_daily` | `SELECT`, `INSERT(organization_id, day, principal_id, source, calls)`, `UPDATE(calls, input_tokens, output_tokens)` | `SELECT` | none | `genui_admit` definers only |
| `genui_private.model_usage_deployment_daily` | `SELECT`, `INSERT(day, calls)`, `UPDATE(calls)` | none | none | `genui_admit` definers only |

`genui_admit` also needs `SELECT(organization_id, principal_id, status)` on `genui.memberships` (it holds `SELECT(status)` since `0008_sharing.sql:74`; the build confirms the column set). No role gets `DELETE` on a usage table. `genui_workspace`'s `SELECT` on the two usage tables is tenant-scoped by RLS; who inside the organization may see whose numbers is decided in Rust under the member fence, as for every other table (section 5.4).

### 4.3 Definers

Three new functions, owned by `genui_admit`, each `SECURITY DEFINER STRICT`, `SET search_path = pg_catalog, pg_temp`, every relation schema-qualified, `EXECUTE` revoked from `PUBLIC` and granted to `genui_workspace` only, created with the temporary `CREATE ON SCHEMA genui_private` and its revocation (the 0003 pattern). Each returns no row unless `current_setting('genui.organization_id')` equals `p_org` (D7.1's defense in depth), returns a typed outcome, and never raises for a refusal.

**`genui_private.organization_allowances(p_org uuid) RETURNS TABLE(key text, value bigint)`**, `STABLE`. The organization's effective allowances. Today that is its rows. This function is the one place the tiers step changes (section 4.6): the service and the other definers resolve through it or through the same expression, so adding a plan arm is one function body.

**`genui_private.admit_model_call(p_org uuid, p_principal uuid, p_source text, p_member_default bigint, p_org_default bigint, p_deployment_limit bigint)`**, `VOLATILE`, returning `(outcome text, day date, member_calls bigint, member_limit bigint, organization_calls bigint, organization_limit bigint, member_thresholds integer[], organization_thresholds integer[])`. In the caller's short transaction:

1. `genui.organizations` `FOR SHARE`; not active answers `organization_inactive`. The membership must be `active`, else `member_inactive`.
2. `day := (now() AT TIME ZONE 'UTC')::date`. The database clock is the one clock, so two tasks agree on midnight.
3. `member_limit := coalesce(<the organization's ai_calls_per_member_per_day>, p_member_default)`; `organization_limit := coalesce(<ai_calls_per_day>, p_org_default)`. The defaults are the service's deployment values (today's constants). The service already decides whether to call the model at all, so passing them adds no trust.
4. Insert the organization's row for the day at zero if absent, then read it `FOR UPDATE`. This row lock serializes every admission of one organization, so the next two reads are exact.
5. The member's total is the sum over their rows of the day. At or over `member_limit` answers `member_limit`; otherwise the organization at or over `organization_limit` answers `organization_limit`. The member is judged first, as today (`model.rs:526-528`).
6. With `p_deployment_limit` above zero, `INSERT … ON CONFLICT (day) DO UPDATE SET calls = calls + 1 WHERE calls < p_deployment_limit RETURNING` on the deployment row; no row, or a limit of zero, answers `deployment_limit`. Nothing has been counted yet, so a refusal here writes nothing.
7. Add one to the organization row and to the member's row for the source (insert at 1 if absent). Answer `admitted` with both counts and limits.
8. A threshold (80 and 100, `USAGE_THRESHOLDS`, `model.rs:105`) is reported when the count before was under it and the count after is at or over it. Counts only rise and admissions are serialized, so each threshold is reported once a day per scope with no stored marker.

Lock order: `organizations FOR SHARE` → the organization's day row → the deployment's day row. Two organizations never wait on each other's organization row, so there is no cycle. No audit head is taken (D13).

**`genui_private.record_model_usage(p_org uuid, p_principal uuid, p_day date, p_source text, p_input_tokens bigint, p_output_tokens bigint) RETURNS boolean`**, `VOLATILE`. Adds the reply's token counts (each 0 to 10,000,000, else nothing is written) to the member's row and the organization's row of `p_day`; `false` when the row does not exist. It never creates a row and never changes `calls`.

### 4.4 Functions restated in place

Both by `CREATE OR REPLACE` under the function's own owner, with the same signature, result, attributes and `EXECUTE` grants, as 0012 and 0023 did.

- **`genui_private.admit_redemption`** (`genui_admit`): the entitlement's `expires_at` becomes `now() + make_interval(days => coalesce(<the organization's membership_days>, 30)::integer)`. Nothing else in the body changes. The value is range-checked by the operator (1 to 400, the bound `extend_entitlement` uses); the body also refuses to use a value outside 1 to 400 and falls back to 30, so a bad row cannot produce an entitlement that violates `CHECK (expires_at > starts_at)`.
- **`genui_private.erase_member`** (`genui_owner`): the body 0026 merged with, plus one pair in its `names`/`preds` constants: `model_usage_daily`, `organization_id=$1 AND principal_id=$2`. The review compares the two bodies and accepts exactly that difference. If PR #163's final body no longer uses the pair list, the same one delete goes wherever its walk is; the operator's `erase_proofs` is the guard either way (fact 8).

### 4.5 Policies and audit kinds

- `tenant_scope` on the three new `genui` tables (4.1).
- `operator_chain` on `genui.audit_events`, restated whole from 0026's list plus one kind: **`allowance.set`**. One event per changed key. Actor: none (the operator is not a member). Outcome digest: `sha256("forma:allowance-set:v1" ‖ 0x00 ‖ key ‖ 0x00 ‖ before ‖ 0x00 ‖ after)`, where a missing row is the word `default`; recomputable from the receipt.
- No new admission, workspace, control or data kind. Renewal reuses 0026's `entitlement.extended`; the share revocation reuses `share.revoked`.
- ADR-007 debt, recorded as 0008, 0023, 0024, 0025 and 0026 did: D7.8's closed operator list gains one kind; D7.1 gains three `genui_admit` definers; D7.12's bound moves; D7.19's operator writes `organization_allowances`.

### 4.6 A13's minimum: what a later tiers step extends

A plan, after 0027, is the set of an organization's allowance rows. Resolution is: the organization's row, else the deployment default. The tiers step adds `genui_private.plans`, `genui_private.plan_allowances(plan, key, value)` and `genui.organization_plans(organization_id, plan)`, and one arm in the resolver: the organization's row, else its plan's row, else the default. Nothing 0027 creates moves: the keys are already plan keys, overrides stay overrides, and the usage tables are already what metering and billing read. What 0027 deliberately does not hold: a plan name, prices, seats, storage or guest caps (no such limit exists in code today, and this release only converts limits that exist), or a billing identifier.

## 5. The service (Rust)

### 5.1 The allowance keys

| Key | Fallback (today's value) | Where the fallback lives | Range | Read by |
| --- | --- | --- | --- | --- |
| `ai_calls_per_member_per_day` | 80 | `model.rs:94`, `GENUI_MODEL_DAILY_CALLS_PER_MEMBER` | 0–100,000 | `admit_model_call` |
| `ai_calls_per_day` | 1,000 | `model.rs:86`, `GENUI_MODEL_DAILY_CALLS` | 0–1,000,000 | `admit_model_call` |
| `mcp_calls_per_token_per_hour` | 120 | `limits.rs:88`, `GENUI_LIMIT_MCP_TOKEN_PER_HOUR` | 1–100,000 | `mcp/mod.rs:464` |
| `mcp_calls_per_member_per_hour` | 240 | `limits.rs:93`, `GENUI_LIMIT_MCP_MEMBER_PER_HOUR` | 1–100,000 | `mcp/mod.rs:465` |
| `agent_token_mints_per_member_per_hour` | 10 | `limits.rs:97`, `GENUI_LIMIT_AGENT_TOKEN_MINTS_PER_HOUR` | 1–100,000 | `mcp/tokens.rs:216` |
| `agent_tokens_per_member` | 10 | `storage/agents.rs:31` | 0–100 | `storage/agents.rs:156` |
| `member_writes_per_hour` | 120 | `limits.rs:77` | 1–100,000 | `limits.rs:228` and its 12 callers |
| `command_writes_per_hour` | 300 | `limits.rs:84` | 1–100,000 | `limits.rs:233`, `commands/routes.rs:504` |
| `membership_days` | 30 | `0023_consent_names_org_admin.sql:311` | 1–400 | `admit_redemption`, `extend-entitlement --plan-length` |

A value of 0 for an AI key turns AI off for that organization (a pause switch). The hourly keys start at 1 because a zero window would lock members out of writing.

**What stays a deployment or compiled limit, and why.** The sign-in, invitation, resend, callback and lookup-failure windows (`limits.rs:37-71`) are keyed by network address before any organization is known, and they protect fAuth and SES, not a customer's plan. `MAX_KEYS` (`limits.rs:20`) is a memory bound. `MAX_LIVE_SHARES` (`shared_access.rs:17`) can become a key later with no schema change; it is not in APP-222's list and nothing asks for it yet.

### 5.2 The AI path, by file

- `app/src/storage/usage.rs` (new): the ledger over the workspace pool. `admit`, `record`, `today` (the organization's day, per member and per source) and `allowances`, each in a non-member transaction with organization scope (`Transaction::begin_nonmember`, `storage/authorization.rs:369`), because the model client holds only the caller's ids, not a session.
- `app/src/composer/model.rs`:
  - a `UsageLedger` trait; `Anthropic::new(key, endpoint, ledger)` requires one, so no client can exist uncounted;
  - `admit` (`:760`) becomes the ledger call. The member's and the organization's deployment defaults and the ceiling are passed in;
  - `ModelError::DailyCap` carries which limit refused, the allowance and the reset time, so `daily_limit_for` (`:529`) and `daily_limit_text_for` (`:502`) stop re-reading counters after the fact;
  - `log_refused` (`:937`) and `log_threshold` (`:986`) keep their events and fields, fed from the definer's answer, so APP-219's metric filters and alarms keep working unchanged;
  - after a reply, `record` adds the tokens. A failure to record is logged and never fails the member's call (the tokens are also on the `model.call` line);
  - `DailyCap` stays as the breaker of D11. `MemberDailyCap` moves under `#[cfg(test)]` as `MemoryLedger`, with its existing tests;
  - the two peek methods (`:674`, `:679`) become one asynchronous ledger read.
- The clients' constructors take the ledger: `composer/mod.rs:187`, `actions/mod.rs:205`, `widgets/customize.rs:290`, wired in `main.rs:313` and `:349-352`.
- The 16 refusal sites pass the refusal through instead of re-judging: `composer/routes.rs:438` and `:1314`, `composer/talk.rs:374`, `:473`, `:834`, `:921`, `actions/assistant.rs:384`, `actions/routes.rs:593` and `:630`, `widgets/routes.rs:288`, `boxes/ask.rs:761`, `boxes/routes.rs:1294`, `mcp/tools.rs:730` and `:1684`, `slack/flows.rs:484` and `:1190`.
- Pins: `storage/pool.rs` (version literal 27), `storage/catalog.rs` (`catalog-v27.json`, `BOUND`), `storage/managed_qualification.rs` (the catalog include, and `SOURCES` gains every new source file, the gap PR #163 hit).

Cost on the request path: two short statements per model call on the workspace pool (admit before, record after). The model call itself runs outside any transaction. At the ceiling of 1,000 calls a day that is 2,000 statements a day.

### 5.3 The hourly windows, by file

- `app/src/http/allowances.rs` (new): `AllowanceKey` (the closed list, ranges and fallbacks of 5.1) and `Allowances`, a per-organization map behind a read lock. Reads are synchronous and never touch the database.
- A background task beside the session sweep (`main.rs:392`) reloads every registry organization's allowances every 60 seconds through `genui_private.organization_allowances`. A failed reload keeps the last good map and logs `allowances.refresh_failed`. A value outside its key's range is ignored and logged, and the fallback applies. So a change by `set-allowance` reaches the hourly windows within 60 seconds with no restart; the AI limits read the row inside the definer and change at once.
- `app/src/http/limits.rs`: `Limiter` holds the map. `admit_member_write` (`:228`) and `admit_command_write` (`:233`) build their window from the organization's value, else the constant. The MCP and mint windows resolve the organization's value, else the `Deployment` setting (`:107`). An empty map gives exactly today's behavior, so the existing tests stand unchanged. The guest write window (`sharing/live.rs:406`) is keyed by a guest account under the fixed name `shared`, not by an organization, and keeps the constant.
- `mcp/mod.rs:464-465`, `mcp/tokens.rs:216`, `storage/agents.rs:156` (the live-token cap becomes a parameter).

### 5.4 `/admin` and the canvas, by file

- `app/src/storage/org_admin.rs`, `app/src/org_admin.rs`, `app/admin/build.ts` (`orgAdmin`), `app/admin/src/org-admin`: under the existing `Action::OrgAdmin` fence, the page gains
  - **AI today**: the organization's calls of its cap, tokens in and out, totals per source, and per member their calls of their allowance;
  - **Membership ends**: each member's date; a line at the top when any active member's access ends within 14 days ("3 memberships end within 14 days"), and "Ended 1 December" on a member whose access has ended;
  - **Allowances**: the organization's rows that differ from the defaults, read-only.
  A non-admin still gets the uniform 404 before any of it is read. The page stays server-rendered with no script.
- The member's canvas: when their own entitlement ends within 14 days, one notice from the closed set the canvas already renders (the `member_name.rs` notice pattern): "Your access to this workspace ends on 14 January. Ask your workspace owner to renew it." It reads only the member's own row.
- `app/admin/src/canvas/daily-limit.ts`: the sentence takes the number from the body (section 6).

### 5.5 "Sign out everywhere" (APP-238), by file

- `app/src/storage/sessions.rs:1166`: after `advance` (which holds the member's row `FOR UPDATE`) and before the session delete, in the same transaction: `UPDATE genui.live_work_shares SET revoked_at = clock_timestamp(), version = version + 1 WHERE organization_id = $1 AND sponsor_id = $2 AND revoked_at IS NULL AND expires_at > clock_timestamp() RETURNING share_id, app_id, work_id, version`, then one `share.revoked` event per share on the workspace chain with the digest `change_live_share` uses (`shared_access.rs:198-220`, `:483`). At most 100 shares (`MAX_LIVE_SHARES`).
- Lock order is membership then share rows, the order `change_live_share` already takes (`fence_member` then the share `FOR UPDATE`, `shared_access.rs:472-475`), so the two cannot deadlock.
- A single-session sign-out (`sign_out`, `sessions.rs:1141`) revokes nothing: only "everywhere" is the answer to a suspected compromise, and ADR-014's 2026-11-15 amendment exists so an ordinary sign-out does not kill a friend's link.
- A repeat finds no live share and writes no event. The guest's link is removed at their next read, audited on their own chain, as for any revocation (ADR-014 addendum, "What still removes a link").
- The sign-out-everywhere page says so before the member confirms: "This also ends the 3 guest links you shared."
- ADR-014 gets a dated amendment closing the residual its 2026-11-15 amendment accepted, and the runbook's "suspected stolen session" paragraph (`docs/operations/TRIAL-RUNBOOK.md:323`) loses its by-hand "also revoke your guest shares" step.

## 6. What a person sees when an allowance is used up

| Limit | Status and body | Words |
| --- | --- | --- |
| The member's AI allowance | 429 `{"code":"daily_limit","scope":"member","allowance":10,"status":429}`, `Retry-After` to 00:00 UTC | "You've used your 10 AI requests for today. Building apps and Ask resume for you at 00:00 UTC; your apps and entries keep working." |
| The organization's AI cap | 429 `{"code":"daily_limit","scope":"organization","allowance":1000,"status":429}`, same header | "Today's AI limit for this workspace is reached. Building apps and Ask pause until midnight UTC; your apps and entries keep working." |
| The deployment ceiling | 429 `{"code":"daily_limit","status":429}` (today's exact body; it names no scope or number, so it says nothing about other organizations) | the workspace sentence above |
| An hourly window (MCP, writes, commands, mints) | 429 `too_many_requests` with `Retry-After`, unchanged | unchanged |
| The ledger unreachable | 503 `unavailable`, unchanged | the route's existing outage words |

- MCP and Slack answer with the same sentences as text (`mcp/tools.rs:730`, `:1684`; `slack/flows.rs:484`, `:1190`).
- A client that does not find `allowance` in the body shows today's sentence without the number, so an old page open across the release still reads correctly.
- A refused call counts nothing and sends nothing. A member at their allowance is told it is theirs whatever the organization's count is.
- Lowering an allowance below what a member has already used today refuses their next call; nothing is taken back. The 80 % and 100 % events for that day may not fire (the count never crossed the new line); the 429 line `model.call … refused_cap` still does.

**Contract edition: none.** No file under `contracts/` changes. `allowance` is a new member of a body the contract does not define (fact 4); the name avoids the contract's own `limit` member. The model stub and `Source` are unchanged.

## 7. The operator (Python and ops)

- `app/runtime/runtime.py`: `DATABASE_SCHEMA_VERSION = 27`, `CATALOG_BOUND = 1048576`.
- `app/runtime/admission_operator.py`:
  - `OPERATOR_KINDS` gains `allowance.set`; `ALLOWANCE_KEYS` holds the keys and ranges of 5.1;
  - **`set-allowance --organization <org> --key <key> (--value <n> | --default)`**: the `set_role` shape (`:1370`). Refuses before any connection `key_refused` and `value_refused`; then `begin`, `allowance_unsupported` below schema 27, the organization active `FOR SHARE`, the row `FOR UPDATE`. The same value again commits nothing and writes no event (`changed: false`). Otherwise the upsert (or the delete for `--default`), one `allowance.set` event, and the row's `set_event_id` in one transaction. The result names the key, the value before and after, and the event;
  - **`list-allowances --organization <org>`**: read-only; every key with its effective value and whether it is the organization's row or the default;
  - **`extend-entitlement … --plan-length`** (with `--principal` or `--all-active`, instead of `--until`): the target is the database's `now()` plus the organization's `membership_days`, through 0026's definer, with its refusals and its `entitlement.extended` events;
  - `STATS_TABLES` (`:1067`) gains the three new tables, so the restore drill's diff covers them;
  - `erase-member`'s proof needs no change: the foreign key makes it cover `model_usage_daily`.
- `app/runtime/qualify_tenant_schema.py`: the three definers in `ADMIT_FUNCTIONS` (owner, `STRICT`, search path, no `PUBLIC` execute, volatility), the tables' policies and grants, the operator kind list, the two restated bodies.
- `app/operator/overrides.json`: `admission-set-allowance`, `admission-list-allowances`, `admission-extend-entitlement-plan-length` and its `-all` form.
- `ops/promotion/admission.py`: fronts `set-allowance` and `list-allowances` with receipts, refused while a deployment holds the lock like the other fronts; `extend-entitlement` accepts `--plan-length`.
- The three Dockerfile allowlists that name the migration files; `scripts/dev/campaigns.tsv` and `.github/workflows/tenant-foundation.yml` for the new campaign.
- **No infrastructure change.** No new environment setting, secret or stack parameter, so the CDK digest is unchanged, which a schema release requires. The alarm descriptions that say "raise `GENUI_MODEL_DAILY_CALLS` only with a release" (`ops/monitoring/observability.json:257`, `:275`) are corrected to name `set-allowance` at the monitoring stack's next update; that update is an AWS write and is Victor's.
- Docs with the build: runbook sections for `set-allowance`, the plan-length renewal and the drill rule of section 9; ADR-007 and ADR-014 amendments; `docs/README.md`.

## 8. Tests, campaigns and break-and-restore

**Unit and fixture tests**

- `model.rs`: the existing cap tests run against `MemoryLedger`; a property test drives one random sequence of calls through `MemoryLedger` and through the definer and requires the same outcomes; the 429 bodies of section 6; no line or body carries a prompt, a reply or a name.
- `limits.rs` and `allowances.rs`: a lowered value refuses sooner; an empty map equals today's numbers; an out-of-range or unknown key is ignored; a failed reload keeps the last map. The Rust and Python key lists are compared by a test.
- `test_admission_operator.py`: `set-allowance` (set, the same value again writes nothing, `--default`, every refusal with the dump unchanged, one event per change with a recomputable digest, `verify`); the 26 → 27 migration test (both commands refuse below 27 and write nothing; the runner applies 0027; tables, policies, grants and definers exact); a redemption with `membership_days` 45 gives 45 days and without a row 30; `--plan-length`; an erase of a member with usage rows passes its proof and leaves the organization total.
- `ops/promotion/test_admission.py`: the new fronts against the fake AWS, with receipts and every refusal.
- Admin TypeScript: the sentence shows the body's number; a grep finds no hard-coded allowance number in client copy.

**Campaigns** (`just campaign <name>`; all in CI)

- **`model-usage`** (new, tenant-foundation): the count survives a restart of the service under test; two store sets on one database share one allowance; 50 concurrent calls against a limit of 10 admit exactly 10 and report each threshold once; an organization row overrides the default and a second organization keeps the default; the deployment ceiling holds across two organizations; a new UTC day starts at zero; tokens land on both rows; a value of 0 refuses the first call. Isolation: with organization A's scope a call naming B returns no row; the workspace role cannot insert, update or delete a usage row or read the deployment row; the data role reads nothing.
- **`composer`** and **`mcp`**: after `set-allowance … 10`, the eleventh call answers the 429 of section 6 with `"allowance":10`; a lowered MCP key refuses sooner within 60 seconds.
- **`live-sharing`**: the check at `storage/shared_campaign.rs:424-480` is split. A single sign-out still leaves the guest reading (ADR-014's amendment). Sign-out everywhere now leaves every guest read, query, release and resolution `Denied`, management shows the shares revoked, the workspace chain holds one `share.revoked` per share, a second sign-out everywhere adds none, and another sponsor's shares in the same organization are untouched.
- **`member-lifecycle`** (PR #163's campaign) and **`invite`**: the plan-length extension; the redemption length.
- **`org-admin-routes`**: the usage and membership columns for an admin; the uniform 404 for a member, with no usage row read.

**Break-and-restore**, in the form PR #163 used: break the source, repin the manifest and regenerate `catalog-v27` so the break reaches the tests, run the guarding test, restore, regenerate, compare SHA-256. Recorded under `evidence/APP-222/`.

| # | Break | Must fail |
| --- | --- | --- |
| a | Drop the member comparison in `admit_model_call` | `model-usage`: more than 10 of 50 admitted |
| b | Drop the organization-scope guard in `admit_model_call` | `model-usage`: the cross-organization call writes a row |
| c | Drop `tenant_scope` on `model_usage_daily` | the qualifier and `model-usage` isolation |
| d | Read the day row without `FOR UPDATE` | `model-usage`: over-admission or a threshold reported twice under concurrency |
| e | `admit_redemption` ignores `membership_days` | the 45-day redemption test |
| f | Remove the usage pair from `erase_member` | the erase test: `erase_incomplete`, everything rolled back |
| g | `set-allowance` skips the audit append | the one-event-per-change test and `verify` |
| h | The service ignores the allowance map | `mcp`: the lowered value does not refuse sooner |
| i | `sign_out_all` without the share update | `live-sharing`: the guest still reads |

**Review tiers** ([QUALITY-GATES.md](QUALITY-GATES.md)): the migration, the definers, the ledger path and `sign_out_all` are Tier A (full review, fix, recheck of the fixed surface). The `/admin` page, the copy and the operator fronts are Tier B.

## 9. Release steps

1. **Before the release PR**: 0026 merged and H executed and verified. The 0027 build rebases on that `main`, regenerates `catalog-v27.json` and the manifest (v1–v26 byte-identical), and passes `just ci`, the qualifier and `python3 scripts/check-schema-pins.py`.
2. **The release record**, its own reviewed PR as for A, B and H: `ops/promotion/schema-release.json` and the pins in `ops/promotion/schema_release.py` (from 26, to 27, both pairs of digests, the unchanged infrastructure digest, an expiry), with the evidence file. New scan findings need their disposition bound to the `to` contract.
3. **Announce the window** to the members the day before (the class guide's announced-window rule). The release signs every member out (ADR-007 D7.18) and resets the hourly windows and the in-memory counters, as every release does. The day's AI counts start at zero in the ledger from activation.
4. **Approve** outside 05:00–05:45 UTC (the backup window). The summary must show `schema_release: {from_version: 26, to_version: 27, …}`, the sequence starting with `snapshot database`, and a stop 18 hours before the current one. The pipeline snapshots, stops both services, migrates once, activates and verifies.
5. **Verify on beta**: `verify-catalog` at 27; `/health/ready` 200; signed in, one model call puts one row in the ledger and `/admin` shows it; `list-allowances` shows every key at its default; the operator chain verifies.
6. **The restore drill.** The rule this release sets for the runbook (§9, §11.2), since the repository only says "if the release requires one": *a schema release that adds a table holding organization data re-runs the drill at the new version before the first operator write that depends on the new tables.* The last drill was at schema 24 (2026-11-15). H adds no table. I adds three, so I requires one, with `admission stats` extended to them (section 7), before step 7. Members are live now, so the drill runs at the quiet end of the announced window with Victor signed out, and a difference is acceptable only in the rows the runbook already names as moving with a sign-in (sessions and audit rows) and in the usage tables; any other differing count fails the drill. It costs a few cents of RDS for the scratch copy, which is deleted in the same hour.
7. **The free-plan switch (APP-231)**, announced the day before: `admission.py set-allowance --organization $TRIAL_ORG --key ai_calls_per_member_per_day --value 10`. One task, a receipt, one `allowance.set` event, then the `/admin` readback. No release.
8. Promotion is paused again (`PROMOTION_ENABLED` false).

**Failure and rollback** follow [BETA-PROMOTION.md](../pitch/BETA-PROMOTION.md#schema-releases) unchanged. The runner applies 0027 in one transaction: exit 1 leaves the database at 26 and `restore-after-failed-migration` restores the previous release; anything after the commit is fixed forward on the candidate; restoring the snapshot is the separately reviewed operation.

**Compatibility.** 0027 adds four relations and three functions and changes no existing column. It replaces two function bodies and one policy. The service never runs across the boundary: older builds refuse the new catalog, and the release stops, migrates and starts. There is no backfill; an organization with no rows behaves exactly as today (80, 1,000, 120, 240, 10, 10, 120, 300, 30 days). `set-allowance --default` is the audited undo of any switch. Every statement of the migration fits the runner's bounds (`statement_timeout` 30 s, `lock_timeout` 5 s): the tables are new and the services are stopped when the policy and the functions change.

## 10. Risks

| Risk | Why it matters | What limits it |
| --- | --- | --- |
| 0026 is still changing | 0027 restates `erase_member` and the operator kind list from it | The build starts from the merged text; the review accepts exactly one pair and one kind of difference; break-and-restore (f) |
| The admission definer is on the path of every AI request | A bug refuses or over-admits everyone | The property test against the in-memory model, the concurrency campaign, breaks (a), (b), (d), and the in-memory breaker at the ceiling (D11) |
| A database outage now refuses AI | Before, the counters were in memory | Every model route already needs the database for its member transaction (D11) |
| Two-connection pools | Two more short statements per model call on the workspace pool | At most 2,000 a day at the ceiling; `refresh-herd` stays in CI and is read after the change |
| The deployment row is shared by every organization | One hot row | One short update per model call; no organization holds it while waiting for another lock |
| Hourly limits lag a change by up to 60 s, and survive a failed reload on the last value | An operator expects an instant effect | The runbook says so; the AI limits are immediate |
| The catalog bound | A pin missed in one place refuses every pool | `check-schema-pins.py` requires the four values to agree |
| Sign-out everywhere now ends guest links | A member may not expect it | The page says how many links end, before the confirmation; a single sign-out is unchanged |
| A lapsed member can only be revived by the operator (D9) | The Dec 1 incident again, for an absent member | The 14-day warnings to the member and on `/admin`; `--plan-length --all-active` is one task |
| Two schema releases close together (H, then I) | Review load, two outages, 36 hours of stop | I waits for H to be verified; nothing in I has a date that forces it |
| An allowance row with a wrong value | AI off, or far too generous | Ranges in the operator and again on read; `list-allowances` after every change; the `/admin` panel shows non-default rows |

## 11. What is Victor's

- **Every allowance number other than the free plan's 10 AI calls a day per member** (his decision of 2026-11-15): the organization's daily cap, the MCP and write windows, `membership_days`, and any bundle for a paid plan. This design ships today's numbers as the defaults and changes none.
- **Whether free memberships lapse at all** (D9's deferred rolling rule). It is pricing.
- **Money.** Release I adds no AWS resource and no recurring cost. The restore drill costs a few cents of RDS. The Anthropic limit is unchanged; the ceiling of 1,000 calls a day stays.
- **The approvals**: the one approval of release I's promotion, the drill, and the monitoring stack update that corrects the alarm text.
- **The outside actions**: the announcement of the release window and of the switch to the members.

## 12. Build order

| # | Slice | Ticket | Tier | Size |
| --- | --- | --- | --- | --- |
| 1 | Migration 0027, the pins, the bound, the qualifier, `set-allowance`, `list-allowances`, the Python tests | APP-222 B (with APP-239's `admit_redemption` change) | A | M |
| 2 | The ledger, `model.rs`, the 16 refusal sites, `model-usage`, the property test | APP-222 B | A | L |
| 3 | The allowance map and the hourly windows | APP-222 B | A | M |
| 4 | `/admin` usage; the limit sentences | APP-222 B, APP-231 | B | S |
| 5 | `--plan-length`, the lapse warnings on `/admin` and the canvas | APP-239 | B | S |
| 6 | Sign-out everywhere revokes guest shares; the ADR-014 amendment | APP-238 | A | S |
| 7 | The release record, the release, the drill | APP-222 B | A | S |
| 8 | The switch | APP-231 | – | XS |

Slices 1 to 3 are sequential (each needs the one before). Slices 4, 5 and 6 are independent of each other; 6 is independent of everything. About 4 to 5 build days with the reviews, by the sizes above.
