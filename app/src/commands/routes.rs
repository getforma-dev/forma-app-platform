//! The command route, the outcome lookup and the record page (module notes
//! in `commands`). Refusal order for the `POST`: fetch metadata (403), the
//! session (uniform 404), the bounded body (413), the synchronizer token of a
//! form (403), the body as forma-json-v1, the key and the shape (400), the
//! member's write window (429 with `Retry-After`; APP-215), and only then
//! storage. ADR-020: storage's typed refusals answer 422 with the code alone
//! (`requirement_not_met`, `unchanged`); a form returns to the record page
//! with the refused notice.
use super::{payload, Notice, RecordPage};
use crate::{
    auth::{capability, cookies, csrf, Auth},
    http::{self, UniformPath},
    storage::{
        self, idempotency_key_shaped, CommandRequest, CommandResult, Lookup, TrustedRequest,
        COMMAND_HANDLER_DEADLINE,
    },
};
use axum::{
    extract::{Request, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Router,
};
use serde_json::{json, Map, Value};
use std::{sync::Arc, time::Duration};
use tokio::time::Instant;

/// ADR-007 D7.14: the JSON command route's body limit (the maximum canonical
/// command: 32 values of up to 2,000 characters), `http::COMMAND_BODY_LIMIT`
/// (APP-074). The record page's form is bounded the same way.
pub const COMMAND_BODY_LIMIT: usize = http::COMMAND_BODY_LIMIT;
/// D7.9: `Retry-After` on `in_flight` and `busy`.
const RETRY_AFTER_SECONDS: u64 = 2;
/// Storage finishes before the 5 s handler deadline middleware answers 503.
const STORAGE_MARGIN: Duration = Duration::from_millis(400);

pub struct Commands {
    pub auth: Arc<Auth>,
    pub page: Arc<dyn RecordPage>,
}

pub fn router(state: Arc<Commands>) -> Router {
    Router::new()
        .route("/v1/work/{app}/{work}/commands/{command}", post(submit))
        .route(
            "/v1/work/{app}/{work}/commands/{command}/outcomes/{key}",
            get(outcome),
        )
        .route(
            "/work/{app}/{work}/records/{collection}/{record}",
            get(record_page),
        )
        .with_state(state)
}

/// The live workspace session behind the request; otherwise the response to
/// send: the uniform 404, or 409 `busy` with `Retry-After` when session
/// resolution waited past `lock_timeout` on the member's row (D7.9,
/// APP-086, APP-014 finding F1).
async fn session(auth: &Auth, headers: &HeaderMap) -> Result<(String, TrustedRequest), Response> {
    let cookie = cookies::read(headers, cookies::SESSION).ok_or_else(http::not_found)?;
    let stores = auth.stores.as_ref().ok_or_else(http::not_found)?;
    let live = |reference: &str| auth.vault.contains(reference);
    match stores.workspace.resolve_session(&cookie, &live).await {
        Ok(Lookup::Live(request)) => Ok((cookie, request)),
        Ok(Lookup::Ended(ended)) => {
            auth.revoke(&ended).await;
            Err(http::not_found())
        }
        Ok(Lookup::Busy) => Err(http::busy()),
        Ok(Lookup::Absent) | Err(_) => Err(http::not_found()),
    }
}

/// D7.9 `in_flight` and `busy`: 409 with `retry_after_seconds` in the body
/// (contract `problem`) and the same seconds in `Retry-After`.
fn waiting(code: &'static str) -> Response {
    let mut response = http::problem_with(
        StatusCode::CONFLICT,
        code,
        json!({"retry_after_seconds": RETRY_AFTER_SECONDS}),
    );
    response.headers_mut().insert(
        header::RETRY_AFTER,
        HeaderValue::from_str(&RETRY_AFTER_SECONDS.to_string()).expect("decimal"),
    );
    response
}
/// A forma-json-v1 document as `application/json` with the security headers.
fn document(status: StatusCode, value: &Value) -> Response {
    let Ok(bytes) = crate::admission::encode(value) else {
        return http::unavailable();
    };
    let mut response = (status, bytes).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    http::secure(response.headers_mut());
    response
}

/// How the request arrived, which decides the answer's shape.
enum Mode {
    Json,
    /// The record page's form: the collection for the redirect back.
    Form {
        collection: String,
    },
}

/// The route's answer for a storage result (D7.9 HTTP rows). A form returns
/// to the page of the record the outcome names: the requested record, or
/// (ADR-020 C2) the creator's own entry a keyed create replaced.
fn answer(
    mode: &Mode,
    app: &str,
    work: &str,
    record: &str,
    result: Result<CommandResult, storage::Error>,
) -> Response {
    let record = match &result {
        Ok(CommandResult::Committed(outcome)) | Ok(CommandResult::Replayed(outcome))
            if storage::valid_identifier(&outcome.record_id) =>
        {
            outcome.record_id.clone()
        }
        _ => record.to_owned(),
    };
    match mode {
        Mode::Json => match result {
            Ok(CommandResult::Committed(outcome)) | Ok(CommandResult::Replayed(outcome)) => {
                document(StatusCode::OK, &outcome.document())
            }
            Ok(CommandResult::Conflict(view)) => http::problem_with(
                StatusCode::CONFLICT,
                "conflict",
                json!({"recovery_view": view.document()}),
            ),
            Ok(CommandResult::Stale(current)) => http::problem_with(
                StatusCode::PRECONDITION_FAILED,
                "stale",
                json!({"current_revision": {
                    "publication_id": current.publication,
                    "definition_revision_id": current.revision,
                    "definition_digest": current.definition_digest,
                    "work_version": current.work_version,
                }}),
            ),
            Ok(CommandResult::InFlight) => waiting("in_flight"),
            Ok(CommandResult::Busy) => waiting("busy"),
            // ADR-020: the code alone (edition impl-2026-11-14.2 pairs no
            // recovery view, revision, limit or Retry-After with it).
            Ok(CommandResult::Refused(refusal)) => {
                http::problem(StatusCode::UNPROCESSABLE_ENTITY, refusal.code())
            }
            Err(storage::Error::ProjectionLimit) => {
                http::problem(StatusCode::UNPROCESSABLE_ENTITY, "app_data_limit")
            }
            Err(storage::Error::Denied) => http::not_found(),
            Err(storage::Error::UnknownOutcome) => {
                http::problem(StatusCode::SERVICE_UNAVAILABLE, "unknown_outcome")
            }
            Err(_) => http::unavailable(),
        },
        Mode::Form { collection } => {
            let notice = match result {
                Ok(CommandResult::Committed(_)) => Notice::Committed,
                Ok(CommandResult::Replayed(_)) => Notice::Replayed,
                Ok(CommandResult::Conflict(_)) => Notice::Conflict,
                Ok(CommandResult::Stale(_)) => Notice::Stale,
                Ok(CommandResult::InFlight) => Notice::InFlight,
                Ok(CommandResult::Busy) => Notice::Busy,
                // The session loaded the page it posts from (the token is
                // bound to it): storage's refusal of a value returns there,
                // and so do ADR-020's typed refusals.
                Ok(CommandResult::Refused(_))
                | Err(storage::Error::Denied | storage::Error::ProjectionLimit) => Notice::Refused,
                Err(storage::Error::UnknownOutcome) => Notice::Unknown,
                Err(_) => return http::unavailable(),
            };
            http::see_other(&format!(
                "/work/{app}/{work}/records/{collection}/{record}?notice={}",
                notice.name()
            ))
        }
    }
}

fn integer(value: Option<&Value>) -> Option<i64> {
    value.and_then(Value::as_i64)
}
fn string(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).map(str::to_owned)
}

