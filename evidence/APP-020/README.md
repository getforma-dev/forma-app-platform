# APP-020 evidence: typed query grammar, ratio execution and the normal form

**Author evidence, not acceptance.** Recorded 2026-12-03 on branch `feat/app-020-query-grammar`, based on `integration/2026-12-03-b` (`c201b242`). One Apple-silicon Mac (Darwin arm64), local Docker, the checkout's locked `app/runtime/.venv` (DuckDB 2.0.0). Nothing touched AWS or beta, no model was called, no migration and no contract file changed. No independent review has run.

## What this slice delivers

| Part | Where | What it does |
| --- | --- | --- |
| Ratio runs | `app/runtime/query_engine.py` (deviation 7), `app/src/query/worker.rs` (`reduce_ratios`) | [ADR-009 D9.7](../../docs/architecture/ADR-009-PHASE-2-DATA-PLANE.md). The child never divides. It returns each ratio as the exact text `<numerator>/<denominator>`. The Rust parent reduces it to lowest terms with `admission::exact_rational`, and the result digest covers the reduced rows. |
| Ratio operands | `query_engine.py` `compile_plan`, `apply_ratios` | A numerator is a `count` or `sum` measure of the one aggregation stage. A denominator is such a measure, a positive integer constant, or the minutes of the query's half-open window. |
| Ratio refusals | same | Zero denominator: `ratio_zero_denominator`. An unknown (NULL) value under an operand: the contract's `unknown_value_in_aggregate`. A shape outside the grammar: `ratio_refused`. More than 38 digits: `ratio_out_of_range`. A measure with no value leaves the ratio unknown (null), never zero. |
| Listing and display | `app/src/storage/queries.rs` (`ENGINE_OPERATORS`), `worker.rs` (`ColumnType::Rational`), `app/src/query/page.rs` | A stored single-input view with a ratio is listed and runs. Its column type is `{"type": "exact_rational", "unit": …}`. The page shows `114000/1` as `114,000` and `1140000/7` as `1,140,000/7`, never rounded. |
| Normal form | `app/src/admission/digest.rs` (`normal_query`, `normal_query_digest`), `queries.rs` (`Parameters::apply`) | The effective query the engine receives is always the normal form, so one query has one `predicate_digest`. |
| Uniform refusals | `query_engine.py` | An operation that is not a typed object (SQL text, for example) is `query_shape_refused`, not an engine error. |

## Decisions made here

Victor delegated product and design calls to the coordinator (2026-11-28). These were made in this slice and are also in the ticket's Log.

1. **A ratio cell is exact text, not a JSON object.** The engine protocol carries every value as an exact string. A ratio is `<numerator>/<denominator>` in lowest terms with a positive denominator: the contract `exact_rational`'s two members joined by `/`. The denominator is always written, so `114000/1` cannot be mistaken for an integer.
2. **The normal form fixes two orders and nothing else.** `inputs` is a set, so it is sorted. Adjacent `filter` operations are one conjunction, so each run is sorted by its canonical bytes and an exact repeat is dropped. Every other order carries meaning and is kept.
3. **`query_digest` is unchanged.** It stays the `forma:query:v1` identity of the stored view query as authored (contracts README: a domain "hashes its complete named value"). Only the effective query is normalized. No contract edition, fixture or lock changes.
4. **Authoring does not offer `ratio` yet.** `QUALIFIED_OPERATORS` (the composer prompt and its runnable rule) keeps its six operators. Offering ratio to the model is a prompt change that needs its own evaluation.
5. **Lookup is not run in this slice.** See the limits.

## Checks run

| Command | Result |
| --- | --- |
| `app/runtime/.venv/bin/python -m unittest discover -s app/runtime -p 'test_query_worker.py'` | 20 tests, OK |
| `app/runtime/.venv/bin/python -m unittest discover -s app/runtime -p 'test_record_query.py'` | 6 tests, OK |
| `just campaign engine-child` | 1 passed (real child through the Rust parent; sequential wall p50 138.9 ms on this Mac) |
| `just campaign query` | 1 passed in 117 s |
| `just campaign canvas` | 1 passed in 38 s |
| `just campaign pitch` | 1 passed in 124 s |
| `just campaign live-sharing` | 1 passed in 70 s |
| `just campaign mcp` | 1 passed in 76 s |
| `just check admin fmt clippy clippy-dev test msrv py-runtime py-app-scripts py-qualification schema-pins contracts catalog bash-n` | exit 0. Library tests 570 passed, 44 ignored; binary SSR tests 17 passed; doctests 3 passed; MSRV 1.85.0 check ran; `py-runtime` 256 tests OK; `py-app-scripts` 13 OK; `py-qualification` 23 OK; contracts 63 OK with the vectors, the lock and the library check |
| `python3 Tickets/_tools/board.py render && python3 Tickets/_tools/board.py check` | OK: 245 tickets |
| `python3 -m unittest discover -s Tickets/_tools -p 'test_*.py'` | 14 tests, OK |

