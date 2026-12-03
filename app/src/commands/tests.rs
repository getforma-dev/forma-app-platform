//! Unit tests of the command route's pure parts (no Docker): the payload
//! digest reproduces the edition-1 contract vector, the JSON and form bodies
//! parse into the same request, form texts are typed by the echoed spec, the
//! notice set is closed, and the problem bodies carry their authorized members.
use super::{
    routes::{self, form_typed_value, typed_value},
    Notice,
};
use crate::{
    http,
    storage::{self, CommandRequest, CommandResult, ConflictReason, CurrentRevision, RecoveryView},
};
use axum::{
    body::to_bytes,
    http::{header, StatusCode},
    response::Response,
};
use serde_json::{json, Value};

const FIXTURE: &str =
    include_str!("../../../contracts/fixtures/impl-2026-10-28.1/spend-review.json");

fn fixture_request() -> (Value, Value) {
    let bundle: Value = serde_json::from_str(FIXTURE).unwrap();
    (bundle["command"].clone(), bundle["outcome"].clone())
}

#[test]
fn payload_digest_reproduces_the_contract_vector() {
    let (command, outcome) = fixture_request();
    let request = routes::parse_json_for_tests(
        &serde_json::to_vec(&command).unwrap(),
        command["app_id"].as_str().unwrap(),
        command["work_id"].as_str().unwrap(),
        command["command_id"].as_str().unwrap(),
        None,
    )
    .expect("the fixture command parses");
    assert!(request.well_formed());
    assert_eq!(
        super::payload::digest(&request).as_deref(),
        outcome["payload_digest"].as_str()
    );
    // The key is outside the identity: another key, same payload identity;
    // another value, another identity.
    let mut rekeyed = request.clone();
    rekeyed.idempotency_key = "ffffffffffffffffffffffffffffffff".into();
    assert_eq!(
        super::payload::digest(&rekeyed),
        super::payload::digest(&request)
    );
    let mut changed = request.clone();
    changed.values[1]["value"]["value"] = json!("Review required");
    assert_ne!(
        super::payload::digest(&changed),
        super::payload::digest(&request)
    );
    // A float is not forma-json-v1: no identity, and storage refuses it.
    let mut float = request.clone();
    float.values[0]["value"]["value"] = json!(1.5);
    assert_eq!(super::payload::digest(&float), None);
    // The request's document is the fixture command exactly.
    assert_eq!(request.document(), command);
}

#[test]
fn json_bodies_are_bound_to_the_path_and_the_header_key() {
    let (command, _) = fixture_request();
    let (app, work, id) = (
        command["app_id"].as_str().unwrap(),
        command["work_id"].as_str().unwrap(),
        command["command_id"].as_str().unwrap(),
    );
    let bytes = serde_json::to_vec(&command).unwrap();
    // The header key agrees with the body's; a disagreeing header refuses.
    assert!(routes::parse_json_for_tests(
        &bytes,
        app,
        work,
        id,
        Some("0123456789abcdef0123456789abcdef")
    )
    .is_some());
    assert!(routes::parse_json_for_tests(
        &bytes,
        app,
        work,
        id,
        Some("ffffffffffffffffffffffffffffffff")
    )
    .is_none());
    // A body naming another app, work or command than the path refuses.
    assert!(routes::parse_json_for_tests(&bytes, work, work, id, None).is_none());
    assert!(routes::parse_json_for_tests(&bytes, app, work, "other", None).is_none());
    // Unknown members, another kind and a missing key refuse.
    let mut extra = command.clone();
    extra["organization_id"] = json!(app);
    assert!(routes::parse_json_for_tests(
        &serde_json::to_vec(&extra).unwrap(),
        app,
        work,
        id,
        None
    )
    .is_none());
    let mut kind = command.clone();
    kind["kind"] = json!("command_outcome");
    assert!(
        routes::parse_json_for_tests(&serde_json::to_vec(&kind).unwrap(), app, work, id, None)
            .is_none()
    );
    let mut keyless = command.clone();
    keyless.as_object_mut().unwrap().remove("idempotency_key");
    assert!(routes::parse_json_for_tests(
        &serde_json::to_vec(&keyless).unwrap(),
        app,
        work,
        id,
        None
    )
    .is_none());
    assert!(routes::parse_json_for_tests(
        &serde_json::to_vec(&keyless).unwrap(),
        app,
        work,
        id,
        Some("0123456789abcdef0123456789abcdef")
    )
    .is_some());
    assert!(routes::parse_json_for_tests(b"not json", app, work, id, None).is_none());
}

#[test]
fn form_bodies_type_their_texts_by_the_echoed_spec_and_equal_the_json_request() {
    let (command, _) = fixture_request();
    let (app, work, id) = (
        command["app_id"].as_str().unwrap(),
        command["work_id"].as_str().unwrap(),
        command["command_id"].as_str().unwrap(),
    );
    let json =
        routes::parse_json_for_tests(&serde_json::to_vec(&command).unwrap(), app, work, id, None)
            .unwrap();
    let field = |name: &str, value: &str| (name.to_owned(), value.to_owned());
    let fields = vec![
        field("csrf", "token"),
        field("idempotency_key", "0123456789abcdef0123456789abcdef"),
        field("collection_id", "00000000-0000-4000-8000-0000000000ce"),
        field(
            "publication_id",
            command["publication_id"].as_str().unwrap(),
        ),
        field("schema_id", "decision"),
        field("schema_version_expected", "1"),
        field("record_id", command["record_id"].as_str().unwrap()),
        field("expected_record_version", "0"),
        field("expected_work_version", "1"),
        field("value.status", "needs_context"),
        field(
            "spec.status",
            "{\"type\":\"enum\",\"values\":[\"needs_context\",\"reviewed\"]}",
        ),
        field("value.note", "Review required — synthetic only"),
        field("spec.note", "{\"type\":\"text\"}"),
    ];
    let (form, collection) = routes::parse_form_for_tests(&fields, app, work, id).unwrap();
    assert_eq!(collection, "00000000-0000-4000-8000-0000000000ce");
    assert_eq!(form, json);
    // A value without its spec, a non-numeric version and a repeated premise
    // field refuse; an empty text is the null value.
    let mut specless = fields.clone();
    specless.retain(|(name, _)| name != "spec.note");
    assert!(routes::parse_form_for_tests(&specless, app, work, id).is_none());
    let mut version = fields.clone();
    version[8] = field("expected_work_version", "one");
    assert!(routes::parse_form_for_tests(&version, app, work, id).is_none());
    let mut repeated = fields.clone();
    repeated.push(field("record_id", command["record_id"].as_str().unwrap()));
    assert!(routes::parse_form_for_tests(&repeated, app, work, id).is_none());
    let mut empty = fields.clone();
    empty[11] = field("value.note", "");
    let (form, _) = routes::parse_form_for_tests(&empty, app, work, id).unwrap();
    assert_eq!(form.values[1]["value"], json!({"type": "null"}));
    // Every typed shape the contract admits, from its text.
    assert_eq!(
        typed_value(&json!({"type": "integer", "unit": "byte"}), "12"),
        Some(json!({"type": "integer", "value": "12", "unit": "byte"}))
    );
    assert_eq!(
        typed_value(
            &json!({"type": "decimal", "scale": 2, "unit": "usd"}),
            "4500"
        ),
        Some(json!({"type": "decimal", "coefficient": "4500", "scale": 2, "unit": "usd"}))
    );
    assert_eq!(
        typed_value(
            &json!({"type": "money", "currency": "USD", "minor_unit_exponent": 2}),
            "4500000"
        ),
        Some(
            json!({"type": "money", "minor_units": "4500000", "currency": "USD", "minor_unit_exponent": 2})
        )
    );
    assert_eq!(
        typed_value(
            &json!({"type": "reference", "target_input": "expenses"}),
            "00000000-0000-4000-8000-0000000000f0"
        ),
        Some(
            json!({"type": "reference", "input_id": "expenses", "record_id": "00000000-0000-4000-8000-0000000000f0"})
        )
    );
    assert_eq!(
        typed_value(&json!({"type": "boolean"}), "true"),
        Some(json!({"type": "boolean", "value": true}))
    );
    assert_eq!(
        typed_value(&json!({"type": "date"}), "2026-10-29"),
        Some(json!({"type": "date", "value": "2026-10-29"}))
    );
    assert_eq!(typed_value(&json!({"type": "integer"}), "12"), None);
    assert_eq!(typed_value(&json!({"type": "vector"}), "12"), None);
}

#[test]
fn notices_are_a_closed_set_read_only_from_the_notice_query() {
    for notice in [
        Notice::Committed,
        Notice::Replayed,
        Notice::Conflict,
        Notice::Stale,
        Notice::InFlight,
        Notice::Busy,
        Notice::Refused,
        Notice::Unknown,
    ] {
        assert_eq!(Notice::parse(notice.name()), Some(notice));
        assert_eq!(
            routes::notice_for_tests(Some(&format!("notice={}", notice.name()))),
            Some(notice)
        );
    }
    assert_eq!(Notice::parse("Committed"), None);
    assert_eq!(routes::notice_for_tests(None), None);
    assert_eq!(routes::notice_for_tests(Some("notice=committed&x=1")), None);
    assert_eq!(
        routes::notice_for_tests(Some("notice=committed&notice=stale")),
        None
    );
    assert_eq!(routes::notice_for_tests(Some("other=committed")), None);
}

