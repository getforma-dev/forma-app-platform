//! APP-012 authorized typed query (design §§6.3, 7.2; C06, P06; ADR-007
//! D7.10, D7.9; ADR-004 order). Plan Task 9's `Data::run_query` and
//! `Data::release_result`.
//!
//! `run_query` is one READ COMMITTED transaction on the data role in ADR-004
//! order: the member precheck (current membership, epoch and trial
//! entitlement, then `record_read` on the saved work, which includes `run` on
//! its app and live `source_read` on every dependency), the `genui_lock`
//! fence, the saved work's pinned publication and version under
//! `lock_work_revision`, the publication's stored definition re-admitted
//! (APP-010), the view's typed query, the bound source revision of its one
//! input under that member's own `source_read`, every source dependency of
//! the work (the contract's receipt `source_revisions`; APP-012 review M3),
//! and the record snapshot sequence. It returns a [`QueryRun`]: everything
//! the engine child and the receipt need, and nothing a caller can forge (no
//! public constructor).
//!
//! Authorization is judged before engine admission (this transaction: the
//! engine only ever receives a `QueryRun`), at execution (the engine child
//! re-checks the cached revision's digest) and at delivery by
//! `release_result`, a second precheck and fence that must still see the same
//! publication, work version, binding, live revision and policy version, so a
//! revocation or a foreign scope between execution and delivery denies the
//! release (C07).
//!
//! Parameters are closed (`parse_parameters`): an optional half-open
//! `window` on the events time field (each bound a contract `TIMESTAMP` under
//! the admission validator's rule, so an impossible date such as `2026-02-31`
//! or year `0000` is refused before anything runs; APP-012 review M2), an
//! optional `destination` equality filter and the client's `filter_epoch`.
//! They are applied to the view's stored query here, so the engine receives
//! one effective typed query whose digest is the receipt's
//! `predicate_digest`; the stored view query's digest is its `query_digest`.
//! No money, ratio or lookup is ever added. The effective query is always in
//! its normal form (`admission::digest::normal_query`, APP-020), so one
//! query has one `predicate_digest` however its filters were spelled; the
//! stored view's `query_digest` stays the identity of the value as authored.
//!
//! ADR-011 pitch library (APP-094): a view reads one `source` input of any
//! admitted contract shape, not only `events_v1`. The run carries that input
//! contract's `fields` (from the re-admitted definition, never the client) to
//! the engine, which types every column and literal from them. The window
//! parameter applies to the field named `time` (a timestamp) and the
//! `destination` parameter to a text field of that name; for an input without
//! them the parameter is refused (`Denied`), never silently dropped, so a
//! receipt's `parameters` are always what ran. [`Data::library_catalog`]
//! lists the admitted library apps the member may open now, joined with the
//! router sidecar `contracts/fixtures/library/catalog.json`.
use super::{
    authorization::{Action, Permit, Resource, Transaction},
    definitions::{stored_content, stored_contents},
    pool::Data,
    require, valid_id, Error, Result, TrustedRequest,
};
use crate::{
    admission::{self, digest},
    query::worker::{integer_backed, typed_column_types, ColumnType},
};
use serde_json::{json, Value};
use std::{collections::BTreeMap, time::Duration};
use tokio::time::Instant;
use tokio_postgres::Row;

/// ADR-007 D7.14 handler deadline; each transaction here stays inside it.
pub const QUERY_HANDLER_DEADLINE: Duration = Duration::from_secs(5);
/// Largest safe integer (forma-json-v1) for the client's filter epoch.
const MAX_SAFE: i64 = 9_007_199_254_740_991;

/// The one source revision a Phase 1 query reads (APP-005's qualified subset
/// has one registered input).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RunSource {
    input: String,
    source: String,
    revision: String,
    normalized_digest: String,
}
impl RunSource {
    pub fn input(&self) -> &str {
        &self.input
    }
    pub fn source(&self) -> &str {
        &self.source
    }
    pub fn revision(&self) -> &str {
        &self.revision
    }
    /// SHA-256 of the revision's `part.parquet` (ADR-009 D9.3), as stored in
    /// `source_revisions` and bound by the work.
    pub fn normalized_digest(&self) -> &str {
        &self.normalized_digest
    }
    /// ADR-009 B1 object key of the normalized revision.
    pub fn object_key(&self, organization: &str) -> String {
        format!(
            "o/{organization}/s/{}/r/{}/part.parquet",
            self.source, self.revision
        )
    }
}

/// Explicit attribution; a guest is never a member of the resource organization.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum QueryActor {
    Member,
    Guest {
        account: String,
        share: String,
        version: i64,
    },
}

/// An authorized, not yet released query: the identities its receipt pins.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QueryRun {
    pub(super) actor: QueryActor,
    pub(super) organization: String,
    pub(super) principal: String,
    pub(super) membership_epoch: i64,
    pub(super) app: String,
    pub(super) work: String,
    pub(super) work_version: i64,
    pub(super) publication: String,
    pub(super) definition_digest: String,
    pub(super) policy_epoch: i64,
    pub(super) view: String,
    pub(super) view_query: Value,
    pub(super) query: Value,
    pub(super) parameters: Vec<Value>,
    pub(super) filter_epoch: i64,
    pub(super) record_snapshot_sequence: i64,
    pub(super) source: Option<RunSource>,
    pub(super) records: Option<super::record_query::RecordQuerySnapshot>,
    pub(super) dependencies: Vec<RunSource>,
    pub(super) fields: Vec<Value>,
}
impl QueryRun {
    pub fn actor(&self) -> &QueryActor {
        &self.actor
    }
    pub fn organization(&self) -> &str {
        &self.organization
    }
    pub fn principal(&self) -> &str {
        &self.principal
    }
    pub fn membership_epoch(&self) -> i64 {
        self.membership_epoch
    }
    pub fn app(&self) -> &str {
        &self.app
    }
    pub fn work(&self) -> &str {
        &self.work
    }
    pub fn work_version(&self) -> i64 {
        self.work_version
    }
    pub fn publication(&self) -> &str {
        &self.publication
    }
    pub fn definition_digest(&self) -> &str {
        &self.definition_digest
    }
    /// The publication's policy version: the policy epoch the run was
    /// authorized under (0002 keeps no separate policy epoch).
    pub fn policy_epoch(&self) -> i64 {
        self.policy_epoch
    }
    pub fn view(&self) -> &str {
        &self.view
    }
    /// The view's stored typed query (`provenance.query_digest`).
    pub fn view_query(&self) -> &Value {
        &self.view_query
    }
    /// The effective typed query sent to the engine (`predicate_digest`).
    pub fn query(&self) -> &Value {
        &self.query
    }
    /// Receipt `parameters`: named values in `field_id` order.
    pub fn parameters(&self) -> &[Value] {
        &self.parameters
    }
    pub fn filter_epoch(&self) -> i64 {
        self.filter_epoch
    }
    pub fn record_snapshot_sequence(&self) -> i64 {
        self.record_snapshot_sequence
    }
    /// The one source revision the engine reads.
    pub fn source(&self) -> Option<&RunSource> {
        self.source.as_ref()
    }
    pub fn records(&self) -> Option<&super::record_query::RecordQuerySnapshot> {
        self.records.as_ref()
    }
    /// Every source dependency of the work (`work_source_dependencies`, in
    /// `input_id` order), the read one included: the receipt's
    /// `source_revisions` (contract `validate_bundle`: a receipt lists the
    /// work's source dependencies; APP-012 review M3). Each was a live
    /// revision under the member's `source_read` at the precheck.
    pub fn dependencies(&self) -> &[RunSource] {
        &self.dependencies
    }
    /// The read input's contract `fields` (id, value type, nullability), from
    /// the re-admitted definition: the engine types its columns from them.
    pub fn fields(&self) -> &[Value] {
        &self.fields
    }

    /// A run for engine and receipt unit tests only; never reachable from a
    /// request (the test executable only). The read source is the work's one
    /// dependency.
    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn for_tests(
        organization: &str,
        principal: &str,
        app: &str,
        work: &str,
        publication: &str,
        definition_digest: &str,
        view: &str,
        view_query: Value,
        parameters: &Value,
        source: (&str, &str, &str),
    ) -> Self {
        let parsed = parse_parameters(parameters).expect("test parameters");
        let fields = events_fields();
        let query = parsed.apply(&view_query, &fields).expect("test query");
        let source = RunSource {
            input: "events".into(),
            source: source.0.into(),
            revision: source.1.into(),
            normalized_digest: source.2.into(),
        };
        Self {
            actor: QueryActor::Member,
            organization: organization.into(),
            principal: principal.into(),
            membership_epoch: 1,
            app: app.into(),
            work: work.into(),
            work_version: 1,
            publication: publication.into(),
            definition_digest: definition_digest.into(),
            policy_epoch: 1,
            view: view.into(),
            view_query,
            query,
            parameters: parsed.named_values(),
            filter_epoch: parsed.filter_epoch,
            record_snapshot_sequence: 0,
            dependencies: vec![source.clone()],
            source: Some(source),
            records: None,
            fields,
        }
    }
}

/// The seeded Northstar `events_v1` field list (tests and the worker's
/// events-shaped default).
pub fn events_fields() -> Vec<Value> {
    vec![
        json!({"id": "time", "value_type": {"type": "timestamp"}, "nullable": false}),
        json!({"id": "destination", "value_type": {"type": "text"}, "nullable": false}),
        json!({"id": "bytes", "value_type": {"type": "integer", "unit": "byte"}, "nullable": false}),
    ]
}

/// The contract type of `field` among an input's `fields`, if declared.
pub fn field_type<'a>(fields: &'a [Value], field: &str) -> Option<&'a str> {
    fields
        .iter()
        .find(|f| f.get("id").and_then(Value::as_str) == Some(field))
        .and_then(|f| f.get("value_type"))
        .and_then(|t| t.get("type"))
        .and_then(Value::as_str)
}

/// The closed run parameters.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Parameters {
    pub window: Option<(String, String)>,
    pub destination: Option<String>,
    pub filter_epoch: i64,
}

/// Contract `TIMESTAMP`: the admission validator's `Time` rule (whole-second
/// UTC `YYYY-MM-DDTHH:MM:SSZ` naming a real calendar day in years 1 to 9999,
/// as `contracts/validate.py` `valid_timestamp`), so a window the contract
/// validator would refuse in a receipt never runs (APP-012 review M2). The
/// engine compares it as a naive UTC timestamp.
fn timestamp(value: &str) -> bool {
    admission::contract_timestamp(value)
}

/// Parses the closed parameter object; `None` for anything else (the route
/// answers 422 before calling `run_query`, which refuses it as `Denied`).
pub fn parse_parameters(value: &Value) -> Option<Parameters> {
    let object = value.as_object()?;
    if !object
        .keys()
        .all(|k| matches!(k.as_str(), "window" | "destination" | "filter_epoch"))
    {
        return None;
    }
    let mut parameters = Parameters::default();
    if let Some(window) = object.get("window") {
        let window = window.as_object()?;
        if window.len() != 2 {
            return None;
        }
        let start = window.get("start")?.as_str()?;
        let end = window.get("end")?.as_str()?;
        if !(timestamp(start) && timestamp(end) && start < end) {
            return None;
        }
        parameters.window = Some((start.into(), end.into()));
    }
    if let Some(destination) = object.get("destination") {
        let destination = destination.as_str()?;
        if destination.is_empty() || destination.chars().count() > 2000 {
            return None;
        }
        parameters.destination = Some(destination.into());
    }
    if let Some(epoch) = object.get("filter_epoch") {
        parameters.filter_epoch = epoch.as_i64().filter(|e| (0..=MAX_SAFE).contains(e))?;
    }
    Some(parameters)
}

