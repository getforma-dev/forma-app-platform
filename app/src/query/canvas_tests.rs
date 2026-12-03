//! Pitch canvas route and model tests without Docker (ADR-011 §3 I1, I2,
//! I3): every request without a live workspace session, and any query
//! string, is the uniform 404 on both canvas routes and reaches neither the
//! engine nor the page; a card shows a number only with its receipt, and its
//! key receipt identities are always present. The authorized paths and the
//! foreign-organization refusal over real sessions run in
//! `storage::query_qualification::native_query_campaign` (Docker); the SSR
//! rendering is the binary's `canvas_page_renders_groups_cards_and_receipts_without_javascript`.
use super::*;
use crate::{
    auth::{Auth, DeniedView, InviteView, Pages, PendingView, SigninView, WorkspaceView},
    query::{
        page::{card, Outcome, Reason},
        receipt::QueryReceipt,
        routes::tests::{result, Counting, RecordingPages},
        Executor,
    },
    storage::WorkView,
};
use axum::body::{to_bytes, Body};
use serde_json::json;
use std::sync::Mutex;
use tower::ServiceExt;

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

#[derive(Default)]
struct RecordingCanvas {
    last: Mutex<Option<CanvasProps>>,
}
impl CanvasPages for RecordingCanvas {
    fn canvas(&self, props: &CanvasProps) -> Response {
        *self.last.lock().unwrap() = Some(props.clone());
        StatusCode::OK.into_response()
    }
}

const APP: &str = "00000000-0000-4000-8000-000000000065";
const WORK: &str = "00000000-0000-4000-8000-0000000000f2";

async fn send(
    app: &Router,
    uri: &str,
    headers: &[(&str, &str)],
) -> (StatusCode, HeaderMap, Vec<u8>) {
    let mut request = Request::builder().method("GET").uri(uri);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let body = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (status, headers, body.to_vec())
}
use axum::http::HeaderMap;
fn uniform_404(reply: &(StatusCode, HeaderMap, Vec<u8>)) -> bool {
    reply.0 == StatusCode::NOT_FOUND
        && reply.2 == b"{\"code\":\"not_found\",\"status\":404}"
        && reply.1[header::CONTENT_TYPE] == "application/problem+json"
        && reply.1[header::CACHE_CONTROL] == "no-store"
        && reply.1.get(header::SET_COOKIE).is_none()
}

