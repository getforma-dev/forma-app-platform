//! APP-093 composer tests without Docker and without the real endpoint: a
//! scripted [`Model`] drives planning (a valid definition is admitted and
//! labeled; markup, script, SQL and grant attempts are refused by admission
//! with their codes; retries carry the code and never a value; the composer's
//! own codes; the router's decisions; the adapted patch), the HTTPS client
//! is exercised against a loopback stub (retry on 5xx, no retry on 4xx, the
//! key sent as a header and nowhere else), and the route's refusal order
//! (cross-site, anonymous, oversized, wrong method) runs under the binary's
//! composition without a store. The authorized paths (draft, publish, save,
//! the labels on real rows) run in
//! `storage::composer_qualification::native_composer_campaign` (Docker).
use super::*;
use crate::{
    admission,
    auth::{Auth, DeniedView, InviteView, Pages, PendingView, SigninView, WorkspaceView},
    http,
    storage::{LibraryApp, LibraryView, PublishedInput, ReadableSource},
};
use axum::{
    body::{to_bytes, Body},
    extract::Request,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Router,
};
use model::{Anthropic, Model, ModelError, ModelReply, ModelRequest};
use plan::Decision;
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
};
use tower::ServiceExt;

const ORG: &str = "00000000-0000-4000-8000-000000000001";
const APP: &str = "00000000-0000-4000-8000-000000000065";
const NORTHSTAR: &str =
    include_str!("../../../contracts/fixtures/impl-2026-10-28.1/northstar.json");
const SPEND: &str = include_str!("../../../contracts/fixtures/impl-2026-10-28.1/spend-review.json");

/// A model that answers from a script and records every request it saw.
struct Script {
    replies: Mutex<VecDeque<Result<String, ModelError>>>,
    requests: Mutex<Vec<ModelRequest>>,
}
impl Script {
    fn new(replies: Vec<Result<String, ModelError>>) -> Arc<Self> {
        Arc::new(Self {
            replies: Mutex::new(replies.into()),
            requests: Mutex::new(Vec::new()),
        })
    }
    fn requests(&self) -> Vec<ModelRequest> {
        self.requests.lock().unwrap().clone()
    }
}
impl Model for Script {
    fn complete<'a>(&'a self, request: &'a ModelRequest) -> model::Completion<'a> {
        self.requests.lock().unwrap().push(request.clone());
        let next = self
            .replies
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(Err(ModelError::Unavailable));
        Box::pin(async move {
            next.map(|text| ModelReply {
                text,
                model: request.model.clone(),
                input_tokens: Some(10),
                output_tokens: Some(20),
            })
        })
    }
}

/// A route deadline that bounds nothing in these tests.
fn far() -> tokio::time::Instant {
    tokio::time::Instant::now() + COMPOSE_DEADLINE
}
/// A body whose bytes never arrive.
struct Stalled;
impl futures_core::Stream for Stalled {
    type Item = Result<axum::body::Bytes, std::io::Error>;
    fn poll_next(
        self: std::pin::Pin<&mut Self>,
        _: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        std::task::Poll::Pending
    }
}

fn composer(script: &Arc<Script>) -> Composer {
    Composer::new(
        Some(script.clone() as Arc<dyn Model>),
        "router-model",
        "generation-model",
    )
}
fn bundle(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}
/// The fixture's source revisions as the member's readable sources.
fn sources(text: &str) -> Vec<ReadableSource> {
    bundle(text)["sources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|source| {
            let contract = source["input_contract"].clone();
            let canonical = admission::encode(&contract).unwrap();
            ReadableSource {
                source: source["source_id"].as_str().unwrap().to_owned(),
                revision: source["revision_id"].as_str().unwrap().to_owned(),
                contract_digest: admission::digest::digest(
                    admission::digest::INPUT_CONTRACT,
                    &canonical,
                ),
                contract,
            }
        })
        .collect()
}
/// The fixture's content with only runnable views (what a good model returns).
fn runnable_content(text: &str) -> Value {
    prompt::runnable_example(bundle(text)["definition"]["content"].clone())
}
fn library_app(text: &str, id: &str) -> LibraryApp {
    let content = runnable_content(text);
    LibraryApp {
        app: id.into(),
        publication: "00000000-0000-4000-8000-000000000068".into(),
        definition_digest: "sha256:0".into(),
        title: content["title"].as_str().unwrap().to_owned(),
        description: content["description"].as_str().unwrap().to_owned(),
        inputs: content["inputs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|input| PublishedInput {
                id: input["id"].as_str().unwrap().to_owned(),
                kind: input["kind"].as_str().unwrap().to_owned(),
                contract_digest: "sha256:0".into(),
                fields: input["fields"].clone(),
            })
            .collect(),
        record_schemas: Vec::new(),
        views: content["views"]
            .as_array()
            .unwrap()
            .iter()
            .map(|view| LibraryView {
                id: view["id"].as_str().unwrap().to_owned(),
                kind: view["kind"].as_str().unwrap().to_owned(),
                title: view["title"].as_str().unwrap().to_owned(),
            })
            .collect(),
        content,
    }
}
fn with(mut content: Value, pointer: &str, value: Value) -> Value {
    let (parent, key) = pointer.rsplit_once('/').unwrap();
    content
        .pointer_mut(parent)
        .unwrap()
        .as_object_mut()
        .unwrap()
        .insert(key.into(), value);
    content
}
fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

#[test]
fn a_valid_generated_definition_is_admitted_and_labeled_generated() {
    let content = runnable_content(NORTHSTAR);
    let script = Script::new(vec![Ok(format!(
        "Here is the app:\n```json\n{}\n```",
        serde_json::to_string_pretty(&content).unwrap()
    ))]);
    let generated = runtime()
        .block_on(composer(&script).generate(
            "show bytes per destination over time",
            &sources(NORTHSTAR),
            ORG,
            APP,
            far(),
            &crate::composer::model::test_caller(),
            crate::composer::model::Source::Canvas,
        ))
        .unwrap();
    assert_eq!(generated.planned.origin, Origin::Generated);
    assert_eq!(generated.planned.origin.as_str(), "generated");
    assert_eq!(generated.planned.title, "Northstar investigation");
    assert!(generated.refused.is_empty());
    assert_eq!(generated.planned.admitted.schema_version, 1);
    assert_eq!(
        generated.planned.admitted.view_count,
        content["views"].as_array().unwrap().len()
    );
    // The admitted bytes are the content with its source inputs pinned to
    // the member's exact contracts (here identical), so a saved work binds.
    let admitted = admission::decode(&generated.planned.admitted.canonical).unwrap();
    assert_eq!(admitted["inputs"], content["inputs"]);
    assert!(admitted["description"]
        .as_str()
        .unwrap()
        .starts_with(plan::GENERATED_PREFIX));
    let requests = script.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].model, "generation-model");
    let user: Value = serde_json::from_str(&requests[0].user).unwrap();
    assert_eq!(user["intent"], "show bytes per destination over time");
    assert!(user["refusal"].is_null());
    assert_eq!(user["sources"].as_array().unwrap().len(), 2);
    assert!(requests[0].system.contains("RUNNABLE OPERATORS"));
}

#[test]
fn generated_provenance_is_persisted_and_a_model_cannot_claim_an_adapted_origin() {
    let mut content = prompt::simple_records_example();
    content["description"] = json!(format!(
        "{}Made up filter\nReading list",
        transform::ADAPTED_PREFIX
    ));
    let planned = plan::plan_generated(&content.to_string(), &[], ORG, APP).unwrap();
    let admitted = admission::decode(&planned.admitted.canonical).unwrap();
    let description = admitted["description"].as_str().unwrap();
    assert!(description.starts_with(plan::GENERATED_PREFIX));
    assert!(crate::query::canvas::adapted_origins(description).is_none());
    let (_, chips) =
        crate::query::canvas::definition_provenance(description, &planned.admitted.digest);
    assert_eq!(chips[0].text, "Generated");
    // Feeding admitted content back through generation does not grow labels.
    let again = plan::plan_generated(&admitted.to_string(), &[], ORG, APP).unwrap();
    assert_eq!(again.admitted.digest, planned.admitted.digest);
}

#[test]
fn a_simple_list_retry_names_the_required_empty_transition_array() {
    let correct = prompt::simple_records_example();
    let mut missing = correct.clone();
    missing["commands"][0]
        .as_object_mut()
        .unwrap()
        .remove("transitions");
    let script = Script::new(vec![Ok(missing.to_string()), Ok(correct.to_string())]);
    let generated = runtime()
        .block_on(composer(&script).generate(
            "Create a book club reading list",
            &[],
            ORG,
            APP,
            far(),
            &crate::composer::model::test_caller(),
            crate::composer::model::Source::Canvas,
        ))
        .unwrap();
    assert_eq!(generated.refused, ["encoding"]);
    let requests = script.requests();
    let retry: Value = serde_json::from_str(&requests[1].user).unwrap();
    assert_eq!(retry["refusal"]["code"], "encoding");
    assert!(retry["refusal"]["fix"]
        .as_str()
        .unwrap()
        .contains("transitions (use [] when none)"));
    let admitted = admission::decode(&generated.planned.admitted.canonical).unwrap();
    assert!(admitted["commands"][0]["transitions"]
        .as_array()
        .unwrap()
        .is_empty());
}

#[test]
fn hostile_outputs_are_refused_by_admission_and_retries_carry_codes_only() {
    let content = runnable_content(NORTHSTAR);
    let script = Script::new(vec![
        // Script under a key naming code.
        Ok(with(
            content.clone(),
            "/views/0/script",
            json!("<script>alert(1)</script>"),
        )
        .to_string()),
        // A grant claim.
        Ok(with(content.clone(), "/permissions", json!(["admin_policy"])).to_string()),
        // SQL under a key naming it.
        Ok(with(
            content.clone(),
            "/views/1/sql",
            json!("DROP TABLE genui.apps; --"),
        )
        .to_string()),
    ]);
    let failure = runtime()
        .block_on(composer(&script).generate(
            "x".repeat(3).as_str(),
            &sources(NORTHSTAR),
            ORG,
            APP,
            far(),
            &crate::composer::model::test_caller(),
            crate::composer::model::Source::Canvas,
        ))
        .unwrap_err();
    assert_eq!(
        failure,
        GenerationFailure::Refused(vec![
            "executable_content",
            "client_grant",
            "executable_content",
        ])
    );
    let requests = script.requests();
    assert_eq!(requests.len(), MAX_GENERATION_ATTEMPTS);
    let feedback: Vec<Value> = requests
        .iter()
        .map(|request| serde_json::from_str::<Value>(&request.user).unwrap()["refusal"].clone())
        .collect();
    assert!(feedback[0].is_null());
    assert_eq!(feedback[1]["code"], "executable_content");
    assert_eq!(feedback[2]["code"], "client_grant");
    for request in &requests {
        for value in ["alert(1)", "<script>", "admin_policy", "DROP TABLE"] {
            assert!(!request.user.contains(value), "{value} echoed");
            assert!(!request.system.contains(value), "{value} echoed");
        }
    }
}

#[test]
fn markup_in_a_declared_text_member_of_the_wrong_type_is_refused() {
    // A title must be text; an object there is searched and the markup named.
    let content = with(
        runnable_content(SPEND),
        "/views/0/title",
        json!({"html": "<b>x</b>"}),
    );
    let refusal =
        plan::plan_generated(&content.to_string(), &sources(SPEND), ORG, APP).unwrap_err();
    assert_eq!(refusal.code, "executable_content");
    // An unregistered operator and an unregistered renderer.
    let content = with(
        runnable_content(SPEND),
        "/views/0/query/operations/0/type",
        json!("pivot"),
    );
    let refusal =
        plan::plan_generated(&content.to_string(), &sources(SPEND), ORG, APP).unwrap_err();
    assert_eq!(refusal.code, "unregistered_operator");
    let content = with(runnable_content(SPEND), "/views/0/kind", json!("gauge"));
    let refusal =
        plan::plan_generated(&content.to_string(), &sources(SPEND), ORG, APP).unwrap_err();
    assert_eq!(refusal.code, "unregistered_renderer");
}

