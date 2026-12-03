//! The closed, typed tool set of `POST /v1/mcp` (APP-099). Every tool acts as
//! the token's member with the member's `TrustedRequest` and calls the same
//! code the canvas routes call; a token never exceeds the member's rights:
//!
//! APP-045 (design D13, R12, SR4): every tool sits inside exactly one of the
//! five assistant boundaries ([`Boundary`], [`boundary_of`]): compose, set
//! parameters, query, explain, propose a command. No tool publishes, changes
//! policy or grants a permission (`forma_share` left the set: sharing is the
//! member's own act on the canvas). A query hands the agent identifiers, the
//! receipt id and a count, never rows; a proposed command is written only
//! after the member submits it from the member's own session
//! ([`drafts`]), so neither an agent nor an instruction injected into a cell,
//! header or note it read can write, grant or publish anything.
//!
//! - `forma_list_apps`: `Workspace::composer_context` (the library apps the
//!   member may instantiate, with the record fields a draft may set) and
//!   `Data::openable_works` (the member's saved and shared work).
//! - `forma_run_view`: `Data::work_outline` and the JSON query route's
//!   [`crate::query::routes::run_released`]: authorization, the engine, the
//!   contract-checked receipt and the release; the agent gets the receipt id,
//!   the row count and the column names, never a row (APP-045).
//! - `forma_compose_app`: the composer route's
//!   [`crate::composer::routes::compose_for`] under the same per-member limit
//!   (seam noted in APP-099: the route-level function, never `plan.rs`);
//!   `app.placed` reaches the member's open canvas.
//! - `forma_draft_record` / `forma_draft_decision`: the action path's
//!   [`crate::actions::resolve::resolve`] (which ends in
//!   `Data::dry_run_command`), fed by the agent's structured arguments
//!   instead of the router model's parse; values are typed under the
//!   published schema (I5). The result is a held draft, not a write.
//! - `forma_commit`: the held draft the member submitted (APP-045; an
//!   unsubmitted one is `awaiting_submission`, nothing written) through the
//!   command route's
//!   [`crate::commands::routes::commit`] with its server-minted key
//!   (I4), then each resolved approver by the standing judged again after
//!   the commit (APP-206, `Workspace::approver_standing`): the share route's
//!   `Workspace::share_work` for a `shareable` one only, a note for a
//!   reviewer (who already sees the record) or anyone else;
//!   `record.committed` updates the teammates' canvases live.
//! - `forma_list_pending`: the records the member may decide now
//!   (`Data::list_records` over the member's writable works), each by id,
//!   version, an identifier line (app title, typed amounts, version:
//!   `actions::resolve::agent_label`), status and filer; no field values and
//!   no record text (APP-045 D-045-3). `forma_draft_decision` names its
//!   target by the same line.
//!
//! Every denial is the same tool error (`not_found`, "Not found."): a foreign
//! organization's app id, another member's work and a nonexistent id are
//! indistinguishable. Arguments outside a tool's schema are refused before
//! any storage call (`invalid_arguments`).
use super::{drafts, scope, Mcp};
use crate::{
    actions::{
        prompt::{self, CatalogApp},
        resolve::{self, Draft, Refusal, Resolution},
        Kind, Parsed,
    },
    composer::{self, routes::Refused},
    demo, directory, events,
    query::{
        routes::{run_released, ViewRefusal},
        Failure, QueryError,
    },
    storage::{self, AgentCaller, ApproverStanding, CommandResult, Stores},
};
use serde_json::{json, Map, Value};
use std::time::Instant;

pub const LIST_APPS: &str = "forma_list_apps";
pub const RUN_VIEW: &str = "forma_run_view";
pub const COMPOSE_APP: &str = "forma_compose_app";
pub const DRAFT_RECORD: &str = "forma_draft_record";
pub const DRAFT_DECISION: &str = "forma_draft_decision";
pub const COMMIT: &str = "forma_commit";
pub const LIST_PENDING: &str = "forma_list_pending";
/// APP-108: folders (the member-facing noun of a box).
pub const LIST_FOLDERS: &str = "forma_list_folders";
pub const FOLDER_FORMATION: &str = "forma_folder_formation";
pub const FOLDER_BRIEF: &str = "forma_folder_brief";
/// The closed tool set (APP-099, APP-108; APP-045 removed `forma_share`),
/// and nothing else.
pub const NAMES: [&str; 10] = [
    LIST_APPS,
    RUN_VIEW,
    COMPOSE_APP,
    DRAFT_RECORD,
    DRAFT_DECISION,
    COMMIT,
    LIST_PENDING,
    LIST_FOLDERS,
    FOLDER_FORMATION,
    FOLDER_BRIEF,
];

/// APP-045: the five assistant boundaries of design D13 (R12, SR4).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Boundary {
    /// Propose or adapt a typed definition through admission.
    Compose,
    /// Set a view's declared parameters (no tool yet: APP-045 Log).
    SetParameters,
    /// Identifiers, a receipt id and a count; never a row.
    Query,
    /// Prose over governed results and their receipts.
    Explain,
    /// A held command the member submits; the only path to a record write.
    ProposeCommand,
}
impl Boundary {
    pub const ALL: [Boundary; 5] = [
        Boundary::Compose,
        Boundary::SetParameters,
        Boundary::Query,
        Boundary::Explain,
        Boundary::ProposeCommand,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Boundary::Compose => "compose",
            Boundary::SetParameters => "set_parameters",
            Boundary::Query => "query",
            Boundary::Explain => "explain",
            Boundary::ProposeCommand => "propose_command",
        }
    }
}

/// The boundary a tool sits in; `None` for any name outside [`NAMES`], which
/// [`call`] refuses before any storage call.
pub fn boundary_of(name: &str) -> Option<Boundary> {
    match name {
        COMPOSE_APP | FOLDER_FORMATION => Some(Boundary::Compose),
        LIST_APPS | RUN_VIEW | LIST_PENDING | LIST_FOLDERS => Some(Boundary::Query),
        FOLDER_BRIEF => Some(Boundary::Explain),
        DRAFT_RECORD | DRAFT_DECISION | COMMIT => Some(Boundary::ProposeCommand),
        _ => None,
    }
}
/// Pending records listed.
const MAX_PENDING: usize = 50;
/// Writable works searched for pending records.
const MAX_PENDING_WORKS: usize = 20;
/// A text argument's bound (hints, names, notes, values).
const MAX_TEXT: usize = 500;

const UUID_SCHEMA: &str =
    "^[0-9a-f]{8}-[0-9a-f]{4}-[47][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$";

