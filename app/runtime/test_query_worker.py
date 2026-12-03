"""APP-012 engine child checks (ADR-007 D7.10): the real `runtime.py query` child
over the operator-shaped Northstar revision, against the APP-011 oracles.

Needs `duckdb` 2.0.0 (and, for the cache fetch, `botocore`), as in the image;
the locked operator environment provides both. No AWS call: the fetch uses
botocore's Stubber.
"""
import copy
import datetime
import fractions
import hashlib
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import unittest

HERE = Path(__file__).resolve().parent
REPOSITORY = HERE.parents[1]
sys.path.insert(0, str(REPOSITORY / "fixtures"))
import verify  # noqa: E402
import query_engine  # noqa: E402
import runtime  # noqa: E402

ORG = "00000000-0000-4000-8000-000000000001"
OTHER = "00000000-0000-4000-8000-000000000002"
SOURCE = "00000000-0000-4000-8000-00000000006e"
REVISION = "00000000-0000-4000-8000-00000000006f"
# evidence/APP-077: the uploaded part.parquet of the Northstar events revision.
UPLOADED_NORMALIZED = "sha256:0c2582d801005bd49ed4173b86bf8d03b9e681cbcfcca8a8387b5eb32237a082"
WINDOW = {"start": "2026-10-22T10:00:00Z", "end": "2026-10-22T10:10:00Z", "bounds": "half_open"}
EXPECTED = json.loads((REPOSITORY / "fixtures/phase-one/v1/expected.json").read_text())["northstar"]


def seeded_views(edition="impl-2026-10-28.1", name="northstar"):
    path = REPOSITORY / "contracts/fixtures" / (edition + "/" if edition else "") / (name + ".json")
    return {v["id"]: v for v in json.loads(path.read_text())["definition"]["content"]["views"]}


def northstar_parquet(target, source="northstar-events-csv", asset="build-worker-17"):
    """The operator's `normalize` over the independent CSV reader (APP-077 adapter)."""
    import duckdb
    root = REPOSITORY / "fixtures/phase-one/v1"
    manifest = json.loads((root / "manifest.json").read_text())
    item = [s for s in manifest["sources"] if s["id"] == source][0]
    rows = [r for r in verify.table(root, item) if r["asset"] == asset]
    typed = sorted(((verify.timestamp(r["time"]).replace(tzinfo=None), r["destination"], verify.integer(r["bytes"]), i)
                    for i, r in enumerate(rows, 1)), key=lambda x: (x[0], x[3]))
    connection = duckdb.connect()
    try:
        connection.execute("SET threads=1")
        connection.execute("CREATE TABLE events(time TIMESTAMP NOT NULL, destination VARCHAR NOT NULL, bytes BIGINT NOT NULL, original INTEGER NOT NULL)")
        connection.executemany("INSERT INTO events VALUES (?, ?, ?, ?)", typed)
        connection.execute("COPY (SELECT time, destination, bytes FROM events ORDER BY time, original) TO ? "
                           "(FORMAT PARQUET, COMPRESSION ZSTD, ROW_GROUP_SIZE 100000)", [str(target)])
    finally:
        connection.close()
    return "sha256:" + hashlib.sha256(Path(target).read_bytes()).hexdigest()


def windowed(query, destination=None):
    query = copy.deepcopy(query)
    query["window"] = dict(WINDOW)
    if destination is not None:
        query["operations"].insert(0, {"type": "filter", "field": {"input_id": "events", "field_id": "destination"},
                                       "comparison": "eq", "value": {"type": "text", "value": destination}})
    return query