#[test]
fn the_composers_own_codes_cover_prose_invented_inputs_and_unrunnable_views() {
    let sources = sources(NORTHSTAR);
    let refusal =
        plan::plan_generated("I am unable to help with that.", &sources, ORG, APP).unwrap_err();
    assert_eq!(refusal.code, "not_json");
    let refusal = plan::plan_generated("{\"title\": 1.5}", &sources, ORG, APP).unwrap_err();
    assert_eq!(refusal.code, "not_json", "floats are not forma-json-v1");
    // An invented source input the member cannot read.
    let mut content = runnable_content(NORTHSTAR);
    content["inputs"][0]["id"] = json!("payroll");
    let refusal = plan::plan_generated(&content.to_string(), &sources, ORG, APP).unwrap_err();
    assert_eq!(refusal.code, "unknown_source_input");
    // A source input whose fields the model changed is pinned back to the
    // member's exact contract before admission, so the work can bind it.
    let mut content = runnable_content(NORTHSTAR);
    content["inputs"][0]["fields"] = json!([{"id": "bytes", "value_type": {"type": "integer", "unit": "byte"}, "nullable": false}]);
    content["inputs"][0]["contract_id"] = json!("events_v9");
    let planned = plan::plan_generated(&content.to_string(), &sources, ORG, APP).unwrap();
    let admitted = admission::decode(&planned.admitted.canonical).unwrap();
    assert_eq!(admitted["inputs"][0], sources[0].contract);
    // The full fixture carries a two-input lookup and a ratio: not runnable.
    let content = bundle(NORTHSTAR)["definition"]["content"].clone();
    let refusal = plan::plan_generated(&content.to_string(), &sources, ORG, APP).unwrap_err();
    assert_eq!(refusal.code, "not_runnable");
}

/// Source and record views use the same qualified query path. Admission still
/// checks input/schema agreement and field references before publication.
#[test]
fn a_view_over_a_records_input_is_runnable_with_valid_typed_references() {
    let sources = sources(SPEND);
    let fixture = bundle(SPEND)["definition"]["content"].clone();
    let status = fixture["views"]
        .as_array()
        .unwrap()
        .iter()
        .find(|view| view["id"] == "status")
        .unwrap();
    assert_eq!(status["query"]["inputs"], json!(["decisions"]));
    assert!(prompt::runnable_view(&fixture, status));
    let content = runnable_content(SPEND);
    let kept: Vec<&str> = content["views"]
        .as_array()
        .unwrap()
        .iter()
        .map(|view| view["id"].as_str().unwrap())
        .collect();
    assert_eq!(kept, ["expenses", "queue", "decision", "status"]);
    assert!(prompt::generation_system().contains("\"inputs\":[\"decisions\"]"));
    assert!(plan::plan_generated(&content.to_string(), &sources, ORG, APP).is_ok());

    let mut records = content.clone();
    records["views"][0]["query"] = json!({"operator_version": 1, "inputs": ["decisions"], "null_policy": "unknown",
        "operations": [{"type": "project", "fields": [{"input_id": "decisions", "field_id": "status"}, {"input_id": "decisions", "field_id": "note"}]}]});
    assert!(prompt::runnable_view(&records, &records["views"][0]));
    assert!(plan::plan_generated(&records.to_string(), &sources, ORG, APP).is_ok());
    let mut unknown_field = records.clone();
    unknown_field["views"][0]["query"]["operations"][0]["fields"][0]["field_id"] = json!("missing");
    assert!(plan::plan_generated(&unknown_field.to_string(), &sources, ORG, APP).is_err());
    let mut changed_schema = records.clone();
    changed_schema["record_schemas"][0]["fields"][0]["value_type"] = json!({"type":"text"});
    assert!(plan::plan_generated(&changed_schema.to_string(), &sources, ORG, APP).is_err());
    let mut multiple_inputs = records;
    multiple_inputs["views"][0]["query"]["inputs"] = json!(["decisions", "expenses"]);
    assert!(!prompt::runnable_view(
        &multiple_inputs,
        &multiple_inputs["views"][0]
    ));
    assert!(plan::plan_generated(&multiple_inputs.to_string(), &sources, ORG, APP).is_err());
}

/// APP-132: what a good model returns for a sentence on a clean workspace
/// (no library, no sources): a records-only app, entered through its form.
fn book_club() -> Value {
    let fields = json!([
        {"id": "title", "value_type": {"type": "text"}, "nullable": false},
        {"id": "author", "value_type": {"type": "text"}, "nullable": false},
        {"id": "suggested_by", "value_type": {"type": "text"}, "nullable": true},
        {"id": "status", "value_type": {"type": "enum", "values": ["to_read", "reading", "read"]}, "nullable": false}
    ]);
    json!({
        "title": "Book club reading list",
        "description": "The team's reading list: each book, who suggested it and whether we have read it.",
        "inputs": [{"id": "books", "contract_id": "book_v1", "contract_version": 1, "kind": "records", "fields": fields}],
        "views": [
            {"id": "add", "kind": "form", "renderer_version": 1, "title": "Suggest a book", "command_id": "add"},
            {"id": "how", "kind": "note", "renderer_version": 1, "title": "How it works", "text": "Add a book; mark it reading, then read."}
        ],
        "record_schemas": [{"id": "book", "version": 1, "fields": fields}],
        "commands": [
            {"id": "add", "record_schema_id": "book", "operation": "create",
             "writable_fields": ["title", "author", "suggested_by", "status"], "transitions": [],
             "initial": [{"field_id": "status", "value": "to_read"}]},
            {"id": "mark", "record_schema_id": "book", "operation": "update",
             "writable_fields": ["status"],
             "transitions": [{"field_id": "status", "from": "to_read", "to": "reading"},
                             {"field_id": "status", "from": "reading", "to": "read"}]}
        ],
        "links": [],
        "default_layout": [
            {"view_id": "add", "column": 0, "row": 0, "width": 12},
            {"view_id": "how", "column": 0, "row": 1, "width": 12}
        ]
    })
}

#[test]
fn template_customization_passes_the_actual_admitted_starting_definition() {
    let template = templates::find("reading-list").unwrap();
    let script = Script::new(vec![Ok(book_club().to_string())]);
    let generated = runtime()
        .block_on(composer(&script).generate_from_template(
            "Add reading status to our book list",
            &template.content(),
            &[],
            ORG,
            APP,
            far(),
            &crate::composer::model::test_caller(),
            crate::composer::model::Source::Canvas,
        ))
        .unwrap();
    let requests = script.requests();
    assert_eq!(requests.len(), 1);
    let input: Value = serde_json::from_str(&requests[0].user).unwrap();
    assert_eq!(input["template"], template.content());
    assert!(input.get("box").is_none());
    let content = admission::decode(&generated.planned.admitted.canonical).unwrap();
    let planned = template.plan(content, ORG, APP).unwrap();
    assert_eq!(planned.origin, Origin::Adapted);
    let persisted = admission::decode(&planned.admitted.canonical).unwrap();
    assert!(persisted["description"]
        .as_str()
        .unwrap()
        .starts_with(transform::ADAPTED_PREFIX));
    assert_eq!(persisted["record_schemas"][0]["fields"][3]["id"], "status");
}

/// A clean workspace can generate a form plus a typed records table in one
/// attempt. Its records schema supplies the binding without inventing a source.
#[test]
fn a_clean_workspace_generates_a_records_app_from_a_sentence() {
    let mut first = book_club();
    first["views"].as_array_mut().unwrap().push(json!({
        "id": "list", "kind": "table", "renderer_version": 1, "title": "Books",
        "query": {"operator_version": 1, "inputs": ["books"], "null_policy": "unknown",
            "operations": [{"type": "project", "fields": [{"input_id": "books", "field_id": "title"}]}]}
    }));
    first["default_layout"]
        .as_array_mut()
        .unwrap()
        .push(json!({"view_id": "list", "column": 0, "row": 2, "width": 12}));
    let script = Script::new(vec![Ok(first.to_string())]);
    let intent = "Track my team's book club reading list: title, author, who suggested it and whether we've read it";
    let generated = runtime()
        .block_on(composer(&script).generate(
            intent,
            &[],
            ORG,
            APP,
            far(),
            &crate::composer::model::test_caller(),
            crate::composer::model::Source::Canvas,
        ))
        .unwrap();
    assert!(generated.refused.is_empty());
    assert_eq!(generated.planned.origin, Origin::Generated);
    assert_eq!(generated.planned.title, "Book club reading list");
    let requests = script.requests();
    assert_eq!(requests.len(), 1);
    let first_user: Value = serde_json::from_str(&requests[0].user).unwrap();
    assert_eq!(first_user["sources"], json!([]));
    assert!(first_user["refusal"].is_null());
    // The system prompt steers a source-less request to this shape.
    assert!(requests[0].system.contains("When `sources` is EMPTY"));
    // Saved as the route saves it: one records binding, no source.
    let content = admission::decode(&generated.planned.admitted.canonical).unwrap();
    assert_eq!(
        content["views"].as_array().unwrap().last().unwrap()["id"],
        "list"
    );
    assert!(prompt::runnable_view(
        &content,
        content["views"].as_array().unwrap().last().unwrap()
    ));
    let inputs = routes::published_inputs(&content);
    let schemas = routes::record_schemas(&content);
    let bindings = crate::storage::composer_bindings(&inputs, &schemas, &[]).unwrap();
    assert_eq!(bindings.len(), 1);
    assert!(matches!(
        &bindings[0],
        crate::storage::WorkBinding::Records { input, schema } if input == "books" && schema == "book"
    ));
}

/// APP-191 (D7, D8): the composer turns "each person sees only their own"
/// and "only reviewers can accept" into `visibility: "own"` on the record
/// schema and `reviewer_only: true` on the command, both admitted into the
/// canonical bytes storage keeps; the explicit alternatives and a member on
/// the wrong shape are refused with admission's codes.
#[test]
fn private_entries_and_reviewer_only_commands_are_generated_from_plain_words() {
    let script = Script::new(vec![Ok(prompt::private_entries_example().to_string())]);
    let intent = "Collect suggestions from everyone; each person sees only the suggestions they sent in, and only reviewers can accept one";
    let generated = runtime()
        .block_on(composer(&script).generate(
            intent,
            &[],
            ORG,
            APP,
            far(),
            &crate::composer::model::test_caller(),
            crate::composer::model::Source::Canvas,
        ))
        .unwrap();
    assert!(generated.refused.is_empty());
    assert_eq!(generated.planned.origin, Origin::Generated);
    assert_eq!(generated.planned.title, "Suggestion box");
    let requests = script.requests();
    assert_eq!(requests.len(), 1);
    assert!(requests[0]
        .system
        .contains("PRIVATE ENTRIES AND REVIEWER-ONLY COMMANDS"));
    assert!(requests[0].system.contains(
        "visibility: \"own\" when the member says each person should see only their own entries"
    ));
    let content = admission::decode(&generated.planned.admitted.canonical).unwrap();
    assert_eq!(content["record_schemas"][0]["visibility"], "own");
    assert_eq!(content["commands"][1]["id"], "accept");
    assert_eq!(content["commands"][1]["reviewer_only"], true);
    assert!(content["commands"][0].get("reviewer_only").is_none());
    let inputs = routes::published_inputs(&content);
    let schemas = routes::record_schemas(&content);
    let bindings = crate::storage::composer_bindings(&inputs, &schemas, &[]).unwrap();
    assert_eq!(bindings.len(), 1);
    // The explicit alternatives and each member on the other shape are refused.
    for (pointer, value, code) in [
        ("/record_schemas/0/visibility", json!("shared"), "encoding"),
        ("/commands/1/reviewer_only", json!(false), "encoding"),
        ("/commands/0/visibility", json!("own"), "unknown_field"),
        (
            "/record_schemas/0/reviewer_only",
            json!(true),
            "unknown_field",
        ),
    ] {
        let broken = with(prompt::private_entries_example(), pointer, value);
        let refusal = plan::plan_generated(&broken.to_string(), &[], ORG, APP).unwrap_err();
        assert_eq!(refusal.code, code, "{pointer}");
    }
}

