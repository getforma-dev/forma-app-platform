//! Whole-output admission of one `app_definition` of contract edition
//! impl-2026-10-29.2: `$defs.app_definition` (schema version 1, the shape of
//! the retained edition impl-2026-10-28.1) or `$defs.app_definition_v2`
//! (schema version 2) in `contracts/schema.py`, and `validate`/`_definition` in
//! `contracts/validate.py` (design section 6.2, C04, C13; ADR-009 D9.6). A
//! definition's `schema_version` selects its closed shape; a stored version-1
//! definition admits unchanged with its original digest. Version 2 adds
//! `coverage` to every input contract and the window-derived ratio
//! denominator `{"type": "window_minutes"}`.
//!
//! The document is decoded as forma-json-v1 and walked against the closed
//! grammar, the renderer and operator registries and the complexity limits;
//! then its internal references are checked in validate.py's order and with its
//! messages, and the submitted digest must equal the content's. Admission fails
//! whole or yields one immutable [`AdmittedDefinition`]; nothing partial
//! survives. A document breaking several grammar rules reports its most severe
//! class (grant, executable content, unknown field, renderer, operator, view
//! count, operation count, size, encoding), the first met within that class.
//!
//! Edition impl-2026-11-14.2 (ADR-020) widens both shapes compatibly: a
//! record schema's `one_per_creator`, a command's `requires` (guards with
//! `via` and the `now` literal) and `set_now`, the `countdown` records
//! renderer, a ranking `group_by: "creator"` and the `matches` measure, and
//! the `multi_enum` value type and value. [`admit_problem`] judges the record
//! command route's problem bodies as `validate.py` `validate_problem` does.
//!
//! Edition impl-2026-12-03.2 (APP-170, ADR-018 amendment of 2026-12-03) adds
//! the presentation's optional `hidden`: the views a saved design shows to
//! nobody. Both verdicts judge it alike (a hidden view keeps every reference
//! the grammar requires; something stays on the page; every button opens a
//! shown view; every record filter narrows a shown view). It is appearance,
//! never a grant: nothing here authorizes, and absence keeps every earlier
//! meaning.
//!
//! Edition impl-2026-12-03.1 (APP-242, ADR-020 §17.50 to §17.53) gives
//! admission both of validate.py's verdicts. [`admit_definition`] is the
//! stored-document verdict (`validate`): storage re-admits every stored
//! definition with it, so no edition narrows it, and this edition widens it
//! in one place (a create with transitions on a keyed schema need not list
//! the key fields). [`admit_new_definition`] is the authoring verdict
//! (`validate(.., new_content=True)`) for content being made now: it adds,
//! in validate.py's order and with its messages, edition impl-2026-10-31.4's
//! two rules (no duplicate `(field, from, to)` transition; a filing create
//! writing an enum field another command governs declares its `initial`),
//! which `composer::plan::require_authored` held until the APP-242 review,
//! and this edition's (a `matches` measure only over a keyed schema whose
//! key fields are all compared; no key field in a transition create's
//! `writable_fields`, in `set_now` or in `initial`; no `multi_enum` field on
//! a source input).
//!
//! Free text (titles, descriptions, note text and text literals) is data that
//! trusted renderers escape; it is bounded but never searched. Everything the
//! grammar refuses (undeclared keys and their values, mistyped members, strings
//! failing their identifier, enum or format grammar) is searched for authority
//! claims and script, markup, SQL, URL or path syntax, which only choose the
//! reported reason. The envelope's organization, app and revision identifiers
//! are checked for syntax only and confer nothing: storage binds admitted
//! content to the trusted request's scope (C01, ADR-002).
use super::{canonical, digest, AdmissionError};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::ops::RangeInclusive;

/// Views in one definition.
pub const MAX_VIEWS: usize = 24;
/// Operations in one view's query.
pub const MAX_OPERATIONS: usize = 8;
/// Canonical bytes of one definition's content (256 KiB).
pub const MAX_DEFINITION_BYTES: usize = 262_144;
/// Rows on one result page.
pub const MAX_PAGE_ROWS: u64 = 500;
/// Registered definition schema versions: 1 is edition impl-2026-10-28.1's
/// shape, 2 edition impl-2026-10-29.2's.
pub const SCHEMA_VERSIONS: [u32; 2] = [1, 2];
/// Digits in each integer of an `exact_rational` (ADR-002, ADR-009 D9.6).
pub const MAX_RATIONAL_DIGITS: usize = 38;
/// The registered renderer version.
pub const RENDERER_VERSION: u32 = 1;
/// The registered operator version.
pub const OPERATOR_VERSION: u32 = 1;
/// Registered renderer kinds (C04); `countdown` from edition impl-2026-11-14.2.
pub const RENDERERS: [&str; 15] = [
    "summary",
    "table",
    "detail",
    "timeline",
    "chart",
    "filter",
    "form",
    "note",
    "status",
    "records_list",
    "record_summary",
    "record_trend",
    "record_ranking",
    "record_budget",
    "countdown",
];
/// Registered query operators (C04).
#[rustfmt::skip]
pub const OPERATORS: [&str; 8] = [
    "project", "filter", "aggregate", "sort", "limit", "time_bucket", "ratio", "lookup",
];
/// The records renderer kinds: their views carry a `records` configuration
/// over one admitted records input and schema, never a query, command or text.
pub const RECORD_KINDS: [&str; 6] = [
    "records_list",
    "record_summary",
    "record_trend",
    "record_ranking",
    "record_budget",
    "countdown",
];
/// The records kinds a record filter may target. A countdown follows the
/// current record of its input among every record the viewer may read
/// (ADR-020 §3), so no filter narrows it (ADR-020 clarification, 2026-11-14).
const FILTERED_KINDS: [&str; 5] = [
    "records_list",
    "record_summary",
    "record_trend",
    "record_ranking",
    "record_budget",
];
/// A signed offset of at most one week; absence means 0, so 0 is refused.
const MAX_OFFSET_SECONDS: i64 = 604_800;
const MEASURES: [&str; 4] = ["count", "sum", "min", "max"];
const COMPARISONS: [&str; 6] = ["eq", "ne", "lt", "lte", "gt", "gte"];
const LOOKUP_RULES: [&str; 2] = ["exact", "cidr_exact_then_longest"];
const COVERAGE: [&str; 2] = ["complete", "partial"];
#[rustfmt::skip]
const VALUE_TYPES: [&str; 10] = [
    "text", "boolean", "integer", "decimal", "date", "timestamp", "enum", "reference", "money",
    "multi_enum",
];
#[rustfmt::skip]
const LITERALS: [&str; 11] = [
    "text", "boolean", "integer", "decimal", "date", "timestamp", "enum", "reference", "money",
    "multi_enum", "null",
];
const BUCKET_SECONDS: [u64; 4] = [60, 300, 3600, 86_400];
/// Free text bound in Unicode scalar values (schema `maxLength`).
const TEXT_CHARACTERS: usize = 2000;
/// Undeclared key words claiming authority. Actor and tenant authority come
/// only from authenticated context and verified membership (C01).
#[rustfmt::skip]
const AUTHORITY_WORDS: [&str; 35] = [
    "access", "acl", "acls", "admin", "admins", "approver", "authority", "capabilities",
    "capability", "entitlement", "entitlements", "grant", "grants", "member", "members",
    "membership", "memberships", "organization", "organizations", "owner", "owners",
    "permission", "permissions", "policies", "policy", "principal", "principals", "privilege",
    "privileges", "role", "roles", "scope", "scopes", "tenant", "tenants",
];
/// Undeclared key words naming code, markup, queries or locators (C04).
#[rustfmt::skip]
const EXECUTABLE_WORDS: [&str; 41] = [
    "callback", "callbacks", "cmd", "css", "endpoint", "endpoints", "eval", "exec", "expression",
    "expressions", "file", "files", "fmir", "formula", "formulas", "function", "functions",
    "handler", "handlers", "href", "html", "javascript", "js", "jsx", "macro", "macros", "markup",
    "path", "paths", "regex", "script", "scripts", "shell", "sql", "src", "tsx", "typescript",
    "uri", "uris", "url", "urls",
];

/// One admitted, immutable definition.
#[derive(Clone, Eq, PartialEq)]
pub struct AdmittedDefinition {
    /// `sha256:` identity of [`canonical`](Self::canonical) in the
    /// `forma:app-definition:v1` domain.
    pub digest: String,
    /// forma-json-v1 bytes of the definition content, at most
    /// [`MAX_DEFINITION_BYTES`].
    pub canonical: Vec<u8>,
    /// The contract schema version the definition was admitted under, one of
    /// [`SCHEMA_VERSIONS`].
    pub schema_version: u32,
    /// The registered renderer version every view names.
    pub renderer_version: u32,
    /// The registered operator version every query names.
    pub operator_version: u32,
    /// Views in the definition, at most [`MAX_VIEWS`].
    pub view_count: usize,
}

impl fmt::Debug for AdmittedDefinition {
    // Content can carry organization data; only its size is rendered.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AdmittedDefinition")
            .field("digest", &self.digest)
            .field("canonical_bytes", &self.canonical.len())
            .field("schema_version", &self.schema_version)
            .field("renderer_version", &self.renderer_version)
            .field("operator_version", &self.operator_version)
            .field("view_count", &self.view_count)
            .finish()
    }
}

/// Admits one definition document whole, or refuses it with a coded reason.
/// The stored-document verdict (validate.py `validate`): what storage judges
/// every definition by, stored or new, so a stored definition never changes
/// verdict.
pub fn admit_definition(bytes: &[u8]) -> Result<AdmittedDefinition, AdmissionError> {
    admit(bytes, false)
}

/// The authoring verdict (validate.py `validate(.., new_content=True)`) for a
/// definition being made now: [`admit_definition`] plus every authoring rule,
/// edition impl-2026-10-31.4's two and edition impl-2026-12-03.1's (APP-242),
/// judged in validate.py's order and with its messages. An admitted document
/// is also admitted by [`admit_definition`], with the same identity.
pub fn admit_new_definition(bytes: &[u8]) -> Result<AdmittedDefinition, AdmissionError> {
    admit(bytes, true)
}

fn admit(bytes: &[u8], new_content: bool) -> Result<AdmittedDefinition, AdmissionError> {
    let document = canonical::decode(bytes)?;
    let mut walk = Walk::default();
    let canonical = match document.get("content") {
        Some(content) => Some(canonical::encode(content)?),
        None => None,
    };
    if let Some(size) = canonical
        .as_ref()
        .map(Vec::len)
        .filter(|size| *size > MAX_DEFINITION_BYTES)
    {
        walk.fail(AdmissionError::TooLarge(size));
    }
    let definition = walk.definition(&document);
    if let Some(error) = walk.worst {
        return Err(error);
    }
    let (Some(definition), Some(canonical)) = (definition, canonical) else {
        return Err(refused("$", "incomplete definition"));
    };
    definition.content.references(new_content)?;
    let identity = digest::digest(digest::APP_DEFINITION, &canonical);
    if identity != definition.digest {
        return Err(refused("$.digest", "definition digest mismatch"));
    }
    Ok(AdmittedDefinition {
        digest: identity,
        canonical,
        schema_version: walk.edition,
        renderer_version: RENDERER_VERSION,
        operator_version: OPERATOR_VERSION,
        view_count: definition.content.views.len(),
    })
}

/// The contract `TIMESTAMP` rule (`contracts/validate.py` `valid_timestamp`
/// over the schema pattern): a whole-second UTC instant `YYYY-MM-DDTHH:MM:SSZ`
/// naming a real day in years 1 to 9999. APP-012 review M2: run parameters
/// are judged by this rule, so an impossible date never reaches an engine.
pub fn contract_timestamp(text: &str) -> bool {
    Grammar::Time.admits(text)
}