#[tokio::test]
async fn conflict_problems_carry_the_recovery_view_as_canonical_json() {
    let view = recovery_view();
    let response = http::problem_with(
        axum::http::StatusCode::CONFLICT,
        "conflict",
        json!({"recovery_view": view.document()}),
    );
    assert_eq!(response.status(), 409);
    let headers = response.headers().clone();
    assert_eq!(headers[header::CONTENT_TYPE], "application/problem+json");
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    let body = to_bytes(response.into_body(), 1 << 16).await.unwrap();
    let parsed: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(parsed["status"], 409);
    assert_eq!(parsed["code"], "conflict");
    assert_eq!(parsed["recovery_view"]["kind"], "recovery_view");
    assert_eq!(parsed["recovery_view"]["reason"], "expected_version");
    assert_eq!(parsed["recovery_view"]["current_record_version"], 1);
    assert!(parsed["recovery_view"]["stored_outcome"].is_null());
    // Canonical bytes: ASCII-ordered keys, no insignificant whitespace.
    assert_eq!(body, crate::admission::encode(&parsed).unwrap());
    let shaped = CommandRequest {
        app: view.app.clone(),
        work: view.work.clone(),
        publication: view.publication.clone(),
        command: view.command.clone(),
        schema: "decision".into(),
        schema_version_expected: 1,
        record: view.record_id.clone(),
        expected_record_version: 0,
        expected_work_version: 1,
        values: json!([{"field_id": "status", "value": {"type": "enum", "value": "reviewed"}}]),
        idempotency_key: view.idempotency_key.clone(),
    };
    assert!(shaped.well_formed());
}

/// The edition's JSON Schema artifact and its command-route specimen.
const SCHEMA: &str = include_str!("../../../contracts/schema.json");
const RECOVERY: &str = include_str!("../../../contracts/fixtures/command-recovery.json");
/// Codes of the HTTP layer's own registry (`contracts/schema.py`: "other codes
/// belong to the HTTP layer's own registry"): the uniform 404, the
/// fetch-metadata and token refusal and the outage. They carry the same
/// `{status, code}` shape and nothing else.
const HTTP_LAYER: [&str; 3] = ["not_found", "cross_site", "unavailable"];

/// The Rust equivalent of `contracts/validate.py` `validate_problem` against
/// `schema.json` `$defs.problem`: canonical forma-json-v1 bytes, the closed
/// member set, `status` and `code` required, `status` equal to the HTTP
/// status, a registered code (or an HTTP-layer code with no other member),
/// and the edition's pairings (413, 429, the waiting codes' Retry-After, the
/// recovery view only on a 409 conflict, the current revision only on a 412
/// stale). The `Retry-After` header, when present, equals the body's member.
fn problem_conforms(status: u16, retry_after: Option<&str>, bytes: &[u8]) -> Result<(), String> {
    let schema: Value = serde_json::from_str(SCHEMA).unwrap();
    let definition = &schema["$defs"]["problem"];
    let body = crate::admission::decode(bytes).map_err(|e| format!("not forma-json-v1: {e}"))?;
    if crate::admission::encode(&body).unwrap() != bytes {
        return Err("not canonical bytes".into());
    }
    let object = body.as_object().ok_or("not an object")?;
    let properties = definition["properties"].as_object().unwrap();
    assert_eq!(definition["additionalProperties"], json!(false));
    for name in object.keys() {
        if !properties.contains_key(name) {
            return Err(format!("member {name} is not in $defs.problem"));
        }
    }
    for name in definition["required"].as_array().unwrap() {
        let name = name.as_str().unwrap();
        if !object.contains_key(name) {
            return Err(format!("'{name}' is a required property"));
        }
    }
    let in_range = |value: &Value, spec: &Value| {
        value.as_i64().is_some_and(|v| {
            spec["minimum"].as_i64().is_none_or(|m| v >= m)
                && spec["maximum"].as_i64().is_none_or(|m| v <= m)
        })
    };
    if !in_range(&body["status"], &properties["status"]) || body["status"] != json!(status) {
        return Err(format!(
            "status {} is not the HTTP status {status}",
            body["status"]
        ));
    }
    let code = body["code"].as_str().ok_or("code is not text")?;
    let registered = properties["code"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c == code);
    if !registered {
        if !(HTTP_LAYER.contains(&code) && object.len() == 2) {
            return Err(format!("code {code} is not registered"));
        }
        return Ok(());
    }
    if let Some(limit) = body.get("limit") {
        if !properties["limit"]["enum"]
            .as_array()
            .unwrap()
            .contains(limit)
        {
            return Err("limit is not registered".into());
        }
    }
    if let Some(seconds) = body.get("retry_after_seconds") {
        if !in_range(seconds, &properties["retry_after_seconds"]) {
            return Err("retry_after_seconds is not a positive safe integer".into());
        }
    }
    let has = |name: &str| object.contains_key(name);
    let require = |ok: bool, message: &str| {
        if ok {
            Ok(())
        } else {
            Err(message.to_owned())
        }
    };
    require(
        code != "payload_too_large" || status == 413,
        "payload_too_large is 413",
    )?;
    require(
        code != "limit_exceeded" || status == 429,
        "limit_exceeded is 429",
    )?;
    let names = code == "limit_exceeded" && has("limit") && has("retry_after_seconds");
    let waiting = code == "in_flight" || code == "busy";
    require(
        !waiting || (status == 409 && has("retry_after_seconds") && !has("limit")),
        "in_flight and busy are 409 with Retry-After seconds",
    )?;
    require(
        (status == 429) == names
            && has("limit") == names
            && has("retry_after_seconds") == (names || waiting),
        "a 429 names its limit and Retry-After seconds, and only a 429, in_flight or busy does",
    )?;
    require(
        (code == "conflict") == has("recovery_view") && (code != "conflict" || status == 409),
        "a conflict is 409 with the recovery view, and only a conflict carries one",
    )?;
    require(
        (code == "stale") == has("current_revision") && (code != "stale" || status == 412),
        "stale is 412 with the current revision, and only stale carries one",
    )?;
    if let Some(seconds) = body.get("retry_after_seconds") {
        require(
            retry_after == Some(seconds.to_string().as_str()),
            "the Retry-After header equals retry_after_seconds",
        )?;
    }
    Ok(())
}

async fn conforms(response: Response) -> Result<String, String> {
    let status = response.status().as_u16();
    let headers = response.headers().clone();
    if headers[header::CONTENT_TYPE] != "application/problem+json" {
        return Err("not application/problem+json".into());
    }
    let retry_after = headers
        .get(header::RETRY_AFTER)
        .map(|v| v.to_str().unwrap().to_owned());
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    problem_conforms(status, retry_after.as_deref(), &bytes)?;
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    Ok(body["code"].as_str().unwrap().to_owned())
}

fn recovery_view() -> RecoveryView {
    RecoveryView {
        organization: "00000000-0000-4000-8000-0000000000c8".into(),
        app: "00000000-0000-4000-8000-0000000000c9".into(),
        work: "00000000-0000-4000-8000-0000000000cd".into(),
        publication: "00000000-0000-4000-8000-0000000000cc".into(),
        work_version: 1,
        record_id: "00000000-0000-4000-8000-0000000000f0".into(),
        command: "record_decision".into(),
        idempotency_key: "0123456789abcdef0123456789abcdef".into(),
        reason: ConflictReason::ExpectedVersion,
        expected_record_version: 0,
        current_record_version: 1,
        current_values: Some(
            json!([{"field_id": "status", "value": {"type": "enum", "value": "needs_context"}}]),
        ),
        stored_outcome: None,
    }
}

#[test]
fn the_rust_problem_check_accepts_the_contract_specimen_and_refuses_its_negatives() {
    let specimen: Value = serde_json::from_str(RECOVERY).unwrap();
    for body in specimen["problems"].as_array().unwrap() {
        let bytes = crate::admission::encode(body).unwrap();
        let status = body["status"].as_u64().unwrap() as u16;
        let retry = body.get("retry_after_seconds").map(Value::to_string);
        assert_eq!(
            problem_conforms(status, retry.as_deref(), &bytes),
            Ok(()),
            "{body}"
        );
    }
    for (status, retry, body, expected) in [
        (
            409,
            Some("2"),
            json!({"code": "in_flight"}),
            "required property",
        ),
        (
            409,
            None,
            json!({"status": 409, "code": "in_flight"}),
            "Retry-After",
        ),
        (
            409,
            Some("2"),
            json!({"status": 409, "code": "busy", "retry_after_seconds": 2, "limit": "task_queue"}),
            "Retry-After",
        ),
        (
            400,
            None,
            json!({"code": "malformed_idempotency_key"}),
            "required property",
        ),
        (
            503,
            None,
            json!({"status": 503, "code": "unknown_outcome", "extra": 1}),
            "not in $defs.problem",
        ),
        (
            409,
            None,
            json!({"status": 409, "code": "conflict"}),
            "recovery view",
        ),
        (
            404,
            None,
            json!({"status": 404, "code": "not_found", "limit": "task_queue"}),
            "not registered",
        ),
        (
            400,
            None,
            json!({"status": 400, "code": "invented"}),
            "not registered",
        ),
        (
            400,
            None,
            json!({"status": 409, "code": "malformed_command"}),
            "HTTP status",
        ),
        (
            409,
            Some("3"),
            json!({"status": 409, "code": "busy", "retry_after_seconds": 2}),
            "header",
        ),
    ] {
        let error = problem_conforms(status, retry, &crate::admission::encode(&body).unwrap())
            .expect_err(&body.to_string());
        assert!(error.contains(expected), "{body}: {error}");
    }
}

