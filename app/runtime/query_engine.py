"""APP-012 confined typed-query engine child (ADR-007 D7.10). Arbitrary SQL is never accepted.

Source identity: copied from `spikes/APP-005/query.py` at `25f92d6` (sha256
d7d724b9e34c3bdb73316eb9f3017c082dfedc3a7b79503cea584d67e06cf187; the
qualified APP-005 executor). `POLICY`, `connect`, `encode_rows`, `run_sql` and
`compile_query` are that file's code; the deviations, each recorded in
evidence/APP-012/README.md, are:

1. `FIELDS` is the contract `events_v1` shape (`time`, `destination`, `bytes`),
   the three fields the operator's normalized Parquet holds (APP-077 open
   question 3); APP-005's `event_id` is not a contract field.
2. `time_bucket` may name a new output field (the seeded Northstar `timeline`
   view buckets `time` as `minute`): the bucket replaces the time column in
   place under that name, and the time field is no longer addressable.
3. APP-005's `validate_query` (whole-query schema validation in the child) is
   not copied. The stored definition is re-admitted by the Rust process
   (APP-010) before it builds this request, and the run parameters the Rust
   process adds to the stored view query (the window, the destination filter)
   are judged there against the contract's rules (a window bound is a contract
   `TIMESTAMP` naming a real day). The effective query is therefore not
   schema-validated here; `compile_query` still refuses every operator,
   literal and shape outside the qualified subset, re-checks both window
   bounds with `strptime` (defense in depth, APP-012 review M2) and requires
   every measure id it interpolates as an SQL alias to be a local identifier
   (review m5).
4. The source is not chosen from a fixture manifest: the request names one
   revision of the request's organization, whose file the credentialed Rust
   step already placed in the read-only cache; this child re-checks that it is
   a regular file directly inside `<cache>/o/<organization>/` and that its
   SHA-256 equals the revision's `normalized_digest`.
5. The empty read-only database is created inside the private scratch
   directory the Rust parent made for this request (no prepared file), and the
   receipt is built and digested by the Rust process (`query::receipt`);
   admission (2 per organization, 4 per task, 20 queued) is the Rust
   parent's, so `Admission` is not copied.
6. (ADR-011 pitch library, APP-094.) The compiled field set is no longer the
   fixed `events_v1` shape: the request's `source` names the view's one input
   (`input_id`) and carries that input contract's `fields` verbatim, taken by
   the Rust parent from the re-admitted definition (never from the client), and
   `compile_query` types every column, literal and measure from them under the
   normalization table of `library_sources.py` (text/enum VARCHAR, boolean,
   integer/money/decimal BIGINT, date, timestamp). A query window applies to
   the field named `time` and requires it to be a timestamp; the Rust parent
   refuses a window or destination parameter for an input without that
   field. Everything else (POLICY, the one-file allowlist, the read-only
   private database, the closed request, the single result line, the 500-row
   page, the deadline and the fixed refusal codes) is unchanged.
7. (APP-020; ADR-009 D9.7.) `ratio` runs after the one aggregation stage. It
   never uses DuckDB `/`: the SQL returns the exact integer measures, and
   `apply_ratios` writes each ratio cell as the unreduced exact text
   `<numerator>/<denominator>` (a positive denominator, at most 38 digits
   each), which the Rust parent reduces to the contract's `exact_rational`
   lowest terms. An operand is a `count` measure of that stage, a `sum` over
   an `integer` field (never `money` or `decimal`: a ratio column carries no
   currency exponent or scale, APP-021), a positive integer constant, or the
   minutes of the query's half-open window (a whole number of minutes). `zero_denominator` is `error`: a zero
   denominator refuses the whole result (`ratio_zero_denominator`). A measure
   a ratio reads also counts its field's unknown (NULL) values in a hidden
   column (`_unknown_<n>`, not a local identifier, so it cannot collide and
   is never released); any unknown refuses with the contract's
   `unknown_value_in_aggregate`, never a ratio over the rest. A measure with
   no value (no row) leaves the ratio unknown (null), never zero. Ratios are
   computed over the released page only: the extra row that detects
   truncation never decides a refusal.
   `lookup` stays refused (`operator_not_qualified`): it needs a second
   source, which the request does not carry.
8. (APP-021; design N6, S02; contracts README "Identity, grammar and
   evidence".) Nothing is coerced into a successful value:
   - Units. A ratio's `output_unit` is `<numerator unit>_per_<denominator
     unit>`: the unit of the summed integer field, `minute` for the window,
     the declared unit of a constant; a `count` has no declared unit, so its
     side is the definition's own word. That word is never the unit of an
     integer or decimal field of the input, never the currency of a money
     field, and never holds the word `per` (a count of events is not
     `byte_per_minute`; review of PR #212). Anything else is `unit_refused`
     (bytes are never relabelled bits or kilobytes). A filter literal in
     another unit or at another decimal scale is `unit_refused`.
   - Currency. A money field that is not USD at exponent 2, and a money
     literal in another currency than its column, is `currency_refused`.
   - Instants. A window bound and a timestamp literal are the contract's
     fixed-width `YYYY-MM-DDTHH:MM:SSZ` in ASCII digits (`INSTANT`);
     `strptime` alone also reads a short field, a lowercase `t`/`z` and a
     non-ASCII digit. A date literal is the fixed-width `YYYY-MM-DD` in
     ASCII digits (`DATE`); `date.fromisoformat` alone also reads the basic
     format and an ISO week date.
   - Stored types. Before the query runs, every declared column of the
     Parquet file must be stored as its normalized type (`PHYSICAL`): a
     timestamp as naive-UTC TIMESTAMP (`timestamp_refused`), a number as an
     exact signed integer of at most 64 bits (`inexact_number_refused`),
     anything else `source_type_refused`.
   - Record cells (review of PR #212). A records input has no stored types:
     `read_json` casts whatever the snapshot holds (it reads the JSON number
     1.5 as 2, `true` as 1 and `"0x10"` as 16, drops an offset and reads a
     short hour). Before the query runs, the raw JSON of every declared cell
     of the snapshot must therefore be the scalar the parent writes
     (`RECORD_CELL`, `storage/record_query.rs`): a number as the contract's
     canonical integer text of at most 38 digits (`inexact_number_refused`),
     an instant as the fixed-width text of a real calendar second
     (`timestamp_refused`), a date as `YYYY-MM-DD`, a boolean as a JSON
     boolean and a text as a JSON string (`source_type_refused`). An unknown
     value is JSON null.
   - Numbers. A JSON number in the request is a safe integer or the request
     is `number_refused`; `limit.rows` and `time_bucket.seconds` are JSON
     integers. A released integer has at most 38 digits
     (`integer_out_of_range`); a float or a fixed-point value is never
     released (`inexact_number_refused`), nor a timestamp with a zone or a
     fraction of a second (`timestamp_refused`).
   - Unknown values. Every `sum` counts its field's unknown values in a
     hidden column and refuses with `unknown_value_in_aggregate` (ADR-009
     D9.7, m9), with or without a ratio. `min` and `max` of a field are over
     its known values. So is a plain `count` of a field. ADR-009 D9.7's
     locked sentence also refuses a count; its amendment of 2026-12-03
     (docs/architecture/ADR-009-AMENDMENTS.md, "a plain count of a field
     counts its known values") controls, and this engine follows the
     amendment, not the locked sentence. A `count` or a `sum` a ratio reads
     still refuses.

Protocol: one JSON request on stdin, exactly one JSON line on stdout. The
child runs with an empty environment, its three pipes and nothing else
(`supervise::run_confined`).
"""
from __future__ import annotations

