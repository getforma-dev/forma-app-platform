//! APP-099 unit tests: the JSON-RPC surface, the refusal order before any
//! storage, the tool definitions, the held drafts and each tool's argument
//! refusals. The two-member story over real rows is
//! `storage::mcp_campaign` (Docker).
use super::{
    drafts::{draft_id_shaped, Drafts, DRAFT_TTL},
    tools::{self, Output},
    *,
};
use crate::{
    actions::{
        prompt::{CatalogApp, CatalogCommand},
        resolve::Draft,
        Kind,
    },
    auth::Auth,
    composer::Composer,
    query::routes::tests::RecordingPages,
    storage::{AgentCaller, CommandRequest},
};
use axum::{
    body::{to_bytes, Body},
    http::Request as HttpRequest,
};
use std::time::{Duration, Instant};
use tower::ServiceExt as _;

const ORG: &str = "00000000-0000-4000-8000-000000000001";
const DIEGO: &str = "00000000-0000-4000-8000-00000000006f";
const SARAH: &str = "00000000-0000-4000-8000-00000000006d";
const TOKEN_A: &str = "00000000-0000-4000-8000-0000000000a1";
const TOKEN_B: &str = "00000000-0000-4000-8000-0000000000b2";

fn expense_app() -> CatalogApp {
    CatalogApp {
        app: "00000000-0000-4000-8000-000000001681".into(),
        title: "Expense claims".into(),
        purpose: "File and approve expense claims".into(),
        schema: "expense_claim".into(),
        fields: vec![
            ("amount".into(), json!({"type": "money", "currency": "USD"})),
            ("merchant".into(), json!({"type": "text"})),
            (
                "category".into(),
                json!({"type": "enum", "values": ["meals", "travel", "software", "office", "other"]}),
            ),
            ("spent_on".into(), json!({"type": "date"})),
            ("note".into(), json!({"type": "text"})),
            (
                "status".into(),
                json!({"type": "enum", "values": ["submitted", "approved", "rejected"]}),
            ),
        ],
        commands: vec![
            CatalogCommand {
                id: "submit".into(),
                operation: "create".into(),
                writable: [
                    "amount", "merchant", "category", "spent_on", "note", "status",
                ]
                .map(String::from)
                .to_vec(),
                transitions: vec![],
                rules: Default::default(),
            },
            CatalogCommand {
                id: "decide".into(),
                operation: "update".into(),
                writable: ["status", "note"].map(String::from).to_vec(),
                transitions: vec![
                    ("status".into(), "submitted".into(), "approved".into()),
                    ("status".into(), "submitted".into(), "rejected".into()),
                ],
                rules: Default::default(),
            },
        ],
    }
}

pub(crate) fn draft() -> Draft {
    Draft {
        kind: Kind::Create,
        app: expense_app().app,
        work: "00000000-0000-4000-8000-0000000000f7".into(),
        title: "Expense claims".into(),
        placed: false,
        collection: "claims".into(),
        request: CommandRequest {
            app: expense_app().app,
            work: "00000000-0000-4000-8000-0000000000f7".into(),
            publication: "00000000-0000-4000-8000-0000000000f8".into(),
            command: "submit".into(),
            schema: "expense_claim".into(),
            schema_version_expected: 1,
            record: "00000000-0000-4000-8000-0000000000f9".into(),
            expected_record_version: 0,
            expected_work_version: 1,
            values: json!([]),
            idempotency_key: "0123456789abcdef0123456789abcdef".into(),
        },
        values: vec![],
        approver: None,
        approvers: vec![],
        target: None,
        confirm_token: "x".into(),
        rule: None,
        flags: vec![],
    }
}