/// The `Idempotency-Key` header: absent, or exactly one value used verbatim
/// (APP-013 review m4: no trimming; a repeated header is malformed).
fn header_key(headers: &HeaderMap) -> Result<Option<String>, ()> {
    let mut values = headers.get_all("idempotency-key").iter();
    match (values.next(), values.next()) {
        (None, _) => Ok(None),
        (Some(value), None) => value.to_str().map(|v| Some(v.to_owned())).map_err(|_| ()),
        (Some(_), Some(_)) => Err(()),
    }
}

/// A JSON command request, or the 400 code refusing it. The body is decoded
/// once as forma-json-v1 (`admission::decode`: duplicate members, fractions
/// and exponents refused, its 1 MiB and depth bounds above the 256 KiB
/// limit), so a body that is not a document is `malformed_command` before any
/// key question; then the header (exactly one, verbatim), then the key's
/// presence, then the shape.
fn json_request(
    headers: &HeaderMap,
    bytes: &[u8],
    app: &str,
    work: &str,
    command: &str,
) -> Result<CommandRequest, &'static str> {
    let body = crate::admission::decode(bytes).map_err(|_| "malformed_command")?;
    let key = header_key(headers).map_err(|()| "malformed_idempotency_key")?;
    if key.is_none() && body.get("idempotency_key").is_none() {
        return Err("missing_idempotency_key");
    }
    from_value(&body, app, work, command, key.as_deref()).ok_or("malformed_command")
}