import datetime
import decimal
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import sys
import threading
import time

# The seeded Northstar `events_v1` shape, kept as the reference example of a field list (deviation 6).
FIELDS = [{"id": "time", "value_type": {"type": "timestamp"}, "nullable": False},
          {"id": "destination", "value_type": {"type": "text"}, "nullable": False},
          {"id": "bytes", "value_type": {"type": "integer", "unit": "byte"}, "nullable": False}]
# Contract value types a source column may have (library_sources.py's table); `reference` never is.
COLUMN_TYPES = ("text", "enum", "boolean", "integer", "money", "decimal", "date", "timestamp")
# ADR-020 section 9 (APP-208): a records input's multi-select reaches this engine as one text
# column (the parent joins the selection by ", "); no source column has it, and no literal
# of it is qualified (admission refuses a filter on the field; `literal_parameter` refuses too).
RECORD_COLUMN_TYPES = COLUMN_TYPES + ("multi_enum",)
# Measures that need a numeric field; count/min/max take any column type.
NUMERIC = ("integer", "money", "decimal")
LOCAL_ID = re.compile(r"[a-z][a-z0-9_]{0,63}")
# The contract's integer-literal grammar: ASCII digits with an optional minus (APP-093 review m4).
# At most 64 digits reach `int()` (APP-021): a longer text is refused, never an engine error.
INTEGER_LITERAL = re.compile(r"-?[0-9]{1,64}")
# The contract's instant (deviation 8): fixed-width UTC whole seconds in ASCII digits.
INSTANT = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z")
# The contract's date (deviation 8): fixed-width in ASCII digits, then the calendar.
DATE = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}")
# forma-json-v1's safe integer, the only JSON number a request may carry (deviation 8).
MAX_SAFE_INTEGER = 2**53 - 1
# The normalized stored type of each contract type (`library_sources.py`, `box_normalize.py`;
# deviation 8). A narrower signed integer is as exact as BIGINT. Nothing else is read as a
# number, and only a naive-UTC TIMESTAMP is read as an instant.
EXACT_INTEGERS = ("TINYINT", "SMALLINT", "INTEGER", "BIGINT")
PHYSICAL = {"text": ("VARCHAR",), "enum": ("VARCHAR",), "boolean": ("BOOLEAN",), "integer": EXACT_INTEGERS, "money": EXACT_INTEGERS,
            "decimal": EXACT_INTEGERS, "date": ("DATE",), "timestamp": ("TIMESTAMP",)}
STORED_REFUSAL = {"timestamp": "timestamp_refused", "integer": "inexact_number_refused", "money": "inexact_number_refused",
                  "decimal": "inexact_number_refused"}
# The raw JSON of a records snapshot cell, as the Rust parent writes it (deviation 8, "Record
# cells"): fixed RE2 patterns of this engine, matched whole. The integer is the contract's
# canonical text (`contracts/schema.json`: no leading zero, no `-0`, at most 38 digits).
RECORD_INTEGER = '"(0|-?[1-9][0-9]{0,37})"'
RECORD_TEXT = '(?s)".*"'
RECORD_CELL = {"text": RECORD_TEXT, "enum": RECORD_TEXT, "multi_enum": RECORD_TEXT, "boolean": "true|false",
               "integer": RECORD_INTEGER, "money": RECORD_INTEGER, "decimal": RECORD_INTEGER,
               "date": '"[0-9]{4}-[0-9]{2}-[0-9]{2}"', "timestamp": '"[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z"'}
