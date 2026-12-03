# Break-and-restore evidence: release I (migration 0027; APP-222 part B, APP-238, APP-239; 2026-12-03)

Branch `feat/release-i-allowances`, worktree `forma-erase`, migration 0027 (not applied anywhere). The method is the one of [APP-229's 2026-12-02 record](../APP-229/break-and-restore-2026-12-02.md). Each break edits one rule in place with a script and runs the test that guards the rule. It records the failing assertion, then restores the exact bytes. The restore is checked by comparing SHA-256 with the state before the break, for the edited file, `0027_plans_and_allowances.sql`, `catalog-v27.json` and `manifest.json`.

A break in the migration also repins the manifest and regenerates `catalog-v27.json` from the broken SQL in the disposable PostgreSQL (`app/runtime/generate_schema_catalog.py`), so the break reaches the test and not the catalog pin. The generator output for v1–v26 was compared with the committed files every time and was byte-identical every time. One script ran once, unattended, in the session scratchpad (`breaks27.py`). The lines quoted below are copied from its log. The script and the log are not committed.

Before every break: `0027_plans_and_allowances.sql` `b5515779…85cb`, `catalog-v27.json` `ccdc5b4c…5ef8`, `manifest.json` `369734ab…a96e`, `admission_operator.py` `fd62dcc3…2aa0` (branch head `3de33980`, before this record).

| # | Break | Guarding test | Failed | Restored byte-identical |
| --- | --- | --- | --- | --- |
| a | `IF v_member>=v_mlimit THEN` becomes `IF false THEN`. | `AllowanceTests.test_fifty_concurrent_calls_against_ten_admit_exactly_ten` | yes | yes |
| e | `coalesce(genui_private.allowance(p_org,'membership_days'),30) AS days` becomes `30 AS days`. | `AllowanceTests.test_a_redemption_takes_the_plan_length_and_keeps_the_codes_role` | yes | yes |
| f | `'model_usage_daily'` leaves the relation list. | `EraseFollowUpTests.test_erase_member_removes_their_usage_rows_the_answers_others_pinned_over_their_work_and_their_unredeemed_code` | yes | yes |
| m1 | the `member_cards` predicate loses ` OR read_apps&&$3 OR read_works&&$12`. | the same erase test | yes | yes |
| m2 | the unredeemed-sibling arm of `v_codes` (`OR NOT EXISTS (… code_redemptions …)`) becomes `OR false`. | the same erase test | yes | yes |
| j | the two `PERFORM … FOR UPDATE` lines swap, with a 20 ms `pg_sleep` between them so the window is reliable. | `AllowanceTests.test_records_beside_admissions_never_deadlock_and_every_count_adds_up` | yes | yes |
| k | the membership insert writes `'member'` instead of `v_code.role`. | `AllowanceTests.test_a_redemption_takes_the_plan_length_and_keeps_the_codes_role` | yes | yes |
| g | `event = append(c, org, "allowance.set", …)` becomes a fresh UUID with no event. | `AllowanceTests.test_set_allowance_is_one_audited_event_per_change_and_refuses_before_writing` | yes | yes |
| keys | `AgentTokensPerMember => 0..=100` becomes `0..=99` in `app/src/http/allowances.rs`. | `PureTests.test_the_service_and_the_operator_hold_the_same_keys_and_ranges` | yes | yes |
| h | `Limiter::hourly` drops the organization's value (`.and(None::<i64>)`). | `http::limits::tests::an_organizations_allowance_sets_its_hourly_windows` | yes | yes |
| batch | `link_events` stops advancing `previous`. | `storage::definitions::tests::a_batch_links_every_event_exactly_as_one_append_at_a_time` | yes | yes |
| i | the update's predicate gains `AND false`. | `just campaign model-usage` | yes | yes |

## (a) `admit_model_call` without the member comparison

Break: `IF v_member>=v_mlimit THEN` becomes `IF false THEN`. Guard: `AllowanceTests.test_fifty_concurrent_calls_against_ten_admit_exactly_ten`.
Broken SQL `85b53d014776…`, broken catalog `0684c44b03e7…`, v1–v26 identical: True.

```
self.assertEqual(sorted(r[0] for r in rows), ["admitted"] * 10 + ["member_limit"] * 40)
AssertionError: Lists differ: ['adm[112 chars]d', 'admitted', 'admitted', 'admitted', 'admit[432 chars]ted'] != ['adm[112 chars]d', 'member_limit', 'member_limit', 'member_li[592 chars]mit']
FAILED (failures=1)
```

Restored: all four files byte-identical to before; the test passes on the restored tree.

## (e) `admit_redemption` ignores `membership_days`

Break: `coalesce(genui_private.allowance(p_org,'membership_days'),30) AS days` becomes `30 AS days`. Guard: `AllowanceTests.test_a_redemption_takes_the_plan_length_and_keeps_the_codes_role`.
Broken SQL `cbcdc1e32466…`, broken catalog `80550f00b730…`, v1–v26 identical: True.

```
self.assertEqual(days, 45)
AssertionError: Decimal('30.0000000000000000') != 45
FAILED (failures=1)
```

Restored: all four files byte-identical to before; the test passes on the restored tree.

## (f) `erase_member` without the usage pair

Break: `'model_usage_daily'` leaves the relation list. Guard: `EraseFollowUpTests.test_erase_member_removes_their_usage_rows_the_answers_others_pinned_over_their_work_and_their_unredeemed_code`.
Broken SQL `9626b84e1524…`, broken catalog `40d93575ad1a…`, v1–v26 identical: True.

```
self.assertEqual(p.returncode, expect, p.stderr[-400:])
AssertionError: 1 != 0 : {"refused": "erase_incomplete"}
FAILED (failures=1)
```

Restored: all four files byte-identical to before; the test passes on the restored tree.

## (m1) PR #163 recheck 3 MINOR: another member's pinned answer over the erased member's work

Break: the `member_cards` predicate loses ` OR read_apps&&$3 OR read_works&&$12`. Guard: the same erase test.
Broken SQL `be39005cdb8e…`, broken catalog `15ccb5d8420c…`, v1–v26 identical: True.

```
self.assertEqual(p.returncode, expect, p.stderr[-400:])
AssertionError: 1 != 0 : {"refused": "erase_incomplete"}
FAILED (failures=1)
```

Restored: all four files byte-identical to before; the test passes on the restored tree.

## (m2) PR #163 recheck 3 MINOR: a code for the same person that nobody redeemed

Break: the unredeemed-sibling arm of `v_codes` (`OR NOT EXISTS (… code_redemptions …)`) becomes `OR false`. Guard: the same erase test.
Broken SQL `f00346c09354…`, broken catalog `ca31fd6505b0…`, v1–v26 identical: True.

```
self.assertEqual(p.returncode, expect, p.stderr[-400:])
AssertionError: 1 != 0 : {"refused": "erase_report_refused"}
FAILED (failures=1)
```

Restored: all four files byte-identical to before; the test passes on the restored tree.

## (j) `record_model_usage` locks the member's row before the organization's

Break: the two `PERFORM … FOR UPDATE` lines swap, with a 20 ms `pg_sleep` between them so the window is reliable. Guard: `AllowanceTests.test_records_beside_admissions_never_deadlock_and_every_count_adds_up`.
Broken SQL `ab69d30316ba…`, broken catalog `7872bfc85adb…`, v1–v26 identical: True.

```
self.assertEqual(errors, [])
AssertionError: Lists differ: ['LockNotAvailable:55P03', 'LockNotAvailab[2527 chars]P03'] != []
FAILED (failures=1)
```

Restored: all four files byte-identical to before; the test passes on the restored tree.

## (k) `admit_redemption` restated without the code's role (0023's body)

Break: the membership insert writes `'member'` instead of `v_code.role`. Guard: `AllowanceTests.test_a_redemption_takes_the_plan_length_and_keeps_the_codes_role`.
Broken SQL `3cb6b2423827…`, broken catalog `2cfb3e68a5b4…`, v1–v26 identical: True.

```
self.assertEqual(self.query("SELECT role FROM genui.memberships WHERE organization_id=%s AND principal_id=%s", (ORG, principal)), [("viewer",)])
AssertionError: Lists differ: [('member',)] != [('viewer',)]
FAILED (failures=1)
```

Restored: all four files byte-identical to before; the test passes on the restored tree.

## (g) `set-allowance` skips the audit append

Break: `event = append(c, org, "allowance.set", …)` becomes a fresh UUID with no event. Guard: `AllowanceTests.test_set_allowance_is_one_audited_event_per_change_and_refuses_before_writing`.

```
self.assertEqual(self.last_operator_event(), ("allowance.set", None, None, None))
IndexError: list index out of range
FAILED (errors=1)
```

Restored: all four files byte-identical to before; the test passes on the restored tree.

## (D6) the service's key list and the operator's differ

Break: `AgentTokensPerMember => 0..=100` becomes `0..=99` in `app/src/http/allowances.rs`. Guard: `PureTests.test_the_service_and_the_operator_hold_the_same_keys_and_ranges`.

```
self.assertEqual(ranges, {key: (low, high) for key, (low, high, _, _) in op.ALLOWANCE_KEYS.items()})
AssertionError: {'ai_[215 chars]0), 'member_writes_per_hour': (1, 100000), 'co[96 chars]400)} != {'ai_[215 chars]0), 'agent_tokens_per_member': (0, 100), 'memb[97 chars]400)}
FAILED (failures=1)
```

Restored: all four files byte-identical to before; the test passes on the restored tree.

## (h) the service ignores the allowance map

Break: `Limiter::hourly` drops the organization's value (`.and(None::<i64>)`). Guard: `http::limits::tests::an_organizations_allowance_sets_its_hourly_windows`.

```
assertion failed: limits.admit_member_write(ORG, "m").is_err()
failures:
test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 605 filtered out; finished in 0.00s
error: test failed, to rerun pass `-p forma-app-platform --lib`
```

Restored: all four files byte-identical to before; the test passes on the restored tree.

## (5.5) the batch append links every event to the head

Break: `link_events` stops advancing `previous`. Guard: `storage::definitions::tests::a_batch_links_every_event_exactly_as_one_append_at_a_time`.

```
right: Linked { id: "00000000-0000-4000-8000-000000000102", sequence: 9, previous: "sha256:93ccda8a789dc38ab37bab525328c130adc9ad0b43e1dac3dd5fa3b9bf3c4ccd", hash: "sha256:90d738a5f3f8c6957dc7321bd873480d2c83f84b7b2031dd39d4092d59af571c" }
failures:
test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 605 filtered out; finished in 0.00s
error: test failed, to rerun pass `-p forma-app-platform --lib`
```

Restored: all four files byte-identical to before; the test passes on the restored tree.

## (i) `sign_out_all` without the share update

Break: the update's predicate gains `AND false`. Guard: `just campaign model-usage`.

```
thread 'release-i-model-usage-campaign' (52396439) panicked at app/src/storage/model_usage_campaign.rs:493:5:
the guest is refused after sign-out everywhere
thread 'storage::model_usage_campaign::native_model_usage_campaign' (52396438) panicked at app/src/storage/model_usage_campaign.rs:82:10:
error: test failed, to rerun pass `-p forma-app-platform --lib`
```

Restored: all four files byte-identical to before; the test passes on the restored tree.

## Not run, and why

- (b) Dropping the organization-scope guard in `admit_model_call`, (c) dropping `tenant_scope` on `model_usage_daily`, and (d) reading the day row without `FOR UPDATE` were not run in this pass. Their guards exist: `AllowanceTests.test_the_usage_tables_are_tenant_scoped_and_only_the_definers_write_them` for (b) and (c), the qualifier's policy check for (c), and the 50-way concurrency test for (d). They are listed as remaining on APP-222.
- (m2) is caught by the operator's own report check (`erase_report_refused`: the definer's code list must contain every unredeemed sibling code) before the proof's `erase_incomplete`. In both cases the erasure is rolled back whole.
- (j) adds a 20 ms sleep between the reversed locks so the deadlock window opens reliably on a fast local machine; without the reversal, the same test commits 50 admissions beside 50 records with no 40P01 or 55P03.

