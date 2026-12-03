//! APP-013 command campaign. Isolated test executable only: local Docker,
//! OpenSSL and the locked Python environments, as the APP-008, APP-073 and
//! APP-010 campaigns. The Northstar Spend Review S05 fixture is created
//! through the admitted path (`spend_review_s05`), the operator backfills the
//! D7.7 sequence row, and the data role commits the declared `record_decision`
//! command through the storage module over verified TLS and through the HTTP
//! route with a minted workspace session. Every acceptance item of APP-013 is
//! asserted on the database (row counts, chain events, the sequence), never on
//! a response alone; concurrency uses the pool's test-only checkpoints and
//! observed PostgreSQL lock waits, never sleeps.
use super::{
    admission_qualification::operator,
    definition_qualification::{
        grant, request, spend_review_s05, SpendReview, AUTHOR, EXPENSES, POLICY, SPEND_APP,
    },
    pool::TestHooks,
    qualification::Fixture,
    qualification_cases::{ORG, OTHER, PRINCIPAL, REVIEWER},
    race_qualification::{
        backend_pid, blocked_by, observe_lock, on_claim, on_relation, on_table, quiet, waiter_role,
    },
    *,
};
use crate::{
    auth::{self, capability, cookies, provider, Auth, Pages},
    commands::{self, routes::Commands, RecordPage, RecordView},
    http,
};
use axum::{
    body::{to_bytes, Body},
    extract::ConnectInfo,
    http::{header, HeaderMap, Request, StatusCode},
    response::{IntoResponse, Response},
    Router,
};
use serde_json::{json, Value};
use std::{sync::Arc, time::Duration};
use tokio::time::timeout;
use tower::ServiceExt;

/// The EXP-002 decision record of the demo (design §4 act 6); a client-named
/// record id, as the contract's `command_request` carries one.
const EXP_002: &str = "00000000-0000-4000-8000-0000000000f0";
/// Further decision records of the same collection. The S05 command is a
/// `create` whose one declared transition is `needs_context → reviewed`, and
/// a `create` on an existing record must fire a declared transition
/// (contract edition impl-2026-10-29.3 amendment, APP-013 review M1), so each
/// later race starts its own record at version 0.
const IN_FLIGHT_RECORD: &str = "00000000-0000-4000-8000-0000000013a1";
const BUSY_RECORD: &str = "00000000-0000-4000-8000-0000000013a2";
const LOST_RECORD: &str = "00000000-0000-4000-8000-0000000013a3";
const JSON_RECORD: &str = "00000000-0000-4000-8000-0000000013a4";
const HTTP_IN_FLIGHT_RECORD: &str = "00000000-0000-4000-8000-0000000013a5";
/// APP-013 review M2: `contracts/validate.py` `validate_problem` over every
/// problem body the route answered in this campaign; the HTTP layer's own
/// codes (outside the edition's registry) carry exactly `status` and `code`.
const PROBLEM_CHECK: &str = r#"
import json, sys
sys.path.insert(0, sys.argv[1])
from validate import validate_problem
HTTP_LAYER = {"not_found", "cross_site", "unavailable"}
codes = set()
for item in json.load(sys.stdin):
    body = json.loads(item["body"])
    assert body["status"] == item["status"], item
    if body["code"] in HTTP_LAYER:
        assert set(body) == {"status", "code"}, item
    else:
        validate_problem(body)
    assert ("retry_after_seconds" in body) == (item["retry_after"] is not None), item
    if "retry_after_seconds" in body:
        assert item["retry_after"] == str(body["retry_after_seconds"]), item
    codes.add(body["code"])
print(json.dumps(sorted(codes)))
"#;
const IK: [&str; 10] = [
    "00000000000000000000000000000001",
    "00000000000000000000000000000002",
    "00000000000000000000000000000003",
    "00000000000000000000000000000004",
    "00000000000000000000000000000005",
    "00000000000000000000000000000006",
    "00000000000000000000000000000007",
    "00000000000000000000000000000008",
    "00000000000000000000000000000009",
    "0000000000000000000000000000000a",
];

pub(super) fn values(status: &str, note: &str) -> Value {
    json!([
        {"field_id": "status", "value": {"type": "enum", "value": status}},
        {"field_id": "note", "value": {"type": "text", "value": note}},
    ])
}
fn command(
    s05: &SpendReview,
    key: &str,
    expected_record_version: i64,
    expected_work_version: i64,
    values: Value,
) -> CommandRequest {
    CommandRequest {
        app: SPEND_APP.into(),
        work: s05.work.clone(),
        publication: s05.publication.clone(),
        command: "record_decision".into(),
        schema: "decision".into(),
        schema_version_expected: 1,
        record: EXP_002.into(),
        expected_record_version,
        expected_work_version,
        values,
        idempotency_key: key.into(),
    }
}
/// `command` on another record of the collection.
fn on(record: &str, mut command: CommandRequest) -> CommandRequest {
    command.record = record.into();
    command
}
/// Runs `PROBLEM_CHECK` over the collected replies; returns the codes seen.
fn validate_problems(replies: &[&Reply]) -> Value {
    let repo = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf();
    let input: Vec<Value> = replies
        .iter()
        .map(|reply| {
            assert_eq!(
                reply.headers[header::CONTENT_TYPE],
                "application/problem+json",
                "{}",
                reply.body
            );
            json!({
                "status": reply.status.as_u16(),
                "body": reply.body,
                "retry_after": reply.headers.get(header::RETRY_AFTER).map(|v| v.to_str().unwrap()),
            })
        })
        .collect();
    let mut child = std::process::Command::new(super::qualification::fixture_python())
        .current_dir(&repo)
        .args([
            "-c",
            PROBLEM_CHECK,
            repo.join("contracts").to_str().unwrap(),
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("locked Python available");
    use std::io::Write as _;
    child
        .stdin
        .take()
        .unwrap()
        .write_all(&serde_json::to_vec(&input).unwrap())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "contracts/validate.py validate_problem refused: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}
pub(super) async fn scalar(fixture: &Fixture, sql: &str) -> i64 {
    let operator = fixture.operator().await;
    operator.client.query_one(sql, &[]).await.unwrap().get(0)
}
/// Every row a command can write, as the superuser counts them.
pub(super) async fn footprint(fixture: &Fixture) -> [i64; 6] {
    let mut counts = [0; 6];
    for (slot, sql) in [
        "SELECT count(*) FROM genui.internal_records",
        "SELECT count(*) FROM genui.internal_record_revisions",
        "SELECT count(*) FROM genui.record_source_dependencies",
        "SELECT count(*) FROM genui.command_claims",
        "SELECT count(*) FROM genui.command_outcomes",
        "SELECT count(*) FROM genui.audit_events WHERE writer_role='data'",
    ]
    .into_iter()
    .enumerate()
    {
        counts[slot] = scalar(fixture, sql).await;
    }
    counts
}
async fn next_sequence(fixture: &Fixture) -> i64 {
    scalar(
        fixture,
        &format!("SELECT next_commit_sequence FROM genui.organization_sequences WHERE organization_id='{ORG}'"),
    )
    .await
}
pub(super) async fn paused(hooks: &TestHooks) {
    timeout(Duration::from_secs(5), hooks.reached.notified())
        .await
        .expect("command barrier reached");
}
pub(super) fn committed(result: Result<CommandResult>) -> CommandOutcome {
    match result {
        Ok(CommandResult::Committed(outcome)) => outcome,
        other => panic!("expected a committed command: {other:?}"),
    }
}
pub(super) fn conflict(result: Result<CommandResult>) -> RecoveryView {
    match result {
        Ok(CommandResult::Conflict(view)) => view,
        other => panic!("expected a conflict: {other:?}"),
    }
}
/// A refusal of a raw statement as `role` under Northstar's scope, rolled back.
async fn refused(fixture: &Fixture, role: &str, sql: &str, code: &str) {
    let operator = fixture.operator().await;
    operator
        .client
        .batch_execute(&format!(
            "BEGIN; SET LOCAL ROLE {role}; SELECT set_config('genui.organization_id','{ORG}',true),set_config('genui.principal_id','{AUTHOR}',true),set_config('genui.membership_epoch','1',true);"
        ))
        .await
        .unwrap();
    let error = operator
        .client
        .batch_execute(sql)
        .await
        .expect_err("statement refused");
    assert_eq!(
        error.code().map(|c| c.code()),
        Some(code),
        "{role}: {sql}: {error}"
    );
    operator.client.batch_execute("ROLLBACK").await.unwrap();
}

pub(super) struct TestPages;
fn page(text: String) -> Response {
    let mut response = (StatusCode::OK, text).into_response();
    http::secure(response.headers_mut());
    response
}
impl Pages for TestPages {
    fn invite(&self, _: &auth::InviteView) -> Response {
        page("page=invite".into())
    }
    fn signin(&self, _: &auth::SigninView) -> Response {
        page("page=signin".into())
    }
    fn pending(&self, _: &auth::PendingView) -> Response {
        page("page=pending".into())
    }
    fn denied(&self, _: &auth::DeniedView) -> Response {
        page("page=denied".into())
    }
    fn workspace(&self, _: &auth::WorkspaceView) -> Response {
        page("page=workspace".into())
    }
}
impl RecordPage for TestPages {
    fn record(&self, v: &RecordView) -> Response {
        let fields: Vec<String> = v
            .fields
            .iter()
            .map(|f| format!("{}={}", f.id, f.value))
            .collect();
        let hidden: Vec<String> = v
            .fields
            .iter()
            .map(|f| format!("{}={}", f.spec_input, f.spec))
            .collect();
        page(format!(
            "page=record;version={};key={};csrf={};exists={};fields={};specs={};command={};action={};notice={};can_write={};publication={};work_version={};collection={};writable={}",
            v.version,
            v.idempotency_key,
            v.csrf,
            v.exists,
            fields.join("|"),
            hidden.join("|"),
            v.command,
            v.action,
            v.notice.map(|n| n.name()).unwrap_or("-"),
            v.can_write,
            v.publication,
            v.work_version,
            v.collection,
            v.fields
                .iter()
                .filter(|f| f.writable)
                .map(|f| f.id.as_str())
                .collect::<Vec<_>>()
                .join("|"),
        ))
    }
}
fn field(body: &str, name: &str) -> String {
    let prefix = format!("{name}=");
    body.split(';')
        .find_map(|part| part.strip_prefix(&prefix))
        .unwrap_or_else(|| panic!("field {name} in {body}"))
        .to_owned()
}
pub(super) struct Reply {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: String,
}
impl Reply {
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_else(|_| panic!("JSON body: {}", self.body))
    }
    fn location(&self) -> String {
        self.headers[header::LOCATION].to_str().unwrap().to_owned()
    }
}
pub(super) async fn send(
    app: &Router,
    method: &str,
    uri: &str,
    cookie: Option<&str>,
    body: &str,
    headers: &[(&str, &str)],
) -> Reply {
    let mut request = Request::builder().method(method).uri(uri);
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, format!("{}={cookie}", cookies::SESSION));
    }
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let mut request = request.body(Body::from(body.to_owned())).unwrap();
    request.extensions_mut().insert(ConnectInfo(
        "192.0.2.40:4000".parse::<std::net::SocketAddr>().unwrap(),
    ));
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let body = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    Reply {
        status,
        headers,
        body: String::from_utf8(body.to_vec()).unwrap(),
    }
}
fn encode(pairs: &[(&str, &str)]) -> String {
    let mut out = url::form_urlencoded::Serializer::new(String::new());
    for (name, value) in pairs {
        out.append_pair(name, value);
    }
    out.finish()
}
pub(super) fn json_headers(key: &str) -> Vec<(&'static str, &str)> {
    vec![
        ("sec-fetch-site", "same-origin"),
        ("content-type", "application/json"),
        ("idempotency-key", key),
    ]
}
pub(super) fn vault_token() -> provider::Token {
    provider::Token {
        access_token: "synthetic-access".into(),
        refresh_token: capability::random_capability().unwrap(),
        token_type: "Bearer".into(),
        expires_in: 900,
        expires_at: auth::now() + 900,
        user: provider::User {
            id: format!("usr_{AUTHOR}"),
            email: "author@example.test".into(),
            name: None,
            avatar: None,
            email_verified: true,
            roles: Vec::new(),
            auth_method: "password".into(),
            mfa_verified: false,
        },
    }
}

#[test]
#[ignore = "requires local Docker, OpenSSL and the locked migration/contract Python environments"]
fn native_command_campaign() {
    std::thread::Builder::new()
        .name("app013-command-campaign".into())
        .stack_size(16 * 1024 * 1024)
        .spawn(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .unwrap()
                .block_on(campaign());
        })
        .unwrap()
        .join()
        .unwrap();
}

/// A campaign check keeps the values the assertion compared, not only a pass flag.
fn record(checks: &mut Vec<Value>, name: &str, observed: Value) {
    checks.push(json!({
        "name": name,
        "passed": true,
        "observed": observed,
    }));
    println!("APP013 check: {name}");
}