fn read_only(title: &str) -> Value {
    json!({"title": title, "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false})
}
fn write(title: &str, idempotent: bool) -> Value {
    json!({"title": title, "readOnlyHint": false, "destructiveHint": false, "idempotentHint": idempotent, "openWorldHint": false})
}

/// `tools/list`: every tool's name, description, closed JSON Schema,
/// annotations and (APP-045) its boundary in `_meta`.
pub fn definitions() -> Vec<Value> {
    let mut all = listed();
    for definition in &mut all {
        let boundary = definition["name"]
            .as_str()
            .and_then(boundary_of)
            .map(Boundary::name);
        definition["_meta"] = json!({"forma/boundary": boundary});
    }
    all
}

fn listed() -> Vec<Value> {
    let uuid = json!({"type": "string", "pattern": UUID_SCHEMA});
    vec![
        json!({
            "name": LIST_APPS,
            "title": "List apps",
            "description": "List the Forma apps this member can use: the library apps they may start (with the record fields a draft may set) and their saved and shared work, with canvas links. Says whether the data is synthetic.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false},
            "annotations": read_only("List apps"),
        }),
        json!({
            "name": RUN_VIEW,
            "title": "Run a view",
            "description": "Run one view of a saved work through Forma's governed query engine. Returns the receipt id that proves where every number came from, the row count and the column names; the rows stay on the member's canvas (open the link) and never reach the agent. Omit `view` for the work's first view.",
            "inputSchema": {"type": "object", "properties": {
                "app_id": uuid, "work_id": uuid,
                "view": {"type": "string", "pattern": "^[a-z][a-z0-9_]{0,63}$"},
                "parameters": {"type": "object", "description": "Optional: window {start, end} as YYYY-MM-DDTHH:MM:SS, destination, filter_epoch."},
            }, "required": ["app_id", "work_id"], "additionalProperties": false},
            "annotations": read_only("Run a view"),
        }),
        json!({
            "name": COMPOSE_APP,
            "title": "Compose an app",
            "description": "Describe an app the team needs; Forma picks it from the admitted library (retrieved), adapts one, or generates a typed definition through admission (generated), saves it for this member and places it on their canvas live. Returns the origin label and the canvas link.",
            "inputSchema": {"type": "object", "properties": {
                "description": {"type": "string", "minLength": 3, "maxLength": 500},
            }, "required": ["description"], "additionalProperties": false},
            "annotations": write("Compose an app", false),
        }),
        json!({
            "name": DRAFT_RECORD,
            "title": "Draft a record",
            "description": "Draft a new record (an expense claim, a time off, purchase, access or discount request, a vendor invoice) in one of the member's record apps. Nothing is written: the values are typed under the app's published schema and checked by storage, and a draft_id is returned. The user then submits or declines it in Forma (Connect an agent, Waiting for you); forma_commit writes it only after the user submitted it. The status is set by the app's workflow.",
            "inputSchema": {"type": "object", "properties": {
                "app_hint": {"type": "string", "minLength": 1, "maxLength": 120, "description": "The app's id or title, e.g. \"Expense claims\"."},
                "values": {"type": "object", "description": "Field id to value, e.g. {\"amount\": \"86.00\", \"merchant\": \"Nobu\", \"category\": \"meals\", \"spent_on\": \"2026-10-29\", \"note\": \"client dinner\"}.",
                    "additionalProperties": {"type": ["string", "number", "boolean"]}},
                "approver_name": {"type": "string", "minLength": 1, "maxLength": 120, "description": "The teammate who approves, by name."},
            }, "required": ["app_hint", "values"], "additionalProperties": false},
            "annotations": write("Draft a record", true),
        }),
        json!({
            "name": DRAFT_DECISION,
            "title": "Draft a decision",
            "description": "Draft approving or rejecting a pending record the member may decide (see forma_list_pending). Approve takes the next approval step the app's declared rules allow (a purchase over $5,000 is approved by the manager first, then finance; access is granted; an approved invoice is paid). Nothing is written; returns a draft_id. The user submits or declines it in Forma (Connect an agent, Waiting for you); forma_commit writes it only after the user submitted it.",
            "inputSchema": {"type": "object", "properties": {
                "target_hint": {"type": "string", "minLength": 1, "maxLength": 120, "description": "The record: its id, or words from it such as \"Nobu dinner\"."},
                "decision": {"type": "string", "enum": ["approve", "reject"]},
                "note": {"type": "string", "maxLength": 200},
            }, "required": ["target_hint", "decision"], "additionalProperties": false},
            "annotations": write("Draft a decision", true),
        }),
        json!({
            "name": COMMIT,
            "title": "Commit a draft",
            "description": "Commit a draft the user submitted in Forma (an unsubmitted draft answers awaiting_submission and writes nothing; a declined one is gone), through Forma's audited command path (one transaction, idempotent, on the audit chain), then reach the resolved approver: a reviewer of the app already sees the record, a teammate the user may share with gets the share, anyone else gets a note. Committing the same draft again returns the same record. Drafts expire after 10 minutes.",
            "inputSchema": {"type": "object", "properties": {
                "draft_id": {"type": "string", "pattern": "^[0-9a-f]{32}$"},
            }, "required": ["draft_id"], "additionalProperties": false},
            "annotations": write("Commit a draft", true),
        }),
        json!({
            "name": LIST_PENDING,
            "title": "List pending decisions",
            "description": "List the records waiting for this member's decision (expense claims, time off, purchase, access and discount requests, vendor invoices), filed by teammates: each by id, version, an identifier line (app title, amounts, version), status and filer, with its canvas link. Record text is not included; the user reads it in Forma.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false},
            "annotations": read_only("List pending decisions"),
        }),
        json!({
            "name": LIST_FOLDERS,
            "title": "List folders",
            "description": "List the member's Forma folders (files, real CSV/XLSX data and the apps built from them): number, name, file count and the files with their types and whether their data is registered.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false},
            "annotations": read_only("List folders"),
        }),
        json!({
            "name": FOLDER_FORMATION,
            "title": "Formation from a folder",
            "description": "Act on one of the member's folders in words: build an app from its data (\"build a metrics app and explain it\") or brief me on it. The folder is its number or name from forma_list_folders. The app is generated from a capped context (file names, each confirmed schema and at most 20 sample rows), admitted, placed on the canvas, and traces back to the folder's files; receipts name the registered revisions. Returns the app link, origin label and the folder provenance.",
            "inputSchema": {"type": "object", "properties": {
                "folder": {"type": "string", "minLength": 1, "maxLength": 60},
                "instruction": {"type": "string", "minLength": 3, "maxLength": 500},
            }, "required": ["folder", "instruction"], "additionalProperties": false},
            "annotations": write("Formation from a folder", false),
        }),
        json!({
            "name": FOLDER_BRIEF,
            "title": "Brief on a folder",
            "description": "The folder's brief: an overview, a paragraph per file and key points; numbers from data files come from governed results with receipts, PDF statements are cited by page.",
            "inputSchema": {"type": "object", "properties": {
                "folder": {"type": "string", "minLength": 1, "maxLength": 60},
            }, "required": ["folder"], "additionalProperties": false},
            "annotations": write("Brief on a folder", false),
        }),
    ]
}

/// A tool's answer: a short text for the model (with the structured
/// document serialized, for clients that read only `content`), the
/// structured document, and whether it is a tool error. `code` is for the
/// log.
#[derive(Debug)]
pub struct Output {
    pub code: &'static str,
    pub text: String,
    pub structured: Value,
    pub is_error: bool,
    /// APP-115: for the access log only, never the agent.
    pub note: Option<Box<LogNote>>,
}
/// What the access log records of a judged resource: its space, its
/// display label, and an app the answer does not name (a refused one).
#[derive(Debug, Default)]
pub struct LogNote {
    pub space: Option<&'static str>,
    pub resource: Option<String>,
    pub app: Option<String>,
}
impl Output {
    fn ok(code: &'static str, summary: String, structured: Value) -> Self {
        Self {
            code,
            text: summary,
            structured,
            is_error: false,
            note: None,
        }
    }
    fn error(code: &'static str, message: &str) -> Self {
        Self {
            code,
            text: message.to_owned(),
            structured: json!({"error": code, "message": message}),
            is_error: true,
            note: None,
        }
    }
    /// APP-115: a scope refusal. The agent sees exactly the uniform denial;
    /// the code (`scope_action`, `scope_space`), the space and the resource
    /// go to the access log.
    pub(crate) fn out_of_scope(
        code: &'static str,
        space: Option<&'static str>,
        app: Option<&str>,
        resource: Option<String>,
    ) -> Self {
        let mut output = Self::not_found();
        output.code = code;
        output.note = Some(Box::new(LogNote {
            space,
            app: app.map(str::to_owned),
            resource: resource.or_else(|| app.and_then(scope::library_title).map(str::to_owned)),
        }));
        output
    }
    /// The scope refusal of an app (`scope_space`).
    fn outside(app: &str, resource: Option<String>) -> Self {
        Self::out_of_scope(
            "scope_space",
            Some(scope::space_of(app)),
            Some(app),
            resource,
        )
    }
    /// The uniform denial.
    fn not_found() -> Self {
        Self::error("not_found", "Not found.")
    }
    fn unavailable() -> Self {
        Self::error(
            "unavailable",
            "Forma is unavailable right now. Nothing was changed.",
        )
    }
    fn invalid(message: &str) -> Self {
        Self::error("invalid_arguments", message)
    }
    /// The `tools/call` result.
    pub fn result(&self) -> Value {
        let text = if self.is_error {
            self.text.clone()
        } else {
            format!(
                "{}\n\n{}",
                self.text,
                serde_json::to_string(&self.structured).unwrap_or_default()
            )
        };
        json!({
            "content": [{"type": "text", "text": text}],
            "structuredContent": self.structured,
            "isError": self.is_error,
        })
    }
}

/// The canvas link of a saved work.
fn link(state: &Mcp, app: &str, work: &str) -> String {
    format!("{}/w/{app}/{work}", state.auth().origin())
}

/// Exactly these argument members, each a member of `allowed`.
fn closed(arguments: &Value, allowed: &[&str]) -> Option<Map<String, Value>> {
    let object = arguments.as_object()?;
    object
        .keys()
        .all(|k| allowed.contains(&k.as_str()))
        .then(|| object.clone())
}
/// A bounded, single-line text argument.
fn text_arg(
    arguments: &Map<String, Value>,
    key: &str,
    max: usize,
) -> Result<Option<String>, Output> {
    match arguments.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => {
            let trimmed = text.trim();
            if trimmed.is_empty()
                || trimmed.chars().count() > max
                || trimmed.chars().any(char::is_control)
            {
                Err(Output::invalid(&format!(
                    "`{key}` must be 1 to {max} characters on one line."
                )))
            } else {
                Ok(Some(trimmed.to_owned()))
            }
        }
        Some(_) => Err(Output::invalid(&format!("`{key}` must be a string."))),
    }
}
fn id_arg(arguments: &Map<String, Value>, key: &str) -> Result<String, Output> {
    arguments
        .get(key)
        .and_then(Value::as_str)
        .filter(|id| storage::valid_identifier(id))
        .map(str::to_owned)
        .ok_or_else(|| Output::invalid(&format!("`{key}` must be a lowercase UUID.")))
}

fn storage_output(error: storage::Error) -> Output {
    match error {
        storage::Error::Denied => Output::not_found(),
        // APP-198: the list moved while the view computed (twice over, after
        // the route's one re-capture): a typed not-ready, never the denial.
        storage::Error::Stale => Output::error(
            "stale",
            "The list changed while this view was computed. Run it again.",
        ),
        _ => Output::unavailable(),
    }
}

/// Runs one tool for the caller (argument checks, then storage).
pub async fn call(state: &Mcp, caller: &AgentCaller, name: &str, arguments: &Value) -> Output {
    let Some(stores) = state.auth().stores.clone() else {
        return Output::not_found();
    };
    // APP-045: a name outside the five boundaries (a publish, policy or
    // grant tool among them) never reaches storage.
    if boundary_of(name).is_none() {
        return Output::not_found();
    }
    if let Err(refused) = in_scope(caller, name, arguments) {
        return refused;
    }
    let result = match name {
        LIST_APPS => list_apps(state, &stores, caller, arguments).await,
        RUN_VIEW => run_view(state, &stores, caller, arguments).await,
        COMPOSE_APP => compose_app(state, &stores, caller, arguments).await,
        DRAFT_RECORD => draft_record(state, &stores, caller, arguments).await,
        DRAFT_DECISION => draft_decision(state, &stores, caller, arguments).await,
        COMMIT => commit(state, &stores, caller, arguments).await,
        LIST_PENDING => list_pending(state, &stores, caller, arguments).await,
        LIST_FOLDERS => list_folders(state, caller, arguments).await,
        FOLDER_FORMATION => folder_formation(state, &stores, caller, arguments).await,
        FOLDER_BRIEF => folder_brief(caller, arguments).await,
        _ => Err(Output::not_found()),
    };
    result.unwrap_or_else(|refusal| refusal)
}

type ToolResult = Result<Output, Output>;

/// APP-115: the scope judgment made before any storage call: the tool's
/// action, then the app or folder its arguments name. A composition's app
/// is known only after it is written, so a token with a narrowed scope may
/// not compose (carried to APP-115 full: judge the matcher's choice first).
fn in_scope(caller: &AgentCaller, name: &str, arguments: &Value) -> Result<(), Output> {
    let action = scope::action_of(name);
    if !scope::allows_action(caller, name) {
        return Err(Output::out_of_scope(
            "scope_action",
            None,
            None,
            Some(format!("action: {action}")),
        ));
    }
    let named_app = arguments
        .get("app_id")
        .and_then(Value::as_str)
        .filter(|id| storage::valid_identifier(id));
    match name {
        RUN_VIEW => match named_app {
            Some(app) if !scope::allows_app(&caller.scope, app) => Err(Output::outside(app, None)),
            _ => Ok(()),
        },
        COMPOSE_APP if !caller.scope.all => Err(Output::out_of_scope(
            "scope_space",
            Some(scope::MINE),
            None,
            Some("a new app".into()),
        )),
        LIST_FOLDERS | FOLDER_FORMATION | FOLDER_BRIEF if !scope::allows_folders(&caller.scope) => {
            Err(Output::out_of_scope(
                "scope_space",
                Some(scope::FOLDERS),
                None,
                Some("Folders".into()),
            ))
        }
        _ => Ok(()),
    }
}

// --- forma_list_apps ---

fn record_fields(app: &CatalogApp) -> Value {
    let Some(create) = app.create_command() else {
        return json!([]);
    };
    let workflow: Vec<&str> = app
        .decide_command()
        .map(|d| d.transitions.iter().map(|(f, _, _)| f.as_str()).collect())
        .unwrap_or_default();
    Value::Array(
        app.fields
            .iter()
            .filter(|(id, _)| create.writable.contains(id) && !workflow.contains(&id.as_str()))
            .map(|(id, spec)| {
                let mut field =
                    json!({"id": id, "type": spec.get("type").cloned().unwrap_or(Value::Null)});
                if let Some(values) = spec.get("values") {
                    field["values"] = values.clone();
                }
                field
            })
            .collect(),
    )
}

async fn list_apps(
    state: &Mcp,
    stores: &Stores,
    caller: &AgentCaller,
    arguments: &Value,
) -> ToolResult {
    closed(arguments, &[]).ok_or_else(|| Output::invalid("This tool takes no arguments."))?;
    let member = &caller.request;
    let context = stores
        .workspace
        .composer_context(member)
        .await
        .map_err(storage_output)?;
    let works = stores
        .data
        .openable_works(member)
        .await
        .map_err(storage_output)?;
    let catalog = prompt::catalog(&context.library);
    // APP-121: the names the member sees (organization labels, then the
    // catalog's display title and address).
    let labels = stores
        .workspace
        .labels(member)
        .await
        .map_err(storage_output)?;
    // APP-115: the listing narrowed to the token's scope.
    let in_scope = |app: &str| scope::allows_app(&caller.scope, app);
    // APP-098 DS-84: a catalog app starts on the catalog's sample data; any
    // other app the member may start (an authoring shell, a saved app) does not.
    let synthetic_catalog = !crate::storage::library_sample_sources().is_empty();
    let library: Vec<Value> = context
        .library
        .iter()
        .filter(|app| in_scope(&app.app))
        .map(|app| {
            let record = catalog.iter().find(|c| c.app == app.app);
            let naming = crate::composer::labels::naming(&labels, &app.app);
            let display = crate::composer::matcher::display_title(&app.definition_digest)
                .unwrap_or_else(|| app.title.clone());
            let (address, aliases) = crate::composer::matcher::command(app)
                .map(|(slug, aliases)| {
                    let (address, aliases, _) =
                        crate::composer::labels::effective(&naming, &slug, &aliases, "");
                    (Some(address), aliases)
                })
                .unwrap_or((None, Vec::new()));
            json!({
                "app_id": app.app,
                "title": naming.name.clone().unwrap_or(display),
                "address": address.map(|a| format!("/{a}")),
                "aliases": aliases.iter().map(|a| format!("/{a}")).collect::<Vec<_>>(),
                "description": naming.description.clone().unwrap_or_else(|| app.description.clone()),
                "files_records": record.is_some_and(|c| c.create_command().is_some()),
                "record_fields": record.map(record_fields).unwrap_or(json!([])),
                "sample_data": synthetic_catalog
                    && crate::composer::matcher::catalog_definition(&app.definition_digest),
            })
        })
        .collect();
    let library_apps: Vec<&str> = context.library.iter().map(|a| a.app.as_str()).collect();
    let works: Vec<Value> = works
        .iter()
        .filter(|w| in_scope(&w.app))
        .map(|w| {
            json!({
                "app_id": w.app, "work_id": w.work, "title": w.title,
                "origin": if library_apps.contains(&w.app.as_str()) { "library" } else { "workspace" },
                "can_write": w.can_write,
                "link": link(state, &w.app, &w.work),
            })
        })
        .collect();
    // DS-80: the synthetic-data sentence, demo organization only. Elsewhere
    // (APP-098 DS-84) the library's sample data is still named.
    let synthetic = demo::is_demo_org(member.organization());
    let summary = format!(
        "{} library app(s) you can start and {} saved or shared work(s).{}",
        library.len(),
        works.len(),
        if synthetic {
            " The data is synthetic."
        } else if library.iter().any(|entry| entry["sample_data"] == true) {
            " Library apps marked sample_data start on sample data."
        } else {
            ""
        }
    );
    Ok(Output::ok(
        "ok",
        summary,
        json!({"library": library, "works": works, "synthetic": synthetic}),
    ))
}

// --- forma_run_view ---

fn engine_output(error: &QueryError) -> Output {
    match error {
        QueryError::Busy | QueryError::Failed(Failure::QueueExpired) => {
            Output::error("busy", "The query engine is busy. Try again in a moment.")
        }
        QueryError::NarrowTheQuery
        | QueryError::Failed(Failure::Deadline)
        | QueryError::Failed(Failure::Killed) => Output::error(
            "narrow_the_query",
            "The query is too large for its budget; narrow the window.",
        ),
        // APP-021: the two conditions of the data say what they are.
        QueryError::Refused(code) => match crate::query::worker::refused_problem(code) {
            "unknown_value_in_aggregate" => Output::error(
                "unknown_value_in_aggregate",
                "The view adds up a value that is empty in the data. No number is shown.",
            ),
            "ratio_zero_denominator" => Output::error(
                "ratio_zero_denominator",
                "The view would divide by zero. No number is shown.",
            ),
            _ => Output::error("query_refused", "The view could not be run."),
        },
        QueryError::SourceUnavailable => Output::error(
            "source_unavailable",
            "The view's data source is unavailable right now.",
        ),
        QueryError::Failed(_) => {
            Output::error("query_failed", "The view could not be run right now.")
        }
    }
}

async fn run_view(
    state: &Mcp,
    stores: &Stores,
    caller: &AgentCaller,
    arguments: &Value,
) -> ToolResult {
    let arguments = closed(arguments, &["app_id", "work_id", "view", "parameters"])
        .ok_or_else(|| Output::invalid("Allowed arguments: app_id, work_id, view, parameters."))?;
    let app = id_arg(&arguments, "app_id")?;
    let work = id_arg(&arguments, "work_id")?;
    let view = match arguments.get("view") {
        None | Some(Value::Null) => None,
        Some(Value::String(v)) if storage::valid_local_id(v) => Some(v.clone()),
        Some(_) => return Err(Output::invalid("`view` must be a view id.")),
    };
    let parameters = match arguments.get("parameters") {
        None | Some(Value::Null) => json!({}),
        Some(value) => value.clone(),
    };
    if storage::parse_parameters(&parameters).is_none() {
        return Err(Output::invalid(
            "`parameters` may hold window {start, end} (YYYY-MM-DDTHH:MM:SS), destination and filter_epoch only.",
        ));
    }
    let member = &caller.request;
    let outline = stores
        .data
        .work_outline(member, &app, &work)
        .await
        .map_err(storage_output)?;
    let chosen = match &view {
        Some(id) => outline.views.iter().find(|v| &v.id == id),
        None => outline.views.first(),
    }
    .ok_or_else(Output::not_found)?;
    let document = run_released(
        &state.work,
        member,
        &app,
        &work,
        &chosen.id,
        &parameters,
        Instant::now(),
    )
    .await
    .map_err(|refusal| match refusal {
        ViewRefusal::Storage(error) => storage_output(error),
        ViewRefusal::Engine(error) => engine_output(&error),
        ViewRefusal::NoEngine => Output::unavailable(),
    })?;
    // APP-045 (SR4, N8): the receipt id and the count; no row re-enters the
    // agent's context.
    let total = document["rows"].as_array().map_or(0, Vec::len);
    let receipt_id = document["receipt"]["digest"].clone();
    // DS-80: the synthetic-data sentence, demo organization only. Elsewhere
    // (APP-098 DS-84) a work reading the library's sample sources says so.
    let synthetic = demo::is_demo_org(member.organization());
    let summary = format!(
        "{} ({}): {} row(s). Receipt {}. The rows are on the canvas: {}.{}",
        chosen.title,
        outline.title,
        total,
        receipt_id.as_str().unwrap_or(""),
        link(state, &app, &work),
        if synthetic {
            " Synthetic data."
        } else if outline.sample_data {
            " Sample data."
        } else {
            ""
        }
    );
    Ok(Output::ok(
        "ok",
        summary,
        json!({
            "app_id": app, "work_id": work, "work_title": outline.title,
            "view_id": chosen.id, "view_title": chosen.title, "sample_data": outline.sample_data,
            "columns": document["columns"], "column_types": document["column_types"],
            "row_count": total, "rows_total": total,
            "truncated_page": document["truncated_page"],
            "receipt_id": receipt_id,
            "synthetic": synthetic, "link": link(state, &app, &work),
        }),
    ))
}

// --- forma_compose_app ---

async fn compose_app(
    state: &Mcp,
    stores: &Stores,
    caller: &AgentCaller,
    arguments: &Value,
) -> ToolResult {
    let arguments = closed(arguments, &["description"])
        .ok_or_else(|| Output::invalid("Allowed arguments: description."))?;
    let intent = arguments
        .get("description")
        .and_then(Value::as_str)
        .and_then(composer::prompt::intent)
        .map(str::to_owned)
        .ok_or_else(|| Output::invalid("`description` must be 3 to 500 characters."))?;
    let member = &caller.request;
    if !state.composer.available_for(member.organization()) {
        return Err(Output::error(
            "composer_unavailable",
            "Composition is not configured on this server. Nothing was changed.",
        ));
    }
    // The composer route's own per-member limit, shared with the canvas.
    let key = format!("compose:{}:{}", member.organization(), member.principal());
    if state
        .auth()
        .limits
        .admit(&[(&key, composer::routes::COMPOSE_MEMBER)])
        .is_err()
    {
        return Err(Output::error(
            "too_many_requests",
            "Too many compositions in the last hour. Try again later.",
        ));
    }
    let composed = composer::routes::compose_for(
        stores,
        &state.composer,
        member,
        &intent,
        composer::model::Source::Mcp,
    )
    .await
    .map_err(|refused| match refused {
        Refused::NotFound => Output::not_found(),
        Refused::StoreUnavailable => Output::unavailable(),
        Refused::ComposerUnavailable => Output::error(
            "composer_unavailable",
            "Composition is not configured on this server. Nothing was changed.",
        ),
        Refused::CouldNotCompose(_) => Output::error(
            "could_not_compose",
            "That could not be composed into an admitted app. Nothing was placed.",
        ),
        Refused::DailyLimit => Output::error(
            "daily_limit",
            composer::model::daily_limit_text_for(&composer::model::Caller::member(member)),
        ),
    })?;
    attribute(stores, caller, &composed.app, &composed.work, None).await;
    let origin = composed.origin.as_str();
    Ok(Output::ok(
        "ok",
        format!(
            "Placed \"{}\" on your canvas ({origin}). Open it at {}.",
            composed.title,
            link(state, &composed.app, &composed.work)
        ),
        json!({
            "app_id": composed.app, "work_id": composed.work, "title": composed.title,
            "origin": origin, "link": link(state, &composed.app, &composed.work),
        }),
    ))
}

/// Records the agent label for the "via" chip; a failure is logged only.
async fn attribute(
    stores: &Stores,
    caller: &AgentCaller,
    app: &str,
    work: &str,
    record: Option<(&str, i64)>,
) {
    if let Err(error) = stores
        .workspace
        .attribute_to_agent(caller, app, work, record)
        .await
    {
        tracing::warn!(
            event = "mcp.attribution_failed",
            token_id = caller.token_id,
            error = %error,
            "agent attribution not recorded"
        );
    }
}

// --- forma_draft_record / forma_draft_decision ---

/// The member's record catalog, or the uniform refusal for a member who may
/// act on nothing (as `POST /v1/act`).
async fn catalog_of(
    stores: &Stores,
    caller: &AgentCaller,
) -> Result<(Vec<storage::LibraryApp>, Vec<CatalogApp>), Output> {
    let context = stores
        .workspace
        .composer_context(&caller.request)
        .await
        .map_err(storage_output)?;
    let catalog = prompt::catalog(&context.library);
    if catalog.is_empty() {
        return Err(Output::not_found());
    }
    Ok((context.library, catalog))
}

/// APP-121: the app id a listed name or address names (`Team spend`,
/// `/team-spend`, `Expenses`, `/expense`), as `forma_list_apps` shows them:
/// an exact address first, then an alias, then a display name only when one
/// app has it (`composer::labels::pick_listed`), so another app's label
/// never takes a name from the app that answers to it.
fn listed_hint(
    library: &[crate::storage::LibraryApp],
    labels: &crate::storage::Labels,
    hint: &str,
) -> Option<String> {
    let named: Vec<(String, String, Vec<String>, String)> = library
        .iter()
        .map(|app| {
            let naming = crate::composer::labels::naming(labels, &app.app);
            let display = crate::composer::matcher::display_title(&app.definition_digest)
                .unwrap_or_else(|| app.title.clone());
            let (address, aliases, title) = crate::composer::matcher::command(app)
                .map(|(slug, aliases)| {
                    crate::composer::labels::effective(&naming, &slug, &aliases, &display)
                })
                .unwrap_or((
                    String::new(),
                    Vec::new(),
                    naming.name.clone().unwrap_or(display),
                ));
            (app.app.clone(), address, aliases, title)
        })
        .collect();
    let listed: Vec<crate::composer::labels::Listed<'_>> = named
        .iter()
        .map(
            |(app, address, aliases, title)| crate::composer::labels::Listed {
                app,
                address,
                aliases,
                title,
            },
        )
        .collect();
    crate::composer::labels::pick_listed(&listed, hint)
}

/// The catalog app an agent's hint names: its id, its title or its schema
/// (case-insensitive), else the one app whose title contains the hint.
/// Anything else (a foreign organization's app id among them) is nothing.
fn app_for_hint<'a>(catalog: &'a [CatalogApp], hint: &str) -> Option<&'a CatalogApp> {
    let wanted = hint.trim().to_lowercase();
    if wanted.is_empty() {
        return None;
    }
    let exact = catalog.iter().find(|app| {
        app.app == wanted
            || app.title.to_lowercase() == wanted
            || app.schema == wanted
            || app.schema.replace('_', " ") == wanted
    });
    if exact.is_some() {
        return exact;
    }
    let mut contains = catalog.iter().filter(|app| {
        let title = app.title.to_lowercase();
        title.contains(&wanted) || (wanted.len() >= 4 && wanted.contains(&title))
    });
    match (contains.next(), contains.next()) {
        (Some(app), None) => Some(app),
        _ => None,
    }
}