impl Parameters {
    /// Receipt named values, in `field_id` order.
    pub(super) fn named_values(&self) -> Vec<Value> {
        let mut values = Vec::new();
        if let Some(destination) = &self.destination {
            values.push(
                json!({"field_id": "destination", "value": {"type": "text", "value": destination}}),
            );
        }
        if let Some((start, end)) = &self.window {
            values.push(
                json!({"field_id": "window_end", "value": {"type": "timestamp", "value": end}}),
            );
            values.push(
                json!({"field_id": "window_start", "value": {"type": "timestamp", "value": start}}),
            );
        }
        values
    }
    /// The effective query: the stored view query with the window and the
    /// destination filter applied. A view that declares its own window takes
    /// no window parameter. The window needs the input's `time` timestamp
    /// field and the destination filter its `destination` text field (the
    /// library convention, `contracts/fixtures/library/catalog.json`
    /// `window_field`/`destination_field`); otherwise `None`, so the
    /// parameter is refused rather than recorded in a receipt without
    /// having run. The answer is the query's normal form (APP-020): the
    /// value the engine receives and `predicate_digest` names.
    pub(super) fn apply(&self, query: &Value, fields: &[Value]) -> Option<Value> {
        let mut query = query.as_object()?.clone();
        let input = query
            .get("inputs")?
            .as_array()?
            .first()?
            .as_str()?
            .to_owned();
        if let Some((start, end)) = &self.window {
            if query.contains_key("window") || field_type(fields, "time") != Some("timestamp") {
                return None;
            }
            query.insert(
                "window".into(),
                json!({"start": start, "end": end, "bounds": "half_open"}),
            );
        }
        if let Some(destination) = &self.destination {
            if field_type(fields, "destination") != Some("text") {
                return None;
            }
            let operations = query.get_mut("operations")?.as_array_mut()?;
            operations.insert(
                0,
                json!({"type": "filter", "field": {"input_id": input, "field_id": "destination"},
                    "comparison": "eq", "value": {"type": "text", "value": destination}}),
            );
        }
        digest::normal_query(&Value::Object(query)).ok()
    }
}

/// The outline of an admitted definition, for tests outside this module.
#[cfg(test)]
pub(crate) fn tests_outline(admitted: &admission::AdmittedDefinition) -> WorkOutline {
    outline(&admitted.canonical).expect("an admitted definition has an outline")
}

/// What [`Parameters::apply`] answers for request `parameters`, for tests
/// outside this module (`query::routes::view_parameters`, APP-020 review).
#[cfg(test)]
pub(crate) fn effective_query(
    parameters: &Value,
    stored: &Value,
    fields: &[Value],
) -> Option<Value> {
    parse_parameters(parameters)?.apply(stored, fields)
}

fn local_id(value: &str) -> bool {
    let bytes = value.as_bytes();
    (1..=64).contains(&bytes.len())
        && bytes[0].is_ascii_lowercase()
        && bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_')
}
fn text(row: &Row, index: usize) -> Result<String> {
    row.try_get(index).map_err(|_| Error::Unavailable)
}
fn integer(row: &Row, index: usize) -> Result<i64> {
    row.try_get(index).map_err(|_| Error::Unavailable)
}

/// The view's typed query in the re-admitted definition content, and the
/// contract `fields` of its one source or committed-record input.
pub(super) fn view_query(content: &[u8], view: &str) -> Result<(Value, Vec<Value>)> {
    let content = admission::decode(content).map_err(|_| Error::Unavailable)?;
    let views = content
        .get("views")
        .and_then(Value::as_array)
        .ok_or(Error::Unavailable)?;
    let found = views
        .iter()
        .find(|v| v.get("id").and_then(Value::as_str) == Some(view))
        .ok_or(Error::Denied)?;
    // A view without a query (form, note) has nothing to run.
    let query = found.get("query").cloned().ok_or(Error::Denied)?;
    let inputs = query
        .get("inputs")
        .and_then(Value::as_array)
        .ok_or(Error::Unavailable)?;
    // APP-005's qualified subset reads exactly one source input.
    require(inputs.len() == 1)?;
    let input = inputs[0].as_str().ok_or(Error::Unavailable)?;
    let fields = input_fields(&content, input).ok_or(Error::Denied)?;
    Ok((query, fields))
}

/// The fields of a source or committed-record input; `None` if unknown.
fn input_fields(content: &Value, input: &str) -> Option<Vec<Value>> {
    let contract = content
        .get("inputs")?
        .as_array()?
        .iter()
        .find(|i| i.get("id").and_then(Value::as_str) == Some(input))?;
    if !matches!(
        contract.get("kind").and_then(Value::as_str),
        Some("source" | "records")
    ) {
        return None;
    }
    contract.get("fields")?.as_array().cloned()
}

pub(super) fn record_input(content: &[u8], input: &str) -> Result<bool> {
    let content = admission::decode(content).map_err(|_| Error::Unavailable)?;
    let found = content["inputs"]
        .as_array()
        .and_then(|inputs| inputs.iter().find(|item| item["id"] == input))
        .ok_or(Error::Denied)?;
    Ok(found["kind"] == "records")
}

/// The pinned premise a run and its release must both see.
pub(super) struct Premise {
    pub(super) publication: String,
    pub(super) work_version: i64,
    pub(super) definition_digest: String,
    pub(super) policy_epoch: i64,
    pub(super) definition_revision: String,
}

/// What `premise` and then `stored_content` answer for one work of a batch:
/// the premise (its `Denied` is the work's), and under it the stored
/// definition's admitted digest and canonical content.
pub(super) type Pinned = Result<(Premise, Result<(String, Vec<u8>)>)>;

/// The 1-based `WITH ORDINALITY` column 0 of a batch row, as an index into
/// `sent` (the caller's indexes of the items it sent).
pub(super) fn ordinal(row: &Row, sent: &[usize]) -> Result<usize> {
    let n = integer(row, 0)?;
    usize::try_from(n)
        .ok()
        .and_then(|n| n.checked_sub(1))
        .and_then(|n| sent.get(n).copied())
        .ok_or(Error::Unavailable)
}

/// [`premise`] and then [`stored_content`] for many saved works, in six
/// statements (the pins; `lock_work_revision` on each pinned premise; the
/// publications; `stored_contents`): per work the same reads, the same lock
/// and the same checks in the same order. A store failure ends the batch.
pub(super) async fn pinned_many(
    transaction: &Transaction<'_>,
    organization: &str,
    works: &[(&str, &str)],
) -> Result<Vec<Pinned>> {
    pinned_many_with(transaction, organization, works, true).await
}

/// [`pinned_many`] with or without `lock_work_revision`. APP-122: an Ask or
/// Shape read runs in one READ ONLY snapshot (`Transaction::begin_read_only`),
/// where PostgreSQL refuses the function's `FOR SHARE`; there the pin and its
/// publication are read from the same snapshot, which no concurrent commit
/// can change under the read, so `lock: false` takes each pin as read.
pub(super) async fn pinned_many_with(
    transaction: &Transaction<'_>,
    organization: &str,
    works: &[(&str, &str)],
    lock: bool,
) -> Result<Vec<Pinned>> {
    let mut pinned: Vec<Pinned> = (0..works.len()).map(|_| Err(Error::Denied)).collect();
    let sent: Vec<usize> = (0..works.len())
        .filter(|&i| valid_id(works[i].0) && valid_id(works[i].1))
        .collect();
    if sent.is_empty() {
        return Ok(pinned);
    }
    let apps: Vec<&str> = sent.iter().map(|&i| works[i].0).collect();
    let ids: Vec<&str> = sent.iter().map(|&i| works[i].1).collect();
    let rows = transaction.query("SELECT c.n::bigint,w.publication_id::text,w.version::bigint FROM unnest($2::text[],$3::text[]) WITH ORDINALITY AS c(app,work,n) JOIN genui.saved_work w ON w.organization_id=$1::text::uuid AND w.app_id=c.app::uuid AND w.work_id=c.work::uuid", &[&organization,&apps,&ids]).await?;
    let mut pins: Vec<Option<Result<(String, i64)>>> = (0..works.len()).map(|_| None).collect();
    for row in &rows {
        let i = ordinal(row, &sent)?;
        pins[i] = Some((|| Ok((text(row, 1)?, integer(row, 2)?)))());
    }
    // `lock_work_revision` with each work's pin, as `premise` calls it.
    let mut locking = Vec::new();
    for (i, pin) in pins.iter().enumerate() {
        match pin {
            None => {} // no pin: `Denied`
            Some(Err(error)) => pinned[i] = Err(*error),
            Some(Ok(_)) => locking.push(i),
        }
    }
    let pin = |i: usize| pins[i].as_ref().and_then(|p| p.as_ref().ok());
    let mut locked = vec![false; works.len()];
    if !lock {
        for &i in &locking {
            locked[i] = true;
        }
    } else if !locking.is_empty() {
        let apps: Vec<&str> = locking.iter().map(|&i| works[i].0).collect();
        let ids: Vec<&str> = locking.iter().map(|&i| works[i].1).collect();
        let publications: Vec<&str> = locking
            .iter()
            .map(|&i| pin(i).map_or("", |p| p.0.as_str()))
            .collect();
        let versions: Vec<i64> = locking.iter().map(|&i| pin(i).map_or(0, |p| p.1)).collect();
        let rows = transaction.query("SELECT c.n::bigint,l.publication_id::text,l.work_version FROM unnest($2::text[],$3::text[],$4::text[],$5::bigint[]) WITH ORDINALITY AS c(app,work,publication,version,n) CROSS JOIN LATERAL genui_private.lock_work_revision($1::text::uuid,c.app::uuid,c.work::uuid,c.publication::uuid,c.version) l", &[&organization,&apps,&ids,&publications,&versions]).await?;
        let mut first = vec![false; works.len()];
        for row in &rows {
            let i = ordinal(row, &locking)?;
            // `premise` judges the first row the function returns.
            if std::mem::replace(&mut first[i], true) {
                continue;
            }
            let Some((publication, version)) = pin(i) else {
                continue;
            };
            // `premise`'s order: the publication, then the version.
            match text(row, 1).map(|p| p == *publication) {
                Err(error) => pinned[i] = Err(error),
                Ok(false) => {}
                Ok(true) => match integer(row, 2) {
                    Err(error) => pinned[i] = Err(error),
                    Ok(v) => locked[i] = v == *version,
                },
            }
        }
    }
    // The pinned publications of the locked works.
    let reading: Vec<usize> = (0..works.len()).filter(|&i| locked[i]).collect();
    let mut premises: Vec<Option<Result<Premise>>> = (0..works.len()).map(|_| None).collect();
    if !reading.is_empty() {
        let apps: Vec<&str> = reading.iter().map(|&i| works[i].0).collect();
        let publications: Vec<&str> = reading
            .iter()
            .map(|&i| pin(i).map_or("", |p| p.0.as_str()))
            .collect();
        let rows = transaction.query("SELECT c.n::bigint,p.definition_revision_id::text,p.definition_digest::text,p.policy_version::bigint,p.operator_version FROM unnest($2::text[],$3::text[]) WITH ORDINALITY AS c(app,publication,n) JOIN genui.publications p ON p.organization_id=$1::text::uuid AND p.app_id=c.app::uuid AND p.publication_id=c.publication::uuid", &[&organization,&apps,&publications]).await?;
        let mut first = vec![false; works.len()];
        for row in &rows {
            let i = ordinal(row, &reading)?;
            if std::mem::replace(&mut first[i], true) {
                continue;
            }
            let Some((publication, version)) = pin(i) else {
                continue;
            };
            premises[i] = Some((|| {
                let operator: i32 = row.try_get(4).map_err(|_| Error::Unavailable)?;
                if operator != 1 {
                    return Err(Error::Unavailable);
                }
                Ok(Premise {
                    publication: publication.clone(),
                    work_version: *version,
                    definition_revision: text(row, 1)?,
                    definition_digest: text(row, 2)?,
                    policy_epoch: integer(row, 3)?,
                })
            })());
        }
    }
    // Each premise's stored definition, re-admitted.
    let mut revisions = Vec::new();
    let mut owners = Vec::new();
    for (i, premise) in premises.iter_mut().enumerate() {
        match premise.take() {
            None => {} // locked work without its publication: `Denied`
            Some(Err(error)) => pinned[i] = Err(error),
            Some(Ok(premise)) => {
                revisions.push((works[i].0.to_owned(), premise.definition_revision.clone()));
                owners.push((i, premise));
            }
        }
    }
    let contents = stored_contents(transaction, organization, &revisions).await?;
    for ((i, premise), content) in owners.into_iter().zip(contents) {
        pinned[i] = Ok((premise, content));
    }
    Ok(pinned)
}