/// A one-row shared item its owner advances (APP-193 finding): the advancing
/// command is a reviewer-only update of a state field with no transition.
fn current_item() -> Value {
    let fields = json!([
        {"id": "title", "value_type": {"type": "text"}, "nullable": false},
        {"id": "state", "value_type": {"type": "enum", "values": ["open", "closed"]}, "nullable": false}
    ]);
    json!({
        "title": "Current item",
        "description": "One shared item at a time: its owner opens the next one and closes it.",
        "inputs": [{"id": "items", "contract_id": "item_v1", "contract_version": 1, "kind": "records", "fields": fields}],
        "views": [
            {"id": "open_item", "kind": "form", "renderer_version": 1, "title": "Open an item", "command_id": "open_item"},
            {"id": "how", "kind": "note", "renderer_version": 1, "title": "How it works", "text": "Everyone sees the current item; its owner advances it."}
        ],
        "record_schemas": [{"id": "item", "version": 1, "fields": fields}],
        "commands": [
            {"id": "open_item", "record_schema_id": "item", "operation": "create", "writable_fields": ["title", "state"], "transitions": [],
             "initial": [{"field_id": "state", "value": "open"}]},
            {"id": "advance", "record_schema_id": "item", "operation": "update", "writable_fields": ["state"], "transitions": [], "reviewer_only": true}
        ],
        "links": [],
        "default_layout": [{"view_id": "open_item", "column": 0, "row": 0, "width": 12}, {"view_id": "how", "column": 0, "row": 1, "width": 12}]
    })
}

/// Replaces an existing array element or object member at a JSON pointer.
fn set_at(mut content: Value, pointer: &str, value: Value) -> Value {
    *content.pointer_mut(pointer).unwrap() = value;
    content
}

/// APP-193 finding (advisor decisions, 2026-11-14), narrowed by ADR-020 C7
/// (APP-207): "which X" of a few fixed things is an enum or short text; a
/// `reference` is admitted only to a `records` input of the same content
/// (the form's picker offers its entries, APP-205) and refused to a source
/// input. An owner-advanced shared item is a reviewer-only update with no
/// transition (its creator could never fire one). As fixtures the planner
/// judges.
#[test]
fn which_x_is_an_enum_or_text_and_an_owner_advances_their_own_item_by_an_update() {
    // A reference to a records input of the same content admits.
    let reference = json!({"id": "assignment", "value_type": {"type": "reference", "target_input": "suggestions"}, "nullable": false});
    let by_reference = set_at(
        prompt::private_entries_example(),
        "/record_schemas/0/fields/1",
        reference.clone(),
    );
    let by_reference = set_at(by_reference, "/inputs/0/fields/1", reference);
    let by_reference = set_at(
        by_reference,
        "/commands/0/writable_fields",
        json!(["title", "assignment", "status"]),
    );
    plan::plan_generated(&by_reference.to_string(), &[], ORG, APP)
        .expect("a reference to a records input of the same content");
    // A reference to a source input is refused, though the grammar admits it.
    let readable = sources(NORTHSTAR);
    let events = readable[0].contract.clone();
    let to_source = json!({"id": "assignment", "value_type": {"type": "reference", "target_input": events["id"]}, "nullable": false});
    let mut by_source = set_at(
        by_reference.clone(),
        "/record_schemas/0/fields/1",
        to_source.clone(),
    );
    by_source = set_at(by_source, "/inputs/0/fields/1", to_source);
    by_source["inputs"].as_array_mut().unwrap().push(events);
    assert!(
        plan::admit(&by_source, ORG, APP).is_ok(),
        "the grammar admits a reference to a source input"
    );
    let refusal = plan::plan_generated(&by_source.to_string(), &readable, ORG, APP).unwrap_err();
    assert_eq!(refusal.code, "reference_field");
    assert_ne!(prompt::hint("reference_field"), prompt::hint("unknown"));
    let assignment = json!({"id": "assignment", "value_type": {"type": "enum", "values": ["week_one", "week_two", "final"]}, "nullable": false});
    let by_enum = set_at(
        prompt::private_entries_example(),
        "/record_schemas/0/fields/1",
        assignment.clone(),
    );
    let by_enum = set_at(by_enum, "/inputs/0/fields/1", assignment);
    let by_enum = set_at(
        by_enum,
        "/commands/0/writable_fields",
        json!(["title", "assignment", "status"]),
    );
    let planned = plan::plan_generated(&by_enum.to_string(), &[], ORG, APP).unwrap();
    let content = admission::decode(&planned.admitted.canonical).unwrap();
    assert_eq!(
        content["record_schemas"][0]["fields"][1]["value_type"]["type"],
        "enum"
    );
    // The owner-advanced item: the advancing command is a reviewer-only
    // update with no transition, which the planner admits; storage's
    // `compose` lets the record's own creator run such an update when they
    // are a reviewer (`storage::commands::tests`), where a declared
    // transition would refuse the filer.
    let planned = plan::plan_generated(&current_item().to_string(), &[], ORG, APP).unwrap();
    let content = admission::decode(&planned.admitted.canonical).unwrap();
    let advance = &content["commands"][1];
    assert_eq!(advance["id"], "advance");
    assert_eq!(advance["operation"], "update");
    assert_eq!(advance["reviewer_only"], true);
    assert_eq!(advance["transitions"], json!([]));
    assert!(
        content["record_schemas"][0].get("visibility").is_none(),
        "the item is shared"
    );
    let system = prompt::generation_system();
    assert!(system.contains("WHICH-X FIELDS"));
    assert!(system.contains("OWNER-ADVANCED STATE"));
}

/// APP-132: generated content is new content: the authoring verdict of
/// edition impl-2026-10-31.4 (`validate.py` `new_content=True`) and an entry
/// form when nothing else shows; admission alone admits all three.
#[test]
fn generated_content_meets_the_authoring_verdict_and_offers_an_entry_form() {
    let accepted = plan::plan_generated(&book_club().to_string(), &[], ORG, APP).unwrap();
    assert_eq!(accepted.title, "Book club reading list");
    // A filing create writing the governed status without `initial`: storage
    // would refuse every filing at command time.
    let mut no_initial = book_club();
    no_initial["commands"][0]
        .as_object_mut()
        .unwrap()
        .remove("initial");
    assert!(
        plan::admit(&no_initial, ORG, APP).is_ok(),
        "admission's stored verdict admits it"
    );
    let refusal = plan::plan_generated(&no_initial.to_string(), &[], ORG, APP).unwrap_err();
    assert_eq!(refusal.code, "authoring_rule");
    // The same transition declared twice.
    let mut duplicate = book_club();
    let again = duplicate["commands"][1]["transitions"][0].clone();
    duplicate["commands"][1]["transitions"]
        .as_array_mut()
        .unwrap()
        .push(again);
    assert!(plan::admit(&duplicate, ORG, APP).is_ok());
    let refusal = plan::plan_generated(&duplicate.to_string(), &[], ORG, APP).unwrap_err();
    assert_eq!(refusal.code, "authoring_rule");
    // A note alone: nothing to read and nothing to enter.
    let mut note_only = book_club();
    note_only["views"].as_array_mut().unwrap().remove(0);
    note_only["default_layout"]
        .as_array_mut()
        .unwrap()
        .remove(0);
    assert!(plan::admit(&note_only, ORG, APP).is_ok());
    let refusal = plan::plan_generated(&note_only.to_string(), &[], ORG, APP).unwrap_err();
    assert_eq!(refusal.code, "no_create_form");
    // A form for the update command only is no entry either.
    let mut update_form = book_club();
    update_form["views"][0]["command_id"] = json!("mark");
    let refusal = plan::plan_generated(&update_form.to_string(), &[], ORG, APP).unwrap_err();
    assert_eq!(refusal.code, "no_create_form");
    for code in ["authoring_rule", "no_create_form"] {
        assert_ne!(prompt::hint(code), prompt::hint("unknown"), "{code}");
    }
}

/// APP-242 review, minor 1: the authoring verdict is validate.py's whole, so
/// edition impl-2026-10-31.4's rules are judged at validate.py's position (the
/// command loop, before views) and the first refusal is validate.py's. Keyed
/// review with no `one_per_creator` and `accept`'s transition declared twice:
/// validate.py says `duplicate transition` before the `matches` rule.
#[test]
fn generated_content_reports_validate_py_first_authoring_refusal() {
    let specimen: Value = serde_json::from_str(include_str!(
        "../../../contracts/fixtures/keyed-review.json"
    ))
    .unwrap();
    // The composer envelopes schema version 1, which carries no `coverage`.
    let mut specimen = specimen["definition"]["content"].clone();
    for input in specimen["inputs"].as_array_mut().unwrap() {
        input.as_object_mut().unwrap().remove("coverage");
    }
    let mut content = specimen.clone();
    content["record_schemas"][1]
        .as_object_mut()
        .unwrap()
        .remove("one_per_creator");
    let again = content["commands"][5]["transitions"][0].clone();
    content["commands"][5]["transitions"]
        .as_array_mut()
        .unwrap()
        .push(again);
    plan::admit(&content, ORG, APP).expect("stored verdict admits it");
    let refusal = plan::plan_generated(&content.to_string(), &[], ORG, APP).unwrap_err();
    assert_eq!(refusal.code, "authoring_rule");
    // A filing create writing the governed status without `initial`, with
    // the matches rule also broken: the command loop runs first.
    let mut content = specimen.clone();
    content["record_schemas"][1]
        .as_object_mut()
        .unwrap()
        .remove("one_per_creator");
    content["commands"][3]
        .as_object_mut()
        .unwrap()
        .remove("initial");
    let refusal = plan::plan_generated(&content.to_string(), &[], ORG, APP).unwrap_err();
    assert_eq!(refusal.code, "authoring_rule");
}

/// Words of the member's domain that no generated id carries.
const CLASSROOM: [&str; 9] = [
    "quiz",
    "student",
    "question",
    "class",
    "teacher",
    "homework",
    "attendance",
    "grade",
    "exam",
];

/// Every id a definition declares: inputs, views, schemas, commands, fields.
fn declared_ids(content: &Value) -> Vec<String> {
    let mut ids = Vec::new();
    for list in ["inputs", "views", "record_schemas", "commands"] {
        for item in content[list].as_array().unwrap() {
            ids.push(item["id"].as_str().unwrap().to_owned());
            for field in item["fields"].as_array().into_iter().flatten() {
                ids.push(field["id"].as_str().unwrap().to_owned());
            }
        }
    }
    ids
}

fn by_id<'a>(content: &'a Value, list: &str, id: &str) -> &'a Value {
    content[list]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == id)
        .unwrap_or_else(|| panic!("{list} {id}"))
}

/// The saved work's bindings, `(input, schema)`, as the route makes them.
fn records_bindings(content: &Value) -> Vec<(String, String)> {
    let inputs = routes::published_inputs(content);
    let schemas = routes::record_schemas(content);
    crate::storage::composer_bindings(&inputs, &schemas, &[])
        .unwrap()
        .into_iter()
        .map(|binding| match binding {
            crate::storage::WorkBinding::Records { input, schema } => (input, schema),
            other => panic!("a records binding: {other:?}"),
        })
        .collect()
}