## PR #193 review fixes (2026-12-03, second pass)

Same method and the same kind of unattended scratchpad script (`breaks193.py`, not committed). Before every break: `0027_plans_and_allowances.sql` `a02ad508…721e`, `catalog-v27.json` `5716b090…c70e`, `manifest.json` `386acd41…167b`, `admission_operator.py` `9ae4c9c8…7538`, `model.rs` `c44587b7…d8e9`. Each SQL break repinned the manifest and regenerated `catalog-v27.json`; v1–v26 were byte-identical every time. Every restore was byte-identical for all five files.

| # | Break | Guarding test | Failed | Restored byte-identical |
| --- | --- | --- | --- | --- |
| m3 | erase_member's `IF cardinality(v_live)>0 THEN` becomes `IF false THEN` (a live sibling code no longer refuses). | `EraseFollowUpTests.test_erase_member_removes_their_usage_rows_…_and_their_unredeemed_code` | yes | yes |
| m4 | the "still redeemable" arm of `v_live` (`a.status='active' AND a.expires_at>now()`) becomes `false`. | the same erase test | yes | yes |
| lock | `set_allowance` loses its `pg_advisory_xact_lock` line. | `AllowanceTests.test_set_allowance_twice_at_once_for_a_new_key_writes_one_event` | yes | yes |
| breaker | `Anthropic::admit` checks the breaker after the ledger again (`if false` before it, `if !self.cap.take(now) { refuse }` after admission). | `composer::model::tests::a_full_breaker_refuses_before_the_ledger_counts_anything` | yes | yes |

