"""APP-012 engine child checks (ADR-007 D7.10): the real `runtime.py query` child
over the operator-shaped Northstar revision, against the APP-011 oracles.

Needs `duckdb` 2.0.0 (and, for the cache fetch, `botocore`), as in the image;
the locked operator environment provides both. No AWS call: the fetch uses
botocore's Stubber.
"""
import copy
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


def northstar_parquet(target):
    """The operator's `normalize` over the independent CSV reader (APP-077 adapter)."""
    import duckdb
    root = REPOSITORY / "fixtures/phase-one/v1"
    manifest = json.loads((root / "manifest.json").read_text())
    item = [s for s in manifest["sources"] if s["id"] == "northstar-events-csv"][0]
    rows = [r for r in verify.table(root, item) if r["asset"] == "build-worker-17"]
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
            self.ratio("total", {"type": "constant", "value": "1000", "unit": "kilobyte"}, output_field="kilobytes", output_unit="kilobyte"))))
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
        none = self.child(self.request(self.typed(nowhere, counted, self.ratio("events"))))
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
                          self.ratio(numerator, {"type": "measure", "id": denominator}))
            self.assertEqual((counted["outcome"], counted["reason"]), ("refused", "unknown_value_in_aggregate"), numerator)
        # A measure no ratio reads keeps its qualified behavior, and a ratio over known columns runs.
        known = run(self.aggregate(total=("sum", "bytes"), times=("count", "time")), self.ratio("times"))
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
        for operation in (self.ratio("payments", by("total_bytes")), self.ratio("total_bytes", by("payments")), self.ratio("payments")):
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