# The calendar check of a cell that matched: its text inside the quotes (first character, length)
# must be what DuckDB writes back for the value it read, so `24:00:00` (read as the next day) and
# 31 February are no cells; year 0000 is no contract year.
RECORD_CALENDAR = {"date": (2, 10, "DATE", "%Y-%m-%d"), "timestamp": (2, 20, "TIMESTAMP", "%Y-%m-%dT%H:%M:%SZ")}
MAX_FIELDS = 32
POLICY = {"threads": 2, "memory_limit": "1GiB", "max_temp_directory_size": "2GiB", "enable_external_access": False,
          "autoinstall_known_extensions": False, "autoload_known_extensions": False, "allow_unsigned_extensions": False,
          "allow_community_extensions": False, "allow_persistent_secrets": False,
          "allowed_directories": [], "allowed_configs": []}
# APP-005's interactive deadline; the parent kills at its 5 s backstop.
DEADLINE_SECONDS = 1.8
MAX_REQUEST_BYTES = 65536
UUID = re.compile(r"[0-9a-f]{8}-[0-9a-f]{4}-[47][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}")
DIGEST = re.compile(r"sha256:[0-9a-f]{64}")
REQUEST_KEYS = {"organization_id", "source", "query", "deadline_ms", "cache_root", "scratch"}
SOURCE_KEYS = {"source_id", "revision_id", "normalized_digest", "s3_key", "input_id", "fields"}
RECORD_SOURCE_KEYS = {"kind", "input_id", "fields", "digest"}
MAX_RECORD_BYTES = 64 * 1024 * 1024
# The contract's ratio members, constant denominator and `exact_rational` digit bound (ADR-009 D9.6, D9.7).
RATIO_KEYS = {"type", "numerator", "denominator", "output_field", "output_unit", "zero_denominator", "rounding"}
POSITIVE_CONSTANT = re.compile(r"[1-9][0-9]{0,17}")
MAX_RATIONAL_DIGITS = 38


class Refused(ValueError):
    pass


class Deadline(TimeoutError):
    pass


def require(condition, reason):
    if not condition:
        raise Refused(reason)


def parse_fields(fields, allowed=COLUMN_TYPES):
    """The input contract's field list, re-checked here (defense in depth): id -> value_type."""
    require(isinstance(fields, list) and 0 < len(fields) <= MAX_FIELDS, "fields_refused")
    typed = {}
    for item in fields:
        require(isinstance(item, dict) and set(item) == {"id", "value_type", "nullable"}, "fields_refused")
        name, value_type = item["id"], item["value_type"]
        require(isinstance(name, str) and LOCAL_ID.fullmatch(name) is not None and name not in typed, "fields_refused")
        require(isinstance(value_type, dict) and value_type.get("type") in allowed and isinstance(item["nullable"], bool), "fields_refused")
        typed[name] = value_type
    return typed


def instant(text):
    """A contract timestamp as a naive UTC datetime, or ValueError (deviation 8): the fixed-width
    grammar first, then the calendar (`2026-02-31` and second 60 are no instants)."""
    if not isinstance(text, str) or INSTANT.fullmatch(text) is None:
        raise ValueError("not a contract instant")
    return datetime.datetime.strptime(text, "%Y-%m-%dT%H:%M:%SZ")


def safe_integer(text):
    """A JSON integer of the request (deviation 8): a safe integer, or the fixed refusal."""
    require(len(text) <= 17, "number_refused")
    number = int(text)
    require(-MAX_SAFE_INTEGER <= number <= MAX_SAFE_INTEGER, "number_refused")
    return number


def unsafe_number(text):
    """A JSON float, exponent, NaN or infinity in the request: refused, never read (deviation 8)."""
    raise Refused("number_refused")


def declared_units(types):
    """The words a field of this input already gives a meaning (deviation 8): the unit of each
    integer and decimal field, and each money field's currency in lower case."""
    words = set()
    for value_type in types.values():
        word = value_type.get("unit") if value_type["type"] in ("integer", "decimal") else value_type.get("currency")
        if value_type["type"] in NUMERIC and isinstance(word, str):
            words.add(word.lower())
    return words


def counted_side(word, declared):
    """A count's side of a ratio unit: the definition's own word. It is never empty, never a word
    a field of the input declares (a count of events is not bytes), and never a rate itself."""
    return bool(word) and word not in declared and "per" not in word.split("_")


def ratio_unit(output_unit, numerator, denominator, declared=frozenset()):
    """Whether a ratio's declared unit is `<numerator>_per_<denominator>` (deviation 8). `None` is a
    count: it has no declared unit, so its side is the definition's own word (`counted_side`)."""
    if numerator is not None and denominator is not None:
        return output_unit == f"{numerator}_per_{denominator}"
    if numerator is not None:
        return output_unit.startswith(numerator + "_per_") and counted_side(output_unit[len(numerator) + 5:], declared)
    if denominator is not None:
        return output_unit.endswith("_per_" + denominator) and counted_side(output_unit[:-len(denominator) - 5], declared)
    head, separator, tail = output_unit.partition("_per_")
    return bool(separator) and counted_side(head, declared) and counted_side(tail, declared)


def integer_literal(text):
    """An integer literal string as an int, or the fixed refusal: ASCII digits only, so a
    non-digit (ValueError from int()) or a Unicode digit ("١٢٣") never reaches int()."""
    require(isinstance(text, str) and INTEGER_LITERAL.fullmatch(text) is not None, "literal_not_qualified")
    return int(text)