/// APP-012 review M2: the Rust equivalent of `contracts/validate.py`
/// `validate` for an edition-1 `query_receipt` (`$defs.query_receipt`): a
/// forma-json-v1 document of at most 1 MiB, the closed member set with every
/// required member, each value in its grammar (UUIDs, digests, identifiers,
/// typed literals, integer ranges), `publication_id` exactly when the mode is
/// `published`, unique `source_revisions` inputs and unique `parameters`
/// fields. The receipt's own `digest` member is compared by its builder
/// (`query::receipt`), which owns the identity. A receipt this refuses is
/// never delivered.
pub fn admit_receipt(document: &Value) -> Result<(), AdmissionError> {
    canonical::encode(document)?;
    let mut walk = Walk::default();
    walk.receipt(document, false);
    match walk.worst {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

/// APP-154's additive guest receipt contract. It has an account and grant,
/// never a principal or membership epoch in the resource organization.
pub fn admit_shared_receipt(document: &Value) -> Result<(), AdmissionError> {
    canonical::encode(document)?;
    let mut walk = Walk::default();
    walk.receipt(document, true);
    match walk.worst {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

/// Problem codes the contract registers (`contracts/schema.py`
/// `PROBLEM_CODES`); the HTTP layer's own codes (the uniform 404, the
/// fetch-metadata refusal, the outage) are outside this registry.
#[rustfmt::skip]
pub const PROBLEM_CODES: [&str; 18] = [
    "source_deleted", "source_quarantined", "unknown_value_in_aggregate", "lookup_ambiguous",
    "resource_limit", "payload_too_large", "limit_exceeded",
    "conflict", "stale", "in_flight", "busy", "missing_idempotency_key", "malformed_idempotency_key",
    "malformed_command", "unknown_outcome",
    // Edition impl-2026-11-14.2 (ADR-020 C2, C3): the command route's 422s.
    "requirement_not_met", "unchanged",
    // Edition impl-2026-12-02.1 (APP-236, ADR-020 §17.43): a replacing
    // create whose matched entry another command already changed.
    "locked",
];
/// The D9.13 limits a 429 body names (`schema.py` `LIMITS`).
#[rustfmt::skip]
const LIMITS: [&str; 5] = [
    "organization_queue", "task_queue", "imports_per_day", "stored_original_bytes", "queries_per_hour",
];
#[rustfmt::skip]
const RECOVERY_VIEW: [&str; 15] = [
    "kind", "schema_version", "organization_id", "app_id", "work_id", "publication_id",
    "work_version", "record_id", "command_id", "idempotency_key", "reason",
    "expected_record_version", "current_record_version", "current_values", "stored_outcome",
];

/// Edition impl-2026-11-14.2: the Rust equivalent of `contracts/validate.py`
/// `validate_problem` for one registered problem body, with its messages:
/// forma-json-v1, the closed `$defs.problem` member set, a status from 400 to
/// 599, a registered code and limit, a positive Retry-After, and the edition's
/// pairings (413; 429 and its limit; the waiting codes' Retry-After; the
/// 422-only `requirement_not_met`, `unchanged` and (edition impl-2026-12-02.1)
/// `locked`; the recovery view only on a
/// 409 conflict; the current revision only on a 412 stale). A nested recovery
/// view is judged by its member set, kind, version and reason, and a current
/// revision by its four nullable members; storage builds both from typed
/// values, and `commands::tests` checks the bodies the routes emit.
pub fn admit_problem(body: &Value) -> Result<(), AdmissionError> {
    canonical::encode(body)?;
    const MEMBERS: [&str; 6] = [
        "status",
        "code",
        "limit",
        "retry_after_seconds",
        "recovery_view",
        "current_revision",
    ];
    let map = body
        .as_object()
        .ok_or_else(|| refused("$", "expected an object"))?;
    if let Some(key) = map.keys().find(|key| !MEMBERS.contains(&key.as_str())) {
        return Err(AdmissionError::UnknownField(member("$", key)));
    }
    let status = map
        .get("status")
        .and_then(Value::as_u64)
        .filter(|status| (400..=599).contains(status))
        .ok_or_else(|| refused("$.status", "expected an integer from 400 to 599"))?;
    let code = map
        .get("code")
        .and_then(Value::as_str)
        .filter(|code| PROBLEM_CODES.contains(code))
        .ok_or_else(|| refused("$.code", "expected a registered problem code"))?;
    if let Some(limit) = map.get("limit") {
        let registered = limit.as_str().is_some_and(|limit| LIMITS.contains(&limit));
        require(registered, "$.limit", "expected a registered limit")?;
    }
    if let Some(seconds) = map.get("retry_after_seconds") {
        let positive = seconds
            .as_u64()
            .is_some_and(|seconds| (1..=9_007_199_254_740_991).contains(&seconds));
        require(
            positive,
            "$.retry_after_seconds",
            "expected a positive integer",
        )?;
    }
    if let Some(view) = map.get("recovery_view") {
        let path = "$.recovery_view";
        let view = view
            .as_object()
            .ok_or_else(|| refused(path, "expected an object"))?;
        let closed = view.len() == RECOVERY_VIEW.len()
            && RECOVERY_VIEW.iter().all(|key| view.contains_key(*key));
        require(closed, path, "expected the recovery view members")?;
        require(
            view["kind"] == "recovery_view" && view["schema_version"] == 1,
            path,
            "expected a recovery_view of schema version 1",
        )?;
        let reason = view["reason"].as_str().is_some_and(|reason| {
            ["expected_version", "payload_mismatch", "retry_expired"].contains(&reason)
        });
        require(
            reason,
            &member(path, "reason"),
            "expected a registered reason",
        )?;
    }
    if let Some(revision) = map.get("current_revision") {
        let path = "$.current_revision";
        let revision = revision
            .as_object()
            .ok_or_else(|| refused(path, "expected an object"))?;
        let members = [
            ("publication_id", Grammar::Uuid),
            ("definition_revision_id", Grammar::Uuid),
            ("definition_digest", Grammar::Digest),
        ];
        let closed = revision.len() == 4
            && members.iter().all(|(key, grammar)| {
                revision.get(*key).is_some_and(|value| {
                    value.is_null() || value.as_str().is_some_and(|text| grammar.admits(text))
                })
            })
            && revision.get("work_version").is_some_and(|value| {
                value.is_null()
                    || value
                        .as_u64()
                        .is_some_and(|version| (1..=9_007_199_254_740_991).contains(&version))
            });
        require(closed, path, "expected the current revision members")?;
    }
    let has = |key: &str| map.contains_key(key);
    require(
        code != "payload_too_large" || status == 413,
        "$",
        "payload_too_large is 413",
    )?;
    require(
        code != "limit_exceeded" || status == 429,
        "$",
        "limit_exceeded is 429",
    )?;
    require(
        !matches!(code, "requirement_not_met" | "unchanged") || status == 422,
        "$",
        "requirement_not_met and unchanged are 422",
    )?;
    // Edition impl-2026-12-02.1 (APP-236): `locked` is 422 under the same
    // rules (the code alone).
    require(code != "locked" || status == 422, "$", "locked is 422")?;
    let names = code == "limit_exceeded" && has("limit") && has("retry_after_seconds");
    let waiting = matches!(code, "in_flight" | "busy");
    require(
        !waiting || (status == 409 && has("retry_after_seconds") && !has("limit")),
        "$",
        "in_flight and busy are 409 with Retry-After seconds",
    )?;
    require(
        (status == 429) == names
            && has("limit") == names
            && has("retry_after_seconds") == (names || waiting),
        "$",
        "a 429 names its limit and Retry-After seconds, and only a 429, in_flight or busy does",
    )?;
    require(
        (code == "conflict") == has("recovery_view") && (code != "conflict" || status == 409),
        "$",
        "a conflict is 409 with the recovery view, and only a conflict carries one",
    )?;
    require(
        (code == "stale") == has("current_revision") && (code != "stale" || status == 412),
        "$",
        "stale is 412 with the current revision, and only stale carries one",
    )
}

/// The parts of a well-formed definition its reference rules read.
struct Definition {
    content: Content,
    digest: String,
}

struct Content {
    inputs: Vec<Contract>,
    views: Vec<View>,
    record_schemas: Vec<Contract>,
    commands: Vec<Command>,
    links: Vec<Link>,
    layout: Vec<Position>,
    presentation: Option<Presentation>,
    record_filters: Vec<RecordFilter>,
}

struct Presentation {
    sections: Vec<PresentationSection>,
    actions: Vec<PresentationAction>,
    /// Edition impl-2026-12-03.2 (APP-170): the views this saved design shows
    /// to nobody; empty when the member is absent.
    hidden: Vec<String>,
}
struct PresentationSection {
    id: String,
    components: Vec<String>,
}
struct PresentationAction {
    id: String,
    target: String,
    dialog: bool,
}

/// An input contract or a record schema: an id and its typed fields.
struct Contract {
    id: String,
    fields: Vec<Field>,
    /// A records input declaring partial coverage (schema version 2).
    partial_records: bool,
    record_input: bool,
    /// A record schema declaring `visibility: "own"` (impl-2026-11-14.1).
    own: bool,
    /// A record schema's `one_per_creator` key fields (impl-2026-11-14.2).
    keys: Option<Vec<String>>,
}

#[derive(PartialEq)]
struct Field {
    id: String,
    value_type: ValueType,
    nullable: bool,
}

/// Money admits only USD at exponent 2, so every money type is equal. A
/// `MultiEnum` (edition impl-2026-11-14.2, ADR-020 C6) keeps its declared
/// values in order.
#[derive(PartialEq)]
enum ValueType {
    Text,
    Boolean,
    Integer { unit: String },
    Decimal { unit: String, scale: u64 },
    Date,
    Timestamp,
    Enum(Vec<String>),
    Reference(String),
    Money,
    MultiEnum(Vec<String>),
}

struct View {
    id: String,
    kind: String,
    query: Option<Query>,
    command_id: Option<String>,
    text: bool,
    records: Option<RecordComponent>,
}

struct RecordComponent {
    input: String,
    schema: String,
    columns: Vec<String>,
    sum: bool,
    measure_field: Option<String>,
    group: Option<String>,
    date: Option<String>,
    order: Option<String>,
    limit: Option<u64>,
    /// Edition impl-2026-11-14.2 (ADR-020 C4): the `matches` measure.
    matches: Option<Matches>,
    /// Edition impl-2026-11-14.2 (ADR-020 C1): the countdown's target field
    /// and its closing guard.
    timestamp: Option<String>,
    closed_when: Option<Guard>,
}

/// `{"op": "matches", "key_input", "fields"}`.
struct Matches {
    key_input: String,
    fields: Vec<String>,
}
struct RecordFilter {
    id: String,
    input: String,
    field: String,
    kind: String,
    targets: Vec<String>,
}

struct Query {
    inputs: Vec<String>,
    window: Option<(String, String)>,
    operations: Vec<Operation>,
}

struct FieldRef {
    input: String,
    field: String,
}

struct Measure {
    id: String,
    sum: bool,
    field: FieldRef,
}

enum Operation {
    Project(Vec<FieldRef>),
    Filter(FieldRef, Literal),
    Aggregate {
        group_by: Vec<FieldRef>,
        measures: Vec<Measure>,
    },
    Sort {
        keys: Vec<FieldRef>,
        tiebreak: FieldRef,
    },
    Limit,
    TimeBucket(FieldRef),
    Ratio {
        numerator: String,
        denominator: Denominator,
        output: String,
    },
    Lookup {
        left: FieldRef,
        right: FieldRef,
        cidr: bool,
    },
}

enum Denominator {
    /// A prior measure's id.
    Measure(String),
    /// A positive integer constant.
    Constant,
    /// The admitted half-open window's length in minutes (schema version 2).
    WindowMinutes,
}

/// A typed literal. A `MultiEnum` selection (edition impl-2026-11-14.2) is
/// non-empty and without duplicates; [`compatible`] judges its order.
enum Literal {
    Null,
    Text,
    Boolean,
    Integer { unit: String },
    Decimal { unit: String, scale: u64 },
    Date,
    Timestamp,
    Enum(String),
    Reference(String),
    Money,
    MultiEnum(Vec<String>),
}

struct Command {
    id: String,
    record_schema_id: String,
    create: bool,
    writable: Vec<String>,
    transitions: Vec<Transition>,
    /// APP-107 amendment: the starting value of an enum field on a create.
    initial: Option<Vec<Initial>>,
    /// Edition impl-2026-11-14.2 (ADR-020 C3): guards that must hold when the
    /// command commits, and the timestamp fields the server stamps.
    requires: Vec<Requirement>,
    set_now: Vec<String>,
}

/// One `requires` entry: an APP-107 guard over this record, or with `via`
/// over the record a reference field of it names; its literal may be `now`.
struct Requirement {
    via: Option<String>,
    field_id: String,
    ordering: bool,
    /// `None` is the server-time literal `{"type": "now", "offset_seconds"?}`.
    literal: Option<Literal>,
}

struct Transition {
    field_id: String,
    from: String,
    to: String,
    /// APP-107 amendment: a declared guard over a field of the same record.
    when: Option<Guard>,
}

/// APP-107 amendment (validate.py `_guard`): `field comparison literal`.
struct Guard {
    field_id: String,
    ordering: bool,
    literal: Literal,
}

struct Initial {
    field_id: String,
    value: String,
    when: Option<Guard>,
}

struct Link {
    from_view: String,
    to_view: String,
    input_id: String,
}

struct Position {
    view_id: String,
    column: u64,
    width: u64,
}

type Unregistered = fn(String) -> AdmissionError;

/// The grammar walk. Every failure is recorded, the most severe kept; a builder
/// returns `None` only after recording why, and its output is read only when
/// nothing was recorded.
#[derive(Default)]
struct Walk {
    worst: Option<AdmissionError>,
    /// The definition's schema version; an unregistered one is walked as the
    /// widest registered shape, so no edition-one or edition-two member is
    /// reported as unknown because of the version alone.
    edition: u32,
}

impl Walk {
    fn fail(&mut self, error: AdmissionError) {
        if self
            .worst
            .as_ref()
            .is_none_or(|worst| error.severity() < worst.severity())
        {
            self.worst = Some(error);
        }
    }

    /// A closed object: undeclared keys are classified, missing required ones
    /// reported.
    fn object<'v>(
        &mut self,
        path: &str,
        value: &'v Value,
        required: &[&str],
        optional: &[&str],
    ) -> Option<&'v Map<String, Value>> {
        let Some(map) = value.as_object() else {
            self.mistyped(path, value, refused(path, "expected an object"));
            return None;
        };
        for (key, child) in sorted(map) {
            if !required.contains(&key) && !optional.contains(&key) {
                self.undeclared(&member(path, key), key, child);
            }
        }
        for key in required {
            if !map.contains_key(*key) {
                self.fail(refused(&member(path, key), "required field missing"));
            }
        }
        Some(map)
    }

    /// A key outside the closed field set, classified by what it claims, plus
    /// any authority or executable content nested in its value.
    fn undeclared(&mut self, path: &str, key: &str, value: &Value) {
        self.fail(if names_authority(key) {
            AdmissionError::ClientGrant(path.to_owned())
        } else if names_executable(key) {
            AdmissionError::ExecutableContent(path.to_owned())
        } else {
            AdmissionError::UnknownField(path.to_owned())
        });
        self.scan(path, value);
    }

    /// A declared member whose type or value the contract refuses. It is no
    /// longer free text, so it is searched like undeclared content and any code
    /// or authority hidden in it is still named.
    fn mistyped(&mut self, path: &str, value: &Value, error: AdmissionError) {
        self.fail(error);
        self.scan(path, value);
    }

    /// Authority keys and executable strings anywhere inside content that the
    /// grammar did not admit.
    fn scan(&mut self, path: &str, value: &Value) {
        match value {
            Value::String(text) if executable_shape(text) => {
                self.fail(AdmissionError::ExecutableContent(path.to_owned()));
            }
            Value::Array(items) => {
                for (index, item) in items.iter().enumerate() {
                    self.scan(&element(path, index), item);
                }
            }
            Value::Object(map) => {
                for (key, child) in sorted(map) {
                    let path = member(path, key);
                    if names_authority(key) {
                        self.fail(AdmissionError::ClientGrant(path.clone()));
                    } else if names_executable(key) {
                        self.fail(AdmissionError::ExecutableContent(path.clone()));
                    }
                    self.scan(&path, child);
                }
            }
            _ => {}
        }
    }

    /// The `type` tag of a tagged union. An unknown tag leaves the variant's
    /// field set unknown, so its whole object is searched instead.
    fn tag(
        &mut self,
        path: &str,
        value: &Value,
        tags: &[&'static str],
        unregistered: Option<Unregistered>,
    ) -> Option<&'static str> {
        let Some(map) = value.as_object() else {
            self.mistyped(path, value, refused(path, "expected an object"));
            return None;
        };
        let tag = map.get("type");
        if let Some(known) = tag
            .and_then(Value::as_str)
            .and_then(|tag| tags.iter().copied().find(|known| *known == tag))
        {
            return Some(known);
        }
        let tag_path = member(path, "type");
        self.fail(match (tag, unregistered) {
            (None, _) => refused(&tag_path, "required field missing"),
            (Some(_), Some(make)) => make(tag_path),
            (Some(_), None) => refused(&tag_path, "unregistered type"),
        });
        self.scan(path, value);
        None
    }

    /// A string that must match `grammar`.
    fn string(&mut self, path: &str, value: Option<&Value>, grammar: Grammar) -> Option<String> {
        let value = value?;
        match value.as_str() {
            Some(text) if grammar.admits(text) => Some(text.to_owned()),
            _ => {
                self.mistyped(path, value, refused(path, grammar.rule()));
                None
            }
        }
    }

    fn id(&mut self, path: &str, value: Option<&Value>) -> Option<String> {
        self.string(path, value, Grammar::Id)
    }

    fn id_item(&mut self, path: &str, value: &Value) -> Option<String> {
        self.id(path, Some(value))
    }

    /// Free text: bounded but never searched, since it is data.
    fn text(&mut self, path: &str, value: Option<&Value>) {
        const RULE: &str = "expected text of at most 2000 characters";
        let Some(value) = value else {
            return;
        };
        match value.as_str() {
            Some(text) if text.chars().count() <= TEXT_CHARACTERS => {}
            Some(_) => self.fail(refused(path, RULE)),
            None => self.mistyped(path, value, refused(path, RULE)),
        }
    }

    /// One of `allowed`. Anything else is unregistered for a renderer or
    /// operator identity and an encoding failure otherwise.
    fn choice(
        &mut self,
        path: &str,
        value: Option<&Value>,
        allowed: &[&str],
        unregistered: Option<Unregistered>,
    ) -> Option<String> {
        let value = value?;
        if let Some(text) = value.as_str().filter(|text| allowed.contains(text)) {
            return Some(text.to_owned());
        }
        let error = match unregistered {
            Some(make) => make(path.to_owned()),
            None => refused(path, &format!("expected one of {}", allowed.join(", "))),
        };
        self.mistyped(path, value, error);
        None
    }

    fn version(
        &mut self,
        path: &str,
        value: Option<&Value>,
        registered: u32,
        unregistered: Option<Unregistered>,
    ) {
        let Some(value) = value else {
            return;
        };
        if value.as_u64() != Some(u64::from(registered)) {
            let error = match unregistered {
                Some(make) => make(path.to_owned()),
                None => refused(path, "unsupported version"),
            };
            self.mistyped(path, value, error);
        }
    }

    fn integer(
        &mut self,
        path: &str,
        value: Option<&Value>,
        range: RangeInclusive<u64>,
    ) -> Option<u64> {
        let value = value?;
        match value.as_u64() {
            Some(number) if range.contains(&number) => Some(number),
            _ => {
                let rule = format!(
                    "expected an integer from {} to {}",
                    range.start(),
                    range.end()
                );
                self.mistyped(path, value, refused(path, &rule));
                None
            }
        }
    }

    fn exactly(&mut self, path: &str, value: Option<&Value>, expected: u64) {
        if let Some(value) = value.filter(|value| value.as_u64() != Some(expected)) {
            self.mistyped(path, value, refused(path, &format!("expected {expected}")));
        }
    }

    fn boolean(&mut self, path: &str, value: Option<&Value>) -> Option<bool> {
        let value = value?;
        let flag = value.as_bool();
        if flag.is_none() {
            self.mistyped(path, value, refused(path, "expected true or false"));
        }
        flag
    }

    fn array<'v>(
        &mut self,
        path: &str,
        value: Option<&'v Value>,
        min: usize,
        max: usize,
    ) -> Option<&'v [Value]> {
        let value = value?;
        let Some(items) = value.as_array() else {
            self.mistyped(path, value, refused(path, "expected an array"));
            return None;
        };
        if items.len() < min {
            self.fail(refused(path, &format!("expected at least {min} items")));
        }
        if items.len() > max {
            self.fail(refused(path, &format!("expected at most {max} items")));
        }
        Some(items)
    }

    /// Every element through `walk`; all are visited even after a failure.
    fn each<T>(
        &mut self,
        path: &str,
        value: Option<&Value>,
        bounds: RangeInclusive<usize>,
        walk: fn(&mut Self, &str, &Value) -> Option<T>,
    ) -> Option<Vec<T>> {
        let items = self.array(path, value, *bounds.start(), *bounds.end())?;
        let built: Vec<Option<T>> = items
            .iter()
            .enumerate()
            .map(|(index, item)| walk(self, &element(path, index), item))
            .collect();
        built.into_iter().collect()
    }

    /// Distinct identifiers (schema `uniqueItems`).
    fn ids(
        &mut self,
        path: &str,
        value: Option<&Value>,
        bounds: RangeInclusive<usize>,
    ) -> Option<Vec<String>> {
        let ids = self.each(path, value, bounds, Self::id_item)?;
        if ids.iter().collect::<BTreeSet<_>>().len() != ids.len() {
            self.fail(refused(path, "expected unique items"));
        }
        Some(ids)
    }

    fn child<T>(
        &mut self,
        path: &str,
        value: Option<&Value>,
        walk: fn(&mut Self, &str, &Value) -> Option<T>,
    ) -> Option<T> {
        walk(self, path, value?)
    }

    fn definition(&mut self, value: &Value) -> Option<Definition> {
        let required = [
            "kind",
            "schema_version",
            "organization_id",
            "app_id",
            "revision_id",
            "content",
            "digest",
        ];
        let map = self.object("$", value, &required, &[])?;
        self.choice("$.kind", map.get("kind"), &["app_definition"], None);
        let version = map.get("schema_version");
        self.edition = version
            .and_then(Value::as_u64)
            .and_then(|version| {
                SCHEMA_VERSIONS
                    .into_iter()
                    .find(|v| u64::from(*v) == version)
            })
            .unwrap_or(SCHEMA_VERSIONS[SCHEMA_VERSIONS.len() - 1]);
        self.version("$.schema_version", version, self.edition, None);
        for key in ["organization_id", "app_id", "revision_id"] {
            self.string(&member("$", key), map.get(key), Grammar::Uuid);
        }
        let content = self.child("$.content", map.get("content"), Self::content);
        let digest = self.string("$.digest", map.get("digest"), Grammar::Digest);
        Some(Definition {
            content: content?,
            digest: digest?,
        })
    }

    fn content(&mut self, path: &str, value: &Value) -> Option<Content> {
        let required = [
            "title",
            "description",
            "inputs",
            "views",
            "record_schemas",
            "commands",
            "links",
            "default_layout",
        ];
        let map = self.object(path, value, &required, &["presentation", "record_filters"])?;
        let at = |key: &str| member(path, key);
        self.text(&at("title"), map.get("title"));
        self.text(&at("description"), map.get("description"));
        let inputs = self.each(
            &at("inputs"),
            map.get("inputs"),
            0..=8,
            Self::input_contract,
        );
        if let Some(count) = map
            .get("views")
            .and_then(Value::as_array)
            .map(Vec::len)
            .filter(|count| *count > MAX_VIEWS)
        {
            self.fail(AdmissionError::TooManyViews(count));
        }
        let views = self.each(&at("views"), map.get("views"), 1..=usize::MAX, Self::view);
        let record_schemas = self.each(
            &at("record_schemas"),
            map.get("record_schemas"),
            0..=8,
            Self::record_schema,
        );
        let commands = self.each(&at("commands"), map.get("commands"), 0..=16, Self::command);
        let links = self.each(&at("links"), map.get("links"), 0..=48, Self::link);
        let layout = self.each(
            &at("default_layout"),
            map.get("default_layout"),
            1..=MAX_VIEWS,
            Self::position,
        );
        Some(Content {
            inputs: inputs?,
            views: views?,
            record_schemas: record_schemas?,
            commands: commands?,
            links: links?,
            layout: layout?,
            record_filters: if let Some(value) = map.get("record_filters") {
                self.each(
                    &at("record_filters"),
                    Some(value),
                    0..=8,
                    Self::record_filter,
                )?
            } else {
                Vec::new()
            },
            presentation: present(
                map.get("presentation")
                    .map(|v| self.presentation(&at("presentation"), v)),
            )?,
        })
    }

    fn bounded_text(&mut self, path: &str, value: Option<&Value>, min: usize, max: usize) {
        let Some(value) = value else {
            return;
        };
        match value.as_str() {
            Some(text)
                if (min..=max).contains(&text.chars().count())
                    && (min == 0 || !text.trim().is_empty()) => {}
            _ => self.mistyped(
                path,
                value,
                refused(path, "presentation text outside bound"),
            ),
        }
    }

    fn presentation(&mut self, path: &str, value: &Value) -> Option<Presentation> {
        let map = self.object(
            path,
            value,
            &["version"],
            &["description", "sections", "actions", "theme", "hidden"],
        )?;
        let at = |key: &str| member(path, key);
        self.exactly(&at("version"), map.get("version"), 1);
        self.bounded_text(&at("description"), map.get("description"), 0, 1000);
        let sections = if let Some(value) = map.get("sections") {
            self.each(
                &at("sections"),
                Some(value),
                0..=8,
                Self::presentation_section,
            )?
        } else {
            Vec::new()
        };
        let actions = if let Some(value) = map.get("actions") {
            self.each(
                &at("actions"),
                Some(value),
                0..=8,
                Self::presentation_action,
            )?
        } else {
            Vec::new()
        };
        if let Some(theme) = map.get("theme") {
            let path = at("theme");
            if let Some(theme) =
                self.object(&path, theme, &["mode", "accent", "density"], &["font"])
            {
                self.choice(
                    &member(&path, "mode"),
                    theme.get("mode"),
                    &["default", "light", "dark"],
                    None,
                );
                self.choice(
                    &member(&path, "accent"),
                    theme.get("accent"),
                    &[
                        "default", "green", "crimson", "amber", "cyan", "violet", "rose", "ice",
                        "slate",
                    ],
                    None,
                );
                self.choice(
                    &member(&path, "density"),
                    theme.get("density"),
                    &["default", "compact", "comfortable", "spacious"],
                    None,
                );
                if let Some(font) = theme.get("font") {
                    self.choice(
                        &member(&path, "font"),
                        Some(font),
                        &["default", "mono"],
                        None,
                    );
                }
            }
        }
        // Edition impl-2026-12-03.2 (APP-170, ADR-018 amendment of 2026-12-03):
        // optional `hidden`, 1..=23 distinct view IDs (schema.py
        // `app_presentation`); absent means no view is hidden.
        let hidden = if let Some(value) = map.get("hidden") {
            self.ids(&at("hidden"), Some(value), 1..=MAX_VIEWS - 1)?
        } else {
            Vec::new()
        };
        Some(Presentation {
            sections,
            actions,
            hidden,
        })
    }

    fn presentation_section(&mut self, path: &str, value: &Value) -> Option<PresentationSection> {
        let map = self.object(path, value, &["id", "components"], &["title"])?;
        let id = self.id(&member(path, "id"), map.get("id"));
        self.bounded_text(&member(path, "title"), map.get("title"), 0, 120);
        let components = self.ids(
            &member(path, "components"),
            map.get("components"),
            1..=MAX_VIEWS,
        );
        Some(PresentationSection {
            id: id?,
            components: components?,
        })
    }

    fn presentation_action(&mut self, path: &str, value: &Value) -> Option<PresentationAction> {
        let map = self.object(path, value, &["id", "label", "behavior", "target"], &[])?;
        let id = self.id(&member(path, "id"), map.get("id"));
        self.bounded_text(&member(path, "label"), map.get("label"), 1, 80);
        let behavior = self.choice(
            &member(path, "behavior"),
            map.get("behavior"),
            &["navigate", "dialog"],
            None,
        );
        let target = self.id(&member(path, "target"), map.get("target"));
        Some(PresentationAction {
            id: id?,
            target: target?,
            dialog: behavior? == "dialog",
        })
    }

    fn input_contract(&mut self, path: &str, value: &Value) -> Option<Contract> {
        let mut required = vec!["id", "contract_id", "contract_version", "kind", "fields"];
        if self.edition >= 2 {
            required.push("coverage");
        }
        let map = self.object(path, value, &required, &[])?;
        let at = |key: &str| member(path, key);
        let id = self.id(&at("id"), map.get("id"));
        self.id(&at("contract_id"), map.get("contract_id"));
        self.version(
            &at("contract_version"),
            map.get("contract_version"),
            1,
            None,
        );
        let kind = self.choice(&at("kind"), map.get("kind"), &["source", "records"], None);
        let coverage = self.choice(&at("coverage"), map.get("coverage"), &COVERAGE, None);
        let fields = self.each(&at("fields"), map.get("fields"), 1..=32, Self::field);
        Some(Contract {
            id: id?,
            fields: fields?,
            record_input: kind.as_deref() == Some("records"),
            partial_records: kind.as_deref() == Some("records")
                && coverage.as_deref() == Some("partial"),
            own: false,
            keys: None,
        })
    }

    fn record_schema(&mut self, path: &str, value: &Value) -> Option<Contract> {
        let optional = ["visibility", "one_per_creator"];
        let map = self.object(path, value, &["id", "version", "fields"], &optional)?;
        let at = |key: &str| member(path, key);
        let id = self.id(&at("id"), map.get("id"));
        self.version(&at("version"), map.get("version"), 1, None);
        // Edition impl-2026-11-14.1 (APP-191, D7): an `own` collection shows
        // and changes each member's own entries only. Absent means shared;
        // `"shared"` is refused so that the meaning has one encoding.
        let own = match map.get("visibility") {
            None => Some(false),
            Some(visibility) => self
                .choice(&at("visibility"), Some(visibility), &["own"], None)
                .map(|_| true),
        };
        // Edition impl-2026-11-14.2 (ADR-020 C2): 1..4 distinct key fields;
        // their reference rules are `Content::references`'.
        let keys = present(
            map.get("one_per_creator")
                .map(|keys| self.ids(&at("one_per_creator"), Some(keys), 1..=4)),
        );
        let fields = self.each(&at("fields"), map.get("fields"), 1..=32, Self::field);
        Some(Contract {
            id: id?,
            fields: fields?,
            partial_records: false,
            record_input: false,
            own: own?,
            keys: keys?,
        })
    }

    fn field(&mut self, path: &str, value: &Value) -> Option<Field> {
        let map = self.object(path, value, &["id", "value_type", "nullable"], &[])?;
        let at = |key: &str| member(path, key);
        let id = self.id(&at("id"), map.get("id"));
        let value_type = self.child(&at("value_type"), map.get("value_type"), Self::value_type);
        let nullable = self.boolean(&at("nullable"), map.get("nullable"));
        Some(Field {
            id: id?,
            value_type: value_type?,
            nullable: nullable?,
        })
    }

    fn value_type(&mut self, path: &str, value: &Value) -> Option<ValueType> {
        let tag = self.tag(path, value, &VALUE_TYPES, None)?;
        let at = |key: &str| member(path, key);
        Some(match tag {
            "integer" => {
                let map = self.object(path, value, &["type", "unit"], &[])?;
                ValueType::Integer {
                    unit: self.id(&at("unit"), map.get("unit"))?,
                }
            }
            "decimal" => {
                let map = self.object(path, value, &["type", "unit", "scale"], &[])?;
                let unit = self.id(&at("unit"), map.get("unit"));
                let scale = self.integer(&at("scale"), map.get("scale"), 0..=18);
                ValueType::Decimal {
                    unit: unit?,
                    scale: scale?,
                }
            }
            "enum" => {
                let map = self.object(path, value, &["type", "values"], &[])?;
                ValueType::Enum(self.ids(&at("values"), map.get("values"), 1..=32)?)
            }
            "multi_enum" => {
                let map = self.object(path, value, &["type", "values"], &[])?;
                ValueType::MultiEnum(self.ids(&at("values"), map.get("values"), 1..=32)?)
            }
            "reference" => {
                let map = self.object(path, value, &["type", "target_input"], &[])?;
                ValueType::Reference(self.id(&at("target_input"), map.get("target_input"))?)
            }
            "money" => {
                let required = ["type", "currency", "minor_unit_exponent"];
                let map = self.object(path, value, &required, &[])?;
                self.choice(&at("currency"), map.get("currency"), &["USD"], None);
                self.exactly(
                    &at("minor_unit_exponent"),
                    map.get("minor_unit_exponent"),
                    2,
                );
                ValueType::Money
            }
            plain => {
                self.object(path, value, &["type"], &[])?;
                match plain {
                    "text" => ValueType::Text,
                    "boolean" => ValueType::Boolean,
                    "date" => ValueType::Date,
                    _ => ValueType::Timestamp,
                }
            }
        })
    }

    fn literal(&mut self, path: &str, value: &Value) -> Option<Literal> {
        let tag = self.tag(path, value, &LITERALS, None)?;
        let at = |key: &str| member(path, key);
        Some(match tag {
            "text" => {
                let map = self.object(path, value, &["type", "value"], &[])?;
                self.text(&at("value"), map.get("value"));
                Literal::Text
            }
            "boolean" => {
                let map = self.object(path, value, &["type", "value"], &[])?;
                self.boolean(&at("value"), map.get("value"))?;
                Literal::Boolean
            }
            "integer" => {
                let map = self.object(path, value, &["type", "value", "unit"], &[])?;
                self.string(&at("value"), map.get("value"), Grammar::Integer);
                Literal::Integer {
                    unit: self.id(&at("unit"), map.get("unit"))?,
                }
            }
            "decimal" => {
                let required = ["type", "coefficient", "scale", "unit"];
                let map = self.object(path, value, &required, &[])?;
                self.string(&at("coefficient"), map.get("coefficient"), Grammar::Integer);
                let scale = self.integer(&at("scale"), map.get("scale"), 0..=18);
                let unit = self.id(&at("unit"), map.get("unit"));
                Literal::Decimal {
                    unit: unit?,
                    scale: scale?,
                }
            }
            "date" => {
                let map = self.object(path, value, &["type", "value"], &[])?;
                self.string(&at("value"), map.get("value"), Grammar::Date)?;
                Literal::Date
            }
            "timestamp" => {
                let map = self.object(path, value, &["type", "value"], &[])?;
                self.string(&at("value"), map.get("value"), Grammar::Time)?;
                Literal::Timestamp
            }
            "enum" => {
                let map = self.object(path, value, &["type", "value"], &[])?;
                Literal::Enum(self.id(&at("value"), map.get("value"))?)
            }
            "multi_enum" => {
                let map = self.object(path, value, &["type", "values"], &[])?;
                Literal::MultiEnum(self.ids(&at("values"), map.get("values"), 1..=32)?)
            }
            "reference" => {
                let map = self.object(path, value, &["type", "input_id", "record_id"], &[])?;
                let input = self.id(&at("input_id"), map.get("input_id"));
                self.string(&at("record_id"), map.get("record_id"), Grammar::Uuid);
                Literal::Reference(input?)
            }
            "money" => {
                let required = ["type", "minor_units", "currency", "minor_unit_exponent"];
                let map = self.object(path, value, &required, &[])?;
                self.string(&at("minor_units"), map.get("minor_units"), Grammar::Integer);
                self.choice(&at("currency"), map.get("currency"), &["USD"], None);
                self.exactly(
                    &at("minor_unit_exponent"),
                    map.get("minor_unit_exponent"),
                    2,
                );
                Literal::Money
            }
            _ => {
                self.object(path, value, &["type"], &[])?;
                Literal::Null
            }
        })
    }

    fn view(&mut self, path: &str, value: &Value) -> Option<View> {
        let required = ["id", "kind", "renderer_version", "title"];
        let map = self.object(
            path,
            value,
            &required,
            &["query", "command_id", "text", "records"],
        )?;
        let at = |key: &str| member(path, key);
        let id = self.id(&at("id"), map.get("id"));
        let kind = self.choice(
            &at("kind"),
            map.get("kind"),
            &RENDERERS,
            Some(AdmissionError::UnregisteredRenderer),
        );
        self.version(
            &at("renderer_version"),
            map.get("renderer_version"),
            RENDERER_VERSION,
            Some(AdmissionError::UnregisteredRenderer),
        );
        self.text(&at("title"), map.get("title"));
        let query = map
            .get("query")
            .map(|query| self.query(&at("query"), query));
        let command_id = map
            .get("command_id")
            .map(|command| self.id(&at("command_id"), Some(command)));
        self.text(&at("text"), map.get("text"));
        Some(View {
            id: id?,
            records: present(map.get("records").map(|value| {
                self.record_component(&at("records"), value, kind.as_deref().unwrap_or(""))
            }))?,
            kind: kind?,
            query: present(query)?,
            command_id: present(command_id)?,
            text: map.contains_key("text"),
        })
    }

    fn record_component(
        &mut self,
        path: &str,
        value: &Value,
        kind: &str,
    ) -> Option<RecordComponent> {
        let mut required = vec!["version", "input_id", "schema_id"];
        let optional = match kind {
            "records_list" => {
                required.push("columns");
                vec!["limit", "order"]
            }
            "record_summary" => {
                required.push("measure");
                vec![]
            }
            "record_trend" => {
                required.extend(["measure", "date_field"]);
                vec![]
            }
            // Edition impl-2026-11-14.2 (ADR-020 C4): exactly one of
            // `group_field` and `group_by` (judged below).
            "record_ranking" => {
                required.push("measure");
                vec!["limit", "group_field", "group_by"]
            }
            "record_budget" => {
                required.extend(["measure", "budget"]);
                vec![]
            }
            // Edition impl-2026-11-14.2 (ADR-020 C1).
            "countdown" => {
                required.push("timestamp_field");
                vec!["offset_seconds", "closed_when"]
            }
            _ => {
                self.fail(refused(
                    path,
                    "records configuration requires records renderer",
                ));
                vec![]
            }
        };
        let map = self.object(path, value, &required, &optional)?;
        let at = |key: &str| member(path, key);
        self.exactly(&at("version"), map.get("version"), 1);
        let input = self.id(&at("input_id"), map.get("input_id"));
        let schema = self.id(&at("schema_id"), map.get("schema_id"));
        let columns = if let Some(value) = map.get("columns") {
            self.ids(&at("columns"), Some(value), 1..=16)?
        } else {
            Vec::new()
        };
        // The schema bound; a ranking's tighter bound is a reference rule, as
        // in validate.py.
        let limit = match map.get("limit") {
            None => Some(None),
            Some(value) => self.integer(&at("limit"), Some(value), 1..=200).map(Some),
        };
        let mut sum = false;
        let mut measure_field = None;
        let mut matches = None;
        if let Some(value) = map.get("measure") {
            let p = at("measure");
            let map = self.object(&p, value, &["op"], &["field", "key_input", "fields"])?;
            let op = self.choice(
                &member(&p, "op"),
                map.get("op"),
                &["count", "sum", "matches"],
                None,
            )?;
            sum = op == "sum";
            // Each measure is a closed shape: count has no member, sum only
            // `field`, matches only `key_input` and `fields`.
            let own: &[&str] = match op.as_str() {
                "sum" => &["field"],
                "matches" => &["key_input", "fields"],
                _ => &[],
            };
            for key in ["field", "key_input", "fields"] {
                if let Some(child) = map.get(key).filter(|_| !own.contains(&key)) {
                    if op == "count" && key == "field" {
                        self.fail(refused(&p, "count has no field"));
                    } else {
                        self.undeclared(&member(&p, key), key, child);
                    }
                }
            }
            if sum {
                measure_field = Some(self.id(&member(&p, "field"), map.get("field"))?);
            }
            if op == "matches" {
                for key in ["key_input", "fields"] {
                    if !map.contains_key(key) {
                        self.fail(refused(&member(&p, key), "required field missing"));
                    }
                }
                let key_input = self.id(&member(&p, "key_input"), map.get("key_input"));
                let fields = self.ids(&member(&p, "fields"), map.get("fields"), 1..=4);
                matches = Some(Matches {
                    key_input: key_input?,
                    fields: fields?,
                });
            }
        }
        if kind == "record_ranking"
            && map.contains_key("group_field") == map.contains_key("group_by")
        {
            self.fail(refused(
                path,
                "record ranking requires exactly one of group_field or group_by",
            ));
        }
        if let Some(group_by) = map.get("group_by") {
            self.choice(&at("group_by"), Some(group_by), &["creator"], None);
        }
        let group = present(
            map.get("group_field")
                .map(|v| self.id(&at("group_field"), Some(v))),
        )?;
        let date = present(
            map.get("date_field")
                .map(|v| self.id(&at("date_field"), Some(v))),
        )?;
        let order = if let Some(value) = map.get("order") {
            let p = at("order");
            let map = self.object(&p, value, &["field", "direction"], &[])?;
            self.choice(
                &member(&p, "direction"),
                map.get("direction"),
                &["asc", "desc"],
                None,
            );
            Some(self.id(&member(&p, "field"), map.get("field"))?)
        } else {
            None
        };
        if let Some(value) = map.get("budget") {
            let p = at("budget");
            let map = self.object(
                &p,
                value,
                &["origin", "minor_units", "currency", "minor_unit_exponent"],
                &[],
            )?;
            self.choice(&member(&p, "origin"), map.get("origin"), &["preset"], None);
            self.choice(&member(&p, "currency"), map.get("currency"), &["USD"], None);
            self.exactly(
                &member(&p, "minor_unit_exponent"),
                map.get("minor_unit_exponent"),
                2,
            );
            let units = self.string(
                &member(&p, "minor_units"),
                map.get("minor_units"),
                Grammar::Integer,
            )?;
            if units.starts_with('-') {
                self.fail(refused(&p, "budget must be nonnegative"));
            }
        }
        let timestamp = present(
            map.get("timestamp_field")
                .map(|v| self.id(&at("timestamp_field"), Some(v))),
        )?;
        if let Some(offset) = map.get("offset_seconds") {
            self.offset_seconds(&at("offset_seconds"), offset);
        }
        let closed_when = present(
            map.get("closed_when")
                .map(|v| self.guard(&at("closed_when"), v)),
        )?;
        Some(RecordComponent {
            input: input?,
            schema: schema?,
            columns,
            sum,
            measure_field,
            group,
            date,
            order,
            limit: limit?,
            matches,
            timestamp,
            closed_when,
        })
    }

    /// Edition impl-2026-11-14.2 (ADR-020 C1, C3): a signed whole number of
    /// seconds, at most a week either way and never 0 (absence means 0).
    fn offset_seconds(&mut self, path: &str, value: &Value) {
        let admitted = value
            .as_i64()
            .is_some_and(|seconds| seconds != 0 && seconds.abs() <= MAX_OFFSET_SECONDS);
        if !admitted {
            let rule = "expected a nonzero integer from -604800 to 604800";
            self.mistyped(path, value, refused(path, rule));
        }
    }

    fn record_filter(&mut self, path: &str, value: &Value) -> Option<RecordFilter> {
        let map = self.object(
            path,
            value,
            &["id", "input_id", "field", "kind", "targets"],
            &[],
        )?;
        Some(RecordFilter {
            id: self.id(&member(path, "id"), map.get("id"))?,
            input: self.id(&member(path, "input_id"), map.get("input_id"))?,
            field: self.id(&member(path, "field"), map.get("field"))?,
            kind: self.choice(
                &member(path, "kind"),
                map.get("kind"),
                &["text_contains", "enum", "date_range"],
                None,
            )?,
            targets: self.ids(&member(path, "targets"), map.get("targets"), 1..=16)?,
        })
    }

    fn query(&mut self, path: &str, value: &Value) -> Option<Query> {
        let required = ["operator_version", "inputs", "operations", "null_policy"];
        let map = self.object(path, value, &required, &["window"])?;
        let at = |key: &str| member(path, key);
        self.version(
            &at("operator_version"),
            map.get("operator_version"),
            OPERATOR_VERSION,
            Some(AdmissionError::UnregisteredOperator),
        );
        let inputs = self.ids(&at("inputs"), map.get("inputs"), 1..=8);
        if let Some(count) = map
            .get("operations")
            .and_then(Value::as_array)
            .map(Vec::len)
            .filter(|count| *count > MAX_OPERATIONS)
        {
            self.fail(AdmissionError::TooManyOperations(count));
        }
        let operations = self.each(
            &at("operations"),
            map.get("operations"),
            1..=usize::MAX,
            Self::operation,
        );
        self.choice(
            &at("null_policy"),
            map.get("null_policy"),
            &["unknown"],
            None,
        );
        let window = map
            .get("window")
            .map(|window| self.window(&at("window"), window));
        Some(Query {
            inputs: inputs?,
            window: present(window)?,
            operations: operations?,
        })
    }

    fn window(&mut self, path: &str, value: &Value) -> Option<(String, String)> {
        let map = self.object(path, value, &["start", "end", "bounds"], &[])?;
        let at = |key: &str| member(path, key);
        let start = self.string(&at("start"), map.get("start"), Grammar::Time);
        let end = self.string(&at("end"), map.get("end"), Grammar::Time);
        self.choice(&at("bounds"), map.get("bounds"), &["half_open"], None);
        Some((start?, end?))
    }

    fn operation(&mut self, path: &str, value: &Value) -> Option<Operation> {
        let operator = self.tag(
            path,
            value,
            &OPERATORS,
            Some(AdmissionError::UnregisteredOperator),
        )?;
        let at = |key: &str| member(path, key);
        Some(match operator {
            "project" => {
                let map = self.object(path, value, &["type", "fields"], &[])?;
                Operation::Project(self.each(
                    &at("fields"),
                    map.get("fields"),
                    1..=32,
                    Self::field_ref,
                )?)
            }
            "filter" => {
                let required = ["type", "field", "comparison", "value"];
                let map = self.object(path, value, &required, &[])?;
                let field = self.child(&at("field"), map.get("field"), Self::field_ref);
                self.choice(
                    &at("comparison"),
                    map.get("comparison"),
                    &COMPARISONS,
                    Some(AdmissionError::UnregisteredOperator),
                );
                let literal = self.child(&at("value"), map.get("value"), Self::literal);
                Operation::Filter(field?, literal?)
            }
            "aggregate" => {
                let map = self.object(path, value, &["type", "group_by", "measures"], &[])?;
                let group_by =
                    self.each(&at("group_by"), map.get("group_by"), 0..=4, Self::field_ref);
                let measures =
                    self.each(&at("measures"), map.get("measures"), 1..=8, Self::measure);
                Operation::Aggregate {
                    group_by: group_by?,
                    measures: measures?,
                }
            }
            "sort" => {
                let map = self.object(path, value, &["type", "fields", "stable_tiebreak"], &[])?;
                let keys = self.each(&at("fields"), map.get("fields"), 1..=4, Self::sort_key);
                let tiebreak = self.child(
                    &at("stable_tiebreak"),
                    map.get("stable_tiebreak"),
                    Self::field_ref,
                );
                Operation::Sort {
                    keys: keys?,
                    tiebreak: tiebreak?,
                }
            }
            "limit" => {
                let map = self.object(path, value, &["type", "rows"], &[])?;
                if let Some(rows) = map.get("rows") {
                    match rows.as_u64() {
                        Some(1..=MAX_PAGE_ROWS) => {}
                        Some(count) if count > MAX_PAGE_ROWS => {
                            self.fail(refused(&at("rows"), "a page holds at most 500 rows"));
                        }
                        _ => {
                            let error = refused(&at("rows"), "expected an integer from 1 to 500");
                            self.mistyped(&at("rows"), rows, error);
                        }
                    }
                }
                Operation::Limit
            }
            "time_bucket" => {
                let required = ["type", "field", "seconds", "timezone", "output_field"];
                let map = self.object(path, value, &required, &[])?;
                let field = self.child(&at("field"), map.get("field"), Self::field_ref);
                if let Some(seconds) = map.get("seconds").filter(|seconds| {
                    !seconds
                        .as_u64()
                        .is_some_and(|width| BUCKET_SECONDS.contains(&width))
                }) {
                    let error = refused(&at("seconds"), "expected one of 60, 300, 3600, 86400");
                    self.mistyped(&at("seconds"), seconds, error);
                }
                self.choice(&at("timezone"), map.get("timezone"), &["UTC"], None);
                self.id(&at("output_field"), map.get("output_field"));
                Operation::TimeBucket(field?)
            }
            "ratio" => {
                let required = [
                    "type",
                    "numerator",
                    "denominator",
                    "output_field",
                    "output_unit",
                    "zero_denominator",
                    "rounding",
                ];
                let map = self.object(path, value, &required, &[])?;
                let numerator = self.id(&at("numerator"), map.get("numerator"));
                let denominator = self.child(
                    &at("denominator"),
                    map.get("denominator"),
                    Self::denominator,
                );
                let output = self.id(&at("output_field"), map.get("output_field"));
                self.id(&at("output_unit"), map.get("output_unit"));
                self.choice(
                    &at("zero_denominator"),
                    map.get("zero_denominator"),
                    &["error"],
                    None,
                );
                self.choice(
                    &at("rounding"),
                    map.get("rounding"),
                    &["exact_rational"],
                    None,
                );
                Operation::Ratio {
                    numerator: numerator?,
                    denominator: denominator?,
                    output: output?,
                }
            }
            "lookup" => {
                let required = ["type", "left", "right", "rule", "cardinality"];
                let map = self.object(path, value, &required, &[])?;
                let left = self.child(&at("left"), map.get("left"), Self::field_ref);
                let right = self.child(&at("right"), map.get("right"), Self::field_ref);
                let rule = self.choice(
                    &at("rule"),
                    map.get("rule"),
                    &LOOKUP_RULES,
                    Some(AdmissionError::UnregisteredOperator),
                );
                self.choice(
                    &at("cardinality"),
                    map.get("cardinality"),
                    &["at_most_one"],
                    None,
                );
                Operation::Lookup {
                    left: left?,
                    right: right?,
                    cidr: rule? == "cidr_exact_then_longest",
                }
            }
            _ => return None,
        })
    }

    /// A prior measure, a positive integer constant or, in schema version 2,
    /// the window's minutes.
    fn denominator(&mut self, path: &str, value: &Value) -> Option<Denominator> {
        let tags: &[&'static str] = if self.edition >= 2 {
            &["measure", "constant", "window_minutes"]
        } else {
            &["measure", "constant"]
        };
        let tag = self.tag(path, value, tags, None)?;
        let at = |key: &str| member(path, key);
        match tag {
            "measure" => {
                let map = self.object(path, value, &["type", "id"], &[])?;
                Some(Denominator::Measure(self.id(&at("id"), map.get("id"))?))
            }
            "window_minutes" => {
                self.object(path, value, &["type"], &[])?;
                Some(Denominator::WindowMinutes)
            }
            _ => {
                let map = self.object(path, value, &["type", "value", "unit"], &[])?;
                self.string(&at("value"), map.get("value"), Grammar::Positive);
                self.id(&at("unit"), map.get("unit"));
                Some(Denominator::Constant)
            }
        }
    }

    fn field_ref(&mut self, path: &str, value: &Value) -> Option<FieldRef> {
        let map = self.object(path, value, &["input_id", "field_id"], &[])?;
        let input = self.id(&member(path, "input_id"), map.get("input_id"));
        let field = self.id(&member(path, "field_id"), map.get("field_id"));
        Some(FieldRef {
            input: input?,
            field: field?,
        })
    }

    fn sort_key(&mut self, path: &str, value: &Value) -> Option<FieldRef> {
        let map = self.object(path, value, &["field", "direction"], &[])?;
        let field = self.child(&member(path, "field"), map.get("field"), Self::field_ref);
        self.choice(
            &member(path, "direction"),
            map.get("direction"),
            &["asc", "desc"],
            None,
        );
        field
    }

    fn measure(&mut self, path: &str, value: &Value) -> Option<Measure> {
        let map = self.object(path, value, &["id", "operation", "field"], &[])?;
        let at = |key: &str| member(path, key);
        let id = self.id(&at("id"), map.get("id"));
        let operation = self.choice(
            &at("operation"),
            map.get("operation"),
            &MEASURES,
            Some(AdmissionError::UnregisteredOperator),
        );
        let field = self.child(&at("field"), map.get("field"), Self::field_ref);
        Some(Measure {
            id: id?,
            sum: operation? == "sum",
            field: field?,
        })
    }

    fn command(&mut self, path: &str, value: &Value) -> Option<Command> {
        let required = [
            "id",
            "record_schema_id",
            "operation",
            "writable_fields",
            "transitions",
        ];
        let optional = ["initial", "reviewer_only", "requires", "set_now"];
        let map = self.object(path, value, &required, &optional)?;
        let at = |key: &str| member(path, key);
        let id = self.id(&at("id"), map.get("id"));
        let record_schema_id = self.id(&at("record_schema_id"), map.get("record_schema_id"));
        // Edition impl-2026-11-14.1 (APP-191, D8): a command the app's
        // reviewers alone may run. Absent means every contributor; `false` is
        // refused so that the meaning has one encoding.
        if let Some(flag) = map.get("reviewer_only") {
            if flag.as_bool() != Some(true) {
                self.mistyped(
                    &at("reviewer_only"),
                    flag,
                    refused(&at("reviewer_only"), "expected true"),
                );
            }
        }
        let operation = self.choice(
            &at("operation"),
            map.get("operation"),
            &["create", "update"],
            None,
        );
        let writable = self.ids(&at("writable_fields"), map.get("writable_fields"), 1..=32);
        let transitions = self.each(
            &at("transitions"),
            map.get("transitions"),
            0..=32,
            Self::transition,
        );
        let initial = match map.get("initial") {
            None => Some(None),
            Some(value) => self
                .each(&at("initial"), Some(value), 1..=8, Self::initial)
                .map(Some),
        };
        // Edition impl-2026-11-14.2 (ADR-020 C3): 1..4 guards and 1..4
        // distinct stamped fields; their reference rules are `references`'.
        let requires = match map.get("requires") {
            None => Some(Vec::new()),
            Some(value) => self.each(&at("requires"), Some(value), 1..=4, Self::requirement),
        };
        let set_now = match map.get("set_now") {
            None => Some(Vec::new()),
            Some(value) => self.ids(&at("set_now"), Some(value), 1..=4),
        };
        Some(Command {
            id: id?,
            record_schema_id: record_schema_id?,
            create: operation?.as_str() == "create",
            writable: writable?,
            transitions: transitions?,
            initial: initial?,
            requires: requires?,
            set_now: set_now?,
        })
    }

    /// `$defs.requirement`: a guard with an optional `via` whose literal may be
    /// the server-time `now`. Only a `requires` entry is walked here, so `via`
    /// and `now` anywhere else stay outside the grammar.
    fn requirement(&mut self, path: &str, value: &Value) -> Option<Requirement> {
        let map = self.object(path, value, &["field_id", "comparison", "value"], &["via"])?;
        let at = |key: &str| member(path, key);
        let field_id = self.id(&at("field_id"), map.get("field_id"));
        let comparison = self.choice(
            &at("comparison"),
            map.get("comparison"),
            &COMPARISONS,
            Some(AdmissionError::UnregisteredOperator),
        );
        let via = present(map.get("via").map(|v| self.id(&at("via"), Some(v))));
        let literal = match map.get("value") {
            None => None,
            Some(literal) if literal.get("type").and_then(Value::as_str) == Some("now") => {
                let path = at("value");
                let now = self.object(&path, literal, &["type"], &["offset_seconds"]);
                if let Some(offset) = now.and_then(|now| now.get("offset_seconds")) {
                    self.offset_seconds(&member(&path, "offset_seconds"), offset);
                }
                now.map(|_| None)
            }
            Some(literal) => self.literal(&at("value"), literal).map(Some),
        };
        Some(Requirement {
            via: via?,
            field_id: field_id?,
            ordering: !matches!(comparison?.as_str(), "eq" | "ne"),
            literal: literal?,
        })
    }

    fn transition(&mut self, path: &str, value: &Value) -> Option<Transition> {
        let map = self.object(path, value, &["field_id", "from", "to"], &["when"])?;
        let at = |key: &str| member(path, key);
        let field_id = self.id(&at("field_id"), map.get("field_id"));
        let from = self.id(&at("from"), map.get("from"));
        let to = self.id(&at("to"), map.get("to"));
        let when = match map.get("when") {
            None => Some(None),
            Some(value) => self.guard(&at("when"), value).map(Some),
        };
        Some(Transition {
            field_id: field_id?,
            from: from?,
            to: to?,
            when: when?,
        })
    }

    fn initial(&mut self, path: &str, value: &Value) -> Option<Initial> {
        let map = self.object(path, value, &["field_id", "value"], &["when"])?;
        let at = |key: &str| member(path, key);
        let field_id = self.id(&at("field_id"), map.get("field_id"));
        let initial = self.id(&at("value"), map.get("value"));
        let when = match map.get("when") {
            None => Some(None),
            Some(value) => self.guard(&at("when"), value).map(Some),
        };
        Some(Initial {
            field_id: field_id?,
            value: initial?,
            when: when?,
        })
    }

    fn guard(&mut self, path: &str, value: &Value) -> Option<Guard> {
        let map = self.object(path, value, &["field_id", "comparison", "value"], &[])?;
        let at = |key: &str| member(path, key);
        let field_id = self.id(&at("field_id"), map.get("field_id"));
        let comparison = self.choice(
            &at("comparison"),
            map.get("comparison"),
            &COMPARISONS,
            Some(AdmissionError::UnregisteredOperator),
        );
        let literal = self.child(&at("value"), map.get("value"), Self::literal);
        Some(Guard {
            field_id: field_id?,
            ordering: !matches!(comparison?.as_str(), "eq" | "ne"),
            literal: literal?,
        })
    }

    fn link(&mut self, path: &str, value: &Value) -> Option<Link> {
        let map = self.object(path, value, &["from_view", "to_view", "input_id"], &[])?;
        let at = |key: &str| member(path, key);
        let from_view = self.id(&at("from_view"), map.get("from_view"));
        let to_view = self.id(&at("to_view"), map.get("to_view"));
        let input_id = self.id(&at("input_id"), map.get("input_id"));
        Some(Link {
            from_view: from_view?,
            to_view: to_view?,
            input_id: input_id?,
        })
    }

    fn position(&mut self, path: &str, value: &Value) -> Option<Position> {
        let map = self.object(path, value, &["view_id", "column", "row", "width"], &[])?;
        let at = |key: &str| member(path, key);
        let view_id = self.id(&at("view_id"), map.get("view_id"));
        let column = self.integer(&at("column"), map.get("column"), 0..=11);
        self.integer(&at("row"), map.get("row"), 0..=100);
        let width = self.integer(&at("width"), map.get("width"), 1..=12);
        Some(Position {
            view_id: view_id?,
            column: column?,
            width: width?,
        })
    }
}