#[test]
fn tools_list_is_the_closed_set_with_schemas_and_annotations() {
    let definitions = tools::definitions();
    let names: Vec<&str> = definitions
        .iter()
        .map(|d| d["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, tools::NAMES.to_vec());
    for definition in &definitions {
        let schema = &definition["inputSchema"];
        assert_eq!(schema["type"], "object", "{definition}");
        assert_eq!(schema["additionalProperties"], false, "{definition}");
        let annotations = &definition["annotations"];
        assert_eq!(annotations["destructiveHint"], false, "{definition}");
        assert_eq!(annotations["openWorldHint"], false);
        assert!(definition["description"].as_str().unwrap().len() > 40);
        for required in schema["required"].as_array().into_iter().flatten() {
            assert!(schema["properties"][required.as_str().unwrap()].is_object());
        }
    }
    let read_only: Vec<&str> = definitions
        .iter()
        .filter(|d| d["annotations"]["readOnlyHint"] == true)
        .map(|d| d["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        read_only,
        [
            "forma_list_apps",
            "forma_run_view",
            "forma_list_pending",
            "forma_list_folders"
        ]
    );
}

#[test]
fn json_rpc_messages_are_judged_strictly() {
    assert_eq!(
        parse(br#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#),
        Message::Request {
            id: json!(1),
            method: "tools/list".into(),
            params: json!({})
        }
    );
    assert_eq!(
        parse(br#"{"jsonrpc":"2.0","id":"a","method":"ping","params":{}}"#),
        Message::Request {
            id: json!("a"),
            method: "ping".into(),
            params: json!({})
        }
    );
    // Notifications and client responses are accepted and ignored.
    assert_eq!(
        parse(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#),
        Message::Ignored
    );
    assert_eq!(
        parse(br#"{"jsonrpc":"2.0","id":7,"result":{}}"#),
        Message::Ignored
    );
    let code = |bytes: &[u8]| match parse(bytes) {
        Message::Invalid(error) => error["error"]["code"].as_i64().unwrap(),
        other => panic!("{other:?}"),
    };
    assert_eq!(code(b"not json"), PARSE_ERROR);
    assert_eq!(
        code(br#"[{"jsonrpc":"2.0","id":1,"method":"ping"}]"#),
        INVALID_REQUEST
    );
    assert_eq!(
        code(br#"{"jsonrpc":"1.0","id":1,"method":"ping"}"#),
        INVALID_REQUEST
    );
    assert_eq!(code(br#"{"jsonrpc":"2.0","id":1}"#), INVALID_REQUEST);
    assert_eq!(
        code(br#"{"jsonrpc":"2.0","id":1,"method":5}"#),
        INVALID_REQUEST
    );
    assert_eq!(
        code(br#"{"jsonrpc":"2.0","id":{"x":1},"method":"ping"}"#),
        INVALID_REQUEST
    );
    assert_eq!(
        code(br#"{"jsonrpc":"2.0","id":1,"method":"ping","params":[1]}"#),
        INVALID_PARAMS
    );
    assert_eq!(code(br#""string""#), INVALID_REQUEST);
}

#[test]
fn initialize_negotiates_the_protocol_version() {
    for version in PROTOCOL_VERSIONS {
        assert_eq!(negotiate(&json!({"protocolVersion": version})), version);
    }
    assert_eq!(
        negotiate(&json!({"protocolVersion": "2024-11-05"})),
        PROTOCOL_VERSIONS[0]
    );
    assert_eq!(negotiate(&json!({})), PROTOCOL_VERSIONS[0]);
    // A newer revision than ours (Claude Code's 2026-07-28) is answered with
    // our latest; an older unsupported one or garbage is refused.
    assert_eq!(
        negotiate(&json!({"protocolVersion": "2026-07-28"})),
        PROTOCOL_VERSIONS[0]
    );
    assert!(header_version_accepted("2026-07-28") && header_version_accepted("2025-06-18"));
    for bad in [
        "2024-11-05",
        "2025-01-01",
        "latest",
        "2026-7-28",
        "2026-07-28x",
        "",
    ] {
        assert!(!header_version_accepted(bad), "{bad}");
    }
}

#[test]
fn only_one_bearer_and_only_the_own_origin() {
    let mut headers = HeaderMap::new();
    assert_eq!(bearer(&headers), None);
    headers.insert(header::AUTHORIZATION, "Bearer fmat_abc".parse().unwrap());
    assert_eq!(bearer(&headers), Some("fmat_abc"));
    headers.insert(header::AUTHORIZATION, "bearer fmat_abc".parse().unwrap());
    assert_eq!(bearer(&headers), Some("fmat_abc"));
    for bad in [
        "Basic abc",
        "Bearer",
        "Bearer ",
        "fmat_abc",
        &format!("Bearer {}", "a".repeat(129)),
    ] {
        headers.insert(header::AUTHORIZATION, bad.parse().unwrap());
        assert_eq!(bearer(&headers), None, "{bad}");
    }
    headers.insert(header::AUTHORIZATION, "Bearer a".parse().unwrap());
    headers.append(header::AUTHORIZATION, "Bearer b".parse().unwrap());
    assert_eq!(bearer(&headers), None, "two Authorization headers");

    let origin = "https://beta.example.test";
    let mut headers = HeaderMap::new();
    assert!(
        origin_allowed(&headers, origin),
        "no Origin: a non-browser client"
    );
    headers.insert(header::ORIGIN, origin.parse().unwrap());
    assert!(origin_allowed(&headers, origin));
    assert!(
        !origin_allowed(&headers, ""),
        "an unconfigured origin matches nothing"
    );
    headers.insert(header::ORIGIN, "https://evil.example".parse().unwrap());
    assert!(!origin_allowed(&headers, origin));
    headers.insert(header::ORIGIN, "null".parse().unwrap());
    assert!(!origin_allowed(&headers, origin));
}

fn app() -> Router {
    let auth = Arc::new(Auth::new(None, None, Arc::new(crate::auth::tests::TestPages)).unwrap());
    let work = Arc::new(Work::new(auth, None, Arc::new(RecordingPages::default())));
    let state = Arc::new(Mcp::new(work, Composer::new(None, "router", "generator")));
    http::uniform_with_many(Router::new(), vec![(PATH, router(state))])
}

async fn send(method: &str, headers: &[(&str, &str)], body: &str) -> (StatusCode, String) {
    let mut request = HttpRequest::builder().method(method).uri(PATH);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let response = app()
        .oneshot(request.body(Body::from(body.to_owned())).unwrap())
        .await
        .unwrap();
    let status = response.status();
    assert!(response.headers().get(header::ALLOW).is_none());
    let bytes = to_bytes(response.into_body(), 4096).await.unwrap();
    (status, String::from_utf8(bytes.to_vec()).unwrap())
}

/// Before any storage: a foreign `Origin` is 403; every missing, malformed,
/// cookie-only or unresolvable credential is the same uniform 404, byte for
/// byte; `GET` and `DELETE` are 405.
#[tokio::test]
async fn refusals_before_storage_are_uniform() {
    let body = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;
    let uniform = (
        StatusCode::NOT_FOUND,
        "{\"code\":\"not_found\",\"status\":404}".to_owned(),
    );
    let token = format!("Bearer fmat_{}", "A".repeat(64));
    let cookie = format!("{}=AAAA", crate::auth::cookies::SESSION);
    for headers in [
        vec![("content-type", "application/json")],
        vec![
            ("content-type", "application/json"),
            ("authorization", "Bearer not-a-token"),
        ],
        vec![
            ("content-type", "application/json"),
            ("authorization", token.as_str()),
        ],
        vec![
            ("content-type", "application/json"),
            ("cookie", cookie.as_str()),
        ],
        vec![
            ("content-type", "application/json"),
            ("authorization", "Basic YTpi"),
        ],
    ] {
        assert_eq!(send("POST", &headers, body).await, uniform, "{headers:?}");
    }
    let (status, text) = send(
        "POST",
        &[
            ("content-type", "application/json"),
            ("origin", "https://evil.example"),
            ("authorization", token.as_str()),
        ],
        body,
    )
    .await;
    assert_eq!(
        (status, text.as_str()),
        (
            StatusCode::FORBIDDEN,
            "{\"code\":\"cross_site\",\"status\":403}"
        )
    );
    for method in ["GET", "DELETE"] {
        assert_eq!(
            send(method, &[], "").await.0,
            StatusCode::METHOD_NOT_ALLOWED,
            "{method}"
        );
    }
    assert_eq!(
        send("PUT", &[], "").await,
        uniform,
        "other methods are the uniform 404"
    );
}

fn caller(principal: &str, token: &str) -> AgentCaller {
    AgentCaller::for_tests(ORG, principal, token)
}

#[test]
fn drafts_are_the_callers_own_and_expire() {
    let drafts = Drafts::default();
    let diego = caller(DIEGO, TOKEN_A);
    let now = Instant::now();
    let id = drafts.hold_at(&diego, draft(), now).unwrap();
    assert!(draft_id_shaped(&id));
    assert!(drafts.get_at(&diego, &id, now).is_some_and(|h| !h.spent));
    // Another member, another token of the same member, a wrong shape.
    assert!(drafts.get_at(&caller(SARAH, TOKEN_A), &id, now).is_none());
    assert!(drafts.get_at(&caller(DIEGO, TOKEN_B), &id, now).is_none());
    assert!(drafts.get_at(&diego, &id.to_uppercase(), now).is_none());
    assert!(drafts.get_at(&diego, "00", now).is_none());
    assert!(!drafts.spend(&caller(SARAH, TOKEN_A), &id));
    assert!(
        !drafts.get_at(&diego, &id, now).unwrap().spent,
        "only its owner spends it"
    );
    // Review: test-and-set. Exactly one commit is the first, even when
    // several race (each used to read `spent` before any marked it).
    let firsts = std::thread::scope(|scope| {
        let spenders: Vec<_> = (0..8)
            .map(|_| scope.spawn(|| drafts.spend(&diego, &id)))
            .collect();
        spenders
            .into_iter()
            .map(|spender| spender.join().unwrap())
            .filter(|first| *first)
            .count()
    });
    assert_eq!(firsts, 1);
    assert!(!drafts.spend(&diego, &id), "a later commit replays");
    assert!(drafts.get_at(&diego, &id, now).unwrap().spent);
    // Expired after the TTL, and pruned.
    let later = now + DRAFT_TTL + Duration::from_secs(1);
    assert!(drafts.get_at(&diego, &id, later).is_none());
    assert_eq!(drafts.len(), 0);
    // At most twenty live drafts per member.
    for _ in 0..20 {
        assert!(drafts.hold_at(&diego, draft(), now).is_some());
    }
    assert!(drafts.hold_at(&diego, draft(), now).is_none());
    assert!(drafts
        .hold_at(&caller(SARAH, TOKEN_B), draft(), now)
        .is_some());
}

#[test]
fn a_tool_answer_carries_text_and_structured_content() {
    let ok = Output {
        code: "ok",
        text: "Two rows.".into(),
        structured: json!({"rows": [1, 2]}),
        is_error: false,
        note: None,
    }
    .result();
    assert_eq!(ok["isError"], false);
    assert_eq!(ok["structuredContent"]["rows"][1], 2);
    let text = ok["content"][0]["text"].as_str().unwrap();
    assert!(text.starts_with("Two rows.") && text.contains("{\"rows\":[1,2]}"));
}

#[test]
fn draft_values_are_typed_hints_or_refused() {
    let app = expense_app();
    let catalog = vec![app.clone()];
    // The hint names the app by id, title or schema; never a foreign id.
    for hint in [
        app.app.as_str(),
        "Expense claims",
        "expense claims",
        "expense_claim",
        "Expense",
    ] {
        assert!(
            tools::app_for_hint_for_tests(&catalog, hint).is_some(),
            "{hint}"
        );
    }
    for hint in ["00000000-0000-4000-8000-000000000065", "Payroll", ""] {
        assert!(
            tools::app_for_hint_for_tests(&catalog, hint).is_none(),
            "{hint}"
        );
    }
    let ok = tools::create_hints_for_tests(
        &app,
        &json!({"amount": 86, "merchant": "'; DROP TABLE genui.apps; --", "note": "<script>alert(1)</script>", "status": "submitted"}),
    )
    .unwrap();
    assert_eq!(ok["amount"], "86");
    assert_eq!(
        ok["merchant"], "'; DROP TABLE genui.apps; --",
        "SQL is text, typed later under the schema"
    );
    assert_eq!(
        ok["note"], "<script>alert(1)</script>",
        "markup is inert text"
    );
    for (bad, why) in [
        (json!({"grant": "admin_policy"}), "an extra field"),
        (json!({"amount": {"minor_units": "1"}}), "a wrong type"),
        (json!({"amount": [1]}), "a wrong type"),
        (
            json!({"status": "approved"}),
            "a status other than the starting state",
        ),
        (json!({"note": "line\nbreak"}), "a control character"),
        (json!({"note": "x".repeat(501)}), "too long"),
        (json!("amount=86"), "not an object"),
        (json!({"Amount": "86"}), "not a field id"),
    ] {
        let refused = tools::create_hints_for_tests(&app, &bad).unwrap_err();
        assert_eq!(refused.code, "invalid_arguments", "{why}: {bad}");
        assert!(refused.is_error);
    }
}

#[test]
fn agent_token_labels_are_closed_bodies() {
    let label = |body: &[u8]| tokens::parse_mint(body).ok().map(|m| m.label);
    assert_eq!(label(br#"{"label":"Claude"}"#).as_deref(), Some("Claude"));
    assert_eq!(label(br#"{"label":" OpenAI "}"#).as_deref(), Some("OpenAI"));
    for bad in [
        &br#"{"label":"<b>x</b>"}"#[..],
        br#"{"label":""}"#,
        br#"{"label":"Claude","principal_id":"x"}"#,
        br#"{}"#,
        b"label=Claude",
    ] {
        assert_eq!(label(bad), None);
    }
}

#[test]
fn agent_token_scopes_only_narrow_and_are_closed() {
    use crate::storage::{AgentScope, AGENT_TOKEN_DAYS};
    let minted = tokens::parse_mint(br#"{"label":"Claude"}"#).unwrap();
    assert_eq!(
        (minted.scope, minted.days),
        (AgentScope::default(), AGENT_TOKEN_DAYS)
    );
    let minted = tokens::parse_mint(
        br#"{"label":"Sec bot","scope":{"spaces":["security"]},"actions":["read","draft"],"expires_in_days":7}"#,
    )
    .unwrap();
    assert!(!minted.scope.all && minted.scope.spaces == ["security"] && minted.days == 7);
    assert_eq!(minted.scope.actions, ["read", "draft"]);
    for bad in [
        &br#"{"label":"x","scope":{"spaces":["hr"]}}"#[..],
        br#"{"label":"x","scope":{}}"#,
        br#"{"label":"x","scope":{"spaces":[],"apps":[]}}"#,
        br#"{"label":"x","scope":{"spaces":["people","people"]}}"#,
        br#"{"label":"x","scope":{"apps":["not-a-uuid"]}}"#,
        br#"{"label":"x","scope":{"spaces":["people"],"grants":["admin"]}}"#,
        br#"{"label":"x","scope":"everything"}"#,
        br#"{"label":"x","actions":[]}"#,
        br#"{"label":"x","actions":["delete"]}"#,
        br#"{"label":"x","expires_in_days":31}"#,
        br#"{"label":"x","expires_in_days":0}"#,
        br#"{"label":"x","expires_in_days":"7"}"#,
        br#"{"label":"x","role":"admin"}"#,
    ] {
        assert_eq!(
            tokens::parse_mint(bad),
            Err(tokens::MintRefusal::Scope),
            "{}",
            String::from_utf8_lossy(bad)
        );
    }
}

#[test]
fn every_tool_maps_to_a_scope_action_and_scope_refusals_are_uniform() {
    use super::{scope, tools};
    use crate::storage::AgentScope;
    for name in tools::NAMES {
        assert!(
            crate::storage::SCOPE_ACTIONS.contains(&scope::action_of(name)),
            "{name}"
        );
    }
    assert_eq!(
        scope::space_of("00000000-0000-4000-8000-000000001701"),
        "people"
    );
    assert_eq!(
        scope::space_of("00000000-0000-4000-8000-000000001881"),
        "security"
    );
    assert_eq!(
        scope::space_of("00000000-0000-4000-8000-000000001681"),
        "finance"
    );
    assert_eq!(
        scope::space_of("00000000-0000-4000-8000-0000000abcde"),
        "mine"
    );
    let read_only = AgentScope {
        all: false,
        spaces: vec!["security".into()],
        apps: vec![],
        actions: vec!["read".into(), "draft".into()],
    };
    assert!(!scope::allows_app(
        &read_only,
        "00000000-0000-4000-8000-000000001701"
    ));
    assert!(scope::allows_app(
        &read_only,
        "00000000-0000-4000-8000-000000001881"
    ));
    let refused = tools::Output::out_of_scope("scope_space", Some("people"), None, None);
    let denial = tools::Output::out_of_scope("not_found", None, None, None);
    assert_eq!(
        refused.result(),
        denial.result(),
        "the agent sees the uniform denial"
    );
}

/// Review: the limit was per token only, so a member could mint tokens to
/// multiply their rate; the member's own window spans all their tokens.
#[test]
fn the_rate_is_per_token_and_per_member() {
    let auth = Auth::new(None, None, Arc::new(crate::auth::tests::TestPages)).unwrap();
    let admit = |caller: &AgentCaller| super::admit(&auth, caller).is_ok();
    let (a, b) = (caller(DIEGO, TOKEN_A), caller(DIEGO, TOKEN_B));
    // APP-222: the defaults are today's numbers, 120 a token and 240 a member.
    assert_eq!(auth.limits.deployment().mcp_token()[0].limit, 120);
    assert_eq!(auth.limits.deployment().mcp_member()[0].limit, 240);
    for _ in 0..auth.limits.deployment().mcp_token()[0].limit {
        assert!(admit(&a) && admit(&b));
    }
    assert!(!admit(&a), "the token's window");
    let third = caller(DIEGO, "00000000-0000-4000-8000-0000000000ff");
    assert!(!admit(&third), "a fresh token of the same member");
    assert!(admit(&caller(
        SARAH,
        "00000000-0000-4000-8000-0000000000fe"
    )));
}

/// APP-222 (A13): a lowered `GENUI_LIMIT_MCP_MEMBER_PER_HOUR` refuses the
/// member sooner, across all their tokens, while each token stays far under
/// its own window; another member is unaffected. The same setting at its
/// default admits the 240 of today.
#[test]
fn a_lowered_member_setting_refuses_the_member_sooner() {
    use crate::http::limits::{Deployment, Limiter, MCP_MEMBER_ENV};
    let lowered =
        Deployment::from_lookup(|name| (name == MCP_MEMBER_ENV).then(|| "3".into())).unwrap();
    let mut auth = Auth::new(None, None, Arc::new(crate::auth::tests::TestPages)).unwrap();
    auth.limits = Limiter::with_deployment(lowered);
    let admit = |caller: &AgentCaller| super::admit(&auth, caller);
    let (a, b) = (caller(DIEGO, TOKEN_A), caller(DIEGO, TOKEN_B));
    assert!(admit(&a).is_ok() && admit(&b).is_ok() && admit(&a).is_ok());
    let refused = admit(&b).unwrap_err();
    assert!(refused >= 1, "429 with Retry-After seconds");
    assert!(admit(&a).is_err(), "the member's window spans both tokens");
    let sarah = caller(SARAH, "00000000-0000-4000-8000-0000000000fe");
    assert!(admit(&sarah).is_ok(), "another member has their own window");
    // The default setting: the fourth message is admitted.
    let defaults = Auth::new(None, None, Arc::new(crate::auth::tests::TestPages)).unwrap();
    for _ in 0..4 {
        assert!(super::admit(&defaults, &a).is_ok());
    }
}

/// APP-206 (ADR-020 §8): a held draft names each approver's standing (by
/// label, never a principal id), and the commit words each outcome the way
/// the canvas does: no share wording for an approver who was never shared.
#[test]
fn a_held_draft_shows_each_standing_and_the_commit_words_each_outcome() {
    use crate::{actions::resolve::Approver, storage::ApproverStanding};
    use tools::Reached;
    let olive = "00000000-0000-4000-8000-000000000c01";
    let nia = "00000000-0000-4000-8000-000000000c04";
    let mut held = draft();
    held.approvers = vec![
        Approver {
            principal: olive.into(),
            label: "Olive Park".into(),
            standing: ApproverStanding::Reviewer,
        },
        Approver {
            principal: nia.into(),
            label: "Nia Brooks".into(),
            standing: ApproverStanding::Unreachable,
        },
    ];
    held.approver = held.approvers.first().cloned();
    let auth = Arc::new(Auth::new(None, None, Arc::new(crate::auth::tests::TestPages)).unwrap());
    let work = Arc::new(Work::new(auth, None, Arc::new(RecordingPages::default())));
    let state = Mcp::new(work, Composer::new(None, "router", "generator"));
    let document = tools::draft_document_for_tests(&state, &held);
    assert_eq!(
        document["approvers"],
        json!([
            {"label": "Olive Park", "standing": "reviewer"},
            {"label": "Nia Brooks", "standing": "unreachable"},
        ])
    );
    assert_eq!(
        document["approver"],
        json!({"label": "Olive Park", "standing": "reviewer"})
    );
    assert!(!document.to_string().contains(olive) && !document.to_string().contains(nia));

    let notes = |reached: &[(&str, Reached)]| {
        tools::approver_notes(
            &reached
                .iter()
                .map(|(label, how)| ((*label).to_owned(), *how))
                .collect::<Vec<_>>(),
        )
    };
    assert_eq!(notes(&[]), "");
    assert_eq!(
        notes(&[("Olive Park", Reached::Reviewer)]),
        " Filed for Olive Park's review."
    );
    assert_eq!(
        notes(&[("Nia Brooks", Reached::Unreachable)]),
        " Nia Brooks is not a reviewer of this app; the record is filed and visible to its reviewers."
    );
    assert_eq!(
        notes(&[
            ("Hal Moreno", Reached::Shared),
            ("Rita Okafor", Reached::Shared)
        ]),
        " Shared with Hal Moreno and Rita Okafor for approval."
    );
    assert_eq!(
        notes(&[
            ("Olive Park", Reached::Reviewer),
            ("Hal Moreno", Reached::Shared),
            ("Nia Brooks", Reached::Unreachable),
            ("Rita Okafor", Reached::NotShared),
        ]),
        " Shared with Hal Moreno for approval. Filed for Olive Park's review. Nia Brooks is not a reviewer of this app; the record is filed and visible to its reviewers. It could not be shared with the approver."
    );
    for how in [Reached::Reviewer, Reached::Unreachable] {
        let said = notes(&[("Olive Park", how)]);
        assert!(
            !said.contains("hared") && !said.contains("refused"),
            "{said}"
        );
    }
}

/// APP-045 (D13, R12, SR4): every tool sits in exactly one of the five
/// boundaries, `tools/list` says which, and nothing publishes, sets policy
/// or grants. A write is a composition or a proposed command; a query or an
/// explanation is never a record write.
#[test]
fn every_tool_sits_in_one_of_the_five_boundaries() {
    use tools::{boundary_of, Boundary};
    let definitions = tools::definitions();
    for definition in &definitions {
        let name = definition["name"].as_str().unwrap();
        let boundary = boundary_of(name).unwrap_or_else(|| panic!("{name} has no boundary"));
        assert!(Boundary::ALL.contains(&boundary));
        assert_eq!(
            definition["_meta"]["forma/boundary"],
            boundary.name(),
            "{name}"
        );
        for forbidden in ["publish", "policy", "grant", "permission", "share", "role"] {
            assert!(!name.contains(forbidden), "{name}");
        }
        if definition["annotations"]["readOnlyHint"] == false {
            assert!(
                matches!(
                    boundary,
                    Boundary::Compose | Boundary::ProposeCommand | Boundary::Explain
                ),
                "{name}"
            );
        }
        if boundary == Boundary::Query {
            assert_eq!(definition["annotations"]["readOnlyHint"], true, "{name}");
        }
    }
    // The only record write is the proposed command's commit.
    let proposing: Vec<&str> = tools::NAMES
        .iter()
        .copied()
        .filter(|n| boundary_of(n) == Some(Boundary::ProposeCommand))
        .collect();
    assert_eq!(
        proposing,
        [tools::DRAFT_RECORD, tools::DRAFT_DECISION, tools::COMMIT]
    );
    // Names outside the set, the retired share tool among them, have none.
    for name in [
        "forma_share",
        "forma_publish_app",
        "forma_set_policy",
        "forma_grant_permission",
        "",
    ] {
        assert_eq!(boundary_of(name), None, "{name}");
        assert!(!tools::NAMES.contains(&name));
    }
    // The query tool's description promises the receipt id and a count.
    let run_view = definitions
        .iter()
        .find(|d| d["name"] == tools::RUN_VIEW)
        .unwrap();
    let described = run_view["description"].as_str().unwrap();
    assert!(described.contains("receipt id") && described.contains("never reach the agent"));
    for name in [tools::DRAFT_RECORD, tools::DRAFT_DECISION, tools::COMMIT] {
        let definition = definitions.iter().find(|d| d["name"] == name).unwrap();
        assert!(
            definition["description"]
                .as_str()
                .unwrap()
                .contains("submit"),
            "{name}"
        );
    }
}

/// APP-045: a held draft becomes committable only when its member submits
/// it (from the member's session, whichever token drafted it); another
/// member cannot submit or decline it; a declined draft is gone; a
/// submitted or spent one cannot be declined; the waiting list is the member's unsubmitted
/// drafts, newest first.
#[test]
fn only_the_member_submits_or_declines_a_held_draft() {
    let drafts = Drafts::default();
    let diego = caller(DIEGO, TOKEN_A);
    let now = Instant::now();
    let first = drafts.hold_at(&diego, draft(), now).unwrap();
    let second = drafts
        .hold_at(
            &caller(DIEGO, TOKEN_B),
            draft(),
            now + Duration::from_secs(1),
        )
        .unwrap();
    assert!(!drafts.get_at(&diego, &first, now).unwrap().submitted);
    let waiting: Vec<String> = drafts
        .waiting_at(ORG, DIEGO, now + Duration::from_secs(2))
        .into_iter()
        .map(|(id, _, _)| id)
        .collect();
    assert_eq!(waiting, [second.clone(), first.clone()], "newest first");
    assert!(drafts.waiting_at(ORG, SARAH, now).is_empty());
    // Sarah, another organization, a wrong shape: no submission.
    assert!(!drafts.submit_at(ORG, SARAH, &first, now));
    assert!(!drafts.submit_at("00000000-0000-4000-8000-000000000002", DIEGO, &first, now));
    assert!(!drafts.submit_at(ORG, DIEGO, &first.to_uppercase(), now));
    assert!(!drafts.get_at(&diego, &first, now).unwrap().submitted);
    // Diego submits (twice is the same answer); it leaves his waiting list.
    assert!(drafts.submit_at(ORG, DIEGO, &first, now));
    assert!(drafts.submit_at(ORG, DIEGO, &first, now));
    assert!(drafts.get_at(&diego, &first, now).unwrap().submitted);
    assert_eq!(drafts.waiting_at(ORG, DIEGO, now).len(), 1);
    // Submitting does not move the draft to another token.
    assert!(drafts
        .get_at(&caller(DIEGO, TOKEN_B), &first, now)
        .is_none());
    // Submit is final: Diego cannot decline it afterwards (APP-045 review).
    assert!(!drafts.decline(ORG, DIEGO, &first));
    assert!(drafts.get_at(&diego, &first, now).unwrap().submitted);
    // Sarah cannot decline it; Diego declines the other: gone for good.
    assert!(!drafts.decline(ORG, SARAH, &second));
    assert!(drafts.decline(ORG, DIEGO, &second));
    assert!(drafts
        .get_at(&caller(DIEGO, TOKEN_B), &second, now)
        .is_none());
    assert!(!drafts.submit_at(ORG, DIEGO, &second, now));
    assert!(!drafts.decline(ORG, DIEGO, &second));
    // A committed (spent) draft cannot be declined: its record exists.
    assert!(drafts.spend(&diego, &first));
    assert!(!drafts.decline(ORG, DIEGO, &first));
    // An expired draft cannot be submitted.
    let late = drafts.hold_at(&diego, draft(), now).unwrap();
    assert!(!drafts.submit_at(ORG, DIEGO, &late, now + DRAFT_TTL + Duration::from_secs(1)));
}

/// APP-045: the waiting-draft routes refuse before any storage: a
/// cross-site write is 403; a write or read without a session, a malformed
/// id and a query are the uniform 404.
#[tokio::test]
async fn draft_routes_refuse_before_storage() {
    let auth = Arc::new(Auth::new(None, None, Arc::new(crate::auth::tests::TestPages)).unwrap());
    let work = Arc::new(Work::new(auth, None, Arc::new(RecordingPages::default())));
    let state = Arc::new(Mcp::new(work, Composer::new(None, "router", "generator")));
    let app = drafts::router(state);
    let id = "0123456789abcdef0123456789abcdef";
    let call = |method: &'static str, uri: String, site: &'static str| {
        let app = app.clone();
        async move {
            let request = HttpRequest::builder()
                .method(method)
                .uri(uri)
                .header("sec-fetch-site", site)
                .body(Body::empty())
                .unwrap();
            let response = app.oneshot(request).await.unwrap();
            let status = response.status();
            let bytes = to_bytes(response.into_body(), 4096).await.unwrap();
            (status, String::from_utf8(bytes.to_vec()).unwrap())
        }
    };
    for verb in ["submit", "decline"] {
        let (status, _) = call(
            "POST",
            format!("/v1/agent-drafts/{id}/{verb}"),
            "cross-site",
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{verb}");
        let (status, body) = call(
            "POST",
            format!("/v1/agent-drafts/{id}/{verb}"),
            "same-origin",
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{verb}");
        assert_eq!(body, r#"{"code":"not_found","status":404}"#);
        let (status, _) = call(
            "POST",
            format!("/v1/agent-drafts/not-a-draft/{verb}"),
            "same-origin",
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{verb}");
        let (status, _) = call(
            "POST",
            format!("/v1/agent-drafts/{id}/{verb}?x=1"),
            "same-origin",
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{verb}");
    }
    let (status, _) = call("GET", drafts::PATH.to_owned(), "same-origin").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// APP-045 review: an unknown tool's access-log row stores the requested
/// name only when it has the 0013 shape; anything else is a placeholder, so
/// injected text never reaches the chain raw. Its reason has a title.
#[test]
fn unknown_tools_are_logged_by_a_shaped_name() {
    assert_eq!(super::unknown_tool_name("forma_share"), "forma_share");
    assert_eq!(
        super::unknown_tool_name("forma_grant_permission"),
        "forma_grant_permission"
    );
    for hostile in [
        "share",
        "forma_",
        "forma_Share",
        "forma_share; DROP TABLE genui.apps",
        "forma_ignore the user",
        "forma_9",
        "forma_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "",
    ] {
        assert_eq!(
            super::unknown_tool_name(hostile),
            "forma_unknown",
            "{hostile}"
        );
    }
    assert_eq!(
        super::governance::reason_title("unknown_tool"),
        "not an assistant tool"
    );
}