/// APP-013 review M2: every problem body the command route, the outcome
/// lookup and the record page emit validates against edition
/// impl-2026-10-29.3's `$defs.problem` under `validate_problem`'s rules.
#[tokio::test]
async fn every_problem_body_the_command_routes_emit_validates_against_the_edition() {
    let current = CurrentRevision {
        publication: Some("00000000-0000-4000-8000-0000000000cc".into()),
        revision: Some("00000000-0000-4000-8000-0000000000cb".into()),
        definition_digest: Some(format!("sha256:{}", "7".repeat(64))),
        work_version: Some(1),
    };
    let mut emitted = Vec::new();
    for result in [
        Ok(CommandResult::Conflict(recovery_view())),
        Ok(CommandResult::Stale(current)),
        Ok(CommandResult::InFlight),
        Ok(CommandResult::Busy),
        Err(storage::Error::Denied),
        Err(storage::Error::UnknownOutcome),
        Err(storage::Error::Unavailable),
    ] {
        emitted.push(conforms(routes::json_answer_for_tests(result)).await);
    }
    // The route's own refusals before storage (`routes::submit`), and the
    // outcome lookup's and record page's 404 and 503.
    for response in [
        http::cross_site(),
        http::not_found(),
        http::payload_too_large(),
        http::unavailable(),
        http::problem(StatusCode::BAD_REQUEST, "missing_idempotency_key"),
        http::problem(StatusCode::BAD_REQUEST, "malformed_idempotency_key"),
        http::problem(StatusCode::BAD_REQUEST, "malformed_command"),
    ] {
        emitted.push(conforms(response).await);
    }
    let mut codes: Vec<String> = emitted
        .into_iter()
        .map(|r| r.unwrap_or_else(|e| panic!("{e}")))
        .collect();
    codes.sort();
    codes.dedup();
    assert_eq!(
        codes,
        [
            "busy",
            "conflict",
            "cross_site",
            "in_flight",
            "malformed_command",
            "malformed_idempotency_key",
            "missing_idempotency_key",
            "not_found",
            "payload_too_large",
            "stale",
            "unavailable",
            "unknown_outcome",
        ]
    );
}

/// APP-013 review m2: a form submission storage refuses returns to the
/// record page with the refused notice (a live session that loaded the page
/// learns nothing new from it); the other form answers are unchanged.
#[test]
fn a_refused_form_submission_redirects_to_the_record_page_with_the_refused_notice() {
    let page = "/work/a/w/records/c/r?notice=";
    for (result, notice) in [
        (Err(storage::Error::Denied), Some("refused")),
        (Ok(CommandResult::InFlight), Some("in_flight")),
        (Ok(CommandResult::Busy), Some("busy")),
        (Err(storage::Error::UnknownOutcome), Some("unknown")),
        (Err(storage::Error::Unavailable), None),
    ] {
        let response = routes::form_answer_for_tests(result);
        match notice {
            Some(notice) => {
                assert_eq!(response.status(), StatusCode::SEE_OTHER);
                assert_eq!(
                    response.headers()[header::LOCATION],
                    format!("{page}{notice}").as_str()
                );
            }
            None => assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE),
        }
    }
}

/// ADR-020 (APP-203): storage's two typed refusals are 422 with the code
/// alone, conforming to edition impl-2026-11-14.2's `$defs.problem` (no
/// recovery view, revision, limit or Retry-After); a form returns to the
/// record page with the refused notice; MCP and Slack word ADR-020's copy.
#[tokio::test]
async fn the_two_refusals_are_422_with_the_code_alone_and_a_form_returns_refused() {
    for (refusal, code) in [
        (storage::Refusal::RequirementNotMet, "requirement_not_met"),
        (storage::Refusal::Unchanged, "unchanged"),
    ] {
        assert_eq!(refusal.code(), code);
        let response = routes::json_answer_for_tests(Ok(CommandResult::Refused(refusal)));
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert!(response.headers().get(header::RETRY_AFTER).is_none());
        assert_eq!(conforms(response).await.unwrap(), code);
        let bytes = to_bytes(
            routes::json_answer_for_tests(Ok(CommandResult::Refused(refusal))).into_body(),
            1 << 20,
        )
        .await
        .unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&bytes).unwrap(),
            json!({"code": code, "status": 422})
        );
        let form = routes::form_answer_for_tests(Ok(CommandResult::Refused(refusal)));
        assert_eq!(form.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            form.headers()[header::LOCATION],
            "/work/a/w/records/c/r?notice=refused"
        );
    }
    assert_eq!(
        super::refusal_copy(storage::Refusal::RequirementNotMet),
        "Not saved: the item this refers to is no longer open."
    );
    assert_eq!(
        super::refusal_copy(storage::Refusal::Unchanged),
        "Already locked in: your entry already holds these values."
    );
    // The canvas words the same text (`canvas/commands.ts` REFUSAL_COPY,
    // asserted by `test/command-outcome.test.ts`).
}

/// APP-236 (edition impl-2026-12-02.1, ADR-020 §17.43): an entry a reviewer
/// already acted on refuses its creator's replacing create with its own 422
/// `locked` (the code alone, the edition's `$defs.problem`), not the uniform
/// 404; a form returns to the record page with the refused notice as the
/// other typed refusals do; MCP and Slack word the plain copy.
#[tokio::test]
async fn a_locked_entry_is_422_locked_with_its_own_plain_copy() {
    let refusal = storage::Refusal::Locked;
    assert_eq!(refusal.code(), "locked");
    let response = routes::json_answer_for_tests(Ok(CommandResult::Refused(refusal)));
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(response.headers().get(header::RETRY_AFTER).is_none());
    assert_eq!(conforms(response).await.unwrap(), "locked");
    let bytes = to_bytes(
        routes::json_answer_for_tests(Ok(CommandResult::Refused(refusal))).into_body(),
        1 << 20,
    )
    .await
    .unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap(),
        json!({"code": "locked", "status": 422})
    );
    let form = routes::form_answer_for_tests(Ok(CommandResult::Refused(refusal)));
    assert_eq!(form.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        form.headers()[header::LOCATION],
        "/work/a/w/records/c/r?notice=refused"
    );
    assert_eq!(
        super::refusal_copy(refusal),
        "This entry was already reviewed, so it can't be changed. Ask the person who reviewed it."
    );
    // Every other storage refusal keeps its answer: a value storage refuses
    // is still the uniform 404.
    let denied = routes::json_answer_for_tests(Err(storage::Error::Denied));
    assert_eq!(denied.status(), StatusCode::NOT_FOUND);
}

/// ADR-020 C2: a committed (or replayed) keyed create names the creator's
/// entry it replaced; the record page's form returns to that record, not
/// to the fresh id the form minted. Every other answer keeps the requested id.
#[test]
fn a_form_returns_to_the_record_the_outcome_names() {
    let outcome = |record: &str| storage::CommandOutcome {
        organization: "00000000-0000-4000-8000-0000000000c8".into(),
        app: "a".into(),
        work: "w".into(),
        principal: "00000000-0000-4000-8000-0000000000c7".into(),
        command: "respond".into(),
        idempotency_key: "0123456789abcdef0123456789abcdef".into(),
        payload_digest: format!("sha256:{}", "7".repeat(64)),
        record_id: record.into(),
        record_version: 2,
        work_version: 1,
        commit_sequence: 9,
        audit_event_id: "00000000-0000-4000-8000-0000000000e1".into(),
        committed_at: "2026-11-29T15:00:00Z".into(),
        retry_expires_at: "2026-11-30T15:00:00Z".into(),
    };
    let replaced = "00000000-0000-4000-8000-0000000000f9";
    for (result, notice) in [
        (Ok(CommandResult::Committed(outcome(replaced))), "committed"),
        (Ok(CommandResult::Replayed(outcome(replaced))), "replayed"),
    ] {
        let response = routes::form_answer_for_tests(result);
        assert_eq!(
            response.headers()[header::LOCATION],
            format!("/work/a/w/records/c/{replaced}?notice={notice}").as_str()
        );
    }
    // An outcome naming no canonical id never steers the redirect.
    let response = routes::form_answer_for_tests(Ok(CommandResult::Committed(outcome("x"))));
    assert_eq!(
        response.headers()[header::LOCATION],
        "/work/a/w/records/c/r?notice=committed"
    );
}