/// The agent's values for a create, judged before resolution: every key a
/// field the create command writes, each value a bounded string, number or
/// boolean, and the workflow field (status) at most its starting state.
/// Returns them as the parser's text hints.
fn create_hints(app: &CatalogApp, values: &Value) -> Result<Map<String, Value>, Output> {
    let object = values
        .as_object()
        .ok_or_else(|| Output::invalid("`values` must be an object of field id to value."))?;
    let create = app
        .create_command()
        .ok_or_else(|| Output::error("could_not_draft", "This app does not file records."))?;
    if object.len() > storage::MAX_COMMAND_VALUES {
        return Err(Output::invalid("Too many values."));
    }
    let starting = app
        .decide_command()
        .and_then(|d| d.transitions.first().cloned());
    let mut hints = Map::new();
    for (field, value) in object {
        if !storage::valid_local_id(field) || !create.writable.contains(field) {
            return Err(Output::invalid(&format!(
                "`{}` is not a field this app's records accept.",
                field.chars().take(64).collect::<String>()
            )));
        }
        let text = match value {
            Value::String(s) => s.trim().to_owned(),
            Value::Number(n) => n.to_string(),
            Value::Bool(b) => b.to_string(),
            Value::Null => continue,
            _ => {
                return Err(Output::invalid(&format!(
                    "`{field}` must be a string, number or boolean."
                )))
            }
        };
        if text.chars().count() > MAX_TEXT || text.chars().any(char::is_control) {
            return Err(Output::invalid(&format!(
                "`{field}` must be at most {MAX_TEXT} characters on one line."
            )));
        }
        if let Some((workflow, from, _)) = &starting {
            if field == workflow && text.to_lowercase() != *from {
                return Err(Output::invalid(&format!(
                    "`{field}` is set by the app's workflow: a new record starts as \"{from}\"."
                )));
            }
        }
        if !text.is_empty() {
            hints.insert(field.clone(), Value::String(text));
        }
    }
    Ok(hints)
}