def literal_parameter(value, value_type):
    """A filter literal as a bound parameter plus its SQL cast, or a refusal; the type must be the column's."""
    require(isinstance(value, dict) and value.get("type") == value_type["type"], "literal type is not in the qualified query subset")
    kind = value["type"]
    if kind in ("text", "enum"):
        require(isinstance(value.get("value"), str), "literal_not_qualified")
        return value["value"], ""
    if kind == "boolean":
        require(isinstance(value.get("value"), bool), "literal_not_qualified")
        return value["value"], ""
    if kind == "timestamp":
        try:
            instant(value.get("value"))
        except ValueError:
            raise Refused("literal_not_qualified") from None
        return value["value"], "::TIMESTAMP"
    if kind == "date":
        # Deviation 8: the fixed-width grammar first; `fromisoformat` alone also reads `20261022`
        # and an ISO week date, which would reach `?::DATE` and end as an engine failure.
        require(isinstance(value.get("value"), str) and DATE.fullmatch(value["value"]) is not None, "literal_not_qualified")
        try:
            datetime.date.fromisoformat(value["value"])
        except ValueError:
            raise Refused("literal_not_qualified") from None
        return value["value"], "::DATE"
    # Deviation 8: a literal in another unit, scale or currency than its column is refused with
    # its own code; it is never compared as a bare number.
    if kind == "integer":
        require(isinstance(value.get("value"), str), "literal_not_qualified")
        require(value.get("unit") == value_type.get("unit"), "unit_refused")
        parameter = integer_literal(value["value"])
    elif kind == "money":
        require(isinstance(value.get("minor_units"), str), "literal_not_qualified")
        require(value.get("currency") == value_type.get("currency"), "currency_refused")
        require(value.get("currency") == "USD" and value.get("minor_unit_exponent") == value_type.get("minor_unit_exponent") == 2,
                "literal_not_qualified")
        parameter = integer_literal(value["minor_units"])
    elif kind == "decimal":
        require(isinstance(value.get("coefficient"), str), "literal_not_qualified")
        require(value.get("unit") == value_type.get("unit") and type(value.get("scale")) is int
                and value.get("scale") == value_type.get("scale"), "unit_refused")
        parameter = integer_literal(value["coefficient"])
    else:
        raise Refused("literal type is not in the qualified query subset")
    if not -(2**63) <= parameter < 2**63:
        raise Refused("this qualification stores signed 64-bit integer columns")
    return parameter, ""


def window_minutes(query):
    """The admitted half-open window's whole minutes, or the fixed refusal."""
    window = query.get("window")
    require(isinstance(window, dict), "ratio_refused")
    try:
        start, end = (instant(window[bound]) for bound in ("start", "end"))
    except (KeyError, ValueError):
        raise Refused("window_refused") from None
    seconds = int((end - start).total_seconds())
    require(seconds > 0 and seconds % 60 == 0, "ratio_refused")
    return seconds // 60


def ratio_operands(query):
    """The measure ids any ratio of this query reads (their fields' unknown values are counted)."""
    operands = set()
    for op in query["operations"]:
        if isinstance(op, dict) and op.get("type") == "ratio":
            denominator = op.get("denominator")
            for operand in (op.get("numerator"), denominator.get("id") if isinstance(denominator, dict) else None):
                if isinstance(operand, str):
                    operands.add(operand)
    return operands


def compile_query(query, source_path, input_id="events", fields=FIELDS, records=False):
    """The SQL and its bound parameters (the copied APP-005 interface); see `compile_plan`."""
    return compile_plan(query, source_path, input_id, fields, records)[:2]