type Fields<'a> = BTreeMap<&'a str, BTreeMap<&'a str, &'a Field>>;

impl Walk {
    /// `$defs.query_receipt` (schema version 1) as `validate.py` checks it.
    fn receipt(&mut self, value: &Value, shared: bool) {
        #[rustfmt::skip]
        const REQUIRED: [&str; 21] = [
            "kind", "schema_version", "organization_id", "app_id", "work_id", "mode",
            "definition_digest", "view_id", "operator_version", "source_revisions",
            "record_snapshot_sequence", "parameters", "principal_id", "membership_epoch",
            "policy_epoch", "filter_epoch", "result_digest", "partial", "truncated_page",
            "total_scope", "provenance",
        ];
        const SAFE: u64 = canonical::MAX_SAFE_INTEGER;
        let mut required = REQUIRED.to_vec();
        if shared {
            required.retain(|key| !matches!(*key, "principal_id" | "membership_epoch"));
            required.extend(["account_id", "share_id", "share_version"]);
        }
        let Some(map) = self.object("$", value, &required, &["publication_id", "digest"]) else {
            return;
        };
        let at = |key: &str| member("$", key);
        self.choice(
            &at("kind"),
            map.get("kind"),
            &[if shared {
                "shared_query_receipt"
            } else {
                "query_receipt"
            }],
            None,
        );
        self.exactly(&at("schema_version"), map.get("schema_version"), 1);
        for key in [
            "organization_id",
            "app_id",
            "work_id",
            if shared { "account_id" } else { "principal_id" },
        ] {
            self.string(&at(key), map.get(key), Grammar::Uuid);
        }
        if shared {
            self.string(&at("share_id"), map.get("share_id"), Grammar::Uuid);
            self.choice(&at("mode"), map.get("mode"), &["published"], None);
        }
        let mode = self.choice(
            &at("mode"),
            map.get("mode"),
            &["published", "synthetic_preview", "authorized_read_preview"],
            None,
        );
        if let Some(mode) = mode {
            if (mode == "published") != map.contains_key("publication_id") {
                self.fail(refused(
                    &at("publication_id"),
                    "only published receipt names publication",
                ));
            }
        }
        for key in ["definition_digest", "result_digest", "digest"] {
            self.string(&at(key), map.get(key), Grammar::Digest);
        }
        self.string(
            &at("publication_id"),
            map.get("publication_id"),
            Grammar::Uuid,
        );
        self.id(&at("view_id"), map.get("view_id"));
        self.exactly(&at("operator_version"), map.get("operator_version"), 1);
        let sources = at("source_revisions");
        if let Some(items) = self.array(&sources, map.get("source_revisions"), 0, 8) {
            let mut inputs = BTreeSet::new();
            for (index, item) in items.iter().enumerate() {
                let path = element(&sources, index);
                let required = [
                    "input_id",
                    "source_id",
                    "source_revision_id",
                    "source_digest",
                ];
                let Some(dependency) = self.object(&path, item, &required, &[]) else {
                    continue;
                };
                if let Some(input) = self.id(&member(&path, "input_id"), dependency.get("input_id"))
                {
                    if !inputs.insert(input) {
                        self.fail(refused(&path, "duplicate receipt source"));
                    }
                }
                for key in ["source_id", "source_revision_id"] {
                    self.string(&member(&path, key), dependency.get(key), Grammar::Uuid);
                }
                self.string(
                    &member(&path, "source_digest"),
                    dependency.get("source_digest"),
                    Grammar::Digest,
                );
            }
        }
        self.integer(
            &at("record_snapshot_sequence"),
            map.get("record_snapshot_sequence"),
            0..=SAFE,
        );
        let parameters = at("parameters");
        if let Some(items) = self.array(&parameters, map.get("parameters"), 0, 32) {
            let mut fields = BTreeSet::new();
            for (index, item) in items.iter().enumerate() {
                let path = element(&parameters, index);
                let Some(named) = self.object(&path, item, &["field_id", "value"], &[]) else {
                    continue;
                };
                if let Some(field) = self.id(&member(&path, "field_id"), named.get("field_id")) {
                    if !fields.insert(field) {
                        self.fail(refused(&path, "duplicate receipt parameter"));
                    }
                }
                if let Some(literal) = named.get("value") {
                    self.literal(&member(&path, "value"), literal);
                }
            }
        }
        let actor_epoch = if shared {
            "share_version"
        } else {
            "membership_epoch"
        };
        self.integer(&at(actor_epoch), map.get(actor_epoch), 1..=SAFE);
        self.integer(&at("policy_epoch"), map.get("policy_epoch"), 1..=SAFE);
        self.integer(&at("filter_epoch"), map.get("filter_epoch"), 0..=SAFE);
        if let Some(partial) = map.get("partial").filter(|p| p.as_bool() != Some(false)) {
            self.mistyped(
                &at("partial"),
                partial,
                refused(&at("partial"), "expected false"),
            );
        }
        self.boolean(&at("truncated_page"), map.get("truncated_page"));
        self.choice(
            &at("total_scope"),
            map.get("total_scope"),
            &["full_authorized_filtered_input"],
            None,
        );
        if let Some(provenance) = map.get("provenance") {
            let path = at("provenance");
            if let Some(provenance) = self.object(
                &path,
                provenance,
                &["query_digest", "predicate_digest"],
                &[],
            ) {
                for key in ["query_digest", "predicate_digest"] {
                    self.string(&member(&path, key), provenance.get(key), Grammar::Digest);
                }
            }
        }
    }
}