/// The work page's outline of one batched work: its pinned content,
/// re-admitted under `premise`'s digest (as `work_outline` judges it).
pub(super) fn outline_of(pinned: &Pinned) -> Result<WorkOutline> {
    let (premise, content) = pinned.as_ref().map_err(|error| *error)?;
    let (admitted, content) = content.as_ref().map_err(|error| *error)?;
    if *admitted != premise.definition_digest {
        return Err(Error::Unavailable);
    }
    let mut outline = outline(content)?;
    outline.definition_digest = admitted.clone();
    Ok(outline)
}

/// For each `(app, work)`, its `genui.record_collections` rows ordered by
/// `collection_id` (`collection_id`, `schema_id`, `schema_version` from
/// column 1), in one statement.
pub(super) async fn collections_many(
    transaction: &Transaction<'_>,
    organization: &str,
    works: &[(&str, &str)],
) -> Result<Vec<Vec<Row>>> {
    let mut collections: Vec<Vec<Row>> = (0..works.len()).map(|_| Vec::new()).collect();
    let sent: Vec<usize> = (0..works.len())
        .filter(|&i| valid_id(works[i].0) && valid_id(works[i].1))
        .collect();
    if sent.is_empty() {
        return Ok(collections);
    }
    let apps: Vec<&str> = sent.iter().map(|&i| works[i].0).collect();
    let ids: Vec<&str> = sent.iter().map(|&i| works[i].1).collect();
    for row in transaction.query("SELECT c.n::bigint,r.collection_id::text,r.schema_id::text,r.schema_version FROM unnest($2::text[],$3::text[]) WITH ORDINALITY AS c(app,work,n) JOIN genui.record_collections r ON r.organization_id=$1::text::uuid AND r.app_id=c.app::uuid AND r.work_id=c.work::uuid ORDER BY c.n,r.collection_id", &[&organization,&apps,&ids]).await? {
        let i = ordinal(&row, &sent)?;
        collections[i].push(row);
    }
    Ok(collections)
}
async fn premise(
    transaction: &Transaction<'_>,
    organization: &str,
    app: &str,
    work: &str,
) -> Result<Premise> {
    let pin = transaction.query("SELECT publication_id::text,version::bigint FROM genui.saved_work WHERE organization_id=$1::text::uuid AND app_id=$2::text::uuid AND work_id=$3::text::uuid", &[&organization,&app,&work]).await?;
    let pin = pin.first().ok_or(Error::Denied)?;
    let (publication, version) = (text(pin, 0)?, integer(pin, 1)?);
    let locked = transaction.query("SELECT publication_id::text,work_version FROM genui_private.lock_work_revision($1::text::uuid,$2::text::uuid,$3::text::uuid,$4::text::uuid,$5)", &[&organization,&app,&work,&publication,&version]).await?;
    let locked = locked.first().ok_or(Error::Denied)?;
    require(text(locked, 0)? == publication && integer(locked, 1)? == version)?;
    let rows = transaction.query("SELECT definition_revision_id::text,definition_digest::text,policy_version::bigint,operator_version FROM genui.publications WHERE organization_id=$1::text::uuid AND app_id=$2::text::uuid AND publication_id=$3::text::uuid", &[&organization,&app,&publication]).await?;
    let row = rows.first().ok_or(Error::Denied)?;
    let operator: i32 = row.try_get(3).map_err(|_| Error::Unavailable)?;
    if operator != 1 {
        return Err(Error::Unavailable);
    }
    Ok(Premise {
        publication,
        work_version: version,
        definition_revision: text(row, 0)?,
        definition_digest: text(row, 1)?,
        policy_epoch: integer(row, 2)?,
    })
}

/// The work's binding of `input`, which must be a live source revision whose
/// stored `normalized_digest` the work bound.
pub(super) async fn bound_source(
    transaction: &Transaction<'_>,
    organization: &str,
    app: &str,
    work: &str,
    input: &str,
) -> Result<RunSource> {
    let rows = transaction.query("SELECT b.kind,b.source_id::text,b.source_revision_id::text,b.source_digest::text,r.normalized_digest::text FROM genui.work_bindings b LEFT JOIN genui.source_revisions r ON r.organization_id=b.organization_id AND r.source_id=b.source_id AND r.revision_id=b.source_revision_id AND r.deleted_at IS NULL WHERE b.organization_id=$1::text::uuid AND b.app_id=$2::text::uuid AND b.work_id=$3::text::uuid AND b.input_id=$4::text", &[&organization,&app,&work,&input]).await?;
    let row = rows.first().ok_or(Error::Denied)?;
    require(text(row, 0)? == "source")?;
    let optional =
        |index| -> Result<Option<String>> { row.try_get(index).map_err(|_| Error::Unavailable) };
    let (source, revision, bound) = (
        optional(1)?.ok_or(Error::Unavailable)?,
        optional(2)?.ok_or(Error::Unavailable)?,
        optional(3)?.ok_or(Error::Unavailable)?,
    );
    // A deleted revision is no longer readable: a denial, never a stale number.
    let live = optional(4)?.ok_or(Error::Denied)?;
    require(live == bound)?;
    Ok(RunSource {
        input: input.into(),
        source,
        revision,
        normalized_digest: bound,
    })
}

/// Every source dependency the work records (`work_source_dependencies`), in
/// `input_id` order: the receipt's `source_revisions` (APP-012 review M3).
/// The precheck already required each to be a live revision under the
/// member's `source_read`; the engine reads only the view's one input.
pub(super) async fn dependencies(
    transaction: &Transaction<'_>,
    organization: &str,
    app: &str,
    work: &str,
) -> Result<Vec<RunSource>> {
    let rows = transaction.query("SELECT input_id::text,source_id::text,source_revision_id::text,source_digest::text FROM genui.work_source_dependencies WHERE organization_id=$1::text::uuid AND app_id=$2::text::uuid AND work_id=$3::text::uuid ORDER BY input_id", &[&organization,&app,&work]).await?;
    let mut dependencies = Vec::with_capacity(rows.len());
    for row in &rows {
        dependencies.push(RunSource {
            input: text(row, 0)?,
            source: text(row, 1)?,
            revision: text(row, 2)?,
            normalized_digest: text(row, 3)?,
        });
    }
    // The contract bounds a receipt at 8 source revisions.
    require(dependencies.len() <= 8)?;
    Ok(dependencies)
}

impl Data {
    /// Authorizes and pins one run of `view` on saved work `work` of `app`
    /// for the requesting member. Nothing executes here and nothing is
    /// written. `Denied` covers an unknown or foreign app, work or view, a
    /// view with no query, a binding that is not one live source revision,
    /// malformed parameters and every missing authority alike.
    pub async fn run_query(
        &self,
        request: &TrustedRequest,
        app: &str,
        work: &str,
        view: &str,
        parameters: &Value,
    ) -> Result<QueryRun> {
        require(valid_id(app) && valid_id(work) && local_id(view))?;
        let parameters = parse_parameters(parameters).ok_or(Error::Denied)?;
        let cap = Instant::now() + QUERY_HANDLER_DEADLINE;
        let mut transaction = Transaction::begin_until(&self.inner, request, cap).await?;
        let result = async {
            let precheck = transaction
                .precheck(Action::RecordRead, Resource::Work { app, work })
                .await?;
            let permit = transaction.fence(precheck).await?;
            let transaction = permit.transaction();
            let org = &request.organization;
            let premise = premise(transaction, org, app, work).await?;
            let (admitted, content) =
                stored_content(transaction, org, app, &premise.definition_revision).await?;
            if admitted != premise.definition_digest {
                return Err(Error::Unavailable);
            }
            let (stored, fields) = view_query(&content, view)?;
            let input = stored["inputs"][0].as_str().ok_or(Error::Unavailable)?;
            let records = if record_input(&content,input)? {
                Some(super::record_query::capture(transaction,org,app,work,input,&fields).await?)
            } else { None };
            let source = if records.is_none() {
                let source=bound_source(transaction,org,app,work,input).await?;
                permit.also(Action::SourceRead,Resource::Source(&source.source)).await?;
                Some(source)
            } else {None};
            permit.also(Action::Run, Resource::App(app)).await?;
            let dependencies = dependencies(transaction, org, app, work).await?;
            if let Some(source)=&source {require(dependencies.contains(source))?;}
            // Record views use the organization-wide sequence captured atomically
            // with their complete current rows (ADR-009 D9.8). Immutable-source
            // views retain their historical work-local sequence semantics.
            let record_snapshot_sequence = if let Some(records) = &records { records.sequence } else {
                let rows = transaction.query(&format!("SELECT coalesce(max(v.commit_sequence),0)::bigint FROM genui.internal_record_revisions v WHERE v.organization_id=$1::text::uuid AND v.app_id=$2::text::uuid AND v.work_id=$3::text::uuid AND {own}", own = super::authorization::own_rows("v", "$2::text::uuid", "$3::text::uuid", super::authorization::SCOPED)), &[org,&app,&work]).await?;
                integer(rows.first().ok_or(Error::Unavailable)?, 0)?
            };
            let query = parameters.apply(&stored, &fields).ok_or(Error::Denied)?;
            Ok(QueryRun {
                actor: QueryActor::Member,
                organization: org.clone(),
                principal: request.principal.clone(),
                membership_epoch: request.epoch,
                app: app.into(),
                work: work.into(),
                work_version: premise.work_version,
                publication: premise.publication,
                definition_digest: premise.definition_digest,
                policy_epoch: premise.policy_epoch,
                view: view.into(),
                view_query: stored,
                query,
                parameters: parameters.named_values(),
                filter_epoch: parameters.filter_epoch,
                record_snapshot_sequence,
                source,
                records,
                dependencies,
                fields,
            })
        }
        .await;
        transaction.finish(result.is_ok()).await?;
        result
    }

    /// The second precheck and fence before delivery (design §6.3, C07): the
    /// same member, at the same epoch, with current entitlement, `record_read`
    /// on the work, `run` on the app and `source_read` on the source, must
    /// still see the run's publication, work version, definition, policy
    /// version, binding, live revision and source dependencies (the receipt's
    /// `source_revisions`). Any change is `Denied` and the result is never
    /// released.
    pub async fn release_result(&self, request: &TrustedRequest, run: &QueryRun) -> Result<()> {
        require(
            matches!(run.actor, QueryActor::Member)
                && run.organization == request.organization
                && run.principal == request.principal
                && run.membership_epoch == request.epoch,
        )?;
        let (app, work) = (run.app.as_str(), run.work.as_str());
        let cap = Instant::now() + QUERY_HANDLER_DEADLINE;
        let mut transaction = Transaction::begin_until(&self.inner, request, cap).await?;
        let result = async {
            let precheck = transaction
                .precheck(Action::RecordRead, Resource::Work { app, work })
                .await?;
            let permit = transaction.fence(precheck).await?;
            let transaction = permit.transaction();
            let org = &request.organization;
            let premise = premise(transaction, org, app, work).await?;
            require(
                premise.publication == run.publication
                    && premise.work_version == run.work_version
                    && premise.definition_digest == run.definition_digest
                    && premise.policy_epoch == run.policy_epoch,
            )?;
            if let Some(expected) = &run.source {
                let source = bound_source(transaction, org, app, work, &expected.input).await?;
                require(&source == expected)?;
                permit
                    .also(Action::SourceRead, Resource::Source(&source.source))
                    .await?;
            }
            require(dependencies(transaction, org, app, work).await? == run.dependencies)?;
            permit.also(Action::Run, Resource::App(app)).await?;
            // APP-198 (recheck N3): the snapshot's sequence last, after every
            // binding and authority check, so `Stale` never precedes a `Denied`.
            if let Some(records) = &run.records {
                super::record_query::release(transaction, org, app, work, records).await?;
            }
            Ok(())
        }
        .await;
        transaction.finish(result.is_ok()).await?;
        result
    }
}