fn could_not_draft(code: &str) -> Output {
    let message = match code {
        "missing_amount" => "An amount is required. Nothing was drafted.",
        "missing_text" => "A required text field is missing. Nothing was drafted.",
        "untypable_value" | "refused_by_schema" | "no_enum_value" => {
            "A value does not fit its field under the app's schema. Nothing was drafted."
        }
        "no_pending_record" => {
            "No pending record you may decide matches that. Nothing was drafted."
        }
        "no_transition" => "That decision is not possible for this record. Nothing was drafted.",
        "no_record_write" => {
            "You may read but not change records of this app. Nothing was drafted."
        }
        _ => "That could not be turned into a record. Nothing was drafted.",
    };
    Output::error("could_not_draft", message)
}

/// Resolves, dry-runs and holds a draft; the answer shows the typed values.
async fn hold(
    state: &Mcp,
    stores: &Stores,
    caller: &AgentCaller,
    library: &[storage::LibraryApp],
    catalog: &[CatalogApp],
    parsed: &Parsed,
    context: &str,
) -> ToolResult {
    let resolution = resolve::resolve(
        stores,
        &caller.request,
        library,
        catalog,
        parsed,
        context,
        &crate::events::today(),
    )
    .await
    .map_err(|refusal| match refusal {
        Refusal::NotFound => Output::not_found(),
        Refusal::StoreUnavailable => Output::unavailable(),
        Refusal::CouldNotDraft(code) => {
            tracing::info!(
                event = "mcp.could_not_draft",
                token_id = caller.token_id,
                code,
                "draft refused"
            );
            could_not_draft(code)
        }
    })?;
    let Resolution::Draft(draft) = resolution else {
        return Err(could_not_draft("not_a_record_action"));
    };
    let draft: Draft = *draft;
    // APP-115: judged again where the record or app is resolved.
    if !scope::allows_app(&caller.scope, &draft.app) {
        return Err(Output::outside(&draft.app, Some(draft.title.clone())));
    }
    if draft.placed {
        attribute(stores, caller, &draft.app, &draft.work, None).await;
    }
    let mut structured = draft_document(state, &draft);
    // APP-045 D-045-3: of an existing record, the agent reads identifiers,
    // typed amounts and the values its decision sets, never the record's
    // other text; the member's Waiting-for-you list keeps the whole record.
    let shown = agent_values(&draft);
    if let Some(target) = draft.target.as_ref() {
        structured["target"]["summary"] = json!(target.label);
        structured["values"] = json!(shown
            .iter()
            .map(|v| json!({"field_id": v.field, "label": v.label, "display": v.display}))
            .collect::<Vec<_>>());
    }
    let id = state.drafts.hold(caller, draft.clone()).ok_or_else(|| {
        Output::error(
            "too_many_drafts",
            "Too many open drafts. Commit or let some expire first.",
        )
    })?;
    structured["draft_id"] = json!(id);
    let values: Vec<String> = shown
        .iter()
        .map(|v| format!("{} {}", v.label, v.display))
        .collect();
    let approver = draft
        .approver
        .as_ref()
        .map(|a| format!(" Approver: {}.", a.label))
        .unwrap_or_default();
    let target = draft
        .target
        .as_ref()
        .map(|t| format!(" Record: {}.", t.label))
        .unwrap_or_default();
    // APP-107: the declared rule behind the status, and the PO match.
    let mut notes: Vec<String> = draft.rule.iter().cloned().collect();
    notes.extend(
        draft
            .flags
            .iter()
            .filter_map(|f| f.get("label").and_then(Value::as_str).map(str::to_owned)),
    );
    let target = if notes.is_empty() {
        target
    } else {
        format!("{target} {}.", notes.join("; "))
    };
    Ok(Output::ok(
        "drafted",
        format!(
            "Draft {id} ({}, not written yet): {}.{target}{approver} Ask the user to submit or decline it in Forma (Connect an agent, Waiting for you); after they submit, call forma_commit with this draft_id. It expires in 10 minutes.",
            draft.title,
            values.join(" · ")
        ),
        structured,
    ))
}