def compile_plan(query, source_path, input_id="events", fields=FIELDS, records=False):
    """`(sql, params, derived)`: `derived` is what `apply_ratios` computes over the SQL's rows (deviation 7)."""
    require(isinstance(query, dict) and set(query) <= {"operator_version", "inputs", "operations", "null_policy", "window"}
            and query.get("operator_version") == 1 and query.get("null_policy") == "unknown"
            and isinstance(query.get("operations"), list) and 0 < len(query["operations"]) <= 16, "query_shape_refused")
    require(isinstance(input_id, str) and LOCAL_ID.fullmatch(input_id) is not None, "request_refused")
    types = parse_fields(fields, RECORD_COLUMN_TYPES if records else COLUMN_TYPES)
    if query["inputs"] != [input_id]:
        raise Refused("only the request's one source input is qualified")
    params = [str(source_path)]
    if records:
        # Only already-admitted field identifiers and fixed engine type names
        # enter this SQL. Values remain data in the private snapshot file.
        physical = {"text": "VARCHAR", "enum": "VARCHAR", "multi_enum": "VARCHAR", "boolean": "BOOLEAN", "integer": "HUGEINT",
                    "money": "HUGEINT", "decimal": "HUGEINT", "date": "DATE", "timestamp": "TIMESTAMP"}
        columns = ",".join("'%s':'%s'" % (name, physical[value_type["type"]]) for name, value_type in types.items())
        sql = "SELECT * FROM read_json(?, format='newline_delimited', columns={%s}, maximum_object_size=1048576)" % columns
    else:
        sql = "SELECT * FROM read_parquet(?)"
    # Deviation 8: this edition admits USD at exponent 2 only. Any other money field is refused
    # before a row is read, whatever the query does with it.
    for value_type in types.values():
        if value_type["type"] == "money":
            require(value_type.get("currency") == "USD" and type(value_type.get("minor_unit_exponent")) is int
                    and value_type["minor_unit_exponent"] == 2, "currency_refused")
    available = set(types)
    aggregated = False
    # Deviation 7: the exact integer measures of the one aggregation stage (each with its
    # operation and its field's unit, deviation 8), the hidden unknown counters of the sums
    # and of the measures a ratio reads, and the ratios.
    operands = ratio_operands(query)
    exact, hidden, ratios = {}, [], []
    if "window" in query:
        require(isinstance(query["window"], dict) and query["window"].get("bounds") == "half_open", "window_refused")
        for bound in ("start", "end"):
            # Review M2: an impossible date (2026-02-31) or year 0000 never reaches DuckDB.
            # Deviation 8: nor does an instant outside the contract's fixed-width grammar.
            try:
                instant(query["window"].get(bound))
            except ValueError:
                raise Refused("window_refused") from None
        require(query["window"]["start"] < query["window"]["end"], "window_refused")
        # Deviation 6: the window is the half-open range of the `time` timestamp field.
        require(types.get("time", {}).get("type") == "timestamp", "window_refused")
        sql += ' WHERE "time" >= ?::TIMESTAMP AND "time" < ?::TIMESTAMP'
        params += [query["window"]["start"], query["window"]["end"]]

    def column(ref):
        if not isinstance(ref, dict) or ref.get("input_id") != input_id or ref.get("field_id") not in available:
            raise Refused("field is unavailable at this pipeline stage")
        return '"' + ref["field_id"] + '"'

    for index, op in enumerate(query["operations"]):
        source = f"({sql}) AS q{index}"
        # APP-020: an operation is a typed object; SQL text or any other value is refused, not an engine error.
        require(isinstance(op, dict) and isinstance(op.get("type"), str), "query_shape_refused")
        kind = op["type"]
        if kind == "filter":
            if aggregated:
                raise Refused("post-aggregate filters are not qualified")
            name = column(op["field"])
            comparison = {"eq": "=", "ne": "<>", "lt": "<", "lte": "<=", "gt": ">", "gte": ">="}[op["comparison"]]
            parameter, cast = literal_parameter(op["value"], types[op["field"]["field_id"]])
            sql = f"SELECT * FROM {source} WHERE {name} {comparison} ?{cast}"
            params.append(parameter)
        elif kind == "project":
            if aggregated:
                raise Refused("post-aggregate projection is not qualified")
            names = [column(f) for f in op["fields"]]
            sql = f"SELECT {', '.join(names)} FROM {source}"
            available = {f["field_id"] for f in op["fields"]}
        elif kind == "aggregate":
            if aggregated:
                raise Refused("multiple aggregation stages are not qualified")
            groups = [column(f) for f in op["group_by"]]
            measures = []
            for item in op["measures"]:
                value = column(item["field"])
                operator = {"count": "count", "sum": "sum", "min": "min", "max": "max"}[item["operation"]]
                if operator == "sum" and types[item["field"]["field_id"]]["type"] not in NUMERIC:
                    raise Refused("query_shape_refused")
                # The measure id becomes an SQL alias: a local identifier only (review m5);
                # literals are parameter-bound.
                require(isinstance(item["id"], str) and LOCAL_ID.fullmatch(item["id"]) is not None, "query_shape_refused")
                measures.append(f'{operator}({value}) AS "{item["id"]}"')
                # A ratio operand (APP-020 review): a `count`, or a `sum` over an `integer` field. A `sum`
                # over `money` or `decimal` is minor units or a scaled coefficient, and a ratio column
                # carries no exponent or scale, so it stays `ratio_refused` until APP-021 defines units.
                if operator == "count" or (operator == "sum" and types[item["field"]["field_id"]]["type"] == "integer"):
                    exact[item["id"]] = (operator, types[item["field"]["field_id"]].get("unit"))
                # Deviation 8: every `sum` refuses an unknown value, with or without a ratio.
                if operator == "sum" or item["id"] in operands:
                    # Never a local identifier (it starts with `_`), so no field or measure collides.
                    hidden.append(f"_unknown_{len(hidden)}")
                    measures.append(f'count(*) FILTER (WHERE {value} IS NULL) AS "{hidden[-1]}"')
            sql = f"SELECT {', '.join(groups + measures)} FROM {source}"
            if groups:
                sql += " GROUP BY " + ", ".join(groups) + " ORDER BY " + ", ".join(groups)
            available = {f["field_id"] for f in op["group_by"]} | {m["id"] for m in op["measures"]}
            aggregated = True
        elif kind == "time_bucket":
            if aggregated:
                raise Refused("time bucket after aggregate is not qualified")
            name = column(op["field"])
            require(types[op["field"]["field_id"]]["type"] == "timestamp", "time_bucket_refused")
            require(op.get("timezone") == "UTC" and type(op.get("seconds")) is int and op["seconds"] in (60, 300, 3600, 86400), "time_bucket_refused")
            output = op["output_field"]
            require(isinstance(output, str) and LOCAL_ID.fullmatch(output) is not None, "time_bucket_refused")
            if output == op["field"]["field_id"]:
                sql = f"SELECT * REPLACE (time_bucket(INTERVAL '{op['seconds']} seconds', {name}) AS {name}) FROM {source}"
            else:
                # Deviation 2: the bucket replaces the time column in place under the new name.
                require(output not in available, "time_bucket_refused")
                sql = (f"SELECT * RENAME ({name} AS \"{output}\") FROM "
                       f"(SELECT * REPLACE (time_bucket(INTERVAL '{op['seconds']} seconds', {name}) AS {name}) FROM {source}) AS b{index}")
                available = (available - {op["field"]["field_id"]}) | {output}
        elif kind == "sort":
            names = [column(f["field"]) + " " + {"asc": "ASC", "desc": "DESC"}[f["direction"]] for f in op["fields"]]
            names.append(column(op["stable_tiebreak"]) + " ASC")
            sql = f"SELECT * FROM {source} ORDER BY " + ", ".join(names)
        elif kind == "limit":
            if index != len(query["operations"]) - 1:
                raise Refused("pagination must be last; totals use full filtered input")
            # Deviation 8: a page size is a JSON integer inside the contract's bounds, never a coerced value.
            require(type(op.get("rows")) is int and 1 <= op["rows"] <= 500, "query_shape_refused")
            sql = f"SELECT * FROM {source} LIMIT {op['rows'] + 1}"
        elif kind == "ratio":
            # Deviation 7. Nothing of a ratio enters the SQL: `apply_ratios` computes it from the exact measures.
            require(aggregated and set(op) == RATIO_KEYS and op["zero_denominator"] == "error"
                    and op["rounding"] == "exact_rational", "ratio_refused")
            output, denominator = op["output_field"], op["denominator"]
            require(isinstance(output, str) and LOCAL_ID.fullmatch(output) is not None and output not in available
                    and all(output != ratio["output"] for ratio in ratios)
                    and isinstance(op["output_unit"], str) and LOCAL_ID.fullmatch(op["output_unit"]) is not None, "ratio_refused")
            # An operand is an exact integer measure of the aggregation stage: never a group
            # field, a `min`/`max` (which keeps a text or date type), a `sum` of money or
            # decimal (no unit or scale semantics yet, APP-021) or another ratio.
            require(isinstance(op["numerator"], str) and op["numerator"] in exact and isinstance(denominator, dict), "ratio_refused")
            def unit_of(measure):
                # Deviation 8: a sum has its integer field's declared unit; a count has none.
                operation, unit = exact[measure]
                if operation == "count":
                    return None
                require(isinstance(unit, str) and LOCAL_ID.fullmatch(unit) is not None, "unit_refused")
                return unit
            if denominator.get("type") == "measure":
                require(set(denominator) == {"type", "id"} and isinstance(denominator["id"], str) and denominator["id"] in exact, "ratio_refused")
                divisor, per = {"measure": denominator["id"]}, unit_of(denominator["id"])
            elif denominator.get("type") == "constant":
                require(set(denominator) == {"type", "value", "unit"} and isinstance(denominator["value"], str)
                        and POSITIVE_CONSTANT.fullmatch(denominator["value"]) is not None
                        and isinstance(denominator["unit"], str) and LOCAL_ID.fullmatch(denominator["unit"]) is not None, "ratio_refused")
                divisor, per = {"constant": int(denominator["value"])}, denominator["unit"]
            elif denominator.get("type") == "window_minutes":
                require(set(denominator) == {"type"}, "ratio_refused")
                divisor, per = {"constant": window_minutes(query)}, "minute"
            else:
                raise Refused("ratio_refused")
            # Deviation 8: the declared unit is derived from the operands, never a conversion.
            require(ratio_unit(op["output_unit"], unit_of(op["numerator"]), per, declared_units(types)), "unit_refused")
            ratios.append({"output": output, "numerator": op["numerator"], **divisor})
        else:
            raise Refused(f"operator {kind} is not qualified (no fallback)")
    # Bound transferred rows independently of full-input totals.
    return "SELECT * FROM (" + sql + ") AS bounded_result LIMIT 501", params, {"hidden": hidden, "ratios": ratios}