/// APP-005's qualified operator subset, which authoring offers
/// (`composer::prompt`): the composer's examples and its runnable rule name
/// these six. A stored view may also use `ratio` ([`ENGINE_OPERATORS`]).
pub const QUALIFIED_OPERATORS: [&str; 6] = [
    "filter",
    "project",
    "aggregate",
    "time_bucket",
    "sort",
    "limit",
];

/// The operators the engine child runs (APP-020): the qualified six and
/// `ratio` (ADR-009 D9.7: exact integer operands, reduced by the parent). A
/// view whose query uses any other operator (`lookup`) is not listed, since
/// the engine would only refuse it (APP-012 review m10).
pub const ENGINE_OPERATORS: [&str; 7] = [
    "filter",
    "project",
    "aggregate",
    "time_bucket",
    "sort",
    "limit",
    "ratio",
];

/// One view of a saved work's pinned definition that the query path can run:
/// it carries a typed query over exactly one `source` or records input using
/// only [`ENGINE_OPERATORS`]. Forms, notes, multi-input views and views with
/// an operator the engine does not run are not listed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkView {
    pub id: String,
    pub title: String,
    pub kind: String,
    /// The view's exact-integer result columns (integer, money minor units,
    /// decimal coefficient: `query::worker::typed_integer_columns` of its
    /// stored query over its input's contract fields), kept for existing
    /// consumers (APP-012 review m11; ADR-011 canvas).
    pub integer_columns: Vec<String>,
    /// Every result column's value type (`query::worker::typed_column_types`
    /// of the stored query over its input's contract fields): how the page
    /// and the canvas display each value (APP-093 review M4).
    pub column_types: BTreeMap<String, ColumnType>,
    /// The stored query declares its own `window` (the Northstar `rate`
    /// view). [`Parameters::apply`] refuses a window parameter for such a
    /// view, so the work page and the canvas send it none: it runs over its
    /// declared window and keeps the destination filter (APP-020 review).
    pub own_window: bool,
}
/// Trusted presentation metadata from the pinned, re-admitted definition.
/// This grants no query or command authority. Unsupported data views remain
/// visible as unavailable parts instead of silently disappearing.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct WorkPart {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub text: String,
    pub command: String,
    pub schema: String,
    pub operation: String,
    pub creates: bool,
    pub row: u32,
    pub column: u32,
    pub width: u32,
    pub runnable: bool,
}
/// What the work page shows before any run: the pinned definition's title
/// and its runnable views, in definition order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkOutline {
    /// Optional admitted immutable shell/action/theme metadata.
    pub presentation: Option<Value>,
    pub title: String,
    /// The definition's description (APP-101: an adapted definition's first
    /// line carries the canvas chips, `composer::transform::chips_of`).
    pub description: String,
    pub views: Vec<WorkView>,
    /// Every admitted part in visual reading order (row, column, declaration).
    pub parts: Vec<WorkPart>,
    pub can_window: bool,
    pub can_destination: bool,
    /// The pinned definition's admitted digest (APP-104: the canvas library
    /// pane names a library app's category from the sidecar by it).
    pub definition_digest: String,
    /// Record collections this work serves, `(collection_id, schema_id)`.
    /// Empty when the work has none. Filled by [`Data::work_outline`].
    pub collections: Vec<(String, String)>,
    /// Whether the member holds `record_write` on the work now.
    pub can_write: bool,
    /// APP-098 DS-84: the work reads at least one source of the synthetic
    /// library catalog (sample data, not the member's own). Filled by
    /// [`Data::work_outline`].
    pub sample_data: bool,
    /// The input ids its views' queries read ([`query_inputs`]).
    pub query_inputs: std::collections::BTreeSet<String>,
}

/// The input ids the definition's view queries read: the union of each
/// `views[*].query.inputs`. Admission makes that list the complete set a query
/// reads (an unknown input, or a field of an input outside it, is refused), and
/// a data copy redirects it to the copy's records input
/// (`data_copy::editable_definition`).
pub(crate) fn query_inputs(content: &Value) -> std::collections::BTreeSet<String> {
    content["views"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|view| view["query"]["inputs"].as_array())
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

/// APP-098 DS-84: a work is sample data when one of its views reads an input
/// bound to a source of the synthetic catalog (`bound`, from
/// [`sample_works`]); a binding no view reads does not count.
pub(crate) fn reads_sample(
    query_inputs: &std::collections::BTreeSet<String>,
    bound: Option<&std::collections::BTreeSet<String>>,
) -> bool {
    bound.is_some_and(|bound| !bound.is_disjoint(query_inputs))
}

/// The runnable views of re-admitted definition content.
fn outline(content: &[u8]) -> Result<WorkOutline> {
    let content = admission::decode(content).map_err(|_| Error::Unavailable)?;
    let label = |value: Option<&Value>| -> Result<String> {
        value
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or(Error::Unavailable)
    };
    let title = label(content.get("title"))?;
    let description = content
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let mut views = Vec::new();
    for view in content
        .get("views")
        .and_then(Value::as_array)
        .ok_or(Error::Unavailable)?
    {
        let query = view.get("query");
        let fields = query
            .and_then(|q| q.get("inputs"))
            .and_then(Value::as_array)
            .filter(|inputs| inputs.len() == 1)
            .and_then(|inputs| inputs[0].as_str())
            .and_then(|input| input_fields(&content, input));
        let qualified = query
            .and_then(|q| q.get("operations"))
            .and_then(Value::as_array)
            .is_some_and(|operations| {
                operations.iter().all(|op| {
                    op.get("type")
                        .and_then(Value::as_str)
                        .is_some_and(|kind| ENGINE_OPERATORS.contains(&kind))
                })
            });
        if let (Some(fields), Some(query), true) = (fields, query, qualified) {
            // Typed by the view's own input contract (APP-093 review M4),
            // exactly as the engine run types its result.
            let column_types = typed_column_types(query, &fields);
            views.push(WorkView {
                id: label(view.get("id"))?,
                title: label(view.get("title"))?,
                kind: label(view.get("kind"))?,
                integer_columns: integer_backed(&column_types).into_iter().collect(),
                column_types,
                own_window: query.get("window").is_some(),
            });
        }
    }
    let supports = |field: &str, kind: &str| {
        !views.is_empty()
            && views.iter().all(|view| {
                let declared = content["views"]
                    .as_array()
                    .and_then(|all| all.iter().find(|v| v["id"] == view.id));
                declared
                    .and_then(|v| v["query"]["inputs"][0].as_str())
                    .and_then(|id| input_fields(&content, id))
                    .is_some_and(|fields| {
                        fields
                            .iter()
                            .any(|f| f["id"] == field && f["value_type"]["type"] == kind)
                    })
            })
    };
    let can_window = supports("time", "timestamp");
    let can_destination = supports("destination", "text");
    let mut parts = Vec::new();
    for (index, view) in content["views"]
        .as_array()
        .ok_or(Error::Unavailable)?
        .iter()
        .enumerate()
    {
        let id = label(view.get("id"))?;
        let position = content["default_layout"]
            .as_array()
            .and_then(|items| items.iter().find(|item| item["view_id"] == id));
        let command = view["command_id"].as_str().unwrap_or_default();
        let declaration = content["commands"]
            .as_array()
            .and_then(|items| items.iter().find(|item| item["id"] == command));
        let coordinate = |key: &str, default: u32| {
            position
                .and_then(|p| p[key].as_u64())
                .and_then(|n| u32::try_from(n).ok())
                .unwrap_or(default)
        };
        parts.push(WorkPart {
            runnable: views.iter().any(|v| v.id == id),
            id,
            title: label(view.get("title"))?,
            kind: label(view.get("kind"))?,
            text: view["text"].as_str().unwrap_or_default().into(),
            command: command.into(),
            schema: declaration
                .and_then(|c| c["record_schema_id"].as_str())
                .or_else(|| {
                    view.get("records")
                        .and_then(|records| records["schema_id"].as_str())
                })
                .unwrap_or_default()
                .into(),
            operation: declaration
                .and_then(|c| c["operation"].as_str())
                .unwrap_or_default()
                .into(),
            creates: declaration.is_some_and(|c| {
                c["operation"] == "create" && c["transitions"].as_array().is_some_and(Vec::is_empty)
            }),
            row: coordinate("row", index as u32),
            column: coordinate("column", 0),
            width: coordinate("width", 12),
        });
    }
    parts.sort_by_key(|part| (part.row, part.column));
    Ok(WorkOutline {
        presentation: content.get("presentation").cloned(),
        title,
        description,
        views,
        parts,
        can_window,
        can_destination,
        definition_digest: String::new(),
        collections: Vec::new(),
        can_write: false,
        sample_data: false,
        query_inputs: query_inputs(&content),
    })
}

impl Data {
    /// APP-012 work page: the same precheck and fence as [`Data::run_query`]
    /// (`record_read` on the work, which includes `run` on its app and live
    /// `source_read` on every dependency), the pinned publication under
    /// `lock_work_revision` and its stored definition re-admitted; returns the
    /// runnable views. Nothing executes and nothing is written. Every refusal
    /// is `Denied`, so the page answers the uniform 404.
    pub async fn work_outline(
        &self,
        request: &TrustedRequest,
        app: &str,
        work: &str,
    ) -> Result<WorkOutline> {
        require(valid_id(app) && valid_id(work))?;
        let cap = Instant::now() + QUERY_HANDLER_DEADLINE;
        let mut transaction = Transaction::begin_until(&self.inner, request, cap).await?;
        let result = async {
            let precheck = transaction
                .precheck(Action::RecordRead, Resource::Work { app, work })
                .await?;
            let permit = transaction.fence(precheck).await?;
            let org = &request.organization;
            let (admitted, content) = {
                let transaction = permit.transaction();
                let premise = premise(transaction, org, app, work).await?;
                let (admitted, content) =
                    stored_content(transaction, org, app, &premise.definition_revision).await?;
                if admitted != premise.definition_digest {
                    return Err(Error::Unavailable);
                }
                (admitted, content)
            };
            let can_write = match permit
                .also(Action::RecordWrite, Resource::Work { app, work })
                .await
            {
                Ok(()) => true,
                Err(Error::Denied) => false,
                Err(error) => return Err(error),
            };
            let collections = {
                let transaction = permit.transaction();
                transaction.query("SELECT collection_id::text,schema_id::text FROM genui.record_collections WHERE organization_id=$1::text::uuid AND app_id=$2::text::uuid AND work_id=$3::text::uuid ORDER BY collection_id", &[org,&app,&work]).await?
                    .iter()
                    .map(|row| Ok((text(row, 0)?, text(row, 1)?)))
                    .collect::<Result<Vec<_>>>()?
            };
            let samples = sample_works(permit.transaction(), org, &[(app, work)]).await?;
            let mut outline = outline(&content)?;
            outline.definition_digest = admitted;
            outline.can_write = can_write;
            outline.collections = collections;
            outline.sample_data = reads_sample(
                &outline.query_inputs,
                samples.get(&(app.to_owned(), work.to_owned())),
            );
            if let Some(name) = super::work_labels::names(permit.transaction(), org, &[(app, work)])
                .await?.get(&(app.to_owned(), work.to_owned())).and_then(|label| label.name.as_ref())
            {
                outline.title = name.clone();
            }
            Ok(outline)
        }
        .await;
        transaction.finish(result.is_ok()).await?;
        result
    }
}

/// One saved work the member may open now (APP-076 G9, the workspace
/// listing): its app and id, the pinned definition's title, and the record
/// collections the record page serves, as `(collection_id, schema_id)`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OpenableWork {
    pub app: String,
    pub work: String,
    pub title: String,
    pub collections: Vec<(String, String)>,
    /// Whether the member also holds `record_write` on the work now (the
    /// record page then offers its command form).
    pub can_write: bool,
    /// APP-026: whether this listed work is a permitted Library catalog entry
    /// (the work the listing chose for a library sidecar definition). The
    /// company home suggests these and lists the others as recent work
    /// (ADR-009 D9.14: suggestions are recents and permitted catalog entries,
    /// with no model). Set by the listing, never by the work's own content.
    pub catalog: bool,
}
/// At most this many of the organization's most recent saved works are
/// considered, newest first (APP-093 review M3: the cap was 50 in `app_id`
/// order, which compositions crossed and which then hid the library apps).
/// The library entries are selected apart from this cap.
const LISTING_CANDIDATES: i64 = 100;
/// Per library definition, at most this many of its saved works (the
/// sidecar's seeded work first) are tried for its always-listed entry.
const LIBRARY_CANDIDATES: i64 = 4;