class EngineChild(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.directory = Path(tempfile.mkdtemp(prefix="app012-"))
        cls.cache = cls.directory / "cache"
        (cls.cache / "o" / ORG).mkdir(parents=True)
        (cls.cache / "o" / OTHER).mkdir(parents=True)
        cls.path = cls.cache / "o" / ORG / f"{SOURCE}.{REVISION}.parquet"
        cls.digest = northstar_parquet(cls.path)
        cls.views = seeded_views()

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.directory)

    def request(self, query, organization=ORG, digest=None, deadline_ms=1800, source=SOURCE, revision=REVISION):
        scratch = Path(tempfile.mkdtemp(prefix="scratch-", dir=self.directory))
        self.addCleanup(shutil.rmtree, scratch, True)
        return {"organization_id": organization, "query": query, "deadline_ms": deadline_ms,
                "cache_root": str(self.cache), "scratch": str(scratch),
                "source": {"source_id": source, "revision_id": revision, "normalized_digest": digest or self.digest,
                           "s3_key": f"o/{organization}/s/{source}/r/{revision}/part.parquet",
                           # Deviation 6 (ADR-011 library): the input's contract fields travel with the request.
                           "input_id": "events", "fields": query_engine.FIELDS}}

    def child(self, request):
        """The image's invocation: `python3 -I runtime.py query`, empty environment."""
        completed = subprocess.run([sys.executable, "-I", str(HERE / "runtime.py"), "query"], input=json.dumps(request).encode(),
                                   capture_output=True, env={}, timeout=10)
        self.assertEqual(completed.returncode, 0, completed.stderr)
        lines = completed.stdout.decode().splitlines()
        self.assertEqual(len(lines), 1, "exactly one result line")
        return json.loads(lines[0])

    def test_normalized_revision_is_the_uploaded_object(self):
        self.assertEqual(self.digest, UPLOADED_NORMALIZED)

    def test_query_worker_matches_app011_oracles(self):
        total = self.child(self.request(windowed(self.views["total"]["query"])))
        self.assertEqual(total["outcome"], "rows")
        self.assertEqual(total["rows"], [[EXPECTED["total_bytes"]]])
        self.assertEqual(total["rows"], [["1140000"]])
        self.assertEqual((total["partial"], total["truncated_page"], total["total_scope"]), (False, False, "full_authorized_filtered_input"))
        filtered = self.child(self.request(windowed(self.views["total"]["query"], "198.51.100.7")))
        self.assertEqual(filtered["rows"], [[EXPECTED["destinations"]["198.51.100.7"]]])
        self.assertEqual(filtered["rows"], [["900000"]])
        timeline = self.child(self.request(windowed(self.views["timeline"]["query"])))
        self.assertEqual(timeline["columns"], ["minute", "destination", "bytes"])
        minutes = {}
        for minute, _, size in timeline["rows"]:
            minutes[minute] = minutes.get(minute, 0) + int(size)
        expected = {f"2026-10-22T10:{i:02d}:00Z": int(v) for i, v in enumerate(EXPECTED["minute_bytes"]) if v != "0"}
        self.assertEqual(minutes, expected)
        self.assertEqual(sum(minutes.values()), 1140000)

    def test_the_window_parameter_is_what_excludes_e6(self):
        # Without the S02 window the seeded `total` view sums all six events.
        whole = self.child(self.request(self.views["total"]["query"]))
        self.assertEqual(whole["rows"], [["2040000"]])

    def test_impossible_window_bounds_are_refused_before_duckdb(self):
        # APP-012 review M2 (probe P6): the Rust parent refuses these first; the child
        # re-checks both bounds with strptime so neither 2026-02-31 nor year 0000 runs.
        for start, end in [("2026-02-31T00:00:00Z", "2026-03-01T00:00:00Z"), ("0000-01-01T00:00:00Z", "0000-01-01T10:10:00Z"),
                           ("2026-04-31T00:00:00Z", "2026-05-01T00:00:00Z"), ("2026-10-22T10:10:00Z", "2026-10-22T10:00:00Z"),
                           ("2026-10-22T10:00:00+00:00", "2026-10-22T10:10:00Z")]:
            query = windowed(self.views["total"]["query"])
            query["window"].update({"start": start, "end": end})
            result = self.child(self.request(query))
            self.assertEqual((result["outcome"], result["reason"]), ("refused", "window_refused"), (start, end))
            self.assertNotIn("rows", result)
        leap = windowed(self.views["total"]["query"])
        leap["window"].update({"start": "2028-02-29T00:00:00Z", "end": "2028-03-01T00:00:00Z"})
        self.assertEqual(self.child(self.request(leap))["outcome"], "rows")

    def test_measure_ids_are_local_identifiers(self):
        # APP-012 review m5 (probe P7): a measure id becomes an SQL alias, so only
        # [a-z][a-z0-9_]{0,63} is interpolated; anything else is refused before DuckDB.
        for bad in ['x" FROM (SELECT 1 AS x, 2 AS y) --', "Total", "a" * 65, 7]:
            query = windowed(self.views["total"]["query"])
            query["operations"][-1]["measures"][0]["id"] = bad
            result = self.child(self.request(query))
            self.assertEqual((result["outcome"], result["reason"]), ("refused", "query_shape_refused"), bad)
            self.assertNotIn("rows", result)

    def test_lookup_and_money_views_stay_refused(self):
        # APP-020: the seeded `rate` ratio now runs (`test_ratio_*` below); lookup and money literals stay refused.
        lookup = self.child(self.request(self.views["destinations"]["query"]))
        self.assertEqual(lookup["outcome"], "refused")
        queue = seeded_views(name="spend-review")["queue"]["query"]
        self.assertEqual(self.child(self.request(queue))["outcome"], "refused")
        money = windowed(self.views["total"]["query"])
        money["operations"].insert(0, {"type": "filter", "field": {"input_id": "events", "field_id": "bytes"}, "comparison": "gte",
                                       "value": {"type": "money", "minor_units": "20000", "currency": "USD", "minor_unit_exponent": 2}})
        refused = self.child(self.request(money))
        self.assertEqual((refused["outcome"], refused["reason"]), ("refused", "literal_not_qualified"))
        self.assertNotIn("rows", refused)

    def ratio(self, numerator="total_bytes", denominator=None, **changes):
        return {"type": "ratio", "numerator": numerator, "denominator": denominator or {"type": "window_minutes"},
                "output_field": "rate", "output_unit": "byte_per_minute", "zero_denominator": "error",
                "rounding": "exact_rational", **changes}

    def aggregate(self, group=(), **measures):
        field = lambda name: {"input_id": "events", "field_id": name}  # noqa: E731
        return {"type": "aggregate", "group_by": [field(name) for name in group],
                "measures": [{"id": name, "operation": operation, "field": field(column)} for name, (operation, column) in measures.items()]}

    def typed(self, *operations, window=True):
        query = {"operator_version": 1, "inputs": ["events"], "operations": list(operations), "null_policy": "unknown"}
        return windowed(query) if window else query

    def test_ratio_runs_exactly_over_the_window_minutes_a_measure_and_a_constant(self):
        # APP-020, ADR-009 D9.7: the current edition's seeded `rate` view (its own
        # [10:00, 10:10) window) is 1,140,000 bytes over ten minutes. The cell is the
        # exact unreduced pair; the Rust parent reduces it to 114000/1.
        rate = self.child(self.request(seeded_views(edition="", name="northstar")["rate"]["query"]))
        self.assertEqual((rate["outcome"], rate["columns"], rate["rows"]),
                         ("rows", ["total_bytes", "bytes_per_minute"], [["1140000", "1140000/10"]]))
        self.assertEqual((rate["partial"], rate["truncated_page"], rate["total_scope"]), (False, False, "full_authorized_filtered_input"))
        # A measure denominator per group, in the stable group order, and a second ratio by a constant.
        grouped = self.child(self.request(self.typed(
            self.aggregate(("destination",), total=("sum", "bytes"), events=("count", "bytes")),
            self.ratio("total", {"type": "measure", "id": "events"}, output_field="mean_bytes", output_unit="byte_per_event"),
            self.ratio("total", {"type": "constant", "value": "1000", "unit": "kilobyte"}, output_field="kilobytes", output_unit="byte_per_kilobyte"))))
        self.assertEqual(grouped["columns"], ["destination", "total", "events", "mean_bytes", "kilobytes"])
        self.assertEqual([row[0] for row in grouped["rows"]], sorted(EXPECTED["destinations"]))
        for destination, total, events, mean, kilobytes in grouped["rows"]:
            self.assertEqual(total, EXPECTED["destinations"][destination])
            self.assertEqual((mean, kilobytes), (f"{total}/{events}", f"{total}/1000"))
        self.assertEqual(sum(int(row[1]) for row in grouped["rows"]), 1140000)
        # Sort and the page limit still follow the ratio's aggregation stage; no hidden column is released.
        paged = self.child(self.request(self.typed(
            self.aggregate(("destination",), total=("sum", "bytes"), events=("count", "bytes")),
            self.ratio("total", {"type": "measure", "id": "events"}),
            {"type": "sort", "fields": [{"field": {"input_id": "events", "field_id": "destination"}, "direction": "desc"}],
             "stable_tiebreak": {"input_id": "events", "field_id": "destination"}},
            {"type": "limit", "rows": 1})))
        last = sorted(EXPECTED["destinations"])[-1]
        self.assertEqual((paged["columns"], paged["truncated_page"]), (["destination", "total", "events", "rate"], True))
        self.assertEqual([row[0] for row in paged["rows"]], [last])
        self.assertTrue(all(not name.startswith("_") for result in (rate, grouped, paged) for name in result["columns"]))

    def test_ratio_never_divides_by_zero_and_no_value_stays_unknown(self):
        nowhere = {"type": "filter", "field": {"input_id": "events", "field_id": "destination"}, "comparison": "eq",
                   "value": {"type": "text", "value": "192.0.2.255"}}
        counted = self.aggregate(total=("sum", "bytes"), events=("count", "bytes"))
        # No event: the count is 0, so `zero_denominator: error` refuses the whole result.
        zero = self.child(self.request(self.typed(nowhere, counted, self.ratio("total", {"type": "measure", "id": "events"}))))
        self.assertEqual((zero["outcome"], zero["reason"]), ("refused", "ratio_zero_denominator"))
        self.assertNotIn("rows", zero)
        # No event and a constant denominator: the sum has no value, so the ratio is unknown (null), never 0.
        unknown = self.child(self.request(self.typed(nowhere, counted, self.ratio("total", {"type": "constant", "value": "10", "unit": "minute"}))))
        self.assertEqual(unknown["rows"], [[None, "0", None]])
        # 0 events over ten minutes is an exact zero.
        none = self.child(self.request(self.typed(nowhere, counted, self.ratio("events", output_unit="event_per_minute"))))
        self.assertEqual(none["rows"], [[None, "0", "0/10"]])

    def test_ratio_over_an_unknown_value_is_refused_never_computed_over_the_rest(self):
        # ADR-009 D9.7 (m9): a NULL under a ratio operand refuses with the contract's code.
        import duckdb
        revision = "00000000-0000-4000-8000-0000000000a1"
        path = self.cache / "o" / ORG / f"{SOURCE}.{revision}.parquet"
        connection = duckdb.connect()
        try:
            connection.execute("COPY (SELECT * FROM (VALUES (TIMESTAMP '2026-10-22 10:01:00', '203.0.113.10', 5::BIGINT),"
                               " (TIMESTAMP '2026-10-22 10:02:00', '203.0.113.10', NULL::BIGINT)) AS t(time, destination, bytes)) TO ? (FORMAT PARQUET)", [str(path)])
        finally:
            connection.close()
        self.addCleanup(path.unlink)
        digest = "sha256:" + hashlib.sha256(path.read_bytes()).hexdigest()
        nullable = [dict(field, nullable=True) for field in query_engine.FIELDS]

        def run(*operations):
            request = self.request(self.typed(*operations), digest=digest, revision=revision)
            request["source"]["fields"] = nullable
            return self.child(request)
        refused = run(self.aggregate(total=("sum", "bytes")), self.ratio("total"))
        self.assertEqual((refused["outcome"], refused["reason"]), ("refused", "unknown_value_in_aggregate"))
        self.assertNotIn("rows", refused)
        for numerator, denominator in (("events", "times"), ("times", "events")):
            counted = run(self.aggregate(events=("count", "bytes"), times=("count", "time")),
                          self.ratio(numerator, {"type": "measure", "id": denominator}, output_unit="event_per_row"))
            self.assertEqual((counted["outcome"], counted["reason"]), ("refused", "unknown_value_in_aggregate"), numerator)
        # APP-021 (ADR-009 D9.7, m9): a `sum` no ratio reads refuses as well; until APP-021 it was
        # computed over the known values (`5`). A `max` no ratio reads is over the known values,
        # and a ratio over known columns runs.
        # (Review of PR #212: a count's own word is never `byte`, the unit of a field of this input.)
        summed = run(self.aggregate(total=("sum", "bytes"), times=("count", "time")), self.ratio("times", output_unit="row_per_minute"))
        self.assertEqual((summed["outcome"], summed["reason"]), ("refused", "unknown_value_in_aggregate"))
        self.assertNotIn("rows", summed)
        known = run(self.aggregate(largest=("max", "bytes"), times=("count", "time")), self.ratio("times", output_unit="row_per_minute"))
        self.assertEqual(known["rows"], [["5", "2", "2/10"]])

    def test_ratio_shapes_outside_the_grammar_are_refused_with_one_code(self):
        total = self.aggregate(("destination",), total_bytes=("sum", "bytes"), events=("count", "bytes"), first=("min", "time"))
        constant = lambda value, **more: {"type": "constant", "value": value, "unit": "minute", **more}  # noqa: E731
        refused = {
            "before the aggregation": self.typed(self.ratio(), total),
            "no aggregation": self.typed(self.ratio()),
            "undeclared numerator": self.typed(total, self.ratio("bytes")),
            "a group field": self.typed(total, self.ratio("destination")),
            "a min measure": self.typed(total, self.ratio("first")),
            "a min denominator": self.typed(total, self.ratio(denominator={"type": "measure", "id": "first"})),
            "another ratio": self.typed(total, self.ratio(), self.ratio("rate", output_field="again")),
            "a repeated output": self.typed(total, self.ratio(), self.ratio()),
            "an output that is a measure": self.typed(total, self.ratio(output_field="events")),
            "an output that is not an identifier": self.typed(total, self.ratio(output_field='x" --')),
            "a unit that is not an identifier": self.typed(total, self.ratio(output_unit="bytes/minute")),
            "a zero constant": self.typed(total, self.ratio(denominator=constant("0"))),
            "a padded constant": self.typed(total, self.ratio(denominator=constant("010"))),
            "a signed constant": self.typed(total, self.ratio(denominator=constant("-10"))),
            "a numeric constant": self.typed(total, self.ratio(denominator=constant(10))),
            "a 19 digit constant": self.typed(total, self.ratio(denominator=constant("1" * 19))),
            "an expression": self.typed(total, self.ratio(denominator=constant("10", sql="1/0"))),
            "an unknown denominator": self.typed(total, self.ratio(denominator={"type": "sql", "text": "1"})),
            "a float rounding": self.typed(total, self.ratio(rounding="float")),
            "a null on zero": self.typed(total, self.ratio(zero_denominator="null")),
            "an extra member": self.typed(total, self.ratio(scale=2)),
            "a missing member": self.typed(total, {k: v for k, v in self.ratio().items() if k != "rounding"}),
            "window minutes without a window": self.typed(total, self.ratio(), window=False),
        }
        half = self.typed(total, self.ratio())
        half["window"]["end"] = "2026-10-22T10:09:30Z"
        refused["a window that is not whole minutes"] = half
        for label, query in refused.items():
            result = self.child(self.request(query))
            self.assertEqual((result["outcome"], result["reason"]), ("refused", "ratio_refused"), label)
            self.assertEqual(set(result), {"outcome", "reason", "elapsed_ms"}, label)
        # APP-020 review: a `sum` of money (minor units) or decimal (a scaled coefficient) is no
        # operand, as numerator or as denominator: the ratio column would drop the exponent or the
        # scale ($12.50 over 2 rows read as 625). A `count` of the same field and a `sum` of an
        # integer field stay operands. Refused when the query is compiled, before any row is read.
        fields = query_engine.FIELDS + [
            {"id": "amount", "value_type": {"type": "money", "currency": "USD", "minor_unit_exponent": 2}, "nullable": False},
            {"id": "share", "value_type": {"type": "decimal", "scale": 4, "unit": "percent"}, "nullable": False}]
        measures = self.aggregate(total_bytes=("sum", "bytes"), spend=("sum", "amount"), shares=("sum", "share"),
                                  payments=("count", "amount"))
        by = lambda measure: {"type": "measure", "id": measure}  # noqa: E731
        for label, operation in {
            "a money sum": self.ratio("spend", by("payments")),
            "a decimal sum": self.ratio("shares", by("payments")),
            "a money sum as the denominator": self.ratio("total_bytes", by("spend")),
            "a decimal sum as the denominator": self.ratio("total_bytes", by("shares")),
            "a money sum over the window minutes": self.ratio("spend"),
        }.items():
            with self.assertRaises(query_engine.Refused, msg=label) as refusal:
                query_engine.compile_plan(self.typed(measures, operation), "unread.parquet", fields=fields)
            self.assertEqual(str(refusal.exception), "ratio_refused", label)
        # APP-021: the declared unit follows the operands (`test_a_ratio_unit_is_derived_...`).
        for operation in (self.ratio("payments", by("total_bytes"), output_unit="payment_per_byte"), self.ratio("total_bytes", by("payments")),
                          self.ratio("payments", output_unit="payment_per_minute")):
            derived = query_engine.compile_plan(self.typed(measures, operation), "unread.parquet", fields=fields)[2]
            self.assertEqual([ratio["output"] for ratio in derived["ratios"]], ["rate"])

    def test_ratio_cells_are_bounded_exact_text(self):
        derived = {"hidden": ["_unknown_0"], "ratios": [{"output": "rate", "numerator": "n", "measure": "d"}]}
        columns = ["n", "_unknown_0", "d"]
        self.assertEqual(query_engine.apply_ratios(columns, [["-7", "0", "-2"], ["7", "0", "-2"]], derived),
                         (["n", "d", "rate"], [["-7", "-2", "7/2"], ["7", "-2", "-7/2"]]))
        widest = "9" * 38
        self.assertEqual(query_engine.apply_ratios(columns, [[widest, "0", "1"]], derived)[1], [[widest, "1", widest + "/1"]])
        for row in (["1" + "0" * 38, "0", "1"], ["1", "0", "1" + "0" * 38]):
            with self.assertRaises(query_engine.Refused) as refusal:
                query_engine.apply_ratios(columns, [row], derived)
            self.assertEqual(str(refusal.exception), "ratio_out_of_range")
        # A result without ratios is returned untouched.
        self.assertEqual(query_engine.apply_ratios(["a"], [["1"]], {"hidden": [], "ratios": []}), (["a"], [["1"]]))

    def test_unsupported_shapes_are_refused_uniformly_and_sql_never_enters(self):
        # APP-020 clause 3: every shape outside the grammar gets a fixed code from one closed set,
        # exactly the three protocol members, and never a row, a message or engine text.
        total = self.aggregate(total=("sum", "bytes"))
        field = {"input_id": "events", "field_id": "bytes"}
        shapes = {
            "sql text as an operation": self.typed("SELECT 1"),
            "an sql operator": self.typed({"type": "sql", "text": "SELECT * FROM read_parquet('/etc/passwd')"}),
            "an engine command": self.typed({"type": "pragma", "name": "enable_external_access"}),
            "an untyped operation": self.typed({"fields": [field]}),
            "a join": self.typed({"type": "join", "on": "1=1"}),
            "a lookup": self.typed({"type": "lookup", "left": field, "right": field, "rule": "exact", "cardinality": "at_most_one"}),
            "a second aggregation": self.typed(total, total),
            "a filter after the aggregation": self.typed(total, {"type": "filter", "field": field, "comparison": "gt", "value": {"type": "integer", "unit": "byte", "value": "1"}}),
            "a limit that is not last": self.typed({"type": "limit", "rows": 1}, total),
            "a field of another input": self.typed({"type": "project", "fields": [{"input_id": "inventory", "field_id": "address"}]}),
            "an sql member on the query": dict(self.typed(total), sql="SELECT 1"),
            "another operator version": dict(self.typed(total), operator_version=2),
            "no operations": self.typed(),
        }
        codes = set()
        for label, query in shapes.items():
            result = self.child(self.request(query))
            self.assertEqual(result["outcome"], "refused", label)
            self.assertEqual(set(result), {"outcome", "reason", "elapsed_ms"}, label)
            codes.add(result["reason"])
        self.assertEqual(codes, {"query_shape_refused", "operator_not_qualified", "query_not_qualified"})

    def test_result_order_is_stable_under_ties(self):
        # APP-020 clause 3: three events share destination 203.0.113.10 and two share bytes; the
        # declared tiebreak decides every tie, so the order is one order, whatever the engine does.
        by_bytes = {"type": "sort", "fields": [{"field": {"input_id": "events", "field_id": "bytes"}, "direction": "desc"}],
                    "stable_tiebreak": {"input_id": "events", "field_id": "time"}}
        project = {"type": "project", "fields": [{"input_id": "events", "field_id": name} for name in ("time", "destination", "bytes")]}
        first = self.child(self.request(self.typed(project, by_bytes, window=False)))
        self.assertEqual(first["outcome"], "rows")
        ordered = sorted(first["rows"], key=lambda row: (-int(row[2]), row[0]))
        self.assertEqual(first["rows"], ordered)
        self.assertEqual(len({(row[2], row[0]) for row in first["rows"]}), len(first["rows"]), "the tiebreak is total here")
        for _ in range(4):
            self.assertEqual(self.child(self.request(self.typed(project, by_bytes, window=False)))["rows"], first["rows"])
        # A page of a tied order is its prefix.
        page = self.child(self.request(self.typed(project, by_bytes, {"type": "limit", "rows": 3}, window=False)))
        self.assertEqual((page["rows"], page["truncated_page"]), (first["rows"][:3], True))
        # Without a sort, rows keep the revision's own order (written by time), run after run.
        unsorted = self.child(self.request(self.typed(project, window=False)))
        self.assertEqual([row[0] for row in unsorted["rows"]], sorted(row[0] for row in unsorted["rows"]))
        for _ in range(4):
            self.assertEqual(self.child(self.request(self.typed(project, window=False)))["rows"], unsorted["rows"])
        # Groups come back in their key order with no sort operation.
        groups = self.child(self.request(self.typed(self.aggregate(("destination",), total=("sum", "bytes")))))
        self.assertEqual([row[0] for row in groups["rows"]], sorted(row[0] for row in groups["rows"]))

    # --- APP-021: exact arithmetic, units, windows and unknown values at the engine ---

    def revision_path(self, number):
        revision = f"00000000-0000-4000-8000-0000000021{number:02x}"
        path = self.cache / "o" / ORG / f"{SOURCE}.{revision}.parquet"
        self.addCleanup(path.unlink, True)
        return revision, path

    def fixture_revision(self, source, asset, number):
        """One asset of an APP-011 fixture CSV as a revision of this organization."""
        revision, path = self.revision_path(number)
        return {"digest": northstar_parquet(path, source, asset), "revision": revision}

    def written_revision(self, select, number):
        """A revision written by this test: what a file that skipped normalization could hold."""
        import duckdb
        revision, path = self.revision_path(number)
        connection = duckdb.connect()
        try:
            connection.execute(f"COPY ({select}) TO ? (FORMAT PARQUET)", [str(path)])
        finally:
            connection.close()
        return {"digest": "sha256:" + hashlib.sha256(path.read_bytes()).hexdigest(), "revision": revision}

    def refusal(self, request, reason, label=None):
        result = self.child(request) if isinstance(request, dict) else self.child_text(request)
        self.assertEqual((result["outcome"], result.get("reason")), ("refused", reason), label)
        self.assertEqual(set(result), {"outcome", "reason", "elapsed_ms"}, label)

    def child_text(self, text):
        """`child` for a request that is written as JSON text (a number `json.dumps` cannot write)."""
        completed = subprocess.run([sys.executable, "-I", str(HERE / "runtime.py"), "query"], input=text.encode(),
                                   capture_output=True, env={}, timeout=10)
        self.assertEqual(completed.returncode, 0, completed.stderr)
        lines = completed.stdout.decode().splitlines()
        self.assertEqual(len(lines), 1, "exactly one result line")
        return json.loads(lines[0])

    @staticmethod
    def exact(cell):
        """A ratio cell as the exact rational it writes; `fractions.Fraction` never rounds."""
        numerator, denominator = cell.split("/")
        return fractions.Fraction(int(numerator), int(denominator))

    @staticmethod
    def at(comparison, instant):
        return {"type": "filter", "field": {"input_id": "events", "field_id": "time"}, "comparison": comparison,
                "value": {"type": "timestamp", "value": instant}}

    def test_s02_five_events_1140000_and_114000_per_minute_with_the_upper_bound_excluded(self):
        # APP-021 clause 1 (S02): the revision holds all six events of `build-worker-17`; E6 sits
        # exactly on the window's end. Every number is recomputed from the file, in integers.
        counted = self.aggregate(events=("count", "time"), total_bytes=("sum", "bytes"))
        rate = self.ratio(output_field="bytes_per_minute")
        rows = lambda query: self.child(self.request(query))["rows"]  # noqa: E731
        self.assertEqual(rows(self.typed(counted, window=False)), [["6", "2040000"]])
        self.assertEqual(rows(self.typed(self.at("eq", WINDOW["end"]), counted, window=False)), [["1", "900000"]])
        s02 = self.child(self.request(self.typed(counted, rate)))
        self.assertEqual((s02["columns"], s02["rows"]), (["events", "total_bytes", "bytes_per_minute"], [["5", "1140000", "1140000/10"]]))
        self.assertEqual((s02["partial"], s02["truncated_page"], s02["total_scope"]), (False, False, "full_authorized_filtered_input"))
        self.assertEqual(int(s02["rows"][0][0]), len(EXPECTED["included_ids"]))
        self.assertEqual(s02["rows"][0][1], EXPECTED["total_bytes"])
        # 114,000 a minute over the whole ten-minute window, never 228,000 over the five minutes the events span.
        self.assertEqual(self.exact(s02["rows"][0][2]), int(EXPECTED["bytes_per_minute"]))
        self.assertEqual(self.exact(s02["rows"][0][2]), 114000)
        unmatched = rows(self.typed(windowed(self.typed(counted, rate, window=False), "198.51.100.7")["operations"][0], counted, rate))
        self.assertEqual(unmatched, [["2", "900000", "900000/10"]])
        self.assertEqual(self.exact(unmatched[0][2]), int(EXPECTED["unmatched_bytes_per_minute"]))
        # The upper bound is excluded and the lower bound included: one second or one minute decides E6 and E1.
        def bounded(start, end, *operations):
            query = self.typed(*operations)
            query["window"].update({"start": start, "end": end})
            return rows(query)
        self.assertEqual(bounded("2026-10-22T10:00:00Z", "2026-10-22T10:10:01Z", counted), [["6", "2040000"]])
        self.assertEqual(bounded("2026-10-22T10:00:00Z", "2026-10-22T10:11:00Z", counted, rate), [["6", "2040000", "2040000/11"]])
        self.assertEqual(bounded("2026-10-22T10:00:01Z", "2026-10-22T10:10:00Z", counted), [["4", "1080000"]])
        self.assertEqual(bounded("2026-10-22T10:01:00Z", "2026-10-22T10:10:00Z", counted, rate), [["4", "1080000", "1080000/9"]])
        # The same half-open range written as two typed filters; `lte` is what would include E6.
        self.assertEqual(rows(self.typed(self.at("gte", WINDOW["start"]), self.at("lt", WINDOW["end"]), counted, window=False)), [["5", "1140000"]])
        self.assertEqual(rows(self.typed(self.at("gte", WINDOW["start"]), self.at("lte", WINDOW["end"]), counted, window=False)), [["6", "2040000"]])
        # No coverage is assumed: a minute without an event has no row; it is never written as a zero.
        timeline = rows(windowed(self.views["timeline"]["query"]))
        minutes = {minute for minute, _, _ in timeline}
        self.assertEqual(minutes, {f"2026-10-22T10:{i:02d}:00Z" for i, v in enumerate(EXPECTED["minute_bytes"]) if v != "0"})
        self.assertNotIn("2026-10-22T10:04:00Z", minutes)
        self.assertTrue(all(int(size) > 0 for _, _, size in timeline))

    def test_boundary_canary_and_ops_runner_oracles(self):
        # APP-021 clause 1: the independent APP-011 oracles of three more fixtures, each recomputed
        # from its own file over the S02 window. `boundaries` has an event one second before the
        # window (B0), on its start (B1), one second before its end (B2) and on its end (B3).
        expected = json.loads((REPOSITORY / "fixtures/phase-one/v1/expected.json").read_text())
        counted = self.aggregate(events=("count", "time"), total_bytes=("sum", "bytes"))
        cases = (("boundaries", "window-boundaries-csv", "build-worker-17", 2), ("canary", "canary-events-csv", "canary-worker", 2),
                 ("ops-runner", "ops-runner-events-csv", "ops-runner-04", 2))
        for number, (name, source, asset, events) in enumerate(cases):
            source = self.fixture_revision(source, asset, number)
            result = self.child(self.request(self.typed(counted, self.ratio(output_field="bytes_per_minute")), **source))
            self.assertEqual(result["outcome"], "rows", name)
            count, total, per_minute = result["rows"][0]
            self.assertEqual((int(count), total), (len(expected[name].get("included_ids", range(events))), expected[name]["total_bytes"]), name)
            self.assertEqual(self.exact(per_minute), int(expected[name]["bytes_per_minute"]), name)
            if name == "boundaries":
                # Both outside events are in the file; only the half-open window leaves them out.
                whole = self.child(self.request(self.typed(counted, window=False), **source))["rows"]
                self.assertEqual(whole, [["4", "1150"]])
                for instant, size in (("2026-10-22T09:59:59Z", "100"), ("2026-10-22T10:10:00Z", "1000")):
                    one = self.child(self.request(self.typed(self.at("eq", instant), counted, window=False), **source))["rows"]
                    self.assertEqual(one, [["1", size]], instant)

    def test_spend_review_64000_cents_and_the_45000_cent_queue_are_exact(self):
        # APP-021 clause 1 (N6, S05): integer currency. The Spend Review fixture's three expenses
        # are 64,000 cents; the seeded `queue` view (amount >= 20,000 cents, a USD exponent-2 money
        # literal) holds EXP-002 alone, 45,000 cents. Minor units are BIGINT; no float exists.
        import duckdb
        root = REPOSITORY / "fixtures/phase-one/v1"
        item = [s for s in json.loads((root / "manifest.json").read_text())["sources"] if s["id"] == "spend-review-csv"][0]
        expenses = [(row["expense_id"], verify.integer(row["amount_cents"])) for row in verify.table(root, item) if row["currency"] == "USD"]
        self.assertEqual(len(expenses), 3)
        revision, path = self.revision_path(0x60)
        connection = duckdb.connect()
        try:
            connection.execute("CREATE TABLE expenses(expense_id VARCHAR NOT NULL, amount BIGINT NOT NULL)")
            connection.executemany("INSERT INTO expenses VALUES (?, ?)", expenses)
            connection.execute("COPY (SELECT expense_id, amount FROM expenses ORDER BY expense_id) TO ? (FORMAT PARQUET)", [str(path)])
        finally:
            connection.close()
        digest = "sha256:" + hashlib.sha256(path.read_bytes()).hexdigest()
        definition = json.loads((REPOSITORY / "contracts/fixtures/spend-review.json").read_text())["definition"]["content"]
        fields = [i for i in definition["inputs"] if i["id"] == "expenses"][0]["fields"]
        views = {view["id"]: view for view in definition["views"]}
        oracle = json.loads((root / "expected.json").read_text())["spend-review"]

        def run(query):
            request = self.request(query, digest=digest, revision=revision)
            request["source"].update({"input_id": "expenses", "fields": fields})
            return self.child(request)
        amount = {"input_id": "expenses", "field_id": "amount"}
        total = {"type": "aggregate", "group_by": [], "measures": [{"id": "total", "operation": "sum", "field": amount},
                                                                 {"id": "claims", "operation": "count", "field": amount}]}
        whole = run({"operator_version": 1, "inputs": ["expenses"], "operations": [total], "null_policy": "unknown"})
        self.assertEqual((whole["outcome"], whole["rows"]), ("rows", [[oracle["total_cents"], "3"]]))
        self.assertEqual(whole["rows"][0][0], "64000")
        queue = run(views["queue"]["query"])
        self.assertEqual((queue["columns"], queue["rows"]), (["expense_id", "amount"], [["EXP-002", oracle["queue_cents"]]]))
        self.assertEqual([row[0] for row in queue["rows"]], oracle["queue_ids"])
        queued = copy.deepcopy(views["queue"]["query"])
        queued["operations"].append(total)
        self.assertEqual(run(queued)["rows"], [["45000", "1"]])
        # The threshold is inclusive at the exact cent: 45,000 is in at 45,000 and out at 45,001.
        for cents, expected in (("45000", [["45000", "1"]]), ("45001", [[None, "0"]])):
            edge = copy.deepcopy(queued)
            edge["operations"][0]["value"]["minor_units"] = cents
            self.assertEqual(run(edge)["rows"], expected, cents)
        # The same threshold in another currency is refused, never compared with the USD cents.
        euros = copy.deepcopy(queued)
        euros["operations"][0]["value"]["currency"] = "EUR"
        refused = run(euros)
        self.assertEqual((refused["outcome"], refused["reason"]), ("refused", "currency_refused"))

    def test_a_ratio_unit_is_derived_from_its_operands_never_converted(self):
        # APP-021 clause 2: a ratio's unit is `<numerator unit>_per_<denominator unit>`. The sum of an
        # integer field has that field's unit, the window has `minute`, a constant has its declared
        # unit, and a count has no declared unit (its side is the definition's own word).
        total = self.aggregate(total_bytes=("sum", "bytes"), events=("count", "bytes"))
        by = lambda measure: {"type": "measure", "id": measure}  # noqa: E731
        thousand = {"type": "constant", "value": "1000", "unit": "kilobyte"}
        accepted = {
            "bytes over the window": self.ratio(),
            "bytes over a count": self.ratio(denominator=by("events"), output_unit="byte_per_event"),
            "a count over bytes": self.ratio("events", by("total_bytes"), output_unit="event_per_byte"),
            "a count over the window": self.ratio("events", output_unit="event_per_minute"),
            "a count over a count": self.ratio("events", by("events"), output_unit="event_per_row"),
            "bytes over bytes": self.ratio(denominator=by("total_bytes"), output_unit="byte_per_byte"),
            "bytes over a constant": self.ratio(denominator=thousand, output_unit="byte_per_kilobyte"),
        }
        for label, operation in accepted.items():
            self.assertEqual(self.child(self.request(self.typed(total, operation)))["outcome"], "rows", label)
        refused = {
            "bits for bytes": self.ratio(output_unit="bit_per_minute"),
            "seconds for minutes": self.ratio(output_unit="byte_per_second"),
            "a silent conversion to kilobytes": self.ratio(output_unit="kilobyte_per_minute"),
            "a conversion by a constant": self.ratio(denominator=thousand, output_unit="kilobyte"),
            "the numerator's unit alone": self.ratio(output_unit="byte"),
            "the operands swapped": self.ratio(output_unit="minute_per_byte"),
            "a longer unit": self.ratio(output_unit="byte_per_minute_per_minute"),
            "a count that takes the sum's side": self.ratio("events", by("total_bytes"), output_unit="byte_per_event"),
            "no counted side": self.ratio(denominator=by("events"), output_unit="byte_per_"),
            "a count over a count with no relation": self.ratio("events", by("events"), output_unit="ratio"),
            "another constant unit": self.ratio(denominator={"type": "constant", "value": "10", "unit": "minute"}, output_unit="byte_per_second"),
            # Review of PR #212: a count's own word is never the unit of a field of the input, and never a rate.
            "a count shown as bytes a minute": self.ratio("events", output_unit="byte_per_minute"),
            "a count shown as a rate a minute": self.ratio("events", output_unit="byte_per_minute_per_minute"),
            "a count over a count shown as bytes": self.ratio("events", by("events"), output_unit="byte_per_row"),
            "a count over a count shown per byte": self.ratio("events", by("events"), output_unit="event_per_byte"),
            "a count over a constant shown as bytes": self.ratio("events", thousand, output_unit="byte_per_kilobyte"),
            "a counted side that is itself a rate": self.ratio(denominator=by("events"), output_unit="byte_per_event_per_row"),
            "a count over a count in three words": self.ratio("events", by("events"), output_unit="event_per_row_per_row"),
            "a counted side that is the word per": self.ratio(denominator=by("events"), output_unit="byte_per_per"),
        }
        for label, operation in refused.items():
            self.refusal(self.request(self.typed(total, operation)), "unit_refused", label)
        # The same for a decimal field's unit and a money field's currency: a count of expenses is not dollars.
        ledger = [{"id": "time", "value_type": {"type": "timestamp"}, "nullable": False},
                  {"id": "amount", "value_type": {"type": "money", "currency": "USD", "minor_unit_exponent": 2}, "nullable": False},
                  {"id": "share", "value_type": {"type": "decimal", "scale": 4, "unit": "percent"}, "nullable": False}]
        counted = {"type": "aggregate", "group_by": [], "measures": [
            {"id": "expenses", "operation": "count", "field": {"input_id": "events", "field_id": "amount"}}]}
        query_engine.compile_plan(self.typed(counted, self.ratio("expenses", output_unit="expense_per_minute")), "unread.parquet", fields=ledger)
        for unit in ("usd_per_minute", "percent_per_minute"):
            with self.assertRaises(query_engine.Refused, msg=unit) as refused_unit:
                query_engine.compile_plan(self.typed(counted, self.ratio("expenses", output_unit=unit)), "unread.parquet", fields=ledger)
            self.assertEqual(str(refused_unit.exception), "unit_refused", unit)
        # A filter literal in another unit, or a decimal literal at another scale, is never compared as a bare number.
        bits = {"type": "filter", "field": {"input_id": "events", "field_id": "bytes"}, "comparison": "gte",
                "value": {"type": "integer", "unit": "bit", "value": "8"}}
        self.refusal(self.request(self.typed(bits, total)), "unit_refused")
        share = [{"id": "share", "value_type": {"type": "decimal", "scale": 4, "unit": "percent"}, "nullable": False}]
        literal = lambda **changes: self.typed({"type": "filter", "field": {"input_id": "events", "field_id": "share"}, "comparison": "gte",  # noqa: E731
                                                "value": {"type": "decimal", "coefficient": "125000", "scale": 4, "unit": "percent", **changes}}, window=False)
        query_engine.compile_plan(literal(), "unread.parquet", fields=share)
        for changes in ({"scale": 2}, {"unit": "basis_point"}):
            with self.assertRaises(query_engine.Refused, msg=changes) as refused_literal:
                query_engine.compile_plan(literal(**changes), "unread.parquet", fields=share)
            self.assertEqual(str(refused_literal.exception), "unit_refused", changes)

    def test_another_currency_or_exponent_is_refused_never_summed(self):
        # APP-021 clause 2: this edition admits USD at exponent 2 only. A field in another currency
        # or at another exponent is refused before any row is read, whatever the query does with it,
        # and a literal in another currency is never compared with the column's minor units.
        money = lambda **changes: [{"id": "amount", "value_type": {"type": "money", "currency": "USD", "minor_unit_exponent": 2, **changes},  # noqa: E731
                                    "nullable": False}]
        field = {"input_id": "events", "field_id": "amount"}
        spend = {"operator_version": 1, "inputs": ["events"], "null_policy": "unknown",
                 "operations": [{"type": "aggregate", "group_by": [], "measures": [{"id": "spend", "operation": "sum", "field": field}]}]}
        query_engine.compile_plan(spend, "unread.parquet", fields=money())
        for changes in ({"currency": "EUR"}, {"minor_unit_exponent": 3}, {"minor_unit_exponent": 0}, {"currency": "usd"}):
            with self.assertRaises(query_engine.Refused, msg=changes) as refused:
                query_engine.compile_plan(spend, "unread.parquet", fields=money(**changes))
            self.assertEqual(str(refused.exception), "currency_refused", changes)
        euros = copy.deepcopy(spend)
        euros["operations"].insert(0, {"type": "filter", "field": field, "comparison": "gte",
                                       "value": {"type": "money", "minor_units": "20000", "currency": "EUR", "minor_unit_exponent": 2}})
        with self.assertRaises(query_engine.Refused) as refused:
            query_engine.compile_plan(euros, "unread.parquet", fields=money())
        self.assertEqual(str(refused.exception), "currency_refused")
        # Through the real child: the request's own field list names the currency.
        request = self.request(self.typed(self.aggregate(total=("sum", "bytes"))))
        request["source"]["fields"] = query_engine.FIELDS + money(currency="EUR")
        self.refusal(request, "currency_refused")

    def test_ambiguous_timestamps_are_refused(self):
        # APP-021 clause 2: an instant is the contract's fixed-width UTC whole second and nothing
        # else. `strptime` alone also reads a short hour, a lowercase `t`/`z` and a non-ASCII digit.
        total = self.aggregate(total=("sum", "bytes"))
        ambiguous = ["2026-10-22T9:00:00Z", "2026-10-22t10:00:00z", "2026-10-22T10:00:00z", "２０２６-10-22T10:00:00Z",
                     "2026-10-22T10:00:0٠Z", "2026-10-22 10:00:00Z", "2026-10-22T10:00:00", "2026-10-22T10:00:00+00:00",
                     "2026-10-22T10:00:00.000Z", "2026-10-22T10:00:60Z", "2026-10-22T10:00:00Z\n", "2026-10-22T10:00Z", "20261022T100000Z"]
        for text in ambiguous:
            query = self.typed(total)
            query["window"]["start"] = text
            self.refusal(self.request(query), "window_refused", repr(text))
            query = self.typed(total)
            query["window"].update({"start": "2026-10-21T10:00:00Z", "end": text})
            self.refusal(self.request(query), "window_refused", repr(text))
            self.refusal(self.request(self.typed(self.at("gte", text), total, window=False)), "literal_not_qualified", repr(text))
        # A date literal is the contract's fixed-width `YYYY-MM-DD` in ASCII digits (review of PR #212):
        # `date.fromisoformat` alone also reads the basic format and an ISO week date.
        due = [{"id": "due", "value_type": {"type": "date"}, "nullable": False}]
        on = lambda value: self.typed({"type": "filter", "field": {"input_id": "events", "field_id": "due"}, "comparison": "lt",  # noqa: E731
                                       "value": {"type": "date", "value": value}}, window=False)
        query_engine.compile_plan(on("2026-10-22"), "unread.parquet", fields=due)
        for text in ("20261022", "2026-W43-4", "2026W434", "２０２６-10-22", "2026-10-2٢", "2026-1-2", "2026-10-22T00:00:00",
                     "2026-10-22 ", "2026-10-22\n", "2026-02-31", "0000-01-01", 20261022, None):
            with self.assertRaises(query_engine.Refused, msg=repr(text)) as refused_date:
                query_engine.compile_plan(on(text), "unread.parquet", fields=due)
            self.assertEqual(str(refused_date.exception), "literal_not_qualified", repr(text))
        # A stored time column that is not the normalized naive-UTC TIMESTAMP is not read as one.
        stored = {
            "a zoned column": "TIMESTAMPTZ '2026-10-22 10:01:00+02'",
            "text": "'2026-10-22T10:01:00Z'",
            "a date": "DATE '2026-10-22'",
            "nanoseconds": "TIMESTAMP_NS '2026-10-22 10:01:00.000000001'",
            "epoch seconds": "1792663260::BIGINT",
        }
        for number, (label, value) in enumerate(stored.items(), 0x10):
            source = self.written_revision(f"SELECT {value} AS time, '203.0.113.10' AS destination, 5::BIGINT AS bytes", number)
            for query in (self.typed(total), self.typed(total, window=False)):
                self.refusal(self.request(query, **source), "timestamp_refused", label)
        # A fraction of a second in a TIMESTAMP column is never released as its whole second.
        source = self.written_revision("SELECT TIMESTAMP '2026-10-22 10:01:00.5' AS time, '203.0.113.10' AS destination, 5::BIGINT AS bytes", 0x20)
        released = {"type": "project", "fields": [{"input_id": "events", "field_id": "time"}]}
        self.refusal(self.request(self.typed(released), **source), "timestamp_refused")
        # Its minute bucket is a bucket, not the instant: 10:01:00.5 is in the minute of 10:01.
        bucket = self.child(self.request(windowed(self.views["timeline"]["query"]), **source))
        self.assertEqual(bucket["rows"], [["2026-10-22T10:01:00Z", "203.0.113.10", "5"]])
        self.refusal(self.request(self.typed(self.aggregate(first=("min", "time"))), **source), "timestamp_refused")

    def test_unsafe_numbers_and_inexact_columns_are_refused(self):
        # APP-021 clause 2: every business integer travels as decimal text of at most 38 digits; a JSON
        # number in the request is a safe integer or the request is refused; no float is read or released.
        total = self.aggregate(total=("sum", "bytes"))
        page = lambda rows: self.typed(total, {"type": "limit", "rows": rows})  # noqa: E731
        self.assertEqual(self.child(self.request(page(1)))["rows"], [["1140000"]])
        marker = '"rows": 1}'
        text = json.dumps(self.request(page(1)))
        self.assertIn(marker, text)
        for number in ("1.0", "1e0", "1E2", "9007199254740992", "-9007199254740992", "9" * 5000, "NaN", "Infinity", "-Infinity"):
            self.refusal(json.dumps(self.request(page(1))).replace(marker, '"rows": %s}' % number), "number_refused", number[:20])
        self.refusal(json.dumps(self.request(page(1))).replace('"deadline_ms": 1800', '"deadline_ms": 1800.0'), "number_refused")
        bucket = self.typed({"type": "time_bucket", "field": {"input_id": "events", "field_id": "time"}, "seconds": 60, "timezone": "UTC", "output_field": "minute"})
        self.refusal(json.dumps(self.request(bucket)).replace('"seconds": 60', '"seconds": 60.0'), "number_refused")
        for rows in (True, "1", None, 0, -1, 501):
            self.refusal(self.request(page(rows)), "query_shape_refused", repr(rows))
        # An integer literal is its decimal text: a JSON number, 39 digits or five thousand are refused, never an engine error.
        literal = lambda value: self.typed({"type": "filter", "field": {"input_id": "events", "field_id": "bytes"}, "comparison": "gte",  # noqa: E731
                                            "value": {"type": "integer", "unit": "byte", "value": value}}, total)
        self.assertEqual(self.child(self.request(literal("300000")))["rows"], [["900000"]])
        for value in (300000, "1" + "0" * 38, "9" * 5000, str(2**63), str(-2**63 - 1), "3e5", "300000.0", "0x10"):
            self.refusal(self.request(literal(value)), "literal_not_qualified", repr(value)[:20])
        # A column declared an integer and stored as anything but an exact integer is not summed.
        stored = {"a double": "5.5::DOUBLE", "a float": "5::FLOAT", "a fixed decimal": "5.50::DECIMAL(18,2)", "text": "'5'", "a boolean": "true"}
        for number, (label, value) in enumerate(stored.items(), 0x30):
            source = self.written_revision(f"SELECT TIMESTAMP '2026-10-22 10:01:00' AS time, '203.0.113.10' AS destination, {value} AS bytes", number)
            self.refusal(self.request(self.typed(total), **source), "inexact_number_refused", label)
        narrow = self.written_revision("SELECT TIMESTAMP '2026-10-22 10:01:00' AS time, '203.0.113.10' AS destination, 5::INTEGER AS bytes", 0x3f)
        self.assertEqual(self.child(self.request(self.typed(total), **narrow))["rows"], [["5"]])
        # Any other declared column must be stored as its normalized type too, and must be there.
        for number, select in enumerate(("SELECT TIMESTAMP '2026-10-22 10:01:00' AS time, 7::BIGINT AS destination, 5::BIGINT AS bytes",
                                         "SELECT TIMESTAMP '2026-10-22 10:01:00' AS time, 5::BIGINT AS bytes"), 0x40):
            self.refusal(self.request(self.typed(total), **self.written_revision(select, number)), "source_type_refused", select)
        # What the engine releases: exact text, at most 38 digits, never a float or a fixed-point number.
        import decimal
        widest = 10**38 - 1
        self.assertEqual(query_engine.encode_rows([[widest, -widest, 0, None, True, "x"]]), [[str(widest), str(-widest), "0", None, True, "x"]])
        for value, reason in ((10**38, "integer_out_of_range"), (-10**38, "integer_out_of_range"), (1.0, "inexact_number_refused"),
                              (float("nan"), "inexact_number_refused"), (decimal.Decimal("1.50"), "inexact_number_refused"),
                              (datetime.datetime(2026, 10, 22, 10, 0, 0, 500000), "timestamp_refused"),
                              (datetime.datetime(2026, 10, 22, 10, 0, tzinfo=datetime.timezone(datetime.timedelta(hours=2))), "timestamp_refused")):
            with self.assertRaises(query_engine.Refused, msg=repr(value)) as refused:
                query_engine.encode_rows([[value]])
            self.assertEqual(str(refused.exception), reason, repr(value))

    def test_no_division_and_no_float_enters_the_sql(self):
        # APP-021: the SQL of a ratio holds no division and no float cast; the ratio is two exact integers.
        plans = [query_engine.compile_plan(seeded_views(edition="", name="northstar")["rate"]["query"], "unread.parquet"),
                 query_engine.compile_plan(self.typed(self.aggregate(("destination",), total=("sum", "bytes"), events=("count", "bytes")),
                                                      self.ratio("total", {"type": "measure", "id": "events"}, output_unit="byte_per_event")), "unread.parquet")]
        for sql, params, derived in plans:
            self.assertEqual(len(derived["ratios"]), 1)
            for token in ("/", "DOUBLE", "FLOAT", "REAL", "DECIMAL", "avg(", "round("):
                self.assertNotIn(token, sql)
            self.assertTrue(all(type(parameter) in (str, int) for parameter in params))

    def test_a_sum_over_an_unknown_value_is_refused_with_or_without_a_ratio(self):
        # APP-021 clause 2, ADR-009 D9.7 (m9): a total that leaves an unknown value out assumes it is
        # zero. Every `sum` refuses with the contract's code; no ratio is needed for that.
        source = self.written_revision("SELECT * FROM (VALUES (TIMESTAMP '2026-10-22 10:01:00', '203.0.113.10', 5::BIGINT),"
                                       " (TIMESTAMP '2026-10-22 10:02:00', '203.0.113.20', NULL::BIGINT)) AS t(time, destination, bytes)", 0x50)
        nullable = [dict(field, nullable=True) for field in query_engine.FIELDS]

        def run(*operations):
            request = self.request(self.typed(*operations), **source)
            request["source"]["fields"] = nullable
            return request
        self.refusal(run(self.aggregate(total=("sum", "bytes"))), "unknown_value_in_aggregate")
        self.refusal(run(self.aggregate(("destination",), total=("sum", "bytes"))), "unknown_value_in_aggregate")
        self.refusal(run(self.aggregate(largest=("max", "bytes"), total=("sum", "bytes"))), "unknown_value_in_aggregate")
        # The unknown value filtered out of the input: the sum is over known values only and runs.
        known = {"type": "filter", "field": {"input_id": "events", "field_id": "destination"}, "comparison": "eq", "value": {"type": "text", "value": "203.0.113.10"}}
        result = self.child(run(known, self.aggregate(total=("sum", "bytes"))))
        self.assertEqual((result["columns"], result["rows"]), (["total"], [["5"]]))
        # `count`, `min` and `max` of a field are over its known values; that is what they are declared to be.
        result = self.child(run(self.aggregate(known=("count", "bytes"), least=("min", "bytes"), most=("max", "bytes"), rows=("count", "time"))))
        self.assertEqual((result["columns"], result["rows"]), (["known", "least", "most", "rows"], [["1", "5", "5", "2"]]))

    def test_worker_cannot_read_outside_organization_cache(self):
        # The other organization has no copy; this organization's file is not reachable from it.
        foreign = self.child(self.request(windowed(self.views["total"]["query"]), organization=OTHER))
        self.assertEqual((foreign["outcome"], foreign["reason"]), ("refused", "source_unavailable"))
        link = self.cache / "o" / OTHER / f"{SOURCE}.{REVISION}.parquet"
        link.symlink_to(self.path)
        self.addCleanup(link.unlink)
        linked = self.child(self.request(windowed(self.views["total"]["query"]), organization=OTHER))
        self.assertEqual(linked["reason"], "source_unavailable")
        wrong = self.child(self.request(windowed(self.views["total"]["query"]), digest="sha256:" + "0" * 64))
        self.assertEqual(wrong["reason"], "source_digest_mismatch")

    def test_engine_has_no_external_access_and_locked_configuration(self):
        scratch = Path(tempfile.mkdtemp(prefix="direct-", dir=self.directory))
        self.addCleanup(shutil.rmtree, scratch)
        connection = query_engine.connect(scratch, [self.path])
        try:
            settings = dict(connection.execute("SELECT name, value FROM duckdb_settings() WHERE name IN "
                                               "('enable_external_access','lock_configuration','autoload_known_extensions','threads','memory_limit')").fetchall())
            self.assertEqual(settings["enable_external_access"], "false")
            self.assertEqual(settings["lock_configuration"], "true")
            self.assertEqual(settings["autoload_known_extensions"], "false")
            self.assertEqual(settings["threads"], "2")
            with self.assertRaises(Exception):
                connection.execute("SET enable_external_access=true")
            secret = self.directory / "outside.csv"
            secret.write_text("a\n1\n")
            with self.assertRaises(Exception):
                connection.execute("SELECT * FROM read_csv(?)", [str(secret)]).fetchall()
            with self.assertRaises(Exception):
                connection.execute("INSTALL httpfs")
            self.assertEqual(connection.execute("SELECT sum(bytes) FROM read_parquet(?)", [str(self.path)]).fetchone()[0], 2040000)
        finally:
            connection.close()

    def test_deadline_reports_failed_never_zero(self):
        result = self.child(self.request(windowed(self.views["total"]["query"]), deadline_ms=1))
        self.assertEqual((result["outcome"], result["reason"]), ("failed", "deadline"))
        self.assertNotIn("rows", result)

    def test_request_shape_is_closed(self):
        request = self.request(windowed(self.views["total"]["query"]))
        request["sql"] = "SELECT 1"
        self.assertEqual(self.child(request)["reason"], "request_refused")
        request = self.request(windowed(self.views["total"]["query"]))
        request["source"]["s3_key"] = f"o/{OTHER}/s/{SOURCE}/r/{REVISION}/part.parquet"
        self.assertEqual(self.child(request)["reason"], "request_refused")
        # The field list is closed too: a field outside the contract's column types, an extra member or
        # a non-local id refuses before any engine admission (deviation 6).
        for fields in [[{"id": "time", "value_type": {"type": "reference", "target_input": "x"}, "nullable": False}],
                       [{"id": "time", "value_type": {"type": "timestamp"}, "nullable": False, "sql": "x"}],
                       [{"id": "Time", "value_type": {"type": "timestamp"}, "nullable": False}], [], "fields"]:
            request = self.request(windowed(self.views["total"]["query"]))
            request["source"]["fields"] = fields
            self.assertEqual(self.child(request)["reason"], "request_refused", fields)
        # A window needs a `time` timestamp field; the Rust parent refuses it first, the child again.
        request = self.request(windowed(self.views["total"]["query"]))
        request["source"]["fields"] = [{"id": "destination", "value_type": {"type": "text"}, "nullable": False}]
        self.assertEqual(self.child(request)["reason"], "window_refused")

    def test_per_request_child_latency(self):
        # Recorded in evidence/APP-012 from the Rust measurement; this keeps a local bound visible.
        started = time.monotonic()
        for _ in range(3):
            self.assertEqual(self.child(self.request(windowed(self.views["total"]["query"])))["outcome"], "rows")
        self.assertLess((time.monotonic() - started) / 3, 1.8)