/// APP-207 (ADR-020 §10, acceptance 2): three plain sentences, each answered
/// by the scripted model with what a model following the prompt returns,
/// are admitted on the first attempt as general definitions: the quiz with an
/// `own` responses list keyed by the item reference, `requires` through
/// `via` with `now`, `set_now` on the reviewer-only post and reopen, a
/// countdown and a ranking by creator with `matches`; attendance keyed per
/// session and open while the session is; one submission per task scored by
/// a reviewer-only update. Every records input binds its own schema.
#[test]
fn plain_words_compose_participation_apps_through_admission() {
    use prompt::plain_words::{attendance, homework, quiz, ATTENDANCE, HOMEWORK, QUIZ};
    let mut admitted = Vec::new();
    for (sentence, reply) in [
        (QUIZ, quiz()),
        (ATTENDANCE, attendance()),
        (HOMEWORK, homework()),
    ] {
        let script = Script::new(vec![Ok(reply.to_string())]);
        let generated = runtime()
            .block_on(composer(&script).generate(
                sentence,
                &[],
                ORG,
                APP,
                far(),
                &crate::composer::model::test_caller(),
                crate::composer::model::Source::Canvas,
            ))
            .unwrap();
        assert!(generated.refused.is_empty(), "{sentence}");
        assert_eq!(generated.planned.origin, Origin::Generated);
        let requests = script.requests();
        assert!(requests[0].system.contains("PLAIN WORDS TO MEMBERS"));
        let user: Value = serde_json::from_str(&requests[0].user).unwrap();
        assert_eq!(user["intent"], sentence, "the sentence travels as data");
        let content = admission::decode(&generated.planned.admitted.canonical).unwrap();
        // Each records input binds the schema of its own id.
        for (input, schema) in records_bindings(&content) {
            assert_eq!(input, schema, "{sentence}");
        }
        // The member's words stay theirs; the ids are general.
        for id in declared_ids(&content) {
            assert!(CLASSROOM.iter().all(|word| !id.contains(word)), "{id}");
        }
        admitted.push(content);
    }

    let quiz = &admitted[0];
    let responses = by_id(quiz, "record_schemas", "responses");
    assert_eq!(responses["visibility"], "own");
    assert_eq!(responses["one_per_creator"], json!(["item"]));
    assert_eq!(
        by_id(responses, "fields", "item")["value_type"],
        json!({"type": "reference", "target_input": "items"})
    );
    let respond = by_id(quiz, "commands", "respond");
    assert_eq!(respond["operation"], "create");
    assert!(respond["writable_fields"]
        .as_array()
        .unwrap()
        .contains(&json!("item")));
    let requires = respond["requires"].as_array().unwrap();
    assert!(requires.iter().all(|guard| guard["via"] == "item"));
    assert!(requires.iter().any(|guard| guard["field_id"] == "state"
        && guard["value"] == json!({"type": "enum", "value": "open"})));
    assert!(requires.iter().any(|guard| guard["field_id"] == "opened_at"
        && guard["comparison"] == "gte"
        && guard["value"] == json!({"type": "now", "offset_seconds": -30})));
    for (id, operation) in [("post", "create"), ("reopen", "update")] {
        let command = by_id(quiz, "commands", id);
        assert_eq!(command["operation"], operation);
        assert_eq!(command["reviewer_only"], true, "{id}");
        assert_eq!(command["set_now"], json!(["opened_at"]), "{id}");
        assert_eq!(
            command["transitions"],
            json!([]),
            "{id}: no declared transition"
        );
        assert!(!command["writable_fields"]
            .as_array()
            .unwrap()
            .contains(&json!("opened_at")));
    }
    let close = by_id(quiz, "commands", "close");
    assert_eq!(
        (close["reviewer_only"].clone(), close["transitions"].clone()),
        (json!(true), json!([]))
    );
    assert!(close.get("set_now").is_none());
    let views = quiz["views"].as_array().unwrap();
    let countdown = views
        .iter()
        .find(|view| view["kind"] == "countdown")
        .unwrap();
    assert_eq!(countdown["records"]["input_id"], "items");
    assert_eq!(countdown["records"]["timestamp_field"], "opened_at");
    assert_eq!(countdown["records"]["offset_seconds"], 30);
    assert_eq!(
        countdown["records"]["closed_when"]["value"],
        json!({"type": "enum", "value": "closed"})
    );
    let ranking = views
        .iter()
        .find(|view| view["kind"] == "record_ranking")
        .unwrap();
    assert_eq!(ranking["records"]["input_id"], "responses");
    assert_eq!(ranking["records"]["group_by"], "creator");
    assert!(ranking["records"].get("group_field").is_none());
    assert_eq!(
        ranking["records"]["measure"],
        json!({"op": "matches", "key_input": "expected", "fields": ["item", "choice"]})
    );
    assert_eq!(
        by_id(quiz, "commands", "add_expected")["reviewer_only"],
        true
    );
    assert_eq!(
        by_id(quiz, "record_schemas", "expected")["visibility"],
        "own"
    );
    assert!(
        by_id(quiz, "record_schemas", "items")
            .get("visibility")
            .is_none(),
        "items are shared"
    );

    let attendance = &admitted[1];
    let checkins = by_id(attendance, "record_schemas", "checkins");
    assert_eq!(checkins["one_per_creator"], json!(["session"]));
    let check_in = by_id(attendance, "commands", "check_in");
    assert_eq!(
        check_in["requires"],
        json!([{"via": "session", "field_id": "state", "comparison": "eq", "value": {"type": "enum", "value": "open"}}])
    );
    assert_eq!(check_in["set_now"], json!(["checked_at"]));
    assert!(
        check_in.get("reviewer_only").is_none(),
        "every member checks in"
    );

    let homework = &admitted[2];
    assert_eq!(
        by_id(homework, "record_schemas", "submissions")["one_per_creator"],
        json!(["task"])
    );
    let submit = by_id(homework, "commands", "submit");
    assert!(
        submit.get("requires").is_none(),
        "no closing words: no requires"
    );
    let review = by_id(homework, "commands", "review");
    assert_eq!(review["operation"], "update");
    assert_eq!(review["reviewer_only"], true);
    assert_eq!(review["writable_fields"], json!(["score"]), "never the key");
    assert_eq!(review["transitions"], json!([]));
}

/// The smoke's acceptance judgment holds for the worked example and fails
/// for a records-only list, so a real-model miss is named, not hidden.
#[test]
fn the_smokes_participation_features_judge_the_acceptance_shape() {
    let features = participation_features(&prompt::plain_words::quiz());
    assert!(features.iter().all(|(_, present)| *present), "{features:?}");
    let list = participation_features(&prompt::simple_records_example());
    assert!(
        list.iter().filter(|(_, present)| !present).count() >= 6,
        "{list:?}"
    );
}

/// A records-only fixture with a multi-select field (ADR-020 C6), which
/// admission accepts in stored content.
fn multi_select() -> Value {
    let fields = json!([
        {"id": "label", "value_type": {"type": "text"}, "nullable": false},
        {"id": "options", "value_type": {"type": "multi_enum", "values": ["x", "y", "z"]}, "nullable": true}
    ]);
    json!({
        "title": "Picks",
        "description": "Pick all that apply.",
        "inputs": [{"id": "picks", "contract_id": "picks_v1", "contract_version": 1, "kind": "records", "fields": fields}],
        "views": [{"id": "add", "kind": "form", "renderer_version": 1, "title": "Pick", "command_id": "add"}],
        "record_schemas": [{"id": "picks", "version": 1, "visibility": "own", "fields": fields}],
        "commands": [{"id": "add", "record_schema_id": "picks", "operation": "create", "writable_fields": ["label", "options"], "transitions": []}],
        "links": [],
        "default_layout": [{"view_id": "add", "column": 0, "row": 0, "width": 12}]
    })
}

/// Appends `value` to the array at `pointer`.
fn push_at(mut content: Value, pointer: &str, value: Value) -> Value {
    content
        .pointer_mut(pointer)
        .unwrap()
        .as_array_mut()
        .unwrap()
        .push(value);
    content
}

/// Sets the same field of a records input and of its schema (`slot` is the
/// position of both in their lists).
fn set_field(content: Value, slot: usize, field: usize, value: Value) -> Value {
    let content = set_at(
        content,
        &format!("/inputs/{slot}/fields/{field}"),
        value.clone(),
    );
    set_at(
        content,
        &format!("/record_schemas/{slot}/fields/{field}"),
        value,
    )
}

/// APP-207: every definition rule of edition impl-2026-11-14.2 is broken
/// once in a fixture output; admission refuses it, the planner reports the
/// rule's own static code (`participation_rule: <the edition's message>`),
/// and the hint is that rule's fix. All 28 rules are covered, and (APP-242)
/// the five participation rules of edition impl-2026-12-03.1's authoring
/// verdict the same way.
#[test]
fn each_participation_rule_is_refused_with_its_own_static_hint() {
    let example = prompt::participation_example;
    let readable = sources(NORTHSTAR);
    let events = readable[0].contract.clone();
    let multi = json!({"type": "multi_enum", "values": ["a", "b", "c", "d"]});
    let choice =
        |value_type: Value| json!({"id": "choice", "value_type": value_type, "nullable": false});
    let trend = json!({"id": "trend", "kind": "record_trend", "renderer_version": 1, "title": "Trend",
        "records": {"version": 1, "input_id": "responses", "schema_id": "responses", "date_field": "choice",
            "measure": {"op": "matches", "key_input": "expected", "fields": ["item", "choice"]}}});
    let place = |id: &str| json!({"view_id": id, "column": 0, "row": 20, "width": 12});
    let filtered = json!({"id": "filtered", "kind": "table", "renderer_version": 1, "title": "Filtered",
        "query": {"operator_version": 1, "inputs": ["picks"], "null_policy": "unknown", "operations": [
            {"type": "filter", "field": {"input_id": "picks", "field_id": "options"}, "comparison": "eq",
             "value": {"type": "multi_enum", "values": ["x"]}}]}});
    let ordered = json!({"id": "ordered", "kind": "records_list", "renderer_version": 1, "title": "Ordered",
        "records": {"version": 1, "input_id": "picks", "schema_id": "picks", "columns": ["label"],
            "order": {"field": "options", "direction": "asc"}}});
    let cases: Vec<(&str, Value)> = vec![
        ("one_per_creator requires visibility own", {
            let mut c = example();
            c["record_schemas"][1]
                .as_object_mut()
                .unwrap()
                .remove("visibility");
            c
        }),
        (
            "unknown one_per_creator field",
            set_at(
                example(),
                "/record_schemas/1/one_per_creator",
                json!(["nope"]),
            ),
        ),
        (
            "one_per_creator key cannot be multi_enum",
            with(
                multi_select(),
                "/record_schemas/0/one_per_creator",
                json!(["options"]),
            ),
        ),
        (
            "a create on a keyed schema must write every key field",
            set_at(example(), "/commands/3/writable_fields", json!(["choice"])),
        ),
        (
            "an update on a keyed schema cannot write a key field",
            push_at(
                example(),
                "/commands",
                json!({"id": "move", "record_schema_id": "responses", "operation": "update", "writable_fields": ["item"], "transitions": []}),
            ),
        ),
        (
            "via requires a reference field",
            set_at(example(), "/commands/3/requires/0/via", json!("choice")),
        ),
        ("via target must be a records input", {
            let origin = json!({"id": "origin", "value_type": {"type": "reference", "target_input": events["id"]}, "nullable": true});
            let c = push_at(example(), "/inputs", events.clone());
            let c = push_at(c, "/inputs/1/fields", origin.clone());
            let c = push_at(c, "/record_schemas/1/fields", origin);
            set_at(c, "/commands/3/requires/0/via", json!("origin"))
        }),
        (
            "now requires a timestamp field",
            set_at(
                example(),
                "/commands/3/requires/0/value",
                json!({"type": "now"}),
            ),
        ),
        (
            "unknown set_now field",
            set_at(example(), "/commands/0/set_now", json!(["nope"])),
        ),
        (
            "set_now requires a timestamp field",
            set_at(example(), "/commands/0/set_now", json!(["prompt"])),
        ),
        (
            "set_now field cannot be writable",
            set_at(
                example(),
                "/commands/0/writable_fields",
                json!(["prompt", "state", "opened_at"]),
            ),
        ),
        (
            "countdown requires a timestamp field",
            set_at(
                example(),
                "/views/1/records/timestamp_field",
                json!("prompt"),
            ),
        ),
        (
            "record ranking requires exactly one of group_field or group_by",
            with(example(), "/views/4/records/group_field", json!("choice")),
        ),
        (
            "record ranking limit exceeds bound",
            set_at(example(), "/views/4/records/limit", json!(51)),
        ),
        (
            "matches measure belongs to a summary or ranking",
            push_at(
                push_at(example(), "/views", trend),
                "/default_layout",
                place("trend"),
            ),
        ),
        (
            "matches key input must be a records input",
            set_at(
                example(),
                "/views/4/records/measure/key_input",
                json!("nope"),
            ),
        ),
        (
            "matches key input must differ from the component input",
            set_at(
                example(),
                "/views/4/records/measure/key_input",
                json!("responses"),
            ),
        ),
        (
            "unknown matches field",
            set_at(
                example(),
                "/views/4/records/measure/fields",
                json!(["item", "nope"]),
            ),
        ),
        (
            "matches field types differ",
            set_field(
                example(),
                2,
                1,
                choice(json!({"type": "enum", "values": ["a", "b"]})),
            ),
        ),
        (
            "matches field cannot be multi_enum",
            set_field(
                set_field(example(), 1, 1, choice(multi.clone())),
                2,
                1,
                choice(multi.clone()),
            ),
        ),
        (
            "guard field cannot be multi_enum",
            with(
                multi_select(),
                "/commands/0/requires",
                json!([{"field_id": "options", "comparison": "eq", "value": {"type": "multi_enum", "values": ["x"]}}]),
            ),
        ),
        (
            "filter field cannot be multi_enum",
            push_at(
                push_at(multi_select(), "/views", filtered),
                "/default_layout",
                place("filtered"),
            ),
        ),
        (
            "multi_enum record ordering is not qualified",
            push_at(
                push_at(multi_select(), "/views", ordered),
                "/default_layout",
                place("ordered"),
            ),
        ),
        (
            "unknown guard field",
            set_at(example(), "/commands/3/requires/0/field_id", json!("nope")),
        ),
        (
            "guard value type/unit mismatch",
            set_at(
                example(),
                "/commands/3/requires/0/value",
                json!({"type": "text", "value": "open"}),
            ),
        ),
        (
            "record filter target scope mismatch",
            with(
                example(),
                "/record_filters",
                json!([{"id": "prompt_filter", "input_id": "items", "field": "prompt", "kind": "text_contains", "targets": ["timer"]}]),
            ),
        ),
        (
            "record filter field type mismatch",
            with(
                example(),
                "/record_filters",
                json!([{"id": "state_filter", "input_id": "items", "field": "state", "kind": "text_contains", "targets": ["item_list"]}]),
            ),
        ),
        (
            "transition requires enum field",
            set_at(
                multi_select(),
                "/commands/0/transitions",
                json!([{"field_id": "options", "from": "x", "to": "y"}]),
            ),
        ),
        // Edition impl-2026-12-03.1 (APP-242): the authoring verdict.
        (
            "a transition create on a keyed schema cannot write a key field",
            push_at(
                example(),
                "/commands",
                json!({"id": "shift", "record_schema_id": "responses", "operation": "create", "writable_fields": ["item", "choice"],
                    "transitions": [{"field_id": "choice", "from": "a", "to": "b"}], "reviewer_only": true}),
            ),
        ),
        ("set_now cannot name a key field", {
            let at = json!({"id": "at", "value_type": {"type": "timestamp"}, "nullable": false});
            let c = push_at(example(), "/inputs/1/fields", at.clone());
            let mut c = push_at(c, "/record_schemas/1/fields", at);
            c["record_schemas"][1]["one_per_creator"] = json!(["item", "at"]);
            c["commands"][3]["set_now"] = json!(["at"]);
            c
        }),
        ("initial cannot name a key field", {
            let mut c = example();
            c["record_schemas"][1]["one_per_creator"] = json!(["item", "choice"]);
            c["commands"][3]["initial"] = json!([{"field_id": "choice", "value": "a"}]);
            c
        }),
        ("matches measure requires a one_per_creator schema", {
            let mut c = example();
            c["record_schemas"][1]
                .as_object_mut()
                .unwrap()
                .remove("one_per_creator");
            c
        }),
        (
            "matches fields must include every key field",
            set_at(
                example(),
                "/views/4/records/measure/fields",
                json!(["choice"]),
            ),
        ),
    ];
    let mut covered = std::collections::BTreeSet::new();
    for (message, broken) in cases {
        let refusal = plan::plan_generated(&broken.to_string(), &readable, ORG, APP).unwrap_err();
        let rule = prompt::PARTICIPATION_RULES
            .iter()
            .find(|rule| rule.message == message)
            .unwrap();
        assert_eq!(refusal.code, rule.code, "{message}");
        assert_eq!(prompt::hint(refusal.code), rule.fix, "{message}");
        assert!(covered.insert(message), "{message} twice");
    }
    assert_eq!(
        covered.len(),
        prompt::PARTICIPATION_RULES.len(),
        "every rule broken once"
    );
    // The members the schema step refuses keep admission's own code.
    for (pointer, value) in [
        ("/commands/3/requires/1/value/offset_seconds", json!(0)),
        ("/views/1/records/offset_seconds", json!(0)),
        ("/views/4/records/group_by", json!("choice")),
        ("/record_schemas/1/visibility", json!("shared")),
    ] {
        let broken = set_at(example(), pointer, value);
        let refusal = plan::plan_generated(&broken.to_string(), &[], ORG, APP).unwrap_err();
        assert_eq!(refusal.code, "encoding", "{pointer}");
    }
    let now_in_closed_when = set_at(
        example(),
        "/views/1/records/closed_when/value",
        json!({"type": "now"}),
    );
    let refusal = plan::plan_generated(&now_in_closed_when.to_string(), &[], ORG, APP).unwrap_err();
    assert!(
        !refusal.code.starts_with("participation_rule"),
        "{}",
        refusal.code
    );
}

