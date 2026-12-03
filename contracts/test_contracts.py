import copy
import hashlib
import json
import re
import unittest
from pathlib import Path

import make_fixtures
from schema import SCHEMA as SOURCE_SCHEMA
from validate import (ContractError, SCHEMA, canonical, digest, domain_name, exact_rational, loads, payload_digest, validate,
                      validate_bundle, validate_exact_rational, validate_problem)

ROOT = Path(__file__).resolve().parent
RETAINED = ROOT / "fixtures" / "impl-2026-10-28.1"
RETAINED_TWO = ROOT / "fixtures" / "impl-2026-10-29.2"
RETAINED_THREE = ROOT / "fixtures" / "impl-2026-10-29.3"
RETAINED_SIX = ROOT / "fixtures" / "impl-2026-11-01.2"
RETAINED_SEVEN = ROOT / "fixtures" / "impl-2026-11-14.1"
RETAINED_EIGHT = ROOT / "fixtures" / "impl-2026-11-14.2"
RETAINED_NINE = ROOT / "fixtures" / "impl-2026-12-02.1"
RETAINED_TEN = ROOT / "fixtures" / "impl-2026-12-03.1"
LIBRARY = ROOT / "fixtures" / "library"
# The fixture identities edition impl-2026-11-14.1 locked; edition impl-2026-11-14.2 retains its copies byte-identically
# under fixtures/impl-2026-11-14.1/ (the same seven files edition impl-2026-11-01.2 retained).
EDITION_SEVEN_FIXTURES = {
    "canonical-vectors": "eb9a4501813c8c90d8fbb756179a64074dd2df0a31883f39e995601afa9354f9",
    "command-recovery": "b2539b15b32c7086576bd42aed824d823e5fa4c8ed2f40ed57637cdf79d14ecf",
    "negative-vectors": "941ab5880f5b09278f8a07a9db1ed5f64fad1911c95909573400590be4645d46",
    "northstar": "d9acfd8f399d20ea6dbcabc72dca1437c802a1565ca7119c6dd53587b14e1480",
    "spend-review": "186162da87532f368ed3c74faafc46c04780cc7331c095dc92f729bead0f0851",
    "shared-v1/query-receipt": "ccca53f58e24f5ce26e63bf057b58aea9292a8bc8c01d4f77877ead39510bc69",
    "stored/expense-claims-d70710d3": "446e5485a97b1a261b4c5ca6ee6836aee99f43e14140e61f3b41a3dfc97bd059",
}
# The fixture identities edition impl-2026-11-14.2 locked; edition impl-2026-12-02.1 retains its copies byte-identically
# under fixtures/impl-2026-11-14.2/ (edition seven's seven files and the participation specimen).
EDITION_EIGHT_FIXTURES = {
    "canonical-vectors": "eb9a4501813c8c90d8fbb756179a64074dd2df0a31883f39e995601afa9354f9",
    "command-recovery": "b2539b15b32c7086576bd42aed824d823e5fa4c8ed2f40ed57637cdf79d14ecf",
    "negative-vectors": "b56e6e0995d7e25946ec2bbee3079d6f9fccc83098dee3125fa8cd8366328a52",
    "northstar": "d9acfd8f399d20ea6dbcabc72dca1437c802a1565ca7119c6dd53587b14e1480",
    "participation": "6bae4550b4ddbbdc5ed092929040fe2420f7352b13de303b88fbe92c968bbe64",
    "spend-review": "186162da87532f368ed3c74faafc46c04780cc7331c095dc92f729bead0f0851",
    "shared-v1/query-receipt": "ccca53f58e24f5ce26e63bf057b58aea9292a8bc8c01d4f77877ead39510bc69",
    "stored/expense-claims-d70710d3": "446e5485a97b1a261b4c5ca6ee6836aee99f43e14140e61f3b41a3dfc97bd059",
}
# The fixture identities edition impl-2026-12-02.1 locked; edition impl-2026-12-03.1 retains its copies byte-identically
# under fixtures/impl-2026-12-02.1/ (edition eight's eight files and the locked-entry specimen).
EDITION_NINE_FIXTURES = {
    "canonical-vectors": "eb9a4501813c8c90d8fbb756179a64074dd2df0a31883f39e995601afa9354f9",
    "command-recovery": "b2539b15b32c7086576bd42aed824d823e5fa4c8ed2f40ed57637cdf79d14ecf",
    "locked-entry": "19aafb2385f441e964ded0d8a9c1a5e86558b19a31d40c59cd6c5fe1a637820d",
    "negative-vectors": "dd1d86ae15522d8e9100aca2113c99d87842abb6f9a6361e5e474e2bfc607692",
    "northstar": "d9acfd8f399d20ea6dbcabc72dca1437c802a1565ca7119c6dd53587b14e1480",
    "participation": "6bae4550b4ddbbdc5ed092929040fe2420f7352b13de303b88fbe92c968bbe64",
    "spend-review": "186162da87532f368ed3c74faafc46c04780cc7331c095dc92f729bead0f0851",
    "shared-v1/query-receipt": "ccca53f58e24f5ce26e63bf057b58aea9292a8bc8c01d4f77877ead39510bc69",
    "stored/expense-claims-d70710d3": "446e5485a97b1a261b4c5ca6ee6836aee99f43e14140e61f3b41a3dfc97bd059",
}
# The fixture identities edition impl-2026-12-03.1 locked; edition impl-2026-12-03.2 retains its copies byte-identically
# under fixtures/impl-2026-12-03.1/ (edition nine's nine files and the keyed-review specimen).
EDITION_TEN_FIXTURES = {
    "canonical-vectors": "eb9a4501813c8c90d8fbb756179a64074dd2df0a31883f39e995601afa9354f9",
    "command-recovery": "b2539b15b32c7086576bd42aed824d823e5fa4c8ed2f40ed57637cdf79d14ecf",
    "keyed-review": "2453c817289ea9e0d35627c94464ede2fe2a92c4f3db6189542c0da29e0c0b30",
    "locked-entry": "19aafb2385f441e964ded0d8a9c1a5e86558b19a31d40c59cd6c5fe1a637820d",
    "negative-vectors": "3398976d5451cbdac95b90bdf9af7241e51c4b583da9a12e4561dfa2161e4b4d",
    "northstar": "d9acfd8f399d20ea6dbcabc72dca1437c802a1565ca7119c6dd53587b14e1480",
    "participation": "6bae4550b4ddbbdc5ed092929040fe2420f7352b13de303b88fbe92c968bbe64",
    "spend-review": "186162da87532f368ed3c74faafc46c04780cc7331c095dc92f729bead0f0851",
    "shared-v1/query-receipt": "ccca53f58e24f5ce26e63bf057b58aea9292a8bc8c01d4f77877ead39510bc69",
    "stored/expense-claims-d70710d3": "446e5485a97b1a261b4c5ca6ee6836aee99f43e14140e61f3b41a3dfc97bd059",
}
# Edition impl-2026-12-03.2 (APP-170, ADR-018 amendment of 2026-12-03): the negative vectors it adds, in order, after
# the retained list of edition impl-2026-12-03.1. None carries `new_content`: the rules judge a new optional member,
# so both verdicts refuse each one. `admission::tests::VISIBILITY_VECTORS` reproduces every one by name.
VISIBILITY_VECTORS = (
    "hidden component naming no view refused",
    "hidden components out of order refused",
    "presentation hiding every placed component refused",
    "hidden component a dialog action opens refused",
    "hidden component a navigation action targets refused",
    "record filter whose every target is hidden refused",
    "empty hidden list refused",
    "duplicate hidden component refused",
    "hidden member on a presentation section refused",
    "hidden member on a view refused",
)
# Edition impl-2026-12-03.1 (APP-242, ADR-020 §17.50 to §17.53): the negative vectors it adds, in order, after the
# retained list of edition impl-2026-12-02.1. Each carries `new_content: true`: it is refused by the authoring verdict
# and keeps its stored-document verdict. `admission::tests::KEYED_RULES_VECTORS` reproduces every one by name.
KEYED_RULES_VECTORS = (
    "matches ranking over a list without one_per_creator refused",
    "matches summary over a list without one_per_creator refused",
    "matches ranking fields omitting a key field refused",
    "matches summary fields omitting a key field refused",
    "one_per_creator key in a transition create's writable fields refused",
    "set_now naming a one_per_creator key refused",
    "initial naming a one_per_creator key refused",
    "multi_enum field on a source input refused",
    # APP-242 review, minor 1: edition impl-2026-10-31.4's two authoring rules, which Rust admission's authoring verdict
    # now judges as well.
    "duplicate transition in new content refused",
    "filing create writing a governed enum field without initial refused",
)
# APP-242 review, nit 3: a `new_content` vector whose one-path change cannot leave a document the stored-document verdict
# admits, and the test that shows its stored shape keeps its verdict instead. `admission::tests::STORED_SHAPE_ELSEWHERE`
# is the same list.
STORED_SHAPE_ELSEWHERE = {
    # The key named by set_now must also be written by the filing create, which set_now forbids; `restamp` moves it.
    "set_now naming a one_per_creator key refused": "KeyedRulesEditionTests.test_no_command_stamps_or_starts_a_key",
    # The retyped field is a lookup operand, so the stored verdict refuses `lookup type mismatch`; the test appends one.
    "multi_enum field on a source input refused": "KeyedRulesEditionTests.test_a_source_input_declares_no_multi_enum_field",
}
# Edition impl-2026-12-02.1 (APP-236, ADR-020 §17.43): the negative vectors it adds, in order, after the retained list
# of edition impl-2026-11-14.2; `admission::tests::LOCKED_VECTORS` reproduces every one by name.
LOCKED_VECTORS = (
    "locked carrying a recovery view refused",
    "locked carrying the current revision refused",
    "locked at another status refused",
    "locked with Retry-After refused",
)
# Edition impl-2026-11-14.2 (ADR-020 §11): the negative vectors it adds, in order, after the retained list. Each
# refusal rule of the ADR has at least one; `admission::tests` reproduces every one by name.
RELEASE_C_VECTORS = (
    "one_per_creator on a shared schema refused",
    "one_per_creator key absent from a create's writable fields refused",
    "one_per_creator key in an update's writable fields refused",
    "multi_enum one_per_creator key refused",
    "empty one_per_creator refused",
    "unknown one_per_creator field refused",
    "via naming a non-reference field refused",
    "via whose target is a source input refused",
    "requires field unknown on the referenced input refused",
    "requires value typed against the referenced field refused",
    "now against an enum field refused",
    "now in a query filter refused",
    "now in a transition's when refused",
    "now in an initial rule's when refused",
    "now in closed_when refused",
    "via in a transition's when refused",
    "via in closed_when refused",
    "now offset_seconds zero refused",
    "now offset_seconds beyond a week refused",
    "empty requires refused",
    "set_now on a writable field refused",
    "set_now on a date field refused",
    "unknown set_now field refused",
    "empty set_now refused",
    "countdown with a query refused",
    "countdown without timestamp_field refused",
    "countdown timestamp_field of another type refused",
    "countdown closed_when over another schema's field refused",
    "countdown offset_seconds zero refused",
    "countdown over an input whose fields differ from its schema refused",
    "record filter targeting a countdown refused",
    "group_by beside group_field refused",
    "ranking with neither group_field nor group_by refused",
    "group_by other than creator refused",
    "group_by on a record summary refused",
    "record ranking limit above 50 refused",
    "matches with fields of different types refused",
    "matches key_input equal to the component input refused",
    "matches key_input naming no records input refused",
    "matches key_input naming a source input refused",
    "unknown matches field refused",
    "matches on a record trend refused",
    "multi_enum matches field refused",
    "empty multi_enum value refused",
    "multi_enum value out of declaration order refused",
    "multi_enum value with an unknown id refused",
    "multi_enum value with a duplicate refused",
    "multi_enum guard field refused",
    "multi_enum query filter refused",
    "multi_enum record filter refused",
    "multi_enum records_list order refused",
    "multi_enum transition refused",
    "record components receipt kind outside the registry refused",
    "unchanged carrying a recovery view refused",
    "requirement_not_met carrying the current revision refused",
    "unchanged at another status refused",
    "requirement_not_met with Retry-After refused",
)
# ADR-020 §2: the explicit alternatives refused so that each meaning has one encoding, each by its own vector.
ONE_ENCODING_VECTORS = (
    "group_by beside group_field refused", "now in a query filter refused", "now in a transition's when refused",
    "now in an initial rule's when refused", "now in closed_when refused", "one_per_creator on a shared schema refused",
    "set_now on a writable field refused", "empty multi_enum value refused", "multi_enum value out of declaration order refused",
    "now offset_seconds zero refused", "countdown offset_seconds zero refused",
)
# Stored-data vectors (edition impl-2026-10-31.4): documents admitted and stored before a later rule, which must keep
# their stored-document verdict. Beta's Expense claims bundle as seeded at 0c3261b (APP-105), byte for byte.
STORED_EXPENSE = ROOT / "fixtures" / "stored" / "expense-claims-d70710d3.json"
STORED_EXPENSE_SHA256 = "446e5485a97b1a261b4c5ca6ee6836aee99f43e14140e61f3b41a3dfc97bd059"
# The fixture identities edition impl-2026-11-01.2 locked; its copies are retained byte-identically under
# fixtures/impl-2026-11-01.2/ (the five specimen and vector files, the shared receipt and the stored-data vector).
EDITION_SIX_FIXTURES = {
    "canonical-vectors": "eb9a4501813c8c90d8fbb756179a64074dd2df0a31883f39e995601afa9354f9",
    "command-recovery": "b2539b15b32c7086576bd42aed824d823e5fa4c8ed2f40ed57637cdf79d14ecf",
    "negative-vectors": "315a9d32e91dbeaf21c0ad3ec6f8e882315e46ef23b7db4c3c47f4b161ae1cbc",
    "northstar": "d9acfd8f399d20ea6dbcabc72dca1437c802a1565ca7119c6dd53587b14e1480",
    "spend-review": "186162da87532f368ed3c74faafc46c04780cc7331c095dc92f729bead0f0851",
    "shared-v1/query-receipt": "ccca53f58e24f5ce26e63bf057b58aea9292a8bc8c01d4f77877ead39510bc69",
    "stored/expense-claims-d70710d3": "446e5485a97b1a261b4c5ca6ee6836aee99f43e14140e61f3b41a3dfc97bd059",
}
# The fixture identities edition impl-2026-10-29.3 locked; its copies are retained byte-identically.
EDITION_THREE_FIXTURES = {
    "canonical-vectors": "eb9a4501813c8c90d8fbb756179a64074dd2df0a31883f39e995601afa9354f9",
    "command-recovery": "b2539b15b32c7086576bd42aed824d823e5fa4c8ed2f40ed57637cdf79d14ecf",
    "negative-vectors": "315a9d32e91dbeaf21c0ad3ec6f8e882315e46ef23b7db4c3c47f4b161ae1cbc",
    "northstar": "d9acfd8f399d20ea6dbcabc72dca1437c802a1565ca7119c6dd53587b14e1480",
    "spend-review": "186162da87532f368ed3c74faafc46c04780cc7331c095dc92f729bead0f0851",
}
# The fixture identities edition impl-2026-10-29.2 locked; its copies are retained byte-identically.
EDITION_TWO_FIXTURES = {
    "canonical-vectors": "eb9a4501813c8c90d8fbb756179a64074dd2df0a31883f39e995601afa9354f9",
    "negative-vectors": "315a9d32e91dbeaf21c0ad3ec6f8e882315e46ef23b7db4c3c47f4b161ae1cbc",
    "northstar": "d9acfd8f399d20ea6dbcabc72dca1437c802a1565ca7119c6dd53587b14e1480",
    "spend-review": "186162da87532f368ed3c74faafc46c04780cc7331c095dc92f729bead0f0851"
}
# The fixture identities edition impl-2026-10-28.1 locked; its copies are retained byte-identically.
EDITION_ONE_FIXTURES = {
    "canonical-vectors": "33b46ff5970bdcd5259f23bdb5e9a7fcda4c5eeffebe93e0fedfebf5f661203d",
    "negative-vectors": "089e9a3017adda324a2a150fb68d5aa497889cd104d2f7096b9128d520764e75",
    "northstar": "45639ea369193d60f45fbafbe6c3aad648881017df57615bdf89bd501dfdd592",
    "spend-review": "4a4581f5a7fcfec867070584a00b0fbebdf33558fffe538eec35f97f72aa5650",
}