impl Content {
    /// validate.py `_definition`: identifiers, references, declared commands,
    /// operator typing and layout, in its order and with its messages.
    /// `new_content` is validate.py's: the authoring rules of editions
    /// impl-2026-10-31.4 and impl-2026-12-03.1 (APP-242) apply to content
    /// being made now only.
    fn references(&self, new_content: bool) -> Result<(), AdmissionError> {
        let inputs = index(
            &self.inputs,
            |input| &input.id,
            "$.content.inputs",
            "input id",
        )?;
        for (position, input) in self.inputs.iter().enumerate() {
            require(
                !input.partial_records,
                &format!("$.content.inputs[{position}].coverage"),
                "records input requires complete coverage",
            )?;
        }
        let mut fields: Fields = BTreeMap::new();
        for (position, input) in self.inputs.iter().enumerate() {
            let path = format!("$.content.inputs[{position}].fields");
            let declared = index(&input.fields, |field| &field.id, &path, "input field")?;
            fields.insert(&input.id, declared);
        }
        let record_schemas = index(
            &self.record_schemas,
            |schema| &schema.id,
            "$.content.record_schemas",
            "record schema",
        )?;
        let mut record_fields: Fields = BTreeMap::new();
        for (position, schema) in self.record_schemas.iter().enumerate() {
            let path = format!("$.content.record_schemas[{position}].fields");
            let declared = index(&schema.fields, |field| &field.id, &path, "record field")?;
            record_fields.insert(&schema.id, declared);
        }
        let views = index(&self.views, |view| &view.id, "$.content.views", "view id")?;
        let commands = index(
            &self.commands,
            |command| &command.id,
            "$.content.commands",
            "command id",
        )?;

        for (collection, contracts) in [
            ("inputs", &self.inputs),
            ("record_schemas", &self.record_schemas),
        ] {
            for (position, contract) in contracts.iter().enumerate() {
                for (slot, field) in contract.fields.iter().enumerate() {
                    if let ValueType::Reference(target) = &field.value_type {
                        let path =
                            format!("$.content.{collection}[{position}].fields[{slot}].value_type");
                        require(
                            inputs.contains_key(target.as_str()),
                            &path,
                            "unknown reference target",
                        )?;
                    }
                }
            }
        }

        // Edition impl-2026-12-03.1 (APP-242, ADR-020 §17.53): the typed engine
        // reads a multi_enum column of a records input only (§17.39), so a
        // source input that declares one is refused when its query runs. New
        // content only.
        if new_content {
            for (position, input) in self.inputs.iter().enumerate() {
                let scalar = input
                    .fields
                    .iter()
                    .all(|field| !matches!(field.value_type, ValueType::MultiEnum(_)));
                require(
                    input.record_input || scalar,
                    &format!("$.content.inputs[{position}].fields"),
                    "source input field cannot be multi_enum",
                )?;
            }
        }

        // Edition impl-2026-11-14.2 (ADR-020 C2): one entry per creator per
        // key, on an own schema only; the filer always chooses the key and a
        // key never moves, so every create writes every key field and no
        // update writes one.
        // Edition impl-2026-12-03.1 (APP-242, ADR-020 §17.51): only a filing
        // create (no transitions) chooses the key. A create with transitions
        // decides an existing entry, as an update does, so it need not list
        // the key fields (both verdicts) and new content may not list one; a
        // stored definition of edition impl-2026-11-14.2, whose transition
        // creates had to list them, keeps its verdict, and storage refuses any
        // change of a stored key (§17.48). New content also never stamps a key
        // (`set_now`) or gives one an `initial` value (§17.52).
        for (position, schema) in self.record_schemas.iter().enumerate() {
            let Some(keys) = &schema.keys else {
                continue;
            };
            let path = format!("$.content.record_schemas[{position}].one_per_creator");
            let declared = &record_fields[schema.id.as_str()];
            let known = keys.iter().all(|key| declared.contains_key(key.as_str()));
            require(known, &path, "unknown one_per_creator field")?;
            require(schema.own, &path, "one_per_creator requires visibility own")?;
            let scalar = keys
                .iter()
                .all(|key| !matches!(declared[key.as_str()].value_type, ValueType::MultiEnum(_)));
            require(scalar, &path, "one_per_creator key cannot be multi_enum")?;
            for (slot, command) in self.commands.iter().enumerate() {
                if command.record_schema_id != schema.id {
                    continue;
                }
                if new_content {
                    let mut started = command.initial.iter().flatten();
                    require(
                        !started.any(|rule| keys.contains(&rule.field_id)),
                        &format!("$.content.commands[{slot}].initial"),
                        "initial cannot name a key field",
                    )?;
                    require(
                        !command.set_now.iter().any(|field| keys.contains(field)),
                        &format!("$.content.commands[{slot}].set_now"),
                        "set_now cannot name a key field",
                    )?;
                }
                let path = format!("$.content.commands[{slot}].writable_fields");
                if command.create && command.transitions.is_empty() {
                    require(
                        keys.iter().all(|key| command.writable.contains(key)),
                        &path,
                        "a create on a keyed schema must write every key field",
                    )?;
                } else if command.create {
                    require(
                        !new_content || !keys.iter().any(|key| command.writable.contains(key)),
                        &path,
                        "a transition create on a keyed schema cannot write a key field",
                    )?;
                } else {
                    require(
                        !keys.iter().any(|key| command.writable.contains(key)),
                        &path,
                        "an update on a keyed schema cannot write a key field",
                    )?;
                }
            }
        }

        for (position, command) in self.commands.iter().enumerate() {
            let path = format!("$.content.commands[{position}]");
            let Some(schema) = record_fields.get(command.record_schema_id.as_str()) else {
                return Err(refused(&path, "unknown record schema"));
            };
            let known = command
                .writable
                .iter()
                .all(|field| schema.contains_key(field.as_str()));
            require(known, &path, "unknown writable field")?;
            // APP-113 review: one declaration per (field, from, to); storage's
            // rules would otherwise judge the duplicates' guards together.
            // Edition impl-2026-10-31.4: new content only; a stored definition
            // keeps its verdict.
            if new_content {
                let moves: BTreeSet<(&str, &str, &str)> = command
                    .transitions
                    .iter()
                    .map(|t| (t.field_id.as_str(), t.from.as_str(), t.to.as_str()))
                    .collect();
                let once = moves.len() == command.transitions.len();
                require(once, &format!("{path}.transitions"), "duplicate transition")?;
            }
            for (slot, transition) in command.transitions.iter().enumerate() {
                let path = format!("{path}.transitions[{slot}]");
                let Some(ValueType::Enum(values)) = schema
                    .get(transition.field_id.as_str())
                    .map(|field| &field.value_type)
                else {
                    return Err(refused(&path, "transition requires enum field"));
                };
                let writable = command.writable.contains(&transition.field_id);
                require(writable, &path, "transition field is not writable")?;
                let known = values.contains(&transition.from) && values.contains(&transition.to);
                require(known, &path, "unknown transition value")?;
                if let Some(guard) = &transition.when {
                    judge_guard(guard, schema, &format!("{path}.when"))?;
                }
            }
            if let Some(initial) = &command.initial {
                let path = format!("{path}.initial");
                let filing = command.create && command.transitions.is_empty();
                require(filing, &path, "initial values belong to a filing create")?;
                for (slot, rule) in initial.iter().enumerate() {
                    let path = format!("{path}[{slot}]");
                    let Some(ValueType::Enum(values)) =
                        schema.get(rule.field_id.as_str()).map(|f| &f.value_type)
                    else {
                        return Err(refused(&path, "initial requires enum field"));
                    };
                    let writable = command.writable.contains(&rule.field_id);
                    require(writable, &path, "initial field is not writable")?;
                    require(values.contains(&rule.value), &path, "unknown initial value")?;
                    if let Some(guard) = &rule.when {
                        judge_guard(guard, schema, &format!("{path}.when"))?;
                    }
                }
            }
            // Edition impl-2026-11-14.2 (ADR-020 C3): guards that must hold
            // when the command commits, and the fields the server stamps with
            // the transaction's instant (one source of a value: not writable).
            for (slot, requirement) in command.requires.iter().enumerate() {
                let path = format!("{path}.requires[{slot}]");
                judge_requirement(requirement, schema, &inputs, &fields, &path)?;
            }
            for (slot, field_id) in command.set_now.iter().enumerate() {
                let path = format!("{path}.set_now[{slot}]");
                let Some(field) = schema.get(field_id.as_str()) else {
                    return Err(refused(&path, "unknown set_now field"));
                };
                let stamped = matches!(field.value_type, ValueType::Timestamp);
                require(stamped, &path, "set_now requires a timestamp field")?;
                let writable = command.writable.contains(field_id);
                require(!writable, &path, "set_now field cannot be writable")?;
            }
            // APP-113 review: a filing create that may write an enum field
            // another command of the same record schema governs by declared
            // transitions declares that field's `initial` value, so no filing
            // starts a record at a decision outcome. Edition impl-2026-10-31.4:
            // new content only; a stored definition that predates the rule
            // keeps its verdict and storage's command-time fence refuses such a
            // start instead.
            if new_content && command.create && command.transitions.is_empty() {
                let governed: BTreeSet<&str> = self
                    .commands
                    .iter()
                    .enumerate()
                    .filter(|(other, item)| {
                        *other != position && item.record_schema_id == command.record_schema_id
                    })
                    .flat_map(|(_, item)| item.transitions.iter().map(|t| t.field_id.as_str()))
                    .collect();
                let declared: BTreeSet<&str> = command
                    .initial
                    .iter()
                    .flatten()
                    .map(|rule| rule.field_id.as_str())
                    .collect();
                let started = command
                    .writable
                    .iter()
                    .filter(|field| governed.contains(field.as_str()))
                    .all(|field| declared.contains(field.as_str()));
                require(
                    started,
                    &format!("{path}.writable_fields"),
                    "create writing a governed enum field requires initial",
                )?;
            }
        }

        for (position, view) in self.views.iter().enumerate() {
            let path = format!("$.content.views[{position}]");
            if RECORD_KINDS.contains(&view.kind.as_str()) {
                // validate.py `_record_component`, in its order and with its
                // messages; the kind's member set is the walk's.
                require(
                    view.query.is_none() && view.command_id.is_none() && !view.text,
                    &path,
                    "record component cannot carry query, command or literal text",
                )?;
                let records = view.records.as_ref().ok_or_else(|| {
                    refused(&path, "record component requires records configuration")
                })?;
                let (Some(input), Some(schema)) = (
                    inputs
                        .get(records.input.as_str())
                        .filter(|input| input.record_input),
                    record_schemas.get(records.schema.as_str()),
                ) else {
                    return Err(refused(&path, "unknown records input or schema"));
                };
                require(
                    input.fields == schema.fields,
                    &path,
                    "records input and schema fields differ",
                )?;
                let fields = &record_fields[records.schema.as_str()];
                for id in &records.columns {
                    require(
                        fields.contains_key(id.as_str()),
                        &path,
                        "unknown record component field",
                    )?;
                }
                if let Some(id) = &records.order {
                    let Some(field) = fields.get(id.as_str()) else {
                        return Err(refused(&path, "unknown record component order field"));
                    };
                    require(
                        !matches!(field.value_type, ValueType::Reference(_)),
                        &path,
                        "reference record ordering is not qualified",
                    )?;
                    require(
                        !matches!(field.value_type, ValueType::MultiEnum(_)),
                        &path,
                        "multi_enum record ordering is not qualified",
                    )?;
                }
                let measure = records
                    .measure_field
                    .as_ref()
                    .and_then(|id| fields.get(id.as_str()));
                if records.sum {
                    require(
                        measure.is_some_and(|field| {
                            matches!(
                                field.value_type,
                                ValueType::Integer { .. } | ValueType::Money
                            )
                        }),
                        &path,
                        "record sum requires integer or money",
                    )?;
                }
                if let Some(matches) = &records.matches {
                    judge_matches(matches, view, records, fields, &inputs, &path)?;
                    // Edition impl-2026-12-03.1 (APP-242, ADR-020 §17.50):
                    // `matches` counts matching entries, so it scores a
                    // person once per key only over a list that keeps one
                    // entry per creator per key, with every key field among
                    // the compared fields. New content only.
                    if new_content {
                        let Some(keys) = &schema.keys else {
                            return Err(refused(
                                &path,
                                "matches measure requires a one_per_creator schema",
                            ));
                        };
                        require(
                            keys.iter().all(|key| matches.fields.contains(key)),
                            &path,
                            "matches fields must include every key field",
                        )?;
                    }
                }
                if let Some(id) = &records.date {
                    require(
                        fields
                            .get(id.as_str())
                            .is_some_and(|f| matches!(f.value_type, ValueType::Date)),
                        &path,
                        "record trend requires date field",
                    )?;
                }
                if let Some(id) = &records.group {
                    require(
                        fields.get(id.as_str()).is_some_and(|f| {
                            matches!(
                                f.value_type,
                                ValueType::Text | ValueType::Enum(_) | ValueType::MultiEnum(_)
                            )
                        }),
                        &path,
                        "record ranking requires a text, enum or multi_enum field",
                    )?;
                }
                if view.kind == "record_ranking" {
                    require(
                        records.limit.unwrap_or(5) <= 50,
                        &path,
                        "record ranking limit exceeds bound",
                    )?;
                }
                if view.kind == "record_budget" {
                    require(
                        records.sum
                            && measure.is_some_and(|f| matches!(f.value_type, ValueType::Money)),
                        &path,
                        "record budget requires money sum",
                    )?;
                }
                if let Some(id) = &records.timestamp {
                    // Edition impl-2026-11-14.2 (ADR-020 C1): the target is
                    // `timestamp_field + offset_seconds`; `closed_when` is an
                    // APP-107 guard over the same schema.
                    require(
                        fields
                            .get(id.as_str())
                            .is_some_and(|f| matches!(f.value_type, ValueType::Timestamp)),
                        &path,
                        "countdown requires a timestamp field",
                    )?;
                    if let Some(guard) = &records.closed_when {
                        judge_guard(guard, fields, &format!("{path}.records.closed_when"))?;
                    }
                }
                continue;
            }
            require(
                view.records.is_none(),
                &path,
                "only records renderers carry records configuration",
            )?;
            if view.kind == "form" {
                let declared = view
                    .command_id
                    .as_deref()
                    .is_some_and(|command| commands.contains_key(command));
                let rule = "form requires declared command without query";
                require(declared && view.query.is_none(), &path, rule)?;
            } else {
                require(
                    view.command_id.is_none(),
                    &path,
                    "only a form invokes a command",
                )?;
            }
            if view.kind == "note" {
                require(
                    view.text && view.query.is_none(),
                    &path,
                    "note requires literal text",
                )?;
            } else {
                require(!view.text, &path, "literal text only belongs to notes")?;
            }
            if view.kind != "form" && view.kind != "note" {
                require(view.query.is_some(), &path, "data view requires query")?;
            }
            if let Some(query) = &view.query {
                query.references(&format!("{path}.query"), &fields)?;
            }
        }

        index(
            &self.record_filters,
            |filter| &filter.id,
            "$.content.record_filters",
            "record filter",
        )?;
        for filter in &self.record_filters {
            // validate.py `_record_filters`, with its messages.
            let path = "$.content.record_filters";
            require(
                !views.contains_key(filter.id.as_str()),
                path,
                "record filter id conflicts with view",
            )?;
            let records = inputs
                .get(filter.input.as_str())
                .is_some_and(|input| input.record_input);
            require(records, path, "record filter requires records input")?;
            let typed = fields[filter.input.as_str()]
                .get(filter.field.as_str())
                .is_some_and(|field| {
                    matches!(
                        (filter.kind.as_str(), &field.value_type),
                        ("text_contains", ValueType::Text)
                            | ("enum", ValueType::Enum(_))
                            | ("date_range", ValueType::Date)
                    )
                });
            require(typed, path, "record filter field type mismatch")?;
            for target in &filter.targets {
                require(
                    views.get(target.as_str()).is_some_and(|v| {
                        FILTERED_KINDS.contains(&v.kind.as_str())
                            && v.records.as_ref().is_some_and(|r| r.input == filter.input)
                    }),
                    path,
                    "record filter target scope mismatch",
                )?;
            }
        }
        let layout = index(
            &self.layout,
            |position| &position.view_id,
            "$.content.default_layout",
            "layout view",
        )?;
        let complete = layout.keys().eq(views.keys());
        require(
            complete,
            "$.content.default_layout",
            "layout must name each view exactly once",
        )?;
        for (slot, position) in self.layout.iter().enumerate() {
            let path = format!("$.content.default_layout[{slot}]");
            require(
                position.column + position.width <= 12,
                &path,
                "layout exceeds grid",
            )?;
        }
        if let Some(presentation) = &self.presentation {
            let path = "$.content.presentation";
            index(
                &presentation.sections,
                |section| &section.id,
                path,
                "presentation section",
            )?;
            index(
                &presentation.actions,
                |action| &action.id,
                path,
                "presentation action",
            )?;
            let mut placed = BTreeSet::new();
            for section in &presentation.sections {
                for id in &section.components {
                    require(
                        placed.insert(id.as_str()),
                        path,
                        "duplicate presentation component",
                    )?;
                    require(
                        views.contains_key(id.as_str()),
                        path,
                        "unknown presentation component",
                    )?;
                }
            }
            let mut targets = BTreeSet::new();
            let mut reachable = placed.clone();
            for action in &presentation.actions {
                require(
                    views.contains_key(action.target.as_str()),
                    path,
                    "unknown presentation action target",
                )?;
                require(
                    targets.insert((action.dialog, action.target.as_str())),
                    path,
                    "duplicate presentation action target",
                )?;
                if action.dialog {
                    reachable.insert(action.target.as_str());
                } else if !presentation.sections.is_empty() {
                    require(
                        placed.contains(action.target.as_str()),
                        path,
                        "navigation target is not placed",
                    )?;
                }
            }
            if !presentation.sections.is_empty() {
                require(
                    reachable.len() == views.len(),
                    path,
                    "presentation must reach every view",
                )?;
            }
            // Edition impl-2026-12-03.2 (APP-170, ADR-018 amendment of
            // 2026-12-03): validate.py `_presentation`'s `hidden` rules, in
            // its order and with its messages. A hidden view keeps its
            // layout position and its section, so the rules above judge it
            // as before; what stays on the page must still work.
            if !presentation.hidden.is_empty() {
                let hidden: BTreeSet<&str> =
                    presentation.hidden.iter().map(String::as_str).collect();
                require(
                    hidden.iter().all(|id| views.contains_key(*id)),
                    path,
                    "unknown hidden component",
                )?;
                require(
                    presentation.hidden.windows(2).all(|pair| pair[0] < pair[1]),
                    path,
                    "hidden components out of order",
                )?;
                let shown = if presentation.sections.is_empty() {
                    views.keys().any(|id| !hidden.contains(*id))
                } else {
                    placed.iter().any(|id| !hidden.contains(*id))
                };
                require(shown, path, "presentation must show a component")?;
                for action in &presentation.actions {
                    require(
                        !hidden.contains(action.target.as_str()),
                        path,
                        "hidden component is an action target",
                    )?;
                }
                for filter in &self.record_filters {
                    require(
                        filter
                            .targets
                            .iter()
                            .any(|target| !hidden.contains(target.as_str())),
                        path,
                        "record filter has no visible target",
                    )?;
                }
            }
        }
        for (slot, link) in self.links.iter().enumerate() {
            let known = views.contains_key(link.from_view.as_str())
                && views.contains_key(link.to_view.as_str())
                && inputs.contains_key(link.input_id.as_str());
            require(
                known,
                &format!("$.content.links[{slot}]"),
                "unknown link target",
            )?;
        }
        Ok(())
    }
}