/// The JSON body: the contract's `command_request`, whose app, work and
/// command must be the path's; the key comes from the header (or the body).
#[cfg(test)]
fn from_json(
    bytes: &[u8],
    app: &str,
    work: &str,
    command: &str,
    header_key: Option<&str>,
) -> Option<CommandRequest> {
    from_value(
        &crate::admission::decode(bytes).ok()?,
        app,
        work,
        command,
        header_key,
    )
}
fn from_value(
    body: &Value,
    app: &str,
    work: &str,
    command: &str,
    header_key: Option<&str>,
) -> Option<CommandRequest> {
    let object = body.as_object()?;
    let kind_ok = object.get("kind").and_then(Value::as_str) == Some("command_request")
        && integer(object.get("schema_version")) == Some(1);
    if !kind_ok
        || string(object.get("app_id"))? != app
        || string(object.get("work_id"))? != work
        || string(object.get("command_id"))? != command
    {
        return None;
    }
    let key = match (header_key, string(object.get("idempotency_key"))) {
        (Some(header), Some(body)) if header != body => return None,
        (Some(header), _) => header.to_owned(),
        (None, Some(body)) => body,
        (None, None) => return None,
    };
    let allowed = [
        "kind",
        "schema_version",
        "app_id",
        "work_id",
        "publication_id",
        "command_id",
        "schema_id",
        "schema_version_expected",
        "record_id",
        "expected_record_version",
        "expected_work_version",
        "values",
        "idempotency_key",
    ];
    if object.keys().any(|k| !allowed.contains(&k.as_str())) {
        return None;
    }
    Some(CommandRequest {
        app: app.to_owned(),
        work: work.to_owned(),
        publication: string(object.get("publication_id"))?,
        command: command.to_owned(),
        schema: string(object.get("schema_id"))?,
        schema_version_expected: integer(object.get("schema_version_expected"))?,
        record: string(object.get("record_id"))?,
        expected_record_version: integer(object.get("expected_record_version"))?,
        expected_work_version: integer(object.get("expected_work_version"))?,
        values: object.get("values")?.clone(),
        idempotency_key: key,
    })
}

/// An already-normalized scalar under the published field's `value_type`.
/// Money is an integer minor-unit string here: action resolution has already
/// converted its human input. Storage still judges the published schema.
pub(crate) fn typed_value(spec: &Value, raw: &str) -> Option<Value> {
    if raw.is_empty() {
        return Some(json!({"type": "null"}));
    }
    let kind = spec.get("type").and_then(Value::as_str)?;
    Some(match kind {
        "text" | "enum" | "date" | "timestamp" => json!({"type": kind, "value": raw}),
        "boolean" => json!({"type": "boolean", "value": matches!(raw, "true" | "on" | "1")}),
        "integer" => json!({"type": "integer", "value": raw, "unit": spec.get("unit")?}),
        "decimal" => {
            json!({"type": "decimal", "coefficient": raw, "scale": spec.get("scale")?, "unit": spec.get("unit")?})
        }
        "money" => {
            json!({"type": "money", "minor_units": raw, "currency": spec.get("currency")?, "minor_unit_exponent": spec.get("minor_unit_exponent")?})
        }
        "reference" => {
            json!({"type": "reference", "input_id": spec.get("target_input")?, "record_id": raw})
        }
        _ => return None,
    })
}

/// HTML form money is human major-unit text. Convert it exactly once at this
/// boundary, before the shared scalar constructor. An echoed spec grants no
/// authority; storage checks the resulting value against the published schema.
pub(crate) fn form_typed_value(spec: &Value, raw: &str) -> Option<Value> {
    if !raw.is_empty() && spec.get("type").and_then(Value::as_str) == Some("money") {
        let minor = super::money_minor_units(raw, spec.get("minor_unit_exponent")?.as_u64()?)?;
        typed_value(spec, &minor)
    } else {
        typed_value(spec, raw)
    }
}