/// The draft's values an agent may read (APP-045 D-045-3): all of a new
/// record's (the agent supplied them), only the fields a decision sets of an
/// existing record (its other values are the record's text).
pub(crate) fn agent_values(draft: &Draft) -> Vec<&resolve::DraftValue> {
    if draft.target.is_none() {
        return draft.values.iter().collect();
    }
    let set: Vec<&str> = draft
        .request
        .values
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.get("field_id").and_then(Value::as_str))
        .collect();
    draft
        .values
        .iter()
        .filter(|v| set.contains(&v.field.as_str()))
        .collect()
}

pub(crate) fn draft_document(state: &Mcp, draft: &Draft) -> Value {
    json!({
        "action": draft.kind.as_str(),
        "app_id": draft.app, "work_id": draft.work, "title": draft.title,
        "placed": draft.placed,
        "record_id": draft.request.record,
        "values": draft.values.iter().map(|v| json!({"field_id": v.field, "label": v.label, "display": v.display})).collect::<Vec<_>>(),
        "approver": draft.approver.as_ref().map(|a| json!({"label": a.label, "standing": a.standing.name()})),
        "approvers": draft.approvers.iter().map(|a| json!({"label": a.label, "standing": a.standing.name()})).collect::<Vec<_>>(),
        "rule": draft.rule,
        "flags": draft.flags,
        "target": draft.target.as_ref().map(|t| json!({"record_id": t.record_id, "version": t.version, "summary": t.summary})),
        "expires_in_seconds": drafts::DRAFT_TTL.as_secs(),
        "written": false,
        "submitted": false,
        "submit_in": "Forma: Connect an agent, Waiting for you",
        "link": link(state, &draft.app, &draft.work),
    })
}

