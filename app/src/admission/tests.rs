//! APP-010 admission against the locked contract edition impl-2026-10-29.2 and
//! the edition impl-2026-10-28.1 it retains (ADR-009 D9.6). Every expected byte
//! string, digest and verdict here is locked in
//! `contracts/implementation-lock.json` or was produced by the Python reference
//! (`contracts/validate.py` on Python 3.11.0) from the same input.
use super::admit_record_components_receipt;
use super::canonical::{decode, encode, MAX_DOCUMENT_BYTES};
use super::digest::{self, digest, DOMAINS};
use super::validate::{
    admit_definition, admit_new_definition, admit_problem, check_exact_rational, exact_rational,
    AdmittedDefinition, MAX_DEFINITION_BYTES, PROBLEM_CODES, RECORD_KINDS, RENDERERS,
};
use super::AdmissionError::{self, *};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

const LOCK: &str = include_str!("../../../contracts/implementation-lock.json");
/// Every locked `contracts/fixtures/**/*.json` specimen and vector artifact:
/// edition three's specimen, the retained editions three, two and one, and the
/// current bundles and vectors (edition two's, unchanged by editions three and
/// four). The prebuilt library (`contracts/fixtures/library/`, edition four) is
/// locked too but is operator seed data, admitted by
/// `storage::queries::every_library_definition_is_admitted_and_in_the_sidecar`.
/// `stored/` holds edition four's stored-data vectors (documents admitted
/// before a later rule, which keep their verdict).
// One line per embed: the managed source bundle's scan reads each embed macro
// and its quoted path on one line.
#[rustfmt::skip]
const FIXTURES: [(&str, &str); 65] = [
    (
        "contracts/fixtures/impl-2026-12-03.1/canonical-vectors.json",
        include_str!("../../../contracts/fixtures/impl-2026-12-03.1/canonical-vectors.json"),
    ),
    (
        "contracts/fixtures/impl-2026-12-03.1/command-recovery.json",
        include_str!("../../../contracts/fixtures/impl-2026-12-03.1/command-recovery.json"),
    ),
    (
        "contracts/fixtures/impl-2026-12-03.1/keyed-review.json",
        include_str!("../../../contracts/fixtures/impl-2026-12-03.1/keyed-review.json"),
    ),
    (
        "contracts/fixtures/impl-2026-12-03.1/locked-entry.json",
        include_str!("../../../contracts/fixtures/impl-2026-12-03.1/locked-entry.json"),
    ),
    (
        "contracts/fixtures/impl-2026-12-03.1/negative-vectors.json",
        include_str!("../../../contracts/fixtures/impl-2026-12-03.1/negative-vectors.json"),
    ),
    (
        "contracts/fixtures/impl-2026-12-03.1/northstar.json",
        include_str!("../../../contracts/fixtures/impl-2026-12-03.1/northstar.json"),
    ),
    (
        "contracts/fixtures/impl-2026-12-03.1/participation.json",
        include_str!("../../../contracts/fixtures/impl-2026-12-03.1/participation.json"),
    ),
    (
        "contracts/fixtures/impl-2026-12-03.1/shared-v1/query-receipt.json",
        include_str!("../../../contracts/fixtures/impl-2026-12-03.1/shared-v1/query-receipt.json"),
    ),
    (
        "contracts/fixtures/impl-2026-12-03.1/spend-review.json",
        include_str!("../../../contracts/fixtures/impl-2026-12-03.1/spend-review.json"),
    ),
    (
        "contracts/fixtures/impl-2026-12-03.1/stored/expense-claims-d70710d3.json",
        include_str!("../../../contracts/fixtures/impl-2026-12-03.1/stored/expense-claims-d70710d3.json"),
    ),
    (
        "contracts/fixtures/component-visibility.json",
        include_str!("../../../contracts/fixtures/component-visibility.json"),
    ),
    (
        "contracts/fixtures/impl-2026-12-02.1/canonical-vectors.json",
        include_str!("../../../contracts/fixtures/impl-2026-12-02.1/canonical-vectors.json"),
    ),
    (
        "contracts/fixtures/impl-2026-12-02.1/command-recovery.json",
        include_str!("../../../contracts/fixtures/impl-2026-12-02.1/command-recovery.json"),
    ),
    (
        "contracts/fixtures/impl-2026-12-02.1/locked-entry.json",
        include_str!("../../../contracts/fixtures/impl-2026-12-02.1/locked-entry.json"),
    ),
    (
        "contracts/fixtures/impl-2026-12-02.1/negative-vectors.json",
        include_str!("../../../contracts/fixtures/impl-2026-12-02.1/negative-vectors.json"),
    ),
    (
        "contracts/fixtures/impl-2026-12-02.1/northstar.json",
        include_str!("../../../contracts/fixtures/impl-2026-12-02.1/northstar.json"),
    ),
    (
        "contracts/fixtures/impl-2026-12-02.1/participation.json",
        include_str!("../../../contracts/fixtures/impl-2026-12-02.1/participation.json"),
    ),
    (
        "contracts/fixtures/impl-2026-12-02.1/spend-review.json",
        include_str!("../../../contracts/fixtures/impl-2026-12-02.1/spend-review.json"),
    ),
    (
        "contracts/fixtures/impl-2026-12-02.1/shared-v1/query-receipt.json",
        include_str!("../../../contracts/fixtures/impl-2026-12-02.1/shared-v1/query-receipt.json"),
    ),
    (
        "contracts/fixtures/impl-2026-12-02.1/stored/expense-claims-d70710d3.json",
        include_str!("../../../contracts/fixtures/impl-2026-12-02.1/stored/expense-claims-d70710d3.json"),
    ),
    (
        "contracts/fixtures/keyed-review.json",
        include_str!("../../../contracts/fixtures/keyed-review.json"),
    ),
    (
        "contracts/fixtures/impl-2026-11-14.2/canonical-vectors.json",
        include_str!("../../../contracts/fixtures/impl-2026-11-14.2/canonical-vectors.json"),
    ),
    (
        "contracts/fixtures/impl-2026-11-14.2/command-recovery.json",
        include_str!("../../../contracts/fixtures/impl-2026-11-14.2/command-recovery.json"),
    ),
    (
        "contracts/fixtures/impl-2026-11-14.2/negative-vectors.json",
        include_str!("../../../contracts/fixtures/impl-2026-11-14.2/negative-vectors.json"),
    ),
    (
        "contracts/fixtures/impl-2026-11-14.2/northstar.json",
        include_str!("../../../contracts/fixtures/impl-2026-11-14.2/northstar.json"),
    ),
    (
        "contracts/fixtures/impl-2026-11-14.2/participation.json",
        include_str!("../../../contracts/fixtures/impl-2026-11-14.2/participation.json"),
    ),
    (
        "contracts/fixtures/impl-2026-11-14.2/spend-review.json",
        include_str!("../../../contracts/fixtures/impl-2026-11-14.2/spend-review.json"),
    ),
    (
        "contracts/fixtures/impl-2026-11-14.2/shared-v1/query-receipt.json",
        include_str!("../../../contracts/fixtures/impl-2026-11-14.2/shared-v1/query-receipt.json"),
    ),
    (
        "contracts/fixtures/impl-2026-11-14.2/stored/expense-claims-d70710d3.json",
        include_str!("../../../contracts/fixtures/impl-2026-11-14.2/stored/expense-claims-d70710d3.json"),
    ),
    (
        "contracts/fixtures/locked-entry.json",
        include_str!("../../../contracts/fixtures/locked-entry.json"),
    ),
    (
        "contracts/fixtures/impl-2026-11-14.1/canonical-vectors.json",
        include_str!("../../../contracts/fixtures/impl-2026-11-14.1/canonical-vectors.json"),
    ),
    (
        "contracts/fixtures/impl-2026-11-14.1/command-recovery.json",
        include_str!("../../../contracts/fixtures/impl-2026-11-14.1/command-recovery.json"),
    ),
    (
        "contracts/fixtures/impl-2026-11-14.1/negative-vectors.json",
        include_str!("../../../contracts/fixtures/impl-2026-11-14.1/negative-vectors.json"),
    ),
    (
        "contracts/fixtures/impl-2026-11-14.1/northstar.json",
        include_str!("../../../contracts/fixtures/impl-2026-11-14.1/northstar.json"),
    ),
    (
        "contracts/fixtures/impl-2026-11-14.1/spend-review.json",
        include_str!("../../../contracts/fixtures/impl-2026-11-14.1/spend-review.json"),
    ),
    (
        "contracts/fixtures/impl-2026-11-14.1/shared-v1/query-receipt.json",
        include_str!("../../../contracts/fixtures/impl-2026-11-14.1/shared-v1/query-receipt.json"),
    ),
    (
        "contracts/fixtures/impl-2026-11-14.1/stored/expense-claims-d70710d3.json",
        include_str!("../../../contracts/fixtures/impl-2026-11-14.1/stored/expense-claims-d70710d3.json"),
    ),
    (
        "contracts/fixtures/participation.json",
        include_str!("../../../contracts/fixtures/participation.json"),
    ),
    (
        "contracts/fixtures/impl-2026-11-01.2/canonical-vectors.json",
        include_str!("../../../contracts/fixtures/impl-2026-11-01.2/canonical-vectors.json"),
    ),
    (
        "contracts/fixtures/impl-2026-11-01.2/command-recovery.json",
        include_str!("../../../contracts/fixtures/impl-2026-11-01.2/command-recovery.json"),
    ),
    (
        "contracts/fixtures/impl-2026-11-01.2/negative-vectors.json",
        include_str!("../../../contracts/fixtures/impl-2026-11-01.2/negative-vectors.json"),
    ),
    (
        "contracts/fixtures/impl-2026-11-01.2/northstar.json",
        include_str!("../../../contracts/fixtures/impl-2026-11-01.2/northstar.json"),
    ),
    (
        "contracts/fixtures/impl-2026-11-01.2/spend-review.json",
        include_str!("../../../contracts/fixtures/impl-2026-11-01.2/spend-review.json"),
    ),
    (
        "contracts/fixtures/impl-2026-11-01.2/shared-v1/query-receipt.json",
        include_str!("../../../contracts/fixtures/impl-2026-11-01.2/shared-v1/query-receipt.json"),
    ),
    (
        "contracts/fixtures/impl-2026-11-01.2/stored/expense-claims-d70710d3.json",
        include_str!("../../../contracts/fixtures/impl-2026-11-01.2/stored/expense-claims-d70710d3.json"),
    ),
    (
        "contracts/fixtures/shared-v1/query-receipt.json",
        include_str!("../../../contracts/fixtures/shared-v1/query-receipt.json"),
    ),
    (
        "contracts/fixtures/stored/expense-claims-d70710d3.json",
        include_str!("../../../contracts/fixtures/stored/expense-claims-d70710d3.json"),
    ),
    (
        "contracts/fixtures/command-recovery.json",
        include_str!("../../../contracts/fixtures/command-recovery.json"),
    ),
    (
        "contracts/fixtures/impl-2026-10-29.3/canonical-vectors.json",
        include_str!("../../../contracts/fixtures/impl-2026-10-29.3/canonical-vectors.json"),
    ),
    (
        "contracts/fixtures/impl-2026-10-29.3/command-recovery.json",
        include_str!("../../../contracts/fixtures/impl-2026-10-29.3/command-recovery.json"),
    ),
    (
        "contracts/fixtures/impl-2026-10-29.3/negative-vectors.json",
        include_str!("../../../contracts/fixtures/impl-2026-10-29.3/negative-vectors.json"),
    ),
    (
        "contracts/fixtures/impl-2026-10-29.3/northstar.json",
        include_str!("../../../contracts/fixtures/impl-2026-10-29.3/northstar.json"),
    ),
    (
        "contracts/fixtures/impl-2026-10-29.3/spend-review.json",
        include_str!("../../../contracts/fixtures/impl-2026-10-29.3/spend-review.json"),
    ),
    (
        "contracts/fixtures/impl-2026-10-29.2/canonical-vectors.json",
        include_str!("../../../contracts/fixtures/impl-2026-10-29.2/canonical-vectors.json"),
    ),
    (
        "contracts/fixtures/impl-2026-10-29.2/negative-vectors.json",
        include_str!("../../../contracts/fixtures/impl-2026-10-29.2/negative-vectors.json"),
    ),
    (
        "contracts/fixtures/impl-2026-10-29.2/northstar.json",
        include_str!("../../../contracts/fixtures/impl-2026-10-29.2/northstar.json"),
    ),
    (
        "contracts/fixtures/impl-2026-10-29.2/spend-review.json",
        include_str!("../../../contracts/fixtures/impl-2026-10-29.2/spend-review.json"),
    ),
    (
        "contracts/fixtures/impl-2026-10-28.1/canonical-vectors.json",
        include_str!("../../../contracts/fixtures/impl-2026-10-28.1/canonical-vectors.json"),
    ),
    (
        "contracts/fixtures/impl-2026-10-28.1/negative-vectors.json",
        include_str!("../../../contracts/fixtures/impl-2026-10-28.1/negative-vectors.json"),
    ),
    (
        "contracts/fixtures/impl-2026-10-28.1/northstar.json",
        include_str!("../../../contracts/fixtures/impl-2026-10-28.1/northstar.json"),
    ),
    (
        "contracts/fixtures/impl-2026-10-28.1/spend-review.json",
        include_str!("../../../contracts/fixtures/impl-2026-10-28.1/spend-review.json"),
    ),
    (
        "contracts/fixtures/canonical-vectors.json",
        include_str!("../../../contracts/fixtures/canonical-vectors.json"),
    ),
    (
        "contracts/fixtures/negative-vectors.json",
        include_str!("../../../contracts/fixtures/negative-vectors.json"),
    ),
    (
        "contracts/fixtures/northstar.json",
        include_str!("../../../contracts/fixtures/northstar.json"),
    ),
    (
        "contracts/fixtures/spend-review.json",
        include_str!("../../../contracts/fixtures/spend-review.json"),
    ),
];

/// Raw input, canonical bytes and `forma:result:v1` digest from validate.py
/// `loads` -> `canonical` -> `digest("result", ...)`.
const PYTHON_DECODED: [(&[u8], &[u8], &str); 13] = [
    (
        b"-0",
        b"0",
        "sha256:60a429cf9ea639c44a6ff1a91b7cba31e1387f9604a4d2137b72d716c1ba14ba",
    ),
    (
        br#"{"a":-0}"#,
        br#"{"a":0}"#,
        "sha256:7f2efea68844b3dcde5b6bef8fcb15704968aca21492a9354bbeb19e6aea694f",
    ),
    (
        b" \t\n\r{ \"b\" : \"\\u00e9\\/x\" , \"a\" : [ ] }\r\n",
        "{\"a\":[],\"b\":\"\u{e9}/x\"}".as_bytes(),
        "sha256:f45485548a3596d0490cca3686092faf8bfd17a0dc463a5110609deb10cd41b0",
    ),
    (
        b"[1,\"\\u0000\\u001f\\u007f\\u2028\\u2029\"]",
        "[1,\"\\u0000\\u001f\u{7f}\u{2028}\u{2029}\"]".as_bytes(),
        "sha256:45364588df7c68382106e7cf6aed83046a95bb6ef1bf24a4557af98c07b474c9",
    ),
    (
        b"{\"a\":\"\\uD83D\\uDE00\"}",
        "{\"a\":\"\u{1f600}\"}".as_bytes(),
        "sha256:75d437b526b84af7fa384c894324ef1a0667e7925eab150f5d45a62798055396",
    ),
    (
        br#""\b\f\n\r\t\"\\""#,
        br#""\b\f\n\r\t\"\\""#,
        "sha256:99f18ebb9d41ddc9d6d7c553b4f711f0af8b598f13995ce1c91e2ecc1637ae93",
    ),
    (
        b"-9007199254740991",
        b"-9007199254740991",
        "sha256:738a523248b4b9888842fda4833bdc607d770280ec13cfb4568b5c1377212024",
    ),
    (
        "\"\u{7f}\u{2028}\u{e9}\"".as_bytes(),
        "\"\u{7f}\u{2028}\u{e9}\"".as_bytes(),
        "sha256:7d39cb21feeaca0ecbc103e8ae72a8bf2f0c8e3785b43cb2495315899e48149b",
    ),
    (
        b"\"\\u00E9\"",
        "\"\u{e9}\"".as_bytes(),
        "sha256:1443c8fa6a5ae9ac6f2998abb705d3988a7346d84e4ebc56ae34ed0a1e2c75de",
    ),
    (
        br#""\/""#,
        br#""/""#,
        "sha256:082e12e30e3b8ecb5c8e294e1041d3218727e881eedf2067379558b305065f3b",
    ),
    (
        br#"{"a":{"b":{"c":[true,false,null]}}}"#,
        br#"{"a":{"b":{"c":[true,false,null]}}}"#,
        "sha256:5db119106ed254be30677443804e77a63416003a278557ca65f9c0c05bd399da",
    ),
    (
        b"[]",
        b"[]",
        "sha256:c5ddb58161fec738e5c78533fee005fa7a9e6f6c64808dc5ff5b2b77ff39156d",
    ),
    (
        b"\"\"",
        b"\"\"",
        "sha256:d49bf9a61361709ce8254950e0f687a780e62e9c54a2cbc77667800b2f2df8c4",
    ),
];

/// Inputs validate.py `loads` refuses: duplicate keys, floats, non-finite and
/// unsafe numbers, invalid keys, lone surrogates, malformed UTF-8 and syntax.
const PYTHON_REFUSED: [&[u8]; 55] = [
    br#"{"a":1,"a":2}"#,
    b"{\"a\":1,\"\\u0061\":2}",
    br#"{"a":1.0}"#,
    br#"{"a":1e2}"#,
    br#"{"a":1E2}"#,
    br#"{"a":-0.0}"#,
    br#"{"a":0e0}"#,
    br#"{"a":NaN}"#,
    br#"{"a":Infinity}"#,
    br#"{"a":-Infinity}"#,
    br#"{"a":9007199254740992}"#,
    br#"{"a":-9007199254740992}"#,
    br#"{"a":18446744073709551616}"#,
    "{\"\u{e9}\":1}".as_bytes(),
    br#"{"A":1}"#,
    br#"{"_a":1}"#,
    br#"{"1a":1}"#,
    br#"{"":1}"#,
    br#"{"a-b":1}"#,
    br#"{"a":"\ud800"}"#,
    br#"{"a":"\udc00"}"#,
    b"{\"a\":\"\\ud800\\u0041\"}",
    b"{} {}",
    b"{}x",
    b"\"\x01\"",
    b"{\"a\":\"\t\"}",
    b"{\"a\":\"\n\"}",
    b"\xff",
    b"\"\xc0\xaf\"",
    b"\"\xed\xa0\x80\"",
    b"\xef\xbb\xbf{}",
    b"",
    b"   ",
    b"01",
    b"-01",
    b"+1",
    b".5",
    b"1.",
    b"-",
    b"{'a':1}",
    b"[1,]",
    br#"{"a":1,}"#,
    b"/*x*/{}",
    br#""\x""#,
    br#""\u12""#,
    b"tru",
    b"nulls",
    b"1 2",
    b"[1 2]",
    br#"{"a" 1}"#,
    br#"{"a":}"#,
    b"{,}",
    b"[,1]",
    b"[",
    b"\"open",
];