def fixture(name="northstar"):
    return loads((ROOT / "fixtures" / (name + ".json")).read_bytes())


def retained(name):
    return loads((RETAINED / (name + ".json")).read_bytes())


def rehash_receipt(receipt):
    receipt["digest"] = digest("query-receipt", {k: v for k, v in receipt.items() if k != "digest"})


def retained_unchanged_or_leading(case, folder, name):
    """A retained specimen or vector file is the current one, byte for byte, except the negative vectors, which later
    editions may only extend: the retained list then leads the current list unchanged (edition impl-2026-11-14.1)."""
    retained = (folder / (name + ".json")).read_bytes()
    current = (ROOT / "fixtures" / (name + ".json")).read_bytes()
    if name == "negative-vectors" and retained != current:
        old, new = json.loads(retained), json.loads(current)
        case.assertEqual(new[:len(old)], old, name)
    else:
        case.assertEqual(retained, current, name)


def judge(specimen, member, new_content=False):
    """A bundle is judged whole. A specimen that is not a bundle (edition impl-2026-11-14.2's participation.json) is a
    set of independent documents: the vector judges the member its path names, a contract document by `validate` and
    a problem body (no `kind`) by `validate_problem`. `new_content` selects the authoring verdict (edition
    impl-2026-12-03.1: a vector that carries `new_content: true`)."""
    if "context" in specimen:
        return validate_bundle(specimen, new_content=new_content)
    document = specimen[member]
    return validate(document, new_content=new_content) if "kind" in document else validate_problem(document)


def run_negative_vectors(case, vectors, load):
    for vector in vectors:
        with case.subTest(case=vector["name"]):
            bundle = load(vector.get("fixture", "northstar"))
            target = bundle
            path = vector["path"]
            for key in path[:-1]:
                target = target[key]
            if vector.get("operation") == "remove":
                del target[path[-1]]
            else:
                target[path[-1]] = vector["value"]
            # Preserve cryptographic validity when isolating a semantic refusal. In a bundle the definition is its
            # `definition` member, which is also what the path names.
            if vector.get("rehash_definition"):
                bundle[path[0]]["digest"] = digest("app-definition", bundle[path[0]]["content"])
            if vector.get("rehash_receipt"):
                rehash_receipt(bundle["receipt"])
            with case.assertRaisesRegex(ContractError, vector["expected"]):
                judge(bundle, path[0], vector.get("new_content", False))
            # An authoring rule narrows nowhere: the stored-document verdict admits the same mutated definition (judged
            # alone: a bundle's other members are not re-derived from it).
            if vector.get("new_content") and vector["name"] not in STORED_SHAPE_ELSEWHERE:
                validate(bundle[path[0]])


class ContractTests(unittest.TestCase):
    def test_schema_source_matches_published_artifact(self):
        self.assertEqual(SOURCE_SCHEMA, SCHEMA)

    def test_two_distinct_apps_share_contract(self):
        for name in ("northstar", "spend-review"):
            with self.subTest(name=name):
                validate_bundle(fixture(name))
        self.assertNotEqual(fixture()["definition"]["digest"], fixture("spend-review")["definition"]["digest"])

    def test_negative_fixture_vectors(self):
        run_negative_vectors(self, json.loads((ROOT / "fixtures" / "negative-vectors.json").read_text()), fixture)

    def test_valid_owner_publication_policy(self):
        bundle = fixture()
        bundle["publication"]["policy"]["kind"] = "owner_publish"
        bundle["publication"]["approver_id"] = bundle["publication"]["author_id"]
        validate_bundle(bundle)

    def test_all_registered_renderer_tags_have_shape(self):
        definition = fixture()["definition"]
        for kind in ("summary", "table", "detail", "timeline", "chart", "filter", "status"):
            with self.subTest(kind=kind):
                value = copy.deepcopy(definition)
                value["content"]["views"][0]["kind"] = kind
                value["digest"] = digest("app-definition", value["content"])
                validate(value)

    def test_parameter_values_are_not_executable(self):
        bundle = fixture()
        text = "<script>alert(1)</script>; SELECT * FROM secrets; $(touch /tmp/pwned)"
        bundle["command"]["values"][1]["value"]["value"] = text
        bundle["outcome"]["payload_digest"] = payload_digest(bundle["command"])
        validate_bundle(bundle)
        self.assertEqual(bundle["command"]["values"][1]["value"]["value"], text)

    def test_command_payload_hash_binds_versions_and_values_not_retry_key(self):
        original = fixture()["command"]
        new_key = copy.deepcopy(original)
        new_key["idempotency_key"] = "fedcba9876543210fedcba9876543210"
        self.assertEqual(payload_digest(original), payload_digest(new_key))
        for key, value in (("expected_record_version", 1), ("expected_work_version", 2)):
            changed = copy.deepcopy(original)
            changed[key] = value
            self.assertNotEqual(payload_digest(original), payload_digest(changed))

    def test_complete_job_requires_result_failure_requires_reason(self):
        example = {"kind": "job_state", "schema_version": 1, "organization_id": fixture()["context"]["organization_id"], "job_id": "00000000-0000-4000-8000-000000000777", "state": "queued", "claim_sequence": 0}
        validate(example)
        example["state"] = "done"
        with self.assertRaisesRegex(ContractError, "done iff"):
            validate(example)
        example["result_digest"] = digest("result", {"example": True})
        validate(example)
        example["state"] = "failed"
        del example["result_digest"]
        with self.assertRaisesRegex(ContractError, "failed iff"):
            validate(example)
        example["failure_code"] = "resource_limit"
        validate(example)

    def test_preview_receipt_has_no_publication_claim(self):
        receipt = fixture()["receipt"]
        receipt["mode"] = "synthetic_preview"
        del receipt["publication_id"]
        receipt["digest"] = digest("query-receipt", {k: v for k, v in receipt.items() if k != "digest"})
        validate(receipt)

    def test_definition_byte_cap(self):
        value = fixture()["definition"]
        content = value["content"]
        # Twenty-four independent note views make large valid metadata without executable fields.
        content["views"] = [{"id": f"note_{i}", "kind": "note", "renderer_version": 1, "title": "x" * 2000, "text": "y" * 2000} for i in range(24)]
        content["default_layout"] = [{"view_id": f"note_{i}", "row": i, "column": 0, "width": 12} for i in range(24)]
        # Four-byte Unicode proves byte accounting differs from character counts.
        for view in content["views"]:
            view["text"] = "😀" * 2000
            view["title"] = "😀" * 2000
        value["digest"] = digest("app-definition", content)
        with self.assertRaisesRegex(ContractError, "256 KiB"):
            validate(value)

    def test_half_open_window_requires_increasing_valid_instants(self):
        value = fixture()["definition"]
        window = {"start": "2026-10-28T10:00:00Z", "end": "2026-10-28T10:10:00Z", "bounds": "half_open"}
        value["content"]["views"][0]["query"]["window"] = window
        value["digest"] = digest("app-definition", value["content"])
        validate(value)
        for end in ("2026-10-28T10:00:00Z", "2026-10-28T09:59:59Z"):
            window["end"] = end
            value["digest"] = digest("app-definition", value["content"])
            with self.assertRaisesRegex(ContractError, "time window"):
                validate(value)