/// `Ok(false)` for a denial, so the listing omits the item; anything else
/// (a store failure, which has aborted the transaction) ends the listing.
#[cfg(test)]
fn granted(result: Result<()>) -> Result<bool> {
    match result {
        Ok(()) => Ok(true),
        Err(Error::Denied) => Ok(false),
        Err(error) => Err(error),
    }
}

/// One listed work as the member may open it now, with the premise and the
/// re-admitted content it was judged under.
#[derive(Clone)]
struct Opened {
    item: OpenableWork,
    definition_digest: String,
    content: Vec<u8>,
}

/// The listing clause for one saved work, after the member fence: `discover`
/// on its app and `record_read` on the work (which includes `run` on the app,
/// live `source_read` on every dependency and the unrevoked creator's
/// authority), its pinned publication under `lock_work_revision` and its
/// stored definition re-admitted. `None` when the member may not open it.
/// The listings judge items in batches ([`open_many`]); this one-work form
/// is the reference the equivalence checks compare against.
#[cfg(test)]
async fn open_listed(
    permit: &Permit<'_, '_>,
    org: &str,
    app: &str,
    work: &str,
) -> Result<Option<Opened>> {
    if !granted(permit.also(Action::Discover, Resource::App(app)).await)?
        || !granted(
            permit
                .also(Action::RecordRead, Resource::Work { app, work })
                .await,
        )?
    {
        return Ok(None);
    }
    let can_write = granted(
        permit
            .also(Action::RecordWrite, Resource::Work { app, work })
            .await,
    )?;
    let transaction = permit.transaction();
    let premise = match premise(transaction, org, app, work).await {
        Ok(premise) => premise,
        Err(Error::Denied) => return Ok(None),
        Err(error) => return Err(error),
    };
    let (admitted, content) =
        stored_content(transaction, org, app, &premise.definition_revision).await?;
    if admitted != premise.definition_digest {
        return Err(Error::Unavailable);
    }
    let title = super::work_labels::names(transaction, org, &[(app, work)])
        .await?
        .remove(&(app.to_owned(), work.to_owned()))
        .and_then(|label| label.name)
        .unwrap_or(outline(&content)?.title);
    let collections = transaction.query("SELECT collection_id::text,schema_id::text FROM genui.record_collections WHERE organization_id=$1::text::uuid AND app_id=$2::text::uuid AND work_id=$3::text::uuid ORDER BY collection_id", &[&org,&app,&work]).await?
        .iter()
        .map(|row| Ok((text(row, 0)?, text(row, 1)?)))
        .collect::<Result<Vec<_>>>()?;
    Ok(Some(Opened {
        item: OpenableWork {
            app: app.to_owned(),
            work: work.to_owned(),
            title,
            collections,
            can_write,
            catalog: false,
        },
        definition_digest: premise.definition_digest,
        content,
    }))
}

/// The library sidecar's definition digests and seeded work ids.
fn library_keys(sidecar: &[Value]) -> (Vec<String>, Vec<String>) {
    let member = |key: &str| -> Vec<String> {
        sidecar
            .iter()
            .filter_map(|entry| entry.get(key).and_then(Value::as_str).map(str::to_owned))
            .collect()
    };
    (member("definition_digest"), member("work_id"))
}

/// The member's openable library works, at most one per library
/// definition: the saved works whose pinned publication's definition digest
/// is a sidecar digest, selected directly by that digest (never through the
/// capped recency listing), the sidecar's seeded work tried first. Each
/// entry is the first candidate of its digest the member may open now.
#[cfg(test)]
async fn open_library_serial(
    permit: &Permit<'_, '_>,
    org: &str,
    sidecar: &[Value],
) -> Result<Vec<Opened>> {
    let candidates = library_candidates(permit, org, sidecar).await?;
    let mut covered = std::collections::BTreeSet::new();
    let mut opened = Vec::new();
    for (app, work, digest) in candidates {
        if covered.contains(&digest) {
            continue;
        }
        if let Some(found) = open_listed(permit, org, &app, &work).await? {
            // The pinned digest is re-read under the lock: it must still be
            // the library definition the candidate was selected by.
            if found.definition_digest == digest {
                covered.insert(digest);
                opened.push(found);
            }
        }
    }
    Ok(opened)
}

/// The library candidates (`open_library`): per sidecar digest at most
/// [`LIBRARY_CANDIDATES`] saved works pinned to it, the seeded work first, as
/// `(app, work, digest)` in the order they are tried.
async fn library_candidates(
    permit: &Permit<'_, '_>,
    org: &str,
    sidecar: &[Value],
) -> Result<Vec<(String, String, String)>> {
    let (digests, seeded) = library_keys(sidecar);
    if digests.is_empty() {
        return Ok(Vec::new());
    }
    let candidates = permit.transaction().query("SELECT c.app_id,c.work_id,c.digest FROM (SELECT w.app_id::text AS app_id,w.work_id::text AS work_id,p.definition_digest::text AS digest,row_number() OVER (PARTITION BY p.definition_digest ORDER BY (w.work_id::text=ANY($3::text[])) DESC,w.app_id,w.work_id) AS n FROM genui.saved_work w JOIN genui.publications p ON p.organization_id=w.organization_id AND p.app_id=w.app_id AND p.publication_id=w.publication_id WHERE w.organization_id=$1::text::uuid AND p.definition_digest::text=ANY($2::text[])) c WHERE c.n<=$4 ORDER BY c.app_id,c.n", &[&org,&digests,&seeded,&LIBRARY_CANDIDATES]).await?;
    candidates
        .iter()
        .map(|row| Ok((text(row, 0)?, text(row, 1)?, text(row, 2)?)))
        .collect()
}

/// The listing clause (`open_listed`) for many saved works under one permit,
/// in a bounded number of statements whatever their number (APP-113's deferred
/// batching plus exact-work display names): per work the same clauses,
/// the same lock, re-admission and checks, in the same order. Per work
/// `Ok(None)` when the member may not open it, and an `Err` that the
/// listing ends with when it reaches that work, as `open_listed`'s does.
async fn open_many(
    permit: &Permit<'_, '_>,
    org: &str,
    works: &[(&str, &str)],
) -> Result<Vec<Result<Option<Opened>>>> {
    let mut opened: Vec<Result<Option<Opened>>> = (0..works.len()).map(|_| Ok(None)).collect();
    if works.is_empty() {
        return Ok(opened);
    }
    let grants = permit.grants(works).await?;
    // `discover` on the app and `record_read` on the work, re-read after
    // the fence; anything else is omitted before the work's premise.
    let eligible: Vec<usize> = (0..works.len())
        .filter(|&i| grants[i].discover && grants[i].record_read)
        .collect();
    let keys: Vec<(&str, &str)> = eligible.iter().map(|&i| works[i]).collect();
    let transaction = permit.transaction();
    let pinned = pinned_many(transaction, org, &keys).await?;
    let collections = collections_many(transaction, org, &keys).await?;
    let work_names = super::work_labels::names(transaction, org, &keys).await?;
    for ((&i, pinned), rows) in eligible.iter().zip(pinned).zip(collections) {
        let (app, work) = works[i];
        opened[i] = (|| {
            let (premise, content) = match pinned {
                Ok(pinned) => pinned,
                Err(Error::Denied) => return Ok(None),
                Err(error) => return Err(error),
            };
            let (admitted, content) = content?;
            if admitted != premise.definition_digest {
                return Err(Error::Unavailable);
            }
            let title = work_names
                .get(&(app.to_owned(), work.to_owned()))
                .and_then(|label| label.name.clone())
                .unwrap_or(outline(&content)?.title);
            let collections = rows
                .iter()
                .map(|row| Ok((text(row, 1)?, text(row, 2)?)))
                .collect::<Result<Vec<_>>>()?;
            Ok(Some(Opened {
                item: OpenableWork {
                    app: app.to_owned(),
                    work: work.to_owned(),
                    title,
                    collections,
                    can_write: grants[i].record_write,
                    catalog: false,
                },
                definition_digest: premise.definition_digest,
                content,
            }))
        })();
    }
    Ok(opened)
}

/// The member's openable library works (`open_library_serial`'s rule: per
/// digest the first candidate the member may open now whose pinned digest,
/// re-read under the lock, is still the library definition it was selected
/// by), every candidate judged in one [`open_many`] batch.
async fn open_library(
    permit: &Permit<'_, '_>,
    org: &str,
    sidecar: &[Value],
) -> Result<Vec<Opened>> {
    let candidates = library_candidates(permit, org, sidecar).await?;
    let mut slots = BTreeMap::new();
    let mut keys = Vec::new();
    for (app, work, _) in &candidates {
        slots
            .entry((app.as_str(), work.as_str()))
            .or_insert_with(|| {
                keys.push((app.as_str(), work.as_str()));
                keys.len() - 1
            });
    }
    let opened = open_many(permit, org, &keys).await?;
    library_replay(&candidates, |app, work| opened[slots[&(app, work)]].clone())
}

/// The `(app, work)` of the library entries a listing chose (APP-026).
fn catalog_keys(library: &[Opened]) -> std::collections::BTreeSet<(String, String)> {
    library
        .iter()
        .map(|opened| (opened.item.app.clone(), opened.item.work.clone()))
        .collect()
}

/// APP-026: flags the listed works that are the chosen library entries, so
/// the company home can suggest them apart from recent work. A library work
/// that the recency query also reached keeps its place in the listing; only
/// its flag changes. Nothing is added or removed.
fn mark_catalog(
    listed: &mut [OpenableWork],
    catalog: &std::collections::BTreeSet<(String, String)>,
) {
    for item in listed {
        item.catalog = catalog.contains(&(item.app.clone(), item.work.clone()));
    }
}

/// `open_library_serial`'s loop over judgments already made: `judge` answers
/// a candidate's `open_listed` outcome the first time the loop reaches it.
fn library_replay(
    candidates: &[(String, String, String)],
    mut judge: impl FnMut(&str, &str) -> Result<Option<Opened>>,
) -> Result<Vec<Opened>> {
    let mut covered = std::collections::BTreeSet::new();
    let mut opened = Vec::new();
    for (app, work, digest) in candidates {
        if covered.contains(digest) {
            continue;
        }
        if let Some(found) = judge(app, work)? {
            if found.definition_digest == *digest {
                covered.insert(digest.clone());
                opened.push(found);
            }
        }
    }
    Ok(opened)
}