async fn draft_record(
    state: &Mcp,
    stores: &Stores,
    caller: &AgentCaller,
    arguments: &Value,
) -> ToolResult {
    let arguments = closed(arguments, &["app_hint", "values", "approver_name"])
        .ok_or_else(|| Output::invalid("Allowed arguments: app_hint, values, approver_name."))?;
    let hint = text_arg(&arguments, "app_hint", 120)?
        .ok_or_else(|| Output::invalid("`app_hint` is required."))?;
    let approver = text_arg(&arguments, "approver_name", 120)?;
    let values = arguments
        .get("values")
        .ok_or_else(|| Output::invalid("`values` is required."))?;
    let (library, catalog) = catalog_of(stores, caller).await?;
    // APP-121: the name and address `forma_list_apps` shows also name the app.
    let hint = match stores.workspace.labels(&caller.request).await {
        Ok(labels) => listed_hint(&library, &labels, &hint).unwrap_or(hint),
        Err(_) => hint,
    };
    let app = app_for_hint(&catalog, &hint).ok_or_else(Output::not_found)?;
    // APP-115: the hint resolved to an app; judged before anything is placed.
    if !scope::allows_app(&caller.scope, &app.app) {
        return Err(Output::outside(&app.app, Some(app.title.clone())));
    }
    let hints = create_hints(app, values)?;
    let parsed = Parsed {
        kind: Kind::Create,
        app_hint: app.app.clone(),
        values: hints,
        approver_name: approver,
        target_record_hint: None,
    };
    let context = format!("Filed through {}: {}", caller.label, app.title);
    hold(state, stores, caller, &library, &catalog, &parsed, &context).await
}

async fn draft_decision(
    state: &Mcp,
    stores: &Stores,
    caller: &AgentCaller,
    arguments: &Value,
) -> ToolResult {
    let arguments = closed(arguments, &["target_hint", "decision", "note"])
        .ok_or_else(|| Output::invalid("Allowed arguments: target_hint, decision, note."))?;
    let target = text_arg(&arguments, "target_hint", 120)?
        .ok_or_else(|| Output::invalid("`target_hint` is required."))?;
    let decision = match arguments.get("decision").and_then(Value::as_str) {
        Some("approve") => "approved",
        Some("reject") => "rejected",
        _ => {
            return Err(Output::invalid(
                "`decision` must be \"approve\" or \"reject\".",
            ))
        }
    };
    let note = text_arg(&arguments, "note", 200)?;
    let (library, catalog) = catalog_of(stores, caller).await?;
    let mut values = Map::new();
    values.insert("status".into(), Value::String(decision.into()));
    if let Some(note) = note {
        values.insert("note".into(), Value::String(note));
    }
    let parsed = Parsed {
        kind: Kind::Decide,
        app_hint: String::new(),
        values,
        approver_name: None,
        target_record_hint: Some(target),
    };
    let context = format!("Decided through {}", caller.label);
    hold(state, stores, caller, &library, &catalog, &parsed, &context).await
}

// --- forma_commit ---