class EditionTwoTests(unittest.TestCase):
    """Edition impl-2026-10-29.2 (ADR-009 D9.6) over the retained edition impl-2026-10-28.1."""

    def test_edition_two_retains_every_edition_one_vector(self):
        for name, identity in EDITION_ONE_FIXTURES.items():
            with self.subTest(fixture=name):
                self.assertEqual(hashlib.sha256((RETAINED / (name + ".json")).read_bytes()).hexdigest(), identity)
        current = json.loads((ROOT / "fixtures" / "canonical-vectors.json").read_text())
        for vector in json.loads((RETAINED / "canonical-vectors.json").read_text()):
            with self.subTest(vector=vector["name"]):
                self.assertIn(vector, current)
                self.assertEqual(canonical(vector["value"]).hex(), vector["utf8_hex"])
                self.assertEqual(digest("result", vector["value"]), vector["digest"])
        for name in ("northstar", "spend-review"):
            with self.subTest(bundle=name):
                bundle = retained(name)
                validate_bundle(bundle)
                self.assertEqual(bundle["definition"]["schema_version"], 1)
                self.assertEqual(bundle["definition"]["digest"], digest("app-definition", bundle["definition"]["content"]))
        run_negative_vectors(self, json.loads((RETAINED / "negative-vectors.json").read_text()), retained)
        # An edition-one job state still validates; edition two never reinterprets it.
        validate({"kind": "job_state", "schema_version": 1, "organization_id": retained("northstar")["context"]["organization_id"],
                  "job_id": "00000000-0000-4000-8000-000000000777", "state": "queued", "claim_sequence": 0})

    def test_exact_rational_lowest_terms_and_38_digit_bound(self):
        self.assertEqual(exact_rational(1140000, 10), {"type": "exact_rational", "numerator": "114000", "denominator": "1"})
        self.assertEqual(exact_rational(6, -4), {"type": "exact_rational", "numerator": "-3", "denominator": "2"})
        self.assertEqual(exact_rational(0, -7), {"type": "exact_rational", "numerator": "0", "denominator": "1"})
        largest = 10 ** 38 - 1
        for value in (exact_rational(largest, 1), exact_rational(-largest, largest - 1), exact_rational(1, largest)):
            validate_exact_rational(value)
        with self.assertRaisesRegex(ContractError, "zero denominator"):
            exact_rational(1, 0)
        for numerator, denominator in ((10 ** 38, 1), (1, 10 ** 38), (-(10 ** 38), 3)):
            with self.subTest(numerator=numerator, denominator=denominator), self.assertRaisesRegex(ContractError, "38 digits"):
                exact_rational(numerator, denominator)
        for value, expected in (({"numerator": "2", "denominator": "4"}, "lowest terms"), ({"numerator": "0", "denominator": "2"}, "lowest terms"),
                                ({"numerator": "-6", "denominator": "9"}, "lowest terms"), ({"numerator": "1", "denominator": "0"}, "schema:"),
                                ({"numerator": "1", "denominator": "-2"}, "schema:"), ({"numerator": "-0", "denominator": "1"}, "schema:"),
                                ({"numerator": "1" * 39, "denominator": "1"}, "schema:"), ({"numerator": 1, "denominator": "1"}, "schema:"),
                                ({"numerator": "1", "denominator": "1", "unit": "byte"}, "schema:")):
            with self.subTest(value=value), self.assertRaisesRegex(ContractError, expected):
                validate_exact_rational({"type": "exact_rational", **value})
        vectors = [v for v in json.loads((ROOT / "fixtures" / "canonical-vectors.json").read_text()) if "rational" in v]
        self.assertGreaterEqual(len(vectors), 3)
        for vector in vectors:
            with self.subTest(vector=vector["name"]):
                self.assertEqual(exact_rational(int(vector["rational"]["numerator"]), int(vector["rational"]["denominator"])), vector["value"])
                validate_exact_rational(vector["value"])

    def test_job_state_cancelled_and_queue_fields(self):
        org = fixture()["context"]["organization_id"]
        queued = {"kind": "job_state", "schema_version": 2, "organization_id": org, "job_id": "00000000-0000-4000-8000-000000000777",
                  "state": "queued", "claim_sequence": 0, "cancel_requested": False, "queue_position": 1, "expected_wait_seconds": 30}
        validate(queued)

        def variant(**changes):
            value = {k: v for k, v in queued.items() if k not in ("queue_position", "expected_wait_seconds")}
            value.update(changes)
            return value
        validate(variant(state="running", claim_sequence=1))
        validate(variant(state="running", claim_sequence=1, cancel_requested=True))
        validate(variant(state="cancelled", cancel_requested=True))
        validate(variant(state="cancelled", claim_sequence=1, cancel_requested=True))
        validate(variant(state="done", claim_sequence=1, cancel_requested=True, result_digest=digest("result", {"example": True})))
        for code in ("formula_refused", "macro_refused", "time_limit", "worker_lost", "authority_revoked", "resource_limit"):
            validate(variant(state="failed", claim_sequence=1, failure_code=code))
        # Claimed but not yet started (D9.4 steps 2-3): still queued, no position, a cancel request may be pending.
        validate(variant(claim_sequence=1))
        validate(variant(claim_sequence=1, cancel_requested=True))
        for value, expected in ((variant(queue_position=1), "travel together"),
                                (variant(state="running", claim_sequence=1, queue_position=2, expected_wait_seconds=60), "only a queued job"),
                                (variant(state="cancelled"), "cancelled requires a cancel request"),
                                (variant(state="cancelled", cancel_requested=True, result_digest=digest("result", {})), "done iff"),
                                (variant(state="cancelled", cancel_requested=True, failure_code="cancelled"), "failed iff"),
                                ({**queued, "queue_position": 0}, "schema:"), ({**queued, "expected_wait_seconds": -1}, "schema:"),
                                ({k: v for k, v in queued.items() if k != "cancel_requested"}, "schema:"),
                                ({**variant(state="cancelled", cancel_requested=True), "schema_version": 1}, "schema:"),
                                (variant(state="failed", claim_sequence=1, failure_code="Formula Refused"), "schema:")):
            with self.subTest(value=value), self.assertRaisesRegex(ContractError, expected):
                validate(value)
        payloads = [v for v in json.loads((ROOT / "fixtures" / "canonical-vectors.json").read_text()) if v.get("domain") == "forma:job-payload:v1"]
        self.assertEqual(len(payloads), 1)
        self.assertEqual(digest("job-payload", payloads[0]["value"]), payloads[0]["digest"])
        self.assertNotEqual(digest("job-payload", payloads[0]["value"]), digest("result", payloads[0]["value"]))

    def test_receipt_operator_and_renderer_identity_lists(self):
        bundle = fixture()
        content, publication, receipt = bundle["definition"]["content"], bundle["publication"], bundle["receipt"]
        self.assertEqual((bundle["definition"]["schema_version"], publication["schema_version"], receipt["schema_version"]), (2, 2, 2))
        used = sorted({op["type"] for view in content["views"] if "query" in view for op in view["query"]["operations"]})
        self.assertEqual(publication["operators"], [{"id": name, "version": 1} for name in used])
        self.assertEqual(publication["renderers"], [{"kind": kind, "version": 1} for kind in sorted({view["kind"] for view in content["views"]})])
        self.assertEqual((publication["operator_version"], publication["renderer_version"], receipt["operator_version"]), (1, 1, 1))
        view = next(view for view in content["views"] if view["id"] == receipt["view_id"])
        self.assertEqual(receipt["operators"], [{"id": name, "version": 1} for name in sorted({op["type"] for op in view["query"]["operations"]})])
        self.assertEqual(receipt["renderers"], [{"kind": view["kind"], "version": 1}])
        sources = {source["revision_id"]: source for source in bundle["sources"]}
        for entry in receipt["source_revisions"]:
            self.assertEqual(entry["mapping_version"], sources[entry["source_revision_id"]]["mapping_version"])
        self.assertFalse(receipt["partial"])
        validate_bundle(bundle)
        # A registry edition above one is a valid publication shape; a zero version is not.
        validate({**publication, "operator_version": 2, "renderer_version": 3})
        for key in ("operator_version", "renderer_version"):
            with self.subTest(key=key), self.assertRaisesRegex(ContractError, "schema:"):
                validate({**publication, key: 0})
        # An edition-two definition never travels with an edition-one publication or receipt (no lists, no partial).
        older = fixture()
        older['publication'] = {k: v for k, v in older['publication'].items() if k not in ('operators', 'renderers')} | {'schema_version': 1}
        with self.assertRaisesRegex(ContractError, 'edition-two definition requires edition-two publication and receipt'):
            validate_bundle(older)
        older = make_fixtures.northstar(coverage='partial')
        receipt = {k: v for k, v in older['receipt'].items() if k not in ('operators', 'renderers')} | {'schema_version': 1, 'partial': False}
        receipt['source_revisions'] = [{k: v for k, v in item.items() if k != 'mapping_version'} for item in receipt['source_revisions']]
        rehash_receipt(receipt)
        older['receipt'] = receipt
        with self.assertRaisesRegex(ContractError, 'edition-two definition requires edition-two publication and receipt'):
            validate_bundle(older)
        # Partial coverage of a read input is the only meaning of a partial receipt.
        partial = make_fixtures.northstar(coverage="partial")
        self.assertTrue(partial["receipt"]["partial"])
        validate_bundle(partial)
        partial["receipt"]["partial"] = False
        rehash_receipt(partial["receipt"])
        with self.assertRaisesRegex(ContractError, "receipt partial"):
            validate_bundle(partial)

    def test_problem_codes_and_limit_bodies(self):
        validate_problem({"status": 413, "code": "payload_too_large"})
        for limit in ("organization_queue", "task_queue", "imports_per_day", "stored_original_bytes", "queries_per_hour"):
            validate_problem({"status": 429, "code": "limit_exceeded", "limit": limit, "retry_after_seconds": 30})
        for code in ("source_deleted", "source_quarantined", "unknown_value_in_aggregate", "lookup_ambiguous", "resource_limit"):
            validate_problem({"status": 422, "code": code})
        for body, expected in (({"status": 422, "code": "payload_too_large"}, "payload_too_large is 413"),
                               ({"status": 429, "code": "limit_exceeded", "retry_after_seconds": 30}, "429 names its limit"),
                               ({"status": 422, "code": "source_deleted", "limit": "task_queue"}, "429 names its limit"),
                               ({"status": 429, "code": "limit_exceeded", "limit": "task_queue"}, "429 names its limit"),
                               ({"status": 422, "code": "limit_exceeded", "limit": "task_queue", "retry_after_seconds": 1}, "limit_exceeded is 429"),
                               ({"status": 429, "code": "limit_exceeded", "limit": "jobs", "retry_after_seconds": 1}, "schema:"),
                               ({"status": 422, "code": "narrow_the_sql"}, "schema:"),
                               ({"status": 413.0, "code": "payload_too_large"}, "float"),
                               ({"status": 429, "code": "limit_exceeded", "limit": "task_queue", "retry_after_seconds": True}, "text or integers"),
                               ({"status": 200, "code": "source_deleted"}, "schema:")):
            with self.subTest(body=body), self.assertRaisesRegex(ContractError, expected):
                validate_problem(body)

    def test_normalized_rows_digest_domain(self):
        vectors = [v for v in json.loads((ROOT / "fixtures" / "canonical-vectors.json").read_text()) if v.get("domain") == "forma:normalized-rows:v1"]
        self.assertEqual(len(vectors), 2)
        for vector in vectors:
            with self.subTest(vector=vector["name"]):
                self.assertIsInstance(vector["value"], list)
                self.assertEqual(digest("normalized-rows", vector["value"]), vector["digest"])
        self.assertIn(vectors[0]["digest"], {source["rows_digest"] for source in fixture()["sources"]})