def apply_ratios(columns, rows, derived):
    """Deviation 7 over the encoded rows: refuse any unknown value under a ratio operand,
    drop the hidden counters, and append each ratio as exact `<numerator>/<denominator>` text."""
    if not derived["hidden"] and not derived["ratios"]:
        return columns, rows
    position = {name: index for index, name in enumerate(columns)}
    require(len(position) == len(columns) and all(name in position for name in derived["hidden"])
            and all(ratio["numerator"] in position and ratio.get("measure", ratio["numerator"]) in position
                    and ratio["output"] not in position for ratio in derived["ratios"]), "ratio_refused")
    kept = [index for index, name in enumerate(columns) if name not in derived["hidden"]]

    def exact(cell):
        # `encode_rows` writes an exact integer as its decimal text; a measure with no value is None.
        return None if cell is None else integer_literal(cell)

    result = []
    for row in rows:
        if any(exact(row[position[name]]) != 0 for name in derived["hidden"]):
            raise Refused("unknown_value_in_aggregate")
        cells = [row[index] for index in kept]
        for ratio in derived["ratios"]:
            numerator = exact(row[position[ratio["numerator"]]])
            denominator = ratio["constant"] if "constant" in ratio else exact(row[position[ratio["measure"]]])
            if denominator == 0:
                raise Refused("ratio_zero_denominator")
            if numerator is None or denominator is None:
                cells.append(None)  # Unknown stays unknown, never zero.
                continue
            if denominator < 0:
                numerator, denominator = -numerator, -denominator
            require(max(len(str(abs(numerator))), len(str(denominator))) <= MAX_RATIONAL_DIGITS, "ratio_out_of_range")
            cells.append(f"{numerator}/{denominator}")
        result.append(cells)
    return [columns[index] for index in kept] + [ratio["output"] for ratio in derived["ratios"]], result


def file_digest(path):
    h = hashlib.sha256()
    with Path(path).open("rb") as stream:
        while block := stream.read(1024 * 1024):
            h.update(block)
    return "sha256:" + h.hexdigest()


def cached_source(cache_root, organization, source):
    """Deviation 4: the one cached revision of this organization, digest re-checked."""
    root = Path(cache_root).resolve(strict=True) / "o" / organization
    require(root.is_dir() and not root.is_symlink(), "source_unavailable")
    path = root / f"{source['source_id']}.{source['revision_id']}.parquet"
    require(path.exists() and not path.is_symlink() and path.is_file() and path.resolve(strict=True).parent == root.resolve(strict=True),
            "source_unavailable")
    require(file_digest(path) == source["normalized_digest"], "source_digest_mismatch")
    return path