/// ADR-020 §6 (APP-205): the reference picker. A writable reference field's
/// choices are the records of the collection its target input is bound to,
/// in the listing's order (newest commit first), labelled by the first text
/// value (at most 100 characters, else "Record"), at most 200, the current
/// record (the first) selected unless the field already holds one of them.
/// An unbound target or an empty readable set is "nothing to choose"; a
/// non-writable reference and every other field are untouched.
#[test]
fn the_reference_picker_lists_the_readable_target_records_newest_first() {
    use crate::storage::{RecordRow, RecordsListing};
    let (items, responses) = (
        "00000000-0000-4000-8000-0000000000c1",
        "00000000-0000-4000-8000-0000000000c2",
    );
    let record = |id: u32, collection: &str, values: Value| RecordRow {
        record_id: format!("00000000-0000-4000-8000-{id:012x}"),
        collection: collection.into(),
        schema: String::new(),
        version: 1,
        commit_sequence: i64::from(id),
        committed_at: "2026-11-29T15:00:00Z".into(),
        creator: String::new(),
        updater: String::new(),
        values,
    };
    let prompt = |text: &str| {
        json!([
            {"field_id": "prompt", "value": {"type": "text", "value": text}},
            {"field_id": "state", "value": {"type": "enum", "value": "open"}}
        ])
    };
    let long = "x".repeat(150);
    let listing = |records: Vec<RecordRow>| RecordsListing {
        app: "a".into(),
        work: "w".into(),
        publication: "p".into(),
        definition_digest: String::new(),
        work_version: 1,
        can_write: true,
        collections: Vec::new(),
        records,
        truncated: false,
    };
    let newest_first = listing(vec![
        record(0xa4, responses, json!([])),
        record(
            0xa3,
            items,
            json!([{"field_id": "state", "value": {"type": "enum", "value": "open"}}, {"field_id": "prompt", "value": {"type": "null"}}]),
        ),
        record(0xa2, items, prompt(&long)),
        record(0xa1, items, prompt("First item")),
    ]);
    let field = |id: &str, kind: &str, spec: &str, writable: bool| super::FieldRow {
        id: id.into(),
        kind: kind.into(),
        value: String::new(),
        input: format!("value.{id}"),
        spec: spec.into(),
        spec_input: format!("spec.{id}"),
        options: String::new(),
        nullable: false,
        writable,
        choices: Vec::new(),
        nothing_to_choose: false,
    };
    let reference = r#"{"target_input":"items","type":"reference"}"#;
    let view = |fields: Vec<super::FieldRow>| super::RecordView {
        app: "a".into(),
        work: "w".into(),
        collection: responses.into(),
        record_id: "00000000-0000-4000-8000-0000000000f0".into(),
        schema: "responses".into(),
        schema_version: "1".into(),
        publication: "p".into(),
        work_version: "1".into(),
        version: "0".into(),
        exists: false,
        fields,
        command: "respond".into(),
        action: "/v1/work/a/w/commands/respond".into(),
        can_write: true,
        csrf: String::new(),
        idempotency_key: String::new(),
        notice: None,
    };
    let bindings = vec![
        ("items".to_owned(), items.to_owned()),
        ("responses".to_owned(), responses.to_owned()),
    ];
    let mut shown = view(vec![
        field("item", "reference", reference, true),
        field(
            "choice",
            "enum",
            r#"{"type":"enum","values":["a","b"]}"#,
            true,
        ),
        field("seen", "reference", reference, false),
    ]);
    assert!(super::writes_reference(&shown));
    super::fill_references(&mut shown, &bindings, &newest_first);
    let picked: Vec<(String, String, bool)> = shown.fields[0]
        .choices
        .iter()
        .map(|c| (c.value[24..].to_owned(), c.label.clone(), c.selected))
        .collect();
    assert_eq!(
        picked,
        [
            ("0000000000a3".to_owned(), "Record".to_owned(), true),
            ("0000000000a2".to_owned(), "x".repeat(100), false),
            ("0000000000a1".to_owned(), "First item".to_owned(), false),
        ]
    );
    assert!(!shown.fields[0].nothing_to_choose);
    assert!(shown.fields[1].choices.is_empty() && !shown.fields[1].nothing_to_choose);
    assert!(shown.fields[2].choices.is_empty() && !shown.fields[2].nothing_to_choose);
    // The value the field already holds stays selected.
    let mut held = view(vec![field("item", "reference", reference, true)]);
    held.fields[0].value = "00000000-0000-4000-8000-0000000000a1".into();
    super::fill_references(&mut held, &bindings, &newest_first);
    assert_eq!(
        held.fields[0]
            .choices
            .iter()
            .map(|c| c.selected)
            .collect::<Vec<_>>(),
        [false, false, true]
    );
    // An unbound target, and a target the member reads nothing of.
    for (bindings, listing) in [
        (
            vec![("responses".to_owned(), responses.to_owned())],
            &newest_first,
        ),
        (
            bindings.clone(),
            &listing(vec![record(0xa4, responses, json!([]))]),
        ),
    ] {
        let mut empty = view(vec![field("item", "reference", reference, true)]);
        super::fill_references(&mut empty, &bindings, listing);
        assert!(empty.fields[0].choices.is_empty() && empty.fields[0].nothing_to_choose);
    }
    // At most 200 choices.
    let many = listing(
        (0..250)
            .rev()
            .map(|i| record(0x1000 + i, items, prompt("item")))
            .collect(),
    );
    let mut bounded = view(vec![field("item", "reference", reference, true)]);
    super::fill_references(&mut bounded, &bindings, &many);
    assert_eq!(bounded.fields[0].choices.len(), super::REFERENCE_CHOICES);
    assert!(bounded.fields[0].choices[0].selected);
    // No picker to fill: a reader's view, or a form writing no reference.
    let mut reader = view(vec![field("item", "reference", reference, true)]);
    reader.can_write = false;
    assert!(!super::writes_reference(&reader));
    assert!(!super::writes_reference(&view(vec![field(
        "seen",
        "reference",
        reference,
        false
    )])));
}

/// ADR-020 C3 (APP-205): a field a command stamps with `set_now` is not in
/// its `writable_fields` (admission), so the record page model offers it as
/// read-only and the form never carries an input for it.
#[test]
fn a_stamped_field_is_read_only_in_the_form() {
    use crate::storage::{RecordCommand, RecordDetail, RecordField};
    let field = |id: &str, value_type: Value| RecordField {
        id: id.into(),
        value_type,
        nullable: false,
        value: json!({"type": "null"}),
        writable: false,
    };
    let detail = RecordDetail {
        record_id: "00000000-0000-4000-8000-0000000000f0".into(),
        collection: "00000000-0000-4000-8000-0000000000ce".into(),
        schema: "items".into(),
        schema_version: 1,
        publication: "00000000-0000-4000-8000-0000000000cc".into(),
        definition_digest: format!("sha256:{}", "7".repeat(64)),
        work_version: 1,
        version: 0,
        fields: vec![
            field("prompt", json!({"type": "text"})),
            field(
                "state",
                json!({"type": "enum", "values": ["open", "closed"]}),
            ),
            field("opened_at", json!({"type": "timestamp"})),
        ],
        commands: vec![RecordCommand {
            id: "post".into(),
            operation: "create".into(),
            writable_fields: vec!["prompt".into(), "state".into()],
            transitions: Vec::new(),
            rules: Default::default(),
        }],
        can_write: true,
        bindings: Vec::new(),
        own: false,
    };
    let view = super::view("a", "w", &detail, "t".into(), "k".into(), None);
    let writable: Vec<(&str, bool)> = view
        .fields
        .iter()
        .map(|row| (row.id.as_str(), row.writable))
        .collect();
    assert_eq!(
        writable,
        [("prompt", true), ("state", true), ("opened_at", false)]
    );
    assert!(!super::writes_reference(&view));
}

/// APP-013 review m1 and m4: the JSON body is decoded once as forma-json-v1
/// (duplicate members, floats and non-JSON are `malformed_command`, reported
/// before any key question), and the `Idempotency-Key` header is exactly one
/// value used verbatim (two headers are `malformed_idempotency_key`; a padded
/// value is not trimmed, so the key-shape check refuses it).
#[test]
fn json_requests_decode_once_strictly_and_take_exactly_one_verbatim_header_key() {
    use axum::http::{HeaderMap, HeaderValue};
    let (command, _) = fixture_request();
    let (app, work, id) = (
        command["app_id"].as_str().unwrap().to_owned(),
        command["work_id"].as_str().unwrap().to_owned(),
        command["command_id"].as_str().unwrap().to_owned(),
    );
    let key = "0123456789abcdef0123456789abcdef";
    let headers = |values: &[&str]| {
        let mut map = HeaderMap::new();
        for value in values {
            map.append("idempotency-key", HeaderValue::from_str(value).unwrap());
        }
        map
    };
    let parse = |map: &HeaderMap, bytes: &[u8]| {
        routes::json_request_for_tests(map, bytes, &app, &work, &id)
    };
    let bytes = serde_json::to_vec(&command).unwrap();
    assert_eq!(
        parse(&headers(&[key]), &bytes).map(|r| r.idempotency_key),
        Ok(key.to_owned())
    );
    // Duplicate members: a top-level one and one inside a value object.
    let text = String::from_utf8(bytes.clone()).unwrap();
    let duplicated = format!("{{\"schema_version\":1,{}", &text[1..]);
    assert_eq!(
        parse(&headers(&[key]), duplicated.as_bytes()).err(),
        Some("malformed_command")
    );
    let inner = text.replacen(
        "\"value\":\"needs_context\"",
        "\"value\":\"reviewed\",\"value\":\"needs_context\"",
        1,
    );
    assert_ne!(inner, text);
    assert_eq!(
        parse(&headers(&[key]), inner.as_bytes()).err(),
        Some("malformed_command")
    );
    // serde_json's last-wins reading is what the old route judged.
    assert!(serde_json::from_str::<Value>(&duplicated).is_ok());
    // A non-JSON body without a key header is malformed, not keyless.
    assert_eq!(
        parse(&headers(&[]), b"not json").err(),
        Some("malformed_command")
    );
    assert_eq!(
        parse(&headers(&[]), b"{\"kind\":1.5}").err(),
        Some("malformed_command")
    );
    // A JSON body without any key is missing it.
    let mut keyless = command.clone();
    keyless.as_object_mut().unwrap().remove("idempotency_key");
    let keyless = serde_json::to_vec(&keyless).unwrap();
    assert_eq!(
        parse(&headers(&[]), &keyless).err(),
        Some("missing_idempotency_key")
    );
    // Two headers refuse, even when they agree.
    assert_eq!(
        parse(&headers(&[key, key]), &keyless).err(),
        Some("malformed_idempotency_key")
    );
    // A padded header is used verbatim and then fails the key shape.
    let padded = parse(&headers(&[&format!(" {key} ")]), &keyless).unwrap();
    assert_eq!(padded.idempotency_key, format!(" {key} "));
    assert!(!crate::storage::idempotency_key_shaped(
        &padded.idempotency_key
    ));
}