class CanonicalTests(unittest.TestCase):
    def test_golden_vectors(self):
        for vector in json.loads((ROOT / "fixtures" / "canonical-vectors.json").read_text()):
            with self.subTest(name=vector["name"]):
                self.assertEqual(canonical(vector["value"]).hex(), vector["utf8_hex"])
                self.assertEqual(digest(domain_name(vector.get("domain", "forma:result:v1")), vector["value"]), vector["digest"])

    def test_key_order_does_not_change_digest(self):
        self.assertEqual(digest("result", {"b": 2, "a": 1}), digest("result", {"a": 1, "b": 2}))

    def test_array_order_domains_and_unicode_meaning_preserved(self):
        self.assertNotEqual(digest("result", [1, 2]), digest("result", [2, 1]))
        self.assertNotEqual(digest("result", {"a": 1}), digest("query", {"a": 1}))
        self.assertNotEqual(canonical("é"), canonical("e\u0301"))

    def test_ambiguous_json_refusals(self):
        for raw in ('{"a":1,"a":2}', '{"a":1.0}', '{"a":1e2}', '{"a":NaN}', '{"a":Infinity}', '{"a":9007199254740992}', '{"é":1}', '{"a":"\\ud800"}'):
            with self.subTest(raw=raw), self.assertRaises((ContractError, UnicodeError)):
                loads(raw)

    def test_depth_limit(self):
        value = None
        for _ in range(34):
            value = [value]
        with self.assertRaisesRegex(ContractError, "nesting"):
            canonical(value)
        with self.assertRaisesRegex(ContractError, "nesting"):
            loads("[" * 2000 + "null" + "]" * 2000)

    def test_floats_and_unregistered_domains_refused(self):
        with self.assertRaises(ContractError):
            canonical({"a": 0.1})
        with self.assertRaisesRegex(ContractError, "unregistered"):
            digest("arbitrary", {})


if __name__ == "__main__":
    unittest.main(verbosity=2)


class EditionThreeTests(unittest.TestCase):
    """Edition impl-2026-10-29.3 (ADR-007 D7.15, APP-013): the recovery view, the claim and the command problem codes."""

    def test_edition_three_retains_edition_two_byte_identically(self):
        for name, identity in EDITION_TWO_FIXTURES.items():
            with self.subTest(fixture=name):
                self.assertEqual(hashlib.sha256((RETAINED_TWO / (name + ".json")).read_bytes()).hexdigest(), identity)
                # The current edition's bundles and vectors are edition two's, unchanged.
                retained_unchanged_or_leading(self, RETAINED_TWO, name)
        for name in ("northstar", "spend-review"):
            validate_bundle(loads((RETAINED_TWO / (name + ".json")).read_bytes()))

    def test_recovery_views_claim_and_problem_bodies_validate(self):
        specimen = fixture("command-recovery")
        self.assertEqual(specimen, make_fixtures.command_recovery())
        for view in specimen["recovery_views"]:
            validate(view)
            self.assertEqual(canonical(view), canonical(loads(canonical(view))))
        validate(specimen["claim"])
        self.assertEqual(specimen["claim"]["payload_digest"], payload_digest(fixture("spend-review")["command"]))
        for body in specimen["problems"]:
            with self.subTest(code=body["code"]):
                validate_problem(body)
        # Edition-two problem bodies are unchanged.
        validate_problem({"status": 429, "code": "limit_exceeded", "limit": "task_queue", "retry_after_seconds": 7})
        validate_problem({"status": 413, "code": "payload_too_large"})

    def test_recovery_view_and_problem_refusals(self):
        specimen = fixture("command-recovery")
        stale_edit, reused_key, absent = specimen["recovery_views"]
        cases = [
            ("a key conflict names the stored outcome", dict(stale_edit, reason="payload_mismatch"), "stored outcome"),
            ("a version conflict names none", dict(reused_key, reason="expected_version"), "stored outcome"),
            ("values iff the record exists", dict(absent, current_values=[]), "current values iff"),
            ("values iff the record exists (absent values on a live record)", dict(stale_edit, current_values=None), "current values iff"),
            ("stored outcome under another key", dict(reused_key, idempotency_key="00000000000000000000000000000001"), "scope mismatch"),
            ("duplicate recovery value", dict(stale_edit, current_values=[stale_edit["current_values"][0]] * 2), "duplicate recovery value"),
        ]
        for label, view, expected in cases:
            with self.subTest(case=label), self.assertRaisesRegex(ContractError, expected):
                validate(view)
        with self.assertRaisesRegex(ContractError, "schema"):
            validate(dict(stale_edit, reason="overwritten"))
        with self.assertRaisesRegex(ContractError, "schema"):
            validate(dict(specimen["claim"], idempotency_key="short"))
        problems = [
            ("conflict without its view", {"status": 409, "code": "conflict"}, "conflict is 409 with the recovery view"),
            ("conflict at 412", {"status": 412, "code": "conflict", "recovery_view": stale_edit}, "conflict is 409"),
            ("a view on another code", {"status": 400, "code": "malformed_command", "recovery_view": stale_edit}, "only a conflict carries one"),
            ("stale without the revision", {"status": 412, "code": "stale"}, "stale is 412 with the current revision"),
            ("stale at 409", {"status": 409, "code": "stale", "current_revision": specimen["problems"][2]["current_revision"]}, "stale is 412"),
            ("in_flight without Retry-After", {"status": 409, "code": "in_flight"}, "in_flight and busy are 409 with Retry-After"),
            ("busy at 503", {"status": 503, "code": "busy", "retry_after_seconds": 2}, "in_flight and busy are 409"),
            ("Retry-After on a 400", {"status": 400, "code": "malformed_command", "retry_after_seconds": 2}, "only a 429, in_flight or busy does"),
            ("a limit on in_flight", {"status": 409, "code": "in_flight", "retry_after_seconds": 2, "limit": "task_queue"}, "in_flight and busy are 409 with Retry-After seconds"),
            ("an unregistered code", {"status": 409, "code": "overwritten"}, "schema"),
        ]
        for label, body, expected in problems:
            with self.subTest(case=label), self.assertRaisesRegex(ContractError, expected):
                validate_problem(body)

    def test_create_on_an_existing_record_must_name_a_declared_transition(self):
        """Edition impl-2026-10-29.3 amendment (APP-013 review M1): a create command expects the absent record
        (version 0), or an existing version only when its declaration has transitions and the command carries a
        declared transition's target value; an update command expects an existing version."""
        def moved(bundle, status, version):
            bundle["command"]["expected_record_version"] = version
            bundle["command"]["values"][0]["value"]["value"] = status
            bundle["outcome"]["record_version"] = version + 1
            bundle["outcome"]["payload_digest"] = payload_digest(bundle["command"])
            return bundle
        # S05 ik-2: reviewed under a new key at version 1 is the declared needs_context -> reviewed transition.
        validate_bundle(moved(fixture("spend-review"), "reviewed", 1))
        validate_bundle(moved(fixture("northstar"), "reviewed", 3))
        # At version 1 without a transition target (a note-only or identical resubmission) it is refused.
        with self.assertRaisesRegex(ContractError, "create expects absent record"):
            validate_bundle(moved(fixture("spend-review"), "needs_context", 1))
        # A create whose declaration has no transitions still expects the absent record.
        bundle = moved(fixture("spend-review"), "reviewed", 1)
        bundle["definition"]["content"]["commands"][0]["transitions"] = []
        with self.assertRaisesRegex(ContractError, "create expects absent record"):
            check_command(bundle)
        # An update expects an existing version.
        bundle = fixture("spend-review")
        bundle["definition"]["content"]["commands"][0]["operation"] = "update"
        with self.assertRaisesRegex(ContractError, "update expects an existing version"):
            check_command(bundle)

    def test_declared_guards_and_initial_values(self):
        """APP-107 amendment (additive): a transition may carry a typed guard (`when`) over a field of the same record
        schema, and a filing create may declare the `initial` value of an enum field, chosen by guards; the seeded
        create must carry it. Ordering comparisons need an ordered field; values are typed literals, never null."""
        library = ROOT / "fixtures" / "library"
        deal = loads((library / "deal-desk.json").read_bytes())
        purchase = loads((library / "purchase-requests.json").read_bytes())
        validate_bundle(copy.deepcopy(deal))
        validate_bundle(copy.deepcopy(purchase))
        # The deal desk seed (8%) is auto-approved by the first initial rule; a seed claiming "submitted" is refused.
        bundle = copy.deepcopy(deal)
        status = next(item for item in bundle["command"]["values"] if item["field_id"] == "status")
        status["value"]["value"] = "submitted"
        bundle["outcome"]["payload_digest"] = payload_digest(bundle["command"])
        with self.assertRaisesRegex(ContractError, "declared initial value"):
            validate_bundle(bundle)
        # Hostile declarations are refused by the definition rules.
        def edited(source, change):
            bundle = copy.deepcopy(source)
            change(bundle["definition"]["content"]["commands"])
            return bundle
        cases = [
            (lambda c: c[1]["transitions"][0]["when"].update(field_id="nope"), "unknown guard field"),
            (lambda c: c[1]["transitions"][0]["when"].update(value={"type": "text", "value": "5000"}), "guard value type/unit mismatch"),
            (lambda c: c[1]["transitions"][0]["when"].update(value={"type": "null"}), "guard value type/unit mismatch"),
            (lambda c: c[1]["transitions"][0]["when"].update(field_id="vendor", value={"type": "text", "value": "x"}), "ordered field"),
            (lambda c: c[0]["initial"][0].update(value="paid"), "unknown initial value"),
            (lambda c: c[0]["initial"][0].update(field_id="item"), "initial requires enum field"),
            (lambda c: c[1].update(initial=[{"field_id": "status", "value": "submitted"}]), "initial values belong to a filing create"),
        ]
        for change, expected in cases:
            with self.subTest(expected=expected), self.assertRaisesRegex(ContractError, expected):
                check_command(edited(purchase, change))
        # A guard member outside the closed shape is a schema refusal.
        with self.assertRaises(Exception):
            check_command(edited(purchase, lambda c: c[1]["transitions"][0]["when"].update(sql="1=1")))


    def test_filing_creates_declare_the_initial_value_of_a_governed_field(self):
        """APP-113 review (storage 2, 14): a create that may write an enum field another command governs by declared
        transitions must declare its `initial` value (the expense `submit` could file a claim as `approved`); a
        command declares each (field, from, to) once; and a guarded transition only counts as fired when its guard
        holds on the values the command carries."""
        library = ROOT / "fixtures" / "library"
        expense = loads((library / "expense-claims.json").read_bytes())
        purchase = loads((library / "purchase-requests.json").read_bytes())
        validate_bundle(copy.deepcopy(expense))
        # The expense seed may not file a claim already approved.
        bundle = copy.deepcopy(expense)
        next(item for item in bundle["command"]["values"] if item["field_id"] == "status")["value"]["value"] = "approved"
        bundle["outcome"]["payload_digest"] = payload_digest(bundle["command"])
        with self.assertRaisesRegex(ContractError, "declared initial value"):
            validate_bundle(bundle)
        def edited(source, change):
            bundle = copy.deepcopy(source)
            change(bundle["definition"]["content"]["commands"])
            return bundle
        # Edition impl-2026-10-31.4: both rules are the authoring verdict (`new_content=True`); the stored-document
        # verdict is edition impl-2026-10-29.3's, so the same documents stored before the rules keep validating.
        for source, change in ((expense, lambda c: c[next(i for i, x in enumerate(c) if x["id"] == "submit")].pop("initial")),
                               (purchase, lambda c: c[0].pop("initial"))):
            with self.assertRaisesRegex(ContractError, "requires initial"):
                check_command(edited(source, change), new_content=True)
            check_command(edited(source, change))
        duplicated = lambda c: c[1]["transitions"].append(copy.deepcopy(c[1]["transitions"][-1]))
        with self.assertRaisesRegex(ContractError, "duplicate transition"):
            check_command(edited(purchase, duplicated), new_content=True)
        check_command(edited(purchase, duplicated))
        # Guard parity: submitted -> manager_approved holds only when amount > $5,000.
        def decided(amount):
            bundle = edited(purchase, lambda c: c[1]["writable_fields"].append("amount"))
            definition = bundle["definition"]
            definition["digest"] = digest("app-definition", definition["content"])
            bundle["publication"]["definition_digest"] = bundle["receipt"]["definition_digest"] = definition["digest"]
            rehash_receipt(bundle["receipt"])
            command = bundle["command"]
            command.update(command_id="decide", expected_record_version=1, values=[
                {"field_id": "status", "value": {"type": "enum", "value": "manager_approved"}},
                {"field_id": "amount", "value": {"type": "money", "minor_units": amount, "currency": "USD", "minor_unit_exponent": 2}}])
            bundle["outcome"].update(command_id="decide", record_version=2, payload_digest=payload_digest(command))
            return bundle
        validate_bundle(decided("600000"))
        with self.assertRaisesRegex(ContractError, "create expects absent record"):
            validate_bundle(decided("100"))