async fn commit(
    state: &Mcp,
    stores: &Stores,
    caller: &AgentCaller,
    arguments: &Value,
) -> ToolResult {
    let arguments = closed(arguments, &["draft_id"])
        .ok_or_else(|| Output::invalid("Allowed arguments: draft_id."))?;
    let id = arguments
        .get("draft_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    let refused = || {
        Output::error(
            "draft_not_found",
            "That draft does not exist or has expired. Draft it again.",
        )
    };
    let held = state.drafts.get(caller, id).ok_or_else(refused)?;
    // APP-045 (D13): the member submits every mutation, from the member's
    // own session; the agent's say-so is not a submission.
    if !held.submitted {
        return Err(Output::error(
            "awaiting_submission",
            "The user has not submitted this draft. Nothing was written. Ask them to submit or decline it in Forma (Connect an agent, Waiting for you), then call forma_commit again.",
        ));
    }
    let draft = held.draft;
    // APP-115: the held draft's app and, for a decision, the decide action,
    // judged again at the write.
    if !scope::allows_app(&caller.scope, &draft.app) {
        return Err(Output::outside(&draft.app, Some(draft.title.clone())));
    }
    if draft.kind == Kind::Decide && !caller.scope.allows_action("decide") {
        return Err(Output::out_of_scope(
            "scope_action",
            Some(scope::space_of(&draft.app)),
            Some(&draft.app),
            Some(draft.title.clone()),
        ));
    }
    let result = crate::commands::routes::commit(stores, &caller.request, &draft.request).await;
    let outcome = match result {
        Ok(CommandResult::Committed(outcome)) | Ok(CommandResult::Replayed(outcome)) => outcome,
        Ok(CommandResult::Conflict(_)) | Ok(CommandResult::Stale(_)) => return Err(Output::error(
            "conflict",
            "The record or the app changed since the draft. Nothing was written; draft it again.",
        )),
        Ok(CommandResult::InFlight) | Ok(CommandResult::Busy) => {
            return Err(Output::error(
                "busy",
                "Forma is busy with this record. Try again in a moment.",
            ))
        }
        // ADR-020 (APP-203): storage's typed refusals, code and copy.
        Ok(CommandResult::Refused(refusal)) => {
            return Err(Output::error(
                refusal.code(),
                crate::commands::refusal_copy(refusal),
            ))
        }
        Err(storage::Error::Denied) => return Err(Output::not_found()),
        Err(storage::Error::UnknownOutcome) => {
            return Err(Output::error(
                "unknown_outcome",
                "The outcome is unknown; committing the same draft again is safe.",
            ))
        }
        Err(_) => return Err(Output::unavailable()),
    };
    // The draft's first commit, decided atomically (a concurrent commit of
    // the same draft replays the record and does not attribute or share).
    let first = state.drafts.spend(caller, id);
    let mut shared_with = Value::Null;
    let mut share_note = String::new();
    let mut judged = Vec::new();
    if first {
        attribute(
            stores,
            caller,
            &outcome.app,
            &outcome.work,
            Some((&outcome.record_id, outcome.record_version)),
        )
        .await;
        // APP-107: every approver named (a two-level workflow's second too).
        // APP-206: each judged again now, after the commit (the held
        // draft's standing is never trusted); only `shareable` shares.
        let mut reached: Vec<(String, Reached)> = Vec::new();
        for approver in &draft.approvers {
            let standing = stores
                .workspace
                .approver_standing(
                    &caller.request,
                    &draft.app,
                    &draft.work,
                    &approver.principal,
                )
                .await;
            judged.push(json!({"label": approver.label, "standing": standing.as_ref().ok().map(|s| s.name())}));
            let how = match standing {
                Ok(ApproverStanding::Reviewer) => Reached::Reviewer,
                Ok(ApproverStanding::Unreachable) => Reached::Unreachable,
                Ok(ApproverStanding::Shareable) => match stores
                    .workspace
                    .share_work(
                        &caller.request,
                        &draft.app,
                        &draft.work,
                        crate::storage::Audience::Member(&approver.principal),
                        crate::storage::ShareRole::Contributor,
                        crate::storage::ShareMode::Ensure,
                    )
                    .await
                {
                    Ok(shared) => {
                        if shared.changed() {
                            events::hub().app_shared(
                                caller.request.organization(),
                                &draft.app,
                                &draft.work,
                            );
                        }
                        if shared_with.is_null() {
                            shared_with = json!(approver.label);
                        }
                        Reached::Shared
                    }
                    Err(error) => {
                        tracing::info!(event = "mcp.share_refused", token_id = caller.token_id, error = %error, "share after commit refused");
                        Reached::NotShared
                    }
                },
                Err(error) => {
                    tracing::info!(event = "mcp.approver_unjudged", token_id = caller.token_id, error = %error, "approver standing unavailable after commit");
                    Reached::NotShared
                }
            };
            reached.push((approver.label.clone(), how));
        }
        share_note = approver_notes(&reached);
    }
    let state_label = if first { "committed" } else { "replayed" };
    Ok(Output::ok(
        state_label,
        format!(
            "{} record v{} (commit {}, audit {}).{share_note} Open it at {}.",
            if first { "Filed" } else { "Already filed:" },
            outcome.record_version,
            outcome.commit_sequence,
            outcome.audit_event_id.get(..8).unwrap_or(""),
            link(state, &outcome.app, &outcome.work)
        ),
        json!({
            "state": state_label,
            "app_id": outcome.app, "work_id": outcome.work,
            "record_id": outcome.record_id, "record_version": outcome.record_version,
            "commit_sequence": outcome.commit_sequence, "audit_event_id": outcome.audit_event_id,
            "shared_with": shared_with,
            "approvers": judged,
            "link": link(state, &outcome.app, &outcome.work),
        }),
    ))
}

// --- forma_list_pending ---

async fn list_pending(
    state: &Mcp,
    stores: &Stores,
    caller: &AgentCaller,
    arguments: &Value,
) -> ToolResult {
    closed(arguments, &[]).ok_or_else(|| Output::invalid("This tool takes no arguments."))?;
    let member = &caller.request;
    let works = stores
        .data
        .openable_works(member)
        .await
        .map_err(storage_output)?;
    let mut pending = Vec::new();
    for work in works
        .iter()
        .filter(|w| w.can_write && scope::allows_app(&caller.scope, &w.app))
        .take(MAX_PENDING_WORKS)
    {
        let listing = match stores
            .data
            .list_records(member, &work.app, &work.work)
            .await
        {
            Ok(listing) => listing,
            Err(storage::Error::Denied) => continue,
            Err(error) => return Err(storage_output(error)),
        };
        if !listing.can_write {
            continue;
        }
        for collection in &listing.collections {
            let Some(decide) = collection
                .commands
                .iter()
                .find(|c| !c.transitions.is_empty())
            else {
                continue;
            };
            let field = decide.transitions[0].0.clone();
            let froms: Vec<&str> = decide
                .transitions
                .iter()
                .filter(|(f, _, _)| *f == field)
                .map(|(_, from, _)| from.as_str())
                .collect();
            for record in listing.records.iter().filter(|r| {
                r.collection == collection.collection && r.creator != member.principal()
            }) {
                let status = record
                    .values
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|v| v["field_id"] == field.as_str())
                    .and_then(|v| v["value"]["value"].as_str())
                    .unwrap_or("");
                if !froms.contains(&status) || pending.len() >= MAX_PENDING {
                    continue;
                }
                pending.push(json!({
                    "app_id": work.app, "work_id": work.work, "app_title": work.title,
                    "record_id": record.record_id, "version": record.version,
                    // APP-045 D-045-3: identifiers and typed amounts only;
                    // no record text (a note, a merchant) reaches the agent.
                    "summary": format!("{} · {}", work.title, resolve::agent_label(record)),
                    "status": status,
                    "filed_by": directory::label(member.organization(), &record.creator),
                    "link": link(state, &work.app, &work.work),
                }));
            }
        }
    }
    let summary = if pending.is_empty() {
        "Nothing is waiting for your decision.".to_owned()
    } else {
        let lines: Vec<String> = pending
            .iter()
            .map(|p| {
                format!(
                    "{} — filed by {}",
                    p["summary"].as_str().unwrap_or(""),
                    p["filed_by"].as_str().unwrap_or("")
                )
            })
            .collect();
        format!(
            "{} waiting for your decision: {}",
            pending.len(),
            lines.join("; ")
        )
    };
    // APP-098 DS-40: in a demo organization the people and records listed
    // are synthetic, as `forma_list_apps` and `forma_run_view` already say.
    let synthetic = demo::is_demo_org(member.organization());
    let summary = if synthetic {
        format!("{summary} Synthetic data.")
    } else {
        summary
    };
    Ok(Output::ok(
        "ok",
        summary,
        json!({"pending": pending, "synthetic": synthetic}),
    ))
}

/// APP-206: how one approver was reached after a commit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Reached {
    /// A reviewer of the work: no share was attempted.
    Reviewer,
    /// `shareable`, and the share went through.
    Shared,
    /// `shareable` and the share failed, or the standing could not be read.
    NotShared,
    /// Neither: no share was attempted.
    Unreachable,
}

/// The commit's approver sentences, each after a space (empty when no
/// approver was named): the shared ones together, as before APP-206, then a
/// note per reviewer and per unreachable approver (the canvas's words,
/// `actions::resolve`), then one failure note.
pub(crate) fn approver_notes(reached: &[(String, Reached)]) -> String {
    let labels = |wanted: Reached| -> Vec<&str> {
        reached
            .iter()
            .filter(|(_, how)| *how == wanted)
            .map(|(label, _)| label.as_str())
            .collect()
    };
    let mut notes = Vec::new();
    let shared = labels(Reached::Shared);
    if !shared.is_empty() {
        notes.push(format!(
            "Shared with {} for approval.",
            shared.join(" and ")
        ));
    }
    notes.extend(
        labels(Reached::Reviewer)
            .into_iter()
            .map(resolve::reviewer_note),
    );
    notes.extend(
        labels(Reached::Unreachable)
            .into_iter()
            .map(resolve::unreachable_note),
    );
    if !labels(Reached::NotShared).is_empty() {
        notes.push("It could not be shared with the approver.".to_owned());
    }
    notes.iter().map(|note| format!(" {note}")).collect()
}

#[cfg(test)]
pub(crate) fn draft_document_for_tests(state: &Mcp, draft: &Draft) -> Value {
    draft_document(state, draft)
}
#[cfg(test)]
pub(crate) fn app_for_hint_for_tests<'a>(
    catalog: &'a [CatalogApp],
    hint: &str,
) -> Option<&'a CatalogApp> {
    app_for_hint(catalog, hint)
}
#[cfg(test)]
pub(crate) fn create_hints_for_tests(
    app: &CatalogApp,
    values: &Value,
) -> Result<Map<String, Value>, Output> {
    create_hints(app, values)
}