/// ADR-020 §9 (APP-208): a checkbox group's posted texts as one typed
/// value. The form posts the input name once per checked box, after an empty
/// sentinel so that "nothing checked" still reaches the parse; the empties
/// are dropped and what remains is the selection in posted order (the
/// native form posts boxes in document order, the declaration's). None left
/// is the null value. Nothing is reordered or deduplicated here: storage
/// judges the composed value against the published schema (`compatible`).
pub(crate) fn form_multi_enum(raws: &[String]) -> Value {
    let values: Vec<&str> = raws
        .iter()
        .map(String::as_str)
        .filter(|raw| !raw.is_empty())
        .collect();
    if values.is_empty() {
        json!({"type": "null"})
    } else {
        json!({"type": "multi_enum", "values": values})
    }
}

/// The record page's form (D7.16): hidden premise fields, `value.<field>`
/// texts with their `spec.<field>` echoes, the key and the token. A
/// `multi_enum` field's texts (its checkbox group) compose one value; any
/// other field posted twice is malformed.
fn from_form(
    fields: &[(String, String)],
    app: &str,
    work: &str,
    command: &str,
) -> Option<(CommandRequest, String)> {
    let mut map: Map<String, Value> = Map::new();
    let mut values: Vec<(String, Vec<String>)> = Vec::new();
    let mut specs = Map::new();
    for (name, value) in fields {
        if let Some(field) = name.strip_prefix("value.") {
            match values.iter_mut().find(|(id, _)| id == field) {
                Some((_, raws)) => raws.push(value.clone()),
                None => values.push((field.to_owned(), vec![value.clone()])),
            }
        } else if let Some(field) = name.strip_prefix("spec.") {
            specs.insert(field.to_owned(), serde_json::from_str(value).ok()?);
        } else if map
            .insert(name.clone(), Value::String(value.clone()))
            .is_some()
        {
            return None;
        }
    }
    let text = |key: &str| map.get(key).and_then(Value::as_str).map(str::to_owned);
    let number = |key: &str| text(key).and_then(|v| v.parse::<i64>().ok());
    let values = values
        .into_iter()
        .map(|(field, raws)| {
            let spec = specs.get(&field)?;
            let value = if spec.get("type").and_then(Value::as_str) == Some("multi_enum") {
                form_multi_enum(&raws)
            } else {
                let [raw] = raws.as_slice() else {
                    return None;
                };
                form_typed_value(spec, raw)?
            };
            Some(json!({"field_id": field, "value": value}))
        })
        .collect::<Option<Vec<_>>>()?;
    let request = CommandRequest {
        app: app.to_owned(),
        work: work.to_owned(),
        publication: text("publication_id")?,
        command: command.to_owned(),
        schema: text("schema_id")?,
        schema_version_expected: number("schema_version_expected")?,
        record: text("record_id")?,
        expected_record_version: number("expected_record_version")?,
        expected_work_version: number("expected_work_version")?,
        values: Value::Array(values),
        idempotency_key: text("idempotency_key")?,
    };
    Some((request, text("collection_id")?))
}