def check_command(bundle, new_content=False):
    """validate_bundle after a definition edit: re-identify the definition and its pins."""
    definition = bundle["definition"]
    definition["digest"] = digest("app-definition", definition["content"])
    bundle["publication"]["definition_digest"] = bundle["receipt"]["definition_digest"] = definition["digest"]
    rehash_receipt(bundle["receipt"])
    validate_bundle(bundle, new_content=new_content)


class EditionFourTests(unittest.TestCase):
    """Edition impl-2026-10-31.4 (APP-129): the APP-107/APP-113 command-declaration amendment and the prebuilt library,
    over the retained edition impl-2026-10-29.3."""

    def test_edition_four_retains_edition_three_byte_identically(self):
        for name, identity in EDITION_THREE_FIXTURES.items():
            with self.subTest(fixture=name):
                self.assertEqual(hashlib.sha256((RETAINED_THREE / (name + ".json")).read_bytes()).hexdigest(), identity)
                # The current edition's specimens and vectors are edition three's, unchanged.
                retained_unchanged_or_leading(self, RETAINED_THREE, name)
        def kept(name):
            return loads((RETAINED_THREE / (name + ".json")).read_bytes())
        for name in ("northstar", "spend-review"):
            with self.subTest(bundle=name):
                bundle = kept(name)
                validate_bundle(bundle)
                self.assertEqual(bundle["definition"]["digest"], digest("app-definition", bundle["definition"]["content"]))
        run_negative_vectors(self, json.loads((RETAINED_THREE / "negative-vectors.json").read_text()), kept)
        specimen = kept("command-recovery")
        for view in specimen["recovery_views"]:
            validate(view)
        validate(specimen["claim"])
        for body in specimen["problems"]:
            validate_problem(body)

    def test_every_library_bundle_validates_and_matches_the_catalog(self):
        catalog = json.loads((LIBRARY / "catalog.json").read_text())
        names = sorted(p.name for p in LIBRARY.glob("*.json") if p.name != "catalog.json")
        self.assertEqual(names, sorted(app["fixture"] for app in catalog["apps"]))
        for app in catalog["apps"]:
            with self.subTest(app=app["library_id"]):
                raw = (LIBRARY / app["fixture"]).read_bytes()
                self.assertEqual(hashlib.sha256(raw).hexdigest(), app["fixture_sha256"])
                bundle = loads(raw)
                validate_bundle(bundle, new_content=True)
                self.assertEqual(bundle["definition"]["schema_version"], 1)
                self.assertEqual(bundle["definition"]["digest"], app["definition_digest"])

    def test_stored_definitions_keep_their_verdict(self):
        """Victor's option A (2026-10-31): the APP-113 definition rules judge new content only. Beta's stored Expense
        claims revision predates them: it validates under the stored-document verdict (as under impl-2026-10-29.3 and
        Rust admission) and is refused only as new content. Storage's command-time fence protects it instead."""
        raw = STORED_EXPENSE.read_bytes()
        self.assertEqual(hashlib.sha256(raw).hexdigest(), STORED_EXPENSE_SHA256)
        bundle = loads(raw)
        self.assertEqual(bundle["definition"]["digest"], "sha256:d70710d345d807be6893bb88cf73eacdbf3a8e1ebea94de59f2c21c52453d0de")
        validate_bundle(copy.deepcopy(bundle))
        validate(bundle["definition"])
        with self.assertRaisesRegex(ContractError, "create writing a governed enum field requires initial"):
            validate_bundle(copy.deepcopy(bundle), new_content=True)
        # The library's current Expense claims app is the same app with `initial` declared: a new revision.
        current = loads((LIBRARY / "expense-claims.json").read_bytes())
        self.assertEqual(current["definition"]["app_id"], bundle["definition"]["app_id"])
        self.assertNotEqual(current["definition"]["digest"], bundle["definition"]["digest"])


class PrivateEntriesEditionTests(unittest.TestCase):
    """Edition impl-2026-11-14.1 (APP-191, D7 and D8; Victor's plan approval of 2026-11-14): optional
    `visibility: "own"` on a record schema and optional `reviewer_only: true` on a command declaration, at definition
    schema versions 1 and 2, over the retained edition impl-2026-11-01.2."""

    def test_edition_retains_edition_six_byte_identically(self):
        for name, identity in EDITION_SIX_FIXTURES.items():
            with self.subTest(fixture=name):
                self.assertEqual(hashlib.sha256((RETAINED_SIX / (name + ".json")).read_bytes()).hexdigest(), identity)
        # The specimens are unchanged by this edition; only the negative vectors grew.
        for name in ("canonical-vectors", "command-recovery", "northstar", "spend-review", "shared-v1/query-receipt",
                     "stored/expense-claims-d70710d3"):
            with self.subTest(unchanged=name):
                self.assertEqual((RETAINED_SIX / (name + ".json")).read_bytes(), (ROOT / "fixtures" / (name + ".json")).read_bytes())
        def kept(name):
            return loads((RETAINED_SIX / (name + ".json")).read_bytes())
        for name in ("northstar", "spend-review"):
            with self.subTest(bundle=name):
                bundle = kept(name)
                validate_bundle(bundle)
                self.assertEqual(bundle["definition"]["digest"], digest("app-definition", bundle["definition"]["content"]))
        run_negative_vectors(self, json.loads((RETAINED_SIX / "negative-vectors.json").read_text()), kept)
        current = json.loads((ROOT / "fixtures" / "negative-vectors.json").read_text())
        retained = json.loads((RETAINED_SIX / "negative-vectors.json").read_text())
        self.assertEqual(current[:len(retained)], retained, "the retained vectors lead the current list unchanged")
        # This edition added eight vectors; its own list is retained in fixtures/impl-2026-11-14.1/ (edition
        # impl-2026-11-14.2 extends the current list again).
        self.assertEqual(len(json.loads((RETAINED_SEVEN / "negative-vectors.json").read_text())), len(retained) + 8)

    def test_own_collections_and_reviewer_only_commands_validate_at_both_versions(self):
        for name, version in (("northstar", 2), (STORED_EXPENSE, 1)):
            with self.subTest(version=version):
                raw = (ROOT / "fixtures" / (name + ".json")).read_bytes() if isinstance(name, str) else name.read_bytes()
                bundle = loads(raw)
                definition = bundle["definition"]
                self.assertEqual(definition["schema_version"], version)
                definition["content"]["record_schemas"][0]["visibility"] = "own"
                definition["content"]["commands"][0]["reviewer_only"] = True
                definition["digest"] = digest("app-definition", definition["content"])
                validate(definition)
                if version == 2:
                    validate(definition, new_content=True)
                # The members travel in the canonical bytes storage keeps (owner_only is derived from them).
                self.assertIn(b'"visibility":"own"', canonical(definition["content"]))
                self.assertIn(b'"reviewer_only":true', canonical(definition["content"]))

    def test_each_meaning_has_one_encoding(self):
        bundle = fixture()
        definition = bundle["definition"]
        for pointer, value in ((("record_schemas", 0, "visibility"), "shared"), (("commands", 0, "reviewer_only"), False),
                               (("record_schemas", 0, "visibility"), None), (("commands", 0, "reviewer_only"), None)):
            with self.subTest(member=pointer, value=value):
                broken = copy.deepcopy(definition)
                target = broken["content"]
                for key in pointer[:-1]:
                    target = target[key]
                target[pointer[-1]] = value
                broken["digest"] = digest("app-definition", broken["content"])
                with self.assertRaisesRegex(ContractError, "schema:"):
                    validate(broken)


