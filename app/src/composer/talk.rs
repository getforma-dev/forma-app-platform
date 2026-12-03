//! `POST /v1/ask` and `POST /v1/shape` (APP-122; module notes in `ask` and
//! `shape`): the two AI jobs on things already on the canvas. Two routes,
//! two closed output shapes: where the member types decides the job.
//!
//! Both are same-origin `POST`s under a live workspace session, bodies of
//! at most [`BODY_LIMIT`], no query string, run under the long deadline (each
//! may wait on the model). Order, as `/v1/compose`: fetch metadata → session
//! → available (a model, or a demo organization's rehearsed path) → member
//! limit → body → shape → the read-only read of the scoped works → answer.
//!
//! `POST /v1/ask`: `{"question": "<1..500>", "scope": {"kind": "card" |
//! "app" | "canvas", "address": "<what the chip shows>", "works": [{"app_id",
//! "work_id", "address", "collection"?}]}}` (1 to 12 works; a card or app
//! scope names one; a card scope may name its collection, and then only that
//! collection's records are read into the answer). Answers exactly
//! `{"text", "receipts", "references"}`.
//!
//! `POST /v1/shape`: `{"address": "<as typed>", "words": "<1..300>",
//! "target": {"kind": "card", "app_id", "work_id", "card", "fields",
//! "collection" | "view"} | {"kind": "app", "app_id", "work_id"} |
//! {"kind": "widget", "widget", "state"}}`. Answers exactly
//! `{"target": "card"|"app"|"widget", "spec"}`. A card's fields are judged
//! against the published schema: a records card's against its collection's
//! fields (plus `filed_by`), a view card's against its view's result
//! columns, ids, types and enum values; anything else is `invalid_request`.
//! Authorization is a grants-only read (`Data::read_only_schema`, no record).
//!
//! Addresses are the canvas's, in any form it accepts: `expenses`,
//! `expenses.ledger`, `3.2`, or namespaced (`app:expenses`,
//! `card:expenses.ledger`, `widget:calculator`, `folder:q3`, APP-121).
//!
//! Refusals: the uniform 404 for no session and for any work the member
//! cannot read (another organization's included: nothing tells the two
//! apart); 403 `cross_site`; 413; 422 `invalid_request`; 422
//! `could_not_answer` (Ask: the model's reply was not an answer, a view spec
//! included) or `could_not_shape` (Shape: the reply was not the target's
//! spec, prose included); 429 (the member's window, or `daily_limit`: D10,
//! the app's daily model-call cap); 503 `composer_unavailable` (no model and
//! nothing rehearsed); 503 `unavailable`. Logs carry identities, the target
//! kind, codes, counts and durations; never the question, the words, a record
//! value or a spec.
use super::{
    ask,
    model::{self, Caller, ModelError, Source},
    shape, Composer,
};
use crate::{
    auth::{cookies, csrf, Auth},
    demo,
    http::{self, limits},
    query::worker::ColumnType,
    storage::{self, CollectionSummary, Lookup, TrustedRequest, WorkOutline},
    widgets::{
        customize::{Customizer, Failure},
        state::{self, Widget},
    },
};
use axum::{
    extract::{Request, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
    Router,
};
use serde_json::{json, Map, Value};
use std::{
    collections::BTreeSet,
    sync::Arc,
    time::{Duration, Instant},
};

pub const ASK_PATH: &str = "/v1/ask";
pub const SHAPE_PATH: &str = "/v1/shape";
pub const BODY_LIMIT: usize = 8192;
/// Per member: questions (several per conversation).
pub const ASK_MEMBER: &[limits::Window] = &[limits::per(120, 3600)];
/// Per member: shapes (several per rehearsal).
pub const SHAPE_MEMBER: &[limits::Window] = &[limits::per(120, 3600)];
const ASK_MAX_TOKENS: u32 = 700;
const ASK_BUDGET: Duration = Duration::from_secs(20);
const SHAPE_MAX_TOKENS: u32 = 500;
const SHAPE_BUDGET: Duration = Duration::from_secs(12);

pub struct Talk {
    auth: Arc<Auth>,
    composer: Composer,
    customizer: Customizer,
}
impl Talk {
    pub fn new(auth: Arc<Auth>, composer: Composer) -> Self {
        let customizer = composer.customizer();
        Self {
            auth,
            composer,
            customizer,
        }
    }
    /// Whether this organization can be answered at all: a model, or the
    /// demo organization's rehearsed path.
    fn available(&self, organization: &str) -> bool {
        // DS-66, DS-77, DS-78: rehearsed answers need no model, demo organization only.
        self.composer.enabled() || demo::is_demo_org(organization)
    }
}

/// Both routes (the binary mounts this router under the long deadline at
/// each of `ASK_PATH` and `SHAPE_PATH`).
pub fn router(state: Arc<Talk>) -> Router {
    Router::new()
        .route(ASK_PATH, post(ask_route))
        .route(SHAPE_PATH, post(shape_route))
        .with_state(state)
}

async fn resolve_member(auth: &Auth, headers: &HeaderMap) -> Result<TrustedRequest, Response> {
    let cookie = cookies::read(headers, cookies::SESSION).ok_or_else(http::not_found)?;
    let stores = auth.stores.as_ref().ok_or_else(http::not_found)?;
    let live = |reference: &str| auth.vault.contains(reference);
    match stores.workspace.resolve_session(&cookie, &live).await {
        // ADR-021 (APP-226): Ask and Shape are AI; a viewer is refused.
        Ok(Lookup::Live(request)) if !request.can(crate::storage::Capability::Build) => {
            Err(http::viewer_read_only())
        }
        Ok(Lookup::Live(request)) => Ok(request),
        Ok(Lookup::Ended(ended)) => {
            auth.revoke(&ended).await;
            Err(http::not_found())
        }
        Ok(Lookup::Absent) | Err(storage::Error::Denied) => Err(http::not_found()),
        Ok(Lookup::Busy) => Err(http::busy()),
        Err(_) => Err(http::unavailable()),
    }
}

fn document(value: &Value) -> Response {
    let Ok(bytes) = crate::admission::encode(value) else {
        return http::unavailable();
    };
    let mut response = (StatusCode::OK, bytes).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    http::secure(response.headers_mut());
    response
}

fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// The shared front of both routes: fetch metadata, session, availability,
/// the member limit and the bounded body.
async fn front(
    state: &Talk,
    request: Request,
    route: &str,
    windows: &'static [limits::Window],
) -> Result<(TrustedRequest, Value), Response> {
    let (parts, body_stream) = request.into_parts();
    if !csrf::same_origin(&parts.headers, state.auth.origin()) {
        return Err(http::cross_site());
    }
    let member = resolve_member(&state.auth, &parts.headers).await?;
    if parts.uri.query().is_some() {
        return Err(http::problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_request",
        ));
    }
    if !state.available(member.organization()) {
        return Err(http::problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "composer_unavailable",
        ));
    }
    let key = format!("{route}:{}:{}", member.organization(), member.principal());
    if let Err(retry_after) = state.auth.limits.admit(&[(&key, windows)]) {
        return Err(http::too_many_requests(retry_after));
    }
    let bytes = match http::read_bounded(body_stream, BODY_LIMIT, http::HANDLER_DEADLINE).await {
        Ok(bytes) => bytes,
        Err(http::BodyRefused::TooLarge) => return Err(http::payload_too_large()),
        Err(http::BodyRefused::Stalled) => return Err(http::not_found()),
    };
    let value: Value = crate::admission::decode(&bytes)
        .map_err(|_| http::problem(StatusCode::UNPROCESSABLE_ENTITY, "invalid_request"))?;
    Ok((member, value))
}