impl Data {
    /// APP-076 G9 (`GET /workspace`): the saved works the member may open
    /// now, in one READ COMMITTED data-role transaction under the request's
    /// scope (RLS) and the member fence (`fence_member`). A work is listed
    /// only when, re-read after the fence, the member holds `discover` on its
    /// app and `record_read` on the work: the clause the work page and the
    /// record page apply, which includes `run` on the app, live `source_read`
    /// on every dependency, and the unrevoked creator's authority (ADR-007
    /// amendment 2026-10-29). Its pinned publication is read under
    /// `lock_work_revision` and its stored definition re-admitted, exactly as
    /// `work_outline` does, for the title. Nothing is written. A refused
    /// member is `Denied`; the route shows that as an empty listing.
    ///
    /// APP-093 review M3: the candidates are the organization's
    /// [`LISTING_CANDIDATES`] most recent saved works (by their pinned
    /// publication's `published_at`, newest first: `saved_work` carries no
    /// creation time) followed by the library entries, which are selected by
    /// their sidecar definition digest apart from that cap, so no number of
    /// compositions hides a library app.
    pub async fn openable_works(&self, request: &TrustedRequest) -> Result<Vec<OpenableWork>> {
        let sidecar = library_sidecar()?;
        let cap = Instant::now() + QUERY_HANDLER_DEADLINE;
        let mut transaction = Transaction::begin_until(&self.inner, request, cap).await?;
        let result = async {
            let permit = transaction.fence_member().await?;
            let org = &request.organization;
            // APP-113 review: the listing clause filters in SQL before the
            // cap, so other members' works never crowd out the member's own;
            // `open_listed` below still judges each under the fence.
            let candidates = permit.transaction().query(&format!("SELECT w.app_id::text,w.work_id::text FROM genui.saved_work w JOIN genui.publications u ON u.organization_id=w.organization_id AND u.app_id=w.app_id AND u.publication_id=w.publication_id WHERE w.organization_id=$1::text::uuid AND {} ORDER BY u.published_at DESC,w.app_id,w.work_id LIMIT $2", listable("$3::text::uuid")), &[org,&LISTING_CANDIDATES,&request.principal]).await?;
            let recent = candidates
                .iter()
                .map(|row| Ok((text(row, 0)?, text(row, 1)?)))
                .collect::<Result<Vec<_>>>()?;
            let library = library_candidates(&permit, org, &sidecar).await?;
            // Every candidate is judged once, in one batch; the listing then
            // takes the judgments in the order `open_listed` reached them.
            let mut slots = BTreeMap::new();
            let mut keys = Vec::new();
            for (app, work) in recent
                .iter()
                .map(|(app, work)| (app.as_str(), work.as_str()))
                .chain(
                    library
                        .iter()
                        .map(|(app, work, _)| (app.as_str(), work.as_str())),
                )
            {
                slots.entry((app, work)).or_insert_with(|| {
                    keys.push((app, work));
                    keys.len() - 1
                });
            }
            let opened = open_many(&permit, org, &keys).await?;
            let judged = |app: &str, work: &str| &opened[slots[&(app, work)]];
            let mut seen = std::collections::BTreeSet::new();
            let mut listed = Vec::new();
            for (app, work) in &recent {
                if !seen.insert((app.clone(), work.clone())) {
                    continue;
                }
                if let Some(found) = judged(app, work).clone()? {
                    listed.push(found.item);
                }
            }
            let library = library_replay(&library, |app, work| judged(app, work).clone())?;
            let catalog = catalog_keys(&library);
            for opened in library {
                if seen.insert((opened.item.app.clone(), opened.item.work.clone())) {
                    listed.push(opened.item);
                }
            }
            mark_catalog(&mut listed, &catalog);
            Ok(listed)
        }
        .await;
        transaction.finish(result.is_ok()).await?;
        result
    }

    /// The one-work-at-a-time listing `openable_works` replaced (APP-113's
    /// deferred batching), kept verbatim as the reference the equivalence
    /// checks compare the batch with.
    #[cfg(test)]
    pub(crate) async fn openable_works_serial(
        &self,
        request: &TrustedRequest,
    ) -> Result<Vec<OpenableWork>> {
        let sidecar = library_sidecar()?;
        let cap = Instant::now() + QUERY_HANDLER_DEADLINE;
        let mut transaction = Transaction::begin_until(&self.inner, request, cap).await?;
        let result = async {
            let permit = transaction.fence_member().await?;
            let org = &request.organization;
            let candidates = permit.transaction().query(&format!("SELECT w.app_id::text,w.work_id::text FROM genui.saved_work w JOIN genui.publications u ON u.organization_id=w.organization_id AND u.app_id=w.app_id AND u.publication_id=w.publication_id WHERE w.organization_id=$1::text::uuid AND {} ORDER BY u.published_at DESC,w.app_id,w.work_id LIMIT $2", listable("$3::text::uuid")), &[org,&LISTING_CANDIDATES,&request.principal]).await?;
            let mut seen = std::collections::BTreeSet::new();
            let mut listed = Vec::new();
            for row in &candidates {
                let (app, work) = (text(row, 0)?, text(row, 1)?);
                if !seen.insert((app.clone(), work.clone())) {
                    continue;
                }
                if let Some(opened) = open_listed(&permit, org, &app, &work).await? {
                    listed.push(opened.item);
                }
            }
            let library = open_library_serial(&permit, org, &sidecar).await?;
            let catalog = catalog_keys(&library);
            for opened in library {
                if seen.insert((opened.item.app.clone(), opened.item.work.clone())) {
                    listed.push(opened.item);
                }
            }
            mark_catalog(&mut listed, &catalog);
            Ok(listed)
        }
        .await;
        transaction.finish(result.is_ok()).await?;
        result
    }

    /// `library_catalog` judged one work at a time (the reference).
    #[cfg(test)]
    pub(crate) async fn library_catalog_serial(
        &self,
        request: &TrustedRequest,
    ) -> Result<Vec<LibraryEntry>> {
        self.library_catalog_with(request, true).await
    }
}

/// The listing clause in SQL over a `genui.saved_work` row `w` for
/// `principal`: `discover` on the app and `record_read` on the work (the
/// prefilter before a listing's cap; `open_listed` stays the judgment).
pub(super) fn listable(principal: &str) -> String {
    format!(
        "{} AND {}",
        super::authorization::discover_clause(principal),
        super::authorization::record_read_clause(principal)
    )
}

/// APP-101: the first line of a named saved work's `context` (the work the
/// member saved as a slash command): `forma-command:/<slug>`.
pub const COMMAND_MARKER: &str = "forma-command:/";
/// Named works considered per listing.
const NAMED_CANDIDATES: i64 = 64;

/// The slug a saved work's context names, if it is a named work.
pub fn command_slug(context: &str) -> Option<&str> {
    let slug = context.lines().next()?.strip_prefix(COMMAND_MARKER)?;
    (2..=32).contains(&slug.len()).then_some(slug)
}

/// One named saved work the member may open now (APP-101).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NamedWork {
    pub slug: String,
    pub work: OpenableWork,
}

impl Data {
    /// APP-101 (`GET /v1/commands`): the organization's named saved works
    /// (context marked [`COMMAND_MARKER`]) the member may open now, judged
    /// exactly as the workspace listing judges each item (`open_listed`,
    /// under the member fence); a work the member may not open is omitted,
    /// never named. Nothing is written.
    pub async fn named_works(&self, request: &TrustedRequest) -> Result<Vec<NamedWork>> {
        let cap = Instant::now() + QUERY_HANDLER_DEADLINE;
        let mut transaction = Transaction::begin_until(&self.inner, request, cap).await?;
        let result = async {
            let permit = transaction.fence_member().await?;
            let org = &request.organization;
            let pattern = format!("{COMMAND_MARKER}%");
            let candidates = permit.transaction().query(&format!("SELECT w.app_id::text,w.work_id::text,w.context FROM genui.saved_work w WHERE w.organization_id=$1::text::uuid AND w.context LIKE $2 AND {} ORDER BY w.app_id,w.work_id LIMIT $3", listable("$4::text::uuid")), &[org,&pattern,&NAMED_CANDIDATES,&request.principal]).await?;
            let mut slugged = Vec::new();
            for row in &candidates {
                let (app, work, context) = (text(row, 0)?, text(row, 1)?, text(row, 2)?);
                let Some(slug) = command_slug(&context) else {
                    continue;
                };
                slugged.push((app, work, slug.to_owned()));
            }
            let keys: Vec<(&str, &str)> = slugged
                .iter()
                .map(|(app, work, _)| (app.as_str(), work.as_str()))
                .collect();
            let mut named = Vec::new();
            for ((_, _, slug), opened) in slugged.iter().zip(open_many(&permit, org, &keys).await?) {
                if let Some(opened) = opened? {
                    named.push(NamedWork {
                        slug: slug.clone(),
                        work: opened.item,
                    });
                }
            }
            Ok(named)
        }
        .await;
        transaction.finish(result.is_ok()).await?;
        result
    }
}

/// APP-109: own works considered per listing.
const OWN_CANDIDATES: i64 = 16;

impl Data {
    /// APP-109 (`/v1/notes`): the saved works of `app` this member created
    /// (creator authority unrevoked), in work id order, each judged exactly as the workspace listing judges it
    /// (`open_listed`, under the member fence); a work the member may no
    /// longer open is omitted. A work someone shared with the member is never
    /// one of these, so notes written here stay the member's own unless the
    /// member shares the work. Nothing is written.
    pub async fn own_works(
        &self,
        request: &TrustedRequest,
        app: &str,
    ) -> Result<Vec<OpenableWork>> {
        let cap = Instant::now() + QUERY_HANDLER_DEADLINE;
        let mut transaction = Transaction::begin_until(&self.inner, request, cap).await?;
        let result = async {
            let permit = transaction.fence_member().await?;
            let org = &request.organization;
            let candidates = permit.transaction().query("SELECT work_id::text FROM genui.saved_work WHERE organization_id=$1::text::uuid AND app_id=$2::text::uuid AND created_by=$3::text::uuid AND creator_revoked_at IS NULL ORDER BY work_id LIMIT $4", &[org,&app,&request.principal,&OWN_CANDIDATES]).await?;
            let works = candidates
                .iter()
                .map(|row| text(row, 0))
                .collect::<Result<Vec<_>>>()?;
            let keys: Vec<(&str, &str)> = works.iter().map(|work| (app, work.as_str())).collect();
            let mut own = Vec::new();
            for opened in open_many(&permit, org, &keys).await? {
                if let Some(opened) = opened? {
                    own.push(opened.item);
                }
            }
            Ok(own)
        }
        .await;
        transaction.finish(result.is_ok()).await?;
        result
    }
}

/// The router sidecar of the prebuilt library (ADR-011, APP-094): per
/// library app its purpose, routing examples and the typed summary of its
/// fields and views, generated by `contracts/make_library.py` and keyed by
/// the definition digest the seed places. Metadata only: it grants nothing
/// and names no result.
const LIBRARY_CATALOG: &str = include_str!("../../../contracts/fixtures/library/catalog.json");

/// APP-098 DS-84: the source ids of the library catalog when it declares its
/// data synthetic (`"synthetic": true`); empty otherwise. A work bound to any
/// of them shows sample data, not the member's own. Parsed once.
pub fn library_sample_sources() -> Vec<String> {
    static IDS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    IDS.get_or_init(|| {
        let Ok(catalog) = serde_json::from_str::<Value>(LIBRARY_CATALOG) else {
            return Vec::new();
        };
        if catalog.get("synthetic") != Some(&Value::Bool(true)) {
            return Vec::new();
        }
        let mut ids: Vec<String> = catalog
            .get("apps")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .flat_map(|app| {
                app.get("sources")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
            })
            .filter_map(|source| source.get("source_id").and_then(Value::as_str))
            .map(str::to_owned)
            .collect();
        ids.sort();
        ids.dedup();
        ids
    })
    .clone()
}

/// APP-098 DS-84: for each of `keys` that binds a source of the synthetic
/// catalog, the input ids bound to one, in one query. `work_outline`,
/// `work_reads` and the guest read all use it with [`reads_sample`], so their
/// outlines agree.
pub(super) async fn sample_works(
    transaction: &Transaction<'_>,
    org: &str,
    keys: &[(&str, &str)],
) -> Result<std::collections::HashMap<(String, String), std::collections::BTreeSet<String>>> {
    let samples = library_sample_sources();
    if samples.is_empty() || keys.is_empty() {
        return Ok(Default::default());
    }
    let apps: Vec<&str> = keys.iter().map(|(app, _)| *app).collect();
    let works: Vec<&str> = keys.iter().map(|(_, work)| *work).collect();
    let rows = transaction.query("SELECT DISTINCT app_id::text,work_id::text,input_id::text FROM genui.work_bindings WHERE organization_id=$1::text::uuid AND app_id = ANY($2::text[]::uuid[]) AND work_id = ANY($3::text[]::uuid[]) AND source_id = ANY($4::text[]::uuid[])", &[&org,&apps,&works,&samples]).await?;
    let wanted: std::collections::HashSet<(&str, &str)> = keys.iter().copied().collect();
    let mut found: std::collections::HashMap<(String, String), std::collections::BTreeSet<String>> =
        Default::default();
    for row in &rows {
        let pair = (text(row, 0)?, text(row, 1)?);
        if wanted.contains(&(pair.0.as_str(), pair.1.as_str())) {
            found.entry(pair).or_default().insert(text(row, 2)?);
        }
    }
    Ok(found)
}