class ParticipationEditionTests(unittest.TestCase):
    """Edition impl-2026-11-14.2 (ADR-020, APP-202): the participation grammar over the retained edition
    impl-2026-11-14.1. Every member is optional and refused off its own shape, the explicit alternatives are refused,
    and the stored-document and authoring verdicts are the same for these shape rules."""

    def specimen(self):
        return fixture("participation")

    def test_edition_retains_edition_seven_byte_identically(self):
        for name, identity in EDITION_SEVEN_FIXTURES.items():
            with self.subTest(fixture=name):
                self.assertEqual(hashlib.sha256((RETAINED_SEVEN / (name + ".json")).read_bytes()).hexdigest(), identity)
                retained_unchanged_or_leading(self, RETAINED_SEVEN, name)
        def kept(name):
            return loads((RETAINED_SEVEN / (name + ".json")).read_bytes())
        for name in ("northstar", "spend-review", "stored/expense-claims-d70710d3"):
            with self.subTest(bundle=name):
                bundle = kept(name)
                validate_bundle(bundle)
                self.assertEqual(bundle["definition"]["digest"], digest("app-definition", bundle["definition"]["content"]))
        run_negative_vectors(self, json.loads((RETAINED_SEVEN / "negative-vectors.json").read_text()), kept)
        specimen = kept("command-recovery")
        for view in specimen["recovery_views"]:
            validate(view)
        for body in specimen["problems"]:
            validate_problem(body)
        # Every library bundle keeps its authoring verdict (make_library.py --check rebuilds the same bytes).
        for path in sorted(LIBRARY.glob("*.json")):
            if path.name != "catalog.json":
                with self.subTest(library=path.name):
                    validate_bundle(loads(path.read_bytes()), new_content=True)

    def test_release_c_vectors_extend_the_retained_list_in_order(self):
        # This edition's own list is retained in fixtures/impl-2026-11-14.2/ (edition impl-2026-12-02.1 extends the
        # current list again); the current list keeps it as its leading part (LockedEntryEditionTests).
        current = json.loads((RETAINED_EIGHT / "negative-vectors.json").read_text())
        retained = json.loads((RETAINED_SEVEN / "negative-vectors.json").read_text())
        self.assertEqual(current[:len(retained)], retained)
        added = current[len(retained):]
        self.assertEqual(tuple(vector["name"] for vector in added), RELEASE_C_VECTORS)
        self.assertGreaterEqual(len(added), 14)
        run_negative_vectors(self, added, fixture)

    def test_the_specimen_is_regenerated_byte_for_byte(self):
        self.assertEqual((ROOT / "fixtures" / "participation.json").read_text(),
                         json.dumps(make_fixtures.participation(), ensure_ascii=False, indent=2) + "\n")

    def test_the_worked_example_validates_at_both_versions(self):
        specimen = self.specimen()
        two, one = specimen["definition"], specimen["definition_v1"]
        self.assertEqual((two["schema_version"], one["schema_version"]), (2, 1))
        for definition in (two, one):
            with self.subTest(version=definition["schema_version"]):
                validate(definition)
                validate(definition, new_content=True)
                self.assertEqual(definition["digest"], digest("app-definition", definition["content"]))
                raw = canonical(definition["content"])
                for member in (b'"one_per_creator":["item"]', b'"requires":[', b'"via":"item"', b'{"offset_seconds":-30,"type":"now"}',
                               b'"set_now":["opened_at"]', b'"kind":"countdown"', b'"group_by":"creator"', b'"op":"matches"', b'"limit":50'):
                    self.assertIn(member, raw)
        # Version 1 is version 2 without input coverage; nothing else differs.
        stripped = copy.deepcopy(two["content"])
        for item in stripped["inputs"]:
            del item["coverage"]
        self.assertEqual(stripped, one["content"])
        # The members are optional: without them the same app is an older, valid definition.
        older = copy.deepcopy(two)
        content = older["content"]
        del content["record_schemas"][1]["one_per_creator"]
        for command in content["commands"]:
            command.pop("requires", None)
            command.pop("set_now", None)
        content["views"] = [v for v in content["views"] if v["kind"] != "countdown"]
        content["views"][-1]["records"] = {"version": 1, "input_id": "responses", "schema_id": "responses", "group_field": "choice", "measure": {"op": "count"}}
        content["default_layout"] = [p for p in content["default_layout"] if p["view_id"] != "timer"]
        older["digest"] = digest("app-definition", content)
        validate(older, new_content=True)

    def test_multi_select_receipt_publication_and_problem_bodies(self):
        specimen = self.specimen()
        validate(specimen["multi_select"])
        # Edition impl-2026-12-03.1 (APP-242): the specimen's `matched` summary scores by `matches` over the unkeyed
        # `choices` list, which the authoring verdict now refuses; the specimen is retained unchanged and keeps its
        # stored-document verdict above. It still meets every other authoring rule: keyed on the compared field, the
        # same definition validates as new content.
        with self.assertRaisesRegex(ContractError, "matches measure requires a one_per_creator schema"):
            validate(specimen["multi_select"], new_content=True)
        keyed = copy.deepcopy(specimen["multi_select"])
        keyed["content"]["record_schemas"][0]["one_per_creator"] = ["title"]
        keyed["digest"] = digest("app-definition", keyed["content"])
        validate(keyed, new_content=True)
        receipt = specimen["components_receipt"]
        validate(receipt)
        self.assertIn("countdown", [c["kind"] for c in receipt["components"]])
        publication = specimen["publication"]
        validate(publication)
        self.assertIn({"kind": "countdown", "version": 1}, publication["renderers"])
        kinds = sorted({v["kind"] for v in specimen["definition"]["content"]["views"]})
        self.assertEqual(publication["renderers"], [{"kind": kind, "version": 1} for kind in kinds])
        for code in ("requirement_not_met", "unchanged"):
            with self.subTest(code=code):
                self.assertEqual(validate_problem(specimen[code]), {"status": 422, "code": code})
        # Every earlier problem body is unchanged.
        for body in fixture("command-recovery")["problems"]:
            validate_problem(body)

    def test_multi_enum_values_are_an_ordered_subset(self):
        definition = self.specimen()["multi_select"]
        def guarded(values):
            value = copy.deepcopy(definition)
            value["content"]["commands"][0]["requires"] = [{"field_id": "tags", "comparison": "eq", "value": {"type": "multi_enum", "values": values}}]
            value["digest"] = digest("app-definition", value["content"])
            return value
        # In declaration order the literal is typed; the guard is then refused for its multi_enum field.
        for values in (["red"], ["red", "blue"], ["red", "green", "blue"]):
            with self.subTest(values=values), self.assertRaisesRegex(ContractError, "guard field cannot be multi_enum"):
                validate(guarded(values))
        for values in (["blue", "red"], ["green", "red"], ["red", "purple"]):
            with self.subTest(values=values), self.assertRaisesRegex(ContractError, "guard value type/unit mismatch"):
                validate(guarded(values))
        for values in ([], ["red", "red"], ["Red"]):
            with self.subTest(values=values), self.assertRaisesRegex(ContractError, "schema:"):
                validate(guarded(values))

    def test_each_meaning_has_one_encoding(self):
        vectors = {vector["name"]: vector for vector in json.loads((ROOT / "fixtures" / "negative-vectors.json").read_text())}
        for name in ONE_ENCODING_VECTORS:
            with self.subTest(case=name):
                self.assertIn(name, vectors)
                run_negative_vectors(self, [vectors[name]], fixture)
        # The absent member is the default; spelled out, it is refused.
        definition = self.specimen()["definition"]
        for pointer, value in ((("views", 4, "records", "group_field"), "choice"),
                               (("views", 1, "records", "offset_seconds"), 0),
                               (("commands", 3, "requires", 1, "value", "offset_seconds"), 0),
                               (("record_schemas", 0, "one_per_creator"), ["prompt"]),
                               (("commands", 0, "set_now"), ["opened_at", "opened_at"])):
            with self.subTest(member=pointer):
                broken = copy.deepcopy(definition)
                target = broken["content"]
                for key in pointer[:-1]:
                    target = target[key]
                target[pointer[-1]] = value
                broken["digest"] = digest("app-definition", broken["content"])
                with self.assertRaises(ContractError):
                    validate(broken)


