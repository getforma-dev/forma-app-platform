"""Contract checks for synthetic fixture qualification, not an authorization service."""
from __future__ import annotations

import hashlib
import json
import math
import re
from datetime import date, datetime, timedelta
from pathlib import Path

from jsonschema import Draft202012Validator, FormatChecker

ROOT = Path(__file__).resolve().parent
SCHEMA = json.loads((ROOT / "schema.json").read_text())
Draft202012Validator.check_schema(SCHEMA)
FORMATS = FormatChecker()


@FORMATS.checks("date-time", raises=ValueError)
def valid_timestamp(value):
    if not isinstance(value, str):
        return True
    datetime.fromisoformat(value.replace("Z", "+00:00"))
    return True


@FORMATS.checks("date", raises=ValueError)
def valid_date(value):
    if not isinstance(value, str):
        return True
    date.fromisoformat(value)
    return True


VALIDATOR = Draft202012Validator(SCHEMA, format_checker=FORMATS)
# Edition impl-2026-10-29.2 adds normalized-rows (ADR-009 D9.3) and job-payload (genui.jobs.payload_digest, D9.4).
DOMAINS = {name: f"forma:{name}:v1" for name in (
    "app-definition", "input-contract", "record-schema", "query", "query-receipt",
    "command-payload", "source-binding", "result", "normalized-rows", "job-payload", "record-components-receipt")}
REGISTRY_EDITION = 1  # The operator and renderer registry edition every admitted definition names.
MAX_RATIONAL_DIGITS = 38


def _part(name):
    return Draft202012Validator({"$ref": "#/$defs/" + name, "$defs": SCHEMA["$defs"]}, format_checker=FORMATS)


PROBLEM_VALIDATOR = _part("problem")
RATIONAL_VALIDATOR = _part("exact_rational")


class ContractError(ValueError):
    pass


def require(condition, message):
    if not condition:
        raise ContractError(message)


def _duplicates(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, "duplicate object key: " + key)
        result[key] = value
    return result


def loads(raw):
    """Decode bounded UTF-8 JSON before schema validation, refusing ambiguous input."""
    if isinstance(raw, bytes):
        require(len(raw) <= 1024 * 1024, "document exceeds 1 MiB")
        raw = raw.decode("utf-8", errors="strict")
    require(len(raw.encode("utf-8")) <= 1024 * 1024, "document exceeds 1 MiB")
    try:
        value = json.loads(raw, object_pairs_hook=_duplicates,
                           parse_float=lambda _: (_ for _ in ()).throw(ContractError("floating-point number refused")),
                           parse_constant=lambda _: (_ for _ in ()).throw(ContractError("non-finite number refused")))
    except RecursionError as exc:
        raise ContractError("JSON nesting exceeds decoder limit") from exc
    canonical(value)
    return value


def canonical(value):
    """forma-json-v1: restricted JSON; deliberately not RFC 8785/JCS."""
    def check(item, depth=0):
        require(depth <= 32, "JSON nesting exceeds 32")
        if item is None or isinstance(item, bool):
            return
        if isinstance(item, str):
            try:
                item.encode("utf-8", errors="strict")
            except UnicodeEncodeError as exc:
                raise ContractError("unpaired Unicode surrogate") from exc
        elif type(item) is int:
            require(abs(item) <= 9007199254740991, "unsafe JSON integer")
        elif isinstance(item, list):
            for child in item:
                check(child, depth + 1)
        elif isinstance(item, dict):
            for key, child in item.items():
                require(isinstance(key, str) and re.fullmatch(r"[a-z][a-z0-9_]*", key), "non-ASCII or invalid object key")
                check(child, depth + 1)
        else:
            raise ContractError("unsupported JSON type (floats are refused)")
    check(value)
    return json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":"), allow_nan=False).encode("utf-8")


def digest(domain, value):
    require(domain in DOMAINS, "unregistered digest domain")
    return "sha256:" + hashlib.sha256(DOMAINS[domain].encode("ascii") + b"\x00" + canonical(value)).hexdigest()


def domain_name(domain):
    """The short registry name of a full `forma:<name>:v1` domain."""
    names = {full: name for name, full in DOMAINS.items()}
    require(domain in names, "unregistered digest domain")
    return names[domain]


def rows_digest(rows):
    """forma:normalized-rows:v1 over the forma-json-v1 array of typed rows in their sorted order (ADR-009 D9.3)."""
    require(isinstance(rows, list), "normalized rows are an array")
    return digest("normalized-rows", rows)