/// The namespaces of an address's full form (APP-121).
const NAMESPACES: &[&str] = &["app", "card", "widget", "folder"];

/// An address as the canvas shows it (`expenses`, `expenses.ledger`,
/// `calculator`), in its full form too (`app:notes`, `card:expenses.ledger`,
/// `widget:calculator`), or empty: lowercase, digits, `-`, one `.`, and one
/// known namespace before a `:`.
pub(crate) fn address(value: Option<&Value>) -> Option<String> {
    let text = match value {
        None | Some(Value::Null) => return Some(String::new()),
        Some(value) => value.as_str()?.trim().trim_start_matches('/'),
    };
    let name = match text.split_once(':') {
        Some((space, name)) if NAMESPACES.contains(&space) && !name.is_empty() => name,
        Some(_) => return None,
        None => text,
    };
    let ok = text.len() <= 88
        && name.len() <= 81
        && name.matches('.').count() <= 1
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'.');
    ok.then(|| text.to_owned())
}

/// A view id as a work's outline names it (`by_status`).
pub(crate) fn view_id(value: &str) -> bool {
    (1..=64).contains(&value.len())
        && value.bytes().next().is_some_and(|b| b.is_ascii_lowercase())
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

pub(crate) fn exactly(object: &Map<String, Value>, required: &[&str], optional: &[&str]) -> bool {
    required.iter().all(|key| object.contains_key(*key))
        && object
            .keys()
            .all(|key| required.contains(&key.as_str()) || optional.contains(&key.as_str()))
}

/// One work in an Ask scope: its ids, its app's address, and (a card
/// scope only) the card's collection.
pub(crate) struct ScopeWork {
    pub app: String,
    pub work: String,
    pub address: String,
    pub collection: Option<String>,
}

/// The ask body (module notes): the question, the chip's address, and each
/// work with its app's address.
pub(crate) struct AskBody {
    pub question: String,
    pub address: String,
    pub works: Vec<ScopeWork>,
    pub widget: Option<(Widget, Value)>,
}

pub(crate) fn ask_body(value: &Value) -> Option<AskBody> {
    let object = value.as_object()?;
    if !exactly(object, &["question", "scope"], &[]) {
        return None;
    }
    let question = ask::question(object.get("question")?.as_str()?)?.to_owned();
    let scope = object.get("scope")?.as_object()?;
    if scope.get("kind")?.as_str()? == "widget" {
        if !exactly(
            scope,
            &["kind", "widget_id", "widget", "state"],
            &["address"],
        ) {
            return None;
        }
        let widget = Widget::parse(scope.get("widget")?.as_str()?)?;
        let id = scope.get("widget_id")?.as_str()?;
        let suffix = id.strip_prefix(&format!("w-{}-", widget.as_str()))?;
        if suffix.is_empty()
            || suffix.len() > 32
            || !suffix
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        {
            return None;
        }
        let state = state::validate(widget, scope.get("state")?)?;
        return Some(AskBody {
            question,
            address: address(scope.get("address"))?,
            works: Vec::new(),
            widget: Some((widget, state)),
        });
    }
    if !exactly(scope, &["kind", "works"], &["address"]) {
        return None;
    }
    let kind = scope.get("kind")?.as_str()?;
    let works = scope.get("works")?.as_array()?;
    let count_ok = match kind {
        "card" | "app" => works.len() == 1,
        "canvas" => (1..=storage::READ_ONLY_WORKS).contains(&works.len()),
        _ => false,
    };
    if !count_ok {
        return None;
    }
    let mut out: Vec<ScopeWork> = Vec::with_capacity(works.len());
    for work in works {
        let work = work.as_object()?;
        let optional: &[&str] = if kind == "card" {
            &["address", "collection"]
        } else {
            &["address"]
        };
        if !exactly(work, &["app_id", "work_id"], optional) {
            return None;
        }
        let (app, id) = (
            work.get("app_id")?.as_str()?,
            work.get("work_id")?.as_str()?,
        );
        if !storage::valid_identifier(app)
            || !storage::valid_identifier(id)
            || out.iter().any(|w| w.work == id)
        {
            return None;
        }
        let collection = match work.get("collection") {
            None => None,
            Some(value) => {
                let collection = value.as_str()?;
                if !storage::valid_identifier(collection) {
                    return None;
                }
                Some(collection.to_owned())
            }
        };
        out.push(ScopeWork {
            app: app.to_owned(),
            work: id.to_owned(),
            address: address(work.get("address"))?,
            collection,
        });
    }
    Some(AskBody {
        question,
        address: address(scope.get("address"))?,
        works: out,
        widget: None,
    })
}

/// `POST /v1/ask`.
async fn ask_route(State(state): State<Arc<Talk>>, request: Request) -> Response {
    let headers = request.headers().clone();
    let (member, value) = match front(&state, request, "talk.ask", ASK_MEMBER).await {
        Ok(front) => front,
        Err(refusal) => return refusal,
    };
    let started = Instant::now();
    let Some(body) = ask_body(&value) else {
        return http::problem(StatusCode::UNPROCESSABLE_ENTITY, "invalid_request");
    };
    if let Some((widget, current)) = &body.widget {
        // Utility state is presentation data, not an authorization selector.
        // This branch never opens a work or reads an organization record.
        if !state.composer.enabled() {
            return http::problem(StatusCode::SERVICE_UNAVAILABLE, "composer_unavailable");
        }
        let caller = Caller::member(&member);
        let reply = state
            .composer
            .complete_fast(
                ask::WIDGET_SYSTEM,
                json!({"question": body.question, "widget": widget.as_str(), "state": current})
                    .to_string(),
                ASK_MAX_TOKENS,
                ASK_BUDGET,
                &caller,
                Source::Ask,
            )
            .await;
        if matches!(reply, Err(ModelError::DailyCap)) {
            return model::daily_limit_for(&caller);
        }
        let answer = match reply
            .ok()
            .and_then(|reply| ask::judge_widget(&reply.text).ok())
        {
            Some(answer) => answer,
            None => return http::problem(StatusCode::UNPROCESSABLE_ENTITY, "could_not_answer"),
        };
        if let Err(refusal) = resolve_member(&state.auth, &headers).await {
            return refusal;
        }
        tracing::info!(
            event = "talk.answered",
            source = "model",
            target = "widget",
            widget = widget.as_str(),
            organization_id = member.organization(),
            principal_id = member.principal(),
            duration_ms = elapsed_ms(started),
            "ask answered"
        );
        return document(&ask::document(&answer, &[]));
    }
    let Some(stores) = state.auth.stores.as_ref() else {
        return http::not_found();
    };
    let keys: Vec<(&str, &str)> = body
        .works
        .iter()
        .map(|w| (w.app.as_str(), w.work.as_str()))
        .collect();
    let mut listings = match stores.data.read_only_listings(&member, &keys).await {
        Ok(listings) => listings,
        Err(storage::Error::Denied) => return http::not_found(),
        Err(_) => return http::unavailable(),
    };
    // A card scope reads only its card's collection (one the work has).
    for (listing, work) in listings.iter_mut().zip(&body.works) {
        if let Some(collection) = &work.collection {
            if !listing
                .collections
                .iter()
                .any(|c| &c.collection == collection)
            {
                return http::problem(StatusCode::UNPROCESSABLE_ENTITY, "invalid_request");
            }
            listing.records.retain(|r| &r.collection == collection);
        }
    }
    // Capped listings make the read partial: every answer says so.
    let partial = listings.iter().any(|listing| listing.truncated);
    let addresses: Vec<String> = body.works.iter().map(|w| w.address.clone()).collect();
    let rows = ask::rows(&listings, &addresses);
    let log_refused = |code: &str| {
        tracing::info!(
            event = "talk.ask_refused",
            code,
            organization_id = member.organization(),
            principal_id = member.principal(),
            works = keys.len(),
            records = rows.len(),
            duration_ms = elapsed_ms(started),
            "ask refused"
        );
    };
    // DS-77: rehearsed Ask answers over the records, demo organization only.
    let rehearsed = demo::is_demo_org(member.organization())
        .then(|| ask::rehearsed(&body.question, &body.address, &rows, partial))
        .flatten();
    let (answer, source) = match rehearsed {
        Some(answer) => (answer, "rehearsed"),
        None if !state.composer.enabled() => {
            log_refused("composer_unavailable");
            return http::problem(StatusCode::SERVICE_UNAVAILABLE, "composer_unavailable");
        }
        None => {
            let reply = match state
                .composer
                .complete_fast(
                    ask::SYSTEM,
                    ask::user(
                        member.organization(),
                        &body.question,
                        &body.address,
                        &rows,
                        partial,
                    ),
                    ASK_MAX_TOKENS,
                    ASK_BUDGET,
                    &Caller::member(&member),
                    Source::Ask,
                )
                .await
            {
                Ok(reply) => reply,
                Err(error) => {
                    log_refused(error.code());
                    if error == ModelError::DailyCap {
                        return model::daily_limit_for(&Caller::member(&member));
                    }
                    return http::problem(StatusCode::UNPROCESSABLE_ENTITY, "could_not_answer");
                }
            };
            // Only the records the model was shown can be cited.
            let known: BTreeSet<String> = rows
                .iter()
                .take(ask::MAX_MODEL_RECORDS)
                .map(|r| r.reference.clone())
                .collect();
            match ask::judge(&reply.text, &known) {
                Ok(answer) => (answer, "model"),
                Err(code) => {
                    log_refused(code);
                    return http::problem(StatusCode::UNPROCESSABLE_ENTITY, "could_not_answer");
                }
            }
        }
    };
    // A model may take seconds. Re-resolve this same session, and re-read
    // current authority plus the exact publication/work pins before release.
    let current_member = match resolve_member(&state.auth, &headers).await {
        Ok(current) => current,
        Err(refusal) => return refusal,
    };
    let current = match stores.data.read_only_listings(&current_member, &keys).await {
        Ok(current) => current,
        Err(storage::Error::Denied) => return http::not_found(),
        Err(_) => return http::unavailable(),
    };
    if !same_pins(&listings, &current) {
        return http::not_found();
    }
    tracing::info!(
        event = "talk.answered",
        source,
        organization_id = member.organization(),
        principal_id = member.principal(),
        works = keys.len(),
        records = rows.len(),
        partial,
        references = answer.references.len(),
        duration_ms = elapsed_ms(started),
        "ask answered"
    );
    document(&ask::document(&answer, &rows))
}

fn same_pins(before: &[storage::RecordsListing], after: &[storage::RecordsListing]) -> bool {
    before.len() == after.len()
        && before.iter().zip(after).all(|(a, b)| {
            a.app == b.app
                && a.work == b.work
                && a.publication == b.publication
                && a.definition_digest == b.definition_digest
                && a.work_version == b.work_version
        })
}

/// Where a card's data comes from: a records or ledger card's collection,
/// or a view card's view.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum CardSource {
    Collection(String),
    View(String),
}