One run of `just check … test …` without `admin` first failed one binary SSR test, `work_page_renders_every_view_state_without_a_fabricated_zero`. The same test fails the same way on the base commit `c201b242` in this worktree: it reads `app/admin/dist`, which was older than the branch's canvas source. With `admin` first, as the developer guide says for rendering tests, it passes. It is not a change of this slice.

### What the tests assert

- **Ratio, real child (`test_query_worker.py`).** The current edition's Northstar `rate` view returns `[["1140000", "1140000/10"]]`. A measure denominator per group and a constant denominator are exact. Sort and the page limit still apply. No hidden column is released. 24 shapes outside the grammar each answer `ratio_refused` with exactly `outcome`, `reason`, `elapsed_ms`.
- **Ratio, records input (`test_record_query.py`).** Sums over `HUGEINT` columns past 2^53 stay exact (`18014398509481961/3`).
- **Ratio, Rust parent (`query::tests::a_ratio_is_reduced_exactly_and_bound_by_the_result_digest`).** `1140000/10` becomes `114000/1`, `-9/6` becomes `-3/2`. The receipt conforms. 14 malformed ratio cells and a missing ratio column are engine failures. The five fixed refusal codes map to 422 `query_refused`.
- **Ratio, end to end (`query::tests::engine_child_campaign`).** Through the real child and the Rust parent: `rate` is `114000/1` (S02's 114,000 bytes a minute), the mean is `228000/1`, and a count of zero is refused.
- **Admission (`admission::tests::typed_query_admission_is_closed_before_any_engine`).** 28 changes to the Northstar `total` view are refused with a coded reason: SQL as an operator, an operation or a member; an unregistered comparison, measure, rule or operator version; an unknown field or input; an incompatible type or unit; nine operations. Eight alternative integer spellings (`+7`, `007`, `-0`, …) are refused.
- **Normal form (`admission::tests::a_typed_query_has_one_normal_form_and_one_identity`).** Five spellings of one query give one normal form, one encoding and one digest. Sixteen queries that differ in meaning give sixteen digests. Every query in the embedded contract fixtures and the library is already its own normal form.
- **Normal form in use (`storage::queries::tests::effective_query_adds_window_and_destination_only`, `engine_child_campaign`).** Two spellings of one view give one effective query, one `predicate_digest`, the same rows and the same result digest, and two different `query_digest`s.
- **Uniform refusals (`test_unsupported_shapes_are_refused_uniformly_and_sql_never_enters`).** Thirteen unsupported shapes answer with one of three fixed codes and no row.
- **Stable order (`test_result_order_is_stable_under_ties`).** Ties on the sort key are decided by the declared tiebreak. Five runs give one order. A page is the prefix of that order. Groups come back in key order.

## Limits

- **Lookup is admitted and still not run.** The engine refuses it with `operator_not_qualified`, and a multi-input view stays unlisted. Running it needs a second source in the run: a second `source_read` check at run and at release, a second cache fetch, and a campaign fixture that proves both. That is new authority and needs its own reviewed slice. The CIDR rule and its `lookup_ambiguous` refusal are [APP-022](../../Tickets/0-backlog/APP-022.md)'s. Acceptance clause 1 therefore stays unticked.
- **A view that declares its own window refuses a window parameter**, as before (`Parameters::apply`). The current edition's `rate` view runs from a request without a window. On the work page, whose form sends a window to every view, its card is the denied card.
- **The card text for a ratio refusal is the generic one** ("This view uses an operation that is not qualified yet. No number is shown."). No number is shown, but the sentence does not name a zero denominator or an unknown value.
- **Units are carried, not checked.** A ratio's `output_unit` is shown as declared. Unit compatibility, mixed currencies and the `unknown_value_in_aggregate` refusal for a plain `sum` or `count` are [APP-021](../../Tickets/0-backlog/APP-021.md)'s.
- **A tiebreak that itself ties** is not ordered by the grammar. APP-021 holds "stable ties".
- **An existing view whose adjacent filters were not in canonical order gets a new `predicate_digest` on its next run.** Its meaning, rows and `query_digest` do not change, and stored receipts are untouched. No fixture or library view is affected.
- Not run: `just ci` as a whole (the other campaigns, the schema qualifier), the image build, a browser pass, anything on beta. CI on the pushed commit is the coordinator's to read.