/// APP-013 review M1 (the page's command choice) and m3: the record page
/// offers the first declared command storage would admit on the record's
/// state — a `create` on an absent record; on an existing one an `update`,
/// or a `create` one of whose declared transitions starts at the record's
/// current value — and no form when none would; only the offered command's
/// writable fields are inputs.
#[test]
fn the_record_page_offers_only_a_command_storage_would_admit_and_only_its_writable_fields() {
    use crate::storage::{RecordCommand, RecordDetail, RecordField};
    let status = |value: Option<&str>| RecordField {
        id: "status".into(),
        value_type: json!({"type": "enum", "values": ["needs_context", "reviewed"]}),
        nullable: false,
        value: value.map_or(
            json!({"type": "null"}),
            |v| json!({"type": "enum", "value": v}),
        ),
        writable: false,
    };
    let note = RecordField {
        id: "note".into(),
        value_type: json!({"type": "text"}),
        nullable: true,
        value: json!({"type": "null"}),
        writable: false,
    };
    let record_decision = RecordCommand {
        id: "record_decision".into(),
        operation: "create".into(),
        writable_fields: vec!["status".into()],
        transitions: vec![("status".into(), "needs_context".into(), "reviewed".into())],
        rules: Default::default(),
    };
    let detail = |version: i64, current: Option<&str>, commands: Vec<RecordCommand>| RecordDetail {
        record_id: "00000000-0000-4000-8000-0000000000f0".into(),
        collection: "00000000-0000-4000-8000-0000000000ce".into(),
        schema: "decision".into(),
        schema_version: 1,
        publication: "00000000-0000-4000-8000-0000000000cc".into(),
        definition_digest: format!("sha256:{}", "7".repeat(64)),
        work_version: 1,
        version,
        fields: vec![status(current), note.clone()],
        commands,
        can_write: true,
        bindings: Vec::new(),
        own: false,
    };
    let offered = |detail: &RecordDetail| {
        let view = super::view("a", "w", detail, "t".into(), "k".into(), None);
        let writable: Vec<(String, bool)> = view
            .fields
            .iter()
            .map(|row| (row.id.clone(), row.writable))
            .collect();
        (view.command, view.can_write, writable)
    };
    let only_status = vec![("status".into(), true), ("note".into(), false)];
    let none = vec![("status".into(), false), ("note".into(), false)];
    // Absent record: the create command.
    assert_eq!(
        offered(&detail(0, None, vec![record_decision.clone()])),
        ("record_decision".into(), true, only_status.clone())
    );
    // needs_context: the declared transition can fire.
    assert_eq!(
        offered(&detail(
            1,
            Some("needs_context"),
            vec![record_decision.clone()]
        )),
        ("record_decision".into(), true, only_status.clone())
    );
    // reviewed: no declared transition starts there, so no form.
    assert_eq!(
        offered(&detail(2, Some("reviewed"), vec![record_decision.clone()])),
        (String::new(), false, none.clone())
    );
    // A create without transitions is never offered on an existing record;
    // a declared update is.
    let mut plain = record_decision.clone();
    plain.transitions.clear();
    let update = RecordCommand {
        id: "edit_note".into(),
        operation: "update".into(),
        writable_fields: vec!["note".into()],
        transitions: Vec::new(),
        rules: Default::default(),
    };
    assert_eq!(
        offered(&detail(2, Some("reviewed"), vec![plain.clone()])),
        (String::new(), false, none)
    );
    assert_eq!(
        offered(&detail(2, Some("reviewed"), vec![plain, update.clone()])),
        (
            "edit_note".into(),
            true,
            vec![("status".into(), false), ("note".into(), true)]
        )
    );
    // An update is never offered on an absent record; a reader without
    // record_write gets no form.
    assert_eq!(offered(&detail(0, None, vec![update])).0, "");
    let mut reader = detail(1, Some("needs_context"), vec![record_decision]);
    reader.can_write = false;
    assert!(!offered(&reader).1);
}

#[test]
fn declared_form_selects_exact_command_and_unconditional_initial_enum() {
    use crate::storage::{RecordCommand, RecordDetail, RecordField};
    let rules = |initial: Value| {
        crate::storage::rules::Rules::from_declaration(
            &json!({"transitions": [], "initial": initial}),
        )
        .unwrap()
    };
    let command = RecordCommand {
        id: "add_book".into(),
        operation: "create".into(),
        writable_fields: vec!["status".into()],
        transitions: Vec::new(),
        rules: rules(json!([{"field_id":"status","value":"to_read"}])),
    };
    let mut detail = RecordDetail {
        record_id: "00000000-0000-4000-8000-0000000000f0".into(),
        collection: "00000000-0000-4000-8000-0000000000ce".into(),
        schema: "book".into(),
        schema_version: 1,
        publication: "00000000-0000-4000-8000-0000000000cc".into(),
        definition_digest: format!("sha256:{}", "7".repeat(64)),
        work_version: 1,
        version: 0,
        can_write: true,
        fields: vec![RecordField {
            id: "status".into(),
            value_type: json!({"type":"enum","values":["to_read","reading","done"]}),
            nullable: false,
            value: json!({"type":"null"}),
            writable: true,
        }],
        commands: vec![command],
        bindings: Vec::new(),
        own: false,
    };
    let offered = |detail: &RecordDetail, selected| {
        super::view_for_command("a", "w", detail, "csrf".into(), "same-key".into(), selected)
    };
    let view = offered(&detail, Some("add_book"));
    assert_eq!(view.fields[0].options, "to_read");
    assert_eq!(view.fields[0].value, "to_read");
    assert_eq!(
        view.fields[0].spec,
        r#"{"type":"enum","values":["to_read","reading","done"]}"#
    );
    assert_eq!(view.action, "/v1/work/a/w/commands/add_book");
    assert!(!offered(&detail, Some("other")).can_write);
    detail.commands[0].rules = rules(json!([
        {"field_id":"status","value":"reading","when":{"field_id":"status","comparison":"eq","value":{"type":"enum","value":"reading"}}},
        {"field_id":"status","value":"to_read"}
    ]));
    assert_eq!(
        offered(&detail, Some("add_book")).fields[0].options,
        "to_read | reading | done",
        "a draft-dependent guard is not guessed from an empty record"
    );
    detail.commands[0].rules = rules(json!([{"field_id":"status","value":"to_read"}]));
    detail.commands[0].operation = "update".into();
    detail.version = 2;
    detail.fields[0].value = json!({"type":"enum","value":"reading"});
    assert_eq!(
        offered(&detail, Some("add_book")).fields[0].value,
        "reading"
    );
    assert_eq!(
        offered(&detail, Some("add_book")).fields[0].options,
        "to_read | reading | done"
    );
    detail.can_write = false;
    assert!(!offered(&detail, Some("add_book")).can_write);
}

/// ADR-020 §9 (APP-208): a multi-select field's row carries its declared
/// values as choices in declaration order, the held ones selected; its text
/// is the held values joined by ", "; the options hint stays the declared
/// list; nothing is a picker (`nothing_to_choose` is for references).
#[test]
fn a_multi_select_row_offers_every_declared_value_with_the_held_ones_checked() {
    use crate::storage::{RecordCommand, RecordDetail, RecordField};
    let command = RecordCommand {
        id: "pick".into(),
        operation: "create".into(),
        writable_fields: vec!["title".into(), "tags".into()],
        transitions: Vec::new(),
        rules: crate::storage::rules::Rules::from_declaration(&json!({"transitions": []})).unwrap(),
    };
    let declared = json!({"type":"multi_enum","values":["red","green","blue"]});
    let mut detail = RecordDetail {
        record_id: "00000000-0000-4000-8000-0000000000f0".into(),
        collection: "00000000-0000-4000-8000-0000000000ce".into(),
        schema: "choices".into(),
        schema_version: 1,
        publication: "00000000-0000-4000-8000-0000000000cc".into(),
        definition_digest: format!("sha256:{}", "7".repeat(64)),
        work_version: 1,
        version: 0,
        can_write: true,
        fields: vec![
            RecordField {
                id: "title".into(),
                value_type: json!({"type":"text"}),
                nullable: false,
                value: json!({"type":"null"}),
                writable: true,
            },
            RecordField {
                id: "tags".into(),
                value_type: declared.clone(),
                nullable: false,
                value: json!({"type":"null"}),
                writable: true,
            },
        ],
        commands: vec![command],
        bindings: Vec::new(),
        own: false,
    };
    let offered = |detail: &RecordDetail| {
        super::view_for_command(
            "a",
            "w",
            detail,
            "csrf".into(),
            "same-key".into(),
            Some("pick"),
        )
    };
    let fresh = offered(&detail);
    let tags = &fresh.fields[1];
    assert_eq!(tags.kind, "multi_enum");
    assert_eq!(tags.value, "");
    assert_eq!(tags.options, "red | green | blue");
    assert_eq!(tags.spec, serde_json::to_string(&declared).unwrap());
    assert_eq!(
        tags.choices
            .iter()
            .map(|c| (c.value.as_str(), c.label.as_str(), c.selected))
            .collect::<Vec<_>>(),
        [
            ("red", "red", false),
            ("green", "green", false),
            ("blue", "blue", false)
        ]
    );
    assert!(!tags.nothing_to_choose && tags.writable);
    assert!(
        fresh.fields[0].choices.is_empty(),
        "a text field has no choices"
    );
    detail.version = 2;
    detail.fields[1].value = json!({"type":"multi_enum","values":["red","blue"]});
    let held = offered(&detail);
    assert_eq!(held.fields[1].value, "red, blue");
    assert_eq!(
        held.fields[1]
            .choices
            .iter()
            .map(|c| c.selected)
            .collect::<Vec<_>>(),
        [true, false, true]
    );
    assert_eq!(
        super::multi_enum_text(&json!({"type":"multi_enum","values":["green"]})),
        "green"
    );
    assert_eq!(super::multi_enum_text(&json!({"type":"null"})), "");
}