/// The sidecar entries by definition digest.
pub fn library_sidecar() -> Result<Vec<Value>> {
    let catalog: Value = serde_json::from_str(LIBRARY_CATALOG).map_err(|_| Error::Unavailable)?;
    catalog
        .get("apps")
        .and_then(Value::as_array)
        .cloned()
        .ok_or(Error::Unavailable)
}

/// One admitted library app the member may open now: the saved work the
/// seed placed, its pinned definition's title and description, and the
/// sidecar's router metadata (purpose, intent and negative examples,
/// capabilities, typed fields and views). Only apps whose pinned definition
/// digest is a library definition are listed; a member's own or composed
/// apps are not library entries.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LibraryEntry {
    pub library_id: String,
    pub app: String,
    pub work: String,
    pub title: String,
    pub description: String,
    pub definition_digest: String,
    /// The sidecar entry's `purpose`.
    pub purpose: String,
    /// The sidecar entry's `routing` (`description`, `intent_examples`,
    /// `negative_examples`, `capabilities`).
    pub routing: Value,
    /// The sidecar entry's `inputs` (id, kind, contract id, typed fields).
    pub inputs: Value,
    /// The sidecar entry's `views` (id, kind, title, input, operators,
    /// parameters, runnable).
    pub views: Value,
    pub can_write: bool,
}
impl LibraryEntry {
    /// The entry as the catalog route returns it.
    pub fn to_json(&self) -> Value {
        json!({
            "library_id": self.library_id,
            "app_id": self.app,
            "work_id": self.work,
            "title": self.title,
            "description": self.description,
            "definition_digest": self.definition_digest,
            "purpose": self.purpose,
            "routing": self.routing,
            "inputs": self.inputs,
            "views": self.views,
            "can_write": self.can_write,
        })
    }
}

impl Data {
    /// The library catalog for the composer (`GET /v1/library`): the saved
    /// works whose pinned definition digest the library sidecar names,
    /// selected directly by that digest (APP-093 review M3: never through the
    /// capped workspace listing), at most one per library app (its seeded
    /// work first), each listed only when the member may open it now under
    /// exactly [`Data::openable_works`]'s clause (`discover` on the app and
    /// `record_read` on the work after the member fence, the pinned
    /// publication under `lock_work_revision`, the definition re-admitted),
    /// with that entry's router metadata, in sidecar order. Nothing is
    /// written; a refused member is `Denied` (the route shows an empty
    /// catalog).
    pub async fn library_catalog(&self, request: &TrustedRequest) -> Result<Vec<LibraryEntry>> {
        self.library_catalog_with(request, false).await
    }
    async fn library_catalog_with(
        &self,
        request: &TrustedRequest,
        _serial: bool,
    ) -> Result<Vec<LibraryEntry>> {
        let sidecar = library_sidecar()?;
        let cap = Instant::now() + QUERY_HANDLER_DEADLINE;
        let mut transaction = Transaction::begin_until(&self.inner, request, cap).await?;
        let result = async {
            let permit = transaction.fence_member().await?;
            let org = &request.organization;
            let mut listed = Vec::new();
            #[cfg(test)]
            let library = if _serial {
                open_library_serial(&permit, org, &sidecar).await?
            } else {
                open_library(&permit, org, &sidecar).await?
            };
            #[cfg(not(test))]
            let library = open_library(&permit, org, &sidecar).await?;
            for opened in library {
                let Some(entry) = sidecar.iter().find(|entry| {
                    entry.get("definition_digest").and_then(Value::as_str)
                        == Some(opened.definition_digest.as_str())
                }) else {
                    continue;
                };
                let content = admission::decode(&opened.content).map_err(|_| Error::Unavailable)?;
                let text = |value: &Value, key: &str| -> String {
                    value
                        .get(key)
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned()
                };
                listed.push(LibraryEntry {
                    library_id: text(entry, "library_id"),
                    app: opened.item.app,
                    work: opened.item.work,
                    title: text(&content, "title"),
                    description: text(&content, "description"),
                    definition_digest: opened.definition_digest,
                    purpose: text(entry, "purpose"),
                    routing: entry.get("routing").cloned().unwrap_or(Value::Null),
                    inputs: entry.get("inputs").cloned().unwrap_or(Value::Null),
                    views: entry.get("views").cloned().unwrap_or(Value::Null),
                    can_write: opened.item.can_write,
                });
            }
            let order = |entry: &LibraryEntry| {
                sidecar.iter().position(|item| {
                    item.get("library_id").and_then(Value::as_str)
                        == Some(entry.library_id.as_str())
                })
            };
            listed.sort_by_key(order);
            Ok(listed)
        }
        .await;
        transaction.finish(result.is_ok()).await?;
        result
    }
}