impl Query {
    fn references(&self, path: &str, fields: &Fields<'_>) -> Result<(), AdmissionError> {
        let known = self
            .inputs
            .iter()
            .all(|input| fields.contains_key(input.as_str()));
        require(known, path, "query names unknown input")?;
        if let Some((start, end)) = &self.window {
            // Fixed-width UTC instants order as text.
            require(
                start < end,
                &format!("{path}.window"),
                "time window must be increasing",
            )?;
        }
        let mut measures: BTreeSet<&str> = BTreeSet::new();
        for (position, operation) in self.operations.iter().enumerate() {
            let path = format!("{path}.operations[{position}]");
            let lookup = |reference: &FieldRef| self.lookup(fields, reference, &path);
            match operation {
                Operation::Project(references) => {
                    for reference in references {
                        lookup(reference)?;
                    }
                }
                Operation::Filter(reference, literal) => {
                    let field = lookup(reference)?;
                    let compatible = compatible(literal, field);
                    require(compatible, &path, "filter value type/unit mismatch")?;
                    // Edition impl-2026-11-14.2 (ADR-020 C6): a typed filter
                    // never compares a multi-select.
                    let scalar = !matches!(field.value_type, ValueType::MultiEnum(_));
                    require(scalar, &path, "filter field cannot be multi_enum")?;
                }
                Operation::Aggregate {
                    group_by,
                    measures: declared,
                } => {
                    for reference in group_by {
                        lookup(reference)?;
                    }
                    index(
                        declared,
                        |measure| &measure.id,
                        &format!("{path}.measures"),
                        "measure id",
                    )?;
                    for measure in declared {
                        let field = lookup(&measure.field)?;
                        if measure.sum {
                            let numeric = matches!(
                                field.value_type,
                                ValueType::Integer { .. }
                                    | ValueType::Decimal { .. }
                                    | ValueType::Money
                            );
                            require(numeric, &path, "sum requires numeric field")?;
                        }
                        require(
                            measures.insert(&measure.id),
                            &path,
                            "duplicate derived measure",
                        )?;
                    }
                }
                Operation::Sort { keys, tiebreak } => {
                    for reference in keys {
                        lookup(reference)?;
                    }
                    lookup(tiebreak)?;
                }
                Operation::Limit => {}
                Operation::TimeBucket(reference) => {
                    let timestamp = lookup(reference)?.value_type == ValueType::Timestamp;
                    require(timestamp, &path, "time bucket requires timestamp")?;
                }
                Operation::Lookup { left, right, cidr } => {
                    let (left, right) = (lookup(left)?, lookup(right)?);
                    require(
                        left.value_type == right.value_type,
                        &path,
                        "lookup type mismatch",
                    )?;
                    if *cidr {
                        let text = left.value_type == ValueType::Text;
                        require(text, &path, "CIDR requires text fields")?;
                    }
                }
                Operation::Ratio {
                    numerator,
                    denominator,
                    output,
                } => {
                    let declared = measures.contains(numerator.as_str());
                    require(declared, &path, "ratio requires prior declared numerator")?;
                    match denominator {
                        Denominator::Measure(denominator) => {
                            let declared = measures.contains(denominator.as_str());
                            require(declared, &path, "ratio requires prior declared denominator")?;
                        }
                        Denominator::Constant => {}
                        Denominator::WindowMinutes => {
                            let Some((start, end)) = &self.window else {
                                return Err(refused(
                                    &path,
                                    "window_minutes denominator requires a window",
                                ));
                            };
                            let span = epoch_seconds(end) - epoch_seconds(start);
                            require(
                                span % 60 == 0,
                                &path,
                                "window must be a whole number of minutes",
                            )?;
                        }
                    }
                    require(measures.insert(output), &path, "duplicate derived measure")?;
                }
            }
        }
        Ok(())
    }