async fn campaign() {
    let mut fixture = Fixture::new();
    fixture.sql(
        "ALTER ROLE genui_migration PASSWORD 'synthetic-migration'",
        "genui",
    );
    let mut checks = Vec::new();

    // --- D7.7: the operator backfill creates the sequence row ---
    for org in [ORG, OTHER] {
        let out = operator(&fixture, &["backfill", "--organization", org]);
        assert_eq!(out["created"].as_array().unwrap().len(), 5);
        assert_eq!(out["sequence"]["organization_sequences"], "created");
        // The seeded fixture revision sits at commit_sequence 1 in each organization.
        assert_eq!(out["sequence"]["next_commit_sequence"], 2);
    }
    let again = operator(&fixture, &["backfill", "--organization", ORG]);
    assert_eq!(again["sequence"]["organization_sequences"], "existing");
    assert_eq!(next_sequence(&fixture).await, 2);
    record(
        &mut checks,
        "operator backfill creates each organization's organization_sequences row at 1 + max(internal_record_revisions.commit_sequence) once, and reports it existing afterwards (D7.7, D7.19)",
        json!({"next_commit_sequence": 2, "repeat": again["sequence"]["organization_sequences"]}),
    );

    let settings = fixture.settings();
    let hooks = settings.hooks.clone();
    let stores = Arc::new(Stores::new(settings).unwrap());
    crate::storage::qualification::cold_start(&stores).await;
    let author = request(&stores, ORG, AUTHOR, 1);
    let s05 = spend_review_s05(&fixture, &stores).await;
    let before = footprint(&fixture).await;
    assert_eq!(before, [3, 3, 5, 0, 0, 0]);
    record(
        &mut checks,
        "S05 Spend Review in Northstar through the admitted path over the three seeded placeholder records; no claim, outcome or data-chain event exists before the first command",
        json!({"footprint": before}),
    );
    // APP-113 review (storage 1, `commands::compose`): a declared transition
    // on an existing record is never taken by its filer. The author files;
    // the reviewer, with record_read and record_write on the work, decides
    // (APP-131: the campaign predates the rule).
    for permission in ["discover", "run"] {
        grant(&fixture, REVIEWER, permission, &["--app", SPEND_APP]);
    }
    grant(&fixture, REVIEWER, "source_read", &["--source", EXPENSES]);
    for permission in ["record_read", "record_write"] {
        grant(
            &fixture,
            REVIEWER,
            permission,
            &["--app", SPEND_APP, "--work", &s05.work],
        );
    }
    let reviewer = request(&stores, ORG, REVIEWER, 1);

    // --- ik-1 at version 0 → version 1, one transaction ---
    let first = command(
        &s05,
        IK[0],
        0,
        1,
        values("needs_context", "Review required — synthetic only"),
    );
    let outcome1 = committed(stores.data.commit_record(&author, &first).await);
    assert_eq!(
        (
            outcome1.record_version,
            outcome1.work_version,
            outcome1.commit_sequence
        ),
        (1, 1, 2)
    );
    assert_eq!(outcome1.record_id, EXP_002);
    assert_eq!(outcome1.idempotency_key, IK[0]);
    assert_eq!(footprint(&fixture).await, [4, 4, 6, 1, 1, 1]);
    assert_eq!(next_sequence(&fixture).await, 3);
    let stored: (String, i64, Vec<u8>, String) = {
        let operator = fixture.operator().await;
        let row = operator.client.query_one("SELECT r.creator_id::text,r.commit_sequence,r.canonical_values,e.kind FROM genui.internal_record_revisions r JOIN genui.audit_events e ON e.organization_id=r.organization_id AND e.record_id=r.record_id AND e.writer_role='data' WHERE r.organization_id=$1::text::uuid AND r.record_id=$2::text::uuid AND r.version=1", &[&ORG,&EXP_002]).await.unwrap();
        (row.get(0), row.get(1), row.get(2), row.get(3))
    };
    assert_eq!(stored.0, AUTHOR);
    assert_eq!(stored.1, 2);
    assert_eq!(
        serde_json::from_slice::<Value>(&stored.2).unwrap(),
        values("needs_context", "Review required — synthetic only")
    );
    assert_eq!(stored.3, COMMAND_COMMITTED);
    let event = {
        let operator = fixture.operator().await;
        let row = operator.client.query_one("SELECT event_id::text,outcome_digest::text,app_id::text,work_id::text,actor_principal_id::text FROM genui.audit_events WHERE organization_id=$1::text::uuid AND writer_role='data'", &[&ORG]).await.unwrap();
        (
            row.get::<_, String>(0),
            row.get::<_, String>(1),
            row.get::<_, String>(2),
            row.get::<_, String>(3),
            row.get::<_, String>(4),
        )
    };
    assert_eq!(event.0, outcome1.audit_event_id);
    assert_eq!(event.1, outcome1.payload_digest);
    assert_eq!(
        (event.2.as_str(), event.3.as_str(), event.4.as_str()),
        (SPEND_APP, s05.work.as_str(), AUTHOR)
    );
    record(
        &mut checks,
        "ik-1 at expected version 0 commits record version 1: one revision (commit_sequence 2, creator and updater the author), one current pointer, the record's source dependencies, one scoped outcome and exactly one command.committed event naming the record, in one transaction; the sequence advances to 3",
        json!({"record_version": outcome1.record_version, "commit_sequence": outcome1.commit_sequence, "audit_event_id": outcome1.audit_event_id, "next_sequence": 3}),
    );

    // --- identical retry after a lost response ---
    let replayed = stores.data.commit_record(&author, &first).await;
    assert_eq!(replayed, Ok(CommandResult::Replayed(outcome1.clone())));
    assert_eq!(footprint(&fixture).await, [4, 4, 6, 1, 1, 1]);
    assert_eq!(next_sequence(&fixture).await, 3);
    assert_eq!(
        stores
            .data
            .read_outcome(&author, SPEND_APP, &s05.work, "record_decision", IK[0])
            .await,
        Ok(Some(outcome1.clone()))
    );
    record(
        &mut checks,
        "ik-1 retried with its now-stale expected version 0 returns the stored outcome unchanged, with no second revision, outcome or audit event; the outcome lookup by key returns the same",
        json!({"result": "replayed", "footprint": [4, 4, 6, 1, 1, 1], "next_sequence": 3}),
    );

    // --- same key, different payload ---
    let mut changed = first.clone();
    changed.values = values("needs_context", "Review required — edited");
    let view = conflict(stores.data.commit_record(&author, &changed).await);
    assert_eq!(view.reason, ConflictReason::PayloadMismatch);
    assert_eq!(view.stored_outcome.as_ref(), Some(&outcome1));
    assert_eq!(view.current_record_version, 1);
    assert_eq!(
        view.current_values,
        Some(values("needs_context", "Review required — synthetic only"))
    );
    assert_eq!(footprint(&fixture).await, [4, 4, 6, 1, 1, 1]);
    record(
        &mut checks,
        "the same key with a changed canonical payload conflicts with the authorized recovery view naming the stored outcome and the current record; nothing is written",
        json!({"reason": "payload_mismatch", "current_record_version": view.current_record_version, "footprint": [4, 4, 6, 1, 1, 1]}),
    );

    // --- stale expected version (S05: a stale edit expecting version 0) ---
    let stale = command(&s05, IK[1], 0, 1, values("reviewed", "stale edit"));
    let view = conflict(stores.data.commit_record(&author, &stale).await);
    assert_eq!(view.reason, ConflictReason::ExpectedVersion);
    assert_eq!(
        (view.expected_record_version, view.current_record_version),
        (0, 1)
    );
    assert_eq!(
        view.current_values,
        Some(values("needs_context", "Review required — synthetic only"))
    );
    assert!(view.stored_outcome.is_none());
    // The conflicting command's claim was released with its rollback.
    assert_eq!(footprint(&fixture).await, [4, 4, 6, 1, 1, 1]);
    assert_eq!(next_sequence(&fixture).await, 3);
    record(
        &mut checks,
        "a new key expecting version 0 against version 1 conflicts (409 recovery view: expected 0, current 1 with the current values) without partially writing a record, claim or outcome",
        json!({"reason": "expected_version", "expected": 0, "current": 1, "next_sequence": 3, "footprint": [4, 4, 6, 1, 1, 1]}),
    );

    // --- stale work premise ---
    let moved = command(&s05, IK[2], 1, 2, values("reviewed", "moved work"));
    match stores.data.commit_record(&author, &moved).await {
        Ok(CommandResult::Stale(current)) => {
            assert_eq!(
                current.publication.as_deref(),
                Some(s05.publication.as_str())
            );
            assert_eq!(current.work_version, Some(1));
            assert_eq!(
                current.definition_digest.as_deref(),
                Some(s05.definition_digest.as_str())
            );
        }
        other => panic!("expected Stale: {other:?}"),
    }
    let mut other_publication = command(&s05, IK[2], 1, 1, values("reviewed", "moved work"));
    other_publication.publication = EXP_002.into();
    assert!(matches!(
        stores.data.commit_record(&author, &other_publication).await,
        Ok(CommandResult::Stale(_))
    ));
    assert_eq!(footprint(&fixture).await, [4, 4, 6, 1, 1, 1]);
    record(
        &mut checks,
        "a work version or publication premise that is not the saved work's is Stale (412) naming the current publication, revision, digest and work version; nothing is written",
        json!({"result": "stale", "footprint": [4, 4, 6, 1, 1, 1]}),
    );

    // --- ik-2: reviewed at version 1 → version 2 ---
    let second = command(
        &s05,
        IK[3],
        1,
        1,
        values("reviewed", "Approved — synthetic only"),
    );
    // The filer cannot decide their own record (APP-113 storage 1): Denied,
    // nothing written, the claim released with the rollback.
    assert_eq!(
        stores.data.commit_record(&author, &second).await,
        Err(Error::Denied)
    );
    assert_eq!(footprint(&fixture).await, [4, 4, 6, 1, 1, 1]);
    let outcome2 = committed(stores.data.commit_record(&reviewer, &second).await);
    assert_eq!((outcome2.record_version, outcome2.commit_sequence), (2, 3));
    assert_eq!(footprint(&fixture).await, [4, 5, 7, 2, 2, 2]);
    assert_eq!(
        scalar(&fixture, &format!("SELECT current_version FROM genui.internal_records WHERE organization_id='{ORG}' AND record_id='{EXP_002}'")).await,
        2
    );
    record(
        &mut checks,
        "ik-2 (reviewed, the declared needs_context → reviewed transition) is refused for the record's filer (APP-113: the filer never decides) with nothing written, and commits for the reviewer at version 2, commit_sequence 3: one more revision, outcome and audit event; the current pointer is 2",
        json!({"filer": "denied", "record_version": outcome2.record_version, "commit_sequence": outcome2.commit_sequence, "current_version": 2}),
    );

    // --- refusals that write nothing ---
    let mut undeclared = command(&s05, IK[4], 2, 1, values("needs_context", "back"));
    assert_eq!(
        stores.data.commit_record(&reviewer, &undeclared).await,
        Err(Error::Denied)
    );
    // APP-013 review M1 (R3): through the create command, a note-only edit
    // and a resubmission of the current values under a new key fire no
    // declared transition and are refused: no no-op or note-only revision.
    for note in ["note-only edit", "Approved — synthetic only"] {
        assert_eq!(
            stores
                .data
                .commit_record(
                    &reviewer,
                    &command(&s05, IK[4], 2, 1, values("reviewed", note))
                )
                .await,
            Err(Error::Denied),
            "{note}"
        );
    }
    undeclared.values = values("reviewed", "note only change is fine");
    undeclared.command = "approve".into();
    assert_eq!(
        stores.data.commit_record(&reviewer, &undeclared).await,
        Err(Error::Denied)
    );
    let mut version = command(&s05, IK[4], 2, 1, values("reviewed", "x"));
    version.schema_version_expected = 2;
    assert_eq!(
        stores.data.commit_record(&reviewer, &version).await,
        Err(Error::Denied)
    );
    let mut typed = command(
        &s05,
        IK[4],
        2,
        1,
        json!([{"field_id": "status", "value": {"type": "text", "value": "reviewed"}}]),
    );
    assert_eq!(
        stores.data.commit_record(&reviewer, &typed).await,
        Err(Error::Denied)
    );
    typed.values = json!([{"field_id": "amount", "value": {"type": "text", "value": "x"}}]);
    assert_eq!(
        stores.data.commit_record(&reviewer, &typed).await,
        Err(Error::Denied)
    );
    let mut key = command(&s05, "short", 2, 1, values("reviewed", "x"));
    assert_eq!(
        stores.data.commit_record(&reviewer, &key).await,
        Err(Error::Denied)
    );
    key.idempotency_key = "0000000000000000000000000000000A".into();
    assert_eq!(
        stores.data.commit_record(&reviewer, &key).await,
        Err(Error::Denied)
    );
    // A member without record_write on the work, and the canary's member.
    let bystander = request(&stores, ORG, PRINCIPAL, 1);
    assert_eq!(
        stores
            .data
            .commit_record(
                &bystander,
                &command(&s05, IK[4], 2, 1, values("reviewed", "x"))
            )
            .await,
        Err(Error::Denied)
    );
    let canary = request(&stores, OTHER, AUTHOR, 1);
    assert_eq!(
        stores
            .data
            .commit_record(
                &canary,
                &command(&s05, IK[4], 2, 1, values("reviewed", "x"))
            )
            .await,
        Err(Error::Denied)
    );
    assert_eq!(footprint(&fixture).await, [4, 5, 7, 2, 2, 2]);
    record(
        &mut checks,
        "an undeclared transition (reviewed → needs_context on a create command), a note-only edit and a resubmission of the current values through the create command (no declared transition fires; edition impl-2026-10-29.3 amendment), an undeclared command, another schema version, a mistyped or unknown field, a malformed key, a member without record_write and the canary organization are refused with nothing written",
        json!({"result": "denied", "footprint": [4, 5, 7, 2, 2, 2]}),
    );

    // --- another principal cannot read or replay the outcome by key ---
    assert_eq!(
        stores
            .data
            .read_outcome(&reviewer, SPEND_APP, &s05.work, "record_decision", IK[0])
            .await,
        Ok(None)
    );
    // The same key and payload under another principal is that principal's
    // own fresh claim, judged on its own premise: version 0 is now stale.
    let view = conflict(stores.data.commit_record(&reviewer, &first).await);
    assert_eq!(
        (view.reason, view.current_record_version),
        (ConflictReason::ExpectedVersion, 2)
    );
    assert_eq!(footprint(&fixture).await, [4, 5, 7, 2, 2, 2]);
    assert_eq!(
        stores
            .data
            .read_outcome(&bystander, SPEND_APP, &s05.work, "record_decision", IK[0])
            .await,
        Err(Error::Denied)
    );
    assert_eq!(
        stores
            .data
            .read_outcome(&author, SPEND_APP, &s05.work, "record_decision", IK[0])
            .await,
        Ok(Some(outcome1.clone()))
    );
    record(
        &mut checks,
        "the idempotency scope includes the principal: a reviewer with record_write reads no outcome under the author's key and gets its own conflict on replaying it; a member without authority is denied; the author reads its outcome",
        json!({"reason": "expected_version", "current_record_version": view.current_record_version, "footprint": [4, 5, 7, 2, 2, 2]}),
    );

    // --- in flight: the same key while the first command holds its claim ---
    let paused_command = on(
        IN_FLIGHT_RECORD,
        command(&s05, IK[5], 0, 1, values("needs_context", "A")),
    );
    let spawn_holder = || {
        let paused_stores = stores.clone();
        let request_command = paused_command.clone();
        tokio::spawn(async move {
            let author = request(&paused_stores, ORG, AUTHOR, 1);
            paused_stores
                .data
                .commit_record(&author, &request_command)
                .await
        })
    };
    hooks.arm("record_lock");
    let a = spawn_holder();
    paused(&hooks).await;
    quiet(&fixture).await;
    let observer = fixture.operator().await;
    let holder_pid: i32 = observer
        .client
        .query_one("SELECT pid FROM pg_stat_activity WHERE datname='genui' AND state='idle in transaction'", &[])
        .await
        .unwrap()
        .get(0);
    let b_stores = stores.clone();
    let b_command = paused_command.clone();
    let b = tokio::spawn(async move {
        let author = request(&b_stores, ORG, AUTHOR, 1);
        b_stores.data.commit_record(&author, &b_command).await
    });
    let waited_same = observe_lock(&fixture).await;
    on_claim(&waited_same);
    blocked_by(&waited_same, holder_pid);
    waiter_role(&waited_same, "genui_data");
    assert_eq!(b.await.unwrap(), Ok(CommandResult::InFlight));
    assert_eq!(footprint(&fixture).await, [4, 5, 7, 2, 2, 2]);
    // Two serial one-second waits can exhaust the holder's three-second idle
    // deadline under load. A third concurrent data connection is forbidden by
    // the process-wide two-slot bound, even with independent Stores. Cancel
    // this uncommitted holder and observe its connection leave PostgreSQL
    // before repeating the same command for the distinct-key timeout case.
    a.abort();
    assert!(a.await.unwrap_err().is_cancelled());
    timeout(Duration::from_secs(10), async {
        loop {
            let present: bool = observer
                .client
                .query_one(
                    "SELECT EXISTS (SELECT 1 FROM pg_stat_activity WHERE pid=$1)",
                    &[&holder_pid],
                )
                .await
                .unwrap()
                .get(0);
            if !present {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("cancelled holder connection removed");
    assert_eq!(footprint(&fixture).await, [4, 5, 7, 2, 2, 2]);
    hooks.arm("record_lock");
    let a = spawn_holder();
    paused(&hooks).await;
    quiet(&fixture).await;
    let c_stores = stores.clone();
    let c_command = on(
        IN_FLIGHT_RECORD,
        command(&s05, IK[6], 0, 1, values("needs_context", "C")),
    );
    let c = tokio::spawn(async move {
        let author = request(&c_stores, ORG, AUTHOR, 1);
        c_stores.data.commit_record(&author, &c_command).await
    });
    let waited_sequence = observe_lock(&fixture).await;
    on_relation(&waited_sequence, "organization_sequences");
    assert_eq!(c.await.unwrap(), Ok(CommandResult::InFlight));
    assert_eq!(footprint(&fixture).await, [4, 5, 7, 2, 2, 2]);
    hooks.release.notify_one();
    let outcome3 = committed(a.await.unwrap());
    assert_eq!((outcome3.record_version, outcome3.commit_sequence), (1, 4));
    assert_eq!(
        stores.data.commit_record(&author, &paused_command).await,
        Ok(CommandResult::Replayed(outcome3.clone()))
    );
    let view = conflict(
        stores
            .data
            .commit_record(
                &author,
                &on(
                    IN_FLIGHT_RECORD,
                    command(&s05, IK[6], 0, 1, values("needs_context", "C")),
                ),
            )
            .await,
    );
    assert_eq!(
        (view.reason, view.current_record_version),
        (ConflictReason::ExpectedVersion, 1)
    );
    assert_eq!(footprint(&fixture).await, [5, 6, 8, 3, 3, 3]);
    record(
        &mut checks,
        "in two bounded holder cycles, the same key waits on the claim and a different key on the sequence row, each observed in pg_stat_activity and answered in_flight after lock_timeout (never 503) with nothing written; the first holder is cancelled and its PostgreSQL connection disappears without a write before the second starts; the released second holder commits its record's version 1 (commit_sequence 4), the same key then replays and the different key conflicts on the moved version",
        json!({"same_key": waited_same.json(), "different_key": waited_sequence.json(), "record_version": outcome3.record_version, "commit_sequence": outcome3.commit_sequence, "current": 1, "footprint": [5, 6, 8, 3, 3, 3]}),
    );

    // --- busy: a lock wait on the authorization fence ---
    // An operator revocation in progress updates the member row (FOR NO KEY
    // UPDATE): the claim's KEY SHARE reference passes and the fence's FOR
    // SHARE waits, so the command is busy. The holder rolls back, so no epoch
    // moves.
    let busy_command = on(
        BUSY_RECORD,
        command(&s05, IK[7], 0, 1, values("needs_context", "busy")),
    );
    let race = |statement: String, expected: CommandResult, table: &'static str| {
        let stores = stores.clone();
        let command = busy_command.clone();
        let fixture = &fixture;
        async move {
            let holder = fixture.operator().await;
            holder
                .client
                .batch_execute(&format!(
                    "BEGIN; SELECT set_config('genui.organization_id','{ORG}',true); {statement}"
                ))
                .await
                .unwrap();
            let holder_pid = backend_pid(&holder).await;
            quiet(fixture).await;
            let racer = tokio::spawn(async move {
                let author = request(&stores, ORG, AUTHOR, 1);
                stores.data.commit_record(&author, &command).await
            });
            let waited = observe_lock(fixture).await;
            on_claim(&waited);
            blocked_by(&waited, holder_pid);
            waiter_role(&waited, "genui_data");
            // busy: PostgreSQL takes no tuple lock when the waiter already holds a
            // weaker row lock (the claim's KEY SHARE), so the table is named
            // through the holder's write; in_flight names it through the
            // waiter's tuple lock.
            on_table(&waited, table);
            assert_eq!(racer.await.unwrap(), Ok(expected));
            holder.client.batch_execute("ROLLBACK").await.unwrap();
            waited
        }
    };
    let busy_lock = race(
        format!("UPDATE genui.memberships SET membership_epoch=membership_epoch WHERE organization_id='{ORG}' AND principal_id='{AUTHOR}'"),
        CommandResult::Busy,
        "memberships",
    )
    .await;
    // The D7.1 operator lock itself (member FOR UPDATE) already blocks the
    // claim's foreign-key reference, so that wait is classified in_flight:
    // the same 409 with Retry-After, never 503.
    let inflight_lock = race(
        format!("SELECT principal_id FROM genui.memberships WHERE organization_id='{ORG}' AND principal_id='{AUTHOR}' FOR UPDATE"),
        CommandResult::InFlight,
        "memberships",
    )
    .await;
    assert_eq!(footprint(&fixture).await, [5, 6, 8, 3, 3, 3]);
    let outcome4 = committed(stores.data.commit_record(&author, &busy_command).await);
    assert_eq!(outcome4.record_version, 1);
    record(
        &mut checks,
        "a member row being updated by an operator transaction makes the authorization fence wait past lock_timeout: the command answers busy (409); a member row held FOR UPDATE blocks the claim's reference and answers in_flight (409); neither is a 503, nothing is written, and the command commits once the operator releases",
        json!({"busy": busy_lock.json(), "in_flight": inflight_lock.json(), "record_version": outcome4.record_version, "footprint": [5, 6, 8, 3, 3, 3]}),
    );

    // --- ambiguous commit: the backend ends before COMMIT answers ---
    hooks.arm("commit");
    let lost_command = on(
        LOST_RECORD,
        command(&s05, IK[8], 0, 1, values("needs_context", "lost answer")),
    );
    let lost_stores = stores.clone();
    let lost_request = lost_command.clone();
    let lost = tokio::spawn(async move {
        let author = request(&lost_stores, ORG, AUTHOR, 1);
        lost_stores.data.commit_record(&author, &lost_request).await
    });
    paused(&hooks).await;
    let terminated = scalar(
        &fixture,
        "SELECT count(pg_terminate_backend(pid)) FROM pg_stat_activity WHERE datname='genui' AND usename='genui_data' AND state='idle in transaction'",
    )
    .await;
    assert_eq!(terminated, 1);
    hooks.release.notify_one();
    assert_eq!(lost.await.unwrap(), Err(Error::UnknownOutcome));
    // The client re-reads by key under current authority: nothing committed.
    assert_eq!(
        stores
            .data
            .read_outcome(&author, SPEND_APP, &s05.work, "record_decision", IK[8])
            .await,
        Ok(None)
    );
    assert_eq!(footprint(&fixture).await, [6, 7, 9, 4, 4, 4]);
    let outcome5 = committed(stores.data.commit_record(&author, &lost_command).await);
    assert_eq!(outcome5.record_version, 1);
    assert_eq!(
        stores
            .data
            .read_outcome(&author, SPEND_APP, &s05.work, "record_decision", IK[8])
            .await,
        Ok(Some(outcome5.clone()))
    );
    record(
        &mut checks,
        "a backend ended before COMMIT answers is UnknownOutcome (503 unknown_outcome), never a claimed success: the outcome lookup by key finds nothing, the same key resubmitted commits once, and the lookup then finds it",
        json!({"terminated": terminated, "record_version": outcome5.record_version, "footprint": [6, 7, 9, 4, 4, 4]}),
    );

    // --- insert-only outcomes and role separation at the row level ---
    for (role, sql, code) in [
        ("genui_data", format!("UPDATE genui.command_outcomes SET record_version=9 WHERE organization_id='{ORG}'"), "42501"),
        ("genui_data", format!("DELETE FROM genui.command_outcomes WHERE organization_id='{ORG}'"), "42501"),
        ("genui_data", format!("UPDATE genui.command_claims SET payload_digest=payload_digest WHERE organization_id='{ORG}'"), "42501"),
        ("genui_data", format!("DELETE FROM genui.command_claims WHERE organization_id='{ORG}'"), "42501"),
        ("genui_data", format!("UPDATE genui.internal_record_revisions SET canonical_values=canonical_values WHERE organization_id='{ORG}'"), "42501"),
        ("genui_data", format!("UPDATE genui.audit_events SET kind=kind WHERE organization_id='{ORG}'"), "42501"),
        ("genui_data", format!("INSERT INTO genui.organization_sequences VALUES ('{ORG}',1)"), "42501"),
        ("genui_data", format!("INSERT INTO genui.audit_events(organization_id,event_id,writer_role,chain_sequence,kind,actor_principal_id,app_id,work_id,record_id,code_id,outcome_digest,occurred_at,previous_hash,hash) VALUES ('{ORG}',gen_random_uuid(),'workspace',99,'command.committed','{AUTHOR}',NULL,NULL,NULL,NULL,NULL,now(),'sha256:{}','sha256:{}')", "0".repeat(64), "1".repeat(64)), "42501"),
        ("genui_data", format!("INSERT INTO genui.command_claims VALUES ('{ORG}','{REVIEWER}','{SPEND_APP}','{}','record_decision','{}','sha256:{}',now())", s05.work, IK[9], "2".repeat(64)), "42501"),
        ("genui_workspace", format!("SELECT count(*) FROM genui.command_outcomes WHERE organization_id='{ORG}'"), "42501"),
        ("genui_control", format!("SELECT count(*) FROM genui.command_claims WHERE organization_id='{ORG}'"), "42501"),
        ("genui_worker", format!("SELECT count(*) FROM genui.organization_sequences WHERE organization_id='{ORG}'"), "42501"),
    ] {
        refused(&fixture, role, &sql, code).await;
    }
    // Another principal's outcome rows are invisible to the data role under
    // this principal's scope (RESTRICTIVE policy), beyond the scoped lookup.
    {
        let operator = fixture.operator().await;
        operator.client.batch_execute(&format!("BEGIN; SET LOCAL ROLE genui_data; SELECT set_config('genui.organization_id','{ORG}',true),set_config('genui.principal_id','{REVIEWER}',true),set_config('genui.membership_epoch','1',true);")).await.unwrap();
        // The reviewer sees exactly its own ik-2 outcome, none of the author's.
        let row = operator
            .client
            .query_one(&format!("SELECT count(*),count(*) FILTER (WHERE principal_id='{REVIEWER}'::uuid) FROM genui.command_outcomes"), &[])
            .await
            .unwrap();
        assert_eq!((row.get::<_, i64>(0), row.get::<_, i64>(1)), (1, 1));
        operator.client.batch_execute("ROLLBACK").await.unwrap();
    }
    record(
        &mut checks,
        "claims, outcomes, revisions and audit events are insert-only for the data role; it cannot write a sequence row, another chain or another principal's claim; workspace, control and worker cannot read the command relations; another principal's outcomes are row-invisible",
        json!({"sqlstate": "42501", "reviewer_visible_outcomes": 1, "reviewer_owned_outcomes": 1}),
    );

    // --- the HTTP route and the record page with a minted session ---
    let pages: Arc<TestPages> = Arc::new(TestPages);
    let auth_pages: Arc<dyn Pages> = pages.clone();
    let auth = Arc::new(Auth::new(None, Some(stores.clone()), auth_pages).unwrap());
    let reference = auth.vault.insert("northstar", &vault_token()).unwrap();
    // The reviewer's session: the form below decides LOST_RECORD, which the
    // author filed (APP-113 storage 1).
    let cookie = stores
        .workspace
        .mint_session_for_tests(ORG, REVIEWER, &reference)
        .await
        .unwrap();
    let record_page: Arc<dyn RecordPage> = pages;
    let app = commands::routes::router(Arc::new(Commands {
        auth: auth.clone(),
        page: record_page,
    }))
    .fallback(http::fallback);
    let record_uri = |record: &str| {
        format!(
            "/work/{SPEND_APP}/{}/records/{}/{record}",
            s05.work, s05.collection
        )
    };
    let page_uri = record_uri(LOST_RECORD);
    let demo_uri = record_uri(EXP_002);
    let shown = send(&app, "GET", &page_uri, Some(&cookie), "", &[]).await;
    assert_eq!(shown.status, StatusCode::OK, "{}", shown.body);
    assert_eq!(field(&shown.body, "version"), "1");
    assert_eq!(field(&shown.body, "exists"), "true");
    assert_eq!(
        field(&shown.body, "fields"),
        "status=needs_context|note=lost answer"
    );
    assert_eq!(field(&shown.body, "command"), "record_decision");
    assert_eq!(field(&shown.body, "can_write"), "true");
    assert_eq!(field(&shown.body, "notice"), "-");
    // M1: the reviewed EXP-002 has no transition left to fire, so its page
    // offers no command and no form.
    let decided = send(&app, "GET", &demo_uri, Some(&cookie), "", &[]).await;
    assert_eq!(
        (
            field(&decided.body, "version").as_str(),
            field(&decided.body, "command").as_str(),
            field(&decided.body, "can_write").as_str()
        ),
        ("2", "", "false")
    );
    let key = field(&shown.body, "key");
    let token = field(&shown.body, "csrf");
    assert!(idempotency_key_shaped(&key));
    let shown_again = send(&app, "GET", &page_uri, Some(&cookie), "", &[]).await;
    assert_ne!(field(&shown_again.body, "key"), key);
    assert_eq!(
        send(&app, "GET", &page_uri, None, "", &[]).await.status,
        StatusCode::NOT_FOUND
    );
    // A second member's session: its own vault entry (one refresh reference
    // per session row, 0006 UNIQUE).
    let foreign_reference = auth.vault.insert("northstar", &vault_token()).unwrap();
    let foreign_cookie = stores
        .workspace
        .mint_session_for_tests(ORG, PRINCIPAL, &foreign_reference)
        .await
        .unwrap();
    assert_eq!(
        send(&app, "GET", &page_uri, Some(&foreign_cookie), "", &[])
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    record(
        &mut checks,
        "the record page renders the current record (version 1, needs_context) with a fresh 32-hex key per render and the session-bound token; no session or a member without record_read is the uniform 404",
        json!({"version": "1", "anonymous_status": 404, "foreign_status": 404}),
    );

    let action = field(&shown.body, "action");
    assert_eq!(
        action,
        format!("/v1/work/{SPEND_APP}/{}/commands/record_decision", s05.work)
    );
    let form = |key: &str, token: &str, expected: &str, note: &str| {
        encode(&[
            ("csrf", token),
            ("idempotency_key", key),
            ("collection_id", &s05.collection),
            ("publication_id", &s05.publication),
            ("schema_id", "decision"),
            ("schema_version_expected", "1"),
            ("record_id", LOST_RECORD),
            ("expected_record_version", expected),
            ("expected_work_version", "1"),
            ("value.status", "reviewed"),
            (
                "spec.status",
                "{\"type\":\"enum\",\"values\":[\"needs_context\",\"reviewed\"]}",
            ),
            ("value.note", note),
            ("spec.note", "{\"type\":\"text\"}"),
        ])
    };
    let form_headers = [
        ("sec-fetch-site", "same-origin"),
        ("content-type", "application/x-www-form-urlencoded"),
    ];
    let posted = send(
        &app,
        "POST",
        &action,
        Some(&cookie),
        &form(&key, &token, "1", "from the form"),
        &form_headers,
    )
    .await;
    assert_eq!(posted.status, StatusCode::SEE_OTHER, "{}", posted.body);
    assert_eq!(posted.location(), format!("{page_uri}?notice=committed"));
    assert_eq!(posted.headers[header::CACHE_CONTROL], "no-store");
    let after = send(&app, "GET", &posted.location(), Some(&cookie), "", &[]).await;
    assert_eq!(field(&after.body, "version"), "2");
    assert_eq!(field(&after.body, "notice"), "committed");
    assert_eq!(
        field(&after.body, "fields"),
        "status=reviewed|note=from the form"
    );
    // The same form again (the browser resubmits): replayed, nothing written.
    let again = send(
        &app,
        "POST",
        &action,
        Some(&cookie),
        &form(&key, &token, "1", "from the form"),
        &form_headers,
    )
    .await;
    assert_eq!(again.location(), format!("{page_uri}?notice=replayed"));
    let edited = send(
        &app,
        "POST",
        &action,
        Some(&cookie),
        &form(&key, &token, "1", "edited"),
        &form_headers,
    )
    .await;
    assert_eq!(edited.location(), format!("{page_uri}?notice=conflict"));
    assert_eq!(footprint(&fixture).await, [7, 9, 11, 6, 6, 6]);
    // Refusal order: fetch metadata, the token, the key.
    assert_eq!(
        send(
            &app,
            "POST",
            &action,
            Some(&cookie),
            &form(&key, &token, "2", "x"),
            &[("content-type", "application/x-www-form-urlencoded")]
        )
        .await
        .status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        send(
            &app,
            "POST",
            &action,
            Some(&cookie),
            &form(&key, "not-the-token", "2", "x"),
            &form_headers
        )
        .await
        .status,
        StatusCode::FORBIDDEN
    );
    let keyless = send(
        &app,
        "POST",
        &action,
        Some(&cookie),
        &form("", &token, "2", "x"),
        &form_headers,
    )
    .await;
    assert_eq!(
        (keyless.status, keyless.json()["code"].as_str()),
        (StatusCode::BAD_REQUEST, Some("malformed_idempotency_key"))
    );
    assert_eq!(
        send(
            &app,
            "POST",
            &action,
            None,
            &form(&key, &token, "2", "x"),
            &form_headers
        )
        .await
        .status,
        StatusCode::NOT_FOUND
    );
    // APP-013 review m2 (R12): a value storage refuses (a status outside the
    // enum, a field the command does not write) returns to the record page
    // with the refused notice, not a bare 404 document; nothing is written.
    let fresh = field(
        &send(&app, "GET", &page_uri, Some(&cookie), "", &[])
            .await
            .body,
        "key",
    );
    for body in [
        form(&fresh, &token, "2", "x").replace("value.status=reviewed", "value.status=approved"),
        format!(
            "{}&{}",
            form(&fresh, &token, "2", "x"),
            encode(&[
                ("value.amount", "1"),
                ("spec.amount", "{\"type\":\"text\"}")
            ])
        ),
    ] {
        let refused = send(&app, "POST", &action, Some(&cookie), &body, &form_headers).await;
        assert_eq!(refused.status, StatusCode::SEE_OTHER, "{}", refused.body);
        assert_eq!(refused.location(), format!("{page_uri}?notice=refused"));
        let shown = send(&app, "GET", &refused.location(), Some(&cookie), "", &[]).await;
        assert_eq!(
            (
                field(&shown.body, "notice").as_str(),
                field(&shown.body, "version").as_str()
            ),
            ("refused", "2")
        );
    }
    assert_eq!(footprint(&fixture).await, [7, 9, 11, 6, 6, 6]);
    record(
        &mut checks,
        "the record page's form commits through the route (303 to the page with notice=committed, the record's version 2), resubmits as replayed and conflicts when edited under the same key; a value storage refuses (a status outside the enum, an unwritable field) returns 303 to the page with notice=refused; a cross-site post, a wrong token, a missing key and no session are refused before any write",
        json!({"notice": "refused", "version": "2", "footprint": [7, 9, 11, 6, 6, 6]}),
    );

    // --- the JSON route: the S05 sequence as the island would drive it ---
    let document = |record: &str, expected: i64, note: &str| {
        serde_json::to_string(&json!({
            "kind": "command_request",
            "schema_version": 1,
            "app_id": SPEND_APP,
            "work_id": s05.work,
            "publication_id": s05.publication,
            "command_id": "record_decision",
            "schema_id": "decision",
            "schema_version_expected": 1,
            "record_id": record,
            "expected_record_version": expected,
            "expected_work_version": 1,
            "values": values("needs_context", note),
        }))
        .unwrap()
    };
    let json_key = "0123456789abcdef0123456789abcdef";
    let headers = json_headers(json_key);
    let first_json = send(
        &app,
        "POST",
        &action,
        Some(&cookie),
        &document(JSON_RECORD, 0, "json"),
        &headers,
    )
    .await;
    assert_eq!(first_json.status, StatusCode::OK, "{}", first_json.body);
    assert_eq!(first_json.headers[header::CONTENT_TYPE], "application/json");
    let body = first_json.json();
    assert_eq!(body["kind"], "command_outcome");
    assert_eq!(body["record_version"], 1);
    assert_eq!(body["idempotency_key"], json_key);
    assert_eq!(body["principal_id"], REVIEWER);
    let replay = send(
        &app,
        "POST",
        &action,
        Some(&cookie),
        &document(JSON_RECORD, 0, "json"),
        &headers,
    )
    .await;
    assert_eq!(
        (replay.status, replay.body.clone()),
        (StatusCode::OK, first_json.body.clone())
    );
    let stale = send(
        &app,
        "POST",
        &action,
        Some(&cookie),
        &document(JSON_RECORD, 0, "stale json"),
        &json_headers("fedcba9876543210fedcba9876543210"),
    )
    .await;
    assert_eq!(stale.status, StatusCode::CONFLICT, "{}", stale.body);
    assert_eq!(
        stale.headers[header::CONTENT_TYPE],
        "application/problem+json"
    );
    let problem = stale.json();
    assert_eq!(
        (problem["status"].as_i64(), problem["code"].as_str()),
        (Some(409), Some("conflict"))
    );
    assert_eq!(problem["recovery_view"]["reason"], "expected_version");
    assert_eq!(problem["recovery_view"]["current_record_version"], 1);
    assert_eq!(
        problem["recovery_view"]["current_values"],
        values("needs_context", "json")
    );
    let mismatch = send(
        &app,
        "POST",
        &action,
        Some(&cookie),
        &document(JSON_RECORD, 0, "other payload"),
        &headers,
    )
    .await;
    assert_eq!(mismatch.status, StatusCode::CONFLICT);
    assert_eq!(
        mismatch.json()["recovery_view"]["reason"],
        "payload_mismatch"
    );
    assert_eq!(
        mismatch.json()["recovery_view"]["stored_outcome"]["record_version"],
        1
    );
    let moved = send(
        &app,
        "POST",
        &action,
        Some(&cookie),
        &document(JSON_RECORD, 1, "moved")
            .replace("\"expected_work_version\":1", "\"expected_work_version\":2"),
        &json_headers("00000000000000000000000000000111"),
    )
    .await;
    assert_eq!(
        moved.status,
        StatusCode::PRECONDITION_FAILED,
        "{}",
        moved.body
    );
    assert_eq!(moved.json()["code"], "stale");
    assert_eq!(moved.json()["current_revision"]["work_version"], 1);
    let lookup = send(
        &app,
        "GET",
        &format!("{action}/outcomes/{json_key}"),
        Some(&cookie),
        "",
        &[],
    )
    .await;
    assert_eq!(
        (lookup.status, lookup.body.clone()),
        (StatusCode::OK, first_json.body.clone())
    );
    let unknown_key = send(
        &app,
        "GET",
        &format!("{action}/outcomes/{}", "9".repeat(32)),
        Some(&cookie),
        "",
        &[],
    )
    .await;
    assert_eq!(unknown_key.status, StatusCode::NOT_FOUND);
    let foreign_lookup = send(
        &app,
        "GET",
        &format!("{action}/outcomes/{json_key}"),
        Some(&foreign_cookie),
        "",
        &[],
    )
    .await;
    assert_eq!(foreign_lookup.status, StatusCode::NOT_FOUND);
    let missing = send(
        &app,
        "POST",
        &action,
        Some(&cookie),
        &document(JSON_RECORD, 1, "x"),
        &[
            ("sec-fetch-site", "same-origin"),
            ("content-type", "application/json"),
        ],
    )
    .await;
    assert_eq!(
        (missing.status, missing.json()["code"].as_str()),
        (StatusCode::BAD_REQUEST, Some("missing_idempotency_key"))
    );
    let short = send(
        &app,
        "POST",
        &action,
        Some(&cookie),
        &document(JSON_RECORD, 1, "x"),
        &json_headers("abc"),
    )
    .await;
    assert_eq!(
        (short.status, short.json()["code"].as_str()),
        (StatusCode::BAD_REQUEST, Some("malformed_idempotency_key"))
    );
    let malformed = send(
        &app,
        "POST",
        &action,
        Some(&cookie),
        "{\"kind\":\"command_request\"}",
        &json_headers("00000000000000000000000000000222"),
    )
    .await;
    assert_eq!(
        (malformed.status, malformed.json()["code"].as_str()),
        (StatusCode::BAD_REQUEST, Some("malformed_command"))
    );
    // APP-013 review m1 (R4b) and m4 (R10a): a duplicated member is not
    // forma-json-v1; two Idempotency-Key headers and a padded one are
    // malformed keys; a non-JSON body without a key is a malformed command.
    let document_x = document(JSON_RECORD, 1, "x");
    let duplicated = send(
        &app,
        "POST",
        &action,
        Some(&cookie),
        &format!("{{\"schema_version\":1,{}", &document_x[1..]),
        &json_headers("00000000000000000000000000000777"),
    )
    .await;
    let two_headers = send(
        &app,
        "POST",
        &action,
        Some(&cookie),
        &document_x,
        &[
            ("sec-fetch-site", "same-origin"),
            ("content-type", "application/json"),
            ("idempotency-key", "00000000000000000000000000000777"),
            ("idempotency-key", "00000000000000000000000000000777"),
        ],
    )
    .await;
    let padded = send(
        &app,
        "POST",
        &action,
        Some(&cookie),
        &document_x,
        &json_headers(" 00000000000000000000000000000777 "),
    )
    .await;
    let not_json = send(
        &app,
        "POST",
        &action,
        Some(&cookie),
        "not json",
        &[
            ("sec-fetch-site", "same-origin"),
            ("content-type", "application/json"),
        ],
    )
    .await;
    for (reply, code) in [
        (&duplicated, "malformed_command"),
        (&two_headers, "malformed_idempotency_key"),
        (&padded, "malformed_idempotency_key"),
        (&not_json, "malformed_command"),
    ] {
        assert_eq!(
            (reply.status, reply.json()["code"].as_str()),
            (StatusCode::BAD_REQUEST, Some(code)),
            "{}",
            reply.body
        );
    }
    let oversize = format!(
        "{{\"pad\":\"{}\"}}",
        "x".repeat(commands::routes::COMMAND_BODY_LIMIT)
    );
    let too_large = send(
        &app,
        "POST",
        &action,
        Some(&cookie),
        &oversize,
        &json_headers("00000000000000000000000000000333"),
    )
    .await;
    assert_eq!(too_large.status, StatusCode::PAYLOAD_TOO_LARGE);
    let cross_site = send(
        &app,
        "POST",
        &action,
        Some(&cookie),
        &document_x,
        &[
            ("content-type", "application/json"),
            ("idempotency-key", "00000000000000000000000000000444"),
        ],
    )
    .await;
    assert_eq!(cross_site.status, StatusCode::FORBIDDEN);
    let other_app = format!(
        "/v1/work/{}/{}/commands/record_decision",
        crate::storage::qualification_cases::APP,
        s05.work
    );
    let foreign_path = send(
        &app,
        "POST",
        &other_app,
        Some(&cookie),
        &document_x,
        &json_headers("00000000000000000000000000000555"),
    )
    .await;
    assert_eq!(foreign_path.status, StatusCode::BAD_REQUEST);
    let not_an_id = send(
        &app,
        "POST",
        "/v1/work/not-an-id/x/commands/record_decision",
        Some(&cookie),
        &document_x,
        &json_headers("00000000000000000000000000000666"),
    )
    .await;
    assert_eq!(not_an_id.status, StatusCode::NOT_FOUND);
    // APP-215 (content M1, recheck): the route has its own window per member
    // (`COMMAND_WRITES`, 300 an hour). With the reviewer's window full, a
    // well-formed same-origin command is 429 too_many_requests with
    // Retry-After and reaches no storage (the footprint below is unchanged);
    // another member's window is separate (the limiter's own test); clearing
    // the window admits again.
    while auth.limits.admit_command_write(ORG, REVIEWER).is_ok() {}
    let limited = send(
        &app,
        "POST",
        &action,
        Some(&cookie),
        &document_x,
        &json_headers("00000000000000000000000000000777"),
    )
    .await;
    assert_eq!(
        limited.status,
        StatusCode::TOO_MANY_REQUESTS,
        "{}",
        limited.body
    );
    assert_eq!(limited.json()["code"], "too_many_requests");
    assert!(limited.headers.contains_key(header::RETRY_AFTER));
    auth.limits.clear();
    assert_eq!(footprint(&fixture).await, [8, 10, 12, 7, 7, 7]);
    // M2 (R10b): the same key over HTTP while its first command holds the
    // claim (paused at the record lock) is 409 in_flight with
    // retry_after_seconds and Retry-After: 2; the first then commits.
    let held_key = "00000000000000000000000000000888";
    let held_body = document(HTTP_IN_FLIGHT_RECORD, 0, "held");
    hooks.arm("record_lock");
    let held = {
        let (app, action, cookie, body) = (
            app.clone(),
            action.clone(),
            cookie.clone(),
            held_body.clone(),
        );
        tokio::spawn(async move {
            send(
                &app,
                "POST",
                &action,
                Some(&cookie),
                &body,
                &json_headers(held_key),
            )
            .await
        })
    };
    paused(&hooks).await;
    quiet(&fixture).await;
    let second = {
        let (app, action, cookie, body) = (
            app.clone(),
            action.clone(),
            cookie.clone(),
            held_body.clone(),
        );
        tokio::spawn(async move {
            send(
                &app,
                "POST",
                &action,
                Some(&cookie),
                &body,
                &json_headers(held_key),
            )
            .await
        })
    };
    // The same-key request waits on the paused first command's claim (APP-014 m1).
    let waited_route = observe_lock(&fixture).await;
    on_claim(&waited_route);
    let in_flight = second.await.unwrap();
    assert_eq!(in_flight.status, StatusCode::CONFLICT, "{}", in_flight.body);
    assert_eq!(in_flight.headers[header::RETRY_AFTER], "2");
    assert_eq!(
        (
            in_flight.json()["code"].as_str(),
            in_flight.json()["retry_after_seconds"].as_i64()
        ),
        (Some("in_flight"), Some(2))
    );
    hooks.release.notify_one();
    let held = held.await.unwrap();
    assert_eq!(held.status, StatusCode::OK, "{}", held.body);
    assert_eq!(held.json()["record_version"], 1);
    assert_eq!(footprint(&fixture).await, [9, 11, 13, 8, 8, 8]);
    let codes = validate_problems(&[
        &keyless,
        &stale,
        &mismatch,
        &moved,
        &unknown_key,
        &foreign_lookup,
        &missing,
        &short,
        &malformed,
        &duplicated,
        &two_headers,
        &padded,
        &not_json,
        &too_large,
        &cross_site,
        &foreign_path,
        &not_an_id,
        &in_flight,
    ]);
    assert_eq!(
        codes,
        json!([
            "conflict",
            "cross_site",
            "in_flight",
            "malformed_command",
            "malformed_idempotency_key",
            "missing_idempotency_key",
            "not_found",
            "payload_too_large",
            "stale"
        ])
    );
    record(
        &mut checks,
        "the JSON route answers 200 with the outcome document, 200 again on the identical retry, 409 conflict with the recovery view on a stale version or a changed payload, 412 stale on a moved work premise, 409 in_flight with Retry-After: 2 for the same key while its first command holds the claim, 200 on the outcome lookup by key (404 for another key or another principal), 400 for a missing, short, padded or repeated key and for a malformed, duplicate-member or non-JSON body, 413 over 256 KiB, 403 cross-site and 404 for a foreign path; eight commits in all",
        json!({"problem_codes": codes, "commits": 8, "in_flight_lock": waited_route.json()}),
    );
    record(
        &mut checks,
        "every problem body the route answered (conflict, stale, in_flight, the three 400 codes, payload_too_large, cross_site, not_found) validates under contracts/validate.py validate_problem for edition impl-2026-10-29.3 (the HTTP layer's not_found and cross_site carry exactly status and code), with Retry-After equal to retry_after_seconds",
        json!({"problem_codes": codes}),
    );

    // --- restart: every pool and store, then reopen ---
    let session_cookie = cookie.clone();
    drop(app);
    drop(auth);
    stores.close().await.unwrap();
    drop(stores);
    let restarted = Arc::new(Stores::new(fixture.settings()).unwrap());
    crate::storage::qualification::cold_start(&restarted).await;
    let author = request(&restarted, ORG, AUTHOR, 1);
    let detail = restarted
        .data
        .read_record_detail(&author, SPEND_APP, &s05.work, &s05.collection, EXP_002)
        .await
        .unwrap();
    assert_eq!(
        (detail.version, detail.work_version, detail.schema_version),
        (2, 1, 1)
    );
    assert_eq!(detail.publication, s05.publication);
    assert_eq!(
        detail
            .fields
            .iter()
            .map(|f| (f.id.as_str(), f.value.clone()))
            .collect::<Vec<_>>(),
        vec![
            ("status", json!({"type": "enum", "value": "reviewed"})),
            (
                "note",
                json!({"type": "text", "value": "Approved — synthetic only"})
            ),
        ]
    );
    assert!(detail.can_write);
    assert_eq!(
        detail
            .commands
            .iter()
            .map(|c| c.id.as_str())
            .collect::<Vec<_>>(),
        ["record_decision"]
    );
    assert_eq!(
        restarted
            .data
            .read_outcome(&author, SPEND_APP, &s05.work, "record_decision", IK[0])
            .await,
        Ok(Some(outcome1.clone()))
    );
    assert_eq!(
        restarted.data.commit_record(&author, &first).await,
        Ok(CommandResult::Replayed(outcome1.clone()))
    );
    // D7.11/D7.18: the restarted process holds no vault entry for the old
    // session, so the cookie is ended; a fresh session reopens the page.
    let restarted_auth = Arc::new(
        Auth::new(
            None,
            Some(restarted.clone()),
            Arc::new(TestPages) as Arc<dyn Pages>,
        )
        .unwrap(),
    );
    let restarted_app = commands::routes::router(Arc::new(Commands {
        auth: restarted_auth.clone(),
        page: Arc::new(TestPages),
    }))
    .fallback(http::fallback);
    assert_eq!(
        send(
            &restarted_app,
            "GET",
            &page_uri,
            Some(&session_cookie),
            "",
            &[]
        )
        .await
        .status,
        StatusCode::NOT_FOUND
    );
    let reference = restarted_auth
        .vault
        .insert("northstar", &vault_token())
        .unwrap();
    let reopened = restarted
        .workspace
        .mint_session_for_tests(ORG, AUTHOR, &reference)
        .await
        .unwrap();
    let page = send(&restarted_app, "GET", &demo_uri, Some(&reopened), "", &[]).await;
    assert_eq!(
        (
            field(&page.body, "version").as_str(),
            field(&page.body, "fields").as_str()
        ),
        ("2", "status=reviewed|note=Approved — synthetic only")
    );
    assert_eq!(footprint(&fixture).await, [9, 11, 13, 8, 8, 8]);
    record(
        &mut checks,
        "after every pool and store is replaced (and the old session ended with its vault), the EXP-002 decision record reads back at version 2 (reviewed) with its values, ik-1's outcome is unchanged and replays, and a fresh session reopens the page",
        json!({"version": "2", "fields": "status=reviewed|note=Approved — synthetic only", "footprint": [9, 11, 13, 8, 8, 8]}),
    );

    // --- SR10: the chains verify; outcomes name their events ---
    let out = operator(&fixture, &["verify", "--organization", ORG]);
    assert_eq!(out["verified"], true);
    assert_eq!(out["chains"]["data"]["events"], 8);
    assert_eq!(out["command_outcomes"], 8);
    let canary = operator(&fixture, &["verify", "--organization", OTHER]);
    assert_eq!(canary["chains"]["data"]["events"], 0);
    assert_eq!(next_sequence(&fixture).await, 10);
    assert_eq!(
        scalar(&fixture, &format!("SELECT count(*) FROM genui.command_outcomes o WHERE o.organization_id='{ORG}' AND NOT EXISTS (SELECT 1 FROM genui.audit_events e WHERE e.organization_id=o.organization_id AND e.event_id=o.audit_event_id AND e.writer_role='data' AND e.kind='command.committed' AND e.record_id=o.record_id AND e.outcome_digest=o.payload_digest)")).await,
        0
    );
    assert_eq!(
        scalar(&fixture, &format!("SELECT count(DISTINCT commit_sequence) FROM genui.internal_record_revisions WHERE organization_id='{ORG}'")).await,
        9
    );
    record(
        &mut checks,
        "the operator recomputes the data chain (eight command.committed events) to its head and every outcome names its own event with the record and payload digest; the canary's data chain is empty; the sequence is 10 after eight commits",
        json!({"verified": true, "data_events": 8, "command_outcomes": 8, "canary_data_events": 0, "next_sequence": 10, "distinct_commit_sequences": 9, "unpaired_outcomes": 0}),
    );

    // --- APP-030: general generated forms, after the S05 chain is counted ---
    let general = general_forms(
        &fixture,
        &restarted,
        &restarted_auth,
        &restarted_app,
        &reopened,
        &mut checks,
    )
    .await;
    let out = operator(&fixture, &["verify", "--organization", ORG]);
    assert_eq!(out["verified"], true);
    assert_eq!(out["chains"]["data"]["events"], 14);
    assert_eq!(out["command_outcomes"], 14);
    assert_eq!(next_sequence(&fixture).await, 16);
    assert_eq!(
        scalar(&fixture, &format!("SELECT count(*) FROM genui.command_outcomes o WHERE o.organization_id='{ORG}' AND NOT EXISTS (SELECT 1 FROM genui.audit_events e WHERE e.organization_id=o.organization_id AND e.event_id=o.audit_event_id AND e.writer_role='data' AND e.kind='command.committed' AND e.record_id=o.record_id AND e.outcome_digest=o.payload_digest)")).await,
        0
    );
    record(
        &mut checks,
        "APP-030: after the six general-form commits the operator recomputes the data chain (fourteen command.committed events) to its head, every outcome names its own event with the record and payload digest, and the sequence is 16",
        json!({"verified": true, "data_events": 14, "command_outcomes": 14, "next_sequence": 16, "unpaired_outcomes": 0}),
    );

    restarted.close().await.unwrap();
    super::qualification::docker(
        &["rm", "--force", "--volumes", &fixture.name],
        b"",
        "remove isolated database",
    );
    fixture.removed = true;
    std::fs::remove_dir_all(&fixture.directory.0).unwrap();
    record(
        &mut checks,
        "local database and private fixture files removed",
        json!({"removed": true}),
    );
    if let Some(path) = std::env::var_os("GENUI_COMMAND_REPORT") {
        std::fs::write(path, serde_json::to_vec_pretty(&json!({
            "schema_version": 1,
            "scope": "APP-013 isolated native PostgreSQL TLS record command, outcome and audit qualification",
            "managed_acceptance": false,
            "server_version": fixture.server_version,
            "s05": {"organization_id": ORG, "app_id": SPEND_APP, "work_id": s05.work, "collection_id": s05.collection,
                    "record_id": EXP_002, "publication_id": s05.publication, "definition_digest": s05.definition_digest},
            "first_outcome": outcome1.document(),
            "general_forms": general,
            "checks": checks,
            "passed": true,
            "limits": [
                "Synthetic local password authentication is not RDS IAM.",
                "Identities are synthetic registry-bound fixtures; the HTTP session is minted by a test-only constructor after the seeded membership, not by the fAuth exchange (the session campaign owns that path).",
                "The database itself is not restarted (tmpfs fixture); the restart is of every application pool and store.",
                "Lock waits are provoked by the pool's test-only checkpoints and a superuser transaction; APP-014 owns the revocation and adoption races in both orders.",
                "The record page is rendered by a test page renderer; the SSR page is covered by the binary test and the HTTP smoke.",
                "The ambiguous commit is provoked by pg_terminate_backend at a test-only checkpoint before COMMIT.",
                "APP-030: the browser's post and the activated page's request are sent by the campaign from the form parity vector; that the canvas client builds exactly that request from the same form is the admin test form-parity.test.ts, and no browser runs here."
            ]
        })).unwrap()).unwrap();
    }
}

// ===========================================================================
// APP-030: general generated forms. The checks above run on the seeded S05
// fixture. These run on a definition with every field kind a generated form
// can carry, admitted, published and saved through the shipped path, and on
// the one vector three places read: the route's unit tests
// (`commands::tests`), the canvas client's unit test
// (`app/admin/test/form-parity.test.ts`, which reads the literal below from
// this file) and `general_forms` here, on PostgreSQL.
// ===========================================================================

/// tenant_seed.SPACE, in both organizations (as `definition_qualification`).
const SPACE: &str = "00000000-0000-4000-8000-000000000384";
/// The general forms app; the vector's `app`.
pub(crate) const FORMS_APP: &str = "00000000-0000-4000-8000-000000003001";
const FORMS_REVISION: &str = "00000000-0000-4000-8000-000000003002";
/// The vector's records: the place its reference names, two entries, and an
/// entry no refused command may create.
const FORMS_PLACE: &str = "00000000-0000-4000-8000-0000000030a1";
const FORMS_R1: &str = "00000000-0000-4000-8000-0000000030b1";
const FORMS_R2: &str = "00000000-0000-4000-8000-0000000030b2";
const FORMS_R3: &str = "00000000-0000-4000-8000-0000000030b3";

/// A general app, nothing of the Spend Review fixture: a shared `places`
/// list and an `entries` list with one field of every kind a form can carry
/// (text, enum, date, timestamp, boolean, integer, decimal, money, reference,
/// multi-select), nullable and not. `log` creates an entry (its `state`
/// starts `open`), `revise` updates four of its fields, `settle` takes the
/// one declared transition `open → closed`.
pub(crate) fn general_forms_definition() -> Value {
    let place_fields = json!([
        {"id": "name", "value_type": {"type": "text"}, "nullable": false}
    ]);
    let entry_fields = json!([
        {"id": "title", "value_type": {"type": "text"}, "nullable": false},
        {"id": "kind", "value_type": {"type": "enum", "values": ["visit", "call", "note"]}, "nullable": false},
        {"id": "state", "value_type": {"type": "enum", "values": ["open", "closed"]}, "nullable": false},
        {"id": "day", "value_type": {"type": "date"}, "nullable": false},
        {"id": "seen_at", "value_type": {"type": "timestamp"}, "nullable": true},
        {"id": "done", "value_type": {"type": "boolean"}, "nullable": false},
        {"id": "count", "value_type": {"type": "integer", "unit": "items"}, "nullable": false},
        {"id": "hours", "value_type": {"type": "decimal", "unit": "hours", "scale": 2}, "nullable": true},
        {"id": "cost", "value_type": {"type": "money", "currency": "USD", "minor_unit_exponent": 2}, "nullable": true},
        {"id": "place", "value_type": {"type": "reference", "target_input": "places"}, "nullable": true},
        {"id": "tags", "value_type": {"type": "multi_enum", "values": ["red", "green", "blue"]}, "nullable": true},
        {"id": "note", "value_type": {"type": "text"}, "nullable": true}
    ]);
    let records = |id: &str, columns: Value| json!({"version": 1, "input_id": id, "schema_id": id, "columns": columns});
    let views = json!([
        {"id": "log", "kind": "form", "renderer_version": 1, "title": "Log an entry", "command_id": "log"},
        {"id": "entry_list", "kind": "records_list", "renderer_version": 1, "title": "Entries", "records": records("entries", json!(["title", "kind", "state", "day"]))},
        {"id": "place_list", "kind": "records_list", "renderer_version": 1, "title": "Places", "records": records("places", json!(["name"]))}
    ]);
    let layout: Vec<Value> = views
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .map(|(row, v)| json!({"view_id": v["id"], "column": 0, "row": row, "width": 12}))
        .collect();
    let every_field: Vec<&str> = entry_fields
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["id"].as_str().unwrap())
        .collect();
    let content = json!({
        "title": "General forms",
        "description": "Synthetic campaign app: one field of every kind a form can carry.",
        "inputs": [
            {"id": "places", "contract_id": "places_v1", "contract_version": 1, "kind": "records", "fields": place_fields},
            {"id": "entries", "contract_id": "entries_v1", "contract_version": 1, "kind": "records", "fields": entry_fields}
        ],
        "views": views,
        "record_schemas": [
            {"id": "places", "version": 1, "fields": place_fields},
            {"id": "entries", "version": 1, "fields": entry_fields}
        ],
        "commands": [
            {"id": "add_place", "record_schema_id": "places", "operation": "create", "writable_fields": ["name"], "transitions": []},
            {"id": "log", "record_schema_id": "entries", "operation": "create", "writable_fields": every_field, "transitions": [], "initial": [{"field_id": "state", "value": "open"}]},
            {"id": "revise", "record_schema_id": "entries", "operation": "update", "writable_fields": ["title", "done", "tags", "note"], "transitions": []},
            {"id": "settle", "record_schema_id": "entries", "operation": "create", "writable_fields": ["state"], "transitions": [{"field_id": "state", "from": "open", "to": "closed"}]}
        ],
        "links": [],
        "default_layout": layout
    });
    let canonical = crate::admission::encode(&content).unwrap();
    json!({
        "kind": "app_definition",
        "schema_version": 1,
        "organization_id": ORG,
        "app_id": FORMS_APP,
        "revision_id": FORMS_REVISION,
        "content": content,
        "digest": crate::admission::digest::digest(crate::admission::digest::APP_DEFINITION, &canonical),
    })
}

/// The form parity vector: three forms of the general definition as the
/// record page renders them (`pages.rs`; `controls`, in document order,
/// holding what a member typed) and the one `command_request` each must
/// become (`request`). The canvas card and app page form
/// (`query::canvas::form_card`) has the same names, order and spec echoes,
/// with a select where this vector has a text box for a declared enum; a
/// select and a text box post alike, and `commands::tests` holds both
/// renderers to the vector. The request is the same
/// whichever way it is sent: posted by the browser before any script runs
/// (`native_pairs`, then the route's form parse) or built by the activated
/// page (`commandRequest` in `app/admin/src/canvas/commands.ts`). A control
/// is `hidden`, `text`, `checkbox` (with `checked`) or `select` (with
/// `disabled` when the server offers nothing to choose); a spec echo carries
/// its `json`. The admin test reads the text between the two marker lines.
// FORM-PARITY-VECTOR-BEGIN
pub(crate) const FORM_PARITY: &str = r##"
{
  "app": "00000000-0000-4000-8000-000000003001",
  "work": "00000000-0000-4000-8000-000000003011",
  "cases": [
    {
      "name": "create_all_kinds",
      "command": "log",
      "controls": [
        {"name": "csrf", "type": "hidden", "value": "token"},
        {"name": "idempotency_key", "type": "hidden", "value": "000000000000000000000000000030c1"},
        {"name": "collection_id", "type": "hidden", "value": "00000000-0000-4000-8000-000000003012"},
        {"name": "publication_id", "type": "hidden", "value": "00000000-0000-4000-8000-000000003013"},
        {"name": "schema_id", "type": "hidden", "value": "entries"},
        {"name": "schema_version_expected", "type": "hidden", "value": "1"},
        {"name": "record_id", "type": "hidden", "value": "00000000-0000-4000-8000-0000000030b1"},
        {"name": "expected_record_version", "type": "hidden", "value": "0"},
        {"name": "expected_work_version", "type": "hidden", "value": "1"},
        {"name": "value.title", "type": "text", "value": "Site visit — café & \"quotes\" + 100% = ok"},
        {"name": "spec.title", "type": "hidden", "json": {"type": "text"}},
        {"name": "value.kind", "type": "text", "value": "visit"},
        {"name": "spec.kind", "type": "hidden", "json": {"type": "enum", "values": ["visit", "call", "note"]}},
        {"name": "value.state", "type": "text", "value": "open"},
        {"name": "spec.state", "type": "hidden", "json": {"type": "enum", "values": ["open", "closed"]}},
        {"name": "value.day", "type": "text", "value": "2026-12-02"},
        {"name": "spec.day", "type": "hidden", "json": {"type": "date"}},
        {"name": "value.seen_at", "type": "text", "value": "2026-12-02T15:04:05Z"},
        {"name": "spec.seen_at", "type": "hidden", "json": {"type": "timestamp"}},
        {"name": "value.done", "type": "text", "value": "true"},
        {"name": "spec.done", "type": "hidden", "json": {"type": "boolean"}},
        {"name": "value.count", "type": "text", "value": "12"},
        {"name": "spec.count", "type": "hidden", "json": {"type": "integer", "unit": "items"}},
        {"name": "value.hours", "type": "text", "value": "150"},
        {"name": "spec.hours", "type": "hidden", "json": {"type": "decimal", "unit": "hours", "scale": 2}},
        {"name": "value.cost", "type": "text", "value": "12.50"},
        {"name": "spec.cost", "type": "hidden", "json": {"type": "money", "currency": "USD", "minor_unit_exponent": 2}},
        {"name": "value.place", "type": "select", "value": "00000000-0000-4000-8000-0000000030a1"},
        {"name": "spec.place", "type": "hidden", "json": {"type": "reference", "target_input": "places"}},
        {"name": "value.tags", "type": "hidden", "value": ""},
        {"name": "value.tags", "type": "checkbox", "value": "red", "checked": true},
        {"name": "value.tags", "type": "checkbox", "value": "green", "checked": false},
        {"name": "value.tags", "type": "checkbox", "value": "blue", "checked": true},
        {"name": "spec.tags", "type": "hidden", "json": {"type": "multi_enum", "values": ["red", "green", "blue"]}},
        {"name": "value.note", "type": "text", "value": ""},
        {"name": "spec.note", "type": "hidden", "json": {"type": "text"}}
      ],
      "request": {
        "kind": "command_request", "schema_version": 1,
        "app_id": "00000000-0000-4000-8000-000000003001",
        "work_id": "00000000-0000-4000-8000-000000003011",
        "publication_id": "00000000-0000-4000-8000-000000003013",
        "command_id": "log", "schema_id": "entries", "schema_version_expected": 1,
        "record_id": "00000000-0000-4000-8000-0000000030b1",
        "expected_record_version": 0, "expected_work_version": 1,
        "values": [
          {"field_id": "title", "value": {"type": "text", "value": "Site visit — café & \"quotes\" + 100% = ok"}},
          {"field_id": "kind", "value": {"type": "enum", "value": "visit"}},
          {"field_id": "state", "value": {"type": "enum", "value": "open"}},
          {"field_id": "day", "value": {"type": "date", "value": "2026-12-02"}},
          {"field_id": "seen_at", "value": {"type": "timestamp", "value": "2026-12-02T15:04:05Z"}},
          {"field_id": "done", "value": {"type": "boolean", "value": true}},
          {"field_id": "count", "value": {"type": "integer", "value": "12", "unit": "items"}},
          {"field_id": "hours", "value": {"type": "decimal", "coefficient": "150", "scale": 2, "unit": "hours"}},
          {"field_id": "cost", "value": {"type": "money", "minor_units": "1250", "currency": "USD", "minor_unit_exponent": 2}},
          {"field_id": "place", "value": {"type": "reference", "input_id": "places", "record_id": "00000000-0000-4000-8000-0000000030a1"}},
          {"field_id": "tags", "value": {"type": "multi_enum", "values": ["red", "blue"]}},
          {"field_id": "note", "value": {"type": "null"}}
        ],
        "idempotency_key": "000000000000000000000000000030c1"
      }
    },
    {
      "name": "create_empties",
      "command": "log",
      "controls": [
        {"name": "csrf", "type": "hidden", "value": "token"},
        {"name": "idempotency_key", "type": "hidden", "value": "000000000000000000000000000030c2"},
        {"name": "collection_id", "type": "hidden", "value": "00000000-0000-4000-8000-000000003012"},
        {"name": "publication_id", "type": "hidden", "value": "00000000-0000-4000-8000-000000003013"},
        {"name": "schema_id", "type": "hidden", "value": "entries"},
        {"name": "schema_version_expected", "type": "hidden", "value": "1"},
        {"name": "record_id", "type": "hidden", "value": "00000000-0000-4000-8000-0000000030b2"},
        {"name": "expected_record_version", "type": "hidden", "value": "0"},
        {"name": "expected_work_version", "type": "hidden", "value": "1"},
        {"name": "value.title", "type": "text", "value": "Call back"},
        {"name": "spec.title", "type": "hidden", "json": {"type": "text"}},
        {"name": "value.kind", "type": "text", "value": "call"},
        {"name": "spec.kind", "type": "hidden", "json": {"type": "enum", "values": ["visit", "call", "note"]}},
        {"name": "value.state", "type": "text", "value": "open"},
        {"name": "spec.state", "type": "hidden", "json": {"type": "enum", "values": ["open", "closed"]}},
        {"name": "value.day", "type": "text", "value": "2026-12-03"},
        {"name": "spec.day", "type": "hidden", "json": {"type": "date"}},
        {"name": "value.seen_at", "type": "text", "value": ""},
        {"name": "spec.seen_at", "type": "hidden", "json": {"type": "timestamp"}},
        {"name": "value.done", "type": "text", "value": "false"},
        {"name": "spec.done", "type": "hidden", "json": {"type": "boolean"}},
        {"name": "value.count", "type": "text", "value": "0"},
        {"name": "spec.count", "type": "hidden", "json": {"type": "integer", "unit": "items"}},
        {"name": "value.hours", "type": "text", "value": ""},
        {"name": "spec.hours", "type": "hidden", "json": {"type": "decimal", "unit": "hours", "scale": 2}},
        {"name": "value.cost", "type": "text", "value": "-0.00"},
        {"name": "spec.cost", "type": "hidden", "json": {"type": "money", "currency": "USD", "minor_unit_exponent": 2}},
        {"name": "value.place", "type": "select", "value": "", "disabled": true},
        {"name": "spec.place", "type": "hidden", "json": {"type": "reference", "target_input": "places"}},
        {"name": "value.tags", "type": "hidden", "value": ""},
        {"name": "value.tags", "type": "checkbox", "value": "red", "checked": false},
        {"name": "value.tags", "type": "checkbox", "value": "green", "checked": false},
        {"name": "value.tags", "type": "checkbox", "value": "blue", "checked": false},
        {"name": "spec.tags", "type": "hidden", "json": {"type": "multi_enum", "values": ["red", "green", "blue"]}},
        {"name": "value.note", "type": "text", "value": " keep  spaces "},
        {"name": "spec.note", "type": "hidden", "json": {"type": "text"}}
      ],
      "request": {
        "kind": "command_request", "schema_version": 1,
        "app_id": "00000000-0000-4000-8000-000000003001",
        "work_id": "00000000-0000-4000-8000-000000003011",
        "publication_id": "00000000-0000-4000-8000-000000003013",
        "command_id": "log", "schema_id": "entries", "schema_version_expected": 1,
        "record_id": "00000000-0000-4000-8000-0000000030b2",
        "expected_record_version": 0, "expected_work_version": 1,
        "values": [
          {"field_id": "title", "value": {"type": "text", "value": "Call back"}},
          {"field_id": "kind", "value": {"type": "enum", "value": "call"}},
          {"field_id": "state", "value": {"type": "enum", "value": "open"}},
          {"field_id": "day", "value": {"type": "date", "value": "2026-12-03"}},
          {"field_id": "seen_at", "value": {"type": "null"}},
          {"field_id": "done", "value": {"type": "boolean", "value": false}},
          {"field_id": "count", "value": {"type": "integer", "value": "0", "unit": "items"}},
          {"field_id": "hours", "value": {"type": "null"}},
          {"field_id": "cost", "value": {"type": "money", "minor_units": "0", "currency": "USD", "minor_unit_exponent": 2}},
          {"field_id": "tags", "value": {"type": "null"}},
          {"field_id": "note", "value": {"type": "text", "value": " keep  spaces "}}
        ],
        "idempotency_key": "000000000000000000000000000030c2"
      }
    },
    {
      "name": "update_revise",
      "command": "revise",
      "controls": [
        {"name": "csrf", "type": "hidden", "value": "token"},
        {"name": "idempotency_key", "type": "hidden", "value": "000000000000000000000000000030c3"},
        {"name": "collection_id", "type": "hidden", "value": "00000000-0000-4000-8000-000000003012"},
        {"name": "publication_id", "type": "hidden", "value": "00000000-0000-4000-8000-000000003013"},
        {"name": "schema_id", "type": "hidden", "value": "entries"},
        {"name": "schema_version_expected", "type": "hidden", "value": "1"},
        {"name": "record_id", "type": "hidden", "value": "00000000-0000-4000-8000-0000000030b1"},
        {"name": "expected_record_version", "type": "hidden", "value": "1"},
        {"name": "expected_work_version", "type": "hidden", "value": "1"},
        {"name": "value.title", "type": "text", "value": "Site visit (revised)"},
        {"name": "spec.title", "type": "hidden", "json": {"type": "text"}},
        {"name": "value.done", "type": "text", "value": "false"},
        {"name": "spec.done", "type": "hidden", "json": {"type": "boolean"}},
        {"name": "value.tags", "type": "hidden", "value": ""},
        {"name": "value.tags", "type": "checkbox", "value": "red", "checked": false},
        {"name": "value.tags", "type": "checkbox", "value": "green", "checked": true},
        {"name": "value.tags", "type": "checkbox", "value": "blue", "checked": false},
        {"name": "spec.tags", "type": "hidden", "json": {"type": "multi_enum", "values": ["red", "green", "blue"]}},
        {"name": "value.note", "type": "text", "value": "Follow up next week"},
        {"name": "spec.note", "type": "hidden", "json": {"type": "text"}}
      ],
      "request": {
        "kind": "command_request", "schema_version": 1,
        "app_id": "00000000-0000-4000-8000-000000003001",
        "work_id": "00000000-0000-4000-8000-000000003011",
        "publication_id": "00000000-0000-4000-8000-000000003013",
        "command_id": "revise", "schema_id": "entries", "schema_version_expected": 1,
        "record_id": "00000000-0000-4000-8000-0000000030b1",
        "expected_record_version": 1, "expected_work_version": 1,
        "values": [
          {"field_id": "title", "value": {"type": "text", "value": "Site visit (revised)"}},
          {"field_id": "done", "value": {"type": "boolean", "value": false}},
          {"field_id": "tags", "value": {"type": "multi_enum", "values": ["green"]}},
          {"field_id": "note", "value": {"type": "text", "value": "Follow up next week"}}
        ],
        "idempotency_key": "000000000000000000000000000030c3"
      }
    }
  ]
}
"##;
// FORM-PARITY-VECTOR-END

pub(crate) fn form_parity() -> Value {
    serde_json::from_str(FORM_PARITY).expect("the parity vector is JSON")
}

/// The name and value pairs a browser posts from these controls with no
/// script (HTML form submission): document order, a disabled control never,
/// a checkbox only when checked. A control's `json` posts as its compact
/// text (the spec echo).
pub(crate) fn native_pairs(controls: &Value) -> Vec<(String, String)> {
    controls
        .as_array()
        .expect("controls")
        .iter()
        .filter(|control| control["disabled"] != json!(true))
        .filter(|control| control["type"] != json!("checkbox") || control["checked"] == json!(true))
        .map(|control| {
            let value = match control.get("json") {
                Some(spec) => spec.to_string(),
                None => control["value"].as_str().expect("value").to_owned(),
            };
            (control["name"].as_str().expect("name").to_owned(), value)
        })
        .collect()
}

fn encode_owned(pairs: &[(String, String)]) -> String {
    let mut out = url::form_urlencoded::Serializer::new(String::new());
    for (name, value) in pairs {
        out.append_pair(name, value);
    }
    out.finish()
}
/// Replaces the one posted value of `name`.
fn set(pairs: &mut [(String, String)], name: &str, value: &str) {
    let mut found = pairs.iter_mut().filter(|(posted, _)| posted == name);
    let slot = found.next().unwrap_or_else(|| panic!("{name} is posted"));
    slot.1 = value.to_owned();
    assert!(found.next().is_none(), "{name} is posted once");
}
/// Growth of records, revisions, claims, outcomes and data-chain events.
fn grew(before: [i64; 6], after: [i64; 6]) -> [i64; 5] {
    [0, 1, 3, 4, 5].map(|slot| after[slot] - before[slot])
}
/// One record of one work: its revisions, its stored outcomes, and the
/// `command.committed` events those outcomes name.
async fn record_rows(fixture: &Fixture, work: &str, record: &str) -> [i64; 3] {
    [
        scalar(fixture, &format!("SELECT count(*) FROM genui.internal_record_revisions WHERE work_id='{work}' AND record_id='{record}'")).await,
        scalar(fixture, &format!("SELECT count(*) FROM genui.command_outcomes WHERE work_id='{work}' AND record_id='{record}'")).await,
        scalar(fixture, &format!("SELECT count(*) FROM genui.audit_events e JOIN genui.command_outcomes o ON o.organization_id=e.organization_id AND o.audit_event_id=e.event_id WHERE o.work_id='{work}' AND o.record_id='{record}' AND e.writer_role='data' AND e.kind='command.committed' AND e.record_id=o.record_id")).await,
    ]
}

/// One saved work of the general forms app, driven through the route.
struct FormsWork<'a> {
    app: &'a Router,
    work: String,
    publication: String,
    entries: String,
}
const FORM_HEADERS: [(&str, &str); 2] = [
    ("sec-fetch-site", "same-origin"),
    ("content-type", "application/x-www-form-urlencoded"),
];
impl FormsWork<'_> {
    fn page_uri(&self, record: &str) -> String {
        format!(
            "/work/{FORMS_APP}/{}/records/{}/{record}",
            self.work, self.entries
        )
    }
    fn action(&self, command: &str) -> String {
        format!("/v1/work/{FORMS_APP}/{}/commands/{command}", self.work)
    }
    /// The server-rendered record page of an entry, as `cookie` may read it.
    async fn page(&self, cookie: &str, record: &str) -> String {
        let shown = send(
            self.app,
            "GET",
            &self.page_uri(record),
            Some(cookie),
            "",
            &[],
        )
        .await;
        assert_eq!(shown.status, StatusCode::OK, "{}", shown.body);
        shown.body
    }
    /// The page's spec echo of every field, by field id.
    fn specs(page: &str) -> Vec<(String, Value)> {
        field(page, "specs")
            .split('|')
            .map(|echo| {
                let (name, spec) = echo.split_once('=').expect("spec echo");
                (
                    name.strip_prefix("spec.").expect("spec input").to_owned(),
                    serde_json::from_str(spec).expect("spec JSON"),
                )
            })
            .collect()
    }
    /// The vector's case is this page's form: the same writable fields in the
    /// same order, each with the spec the server echoes.
    fn matches_vector(page: &str, case: &Value) {
        assert_eq!(field(page, "command"), case["command"].as_str().unwrap());
        let specs = Self::specs(page);
        let echoed: Vec<(String, Value)> = case["controls"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|control| {
                let id = control["name"].as_str()?.strip_prefix("spec.")?;
                Some((id.to_owned(), control["json"].clone()))
            })
            .collect();
        let writable: Vec<String> = field(page, "writable")
            .split('|')
            .map(str::to_owned)
            .collect();
        assert_eq!(
            echoed.iter().map(|(id, _)| id.clone()).collect::<Vec<_>>(),
            writable
        );
        for (id, spec) in &echoed {
            let served = specs.iter().find(|(served, _)| served == id);
            assert_eq!(served.map(|(_, spec)| spec), Some(spec), "{id}");
        }
    }
    /// The premise the page's form carries in hidden fields.
    fn premise(&self, page: &str, record: &str) -> Vec<(String, String)> {
        [
            ("csrf", field(page, "csrf")),
            ("idempotency_key", field(page, "key")),
            ("collection_id", self.entries.clone()),
            ("publication_id", self.publication.clone()),
            ("schema_id", "entries".to_owned()),
            ("schema_version_expected", "1".to_owned()),
            ("record_id", record.to_owned()),
            ("expected_record_version", field(page, "version")),
            ("expected_work_version", field(page, "work_version")),
        ]
        .map(|(name, value)| (name.to_owned(), value))
        .to_vec()
    }
    /// What the browser posts from this page's form before any script runs:
    /// the page's premise, then the case's typed controls.
    fn native(&self, page: &str, case: &Value, record: &str) -> Vec<(String, String)> {
        let mut pairs = self.premise(page, record);
        pairs.extend(
            native_pairs(&case["controls"])
                .into_iter()
                .filter(|(name, _)| name.starts_with("value.") || name.starts_with("spec.")),
        );
        pairs
    }
    /// What the activated page sends for the same form: the case's
    /// `command_request` under the page's premise and key.
    fn island(&self, page: &str, case: &Value, record: &str) -> Value {
        let mut document = case["request"].clone();
        assert_eq!(document["app_id"], FORMS_APP);
        document["work_id"] = json!(self.work);
        document["publication_id"] = json!(self.publication);
        document["record_id"] = json!(record);
        document["expected_record_version"] = json!(field(page, "version").parse::<i64>().unwrap());
        document["expected_work_version"] =
            json!(field(page, "work_version").parse::<i64>().unwrap());
        document["idempotency_key"] = json!(field(page, "key"));
        document
    }
    async fn post_form(&self, cookie: &str, command: &str, pairs: &[(String, String)]) -> Reply {
        send(
            self.app,
            "POST",
            &self.action(command),
            Some(cookie),
            &encode_owned(pairs),
            &FORM_HEADERS,
        )
        .await
    }
    async fn post_json(&self, cookie: &str, command: &str, document: &Value) -> Reply {
        send(
            self.app,
            "POST",
            &self.action(command),
            Some(cookie),
            &serde_json::to_string(document).unwrap(),
            &json_headers(document["idempotency_key"].as_str().unwrap()),
        )
        .await
    }
    /// A form post that must return to the record's page with `notice`.
    async fn noticed(
        &self,
        cookie: &str,
        command: &str,
        record: &str,
        pairs: &[(String, String)],
        notice: &str,
    ) {
        let posted = self.post_form(cookie, command, pairs).await;
        assert_eq!(posted.status, StatusCode::SEE_OTHER, "{}", posted.body);
        assert_eq!(
            posted.location(),
            format!("{}?notice={notice}", self.page_uri(record)),
            "{command}: {pairs:?}"
        );
    }
    /// A JSON post that must answer 200 with a committed outcome document.
    async fn stored(&self, cookie: &str, command: &str, document: &Value) -> Value {
        let posted = self.post_json(cookie, command, document).await;
        assert_eq!(posted.status, StatusCode::OK, "{}", posted.body);
        let outcome = posted.json();
        assert_eq!(
            (outcome["kind"].as_str(), outcome["state"].as_str()),
            (Some("command_outcome"), Some("committed")),
            "{outcome}"
        );
        outcome
    }
    /// The stored outcome under a key, read back by the key.
    async fn looked_up(&self, cookie: &str, command: &str, key: &str) -> Value {
        let found = send(
            self.app,
            "GET",
            &format!("{}/outcomes/{key}", self.action(command)),
            Some(cookie),
            "",
            &[],
        )
        .await;
        assert_eq!(found.status, StatusCode::OK, "{}", found.body);
        found.json()
    }
}

/// APP-030: the general forms app through the shipped path and the route.
/// Returns the report's `general_forms` member.
async fn general_forms(
    fixture: &Fixture,
    stores: &Stores,
    auth: &Auth,
    app: &Router,
    cookie: &str,
    checks: &mut Vec<Value>,
) -> Value {
    let author = request(stores, ORG, AUTHOR, 1);
    let created = operator(
        fixture,
        &[
            "create-app",
            "--organization",
            ORG,
            "--app",
            FORMS_APP,
            "--space",
            SPACE,
            "--owner",
            AUTHOR,
        ],
    );
    assert_eq!(created["granted"], json!(["edit_definition"]));
    for permission in ["discover", "run"] {
        grant(fixture, AUTHOR, permission, &["--app", FORMS_APP]);
    }
    let admitted = crate::admission::admit_definition(
        &serde_json::to_vec(&general_forms_definition()).unwrap(),
    )
    .expect("the general forms definition admits");
    let revision = stores
        .workspace
        .create_definition_revision(&author, FORMS_APP, &admitted)
        .await
        .unwrap();
    let PublishResult::Published(publication) = stores
        .control
        .publish(&author, FORMS_APP, &revision.revision, POLICY)
        .await
        .unwrap()
    else {
        panic!("uncontended publication is not stale");
    };
    let bindings = ["places", "entries"].map(|id| WorkBinding::Records {
        input: id.into(),
        schema: id.into(),
    });
    let saved = stores
        .workspace
        .create_work(
            &author,
            FORMS_APP,
            &publication.publication_id,
            "General forms (synthetic campaign)",
            &bindings,
        )
        .await
        .unwrap();
    let entries_of = |listing: &RecordsListing| {
        listing
            .collections
            .iter()
            .find(|collection| collection.schema == "entries")
            .expect("the entries collection")
            .collection
            .clone()
    };
    let listing = stores
        .data
        .list_records(&author, FORMS_APP, &saved.work)
        .await
        .unwrap();
    let forms = FormsWork {
        app,
        work: saved.work.clone(),
        publication: publication.publication_id.clone(),
        entries: entries_of(&listing),
    };
    let vector = form_parity();
    assert_eq!(vector["app"], FORMS_APP);
    let case = |name: &str| {
        vector["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|case| case["name"] == name)
            .unwrap_or_else(|| panic!("vector case {name}"))
            .clone()
    };
    let (create, empties, revise) = (
        case("create_all_kinds"),
        case("create_empties"),
        case("update_revise"),
    );
    let base = footprint(fixture).await;
    // The place the first entry refers to, filed through the JSON route.
    forms
        .stored(
            cookie,
            "add_place",
            &json!({
                "kind": "command_request", "schema_version": 1, "app_id": FORMS_APP,
                "work_id": forms.work, "publication_id": forms.publication,
                "command_id": "add_place", "schema_id": "places", "schema_version_expected": 1,
                "record_id": FORMS_PLACE, "expected_record_version": 0, "expected_work_version": 1,
                "values": [{"field_id": "name", "value": {"type": "text", "value": "Depot"}}],
                "idempotency_key": "000000000000000000000000000030c0",
            }),
        )
        .await;
    record(
        checks,
        "APP-030: a general definition (a shared places list and an entries list with one field of every kind: text, enum, date, timestamp, boolean, integer, decimal, money, reference, multi-select) admits, publishes and saves through the shipped path, apart from the seeded Spend Review fixture",
        json!({"app_id": FORMS_APP, "work_id": forms.work, "collection_id": forms.entries}),
    );

    // --- the browser posts the form first; the activated page retries ---
    let page = forms.page(cookie, FORMS_R1).await;
    assert_eq!(
        (
            field(&page, "version").as_str(),
            field(&page, "exists").as_str(),
            field(&page, "can_write").as_str()
        ),
        ("0", "false", "true")
    );
    FormsWork::matches_vector(&page, &create);
    let first_key = field(&page, "key");
    let start = footprint(fixture).await;
    let native = forms.native(&page, &create, FORMS_R1);
    forms
        .noticed(cookie, "log", FORMS_R1, &native, "committed")
        .await;
    let once = footprint(fixture).await;
    assert_eq!(grew(start, once), [1, 1, 1, 1, 1]);
    assert_eq!(record_rows(fixture, &forms.work, FORMS_R1).await, [1, 1, 1]);
    let island = forms.island(&page, &create, FORMS_R1);
    let first_outcome = forms.stored(cookie, "log", &island).await;
    assert_eq!(first_outcome["record_id"], FORMS_R1);
    assert_eq!(
        forms.looked_up(cookie, "log", &first_key).await,
        first_outcome
    );
    assert_eq!(forms.stored(cookie, "log", &island).await, first_outcome);
    forms
        .noticed(cookie, "log", FORMS_R1, &native, "replayed")
        .await;
    assert_eq!(footprint(fixture).await, once);
    // The same key with one value edited is a conflict either way.
    let mut edited = island.clone();
    edited["values"][0]["value"]["value"] = json!("Edited after the first submit");
    let conflict = forms.post_json(cookie, "log", &edited).await;
    assert_eq!(
        (conflict.status, conflict.json()["code"].as_str()),
        (StatusCode::CONFLICT, Some("conflict")),
        "{}",
        conflict.body
    );
    assert!(conflict.json()["recovery_view"].is_object());
    let mut edited_form = native.clone();
    set(
        &mut edited_form,
        "value.title",
        "Edited after the first submit",
    );
    forms
        .noticed(cookie, "log", FORMS_R1, &edited_form, "conflict")
        .await;
    assert_eq!(footprint(fixture).await, once);
    assert_eq!(record_rows(fixture, &forms.work, FORMS_R1).await, [1, 1, 1]);
    let filed = "title=Site visit — café & \"quotes\" + 100% = ok|kind=visit|state=open|day=2026-12-02|seen_at=2026-12-02T15:04:05Z|done=true|count=12|hours=150|cost=12.50|place=00000000-0000-4000-8000-0000000030a1|tags=red, blue|note=";
    let shown = forms.page(cookie, FORMS_R1).await;
    assert_eq!(
        (
            field(&shown, "version").as_str(),
            field(&shown, "fields").as_str()
        ),
        ("1", filed)
    );
    record(
        checks,
        "APP-030: the general form posted by the browser before any script runs (form-urlencoded, the page's key) commits record version 1 once; the activated page's retry of the same form (the vector's command_request as JSON, the same key) answers 200 with the stored outcome, equal to the lookup by key, and the form posted again returns replayed: one record, one revision, one claim, one outcome and one command.committed event, and every one of the twelve typed values reads back as typed. One value edited under the same key is a conflict through either body (409 with the recovery view; notice=conflict) and writes nothing",
        json!({"record_id": FORMS_R1, "idempotency_key": first_key, "grew": [1, 1, 1, 1, 1], "record_rows": [1, 1, 1], "outcome": first_outcome, "fields": filed}),
    );

    // --- the activated page sends first; the browser's post is the retry ---
    let page = forms.page(cookie, FORMS_R2).await;
    let start = footprint(fixture).await;
    let island = forms.island(&page, &empties, FORMS_R2);
    let second_outcome = forms.stored(cookie, "log", &island).await;
    let once = footprint(fixture).await;
    assert_eq!(grew(start, once), [1, 1, 1, 1, 1]);
    let native = forms.native(&page, &empties, FORMS_R2);
    forms
        .noticed(cookie, "log", FORMS_R2, &native, "replayed")
        .await;
    assert_eq!(
        forms.looked_up(cookie, "log", &field(&page, "key")).await,
        second_outcome
    );
    assert_eq!(footprint(fixture).await, once);
    assert_eq!(record_rows(fixture, &forms.work, FORMS_R2).await, [1, 1, 1]);
    let sparse = "title=Call back|kind=call|state=open|day=2026-12-03|seen_at=|done=false|count=0|hours=|cost=0.00|place=|tags=|note= keep  spaces ";
    let shown = forms.page(cookie, FORMS_R2).await;
    assert_eq!(
        (
            field(&shown, "version").as_str(),
            field(&shown, "fields").as_str()
        ),
        ("1", sparse)
    );
    record(
        checks,
        "APP-030: in the other order (the activated page's JSON first, then the browser's post of the same form under the same key) the post returns replayed and nothing more is written; empty nullable fields, nothing checked in the multi-select and a reference with nothing to choose (never posted) store as null through both bodies",
        json!({"record_id": FORMS_R2, "grew": [1, 1, 1, 1, 1], "record_rows": [1, 1, 1], "fields": sparse}),
    );

    // --- an update form: the same one outcome ---
    let page = forms.page(cookie, FORMS_R1).await;
    FormsWork::matches_vector(&page, &revise);
    let start = footprint(fixture).await;
    let native = forms.native(&page, &revise, FORMS_R1);
    forms
        .noticed(cookie, "revise", FORMS_R1, &native, "committed")
        .await;
    let once = footprint(fixture).await;
    assert_eq!(grew(start, once), [0, 1, 1, 1, 1]);
    let island = forms.island(&page, &revise, FORMS_R1);
    let revised_outcome = forms.stored(cookie, "revise", &island).await;
    assert_eq!(
        forms
            .looked_up(cookie, "revise", &field(&page, "key"))
            .await,
        revised_outcome
    );
    assert_eq!(footprint(fixture).await, once);
    assert_eq!(record_rows(fixture, &forms.work, FORMS_R1).await, [2, 2, 2]);
    let revised = "title=Site visit (revised)|kind=visit|state=open|day=2026-12-02|seen_at=2026-12-02T15:04:05Z|done=false|count=12|hours=150|cost=12.50|place=00000000-0000-4000-8000-0000000030a1|tags=green|note=Follow up next week";
    let shown = forms.page(cookie, FORMS_R1).await;
    assert_eq!(
        (
            field(&shown, "version").as_str(),
            field(&shown, "fields").as_str()
        ),
        ("2", revised)
    );
    record(
        checks,
        "APP-030: the update form (revise: four writable fields of an existing entry) posted by the browser commits version 2 once and the activated page's retry under the same key returns the stored outcome: one more revision, claim, outcome and event, no new record; the fields the command does not write keep their values",
        json!({"record_id": FORMS_R1, "grew": [0, 1, 1, 1, 1], "record_rows": [2, 2, 2], "fields": revised}),
    );

    // --- the server judges every value of a general form ---
    let start = footprint(fixture).await;
    let mut refused_edits = Vec::new();
    for (name, text) in [
        ("value.title", ""),
        ("value.kind", "meeting"),
        ("value.state", "closed"),
        ("value.day", "12/02/2026"),
        ("value.seen_at", "yesterday"),
        ("value.count", "1.5"),
        ("value.hours", "one"),
        ("value.place", "not-a-record"),
        ("spec.count", "{\"type\":\"text\"}"),
        (
            "spec.place",
            "{\"type\":\"reference\",\"target_input\":\"entries\"}",
        ),
    ] {
        let page = forms.page(cookie, FORMS_R3).await;
        let mut pairs = forms.native(&page, &create, FORMS_R3);
        set(&mut pairs, name, text);
        forms
            .noticed(cookie, "log", FORMS_R3, &pairs, "refused")
            .await;
        refused_edits.push(json!([name, text]));
    }
    // A multi-select out of the declared order, or with an undeclared value.
    for forged in [vec!["blue", "red"], vec!["red", "purple"]] {
        let page = forms.page(cookie, FORMS_R3).await;
        let mut pairs = forms.native(&page, &create, FORMS_R3);
        pairs.retain(|(name, _)| name != "value.tags");
        pairs.extend(
            forged
                .iter()
                .map(|value| ("value.tags".to_owned(), (*value).to_owned())),
        );
        forms
            .noticed(cookie, "log", FORMS_R3, &pairs, "refused")
            .await;
        refused_edits.push(json!(["value.tags", forged]));
    }
    // Money the form cannot read exactly is malformed before storage.
    let page = forms.page(cookie, FORMS_R3).await;
    let mut pairs = forms.native(&page, &create, FORMS_R3);
    set(&mut pairs, "value.cost", "12.501");
    let malformed = forms.post_form(cookie, "log", &pairs).await;
    assert_eq!(
        (malformed.status, malformed.json()["code"].as_str()),
        (StatusCode::BAD_REQUEST, Some("malformed_command")),
        "{}",
        malformed.body
    );
    // A field the update does not write, added to its form.
    let page = forms.page(cookie, FORMS_R1).await;
    let mut pairs = forms.native(&page, &revise, FORMS_R1);
    set(&mut pairs, "value.title", "Site visit (revised twice)");
    pairs.push(("value.cost".to_owned(), "1.00".to_owned()));
    pairs.push((
        "spec.cost".to_owned(),
        "{\"type\":\"money\",\"currency\":\"USD\",\"minor_unit_exponent\":2}".to_owned(),
    ));
    forms
        .noticed(cookie, "revise", FORMS_R1, &pairs, "refused")
        .await;
    assert_eq!(footprint(fixture).await, start);
    assert_eq!(record_rows(fixture, &forms.work, FORMS_R3).await, [0, 0, 0]);
    assert_eq!(
        field(&forms.page(cookie, FORMS_R1).await, "fields"),
        revised
    );
    record(
        checks,
        "APP-030: on the general form the server refuses, with nothing written, a required field left empty, a value outside the enum, a create that does not start at the declared initial state, a malformed date, timestamp, integer, decimal and reference, a spec echo edited to another type or another target list, a multi-select out of the declared order or with an undeclared value, and a field the update command does not write (each returns to the record page with notice=refused); money with more decimal places than the currency is 400 malformed_command",
        json!({"refused": refused_edits, "malformed": ["value.cost", "12.501"], "unwritable": "value.cost on revise", "grew": [0, 0, 0, 0, 0]}),
    );

    // --- the declared transition, and who may take it ---
    for permission in ["discover", "run"] {
        grant(fixture, REVIEWER, permission, &["--app", FORMS_APP]);
    }
    for permission in ["record_read", "record_write"] {
        grant(
            fixture,
            REVIEWER,
            permission,
            &["--app", FORMS_APP, "--work", &forms.work],
        );
    }
    let reviewer_reference = auth.vault.insert("northstar", &vault_token()).unwrap();
    let reviewer_cookie = stores
        .workspace
        .mint_session_for_tests(ORG, REVIEWER, &reviewer_reference)
        .await
        .unwrap();
    let settle = |forms: &FormsWork<'_>, page: &str, state: &str| {
        let mut pairs = forms.premise(page, FORMS_R1);
        pairs.push(("value.state".to_owned(), state.to_owned()));
        pairs.push((
            "spec.state".to_owned(),
            "{\"type\":\"enum\",\"values\":[\"open\",\"closed\"]}".to_owned(),
        ));
        pairs
    };
    let start = footprint(fixture).await;
    // The entry's filer never takes the transition on their own entry.
    let page = forms.page(cookie, FORMS_R1).await;
    forms
        .noticed(
            cookie,
            "settle",
            FORMS_R1,
            &settle(&forms, &page, "closed"),
            "refused",
        )
        .await;
    assert_eq!(footprint(fixture).await, start);
    let page = forms.page(&reviewer_cookie, FORMS_R1).await;
    forms
        .noticed(
            &reviewer_cookie,
            "settle",
            FORMS_R1,
            &settle(&forms, &page, "closed"),
            "committed",
        )
        .await;
    let once = footprint(fixture).await;
    assert_eq!(grew(start, once), [0, 1, 1, 1, 1]);
    // Back to open is not a declared transition; closed again changes nothing.
    for state in ["open", "closed"] {
        let page = forms.page(&reviewer_cookie, FORMS_R1).await;
        forms
            .noticed(
                &reviewer_cookie,
                "settle",
                FORMS_R1,
                &settle(&forms, &page, state),
                "refused",
            )
            .await;
    }
    assert_eq!(footprint(fixture).await, once);
    let settled = revised.replace("state=open", "state=closed");
    let shown = forms.page(cookie, FORMS_R1).await;
    assert_eq!(
        (
            field(&shown, "version").as_str(),
            field(&shown, "fields").as_str()
        ),
        ("3", settled.as_str())
    );
    record(
        checks,
        "APP-030: the general definition's one declared transition (settle: open → closed) is refused for the entry's filer, commits once for another member with record_write (version 3), and is refused back to open and as a repeat; only the state changed",
        json!({"record_id": FORMS_R1, "grew": [0, 1, 1, 1, 1], "record_rows": [3, 3, 3], "fields": settled}),
    );

    // --- a record id and a key belong to one saved work ---
    let second = stores
        .workspace
        .create_work(
            &author,
            FORMS_APP,
            &publication.publication_id,
            "General forms, second work (synthetic campaign)",
            &bindings,
        )
        .await
        .unwrap();
    let second_listing = stores
        .data
        .list_records(&author, FORMS_APP, &second.work)
        .await
        .unwrap();
    let other = FormsWork {
        app,
        work: second.work.clone(),
        publication: publication.publication_id.clone(),
        entries: entries_of(&second_listing),
    };
    assert_ne!(other.entries, forms.entries);
    let page = other.page(cookie, FORMS_R1).await;
    assert_eq!(
        (
            field(&page, "version").as_str(),
            field(&page, "exists").as_str()
        ),
        ("0", "false")
    );
    // The first work's collection is not one of the second work's.
    let crossed = send(
        app,
        "GET",
        &format!(
            "/work/{FORMS_APP}/{}/records/{}/{FORMS_R1}",
            other.work, forms.entries
        ),
        Some(cookie),
        "",
        &[],
    )
    .await;
    assert_eq!(crossed.status, StatusCode::NOT_FOUND);
    // The first work's record id under the first work's first key.
    let start = footprint(fixture).await;
    let mut twin = other.island(&page, &empties, FORMS_R1);
    twin["idempotency_key"] = json!(first_key);
    let twin_outcome = other.stored(cookie, "log", &twin).await;
    assert_eq!(grew(start, footprint(fixture).await), [1, 1, 1, 1, 1]);
    assert_ne!(
        twin_outcome["audit_event_id"],
        first_outcome["audit_event_id"]
    );
    assert_eq!(
        forms.looked_up(cookie, "log", &first_key).await,
        first_outcome
    );
    assert_eq!(record_rows(fixture, &forms.work, FORMS_R1).await, [3, 3, 3]);
    assert_eq!(record_rows(fixture, &other.work, FORMS_R1).await, [1, 1, 1]);
    assert_eq!(
        field(&forms.page(cookie, FORMS_R1).await, "fields"),
        settled
    );
    record(
        checks,
        "APP-030: record identity and the idempotency key are per saved work: in a second work of the same publication the first work's record id is absent (version 0) and its collection is the uniform 404; the same record id under the first work's first key commits a separate record there (version 1, its own audit event) and leaves the first work's record at version 3 and its stored outcome unchanged",
        json!({"work_id": forms.work, "second_work_id": other.work, "record_id": FORMS_R1, "first_work_rows": [3, 3, 3], "second_work_rows": [1, 1, 1]}),
    );

    let after = footprint(fixture).await;
    assert_eq!(grew(base, after), [4, 6, 6, 6, 6]);
    json!({
        "app_id": FORMS_APP,
        "work_id": forms.work,
        "second_work_id": other.work,
        "collection_id": forms.entries,
        "publication_id": forms.publication,
        "commits": 6,
        "vector_cases": ["create_all_kinds", "create_empties", "update_revise"],
    })
}