/// The receipt's stored-view and effective-query identities (`forma:query:v1`).
pub fn query_digests(run: &QueryRun) -> Option<(String, String)> {
    let view = admission::encode(&run.view_query).ok()?;
    let effective = admission::encode(&run.query).ok()?;
    Some((
        digest::digest(digest::QUERY, &view),
        digest::digest(digest::QUERY, &effective),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parameters_are_closed_and_validated() {
        let window =
            json!({"window": {"start": "2026-10-22T10:00:00Z", "end": "2026-10-22T10:10:00Z"}});
        let parsed = parse_parameters(&window).unwrap();
        assert_eq!(
            parsed.window,
            Some(("2026-10-22T10:00:00Z".into(), "2026-10-22T10:10:00Z".into()))
        );
        assert_eq!(parse_parameters(&json!({})), Some(Parameters::default()));
        // A leap day in a leap year is a real day (APP-012 review M2).
        assert!(parse_parameters(
            &json!({"window": {"start": "2028-02-29T00:00:00Z", "end": "2028-03-01T00:00:00Z"}})
        )
        .is_some());
        for bad in [
            json!([]),
            json!({"sql": "SELECT 1"}),
            json!({"window": {"start": "2026-10-22T10:10:00Z", "end": "2026-10-22T10:00:00Z"}}),
            json!({"window": {"start": "2026-10-22T10:00:00+01:00", "end": "2026-10-22T10:10:00Z"}}),
            json!({"window": {"start": "2026-13-22T10:00:00Z", "end": "2026-14-22T10:10:00Z"}}),
            // Impossible dates and year 0000 (review P6): the contract
            // validator refuses them, so they never run.
            json!({"window": {"start": "2026-02-31T00:00:00Z", "end": "2026-03-01T00:00:00Z"}}),
            json!({"window": {"start": "2026-02-29T00:00:00Z", "end": "2026-03-01T00:00:00Z"}}),
            json!({"window": {"start": "2026-04-31T00:00:00Z", "end": "2026-05-01T00:00:00Z"}}),
            json!({"window": {"start": "0000-01-01T00:00:00Z", "end": "0000-01-01T10:10:00Z"}}),
            json!({"window": {"start": "2026-10-22T24:00:00Z", "end": "2026-10-23T00:00:00Z"}}),
            json!({"window": {"start": "2026-10-22T10:00:00Z", "end": "2026-10-22T10:10:00Z", "bounds": "closed"}}),
            json!({"destination": ""}),
            json!({"destination": 7}),
            json!({"filter_epoch": -1}),
            json!({"filter_epoch": 9_007_199_254_740_992_i64}),
            json!({"amount_cents": {"type": "money", "minor_units": "20000"}}),
        ] {
            assert_eq!(parse_parameters(&bad), None, "{bad}");
        }
    }

    #[test]
    fn outline_lists_only_single_input_query_views() {
        let aggregate = json!([{"type": "aggregate", "group_by": [], "measures": []}]);
        let content = json!({"title": "Northstar", "inputs": [
            {"id": "events", "kind": "source", "fields": []}, {"id": "inventory", "kind": "source", "fields": []},
            {"id": "decisions", "kind": "records", "fields": []}], "views": [
            // Record inputs use the same qualified single-input query path.
            {"id": "status", "title": "status", "kind": "status", "query": {"inputs": ["decisions"], "operations": [{"type": "project"}]}},
            {"id": "total", "title": "total", "kind": "summary", "query": {"inputs": ["events"], "operations": aggregate}},
            {"id": "destinations", "title": "destinations", "kind": "table", "query": {"inputs": ["events", "inventory"], "operations": [{"type": "lookup"}]}},
            {"id": "record_observation", "title": "record observation", "kind": "form"},
            // Edition two's `rate`: one input and a ratio, which the engine runs (APP-020).
            {"id": "rate", "title": "rate", "kind": "summary", "query": {"inputs": ["events"], "operations": [{"type": "aggregate", "group_by": [], "measures": [{"id": "total_bytes", "operation": "sum", "field": {"input_id": "events", "field_id": "bytes"}}]}, {"type": "ratio", "output_field": "bytes_per_minute", "output_unit": "byte_per_minute"}], "window": {"start": "2026-10-22T10:00:00Z", "end": "2026-10-22T10:10:00Z", "bounds": "half_open"}}},
            // One input, but an operator outside the engine's set stays unlisted (m10).
            {"id": "joined", "title": "joined", "kind": "table", "query": {"inputs": ["events"], "operations": [{"type": "lookup"}]}},
            {"id": "timeline", "title": "timeline", "kind": "timeline", "query": {"inputs": ["events"], "operations": [{"type": "time_bucket"}, {"type": "aggregate"}, {"type": "sort"}, {"type": "limit"}]}}
        ]});
        let listed = outline(&admission::encode(&content).unwrap()).unwrap();
        assert_eq!(listed.title, "Northstar");
        assert_eq!(
            listed
                .views
                .iter()
                .map(|v| v.id.as_str())
                .collect::<Vec<_>>(),
            ["status", "total", "rate", "timeline"]
        );
        assert_eq!(listed.views[3].kind, "timeline");
        // The ratio's output is typed as an exact rational in its unit (this
        // outline's inputs declare no fields, so the sum has no type here).
        assert_eq!(
            listed.views[2].column_types,
            BTreeMap::from([(
                "bytes_per_minute".to_owned(),
                ColumnType::Rational {
                    unit: "byte_per_minute".into()
                }
            )])
        );
        assert!(listed.views[2].integer_columns.is_empty());
        // Only `rate` declares its own window: the page and the canvas send
        // it no window parameter (APP-020 review).
        assert_eq!(
            listed
                .views
                .iter()
                .map(|v| v.own_window)
                .collect::<Vec<_>>(),
            [false, false, true, false]
        );
        assert_eq!(
            outline(&admission::encode(&json!({"views": []})).unwrap()),
            Err(Error::Unavailable)
        );
    }

    #[test]
    fn document_parts_keep_default_layout_notes_commands_and_unqualified_views() {
        let content = json!({"title":"A complete app", "inputs":[{"id":"source","kind":"source","fields":[]}],
        "commands":[{"id":"add","record_schema_id":"item","operation":"create","transitions":[]}],
        "views":[
            {"id":"table","title":"Table","kind":"table","query":{"inputs":["source"],"operations":[{"type":"project"}]}},
            {"id":"note","title":"Instructions","kind":"note","text":"Plain text stays plain"},
            {"id":"form","title":"Add item","kind":"form","command_id":"add"},
            {"id":"later","title":"Unsupported calculation","kind":"summary","query":{"inputs":["source"],"operations":[{"type":"lookup"}]}}
        ], "default_layout":[
            {"view_id":"table","row":2,"column":6,"width":6},
            {"view_id":"note","row":0,"column":0,"width":12},
            {"view_id":"form","row":2,"column":0,"width":6},
            {"view_id":"later","row":3,"column":0,"width":12}
        ]});
        let result = outline(&admission::encode(&content).unwrap()).unwrap();
        assert_eq!(
            result
                .parts
                .iter()
                .map(|part| part.id.as_str())
                .collect::<Vec<_>>(),
            ["note", "form", "table", "later"]
        );
        assert_eq!(result.parts[0].text, "Plain text stays plain");
        assert_eq!(
            (
                result.parts[1].command.as_str(),
                result.parts[1].schema.as_str(),
                result.parts[1].creates
            ),
            ("add", "item", true)
        );
        assert_eq!(
            (
                result.parts[2].row,
                result.parts[2].column,
                result.parts[2].width,
                result.parts[2].runnable
            ),
            (2, 6, 6, true)
        );
        assert!(!result.parts[3].runnable);
        assert_eq!(
            result
                .views
                .iter()
                .map(|view| view.id.as_str())
                .collect::<Vec<_>>(),
            ["table"]
        );
    }

    #[test]
    fn effective_query_adds_window_and_destination_only() {
        let total = json!({"operator_version": 1, "inputs": ["events"], "null_policy": "unknown",
            "operations": [{"type": "aggregate", "group_by": [], "measures": [{"id": "total_bytes", "operation": "sum", "field": {"input_id": "events", "field_id": "bytes"}}]}]});
        let parameters = parse_parameters(&json!({"window": {"start": "2026-10-22T10:00:00Z", "end": "2026-10-22T10:10:00Z"}, "destination": "198.51.100.7", "filter_epoch": 3})).unwrap();
        let effective = parameters.apply(&total, &events_fields()).unwrap();
        assert_eq!(
            effective["window"],
            json!({"start": "2026-10-22T10:00:00Z", "end": "2026-10-22T10:10:00Z", "bounds": "half_open"})
        );
        assert_eq!(effective["operations"][0]["type"], "filter");
        assert_eq!(effective["operations"][1], total["operations"][0]);
        assert_eq!(
            parameters
                .named_values()
                .iter()
                .map(|v| v["field_id"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["destination", "window_end", "window_start"]
        );
        let mut windowed = total.clone();
        windowed["window"] = effective["window"].clone();
        assert_eq!(parameters.apply(&windowed, &events_fields()), None);
        // ADR-011 library: a window needs the input's `time` timestamp and the
        // destination filter its `destination` text field; otherwise refused,
        // never dropped. The filter names the view's own input.
        let inventory = vec![
            json!({"id": "sku", "value_type": {"type": "text"}, "nullable": false}),
            json!({"id": "on_hand", "value_type": {"type": "integer", "unit": "each"}, "nullable": false}),
        ];
        let mut stock = total.clone();
        stock["inputs"] = json!(["inventory"]);
        assert_eq!(parameters.apply(&stock, &inventory), None);
        let window_only = parse_parameters(
            &json!({"window": {"start": "2026-10-22T10:00:00Z", "end": "2026-10-22T10:10:00Z"}}),
        )
        .unwrap();
        assert_eq!(window_only.apply(&stock, &inventory), None);
        let traffic = vec![
            json!({"id": "time", "value_type": {"type": "timestamp"}, "nullable": false}),
            json!({"id": "destination", "value_type": {"type": "text"}, "nullable": false}),
        ];
        let mut outbound = total.clone();
        outbound["inputs"] = json!(["traffic"]);
        let applied = parameters.apply(&outbound, &traffic).unwrap();
        assert_eq!(
            applied["operations"][0]["field"],
            json!({"input_id": "traffic", "field_id": "destination"})
        );
        assert_eq!(
            parse_parameters(&json!({}))
                .unwrap()
                .apply(&stock, &inventory),
            Some(stock)
        );
        // APP-020: the effective query is the normal form. Two spellings of
        // one view (its filters in either order) and the destination
        // parameter give one effective query and one `predicate_digest`.
        let filter = |field: &str, value: &str| {
            json!({"type": "filter", "field": {"input_id": "traffic", "field_id": field},
                "comparison": "eq", "value": {"type": "text", "value": value}})
        };
        let spelled = |first: Value, second: Value| {
            let mut view = outbound.clone();
            let operations = view["operations"].as_array_mut().unwrap();
            operations.insert(0, second);
            operations.insert(0, first);
            view
        };
        let (one, other) = (
            spelled(filter("region", "emea"), filter("asset", "worker-17")),
            spelled(filter("asset", "worker-17"), filter("region", "emea")),
        );
        assert_ne!(one, other);
        let (first, second) = (
            parameters.apply(&one, &traffic).unwrap(),
            parameters.apply(&other, &traffic).unwrap(),
        );
        assert_eq!(first, second);
        let kinds: Vec<&str> = first["operations"]
            .as_array()
            .unwrap()
            .iter()
            .map(|operation| operation["type"].as_str().unwrap())
            .collect();
        assert_eq!(kinds, ["filter", "filter", "filter", "aggregate"]);
        assert_eq!(
            digest::normal_query_digest(&first).unwrap(),
            digest::digest(digest::QUERY, &admission::encode(&second).unwrap())
        );
    }

    /// APP-093 review M4: the expense library's `totals` view is typed by
    /// its input contract (money USD, exponent 2), so the page shows
    /// `sum(amount)` = 26262004 minor units (the DuckDB oracle's value) as
    /// $262,620.04, the canvas card carries the same `column_types`, and a
    /// digit-only text cell of the `queue` view is never grouped.
    #[test]
    fn expense_totals_show_money_and_text_stays_verbatim() {
        use crate::query::{
            canvas::canvas_card,
            page::{card, Outcome},
            receipt::QueryReceipt,
            worker::{result_digest, WorkerResult},
        };
        let bundle: Value = serde_json::from_slice(
            &std::fs::read(repository().join("contracts/fixtures/library/expense-review.json"))
                .unwrap(),
        )
        .unwrap();
        let admitted =
            admission::admit_definition(&admission::encode(&bundle["definition"]).unwrap())
                .unwrap();
        let listed = outline(&admitted.canonical).unwrap();
        let view = |id: &str| listed.views.iter().find(|v| v.id == id).unwrap().clone();
        let totals = view("totals");
        let usd = ColumnType::Money {
            currency: "USD".into(),
            minor_unit_exponent: 2,
        };
        assert_eq!(
            totals.column_types,
            BTreeMap::from([
                ("claims".to_owned(), ColumnType::Integer),
                ("largest_claim".to_owned(), usd.clone()),
                ("total_amount".to_owned(), usd.clone()),
            ])
        );
        // Existing consumers keep their integer-backed column list.
        assert_eq!(
            totals.integer_columns,
            ["claims", "largest_claim", "total_amount"]
        );
        let released = |view: &WorkView, columns: &[&str], row: Vec<Value>| {
            let rows = vec![row];
            WorkerResult {
                columns: columns.iter().map(|c| (*c).to_owned()).collect(),
                integer_columns: view.integer_columns.iter().cloned().collect(),
                column_types: view.column_types.clone(),
                result_digest: result_digest(&rows).unwrap(),
                rows,
                truncated_page: false,
                engine_elapsed_ms: 0,
                wall: Duration::ZERO,
                peak_rss_bytes: 0,
            }
        };
        let receipt = QueryReceipt {
            digest: "sha256:feed".into(),
            document: json!({"digest": "sha256:feed"}),
        };
        let result = released(
            &totals,
            &["claims", "total_amount", "largest_claim"],
            vec![json!("240"), json!("26262004"), json!("477866")],
        );
        let shown = card(&totals, Outcome::Released(&result, &receipt));
        assert_eq!(
            shown
                .summary
                .iter()
                .map(|p| (p.label.as_str(), p.value.as_str(), p.raw.as_str()))
                .collect::<Vec<_>>(),
            [
                ("claims", "240", "240"),
                ("total_amount", "$262,620.04", "26262004"),
                ("largest_claim", "$4,778.66", "477866"),
            ]
        );
        let placed = canvas_card(
            "00000000-0000-4000-8000-000000001001",
            "00000000-0000-4000-8000-000000001004",
            &totals,
            shown,
        );
        let types: Value = serde_json::from_str(&placed.column_types).unwrap();
        assert_eq!(
            types["total_amount"],
            json!({"type": "money", "currency": "USD", "minor_unit_exponent": 2})
        );
        assert_eq!(types["claims"], json!({"type": "integer"}));
        // The queue: `expense_id` is text, so even a digit-only id is verbatim.
        let queue = view("queue");
        assert_eq!(queue.column_types["expense_id"], ColumnType::Text);
        assert_eq!(queue.column_types["time"], ColumnType::Timestamp);
        assert_eq!(queue.column_types["amount"], usd);
        let result = released(
            &queue,
            &[
                "expense_id",
                "time",
                "employee",
                "vendor",
                "category",
                "amount",
            ],
            vec![
                json!("100200300"),
                json!("2026-10-01T09:00:00Z"),
                json!("4242"),
                json!("Acme"),
                json!("travel"),
                json!("123456"),
            ],
        );
        let shown = card(&queue, Outcome::Released(&result, &receipt));
        assert_eq!(
            shown.rows[0]
                .cells
                .iter()
                .map(|c| c.text.as_str())
                .collect::<Vec<_>>(),
            [
                "100200300",
                "2026-10-01T09:00:00Z",
                "4242",
                "Acme",
                "travel",
                "$1,234.56"
            ]
        );
    }

    fn repository() -> std::path::PathBuf {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .to_owned()
    }

    /// ADR-011 library (APP-094): every library fixture is admitted by the real
    /// `admit_definition` as the edition the store keeps, its runnable views are
    /// exactly the outline's, and the embedded sidecar names it by digest.
    #[test]
    fn every_library_definition_is_admitted_and_in_the_sidecar() {
        let sidecar = library_sidecar().unwrap();
        assert_eq!(sidecar.len(), 20);
        let directory = repository().join("contracts/fixtures/library");
        let mut admitted_digests = std::collections::BTreeSet::new();
        for entry in &sidecar {
            let fixture = entry["fixture"].as_str().unwrap();
            let bundle: Value =
                serde_json::from_slice(&std::fs::read(directory.join(fixture)).unwrap()).unwrap();
            let definition = &bundle["definition"];
            let bytes = admission::encode(definition).unwrap();
            let admitted = admission::admit_definition(&bytes)
                .unwrap_or_else(|error| panic!("{fixture}: {error:?}"));
            assert_eq!(admitted.schema_version, 1, "{fixture}: the stored edition");
            assert_eq!(
                (admitted.renderer_version, admitted.operator_version),
                (1, 1)
            );
            assert_eq!(definition["digest"], json!(admitted.digest), "{fixture}");
            assert_eq!(
                entry["definition_digest"], definition["digest"],
                "{fixture}"
            );
            assert!(
                admitted_digests.insert(admitted.digest.clone()),
                "{fixture}: duplicate"
            );
            let listed = outline(&admitted.canonical).unwrap();
            assert_eq!(json!(listed.title), entry["title"], "{fixture}");
            let runnable: Vec<&str> = entry["views"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|v| v["runnable"] == json!(true))
                .map(|v| v["id"].as_str().unwrap())
                .collect();
            assert_eq!(
                listed
                    .views
                    .iter()
                    .map(|v| v.id.as_str())
                    .collect::<Vec<_>>(),
                runnable,
                "{fixture}: the sidecar's runnable views are the outline's"
            );
            assert!(
                listed.views.len() >= 3,
                "{fixture}: a library app shows at least three governed views"
            );
            // Each runnable view's query runs over the one source input and
            // only the qualified operators; its stored query digest is stable.
            let content = admission::decode(&admitted.canonical).unwrap();
            for view in content["views"].as_array().unwrap() {
                let Some(query) = view.get("query") else {
                    continue;
                };
                let input = query["inputs"][0].as_str().unwrap();
                let fields = input_fields(&content, input).unwrap();
                assert!(!fields.is_empty());
                let (stored, found) =
                    view_query(&admitted.canonical, view["id"].as_str().unwrap()).unwrap();
                assert_eq!((stored, found), (query.clone(), fields));
            }
            let routing = &entry["routing"];
            assert!(routing["intent_examples"].as_array().unwrap().len() >= 4);
            assert!(routing["negative_examples"].as_array().unwrap().len() >= 3);
        }
    }
}