#[tokio::test]
async fn anonymous_forged_and_pre_access_requests_get_the_uniform_404_and_run_nothing() {
    let auth = Arc::new(Auth::new(None, None, Arc::new(NoPages)).unwrap());
    let counting = Arc::new(Counting::default());
    let work = Arc::new(Work::new(
        auth,
        Some(counting.clone() as Arc<dyn Executor>),
        Arc::new(RecordingPages::default()),
    ));
    let pages = Arc::new(RecordingCanvas::default());
    let app = http::uniform(router(Arc::new(Canvas {
        work,
        pages: pages.clone(),
        live_events: String::new(),
        demo_organizations: Default::default(),
    })));
    let group = format!("/v1/canvas/works/{APP}/{WORK}");
    for headers in [
        vec![],
        vec![(
            "cookie",
            "__Host-genui_session=AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
        )],
        vec![(
            "cookie",
            "__Host-genui_pre=AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
        )],
    ] {
        assert!(uniform_404(&send(&app, "/canvas", &headers).await));
        assert!(uniform_404(
            &send(&app, "/canvas?intent=spend", &headers).await
        ));
        assert!(uniform_404(&send(&app, &group, &headers).await));
        assert!(uniform_404(
            &send(&app, "/v1/canvas/works/%FF/x", &headers).await
        ));
    }
    // Other methods are the fallback's uniform 404 too.
    let post = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/canvas")
                .body(Body::from("intent=x"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(post.status(), StatusCode::NOT_FOUND);
    assert_eq!(counting.calls(), 0, "no request reached the engine");
    assert!(pages.last.lock().unwrap().is_none(), "no page was rendered");
}

fn view(id: &str, kind: &str, integers: &[&str]) -> WorkView {
    WorkView {
        id: id.into(),
        title: id.into(),
        kind: kind.into(),
        integer_columns: integers.iter().map(|c| (*c).to_owned()).collect(),
        column_types: Default::default(),
        own_window: false,
    }
}

/// APP-020 review: the canvas card carries the view's own-window flag (the
/// island then sends the card no window parameter, `queries.ts`
/// `parametersFor`), on the server-rendered page and in the group JSON.
#[test]
fn a_canvas_card_says_when_its_view_has_its_own_window() {
    let rate = WorkView {
        own_window: true,
        ..view("rate", "summary", &["total_bytes"])
    };
    let total = view("total", "summary", &["total_bytes"]);
    let own = canvas_card(APP, WORK, &rate, card(&rate, Outcome::Idle));
    let plain = canvas_card(APP, WORK, &total, card(&total, Outcome::Idle));
    assert!(own.own_window && !plain.own_window);
    assert_eq!(
        serde_json::to_value(&own).unwrap()["own_window"],
        json!(true)
    );
    assert_eq!(
        serde_json::to_value(&plain).unwrap()["own_window"],
        json!(false)
    );
}

#[test]
fn a_card_shows_a_number_only_with_its_receipt_compact_and_complete() {
    let total = result(&["total_bytes"], vec![vec![json!("1140000")]]);
    let receipt = QueryReceipt {
        digest: format!("sha256:{}", "ab12cd34".repeat(8)),
        document: json!({"digest": "sha256:receipt", "result_digest": total.result_digest,
            "mode": "published", "principal_id": "p", "membership_epoch": 3, "policy_epoch": 1,
            "source_revisions": [{"input_id": "events", "source_id": "s", "source_revision_id": "r", "source_digest": "sha256:s"}],
            "parameters": [{"field_id": "window", "value": {"value": "x"}}], "provenance": {}}),
    };
    let total_view = view("total", "summary", &["total_bytes"]);
    let ready = canvas_card(
        APP,
        WORK,
        &total_view,
        card(&total_view, Outcome::Released(&total, &receipt)),
    );
    assert_eq!(ready.id, format!("c-{WORK}-total"));
    assert_eq!(ready.title, "Total");
    assert_eq!(ready.query, format!("/v1/work/{APP}/{WORK}/queries/total"));
    assert_eq!(ready.integer_columns, "total_bytes");
    // One insight: compact with its unit, the exact value beside it.
    assert!(ready.has_insight && !ready.has_stats);
    assert_eq!(ready.insight_label, "Total bytes");
    assert_eq!(ready.insight, "1.14 MB");
    assert_eq!(ready.insight_exact, "1,140,000 bytes");
    // The receipt: compact on the card, every row kept for the inspector.
    assert!(ready.has_receipt && ready.receipt_digest == receipt.digest);
    assert_eq!(ready.receipt_short, "ab12cd34");
    assert_eq!(ready.receipt_sources, "1 source");
    assert!(
        ready.receipt_time.ends_with(" UTC"),
        "{}",
        ready.receipt_time
    );
    let ids: Vec<&str> = ready.receipt.iter().map(|row| row.id.as_str()).collect();
    for id in [
        "digest",
        "result",
        "mode",
        "source-0",
        "parameter-0",
        "principal",
        "membership",
        "policy",
        "query",
        "truncated",
    ] {
        assert!(ids.contains(&id), "{id} is in the receipt");
    }
    assert!(ready
        .receipt
        .iter()
        .any(|row| row.value == total.result_digest));
    for outcome in [
        Outcome::Idle,
        Outcome::Loading,
        Outcome::Denied,
        Outcome::Failed(Reason::Deadline),
        Outcome::Failed(Reason::Store),
    ] {
        let empty = canvas_card(APP, WORK, &total_view, card(&total_view, outcome));
        assert!(!empty.has_insight && !empty.has_chart && !empty.has_table && !empty.has_receipt);
        assert!(empty.insight.is_empty() && empty.rows.is_empty() && empty.receipt.is_empty());
        assert!(empty.receipt_time.is_empty());
        assert!(
            !empty.message.chars().any(|c| c.is_ascii_digit()),
            "{}",
            empty.message
        );
    }
}

#[test]
fn a_timeline_card_is_a_chart_with_its_rows_folded_beneath() {
    let rows = vec![
        vec![
            json!("2026-10-22T10:00:00Z"),
            json!("203.0.113.10"),
            json!("60000"),
        ],
        vec![
            json!("2026-10-22T10:10:00Z"),
            json!("198.51.100.99"),
            json!("900000"),
        ],
    ];
    let buckets = result(&["minute", "destination", "bytes"], rows);
    let receipt = QueryReceipt {
        digest: "sha256:timeline".into(),
        document: json!({"digest": "sha256:timeline", "result_digest": buckets.result_digest,
            "source_revisions": [{}, {}], "parameters": [], "provenance": {}}),
    };
    let timeline = view("timeline", "timeline", &["bytes"]);
    let shown = canvas_card(
        APP,
        WORK,
        &timeline,
        card(&timeline, Outcome::Released(&buckets, &receipt)),
    );
    assert!(shown.has_chart && shown.chart.has_bars && shown.chart.bars.len() == 2);
    assert!(shown.has_table && shown.has_folded_table && !shown.has_open_table);
    assert_eq!(shown.rows_label, "2 rows");
    assert_eq!(
        shown
            .columns
            .iter()
            .map(|c| c.text.as_str())
            .collect::<Vec<_>>(),
        ["Minute", "Destination", "Bytes"]
    );
    let first = &shown.rows[0].cells;
    assert_eq!(
        (first[0].text.as_str(), first[0].exact.as_str()),
        ("Oct 22, 10:00", "2026-10-22T10:00:00Z")
    );
    assert_eq!(
        (first[2].text.as_str(), first[2].exact.as_str()),
        ("60 KB", "60,000 bytes")
    );
    assert_eq!(first[2].class, "value num");
    assert_eq!(shown.receipt_sources, "2 sources");
}

#[test]
fn a_form_card_offers_the_writable_fields_and_enum_choices_only_to_a_writer() {
    let field = |id: &str, kind: &str, options: &str, writable: bool| commands::FieldRow {
        id: id.into(),
        kind: kind.into(),
        value: String::new(),
        input: format!("value.{id}"),
        spec: format!("{{\"type\":\"{kind}\"}}"),
        spec_input: format!("spec.{id}"),
        options: options.into(),
        nullable: false,
        writable,
        choices: Vec::new(),
        nothing_to_choose: false,
    };
    let mut record = commands::RecordView {
        app: APP.into(),
        work: WORK.into(),
        collection: "00000000-0000-4000-8000-0000000000ce".into(),
        record_id: "00000000-0000-4000-8000-0000000013b1".into(),
        schema: "decision".into(),
        schema_version: "1".into(),
        publication: "00000000-0000-4000-8000-0000000000cc".into(),
        work_version: "1".into(),
        version: "0".into(),
        exists: false,
        fields: vec![
            field("status", "enum", "needs_context | reviewed", true),
            field("note", "text", "", true),
            field("expense_id", "text", "", false),
        ],
        command: "record_decision".into(),
        action: format!("/v1/work/{APP}/{WORK}/commands/record_decision"),
        can_write: true,
        csrf: "C".repeat(43),
        idempotency_key: "0123456789abcdef0123456789abcdef".into(),
        notice: None,
    };
    let form = form_card(WORK, &record).unwrap();
    assert_eq!(form.title, "New decision record");
    assert_eq!(form.record_version, "0");
    let status = &form.fields[0];
    assert!(status.has_choices);
    assert_eq!(
        status
            .choices
            .iter()
            .map(|c| c.value.as_str())
            .collect::<Vec<_>>(),
        ["needs_context", "reviewed"]
    );
    assert!(status.choices.iter().all(|c| c.label == c.value));
    assert!(!status.no_choices);
    assert!(!form.fields[1].has_choices && form.fields[1].writable);
    assert!(!form.fields[2].writable && !form.fields[2].has_choices);
    assert_eq!(form.fields[2].label, "expense id");
    record.can_write = false;
    assert!(form_card(WORK, &record).is_none());
}

/// ADR-020 (APP-205): a reference picker reaches the form card as choices
/// valued by record id and read as the record's label, the selected one
/// marked; a writable reference with nothing to choose is a disabled
/// picker (no text box); a stamped (`set_now`) field the command does not
/// write stays read-only, with no input.
#[test]
fn a_form_card_carries_the_reference_picker_and_keeps_stamped_fields_read_only() {
    let row = |id: &str, kind: &str, writable: bool| commands::FieldRow {
        id: id.into(),
        kind: kind.into(),
        value: String::new(),
        input: format!("value.{id}"),
        spec: format!("{{\"type\":\"{kind}\"}}"),
        spec_input: format!("spec.{id}"),
        options: String::new(),
        nullable: false,
        writable,
        choices: Vec::new(),
        nothing_to_choose: false,
    };
    let mut item = row("item", "reference", true);
    item.choices = vec![
        commands::FieldChoice {
            value: "00000000-0000-4000-8000-0000000000a3".into(),
            label: "Third item".into(),
            selected: true,
        },
        commands::FieldChoice {
            value: "00000000-0000-4000-8000-0000000000a2".into(),
            label: "Record".into(),
            selected: false,
        },
    ];
    let mut empty = row("other", "reference", true);
    empty.nothing_to_choose = true;
    let record = commands::RecordView {
        app: APP.into(),
        work: WORK.into(),
        collection: "00000000-0000-4000-8000-0000000000ce".into(),
        record_id: "00000000-0000-4000-8000-0000000013b1".into(),
        schema: "responses".into(),
        schema_version: "1".into(),
        publication: "00000000-0000-4000-8000-0000000000cc".into(),
        work_version: "1".into(),
        version: "0".into(),
        exists: false,
        fields: vec![item, empty, row("opened_at", "timestamp", false)],
        command: "respond".into(),
        action: format!("/v1/work/{APP}/{WORK}/commands/respond"),
        can_write: true,
        csrf: "C".repeat(43),
        idempotency_key: "0123456789abcdef0123456789abcdef".into(),
        notice: None,
    };
    let form = form_card(WORK, &record).unwrap();
    let picker = &form.fields[0];
    assert!(picker.has_choices && !picker.has_text && !picker.no_choices && picker.writable);
    assert_eq!(
        picker
            .choices
            .iter()
            .map(|c| (c.value.as_str(), c.label.as_str(), c.selected))
            .collect::<Vec<_>>(),
        [
            ("00000000-0000-4000-8000-0000000000a3", "Third item", true),
            ("00000000-0000-4000-8000-0000000000a2", "Record", false)
        ]
    );
    assert_eq!(picker.value, "00000000-0000-4000-8000-0000000000a3");
    let nothing = &form.fields[1];
    assert!(nothing.no_choices && !nothing.has_choices && !nothing.has_text);
    let stamped = &form.fields[2];
    assert!(stamped.read_only && !stamped.writable && !stamped.has_text && !stamped.no_choices);
}

/// ADR-020 §9 (APP-208): a writable multi-select reaches the form card as
/// checkboxes (`has_checkboxes`), never a select or a text box: one choice
/// per declared value in declaration order, the held ones selected, labelled
/// by the value; its value stays the joined text. A read-only multi-select
/// is text only.
#[test]
fn a_form_card_renders_a_multi_select_as_checkboxes_with_the_held_values_checked() {
    let row = |id: &str, kind: &str, writable: bool| commands::FieldRow {
        id: id.into(),
        kind: kind.into(),
        value: String::new(),
        input: format!("value.{id}"),
        spec: format!("{{\"type\":\"{kind}\"}}"),
        spec_input: format!("spec.{id}"),
        options: String::new(),
        nullable: false,
        writable,
        choices: Vec::new(),
        nothing_to_choose: false,
    };
    let choice = |value: &str, selected: bool| commands::FieldChoice {
        value: value.into(),
        label: value.into(),
        selected,
    };
    let mut tags = row("tags", "multi_enum", true);
    tags.value = "red, blue".into();
    tags.options = "red | green | blue".into();
    tags.spec = r#"{"type":"multi_enum","values":["red","green","blue"]}"#.into();
    tags.choices = vec![
        choice("red", true),
        choice("green", false),
        choice("blue", true),
    ];
    let mut shown = row("tags", "multi_enum", false);
    shown.value = "green".into();
    shown.choices = vec![
        choice("red", false),
        choice("green", true),
        choice("blue", false),
    ];
    let record = commands::RecordView {
        app: APP.into(),
        work: WORK.into(),
        collection: "00000000-0000-4000-8000-0000000000ce".into(),
        record_id: "00000000-0000-4000-8000-0000000013b1".into(),
        schema: "choices".into(),
        schema_version: "1".into(),
        publication: "00000000-0000-4000-8000-0000000000cc".into(),
        work_version: "1".into(),
        version: "0".into(),
        exists: false,
        fields: vec![tags, shown, row("title", "text", true)],
        command: "pick".into(),
        action: format!("/v1/work/{APP}/{WORK}/commands/pick"),
        can_write: true,
        csrf: "C".repeat(43),
        idempotency_key: "0123456789abcdef0123456789abcdef".into(),
        notice: None,
    };
    let form = form_card(WORK, &record).unwrap();
    let boxes = &form.fields[0];
    assert!(boxes.has_checkboxes && boxes.writable);
    assert!(!boxes.has_choices && !boxes.has_text && !boxes.no_choices && !boxes.read_only);
    assert_eq!(boxes.value, "red, blue");
    assert_eq!(boxes.input, "value.tags");
    assert_eq!(
        boxes
            .choices
            .iter()
            .map(|c| (
                c.id.as_str(),
                c.value.as_str(),
                c.label.as_str(),
                c.selected
            ))
            .collect::<Vec<_>>(),
        [
            ("o0", "red", "red", true),
            ("o1", "green", "green", false),
            ("o2", "blue", "blue", true)
        ]
    );
    let read_only = &form.fields[1];
    assert!(read_only.read_only && !read_only.has_checkboxes && !read_only.has_choices);
    assert_eq!(read_only.value, "green");
    let text = &form.fields[2];
    assert!(text.has_text && !text.has_checkboxes);
}

#[test]
fn the_receipt_line_and_the_top_bar_identity() {
    assert_eq!(
        digest_prefix(&format!("sha256:{}", "0123456789abcdef".repeat(4))),
        "01234567"
    );
    assert_eq!(digest_prefix("sha256:ab"), "ab");
    let rows = |n: usize| -> Vec<PairProps> {
        (0..n)
            .map(|i| PairProps {
                id: format!("source-{i}"),
                ..PairProps::default()
            })
            .collect()
    };
    assert_eq!(sources_label(&rows(1)), "1 source");
    assert_eq!(sources_label(&rows(0)), "0 sources");
    assert_eq!(sources_label(&rows(3)), "3 sources");
    assert_eq!(initials("ba92f4c5-0000-4000-8000-00000000a119"), "BA");
    assert_eq!(seeded_origins()[0].text, "Retrieved from library");
    assert_eq!(seeded_origins()[1].kind, "seeded");
}

#[test]
fn saved_definitions_keep_known_origins_without_guessing_seeded_provenance() {
    let catalog = crate::storage::library_sidecar().unwrap();
    let digest = catalog[0]["definition_digest"].as_str().unwrap();
    assert_eq!(
        definition_provenance("A library app", digest),
        (SEEDED_LABEL.into(), seeded_origins())
    );
    for baseline in [
        include_str!("../../../contracts/fixtures/impl-2026-10-28.1/northstar.json"),
        include_str!("../../../contracts/fixtures/impl-2026-10-28.1/spend-review.json"),
    ] {
        let definition: serde_json::Value = serde_json::from_str(baseline).unwrap();
        let digest = definition["definition"]["digest"].as_str().unwrap();
        assert_eq!(
            definition_provenance("Phase 1 fixture", digest).1,
            seeded_origins()
        );
    }
    let (_, generated) = definition_provenance(
        &format!("{}A reading list", crate::composer::plan::GENERATED_PREFIX),
        "sha256:new-definition",
    );
    assert_eq!(generated[0].kind, "generated");
    let (_, adapted) = definition_provenance(
        &format!(
            "{}Amount > $200",
            crate::composer::transform::ADAPTED_PREFIX
        ),
        "sha256:adapted-definition",
    );
    assert_eq!(adapted[0].kind, "adapted");
    let (label, old) =
        definition_provenance("An old generated or team-authored app", "sha256:unknown");
    assert_eq!(old[0].text, "Saved definition");
    assert!(label.contains("not recorded"));
}

#[test]
fn the_summary_counts_apps_and_cards() {
    let group = |cards: usize, forms: usize| GroupProps {
        cards: vec![CanvasCardProps::default(); cards],
        forms: vec![FormCardProps::default(); forms],
        ..GroupProps::default()
    };
    assert_eq!(summary(&[]), "0 apps · 0 cards");
    assert_eq!(summary(&[group(1, 0)]), "1 app · 1 card");
    assert_eq!(summary(&[group(2, 0), group(0, 1)]), "2 apps · 3 cards");
}

/// APP-104: the library pane groups library apps by their first capability
/// prefix in the fixed category order (sidecar order within), puts every
/// other work under "My apps" last, and numbers apps and cards stably.
#[test]
fn the_library_pane_groups_numbers_and_counts() {
    let source = |work: &str, title: &str, grouping: Option<(usize, &str, &str)>, cards: usize| {
        LibrarySource {
            artifact_kind: None,
            app: "a".repeat(8),
            work: work.into(),
            title: title.into(),
            grouping: grouping.map(|(position, prefix, slug)| {
                (
                    position,
                    format!("lib-{position}"),
                    prefix.into(),
                    slug.into(),
                )
            }),
            cards: (0..cards)
                .map(|index| {
                    (
                        format!("c-{work}-{index}"),
                        format!("Card {index}"),
                        "number".into(),
                        "summary".into(),
                    )
                })
                .collect(),
        }
    };
    let library = library(vec![
        source("w-mine", "Spend Review", None, 2),
        source(
            "w-traffic",
            "Outbound traffic",
            Some((2, "security", "traffic")),
            3,
        ),
        source(
            "w-claims",
            "Expense claims",
            Some((13, "finance", "expense")),
            2,
        ),
        source(
            "w-review",
            "Expense review queue",
            Some((0, "finance", "expense-review")),
            1,
        ),
        source(
            "w-stock",
            "Inventory",
            Some((6, "operations", "inventory")),
            1,
        ),
        source("w-incidents", "Incidents", Some((3, "ops", "incidents")), 1),
    ]);
    let titles: Vec<&str> = library.iter().map(|c| c.title.as_str()).collect();
    assert_eq!(titles, ["Finance", "Security", "Operations", "My apps"]);
    let finance = &library[0];
    assert_eq!(finance.count, "2 apps");
    assert_eq!(finance.apps[0].title, "Expense review queue");
    assert_eq!(finance.apps[0].number, "1");
    assert_eq!(finance.apps[1].slug, "/expense");
    assert_eq!(finance.apps[1].cards[1].number, "2.1");
    assert_eq!(finance.apps[1].cards[1].id, "c-w-claims-1");
    // The pane label collapses summary into "number". The fourth field is the
    // size the board uses, and the pane must keep both.
    assert_eq!(
        (
            finance.apps[1].cards[1].kind.as_str(),
            finance.apps[1].cards[1].canvas_kind.as_str()
        ),
        ("number", "summary")
    );
    assert_eq!(
        super::library_card("c-when".into(), "When".into(), "timeline"),
        (
            "c-when".into(),
            "When".into(),
            "chart".into(),
            "timeline".into()
        )
    );
    assert_eq!(
        super::library_card("f-new".into(), "New claim".into(), "form").2,
        "form"
    );
    // ops.* and operations.* are one category, in sidecar order.
    let operations: Vec<&str> = library[2].apps.iter().map(|a| a.title.as_str()).collect();
    assert_eq!(operations, ["Incidents", "Inventory"]);
    let mine = &library[3];
    assert_eq!(
        (mine.apps[0].number.as_str(), mine.apps[0].has_slug),
        ("6", false)
    );
    assert_eq!(library_summary(&library), "6 apps · 10 cards");
    assert_eq!(card_kind("summary"), "number");
    assert_eq!(card_kind("timeline"), "chart");
    assert_eq!(card_kind("table"), "table");
    assert_eq!(member_key("org", "p").len(), 16);
    assert_ne!(member_key("org", "p"), member_key("org", "q"));
}

/// APP-169: a Card is one whole work however many renderers it contains.
/// No saved kind stays an ambiguous App, distinct from a saved `app`.
/// Nothing here counts the cards.
#[test]
fn a_card_kind_stays_one_work_and_an_empty_kind_stays_an_app() {
    let many = LibrarySource {
        artifact_kind: Some("card".into()),
        app: "a".repeat(8),
        work: "w-card".into(),
        title: "Q3 board".into(),
        grouping: None,
        cards: (0..4)
            .map(|index| {
                (
                    format!("c-{index}"),
                    "View".into(),
                    "table".into(),
                    "table".into(),
                )
            })
            .collect(),
    };
    let plain = LibrarySource {
        artifact_kind: None,
        app: "b".repeat(8),
        work: "w-app".into(),
        title: "Spend".into(),
        grouping: None,
        cards: vec![(
            "a-w-app".into(),
            "App card".into(),
            "app".into(),
            "app".into(),
        )],
    };
    let chosen = LibrarySource {
        artifact_kind: Some("app".into()),
        work: "w-chosen".into(),
        ..plain.clone()
    };
    let library = library(vec![many, plain, chosen]);
    let apps = &library[0].apps;
    assert_eq!(apps.len(), 3);
    assert_eq!(apps[0].artifact_kind.as_deref(), Some("card"));
    assert_eq!(apps[0].cards.len(), 4);
    assert_eq!(apps[1].artifact_kind, None);
    assert_eq!(apps[1].cards.len(), 1);
    assert_eq!(apps[2].artifact_kind.as_deref(), Some("app"));
}

/// APP-169 review: a failed read of the saved kinds degrades the canvas to
/// "not loaded" instead of refusing the page; a read is "loaded", even empty.
#[test]
fn an_unreadable_kind_store_renders_the_canvas_without_kinds() {
    let member = crate::storage::AgentCaller::for_tests(
        "00000000-0000-4000-8000-000000000001",
        "00000000-0000-4000-8000-000000000002",
        "t",
    )
    .request;
    for error in [Error::Unavailable, Error::Denied] {
        assert_eq!(super::loaded_kinds(Err(error), &member), None);
    }
    let saved = ArtifactKinds::from([(("a".to_owned(), "w".to_owned()), "app")]);
    assert_eq!(super::loaded_kinds(Ok(saved.clone()), &member), Some(saved));
    assert_eq!(
        super::loaded_kinds(Ok(ArtifactKinds::new()), &member),
        Some(ArtifactKinds::new())
    );
}

/// APP-098 DS-84: the synthetic catalog's sources are known, sorted and
/// unique, and a work reading them gets the Sample data chip.
#[test]
fn library_sample_sources_and_the_sample_chip() {
    let sources = crate::storage::library_sample_sources();
    assert!(
        sources.contains(&"00000000-0000-4000-8000-000000003000".to_owned()),
        "the expense claims source is a sample source"
    );
    let mut sorted = sources.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sources, sorted);
    let chip = sample_origin(2);
    assert_eq!(
        (chip.id.as_str(), chip.kind.as_str(), chip.text.as_str()),
        ("o2", "sample", "Sample data")
    );
}

/// APP-215 (sharing M1; ADR-020 §17.10): the records card of a shared page
/// labels a creator with the neutral handle for a guest, and with the chosen
/// name for a member, in the `filed by` cell and the row's `creator` alike.
#[test]
fn a_guest_records_card_never_carries_a_members_chosen_name() {
    use crate::storage::{
        CollectionSummary, RecordCommand, RecordField, RecordRow, RecordsListing,
    };
    let org = "00000000-0000-4000-8000-0000000000e1";
    let app = "00000000-0000-4000-8000-0000000000e2";
    let work = "00000000-0000-4000-8000-0000000000e3";
    let collection = "00000000-0000-4000-8000-0000000000e4";
    let creator = "c0000e05-0000-4000-8000-0000000000e5";
    crate::directory::set_member_name(org, creator, Some("Dana Kim"));
    let listing = RecordsListing {
        app: app.into(),
        work: work.into(),
        publication: "00000000-0000-4000-8000-0000000000e6".into(),
        definition_digest: String::new(),
        work_version: 1,
        can_write: false,
        truncated: false,
        collections: vec![CollectionSummary {
            collection: collection.into(),
            schema: "note".into(),
            schema_version: 1,
            fields: vec![RecordField {
                id: "title".into(),
                value_type: json!({"type":"text"}),
                nullable: false,
                value: serde_json::Value::Null,
                writable: true,
            }],
            commands: vec![RecordCommand {
                id: "add".into(),
                operation: "create".into(),
                writable_fields: vec!["title".into()],
                transitions: vec![],
                rules: Default::default(),
            }],
        }],
        records: vec![RecordRow {
            record_id: "00000000-0000-4000-8000-0000000000e7".into(),
            collection: collection.into(),
            schema: "note".into(),
            version: 1,
            commit_sequence: 1,
            committed_at: "2026-11-15T10:00:00Z".into(),
            creator: creator.into(),
            updater: creator.into(),
            values: json!([{"field_id":"title","value":{"type":"text","value":"hello"}}]),
        }],
    };
    let labels = |guest: bool| -> (String, String) {
        let cards = records_cards(org, app, work, &listing, "reader", guest);
        let row = &cards[0].rows[0];
        let filed_by = row
            .cells
            .iter()
            .find(|c| c.id == "filed_by")
            .map(|c| c.text.clone())
            .unwrap();
        (filed_by, row.creator.clone())
    };
    assert_eq!(labels(false), ("Dana Kim".into(), "Dana Kim".into()));
    assert_eq!(
        labels(true),
        ("Member c0000e05".into(), "Member c0000e05".into())
    );
    crate::directory::set_member_name(org, creator, None);
    assert_eq!(
        labels(false),
        ("Member c0000e05".into(), "Member c0000e05".into())
    );
}

/// APP-171: a release build (no `dev-stand`) never offers the dev-only desktop
/// icon experiment, even with the dev stand's switch in its environment.
#[cfg(not(feature = "dev-stand"))]
#[test]
fn icon_lab_is_absent_from_release_builds() {
    std::env::set_var("GENUI_DEV_APP_ICONS", "1");
    assert_eq!(labs(), "");
}