class RevisionCache(unittest.TestCase):
    def test_fetch_verifies_digest_and_renames_read_only(self):
        from botocore.response import StreamingBody
        from botocore.stub import Stubber
        import boto3
        data = b"PAR1-synthetic"
        directory = Path(tempfile.mkdtemp(prefix="cache-"))
        self.addCleanup(shutil.rmtree, directory)
        os.chmod(directory, 0o700)
        client = boto3.client("s3", region_name="us-east-1", aws_access_key_id="unit", aws_secret_access_key="unit")
        request = {"organization_id": ORG, "source_id": SOURCE, "revision_id": REVISION,
                   "normalized_digest": "sha256:" + hashlib.sha256(data).hexdigest(), "cache_root": str(directory)}
        key = f"o/{ORG}/s/{SOURCE}/r/{REVISION}/part.parquet"
        with Stubber(client) as stub:
            stub.add_response("get_object", {"Body": StreamingBody(io.BytesIO(data), len(data)), "ContentLength": len(data)},
                              {"Bucket": "bucket", "Key": key})
            self.assertEqual(runtime.fetch_revision(client, "bucket", request), {"cached": True, "bytes": len(data)})
        target = directory / "o" / ORG / f"{SOURCE}.{REVISION}.parquet"
        self.assertEqual(target.read_bytes(), data)
        self.assertEqual(target.stat().st_mode & 0o777, 0o400)
        wrong = dict(request, revision_id="00000000-0000-4000-8000-000000000070", normalized_digest="sha256:" + "1" * 64)
        with Stubber(client) as stub:
            stub.add_response("get_object", {"Body": StreamingBody(io.BytesIO(data), len(data)), "ContentLength": len(data)},
                              {"Bucket": "bucket", "Key": runtime.revision_key(wrong)})
            with self.assertRaises(runtime.Refused):
                runtime.fetch_revision(client, "bucket", wrong)
        self.assertEqual(sorted(p.name for p in (directory / "o" / ORG).iterdir()), [target.name])

    def test_cache_request_is_closed(self):
        with self.assertRaises(runtime.Refused):
            runtime.cache_request(json.dumps({"organization_id": ORG}).encode())
        with self.assertRaises(runtime.Refused):
            runtime.cache_request(json.dumps({"organization_id": "../x", "source_id": SOURCE, "revision_id": REVISION,
                                              "normalized_digest": "sha256:" + "0" * 64, "cache_root": "/c"}).encode())


if __name__ == "__main__":
    unittest.main()