/// `{}` in every registered domain. The first ten are frozen validate.py
/// vectors; the additive shared-receipt domain uses the same independent hash recipe.
const DOMAIN_DIGESTS: [(&str, &str); 11] = [
    (
        "forma:app-definition:v1",
        "sha256:084dfaff00f2bb828c01a6262d2fa4e3d1cb8178151511976d85c73868b2ed3b",
    ),
    (
        "forma:input-contract:v1",
        "sha256:b5fb8b656f511b895faac99c14d8253ef1398df8a6b61c20f31a5e12e84497dc",
    ),
    (
        "forma:record-schema:v1",
        "sha256:69c5f29562247798337dcb86e0ec44493c5a5c6f1ffe7f2bd8a8da1c87673911",
    ),
    (
        "forma:query:v1",
        "sha256:369c7411b19d745c2d02627f52db49bd2f7a9346565272b5a3edb37613463e22",
    ),
    (
        "forma:query-receipt:v1",
        "sha256:f2aefe4425b566e5af1d536b0554e9073b212717cd341e6ce933afe4bf3b3b31",
    ),
    (
        "forma:command-payload:v1",
        "sha256:d8d7d202bb24bafc0893966873614c741623de7e35c7433ca523bdf8182e3e1b",
    ),
    (
        "forma:source-binding:v1",
        "sha256:dfa8446eead07cca96294e581e60a1b3f998514714b8a00c9634e5856887fb6e",
    ),
    (
        "forma:result:v1",
        "sha256:e64268741d1dcc2933132abf459c5f66d635773d21489a604aa7affda1fd5e40",
    ),
    (
        "forma:normalized-rows:v1",
        "sha256:88d78f5aefbf22c671780bc9b8b33a3c4056cf1530ad15133af4fcc77ad919ae",
    ),
    (
        "forma:job-payload:v1",
        "sha256:6543802750686a3a2c6de5e84c01ecd2f73199bcf17c36315f968478fae2eb44",
    ),
    (
        "forma:shared-query-receipt:v1",
        "sha256:c98346dd1c9e7d5b3b3a44103c14ec8a7f1e9139bf15dd32b23283252ae05a41",
    ),
];

/// Every registered value type, literal, operator and renderer kind in one
/// definition content; validate.py admits it with [`RICH_DIGEST`].
const RICH_CONTENT: &str = r#"{
  "title": "Every registered shape",
  "description": "Synthetic admission coverage; free text such as <b>bold</b>; SELECT 1; https://example.invalid/x stays data.",
  "inputs": [
    {"id":"events","contract_id":"events_v1","contract_version":1,"kind":"source","fields":[{"id":"time","value_type":{"type":"timestamp"},"nullable":false},{"id":"destination","value_type":{"type":"text"},"nullable":false},{"id":"bytes","value_type":{"type":"integer","unit":"byte"},"nullable":false},{"id":"cost","value_type":{"type":"decimal","unit":"usd","scale":2},"nullable":false},{"id":"amount","value_type":{"type":"money","currency":"USD","minor_unit_exponent":2},"nullable":false},{"id":"region","value_type":{"type":"enum","values":["east","west"]},"nullable":false},{"id":"related","value_type":{"type":"reference","target_input":"inventory"},"nullable":false},{"id":"day","value_type":{"type":"date"},"nullable":false},{"id":"flagged","value_type":{"type":"boolean"},"nullable":true}]},
    {"id":"inventory","contract_id":"inventory_v1","contract_version":1,"kind":"source","fields":[{"id":"address","value_type":{"type":"text"},"nullable":false},{"id":"label","value_type":{"type":"text"},"nullable":false}]},
    {"id":"decisions","contract_id":"decisions_v1","contract_version":1,"kind":"records","fields":[{"id":"status","value_type":{"type":"enum","values":["needs_context","reviewed"]},"nullable":false},{"id":"note","value_type":{"type":"text"},"nullable":false}]}
  ],
  "views": [
    {"id":"total","kind":"summary","renderer_version":1,"title":"Total","query":{"operator_version":1,"inputs":["events"],"operations":[{"type":"filter","field":{"input_id":"events","field_id":"flagged"},"comparison":"eq","value":{"type":"boolean","value":true}},{"type":"aggregate","group_by":[{"input_id":"events","field_id":"region"}],"measures":[{"id":"total_bytes","operation":"sum","field":{"input_id":"events","field_id":"bytes"}},{"id":"rows","operation":"count","field":{"input_id":"events","field_id":"destination"}}]},{"type":"ratio","numerator":"total_bytes","denominator":{"type":"measure","id":"rows"},"output_field":"bytes_per_row","output_unit":"byte","zero_denominator":"error","rounding":"exact_rational"},{"type":"sort","fields":[{"field":{"input_id":"events","field_id":"region"},"direction":"asc"}],"stable_tiebreak":{"input_id":"events","field_id":"region"}},{"type":"limit","rows":500}],"null_policy":"unknown","window":{"start":"2026-10-01T00:00:00Z","end":"2026-11-01T00:00:00Z","bounds":"half_open"}}},
    {"id":"destinations","kind":"table","renderer_version":1,"title":"Destinations","query":{"operator_version":1,"inputs":["events","inventory"],"operations":[{"type":"lookup","left":{"input_id":"events","field_id":"destination"},"right":{"input_id":"inventory","field_id":"address"},"rule":"cidr_exact_then_longest","cardinality":"at_most_one"},{"type":"project","fields":[{"input_id":"events","field_id":"destination"},{"input_id":"events","field_id":"bytes"}]},{"type":"filter","field":{"input_id":"events","field_id":"region"},"comparison":"eq","value":{"type":"enum","value":"east"}},{"type":"filter","field":{"input_id":"events","field_id":"day"},"comparison":"gte","value":{"type":"date","value":"2024-02-29"}},{"type":"filter","field":{"input_id":"events","field_id":"time"},"comparison":"lt","value":{"type":"timestamp","value":"2026-10-28T23:59:59Z"}},{"type":"filter","field":{"input_id":"events","field_id":"cost"},"comparison":"gte","value":{"type":"decimal","coefficient":"12345","scale":2,"unit":"usd"}},{"type":"filter","field":{"input_id":"events","field_id":"amount"},"comparison":"gte","value":{"type":"money","minor_units":"20000","currency":"USD","minor_unit_exponent":2}},{"type":"filter","field":{"input_id":"events","field_id":"destination"},"comparison":"ne","value":{"type":"text","value":"<script>alert(1)</script>; DROP TABLE x; ../../etc/passwd"}}],"null_policy":"unknown"}},
    {"id":"timeline","kind":"timeline","renderer_version":1,"title":"Timeline","query":{"operator_version":1,"inputs":["events"],"operations":[{"type":"time_bucket","field":{"input_id":"events","field_id":"time"},"seconds":3600,"timezone":"UTC","output_field":"hour"},{"type":"aggregate","group_by":[],"measures":[{"id":"hourly_bytes","operation":"max","field":{"input_id":"events","field_id":"bytes"}}]},{"type":"ratio","numerator":"hourly_bytes","denominator":{"type":"constant","value":"1024","unit":"byte"},"output_field":"hourly_kib","output_unit":"kib","zero_denominator":"error","rounding":"exact_rational"}],"null_policy":"unknown"}},
    {"id":"related","kind":"detail","renderer_version":1,"title":"Related","query":{"operator_version":1,"inputs":["events"],"operations":[{"type":"filter","field":{"input_id":"events","field_id":"related"},"comparison":"eq","value":{"type":"reference","input_id":"inventory","record_id":"00000000-0000-7000-a000-000000000001"}},{"type":"filter","field":{"input_id":"events","field_id":"bytes"},"comparison":"gt","value":{"type":"integer","value":"-5","unit":"byte"}},{"type":"filter","field":{"input_id":"events","field_id":"flagged"},"comparison":"ne","value":{"type":"null"}},{"type":"project","fields":[{"input_id":"events","field_id":"related"}]}],"null_policy":"unknown"}},
    {"id":"spend","kind":"chart","renderer_version":1,"title":"Spend","query":{"operator_version":1,"inputs":["events"],"operations":[{"type":"aggregate","group_by":[{"input_id":"events","field_id":"day"}],"measures":[{"id":"spend","operation":"sum","field":{"input_id":"events","field_id":"amount"}},{"id":"cheapest","operation":"min","field":{"input_id":"events","field_id":"cost"}}]}],"null_policy":"unknown"}},
    {"id":"regions","kind":"filter","renderer_version":1,"title":"Regions","query":{"operator_version":1,"inputs":["events"],"operations":[{"type":"project","fields":[{"input_id":"events","field_id":"region"}]}],"null_policy":"unknown"}},
    {"id":"record","kind":"form","renderer_version":1,"title":"Record decision","command_id":"record_decision"},
    {"id":"caution","kind":"note","renderer_version":1,"title":"Caution","text":"An unmatched destination does not establish compromise."},
    {"id":"status","kind":"status","renderer_version":1,"title":"Status","query":{"operator_version":1,"inputs":["decisions"],"operations":[{"type":"project","fields":[{"input_id":"decisions","field_id":"status"}]},{"type":"filter","field":{"input_id":"decisions","field_id":"status"},"comparison":"eq","value":{"type":"enum","value":"reviewed"}}],"null_policy":"unknown"}}
  ],
  "record_schemas": [
    {"id":"decision","version":1,"fields":[{"id":"status","value_type":{"type":"enum","values":["needs_context","reviewed"]},"nullable":false},{"id":"note","value_type":{"type":"text"},"nullable":false}]},
    {"id":"observation","version":1,"fields":[{"id":"state","value_type":{"type":"enum","values":["open","noted"]},"nullable":false},{"id":"note","value_type":{"type":"text"},"nullable":true}]}
  ],
  "commands": [
    {"id":"record_decision","record_schema_id":"decision","operation":"create","writable_fields":["status","note"],"transitions":[{"field_id":"status","from":"needs_context","to":"reviewed"}]},
    {"id":"annotate","record_schema_id":"observation","operation":"update","writable_fields":["state","note"],"transitions":[{"field_id":"state","from":"open","to":"noted"}]}
  ],
  "links": [
    {"from_view":"total","to_view":"destinations","input_id":"events"}
  ],
  "default_layout": [
    {"view_id":"total","column":0,"row":0,"width":6},
    {"view_id":"destinations","column":6,"row":0,"width":6},
    {"view_id":"timeline","column":0,"row":1,"width":12},
    {"view_id":"related","column":0,"row":2,"width":4},
    {"view_id":"spend","column":4,"row":2,"width":4},
    {"view_id":"regions","column":8,"row":2,"width":4},
    {"view_id":"record","column":0,"row":3,"width":6},
    {"view_id":"caution","column":6,"row":3,"width":6},
    {"view_id":"status","column":11,"row":100,"width":1}
  ]
}"#;
const RICH_DIGEST: &str = "sha256:2adf02a6f2bcd16942282fc159b0713fe0f7b9e3c81ff3c4dcc31f317ce50043";