m3 (broken SQL `d27225598f94…`, catalog `056641fc55f5…`): the operator's own live-sibling check (`ERASE_LIVE_SIBLING_CODES`, read before the definer) refuses the erasure past a live code and rolls it back.

```
AssertionError: {'refused': 'erase_incomplete'} != {'refused': 'sibling_code_live', 'code_ids': ['6d9ff3a[107 chars]58']}
FAILED (failures=1)
```

m4 (broken SQL `89427f5f93fe…`, catalog `bb4f48f1b3e4…`): the definer still refuses for the codes with an open invitation but omits `unsent_live` (redeemable, create failed); the operator's comparison of the two lists refuses.

```
AssertionError: {'refused': 'erase_report_refused'} != {'refused': 'sibling_code_live', 'code_ids': ['51d8900[107 chars]16']}
FAILED (failures=1)
```

lock: both runs read `default` and both wrote an event.

```
AssertionError: Lists differ: [(True, None), (True, None)] != [(False, 26), (True, None)]
FAILED (failures=1)
```

breaker: the refused call was counted on the member.

```
thread 'composer::model::tests::a_full_breaker_refuses_before_the_ledger_counts_anything' panicked at app/src/composer/model.rs:1978:9:
assertion `left == right` failed
  left: 1
 right: 0
```

The first-pass row m2 (`OR NOT EXISTS (… code_redemptions …)` becomes `OR false`) no longer names text in the file: the sibling arm of `v_codes` is now `OR a.code_id=ANY(v_sibs) AND NOT (a.code_id=ANY(v_live))`. The same guard holds it (the operator requires the definer's `code_ids` to contain every ended sibling, `erase_report_refused`). It was not re-run.
