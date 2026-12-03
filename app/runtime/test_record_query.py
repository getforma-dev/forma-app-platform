"""Full app-owned snapshots use the existing confined, typed query compiler."""
import copy
import hashlib
import json
import os
from pathlib import Path
import tempfile
import time
import unittest

import query_engine as engine


FIELDS = [{"id": "amount", "value_type": {"type": "decimal", "scale": 2, "unit": "count"}, "nullable": False},
          {"id": "name", "value_type": {"type": "text"}, "nullable": True},
          {"id": "active", "value_type": {"type": "boolean"}, "nullable": False}]
REF = {"input_id": "app_data", "field_id": "amount"}


class RecordQueryTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)

    def tearDown(self):
        self.temp.cleanup()

    def request(self, rows, operations, fields=None):
        root = self.root / str(len(list(self.root.iterdir())))
        root.mkdir(mode=0o700)
        path = root / "records.ndjson"
        path.write_text("".join(json.dumps(row) + "\n" for row in rows))
        os.chmod(path, 0o600)
        request = {"organization_id": "00000000-0000-4000-8000-000000000001",
                   "source": {"kind": "records", "input_id": "app_data", "fields": fields or FIELDS,
                              "digest": "sha256:" + hashlib.sha256(path.read_bytes()).hexdigest()},
                   "query": {"operator_version": 1, "null_policy": "unknown", "inputs": ["app_data"], "operations": operations},
                   "cache_root": str(self.root), "scratch": str(root), "deadline_ms": 1800}
        return engine.parse_request(json.dumps(request).encode())

    def run_query(self, rows, operations, fields=None):
        return engine.execute(self.request(rows, operations, fields), time.monotonic())

    def test_full_snapshot_over_2000_rows_exact_decimal_filters_and_new_records(self):
        rows = [{"amount": "125", "name": "selected", "active": True} for _ in range(3001)]
        rows.append({"amount": "999", "name": "other", "active": False})
        operations = [{"type": "filter", "field": {"input_id": "app_data", "field_id": "name"},
                       "comparison": "eq", "value": {"type": "text", "value": "selected"}},
                      {"type": "aggregate", "group_by": [], "measures": [
                          {"id": "total", "operation": "sum", "field": REF},
                          {"id": "rows", "operation": "count", "field": REF}]}]
        first = self.run_query(rows, operations)
        self.assertEqual(first["rows"], [["375125", "3001"]])
        self.assertFalse(first["partial"])
        rows[0]["amount"] = "200"
        rows.append({"amount": "25", "name": "selected", "active": True})
        self.assertEqual(self.run_query(rows, operations)["rows"], [["375225", "3002"]])

    def test_null_empty_boolean_and_large_exact_scalar_survive_projection(self):
        rows = [{"amount": "9007199254740993", "name": "", "active": False},
                {"amount": "-25", "name": None, "active": True}]
        result = self.run_query(rows, [{"type": "project", "fields": [REF,
            {"input_id": "app_data", "field_id": "name"}, {"input_id": "app_data", "field_id": "active"}]}])
        self.assertEqual(result["rows"], [["9007199254740993", "", False], ["-25", None, True]])
        empty = self.run_query([], [{"type": "aggregate", "group_by": [], "measures": [{"id": "total", "operation": "sum", "field": REF}]}])
        self.assertEqual(empty["rows"], [[None]])

    def test_ratio_over_a_records_input_is_exact_and_refuses_unknown_and_zero(self):
        # APP-020 (ADR-009 D9.7): the same ratio over committed records, whose sums are HUGEINT.
        # The operand is a sum over an integer field (review: a decimal or money sum is no operand).
        counted = [{"id": "amount", "value_type": {"type": "integer", "unit": "count"}, "nullable": False}] + FIELDS[1:]
        run = lambda rows, operations: self.run_query(rows, operations, counted)  # noqa: E731
        def ratio(numerator, denominator, unit="count_per_row"):
            # APP-021: the declared unit is `<numerator unit>_per_<denominator unit>`; a count's side is free.
            return {"type": "ratio", "numerator": numerator, "denominator": denominator, "output_field": "share",
                    "output_unit": unit, "zero_denominator": "error", "rounding": "exact_rational"}
        name = {"input_id": "app_data", "field_id": "name"}
        measures = {"type": "aggregate", "group_by": [], "measures": [
            {"id": "total", "operation": "sum", "field": REF}, {"id": "rows", "operation": "count", "field": REF},
            {"id": "named", "operation": "count", "field": name}]}
        by_rows, by_constant = ratio("total", {"type": "measure", "id": "rows"}), ratio("total", {"type": "constant", "value": "100", "unit": "count"}, "count_per_count")
        rows = [{"amount": "9007199254740993", "name": "a", "active": True}, {"amount": "9007199254740993", "name": None, "active": True},
                {"amount": "-25", "name": "c", "active": False}]
        result = run(rows, [measures, by_rows])
        self.assertEqual((result["columns"], result["rows"]),
                         (["total", "rows", "named", "share"], [["18014398509481961", "3", "2", "18014398509481961/3"]]))
        self.assertEqual(run(rows, [measures, by_constant])["rows"][0][3], "18014398509481961/100")
        # Over this file's decimal `amount` (scale 2) the sum is a scaled coefficient: no operand.
        for operation in (by_rows, by_constant, ratio("rows", {"type": "measure", "id": "total"}, "row_per_count")):
            with self.assertRaises(engine.Refused) as refusal:
                self.run_query(rows, [measures, operation])
            self.assertEqual(str(refusal.exception), "ratio_refused")
        # `name` holds an unknown value: a ratio that reads its count is refused, never computed over the rest.
        # (Review of PR #212: `count` is the unit of `amount`, so the count of names takes its own word.)
        for operation in (ratio("named", {"type": "measure", "id": "rows"}, "name_per_row"), ratio("total", {"type": "measure", "id": "named"})):
            with self.assertRaises(engine.Refused) as refusal:
                run(rows, [measures, operation])
            self.assertEqual(str(refusal.exception), "unknown_value_in_aggregate")
        # No record: the count is zero (refused); over a constant the missing sum stays unknown.
        with self.assertRaises(engine.Refused) as refusal:
            run([], [measures, by_rows])
        self.assertEqual(str(refusal.exception), "ratio_zero_denominator")
        self.assertEqual(run([], [measures, by_constant])["rows"], [[None, "0", "0", None]])
        # A page is judged by its own rows: the group whose sum is zero refuses the page that
        # holds it, and not the page before it (the extra row only detects truncation).
        groups = [{"amount": "0", "name": "a", "active": True}, {"amount": "5", "name": "b", "active": True}]
        per_group = {"type": "aggregate", "group_by": [name], "measures": [
            {"id": "total", "operation": "sum", "field": REF}, {"id": "rows", "operation": "count", "field": REF}]}

        def page(direction):
            return [per_group, ratio("rows", {"type": "measure", "id": "total"}, "row_per_count"),
                    {"type": "sort", "fields": [{"field": name, "direction": direction}], "stable_tiebreak": name}, {"type": "limit", "rows": 1}]
        first = run(groups, page("desc"))
        self.assertEqual((first["rows"], first["truncated_page"]), ([["b", "5", "1", "1/5"]], True))
        with self.assertRaises(engine.Refused) as refusal:
            run(groups, page("asc"))
        self.assertEqual(str(refusal.exception), "ratio_zero_denominator")

    def test_a_record_cell_that_is_not_the_parents_scalar_is_refused_never_cast(self):
        """APP-021 (review of PR #212): `read_json` casts whatever the snapshot holds. It reads the
        JSON number 1.5 as 2, `true` as 1 and `"0x10"` as 16, drops an offset and reads a short hour.
        The parent writes each cell as its contract scalar; the engine checks every declared cell
        of the snapshot before the query runs, whether or not the query reads the column."""
        fields = [{"id": "amount", "value_type": {"type": "integer", "unit": "count"}, "nullable": True},
                  {"id": "price", "value_type": {"type": "money", "currency": "USD", "minor_unit_exponent": 2}, "nullable": True},
                  {"id": "share", "value_type": {"type": "decimal", "scale": 2, "unit": "percent"}, "nullable": True},
                  {"id": "seen", "value_type": {"type": "timestamp"}, "nullable": True},
                  {"id": "due", "value_type": {"type": "date"}, "nullable": True},
                  {"id": "active", "value_type": {"type": "boolean"}, "nullable": True},
                  {"id": "name", "value_type": {"type": "text"}, "nullable": True}]
        good = {"amount": "15", "price": "-1250", "share": "0", "seen": "2026-10-22T10:00:00Z", "due": "2026-10-22",
                "active": True, "name": "a"}
        ref = lambda name: {"input_id": "app_data", "field_id": name}  # noqa: E731
        project = [{"type": "project", "fields": [ref(name) for name in good]}]
        named = [{"type": "aggregate", "group_by": [], "measures": [{"id": "n", "operation": "count", "field": ref("name")}]}]
        # The parent's own cells, an unknown value in every column and the widest integer run.
        widest = {**good, "amount": "9" * 38, "price": "-" + "9" * 38}
        edges = {**good, "seen": "2028-02-29T23:59:59Z", "due": "0001-01-01", "active": False, "name": ""}
        self.assertEqual(self.run_query([good, dict.fromkeys(good), widest, edges], project, fields)["rows"],
                         [["15", "-1250", "0", "2026-10-22T10:00:00Z", "2026-10-22", True, "a"], [None] * 7,
                          ["9" * 38, "-" + "9" * 38, "0", "2026-10-22T10:00:00Z", "2026-10-22", True, "a"],
                          ["15", "-1250", "0", "2028-02-29T23:59:59Z", "0001-01-01", False, ""]])
        number, instant, other = "inexact_number_refused", "timestamp_refused", "source_type_refused"
        cells = [("amount", cell, number) for cell in (
                     1.5, 2.5, 1e3, 15, 0, True, "1.5", "1e3", "0x10", " 7", "7 ", "+7", "007", "-0", "1_000", "", "١٥", "9" * 39,
                     12345678901234567890123, ["15"], {"value": "15"})]
        cells += [("price", 1250, number), ("price", "12.50", number), ("share", 0.5, number), ("share", "0.50", number)]
        cells += [("seen", cell, instant) for cell in (
                     "2026-10-22T10:00:00+02:00", "2026-10-22T10:00:00+00:00", "2026-10-22T10:00:00", "2026-10-22 10:00:00Z",
                     "2026-10-22T10:00:00.5Z", "2026-10-22T1:00:00Z", "2026-10-22T10:00Z", "2026-10-22", "2026-10-22t10:00:00z",
                     "2026-02-31T10:00:00Z", "2026-10-22T10:00:60Z", "2026-10-22T24:00:00Z", "2026-10-22T10:60:00Z",
                     "0000-01-01T00:00:00Z", "２０２６-10-22T10:00:00Z", 1792663200, True)]
        cells += [("due", cell, other) for cell in ("2026-10-22T10:00:00Z", "2026-1-2", "20261022", "2026-W43-4", "2026-02-31",
                                                    "2026-13-01", "0000-01-01", 20261022)]
        cells += [("active", cell, other) for cell in ("true", 1, 0, "")]
        cells += [("name", cell, other) for cell in (15, True, ["a"])]
        for field, cell, reason in cells:
            for operations in (project, named):
                with self.assertRaises(engine.Refused, msg=(field, cell)) as refusal:
                    self.run_query([good, {**good, field: cell}, good], operations, fields)
                self.assertEqual(str(refusal.exception), reason, (field, cell))

    def test_page_limit_does_not_change_whole_input_aggregation(self):
        result = self.run_query([{"amount": str(i), "name": "row", "active": True} for i in range(600)],
                                [{"type": "project", "fields": [REF]}, {"type": "limit", "rows": 20}])
        self.assertEqual(len(result["rows"]), 20)
        self.assertTrue(result["truncated_page"])

    def test_digest_closed_protocol_and_private_snapshot_path_are_checked(self):
        request = self.request([], [{"type": "project", "fields": [REF]}])
        bad = copy.deepcopy(request)
        bad["source"]["path"] = "/etc/passwd"
        with self.assertRaises(engine.Refused):
            engine.parse_request(json.dumps(bad).encode())
        path = Path(request["scratch"]) / "records.ndjson"
        path.write_text('{"amount":"42"}\n')
        with self.assertRaisesRegex(engine.Refused, "source_digest_mismatch"):
            engine.execute(request, time.monotonic())
        path.unlink()
        path.symlink_to(self.root / "missing")
        with self.assertRaisesRegex(engine.Refused, "scratch_refused"):
            engine.execute(request, time.monotonic())

    def test_a_multi_select_is_one_text_column_of_a_records_input_only(self):
        """ADR-020 section 9 (APP-208): the parent joins the selection by ", "; this engine
        sees a VARCHAR column. No source column has the type, and no literal of it is qualified."""
        global FIELDS
        kept = FIELDS
        FIELDS = [{"id": "title", "value_type": {"type": "text"}, "nullable": False},
                  {"id": "tags", "value_type": {"type": "multi_enum", "values": ["red", "green", "blue"]}, "nullable": True}]
        try:
            tags = {"input_id": "app_data", "field_id": "tags"}
            rows = [{"title": "one", "tags": "red, blue"}, {"title": "two", "tags": None}, {"title": "three", "tags": "green"}]
            result = self.run_query(rows, [{"type": "project", "fields": [{"input_id": "app_data", "field_id": "title"}, tags]}])
            self.assertEqual(result["rows"], [["one", "red, blue"], ["two", None], ["three", "green"]])
            counted = self.run_query(rows, [{"type": "aggregate", "group_by": [tags], "measures": [
                {"id": "n", "operation": "count", "field": {"input_id": "app_data", "field_id": "title"}}]}])
            self.assertEqual(counted["rows"], [["green", "1"], ["red, blue", "1"], [None, "1"]])
            with self.assertRaisesRegex(engine.Refused, "literal type is not in the qualified query subset"):
                self.run_query(rows, [{"type": "filter", "field": tags, "comparison": "eq",
                                       "value": {"type": "multi_enum", "values": ["red"]}}])
            # A source input never carries the type.
            with self.assertRaisesRegex(engine.Refused, "fields_refused"):
                engine.compile_query({"operator_version": 1, "null_policy": "unknown", "inputs": ["app_data"],
                                      "operations": [{"type": "project", "fields": [tags]}]},
                                     "unused.parquet", input_id="app_data", fields=FIELDS, records=False)
        finally:
            FIELDS = kept


if __name__ == "__main__":
    unittest.main()