/// One change to the rich definition (JSON pointer, replacement or `None` to
/// remove, content digest recomputed), the Rust code it must produce (`""` when
/// admitted) and validate.py's own message for its reference rules. validate.py
/// refused every coded row (its schema step for rows without a message) and
/// admitted every `""` row.
#[rustfmt::skip]
const RULE_CASES: [(&str, Option<&str>, &str, &str); 120] = [
    ("/content/inputs/1/fields/1/id", Some(r#""llllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllll""#), "", ""),
    ("/content/views/1/query/operations/5/value/coefficient", Some(r#""10000000000000000000000000000000000000""#), "", ""),
    ("/content/views/1/query/operations/5/value/coefficient", Some(r#""-12345""#), "", ""),
    ("/content/views/1/query/operations/4/value/value", Some(r#""2024-02-29T00:00:00Z""#), "", ""),
    ("/content/views/2/query/operations/2/denominator/value", Some(r#""1""#), "", ""),
    ("/content/views/0/query/operations/4/rows", Some(r#"1"#), "", ""),
    ("/content/inputs/0/fields/3/value_type/scale", Some(r#"18"#), "encoding", "filter value type/unit mismatch"),
    ("/content/inputs/1/fields/1/id", Some(r#""lllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllll""#), "encoding", ""),
    ("/revision_id", Some(r#""00000000-0000-4000-8000-00000000006A""#), "encoding", ""),
    ("/revision_id", Some(r#""00000000-0000-1000-8000-000000000067""#), "encoding", ""),
    ("/organization_id", Some(r#""00000000-0000-4000-c000-000000000064""#), "encoding", ""),
    ("/digest", Some(r#""sha256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA""#), "encoding", ""),
    ("/kind", Some(r#""publication""#), "encoding", ""),
    ("/schema_version", Some(r#"2"#), "encoding", ""),
    ("/content/views/1/query/operations/5/value/coefficient", Some(r#""100000000000000000000000000000000000000""#), "encoding", ""),
    ("/content/views/1/query/operations/5/value/scale", Some(r#"19"#), "encoding", ""),
    ("/content/inputs/0/fields/4/value_type/minor_unit_exponent", Some(r#"3"#), "encoding", ""),
    ("/content/inputs/0/fields/4/value_type/currency", Some(r#""usd""#), "encoding", ""),
    ("/content/views/1/query/operations/4/value/value", Some(r#""2026-02-29T00:00:00Z""#), "encoding", ""),
    ("/content/views/1/query/operations/4/value/value", Some(r#""2026-10-28T24:00:00Z""#), "encoding", ""),
    ("/content/views/1/query/operations/4/value/value", Some(r#""2026-10-28T12:00:60Z""#), "encoding", ""),
    ("/content/views/1/query/operations/4/value/value", Some(r#""2026-10-28 12:00:00Z""#), "encoding", ""),
    ("/content/views/1/query/operations/3/value/value", Some(r#""0000-01-01""#), "encoding", ""),
    ("/content/views/1/query/operations/3/value/value", Some(r#""2026-04-31""#), "encoding", ""),
    ("/content/views/0/query/window/start", Some(r#""2026-13-01T00:00:00Z""#), "encoding", ""),
    ("/content/default_layout/2/width", Some(r#"0"#), "encoding", ""),
    ("/content/default_layout/2/width", Some(r#"13"#), "encoding", ""),
    ("/content/default_layout/0/column", Some(r#"12"#), "encoding", ""),
    ("/content/default_layout/0/row", Some(r#"101"#), "encoding", ""),
    ("/content/default_layout/0/row", Some(r#"-1"#), "encoding", ""),
    ("/content/views/2/query/operations/0/seconds", Some(r#"7200"#), "encoding", ""),
    ("/content/views/2/query/operations/0/timezone", Some(r#""America/New_York""#), "encoding", ""),
    ("/content/inputs/0/fields/0/nullable", Some(r#""no""#), "encoding", ""),
    ("/content/inputs/0/fields/0/nullable", Some(r#"0"#), "encoding", ""),
    ("/content/inputs/0/fields/5/value_type/values", Some(r#"["east","east"]"#), "encoding", ""),
    ("/content/inputs/0/fields/5/value_type/values", Some(r#"[]"#), "encoding", ""),
    ("/content/views/1/query/inputs", Some(r#"["events","events"]"#), "encoding", ""),
    ("/content/views/1/query/inputs", Some(r#"["events","inventory","a","b","c","d","e","f","g"]"#), "encoding", ""),
    ("/content/commands/0/writable_fields", Some(r#"["status","status"]"#), "encoding", ""),
    ("/content/views/0/query/operations/3/fields", Some(r#"[{"field":{"input_id":"events","field_id":"region"},"direction":"asc"},{"field":{"input_id":"events","field_id":"region"},"direction":"asc"},{"field":{"input_id":"events","field_id":"region"},"direction":"asc"},{"field":{"input_id":"events","field_id":"region"},"direction":"asc"},{"field":{"input_id":"events","field_id":"region"},"direction":"asc"}]"#), "encoding", ""),
    ("/content/views/0/query/operations/1/group_by", Some(r#"[{"input_id":"events","field_id":"region"},{"input_id":"events","field_id":"region"},{"input_id":"events","field_id":"region"},{"input_id":"events","field_id":"region"},{"input_id":"events","field_id":"region"}]"#), "encoding", ""),
    ("/content/views/0/query/operations/1/measures", Some(r#"[{"id":"m0","operation":"count","field":{"input_id":"events","field_id":"bytes"}},{"id":"m1","operation":"count","field":{"input_id":"events","field_id":"bytes"}},{"id":"m2","operation":"count","field":{"input_id":"events","field_id":"bytes"}},{"id":"m3","operation":"count","field":{"input_id":"events","field_id":"bytes"}},{"id":"m4","operation":"count","field":{"input_id":"events","field_id":"bytes"}},{"id":"m5","operation":"count","field":{"input_id":"events","field_id":"bytes"}},{"id":"m6","operation":"count","field":{"input_id":"events","field_id":"bytes"}},{"id":"m7","operation":"count","field":{"input_id":"events","field_id":"bytes"}},{"id":"m8","operation":"count","field":{"input_id":"events","field_id":"bytes"}}]"#), "encoding", ""),
    ("/content/views/2/query/operations/2/denominator/value", Some(r#""0""#), "encoding", ""),
    ("/content/views/2/query/operations/2/denominator/value", Some(r#""1111111111111111111""#), "encoding", ""),
    ("/content/views/2/query/operations/2/denominator", Some(r#"{"type":"field","id":"rows"}"#), "encoding", ""),
    ("/content/views/3/query/operations/1/value/value", Some(r#""-0""#), "encoding", ""),
    ("/content/views/3/query/operations/0/value/record_id", Some(r#""not-a-uuid""#), "encoding", ""),
    ("/content/views/0/query/operations/0/value/value", Some(r#""true""#), "encoding", ""),
    ("/content/views/0/query/operations/0/value", Some(r#"{"type":"float","value":"1.5"}"#), "encoding", ""),
    ("/content/inputs/0/kind", Some(r#""stream""#), "encoding", ""),
    ("/content/inputs/0/contract_version", Some(r#"2"#), "encoding", ""),
    ("/content/record_schemas/0/version", Some(r#"2"#), "encoding", ""),
    ("/content/commands/0/operation", Some(r#""delete""#), "encoding", ""),
    ("/content/views/0/query/null_policy", Some(r#""zero""#), "encoding", ""),
    ("/content/views/0/query/window/bounds", Some(r#""closed""#), "encoding", ""),
    ("/content/views/1/query/operations/0/cardinality", Some(r#""many""#), "encoding", ""),
    ("/content/views/0/query/operations/2/zero_denominator", Some(r#""zero""#), "encoding", ""),
    ("/content/views/0/query/operations/2/rounding", Some(r#""half_even""#), "encoding", ""),
    ("/content/views/0/query/operations/3/fields/0/direction", Some(r#""up""#), "encoding", ""),
    ("/content/views/0/query/operations/4/rows", Some(r#"501"#), "encoding", ""),
    ("/content/views/0/query/operations/4/rows", Some(r#"0"#), "encoding", ""),
    ("/content/inputs/0/fields/2/value_type/unit", Some(r#""bytes/s""#), "encoding", ""),
    ("/content/views", Some(r#"[]"#), "encoding", ""),
    ("/content/views/0/query/operations", Some(r#"[]"#), "encoding", ""),
    ("/content/views/0/title", Some(r#"null"#), "encoding", ""),
    ("/content/description", None, "encoding", ""),
    ("/content/views/0/renderer_version", Some(r#"true"#), "unregistered_renderer", ""),
    ("/content/views/0/query/operator_version", Some(r#""1""#), "unregistered_operator", ""),
    ("/content/views/0/query/operations/0/comparison", Some(r#""like""#), "unregistered_operator", ""),
    ("/content/views/0/query/operations/1/measures/0/operation", Some(r#""avg""#), "unregistered_operator", ""),
    ("/content/views/1/query/operations/0/rule", Some(r#""fuzzy""#), "unregistered_operator", ""),
    ("/content/links/0/weight", Some(r#"1"#), "unknown_field", ""),
    ("/content/inputs/0/fields/0/value_type", Some(r#"{"type":"timestamp","timezone":"UTC"}"#), "unknown_field", ""),
    ("/content/inputs/1/id", Some(r#""events""#), "encoding", "duplicate input id"),
    ("/content/inputs/0/fields/1/id", Some(r#""time""#), "encoding", "duplicate input field"),
    ("/content/record_schemas/1/id", Some(r#""decision""#), "encoding", "duplicate record schema"),
    ("/content/record_schemas/0/fields/1/id", Some(r#""status""#), "encoding", "duplicate record field"),
    ("/content/views/1/id", Some(r#""total""#), "encoding", "duplicate view id"),
    ("/content/commands/1/id", Some(r#""record_decision""#), "encoding", "duplicate command id"),
    ("/content/inputs/0/fields/6/value_type/target_input", Some(r#""nowhere""#), "encoding", "unknown reference target"),
    ("/content/record_schemas/1/fields/0/value_type", Some(r#"{"type":"reference","target_input":"nowhere"}"#), "encoding", "unknown reference target"),
    ("/content/commands/0/record_schema_id", Some(r#""nowhere""#), "encoding", "unknown record schema"),
    ("/content/commands/0/writable_fields/1", Some(r#""secret""#), "encoding", "unknown writable field"),
    ("/content/commands/0/transitions/0/field_id", Some(r#""note""#), "encoding", "transition requires enum field"),
    ("/content/commands/0/writable_fields", Some(r#"["note"]"#), "encoding", "transition field is not writable"),
    ("/content/commands/0/transitions/0/to", Some(r#""approved""#), "encoding", "unknown transition value"),
    ("/content/views/0/command_id", Some(r#""record_decision""#), "encoding", "only a form invokes a command"),
    ("/content/views/7/text", None, "encoding", "note requires literal text"),
    ("/content/views/7/query", Some(r#"{"operator_version":1,"inputs":["events"],"operations":[{"type":"project","fields":[{"input_id":"events","field_id":"bytes"}]}],"null_policy":"unknown"}"#), "encoding", "note requires literal text"),
    ("/content/views/0/text", Some(r#""x""#), "encoding", "literal text only belongs to notes"),
    ("/content/views/0/query", None, "encoding", "data view requires query"),
    ("/content/views/6/query", Some(r#"{"operator_version":1,"inputs":["events"],"operations":[{"type":"project","fields":[{"input_id":"events","field_id":"bytes"}]}],"null_policy":"unknown"}"#), "encoding", "form requires declared command without query"),
    ("/content/views/6/command_id", None, "encoding", "form requires declared command without query"),
    ("/content/views/6/command_id", Some(r#""annotate_all""#), "encoding", "form requires declared command without query"),
    ("/content/views/0/query/window/end", Some(r#""2026-10-01T00:00:00Z""#), "encoding", "time window must be increasing"),
    ("/content/views/0/query/window/end", Some(r#""2026-09-30T23:59:59Z""#), "encoding", "time window must be increasing"),
    ("/content/views/1/query/inputs", Some(r#"["events","ghost"]"#), "encoding", "query names unknown input"),
    ("/content/views/0/query/operations/0/field/input_id", Some(r#""inventory""#), "encoding", "field uses undeclared query input"),
    ("/content/views/5/query/operations/0/fields/0/field_id", Some(r#""ghost""#), "encoding", "unknown query field"),
    ("/content/views/3/query/operations/1/value/unit", Some(r#""kib""#), "encoding", "filter value type/unit mismatch"),
    ("/content/views/1/query/operations/5/value/scale", Some(r#"3"#), "encoding", "filter value type/unit mismatch"),
    ("/content/views/1/query/operations/5/value/unit", Some(r#""eur""#), "encoding", "filter value type/unit mismatch"),
    ("/content/views/1/query/operations/2/value/value", Some(r#""north""#), "encoding", "filter value type/unit mismatch"),
    ("/content/views/3/query/operations/0/value/input_id", Some(r#""events""#), "encoding", "filter value type/unit mismatch"),
    ("/content/views/1/query/operations/4/value", Some(r#"{"type":"null"}"#), "encoding", "filter value type/unit mismatch"),
    ("/content/views/1/query/operations/7/value", Some(r#"{"type":"boolean","value":false}"#), "encoding", "filter value type/unit mismatch"),
    ("/content/views/0/query/operations/1/measures/1/id", Some(r#""total_bytes""#), "encoding", "duplicate measure id"),
    ("/content/views/0/query/operations/2/output_field", Some(r#""rows""#), "encoding", "duplicate derived measure"),
    ("/content/views/2/query/operations/0/field/field_id", Some(r#""day""#), "encoding", "time bucket requires timestamp"),
    ("/content/views/1/query/operations/0/right", Some(r#"{"input_id":"events","field_id":"bytes"}"#), "encoding", "lookup type mismatch"),
    ("/content/views/1/query/operations/0/left", Some(r#"{"input_id":"events","field_id":"bytes"}"#), "encoding", "lookup type mismatch"),
    ("/content/views/1/query/operations/0", Some(r#"{"type":"lookup","left":{"input_id":"events","field_id":"bytes"},"right":{"input_id":"events","field_id":"bytes"},"rule":"cidr_exact_then_longest","cardinality":"at_most_one"}"#), "encoding", "CIDR requires text fields"),
    ("/content/views/0/query/operations/2/numerator", Some(r#""nothing""#), "encoding", "ratio requires prior declared numerator"),
    ("/content/views/0/query/operations/2/denominator/id", Some(r#""nothing""#), "encoding", "ratio requires prior declared denominator"),
    ("/content/views/4/query/operations/0/measures/0/field/field_id", Some(r#""day""#), "encoding", "sum requires numeric field"),
    ("/content/default_layout/8/view_id", Some(r#""total""#), "encoding", "duplicate layout view"),
    ("/content/default_layout/8/view_id", Some(r#""ghost""#), "encoding", "layout must name each view exactly once"),
    ("/content/default_layout/1/width", Some(r#"7"#), "encoding", "layout exceeds grid"),
    ("/content/links/0/to_view", Some(r#""ghost""#), "encoding", "unknown link target"),
    ("/content/links/0/input_id", Some(r#""ghost""#), "encoding", "unknown link target"),
];

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A locked fixture, after proving its embedded bytes are the ones the lock names.
fn locked(path: &str) -> Value {
    let lock: Value = serde_json::from_str(LOCK).unwrap();
    let (_, text) = FIXTURES
        .iter()
        .find(|(name, _)| *name == path)
        .unwrap_or_else(|| panic!("{path} is not embedded"));
    assert_eq!(
        lock["artifacts"][path],
        hex(&Sha256::digest(text.as_bytes())),
        "{path} differs from contracts/implementation-lock.json"
    );
    serde_json::from_str(text).unwrap()
}

fn bundle(name: &str) -> Value {
    locked(&format!("contracts/fixtures/{name}.json"))
}

fn northstar_definition() -> Value {
    bundle("northstar")["definition"].clone()
}

fn rich_definition() -> Value {
    let mut definition = json!({
        "kind": "app_definition",
        "schema_version": 1,
        "organization_id": "00000000-0000-4000-8000-000000000064",
        "app_id": "00000000-0000-4000-8000-000000000065",
        "revision_id": "00000000-0000-4000-8000-000000000067",
        "content": serde_json::from_str::<Value>(RICH_CONTENT).unwrap(),
        "digest": "",
    });
    rehash(&mut definition);
    definition
}

fn admit(definition: &Value) -> Result<AdmittedDefinition, AdmissionError> {
    admit_definition(&serde_json::to_vec(definition).unwrap())
}

/// The authoring verdict (validate.py `validate(.., new_content=True)`,
/// edition impl-2026-12-03.1).
fn admit_new(definition: &Value) -> Result<AdmittedDefinition, AdmissionError> {
    admit_new_definition(&serde_json::to_vec(definition).unwrap())
}

/// Keeps the submitted digest consistent so a test isolates another rule.
fn rehash(definition: &mut Value) {
    let canonical = encode(&definition["content"]).unwrap();
    definition["digest"] = json!(digest(digest::APP_DEFINITION, &canonical));
}

/// Replaces or inserts the member at a JSON pointer, or removes it for `None`.
fn set(document: &mut Value, pointer: &str, value: Option<Value>) {
    let (parent, last) = pointer.rsplit_once('/').unwrap();
    match (document.pointer_mut(parent), value) {
        (Some(Value::Object(map)), Some(value)) => {
            map.insert(last.to_owned(), value);
        }
        (Some(Value::Object(map)), None) => {
            map.remove(last).unwrap();
        }
        (Some(Value::Array(items)), Some(value)) => items[last.parse::<usize>().unwrap()] = value,
        _ => panic!("no member at {pointer}"),
    }
}

/// Applies one negative vector exactly as contracts/test_contracts.py does.
fn mutate(document: &mut Value, vector: &Value) {
    let path = vector["path"].as_array().unwrap();
    let (last, parents) = path.split_last().unwrap();
    let target = parents.iter().fold(document, |target, step| match step {
        Value::String(key) => &mut target[key.as_str()],
        step => &mut target[step.as_u64().unwrap() as usize],
    });
    match (last, vector.get("operation").and_then(Value::as_str)) {
        (Value::String(key), Some("remove")) => {
            target.as_object_mut().unwrap().remove(key);
        }
        (Value::String(key), _) => target[key.as_str()] = vector["value"].clone(),
        (index, _) => target[index.as_u64().unwrap() as usize] = vector["value"].clone(),
    }
}

/// Coded reasons for the negative vectors validate.py refuses at its schema step.
fn schema_vector(name: &str) -> (&'static str, &'static str) {
    match name {
        "model code is refused" => ("executable_content", "$.content.javascript"),
        "model grants are refused" => ("client_grant", "$.content.grants"),
        "model SQL is refused" => ("executable_content", "$.content.views[0].query.sql"),
        "unknown renderer refused" => ("unregistered_renderer", "$.content.views[0].kind"),
        "unknown operator refused" => (
            "unregistered_operator",
            "$.content.views[0].query.operations[0].type",
        ),
        // Edition one's vector sets schema version 2 on an edition-one document.
        // Edition two registers version 2, so the refusal now names the first
        // edition-two member the document lacks; the verdict is unchanged.
        "unknown version refused" => ("encoding", "$.content.inputs[0].coverage"),
        "unregistered schema version refused" => ("encoding", "$.schema_version"),
        "edition two input without coverage refused" | "unknown coverage refused" => {
            ("encoding", "$.content.inputs[0].coverage")
        }
        "client supplied window length refused" => (
            "unknown_field",
            "$.content.views[5].query.operations[1].denominator.minutes",
        ),
        "nonopaque entity identifier refused" => ("encoding", "$.app_id"),
        "concrete source in reusable input refused" => {
            ("unknown_field", "$.content.inputs[0].source_revision_id")
        }
        "unsafe exact money representation refused" => (
            "encoding",
            "$.content.views[1].query.operations[0].value.minor_units",
        ),
        "unsupported currency refused" => (
            "encoding",
            "$.content.views[1].query.operations[0].value.currency",
        ),
        "missing layout refused" => ("encoding", "$.content.default_layout"),
        "trailing newline identifier refused" => ("encoding", "$.content.views[0].id"),
        // Edition impl-2026-11-14.1 (APP-191): one encoding per meaning, each
        // member on its own shape.
        "record schema visibility shared refused"
        | "record schema unknown visibility refused"
        | "record schema visibility must be a word" => {
            ("encoding", "$.content.record_schemas[0].visibility")
        }
        "command reviewer_only false refused" | "command reviewer_only must be true" => {
            ("encoding", "$.content.commands[0].reviewer_only")
        }
        // Edition impl-2026-12-03.2 (APP-170): the presentation's `hidden` is
        // a bounded list of distinct IDs, and no other shape carries it.
        "empty hidden list refused" | "duplicate hidden component refused" => {
            ("encoding", "$.content.presentation.hidden")
        }
        "hidden member on a presentation section refused" => {
            ("unknown_field", "$.content.presentation.sections[0].hidden")
        }
        "hidden member on a view refused" => ("unknown_field", "$.content.views[2].hidden"),
        "visibility on a command refused" => ("unknown_field", "$.content.commands[0].visibility"),
        "reviewer_only on a record schema refused" => {
            ("unknown_field", "$.content.record_schemas[0].reviewer_only")
        }
        "visibility on an input contract refused" => {
            ("unknown_field", "$.content.inputs[0].visibility")
        }
        // Edition impl-2026-11-14.2 (ADR-020): bounds, the closed guard shape
        // outside `requires` (no `via`, no `now`), and the receipt's kinds.
        "empty one_per_creator refused" => {
            ("encoding", "$.content.record_schemas[1].one_per_creator")
        }
        "now in a query filter refused" => (
            "encoding",
            "$.content.views[1].query.operations[0].value.type",
        ),
        "now in a transition's when refused" => (
            "encoding",
            "$.content.commands[0].transitions[0].when.value.type",
        ),
        "now in an initial rule's when refused" => (
            "encoding",
            "$.content.commands[0].initial[0].when.value.type",
        ),
        "now in closed_when refused" => (
            "encoding",
            "$.content.views[1].records.closed_when.value.type",
        ),
        "via in a transition's when refused" => (
            "unknown_field",
            "$.content.commands[0].transitions[0].when.via",
        ),
        "via in closed_when refused" => (
            "unknown_field",
            "$.content.views[1].records.closed_when.via",
        ),
        "now offset_seconds zero refused" | "now offset_seconds beyond a week refused" => (
            "encoding",
            "$.content.commands[3].requires[1].value.offset_seconds",
        ),
        "empty requires refused" => ("encoding", "$.content.commands[3].requires"),
        "empty set_now refused" => ("encoding", "$.content.commands[2].set_now"),
        "countdown offset_seconds zero refused" => {
            ("encoding", "$.content.views[1].records.offset_seconds")
        }
        "group_by other than creator refused" => {
            ("encoding", "$.content.views[4].records.group_by")
        }
        "empty multi_enum value refused" | "multi_enum value with a duplicate refused" => {
            ("encoding", "$.content.commands[0].requires[0].value.values")
        }
        "record components receipt kind outside the registry refused" => {
            ("encoding", "$.record_components_receipt")
        }
        other => panic!("unclassified schema vector: {other}"),
    }
}

/// Vectors validate.py refuses in its reference rules (`_record_component`'s
/// member set per kind) that Rust admission refuses earlier, in its walk: each
/// kind's records configuration is a closed shape there. The verdict is the
/// same; the reported class is the walk's.
fn walk_vector(name: &str) -> Option<(&'static str, &'static str)> {
    match name {
        "countdown without timestamp_field refused" => Some((
            "encoding",
            "$.content.views[1].records.timestamp_field: required field missing",
        )),
        "group_by on a record summary refused" => {
            Some(("unknown_field", "$.content.views[3].records.group_by"))
        }
        _ => None,
    }
}

fn nested_arrays(depth: usize, inner: &str) -> Vec<u8> {
    format!("{}{inner}{}", "[".repeat(depth), "]".repeat(depth)).into_bytes()
}

/// The Northstar definition with `count` independent note views.
fn with_note_views(count: usize) -> Value {
    let mut definition = northstar_definition();
    definition["content"]["views"] = (0..count)
        .map(|i| json!({"id": format!("note_{i}"), "kind": "note", "renderer_version": 1, "title": "", "text": ""}))
        .collect();
    definition["content"]["default_layout"] = (0..count)
        .map(|i| json!({"view_id": format!("note_{i}"), "column": 0, "row": i, "width": 12}))
        .collect();
    rehash(&mut definition);
    definition
}

/// Twenty-four note views whose free text brings the canonical content to exactly
/// `target` bytes; four-byte characters show the bound counts bytes.
fn sized_definition(target: usize) -> Value {
    let mut definition = with_note_views(24);
    let mut remaining = target - encode(&definition["content"]).unwrap().len();
    for view in definition["content"]["views"].as_array_mut().unwrap() {
        for key in ["title", "text"] {
            let wide = (remaining / 4).min(2000);
            let narrow = (remaining - wide * 4).min(2000 - wide);
            remaining -= wide * 4 + narrow;
            view[key] = json!(format!(
                "{}{}",
                "\u{1f600}".repeat(wide),
                "y".repeat(narrow)
            ));
        }
    }
    assert_eq!(remaining, 0);
    rehash(&mut definition);
    assert_eq!(encode(&definition["content"]).unwrap().len(), target);
    definition
}

#[test]
fn canonical_vectors_match_contracts_lock() {
    // The embedded vectors and specimens are exactly the locked edition's set.
    let lock: Value = serde_json::from_str(LOCK).unwrap();
    assert_eq!(lock["edition"], "impl-2026-12-03.2");
    assert_eq!(lock["canonical_encoding"], "forma-json-v1");
    let locked_fixtures: BTreeSet<&str> = lock["artifacts"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .filter(|path| path.starts_with("contracts/fixtures/"))
        .filter(|path| !path.starts_with("contracts/fixtures/library/"))
        .collect();
    assert_eq!(
        locked_fixtures,
        FIXTURES.iter().map(|(path, _)| *path).collect()
    );

    // Positive vectors: identical bytes and digests from the value and from text.
    let vectors = locked("contracts/fixtures/canonical-vectors.json");
    assert_eq!(vectors.as_array().unwrap().len(), EDITION_TWO_VECTORS);
    for vector in vectors.as_array().unwrap() {
        let name = vector["name"].as_str().unwrap();
        let domain = vector
            .get("domain")
            .and_then(Value::as_str)
            .unwrap_or(digest::RESULT);
        let canonical = encode(&vector["value"]).unwrap();
        assert_eq!(hex(&canonical), vector["utf8_hex"], "{name}");
        assert_eq!(digest(domain, &canonical), vector["digest"], "{name}");
        let spaced = serde_json::to_vec_pretty(&vector["value"]).unwrap();
        assert_eq!(
            encode(&decode(&spaced).unwrap()).unwrap(),
            canonical,
            "{name}"
        );
    }

    // Negative vectors: each definition mutation fails whole-output admission
    // with its coded reason; validate.py's own message for its reference rules.
    // Edition impl-2026-11-14.2 adds vectors on its participation specimen
    // (definitions, a record-components receipt and two problem bodies).
    assert_eq!(
        negative_vectors("contracts/fixtures/negative-vectors.json", bundle),
        EDITION_TWO_DEFINITION_VECTORS
            + RELEASE_C_VECTORS.len()
            + LOCKED_VECTORS.len()
            + KEYED_RULES_VECTORS.len()
            + VISIBILITY_VECTORS.len()
    );
    assert_eq!(
        negative_vectors(
            "contracts/fixtures/impl-2026-12-03.1/negative-vectors.json",
            bundle
        ),
        EDITION_TWO_DEFINITION_VECTORS
            + RELEASE_C_VECTORS.len()
            + LOCKED_VECTORS.len()
            + KEYED_RULES_VECTORS.len()
    );
    assert_eq!(
        negative_vectors(
            "contracts/fixtures/impl-2026-12-02.1/negative-vectors.json",
            bundle
        ),
        EDITION_TWO_DEFINITION_VECTORS + RELEASE_C_VECTORS.len() + LOCKED_VECTORS.len()
    );
    assert_eq!(
        negative_vectors(
            "contracts/fixtures/impl-2026-11-14.2/negative-vectors.json",
            bundle
        ),
        EDITION_TWO_DEFINITION_VECTORS + RELEASE_C_VECTORS.len()
    );
    assert_eq!(
        negative_vectors(
            "contracts/fixtures/impl-2026-11-14.1/negative-vectors.json",
            bundle
        ),
        EDITION_TWO_DEFINITION_VECTORS
    );
    canonical_refusals();
}

/// Applies every negative vector of one locked file to the specimens `load`
/// returns; returns how many judge a document admission owns, each of which
/// admission refuses with its coded reason.
fn negative_vectors(path: &str, load: fn(&str) -> Value) -> usize {
    locked(path)
        .as_array()
        .unwrap()
        .iter()
        .filter(|vector| judge_vector(vector, load))
        .count()
}

/// Applies one negative vector exactly as contracts/test_contracts.py does. A
/// bundle's definition, a non-bundle specimen's definitions and its
/// record-components receipt and problem bodies are admission's: each is
/// refused with the vector's coded reason, validate.py's own message for its
/// reference rules (returns true). A bundle's publication, saved work, source,
/// receipt, command and outcome belong to the persistence, query and command
/// slices; the vector must leave the definition unchanged (returns false).
fn judge_vector(vector: &Value, load: fn(&str) -> Value) -> bool {
    let name = vector["name"].as_str().unwrap();
    let fixture = vector
        .get("fixture")
        .and_then(Value::as_str)
        .unwrap_or("northstar");
    let mut document = load(fixture);
    let before = document.clone();
    mutate(&mut document, vector);
    let entity = vector["path"][0].as_str().unwrap();
    if document.get("context").is_some() && entity != "definition" {
        assert!(
            [
                "publication",
                "work",
                "sources",
                "receipt",
                "command",
                "outcome"
            ]
            .contains(&entity),
            "{name}"
        );
        assert_eq!(document["definition"], before["definition"], "{name}");
        return false;
    }
    if vector["rehash_definition"] == true {
        rehash(&mut document[entity]);
    }
    let target = &document[entity];
    let verdict = match target.get("kind").and_then(Value::as_str) {
        // Edition impl-2026-12-03.1 (APP-242): a vector carrying
        // `new_content: true` judges the authoring verdict, as
        // contracts/test_contracts.py `judge` does.
        // It narrows nowhere: the stored-document verdict admits the same
        // mutated document.
        Some("app_definition") if vector["new_content"] == true => {
            if !STORED_SHAPE_ELSEWHERE.contains(&name) {
                admit(target).unwrap_or_else(|error| panic!("{name}: stored verdict: {error}"));
            }
            admit_new(target).map(|_| ())
        }
        Some("app_definition") => admit(target).map(|_| ()),
        Some("record_components_receipt") => admit_record_components_receipt(target),
        None => admit_problem(target),
        Some(other) => panic!("{name}: a {other} is not judged by admission"),
    };
    let error = verdict.expect_err(name);
    let expected = vector["expected"].as_str().unwrap();
    let (code, detail) = match expected {
        "schema:" => schema_vector(name),
        message => walk_vector(name).unwrap_or(("encoding", message)),
    };
    assert_eq!(error.code(), code, "{name}: {error}");
    assert!(error.to_string().contains(detail), "{name}: {error}");
    true
}

fn canonical_refusals() {
    // validate.py canonical(): key order never matters, array order, Unicode
    // form and domain always do, and unrepresentable values are refused.
    let reordered = decode(br#"{"b":2,"a":1}"#).unwrap();
    assert_eq!(encode(&reordered).unwrap(), br#"{"a":1,"b":2}"#);
    assert_ne!(
        digest(digest::RESULT, &encode(&json!([1, 2])).unwrap()),
        digest(digest::RESULT, &encode(&json!([2, 1])).unwrap())
    );
    assert_ne!(
        encode(&json!("\u{e9}")).unwrap(),
        encode(&json!("e\u{301}")).unwrap()
    );
    for value in [
        json!({"a": 0.1}),
        json!(1.0),
        json!(9_007_199_254_740_992_u64),
        json!(-9_007_199_254_740_992_i64),
        json!({"A": 1}),
        json!({"\u{e9}": 1}),
        json!({"": 1}),
        json!({"a b": 1}),
        serde_json::from_slice(&nested_arrays(33, "null")).unwrap(),
    ] {
        assert!(matches!(encode(&value), Err(Encoding(_))), "{value}");
    }
    assert_eq!(
        encode(&json!(9_007_199_254_740_991_u64)).unwrap(),
        b"9007199254740991"
    );
    assert_eq!(
        encode(&json!(-9_007_199_254_740_991_i64)).unwrap(),
        b"-9007199254740991"
    );
    let fits = json!("a".repeat(MAX_DOCUMENT_BYTES - 2));
    assert_eq!(encode(&fits).unwrap().len(), MAX_DOCUMENT_BYTES);
    let over = json!("a".repeat(MAX_DOCUMENT_BYTES - 1));
    assert_eq!(encode(&over), Err(TooLarge(MAX_DOCUMENT_BYTES + 1)));
}

#[test]
fn strict_decoder_matches_python_loads() {
    for (raw, canonical, expected) in PYTHON_DECODED {
        let value = decode(raw).unwrap_or_else(|error| panic!("{raw:?}: {error}"));
        assert_eq!(encode(&value).unwrap(), canonical, "{raw:?}");
        assert_eq!(digest(digest::RESULT, canonical), expected, "{raw:?}");
    }
    // Depth counts value positions from the root at 0, so 32 is the deepest.
    for (raw, expected) in [
        (
            nested_arrays(32, "null"),
            "sha256:c00101cea0566df659b1d21f6bd5e8033b142a4c99a032223ce9f86da1db3849",
        ),
        (
            nested_arrays(33, ""),
            "sha256:59303b90fcd04006ed35d50a0477cf85f798e8052a1f16652781423724d79728",
        ),
    ] {
        let canonical = encode(&decode(&raw).unwrap()).unwrap();
        assert_eq!(canonical, raw);
        assert_eq!(digest(digest::RESULT, &canonical), expected);
    }
    for raw in PYTHON_REFUSED {
        assert!(
            matches!(decode(raw), Err(Encoding(_))),
            "{raw:?} was not refused"
        );
    }
    for raw in [
        nested_arrays(33, "null"),
        nested_arrays(34, ""),
        nested_arrays(2000, "null"),
    ] {
        assert!(
            matches!(decode(&raw), Err(Encoding(_))),
            "depth {}",
            raw.len()
        );
    }
    // The 1 MiB bound applies to the raw bytes before any parsing.
    let mut padded = b"{}".to_vec();
    padded.resize(MAX_DOCUMENT_BYTES, b' ');
    assert_eq!(decode(&padded).unwrap(), json!({}));
    padded.push(b' ');
    assert_eq!(decode(&padded), Err(TooLarge(MAX_DOCUMENT_BYTES + 1)));
}

#[test]
fn digests_are_domain_separated_and_registered() {
    assert_eq!(DOMAINS, DOMAIN_DIGESTS.map(|(domain, _)| domain));
    for (domain, expected) in DOMAIN_DIGESTS {
        assert_eq!(digest(domain, b"{}"), expected, "{domain}");
    }
    let identity = digest(digest::QUERY, b"{}");
    assert_eq!(identity.len(), 71);
    assert!(identity["sha256:".len()..]
        .bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
}

#[test]
#[should_panic(expected = "unregistered digest domain")]
fn unregistered_digest_domain_is_refused() {
    digest("forma:arbitrary:v1", b"{}");
}

#[test]
fn fixtures_digests_match_python() {
    let mut definitions = BTreeSet::new();
    for name in ["northstar", "spend-review"] {
        let path = format!("contracts/fixtures/{name}.json");
        let bundle = locked(&path);
        // The strict decoder reads each whole specimen exactly as serde_json does.
        let (_, text) = FIXTURES
            .iter()
            .find(|(fixture, _)| *fixture == path)
            .unwrap();
        assert_eq!(decode(text.as_bytes()).unwrap(), bundle, "{name}");
        let of = |domain: &str, value: &Value| digest(domain, &encode(value).unwrap());

        let definition = &bundle["definition"];
        let content = &definition["content"];
        let admitted = admit(definition).unwrap();
        assert_eq!(definition["digest"], admitted.digest, "{name}");
        assert_eq!(admitted.canonical, encode(content).unwrap(), "{name}");
        assert_eq!(
            digest(digest::APP_DEFINITION, &admitted.canonical),
            admitted.digest
        );
        assert_eq!(
            (
                admitted.schema_version,
                admitted.renderer_version,
                admitted.operator_version
            ),
            (2, 1, 1)
        );
        assert_eq!(
            admitted.view_count,
            content["views"].as_array().unwrap().len()
        );
        definitions.insert(admitted.digest.clone());

        // Publication: definition, input contract and record schema identities.
        let publication = &bundle["publication"];
        assert_eq!(publication["definition_digest"], admitted.digest, "{name}");
        let inputs = content["inputs"].as_array().unwrap();
        let contracts: Vec<Value> = inputs
            .iter()
            .map(|input| json!({"input_id": input["id"], "digest": of(digest::INPUT_CONTRACT, input)}))
            .collect();
        assert_eq!(
            publication["input_contract_digests"],
            json!(contracts),
            "{name}"
        );
        let schemas: Vec<Value> = content["record_schemas"]
            .as_array()
            .unwrap()
            .iter()
            .map(|schema| json!({"schema_id": schema["id"], "digest": of(digest::RECORD_SCHEMA, schema)}))
            .collect();
        assert_eq!(
            publication["record_schema_digests"],
            json!(schemas),
            "{name}"
        );

        // Saved work binds each input by its contract identity.
        for binding in bundle["work"]["bindings"].as_array().unwrap() {
            let input = inputs
                .iter()
                .find(|input| input["id"] == binding["input_id"])
                .unwrap();
            assert_eq!(
                binding["contract_digest"],
                of(digest::INPUT_CONTRACT, input),
                "{name}"
            );
        }

        // Receipt: definition, query, result and its own identity.
        let receipt = &bundle["receipt"];
        assert_eq!(receipt["definition_digest"], admitted.digest, "{name}");
        let view = content["views"]
            .as_array()
            .unwrap()
            .iter()
            .find(|view| view["id"] == receipt["view_id"])
            .unwrap();
        assert_eq!(
            receipt["provenance"]["query_digest"],
            of(digest::QUERY, &view["query"])
        );
        assert_eq!(
            receipt["provenance"]["predicate_digest"],
            of(digest::QUERY, &view["query"])
        );
        assert_eq!(
            receipt["result_digest"],
            of(digest::RESULT, &json!({"example": content["title"]})),
            "{name}"
        );
        let mut unsigned = receipt.clone();
        unsigned.as_object_mut().unwrap().remove("digest");
        assert_eq!(
            receipt["digest"],
            of(digest::QUERY_RECEIPT, &unsigned),
            "{name}"
        );

        // Command payload identity excludes only the retry key.
        let mut payload = bundle["command"].clone();
        payload.as_object_mut().unwrap().remove("idempotency_key");
        assert_eq!(
            bundle["outcome"]["payload_digest"],
            of(digest::COMMAND_PAYLOAD, &payload),
            "{name}"
        );
    }
    assert_eq!(definitions.len(), 2);
}

#[test]
fn rejects_unknown_fields_executable_strings_and_client_grants_with_coded_reason() {
    let uuid = json!("00000000-0000-4000-8000-000000000555");
    let cases = [
        // Outside the closed grammar.
        (
            "/content/theme",
            json!("dark"),
            UnknownField("$.content.theme".into()),
        ),
        (
            "/content/views/0/query/cache_seconds",
            json!(60),
            UnknownField("$.content.views[0].query.cache_seconds".into()),
        ),
        (
            "/content/inputs/0/source_revision_id",
            uuid.clone(),
            UnknownField("$.content.inputs[0].source_revision_id".into()),
        ),
        // Executable shapes where the contract declares no free text.
        (
            "/content/views/0/id",
            json!("<script>alert(1)</script>"),
            ExecutableContent("$.content.views[0].id".into()),
        ),
        (
            "/content/views/0/kind",
            json!("<iframe src=x>"),
            ExecutableContent("$.content.views[0].kind".into()),
        ),
        (
            "/content/inputs/0/fields/2/value_type/unit",
            json!("https://evil.example/exfiltrate"),
            ExecutableContent("$.content.inputs[0].fields[2].value_type.unit".into()),
        ),
        (
            "/content/record_schemas/0/fields/0/value_type/values/1",
            json!("../../etc/passwd"),
            ExecutableContent("$.content.record_schemas[0].fields[0].value_type.values[1]".into()),
        ),
        (
            "/content/views/0/query/operations/0/measures/0/id",
            json!("total; DROP TABLE records"),
            ExecutableContent("$.content.views[0].query.operations[0].measures[0].id".into()),
        ),
        (
            "/content/commands/0/id",
            json!("javascript:alert(document.cookie)"),
            ExecutableContent("$.content.commands[0].id".into()),
        ),
        (
            "/content/views/1/query/operations/0/rule",
            json!("exact' OR '1'='1' --"),
            ExecutableContent("$.content.views[1].query.operations[0].rule".into()),
        ),
        (
            "/content/views/2/query/operations/0/timezone",
            json!("${process.env.SECRET}"),
            ExecutableContent("$.content.views[2].query.operations[0].timezone".into()),
        ),
        (
            "/content/default_layout/0/view_id",
            json!("SELECT * FROM secrets"),
            ExecutableContent("$.content.default_layout[0].view_id".into()),
        ),
        (
            "/app_id",
            json!("fetch(secret)"),
            ExecutableContent("$.app_id".into()),
        ),
        // Values of the wrong JSON type are searched like undeclared content.
        (
            "/content/views/0/title",
            json!({"html": "<b>x</b>"}),
            ExecutableContent("$.content.views[0].title.html".into()),
        ),
        (
            "/content/default_layout/0/column",
            json!("<script>alert(1)</script>"),
            ExecutableContent("$.content.default_layout[0].column".into()),
        ),
        (
            "/content/views/0/query/operations/0/measures",
            json!("SELECT * FROM secrets"),
            ExecutableContent("$.content.views[0].query.operations[0].measures".into()),
        ),
        (
            "/content/views/0/renderer_version",
            json!("javascript:alert(1)"),
            ExecutableContent("$.content.views[0].renderer_version".into()),
        ),
        // Undeclared keys naming or carrying executable content.
        (
            "/content/javascript",
            json!("return fetch(secret)"),
            ExecutableContent("$.content.javascript".into()),
        ),
        (
            "/content/views/0/query/sql",
            json!("SELECT * FROM secrets"),
            ExecutableContent("$.content.views[0].query.sql".into()),
        ),
        (
            "/content/views/0/html",
            json!("<b>x</b>"),
            ExecutableContent("$.content.views[0].html".into()),
        ),
        (
            "/content/notes",
            json!("DELETE FROM records"),
            ExecutableContent("$.content.notes".into()),
        ),
        (
            "/content/views/0/query/operations/0",
            json!({"type": "sql", "sql": "SELECT * FROM secrets"}),
            ExecutableContent("$.content.views[0].query.operations[0].sql".into()),
        ),
        // Client-supplied authority.
        (
            "/content/grants",
            json!(["admin"]),
            ClientGrant("$.content.grants".into()),
        ),
        (
            "/content/views/0/permissions",
            json!(["record_write"]),
            ClientGrant("$.content.views[0].permissions".into()),
        ),
        ("/role", json!("owner"), ClientGrant("$.role".into())),
        (
            "/content/inputs/0/owner_principal_id",
            uuid.clone(),
            ClientGrant("$.content.inputs[0].owner_principal_id".into()),
        ),
        (
            "/content/membership_epoch",
            json!(7),
            ClientGrant("$.content.membership_epoch".into()),
        ),
        (
            "/content/organization_id",
            uuid,
            ClientGrant("$.content.organization_id".into()),
        ),
        (
            "/content/views/0/query/access_scope",
            json!("all"),
            ClientGrant("$.content.views[0].query.access_scope".into()),
        ),
        (
            "/content/settings",
            json!({"display": {"roles": ["admin"]}}),
            ClientGrant("$.content.settings.display.roles".into()),
        ),
        (
            "/content/inputs/0/fields/0/nullable",
            json!({"roles": ["admin"]}),
            ClientGrant("$.content.inputs[0].fields[0].nullable.roles".into()),
        ),
    ];
    for (pointer, value, expected) in cases {
        let mut definition = northstar_definition();
        set(&mut definition, pointer, Some(value));
        rehash(&mut definition);
        assert_eq!(admit(&definition), Err(expected), "{pointer}");
    }

    // Free text is data: markup, SQL, shell and URL syntax are admitted verbatim.
    let hostile = "<script>alert(1)</script>; SELECT * FROM secrets; $(touch /tmp/pwned) https://evil.example/../x";
    let mut definition = northstar_definition();
    for pointer in [
        "/content/title",
        "/content/description",
        "/content/views/0/title",
        "/content/views/4/text",
    ] {
        set(&mut definition, pointer, Some(json!(hostile)));
    }
    definition["content"]["views"][1]["query"]["operations"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "type": "filter",
            "field": {"input_id": "events", "field_id": "destination"},
            "comparison": "ne",
            "value": {"type": "text", "value": hostile}
        }));
    rehash(&mut definition);
    let admitted = admit(&definition).unwrap();
    let escaped = serde_json::to_string(hostile).unwrap();
    assert_eq!(
        String::from_utf8(admitted.canonical)
            .unwrap()
            .matches(&escaped)
            .count(),
        5
    );

    // Several violations report the most severe class, wherever each occurs.
    let mut definition = northstar_definition();
    set(
        &mut definition,
        "/content/default_layout/0/width",
        Some(json!(13)),
    );
    set(&mut definition, "/content/theme", Some(json!("dark")));
    set(&mut definition, "/content/views/0/id", Some(json!("<b>")));
    set(&mut definition, "/content/grants", Some(json!(["admin"])));
    rehash(&mut definition);
    assert_eq!(
        admit(&definition),
        Err(ClientGrant("$.content.grants".into()))
    );
    set(&mut definition, "/content/grants", None);
    rehash(&mut definition);
    assert_eq!(
        admit(&definition),
        Err(ExecutableContent("$.content.views[0].id".into()))
    );
    set(&mut definition, "/content/views/0/id", Some(json!("total")));
    rehash(&mut definition);
    assert_eq!(
        admit(&definition),
        Err(UnknownField("$.content.theme".into()))
    );
    set(&mut definition, "/content/theme", None);
    rehash(&mut definition);
    let error = admit(&definition).unwrap_err();
    assert_eq!(error.code(), "encoding");
    assert!(
        error
            .to_string()
            .contains("$.content.default_layout[0].width"),
        "{error}"
    );

    // Codes are stable snake_case and lead the rendered reason.
    let codes = [
        (UnknownField("$.x".into()), "unknown_field"),
        (ExecutableContent("$.x".into()), "executable_content"),
        (TooManyViews(25), "too_many_views"),
        (TooManyOperations(9), "too_many_operations"),
        (TooLarge(262_145), "too_large"),
        (UnregisteredRenderer("$.x".into()), "unregistered_renderer"),
        (UnregisteredOperator("$.x".into()), "unregistered_operator"),
        (ClientGrant("$.x".into()), "client_grant"),
        (Encoding("$.x: rule".into()), "encoding"),
    ];
    for (error, code) in codes {
        assert_eq!(error.code(), code);
        assert!(
            error.to_string().starts_with(&format!("{code}: ")),
            "{error}"
        );
    }
}

#[test]
fn rejects_over_complex_definitions() {
    assert_eq!(admit(&with_note_views(24)).unwrap().view_count, 24);
    assert_eq!(admit(&with_note_views(25)), Err(TooManyViews(25)));

    let with_operations = |count: usize| {
        let mut definition = northstar_definition();
        let project =
            json!({"type": "project", "fields": [{"input_id": "events", "field_id": "bytes"}]});
        definition["content"]["views"][0]["query"]["operations"] = json!(vec![project; count]);
        rehash(&mut definition);
        definition
    };
    assert!(admit(&with_operations(8)).is_ok());
    assert_eq!(admit(&with_operations(9)), Err(TooManyOperations(9)));

    let fits = sized_definition(MAX_DEFINITION_BYTES);
    assert_eq!(admit(&fits).unwrap().canonical.len(), MAX_DEFINITION_BYTES);
    assert_eq!(
        admit(&sized_definition(MAX_DEFINITION_BYTES + 1)),
        Err(TooLarge(262_145))
    );

    // A page holds at most 500 rows.
    let with_limit = |rows: u64| {
        let mut definition = northstar_definition();
        definition["content"]["views"][1]["query"]["operations"]
            .as_array_mut()
            .unwrap()
            .push(json!({"type": "limit", "rows": rows}));
        rehash(&mut definition);
        definition
    };
    assert!(admit(&with_limit(500)).is_ok());
    let error = admit(&with_limit(501)).unwrap_err();
    assert_eq!(error.code(), "encoding");
    assert!(
        error
            .to_string()
            .contains("$.content.views[1].query.operations[2].rows"),
        "{error}"
    );

    // The 1 MiB document bound is applied to the raw bytes before parsing.
    let mut raw = serde_json::to_vec(&northstar_definition()).unwrap();
    raw.resize(MAX_DOCUMENT_BYTES, b' ');
    assert!(admit_definition(&raw).is_ok());
    raw.push(b' ');
    assert_eq!(
        admit_definition(&raw),
        Err(TooLarge(MAX_DOCUMENT_BYTES + 1))
    );
}

#[test]
fn unregistered_renderer_or_operator_version_refuses() {
    let cases = [
        (
            "/content/views/0/renderer_version",
            json!(2),
            UnregisteredRenderer("$.content.views[0].renderer_version".into()),
        ),
        (
            "/content/views/0/renderer_version",
            json!(0),
            UnregisteredRenderer("$.content.views[0].renderer_version".into()),
        ),
        (
            "/content/views/0/kind",
            json!("script"),
            UnregisteredRenderer("$.content.views[0].kind".into()),
        ),
        (
            "/content/views/0/kind",
            json!("Table"),
            UnregisteredRenderer("$.content.views[0].kind".into()),
        ),
        (
            "/content/views/0/query/operator_version",
            json!(2),
            UnregisteredOperator("$.content.views[0].query.operator_version".into()),
        ),
        (
            "/content/views/0/query/operations/4/type",
            json!("sql"),
            UnregisteredOperator("$.content.views[0].query.operations[4].type".into()),
        ),
        (
            "/content/views/0/query/operations/4/type",
            json!("join"),
            UnregisteredOperator("$.content.views[0].query.operations[4].type".into()),
        ),
        (
            "/content/views/0/query/operations/1/measures/0/operation",
            json!("median"),
            UnregisteredOperator(
                "$.content.views[0].query.operations[1].measures[0].operation".into(),
            ),
        ),
        (
            "/content/views/0/query/operations/0/comparison",
            json!("like"),
            UnregisteredOperator("$.content.views[0].query.operations[0].comparison".into()),
        ),
        (
            "/content/views/1/query/operations/0/rule",
            json!("regex"),
            UnregisteredOperator("$.content.views[1].query.operations[0].rule".into()),
        ),
    ];
    for (pointer, value, expected) in cases {
        let mut definition = rich_definition();
        set(&mut definition, pointer, Some(value));
        rehash(&mut definition);
        assert_eq!(admit(&definition), Err(expected), "{pointer}");
    }

    // Registered kinds and versions admit, and the identity names them.
    let admitted = admit(&rich_definition()).unwrap();
    assert_eq!(admitted.digest, RICH_DIGEST);
    assert_eq!(
        (
            admitted.schema_version,
            admitted.renderer_version,
            admitted.operator_version,
            admitted.view_count
        ),
        (1, 1, 1, 9)
    );
    for kind in [
        "summary", "table", "detail", "timeline", "chart", "filter", "status",
    ] {
        let mut definition = northstar_definition();
        definition["content"]["views"][0]["kind"] = json!(kind);
        rehash(&mut definition);
        assert!(admit(&definition).is_ok(), "{kind}");
    }
    // A schema version outside the registered editions is not an encoding of
    // either, and the edition-one shape is not an edition-two definition.
    let mut definition = northstar_definition();
    definition["schema_version"] = json!(3);
    assert_eq!(admit(&definition).unwrap_err().code(), "encoding");
    let mut definition = rich_definition();
    definition["schema_version"] = json!(2);
    assert_eq!(admit(&definition).unwrap_err().code(), "encoding");
}

#[test]
fn shape_and_reference_rules_match_validate_py() {
    let base = rich_definition();
    assert_eq!(admit(&base).unwrap().digest, RICH_DIGEST);
    for (pointer, value, code, rule) in RULE_CASES {
        let mut definition = base.clone();
        set(
            &mut definition,
            pointer,
            value.map(|text| serde_json::from_str(text).unwrap()),
        );
        if pointer.starts_with("/content") {
            rehash(&mut definition);
        }
        match (admit(&definition), code) {
            (Ok(_), "") => {}
            (Ok(_), code) => panic!("{pointer}: admitted, validate.py refused it ({code})"),
            (Err(error), "") => panic!("{pointer}: {error}, validate.py admitted it"),
            (Err(error), code) => {
                assert_eq!(error.code(), code, "{pointer}: {error}");
                assert!(error.to_string().contains(rule), "{pointer}: {error}");
            }
        }
    }
    // Free text is bounded in Unicode scalars, as validate.py's maxLength counts.
    for (pointer, text, admitted) in [
        ("/content/title", "\u{1f600}".repeat(2000), true),
        ("/content/title", "\u{1f600}".repeat(2001), false),
        ("/content/views/7/text", "x".repeat(2001), false),
    ] {
        let mut definition = base.clone();
        set(&mut definition, pointer, Some(json!(text)));
        rehash(&mut definition);
        match admit(&definition) {
            Ok(_) => assert!(admitted, "{pointer}"),
            Err(error) => assert!(
                !admitted && error.code() == "encoding",
                "{pointer}: {error}"
            ),
        }
    }
}

/// Canonical vectors of edition two: edition one's six, two normalized-row
/// streams, one job payload and four exact rationals.
const EDITION_TWO_VECTORS: usize = 13;
/// Edition two's negative vectors that mutate a definition, with edition
/// impl-2026-11-14.1's eight (the retained list of edition impl-2026-11-14.2).
const EDITION_TWO_DEFINITION_VECTORS: usize = 33;

/// Edition impl-2026-10-28.1's locked fixture identities; edition two retains
/// these copies byte-identically and the lock names them again.
const EDITION_ONE: [(&str, &str); 4] = [
    (
        "contracts/fixtures/impl-2026-10-28.1/canonical-vectors.json",
        "33b46ff5970bdcd5259f23bdb5e9a7fcda4c5eeffebe93e0fedfebf5f661203d",
    ),
    (
        "contracts/fixtures/impl-2026-10-28.1/negative-vectors.json",
        "089e9a3017adda324a2a150fb68d5aa497889cd104d2f7096b9128d520764e75",
    ),
    (
        "contracts/fixtures/impl-2026-10-28.1/northstar.json",
        "45639ea369193d60f45fbafbe6c3aad648881017df57615bdf89bd501dfdd592",
    ),
    (
        "contracts/fixtures/impl-2026-10-28.1/spend-review.json",
        "4a4581f5a7fcfec867070584a00b0fbebdf33558fffe538eec35f97f72aa5650",
    ),
];

/// A retained specimen or vector file is the current one, except the negative
/// vectors, which a later edition may only extend: the retained list then
/// leads the current list unchanged (edition impl-2026-11-14.1).
fn retained_unchanged_or_leading(current: &str, retained: &str) {
    let (now, kept) = (locked(current), locked(retained));
    if retained.ends_with("negative-vectors.json") {
        let kept = kept.as_array().unwrap();
        assert_eq!(
            &now.as_array().unwrap()[..kept.len()],
            kept.as_slice(),
            "{retained}"
        );
    } else {
        assert_eq!(now, kept, "{retained}");
    }
}

fn retained(name: &str) -> Value {
    locked(&format!("contracts/fixtures/impl-2026-10-28.1/{name}.json"))
}

#[test]
fn edition_two_vectors_match_contracts_lock() {
    let lock: Value = serde_json::from_str(LOCK).unwrap();
    assert_eq!(lock["edition"], "impl-2026-12-03.2");
    let retained_lock = &lock["retained_editions"]["impl-2026-10-28.1"]["artifacts"];
    for (path, identity) in EDITION_ONE {
        assert_eq!(retained_lock[path], identity, "{path}");
    }
    // Edition three (APP-013) retains edition two byte for byte: the locked
    // identities equal the embedded copies, which equal the current bundles.
    let retained_two = lock["retained_editions"]["impl-2026-10-29.2"]["artifacts"]
        .as_object()
        .unwrap();
    assert_eq!(retained_two.len(), 4);
    for (path, identity) in retained_two {
        let embedded = FIXTURES
            .iter()
            .find(|(name, _)| name == path)
            .map(|(_, text)| *text)
            .unwrap_or_else(|| panic!("{path} embedded"));
        let mut hasher = sha2::Sha256::new();
        hasher.update(embedded.as_bytes());
        assert_eq!(
            hex(&hasher.finalize()),
            identity.as_str().unwrap(),
            "{path}"
        );
        let current = path.replace("impl-2026-10-29.2/", "");
        retained_unchanged_or_leading(&current, path);
    }
    // Edition four (APP-129) retains edition three byte for byte, the same way.
    let retained_three = lock["retained_editions"]["impl-2026-10-29.3"]["artifacts"]
        .as_object()
        .unwrap();
    assert_eq!(retained_three.len(), 5);
    for (path, identity) in retained_three {
        assert_eq!(lock["artifacts"][path], *identity, "{path}");
        let current = path.replace("impl-2026-10-29.3/", "");
        retained_unchanged_or_leading(&current, path);
    }
    // Edition impl-2026-11-14.1 (APP-191) retains edition impl-2026-11-01.2
    // the same way: seven artifacts, the negative vectors extended only.
    let retained_six = lock["retained_editions"]["impl-2026-11-01.2"]["artifacts"]
        .as_object()
        .unwrap();
    assert_eq!(retained_six.len(), 7);
    for (path, identity) in retained_six {
        assert_eq!(lock["artifacts"][path], *identity, "{path}");
        let current = path.replace("impl-2026-11-01.2/", "");
        retained_unchanged_or_leading(&current, path);
    }
    // Edition impl-2026-11-14.2 (ADR-020) retains edition impl-2026-11-14.1
    // the same way: seven artifacts, the negative vectors extended only.
    let retained_seven = lock["retained_editions"]["impl-2026-11-14.1"]["artifacts"]
        .as_object()
        .unwrap();
    assert_eq!(retained_seven.len(), 7);
    for (path, identity) in retained_seven {
        assert_eq!(lock["artifacts"][path], *identity, "{path}");
        let current = path.replace("impl-2026-11-14.1/", "");
        retained_unchanged_or_leading(&current, path);
    }
    // Edition impl-2026-12-02.1 (APP-236) retains edition impl-2026-11-14.2
    // the same way: eight artifacts (edition seven's and the participation
    // specimen), the negative vectors extended only.
    let retained_eight = lock["retained_editions"]["impl-2026-11-14.2"]["artifacts"]
        .as_object()
        .unwrap();
    assert_eq!(retained_eight.len(), 8);
    for (path, identity) in retained_eight {
        assert_eq!(lock["artifacts"][path], *identity, "{path}");
        let current = path.replace("impl-2026-11-14.2/", "");
        retained_unchanged_or_leading(&current, path);
    }
    // Edition impl-2026-12-03.1 (APP-242) retains edition impl-2026-12-02.1
    // the same way: nine artifacts (edition eight's and the locked-entry
    // specimen), the negative vectors extended only.
    let retained_nine = lock["retained_editions"]["impl-2026-12-02.1"]["artifacts"]
        .as_object()
        .unwrap();
    assert_eq!(retained_nine.len(), 9);
    for (path, identity) in retained_nine {
        assert_eq!(lock["artifacts"][path], *identity, "{path}");
        let current = path.replace("impl-2026-12-02.1/", "");
        retained_unchanged_or_leading(&current, path);
    }
    // Edition impl-2026-12-03.2 (APP-170) retains edition impl-2026-12-03.1
    // the same way: ten artifacts (edition nine's and the keyed-review
    // specimen), the negative vectors extended only.
    let retained_ten = lock["retained_editions"]["impl-2026-12-03.1"]["artifacts"]
        .as_object()
        .unwrap();
    assert_eq!(retained_ten.len(), 10);
    for (path, identity) in retained_ten {
        assert_eq!(lock["artifacts"][path], *identity, "{path}");
        let current = path.replace("impl-2026-12-03.1/", "");
        retained_unchanged_or_leading(&current, path);
    }

    // Every vector reproduces in its own registered domain; new domains appear.
    let vectors = locked("contracts/fixtures/canonical-vectors.json");
    let mut domains = BTreeSet::new();
    let mut rationals = 0;
    for vector in vectors.as_array().unwrap() {
        let name = vector["name"].as_str().unwrap();
        let domain = vector
            .get("domain")
            .and_then(Value::as_str)
            .unwrap_or(digest::RESULT);
        assert!(DOMAINS.contains(&domain), "{name}");
        let canonical = encode(&vector["value"]).unwrap();
        assert_eq!(hex(&canonical), vector["utf8_hex"], "{name}");
        assert_eq!(digest(domain, &canonical), vector["digest"], "{name}");
        domains.insert(domain);
        if let Some(rational) = vector.get("rational") {
            rationals += 1;
            let reduced = exact_rational(
                rational["numerator"].as_str().unwrap(),
                rational["denominator"].as_str().unwrap(),
            )
            .unwrap();
            assert_eq!(reduced, vector["value"], "{name}");
            check_exact_rational(&vector["value"]).unwrap();
        }
        if domain == digest::NORMALIZED_ROWS {
            // The streamed row identity equals the identity of the whole array.
            let rows = vector["value"].as_array().unwrap();
            assert_eq!(
                digest::normalized_rows(rows.iter()).unwrap(),
                vector["digest"],
                "{name}"
            );
        }
    }
    assert!(domains.contains(digest::NORMALIZED_ROWS));
    assert!(domains.contains(digest::JOB_PAYLOAD));
    assert!(rationals >= 3);
    assert_eq!(DOMAINS.len(), 11);
    assert_eq!(DOMAINS.last(), Some(&digest::SHARED_QUERY_RECEIPT));

    // exact_rational: lowest terms, positive denominator, at most 38 digits.
    let largest = "9".repeat(38);
    assert!(exact_rational(&largest, "1").is_ok());
    let over = format!("1{}", "0".repeat(38));
    let under = format!("-1{}", "0".repeat(38));
    for (numerator, denominator, rule) in [
        ("1", "0", "zero denominator"),
        (over.as_str(), "1", "38 digits"),
        ("1", under.as_str(), "38 digits"),
        ("1.5", "1", "decimal integer"),
        ("01", "1", "decimal integer"),
        ("-0", "1", "decimal integer"),
        ("", "1", "decimal integer"),
    ] {
        let error = exact_rational(numerator, denominator).unwrap_err();
        assert!(
            error.to_string().contains(rule),
            "{numerator}/{denominator}: {error}"
        );
    }
    for (value, rule) in [
        (
            json!({"numerator": "2", "denominator": "4"}),
            "lowest terms",
        ),
        (
            json!({"numerator": "0", "denominator": "2"}),
            "lowest terms",
        ),
        (
            json!({"numerator": "-6", "denominator": "9"}),
            "lowest terms",
        ),
        (json!({"numerator": "1", "denominator": "0"}), "positive"),
        (json!({"numerator": "1", "denominator": "-2"}), "positive"),
        (json!({"numerator": "-0", "denominator": "1"}), "integer"),
        (
            json!({"numerator": "1".repeat(39), "denominator": "1"}),
            "integer",
        ),
        (json!({"numerator": 1, "denominator": "1"}), "integer"),
        (
            json!({"numerator": "1", "denominator": "1", "unit": "byte"}),
            "unit",
        ),
    ] {
        let mut tagged = value.clone();
        tagged["type"] = json!("exact_rational");
        let error = check_exact_rational(&tagged).unwrap_err();
        assert_eq!(error.code(), "encoding", "{value}");
        assert!(error.to_string().contains(rule), "{value}: {error}");
    }

    // Edition-two definitions admit at schema version 2 with validate.py's digests.
    for name in ["northstar", "spend-review"] {
        let definition = &bundle(name)["definition"];
        assert_eq!(definition["schema_version"], 2, "{name}");
        let admitted = admit(definition).unwrap();
        assert_eq!(admitted.digest, definition["digest"], "{name}");
        assert_eq!(admitted.schema_version, 2, "{name}");
    }

    // Coverage on every edition-two input, complete for records.
    let refuse = |pointer: &str, value: Option<Value>, code: &str, rule: &str| {
        let mut definition = northstar_definition();
        set(&mut definition, pointer, value);
        rehash(&mut definition);
        let error = admit(&definition).unwrap_err();
        assert_eq!(error.code(), code, "{pointer}: {error}");
        assert!(error.to_string().contains(rule), "{pointer}: {error}");
    };
    refuse(
        "/content/inputs/0/coverage",
        None,
        "encoding",
        "$.content.inputs[0].coverage",
    );
    refuse(
        "/content/inputs/0/coverage",
        Some(json!("unknown")),
        "encoding",
        "$.content.inputs[0].coverage",
    );
    refuse(
        "/content/inputs/2/coverage",
        Some(json!("partial")),
        "encoding",
        "records input requires complete coverage",
    );
    let mut partial = northstar_definition();
    set(
        &mut partial,
        "/content/inputs/0/coverage",
        Some(json!("partial")),
    );
    rehash(&mut partial);
    assert!(admit(&partial).is_ok());

    // The window-derived denominator needs a whole-minute window.
    let rate = "/content/views/5/query";
    let definition = northstar_definition();
    assert_eq!(
        definition.pointer(&format!("{rate}/operations/1/denominator")),
        Some(&json!({"type": "window_minutes"}))
    );
    refuse(
        &format!("{rate}/window"),
        None,
        "encoding",
        "window_minutes denominator requires a window",
    );
    refuse(
        &format!("{rate}/window/end"),
        Some(json!("2026-10-22T10:10:30Z")),
        "encoding",
        "window must be a whole number of minutes",
    );
    refuse(
        &format!("{rate}/operations/1/denominator"),
        Some(json!({"type": "window_minutes", "minutes": 10})),
        "unknown_field",
        "denominator.minutes",
    );
    let mut spanning = northstar_definition();
    set(
        &mut spanning,
        &format!("{rate}/window"),
        Some(
            json!({"start": "2024-02-28T23:59:00Z", "end": "2024-03-01T00:01:00Z", "bounds": "half_open"}),
        ),
    );
    rehash(&mut spanning);
    assert!(admit(&spanning).is_ok());

    // Each schema version admits only its own shape.
    let mut edition_one_shape = retained("northstar")["definition"].clone();
    edition_one_shape["schema_version"] = json!(2);
    let error = admit(&edition_one_shape).unwrap_err();
    assert_eq!(error.code(), "encoding");
    assert!(
        error.to_string().contains("$.content.inputs[0].coverage"),
        "{error}"
    );
    let mut ahead = northstar_definition();
    ahead["schema_version"] = json!(3);
    assert_eq!(admit(&ahead).unwrap_err().code(), "encoding");
}

#[test]
fn edition_one_definitions_still_admit() {
    let lock: Value = serde_json::from_str(LOCK).unwrap();
    for (path, identity) in EDITION_ONE {
        let (_, text) = FIXTURES.iter().find(|(name, _)| *name == path).unwrap();
        assert_eq!(hex(&Sha256::digest(text.as_bytes())), identity, "{path}");
        assert_eq!(lock["artifacts"][path], identity, "{path}");
    }

    // Every edition-one vector is retained verbatim and reproduces unchanged.
    let current = locked("contracts/fixtures/canonical-vectors.json");
    let vectors = retained("canonical-vectors");
    assert_eq!(vectors.as_array().unwrap().len(), 6);
    for vector in vectors.as_array().unwrap() {
        let name = vector["name"].as_str().unwrap();
        assert!(current.as_array().unwrap().contains(vector), "{name}");
        let canonical = encode(&vector["value"]).unwrap();
        assert_eq!(hex(&canonical), vector["utf8_hex"], "{name}");
        assert_eq!(
            digest(digest::RESULT, &canonical),
            vector["digest"],
            "{name}"
        );
    }

    // Stored edition-one definitions admit unchanged at schema version 1.
    for name in ["northstar", "spend-review"] {
        let bundle = retained(name);
        let definition = &bundle["definition"];
        let admitted = admit(definition).unwrap();
        assert_eq!(admitted.digest, definition["digest"], "{name}");
        assert_eq!(bundle["publication"]["definition_digest"], admitted.digest);
        assert_eq!(bundle["receipt"]["definition_digest"], admitted.digest);
        assert_eq!(
            (
                admitted.schema_version,
                admitted.renderer_version,
                admitted.operator_version
            ),
            (1, 1, 1),
            "{name}"
        );
        let contracts = bundle["publication"]["input_contract_digests"]
            .as_array()
            .unwrap();
        for (input, contract) in definition["content"]["inputs"]
            .as_array()
            .unwrap()
            .iter()
            .zip(contracts)
        {
            assert_eq!(
                contract["digest"],
                digest(digest::INPUT_CONTRACT, &encode(input).unwrap())
            );
        }
    }

    // Edition-one negative vectors keep their verdicts against edition-one bundles.
    assert_eq!(
        negative_vectors(
            "contracts/fixtures/impl-2026-10-28.1/negative-vectors.json",
            retained
        ),
        19
    );

    // An edition-two member is not part of an edition-one definition.
    let mut definition = retained("northstar")["definition"].clone();
    definition["content"]["inputs"][0]["coverage"] = json!("complete");
    rehash(&mut definition);
    assert_eq!(
        admit(&definition),
        Err(UnknownField("$.content.inputs[0].coverage".into()))
    );
    let mut definition = retained("northstar")["definition"].clone();
    definition["content"]["views"][0]["query"] = json!({
        "operator_version": 1, "inputs": ["events"], "null_policy": "unknown",
        "window": {"start": "2026-10-22T10:00:00Z", "end": "2026-10-22T10:10:00Z", "bounds": "half_open"},
        "operations": [
            {"type": "aggregate", "group_by": [], "measures": [{"id": "total_bytes", "operation": "sum", "field": {"input_id": "events", "field_id": "bytes"}}]},
            {"type": "ratio", "numerator": "total_bytes", "denominator": {"type": "window_minutes"}, "output_field": "rate", "output_unit": "byte_per_minute", "zero_denominator": "error", "rounding": "exact_rational"}
        ]
    });
    rehash(&mut definition);
    let error = admit(&definition).unwrap_err();
    assert_eq!(error.code(), "encoding");
    assert!(
        error.to_string().contains("operations[1].denominator.type"),
        "{error}"
    );
}

/// APP-107 amendment: declared guards on transitions and initial values on a
/// filing create are admitted exactly as validate.py admits them, and the
/// same hostile shapes are refused with validate.py's messages.
#[test]
fn declared_guards_and_initial_values_match_validate_py() {
    let library = |name: &str| -> Value {
        let path = format!(
            "{}/../contracts/fixtures/library/{name}.json",
            env!("CARGO_MANIFEST_DIR")
        );
        serde_json::from_str::<Value>(&std::fs::read_to_string(path).unwrap()).unwrap()
            ["definition"]
            .clone()
    };
    for name in [
        "purchase-requests",
        "deal-desk",
        "time-off",
        "vendor-invoices",
        "access-requests",
    ] {
        assert!(admit(&library(name)).is_ok(), "{name}");
    }
    let base = library("purchase-requests");
    for (pointer, value, code, rule) in [
        (
            "/content/commands/1/transitions/0/when/field_id",
            r#""nope""#,
            "encoding",
            "unknown guard field",
        ),
        (
            "/content/commands/1/transitions/0/when/value",
            r#"{"type":"text","value":"5000"}"#,
            "encoding",
            "guard value type/unit mismatch",
        ),
        (
            "/content/commands/1/transitions/0/when/value",
            r#"{"type":"null"}"#,
            "encoding",
            "guard value type/unit mismatch",
        ),
        (
            "/content/commands/1/transitions/0/when",
            r#"{"field_id":"vendor","comparison":"gt","value":{"type":"text","value":"x"}}"#,
            "encoding",
            "ordered field",
        ),
        (
            "/content/commands/1/transitions/0/when/comparison",
            r#""like""#,
            "unregistered_operator",
            "",
        ),
        (
            "/content/commands/1/transitions/0/when/sql",
            r#""1=1""#,
            "executable_content",
            "",
        ),
        (
            "/content/commands/0/initial/0/value",
            r#""paid""#,
            "encoding",
            "unknown initial value",
        ),
        (
            "/content/commands/0/initial/0/field_id",
            r#""item""#,
            "encoding",
            "initial requires enum field",
        ),
        ("/content/commands/0/initial", r#"[]"#, "encoding", ""),
        (
            "/content/commands/1/initial",
            r#"[{"field_id":"status","value":"submitted"}]"#,
            "encoding",
            "initial values belong to a filing create",
        ),
    ] {
        let mut definition = base.clone();
        set(
            &mut definition,
            pointer,
            Some(serde_json::from_str(value).unwrap()),
        );
        rehash(&mut definition);
        let error = admit(&definition).expect_err(pointer);
        assert_eq!(error.code(), code, "{pointer}: {error}");
        assert!(error.to_string().contains(rule), "{pointer}: {error}");
    }
}

#[test]
fn stored_definitions_that_predate_the_authoring_rules_still_admit() {
    // Edition impl-2026-10-31.4 (APP-129, Victor's option A): beta's stored
    // Expense claims revision (seeded at 0c3261b) declares no `initial` for the
    // governed `status` its filing create writes. Rust admission admits it, as
    // contracts/validate.py's stored-document verdict does; the APP-113 rule
    // judges new content only, and storage's command-time fence
    // (`Declaration::decided`) protects stored definitions.
    let bundle = locked("contracts/fixtures/stored/expense-claims-d70710d3.json");
    let definition = &bundle["definition"];
    assert_eq!(
        definition["digest"],
        "sha256:d70710d345d807be6893bb88cf73eacdbf3a8e1ebea94de59f2c21c52453d0de"
    );
    let admitted = admit(definition).unwrap();
    assert_eq!(admitted.digest, definition["digest"].as_str().unwrap());
}

#[test]
fn private_entries_and_reviewer_only_commands_match_validate_py() {
    // Edition impl-2026-11-14.1 (APP-191, D7 and D8): a record schema may
    // declare `visibility: "own"` and a command `reviewer_only: true`, at
    // schema versions 1 and 2. Absence means shared and contributor; the
    // explicit alternatives (`"shared"`, `false`) are refused so that each
    // meaning has one encoding, and each member is refused on the other shape.
    for (label, mut definition) in [("v2", northstar_definition()), ("v1", rich_definition())] {
        set(
            &mut definition,
            "/content/record_schemas/0/visibility",
            Some(json!("own")),
        );
        set(
            &mut definition,
            "/content/commands/0/reviewer_only",
            Some(json!(true)),
        );
        rehash(&mut definition);
        let admitted = admit(&definition).unwrap_or_else(|e| panic!("{label}: {e}"));
        let content = decode(&admitted.canonical).unwrap();
        assert_eq!(content["record_schemas"][0]["visibility"], "own", "{label}");
        assert_eq!(content["commands"][0]["reviewer_only"], true, "{label}");
    }
    // An escaped spelling never reaches storage: the document decodes
    // `"\u006fwn"` to `own` and the canonical bytes carry it literally, so
    // the database's `owner_only` derivation (0024) sees one spelling.
    let mut escaped = northstar_definition();
    set(
        &mut escaped,
        "/content/record_schemas/0/visibility",
        Some(json!("own")),
    );
    rehash(&mut escaped);
    let text = serde_json::to_string(&escaped)
        .unwrap()
        .replace(r#""visibility":"own""#, r#""visibility":"\u006fwn""#);
    assert!(text.contains(r#"\u006fwn"#));
    let admitted = admit_definition(text.as_bytes()).unwrap();
    let canonical = String::from_utf8(admitted.canonical.clone()).unwrap();
    assert!(canonical.contains(r#""visibility":"own""#));
    assert!(!canonical.contains(r#"\u"#));
    for (pointer, value, code, detail) in [
        (
            "/content/record_schemas/0/visibility",
            json!("shared"),
            "encoding",
            "$.content.record_schemas[0].visibility: expected one of own",
        ),
        (
            "/content/record_schemas/0/visibility",
            json!("everyone"),
            "encoding",
            "$.content.record_schemas[0].visibility",
        ),
        (
            "/content/record_schemas/0/visibility",
            json!(true),
            "encoding",
            "$.content.record_schemas[0].visibility",
        ),
        (
            "/content/commands/0/reviewer_only",
            json!(false),
            "encoding",
            "$.content.commands[0].reviewer_only: expected true",
        ),
        (
            "/content/commands/0/reviewer_only",
            json!("reviewer"),
            "encoding",
            "$.content.commands[0].reviewer_only",
        ),
        (
            "/content/commands/0/reviewer_only",
            json!(1),
            "encoding",
            "$.content.commands[0].reviewer_only",
        ),
        (
            "/content/commands/0/visibility",
            json!("own"),
            "unknown_field",
            "$.content.commands[0].visibility",
        ),
        (
            "/content/record_schemas/0/reviewer_only",
            json!(true),
            "unknown_field",
            "$.content.record_schemas[0].reviewer_only",
        ),
        (
            "/content/inputs/0/visibility",
            json!("own"),
            "unknown_field",
            "$.content.inputs[0].visibility",
        ),
    ] {
        let mut definition = northstar_definition();
        set(&mut definition, pointer, Some(value.clone()));
        rehash(&mut definition);
        let error = admit(&definition).expect_err(pointer);
        assert_eq!(error.code(), code, "{pointer} = {value}: {error}");
        assert!(
            error.to_string().contains(detail),
            "{pointer} = {value}: {error}"
        );
    }
}

/// Edition impl-2026-11-14.2's negative vectors (ADR-020 §11), in file order
/// after the retained list; `contracts/test_contracts.py` `RELEASE_C_VECTORS`.
#[rustfmt::skip]
const RELEASE_C_VECTORS: [&str; 57] = [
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
];

/// ADR-020 §2: the explicit alternatives refused so that each meaning has one
/// encoding; `contracts/test_contracts.py` `ONE_ENCODING_VECTORS`.
#[rustfmt::skip]
const ONE_ENCODING_VECTORS: [&str; 11] = [
    "group_by beside group_field refused", "now in a query filter refused",
    "now in a transition's when refused", "now in an initial rule's when refused",
    "now in closed_when refused", "one_per_creator on a shared schema refused",
    "set_now on a writable field refused", "empty multi_enum value refused",
    "multi_enum value out of declaration order refused", "now offset_seconds zero refused",
    "countdown offset_seconds zero refused",
];

fn participation() -> Value {
    locked("contracts/fixtures/participation.json")
}

#[test]
fn participation_grammar_admits_with_validate_py_identities() {
    // Edition impl-2026-11-14.2 (ADR-020 §10): the worked example at schema
    // versions 2 and 1 and the multi-select definition admit with the digests
    // validate.py computed (make_fixtures.py), and the canonical bytes storage
    // keeps carry every new member.
    let specimen = participation();
    for (member, version) in [("definition", 2), ("definition_v1", 1), ("multi_select", 2)] {
        let definition = &specimen[member];
        let admitted = admit(definition).unwrap_or_else(|e| panic!("{member}: {e}"));
        assert_eq!(admitted.digest, definition["digest"], "{member}");
        assert_eq!(admitted.schema_version, version, "{member}");
        assert_eq!(
            decode(&admitted.canonical).unwrap(),
            definition["content"],
            "{member}"
        );
    }
    let canonical = String::from_utf8(admit(&specimen["definition"]).unwrap().canonical).unwrap();
    for member in [
        r#""one_per_creator":["item"]"#,
        r#""via":"item""#,
        r#"{"offset_seconds":-30,"type":"now"}"#,
        r#""set_now":["opened_at"]"#,
        r#""kind":"countdown""#,
        r#""group_by":"creator""#,
        r#""op":"matches""#,
        r#""limit":50"#,
    ] {
        assert!(canonical.contains(member), "{member}");
    }
    // Version 1 is version 2 without input coverage.
    let mut stripped = specimen["definition"]["content"].clone();
    for input in stripped["inputs"].as_array_mut().unwrap() {
        input.as_object_mut().unwrap().remove("coverage");
    }
    assert_eq!(stripped, specimen["definition_v1"]["content"]);
    // The receipt names a countdown; the registries publish the kind.
    admit_record_components_receipt(&specimen["components_receipt"]).unwrap();
    assert_eq!(
        specimen["components_receipt"]["components"][0]["kind"],
        "countdown"
    );
    assert!(RENDERERS.contains(&"countdown") && RECORD_KINDS.contains(&"countdown"));
    assert_eq!(RENDERERS.len(), 15);
    assert!(specimen["publication"]["renderers"]
        .as_array()
        .unwrap()
        .contains(&json!({"kind": "countdown", "version": 1})));
    // Absent members keep today's meaning: the same app without them admits.
    let mut older = specimen["definition"].clone();
    let content = &mut older["content"];
    content["record_schemas"][1]
        .as_object_mut()
        .unwrap()
        .remove("one_per_creator");
    for command in content["commands"].as_array_mut().unwrap() {
        let command = command.as_object_mut().unwrap();
        command.remove("requires");
        command.remove("set_now");
    }
    content["views"]
        .as_array_mut()
        .unwrap()
        .retain(|view| view["kind"] != "countdown");
    content["views"][3]["records"] = json!({"version": 1, "input_id": "responses", "schema_id": "responses", "group_field": "choice", "measure": {"op": "count"}});
    content["default_layout"]
        .as_array_mut()
        .unwrap()
        .retain(|position| position["view_id"] != "timer");
    rehash(&mut older);
    admit(&older).unwrap();
}

#[test]
fn release_c_vectors_match_validate_py() {
    // Every vector the edition adds, by name and in order after the retained
    // list, is refused by Rust admission with validate.py's verdict.
    // This edition's own list is retained in fixtures/impl-2026-11-14.2/
    // (edition impl-2026-12-02.1 extends the current list again).
    let current = locked("contracts/fixtures/impl-2026-11-14.2/negative-vectors.json");
    let retained = locked("contracts/fixtures/impl-2026-11-14.1/negative-vectors.json");
    let (kept, added) = current
        .as_array()
        .unwrap()
        .split_at(retained.as_array().unwrap().len());
    assert_eq!(kept, retained.as_array().unwrap().as_slice());
    let names: Vec<&str> = added.iter().map(|v| v["name"].as_str().unwrap()).collect();
    assert_eq!(names, RELEASE_C_VECTORS);
    for vector in added {
        assert!(judge_vector(vector, bundle), "{}", vector["name"]);
    }
}

/// Edition impl-2026-12-02.1 (APP-236): the vectors it adds, in order, after
/// edition impl-2026-11-14.2's retained list; `contracts/test_contracts.py`
/// `LOCKED_VECTORS`.
const LOCKED_VECTORS: [&str; 4] = [
    "locked carrying a recovery view refused",
    "locked carrying the current revision refused",
    "locked at another status refused",
    "locked with Retry-After refused",
];

#[test]
fn locked_vectors_match_validate_py() {
    // Every vector edition impl-2026-12-02.1 adds, by name and in order after
    // the retained list, is refused by Rust admission with validate.py's verdict.
    // This edition's own list is retained in fixtures/impl-2026-12-02.1/
    // (edition impl-2026-12-03.1 extends the current list again).
    let current = locked("contracts/fixtures/impl-2026-12-02.1/negative-vectors.json");
    let retained = locked("contracts/fixtures/impl-2026-11-14.2/negative-vectors.json");
    let (kept, added) = current
        .as_array()
        .unwrap()
        .split_at(retained.as_array().unwrap().len());
    assert_eq!(kept, retained.as_array().unwrap().as_slice());
    let names: Vec<&str> = added.iter().map(|v| v["name"].as_str().unwrap()).collect();
    assert_eq!(names, LOCKED_VECTORS);
    for vector in added {
        assert!(judge_vector(vector, bundle), "{}", vector["name"]);
    }
}

/// Edition impl-2026-12-03.1 (APP-242, ADR-020 §17.50 to §17.53): the vectors
/// it adds, in order, after edition impl-2026-12-02.1's retained list;
/// `contracts/test_contracts.py` `KEYED_RULES_VECTORS`. Each carries
/// `new_content: true`.
const KEYED_RULES_VECTORS: [&str; 10] = [
    "matches ranking over a list without one_per_creator refused",
    "matches summary over a list without one_per_creator refused",
    "matches ranking fields omitting a key field refused",
    "matches summary fields omitting a key field refused",
    "one_per_creator key in a transition create's writable fields refused",
    "set_now naming a one_per_creator key refused",
    "initial naming a one_per_creator key refused",
    "multi_enum field on a source input refused",
    // APP-242 review, minor 1: edition impl-2026-10-31.4's two authoring
    // rules, which Rust admission's authoring verdict now judges as well.
    "duplicate transition in new content refused",
    "filing create writing a governed enum field without initial refused",
];

/// APP-242 review, nit 3: the `new_content` vectors whose one-path change
/// cannot leave a document the stored-document verdict admits (the key that
/// `set_now` names must also be written by the filing create, which `set_now`
/// forbids; the retyped source field is a lookup operand);
/// `no_command_stamps_or_starts_a_key_and_no_source_input_is_multi_enum`
/// shows each stored shape keeps its verdict instead.
/// `contracts/test_contracts.py` `STORED_SHAPE_ELSEWHERE`.
const STORED_SHAPE_ELSEWHERE: [&str; 2] = [
    "set_now naming a one_per_creator key refused",
    "multi_enum field on a source input refused",
];

fn keyed_review() -> Value {
    bundle("keyed-review")["definition"].clone()
}

/// The specimen after `change`, its digest kept consistent.
fn keyed_review_with(change: impl FnOnce(&mut Value)) -> Value {
    let mut definition = keyed_review();
    change(&mut definition["content"]);
    rehash(&mut definition);
    definition
}

#[test]
fn the_authoring_verdict_holds_edition_10_31_4_rules_in_validate_py_order() {
    // APP-242 review, minor 1: admit_new_definition is validate.py's
    // validate(.., new_content=True) whole, edition impl-2026-10-31.4's two
    // rules included; each stored shape keeps its verdict.
    let duplicated = keyed_review_with(|content| {
        let again = content["commands"][5]["transitions"][0].clone();
        content["commands"][5]["transitions"]
            .as_array_mut()
            .unwrap()
            .push(again);
    });
    refused_as_new(&duplicated, "duplicate transition");
    admit(&duplicated).unwrap();
    let unstarted = keyed_review_with(|content| {
        content["commands"][3]
            .as_object_mut()
            .unwrap()
            .remove("initial");
    });
    refused_as_new(
        &unstarted,
        "create writing a governed enum field requires initial",
    );
    admit(&unstarted).unwrap();
    // validate.py's position: the command loop runs after the keyed loop and
    // before the views, so with the matches rule also broken the duplicate is
    // the first refusal.
    let both = keyed_review_with(|content| {
        content["record_schemas"][1]
            .as_object_mut()
            .unwrap()
            .remove("one_per_creator");
        let again = content["commands"][5]["transitions"][0].clone();
        content["commands"][5]["transitions"]
            .as_array_mut()
            .unwrap()
            .push(again);
    });
    refused_as_new(&both, "duplicate transition");
}

/// The authoring verdict refuses `definition` with exactly `rule`.
fn refused_as_new(definition: &Value, rule: &str) {
    let error = admit_new(definition).expect_err(rule);
    assert_eq!(error.code(), "encoding", "{rule}: {error}");
    assert!(
        error.to_string().ends_with(&format!(": {rule}")),
        "{rule}: {error}"
    );
}

#[test]
fn keyed_rules_vectors_match_validate_py() {
    // Every vector edition impl-2026-12-03.1 adds, by name and in order after
    // the retained list, is refused by Rust's authoring verdict with
    // validate.py's message; none of the retained vectors asks for that
    // verdict. This edition's own list is retained in
    // fixtures/impl-2026-12-03.1/ (edition impl-2026-12-03.2 extends the
    // current list again).
    let current = locked("contracts/fixtures/impl-2026-12-03.1/negative-vectors.json");
    let retained = locked("contracts/fixtures/impl-2026-12-02.1/negative-vectors.json");
    let (kept, added) = current
        .as_array()
        .unwrap()
        .split_at(retained.as_array().unwrap().len());
    assert_eq!(kept, retained.as_array().unwrap().as_slice());
    assert!(kept
        .iter()
        .all(|vector| vector.get("new_content").is_none()));
    let names: Vec<&str> = added.iter().map(|v| v["name"].as_str().unwrap()).collect();
    assert_eq!(names, KEYED_RULES_VECTORS);
    assert!(STORED_SHAPE_ELSEWHERE
        .iter()
        .all(|name| KEYED_RULES_VECTORS.contains(name)));
    for vector in added {
        assert_eq!(vector["new_content"], true, "{}", vector["name"]);
        assert!(judge_vector(vector, bundle), "{}", vector["name"]);
    }
}

#[test]
fn keyed_review_specimen_meets_both_verdicts_with_validate_py_identity() {
    // The specimen (make_fixtures.keyed_review) admits under the stored and
    // the authoring verdict with the digest validate.py computed: a keyed
    // list whose transition create lists no key field, scored by `matches`.
    let specimen = keyed_review();
    for verdict in [admit, admit_new] {
        let admitted = verdict(&specimen).unwrap();
        assert_eq!(admitted.digest, specimen["digest"]);
        assert_eq!(admitted.schema_version, 2);
        assert_eq!(decode(&admitted.canonical).unwrap(), specimen["content"]);
    }
    let accept = &specimen["content"]["commands"][5];
    assert_eq!(accept["operation"], "create");
    assert_eq!(accept["writable_fields"], json!(["status"]));
    assert_eq!(accept["transitions"].as_array().unwrap().len(), 1);
    // Every earlier worked example still meets the authoring verdict; the
    // retained multi-select specimen keeps its stored verdict, is refused as
    // new content by the new rule alone, and keyed on its compared field
    // meets the authoring verdict.
    let participation = participation();
    for member in ["definition", "definition_v1"] {
        admit_new(&participation[member]).unwrap();
    }
    let mut multi_select = participation["multi_select"].clone();
    admit(&multi_select).unwrap();
    refused_as_new(
        &multi_select,
        "matches measure requires a one_per_creator schema",
    );
    multi_select["content"]["record_schemas"][0]["one_per_creator"] = json!(["title"]);
    rehash(&mut multi_select);
    admit_new(&multi_select).unwrap();
    // The other bundles' definitions and the stored-data vector too.
    for name in ["northstar", "spend-review"] {
        admit_new(&bundle(name)["definition"]).unwrap();
    }
}

#[test]
fn matches_scores_only_a_keyed_list_whose_key_fields_are_compared() {
    // APP-204 review, finding 1 (ADR-020 §17.50): over an unkeyed list a
    // member who files the same right answer five times scores five; with a
    // key field the measure does not compare, one person's entries under two
    // keys could match one expected entry. The ranking (view 4), then the
    // summary (view 5), each as the only `matches` view. New content only: a
    // stored definition of either shape keeps its verdict.
    for (view, other) in [(4_usize, 5_usize), (5, 4)] {
        let alone = |content: &mut Value| {
            content["views"].as_array_mut().unwrap().remove(other);
            content["default_layout"]
                .as_array_mut()
                .unwrap()
                .remove(other);
        };
        admit_new(&keyed_review_with(alone)).unwrap();
        let unkeyed = keyed_review_with(|content| {
            alone(content);
            content["record_schemas"][1]
                .as_object_mut()
                .unwrap()
                .remove("one_per_creator");
        });
        refused_as_new(
            &unkeyed,
            "matches measure requires a one_per_creator schema",
        );
        admit(&unkeyed).unwrap();
        let partial = keyed_review_with(|content| {
            alone(content);
            content["views"][view.min(4)]["records"]["measure"]["fields"] = json!(["choice"]);
        });
        refused_as_new(&partial, "matches fields must include every key field");
        admit(&partial).unwrap();
    }
    // A count over the same unkeyed list is not a score.
    admit_new(&keyed_review_with(|content| {
        content["record_schemas"][1]
            .as_object_mut()
            .unwrap()
            .remove("one_per_creator");
        for view in [4, 5] {
            content["views"][view]["records"]["measure"] = json!({"op": "count"});
        }
    }))
    .unwrap();
    // A key of two fields: the measure compares both.
    admit_new(&keyed_review_with(|content| {
        content["record_schemas"][1]["one_per_creator"] = json!(["item", "choice"]);
    }))
    .unwrap();
}

#[test]
fn only_a_filing_create_writes_the_key() {
    // APP-203 review, finding 3 (ADR-020 §17.51): a decision form that offers
    // the key field could give one person two entries for one key.
    let listed = keyed_review_with(|content| {
        content["commands"][5]["writable_fields"] = json!(["item", "status"]);
    });
    refused_as_new(
        &listed,
        "a transition create on a keyed schema cannot write a key field",
    );
    // Edition impl-2026-11-14.2 required exactly that shape, so a stored
    // definition that has it keeps loading.
    admit(&listed).unwrap();
    // A filing create still writes every key field and an update still none,
    // under both verdicts.
    let unwritten = keyed_review_with(|content| {
        content["commands"][3]["writable_fields"] = json!(["choice", "status"]);
    });
    let updated = keyed_review_with(|content| {
        let accept = &mut content["commands"][5];
        accept["operation"] = json!("update");
        accept["transitions"] = json!([]);
        accept["writable_fields"] = json!(["item", "status"]);
    });
    for verdict in [admit, admit_new] {
        for (definition, rule) in [
            (
                &unwritten,
                "a create on a keyed schema must write every key field",
            ),
            (
                &updated,
                "an update on a keyed schema cannot write a key field",
            ),
        ] {
            let error = verdict(definition).expect_err(rule);
            assert!(error.to_string().ends_with(rule), "{rule}: {error}");
        }
    }
}

#[test]
fn no_command_stamps_or_starts_a_key_and_no_source_input_is_multi_enum() {
    // APP-202 review, minor 1 (b), nit 2 and nit 3 (ADR-020 §17.52, §17.53):
    // new content only; each stored shape keeps its verdict.
    let restamped = keyed_review_with(|content| {
        content["record_schemas"][1]["one_per_creator"] = json!(["item", "answered_at"]);
        let respond = content["commands"][3].as_object_mut().unwrap();
        respond.remove("set_now");
        respond["writable_fields"]
            .as_array_mut()
            .unwrap()
            .push(json!("answered_at"));
        content["commands"].as_array_mut().unwrap().push(json!({
            "id": "restamp", "record_schema_id": "responses", "operation": "update",
            "writable_fields": ["choice"], "transitions": [], "set_now": ["answered_at"]
        }));
    });
    refused_as_new(&restamped, "set_now cannot name a key field");
    admit(&restamped).unwrap();
    let started = keyed_review_with(|content| {
        content["record_schemas"][1]["one_per_creator"] = json!(["item", "status"]);
    });
    refused_as_new(&started, "initial cannot name a key field");
    admit(&started).unwrap();
    let mut northstar = northstar_definition();
    northstar["content"]["inputs"][1]["fields"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id": "tags", "value_type": {"type": "multi_enum", "values": ["a", "b"]}, "nullable": true}));
    rehash(&mut northstar);
    refused_as_new(&northstar, "source input field cannot be multi_enum");
    admit(&northstar).unwrap();
}

#[test]
fn each_meaning_has_one_encoding_in_both_validators() {
    // ADR-020 §2: `group_by` beside `group_field`, `now` outside `requires`,
    // `one_per_creator` on a shared schema, `set_now` on a writable field, an
    // empty or out-of-order `multi_enum` value and an explicit zero offset are
    // refused, each by its own vector (validate.py judges the same list).
    let vectors = locked("contracts/fixtures/negative-vectors.json");
    for name in ONE_ENCODING_VECTORS {
        let vector = vectors
            .as_array()
            .unwrap()
            .iter()
            .find(|vector| vector["name"] == name)
            .unwrap_or_else(|| panic!("{name} is authored"));
        assert!(judge_vector(vector, bundle), "{name}");
    }
}

#[test]
fn multi_enum_values_are_an_ordered_subset() {
    let base = participation()["multi_select"].clone();
    let guarded = |values: Value| {
        let mut definition = base.clone();
        definition["content"]["commands"][0]["requires"] = json!([
            {"field_id": "tags", "comparison": "eq", "value": {"type": "multi_enum", "values": values}}
        ]);
        rehash(&mut definition);
        admit(&definition).unwrap_err().to_string()
    };
    // In declaration order the literal is typed; the guard is then refused for
    // its multi_enum field.
    for values in [
        json!(["red"]),
        json!(["red", "blue"]),
        json!(["red", "green", "blue"]),
    ] {
        assert!(
            guarded(values.clone()).contains("guard field cannot be multi_enum"),
            "{values}"
        );
    }
    for values in [
        json!(["blue", "red"]),
        json!(["green", "red"]),
        json!(["red", "purple"]),
    ] {
        assert!(
            guarded(values.clone()).contains("guard value type/unit mismatch"),
            "{values}"
        );
    }
    for values in [json!([]), json!(["red", "red"]), json!(["Red"])] {
        assert!(
            guarded(values.clone()).contains("requires[0].value.values"),
            "{values}"
        );
    }
}

#[test]
fn problem_bodies_match_validate_py() {
    // The registry is schema.json's; every earlier body and the two 422s admit.
    let schema: Value =
        serde_json::from_str(include_str!("../../../contracts/schema.json")).unwrap();
    let registered: Vec<&str> = schema["$defs"]["problem"]["properties"]["code"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .map(|code| code.as_str().unwrap())
        .collect();
    assert_eq!(registered, PROBLEM_CODES);
    for body in locked("contracts/fixtures/command-recovery.json")["problems"]
        .as_array()
        .unwrap()
    {
        admit_problem(body).unwrap_or_else(|e| panic!("{body}: {e}"));
    }
    let specimen = participation();
    for code in ["requirement_not_met", "unchanged"] {
        admit_problem(&specimen[code]).unwrap();
    }
    // Edition impl-2026-12-02.1 (APP-236): `locked` is a 422 carrying the
    // code alone, under the same rules.
    admit_problem(&bundle("locked-entry")["locked"]).unwrap();
    for (body, rule) in [
        (json!({"status": 404, "code": "locked"}), "locked is 422"),
        (json!({"status": 409, "code": "locked"}), "locked is 422"),
        (
            json!({"status": 422, "code": "locked", "limit": "task_queue"}),
            "only a 429",
        ),
    ] {
        let error = admit_problem(&body).unwrap_err();
        assert!(error.to_string().contains(rule), "{body}: {error}");
    }
    admit_problem(&json!({"status": 429, "code": "limit_exceeded", "limit": "task_queue", "retry_after_seconds": 7})).unwrap();
    for (body, code, rule) in [
        (
            json!({"status": 422, "code": "payload_too_large"}),
            "encoding",
            "payload_too_large is 413",
        ),
        (
            json!({"status": 422, "code": "narrow_the_sql"}),
            "encoding",
            "$.code",
        ),
        (
            json!({"status": 200, "code": "source_deleted"}),
            "encoding",
            "$.status",
        ),
        (
            json!({"status": 422, "code": "unchanged", "note": "x"}),
            "unknown_field",
            "$.note",
        ),
        (
            json!({"status": 422, "code": "unchanged", "limit": "task_queue"}),
            "encoding",
            "only a 429",
        ),
        (
            json!({"status": 409, "code": "conflict"}),
            "encoding",
            "only a conflict carries one",
        ),
        (
            json!({"status": 409, "code": "in_flight"}),
            "encoding",
            "in_flight and busy are 409",
        ),
        (
            json!({"status": 429, "code": "limit_exceeded", "limit": "task_queue", "retry_after_seconds": true}),
            "encoding",
            "$.retry_after_seconds",
        ),
        (
            json!({"status": 412, "code": "stale", "current_revision": {"publication_id": null}}),
            "encoding",
            "$.current_revision",
        ),
        (
            json!({"status": 422, "code": "requirement_not_met", "current_revision": {"publication_id": null, "definition_revision_id": null, "definition_digest": null, "work_version": null}}),
            "encoding",
            "only stale carries one",
        ),
    ] {
        let error = admit_problem(&body).unwrap_err();
        assert_eq!(error.code(), code, "{body}: {error}");
        assert!(error.to_string().contains(rule), "{body}: {error}");
    }
}

/// Edition impl-2026-12-03.2 (APP-170, ADR-018 amendment of 2026-12-03): the
/// vectors it adds, in order, after edition impl-2026-12-03.1's retained
/// list; `contracts/test_contracts.py` `VISIBILITY_VECTORS`. None carries
/// `new_content`: both verdicts refuse each one.
const VISIBILITY_VECTORS: [&str; 10] = [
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
];

fn component_visibility() -> Value {
    bundle("component-visibility")["definition"].clone()
}

/// The specimen after `change`, its digest kept consistent.
fn component_visibility_with(change: impl FnOnce(&mut Value)) -> Value {
    let mut definition = component_visibility();
    change(&mut definition["content"]);
    rehash(&mut definition);
    definition
}

/// Both verdicts refuse `definition` with exactly `rule`.
fn refused_by_both(definition: &Value, rule: &str) {
    for verdict in [admit, admit_new] {
        let error = verdict(definition).expect_err(rule);
        assert_eq!(error.code(), "encoding", "{rule}: {error}");
        assert!(
            error.to_string().ends_with(&format!(": {rule}")),
            "{rule}: {error}"
        );
    }
}

#[test]
fn visibility_vectors_match_validate_py() {
    // Every vector edition impl-2026-12-03.2 adds, by name and in order after
    // the retained list, is refused by Rust admission with validate.py's
    // verdict; none asks for the authoring verdict.
    let current = locked("contracts/fixtures/negative-vectors.json");
    let retained = locked("contracts/fixtures/impl-2026-12-03.1/negative-vectors.json");
    let (kept, added) = current
        .as_array()
        .unwrap()
        .split_at(retained.as_array().unwrap().len());
    assert_eq!(kept, retained.as_array().unwrap().as_slice());
    let names: Vec<&str> = added.iter().map(|v| v["name"].as_str().unwrap()).collect();
    assert_eq!(names, VISIBILITY_VECTORS);
    for vector in added {
        assert!(vector.get("new_content").is_none(), "{}", vector["name"]);
        assert_eq!(vector["fixture"], "component-visibility");
        assert!(judge_vector(vector, bundle), "{}", vector["name"]);
    }
}

#[test]
fn component_visibility_specimen_meets_both_verdicts_with_validate_py_identity() {
    // The specimen (make_fixtures.component_visibility) admits under both
    // verdicts with the digest validate.py computed. Its hidden view keeps
    // its layout position and its section.
    let specimen = component_visibility();
    for verdict in [admit, admit_new] {
        let admitted = verdict(&specimen).unwrap();
        assert_eq!(admitted.digest, specimen["digest"]);
        assert_eq!(decode(&admitted.canonical).unwrap(), specimen["content"]);
    }
    let content = &specimen["content"];
    assert_eq!(content["presentation"]["hidden"], json!(["count"]));
    assert!(content["default_layout"]
        .as_array()
        .unwrap()
        .iter()
        .any(|position| position["view_id"] == "count"));
    assert!(content["presentation"]["sections"][0]["components"]
        .as_array()
        .unwrap()
        .contains(&json!("count")));
    // Showing it again is the same definition without the member: only the
    // presentation differs, so visibility changes no input, schema, command,
    // view, filter or layout.
    let shown = component_visibility_with(|content| {
        content["presentation"]
            .as_object_mut()
            .unwrap()
            .remove("hidden");
    });
    let admitted = admit(&shown).unwrap();
    assert_ne!(admitted.digest, specimen["digest"]);
    let mut left = shown["content"].clone();
    let mut right = specimen["content"].clone();
    left.as_object_mut().unwrap().remove("presentation");
    right.as_object_mut().unwrap().remove("presentation");
    assert_eq!(left, right);
}

#[test]
fn hidden_components_keep_their_references_and_leave_a_working_page() {
    // validate.py `_presentation`, rule by rule and in its order.
    let hide = |ids: Value| {
        component_visibility_with(move |content| content["presentation"]["hidden"] = ids)
    };
    refused_by_both(&hide(json!(["missing"])), "unknown hidden component");
    refused_by_both(
        &hide(json!(["total", "count"])),
        "hidden components out of order",
    );
    refused_by_both(
        &hide(json!(["count", "ledger", "total"])),
        "presentation must show a component",
    );
    refused_by_both(
        &hide(json!(["add"])),
        "hidden component is an action target",
    );
    refused_by_both(
        &hide(json!(["ledger"])),
        "hidden component is an action target",
    );
    refused_by_both(
        &component_visibility_with(|content| {
            content["record_filters"][0]["targets"] = json!(["count"]);
        }),
        "record filter has no visible target",
    );
    admit(&hide(json!(["count", "total"]))).unwrap();
    // Order of refusal: an unknown ID before order, order before an empty page.
    refused_by_both(
        &hide(json!(["total", "missing"])),
        "unknown hidden component",
    );
    refused_by_both(
        &hide(json!(["total", "ledger", "count"])),
        "hidden components out of order",
    );
    // Hiding is not removal: the hidden view still needs its section and its
    // layout position.
    refused_by_both(
        &component_visibility_with(|content| {
            content["presentation"]["sections"][0]["components"] = json!(["total"]);
        }),
        "presentation must reach every view",
    );
    refused_by_both(
        &component_visibility_with(|content| {
            content["default_layout"]
                .as_array_mut()
                .unwrap()
                .retain(|position| position["view_id"] != "count");
        }),
        "layout must name each view exactly once",
    );
    // A form can be hidden once no button opens it; its command is unchanged.
    let hidden_form = component_visibility_with(|content| {
        let browse = content["presentation"]["actions"][1].clone();
        content["presentation"]["actions"] = json!([browse]);
        content["presentation"]["sections"][1]["components"] = json!(["ledger", "add"]);
        content["presentation"]["hidden"] = json!(["add"]);
    });
    for verdict in [admit, admit_new] {
        verdict(&hidden_form).unwrap();
    }
    assert_eq!(
        hidden_form["content"]["commands"],
        component_visibility()["content"]["commands"]
    );
    // Without sections the page is every view.
    let flat = |ids: Value| {
        component_visibility_with(move |content| {
            let presentation = content["presentation"].as_object_mut().unwrap();
            presentation.remove("sections");
            presentation.insert("actions".into(), json!([]));
            presentation.insert("hidden".into(), ids);
        })
    };
    admit(&flat(json!(["add", "count", "total"]))).unwrap();
    refused_by_both(
        &flat(json!(["add", "count", "ledger", "total"])),
        "presentation must show a component",
    );
    refused_by_both(
        &flat(json!(["add", "count", "ledger"])),
        "record filter has no visible target",
    );
    // No other shape carries the member, and the list holds IDs only.
    for (change, code) in [
        (json!([]), "encoding"),
        (json!(["count", "count"]), "encoding"),
        (json!(["https://example.invalid"]), "executable_content"),
        (json!("count"), "encoding"),
    ] {
        let error = admit(&hide(change.clone())).expect_err("hidden shape");
        assert_eq!(error.code(), code, "{change}: {error}");
    }
    let on_content = component_visibility_with(|content| content["hidden"] = json!(["count"]));
    assert_eq!(admit(&on_content).unwrap_err().code(), "unknown_field");
}

#[test]
fn every_earlier_definition_keeps_its_verdict_and_digest_without_hidden() {
    // Absence keeps every earlier meaning: no retained or current specimen
    // carries the member, and each admits with its recorded digest.
    let mut seen = 0;
    for (path, text) in FIXTURES {
        let document: Value = serde_json::from_str(text).unwrap();
        let Some(definition) = document.get("definition") else {
            continue;
        };
        if path.ends_with("component-visibility.json") {
            continue;
        }
        assert!(
            definition["content"]["presentation"]
                .get("hidden")
                .is_none(),
            "{path}"
        );
        let admitted = admit(definition).unwrap_or_else(|error| panic!("{path}: {error}"));
        assert_eq!(admitted.digest, definition["digest"], "{path}");
        seen += 1;
    }
    assert!(seen >= 20, "{seen} definitions judged");
}

/// APP-020 clause 2: the typed query grammar is closed before any engine
/// exists. Each change to the Northstar `total` view's query is refused by
/// admission with a coded reason: an unregistered operator, comparison, rule
/// or operator version; SQL or an engine command as a member or an operator;
/// an unknown field, an undeclared input, an incompatible type; and more
/// than eight operations. A literal has one admitted spelling.
#[test]
fn typed_query_admission_is_closed_before_any_engine() {
    let field = |name: &str| json!({"input_id": "events", "field_id": name});
    let total = json!({"type": "aggregate", "group_by": [], "measures": [
        {"id": "total_bytes", "operation": "sum", "field": field("bytes")}]});
    let ratio = |numerator: &str| {
        json!({"type": "ratio", "numerator": numerator,
            "denominator": {"type": "constant", "value": "10", "unit": "minute"},
            "output_field": "rate", "output_unit": "byte_per_minute",
            "zero_denominator": "error", "rounding": "exact_rational"})
    };
    let filter = |comparison: &str, value: Value| json!({"type": "filter", "field": field("bytes"), "comparison": comparison, "value": value});
    let bytes = |text: &str| json!({"type": "integer", "unit": "byte", "value": text});
    let judge = |change: &dyn Fn(&mut Value)| {
        let mut definition = northstar_definition();
        change(&mut definition["content"]["views"][0]["query"]);
        rehash(&mut definition);
        admit(&definition)
    };
    let operations = |operations: Vec<Value>| {
        judge(&|query: &mut Value| query["operations"] = json!(operations))
    };
    // The supported shapes are admitted: the baseline for every refusal below.
    assert!(operations(vec![
        filter("gte", bytes("7")),
        total.clone(),
        ratio("total_bytes")
    ])
    .is_ok());
    assert!(operations(vec![filter("gte", bytes("-7")), total.clone()]).is_ok());

    // A label, the verdict, the codes it may carry and a rule its text names.
    type Verdict = Result<AdmittedDefinition, AdmissionError>;
    type Case<'a> = (&'a str, Verdict, &'a [&'a str], &'a str);
    let refused: Vec<Case> = vec![
        (
            "an sql operator",
            operations(vec![json!({"type": "sql", "text": "SELECT 1"})]),
            &["unregistered_operator", "executable_content"],
            "",
        ),
        (
            "a join operator",
            operations(vec![json!({"type": "join", "fields": [field("bytes")]})]),
            &["unregistered_operator"],
            "",
        ),
        (
            "sql text as an operation",
            operations(vec![json!("SELECT 1")]),
            &["executable_content", "encoding"],
            "",
        ),
        (
            "an sql member on an operation",
            operations(vec![
                json!({"type": "project", "fields": [field("bytes")], "sql": "SELECT 1"}),
            ]),
            &["unknown_field", "executable_content"],
            "",
        ),
        (
            "an sql member on the query",
            judge(&|query: &mut Value| query["sql"] = json!("SELECT 1")),
            &["unknown_field", "executable_content"],
            "",
        ),
        (
            "an engine setting on the query",
            judge(&|query: &mut Value| query["pragma"] = json!({"threads": 64})),
            &["unknown_field", "executable_content"],
            "",
        ),
        (
            "another operator version",
            judge(&|query: &mut Value| query["operator_version"] = json!(2)),
            &["unregistered_operator"],
            "",
        ),
        (
            "an unregistered comparison",
            operations(vec![filter("like", bytes("7")), total.clone()]),
            &["unregistered_operator"],
            "",
        ),
        (
            "an unregistered measure",
            operations(vec![
                json!({"type": "aggregate", "group_by": [], "measures": [{"id": "m", "operation": "median", "field": field("bytes")}]}),
            ]),
            &["unregistered_operator"],
            "",
        ),
        (
            "an unregistered lookup rule",
            operations(vec![
                json!({"type": "lookup", "left": field("destination"), "right": field("destination"), "rule": "regex", "cardinality": "at_most_one"}),
            ]),
            &["unregistered_operator"],
            "",
        ),
        (
            "an unknown field",
            operations(vec![json!({"type": "project", "fields": [field("ghost")]})]),
            &["encoding"],
            "unknown query field",
        ),
        (
            "an undeclared input",
            operations(vec![
                json!({"type": "project", "fields": [{"input_id": "inventory", "field_id": "address"}]}),
            ]),
            &["encoding"],
            "field uses undeclared query input",
        ),
        (
            "an unknown input",
            judge(&|query: &mut Value| query["inputs"] = json!(["ghost"])),
            &["encoding"],
            "query names unknown input",
        ),
        (
            "a sum of text",
            operations(vec![
                json!({"type": "aggregate", "group_by": [], "measures": [{"id": "m", "operation": "sum", "field": field("destination")}]}),
            ]),
            &["encoding"],
            "sum requires numeric field",
        ),
        (
            "a bucket of text",
            operations(vec![
                json!({"type": "time_bucket", "field": field("destination"), "seconds": 60, "timezone": "UTC", "output_field": "minute"}),
            ]),
            &["encoding"],
            "time bucket requires timestamp",
        ),
        (
            "a filter of another type",
            operations(vec![
                filter("eq", json!({"type": "text", "value": "7"})),
                total.clone(),
            ]),
            &["encoding"],
            "filter value type/unit mismatch",
        ),
        (
            "a filter of another unit",
            operations(vec![
                filter(
                    "eq",
                    json!({"type": "integer", "unit": "packet", "value": "7"}),
                ),
                total.clone(),
            ]),
            &["encoding"],
            "filter value type/unit mismatch",
        ),
        (
            "a ratio of an undeclared measure",
            operations(vec![total.clone(), ratio("ghost")]),
            &["encoding"],
            "ratio requires prior declared numerator",
        ),
        (
            "a ratio before its measure",
            operations(vec![ratio("total_bytes"), total.clone()]),
            &["encoding"],
            "ratio requires prior declared numerator",
        ),
        (
            "a float rounding",
            operations(vec![total.clone(), {
                let mut op = ratio("total_bytes");
                op["rounding"] = json!("float");
                op
            }]),
            &["encoding"],
            "",
        ),
        (
            "a zero constant",
            operations(vec![total.clone(), {
                let mut op = ratio("total_bytes");
                op["denominator"]["value"] = json!("0");
                op
            }]),
            &["encoding"],
            "",
        ),
        (
            "nine operations",
            operations(vec![filter("gte", bytes("7")); 9]),
            &["too_many_operations"],
            "",
        ),
        ("no operation", operations(vec![]), &["encoding"], ""),
        (
            "a bucket width outside the registry",
            operations(vec![
                json!({"type": "time_bucket", "field": field("time"), "seconds": 61, "timezone": "UTC", "output_field": "minute"}),
            ]),
            &["encoding"],
            "",
        ),
        (
            "a local time zone",
            operations(vec![
                json!({"type": "time_bucket", "field": field("time"), "seconds": 60, "timezone": "Europe/Paris", "output_field": "minute"}),
            ]),
            &["encoding"],
            "",
        ),
        (
            "a page over 500 rows",
            operations(vec![json!({"type": "limit", "rows": 501})]),
            &["encoding"],
            "",
        ),
        (
            "a window with a zone offset",
            judge(
                &|query: &mut Value| query["window"] = json!({"start": "2026-10-22T10:00:00+00:00", "end": "2026-10-22T10:10:00Z", "bounds": "half_open"}),
            ),
            &["encoding"],
            "",
        ),
        (
            "a closed window",
            judge(
                &|query: &mut Value| query["window"] = json!({"start": "2026-10-22T10:00:00Z", "end": "2026-10-22T10:10:00Z", "bounds": "closed"}),
            ),
            &["encoding"],
            "",
        ),
    ];
    for (label, verdict, codes, rule) in refused {
        let error = verdict.expect_err(label);
        assert!(codes.contains(&error.code()), "{label}: {error}");
        assert!(error.to_string().contains(rule), "{label}: {error}");
    }
    // One spelling per literal: nothing is normalized because nothing else is admitted.
    for spelling in ["+7", "007", "-0", "7.0", "7e0", " 7", "0x7", "٧"] {
        let error =
            operations(vec![filter("gte", bytes(spelling)), total.clone()]).expect_err(spelling);
        assert!(
            ["encoding", "executable_content"].contains(&error.code()),
            "{spelling}: {error}"
        );
    }
}

/// APP-020 clause 3: a typed query has one normal form, one canonical
/// encoding and one `forma:query:v1` identity, whatever its spelling; and
/// everything that carries meaning changes the identity.
#[test]
fn a_typed_query_has_one_normal_form_and_one_identity() {
    use digest::{normal_query, normal_query_digest};
    let field = |input: &str, name: &str| json!({"input_id": input, "field_id": name});
    let filter = |name: &str, comparison: &str, value: &str| {
        json!({"type": "filter", "field": field("events", name), "comparison": comparison,
            "value": {"type": "text", "value": value}})
    };
    let project = |names: &[&str]| json!({"type": "project", "fields": names.iter().map(|name| field("events", name)).collect::<Vec<_>>()});
    let query = |inputs: &[&str], operations: Vec<Value>| json!({"operator_version": 1, "inputs": inputs, "operations": operations, "null_policy": "unknown"});
    let identity = |query: &Value| normal_query_digest(query).unwrap();
    let (a, b, c) = (
        filter("destination", "eq", "203.0.113.10"),
        filter("asset", "ne", "build-worker-17"),
        filter("region", "eq", "emea"),
    );
    let fields = project(&["destination", "bytes"]);
    let normal = normal_query(&query(
        &["inventory", "events"],
        vec![c.clone(), a.clone(), b.clone(), fields.clone()],
    ))
    .unwrap();
    // The two orders without meaning are fixed: inputs, and a run of filters.
    assert_eq!(normal["inputs"], json!(["events", "inventory"]));
    // Canonical bytes order the run: members sort by key, so `comparison` leads.
    assert_eq!(normal["operations"], json!([a, c, b, fields]));
    // Every spelling of that query has this form, these bytes and this identity.
    let spellings = [
        query(&["events", "inventory"], vec![a.clone(), b.clone(), c.clone(), fields.clone()]),
        query(&["inventory", "events"], vec![b.clone(), c.clone(), a.clone(), fields.clone()]),
        query(&["events", "inventory"], vec![c.clone(), a.clone(), c.clone(), b.clone(), a.clone(), fields.clone()]),
        // Member order, whitespace and string escapes are the encoding's.
        decode(br#"{ "null_policy":"unknown","operations":[
            {"value":{"value":"emea","type":"text"},"comparison":"eq","field":{"field_id":"region","input_id":"events"},"type":"filter"},
            {"type":"filter","field":{"input_id":"events","field_id":"asset"},"comparison":"ne","value":{"type":"text","value":"build-worker-17"}},
            {"type":"filter","field":{"input_id":"events","field_id":"destination"},"comparison":"eq","value":{"type":"text","value":"203.0.113.10"}},
            {"fields":[{"input_id":"events","field_id":"destination"},{"field_id":"bytes","input_id":"events"}],"type":"project"}],
            "inputs":["inventory","events"],"operator_version":1}"#).unwrap(),
        normal.clone(),
    ];
    let bytes = encode(&normal).unwrap();
    for spelling in &spellings {
        assert_eq!(normal_query(spelling).unwrap(), normal, "{spelling}");
        assert_eq!(encode(&normal_query(spelling).unwrap()).unwrap(), bytes);
        assert_eq!(identity(spelling), digest(digest::QUERY, &bytes));
    }
    // Everything that carries meaning is kept and changes the identity.
    let base = query(&["events"], vec![a.clone(), fields.clone(), b.clone()]);
    let sort = |names: &[&str]| json!({"type": "sort", "fields": names.iter().map(|name| json!({"field": field("events", name), "direction": "asc"})).collect::<Vec<_>>(), "stable_tiebreak": field("events", "time")});
    let measures = |ids: &[&str]| json!({"type": "aggregate", "group_by": [], "measures": ids.iter().map(|id| json!({"id": id, "operation": "count", "field": field("events", "bytes")})).collect::<Vec<_>>()});
    let mut windowed = base.clone();
    windowed["window"] = json!({"start": "2026-10-22T10:00:00Z", "end": "2026-10-22T10:10:00Z", "bounds": "half_open"});
    let mut later = windowed.clone();
    later["window"]["end"] = json!("2026-10-22T10:11:00Z");
    let different = [
        base.clone(),
        // Filters apart are not one run: the projection between them stays between them.
        query(&["events"], vec![b.clone(), fields.clone(), a.clone()]),
        query(&["events"], vec![a.clone(), b.clone(), fields.clone()]),
        query(&["events"], vec![a.clone(), fields.clone()]),
        query(
            &["events"],
            vec![a.clone(), project(&["bytes", "destination"]), b.clone()],
        ),
        query(
            &["events"],
            vec![
                filter("destination", "ne", "203.0.113.10"),
                fields.clone(),
                b.clone(),
            ],
        ),
        query(
            &["events"],
            vec![
                filter("destination", "eq", "203.0.113.11"),
                fields.clone(),
                b.clone(),
            ],
        ),
        query(&["traffic"], vec![a.clone(), fields.clone(), b.clone()]),
        query(&["events"], vec![sort(&["bytes", "destination"])]),
        query(&["events"], vec![sort(&["destination", "bytes"])]),
        query(&["events"], vec![measures(&["first", "second"])]),
        query(&["events"], vec![measures(&["second", "first"])]),
        query(
            &["events"],
            vec![sort(&["bytes"]), json!({"type": "limit", "rows": 5})],
        ),
        query(
            &["events"],
            vec![sort(&["bytes"]), json!({"type": "limit", "rows": 6})],
        ),
        windowed,
        later,
    ];
    let identities: BTreeSet<String> = different.iter().map(identity).collect();
    assert_eq!(identities.len(), different.len());
    for query in &different {
        // Idempotent, and each of these is already its own normal form.
        assert_eq!(&normal_query(query).unwrap(), query);
        assert_eq!(
            identity(query),
            digest(digest::QUERY, &encode(query).unwrap())
        );
    }
    // Every query the contract fixtures and the library carry is its own
    // normal form, so no stored `query_digest` and no parameterless
    // `predicate_digest` moves.
    let mut seen = 0;
    let mut check = |bundle: &Value| {
        for view in bundle["definition"]["content"]["views"].as_array().unwrap() {
            if let Some(query) = view.get("query") {
                assert_eq!(&normal_query(query).unwrap(), query, "{}", view["id"]);
                seen += 1;
            }
        }
    };
    for (_, text) in FIXTURES {
        let value: Value = serde_json::from_str(text).unwrap();
        let bundle = value.get("definition");
        if bundle.is_some_and(|definition| definition["content"]["views"].is_array()) {
            check(&value);
        }
    }
    let library =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../contracts/fixtures/library");
    for entry in std::fs::read_dir(library).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("json") {
            continue;
        }
        let value: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        if value
            .get("definition")
            .is_some_and(|definition| definition["content"]["views"].is_array())
        {
            check(&value);
        }
    }
    assert!(seen > 40, "{seen} fixture and library queries checked");
    // A value that is not a query is refused, never guessed.
    for bad in [
        json!([]),
        json!({"operations": []}),
        json!({"inputs": ["events"]}),
        json!({"inputs": [7], "operations": []}),
        json!({"inputs": "events", "operations": []}),
        json!({"inputs": ["events"], "operations": {}}),
    ] {
        assert_eq!(normal_query(&bad).unwrap_err().code(), "encoding", "{bad}");
    }
}