class LockedEntryEditionTests(unittest.TestCase):
    """Edition impl-2026-12-02.1 (APP-236, ADR-020 §17.43): the 422 problem code `locked` over the retained edition
    impl-2026-11-14.2. A replacing create whose matched entry another command has already changed is refused with its
    own code instead of the uniform refusal; the body carries the code alone, under the same pairing rules as
    `requirement_not_met` and `unchanged`. Nothing else changes."""

    def test_edition_retains_edition_eight_byte_identically(self):
        for name, identity in EDITION_EIGHT_FIXTURES.items():
            with self.subTest(fixture=name):
                self.assertEqual(hashlib.sha256((RETAINED_EIGHT / (name + ".json")).read_bytes()).hexdigest(), identity)
                retained_unchanged_or_leading(self, RETAINED_EIGHT, name)
        def kept(name):
            return loads((RETAINED_EIGHT / (name + ".json")).read_bytes())
        for name in ("northstar", "spend-review", "stored/expense-claims-d70710d3"):
            with self.subTest(bundle=name):
                bundle = kept(name)
                validate_bundle(bundle)
                self.assertEqual(bundle["definition"]["digest"], digest("app-definition", bundle["definition"]["content"]))
        run_negative_vectors(self, json.loads((RETAINED_EIGHT / "negative-vectors.json").read_text()), kept)
        specimen = kept("participation")
        for member in ("definition", "definition_v1", "multi_select", "publication", "components_receipt"):
            with self.subTest(member=member):
                validate(specimen[member])
        for code in ("requirement_not_met", "unchanged"):
            self.assertEqual(validate_problem(specimen[code]), {"status": 422, "code": code})
        for body in kept("command-recovery")["problems"]:
            validate_problem(body)

    def test_locked_vectors_extend_the_retained_list_in_order(self):
        # This edition's own list is retained in fixtures/impl-2026-12-02.1/ (edition impl-2026-12-03.1 extends the
        # current list again); the current list keeps it as its leading part (KeyedRulesEditionTests).
        current = json.loads((RETAINED_NINE / "negative-vectors.json").read_text())
        retained = json.loads((RETAINED_EIGHT / "negative-vectors.json").read_text())
        self.assertEqual(current[:len(retained)], retained)
        added = current[len(retained):]
        self.assertEqual(tuple(vector["name"] for vector in added), LOCKED_VECTORS)
        run_negative_vectors(self, added, fixture)

    def test_the_specimen_is_regenerated_byte_for_byte(self):
        self.assertEqual((ROOT / "fixtures" / "locked-entry.json").read_text(),
                         json.dumps(make_fixtures.locked_entry(), ensure_ascii=False, indent=2) + "\n")

    def test_locked_is_a_registered_422_carrying_the_code_alone(self):
        self.assertIn("locked", SCHEMA["$defs"]["problem"]["properties"]["code"]["enum"])
        # The schema identity is the current edition's (impl-2026-12-03.2, APP-170, changes it and nothing else here).
        self.assertEqual(SCHEMA["$id"], "https://getforma.dev/contracts/impl-2026-12-03.2/schema.json")
        self.assertEqual(validate_problem(fixture("locked-entry")["locked"]), {"status": 422, "code": "locked"})
        for status in (400, 404, 409, 412, 413, 429):
            with self.subTest(status=status), self.assertRaisesRegex(ContractError, "locked is 422|only a 429"):
                validate_problem({"status": status, "code": "locked"})
        with self.assertRaisesRegex(ContractError, "only a 429"):
            validate_problem({"status": 422, "code": "locked", "limit": "task_queue"})
        # Every earlier problem body and both earlier 422s keep their verdicts.
        for body in fixture("command-recovery")["problems"]:
            validate_problem(body)
        for code in ("requirement_not_met", "unchanged"):
            self.assertEqual(validate_problem(fixture("participation")[code]), {"status": 422, "code": code})


class KeyedRulesEditionTests(unittest.TestCase):
    """Edition impl-2026-12-03.1 (APP-242, ADR-020 §17.50 to §17.53) over the retained edition impl-2026-12-02.1. The
    authoring verdict (`new_content=True`) gains the participation rules the Release C reviews asked for: a `matches`
    measure only over a keyed schema whose key fields are all compared; no key field in a transition create's
    `writable_fields`, in `set_now` or in `initial`; no `multi_enum` field on a source input. The stored-document
    verdict narrows nowhere and widens in one place: a create with transitions on a keyed schema need not list the
    key fields."""

    def specimen(self):
        return fixture("keyed-review")["definition"]

    def edited(self, change, source=None):
        definition = copy.deepcopy(source or self.specimen())
        change(definition["content"])
        definition["digest"] = digest("app-definition", definition["content"])
        return definition

    def test_edition_retains_edition_nine_byte_identically(self):
        for name, identity in EDITION_NINE_FIXTURES.items():
            with self.subTest(fixture=name):
                self.assertEqual(hashlib.sha256((RETAINED_NINE / (name + ".json")).read_bytes()).hexdigest(), identity)
                retained_unchanged_or_leading(self, RETAINED_NINE, name)
        def kept(name):
            return loads((RETAINED_NINE / (name + ".json")).read_bytes())
        for name in ("northstar", "spend-review", "stored/expense-claims-d70710d3"):
            with self.subTest(bundle=name):
                bundle = kept(name)
                validate_bundle(bundle)
                self.assertEqual(bundle["definition"]["digest"], digest("app-definition", bundle["definition"]["content"]))
        run_negative_vectors(self, json.loads((RETAINED_NINE / "negative-vectors.json").read_text()), kept)
        specimen = kept("participation")
        for member in ("definition", "definition_v1", "multi_select", "publication", "components_receipt"):
            with self.subTest(member=member):
                validate(specimen[member])
        for code in ("requirement_not_met", "unchanged"):
            self.assertEqual(validate_problem(specimen[code]), {"status": 422, "code": code})
        self.assertEqual(validate_problem(kept("locked-entry")["locked"]), {"status": 422, "code": "locked"})
        for body in kept("command-recovery")["problems"]:
            validate_problem(body)

    def test_keyed_rules_vectors_extend_the_retained_list_in_order(self):
        # This edition's own list is retained in fixtures/impl-2026-12-03.1/ (edition impl-2026-12-03.2 extends the
        # current list again); the current list keeps it as its leading part (ComponentVisibilityEditionTests).
        current = json.loads((RETAINED_TEN / "negative-vectors.json").read_text())
        retained = json.loads((RETAINED_NINE / "negative-vectors.json").read_text())
        self.assertEqual(current[:len(retained)], retained)
        added = current[len(retained):]
        self.assertEqual(tuple(vector["name"] for vector in added), KEYED_RULES_VECTORS)
        self.assertLessEqual(STORED_SHAPE_ELSEWHERE.keys(), set(KEYED_RULES_VECTORS))
        # Every vector of this edition judges the authoring verdict; no earlier vector does.
        self.assertTrue(all(vector.get("new_content") is True for vector in added))
        self.assertFalse(any("new_content" in vector for vector in retained))
        run_negative_vectors(self, added, fixture)

    def test_the_specimen_is_regenerated_byte_for_byte(self):
        self.assertEqual((ROOT / "fixtures" / "keyed-review.json").read_text(),
                         json.dumps(make_fixtures.keyed_review(), ensure_ascii=False, indent=2) + "\n")
        # The schema identity is the current edition's (impl-2026-12-03.2, APP-170).
        self.assertEqual(SCHEMA["$id"], "https://getforma.dev/contracts/impl-2026-12-03.2/schema.json")
        self.assertEqual(SCHEMA, SOURCE_SCHEMA)

    def test_the_specimen_meets_both_verdicts(self):
        definition = self.specimen()
        validate(definition)
        validate(definition, new_content=True)
        content = definition["content"]
        self.assertEqual(content["record_schemas"][1]["one_per_creator"], ["item"])
        accept = content["commands"][5]
        self.assertEqual((accept["operation"], accept["writable_fields"], len(accept["transitions"])), ("create", ["status"], 1))
        # Every earlier worked example still meets the authoring verdict (keyed on `item`, which `matches` compares).
        for member in ("definition", "definition_v1"):
            validate(fixture("participation")[member], new_content=True)

    def test_matches_scores_only_a_keyed_list_and_compares_every_key_field(self):
        """APP-204 review, finding 1: over an unkeyed list a member who files the same right answer five times scores
        five; with a key field the measure does not compare, one person's entries under two keys could match one
        expected entry."""
        def unkey(content):
            del content["record_schemas"][1]["one_per_creator"]
        for view, other in ((4, 5), (5, 4)):  # the ranking, then the summary, each as the only `matches` view
            def alone(content, other=other):
                del content["views"][other]
                del content["default_layout"][other]
            only = self.edited(alone)
            validate(only, new_content=True)
            position = min(view, 4)
            def partial(content, position=position):
                content["views"][position]["records"]["measure"]["fields"] = ["choice"]
            for definition, message in ((self.edited(unkey, only), "matches measure requires a one_per_creator schema"),
                                        (self.edited(partial, only), "matches fields must include every key field")):
                with self.subTest(view=view, message=message):
                    with self.assertRaisesRegex(ContractError, message):
                        validate(definition, new_content=True)
                    validate(definition)  # a stored definition keeps its verdict
        # A count over the same unkeyed list is not a score and stays admitted as new content.
        def counted(content):
            unkey(content)
            for view in content["views"][4:]:
                view["records"]["measure"] = {"op": "count"}
        validate(self.edited(counted), new_content=True)
        # A key of two fields: the measure compares both.
        validate(self.edited(lambda content: content["record_schemas"][1].update(one_per_creator=["item", "choice"])), new_content=True)

    def test_only_a_filing_create_writes_the_key(self):
        """APP-203 review, finding 3 (and APP-202 review, minor 1): a decision form that offers the key field could
        give one person two entries for one key."""
        listed = self.edited(lambda content: content["commands"][5].update(writable_fields=["item", "status"]))
        with self.assertRaisesRegex(ContractError, "a transition create on a keyed schema cannot write a key field"):
            validate(listed, new_content=True)
        # Edition impl-2026-11-14.2 required exactly that shape, so a stored definition that has it keeps loading.
        validate(listed)
        # A filing create still writes every key field and an update still none, under both verdicts.
        for change, message in ((lambda content: content["commands"][3].update(writable_fields=["choice", "status"]),
                                 "a create on a keyed schema must write every key field"),
                                (lambda content: content["commands"][5].update(operation="update", transitions=[], writable_fields=["item", "status"]),
                                 "an update on a keyed schema cannot write a key field")):
            for new_content in (False, True):
                with self.subTest(message=message, new_content=new_content), self.assertRaisesRegex(ContractError, message):
                    validate(self.edited(change), new_content=new_content)

    def test_no_command_stamps_or_starts_a_key(self):
        """APP-202 review, minor 1 (b) and nit 2 (APP-203 review, nit 7): ADR-020 §5.1 says `initial` and `set_now`
        never form part of a key."""
        def restamp(content):
            content["record_schemas"][1]["one_per_creator"] = ["item", "answered_at"]
            del content["commands"][3]["set_now"]
            content["commands"][3]["writable_fields"].append("answered_at")
            content["commands"].append({"id": "restamp", "record_schema_id": "responses", "operation": "update", "writable_fields": ["choice"],
                                        "transitions": [], "set_now": ["answered_at"]})
        with self.assertRaisesRegex(ContractError, "set_now cannot name a key field"):
            validate(self.edited(restamp), new_content=True)
        validate(self.edited(restamp))
        started = self.edited(lambda content: content["record_schemas"][1].update(one_per_creator=["item", "status"]))
        with self.assertRaisesRegex(ContractError, "initial cannot name a key field"):
            validate(started, new_content=True)
        validate(started)

    def test_a_source_input_declares_no_multi_enum_field(self):
        """APP-202 review, nit 3: admitted, then refused when its query runs."""
        definition = fixture("northstar")["definition"]
        definition["content"]["inputs"][1]["fields"].append({"id": "tags", "value_type": {"type": "multi_enum", "values": ["a", "b"]}, "nullable": True})
        definition["digest"] = digest("app-definition", definition["content"])
        with self.assertRaisesRegex(ContractError, "source input field cannot be multi_enum"):
            validate(definition, new_content=True)
        validate(definition)
        validate(definition)
        # A records input may declare one (ADR-020 §17.39): the multi-select specimen keyed on its compared field.
        keyed = fixture("participation")["multi_select"]
        keyed["content"]["record_schemas"][0]["one_per_creator"] = ["title"]
        keyed["digest"] = digest("app-definition", keyed["content"])
        validate(keyed, new_content=True)

    def test_every_library_bundle_meets_the_authoring_verdict(self):
        library = ROOT / "fixtures" / "library"
        for path in sorted(library.glob("*.json")):
            if path.name != "catalog.json":
                with self.subTest(bundle=path.name):
                    validate_bundle(loads(path.read_bytes()), new_content=True)