/// ADR-020 §9 (APP-208): the native form's checkbox group posts the input
/// name once per checked box after an empty sentinel; the parse composes
/// one ordered `multi_enum` value, the sentinel alone is the null value, and
/// a scalar field posted twice is malformed. The spec echo grants nothing:
/// storage judges the composed value against the published schema.
#[test]
fn form_checkbox_groups_compose_one_multi_enum_value_in_posted_order() {
    let (command, _) = fixture_request();
    let (app, work, id) = (
        command["app_id"].as_str().unwrap(),
        command["work_id"].as_str().unwrap(),
        command["command_id"].as_str().unwrap(),
    );
    let field = |name: &str, value: &str| (name.to_owned(), value.to_owned());
    let spec = r#"{"type":"multi_enum","values":["red","green","blue"]}"#;
    let premise = vec![
        field("csrf", "token"),
        field("idempotency_key", "0123456789abcdef0123456789abcdef"),
        field("collection_id", "00000000-0000-4000-8000-0000000000ce"),
        field(
            "publication_id",
            command["publication_id"].as_str().unwrap(),
        ),
        field("schema_id", "choices"),
        field("schema_version_expected", "1"),
        field("record_id", command["record_id"].as_str().unwrap()),
        field("expected_record_version", "0"),
        field("expected_work_version", "1"),
        field("value.title", "One"),
        field("spec.title", "{\"type\":\"text\"}"),
    ];
    let with = |tail: &[(String, String)]| {
        let mut fields = premise.clone();
        fields.extend_from_slice(tail);
        routes::parse_form_for_tests(&fields, app, work, id)
    };
    let (form, _) = with(&[
        field("value.tags", ""),
        field("value.tags", "red"),
        field("value.tags", "blue"),
        field("spec.tags", spec),
    ])
    .unwrap();
    assert_eq!(
        form.values,
        json!([
            {"field_id": "title", "value": {"type": "text", "value": "One"}},
            {"field_id": "tags", "value": {"type": "multi_enum", "values": ["red", "blue"]}}
        ])
    );
    // Nothing checked: the sentinel alone is null (a non-nullable field then
    // refuses in storage). The spec may come before or after the boxes.
    let (form, _) = with(&[field("spec.tags", spec), field("value.tags", "")]).unwrap();
    assert_eq!(form.values[1]["value"], json!({"type": "null"}));
    // Posted order is kept as posted: storage, not the parse, refuses an
    // order other than the declaration's or a repeat.
    let (form, _) = with(&[
        field("value.tags", "blue"),
        field("value.tags", "red"),
        field("value.tags", "red"),
        field("spec.tags", spec),
    ])
    .unwrap();
    assert_eq!(
        form.values[1]["value"],
        json!({"type": "multi_enum", "values": ["blue", "red", "red"]})
    );
    // A multi-select without its spec, and a scalar posted twice, are
    // malformed.
    assert!(with(&[field("value.tags", "red")]).is_none());
    assert!(with(&[field("value.title", "Two")]).is_none());
}

#[test]
fn normalized_action_money_and_human_form_money_share_one_minor_unit_request() {
    let spec = json!({"type":"money","currency":"USD","minor_unit_exponent":2});
    let minor = crate::actions::resolve::cents("$86.00").unwrap();
    let action_value = typed_value(&spec, &minor).unwrap();
    assert_eq!(action_value["minor_units"], "8600");
    assert_eq!(crate::actions::resolve::display(&action_value), "$86.00");

    let (mut command, _) = fixture_request();
    command["values"] = json!([{"field_id":"amount","value":action_value}]);
    let mut fields = [
        "publication_id",
        "schema_id",
        "schema_version_expected",
        "record_id",
        "expected_record_version",
        "expected_work_version",
        "idempotency_key",
    ]
    .into_iter()
    .map(|key| {
        let value = &command[key];
        (
            key.to_owned(),
            value
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| value.to_string()),
        )
    })
    .collect::<Vec<_>>();
    fields.extend([
        (
            "collection_id".into(),
            "00000000-0000-4000-8000-0000000000ce".into(),
        ),
        ("value.amount".into(), "86.00".into()),
        ("spec.amount".into(), spec.to_string()),
    ]);
    let app = command["app_id"].as_str().unwrap();
    let work = command["work_id"].as_str().unwrap();
    let id = command["command_id"].as_str().unwrap();
    let (form, _) = routes::parse_form_for_tests(&fields, app, work, id).unwrap();
    let json =
        routes::parse_json_for_tests(&serde_json::to_vec(&command).unwrap(), app, work, id, None)
            .unwrap();
    assert_eq!(
        form, json,
        "only the human form boundary converts major units"
    );
    assert_eq!(form.values[0]["value"]["minor_units"], "8600");
}

#[test]
fn money_forms_use_exact_major_units_while_json_remains_minor_units() {
    let spec = json!({"type":"money","currency":"USD","minor_unit_exponent":2});
    for (display, minor) in [
        ("12.50", "1250"),
        ("12", "1200"),
        (".50", "50"),
        ("0.01", "1"),
        ("-12.50", "-1250"),
        ("-0.00", "0"),
        ("00012.50", "1250"),
        (" 12.50 ", "1250"),
        (
            "999999999999999999999999999999999999.99",
            "99999999999999999999999999999999999999",
        ),
    ] {
        assert_eq!(
            form_typed_value(&spec, display).unwrap()["minor_units"],
            minor
        );
        let value =
            json!({"type":"money","minor_units":minor,"currency":"USD","minor_unit_exponent":2});
        let shown = super::value_text(&value);
        assert_eq!(form_typed_value(&spec, &shown).unwrap(), value);
    }
    for invalid in [
        "1e2",
        "12.501",
        "1,250.00",
        "$12.50",
        "NaN",
        "+1.00",
        "--1",
        "1.2.3",
        ".",
        "9999999999999999999999999999999999999.99",
    ] {
        assert_eq!(form_typed_value(&spec, invalid), None, "accepted {invalid}");
    }
    assert_eq!(
        super::value_text(&json!({"type":"money","minor_units":"1","minor_unit_exponent":2})),
        "0.01"
    );
    assert_eq!(
        super::value_text(&json!({"type":"money","minor_units":"-1","minor_unit_exponent":2})),
        "-0.01"
    );
    assert_eq!(super::money_minor_units("2.5", 1), Some("25".into()));
    assert_eq!(super::money_minor_units("2.5", 0), None);
    assert_eq!(super::money_minor_units("1", 99), None);
    let (mut command, _) = fixture_request();
    command["values"] = json!([{"field_id":"amount","value":{"type":"money","minor_units":"1250","currency":"USD","minor_unit_exponent":2}}]);
    let parse = |command: &Value| {
        routes::parse_json_for_tests(
            &serde_json::to_vec(command).unwrap(),
            command["app_id"].as_str().unwrap(),
            command["work_id"].as_str().unwrap(),
            command["command_id"].as_str().unwrap(),
            None,
        )
    };
    assert_eq!(
        parse(&command).unwrap().values[0]["value"]["minor_units"],
        "1250"
    );
    command["values"][0]["value"]["minor_units"] = json!("12.50");
    assert_eq!(
        parse(&command).unwrap().values[0]["value"]["minor_units"],
        "12.50",
        "JSON values are never converted by the form boundary; storage separately refuses this noninteger"
    );
}

/// APP-090 review: an enum's select never picks a value the member did not
/// choose. A field that may be empty offers "Not set" first, selected while
/// it is empty, so a submit that edits another field keeps it empty (the
/// empty value posts as null). A held value no longer among the declared
/// values stays offered and selected, so a submit keeps it and storage judges
/// it. Only a field that must hold a value starts on its first value.
#[test]
fn offered_choices_keep_an_empty_or_stale_enum_as_it_is() {
    let row = |value: &str, nullable: bool| super::FieldRow {
        id: "status".into(),
        kind: "enum".into(),
        value: value.into(),
        input: "value.status".into(),
        spec: r#"{"type":"enum"}"#.into(),
        spec_input: "spec.status".into(),
        options: "needs_context | reviewed".into(),
        nullable,
        writable: true,
        choices: Vec::new(),
        nothing_to_choose: false,
    };
    let shown = |row: &super::FieldRow| {
        super::offered_choices(row)
            .into_iter()
            .map(|c| (c.value, c.label, c.selected))
            .collect::<Vec<_>>()
    };
    let choice =
        |value: &str, label: &str, selected: bool| (value.to_owned(), label.to_owned(), selected);
    // May be empty and is empty: "Not set" first and selected.
    assert_eq!(
        shown(&row("", true)),
        [
            choice("", "Not set", true),
            choice("needs_context", "needs_context", false),
            choice("reviewed", "reviewed", false),
        ]
    );
    // May be empty and holds a value: that value selected, "Not set" offered.
    assert_eq!(
        shown(&row("reviewed", true)),
        [
            choice("", "Not set", false),
            choice("needs_context", "needs_context", false),
            choice("reviewed", "reviewed", true),
        ]
    );
    // Must hold a value and is empty (a new record): the first value.
    assert_eq!(
        shown(&row("", false)),
        [
            choice("needs_context", "needs_context", true),
            choice("reviewed", "reviewed", false),
        ]
    );
    // Holds a value the schema no longer declares: kept, selected, first.
    for nullable in [false, true] {
        let offered = shown(&row("archived", nullable));
        assert_eq!(offered[0], choice("archived", "archived", true));
        assert_eq!(offered.iter().filter(|c| c.2).count(), 1, "{offered:?}");
        assert_eq!(offered.len(), if nullable { 4 } else { 3 });
    }
}