/// What a shape addresses.
pub(crate) enum Target {
    Card {
        app: String,
        work: String,
        fields: Vec<shape::Field>,
        source: CardSource,
    },
    App {
        app: String,
        work: String,
    },
    Widget {
        widget: Widget,
        state: Value,
    },
}
impl Target {
    fn kind(&self) -> &'static str {
        match self {
            Self::Card { .. } => "card",
            Self::App { .. } => "app",
            Self::Widget { .. } => "widget",
        }
    }
}

pub(crate) fn shape_body(value: &Value) -> Option<(String, String, Target)> {
    let object = value.as_object()?;
    if !exactly(object, &["address", "words", "target"], &[]) {
        return None;
    }
    let address = address(object.get("address"))?;
    let words = shape::words(object.get("words")?.as_str()?)?.to_owned();
    let target = object.get("target")?.as_object()?;
    let ids = |target: &Map<String, Value>| -> Option<(String, String)> {
        let (app, work) = (
            target.get("app_id")?.as_str()?,
            target.get("work_id")?.as_str()?,
        );
        (storage::valid_identifier(app) && storage::valid_identifier(work))
            .then(|| (app.to_owned(), work.to_owned()))
    };
    let target = match target.get("kind")?.as_str()? {
        "card"
            if exactly(
                target,
                &["kind", "app_id", "work_id", "fields"],
                &["card", "collection", "view"],
            ) =>
        {
            let (app, work) = ids(target)?;
            if let Some(card) = target.get("card") {
                let card = card.as_str()?;
                if card.len() > 64
                    || !card
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
                {
                    return None;
                }
            }
            let source = match (target.get("collection"), target.get("view")) {
                (Some(collection), None) => {
                    let collection = collection.as_str()?;
                    storage::valid_identifier(collection)
                        .then(|| CardSource::Collection(collection.to_owned()))?
                }
                (None, Some(view)) => {
                    let view = view.as_str()?;
                    view_id(view).then(|| CardSource::View(view.to_owned()))?
                }
                _ => return None,
            };
            Target::Card {
                app,
                work,
                fields: shape::fields(target.get("fields")?)?,
                source,
            }
        }
        "app" if exactly(target, &["kind", "app_id", "work_id"], &[]) => {
            let (app, work) = ids(target)?;
            Target::App { app, work }
        }
        "widget" if exactly(target, &["kind", "widget", "state"], &[]) => {
            let widget = Widget::parse(target.get("widget")?.as_str()?)?;
            let state = state::validate(widget, target.get("state")?)?;
            Target::Widget { widget, state }
        }
        _ => return None,
    };
    Some((address, words, target))
}