async fn submit(
    State(state): State<Arc<Commands>>,
    UniformPath((app, work, command)): UniformPath<(String, String, String)>,
    request: Request,
) -> Response {
    let auth = &state.auth;
    let (parts, body) = request.into_parts();
    if !csrf::same_origin(&parts.headers, auth.origin()) {
        return http::cross_site();
    }
    if !(storage::valid_identifier(&app)
        && storage::valid_identifier(&work)
        && storage::valid_local_id(&command))
    {
        return http::not_found();
    }
    let (cookie, trusted) = match session(auth, &parts.headers).await {
        Ok(found) => found,
        Err(refused) => return refused,
    };
    // ADR-021 (APP-226): a command commit is a write; a viewer is refused.
    if !trusted.can(crate::storage::Capability::Write) {
        return http::viewer_read_only();
    }
    let Some(stores) = &auth.stores else {
        return http::not_found();
    };
    let Some(bytes) = http::bounded(body, COMMAND_BODY_LIMIT).await else {
        return http::payload_too_large();
    };
    let content_type = parts
        .headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let (mode, request) = match content_type.as_str() {
        "application/json" => match json_request(&parts.headers, &bytes, &app, &work, &command) {
            Ok(request) => (Mode::Json, request),
            Err(code) => return http::problem(StatusCode::BAD_REQUEST, code),
        },
        "application/x-www-form-urlencoded" => {
            let fields: Vec<(String, String)> =
                url::form_urlencoded::parse(&bytes).into_owned().collect();
            let token = fields
                .iter()
                .find(|(name, _)| name == "csrf")
                .map(|(_, value)| value.as_str())
                .unwrap_or("");
            if !auth.csrf.verify(csrf::Form::Command, &cookie, token) {
                return http::cross_site();
            }
            if !fields.iter().any(|(name, _)| name == "idempotency_key") {
                return http::problem(StatusCode::BAD_REQUEST, "missing_idempotency_key");
            }
            let Some((request, collection)) = from_form(&fields, &app, &work, &command) else {
                return http::problem(StatusCode::BAD_REQUEST, "malformed_command");
            };
            if !storage::valid_identifier(&collection) {
                return http::problem(StatusCode::BAD_REQUEST, "malformed_command");
            }
            (Mode::Form { collection }, request)
        }
        _ => return http::problem(StatusCode::BAD_REQUEST, "malformed_command"),
    };
    if !idempotency_key_shaped(&request.idempotency_key) {
        return http::problem(StatusCode::BAD_REQUEST, "malformed_idempotency_key");
    }
    if !request.well_formed() || payload::digest(&request).is_none() {
        return http::problem(StatusCode::BAD_REQUEST, "malformed_command");
    }
    // APP-215 (content M1): the audited command route had no per-member
    // window, so a member could script record creation into a shared app up
    // to the projection bound. It has its own window per member,
    // `COMMAND_WRITES` (300 an hour; APP-215 recheck), apart from the
    // `MEMBER_WRITES` the other row-creating routes share, taken after the
    // request is shaped so a malformed request is refused for free and only
    // a command that would reach storage counts; a replay of the same key
    // counts too. Over the window: 429 `too_many_requests` with
    // `Retry-After`, nothing written. The MCP and Slack commits keep their
    // own windows.
    if let Err(retry_after) = auth
        .limits
        .admit_command_write(trusted.organization(), trusted.principal())
    {
        return http::too_many_requests(retry_after);
    }
    let result = commit(stores, &trusted, &request).await;
    answer(&mode, &app, &work, &request.record, result)
}

/// The audited command route's commit (ADR-007 D7.9; APP-095's hook): the
/// request's shape, the commit under the handler deadline, the outcome log
/// line and the `record.committed` announcement. The route calls it after
/// its own refusals; APP-100's Slack Confirm and Approve call it with the
/// TrustedRequest of a resolved Slack link, so every write takes this one
/// path (ADR-011 I4).
pub(crate) async fn commit(
    stores: &storage::Stores,
    trusted: &TrustedRequest,
    request: &CommandRequest,
) -> Result<CommandResult, storage::Error> {
    if !idempotency_key_shaped(&request.idempotency_key)
        || !request.well_formed()
        || payload::digest(request).is_none()
    {
        return Err(storage::Error::Denied);
    }
    let deadline = Instant::now() + COMMAND_HANDLER_DEADLINE - STORAGE_MARGIN;
    let result = stores
        .data
        .commit_record_until(trusted, request, deadline)
        .await;
    tracing::info!(
        outcome = match &result {
            Ok(CommandResult::Committed(_)) => "committed",
            Ok(CommandResult::Replayed(_)) => "replayed",
            Ok(CommandResult::Conflict(_)) => "conflict",
            Ok(CommandResult::Stale(_)) => "stale",
            Ok(CommandResult::InFlight) => "in_flight",
            Ok(CommandResult::Busy) => "busy",
            Ok(CommandResult::Refused(refusal)) => refusal.code(),
            Err(storage::Error::Denied) => "denied",
            Err(storage::Error::UnknownOutcome) => "unknown_outcome",
            Err(_) => "unavailable",
        },
        "command.submit"
    );
    // APP-095: the committed record is announced in-process; subscribers are
    // re-authorized at delivery (`events`), so nothing is disclosed here.
    if let Ok(CommandResult::Committed(outcome)) = &result {
        crate::events::hub().record_committed(
            &outcome.organization,
            &outcome.app,
            &outcome.work,
            outcome.commit_sequence,
        );
    }
    result
}