/// APP-090 review round 2: the whole path of the earlier finding, from the
/// select the record page draws to the request storage receives. An enum
/// that may be empty and is empty shows "Not set" selected; a browser posts
/// the selected option's value under the field's name; the form boundary
/// types that empty text as the null value, never as the first declared
/// value. So a submit that leaves the select alone writes no value for it
/// (storage admits the null value only for a nullable field: `compatible`).
/// Choosing a value posts that value, and a field that must hold a value
/// still starts on its first one.
#[test]
fn an_empty_nullable_enum_posts_the_null_value_from_its_select() {
    let (command, _) = fixture_request();
    let (app, work, id) = (
        command["app_id"].as_str().unwrap(),
        command["work_id"].as_str().unwrap(),
        command["command_id"].as_str().unwrap(),
    );
    let spec = r#"{"type":"enum","values":["low","high"]}"#;
    let row = |value: &str, nullable: bool| super::FieldRow {
        id: "priority".into(),
        kind: "enum".into(),
        value: value.into(),
        input: "value.priority".into(),
        spec: spec.into(),
        spec_input: "spec.priority".into(),
        options: "low | high".into(),
        nullable,
        writable: true,
        choices: Vec::new(),
        nothing_to_choose: false,
    };
    // What a browser posts for an untouched select: its selected option.
    let untouched = |row: &super::FieldRow| {
        let offered = super::offered_choices(row);
        let selected: Vec<_> = offered.iter().filter(|c| c.selected).collect();
        assert_eq!(selected.len(), 1, "{offered:?}");
        selected[0].value.clone()
    };
    let field = |name: &str, value: &str| (name.to_owned(), value.to_owned());
    let posted = |row: &super::FieldRow, chosen: &str| {
        let fields = vec![
            field("csrf", "token"),
            field("idempotency_key", "0123456789abcdef0123456789abcdef"),
            field("collection_id", "00000000-0000-4000-8000-0000000000ce"),
            field(
                "publication_id",
                command["publication_id"].as_str().unwrap(),
            ),
            field("schema_id", "decision"),
            field("schema_version_expected", "1"),
            field("record_id", command["record_id"].as_str().unwrap()),
            field("expected_record_version", "1"),
            field("expected_work_version", "1"),
            field(&row.input, chosen),
            field(&row.spec_input, &row.spec),
            field("value.note", "Edited note"),
            field("spec.note", "{\"type\":\"text\"}"),
        ];
        let (request, _) = routes::parse_form_for_tests(&fields, app, work, id).unwrap();
        request.values
    };
    // May be empty, is empty, left alone: the null value; the note is written.
    let empty = row("", true);
    assert_eq!(untouched(&empty), "");
    assert_eq!(
        posted(&empty, &untouched(&empty)),
        json!([
            {"field_id": "priority", "value": {"type": "null"}},
            {"field_id": "note", "value": {"type": "text", "value": "Edited note"}},
        ])
    );
    // A member who picks a value posts it.
    assert_eq!(
        posted(&empty, "high")[0],
        json!({"field_id": "priority", "value": {"type": "enum", "value": "high"}})
    );
    // May be empty and holds a value, left alone: the held value, unchanged.
    let held = row("high", true);
    assert_eq!(
        posted(&held, &untouched(&held))[0]["value"],
        json!({"type": "enum", "value": "high"})
    );
    // A member who clears it ("Not set") posts the null value.
    assert_eq!(posted(&held, "")[0]["value"], json!({"type": "null"}));
    // Must hold a value and holds none: the first declared value.
    let required = row("", false);
    assert_eq!(
        posted(&required, &untouched(&required))[0]["value"],
        json!({"type": "enum", "value": "low"})
    );
}

// --- APP-030: general generated forms --------------------------------------
// The vector (`storage::command_qualification::FORM_PARITY`) holds three
// forms of a general definition as the server renders them and the one
// `command_request` each must become. Here: the route's form parse of what a
// browser posts with no script equals its JSON parse of that request, with
// one payload identity; and the vector's controls are the record page's form
// for the definition (`pages.rs`), with the canvas card and app page form
// (`query::canvas::form_card`, the form that activates) held to the same
// names, order and spec echoes. `app/admin/test/form-parity.test.ts` holds the
// canvas client to the same request, and the command campaign commits it
// both ways on PostgreSQL.

#[test]
fn a_general_form_is_one_request_posted_natively_or_sent_by_the_activated_page() {
    use crate::storage::command_qualification::{form_parity, native_pairs};
    use axum::http::{HeaderMap, HeaderValue};
    let vector = form_parity();
    let (app, work) = (
        vector["app"].as_str().unwrap(),
        vector["work"].as_str().unwrap(),
    );
    let cases = vector["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 3);
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let command = case["command"].as_str().unwrap();
        // The browser's body, through the urlencoded round trip the route reads.
        let mut body = url::form_urlencoded::Serializer::new(String::new());
        for (control, value) in native_pairs(&case["controls"]) {
            body.append_pair(&control, &value);
        }
        let posted: Vec<(String, String)> = url::form_urlencoded::parse(body.finish().as_bytes())
            .into_owned()
            .collect();
        let (form, collection) = routes::parse_form_for_tests(&posted, app, work, command)
            .unwrap_or_else(|| panic!("{name}: the posted form parses"));
        assert_eq!(collection, "00000000-0000-4000-8000-000000003012");
        // The activated page's body, its key in the header as commands.ts sends it.
        let key = case["request"]["idempotency_key"].as_str().unwrap();
        let mut headers = HeaderMap::new();
        headers.insert("idempotency-key", HeaderValue::from_str(key).unwrap());
        let sent = routes::json_request_for_tests(
            &headers,
            &serde_json::to_vec(&case["request"]).unwrap(),
            app,
            work,
            command,
        )
        .unwrap_or_else(|code| panic!("{name}: {code}"));
        assert_eq!(form, sent, "{name}");
        assert!(form.well_formed(), "{name}");
        let identity = super::payload::digest(&form).expect("a payload digest");
        assert_eq!(
            super::payload::digest(&sent).as_deref(),
            Some(identity.as_str()),
            "{name}"
        );
        // Every typed value is part of that identity: one control changed
        // is another payload (a conflict under the same key), or no request.
        let digest_of = |pairs: &[(String, String)]| {
            routes::parse_form_for_tests(pairs, app, work, command)
                .and_then(|(request, _)| super::payload::digest(&request))
        };
        let mut edits = 0;
        for index in 0..posted.len() {
            if !posted[index].0.starts_with("value.") {
                continue;
            }
            let mut edited = posted.clone();
            edited[index].1 = match posted[index].1.as_str() {
                "true" => "false",
                "false" => "true",
                _ => "changed",
            }
            .to_owned();
            assert_ne!(
                digest_of(&edited).as_deref(),
                Some(identity.as_str()),
                "{name}: {} edited",
                posted[index].0
            );
            edits += 1;
        }
        assert!(edits >= 4, "{name}");
        // The premise is part of it too; the key is not.
        for premise in [
            "expected_record_version",
            "expected_work_version",
            "schema_version_expected",
        ] {
            let mut moved = posted.clone();
            let slot = moved.iter_mut().find(|(n, _)| n == premise).unwrap();
            slot.1 = (slot.1.parse::<i64>().unwrap() + 1).to_string();
            assert_ne!(
                digest_of(&moved).as_deref(),
                Some(identity.as_str()),
                "{name}: {premise}"
            );
        }
        let mut rekeyed = posted.clone();
        let slot = rekeyed
            .iter_mut()
            .find(|(n, _)| n == "idempotency_key")
            .unwrap();
        slot.1 = "f".repeat(32);
        assert_eq!(
            digest_of(&rekeyed).as_deref(),
            Some(identity.as_str()),
            "{name}"
        );
    }
}