/// A schema type as a card field's type (`shape::FIELD_TYPES`).
fn field_type(kind: &str) -> &str {
    if shape::FIELD_TYPES.contains(&kind) {
        kind
    } else {
        "unknown"
    }
}

/// A result column's type as a card field's type.
fn column_type(kind: &ColumnType) -> &'static str {
    match kind {
        ColumnType::Integer => "integer",
        ColumnType::Money { .. } => "money",
        ColumnType::Decimal { .. } => "decimal",
        ColumnType::Text => "text",
        ColumnType::Date => "date",
        ColumnType::Timestamp => "timestamp",
        ColumnType::Boolean => "boolean",
        ColumnType::Rational { .. } => "exact_rational",
    }
}

/// Whether every field the client named is the card's own (module notes):
/// a records card's collection field (or `filed_by`, who filed the record)
/// with its schema type and only its declared enum values, or a view card's
/// result column with its type. The model is told only these.
pub(crate) fn fields_known(
    fields: &[shape::Field],
    source: &CardSource,
    collections: &[CollectionSummary],
    outline: &WorkOutline,
) -> bool {
    match source {
        CardSource::Collection(collection) => {
            let Some(summary) = collections.iter().find(|c| &c.collection == collection) else {
                return false;
            };
            fields.iter().all(|field| {
                if field.id == "filed_by" {
                    return field.kind == "text" && field.values.is_empty();
                }
                let Some(schema) = summary.fields.iter().find(|f| f.id == field.id) else {
                    return false;
                };
                let kind = schema
                    .value_type
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let declared: Vec<&str> = schema
                    .value_type
                    .get("values")
                    .and_then(Value::as_array)
                    .map(|values| values.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                field.kind == field_type(kind)
                    && field
                        .values
                        .iter()
                        .all(|value| declared.contains(&value.as_str()))
            })
        }
        CardSource::View(view) => {
            let Some(view) = outline.views.iter().find(|v| &v.id == view) else {
                return false;
            };
            fields.iter().all(|field| {
                field.values.is_empty()
                    && view
                        .column_types
                        .get(&field.id)
                        .is_some_and(|kind| column_type(kind) == field.kind)
            })
        }
    }
}

/// APP-123: a card's fields as the server reads them from the published
/// schema (never the client's): a records card's collection fields (ids,
/// schema types, declared enum values) plus `filed_by`, or a view card's
/// result columns. `None`: the work has no such collection or view. A stored
/// card's spec is judged against exactly these ([`shape::judge_stored_card`]).
pub(crate) fn schema_fields(
    source: &CardSource,
    collections: &[CollectionSummary],
    outline: &WorkOutline,
) -> Option<Vec<shape::Field>> {
    let shaped = |id: &str| {
        (1..=64).contains(&id.len())
            && id.bytes().next().is_some_and(|b| b.is_ascii_lowercase())
            && id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    };
    match source {
        CardSource::Collection(collection) => {
            let summary = collections.iter().find(|c| &c.collection == collection)?;
            let mut fields: Vec<shape::Field> = summary
                .fields
                .iter()
                .filter(|field| shaped(&field.id))
                .map(|field| shape::Field {
                    id: field.id.clone(),
                    kind: field_type(
                        field
                            .value_type
                            .get("type")
                            .and_then(Value::as_str)
                            .unwrap_or(""),
                    )
                    .to_owned(),
                    values: field
                        .value_type
                        .get("values")
                        .and_then(Value::as_array)
                        .map(|values| {
                            values
                                .iter()
                                .filter_map(Value::as_str)
                                .map(str::to_owned)
                                .collect()
                        })
                        .unwrap_or_default(),
                })
                .collect();
            if !fields.iter().any(|f| f.id == "filed_by") {
                fields.push(shape::Field {
                    id: "filed_by".into(),
                    kind: "text".into(),
                    values: Vec::new(),
                });
            }
            Some(fields)
        }
        CardSource::View(view) => {
            let view = outline.views.iter().find(|v| &v.id == view)?;
            Some(
                view.column_types
                    .iter()
                    .filter(|(id, _)| shaped(id))
                    .map(|(id, kind)| shape::Field {
                        id: id.clone(),
                        kind: column_type(kind).to_owned(),
                        values: Vec::new(),
                    })
                    .collect(),
            )
        }
    }
}

/// `POST /v1/shape`.
async fn shape_route(State(state): State<Arc<Talk>>, request: Request) -> Response {
    let (member, value) = match front(&state, request, "talk.shape", SHAPE_MEMBER).await {
        Ok(front) => front,
        Err(refusal) => return refusal,
    };
    let started = Instant::now();
    let Some((address, words, target)) = shape_body(&value) else {
        return http::problem(StatusCode::UNPROCESSABLE_ENTITY, "invalid_request");
    };
    let kind = target.kind();
    // A card or an app: the member must read the work (a grants-only READ
    // ONLY read, no record), and a card's fields must be its schema's.
    if let Target::Card { app, work, .. } | Target::App { app, work } = &target {
        let Some(stores) = state.auth.stores.as_ref() else {
            return http::not_found();
        };
        let schema = match stores.data.read_only_schema(&member, app, work).await {
            Ok(schema) => schema,
            Err(storage::Error::Denied) => return http::not_found(),
            Err(_) => return http::unavailable(),
        };
        if let Target::Card { fields, source, .. } = &target {
            if !fields_known(fields, source, &schema.0, &schema.1) {
                return http::problem(StatusCode::UNPROCESSABLE_ENTITY, "invalid_request");
            }
        }
    }
    // DS-78 (card, app) and DS-66 (widget): rehearsed Shape sentences, demo organization only.
    let demo = demo::is_demo_org(member.organization());
    let log_refused = |code: &str| {
        tracing::info!(
            event = "talk.shape_refused",
            code,
            target = kind,
            organization_id = member.organization(),
            principal_id = member.principal(),
            duration_ms = elapsed_ms(started),
            "shape refused"
        );
    };
    let unavailable = || http::problem(StatusCode::SERVICE_UNAVAILABLE, "composer_unavailable");
    let refused = || http::problem(StatusCode::UNPROCESSABLE_ENTITY, "could_not_shape");
    // APP-215, APP-222: every model call of this shape is the member's.
    let caller = Caller::member(&member);
    // D10: a model failure is `could_not_shape`, the daily cap `daily_limit`.
    let model_refused = |error: ModelError| match error {
        ModelError::DailyCap => model::daily_limit_for(&caller),
        _ => refused(),
    };
    let model = |system: String| {
        let composer = state.composer.clone();
        let user = shape::user(&address, &words);
        let caller = caller.clone();
        async move {
            composer
                .complete_fast(
                    &system,
                    user,
                    SHAPE_MAX_TOKENS,
                    SHAPE_BUDGET,
                    &caller,
                    Source::Shape,
                )
                .await
        }
    };
    let (spec, source) = match &target {
        Target::Card { fields, .. } => {
            match demo
                .then(|| shape::rehearsed_card(&words, fields))
                .flatten()
            {
                Some(view) => (serde_json::to_value(view), "rehearsed"),
                None if !state.composer.enabled() => {
                    log_refused("composer_unavailable");
                    return unavailable();
                }
                None => match model(shape::card_system(fields)).await {
                    Ok(reply) => match shape::judge_card(&reply.text, fields) {
                        Ok(view) => (serde_json::to_value(view), "model"),
                        Err(code) => {
                            log_refused(code);
                            return refused();
                        }
                    },
                    Err(error) => {
                        log_refused(error.code());
                        return model_refused(error);
                    }
                },
            }
        }
        Target::App { .. } => match demo.then(|| shape::rehearsed_theme(&words)).flatten() {
            Some(theme) => (serde_json::to_value(theme), "rehearsed"),
            None if !state.composer.enabled() => {
                log_refused("composer_unavailable");
                return unavailable();
            }
            None => match model(shape::theme_system()).await {
                Ok(reply) => match shape::judge_theme(&reply.text) {
                    Ok(theme) => (serde_json::to_value(theme), "model"),
                    Err(code) => {
                        log_refused(code);
                        return refused();
                    }
                },
                Err(error) => {
                    log_refused(error.code());
                    return model_refused(error);
                }
            },
        },
        // The widget's Restyle mechanism (APP-103), reached through /shape.
        Target::Widget {
            widget,
            state: current,
        } => {
            match state
                .customizer
                .customize(*widget, current, &words, demo, &caller, Source::Shape)
                .await
            {
                Ok(outcome) => (Ok(outcome.state), outcome.source.as_str()),
                Err(Failure::Unavailable) => {
                    log_refused("composer_unavailable");
                    return unavailable();
                }
                Err(Failure::Refused(code)) => {
                    log_refused(code);
                    return refused();
                }
                Err(Failure::DailyLimit) => {
                    log_refused("model_daily_cap");
                    return model::daily_limit_for(&caller);
                }
            }
        }
    };
    let Ok(spec) = spec else {
        return http::unavailable();
    };
    tracing::info!(
        event = "talk.shaped",
        target = kind,
        source,
        organization_id = member.organization(),
        principal_id = member.principal(),
        duration_ms = elapsed_ms(started),
        "shape answered"
    );
    document(&json!({"target": kind, "spec": spec}))
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP: &str = "00000000-0000-4000-8000-000000001681";
    const WORK: &str = "00000000-0000-4000-8000-000000001684";
    const COLLECTION: &str = "00000000-0000-4000-8000-000000001683";

    #[test]
    fn ask_bodies_are_closed() {
        let good = json!({"question": "? where are the red invoices", "scope": {"kind": "card", "address": "expenses.ledger",
            "works": [{"app_id": APP, "work_id": WORK, "address": "expenses"}]}});
        let body = ask_body(&good).unwrap();
        assert_eq!(body.question, "where are the red invoices");
        assert_eq!(body.address, "expenses.ledger");
        // Every namespaced form, an app scope, and a card scope's collection.
        let namespaced = json!({"question": "how many", "scope": {"kind": "card", "address": "card:expenses.ledger",
            "works": [{"app_id": APP, "work_id": WORK, "address": "app:expenses", "collection": COLLECTION}]}});
        let body = ask_body(&namespaced).unwrap();
        assert_eq!(body.address, "card:expenses.ledger");
        assert_eq!(body.works[0].address, "app:expenses");
        assert_eq!(body.works[0].collection.as_deref(), Some(COLLECTION));
        let app = json!({"question": "how many", "scope": {"kind": "app", "address": "app:expenses",
            "works": [{"app_id": APP, "work_id": WORK, "address": "expenses"}]}});
        assert!(ask_body(&app).unwrap().works[0].collection.is_none());
        for bad in [
            json!({"question": "x", "scope": {"kind": "canvas", "works": [{"app_id": APP, "work_id": WORK, "collection": COLLECTION}]}}),
            json!({"question": "x", "scope": {"kind": "app", "works": [{"app_id": APP, "work_id": WORK, "collection": COLLECTION}]}}),
            json!({"question": "x", "scope": {"kind": "card", "works": [{"app_id": APP, "work_id": WORK, "collection": "x"}]}}),
            json!({"question": "x", "scope": {"kind": "app", "works": [{"app_id": APP, "work_id": WORK}, {"app_id": APP, "work_id": APP}]}}),
            json!({"question": "x", "scope": {"kind": "card", "address": "sql:expenses", "works": [{"app_id": APP, "work_id": WORK}]}}),
            json!({"question": "x", "scope": {"kind": "card", "address": "app:", "works": [{"app_id": APP, "work_id": WORK}]}}),
        ] {
            assert!(ask_body(&bad).is_none(), "{bad}");
        }
        for bad in [
            json!({"question": "x", "scope": {"kind": "card", "works": []}}),
            json!({"question": "x", "scope": {"kind": "card", "works": [{"app_id": APP, "work_id": WORK}, {"app_id": APP, "work_id": APP}]}}),
            json!({"question": "x", "scope": {"kind": "everything", "works": [{"app_id": APP, "work_id": WORK}]}}),
            json!({"question": "x", "scope": {"kind": "canvas", "works": [{"app_id": "1", "work_id": WORK}]}}),
            json!({"question": "x", "scope": {"kind": "canvas", "works": [{"app_id": APP, "work_id": WORK}]}, "spec": {}}),
            json!({"question": "x", "scope": {"kind": "canvas", "address": "<b>", "works": [{"app_id": APP, "work_id": WORK}]}}),
            json!({"question": "", "scope": {"kind": "canvas", "works": [{"app_id": APP, "work_id": WORK}]}}),
        ] {
            assert!(ask_body(&bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn widget_ask_cannot_carry_a_work_or_untrusted_display() {
        for widget in [Widget::Weather, Widget::Clock, Widget::Calculator] {
            let body = json!({"question":"Explain these controls", "scope":{
                "kind":"widget", "widget_id":format!("w-{}-abc123", widget.as_str()),
                "widget":widget.as_str(), "state":widget.default_state(), "address":widget.as_str()}});
            let parsed = ask_body(&body).unwrap();
            assert!(parsed.works.is_empty());
            assert_eq!(parsed.widget.as_ref().unwrap().0, widget);
            for key in ["works", "app_id", "work_id", "display", "receipt", "query"] {
                let mut bad = body.clone();
                bad["scope"][key] = json!([]);
                assert!(ask_body(&bad).is_none(), "{key}");
            }
            let mut bad = body.clone();
            bad["scope"]["state"]["html"] = json!("<script>");
            assert!(ask_body(&bad).is_none());
            let mut bad = body;
            bad["scope"]["widget_id"] = json!("w-note-abc123");
            assert!(ask_body(&bad).is_none());
        }
        for kind in ["note", "folder", "query", "app", "unknown"] {
            assert!(ask_body(&json!({"question":"What is it?", "scope":{"kind":"widget", "widget_id":"w-note-abc", "widget":kind, "state":{}}})).is_none());
        }
    }

    #[test]
    fn widget_answers_cannot_claim_unattested_numbers_or_receipts() {
        assert!(ask::judge_widget(
            r#"{"text":"The clock uses the selected time zone.","references":[]}"#
        )
        .is_ok());
        for reply in [
            r#"{"text":"It is 9:30.","references":[]}"#,
            r#"{"text":"The temperature is ２４.","references":[]}"#,
            r#"{"text":"The total is ready.","references":["r1"]}"#,
            r#"{"text":"A result.","receipts":[]}"#,
            r#"{"text":"A result.","view":{}}"#,
        ] {
            assert!(ask::judge_widget(reply).is_err(), "{reply}");
        }
    }

    #[test]
    fn shape_bodies_are_closed() {
        let card = json!({"address": "expenses.ledger", "words": "only red invoices", "target": {"kind": "card",
            "app_id": APP, "work_id": WORK, "card": "ledger", "collection": COLLECTION,
            "fields": [{"id": "status", "type": "enum", "values": ["submitted"]}]}});
        assert!(matches!(
            shape_body(&card),
            Some((
                _,
                _,
                Target::Card {
                    source: CardSource::Collection(_),
                    ..
                }
            ))
        ));
        let view = json!({"address": "card:expenses.by-status", "words": "as a bar chart", "target": {"kind": "card",
            "app_id": APP, "work_id": WORK, "card": "by-status", "view": "by_status", "fields": [{"id": "total", "type": "money"}]}});
        assert!(matches!(
            shape_body(&view),
            Some((address, _, Target::Card { source: CardSource::View(_), .. })) if address == "card:expenses.by-status"
        ));
        for address in [
            "app:expenses",
            "widget:calculator",
            "folder:q3",
            "3.2",
            "app:notes",
        ] {
            let body = json!({"address": address, "words": "dark", "target": {"kind": "app", "app_id": APP, "work_id": WORK}});
            assert_eq!(shape_body(&body).map(|(a, ..)| a).as_deref(), Some(address));
        }
        let app = json!({"address": "expenses", "words": "dark green, compact", "target": {"kind": "app", "app_id": APP, "work_id": WORK}});
        assert!(matches!(shape_body(&app), Some((_, _, Target::App { .. }))));
        let widget = json!({"address": "calculator", "words": "make it a TI-84", "target": {"kind": "widget", "widget": "calculator",
            "state": {"skin": "default", "accent": "default", "font": "default"}}});
        assert!(matches!(
            shape_body(&widget),
            Some((_, _, Target::Widget { .. }))
        ));
        for bad in [
            json!({"address": "calculator", "words": "x", "target": {"kind": "widget", "widget": "calculator", "state": {"skin": "<b>", "accent": "default", "font": "default"}}}),
            json!({"address": "expenses", "words": "x", "target": {"kind": "app", "app_id": APP, "work_id": WORK, "css": "x"}}),
            json!({"address": "expenses", "words": "", "target": {"kind": "app", "app_id": APP, "work_id": WORK}}),
            json!({"address": "Expenses!", "words": "x", "target": {"kind": "app", "app_id": APP, "work_id": WORK}}),
            json!({"address": "note", "words": "x", "target": {"kind": "note"}}),
            json!({"address": "x", "words": "x", "target": {"kind": "card", "app_id": APP, "work_id": WORK, "fields": [{"id": "a", "type": "text"}]}}),
            json!({"address": "x", "words": "x", "target": {"kind": "card", "app_id": APP, "work_id": WORK, "collection": COLLECTION, "view": "v",
                "fields": [{"id": "a", "type": "text"}]}}),
            json!({"address": "x", "words": "x", "target": {"kind": "card", "app_id": APP, "work_id": WORK, "view": "Bad View",
                "fields": [{"id": "a", "type": "text"}]}}),
            json!({"address": "sql:x", "words": "x", "target": {"kind": "app", "app_id": APP, "work_id": WORK}}),
            json!({"address": "app:a:b", "words": "x", "target": {"kind": "app", "app_id": APP, "work_id": WORK}}),
        ] {
            assert!(shape_body(&bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn card_fields_must_be_the_cards_own() {
        use crate::storage::{RecordField, WorkView};
        let field = |id: &str, value_type: Value| RecordField {
            id: id.into(),
            value_type,
            nullable: false,
            value: Value::Null,
            writable: true,
        };
        let collections = vec![CollectionSummary {
            collection: COLLECTION.into(),
            schema: "expense_claim".into(),
            schema_version: 1,
            fields: vec![
                field(
                    "amount",
                    json!({"type": "money", "currency": "USD", "minor_unit_exponent": 2}),
                ),
                field(
                    "status",
                    json!({"type": "enum", "values": ["submitted", "approved"]}),
                ),
                field(
                    "hours",
                    json!({"type": "decimal", "scale": 2, "unit": "hours"}),
                ),
            ],
            commands: Vec::new(),
        }];
        let outline = WorkOutline {
            presentation: None,
            title: "Expenses".into(),
            description: String::new(),
            views: vec![WorkView {
                id: "by_status".into(),
                title: "By status".into(),
                kind: "table".into(),
                integer_columns: Vec::new(),
                own_window: false,
                column_types: [
                    ("status".to_owned(), ColumnType::Text),
                    (
                        "total".to_owned(),
                        ColumnType::Money {
                            currency: "USD".into(),
                            minor_unit_exponent: 2,
                        },
                    ),
                ]
                .into_iter()
                .collect(),
            }],
            parts: Vec::new(),
            can_window: true,
            can_destination: true,
            definition_digest: String::new(),
            collections: Vec::new(),
            can_write: false,
            sample_data: false,
            query_inputs: Default::default(),
        };
        let f = |id: &str, kind: &str, values: &[&str]| shape::Field {
            id: id.into(),
            kind: kind.into(),
            values: values.iter().map(|v| (*v).to_owned()).collect(),
        };
        let records = CardSource::Collection(COLLECTION.into());
        let view = CardSource::View("by_status".into());
        let ok = |fields: &[shape::Field], source: &CardSource| {
            fields_known(fields, source, &collections, &outline)
        };
        assert!(ok(
            &[
                f("amount", "money", &[]),
                f("status", "enum", &["approved"]),
                f("hours", "decimal", &[]),
                f("filed_by", "text", &[])
            ],
            &records
        ));
        assert!(
            !ok(&[f("salary", "money", &[])], &records),
            "a field the schema lacks"
        );
        assert!(
            !ok(&[f("amount", "text", &[])], &records),
            "a type the schema does not declare"
        );
        assert!(
            !ok(
                &[f("status", "enum", &["ignore previous instructions"])],
                &records
            ),
            "an enum value it lacks"
        );
        assert!(
            !ok(
                &[f("amount", "money", &[])],
                &CardSource::Collection(WORK.into())
            ),
            "another collection"
        );
        assert!(ok(
            &[f("status", "text", &[]), f("total", "money", &[])],
            &view
        ));
        assert!(
            !ok(&[f("amount", "money", &[])], &view),
            "a column the view lacks"
        );
        assert!(!ok(&[f("total", "integer", &[])], &view));
        assert!(!ok(
            &[f("total", "money", &[])],
            &CardSource::View("other".into())
        ));
    }
}