def connect(scratch, allowed, memory_limit=None):
    import duckdb
    runtime = {"enable_external_access", "allowed_paths", "allowed_directories", "allowed_configs"}
    config = {**{k: v for k, v in POLICY.items() if k not in runtime}, "temp_directory": str(scratch)}
    if memory_limit is not None:
        config["memory_limit"] = memory_limit  # Trusted tighter-limit resource test only.
    # Deviation 5: a private empty database for this one operation, opened read-only.
    database = Path(scratch) / "query.duckdb"
    duckdb.connect(str(database), config={"threads": 1, "enable_external_access": False}).close()
    connection = duckdb.connect(str(database), read_only=True, config=config)
    try:
        connection.execute("SET allowed_paths=?", [[str(p) for p in allowed]])
        connection.execute("SET allowed_directories=[]")
        connection.execute("SET allowed_configs=[]")
        connection.execute("SET enable_logging=false")
        connection.execute("SET enable_external_access=false")
        connection.execute("SET lock_configuration=true")
        return connection
    except Exception:
        connection.close()
        raise


def check_stored_types(connection, path, types):
    """Deviation 8: every declared column of the Parquet file is stored as its normalized type,
    or the query does not run. The file's footer is read; no row is."""
    described = connection.execute("SELECT * FROM read_parquet(?) LIMIT 0", [str(path)]).description
    stored = {item[0]: str(item[1]) for item in described}
    for name, value_type in types.items():
        require(name in stored, "source_type_refused")
        require(stored[name] in PHYSICAL[value_type["type"]], STORED_REFUSAL.get(value_type["type"], "source_type_refused"))


def check_record_cells(connection, path, types):
    """Deviation 8, "Record cells": every declared cell of the snapshot is the scalar the parent
    writes, or the query does not run. Each column is read as its raw JSON, so nothing is cast
    before it is judged; only field identifiers and this engine's fixed patterns enter the SQL."""
    counts = []
    for name, value_type in types.items():
        raw = f'CAST("{name}" AS VARCHAR)'
        known = f"regexp_full_match({raw}, '{RECORD_CELL[value_type['type']]}')"
        if value_type["type"] in RECORD_CALENDAR:
            first, length, sql_type, written = RECORD_CALENDAR[value_type["type"]]
            inner = f"substr({raw}, {first}, {length})"
            # `IS NOT DISTINCT FROM`: a text DuckDB cannot read gives NULL, which must count as a bad cell.
            known += (f" AND strftime(TRY_CAST({inner} AS {sql_type}), '{written}') IS NOT DISTINCT FROM {inner}"
                      f" AND substr({inner}, 1, 4) <> '0000'")
        counts.append(f'count(*) FILTER (WHERE "{name}" IS NOT NULL AND NOT ({known}))')
    columns = ",".join("'%s':'JSON'" % name for name in types)
    sql = "SELECT %s FROM read_json(?, format='newline_delimited', columns={%s}, maximum_object_size=1048576)" % (", ".join(counts), columns)
    for (name, value_type), count in zip(types.items(), connection.execute(sql, [str(path)]).fetchone()):
        require(count == 0, STORED_REFUSAL.get(value_type["type"], "source_type_refused"))


def encode_rows(rows):
    def encode(value):
        if isinstance(value, datetime.datetime):
            # Deviation 8: a zone or a fraction of a second is never dropped on the way out.
            require(value.tzinfo is None and value.microsecond == 0, "timestamp_refused")
            return value.strftime("%Y-%m-%dT%H:%M:%SZ")
        if isinstance(value, datetime.date):
            return value.isoformat()
        if type(value) is int:
            # The contract's exact integer: decimal text of at most 38 digits.
            require(-(10**MAX_RATIONAL_DIGITS) < value < 10**MAX_RATIONAL_DIGITS, "integer_out_of_range")
            return str(value)
        if value is None or isinstance(value, (str, bool)):
            return value
        if isinstance(value, (float, decimal.Decimal)):
            raise Refused("inexact_number_refused")
        raise Refused("unqualified result type")
    return [[encode(v) for v in row] for row in rows]


def run_sql(scratch, allowed, sql, params, deadline_seconds=DEADLINE_SECONDS, start=None, stored=None):
    import duckdb
    start = start or time.monotonic()
    remaining = deadline_seconds - (time.monotonic() - start)
    if remaining <= 0:
        raise Deadline("deadline exhausted before engine admission")
    connection = None
    timer = None
    fired = threading.Event()
    try:
        connection = connect(scratch, allowed)

        def interrupt():
            fired.set()
            connection.interrupt()
        remaining = deadline_seconds - (time.monotonic() - start)
        if remaining <= 0:
            raise Deadline("deadline exhausted during engine setup")
        timer = threading.Timer(remaining, interrupt)
        timer.start()
        try:
            if stored is not None:
                # Deviation 8: `(check, path, types)`, the stored types of a Parquet revision or
                # the cells of a records snapshot, inside the same deadline as the query.
                check, *source = stored
                check(connection, *source)
            cursor = connection.execute(sql, params)
            columns = [item[0] for item in cursor.description]
            rows = cursor.fetchall()
        except duckdb.InterruptException as exc:
            raise Deadline("query interrupted at caller deadline") from exc
        if fired.is_set() or time.monotonic() - start >= deadline_seconds:
            raise Deadline("result not released after deadline")
        return columns, encode_rows(rows)
    finally:
        if timer:
            timer.cancel()
            timer.join()
        if connection:
            connection.close()