/// A refused attempt is retried with the rule's code and static fix, never a
/// value of the refused document; the corrected attempt is admitted.
#[test]
fn a_participation_refusal_retries_with_its_code_and_fix_and_no_value() {
    let mut broken = set_at(
        prompt::participation_example(),
        "/commands/0/writable_fields",
        json!(["prompt", "state", "opened_at"]),
    );
    broken["title"] = json!("Marker 5c1e title");
    broken["views"][9]["text"] = json!("Marker 9d7b note");
    let script = Script::new(vec![
        Ok(broken.to_string()),
        Ok(prompt::plain_words::quiz().to_string()),
    ]);
    let generated = runtime()
        .block_on(composer(&script).generate(
            prompt::plain_words::QUIZ,
            &[],
            ORG,
            APP,
            far(),
            &crate::composer::model::test_caller(),
            crate::composer::model::Source::Canvas,
        ))
        .unwrap();
    let rule = "participation_rule: set_now field cannot be writable";
    assert_eq!(generated.refused, vec![rule]);
    assert_eq!(generated.planned.title, "Quiz");
    let requests = script.requests();
    assert_eq!(requests.len(), 2);
    let retry: Value = serde_json::from_str(&requests[1].user).unwrap();
    assert_eq!(
        retry["refusal"],
        json!({"code": rule, "fix": prompt::hint(rule)})
    );
    assert!(
        !requests[1].user.contains("Marker"),
        "no value of the refused document"
    );
}

/// ADR-020 §17.44 (APP-213): a generated answer key is private. The worked
/// example's `expected` list is `own` and plans; the same content with the
/// `own` dropped from the key list still admits as stored content and is
/// refused as generated content with its own static hint.
#[test]
fn a_generated_matches_key_must_be_an_own_list() {
    let private = prompt::participation_example();
    assert!(
        plan::plan_generated(&private.to_string(), &[], ORG, APP).is_ok(),
        "an own key list plans"
    );
    let mut shared = private.clone();
    assert_eq!(shared["record_schemas"][2]["id"], "expected");
    shared["record_schemas"][2]
        .as_object_mut()
        .unwrap()
        .remove("visibility");
    assert!(
        plan::admit(&shared, ORG, APP).is_ok(),
        "stored content is admitted as before"
    );
    assert_eq!(
        plan::require_private_keys(&shared).unwrap_err().code,
        "shared_matches_key"
    );
    let refusal = plan::plan_generated(&shared.to_string(), &[], ORG, APP).unwrap_err();
    assert_eq!(refusal.code, "shared_matches_key");
    assert_ne!(prompt::hint("shared_matches_key"), prompt::hint("unknown"));
    assert!(prompt::hint("shared_matches_key").contains("visibility: own"));
    // A content with no matches measure has no key to judge.
    assert!(plan::require_private_keys(&prompt::simple_records_example()).is_ok());
}

/// ADR-020 §9's cut rule and the binding rule: a multi_enum field follows
/// APP-208's switch in generated content (admission accepts it either way);
/// records inputs that would bind another list's schema are refused.
#[test]
fn multi_enum_follows_app_208s_switch_and_ambiguous_records_inputs_are_refused() {
    let picks = multi_select();
    assert!(
        plan::admit(&picks, ORG, APP).is_ok(),
        "stored content may carry it"
    );
    let planned = plan::plan_generated(&picks.to_string(), &[], ORG, APP);
    assert!(
        planned.is_ok(),
        "generated content may carry it: {:?}",
        planned.err().map(|refusal| refusal.code)
    );
    assert_eq!(
        plan::require_usable_fields(&picks, false).unwrap_err().code,
        "unusable_field",
        "the switch still gates it"
    );
    // Two lists of one shape whose schemas carry neither input's id.
    let mut renamed = prompt::participation_example();
    renamed["record_schemas"][1]["id"] = json!("response");
    renamed["record_schemas"][2]["id"] = json!("expected_choice");
    for command in renamed["commands"].as_array_mut().unwrap() {
        let schema = match command["record_schema_id"].as_str().unwrap() {
            "responses" => "response",
            "expected" => "expected_choice",
            other => other,
        };
        command["record_schema_id"] = json!(schema);
    }
    for view in renamed["views"].as_array_mut().unwrap() {
        if let Some(records) = view.get_mut("records") {
            let schema = match records["schema_id"].as_str().unwrap() {
                "responses" => "response",
                "expected" => "expected_choice",
                other => other,
            };
            records["schema_id"] = json!(schema);
        }
    }
    assert!(plan::admit(&renamed, ORG, APP).is_ok());
    let refusal = plan::plan_generated(&renamed.to_string(), &[], ORG, APP).unwrap_err();
    assert_eq!(refusal.code, "ambiguous_records_input");
    // One list of a shape may name its schema freely (the reading list's
    // books and book).
    assert!(plan::require_bindable(&prompt::simple_records_example()).is_ok());
    assert_ne!(
        prompt::hint("ambiguous_records_input"),
        prompt::hint("unknown")
    );
}

#[test]
fn a_model_failure_ends_generation_and_an_absent_key_disables_it() {
    let script = Script::new(vec![Err(ModelError::Timeout)]);
    let failure = runtime()
        .block_on(composer(&script).generate(
            "abc",
            &sources(SPEND),
            ORG,
            APP,
            far(),
            &crate::composer::model::test_caller(),
            crate::composer::model::Source::Canvas,
        ))
        .unwrap_err();
    assert_eq!(failure, GenerationFailure::Model(ModelError::Timeout));
    assert_eq!(script.requests().len(), 1);
    let disabled = Composer::new(None, "r", "g");
    assert!(!disabled.enabled());
    let failure = runtime()
        .block_on(disabled.generate(
            "abc",
            &sources(SPEND),
            ORG,
            APP,
            far(),
            &crate::composer::model::test_caller(),
            crate::composer::model::Source::Canvas,
        ))
        .unwrap_err();
    assert_eq!(failure, GenerationFailure::Model(ModelError::Unavailable));
    let library = [library_app(SPEND, APP)];
    assert_eq!(
        runtime()
            .block_on(disabled.route(
                "abc",
                &library,
                None,
                &crate::composer::model::test_caller(),
                crate::composer::model::Source::Canvas
            ))
            .unwrap_err(),
        ModelError::Unavailable
    );
    assert_eq!(
        runtime()
            .block_on(disabled.route(
                "abc",
                &[],
                None,
                &crate::composer::model::test_caller(),
                crate::composer::model::Source::Canvas
            ))
            .unwrap(),
        (Decision::Generate, "empty_library")
    );
}