    /// validate.py `lookup`: a field of one of this query's own inputs.
    fn lookup<'f>(
        &self,
        fields: &Fields<'f>,
        reference: &FieldRef,
        path: &str,
    ) -> Result<&'f Field, AdmissionError> {
        let declared = self.inputs.contains(&reference.input);
        require(declared, path, "field uses undeclared query input")?;
        fields
            .get(reference.input.as_str())
            .and_then(|input| input.get(reference.field.as_str()))
            .copied()
            .ok_or_else(|| refused(path, "unknown query field"))
    }
}

/// Seconds since 1970-01-01T00:00:00Z of an admitted `YYYY-MM-DDTHH:MM:SSZ`
/// instant (proleptic Gregorian days from civil date).
fn epoch_seconds(instant: &str) -> i64 {
    let bytes = instant.as_bytes();
    let field = |range: std::ops::Range<usize>| i64::from(number(&bytes[range]).unwrap_or(0));
    let (year, month, day) = (field(0..4), field(5..7), field(8..10));
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    days * 86_400 + field(11..13) * 3600 + field(14..16) * 60 + field(17..19)
}

/// Reduces two exact decimal integers, each at most [`MAX_RATIONAL_DIGITS`]
/// digits, to the canonical `exact_rational` value of edition impl-2026-10-29.2
/// (`{"type": "exact_rational", "numerator", "denominator"}` in lowest terms
/// with a positive denominator), as validate.py `exact_rational` does. The
/// engine's integer sums arrive as decimal strings (ADR-009 D9.7).
pub fn exact_rational(numerator: &str, denominator: &str) -> Result<Value, AdmissionError> {
    let (negative, numerator) = signed_decimal("$.numerator", numerator)?;
    let (flip, denominator) = signed_decimal("$.denominator", denominator)?;
    require(denominator != 0, "$.denominator", "zero denominator")?;
    let divisor = gcd(numerator, denominator);
    let (numerator, denominator) = (numerator / divisor, denominator / divisor);
    let sign = if negative != flip && numerator != 0 {
        "-"
    } else {
        ""
    };
    Ok(serde_json::json!({
        "type": "exact_rational",
        "numerator": format!("{sign}{numerator}"),
        "denominator": denominator.to_string(),
    }))
}