// --- APP-108: folders ---

fn folder_ref(text: &str) -> crate::boxes::intent::FolderRef {
    match text.trim().trim_start_matches('#').parse::<usize>() {
        Ok(n) => crate::boxes::intent::FolderRef::Number(n),
        Err(_) => crate::boxes::intent::FolderRef::Name(text.trim().to_owned()),
    }
}

async fn resolve_folder(
    caller: &AgentCaller,
    arguments: &Value,
) -> Result<
    (
        std::sync::Arc<crate::boxes::routes::Boxes>,
        String,
        Map<String, Value>,
    ),
    Output,
> {
    let state = crate::boxes::intent::installed().ok_or_else(Output::unavailable)?;
    let arguments = closed(arguments, &["folder", "instruction"]).ok_or_else(|| {
        Output::invalid("Give `folder` (number or name) and, for formation, `instruction`.")
    })?;
    let folder = text_arg(&arguments, "folder", 60)?
        .ok_or_else(|| Output::invalid("`folder` is required."))?;
    match crate::boxes::intent::resolve(&state, &caller.request, &folder_ref(&folder)).await {
        crate::boxes::intent::Resolved::One(id, _) => Ok((state, id, arguments)),
        crate::boxes::intent::Resolved::Many(choices) => Err(Output::invalid(&format!(
            "Several folders match: {}. Name one by number.",
            choices
                .iter()
                .map(|(n, _, name)| format!("{n}. {name}"))
                .collect::<Vec<_>>()
                .join(", ")
        ))),
        crate::boxes::intent::Resolved::None => Err(Output::not_found()),
    }
}

async fn list_folders(_state: &Mcp, caller: &AgentCaller, arguments: &Value) -> ToolResult {
    closed(arguments, &[]).ok_or_else(|| Output::invalid("No arguments."))?;
    let boxes = crate::boxes::intent::installed().ok_or_else(Output::unavailable)?;
    let rows = crate::boxes::routes::numbered(&boxes, &caller.request)
        .await
        .map_err(storage_output)?;
    let mut folders = Vec::new();
    for (number, row) in rows.iter().take(50) {
        let view = crate::boxes::routes::box_view_json(&boxes, &caller.request, &row.box_id)
            .await
            .map_err(storage_output)?;
        let files: Vec<Value> = view["files"].as_array().into_iter().flatten()
            .map(|f| json!({"name": f["name"], "type": f["kind"], "data_registered": !f["data"].is_null()})).collect();
        folders.push(json!({"number": number, "folder_id": row.box_id, "name": row.name, "file_count": row.file_count, "files": files}));
    }
    let summary = if folders.is_empty() {
        "No folders yet.".to_owned()
    } else {
        rows.iter()
            .map(|(n, r)| format!("{n}. {} ({} files)", r.name, r.file_count))
            .collect::<Vec<_>>()
            .join("; ")
    };
    Ok(Output::ok("ok", summary, json!({"folders": folders})))
}

async fn folder_formation(
    state: &Mcp,
    stores: &Stores,
    caller: &AgentCaller,
    arguments: &Value,
) -> ToolResult {
    let (boxes, box_id, arguments) = resolve_folder(caller, arguments).await?;
    let instruction = text_arg(&arguments, "instruction", MAX_TEXT)?
        .ok_or_else(|| Output::invalid("`instruction` is required."))?;
    match crate::boxes::intent::ask(&instruction) {
        Some(crate::boxes::intent::Ask::Brief) => {
            // The brief route's own per-member window, shared with the canvas.
            crate::boxes::routes::admit_explain(&boxes, &caller.request).map_err(|r| {
                folder_refused(r, &composer::model::Caller::member(&caller.request))
            })?;
            let brief = crate::boxes::brief::generate(
                &boxes,
                &caller.request,
                &box_id,
                composer::model::Source::Mcp,
            )
            .await
            .map_err(|r| folder_refused(r, &composer::model::Caller::member(&caller.request)))?;
            Ok(Output::ok(
                "ok",
                "Folder brief ready (numbers from receipts, PDF statements cited by page).".into(),
                json!({"brief": brief}),
            ))
        }
        _ => {
            // The composer's per-member window, shared with the canvas.
            crate::boxes::routes::admit_compose(&boxes, &caller.request).map_err(|r| {
                folder_refused(r, &composer::model::Caller::member(&caller.request))
            })?;
            let purpose = crate::boxes::intent::purpose(&instruction);
            let built = crate::boxes::routes::build_from_box(
                &boxes,
                &caller.request,
                &box_id,
                &purpose,
                None,
                composer::model::Source::Mcp,
            )
            .await
            .map_err(|r| match r {
                crate::boxes::routes::BuildRefusal::NotFound => Output::not_found(),
                crate::boxes::routes::BuildRefusal::NoData => {
                    Output::invalid("This folder has no CSV or XLSX data to build from.")
                }
                crate::boxes::routes::BuildRefusal::CouldNotCompose(_) => Output::invalid(
                    "Forma could not compose an app from this folder; rephrase the purpose.",
                ),
                other => folder_refused(other, &composer::model::Caller::member(&caller.request)),
            })?;
            attribute(stores, caller, &built.placed.app, &built.placed.work, None).await;
            let mut value = crate::boxes::routes::built_json(&built);
            value["link"] = json!(link(state, &built.placed.app, &built.placed.work));
            let summary = format!(
                "{} ({}, {}). {}",
                built.placed.title,
                built.origin,
                value["label"].as_str().unwrap_or(""),
                value["link"].as_str().unwrap_or("")
            );
            Ok(Output::ok("ok", summary, value))
        }
    }
}

async fn folder_brief(caller: &AgentCaller, arguments: &Value) -> ToolResult {
    let (boxes, box_id, _) = resolve_folder(caller, arguments).await?;
    crate::boxes::routes::admit_explain(&boxes, &caller.request)
        .map_err(|r| folder_refused(r, &composer::model::Caller::member(&caller.request)))?;
    let brief = crate::boxes::brief::generate(
        &boxes,
        &caller.request,
        &box_id,
        composer::model::Source::Mcp,
    )
    .await
    .map_err(|r| folder_refused(r, &composer::model::Caller::member(&caller.request)))?;
    Ok(Output::ok(
        "ok",
        "Folder brief ready (numbers from receipts, PDF statements cited by page).".into(),
        json!({"brief": brief}),
    ))
}

/// A folder refusal as a tool error (the folder routes' windows included);
/// `caller` (APP-215) says whose allowance a `daily_limit` is.
fn folder_refused(
    refused: crate::boxes::routes::BuildRefusal,
    caller: &composer::model::Caller,
) -> Output {
    match refused {
        crate::boxes::routes::BuildRefusal::NotFound => Output::not_found(),
        crate::boxes::routes::BuildRefusal::TooMany(_) => Output::error(
            "too_many_requests",
            "Too many folder requests in the last hour. Try again later.",
        ),
        crate::boxes::routes::BuildRefusal::DailyLimit => {
            Output::error("daily_limit", composer::model::daily_limit_text_for(caller))
        }
        _ => Output::unavailable(),
    }
}

#[cfg(test)]
mod engine_output_tests {
    use super::{engine_output, QueryError};

    /// APP-021: an unknown value under a total and a zero denominator are
    /// conditions of the data. Each keeps its own code and says what it is;
    /// every other engine refusal stays the uniform `query_refused`.
    #[test]
    fn a_condition_of_the_data_keeps_its_own_code_and_sentence() {
        let refused = |code: &str| engine_output(&QueryError::Refused(code.into()));
        let unknown = refused("unknown_value_in_aggregate");
        assert_eq!(unknown.code, "unknown_value_in_aggregate");
        assert!(unknown.text.contains("empty in the data"));
        let zero = refused("ratio_zero_denominator");
        assert_eq!(zero.code, "ratio_zero_denominator");
        assert!(zero.text.contains("divide by zero"));
        for output in [&unknown, &zero] {
            assert!(output.text.ends_with("No number is shown."));
        }
        for code in ["unit_refused", "currency_refused", "operator_not_qualified"] {
            assert_eq!(refused(code).code, "query_refused", "{code}");
        }
    }
}