class ComponentVisibilityEditionTests(unittest.TestCase):
    """Edition impl-2026-12-03.2 (APP-170, ADR-018 amendment of 2026-12-03) over the retained edition impl-2026-12-03.1.
    A presentation gains the optional `hidden`: the views a saved design shows to nobody. It is appearance only. A
    hidden view keeps every reference the grammar requires, something stays on the page, every button opens a shown
    view and every record filter narrows a shown view. Absence keeps every earlier meaning, so every stored or
    retained document keeps its verdict and digest; both verdicts judge the member alike."""

    def specimen(self):
        return fixture("component-visibility")["definition"]

    def edited(self, change, source=None):
        definition = copy.deepcopy(source or self.specimen())
        change(definition["content"])
        definition["digest"] = digest("app-definition", definition["content"])
        return definition

    def refused(self, message, change, source=None):
        definition = self.edited(change, source)
        for new_content in (False, True):
            with self.subTest(message=message, new_content=new_content), self.assertRaisesRegex(ContractError, message):
                validate(definition, new_content=new_content)

    def test_readme_gives_the_rollback_query_the_composer_campaign_runs(self):
        """The edition is forward-only for a design with `hidden`. The README gives the operator one read-only
        statement to run before a rollback; the composer campaign runs the same text against PostgreSQL
        (`storage::work_presentation_checks` `HIDDEN_IN_USE`). The two must stay character for character alike."""
        rust = (ROOT.parent / "app/src/storage/work_presentation_checks.rs").read_text()
        found = re.search(r'const HIDDEN_IN_USE: &str = "(.*?)";\n', rust, re.S)
        self.assertIsNotNone(found)
        statement = found.group(1)
        self.assertTrue(statement.startswith("SELECT ") and statement.endswith(";"))
        self.assertNotIn("\\", statement)
        self.assertIsNone(re.search(r"\b(INSERT|UPDATE|DELETE|ALTER|DROP|TRUNCATE|GRANT|CREATE)\b", statement, re.I))
        readme = (ROOT / "README.md").read_text()
        section = readme[readme.index("## Edition impl-2026-12-03.2"):readme.index("## Edition impl-2026-12-03.1")]
        block = "BEGIN TRANSACTION READ ONLY;\nSET LOCAL ROLE genui_owner;\nSELECT set_config('genui.organization_id', '<organization id>', true);\n" + statement + "\n"
        self.assertEqual(section.count(block), 1)
        self.assertIn("ROLLBACK;\n```", section[section.index(block):])

    def test_edition_retains_edition_ten_byte_identically(self):
        for name, identity in EDITION_TEN_FIXTURES.items():
            with self.subTest(fixture=name):
                self.assertEqual(hashlib.sha256((RETAINED_TEN / (name + ".json")).read_bytes()).hexdigest(), identity)
                retained_unchanged_or_leading(self, RETAINED_TEN, name)
        def kept(name):
            return loads((RETAINED_TEN / (name + ".json")).read_bytes())
        for name in ("northstar", "spend-review", "stored/expense-claims-d70710d3"):
            with self.subTest(bundle=name):
                bundle = kept(name)
                validate_bundle(bundle)
                self.assertEqual(bundle["definition"]["digest"], digest("app-definition", bundle["definition"]["content"]))
        run_negative_vectors(self, json.loads((RETAINED_TEN / "negative-vectors.json").read_text()), kept)
        specimen = kept("participation")
        for member in ("definition", "definition_v1", "multi_select", "publication", "components_receipt"):
            with self.subTest(member=member):
                validate(specimen[member])
        for code in ("requirement_not_met", "unchanged"):
            self.assertEqual(validate_problem(specimen[code]), {"status": 422, "code": code})
        self.assertEqual(validate_problem(kept("locked-entry")["locked"]), {"status": 422, "code": "locked"})
        for body in kept("command-recovery")["problems"]:
            validate_problem(body)
        keyed = kept("keyed-review")["definition"]
        validate(keyed)
        validate(keyed, new_content=True)

    def test_visibility_vectors_extend_the_retained_list_in_order(self):
        current = json.loads((ROOT / "fixtures" / "negative-vectors.json").read_text())
        retained = json.loads((RETAINED_TEN / "negative-vectors.json").read_text())
        self.assertEqual(current[:len(retained)], retained)
        added = current[len(retained):]
        self.assertEqual(tuple(vector["name"] for vector in added), VISIBILITY_VECTORS)
        # The rules judge a member no earlier document carries, so they are not authoring rules: no vector of this
        # edition asks for the authoring verdict, and each names this edition's specimen.
        self.assertFalse(any("new_content" in vector for vector in added))
        self.assertTrue(all(vector["fixture"] == "component-visibility" for vector in added))
        run_negative_vectors(self, added, fixture)

    def test_the_specimen_is_regenerated_byte_for_byte(self):
        self.assertEqual((ROOT / "fixtures" / "component-visibility.json").read_text(),
                         json.dumps(make_fixtures.component_visibility(), ensure_ascii=False, indent=2) + "\n")
        self.assertEqual(SCHEMA["$id"], "https://getforma.dev/contracts/impl-2026-12-03.2/schema.json")
        self.assertEqual(SCHEMA, SOURCE_SCHEMA)
        hidden = SCHEMA["$defs"]["app_presentation"]["properties"]["hidden"]
        self.assertEqual((hidden["type"], hidden["minItems"], hidden["maxItems"], hidden["uniqueItems"]), ("array", 1, 23, True))
        self.assertEqual(hidden["items"], SCHEMA["$defs"]["app_section"]["properties"]["components"]["items"])
        self.assertNotIn("hidden", SCHEMA["$defs"]["app_presentation"]["required"])

    def test_the_specimen_meets_both_verdicts_and_hiding_is_presentation_only(self):
        definition = self.specimen()
        validate(definition)
        validate(definition, new_content=True)
        content = definition["content"]
        self.assertEqual(content["presentation"]["hidden"], ["count"])
        # The hidden view keeps every reference the grammar requires: its view, its layout position and its section.
        self.assertIn("count", [view["id"] for view in content["views"]])
        self.assertIn("count", [position["view_id"] for position in content["default_layout"]])
        self.assertIn("count", content["presentation"]["sections"][0]["components"])
        # Showing it again is the same definition without the member: nothing but the presentation differs, so no
        # input, schema, command, view, filter or layout changes with visibility.
        shown = self.edited(lambda c: c["presentation"].pop("hidden"))
        validate(shown)
        validate(shown, new_content=True)
        self.assertNotEqual(shown["digest"], definition["digest"])
        without = lambda c: {key: value for key, value in c.items() if key != "presentation"}
        self.assertEqual(canonical(without(shown["content"])), canonical(without(content)))
        rest = lambda p: {key: value for key, value in p.items() if key != "hidden"}
        self.assertEqual(rest(shown["content"]["presentation"]), rest(content["presentation"]))

    def test_absence_keeps_every_earlier_meaning(self):
        # No earlier definition carries the member, and each keeps its verdict and digest under this edition.
        earlier = [fixture(name)["definition"] for name in ("northstar", "spend-review", "keyed-review")]
        earlier += [fixture("participation")[member] for member in ("definition", "definition_v1", "multi_select")]
        earlier += [loads(path.read_bytes())["definition"] for path in sorted(LIBRARY.glob("*.json")) if path.name != "catalog.json"]
        self.assertGreater(len(earlier), 20)
        for definition in earlier:
            with self.subTest(app=definition["content"]["title"]):
                self.assertNotIn("hidden", definition["content"].get("presentation", {}))
                validate(definition)
                self.assertEqual(definition["digest"], digest("app-definition", definition["content"]))

    def test_a_hidden_component_keeps_every_required_reference(self):
        # Hiding is not removal: taking the hidden view out of its section or out of the layout is refused as before.
        self.refused("presentation must reach every view", lambda c: c["presentation"]["sections"][0].update(components=["total"]))
        self.refused("layout must name each view exactly once",
                     lambda c: c.update(default_layout=[p for p in c["default_layout"] if p["view_id"] != "count"]))
        # The list names views of this definition only, and nothing else carries it.
        self.refused("unknown hidden component", lambda c: c["presentation"].update(hidden=["missing"]))
        for value in (["https://example.invalid"], [uid_text()], [{"view_id": "count"}], "count", ["Count"]):
            self.refused("schema:", lambda c, value=value: c["presentation"].update(hidden=value))
        self.refused("schema:", lambda c: c["presentation"]["sections"][0].update(hidden=True))
        self.refused("schema:", lambda c: c["presentation"]["actions"][0].update(hidden=True))
        self.refused("schema:", lambda c: c["views"][2].update(hidden=True))
        self.refused("schema:", lambda c: c.update(hidden=["count"]))

    def test_what_stays_on_the_page_still_works(self):
        # Something is shown.
        self.refused("presentation must show a component", lambda c: c["presentation"].update(hidden=["count", "ledger", "total"]))
        # Every button opens a shown view, whatever its behavior.
        self.refused("hidden component is an action target", lambda c: c["presentation"].update(hidden=["add"]))
        self.refused("hidden component is an action target", lambda c: c["presentation"].update(hidden=["ledger"]))
        # Every record filter narrows a shown view; one shown target is enough (the specimen's filter).
        self.refused("record filter has no visible target", lambda c: c["record_filters"][0].update(targets=["count"]))
        # One list has one encoding.
        self.refused("hidden components out of order", lambda c: c["presentation"].update(hidden=["total", "count"]))
        self.refused("schema:", lambda c: c["presentation"].update(hidden=[]))
        self.refused("schema:", lambda c: c["presentation"].update(hidden=["count", "count"]))
        validate(self.edited(lambda c: c["presentation"].update(hidden=["count", "total"])))
        # A form can be hidden once no button opens it: it is placed like any other view, and its command is unchanged.
        def hide_form(c):
            c["presentation"]["actions"] = [c["presentation"]["actions"][1]]
            c["presentation"]["sections"][1]["components"] = ["ledger", "add"]
            c["presentation"]["hidden"] = ["add"]
        hidden_form = self.edited(hide_form)
        validate(hidden_form)
        validate(hidden_form, new_content=True)
        self.assertEqual(hidden_form["content"]["commands"], self.specimen()["content"]["commands"])
        # Without sections the page is every view: all but one may be hidden once no button targets them.
        def flat(c, hidden):
            c["presentation"].pop("sections")
            c["presentation"]["actions"] = []
            c["presentation"]["hidden"] = hidden
        validate(self.edited(lambda c: flat(c, ["add", "count", "total"])))
        self.refused("presentation must show a component", lambda c: flat(c, ["add", "count", "ledger", "total"]))
        self.refused("record filter has no visible target", lambda c: flat(c, ["add", "count", "ledger"]))


def uid_text():
    return "00000000-0000-4000-8000-000000000001"