/// Checks one `$defs.exact_rational` value: the closed shape, a canonical
/// signed numerator and positive denominator of at most 38 digits each, and
/// lowest terms (validate.py `validate_exact_rational`).
pub fn check_exact_rational(value: &Value) -> Result<(), AdmissionError> {
    let map = value
        .as_object()
        .ok_or_else(|| refused("$", "expected an object"))?;
    for key in map.keys() {
        require(
            ["type", "numerator", "denominator"].contains(&key.as_str()),
            &member("$", key),
            "unknown field",
        )?;
    }
    require(
        map.get("type").and_then(Value::as_str) == Some("exact_rational"),
        "$.type",
        "expected exact_rational",
    )?;
    let numerator = map
        .get("numerator")
        .and_then(Value::as_str)
        .filter(|text| Grammar::Integer.admits(text))
        .ok_or_else(|| refused("$.numerator", Grammar::Integer.rule()))?;
    let denominator = map
        .get("denominator")
        .and_then(Value::as_str)
        .filter(|text| digits(text, MAX_RATIONAL_DIGITS))
        .ok_or_else(|| {
            refused(
                "$.denominator",
                "expected a positive integer of at most 38 digits",
            )
        })?;
    let (_, numerator) = signed_decimal("$.numerator", numerator)?;
    let (_, denominator) = signed_decimal("$.denominator", denominator)?;
    require(
        gcd(numerator, denominator) == 1,
        "$",
        "exact_rational must be in lowest terms",
    )
}