def exact_rational(numerator, denominator):
    """Reduce exact integers (each at most 38 digits) to the canonical exact_rational value."""
    require(type(numerator) is int and type(denominator) is int, "exact_rational takes integers")
    require(denominator != 0, "zero denominator")
    require(max(len(str(abs(numerator))), len(str(abs(denominator)))) <= MAX_RATIONAL_DIGITS, "exact_rational exceeds 38 digits")
    if denominator < 0:
        numerator, denominator = -numerator, -denominator
    divisor = math.gcd(numerator, denominator)
    return {"type": "exact_rational", "numerator": str(numerator // divisor), "denominator": str(denominator // divisor)}


def validate_exact_rational(value):
    errors = sorted(RATIONAL_VALIDATOR.iter_errors(value), key=lambda e: str(list(e.path)))
    if errors:
        raise ContractError("schema: " + errors[0].message)
    require(math.gcd(int(value["numerator"]), int(value["denominator"])) == 1, "exact_rational must be in lowest terms")
    return value


def validate_problem(body):
    """application/problem+json bodies for the codes this edition registers."""
    canonical(body)
    require(all(type(v) is int for k, v in body.items() if not isinstance(v, str) and k not in ("recovery_view", "current_revision")),
            "problem members are text or integers, or the registered recovery view and current revision objects")
    errors = sorted(PROBLEM_VALIDATOR.iter_errors(body), key=lambda e: str(list(e.path)))
    if errors:
        raise ContractError("schema: " + errors[0].message)
    code = body["code"]
    require(code != "payload_too_large" or body["status"] == 413, "payload_too_large is 413")
    require(code != "limit_exceeded" or body["status"] == 429, "limit_exceeded is 429")
    # Edition impl-2026-11-14.2 (ADR-020 C2, C3): the record command route's two typed refusals are 422 bodies; the
    # rules below already keep the recovery view, the current revision, a limit and Retry-After off them.
    require(code not in ("requirement_not_met", "unchanged") or body["status"] == 422, "requirement_not_met and unchanged are 422")
    # Edition impl-2026-12-02.1 (APP-236, ADR-020 §17.43): the entry was already changed by another command (a reviewer
    # acted on it), so a replacing create may not undo that work. A 422 body under the same rules as the two above.
    require(code != "locked" or body["status"] == 422, "locked is 422")
    names = code == "limit_exceeded" and "limit" in body and "retry_after_seconds" in body
    # Edition impl-2026-10-29.3 (ADR-007 D7.9): in_flight and busy are 409 with Retry-After and no limit.
    waiting = code in ("in_flight", "busy")
    require(not waiting or (body["status"] == 409 and "retry_after_seconds" in body and "limit" not in body),
            "in_flight and busy are 409 with Retry-After seconds")
    require((body["status"] == 429) == names and ("limit" in body) == names and ("retry_after_seconds" in body) == (names or waiting),
            "a 429 names its limit and Retry-After seconds, and only a 429, in_flight or busy does")
    # D7.15: the recovery view travels only on a 409 conflict, the current revision only on a 412 stale.
    require((code == "conflict") == ("recovery_view" in body) and (code != "conflict" or body["status"] == 409),
            "a conflict is 409 with the recovery view, and only a conflict carries one")
    require((code == "stale") == ("current_revision" in body) and (code != "stale" or body["status"] == 412),
            "stale is 412 with the current revision, and only stale carries one")
    if "recovery_view" in body:
        validate(body["recovery_view"])
    return body


def _seconds(instant):
    return int(datetime.fromisoformat(instant.replace("Z", "+00:00")).timestamp())


def _sorted_identities(items, key, label):
    names = [item[key] for item in items]
    require(names == sorted(set(names)), label + " identities must be sorted and unique")


def _operator_identities(queries):
    return [{"id": name, "version": REGISTRY_EDITION} for name in sorted({op["type"] for query in queries for op in query["operations"]})]


def payload_digest(command):
    return digest("command-payload", {k: v for k, v in command.items() if k != "idempotency_key"})


def unique(items, key, label):
    values = [item[key] for item in items]
    require(len(set(values)) == len(values), "duplicate " + label)
    return {item[key]: item for item in items}


def compatible(value, field):
    if value["type"] == "null":
        return field["nullable"]
    expected = field["value_type"]
    if value["type"] != expected["type"]:
        return False
    if expected["type"] == "enum":
        return value["value"] in expected["values"]
    if expected["type"] == "reference":
        return value["input_id"] == expected["target_input"]
    if expected["type"] == "multi_enum":
        # Edition impl-2026-11-14.2 (ADR-020 C6): a subset of the declared values in declaration order (the schema
        # already refuses an empty selection and a duplicate).
        declared = expected["values"]
        return all(item in declared for item in value["values"]) and \
            all(declared.index(a) < declared.index(b) for a, b in zip(value["values"], value["values"][1:]))
    return all(value.get(k) == v for k, v in expected.items() if k != "type")


GUARD_ORDERED = ("integer", "decimal", "money", "date", "timestamp")


def _guard(guard, fields):
    """APP-107: a declared guard compares one field of the same record schema with a typed, non-null literal.
    Edition impl-2026-11-14.2 (ADR-020 C6): never a multi_enum field (set comparison is not a guard)."""
    field = fields.get(guard["field_id"])
    require(field is not None, "unknown guard field")
    require(guard["value"]["type"] != "null" and compatible(guard["value"], field), "guard value type/unit mismatch")
    require(field["value_type"]["type"] != "multi_enum", "guard field cannot be multi_enum")
    require(guard["comparison"] in ("eq", "ne") or field["value_type"]["type"] in GUARD_ORDERED, "guard comparison requires an ordered field")


def _requirement(requirement, fields, inputs):
    """Edition impl-2026-11-14.2 (ADR-020 C3): one `requires` guard. Without `via` it is APP-107's guard over this
    record; with `via` it names a reference field of this record whose target is a records input of the definition,
    and the guard is typed against that input's field. The `now` literal needs a timestamp field."""
    if "via" in requirement:
        via = fields.get(requirement["via"])
        require(via is not None and via["value_type"]["type"] == "reference", "via requires a reference field")
        target = inputs.get(via["value_type"]["target_input"])
        require(target is not None and target["kind"] == "records", "via target must be a records input")
        fields = {item["id"]: item for item in target["fields"]}
    if requirement["value"]["type"] == "now":
        field = fields.get(requirement["field_id"])
        require(field is not None, "unknown guard field")
        require(field["value_type"]["type"] == "timestamp", "now requires a timestamp field")
    else:
        _guard(requirement, fields)


def guard_holds(guard, state):
    """APP-107: a guard over a record state ({field_id: value}); an absent or null value never satisfies it."""
    value = state.get(guard["field_id"])
    if value is None or value["type"] == "null":
        return False
    literal = guard["value"]
    if value["type"] in ("money",):
        a, b = int(value["minor_units"]), int(literal["minor_units"])
    elif value["type"] == "decimal":
        a, b = int(value["coefficient"]), int(literal["coefficient"])
    elif value["type"] == "integer":
        a, b = int(value["value"]), int(literal["value"])
    else:
        a, b = value.get("value"), literal.get("value")
    return {"eq": a == b, "ne": a != b, "lt": a < b, "lte": a <= b, "gt": a > b, "gte": a >= b}[guard["comparison"]]



def _presentation(presentation, views, filters=()):
    sections = unique(presentation.get("sections", []), "id", "presentation section")
    actions = unique(presentation.get("actions", []), "id", "presentation action")
    placed = []
    for section in sections.values():
        placed.extend(section["components"])
    require(len(placed) == len(set(placed)), "duplicate presentation component")
    require(set(placed) <= views.keys(), "unknown presentation component")
    action_targets = set()
    dialogs = set()
    for action in actions.values():
        require(action["label"].strip() != "", "presentation action label is empty")
        require(action["target"] in views, "unknown presentation action target")
        key = (action["behavior"], action["target"])
        require(key not in action_targets, "duplicate presentation action target")
        action_targets.add(key)
        if action["behavior"] == "dialog":
            dialogs.add(action["target"])
        elif sections:
            require(action["target"] in placed, "navigation target is not placed")
    if sections:
        require(set(placed) | dialogs == views.keys(), "presentation must reach every view")
    # Edition impl-2026-12-03.2 (APP-170, ADR-018 amendment of 2026-12-03): `hidden` names the views this saved design
    # shows to nobody. It is appearance only: a hidden view keeps its place in the layout and in its section, so the
    # rules above judge it as before, and a later design shows it again by leaving it out of the list. Whatever stays
    # on the page must still work: something is shown, every button opens a shown view and every record filter
    # narrows a shown view. One list has one encoding (ascending; the schema refuses an empty or repeating list).
    hidden = presentation.get("hidden", [])
    if hidden:
        require(set(hidden) <= views.keys(), "unknown hidden component")
        require(hidden == sorted(hidden), "hidden components out of order")
        require(any(view not in hidden for view in (placed if sections else views)), "presentation must show a component")
        for action in actions.values():
            require(action["target"] not in hidden, "hidden component is an action target")
        for item in filters:
            require(any(target not in hidden for target in item["targets"]), "record filter has no visible target")



RECORD_KINDS = ("records_list", "record_summary", "record_trend", "record_ranking", "record_budget", "countdown")
# Edition impl-2026-11-14.2 (ADR-020 §3, clarification of 2026-11-14): a countdown follows the current record of its
# input among every record the viewer may read, so a record filter never narrows it; filters target the other kinds.
FILTERED_KINDS = ("records_list", "record_summary", "record_trend", "record_ranking", "record_budget")

def _record_component(view, inputs, records, new_content=False):
    config = view.get("records")
    require(isinstance(config, dict), "record component requires records configuration")
    require("query" not in view and "command_id" not in view and "text" not in view, "record component cannot carry query, command or literal text")
    required, optional = {
        "records_list": ({"columns"}, {"limit", "order"}),
        "record_summary": ({"measure"}, set()),
        "record_trend": ({"measure", "date_field"}, set()),
        # Edition impl-2026-11-14.2 (ADR-020 C4): a ranking groups by `group_field` or by creator, exactly one.
        "record_ranking": ({"measure"}, {"limit", "group_field", "group_by"}),
        "record_budget": ({"measure", "budget"}, set()),
        # Edition impl-2026-11-14.2 (ADR-020 C1).
        "countdown": ({"timestamp_field"}, {"offset_seconds", "closed_when"}),
    }[view["kind"]]
    common = {"version", "input_id", "schema_id"}
    require(common | required <= config.keys() and config.keys() <= common | required | optional, "record component properties do not match kind")
    if view["kind"] == "record_ranking":
        require(("group_field" in config) != ("group_by" in config), "record ranking requires exactly one of group_field or group_by")
    source, schema = inputs.get(config["input_id"]), records.get(config["schema_id"])
    require(source is not None and source["kind"] == "records" and schema is not None, "unknown records input or schema")
    require(source["fields"] == schema["fields"], "records input and schema fields differ")
    fields = {field["id"]: field for field in schema["fields"]}
    for name in config.get("columns", []):
        require(name in fields, "unknown record component field")
    if "order" in config:
        require(config["order"]["field"] in fields, "unknown record component order field")
        require(fields[config["order"]["field"]]["value_type"]["type"] != "reference", "reference record ordering is not qualified")
        require(fields[config["order"]["field"]]["value_type"]["type"] != "multi_enum", "multi_enum record ordering is not qualified")
    measure = config.get("measure", {})
    if measure.get("op") == "sum":
        field = fields.get(measure["field"])
        require(field is not None and field["value_type"]["type"] in ("integer", "money"), "record sum requires integer or money")
    if measure.get("op") == "matches":
        # Edition impl-2026-11-14.2 (ADR-020 C4): rows whose `fields` equal those of some row of another records input.
        require(view["kind"] in ("record_summary", "record_ranking"), "matches measure belongs to a summary or ranking")
        key = inputs.get(measure["key_input"])
        require(key is not None and key["kind"] == "records", "matches key input must be a records input")
        require(measure["key_input"] != config["input_id"], "matches key input must differ from the component input")
        key_fields = {field["id"]: field for field in key["fields"]}
        for name in measure["fields"]:
            require(name in fields and name in key_fields, "unknown matches field")
            require(fields[name]["value_type"] == key_fields[name]["value_type"], "matches field types differ")
            require(fields[name]["value_type"]["type"] != "multi_enum", "matches field cannot be multi_enum")
        # Edition impl-2026-12-03.1 (APP-242, ADR-020 §17.50): `matches` counts matching entries, so it scores a person
        # once per key only over a list that keeps one entry per creator per key, and only when every key field is
        # among the compared fields (otherwise one person's entries under two keys could match one expected entry).
        # New content only (see `validate`): a stored definition keeps its verdict.
        if new_content:
            keys = schema.get("one_per_creator")
            require(keys is not None, "matches measure requires a one_per_creator schema")
            require(set(keys) <= set(measure["fields"]), "matches fields must include every key field")
    if "date_field" in config:
        field = fields.get(config["date_field"])
        require(field is not None and field["value_type"]["type"] == "date", "record trend requires date field")
    if "group_field" in config:
        # Edition impl-2026-11-14.2 (ADR-020 C6): a multi_enum group counts a row once per selected value.
        field = fields.get(config["group_field"])
        require(field is not None and field["value_type"]["type"] in ("text", "enum", "multi_enum"), "record ranking requires a text, enum or multi_enum field")
    if view["kind"] == "record_ranking":
        require(config.get("limit", 5) <= 50, "record ranking limit exceeds bound")
    if view["kind"] == "countdown":
        # Edition impl-2026-11-14.2 (ADR-020 C1): the target instant is `timestamp_field + offset_seconds`; `closed_when`
        # is an APP-107 guard over the same schema (its shape carries neither `via` nor `now`).
        field = fields.get(config["timestamp_field"])
        require(field is not None and field["value_type"]["type"] == "timestamp", "countdown requires a timestamp field")
        if "closed_when" in config:
            _guard(config["closed_when"], fields)
    if view["kind"] == "record_budget":
        require(measure.get("op") == "sum", "record budget requires money sum")
        field = fields.get(measure.get("field"), {})
        require(field.get("value_type", {}).get("type") == "money", "record budget requires money sum")

def _record_filters(filters, views, inputs):
    filters = unique(filters, "id", "record filter")
    require(not (filters.keys() & views.keys()), "record filter id conflicts with view")
    for item in filters.values():
        source = inputs.get(item["input_id"])
        require(source is not None and source["kind"] == "records", "record filter requires records input")
        fields = {field["id"]: field for field in source["fields"]}
        field = fields.get(item["field"])
        required = {"text_contains": "text", "enum": "enum", "date_range": "date"}[item["kind"]]
        require(field is not None and field["value_type"]["type"] == required, "record filter field type mismatch")
        for target in item["targets"]:
            view = views.get(target)
            require(view is not None and view["kind"] in FILTERED_KINDS and view["records"]["input_id"] == item["input_id"], "record filter target scope mismatch")


def _definition(content, new_content=False):
    inputs = unique(content["inputs"], "id", "input id")
    for item in inputs.values():
        if "coverage" in item and item["kind"] == "records":
            require(item["coverage"] == "complete", "records input requires complete coverage")
    fields = {name: unique(item["fields"], "id", "input field") for name, item in inputs.items()}
    records = unique(content["record_schemas"], "id", "record schema")
    record_fields = {name: unique(item["fields"], "id", "record field") for name, item in records.items()}
    views = unique(content["views"], "id", "view id")
    commands = unique(content["commands"], "id", "command id")
    for collection in [*inputs.values(), *records.values()]:
        for field in collection["fields"]:
            if field["value_type"]["type"] == "reference":
                require(field["value_type"]["target_input"] in inputs, "unknown reference target")
    # Edition impl-2026-12-03.1 (APP-242, ADR-020 §17.53): the typed engine reads a multi_enum column of a records
    # input only (§17.39), so a source input that declares one is refused when its query runs. New content only.
    if new_content:
        for item in inputs.values():
            require(item["kind"] == "records" or all(field["value_type"]["type"] != "multi_enum" for field in item["fields"]),
                    "source input field cannot be multi_enum")
    # Edition impl-2026-11-14.2 (ADR-020 C2): one entry per creator per key, on an own schema only. The filer always
    # chooses the key and a key never moves, so every create writes every key field and no update writes one.
    # Edition impl-2026-12-03.1 (APP-242, ADR-020 §17.51): only a filing create (no transitions) chooses the key. A
    # create with transitions decides an existing entry, as an update does, so it need not list the key fields (both
    # verdicts) and new content may not list one; a stored definition of edition impl-2026-11-14.2, whose transition
    # creates had to list them, keeps its verdict, and storage refuses any change of a stored key (§17.48). New
    # content also never stamps a key (`set_now`) or gives one an `initial` value (§17.52; §5.1 says neither forms
    # part of a key).
    for name, schema in records.items():
        if "one_per_creator" not in schema:
            continue
        keys = schema["one_per_creator"]
        require(set(keys) <= record_fields[name].keys(), "unknown one_per_creator field")
        require(schema.get("visibility") == "own", "one_per_creator requires visibility own")
        require(all(record_fields[name][key]["value_type"]["type"] != "multi_enum" for key in keys), "one_per_creator key cannot be multi_enum")
        for command in commands.values():
            if command["record_schema_id"] != name:
                continue
            if new_content:
                require(not set(keys) & {rule["field_id"] for rule in command.get("initial", [])}, "initial cannot name a key field")
                require(not set(keys) & set(command.get("set_now", [])), "set_now cannot name a key field")
            if command["operation"] == "create" and not command["transitions"]:
                require(set(keys) <= set(command["writable_fields"]), "a create on a keyed schema must write every key field")
            elif command["operation"] == "create":
                require(not new_content or not set(keys) & set(command["writable_fields"]),
                        "a transition create on a keyed schema cannot write a key field")
            else:
                require(not set(keys) & set(command["writable_fields"]), "an update on a keyed schema cannot write a key field")
    for command in commands.values():
        require(command["record_schema_id"] in records, "unknown record schema")
        schema_fields = record_fields[command["record_schema_id"]]
        require(set(command["writable_fields"]) <= schema_fields.keys(), "unknown writable field")
        # APP-113 review: one declaration per (field, from, to); storage's rules would otherwise judge
        # the duplicates' guards together (any of them holding lets the transition fire).
        # Edition impl-2026-10-31.4: new content only (see `validate`); a stored definition keeps its verdict.
        if new_content:
            moves = [(t["field_id"], t["from"], t["to"]) for t in command["transitions"]]
            require(len(set(moves)) == len(moves), "duplicate transition")
        for transition in command["transitions"]:
            field = schema_fields.get(transition["field_id"])
            require(field is not None and field["value_type"]["type"] == "enum", "transition requires enum field")
            require(transition["field_id"] in command["writable_fields"], "transition field is not writable")
            require({transition["from"], transition["to"]} <= set(field["value_type"]["values"]), "unknown transition value")
            if "when" in transition:
                _guard(transition["when"], schema_fields)
        # APP-107 amendment: the starting value of an enum field on a create, chosen by declared guards.
        if "initial" in command:
            require(command["operation"] == "create" and not command["transitions"], "initial values belong to a filing create")
            for rule in command["initial"]:
                field = schema_fields.get(rule["field_id"])
                require(field is not None and field["value_type"]["type"] == "enum", "initial requires enum field")
                require(rule["field_id"] in command["writable_fields"], "initial field is not writable")
                require(rule["value"] in field["value_type"]["values"], "unknown initial value")
                if "when" in rule:
                    _guard(rule["when"], schema_fields)
        # Edition impl-2026-11-14.2 (ADR-020 C3): guards that must hold when the command commits, and the timestamp
        # fields the server stamps with the transaction's instant (one source of each value: never writable).
        for requirement in command.get("requires", []):
            _requirement(requirement, schema_fields, inputs)
        for field_id in command.get("set_now", []):
            field = schema_fields.get(field_id)
            require(field is not None, "unknown set_now field")
            require(field["value_type"]["type"] == "timestamp", "set_now requires a timestamp field")
            require(field_id not in command["writable_fields"], "set_now field cannot be writable")
        # APP-113 review: a create that may write an enum field another command of the same record schema
        # governs by declared transitions must declare that field's `initial` value, so no filing create
        # starts a record at a decision outcome (storage refuses such a start for undeclared fields too).
        # Edition impl-2026-10-31.4: new content only (see `validate`). A stored definition that predates the
        # rule (beta's Expense claims revision sha256:d70710d3...) keeps its impl-2026-10-29.3 verdict; storage's
        # command-time fence (`Declaration::decided`, `fence_starts`) refuses such a start for it instead.
        if new_content and command["operation"] == "create" and not command["transitions"]:
            governed = {t["field_id"] for other in commands.values() if other is not command
                        and other["record_schema_id"] == command["record_schema_id"] for t in other["transitions"]}
            declared = {rule["field_id"] for rule in command.get("initial", [])}
            require(governed & set(command["writable_fields"]) <= declared, "create writing a governed enum field requires initial")
    for view in views.values():
        if view["kind"] in RECORD_KINDS:
            _record_component(view, inputs, records, new_content)
            continue
        require("records" not in view, "records configuration only belongs to record components")
        if view["kind"] == "form":
            require(view.get("command_id") in commands and "query" not in view, "form requires declared command without query")
        else:
            require("command_id" not in view, "only a form invokes a command")
        if view["kind"] == "note":
            require("text" in view and "query" not in view, "note requires literal text")
        else:
            require("text" not in view, "literal text only belongs to notes")
        if view["kind"] not in ("form", "note"):
            require("query" in view, "data view requires query")
        if "query" not in view:
            continue
        query = view["query"]
        require(set(query["inputs"]) <= inputs.keys(), "query names unknown input")
        if "window" in query:
            require(query["window"]["start"] < query["window"]["end"], "time window must be increasing")
        measures = set()
        def lookup(field):
            require(field["input_id"] in query["inputs"], "field uses undeclared query input")
            require(field["field_id"] in fields[field["input_id"]], "unknown query field")
            return fields[field["input_id"]][field["field_id"]]
        for op in query["operations"]:
            kind = op["type"]
            if kind == "project":
                for field in op["fields"]:
                    lookup(field)
            elif kind == "filter":
                field = lookup(op["field"])
                require(compatible(op["value"], field), "filter value type/unit mismatch")
                # Edition impl-2026-11-14.2 (ADR-020 C6): a typed filter never compares a multi-select.
                require(field["value_type"]["type"] != "multi_enum", "filter field cannot be multi_enum")
            elif kind == "aggregate":
                for field in op["group_by"]:
                    lookup(field)
                unique(op["measures"], "id", "measure id")
                for measure in op["measures"]:
                    field = lookup(measure["field"])
                    if measure["operation"] == "sum":
                        require(field["value_type"]["type"] in ("integer", "decimal", "money"), "sum requires numeric field")
                    require(measure["id"] not in measures, "duplicate derived measure")
                    measures.add(measure["id"])
            elif kind == "sort":
                for field in op["fields"]:
                    lookup(field["field"])
                lookup(op["stable_tiebreak"])
            elif kind == "time_bucket":
                require(lookup(op["field"])["value_type"]["type"] == "timestamp", "time bucket requires timestamp")
            elif kind == "lookup":
                left, right = lookup(op["left"]), lookup(op["right"])
                require(left["value_type"] == right["value_type"], "lookup type mismatch")
                if op["rule"] == "cidr_exact_then_longest":
                    require(left["value_type"]["type"] == "text", "CIDR requires text fields")
            elif kind == "ratio":
                require(op["numerator"] in measures, "ratio requires prior declared numerator")
                if op["denominator"]["type"] == "measure":
                    require(op["denominator"]["id"] in measures, "ratio requires prior declared denominator")
                if op["denominator"]["type"] == "window_minutes":
                    require("window" in query, "window_minutes denominator requires a window")
                    span = _seconds(query["window"]["end"]) - _seconds(query["window"]["start"])
                    require(span % 60 == 0, "window must be a whole number of minutes")
                require(op["output_field"] not in measures, "duplicate derived measure")
                measures.add(op["output_field"])
    layout = unique(content["default_layout"], "view_id", "layout view")
    require(layout.keys() == views.keys(), "layout must name each view exactly once")
    for position in layout.values():
        require(position["column"] + position["width"] <= 12, "layout exceeds grid")
    if "record_filters" in content:
        _record_filters(content["record_filters"], views, inputs)
    if "presentation" in content:
        _presentation(content["presentation"], views, content.get("record_filters", ()))
    for link in content["links"]:
        require(link["from_view"] in views and link["to_view"] in views and link["input_id"] in inputs, "unknown link target")


def validate(entity, *, new_content=False):
    """One contract document. `new_content=True` is the authoring verdict: it adds the edition impl-2026-10-31.4
    definition rules for content being made now (APP-113: no duplicate (field, from, to) transition; a filing create
    writing an enum field another command governs declares its `initial`) and the edition impl-2026-12-03.1 ones
    (APP-242: a `matches` measure only over a keyed schema whose key fields are all compared; no key field in a
    transition create's `writable_fields`, in `set_now` or in `initial`; no `multi_enum` field on a source input). The
    default is the stored-document verdict, so a stored or retained document never changes verdict: no later edition
    narrows it, and edition impl-2026-12-03.1 widens it in one place (a create with transitions on a keyed schema need
    not list the key fields)."""
    raw = canonical(entity)
    require(len(raw) <= 1024 * 1024, "document exceeds 1 MiB")
    errors = sorted(VALIDATOR.iter_errors(entity), key=lambda e: str(list(e.path)))
    if errors:
        raise ContractError("schema: " + errors[0].message)
    kind = entity["kind"]
    if kind == "record_components_receipt":
        from record_components_contract import validate_semantics
        try:
            validate_semantics(entity)
        except ValueError as exc:
            raise ContractError(str(exc)) from exc
        content = {key: value for key, value in entity.items() if key != "digest"}
        require(entity["digest"] == digest("record-components-receipt", content), "record receipt digest mismatch")
    elif kind == "app_definition":
        require(len(canonical(entity["content"])) <= 256 * 1024, "definition exceeds 256 KiB")
        _definition(entity["content"], new_content)
        require(entity["digest"] == digest("app-definition", entity["content"]), "definition digest mismatch")
    elif kind == "publication":
        if entity["schema_version"] == 2:
            _sorted_identities(entity["operators"], "id", "operator")
            _sorted_identities(entity["renderers"], "kind", "renderer")
        if entity["policy"]["kind"] == "independent_review":
            require(entity["author_id"] != entity["approver_id"], "independent reviewer must differ from author")
        unique(entity["input_contract_digests"], "input_id", "publication input")
        unique(entity["record_schema_digests"], "schema_id", "publication record schema")
    elif kind == "saved_work":
        unique(entity["bindings"], "input_id", "binding input")
        unique(entity["record_collections"], "id", "record collection")
        unique(entity["source_dependencies"], "input_id", "source dependency")
    elif kind == "source_revision":
        require(entity["input_contract"]["kind"] == "source", "source revision needs source contract")
        if entity["schema_version"] == 2:
            require(entity["coverage"] == entity["input_contract"]["coverage"], "source coverage mismatch")
        unique(entity["input_contract"]["fields"], "id", "source field")
        require(entity["row_count"] <= (1000000 if entity["format"] == "csv" else 10000), "source row cap exceeded")
        for coord in entity["provenance_sample"]:
            require(coord["type"] == entity["format"], "coordinate format mismatch")
            if coord["type"] == "csv":
                require(coord["physical_line_start"] <= coord["physical_line_end"], "inverted physical span")
            else:
                require(coord["row"] <= 10000 and coord["column"] <= 32, "XLSX coordinate out of bounds")
    elif kind == "query_receipt":
        require((entity["mode"] == "published") == ("publication_id" in entity), "only published receipt names publication")
        if entity["schema_version"] == 2:
            _sorted_identities(entity["operators"], "id", "operator")
        unique(entity["source_revisions"], "input_id", "receipt source")
        unique(entity["parameters"], "field_id", "receipt parameter")
        require(entity["digest"] == digest("query-receipt", {k: v for k, v in entity.items() if k != "digest"}), "receipt digest mismatch")
    elif kind == "command_request":
        unique(entity["values"], "field_id", "command field")
    elif kind == "command_outcome":
        start = datetime.fromisoformat(entity["committed_at"].replace("Z", "+00:00"))
        end = datetime.fromisoformat(entity["retry_expires_at"].replace("Z", "+00:00"))
        require(end - start == timedelta(hours=24), "retry horizon must be 24 hours")
    elif kind == "recovery_view":
        # Edition impl-2026-10-29.3: an absent record has version 0 and no values; a key conflict names the
        # stored outcome under the same scope and key, a version conflict names none.
        require((entity["current_record_version"] == 0) == (entity["current_values"] is None), "current values iff the record exists")
        if entity["current_values"] is not None:
            unique(entity["current_values"], "field_id", "recovery value")
        stored = entity["stored_outcome"]
        require((entity["reason"] == "expected_version") == (stored is None), "a key conflict names the stored outcome; a version conflict names none")
        if stored is not None:
            validate(stored)
            require(all(stored[k] == entity[k] for k in ("organization_id", "app_id", "work_id", "command_id", "idempotency_key", "record_id")),
                    "stored outcome scope mismatch")
    elif kind == "job_state":
        require((entity["state"] == "done") == ("result_digest" in entity), "done iff committed result reference exists")
        require((entity["state"] == "failed") == ("failure_code" in entity), "failed iff failure code exists")
        if entity["schema_version"] == 2:
            queued = entity["state"] == "queued"
            # A claimed job reads queued until its start commits (D9.4 steps 2-3): no position, and a cancel
            # request may already be pending. Only a queued job ever carries position and wait.
            require(("queue_position" in entity) == ("expected_wait_seconds" in entity), "queue position and expected wait travel together")
            require(queued or "queue_position" not in entity, "only a queued job has a queue position")
            require(entity["state"] != "cancelled" or entity["cancel_requested"], "cancelled requires a cancel request")
    return entity


def validate_bundle(bundle, *, new_content=False):
    """Cross-artifact consistency for one synthetic fixture, not live authority. `new_content` as in `validate`."""
    require(set(bundle) == {"context", "definition", "publication", "work", "sources", "receipt", "command", "outcome"}, "unexpected bundle members")
    context = bundle["context"]
    require(set(context) == {"organization_id", "principal_id"}, "invalid trusted fixture context")
    entities = [bundle[k] for k in ("definition", "publication", "work", "receipt", "command", "outcome")] + bundle["sources"]
    for item in entities:
        validate(item, new_content=new_content)
        if "organization_id" in item:
            require(item["organization_id"] == context["organization_id"], "cross-organization reference")
    definition, pub, work = (bundle[k] for k in ("definition", "publication", "work"))
    receipt, command, outcome = (bundle[k] for k in ("receipt", "command", "outcome"))
    for item in (pub, work, receipt, command, outcome):
        require(item["app_id"] == definition["app_id"], "cross-app reference")
    for item in (receipt, command, outcome):
        require(item["work_id"] == work["work_id"], "cross-work reference")
    for item in (work, receipt, command):
        require(item["publication_id"] == pub["publication_id"], "publication pin mismatch")
    require(pub["definition_revision_id"] == definition["revision_id"] and pub["definition_digest"] == definition["digest"] == receipt["definition_digest"], "definition pin mismatch")
    content = definition["content"]
    inputs = {x["id"]: x for x in content["inputs"]}
    expected_inputs = {name: digest("input-contract", item) for name, item in inputs.items()}
    require({x["input_id"]: x["digest"] for x in pub["input_contract_digests"]} == expected_inputs, "publication input contract mismatch")
    schemas = {x["id"]: x for x in content["record_schemas"]}
    require({x["schema_id"]: x["digest"] for x in pub["record_schema_digests"]} == {name: digest("record-schema", item) for name, item in schemas.items()}, "publication record schema mismatch")
    collections = unique(work["record_collections"], "schema_id", "collection schema")
    require(collections.keys() == schemas.keys(), "work must have one collection per declared record schema")
    require(all(item["schema_version"] == schemas[name]["version"] for name, item in collections.items()), "collection schema version mismatch")
    bindings = {x["input_id"]: x for x in work["bindings"]}
    require(bindings.keys() == inputs.keys(), "work must bind each input")
    sources = unique(bundle["sources"], "revision_id", "source revision")
    required_sources = []
    for name, binding in bindings.items():
        require(binding["kind"] == inputs[name]["kind"] and binding["contract_digest"] == expected_inputs[name], "binding contract mismatch")
        if binding["kind"] == "source":
            source = sources.get(binding["source_revision_id"])
            require(source is not None, "source revision missing")
            require(source["source_id"] == binding["source_id"] and source["normalized_digest"] == binding["source_digest"], "source identity mismatch")
            require(digest("input-contract", source["input_contract"]) == expected_inputs[name], "source schema mismatch")
            require("deleted_at" not in source, "deleted source cannot satisfy current fixture")
            required_sources.append({k: binding[k] for k in ("input_id", "source_id", "source_revision_id", "source_digest")})
        else:
            require(any(c["id"] == binding["collection_id"] and c["schema_id"] == binding["schema_id"] and c["schema_version"] == binding["schema_version"] for c in work["record_collections"]), "record collection mismatch")
            require(binding["schema_id"] in schemas and schemas[binding["schema_id"]]["fields"] == inputs[name]["fields"], "record input schema mismatch")
    receipt_sources = [{k: v for k, v in item.items() if k != "mapping_version"} for item in receipt["source_revisions"]]
    require(work["source_dependencies"] == required_sources == receipt_sources, "source evidence dependency mismatch")
    views = {x["id"]: x for x in content["views"]}
    require(receipt["view_id"] in views and "query" in views[receipt["view_id"]], "receipt must name query view")
    require(receipt["provenance"]["query_digest"] == digest("query", views[receipt["view_id"]]["query"]), "receipt query mismatch")
    queries = [view["query"] for view in content["views"] if "query" in view]
    if definition["schema_version"] == 2:
        # An edition-two definition's publication and receipts carry the identity lists, mapping versions and partial.
        require(pub["schema_version"] == 2 and receipt["schema_version"] == 2, "edition-two definition requires edition-two publication and receipt")
    if pub["schema_version"] == 2:
        require(pub["operator_version"] == pub["renderer_version"] == REGISTRY_EDITION, "publication registry edition mismatch")
        require(pub["operators"] == _operator_identities(queries), "publication operator identities mismatch")
        renderers = [{"kind": kind, "version": REGISTRY_EDITION} for kind in sorted({view["kind"] for view in content["views"]})]
        require(pub["renderers"] == renderers, "publication renderer identities mismatch")
    if receipt["schema_version"] == 2:
        view = views[receipt["view_id"]]
        require(receipt["operator_version"] == REGISTRY_EDITION, "receipt registry edition mismatch")
        require(receipt["operators"] == _operator_identities([view["query"]]), "receipt operator identities mismatch")
        require(receipt["renderers"] == [{"kind": view["kind"], "version": REGISTRY_EDITION}], "receipt renderer identities mismatch")
        for item in receipt["source_revisions"]:
            require(item["mapping_version"] == sources[item["source_revision_id"]]["mapping_version"], "receipt mapping version mismatch")
        read = [sources[binding["source_revision_id"]] for name, binding in bindings.items() if binding["kind"] == "source" and name in view["query"]["inputs"]]
        partial = any(source.get("coverage") == "partial" for source in read)
        require(receipt["partial"] == partial, "receipt partial must equal the partial coverage of the inputs it reads")
    declaration = next((x for x in content["commands"] if x["id"] == command["command_id"]), None)
    require(declaration is not None and declaration["record_schema_id"] == command["schema_id"], "command is undeclared")
    # Edition impl-2026-10-29.3 amendment (APP-013 review M1): a create command expects the absent record, or an
    # existing version only when its declaration has transitions and the command carries a declared transition's
    # target (storage requires that transition to fire from the current value; no command writes a no-op revision).
    # APP-113 review: a guarded transition fires only when its guard holds, as storage judges it on the
    # composed record; the bundle carries only the command's values, so a guard is judged when its field
    # is among them (a guard over a field the command does not write is storage's to judge).
    supplied = {item["field_id"]: item["value"] for item in command["values"]}
    targets = {(t["field_id"], t["to"]) for t in declaration.get("transitions", [])
               if "when" not in t or t["when"]["field_id"] not in supplied or guard_holds(t["when"], supplied)}
    fires = any((item["field_id"], item["value"].get("value")) in targets for item in command["values"])
    existing = command["expected_record_version"] >= 1
    require(declaration["operation"] != "create" or not existing or fires,
            "create expects absent record, or an existing version along a declared transition")
    require(declaration["operation"] != "update" or existing, "update expects an existing version")
    fields = {x["id"]: x for x in schemas[command["schema_id"]]["fields"]}
    for item in command["values"]:
        require(item["field_id"] in declaration["writable_fields"], "command field is not writable")
        require(compatible(item["value"], fields[item["field_id"]]), "command value type/unit mismatch")
    if not existing and "initial" in declaration:
        state = {item["field_id"]: item["value"] for item in command["values"]}
        for field_id in dict.fromkeys(rule["field_id"] for rule in declaration["initial"]):
            chosen = next((rule["value"] for rule in declaration["initial"] if rule["field_id"] == field_id and ("when" not in rule or guard_holds(rule["when"], state))), None)
            require(chosen is not None and state.get(field_id) == {"type": "enum", "value": chosen}, "create must carry the declared initial value")
    require(command["expected_work_version"] == work["version"], "work version mismatch")
    require(outcome["payload_digest"] == payload_digest(command), "command payload mismatch")
    require(outcome["idempotency_key"] == command["idempotency_key"] and outcome["command_id"] == command["command_id"] and outcome["record_id"] == command["record_id"], "outcome command identity mismatch")
    require(outcome["record_version"] == command["expected_record_version"] + 1, "record version mismatch")
    require(outcome["work_version"] == work["version"], "outcome work version mismatch")
    require(outcome["principal_id"] == receipt["principal_id"] == context["principal_id"], "cross-principal reference")
    return bundle