def parse_request(raw):
    require(len(raw) <= MAX_REQUEST_BYTES, "request_refused")
    # Deviation 8: a JSON number is a safe integer; a float, an exponent, NaN, an infinity or a
    # wider integer refuses the request (`number_refused`) instead of being rounded or truncated.
    request = json.loads(raw, parse_int=safe_integer, parse_float=unsafe_number, parse_constant=unsafe_number)
    require(isinstance(request, dict) and set(request) == REQUEST_KEYS, "request_refused")
    source = request["source"]
    require(isinstance(source, dict), "request_refused")
    records = source.get("kind") == "records"
    require(set(source) == (RECORD_SOURCE_KEYS if records else SOURCE_KEYS), "request_refused")
    organization = request["organization_id"]
    require(isinstance(organization, str) and UUID.fullmatch(organization) is not None, "request_refused")
    digest = source.get("digest") if records else source.get("normalized_digest")
    require(isinstance(digest, str) and DIGEST.fullmatch(digest) is not None, "request_refused")
    require(isinstance(source["input_id"], str) and LOCAL_ID.fullmatch(source["input_id"]) is not None, "request_refused")
    try:
        parse_fields(source["fields"], RECORD_COLUMN_TYPES if records else COLUMN_TYPES)
    except Refused:
        raise Refused("request_refused") from None
    if not records:
        require(all(isinstance(source[k], str) and UUID.fullmatch(source[k]) for k in ("source_id", "revision_id")), "request_refused")
        require(source["s3_key"] == f"o/{organization}/s/{source['source_id']}/r/{source['revision_id']}/part.parquet", "request_refused")
    deadline = request["deadline_ms"]
    require(type(deadline) is int and 1 <= deadline <= int(DEADLINE_SECONDS * 1000), "request_refused")
    for key in ("cache_root", "scratch"):
        require(isinstance(request[key], str) and Path(request[key]).is_absolute(), "request_refused")
    return request


def execute(request, start):
    scratch = Path(request["scratch"])
    require(scratch.is_dir() and not scratch.is_symlink(), "scratch_refused")
    records = request["source"].get("kind") == "records"
    if records:
        path = scratch / "records.ndjson"
        require(set(scratch.iterdir()) == {path} and path.is_file() and not path.is_symlink()
                and path.stat().st_size <= MAX_RECORD_BYTES and path.stat().st_mode & 0o077 == 0, "scratch_refused")
        require(file_digest(path) == request["source"]["digest"], "source_digest_mismatch")
    else:
        require(not any(scratch.iterdir()), "scratch_refused")
        path = cached_source(request["cache_root"], request["organization_id"], request["source"])
    query = request["query"]
    sql, params, derived = compile_plan(query, path, request["source"]["input_id"], request["source"]["fields"], records=records)
    stored = ((check_record_cells, path, parse_fields(request["source"]["fields"], RECORD_COLUMN_TYPES)) if records
              else (check_stored_types, path, parse_fields(request["source"]["fields"])))
    columns, rows = run_sql(scratch, [path], sql, params, deadline_seconds=request["deadline_ms"] / 1000, start=start, stored=stored)
    last = query["operations"][-1]
    limit = last.get("rows") if last["type"] == "limit" else None
    truncated = limit is not None and len(rows) > limit
    if limit is not None:
        rows = rows[:limit]
    elif len(rows) > 500:
        raise Refused("narrow_the_query")
    # Deviation 7: ratios are computed over the released page only, so the extra row that
    # detects truncation never decides a refusal.
    columns, rows = apply_ratios(columns, rows, derived)
    if time.monotonic() - start >= request["deadline_ms"] / 1000:
        raise Deadline("result withheld after deadline")
    return {"outcome": "rows", "columns": columns, "rows": rows, "truncated_page": truncated, "partial": False,
            "total_scope": "full_authorized_filtered_input"}


def refusal_code(reason):
    """A fixed code: the copied compiler's prose messages never leave the child."""
    if re.fullmatch(r"[a-z_]{1,64}", reason):
        return reason
    if "literal" in reason or "integer columns" in reason:
        return "literal_not_qualified"
    if reason.startswith("operator "):
        return "operator_not_qualified"
    return "query_not_qualified"


def main(stdin=None, stdout=None):
    start = time.monotonic()
    stdin = stdin or sys.stdin.buffer
    stdout = stdout or sys.stdout
    try:
        # The closed records protocol carries a bounded committed snapshot;
        # the original source protocol retains its 64 KiB parser bound.
        raw = stdin.read(1048576 + 1)
        try:
            decoded = json.loads(raw) if len(raw) <= 1048576 else None
        except ValueError:
            # Not a record-components request; `parse_request` gives it its fixed outcome
            # (an integer too long for `int()` is `number_refused`, deviation 8).
            decoded = None
        if isinstance(decoded, dict) and decoded.get("kind") == "record_components_v1":
            import importlib.util
            spec = importlib.util.spec_from_file_location("record_engine", Path(__file__).with_name("record_engine.py"))
            record_engine = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(record_engine)
            try:
                result = record_engine.execute(decoded, start)
            except record_engine.Refused as refusal:
                raise Refused(str(refusal)) from None
        else:
            request = parse_request(raw)
            result = execute(request, start)
    except Deadline:
        result = {"outcome": "failed", "reason": "deadline"}
    except Refused as refusal:
        result = {"outcome": "refused", "reason": refusal_code(str(refusal))}
    except Exception:
        # Engine errors can carry paths or values; nothing raw leaves the child.
        result = {"outcome": "failed", "reason": "engine"}
    result["elapsed_ms"] = int((time.monotonic() - start) * 1000)
    stdout.write(json.dumps(result, separators=(",", ":"), sort_keys=True) + "\n")
    stdout.flush()
    return 0


if __name__ == "__main__":
    sys.exit(main())