/// A canonical decimal integer (`0`, or an optional `-` and `[1-9][0-9]*`) of
/// at most [`MAX_RATIONAL_DIGITS`] digits, as its sign and magnitude.
fn signed_decimal(path: &str, text: &str) -> Result<(bool, u128), AdmissionError> {
    let (negative, magnitude) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let canonical = (magnitude == "0" && !negative) || digits(magnitude, usize::MAX);
    require(canonical, path, "expected a decimal integer")?;
    require(
        magnitude.len() <= MAX_RATIONAL_DIGITS,
        path,
        "exact_rational exceeds 38 digits",
    )?;
    // At most 38 decimal digits always fit: 10^38 - 1 < 2^127.
    let value = magnitude
        .bytes()
        .fold(0_u128, |value, digit| value * 10 + u128::from(digit - b'0'));
    Ok((negative, value))
}

fn gcd(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// validate.py `_guard` (APP-107 amendment): a known field of the same
/// record schema, a typed non-null literal compatible with it, and an
/// ordering comparison only over an ordered field.
fn judge_guard(
    guard: &Guard,
    schema: &BTreeMap<&str, &Field>,
    path: &str,
) -> Result<(), AdmissionError> {
    let Some(field) = schema.get(guard.field_id.as_str()) else {
        return Err(refused(path, "unknown guard field"));
    };
    judge_typed(guard.ordering, &guard.literal, field, path)
}

/// validate.py `_guard` after its field lookup: a typed non-null literal, never
/// a multi_enum field (edition impl-2026-11-14.2), ordering only over an
/// ordered field.
fn judge_typed(
    ordering: bool,
    literal: &Literal,
    field: &Field,
    path: &str,
) -> Result<(), AdmissionError> {
    let typed = !matches!(literal, Literal::Null) && compatible(literal, field);
    require(typed, path, "guard value type/unit mismatch")?;
    let scalar = !matches!(field.value_type, ValueType::MultiEnum(_));
    require(scalar, path, "guard field cannot be multi_enum")?;
    let ordered = matches!(
        field.value_type,
        ValueType::Integer { .. }
            | ValueType::Decimal { .. }
            | ValueType::Money
            | ValueType::Date
            | ValueType::Timestamp
    );
    require(
        !ordering || ordered,
        path,
        "guard comparison requires an ordered field",
    )
}

/// validate.py `_requirement` (edition impl-2026-11-14.2, ADR-020 C3): without
/// `via` an APP-107 guard over this record; with `via` a reference field of
/// this record whose target is a records input of the definition, the guard
/// typed against that input's field. `now` needs a timestamp field.
fn judge_requirement(
    requirement: &Requirement,
    schema: &BTreeMap<&str, &Field>,
    inputs: &BTreeMap<&str, &Contract>,
    fields: &Fields<'_>,
    path: &str,
) -> Result<(), AdmissionError> {
    let declared = match &requirement.via {
        None => schema,
        Some(via) => {
            let Some(ValueType::Reference(target)) =
                schema.get(via.as_str()).map(|field| &field.value_type)
            else {
                return Err(refused(path, "via requires a reference field"));
            };
            let records = inputs
                .get(target.as_str())
                .is_some_and(|input| input.record_input);
            require(records, path, "via target must be a records input")?;
            &fields[target.as_str()]
        }
    };
    let Some(field) = declared.get(requirement.field_id.as_str()) else {
        return Err(refused(path, "unknown guard field"));
    };
    match &requirement.literal {
        None => require(
            matches!(field.value_type, ValueType::Timestamp),
            path,
            "now requires a timestamp field",
        ),
        Some(literal) => judge_typed(requirement.ordering, literal, field, path),
    }
}

/// validate.py `_record_component`'s `matches` rules (edition
/// impl-2026-11-14.2, ADR-020 C4): a summary or ranking; another records input
/// as the key; each field in both, of one value type, never multi_enum.
fn judge_matches(
    matches: &Matches,
    view: &View,
    records: &RecordComponent,
    fields: &BTreeMap<&str, &Field>,
    inputs: &BTreeMap<&str, &Contract>,
    path: &str,
) -> Result<(), AdmissionError> {
    require(
        matches!(view.kind.as_str(), "record_summary" | "record_ranking"),
        path,
        "matches measure belongs to a summary or ranking",
    )?;
    let key = inputs
        .get(matches.key_input.as_str())
        .filter(|input| input.record_input)
        .ok_or_else(|| refused(path, "matches key input must be a records input"))?;
    require(
        matches.key_input != records.input,
        path,
        "matches key input must differ from the component input",
    )?;
    for id in &matches.fields {
        let (Some(field), Some(keyed)) = (
            fields.get(id.as_str()),
            key.fields.iter().find(|field| field.id == *id),
        ) else {
            return Err(refused(path, "unknown matches field"));
        };
        require(
            field.value_type == keyed.value_type,
            path,
            "matches field types differ",
        )?;
        require(
            !matches!(field.value_type, ValueType::MultiEnum(_)),
            path,
            "matches field cannot be multi_enum",
        )?;
    }
    Ok(())
}

/// validate.py `compatible`: a filter literal against the field it compares.
fn compatible(literal: &Literal, field: &Field) -> bool {
    match (literal, &field.value_type) {
        (Literal::Null, _) => field.nullable,
        (Literal::Text, ValueType::Text)
        | (Literal::Boolean, ValueType::Boolean)
        | (Literal::Date, ValueType::Date)
        | (Literal::Timestamp, ValueType::Timestamp)
        | (Literal::Money, ValueType::Money) => true,
        (Literal::Integer { unit }, ValueType::Integer { unit: declared }) => unit == declared,
        (
            Literal::Decimal { unit, scale },
            ValueType::Decimal {
                unit: declared,
                scale: places,
            },
        ) => unit == declared && scale == places,
        (Literal::Enum(value), ValueType::Enum(values)) => values.contains(value),
        (Literal::Reference(input), ValueType::Reference(target)) => input == target,
        // Edition impl-2026-11-14.2 (ADR-020 C6): a subset of the declared
        // values in declaration order (the walk refused empty and repeated
        // selections).
        (Literal::MultiEnum(picked), ValueType::MultiEnum(declared)) => {
            let positions: Option<Vec<usize>> = picked
                .iter()
                .map(|value| declared.iter().position(|item| item == value))
                .collect();
            positions.is_some_and(|positions| positions.windows(2).all(|pair| pair[0] < pair[1]))
        }
        _ => false,
    }
}

/// validate.py `unique`: items by id, refusing the first duplicate.
fn index<'a, T>(
    items: &'a [T],
    id: fn(&'a T) -> &'a String,
    path: &str,
    label: &str,
) -> Result<BTreeMap<&'a str, &'a T>, AdmissionError> {
    let mut map = BTreeMap::new();
    for (position, item) in items.iter().enumerate() {
        if map.insert(id(item).as_str(), item).is_some() {
            return Err(refused(
                &element(path, position),
                &format!("duplicate {label}"),
            ));
        }
    }
    Ok(map)
}

fn require(condition: bool, path: &str, rule: &str) -> Result<(), AdmissionError> {
    if condition {
        Ok(())
    } else {
        Err(refused(path, rule))
    }
}

fn refused(path: &str, rule: &str) -> AdmissionError {
    AdmissionError::Encoding(format!("{path}: {rule}"))
}

/// `path.key`; an over-long undeclared key is shortened in the report.
fn member(path: &str, key: &str) -> String {
    match key.get(..64) {
        Some(prefix) if key.len() > 64 => format!("{path}.{prefix}..."),
        _ => format!("{path}.{key}"),
    }
}

fn element(path: &str, index: usize) -> String {
    format!("{path}[{index}]")
}

fn sorted(map: &Map<String, Value>) -> Vec<(&str, &Value)> {
    let mut entries: Vec<(&str, &Value)> = map
        .iter()
        .map(|(key, value)| (key.as_str(), value))
        .collect();
    entries.sort_unstable_by_key(|(key, _)| *key);
    entries
}

/// An optional member: absent is `Some(None)`; present, it is `None` unless built.
fn present<T>(member: Option<Option<T>>) -> Option<Option<T>> {
    match member {
        None => Some(None),
        Some(built) => built.map(Some),
    }
}

fn names_authority(key: &str) -> bool {
    key.split('_').any(|word| AUTHORITY_WORDS.contains(&word))
}

fn names_executable(key: &str) -> bool {
    key.split('_').any(|word| EXECUTABLE_WORDS.contains(&word))
}

/// Script, markup, SQL, URL or filesystem-path syntax. Consulted only for a
/// string the grammar already refused, never for free text, so it selects the
/// reported reason and never admits anything itself.
fn executable_shape(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|word| !word.is_empty())
        .collect();
    let has = |word: &str| words.contains(&word);
    let any = |list: &[&str]| list.iter().any(|word| has(word));
    let markup = text.contains(['<', '>', '`', '{', '}']) || text.contains("=>") || calls(text);
    let sql = text.contains(';')
        || text.contains("--")
        || text.contains("/*")
        || (has("select") && any(&["from", "into"]))
        || (has("insert") && has("into"))
        || (has("delete") && has("from"))
        || (has("update") && has("set"))
        || (has("union") && has("select"))
        || (any(&["drop", "create", "alter", "truncate"])
            && any(&[
                "table", "database", "schema", "role", "user", "index", "view", "function",
            ]))
        || (any(&["grant", "revoke"]) && any(&["on", "to", "from"]));
    let scheme = ["javascript:", "vbscript:", "data:", "file:"]
        .iter()
        .any(|scheme| lower.trim_start().starts_with(scheme));
    markup || sql || scheme || text.contains("://") || filesystem_path(text)
}

/// An identifier or `$` immediately followed by `(`: a call or substitution.
fn calls(text: &str) -> bool {
    text.as_bytes().windows(2).any(|pair| {
        pair[1] == b'(' && (pair[0].is_ascii_alphanumeric() || pair[0] == b'_' || pair[0] == b'$')
    })
}

/// Absolute, home-relative, dot-relative, traversing, multi-segment or drive paths.
fn filesystem_path(text: &str) -> bool {
    text.starts_with(['/', '~'])
        || text.contains('\\')
        || text.contains("./")
        || text == ".."
        || text.matches('/').count() > 1
        || matches!(text.as_bytes(), [letter, b':', b'/', ..] if letter.is_ascii_alphabetic())
}

/// Declared string grammars of the contract (`schema.py` patterns and formats).
#[derive(Clone, Copy)]
enum Grammar {
    Id,
    Uuid,
    Digest,
    Integer,
    Positive,
    Time,
    Date,
}

impl Grammar {
    fn admits(self, text: &str) -> bool {
        match self {
            Self::Id => {
                let bytes = text.as_bytes();
                (1..=64).contains(&bytes.len())
                    && bytes[0].is_ascii_lowercase()
                    && bytes.iter().all(|byte| {
                        byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'_'
                    })
            }
            Self::Uuid => {
                let bytes = text.as_bytes();
                bytes.len() == 36
                    && bytes
                        .iter()
                        .enumerate()
                        .all(|(position, byte)| match position {
                            8 | 13 | 18 | 23 => *byte == b'-',
                            _ => lower_hex(*byte),
                        })
                    && matches!(bytes[14], b'4' | b'7')
                    && matches!(bytes[19], b'8' | b'9' | b'a' | b'b')
            }
            Self::Digest => text
                .strip_prefix("sha256:")
                .is_some_and(|hex| hex.len() == 64 && hex.bytes().all(lower_hex)),
            Self::Integer => text == "0" || digits(text.strip_prefix('-').unwrap_or(text), 38),
            Self::Positive => digits(text, 18),
            Self::Time => {
                let bytes = text.as_bytes();
                bytes.len() == 20
                    && bytes[10] == b'T'
                    && bytes[19] == b'Z'
                    && calendar_date(&bytes[..10])
                    && clock(&bytes[11..19])
            }
            Self::Date => calendar_date(text.as_bytes()),
        }
    }

    fn rule(self) -> &'static str {
        match self {
            Self::Id => "expected an identifier [a-z][a-z0-9_]{0,63}",
            Self::Uuid => "expected a lowercase version 4 or 7 UUID",
            Self::Digest => "expected sha256: and 64 lowercase hex digits",
            Self::Integer => "expected a canonical integer of at most 38 digits",
            Self::Positive => "expected a positive integer of at most 18 digits",
            Self::Time => "expected a UTC instant YYYY-MM-DDTHH:MM:SSZ",
            Self::Date => "expected a calendar date YYYY-MM-DD",
        }
    }
}

fn lower_hex(byte: u8) -> bool {
    byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)
}

/// `[1-9][0-9]*` of at most `max` digits.
fn digits(text: &str, max: usize) -> bool {
    let bytes = text.as_bytes();
    (1..=max).contains(&bytes.len()) && bytes[0] != b'0' && bytes.iter().all(u8::is_ascii_digit)
}

fn number(bytes: &[u8]) -> Option<u32> {
    let mut value = 0;
    for &byte in bytes {
        if !byte.is_ascii_digit() {
            return None;
        }
        value = value * 10 + u32::from(byte - b'0');
    }
    Some(value)
}

/// `YYYY-MM-DD` naming a real day in years 1 to 9999 (Python `date.fromisoformat`).
fn calendar_date(bytes: &[u8]) -> bool {
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let (Some(year), Some(month), Some(day)) = (
        number(&bytes[..4]),
        number(&bytes[5..7]),
        number(&bytes[8..]),
    ) else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    year >= 1 && (1..=days).contains(&day)
}

/// `HH:MM:SS` within one day; leap seconds are outside this edition.
fn clock(bytes: &[u8]) -> bool {
    bytes.len() == 8
        && bytes[2] == b':'
        && bytes[5] == b':'
        && number(&bytes[..2]).is_some_and(|hour| hour <= 23)
        && number(&bytes[3..5]).is_some_and(|minute| minute <= 59)
        && number(&bytes[6..]).is_some_and(|second| second <= 59)
}