/// ADR-002: after a lost response the client looks the outcome up by key
/// under current authority; another principal's outcome is the uniform 404.
async fn outcome(
    State(state): State<Arc<Commands>>,
    UniformPath((app, work, command, key)): UniformPath<(String, String, String, String)>,
    request: Request,
) -> Response {
    let auth = &state.auth;
    if !(storage::valid_identifier(&app)
        && storage::valid_identifier(&work)
        && storage::valid_local_id(&command)
        && idempotency_key_shaped(&key))
    {
        return http::not_found();
    }
    let (_, trusted) = match session(auth, request.headers()).await {
        Ok(found) => found,
        Err(refused) => return refused,
    };
    let Some(stores) = &auth.stores else {
        return http::not_found();
    };
    match stores
        .data
        .read_outcome(&trusted, &app, &work, &command, &key)
        .await
    {
        Ok(Some(outcome)) => document(StatusCode::OK, &outcome.document()),
        Ok(None) | Err(storage::Error::Denied) => http::not_found(),
        Err(_) => http::unavailable(),
    }
}

/// The closed `notice` query value after a form's redirect; anything else
/// is ignored (the page reads typed props only).
fn notice(query: Option<&str>) -> Option<Notice> {
    let query = query?;
    let mut found = None;
    for pair in query.split('&') {
        match pair.split_once('=') {
            Some(("notice", value)) if found.is_none() => found = Notice::parse(value),
            _ => return None,
        }
    }
    found
}

/// A fresh 128-bit key per render (D7.16), 32 lowercase hex digits.
fn fresh_key() -> Option<String> {
    capability::random_hex::<16>()
}

async fn record_page(
    State(state): State<Arc<Commands>>,
    UniformPath((app, work, collection, record)): UniformPath<(String, String, String, String)>,
    request: Request,
) -> Response {
    let auth = &state.auth;
    if !(storage::valid_identifier(&app)
        && storage::valid_identifier(&work)
        && storage::valid_identifier(&collection)
        && storage::valid_identifier(&record))
    {
        return http::not_found();
    }
    let (cookie, trusted) = match session(auth, request.headers()).await {
        Ok(found) => found,
        Err(refused) => return refused,
    };
    let Some(stores) = &auth.stores else {
        return http::not_found();
    };
    let detail = match stores
        .data
        .read_record_detail(&trusted, &app, &work, &collection, &record)
        .await
    {
        Ok(detail) => detail,
        Err(storage::Error::Denied) => return http::not_found(),
        Err(_) => return http::unavailable(),
    };
    let Some(key) = fresh_key() else {
        return http::unavailable();
    };
    let mut view = super::view(
        &app,
        &work,
        &detail,
        auth.csrf.token(csrf::Form::Command, &cookie),
        key,
        notice(request.uri().query()),
    );
    // ADR-020 (APP-205): a form that writes a reference picks among the
    // records the member may read (the work's listing, under own_rows), read
    // under the same pin as the detail or the page is unavailable.
    if super::writes_reference(&view) {
        let listing = match stores.data.list_records(&trusted, &app, &work).await {
            Ok(listing) => listing,
            Err(storage::Error::Denied) => return http::not_found(),
            Err(_) => return http::unavailable(),
        };
        if listing.publication != detail.publication || listing.work_version != detail.work_version
        {
            return http::unavailable();
        }
        super::fill_references(&mut view, &detail.bindings, &listing);
    }
    state.page.record(&view)
}

#[cfg(test)]
pub(crate) fn parse_form_for_tests(
    fields: &[(String, String)],
    app: &str,
    work: &str,
    command: &str,
) -> Option<(CommandRequest, String)> {
    from_form(fields, app, work, command)
}
#[cfg(test)]
pub(crate) fn parse_json_for_tests(
    bytes: &[u8],
    app: &str,
    work: &str,
    command: &str,
    key: Option<&str>,
) -> Option<CommandRequest> {
    from_json(bytes, app, work, command, key)
}
#[cfg(test)]
pub(crate) fn json_request_for_tests(
    headers: &HeaderMap,
    bytes: &[u8],
    app: &str,
    work: &str,
    command: &str,
) -> Result<CommandRequest, &'static str> {
    json_request(headers, bytes, app, work, command)
}
#[cfg(test)]
pub(crate) fn json_answer_for_tests(result: Result<CommandResult, storage::Error>) -> Response {
    answer(&Mode::Json, "a", "w", "r", result)
}
#[cfg(test)]
pub(crate) fn form_answer_for_tests(result: Result<CommandResult, storage::Error>) -> Response {
    answer(
        &Mode::Form {
            collection: "c".into(),
        },
        "a",
        "w",
        "r",
        result,
    )
}
#[cfg(test)]
pub(crate) fn notice_for_tests(query: Option<&str>) -> Option<Notice> {
    notice(query)
}
