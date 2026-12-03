# APP-021 evidence: exact arithmetic, units, instants and unknown values at the engine

**Author evidence, not acceptance.** Recorded 2026-12-03 on branch `feat/app-021-exact-arithmetic`, cut from `feat/app-020-query-grammar` at `c956b881` (PR #203, open). [PR #212](https://github.com/getforma-dev/forma-app-platform/pull/212) is stacked on #203. One Apple-silicon Mac (Darwin arm64), local Docker, the checkout's locked `app/runtime/.venv` (DuckDB 2.0.0). Nothing touched AWS or beta, no model was called, no migration, no contract file and nothing under `infra/` changed. An independent review of PR #212 ran on 2026-12-03 (no BLOCKER, no MAJOR, 4 MINOR, 4 NIT); what it changed is in [Review fixes](#review-fixes-2026-12-03) and the sections below are brought up to date with it.

## What this slice delivers

| Part | Where | What it does |
| --- | --- | --- |
| S02 fixture, recomputed | `app/runtime/test_query_worker.py`, `app/src/query/tests.rs` (`engine_child_campaign`) | From the six-event revision: five events, 1,140,000 bytes and exactly 114,000 bytes a minute over the ten-minute window. E6 sits on the window's end and is left out. |
| Other fixtures | `test_query_worker.py` | The APP-011 oracles of `boundaries`, `canary` and `ops-runner`, and Spend Review's 64,000 cents and 45,000-cent queue, each recomputed from its own file. |
| Units | `app/runtime/query_engine.py` (deviation 8: `ratio_unit`, `literal_parameter`) | A ratio's unit is `<numerator unit>_per_<denominator unit>` or the query is refused with `unit_refused`. A count's side is the definition's own word, never a field's unit or currency and never a rate. A filter literal in another unit or at another decimal scale is `unit_refused`. |
| Currency | `query_engine.py` (`compile_plan`, `literal_parameter`) | A money field that is not USD at exponent 2, and a money literal in another currency than its column: `currency_refused`. |
| Instants and dates | `query_engine.py` (`INSTANT`, `instant`, `DATE`) | A window bound and a timestamp literal are the contract's fixed-width UTC whole second in ASCII digits. A date literal is the fixed-width `YYYY-MM-DD`. |
| Stored types | `query_engine.py` (`PHYSICAL`, `check_stored_types`) | Before a query runs, every declared column of the Parquet file must be stored as its normalized type. |
| Record cells | `query_engine.py` (`RECORD_CELL`, `check_record_cells`) | Before a query over a records input runs, every declared cell of the snapshot must be the scalar the Rust parent writes. `read_json` alone casts what it finds. |
| Numbers | `query_engine.py` (`safe_integer`, `unsafe_number`, `encode_rows`) | A JSON number in the request is a safe integer. A released integer has at most 38 digits. No float and no fixed-point value is read as a number or released. |
| Unknown values | `query_engine.py` (`compile_plan`) | Every `sum` refuses an unknown value with `unknown_value_in_aggregate`, with or without a ratio. |
| The refusal a person sees | `app/src/query/page.rs` (`Reason::refused`), `worker.rs` (`refused_problem`), `routes.rs`, `sharing/live.rs`, `mcp/tools.rs`, `app/admin/src/canvas/queries.ts` | An unknown value under a total and a zero denominator have their own sentence and their own problem code. Every other engine refusal stays the uniform `query_refused`. |

## Decisions made here

Victor delegated product and design calls to the coordinator (2026-11-28). These were made in this slice and are also in the ticket's Log.

1. **A ratio's unit is derived, never declared freely.** `output_unit` must be `<numerator unit>_per_<denominator unit>`. The sum of an integer field has that field's unit. The window has `minute`. A constant has its declared unit. A count has no declared unit in the contract, so its side is the definition's own word (`byte_per_event`). That word is never the unit of an integer or decimal field of the input, never the currency of a money field, and never holds the word `per`: a count of events labelled `byte_per_minute` is refused (review of PR #212). Bytes relabelled `bit`, `kilobyte` or per `second` are refused. Dividing by the constant 1000 does not make kilobytes: its unit is `byte_per_kilobyte`. Admission (the contract validator) does not apply this rule, because that would change a published edition; the engine does, at run.
2. **A ratio over a money or decimal sum stays refused in this edition** (`ratio_refused`, as APP-020 left it). The `exact_rational` column type carries a unit and no currency exponent or decimal scale, so the page could not show such a ratio truthfully. Running it needs a contract edition that adds them. Such a view stays listed and its card says the operation is not qualified yet, which is the fact.
3. **Every `sum` refuses an unknown value; `count`, `min` and `max` of a field are over its known values.** ADR-009 D9.7 (m9) names sum, count and ratio. A sum that leaves a value out assumes it is zero, so it now refuses. A count of a field is by its declaration the number of known values, and the pitch library relies on that: `incident-timeline` `totals` counts `minutes_to_resolve`, which is empty for an open incident. A count or sum that a ratio reads still refuses. The difference from D9.7's wording for a plain count is decided (review of PR #212): the 2026-12-03 section of `docs/architecture/ADR-009-AMENDMENTS.md` says a plain count of a field counts its known values, and controls over D9.7's locked sentence.
4. **Two refusals are conditions of the data and say so.** `unknown_value_in_aggregate` (registered by the contract, ADR-009 D9.6) and `ratio_zero_denominator` (this layer's own code, like `query_refused`) are 422 with their own code. The page says "a value it adds up is empty in the data" or "it would divide by zero", and the canvas and the MCP tool say the same in their own words. No number is shown in either case.
5. **The engine reads only normalized stored types.** A number is a signed integer of at most 64 bits (`TINYINT` to `BIGINT`), a timestamp is DuckDB's naive `TIMESTAMP`. Both normalizers (`library_sources.py`, `box_normalize.py`) write exactly `BIGINT` and `TIMESTAMP`. A records input has no stored types to describe, and `read_json` casts whatever a cell holds, so the engine checks the raw JSON of every declared cell instead (review of PR #212): a number is the contract's canonical integer text of at most 38 digits, an instant the fixed-width text of a real second, a date `YYYY-MM-DD`, a boolean a JSON boolean, a text a JSON string. This is the grammar the storage layer admits a record value by (`storage/commands.rs`, `compatible`).
6. **A request number is a safe integer.** forma-json-v1 already refuses floats and unsafe integers in canonical documents; the engine child now refuses them in its request too (`number_refused`), and `limit.rows` and `time_bucket.seconds` must be JSON integers inside the contract's bounds.

## What the tests assert

- **S02 (`test_s02_five_events_1140000_and_114000_per_minute_with_the_upper_bound_excluded`, real child).** The file holds six events and 2,040,000 bytes; E6 is one event of 900,000 bytes at exactly 10:10:00. Over [10:00:00, 10:10:00) the count is 5, the sum `1140000` and the ratio cell `1140000/10`, which is exactly 114,000 (compared as a `fractions.Fraction` with the APP-011 oracle). The unmatched destination is `900000/10`, exactly 90,000. With the end at 10:10:01 the count is 6. With the end at 10:11:00 the cell is `2040000/11`. With the start at 10:00:01 E1 is out (4 events, 1,080,000). The same range written as `gte` and `lt` filters gives 5 events, and `lte` gives 6. The timeline has no row for 10:04 and no zero row.
- **S02 through the Rust parent (`query::tests::engine_child_campaign`).** `[5, 1140000, 114000/1]`; with the end at 10:11:00 `[6, 2040000, 2040000/11]`; for `198.51.100.7` `[2, 900000, 90000/1]`. A ratio labelled `bit_per_minute` is `Refused("unit_refused")`.
- **Three more oracles (`test_boundary_canary_and_ops_runner_oracles`).** `boundaries`: 2 events, 50 bytes, 5 a minute; the events at 09:59:59 (100 bytes) and at 10:10:00 (1,000 bytes) are in the file and outside the window. `canary`: 40 bytes, 4 a minute. `ops-runner`: 210,000 bytes, 21,000 a minute.
- **Integer currency (`test_spend_review_64000_cents_and_the_45000_cent_queue_are_exact`).** 64,000 cents over three expenses. The seeded `queue` view returns EXP-002 at 45,000 cents. The threshold is inclusive at the exact cent (in at 45,000, out at 45,001). The same threshold in EUR is `currency_refused`.
- **Units (`test_a_ratio_unit_is_derived_from_its_operands_never_converted`).** Seven derived units run. Nineteen others are `unit_refused`, among them `bit_per_minute`, `byte_per_second`, `kilobyte_per_minute` and `kilobyte` for bytes over the constant 1000, and a count of events labelled `byte_per_minute`, `byte_per_minute_per_minute`, `byte_per_row` or `event_per_byte`. A count of expenses labelled `usd_per_minute` or `percent_per_minute` is refused when the query is compiled; `expense_per_minute` compiles. A filter literal in `bit` on the `byte` column, and a decimal literal at another scale or unit, are `unit_refused`.
- **Currency (`test_another_currency_or_exponent_is_refused_never_summed`).** A money field in EUR, at exponent 3 or 0, or spelled `usd`, is refused when the query is compiled, and through the real child.
- **Instants (`test_ambiguous_timestamps_are_refused`).** Thirteen spellings are refused as a window start, as a window end and as a filter literal: a short hour, lowercase `t` and `z`, full-width and Arabic-Indic digits, a space for `T`, no zone, an offset, a fraction, second 60, a trailing newline, no seconds, the compact form. Before this slice `strptime` read the first five and the query returned rows. A `time` column stored as `TIMESTAMPTZ`, text, a date, `TIMESTAMP_NS` or epoch seconds is `timestamp_refused`, with or without a window. A stored fraction of a second is not released as its whole second (`timestamp_refused`); its minute bucket is released, because a bucket is not the instant. Thirteen date literals are `literal_not_qualified`, among them `20261022`, `2026-W43-4`, full-width digits, `2026-1-2` and 31 February; `2026-10-22` compiles.
- **Record cells (`test_record_query.py`, `test_a_record_cell_that_is_not_the_parents_scalar_is_refused_never_cast`).** The parent's own cells, an unknown value in every column, 38-digit integers and the edge dates run. Fifty-seven other cells are refused, each in a query that reads the column and in one that does not: for a number `1.5`, `2.5`, `1e3`, `15` and `true` as JSON values, and `"1.5"`, `"0x10"`, `" 7"`, `"007"`, `"-0"` and 39 digits as text (`inexact_number_refused`); for an instant an offset, no zone, a fraction, a short hour, no seconds, a bare date, hour 24, second 60, 31 February and year 0000 (`timestamp_refused`); for a date, a boolean and a text anything that is not the parent's scalar (`source_type_refused`).
- **Numbers (`test_unsafe_numbers_and_inexact_columns_are_refused`).** `1.0`, `1e0`, `1E2`, 2^53, -2^53, a 5,000-digit integer, `NaN`, `Infinity` and `-Infinity` as `limit.rows`, `1800.0` as the deadline and `60.0` as the bucket width are `number_refused`. `true`, `"1"`, `null`, 0, -1 and 501 as `rows` are `query_shape_refused`. An integer literal that is a JSON number, 39 digits, 5,000 digits, 2^63, an exponent, a decimal point or hexadecimal is `literal_not_qualified`. A `bytes` column stored as a double, a float, a fixed decimal, text or a boolean is `inexact_number_refused`; stored as a 32-bit integer it sums. A text column stored as a number, and a missing column, are `source_type_refused`. `encode_rows` writes 38 digits and refuses 39 (`integer_out_of_range`), a float, NaN, a `Decimal`, and a timestamp with a fraction or a zone.
- **No division, no float (`test_no_division_and_no_float_enters_the_sql`).** The SQL of a ratio holds no `/`, no float or fixed-point cast, no `avg(` and no `round(`; every bound parameter is text or an integer.
- **Unknown values (`test_a_sum_over_an_unknown_value_is_refused_with_or_without_a_ratio`, `test_ratio_over_an_unknown_value_is_refused_never_computed_over_the_rest`).** A `sum` over a column holding one unknown value is refused alone, per group and beside a `max`. With the unknown row filtered out it is `5`. `count`, `min` and `max` of that column are `1`, `5`, `5`.
- **What a person sees.** `query::route_tests::refusal_mapping_matches_design_section_nine` (422 `unknown_value_in_aggregate`, 422 `ratio_zero_denominator`, `unit_refused` stays 422 `query_refused`); the card test in `query::route_tests` (both sentences, neither says "not qualified"); `app/admin/test/canvas-cards.test.ts` (the canvas sentences).

## Existing tests changed

Each change follows a stricter rule of this slice. No assertion was removed.

| Test | Change | Why |
| --- | --- | --- |
| `test_ratio_over_an_unknown_value_is_refused_never_computed_over_the_rest` | The last assertion ran `sum(bytes)` over a column with an unknown value beside an unrelated ratio and expected `5`. It now expects the refusal, and the same ratio beside a `max` keeps the `2/10` assertion. | Decision 3. |
| `test_ratio_runs_exactly_over_the_window_minutes_a_measure_and_a_constant` | Bytes over the constant 1000 are labelled `byte_per_kilobyte`, not `kilobyte`. | Decision 1. |
| `test_ratio_shapes_outside_the_grammar_are_refused_with_one_code` | A count over a byte sum is labelled `payment_per_byte`. | Decision 1. |
| `test_record_query.py` `test_ratio_over_a_records_input_is_exact_and_refuses_unknown_and_zero` | The ratio helper takes its unit: `count_per_count` for a count sum over a count constant, `row_per_count` for rows over a count sum. | Decision 1. |
| `test_ratio_never_divides_by_zero_and_no_value_stays_unknown` (review) | A count of events over the window is labelled `event_per_minute`, not the helper's default `byte_per_minute`. | Decision 1, the count's side. |
| `test_ratio_over_an_unknown_value_is_refused_never_computed_over_the_rest` (review) | The count ratios are labelled `event_per_row` and `row_per_minute`. | Decision 1, the count's side. |
| `test_ratio_shapes_outside_the_grammar_are_refused_with_one_code` (review) | A count of payments over the window is labelled `payment_per_minute`. | Decision 1, the count's side. |
| `test_record_query.py` `test_ratio_over_a_records_input_is_exact_and_refuses_unknown_and_zero` (review) | A count of names over a count of rows is labelled `name_per_row`; `count` is the unit of that file's `amount`. | Decision 1, the count's side. |
| `northstar_parquet` (helper) | Takes the fixture source and asset; the defaults are unchanged. | The other three fixtures. |

## Checks run

The new engine tests were written first and failed for the reason expected: five of them, on `('rows', None) != ('refused', …)` (a mislabelled unit, a sum over an unknown value and a short-hour window bound all returned rows), on `Refused not raised` for a EUR field, and on `('failed', 'engine')` for `rows: 1.0`. The fixture tests of clause 1 passed against the engine as APP-020 left it, apart from the EUR threshold.

| Command | Result |
| --- | --- |
| `app/runtime/.venv/bin/python -m unittest discover -s app/runtime -p 'test_query_worker.py'` | 29 tests, OK |
| `app/runtime/.venv/bin/python -m unittest discover -s app/runtime -p 'test_record_query.py'` | 6 tests, OK |
| `just check py-runtime` | 264 tests, OK (458 s). This run started before the Spend Review test was added; that test is in the 29 above |
| `just check admin fmt` | exit 0; canvas tests 431 passed, 0 failed; `fmt` run again after the last Rust edit, ok |
| `just check clippy clippy-dev test msrv schema-pins py-qualification py-app-scripts contracts catalog bash-n` | exit 0. Library tests 574 passed, 44 ignored; binary SSR tests 17 passed; doctests 3 passed |
| `just campaign engine-child` | 1 passed (real child through the Rust parent; sequential wall p50 154.6 ms, p95 186.2 ms on this Mac, with the stored-type check) |
| `just campaign query` | 1 passed in 183 s |
| `just campaign pitch` | 1 passed in 71 s (the 20 library apps through the confined engine) |
| `just campaign canvas` | 1 passed in 31 s |
| `just campaign live-sharing` | 1 passed in 22 s |
| `just campaign mcp` | 1 passed in 71 s |
| `python3 Tickets/_tools/board.py render && python3 Tickets/_tools/board.py check` | OK: 245 tickets |
| `python3 -m unittest discover -s Tickets/_tools -p 'test_*.py'` | 14 tests, OK |

APP-020's evidence recorded a sequential wall p50 of 138.9 ms for the same campaign on this Mac. This run's 154.6 ms includes one more statement per query (the file's footer is read to check the stored types) and the other work on the machine; the two runs are not a controlled comparison.

## Limits

- **Coverage is not checked.** An input contract declares `coverage: complete` or `partial`. The engine never writes a zero for an empty bucket, so it assumes no coverage there. A `window_minutes` ratio over an input that declares `partial` still runs, and the fixture mapping says its full-window rate is unknown. The engine request does not carry the input's coverage; carrying it changes the request both processes share. Clause 2 stays unticked for this.
- **A plain `count` of a field with unknown values runs** (decision 3). ADR-009 D9.7's locked sentence names count; its 2026-12-03 amendment controls. A card that counts an optional field does not say how many rows had no value.
- **A fraction of a second that is filtered or summed over is not detected**, only one that would be released. Mapping refuses such a file first (`box_normalize.py`, `timestamp_refused`).
- **A records snapshot is read twice**, once to check its cells and once for the query. Measured in process on this Mac (median of 7, one integer, one instant, one text and one boolean column): 25.9 ms against 25.0 ms at 200 records, 47.2 against 34.1 at 20,000 and 184.7 against 63.1 at 200,000 (16 MiB). Not measured through the Rust parent, and not a controlled run.
- **A count's side is checked against the input's own fields only.** A word that is a unit somewhere else (`byte` on an input with no byte field) is still the definition's own word.
- **A per-row currency does not reach the engine.** A normalized money column is minor units of the one declared currency; the mixed-currency file is refused at mapping.
- **Admission does not apply the unit rule.** A definition with a mislabelled ratio is admitted, listed, and refused at run with the "not qualified yet" card. Authoring does not offer `ratio`. The rule belongs in the next contract edition before authoring offers it.
- **A ratio over a money or decimal sum does not run** (decision 2).
- **Clause 3 is not in this slice.** `lookup` does not run ([APP-020](../../Tickets/0-backlog/APP-020.md)), so lookup cardinality cannot be shown; omitted-group labels and a tiebreak that itself ties are not built.
- **The dispatch log still records `query_refused`** for every engine refusal (`worker::refusal_code`); the specific code is in the response only. The two data-condition codes are matched in three places. Both are a review follow-up on the ticket.
- **How many live definitions the sum rule touches is not measured.** It needs a read-only count on beta, which the ticket's Log hands to the coordinator before release H.
- No browser pass was made. The new sentences are covered by unit tests on the page, the canvas and the MCP tool mapping.

## Review fixes (2026-12-03)

An independent review of PR #212 found no BLOCKER, no MAJOR, 4 MINOR and 4 NIT. It ran nothing (its worktree had no DuckDB). This round ran everything below on the same Mac and the same locked `.venv` (DuckDB 2.0.0, Python 3.11.14). Nothing touched AWS or beta, no model was called, and no migration, contract file, Rust file or file under `infra/` changed.

| Finding | What was done |
| --- | --- |
| MINOR: a count's side of a ratio unit accepted any word | Fixed. `counted_side` and `declared_units` in `query_engine.py`: the word is never the unit of an integer or decimal field of the input, never a money field's currency, and never holds the word `per`. |
| MINOR: a records input was cast by `read_json`, not checked | Fixed. `check_record_cells` reads each declared column as raw JSON and refuses a cell that is not the parent's scalar, before the query runs. The ticket's sentence about stored types is scoped to Parquet. |
| MINOR: how many live definitions the sum rule touches | Not done here. It needs a read-only count on beta; the ticket's Log hands it to the coordinator before release H. |
| MINOR: a plain count against ADR-009 D9.7 | Decided. The 2026-12-03 section of `docs/architecture/ADR-009-AMENDMENTS.md` says a plain count of a field counts its known values. The engine's notes cite it. |
| NIT: a date literal read by `fromisoformat` alone | Fixed. `DATE` is matched whole before the calendar check. |
| NIT: the two data-condition codes in three places; the dispatch log | Follow-up on the ticket. |
| NIT: the cost of the stored-type check | Follow-up on the ticket. This round's uncontrolled engine-child p50 was 122.7 ms. |
| NIT: stacked on #203; CI pending at review time | Follow-up on the ticket: no merge before #203, then retarget and a green run on the retargeted head. |

**What DuckDB did with a records cell before the fix** (probed with `read_json` and the engine's own column types, one cell per file): the JSON number `1.5` was read as 2, `2.5` as 2, `1e3` as 1000 and `true` as 1; the texts `"0x10"`, `" 7"` and `"7 "` as 16, 7 and 7; `"2026-10-22T10:00:00+02:00"` as 10:00 (the offset dropped, not converted); `"2026-10-22T1:00:00Z"`, `"2026-10-22T10:00Z"`, `"2026-10-22T10:00:00"` and `"2026-10-22"` as instants; `"2026-10-22T10:00:00.5Z"` with its fraction; `"2026-1-2"` and a timestamp text as dates. The texts `"1.5"`, `"1e3"`, `"007"` and `"+7"` were not rounded: DuckDB raised, which the child reports as `failed` / `engine`. The review expected the text `"1.5"` to be rounded; it was the JSON number that was.

**Written first, failing for the expected reason.** Against the engine as the PR stood: `Refused not raised : ('amount', 1.5)` for the record cells, `('rows', None) != ('refused', 'unit_refused') : a count shown as bytes a minute` for the unit, and `Refused not raised : '20261022'` for the date literal. A first version of the calendar check used `TRY_CAST` alone and let `2026-10-22T24:00:00Z` through (DuckDB reads it as the next day); the check now compares the cell with what DuckDB writes back for the value it read.

| Command | Result |
| --- | --- |
| `app/runtime/.venv/bin/python -m unittest test_record_query test_query_worker` (in `app/runtime`) | 36 tests, OK (29 engine, 7 records) |
| `just check py-runtime` | 266 tests, OK (368 s) |
| `just campaign engine-child` | 1 passed (sequential wall p50 122.7 ms, p95 141.1 ms) |
| `just campaign box` | 1 passed in 103 s. This is the campaign that runs record queries through the Rust parent and the real child (`storage::record_query_campaign`): 49 results released, so the parent's own snapshots pass the cell check. |
| `just campaign mcp` | 1 passed in 36 s |
| `just campaign pitch` | 1 passed in 73 s (the 20 library apps) |
| `just check contracts py-scripts bash-n catalog` | exit 0 (63 contract tests; the lock matches; 17 script tests) |
| `python3 Tickets/_tools/board.py render && python3 Tickets/_tools/board.py check` | OK: 245 tickets |
| `python3 -m unittest discover -s Tickets/_tools -p 'test_*.py'` | 14 tests, OK |

Not run again, because no Rust or TypeScript file changed in this round: `clippy`, `clippy-dev`, `test`, `msrv`, `admin`, `fmt`, and the `query`, `canvas` and `live-sharing` campaigns.