#[test]
fn the_parity_vector_is_the_form_the_server_renders_for_the_general_definition() {
    use crate::storage::command_qualification::{form_parity, general_forms_definition, FORMS_APP};
    use crate::storage::{RecordCommand, RecordDetail, RecordField, RecordRow, RecordsListing};
    let definition = general_forms_definition();
    crate::admission::admit_definition(&serde_json::to_vec(&definition).unwrap())
        .expect("the general forms definition admits");
    let content = &definition["content"];
    let text = |value: &Value| value.as_str().unwrap().to_owned();
    let entries = content["record_schemas"]
        .as_array()
        .unwrap()
        .iter()
        .find(|schema| schema["id"] == "entries")
        .unwrap();
    let fields: Vec<RecordField> = entries["fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|field| RecordField {
            id: text(&field["id"]),
            value_type: field["value_type"].clone(),
            nullable: field["nullable"].as_bool().unwrap(),
            value: json!({"type": "null"}),
            writable: false,
        })
        .collect();
    let commands: Vec<RecordCommand> = content["commands"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|command| command["record_schema_id"] == "entries")
        .map(|command| RecordCommand {
            id: text(&command["id"]),
            operation: text(&command["operation"]),
            writable_fields: command["writable_fields"]
                .as_array()
                .unwrap()
                .iter()
                .map(text)
                .collect(),
            transitions: command["transitions"]
                .as_array()
                .unwrap()
                .iter()
                .map(|t| (text(&t["field_id"]), text(&t["from"]), text(&t["to"])))
                .collect(),
            rules: crate::storage::rules::Rules {
                transitions: Vec::new(),
                initial: command
                    .get("initial")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .map(|initial| (text(&initial["field_id"]), text(&initial["value"]), None))
                    .collect(),
            },
        })
        .collect();
    let vector = form_parity();
    assert_eq!(vector["app"], FORMS_APP);
    let (app, work) = (text(&vector["app"]), text(&vector["work"]));
    let places = "00000000-0000-4000-8000-000000003014";
    for case in vector["cases"].as_array().unwrap() {
        let name = text(&case["name"]);
        let command = text(&case["command"]);
        let controls = case["controls"].as_array().unwrap();
        let hidden = |wanted: &str| {
            let mut found = controls.iter().filter(|c| c["name"] == wanted);
            let control = found.next().unwrap_or_else(|| panic!("{name}: {wanted}"));
            assert!(found.next().is_none() && control["type"] == "hidden");
            text(&control["value"])
        };
        let detail = RecordDetail {
            record_id: hidden("record_id"),
            collection: hidden("collection_id"),
            schema: "entries".into(),
            schema_version: 1,
            publication: hidden("publication_id"),
            definition_digest: format!("sha256:{}", "7".repeat(64)),
            work_version: 1,
            version: hidden("expected_record_version").parse().unwrap(),
            fields: fields.clone(),
            commands: commands.clone(),
            can_write: true,
            bindings: vec![("places".to_owned(), places.to_owned())],
            own: false,
        };
        let mut view = super::view_for_command(
            &app,
            &work,
            &detail,
            hidden("csrf"),
            hidden("idempotency_key"),
            Some(&command),
        );
        assert_eq!(
            (view.command.as_str(), view.can_write),
            (command.as_str(), true)
        );
        assert_eq!(
            view.action,
            format!("/v1/work/{app}/{work}/commands/{command}")
        );
        // The picker: the vector's place when the case selects one, nothing
        // to choose when its select is disabled.
        let picked = controls
            .iter()
            .find(|c| c["name"] == "value.place" && c["disabled"] != json!(true))
            .map(|c| text(&c["value"]));
        if super::writes_reference(&view) {
            let listing = RecordsListing {
                app: app.clone(),
                work: work.clone(),
                publication: detail.publication.clone(),
                definition_digest: String::new(),
                work_version: 1,
                can_write: true,
                collections: Vec::new(),
                records: picked
                    .iter()
                    .map(|record| RecordRow {
                        record_id: record.clone(),
                        collection: places.into(),
                        schema: "places".into(),
                        version: 1,
                        commit_sequence: 1,
                        committed_at: "2026-12-02T15:00:00Z".into(),
                        creator: String::new(),
                        updater: String::new(),
                        values: json!([{"field_id": "name", "value": {"type": "text", "value": "Depot"}}]),
                    })
                    .collect(),
                truncated: false,
            };
            super::fill_references(&mut view, &detail.bindings, &listing);
        }
        // The hidden premise, in the order every renderer writes it.
        let premise = [
            ("csrf", &view.csrf),
            ("idempotency_key", &view.idempotency_key),
            ("collection_id", &view.collection),
            ("publication_id", &view.publication),
            ("schema_id", &view.schema),
            ("schema_version_expected", &view.schema_version),
            ("record_id", &view.record_id),
            ("expected_record_version", &view.version),
            ("expected_work_version", &view.work_version),
        ];
        for (index, (input, shown)) in premise.iter().enumerate() {
            assert_eq!(controls[index]["name"], *input, "{name}");
            assert_eq!(&hidden(input), *shown, "{name}: {input}");
        }
        // Then one group per writable row, in row order: its control (the
        // record page's choice by kind, `pages.rs`), then its spec echo. A
        // row the command does not write has no control. The canvas card and
        // app page form is checked against the same vector further down.
        let mut expected: Vec<(String, String, Value)> = Vec::new();
        for row in view.fields.iter().filter(|row| row.writable) {
            let input = |kind: &str, value: Value| (row.input.clone(), kind.to_owned(), value);
            if row.kind == "multi_enum" {
                expected.push(input("hidden", json!("")));
                for choice in &row.choices {
                    expected.push(input("checkbox", json!(choice.value)));
                }
            } else if row.nothing_to_choose {
                expected.push(input("select", json!("")));
            } else if let Some(choice) = row.choices.iter().find(|choice| choice.selected) {
                expected.push(input("select", json!(choice.value)));
            } else {
                // A text box: the vector holds what the member typed, except
                // a declared initial value, which the server fills in.
                let typed = controls
                    .iter()
                    .find(|c| c["name"] == row.input.as_str())
                    .map(|c| c["value"].clone())
                    .unwrap_or_default();
                if row.id == "state" {
                    assert_eq!((row.value.as_str(), &typed), ("open", &json!("open")));
                }
                expected.push(input("text", typed));
            }
            expected.push((
                row.spec_input.clone(),
                "hidden".to_owned(),
                serde_json::from_str(&row.spec).unwrap(),
            ));
        }
        let rendered: Vec<(String, String, Value)> = controls[premise.len()..]
            .iter()
            .map(|c| {
                (
                    text(&c["name"]),
                    text(&c["type"]),
                    c.get("json").unwrap_or(&c["value"]).clone(),
                )
            })
            .collect();
        assert_eq!(rendered, expected, "{name}");
        let disabled: Vec<&str> = controls
            .iter()
            .filter(|c| c["disabled"] == json!(true))
            .map(|c| c["name"].as_str().unwrap())
            .collect();
        let nothing: Vec<&str> = view
            .fields
            .iter()
            .filter(|row| row.nothing_to_choose)
            .map(|row| row.input.as_str())
            .collect();
        assert_eq!(disabled, nothing, "{name}");

        // The canvas card and the app page render this model through
        // `query::canvas::form_card`: that is the form that activates. It
        // has the same premise and, per writable row in the same order, the
        // same control name and spec echo as the vector. One control differs
        // from the record page: a declared enum is a select of its declared
        // values (the first one chosen when the record holds none), where
        // the record page and the vector have a text box. A select and a text
        // box post one name with one value, so the request is the same; the
        // admin test sends the vector with its enums as selects.
        let card = crate::query::canvas::form_card(&work, &view).expect("a writer has a form");
        assert_eq!(
            [
                &card.csrf,
                &card.idempotency_key,
                &card.collection,
                &card.publication,
                &card.schema,
                &card.schema_version,
                &card.record,
                &card.record_version,
                &card.work_version,
            ],
            premise.map(|(_, shown)| shown),
            "{name}"
        );
        assert_eq!(
            (card.command.as_str(), &card.action),
            (command.as_str(), &view.action),
            "{name}"
        );
        let mut names: Vec<&str> = controls[premise.len()..]
            .iter()
            .map(|c| c["name"].as_str().unwrap())
            .collect();
        names.dedup();
        let written: Vec<_> = card.fields.iter().filter(|field| field.writable).collect();
        assert_eq!(
            written
                .iter()
                .flat_map(|field| [field.input.as_str(), field.spec_input.as_str()])
                .collect::<Vec<_>>(),
            names,
            "{name}"
        );
        let mut selects = Vec::new();
        for field in written {
            let control = |wanted: &str| controls.iter().find(|c| c["name"] == wanted).unwrap();
            let spec = &control(&field.spec_input)["json"];
            assert_eq!(
                &serde_json::from_str::<Value>(&field.spec).unwrap(),
                spec,
                "{name}: {}",
                field.id
            );
            let declared: Vec<&str> = spec["values"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|value| value.as_str().unwrap())
                .collect();
            let offered: Vec<&str> = field.choices.iter().map(|c| c.value.as_str()).collect();
            let chosen: Vec<&str> = field
                .choices
                .iter()
                .filter(|c| c.selected)
                .map(|c| c.value.as_str())
                .collect();
            let row = view.fields.iter().find(|row| row.id == field.id).unwrap();
            // Exactly one control per row.
            let shape = (
                field.has_text,
                field.has_choices,
                field.no_choices,
                field.has_checkboxes,
            );
            match spec["type"].as_str().unwrap() {
                "enum" => {
                    assert_eq!(shape, (false, true, false, false), "{name}: {}", field.id);
                    // The declared values this command may set, in declared
                    // order (a field with a declared start offers only it).
                    let mut allowed = declared.clone();
                    allowed.retain(|value| offered.contains(value));
                    assert!(!offered.is_empty(), "{name}: {}", field.id);
                    assert_eq!(offered, allowed, "{name}: {}", field.id);
                    let held = if row.value.is_empty() {
                        offered[0]
                    } else {
                        row.value.as_str()
                    };
                    assert_eq!(chosen, [held], "{name}: {}", field.id);
                    // The select can hold what the vector posts for it.
                    let typed = control(&field.input)["value"].as_str().unwrap();
                    assert!(offered.contains(&typed), "{name}: {}", field.id);
                    selects.push(field.id.as_str());
                }
                "multi_enum" => {
                    assert_eq!(shape, (false, false, false, true), "{name}: {}", field.id);
                    assert_eq!(offered, declared, "{name}: {}", field.id);
                }
                "reference" if row.nothing_to_choose => {
                    assert_eq!(shape, (false, false, true, false), "{name}: {}", field.id);
                }
                "reference" => {
                    assert_eq!(shape, (false, true, false, false), "{name}: {}", field.id);
                    assert_eq!(picked.as_deref(), chosen.first().copied(), "{name}");
                    assert_eq!(field.value, picked.clone().unwrap(), "{name}");
                }
                _ => assert_eq!(shape, (true, false, false, false), "{name}: {}", field.id),
            }
        }
        // `log` writes both enums; `revise` writes none.
        let enums: &[&str] = if command == "log" {
            &["kind", "state"]
        } else {
            &[]
        };
        assert_eq!(selects, enums, "{name}");
    }
}