#[test]
fn the_router_decides_only_within_the_catalog() {
    let library = [
        library_app(NORTHSTAR, "00000000-0000-4000-8000-000000000065"),
        library_app(SPEND, "00000000-0000-4000-8000-0000000000c9"),
    ];
    let decide = |text: &str| plan::decide(text, &library);
    assert_eq!(
        decide(
            r#"{"choice":"00000000-0000-4000-8000-0000000000c9","confidence":"high","reason":"fits","title":"Spend"}"#
        ),
        (Decision::Retrieve { index: 1 }, "high")
    );
    assert_eq!(
        decide(
            r#"{"choice":"00000000-0000-4000-8000-000000000065","confidence":"medium","reason":"close","title":"  Traffic review  "}"#
        ),
        (
            Decision::Adapt {
                index: 0,
                title: "Traffic review".into()
            },
            "medium"
        )
    );
    // A medium choice without a usable title keeps the library title.
    assert_eq!(
        decide(r#"{"choice":"00000000-0000-4000-8000-000000000065","confidence":"medium"}"#),
        (
            Decision::Adapt {
                index: 0,
                title: "Northstar investigation".into()
            },
            "medium"
        )
    );
    assert_eq!(
        decide(r#"{"choice":"00000000-0000-4000-8000-000000000065","confidence":"low"}"#),
        (Decision::Generate, "low")
    );
    assert_eq!(
        decide(r#"{"choice":"none","confidence":"low","reason":"nothing fits"}"#),
        (Decision::Generate, "none")
    );
    assert_eq!(
        decide(r#"{"choice":"00000000-0000-4000-8000-00000000ffff","confidence":"high"}"#),
        (Decision::Generate, "unknown")
    );
    assert_eq!(
        decide(r#"{"choice":"none","confidence":"low","grant":"admin"}"#),
        (Decision::Generate, "malformed"),
        "unknown members are refused"
    );
    assert_eq!(
        decide("Sure! The best app is Spend."),
        (Decision::Generate, "malformed")
    );
    // The router's catalog carries ids, titles, fields and views only.
    let user: Value = serde_json::from_str(&prompt::router_user("totals", &library)).unwrap();
    assert_eq!(user["intent"], "totals");
    assert_eq!(
        user["library"][1]["id"],
        "00000000-0000-4000-8000-0000000000c9"
    );
    assert!(user["library"][0]["fields"]
        .as_array()
        .unwrap()
        .contains(&json!("events.bytes")));
    let script = Script::new(vec![Ok(
        r#"{"choice":"00000000-0000-4000-8000-0000000000c9","confidence":"high","reason":"fits","title":"Spend"}"#.into(),
    )]);
    let routed = runtime()
        .block_on(composer(&script).with_matcher(false).route(
            "review spend",
            &library,
            None,
            &crate::composer::model::test_caller(),
            crate::composer::model::Source::Canvas,
        ))
        .unwrap();
    assert_eq!(routed, (Decision::Retrieve { index: 1 }, "high"));
    assert_eq!(script.requests()[0].model, "router-model");
    assert_eq!(script.requests()[0].system, prompt::ROUTER_SYSTEM);
}

#[test]
fn the_adapted_path_is_a_typed_patch_readmitted_whole() {
    let library = library_app(SPEND, APP);
    let planned =
        plan::plan_adapted(&library, "Vendor spend", "Adapted for: vendors", ORG, APP).unwrap();
    assert_eq!(planned.origin, Origin::Adapted);
    assert_eq!(planned.origin.as_str(), "adapted");
    assert_eq!(planned.title, "Vendor spend");
    let admitted = admission::decode(&planned.admitted.canonical).unwrap();
    assert_eq!(admitted["title"], "Vendor spend");
    assert_eq!(
        admitted["description"],
        format!(
            "{}App wording updated\nAdapted for: vendors",
            transform::ADAPTED_PREFIX
        )
    );
    let (_, origins) = crate::query::canvas::definition_provenance(
        admitted["description"].as_str().unwrap(),
        &planned.admitted.digest,
    );
    assert_eq!(origins[0].kind, "adapted");
    assert_eq!(admitted["views"], library.content["views"]);
    // A patched title over the text bound is refused like any other content.
    let refusal = plan::plan_adapted(&library, &"t".repeat(2001), "d", ORG, APP).unwrap_err();
    assert_eq!(refusal.code, "encoding");
    assert_eq!(Origin::Retrieved.as_str(), "retrieved");
}

// --- The HTTPS client against a loopback stub ---

/// A Messages stub: a scripted sequence of statuses; records the headers.
struct Stub {
    statuses: Mutex<VecDeque<u16>>,
    seen_keys: Mutex<Vec<String>>,
    bodies: Mutex<Vec<Value>>,
    calls: AtomicUsize,
}
async fn stub_server(statuses: Vec<u16>) -> (String, Arc<Stub>) {
    let stub = Arc::new(Stub {
        statuses: Mutex::new(statuses.into()),
        seen_keys: Mutex::new(Vec::new()),
        bodies: Mutex::new(Vec::new()),
        calls: AtomicUsize::new(0),
    });
    let state = stub.clone();
    let app = Router::new().route(
        "/v1/messages",
        axum::routing::post(
            move |headers: HeaderMap, body: axum::body::Bytes| {
                let state = state.clone();
                async move {
                    state.calls.fetch_add(1, Ordering::SeqCst);
                    if let Some(key) = headers.get("x-api-key") {
                        state
                            .seen_keys
                            .lock()
                            .unwrap()
                            .push(key.to_str().unwrap().to_owned());
                    }
                    state
                        .bodies
                        .lock()
                        .unwrap()
                        .push(serde_json::from_slice(&body).unwrap());
                    let status = state.statuses.lock().unwrap().pop_front().unwrap_or(200);
                    let reply = json!({"id": "msg", "model": "stub-model",
                        "content": [{"type": "text", "text": "{\"choice\":\"none\",\"confidence\":\"low\"}"}],
                        "usage": {"input_tokens": 5, "output_tokens": 7}});
                    (
                        StatusCode::from_u16(status).unwrap(),
                        [("content-type", "application/json")],
                        reply.to_string(),
                    )
                }
            },
        ),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}/v1/messages", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (endpoint, stub)
}

#[test]
fn the_client_retries_server_failures_once_each_and_never_a_client_refusal() {
    runtime().block_on(async {
        let (endpoint, stub) = stub_server(vec![503, 200]).await;
        let client = Anthropic::new("sk-ant-synthetic-test-key", &endpoint).unwrap();
        let request = ModelRequest {
            model: "stub-model".into(),
            system: "s".into(),
            user: "u".into(),
            max_tokens: 10,
            budget: std::time::Duration::from_secs(20),
            caller: crate::composer::model::test_caller(),
            source: crate::composer::model::Source::Canvas,
        };
        let reply = client.complete(&request).await.unwrap();
        assert_eq!(reply.text, "{\"choice\":\"none\",\"confidence\":\"low\"}");
        assert_eq!(reply.model, "stub-model");
        assert_eq!(
            (reply.input_tokens, reply.output_tokens),
            (Some(5), Some(7))
        );
        assert_eq!(stub.calls.load(Ordering::SeqCst), 2);
        // The key travels as the header and nowhere else: not in the body.
        assert_eq!(
            stub.seen_keys.lock().unwrap().as_slice(),
            ["sk-ant-synthetic-test-key"; 2]
        );
        for body in stub.bodies.lock().unwrap().iter() {
            assert!(!body.to_string().contains("sk-ant"));
            assert_eq!(body["model"], "stub-model");
            assert_eq!(body["temperature"], 0);
            assert_eq!(body["messages"][0]["content"], "u");
        }
        let (endpoint, stub) = stub_server(vec![400]).await;
        let client = Anthropic::new("sk-ant-synthetic-test-key", &endpoint).unwrap();
        assert_eq!(
            client.complete(&request).await.unwrap_err(),
            ModelError::Refused
        );
        assert_eq!(stub.calls.load(Ordering::SeqCst), 1);
        let (endpoint, stub) = stub_server(vec![500, 502, 503, 200]).await;
        let client = Anthropic::new("sk-ant-synthetic-test-key", &endpoint).unwrap();
        assert_eq!(
            client.complete(&request).await.unwrap_err(),
            ModelError::Unavailable
        );
        assert_eq!(
            stub.calls.load(Ordering::SeqCst),
            model::MAX_ATTEMPTS as usize
        );
    });
}

/// D10: the client takes a slot of its daily cap before anything leaves; a
/// refused call sends nothing, on every kind of request, and is not retried.
#[test]
fn the_client_sends_nothing_once_its_daily_cap_is_reached() {
    runtime().block_on(async {
        static CAP: model::DailyCap = model::DailyCap::new(2);
        let (endpoint, stub) = stub_server(vec![503, 200]).await;
        let client = Anthropic::new("sk-ant-synthetic-test-key", &endpoint)
            .unwrap()
            .with_daily_cap(&CAP);
        let request = ModelRequest {
            model: "stub-model".into(),
            system: "s".into(),
            user: "u".into(),
            max_tokens: 10,
            budget: std::time::Duration::from_secs(20),
            caller: crate::composer::model::test_caller(),
            source: crate::composer::model::Source::Canvas,
        };
        // One call is one slot, its retry included (503 then 200).
        client.complete(&request).await.unwrap();
        assert_eq!(stub.calls.load(Ordering::SeqCst), 2);
        client.complete(&request).await.unwrap();
        assert_eq!(stub.calls.load(Ordering::SeqCst), 3);
        assert_eq!(
            client.complete(&request).await.unwrap_err(),
            ModelError::DailyCap
        );
        let image = model::ImageInput {
            media_type: "image/png",
            bytes: b"png",
        };
        assert_eq!(
            client
                .complete_with_image(&request, &image)
                .await
                .unwrap_err(),
            ModelError::DailyCap
        );
        let documents = [model::DocumentInput {
            title: "brief.pdf",
            bytes: b"%PDF-1.4",
        }];
        assert_eq!(
            client
                .complete_with_documents(&request, &documents)
                .await
                .unwrap_err(),
            ModelError::DailyCap
        );
        assert_eq!(
            stub.calls.load(Ordering::SeqCst),
            3,
            "nothing reached the endpoint after the cap"
        );
    });
}

/// APP-222: every source, driven through the real client against the stub,
/// is exactly one `model.call` line with its source, outcome `ok`, the
/// reply's tokens and the member's ids, and no line carries the prompt (a
/// unique marker in the system and user text appears nowhere).
#[test]
fn each_source_logs_one_model_call_with_its_tokens_and_never_the_prompt() {
    static CAP: model::DailyCap = model::DailyCap::new(100);
    static MEMBERS: model::MemberDailyCap = model::MemberDailyCap::new(100);
    const MARKER: &str = "prompt-marker-7c41";
    let lines = crate::config::logs::testing::Lines::default();
    let caller = model::test_caller();
    tracing::subscriber::with_default(lines.subscriber(), || {
        runtime().block_on(async {
            let (endpoint, stub) = stub_server(Vec::new()).await;
            let client = Anthropic::new("sk-ant-synthetic-test-key", &endpoint)
                .unwrap()
                .with_daily_cap(&CAP)
                .with_member_daily_cap(&MEMBERS);
            for source in model::Source::ALL {
                let request = ModelRequest {
                    model: "stub-model".into(),
                    system: format!("system {MARKER}"),
                    user: format!("a member asks {MARKER} about {}", source.as_str()),
                    max_tokens: 10,
                    budget: std::time::Duration::from_secs(20),
                    caller: caller.clone(),
                    source,
                };
                client.complete(&request).await.unwrap();
            }
            assert_eq!(stub.calls.load(Ordering::SeqCst), model::Source::ALL.len());
        });
    });
    let text = lines.text();
    assert!(!text.contains(MARKER), "no prompt text is logged: {text}");
    let calls = lines.events("model.call");
    let sources: Vec<&str> = calls
        .iter()
        .map(|l| l["source"].as_str().unwrap())
        .collect();
    assert_eq!(
        sources,
        [
            "canvas",
            "ask",
            "shape",
            "folder",
            "action",
            "customizer",
            "mcp",
            "slack"
        ]
    );
    for line in &calls {
        assert_eq!(line["outcome"], "ok", "{line}");
        assert_eq!(line["input_tokens"], 5, "{line}");
        assert_eq!(line["output_tokens"], 7, "{line}");
        assert_eq!(line["model"], "stub-model");
        assert_eq!(line["principal"].as_str(), caller.principal());
        assert_eq!(line["organization"].as_str(), caller.organization());
        assert!(line["latency_ms"].is_u64());
        assert!(line.get("reason").is_none());
    }
    assert!(lines.events("model.call_failed").is_empty());
}

/// APP-222: a failed attempt is one `model.call_failed` line with the
/// provider status and the error class, and a call whose attempts all fail
/// ends in one `model.call` line, outcome `failed`.
#[test]
fn a_failed_attempt_logs_the_provider_status_and_its_class() {
    let lines = crate::config::logs::testing::Lines::default();
    let request = |budget_ms: u64| ModelRequest {
        model: "stub-model".into(),
        system: "s".into(),
        user: "u".into(),
        max_tokens: 10,
        budget: std::time::Duration::from_millis(budget_ms),
        caller: model::test_caller(),
        source: model::Source::Ask,
    };
    tracing::subscriber::with_default(lines.subscriber(), || {
        runtime().block_on(async {
            // A 503, then the retry answers.
            let (endpoint, _) = stub_server(vec![503, 200]).await;
            let client = Anthropic::new("sk-ant-synthetic-test-key", &endpoint).unwrap();
            client.complete(&request(20_000)).await.unwrap();
            // A 400 is not retried: the call fails.
            let (endpoint, _) = stub_server(vec![400]).await;
            let client = Anthropic::new("sk-ant-synthetic-test-key", &endpoint).unwrap();
            assert_eq!(
                client.complete(&request(20_000)).await.unwrap_err(),
                ModelError::Refused
            );
            // Nothing listens: a transport failure, then no time to retry.
            let client = Anthropic::new(
                "sk-ant-synthetic-test-key",
                "http://127.0.0.1:9/v1/messages",
            )
            .unwrap();
            assert!(client.complete(&request(200)).await.is_err());
        });
    });
    let failed = lines.events("model.call_failed");
    let seen: Vec<(Option<u64>, &str)> = failed
        .iter()
        .map(|l| (l["status"].as_u64(), l["class"].as_str().unwrap()))
        .collect();
    assert_eq!(
        seen,
        [
            (Some(503), "status"),
            (Some(400), "status"),
            (None, "transport")
        ],
        "{}",
        lines.text()
    );
    assert!(failed
        .iter()
        .all(|l| l["source"] == "ask" && l["level"] == "WARN"));
    let outcomes: Vec<String> = lines
        .events("model.call")
        .iter()
        .map(|l| l["outcome"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(outcomes, ["ok", "failed", "failed"]);
}

/// APP-222: every product model call names a member. The closed list of
/// [`model::Caller::System`] reasons in product code is empty: any
/// `Caller::System` outside `composer/model.rs` (where it is defined and
/// unit-tested) must add its reason here, in review.
#[test]
fn no_product_model_call_is_a_system_call() {
    const PRODUCT_SYSTEM_REASONS: [&str; 0] = [];
    fn walk(dir: &std::path::Path, files: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, files);
            } else if path.extension().is_some_and(|e| e == "rs") {
                files.push(path);
            }
        }
    }
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    walk(&src, &mut files);
    assert!(files.len() > 100, "the whole source tree is read");
    let named = system_reasons(&files, &src.join("composer/model.rs"));
    assert_eq!(
        named, PRODUCT_SYSTEM_REASONS,
        "system callers in product code"
    );
    // The scan sees what it looks for: model.rs's own unit test names one.
    assert_eq!(system_reasons(&files, &src.join("none.rs")), ["test"]);
}
/// Every system caller's reason written in the code (comment lines aside)
/// of `files` but `except`; a spelling other than `{ reason: "…" }` on the
/// same line fails the scan rather than hide.
fn system_reasons(files: &[std::path::PathBuf], except: &std::path::Path) -> Vec<String> {
    let needle = ["Caller", "::System"].concat();
    let mut reasons = Vec::new();
    for file in files.iter().filter(|f| f.as_path() != except) {
        let text = std::fs::read_to_string(file).unwrap();
        for line in text.lines().filter(|l| !l.trim_start().starts_with("//")) {
            let mut rest = line;
            while let Some(at) = rest.find(&needle) {
                rest = &rest[at + needle.len()..];
                let reason = rest
                    .trim_start()
                    .strip_prefix('{')
                    .map(str::trim_start)
                    .and_then(|a| a.strip_prefix("reason:"))
                    .map(str::trim_start)
                    .and_then(|a| a.strip_prefix('"'))
                    .and_then(|a| a.split_once('"'))
                    .map(|(reason, _)| reason.to_owned())
                    .unwrap_or_else(|| {
                        panic!("{}: a system caller the scan cannot read", file.display())
                    });
                reasons.push(reason);
            }
        }
    }
    reasons
}

// --- The route without a store: the refusal order and the composition ---

struct NoPages;
impl Pages for NoPages {
    fn invite(&self, _: &InviteView) -> Response {
        StatusCode::OK.into_response()
    }
    fn signin(&self, _: &SigninView) -> Response {
        StatusCode::OK.into_response()
    }
    fn pending(&self, _: &PendingView) -> Response {
        StatusCode::OK.into_response()
    }
    fn denied(&self, _: &DeniedView) -> Response {
        StatusCode::OK.into_response()
    }
    fn workspace(&self, _: &WorkspaceView) -> Response {
        StatusCode::OK.into_response()
    }
}

fn app_without_store(composer: Composer) -> Router {
    let auth = Arc::new(Auth::new(None, None, Arc::new(NoPages)).unwrap());
    http::uniform_with(
        Router::new(),
        routes::PATH,
        routes::router(Arc::new(routes::Compose::new(auth, composer))),
    )
}

async fn send(
    app: &Router,
    method: &str,
    uri: &str,
    headers: &[(&str, &str)],
    body: Vec<u8>,
) -> (StatusCode, HeaderMap, Vec<u8>) {
    let mut request = Request::builder().method(method).uri(uri);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::from(body)).unwrap())
        .await
        .unwrap();
    let (parts, body) = response.into_parts();
    let bytes = to_bytes(body, 1 << 20).await.unwrap().to_vec();
    (parts.status, parts.headers, bytes)
}

#[test]
fn the_route_refuses_in_order_and_composes_under_the_uniform_404() {
    runtime().block_on(async {
        let script = Script::new(vec![]);
        let app = app_without_store(composer(&script));
        let same = [
            ("sec-fetch-site", "same-origin"),
            ("content-type", "application/json"),
        ];
        let body = br#"{"intent":"show spend by vendor"}"#.to_vec();
        // Fetch metadata first: a cross-site POST is 403 before anything else.
        let (status, headers, bytes) = send(
            &app,
            "POST",
            "/v1/compose",
            &[("sec-fetch-site", "cross-site")],
            body.clone(),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(headers["content-type"], "application/problem+json");
        assert_eq!(bytes, br#"{"code":"cross_site","status":403}"#);
        // Then the session (review M1: before the body is read, so an
        // anonymous oversized or stalled body costs nothing): anonymous is
        // the uniform 404, identical to an unknown path and to a wrong
        // method, with no Allow header.
        let (status, _, oversized) = send(
            &app,
            "POST",
            "/v1/compose",
            &same,
            vec![b'x'; routes::COMPOSE_BODY_LIMIT + 1],
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let stalled = tokio::time::timeout(std::time::Duration::from_secs(1), async {
            let mut request = Request::builder().method("POST").uri("/v1/compose");
            for (name, value) in &same {
                request = request.header(*name, *value);
            }
            app.clone()
                .oneshot(request.body(Body::from_stream(Stalled)).unwrap())
                .await
                .unwrap()
                .status()
        })
        .await
        .expect("an anonymous stalled body is refused without waiting on it");
        assert_eq!(stalled, StatusCode::NOT_FOUND);
        let (status, headers, anonymous) =
            send(&app, "POST", "/v1/compose", &same, body.clone()).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(headers.get("allow").is_none());
        assert_eq!(headers["cache-control"], "no-store");
        let (status, headers, wrong_method) =
            send(&app, "GET", "/v1/compose", &same, Vec::new()).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(headers.get("allow").is_none());
        let (status, _, unknown) = send(&app, "POST", "/v1/elsewhere", &same, body.clone()).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(anonymous, wrong_method);
        assert_eq!(anonymous, unknown);
        assert_eq!(anonymous, oversized);
        // A stale cookie without a store is the same 404.
        let (status, _, stale) = send(
            &app,
            "POST",
            "/v1/compose",
            &[same[0], same[1], ("cookie", "__Host-genui_session=abc")],
            body,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(anonymous, stale);
        // Nothing reached the model.
        assert!(script.requests().is_empty());
        // The deadline the composition applies to this route is the composer's.
        assert_eq!(http::COMPOSE_DEADLINE, COMPOSE_DEADLINE);
        assert!(COMPOSE_DEADLINE > http::HANDLER_DEADLINE);
    });
}

#[test]
fn the_body_is_one_intent_of_bounded_shape() {
    let intent = |text: &str| routes::body_intent(text.as_bytes());
    assert_eq!(
        intent(r#"{"intent":"show spend"}"#),
        Some("show spend".into())
    );
    assert_eq!(intent(r#"{"intent":"show spend","extra":1}"#), None);
    assert_eq!(intent(r#"{"intent":"ab"}"#), None);
    assert_eq!(intent(r#"{"intent":1}"#), None);
    assert_eq!(intent(r#"["show spend"]"#), None);
    assert_eq!(intent(""), None);
    // APP-101: a pinned app or "build something new", never both.
    let request = |text: &str| routes::body_request(text.as_bytes());
    let app = "00000000-0000-4000-8000-000000001001";
    assert_eq!(
        request(&format!(r#"{{"intent":"over $200","app_id":"{app}"}}"#)),
        Some(("over $200".into(), routes::Pin::App(app.into())))
    );
    assert_eq!(
        request(r#"{"intent":"a PTO tracker","generate":true}"#),
        Some(("a PTO tracker".into(), routes::Pin::Generate))
    );
    assert_eq!(
        request(r#"{"intent":"x y z"}"#),
        Some(("x y z".into(), routes::Pin::Chooser))
    );
    assert_eq!(
        request(r#"{"intent":"Track new equipment","template_id":"equipment-requests"}"#),
        Some((
            "Track new equipment".into(),
            routes::Pin::Template("equipment-requests".into())
        ))
    );
    for refused in [
        format!(r#"{{"intent":"over $200","app_id":"{app}","generate":true}}"#),
        r#"{"intent":"over $200","app_id":"not-a-uuid"}"#.to_owned(),
        r#"{"intent":"over $200","generate":false}"#.to_owned(),
        r#"{"intent":"over $200","app_id":null}"#.to_owned(),
        r#"{"intent":"some app","template_id":"unknown"}"#.to_owned(),
        r#"{"intent":"some app","template_id":"reading-list","generate":true}"#.to_owned(),
        r#"{"intent":"some app","template_id":"reading-list","definition":{}}"#.to_owned(),
    ] {
        assert_eq!(request(&refused), None, "{refused}");
    }
}

#[test]
fn the_body_read_is_bounded_in_size_and_time() {
    runtime().block_on(async {
        let short = std::time::Duration::from_millis(50);
        assert_eq!(
            routes::read_body(Body::from_stream(Stalled), short).await,
            Err(routes::BodyRefused::Stalled)
        );
        assert_eq!(
            routes::read_body(
                Body::from(vec![b'x'; routes::COMPOSE_BODY_LIMIT + 1]),
                short
            )
            .await,
            Err(routes::BodyRefused::TooLarge)
        );
        assert_eq!(
            routes::read_body(Body::from(r#"{"intent":"abc"}"#), short)
                .await
                .unwrap(),
            r#"{"intent":"abc"}"#
        );
        assert!(http::HANDLER_DEADLINE < COMPOSE_DEADLINE);
    });
}

#[test]
fn the_budgets_fit_the_route_deadline_and_an_attempt_needs_room() {
    // Review M5: the router, every generation attempt and the storage reserve
    // fit the route; no attempt is cut between publish and save.
    assert!(
        ROUTER_BUDGET + GENERATION_BUDGET * (MAX_GENERATION_ATTEMPTS as u32) + STORAGE_RESERVE
            <= COMPOSE_DEADLINE
    );
    assert!(MIN_GENERATION_ATTEMPT <= GENERATION_BUDGET);
    let now = tokio::time::Instant::now();
    let seconds = |n: u64| now + std::time::Duration::from_secs(n);
    assert_eq!(attempt_budget(now, seconds(120)), Some(GENERATION_BUDGET));
    assert_eq!(
        attempt_budget(now, seconds(20)),
        Some(std::time::Duration::from_secs(10)),
        "cut to what remains before the reserve"
    );
    assert_eq!(
        attempt_budget(now, seconds(14)),
        None,
        "less than one attempt"
    );
    assert_eq!(attempt_budget(now, seconds(10)), None);
    assert_eq!(attempt_budget(seconds(1), now), None, "past the deadline");
    // No room: nothing is called and the failure says so.
    let script = Script::new(vec![Ok("unused".into())]);
    let outcome = runtime().block_on(composer(&script).generate(
        "abc",
        &sources(SPEND),
        ORG,
        APP,
        tokio::time::Instant::now() + std::time::Duration::from_secs(12),
        &crate::composer::model::test_caller(),
        crate::composer::model::Source::Canvas,
    ));
    assert_eq!(outcome.unwrap_err(), GenerationFailure::OutOfTime);
    assert!(script.requests().is_empty());
}

#[test]
fn the_instant_matcher_routes_before_the_model_in_every_organization() {
    let library = [
        library_app(NORTHSTAR, "00000000-0000-4000-8000-000000000065"),
        library_app(SPEND, "00000000-0000-4000-8000-0000000000c9"),
    ];
    let demo = "00000000-0000-4000-8000-00000000000d";
    // The environment value: lowercase UUIDs only.
    assert_eq!(
        demo_organizations(&format!(" {demo}, not-a-uuid,{},", demo.to_uppercase())),
        [demo.to_owned()].into_iter().collect()
    );
    assert!(demo_organizations("").is_empty());
    let disabled = Composer::new(None, "r", "g").with_demo_organizations([demo.to_owned()]);
    assert!(!disabled.enabled());
    assert!(!disabled.demo_for(ORG));
    // The matcher runs everywhere, so the route is available without a key.
    assert!(disabled.available_for(ORG) && disabled.available_for(demo));
    assert!(!Composer::new(None, "r", "g")
        .with_matcher(false)
        .available_for(ORG));
    runtime().block_on(async {
        // A title match is a confident pick with no model at all...
        assert_eq!(
            disabled
                .route(
                    "spend review",
                    &library,
                    None,
                    &crate::composer::model::test_caller(),
                    crate::composer::model::Source::Canvas
                )
                .await,
            Ok((Decision::Retrieve { index: 1 }, "matched"))
        );
        // ...never the excluded authoring app...
        assert_eq!(
            disabled
                .route(
                    "spend review",
                    &library,
                    Some("00000000-0000-4000-8000-0000000000c9"),
                    &crate::composer::model::test_caller(),
                    crate::composer::model::Source::Canvas,
                )
                .await,
            Err(ModelError::Unavailable)
        );
        // ...and no hit needs the model.
        assert_eq!(
            disabled
                .route(
                    "zzz qqq",
                    &library,
                    None,
                    &crate::composer::model::test_caller(),
                    crate::composer::model::Source::Canvas
                )
                .await,
            Err(ModelError::Unavailable)
        );
        let reply =
            r#"{"choice":"00000000-0000-4000-8000-000000000065","confidence":"high","reason":"x"}"#;
        let script = Script::new(vec![Ok(reply.into()), Ok(reply.into())]);
        let with_model = composer(&script);
        assert_eq!(
            with_model
                .route(
                    "spend review",
                    &library,
                    None,
                    &crate::composer::model::test_caller(),
                    crate::composer::model::Source::Canvas
                )
                .await,
            Ok((Decision::Retrieve { index: 1 }, "matched"))
        );
        assert!(script.requests().is_empty(), "no model call for a pick");
        assert_eq!(
            with_model
                .route(
                    "zzz qqq",
                    &library,
                    None,
                    &crate::composer::model::test_caller(),
                    crate::composer::model::Source::Canvas
                )
                .await,
            Ok((Decision::Retrieve { index: 0 }, "high"))
        );
        assert_eq!(script.requests().len(), 1);
        // Turned off: the model decides, as before APP-101.
        assert_eq!(
            with_model
                .clone()
                .with_matcher(false)
                .route(
                    "spend review",
                    &library,
                    None,
                    &crate::composer::model::test_caller(),
                    crate::composer::model::Source::Canvas
                )
                .await,
            Ok((Decision::Retrieve { index: 0 }, "high"))
        );
        assert_eq!(script.requests().len(), 2);
    });
}

/// APP-207: which of ADR-020 §10's acceptance features a generated
/// participation definition carries, whatever its ids: `(feature, present)`.
fn participation_features(content: &Value) -> Vec<(&'static str, bool)> {
    let list = |key: &str| content[key].as_array().cloned().unwrap_or_default();
    let schemas = list("record_schemas");
    let commands = list("commands");
    let views = list("views");
    let records_input = |id: &Value| {
        list("inputs")
            .iter()
            .any(|input| input["id"] == *id && input["kind"] == "records")
    };
    let keyed_by_reference = schemas.iter().any(|schema| {
        schema["visibility"] == "own"
            && schema["one_per_creator"].as_array().is_some_and(|keys| {
                keys.iter().all(|key| {
                    schema["fields"].as_array().unwrap().iter().any(|field| {
                        field["id"] == *key
                            && field["value_type"]["type"] == "reference"
                            && records_input(&field["value_type"]["target_input"])
                    })
                })
            })
    });
    let guards = |command: &Value| command["requires"].as_array().cloned().unwrap_or_default();
    let via_and_now = commands.iter().any(|command| {
        let guards = guards(command);
        guards.iter().any(|guard| guard.get("via").is_some())
            && guards.iter().any(|guard| guard["value"]["type"] == "now")
    });
    let stamped = |operation: &str| {
        commands.iter().any(|command| {
            command["operation"] == operation
                && command["reviewer_only"] == true
                && command["set_now"]
                    .as_array()
                    .is_some_and(|ids| !ids.is_empty())
                && command["transitions"] == json!([])
        })
    };
    let countdown = views.iter().any(|view| view["kind"] == "countdown");
    let ranking = views.iter().any(|view| {
        view["kind"] == "record_ranking"
            && view["records"]["group_by"] == "creator"
            && view["records"]["measure"]["op"] == "matches"
    });
    vec![
        (
            "own list keyed by a reference to a records input",
            keyed_by_reference,
        ),
        ("requires with via and now", via_and_now),
        ("set_now on a reviewer-only create", stamped("create")),
        (
            "set_now on a reviewer-only update (reopen)",
            stamped("update"),
        ),
        ("countdown", countdown),
        ("ranking by creator with matches", ranking),
    ]
}

/// A one-shot smoke against the real endpoint. Ignored: it runs only when
/// `app/scripts/composer_smoke.sh` exports `ANTHROPIC_API_KEY` into this
/// process from the repository's gitignored `.env` (the Haiku model for
/// both steps); it prints decisions, codes, counts and durations, and
/// (APP-207) the admitted definition the acceptance sentence produced: that
/// sentence and its output are synthetic.
#[test]
#[ignore = "calls the real model; run through app/scripts/composer_smoke.sh with a key in the environment"]
fn real_model_smoke() {
    let composer = Composer::from_env();
    assert!(composer.enabled(), "no usable key in the environment");
    eprintln!(
        "smoke: router={} generation={}",
        composer.router_model(),
        composer.generation_model()
    );
    runtime().block_on(async {
        // APP-207 (ADR-020 §10): the acceptance sentence, first, so that it
        // is recorded whatever the later steps do; judged at the end.
        let started = std::time::Instant::now();
        let participation = composer
            .generate(prompt::plain_words::QUIZ, &[], ORG, APP, far(), &crate::composer::model::test_caller(), crate::composer::model::Source::Canvas)
            .await;
        let features = match &participation {
            Ok(generated) => {
                let content = admission::decode(&generated.planned.admitted.canonical).unwrap();
                eprintln!(
                    "smoke: participation refused={:?} views={} digest={} in {} ms",
                    generated.refused,
                    generated.planned.admitted.view_count,
                    generated.planned.admitted.digest,
                    started.elapsed().as_millis()
                );
                eprintln!("smoke: participation content={content}");
                let features = participation_features(&content);
                for (feature, present) in &features {
                    eprintln!("smoke: participation feature {feature}: {present}");
                }
                features
            }
            Err(failure) => {
                eprintln!(
                    "smoke: participation failed {failure:?} in {} ms",
                    started.elapsed().as_millis()
                );
                Vec::new()
            }
        };

        let library = [
            library_app(NORTHSTAR, "00000000-0000-4000-8000-000000000065"),
            library_app(SPEND, "00000000-0000-4000-8000-0000000000c9"),
        ];
        let started = std::time::Instant::now();
        let routed = composer
            .route(
                "Review expenses over $200 and record a decision on each",
                &library,
                None,
                &crate::composer::model::test_caller(), crate::composer::model::Source::Canvas,
            )
            .await;
        eprintln!("smoke: routed={routed:?} in {} ms", started.elapsed().as_millis());
        let started = std::time::Instant::now();
        let routed = composer
            .route(
                "Which destinations receive the most bytes each minute?",
                &library,
                None,
                &crate::composer::model::test_caller(), crate::composer::model::Source::Canvas,
            )
            .await;
        eprintln!("smoke: routed={routed:?} in {} ms", started.elapsed().as_millis());
        let started = std::time::Instant::now();
        let generated = composer
            .generate(
                "A traffic review: total bytes, bytes per destination sorted descending, and a minute timeline",
                &sources(NORTHSTAR),
                ORG,
                APP,
                far(),
                &crate::composer::model::test_caller(), crate::composer::model::Source::Canvas,
            )
            .await;
        match &generated {
            Ok(generated) => eprintln!(
                "smoke: generated origin={} title_chars={} views={} digest={} refused={:?} in {} ms",
                generated.planned.origin.as_str(),
                generated.planned.title.chars().count(),
                generated.planned.admitted.view_count,
                generated.planned.admitted.digest,
                generated.refused,
                started.elapsed().as_millis()
            ),
            Err(failure) => eprintln!(
                "smoke: generation failed {failure:?} in {} ms",
                started.elapsed().as_millis()
            ),
        }
        assert!(generated.is_ok(), "generation did not produce an admitted definition");

        // APP-135: the default empty workspace must not turn a simple list
        // into an approval workflow merely by copying the time-off example.
        // No persistence: only the admitted definition and counts are read.
        let started = std::time::Instant::now();
        let generated = composer.generate(
            "Create a book club reading list", &[], ORG, APP, far(), &crate::composer::model::test_caller(), crate::composer::model::Source::Canvas,
        ).await.expect("a clean workspace reading list must be admitted");
        let content = admission::decode(&generated.planned.admitted.canonical).unwrap();
        let inputs = content["inputs"].as_array().unwrap();
        let views = content["views"].as_array().unwrap();
        let commands = content["commands"].as_array().unwrap();
        let transitions: usize = commands.iter().map(|command| command["transitions"].as_array().unwrap().len()).sum();
        eprintln!(
            "smoke: clean-list inputs={} views={} commands={} transitions={} refusals={} in {} ms",
            inputs.len(), views.len(), commands.len(), transitions,
            generated.refused.len(), started.elapsed().as_millis()
        );
        assert!(!inputs.is_empty() && inputs.iter().all(|input| input["kind"] == "records"));
        assert!(views.iter().all(|view| view.get("query").is_none()));
        assert!(commands.iter().any(|command| command["operation"] == "create"));
        assert_eq!(transitions, 0, "a reading list did not request a decision workflow");
        for command in commands {
            let id = command["id"].as_str().unwrap();
            assert!(!["approv", "reject", "decid"].iter().any(|word| id.contains(word)), "no approval command on a plain list");
        }
        for input in inputs {
            for field in input["fields"].as_array().unwrap() {
                if let Some(values) = field["value_type"]["values"].as_array() {
                    assert!(values.iter().all(|value| !["submitted", "approved", "rejected"].iter().any(|state| value == state)), "no approval states on a plain list");
                }
            }
        }
        assert!(participation.is_ok(), "the acceptance sentence produced no admitted definition");
        let missing: Vec<&str> = features.iter().filter(|(_, present)| !present).map(|(feature, _)| *feature).collect();
        assert!(missing.is_empty(), "the acceptance sentence missed {missing:?}");
    });
}

/// APP-098 DS-03: with no model, a near tie answers the matcher's nearest
/// candidate only where the demo switch is on; elsewhere it is refused.
#[test]
fn ds03_nearest_without_a_model_needs_the_demo_switch() {
    let library = [
        library_app(SPEND, "00000000-0000-4000-8000-0000000000d1"),
        library_app(SPEND, "00000000-0000-4000-8000-0000000000d2"),
    ];
    let disabled = Composer::new(None, "r", "g");
    runtime().block_on(async {
        // Two identical titles: a near tie the matcher cannot settle.
        assert_eq!(
            disabled
                .route_for(
                    "spend review",
                    &library,
                    None,
                    false,
                    &crate::composer::model::test_caller(),
                    crate::composer::model::Source::Canvas
                )
                .await,
            Err(ModelError::Unavailable),
            "switch off: no nearest answer"
        );
        assert_eq!(
            disabled
                .route(
                    "spend review",
                    &library,
                    None,
                    &crate::composer::model::test_caller(),
                    crate::composer::model::Source::Canvas
                )
                .await,
            Err(ModelError::Unavailable),
            "route is the switch-off case"
        );
        assert_eq!(
            disabled
                .route_for(
                    "spend review",
                    &library,
                    None,
                    true,
                    &crate::composer::model::test_caller(),
                    crate::composer::model::Source::Canvas
                )
                .await,
            Ok((Decision::Retrieve { index: 0 }, "nearest")),
            "switch on: the nearest candidate, labeled retrieved"
        );
    });
}
