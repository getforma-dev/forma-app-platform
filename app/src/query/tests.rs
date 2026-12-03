//! APP-012 engine, admission and receipt checks. The fake engines are
//! `/bin/sh` scripts speaking the child protocol, so admission, deadlines,
//! confinement and parsing are tested without DuckDB; the real child runs in
//! `engine_child_campaign` (ignored: needs the locked Python environment with
//! DuckDB 2.0.0) and in `storage::query_qualification` (Docker).
use super::{
    receipt,
    worker::{
        integer_columns, result_digest, typed_integer_columns, Engine, EngineSettings, Failure,
        QueryError, ORGANIZATION_RUNNING, QUEUE, RSS_LIMIT_BYTES, TASK_RUNNING,
    },
};
use crate::storage::QueryRun;
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

const ORG: &str = "00000000-0000-4000-8000-000000000001";
const OTHER_ORG: &str = "00000000-0000-4000-8000-000000000002";
const PRINCIPAL: &str = "00000000-0000-4000-8000-000000000066";
const APP: &str = "00000000-0000-4000-8000-000000000065";
const WORK: &str = "00000000-0000-4000-8000-000000000069";
const PUBLICATION: &str = "00000000-0000-4000-8000-000000000068";
const SOURCE: &str = "00000000-0000-4000-8000-00000000006e";
const REVISION: &str = "00000000-0000-4000-8000-00000000006f";
const DEFINITION: &str = "sha256:89424c7129b6d43c70c2a72f8eaa680504fe6081cdf563cb7b01a33fbf2d59b2";
/// APP-077's uploaded `part.parquet` of the Northstar events revision.
const NORMALIZED: &str = "sha256:0c2582d801005bd49ed4173b86bf8d03b9e681cbcfcca8a8387b5eb32237a082";
const ROWS_LINE: &str = r#"{"columns":["total_bytes"],"elapsed_ms":7,"outcome":"rows","partial":false,"rows":[["1140000"]],"total_scope":"full_authorized_filtered_input","truncated_page":false}"#;
/// The bytes the fake engines' cached revision holds.
const CACHED_BYTES: &[u8] = b"cached";

pub(crate) fn repository() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_owned()
}
fn read_json(relative: &str) -> Value {
    serde_json::from_slice(&fs::read(repository().join(relative)).unwrap()).unwrap()
}
/// The seeded (edition impl-2026-10-28.1) Northstar view `id`'s typed query.
pub(crate) fn seeded_query(view: &str) -> Value {
    let bundle = read_json("contracts/fixtures/impl-2026-10-28.1/northstar.json");
    bundle["definition"]["content"]["views"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["id"] == view)
        .unwrap()["query"]
        .clone()
}
pub(crate) fn window() -> Value {
    json!({"window": {"start": "2026-10-22T10:00:00Z", "end": "2026-10-22T10:10:00Z"}})
}
/// `sha256:` of some bytes, as a revision's `normalized_digest`.
pub(crate) fn digest_of(bytes: &[u8]) -> String {
    use sha2::Digest as _;
    format!(
        "sha256:{}",
        sha2::Sha256::digest(bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    )
}
/// The digest of the fake engines' cached bytes (the parent verifies the
/// cached file before every spawn, review m4).
pub(crate) fn cached_digest() -> String {
    digest_of(CACHED_BYTES)
}
fn run_for(organization: &str, view: &str, parameters: &Value, digest: &str) -> QueryRun {
    QueryRun::for_tests(
        organization,
        PRINCIPAL,
        APP,
        WORK,
        PUBLICATION,
        DEFINITION,
        view,
        seeded_query(view),
        parameters,
        (SOURCE, REVISION, digest),
    )
}
/// A run over the fake engines' cached revision.
fn fake_run(organization: &str) -> QueryRun {
    run_for(organization, "total", &window(), &cached_digest())
}

pub(crate) struct Directory(pub PathBuf);
impl Directory {
    pub fn new(label: &str) -> Self {
        let mut bytes = [0u8; 8];
        ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut bytes).unwrap();
        let name: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let path = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("genui-app012-{label}-{name}"));
        fs::create_dir(&path).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        Self(path)
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn settings(root: &Path, program: &str, args: &[&str]) -> EngineSettings {
    EngineSettings {
        program: program.into(),
        args: args.iter().map(|a| (*a).to_owned()).collect(),
        cache_root: root.join("cache"),
        scratch_root: root.join("scratch"),
        fetch: None,
        backstop: Duration::from_secs(5),
        rss_limit_bytes: RSS_LIMIT_BYTES,
    }
}
/// Writes `bytes` as the cached revision of `organization`, mode 0400.
pub(crate) fn cache_bytes(root: &Path, organization: &str, bytes: &[u8]) -> PathBuf {
    let directory = root.join("cache/o").join(organization);
    fs::create_dir_all(&directory).unwrap();
    for path in [root.join("cache"), root.join("cache/o"), directory.clone()] {
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let file = directory.join(format!("{SOURCE}.{REVISION}.parquet"));
    let _ = fs::remove_file(&file);
    fs::write(&file, bytes).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o400)).unwrap();
    file
}
/// An engine whose child is `sh -c script`, with the run's revision cached.
fn fake(root: &Path, script: &str, organizations: &[&str]) -> Engine {
    let engine = Engine::new(settings(root, "/bin/sh", &["-c", script])).unwrap();
    for organization in organizations {
        cache_bytes(root, organization, CACHED_BYTES);
    }
    engine
}
fn answering(seconds: &str, line: &str) -> String {
    format!("cat >/dev/null; sleep {seconds}; printf '%s\\n' '{line}'")
}
fn scratch_is_empty(root: &Path) -> bool {
    fs::read_dir(root.join("scratch")).unwrap().next().is_none()
}
fn exact(columns: &[&str], rows: Vec<Vec<Value>>) -> super::WorkerResult {
    super::WorkerResult {
        columns: columns.iter().map(|c| (*c).to_owned()).collect(),
        integer_columns: BTreeSet::new(),
        column_types: Default::default(),
        result_digest: result_digest(&rows).unwrap(),
        rows,
        truncated_page: false,
        engine_elapsed_ms: 0,
        wall: Duration::ZERO,
        peak_rss_bytes: 0,
    }
}

#[test]
fn receipt_vectors_match_contracts() {
    // Every edition-1 receipt the contracts carry keeps its digest under the
    // Rust identity and passes the Rust contract check, and the seeded
    // `total` view's typed query is the receipt's `query_digest`.
    for bundle in ["northstar", "spend-review"] {
        let value = read_json(&format!(
            "contracts/fixtures/impl-2026-10-28.1/{bundle}.json"
        ));
        let receipt = &value["receipt"];
        assert_eq!(
            receipt::digest(receipt).as_deref(),
            receipt["digest"].as_str(),
            "{bundle}"
        );
        assert_eq!(receipt::conforms(receipt), Ok(()), "{bundle}");
    }
    let northstar = read_json("contracts/fixtures/impl-2026-10-28.1/northstar.json");
    let total = crate::admission::encode(&seeded_query("total")).unwrap();
    assert_eq!(
        crate::admission::digest::digest(crate::admission::digest::QUERY, &total),
        northstar["receipt"]["provenance"]["query_digest"]
            .as_str()
            .unwrap()
    );
    // A built receipt has exactly the edition-1 members, every required one.
    let schema = read_json("contracts/schema.json");
    let definition = &schema["$defs"]["query_receipt"];
    let run = run_for(ORG, "total", &window(), NORMALIZED);
    let result = exact(&["total_bytes"], vec![vec![json!("1140000")]]);
    let built = receipt::build(&run, &result).unwrap();
    let members: BTreeSet<&str> = built
        .document
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    let properties: BTreeSet<&str> = definition["properties"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    let required: BTreeSet<&str> = definition["required"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(members, properties);
    assert!(required.is_subset(&members));
    assert_eq!(receipt::digest(&built.document), Some(built.digest.clone()));
    assert_eq!(built.document["digest"], json!(built.digest));
    assert_eq!(built.document["mode"], "published");
    // Every source dependency of the work (here its one), not only the read input.
    assert_eq!(
        built.document["source_revisions"],
        json!([{"input_id": "events", "source_id": SOURCE, "source_revision_id": REVISION, "source_digest": NORMALIZED}])
    );
    assert_eq!(
        built.document["parameters"],
        json!([
            {"field_id": "window_end", "value": {"type": "timestamp", "value": "2026-10-22T10:10:00Z"}},
            {"field_id": "window_start", "value": {"type": "timestamp", "value": "2026-10-22T10:00:00Z"}}
        ])
    );
    // The stored view and the effective (windowed) query have distinct identities.
    assert_ne!(
        built.document["provenance"]["query_digest"],
        built.document["provenance"]["predicate_digest"]
    );
    assert_eq!(
        built.document["provenance"]["query_digest"],
        northstar["receipt"]["provenance"]["query_digest"]
    );
    // Any changed member changes the identity.
    let mut changed = built.document.clone();
    changed["result_digest"] = json!(result_digest(&[vec![json!("0")]]).unwrap());
    assert_ne!(receipt::digest(&changed), Some(built.digest));
}

/// APP-012 review M2: the Rust receipt check refuses what
/// `contracts/validate.py` refuses, so such a receipt is never delivered.
#[test]
fn a_receipt_outside_the_contract_is_refused_and_never_built() {
    let run = run_for(ORG, "total", &window(), NORMALIZED);
    let result = exact(&["total_bytes"], vec![vec![json!("1140000")]]);
    let built = receipt::build(&run, &result).unwrap().document;
    assert_eq!(receipt::conforms(&built), Ok(()));
    let with = |edit: &dyn Fn(&mut Value)| {
        let mut document = built.clone();
        edit(&mut document);
        // Re-stamp the digest so only the edited member is judged.
        let id = receipt::digest(&document).unwrap();
        document["digest"] = json!(id);
        document
    };
    let impossible = with(&|d| {
        d["parameters"][1]["value"]["value"] = json!("2026-02-31T00:00:00Z");
    });
    let year_zero = with(&|d| {
        d["parameters"][0]["value"]["value"] = json!("0000-01-01T10:10:00Z");
    });
    let extra = with(&|d| d["note"] = json!("x"));
    let preview_with_publication = with(&|d| d["mode"] = json!("synthetic_preview"));
    let duplicate_source = with(&|d| {
        let first = d["source_revisions"][0].clone();
        d["source_revisions"].as_array_mut().unwrap().push(first);
    });
    let duplicate_parameter = with(&|d| {
        let first = d["parameters"][0].clone();
        d["parameters"].as_array_mut().unwrap().push(first);
    });
    let partial = with(&|d| d["partial"] = json!(true));
    let bad_epoch = with(&|d| d["membership_epoch"] = json!(0));
    let bad_view = with(&|d| d["view_id"] = json!("Total"));
    let money = with(&|d| {
        d["parameters"][0]["value"] = json!({"type": "money", "minor_units": "20000", "currency": "EUR", "minor_unit_exponent": 2});
    });
    let mut missing = built.clone();
    missing.as_object_mut().unwrap().remove("result_digest");
    let mut forged = built.clone();
    forged["result_digest"] = json!(result_digest(&[vec![json!("0")]]).unwrap());
    for (label, document) in [
        ("impossible date", impossible),
        ("year 0000", year_zero),
        ("extra member", extra),
        ("preview naming a publication", preview_with_publication),
        ("duplicate source", duplicate_source),
        ("duplicate parameter", duplicate_parameter),
        ("partial", partial),
        ("membership epoch 0", bad_epoch),
        ("view id outside the grammar", bad_view),
        ("unregistered currency", money),
        ("missing result digest", missing),
        ("forged result digest", forged),
    ] {
        assert!(receipt::conforms(&document).is_err(), "{label}");
    }
    // Not a receipt at all.
    assert!(receipt::conforms(&json!({"kind": "query_receipt"})).is_err());
    assert!(receipt::conforms(&json!([])).is_err());
}

/// Captured `tracing` output for one test thread (the service's `fmt`
/// subscriber, no colour); the guard restores the default on drop.
pub(crate) fn capture_log() -> (
    tracing::subscriber::DefaultGuard,
    Arc<std::sync::Mutex<Vec<u8>>>,
) {
    struct Sink(Arc<std::sync::Mutex<Vec<u8>>>);
    impl std::io::Write for Sink {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let buffer: Arc<std::sync::Mutex<Vec<u8>>> = Arc::default();
    let sink = buffer.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(move || Sink(sink.clone()))
        .with_ansi(false)
        .finish();
    (tracing::subscriber::set_default(subscriber), buffer)
}
/// The captured lines carrying `event="<event>"`.
pub(crate) fn log_lines(buffer: &Arc<std::sync::Mutex<Vec<u8>>>, event: &str) -> Vec<String> {
    let marker = format!("event=\"{event}\"");
    String::from_utf8_lossy(&buffer.lock().unwrap())
        .lines()
        .filter(|line| line.contains(&marker))
        .map(str::to_owned)
        .collect()
}

/// APP-076 G6: an authorized run logs exactly one `query.dispatch` line with
/// its identities and no parameter value; a run refused before any child
/// logs `query.refused_before_dispatch` with its code and no dispatch line.
#[tokio::test]
async fn the_dispatch_log_names_identities_never_parameters() {
    let (guard, log) = capture_log();
    let root = Directory::new("dispatch-log");
    let engine = fake(&root.0, &answering("0", ROWS_LINE), &[ORG]);
    let mut filtered = window();
    filtered["destination"] = json!("198.51.100.7");
    let run = run_for(ORG, "total", &filtered, &cached_digest());
    engine
        .execute(&run, Duration::from_millis(1800))
        .await
        .unwrap();
    let dispatched = log_lines(&log, "query.dispatch");
    assert_eq!(dispatched.len(), 1, "{dispatched:?}");
    for identity in [
        format!("organization_id=\"{ORG}\""),
        format!("app_id=\"{APP}\""),
        format!("work_id=\"{WORK}\""),
        "view_id=\"total\"".to_owned(),
        "duration_ms=".to_owned(),
    ] {
        assert!(
            dispatched[0].contains(&identity),
            "{identity}: {}",
            dispatched[0]
        );
    }
    assert!(log_lines(&log, "query.refused_before_dispatch").is_empty());
    // Nothing the member typed reaches the log.
    let text = String::from_utf8_lossy(&log.lock().unwrap()).into_owned();
    assert!(!text.contains("198.51.100.7") && !text.contains("2026-10-22"));
    // Refused before any child: the revision is not cached and cannot be fetched.
    let uncached = Engine::new(settings(&root.0, "/bin/sh", &["-c", "exit 9"])).unwrap();
    assert_eq!(
        uncached
            .execute(
                &run_for(OTHER_ORG, "total", &window(), NORMALIZED),
                Duration::from_millis(1800)
            )
            .await,
        Err(QueryError::SourceUnavailable)
    );
    assert_eq!(
        log_lines(&log, "query.dispatch").len(),
        1,
        "no new dispatch line"
    );
    let refused = log_lines(&log, "query.refused_before_dispatch");
    assert_eq!(refused.len(), 1);
    assert!(
        refused[0].contains("code=\"source_unavailable\"")
            && refused[0].contains(&format!("organization_id=\"{OTHER_ORG}\""))
    );
    drop(guard);
}

/// Review m11: the columns the typed query makes integers.
#[test]
fn integer_columns_follow_the_typed_query() {
    let names = |set: BTreeSet<String>| set.into_iter().collect::<Vec<_>>();
    assert_eq!(
        names(integer_columns(&seeded_query("total"))),
        ["total_bytes"]
    );
    assert_eq!(names(integer_columns(&seeded_query("timeline"))), ["bytes"]);
    let project = json!({"operations": [{"type": "project", "fields": [{"input_id": "events", "field_id": "destination"}, {"input_id": "events", "field_id": "time"}]}]});
    assert!(integer_columns(&project).is_empty());
    let extremes = json!({"operations": [{"type": "aggregate", "group_by": [{"input_id": "events", "field_id": "destination"}], "measures": [
        {"id": "first", "operation": "min", "field": {"input_id": "events", "field_id": "time"}},
        {"id": "largest", "operation": "max", "field": {"input_id": "events", "field_id": "bytes"}},
        {"id": "events", "operation": "count", "field": {"input_id": "events", "field_id": "destination"}}]}]});
    assert_eq!(names(integer_columns(&extremes)), ["events", "largest"]);
    assert_eq!(names(integer_columns(&json!({}))), ["bytes"]);
    // ADR-011 library: money and integer fields of any input are exact
    // integers; text, enum, date, boolean and timestamp columns are not.
    let fields = vec![
        json!({"id": "expense_id", "value_type": {"type": "text"}, "nullable": false}),
        json!({"id": "time", "value_type": {"type": "timestamp"}, "nullable": false}),
        json!({"id": "category", "value_type": {"type": "enum", "values": ["travel"]}, "nullable": false}),
        json!({"id": "amount", "value_type": {"type": "money", "currency": "USD", "minor_unit_exponent": 2}, "nullable": false}),
        json!({"id": "paid", "value_type": {"type": "boolean"}, "nullable": false}),
        json!({"id": "due", "value_type": {"type": "date"}, "nullable": false}),
    ];
    assert_eq!(
        names(typed_integer_columns(&json!({}), &fields)),
        ["amount"]
    );
    let grouped = json!({"operations": [{"type": "aggregate", "group_by": [{"input_id": "x", "field_id": "category"}], "measures": [
        {"id": "claims", "operation": "count", "field": {"input_id": "x", "field_id": "expense_id"}},
        {"id": "spend", "operation": "sum", "field": {"input_id": "x", "field_id": "amount"}},
        {"id": "latest", "operation": "max", "field": {"input_id": "x", "field_id": "time"}},
        {"id": "largest", "operation": "max", "field": {"input_id": "x", "field_id": "amount"}}]}]});
    assert_eq!(
        names(typed_integer_columns(&grouped, &fields)),
        ["claims", "largest", "spend"]
    );
    let bucketed = json!({"operations": [{"type": "time_bucket", "field": {"input_id": "x", "field_id": "time"}, "seconds": 86400, "timezone": "UTC", "output_field": "time"},
        {"type": "aggregate", "group_by": [{"input_id": "x", "field_id": "time"}], "measures": [{"id": "total", "operation": "sum", "field": {"input_id": "x", "field_id": "amount"}}]}]});
    assert_eq!(names(typed_integer_columns(&bucketed, &fields)), ["total"]);
}

/// APP-093 review M4: every result column's value type follows the typed
/// query: a sum or extreme of money stays money in its currency and
/// exponent, a decimal keeps its scale, a count is an integer, a bucket is a
/// timestamp, text and enum are text; the query route returns them as
/// `column_types`.
#[test]
fn column_types_follow_the_typed_query() {
    use super::worker::{column_types_json, typed_column_types, ColumnType};
    let fields = vec![
        json!({"id": "time", "value_type": {"type": "timestamp"}, "nullable": false}),
        json!({"id": "category", "value_type": {"type": "enum", "values": ["travel"]}, "nullable": false}),
        json!({"id": "amount", "value_type": {"type": "money", "currency": "EUR", "minor_unit_exponent": 2}, "nullable": false}),
        json!({"id": "rate", "value_type": {"type": "decimal", "unit": "percent", "scale": 4}, "nullable": false}),
        json!({"id": "seats", "value_type": {"type": "integer", "unit": "each"}, "nullable": false}),
        json!({"id": "due", "value_type": {"type": "date"}, "nullable": false}),
        json!({"id": "paid", "value_type": {"type": "boolean"}, "nullable": false}),
    ];
    let query = json!({"operations": [
        {"type": "time_bucket", "field": {"input_id": "x", "field_id": "time"}, "seconds": 86400, "timezone": "UTC", "output_field": "day"},
        {"type": "aggregate", "group_by": [{"input_id": "x", "field_id": "day"}, {"input_id": "x", "field_id": "category"}], "measures": [
            {"id": "claims", "operation": "count", "field": {"input_id": "x", "field_id": "amount"}},
            {"id": "spend", "operation": "sum", "field": {"input_id": "x", "field_id": "amount"}},
            {"id": "top_rate", "operation": "max", "field": {"input_id": "x", "field_id": "rate"}},
            {"id": "rate_sum", "operation": "sum", "field": {"input_id": "x", "field_id": "rate"}},
            {"id": "seats", "operation": "sum", "field": {"input_id": "x", "field_id": "seats"}},
            {"id": "last_due", "operation": "max", "field": {"input_id": "x", "field_id": "due"}}]}]});
    let types = typed_column_types(&query, &fields);
    let eur = ColumnType::Money {
        currency: "EUR".into(),
        minor_unit_exponent: 2,
    };
    let expected: std::collections::BTreeMap<String, ColumnType> = [
        ("day", ColumnType::Timestamp),
        ("category", ColumnType::Text),
        ("claims", ColumnType::Integer),
        ("spend", eur),
        ("top_rate", ColumnType::Decimal { scale: 4 }),
        ("rate_sum", ColumnType::Decimal { scale: 4 }),
        ("seats", ColumnType::Integer),
        ("last_due", ColumnType::Date),
    ]
    .into_iter()
    .map(|(name, kind)| (name.to_owned(), kind))
    .collect();
    assert_eq!(types, expected);
    assert_eq!(
        column_types_json(&types)["spend"],
        json!({"type": "money", "currency": "EUR", "minor_unit_exponent": 2})
    );
    assert_eq!(
        column_types_json(&types)["top_rate"],
        json!({"type": "decimal", "scale": 4})
    );
    // A projection keeps only the named fields; a boolean stays verbatim.
    let project = json!({"operations": [{"type": "project", "fields": [{"input_id": "x", "field_id": "paid"}, {"input_id": "x", "field_id": "amount"}]}]});
    assert_eq!(
        typed_column_types(&project, &fields)
            .keys()
            .collect::<Vec<_>>(),
        ["amount", "paid"]
    );
    // An out-of-range exponent or a malformed currency types nothing.
    for bad in [
        json!({"type": "money", "currency": "usd", "minor_unit_exponent": 2}),
        json!({"type": "money", "currency": "USD", "minor_unit_exponent": 40}),
        json!({"type": "decimal", "scale": -1}),
        json!({"type": "reference"}),
    ] {
        assert_eq!(ColumnType::from_value_type(&bad), None, "{bad}");
    }
    // ADR-020 §9 (APP-208): a multi-select is a text column to the engine
    // (`record_query::scalar_row` joins the selection by ", ").
    assert_eq!(
        ColumnType::from_value_type(
            &json!({"type": "multi_enum", "values": ["red", "green", "blue"]})
        ),
        Some(ColumnType::Text)
    );
}

/// APP-020 (ADR-009 D9.7): the engine returns a ratio as its exact integer
/// pair and the parent reduces it. The reduced text is what the receipt's
/// result digest covers and what the page shows; a ratio cell that is not an
/// exact pair, or a ratio column the engine left out, shows no number.
#[tokio::test]
async fn a_ratio_is_reduced_exactly_and_bound_by_the_result_digest() {
    let ratio = |unit: &str| {
        json!({"type": "ratio", "numerator": "total_bytes",
            "denominator": {"type": "constant", "value": "10", "unit": "minute"},
            "output_field": "rate", "output_unit": unit,
            "zero_denominator": "error", "rounding": "exact_rational"})
    };
    let mut query = seeded_query("total");
    query["operations"]
        .as_array_mut()
        .unwrap()
        .push(ratio("byte_per_minute"));
    let run = QueryRun::for_tests(
        ORG,
        PRINCIPAL,
        APP,
        WORK,
        PUBLICATION,
        DEFINITION,
        "rate",
        query.clone(),
        &window(),
        (SOURCE, REVISION, &cached_digest()),
    );
    use super::worker::{typed_column_types, ColumnType};
    let rational = ColumnType::Rational {
        unit: "byte_per_minute".into(),
    };
    assert_eq!(
        typed_column_types(run.query(), run.fields()),
        [
            ("total_bytes".to_owned(), ColumnType::Integer),
            ("rate".to_owned(), rational.clone())
        ]
        .into_iter()
        .collect()
    );
    assert_eq!(
        rational.to_json(),
        json!({"type": "exact_rational", "unit": "byte_per_minute"})
    );
    let line = |cells: &str| {
        format!(
            r#"{{"columns":["total_bytes","rate"],"elapsed_ms":7,"outcome":"rows","partial":false,"rows":[{cells}],"total_scope":"full_authorized_filtered_input","truncated_page":false}}"#
        )
    };
    let root = Directory::new("ratio");
    for (cells, reduced, shown) in [
        (r#"["1140000","1140000/10"]"#, json!("114000/1"), "114,000"),
        (
            r#"["1140000","1140000/7"]"#,
            json!("1140000/7"),
            "1,140,000/7",
        ),
        (r#"["-9","-9/6"]"#, json!("-3/2"), "-3/2"),
        (r#"["0","0/10"]"#, json!("0/1"), "0"),
        (r#"[null,null]"#, Value::Null, ""),
    ] {
        let engine = fake(&root.0, &answering("0", &line(cells)), &[ORG]);
        let result = engine
            .execute(&run, Duration::from_millis(1800))
            .await
            .unwrap();
        assert_eq!(result.rows[0][1], reduced, "{cells}");
        assert_eq!(result.result_digest, result_digest(&result.rows).unwrap());
        assert_eq!(
            result.integer_columns,
            BTreeSet::from(["total_bytes".to_owned()])
        );
        if let Some(text) = reduced.as_str() {
            assert_eq!(crate::query::page::format_value(text, &rational), shown);
        }
        let receipt = receipt::build(&run, &result).unwrap();
        assert_eq!(
            receipt.document["result_digest"],
            json!(result.result_digest)
        );
        assert_eq!(receipt::conforms(&receipt.document), Ok(()));
    }
    // The digest is of the reduced rows: 1140000/10 and 114000/1 are one result.
    let unreduced = result_digest(&[vec![json!("1140000"), json!("1140000/10")]]).unwrap();
    let engine = fake(
        &root.0,
        &answering("0", &line(r#"["1140000","1140000/10"]"#)),
        &[ORG],
    );
    let result = engine
        .execute(&run, Duration::from_millis(1800))
        .await
        .unwrap();
    assert_ne!(result.result_digest, unreduced);
    assert_eq!(
        result.result_digest,
        result_digest(&[vec![json!("1140000"), json!("114000/1")]]).unwrap()
    );
    // Anything but an exact pair in a ratio column is an engine failure.
    for cells in [
        r#"["1140000","114000"]"#,
        r#"["1140000","114000.0"]"#,
        r#"["1140000","1140000/0"]"#,
        r#"["1140000","1140000/-10"]"#,
        r#"["1140000","+1140000/10"]"#,
        r#"["1140000","01140000/10"]"#,
        r#"["1140000","-0/10"]"#,
        r#"["1140000","1140000/010"]"#,
        r#"["1140000","1140000/10/1"]"#,
        r#"["1140000","1140000 / 10"]"#,
        r#"["1140000","100000000000000000000000000000000000000/1"]"#,
        r#"["1140000","1/100000000000000000000000000000000000000"]"#,
        r#"["1140000",true]"#,
        r#"["1140000",""]"#,
    ] {
        let engine = fake(&root.0, &answering("0", &line(cells)), &[ORG]);
        assert_eq!(
            engine.execute(&run, Duration::from_millis(1800)).await,
            Err(QueryError::Failed(Failure::Engine)),
            "{cells}"
        );
    }
    // The engine left the declared ratio column out.
    let engine = fake(&root.0, &answering("0", ROWS_LINE), &[ORG]);
    assert_eq!(
        engine.execute(&run, Duration::from_millis(1800)).await,
        Err(QueryError::Failed(Failure::Engine))
    );
    // A query without a ratio is untouched: a text cell holding a slash stays text.
    let plain = fake_run(ORG);
    let slash = ROWS_LINE.replace(r#"[["1140000"]]"#, r#"[["10/4"]]"#);
    let engine = fake(&root.0, &answering("0", &slash), &[ORG]);
    let result = engine
        .execute(&plain, Duration::from_millis(1800))
        .await
        .unwrap();
    assert_eq!(result.rows, vec![vec![json!("10/4")]]);
    // The engine's fixed ratio refusals are the uniform refusal, never a number.
    for reason in [
        "ratio_zero_denominator",
        "unknown_value_in_aggregate",
        "ratio_refused",
        "ratio_out_of_range",
        "operator_not_qualified",
    ] {
        let refusal = format!(r#"{{"elapsed_ms":2,"outcome":"refused","reason":"{reason}"}}"#);
        let engine = fake(&root.0, &answering("0", &refusal), &[ORG]);
        let error = engine
            .execute(&run, Duration::from_millis(1800))
            .await
            .unwrap_err();
        assert_eq!(error, QueryError::Refused(reason.into()));
        assert_eq!(super::worker::refusal_code(&error), "query_refused");
        let response = crate::query::routes::engine_refusal(&error);
        assert_eq!(
            response.status(),
            axum::http::StatusCode::UNPROCESSABLE_ENTITY
        );
    }
}

#[tokio::test]
async fn admission_bounds_two_per_organization_four_per_task_then_429() {
    let root = Directory::new("admission");
    let engine = Arc::new(fake(&root.0, &answering("0.2", ROWS_LINE), &[ORG]));
    let run = Arc::new(fake_run(ORG));
    let mut tasks = Vec::new();
    for _ in 0..(QUEUE + 2 + 8) {
        let (engine, run) = (engine.clone(), run.clone());
        tasks.push(tokio::spawn(async move {
            engine.execute(&run, Duration::from_millis(1800)).await
        }));
    }
    let mut busy = 0;
    let mut ok = 0;
    let mut expired = 0;
    for task in tasks {
        match task.await.unwrap() {
            Ok(result) => {
                assert_eq!(result.rows, vec![vec![json!("1140000")]]);
                ok += 1;
            }
            Err(QueryError::Busy) => busy += 1,
            // Expired in the queue, or admitted so late that the child's
            // answer crossed the deadline: neither is a number.
            Err(QueryError::Failed(Failure::QueueExpired | Failure::Deadline)) => expired += 1,
            Err(other) => panic!("unexpected {other:?}"),
        }
    }
    let stats = engine.stats();
    // Two running and twenty waiting are admitted; the rest are 429 at once.
    assert_eq!(busy, 8, "{stats:?}");
    assert_eq!(ok + expired, QUEUE + 2);
    assert!(ok >= 8, "{ok} completed");
    assert_eq!(stats.peak_organization_running, 2);
    assert_eq!(stats.rejected, 8);
    // A request whose deadline passed in the queue never launched a child.
    assert!(stats.launched <= ok + expired && stats.launched >= ok);
    assert!(scratch_is_empty(&root.0));

    // Four per task across organizations, two per organization.
    let root = Directory::new("task");
    let organizations = [
        "00000000-0000-4000-8000-000000000001",
        "00000000-0000-4000-8000-000000000002",
        "00000000-0000-4000-8000-000000000003",
    ];
    let engine = Arc::new(fake(&root.0, &answering("0.3", ROWS_LINE), &organizations));
    let mut tasks = Vec::new();
    for organization in organizations {
        for _ in 0..3 {
            let engine = engine.clone();
            let run = fake_run(organization);
            tasks.push(tokio::spawn(async move {
                engine.execute(&run, Duration::from_millis(1800)).await
            }));
        }
    }
    for task in tasks {
        task.await.unwrap().unwrap();
    }
    let stats = engine.stats();
    assert_eq!(stats.peak_task_running, 4, "{stats:?}");
    assert_eq!(stats.peak_organization_running, 2);
    assert_eq!(stats.rejected, 0);
}

/// APP-012 review M1: the queue is per organization. With organization A at
/// 2 running and 20 waiting (1 s children), organization B's request is
/// admitted and completes, while A's next request is 429 at once.
#[tokio::test]
async fn one_organizations_full_queue_never_refuses_another_organization() {
    let root = Directory::new("per-organization");
    let engine = Arc::new(fake(&root.0, &answering("1", ROWS_LINE), &[ORG, OTHER_ORG]));
    let a = Arc::new(fake_run(ORG));
    let mut fill = tokio::task::JoinSet::new();
    for _ in 0..(2 + QUEUE) {
        let (engine, run) = (engine.clone(), a.clone());
        fill.spawn(async move {
            engine
                .execute(&run, Duration::from_millis(1800))
                .await
                .map(|_| ())
        });
    }
    // Let every filler take its place (2 running, 20 waiting).
    tokio::time::sleep(Duration::from_millis(300)).await;
    let refused = engine.execute(&a, Duration::from_millis(1800)).await;
    assert_eq!(refused, Err(QueryError::Busy), "A's 23rd request");
    let started = Instant::now();
    let b = engine
        .execute(&fake_run(OTHER_ORG), Duration::from_millis(1800))
        .await;
    assert_eq!(
        b.map(|r| r.rows),
        Ok(vec![vec![json!("1140000")]]),
        "B runs while A's queue is full"
    );
    assert!(started.elapsed() < Duration::from_millis(1800));
    // B holds one of the four task slots; A's two keep running.
    let mut outcomes = (0, 0);
    while let Some(outcome) = fill.join_next().await {
        match outcome.unwrap() {
            Ok(()) => outcomes.0 += 1,
            Err(QueryError::Failed(Failure::QueueExpired | Failure::Deadline)) => outcomes.1 += 1,
            Err(other) => panic!("filler {other:?}"),
        }
    }
    assert_eq!(outcomes.0 + outcomes.1, 2 + QUEUE);
    let stats = engine.stats();
    assert_eq!(stats.rejected, 1, "{stats:?}");
    assert_eq!(stats.peak_organization_running, 2);
    assert!(stats.peak_task_running <= 4);
    assert!(scratch_is_empty(&root.0));
}

/// A fetch child that reports how many fetch children are alive beside it.
/// It reads its request, leaves a marker named by its own process id, writes
/// one `organization pid count` line when it starts and one `half` seconds
/// later, half-way through its work (a marker whose process is gone is a
/// killed fetch and is not counted), then writes `right` as the revision.
fn counting_fetch(root: &Path, half: &str) -> (PathBuf, Vec<String>) {
    let live = root.join("fetching");
    fs::create_dir(&live).unwrap();
    let script = format!(
        r#"request=$(cat)
field() {{ printf '%s' "$request" | sed -n 's/.*"'"$1"'":"\([^"]*\)".*/\1/p'; }}
organization=$(field organization_id)
revision=$(field revision_id)
mkdir '{live}'/$$
count() {{
  n=0
  for marker in '{live}'/*; do
    kill -0 "${{marker##*/}}" 2>/dev/null && n=$((n+1))
  done
  echo "$organization $$ $n" >> '{log}'
}}
count
sleep {half}
count
sleep {half}
target='{cache}'/o/$organization/{SOURCE}.$revision.parquet
printf 'right' > "$target"
chmod 0400 "$target"
rmdir '{live}'/$$"#,
        live = live.display(),
        log = root.join("fetch.log").display(),
        cache = root.join("cache").display(),
    );
    ("/bin/sh".into(), vec!["-c".into(), script])
}
/// What `counting_fetch` children wrote: `(organization, pid, alive)`.
fn fetch_log(root: &Path) -> Vec<(String, String, usize)> {
    fs::read_to_string(root.join("fetch.log"))
        .unwrap_or_default()
        .lines()
        .map(|line| {
            let mut words = line.split(' ');
            (
                words.next().unwrap().to_owned(),
                words.next().unwrap().to_owned(),
                words.next().unwrap().parse().unwrap(),
            )
        })
        .collect()
}
/// A run over revision `n` of the source, which no cache holds yet.
fn uncached_run(organization: &str, n: usize) -> QueryRun {
    QueryRun::for_tests(
        organization,
        PRINCIPAL,
        APP,
        WORK,
        PUBLICATION,
        DEFINITION,
        "total",
        seeded_query("total"),
        &window(),
        (
            SOURCE,
            &format!("00000000-0000-4000-8000-0000000001{n:02x}"),
            &digest_of(b"right"),
        ),
    )
}

/// APP-161 review, 2026-12-03 (APP-249's baseline): a revision's first fetch
/// runs inside its request, after `admit`, so running fetch children are
/// bounded exactly as running engines are. One organization asking for more
/// distinct uncached revisions than its two slots and twenty queue places
/// starts at most two fetch children at a time, the excess is 429 at once
/// with no fetch child, and another organization's cached query is answered
/// meanwhile. Across organizations the task never runs more than four.
/// Break and restore (run 2026-12-03): with `ensure_cached` moved before
/// `admit` in `Engine::execute`, the first peak below is 28, every request,
/// the six refused ones included.
#[tokio::test]
async fn fetch_children_are_bounded_two_per_organization_four_per_task_then_429() {
    const EXCESS: usize = 6;
    let root = Directory::new("fetch-bound");
    let mut fetching = settings(&root.0, "/bin/sh", &["-c", &answering("0", ROWS_LINE)]);
    fetching.fetch = Some(counting_fetch(&root.0, "0.15"));
    let engine = Arc::new(Engine::new(fetching).unwrap());
    cache_bytes(&root.0, OTHER_ORG, CACHED_BYTES);
    let mut fill = tokio::task::JoinSet::new();
    for n in 0..(ORGANIZATION_RUNNING + QUEUE + EXCESS) {
        let engine = engine.clone();
        let run = uncached_run(ORG, n);
        fill.spawn(async move {
            engine
                .execute(&run, Duration::from_millis(1800))
                .await
                .map(|result| result.rows)
        });
    }
    // Let every request take its place: 2 fetching, 20 waiting, 6 refused.
    tokio::time::sleep(Duration::from_millis(100)).await;
    let started = Instant::now();
    let other = engine
        .execute(&fake_run(OTHER_ORG), Duration::from_millis(1800))
        .await;
    assert_eq!(
        other.map(|r| r.rows),
        Ok(vec![vec![json!("1140000")]]),
        "another organization's cached query runs while this one fetches"
    );
    assert!(started.elapsed() < Duration::from_millis(1800));
    let (mut ok, mut busy, mut unanswered) = (0, 0, 0);
    while let Some(outcome) = fill.join_next().await {
        match outcome.unwrap() {
            Ok(rows) => {
                assert_eq!(rows, vec![vec![json!("1140000")]]);
                ok += 1;
            }
            Err(QueryError::Busy) => busy += 1,
            // Out of time in the queue, or a fetch or engine child cut off
            // by what was left of the request: none of these is a number.
            Err(
                QueryError::Failed(Failure::QueueExpired | Failure::Deadline)
                | QueryError::SourceUnavailable,
            ) => unanswered += 1,
            Err(other) => panic!("unexpected {other:?}"),
        }
    }
    let stats = engine.stats();
    let log = fetch_log(&root.0);
    let children: BTreeSet<&str> = log.iter().map(|(_, pid, _)| pid.as_str()).collect();
    let peak = log.iter().map(|(_, _, alive)| *alive).max().unwrap();
    assert_eq!(busy, EXCESS, "{stats:?}");
    assert_eq!(stats.rejected, EXCESS);
    assert_eq!(ok + unanswered, ORGANIZATION_RUNNING + QUEUE);
    assert!(ok >= 4, "{ok} fetched and answered");
    assert_eq!(
        peak, ORGANIZATION_RUNNING,
        "fetch children alive at once for one organization: {log:?}"
    );
    // A refused request started no fetch child, and neither did the cached
    // query of the other organization.
    assert!(children.len() >= ok && children.len() <= ORGANIZATION_RUNNING + QUEUE);
    assert!(log.iter().all(|(organization, _, _)| organization == ORG));
    assert_eq!(stats.peak_organization_running, ORGANIZATION_RUNNING);
    assert!(scratch_is_empty(&root.0));

    // Three organizations, three uncached revisions each: four fetch
    // children for the task, never the six their own bounds would allow.
    let root = Directory::new("fetch-bound-task");
    let organizations = [ORG, OTHER_ORG, "00000000-0000-4000-8000-000000000003"];
    let mut fetching = settings(&root.0, "/bin/sh", &["-c", &answering("0", ROWS_LINE)]);
    fetching.fetch = Some(counting_fetch(&root.0, "0.15"));
    let engine = Arc::new(Engine::new(fetching).unwrap());
    let mut tasks = tokio::task::JoinSet::new();
    for organization in organizations {
        for n in 0..3 {
            let engine = engine.clone();
            let run = uncached_run(organization, n);
            tasks.spawn(async move { engine.execute(&run, Duration::from_millis(1800)).await });
        }
    }
    while let Some(outcome) = tasks.join_next().await {
        outcome.unwrap().unwrap();
    }
    let log = fetch_log(&root.0);
    let children: BTreeSet<&str> = log.iter().map(|(_, pid, _)| pid.as_str()).collect();
    assert_eq!(children.len(), 9, "one fetch child for each revision");
    assert_eq!(
        log.iter().map(|(_, _, alive)| *alive).max(),
        Some(TASK_RUNNING),
        "fetch children alive at once on the task: {log:?}"
    );
    let stats = engine.stats();
    assert_eq!(stats.peak_task_running, TASK_RUNNING, "{stats:?}");
    assert_eq!(stats.peak_organization_running, ORGANIZATION_RUNNING);
    assert_eq!(stats.rejected, 0);
}

#[tokio::test]
async fn worker_is_killed_at_deadline_and_reports_failed_not_zero() {
    let root = Directory::new("deadline");
    let mut settings = settings(&root.0, "/bin/sh", &["-c", "exec sleep 30"]);
    settings.backstop = Duration::from_millis(300);
    let engine = Engine::new(settings).unwrap();
    cache_bytes(&root.0, ORG, CACHED_BYTES);
    let run = fake_run(ORG);
    let started = Instant::now();
    assert_eq!(
        engine.execute(&run, Duration::from_millis(1800)).await,
        Err(QueryError::Failed(Failure::Deadline))
    );
    assert!(started.elapsed() < Duration::from_secs(3));
    assert!(scratch_is_empty(&root.0), "scratch removed after the kill");

    // The child's own deadline report, an empty or extra line, a number
    // where the protocol carries strings, a missing scope or a nonzero exit
    // are failures: never rows, never zero. So are an extra or duplicated
    // member, a column outside the identifier grammar and a duplicate
    // column (review m3).
    for (script, expected) in [
        (
            answering(
                "0",
                r#"{"elapsed_ms":1800,"outcome":"failed","reason":"deadline"}"#,
            ),
            Failure::Deadline,
        ),
        (
            answering(
                "0",
                r#"{"elapsed_ms":3,"outcome":"failed","reason":"engine"}"#,
            ),
            Failure::Engine,
        ),
        ("cat >/dev/null".to_owned(), Failure::Engine),
        (
            format!("{}; echo extra", answering("0", ROWS_LINE)),
            Failure::Engine,
        ),
        (
            answering("0", &ROWS_LINE.replace(r#"[["1140000"]]"#, "[[0]]")),
            Failure::Engine,
        ),
        (
            answering(
                "0",
                &ROWS_LINE.replace(r#""partial":false"#, r#""partial":true"#),
            ),
            Failure::Engine,
        ),
        (
            format!("{}; exit 3", answering("0", ROWS_LINE)),
            Failure::Engine,
        ),
        (
            answering(
                "0",
                &ROWS_LINE.replace(r#""elapsed_ms":7"#, r#""elapsed_ms":7,"note":"x""#),
            ),
            Failure::Engine,
        ),
        (
            answering(
                "0",
                r#"{"columns":["total_bytes"],"elapsed_ms":7,"outcome":"refused","outcome":"rows","partial":false,"rows":[["1140000"]],"total_scope":"full_authorized_filtered_input","truncated_page":false}"#,
            ),
            Failure::Engine,
        ),
        (
            answering(
                "0",
                &ROWS_LINE.replace(r#"["total_bytes"]"#, r#"["Total Bytes"]"#),
            ),
            Failure::Engine,
        ),
        (
            answering(
                "0",
                &ROWS_LINE
                    .replace(r#"["total_bytes"]"#, r#"["a","a"]"#)
                    .replace(r#"[["1140000"]]"#, r#"[["1","2"]]"#),
            ),
            Failure::Engine,
        ),
        (
            answering(
                "0",
                r#"{"elapsed_ms":2,"outcome":"refused","reason":"literal_not_qualified","rows":[]}"#,
            ),
            Failure::Engine,
        ),
    ] {
        let engine = fake(&root.0, &script, &[]);
        assert_eq!(
            engine.execute(&run, Duration::from_millis(1800)).await,
            Err(QueryError::Failed(expected)),
            "{script}"
        );
    }
    // Refusals keep their fixed code and never carry rows.
    let engine = fake(
        &root.0,
        &answering(
            "0",
            r#"{"elapsed_ms":2,"outcome":"refused","reason":"literal_not_qualified"}"#,
        ),
        &[],
    );
    assert_eq!(
        engine.execute(&run, Duration::from_millis(1800)).await,
        Err(QueryError::Refused("literal_not_qualified".into()))
    );
    let engine = fake(
        &root.0,
        &answering(
            "0",
            r#"{"elapsed_ms":2,"outcome":"refused","reason":"narrow_the_query"}"#,
        ),
        &[],
    );
    assert_eq!(
        engine.execute(&run, Duration::from_millis(1800)).await,
        Err(QueryError::NarrowTheQuery)
    );
    // A deadline already spent launches nothing: expired, not interrupted.
    let engine = fake(&root.0, &answering("0", ROWS_LINE), &[]);
    assert_eq!(
        engine.execute(&run, Duration::ZERO).await,
        Err(QueryError::Failed(Failure::QueueExpired))
    );
    assert_eq!(engine.stats().launched, 0);
}

/// APP-012 review m1 (probe P2): a valid answer that arrives after the
/// interactive deadline is withheld by the parent, whatever the child says.
#[tokio::test]
async fn a_late_answer_is_a_deadline_failure_not_rows() {
    let root = Directory::new("late");
    let engine = fake(&root.0, &answering("2.6", ROWS_LINE), &[ORG]);
    let started = Instant::now();
    assert_eq!(
        engine
            .execute(&fake_run(ORG), Duration::from_millis(1800))
            .await,
        Err(QueryError::Failed(Failure::Deadline))
    );
    assert!(started.elapsed() >= Duration::from_millis(2500));
    assert!(scratch_is_empty(&root.0));
    // An answer inside the deadline is rows.
    let engine = fake(&root.0, &answering("0.2", ROWS_LINE), &[ORG]);
    assert_eq!(
        engine
            .execute(&fake_run(ORG), Duration::from_millis(1800))
            .await
            .map(|r| r.rows),
        Ok(vec![vec![json!("1140000")]])
    );
}

#[tokio::test]
async fn engine_child_has_no_credentials_or_network_config() {
    let root = Directory::new("confinement");
    // The child reports its environment, its open descriptors and its
    // working directory; the parent holds credentials-shaped variables.
    let script = "cat >/dev/null; env; echo --; n=0; while [ $n -lt 256 ]; do [ -e /dev/fd/$n ] && echo fd$n; n=$((n+1)); done; echo --; pwd";
    let engine = fake(&root.0, script, &[ORG]);
    let scratch = root.0.join("scratch/probe");
    fs::create_dir(&scratch).unwrap();
    let output = engine.run_child(&scratch, b"{}".to_vec()).await.unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    let parts: Vec<&str> = text.split("--\n").collect();
    assert_eq!(parts.len(), 3, "{text}");
    // `sh` may export PWD/SHLVL/_ itself; nothing the parent had arrives.
    for line in parts[0].lines() {
        let name = line.split('=').next().unwrap();
        assert!(
            matches!(name, "PWD" | "SHLVL" | "_" | "OLDPWD"),
            "inherited variable {name}"
        );
    }
    assert!(!parts[0].contains("AWS_") && !parts[0].contains("GENUI_") && !parts[0].contains("PG"));
    assert_eq!(parts[1].trim(), "fd0\nfd1\nfd2");
    assert_eq!(
        Path::new(parts[2].trim()).canonicalize().unwrap(),
        scratch.canonicalize().unwrap()
    );
    // The scratch lies outside the cache, by construction and by refusal.
    let mut nested = settings(&root.0, "/bin/sh", &[]);
    nested.scratch_root = root.0.join("cache/scratch");
    assert!(Engine::new(nested).is_err());
}

#[tokio::test]
async fn uncached_or_mismatched_revision_is_unavailable_and_never_executes() {
    let root = Directory::new("cache");
    let engine = Engine::new(settings(&root.0, "/bin/sh", &["-c", "exit 9"])).unwrap();
    let run = run_for(ORG, "total", &window(), NORMALIZED);
    assert_eq!(
        engine.execute(&run, Duration::from_millis(1800)).await,
        Err(QueryError::SourceUnavailable)
    );
    assert_eq!(engine.stats().launched, 0);
    // Review m4 (probe P5): wrong bytes already at the cache path, mode 0400,
    // are verified before any spawn, refused and removed, so the revision is
    // not unavailable forever; the engine never ran.
    let wrong = cache_bytes(&root.0, ORG, b"wrong bytes");
    assert_eq!(
        engine.execute(&run, Duration::from_millis(1800)).await,
        Err(QueryError::SourceUnavailable)
    );
    assert!(!wrong.exists(), "the mismatching file is evicted");
    assert_eq!(engine.stats().launched, 0);
    // A fetch child whose bytes do not match `normalized_digest` is refused
    // and its file removed; matching bytes are then served.
    let target = engine.cached_path(&run);
    let write = |bytes: &str| {
        format!(
            "cat >/dev/null; printf '{bytes}' > '{}'; chmod 0400 '{}'",
            target.display(),
            target.display()
        )
    };
    let mut fetching = settings(&root.0, "/bin/sh", &["-c", &answering("0", ROWS_LINE)]);
    fetching.fetch = Some(("/bin/sh".into(), vec!["-c".into(), write("wrong")]));
    let engine = Engine::new(fetching.clone()).unwrap();
    assert_eq!(
        engine.execute(&run, Duration::from_millis(1800)).await,
        Err(QueryError::SourceUnavailable)
    );
    assert!(!target.exists());
    let good = run_for(ORG, "total", &window(), &digest_of(b"right"));
    fetching.fetch = Some(("/bin/sh".into(), vec!["-c".into(), write("right")]));
    let engine = Engine::new(fetching.clone()).unwrap();
    let result = engine
        .execute(&good, Duration::from_millis(1800))
        .await
        .unwrap();
    assert_eq!(result.rows, vec![vec![json!("1140000")]]);
    // Wrong bytes at the path of a fetchable revision are evicted and the
    // revision fetched again (served).
    cache_bytes(&root.0, ORG, b"stale");
    let result = engine
        .execute(&good, Duration::from_millis(1800))
        .await
        .unwrap();
    assert_eq!(result.rows, vec![vec![json!("1140000")]]);
    assert_eq!(fs::read(&target).unwrap(), b"right");
}

/// APP-012 review m6: a killed fetch's `.fetch-*` temporary is removed at
/// start-up and, once stale, before the next fetch; a fresh one (another
/// fetch in flight) is kept.
#[tokio::test]
async fn stale_fetch_temporaries_are_removed() {
    let root = Directory::new("fetch-leftovers");
    let directory = root.0.join("cache/o").join(ORG);
    fs::create_dir_all(&directory).unwrap();
    for path in [
        root.0.join("cache"),
        root.0.join("cache/o"),
        directory.clone(),
    ] {
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let leftover = directory.join(".fetch-abc123");
    fs::write(&leftover, b"partial").unwrap();
    let mut fetching = settings(&root.0, "/bin/sh", &["-c", &answering("0", ROWS_LINE)]);
    let target = directory.join(format!("{SOURCE}.{REVISION}.parquet"));
    fetching.fetch = Some((
        "/bin/sh".into(),
        vec![
            "-c".into(),
            format!(
                "cat >/dev/null; printf 'right' > '{}'; chmod 0400 '{}'",
                target.display(),
                target.display()
            ),
        ],
    ));
    let engine = Engine::new(fetching).unwrap();
    assert!(!leftover.exists(), "removed at start-up");
    // Before a fetch: a stale temporary goes, a fresh one stays.
    let stale = directory.join(".fetch-stale");
    fs::write(&stale, b"partial").unwrap();
    let old = std::time::SystemTime::now() - Duration::from_secs(600);
    fs::File::options()
        .write(true)
        .open(&stale)
        .unwrap()
        .set_modified(old)
        .unwrap();
    let fresh = directory.join(".fetch-fresh");
    fs::write(&fresh, b"partial").unwrap();
    let good = run_for(ORG, "total", &window(), &digest_of(b"right"));
    engine
        .execute(&good, Duration::from_millis(1800))
        .await
        .unwrap();
    assert!(!stale.exists() && fresh.exists());
}

/// The locked Python environment with DuckDB 2.0.0 (the operator lock, a
/// superset of the image's runtime lock), or `None` to skip.
pub(crate) fn engine_python() -> Option<PathBuf> {
    std::env::var_os("GENUI_QUERY_PYTHON").map(PathBuf::from)
}
/// The Northstar events revision exactly as APP-077 uploads it, written into
/// `<cache>/o/<organization>/` by the test module's adapter; returns its digest.
pub(crate) fn cache_northstar(
    python: &Path,
    cache: &Path,
    organization: &str,
    revision: &str,
) -> String {
    let directory = cache.join("o").join(organization);
    fs::create_dir_all(&directory).unwrap();
    for path in [cache.to_path_buf(), cache.join("o"), directory.clone()] {
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let target = directory.join(format!("{SOURCE}.{revision}.parquet"));
    let runtime = repository().join("app/runtime");
    let output = std::process::Command::new(python)
        .current_dir(&runtime)
        .args([
            "-c",
            "import sys,test_query_worker as t; print(t.northstar_parquet(sys.argv[1]))",
            target.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    fs::set_permissions(&target, fs::Permissions::from_mode(0o400)).unwrap();
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}
pub(crate) fn real_engine(python: &Path, root: &Path) -> Engine {
    Engine::new(EngineSettings {
        program: python.into(),
        args: vec![
            "-I".into(),
            repository()
                .join("app/runtime/runtime.py")
                .to_str()
                .unwrap()
                .into(),
            "query".into(),
        ],
        cache_root: root.join("cache"),
        scratch_root: root.join("scratch"),
        fetch: None,
        backstop: super::worker::BACKSTOP,
        rss_limit_bytes: RSS_LIMIT_BYTES,
    })
    .unwrap()
}

/// Nearest-rank percentile of sorted samples.
pub(crate) fn percentile(sorted: &[Duration], p: f64) -> Duration {
    let rank = ((p / 100.0) * sorted.len() as f64).ceil() as usize;
    sorted[rank.clamp(1, sorted.len()) - 1]
}

#[test]
#[ignore = "requires GENUI_QUERY_PYTHON: the locked Python environment with DuckDB 2.0.0"]
fn engine_child_campaign() {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
        .block_on(child_campaign());
}

async fn child_campaign() {
    let python = engine_python().expect("GENUI_QUERY_PYTHON");
    let root = Directory::new("child");
    let digest = cache_northstar(&python, &root.0.join("cache"), ORG, REVISION);
    assert_eq!(
        digest, NORMALIZED,
        "the cached revision is the uploaded object"
    );
    let engine = real_engine(&python, &root.0);
    let deadline = Duration::from_millis(1800);
    let expected = read_json("fixtures/phase-one/v1/expected.json")["northstar"].clone();

    // test_query_worker_matches_app011_oracles, through the Rust parent.
    let total = engine
        .execute(&run_for(ORG, "total", &window(), NORMALIZED), deadline)
        .await
        .unwrap();
    assert_eq!(total.rows, vec![vec![expected["total_bytes"].clone()]]);
    assert_eq!(total.rows, vec![vec![json!("1140000")]]);
    assert_eq!(
        total.integer_columns.iter().collect::<Vec<_>>(),
        ["total_bytes"]
    );
    let mut filtered = window();
    filtered["destination"] = json!("198.51.100.7");
    let filtered = engine
        .execute(&run_for(ORG, "total", &filtered, NORMALIZED), deadline)
        .await
        .unwrap();
    assert_eq!(filtered.rows, vec![vec![json!("900000")]]);
    let timeline = engine
        .execute(&run_for(ORG, "timeline", &window(), NORMALIZED), deadline)
        .await
        .unwrap();
    assert_eq!(timeline.columns, ["minute", "destination", "bytes"]);
    assert_eq!(
        timeline.integer_columns.iter().collect::<Vec<_>>(),
        ["bytes"]
    );
    let mut minutes = std::collections::BTreeMap::new();
    for row in &timeline.rows {
        *minutes
            .entry(row[0].as_str().unwrap().to_owned())
            .or_insert(0u64) += row[2].as_str().unwrap().parse::<u64>().unwrap();
    }
    let oracle: std::collections::BTreeMap<String, u64> = expected["minute_bytes"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .filter(|(_, v)| *v != "0")
        .map(|(i, v)| {
            (
                format!("2026-10-22T10:{i:02}:00Z"),
                v.as_str().unwrap().parse().unwrap(),
            )
        })
        .collect();
    assert_eq!(minutes, oracle);

    // APP-020 (ADR-009 D9.7): the current edition's `rate` view through the
    // real child and the Rust parent. 1,140,000 bytes over the view's own
    // ten-minute window is exactly 114,000 bytes a minute (S02).
    let custom = |view: &str, query: Value, parameters: Value| {
        QueryRun::for_tests(
            ORG,
            PRINCIPAL,
            APP,
            WORK,
            PUBLICATION,
            DEFINITION,
            view,
            query,
            &parameters,
            (SOURCE, REVISION, NORMALIZED),
        )
    };
    let current = read_json("contracts/fixtures/northstar.json");
    let rate_query = current["definition"]["content"]["views"]
        .as_array()
        .unwrap()
        .iter()
        .find(|view| view["id"] == "rate")
        .unwrap()["query"]
        .clone();
    let rate_run = custom("rate", rate_query, json!({}));
    let rate = engine.execute(&rate_run, deadline).await.unwrap();
    assert_eq!(rate.columns, ["total_bytes", "bytes_per_minute"]);
    assert_eq!(rate.rows, vec![vec![json!("1140000"), json!("114000/1")]]);
    assert_eq!(
        rate.column_types["bytes_per_minute"],
        super::worker::ColumnType::Rational {
            unit: "byte_per_minute".into()
        }
    );
    assert_eq!(
        crate::query::page::format_value("114000/1", &rate.column_types["bytes_per_minute"]),
        "114,000"
    );
    let rate_receipt = receipt::build(&rate_run, &rate).unwrap();
    assert_eq!(receipt::conforms(&rate_receipt.document), Ok(()));
    assert_eq!(
        rate_receipt.document["result_digest"],
        json!(result_digest(&[vec![json!("1140000"), json!("114000/1")]]).unwrap())
    );
    // A measure denominator: 1,140,000 bytes in five events is 228,000 each;
    // with no event the count is zero and the whole result is refused.
    let events = |field: &str| json!({"input_id": "events", "field_id": field});
    let mean = json!({"operator_version": 1, "inputs": ["events"], "null_policy": "unknown", "operations": [
        {"type": "aggregate", "group_by": [], "measures": [
            {"id": "total_bytes", "operation": "sum", "field": events("bytes")},
            {"id": "events", "operation": "count", "field": events("bytes")}]},
        {"type": "ratio", "numerator": "total_bytes", "denominator": {"type": "measure", "id": "events"},
            "output_field": "mean_bytes", "output_unit": "byte_per_event",
            "zero_denominator": "error", "rounding": "exact_rational"}]});
    let per_event = engine
        .execute(&custom("mean", mean.clone(), window()), deadline)
        .await
        .unwrap();
    assert_eq!(
        per_event.rows,
        vec![vec![json!("1140000"), json!("5"), json!("228000/1")]]
    );
    let mut nowhere = window();
    nowhere["destination"] = json!("192.0.2.255");
    assert_eq!(
        engine
            .execute(&custom("mean", mean, nowhere), deadline)
            .await,
        Err(QueryError::Refused("ratio_zero_denominator".into()))
    );
    // One query, two spellings (its filters in either order): one effective
    // query, one `predicate_digest`, one result.
    let filter = |comparison: &str, bytes: &str| {
        json!({"type": "filter", "field": events("bytes"), "comparison": comparison,
            "value": {"type": "integer", "unit": "byte", "value": bytes}})
    };
    let spelled = |first: Value, second: Value| {
        let mut query = seeded_query("total");
        let operations = query["operations"].as_array_mut().unwrap();
        operations.insert(0, second);
        operations.insert(0, first);
        custom("total", query, window())
    };
    let (one, other) = (
        spelled(filter("gte", "100000"), filter("lt", "900000")),
        spelled(filter("lt", "900000"), filter("gte", "100000")),
    );
    assert_ne!(one.view_query(), other.view_query());
    assert_eq!(one.query(), other.query());
    let (first, second) = (
        crate::storage::query_digests(&one).unwrap(),
        crate::storage::query_digests(&other).unwrap(),
    );
    assert_ne!(first.0, second.0, "each stored spelling keeps its identity");
    assert_eq!(first.1, second.1, "one effective query");
    let (left, right) = (
        engine.execute(&one, deadline).await.unwrap(),
        engine.execute(&other, deadline).await.unwrap(),
    );
    assert_eq!(left.rows, right.rows);
    assert_eq!(left.result_digest, right.result_digest);
    assert!(left.rows[0][0].is_string(), "some event is in range");

    // APP-021 clause 1 (S02), through the real child and the Rust parent,
    // recomputed from the six-event revision: five events and 1,140,000 bytes
    // in [10:00, 10:10) are exactly 114,000 bytes a minute. E6 sits on the
    // window's end and is left out; one more minute takes it in. The
    // unmatched destination is 900,000 bytes, 90,000 a minute.
    let counted = json!({"operator_version": 1, "inputs": ["events"], "null_policy": "unknown", "operations": [
        {"type": "aggregate", "group_by": [], "measures": [
            {"id": "events", "operation": "count", "field": events("time")},
            {"id": "total_bytes", "operation": "sum", "field": events("bytes")}]},
        {"type": "ratio", "numerator": "total_bytes", "denominator": {"type": "window_minutes"},
            "output_field": "bytes_per_minute", "output_unit": "byte_per_minute",
            "zero_denominator": "error", "rounding": "exact_rational"}]});
    let over = |parameters: Value| {
        let run = custom("rate", counted.clone(), parameters);
        let engine = &engine;
        async move { engine.execute(&run, deadline).await }
    };
    assert_eq!(
        over(window()).await.unwrap().rows,
        vec![vec![json!("5"), json!("1140000"), json!("114000/1")]]
    );
    let mut later = window();
    later["window"]["end"] = json!("2026-10-22T10:11:00Z");
    assert_eq!(
        over(later).await.unwrap().rows,
        vec![vec![json!("6"), json!("2040000"), json!("2040000/11")]]
    );
    let mut unmatched = window();
    unmatched["destination"] = json!("198.51.100.7");
    assert_eq!(
        over(unmatched).await.unwrap().rows,
        vec![vec![json!("2"), json!("900000"), json!("90000/1")]]
    );
    // APP-021 clause 2: a unit that is not derived from the operands is
    // refused by the engine with its own code (bytes are never relabelled).
    let mut relabelled = counted.clone();
    relabelled["operations"][1]["output_unit"] = json!("bit_per_minute");
    assert_eq!(
        engine
            .execute(&custom("rate", relabelled, window()), deadline)
            .await,
        Err(QueryError::Refused("unit_refused".into()))
    );

    // The lookup view stays refused; a deadline the engine cannot meet fails
    // (expired before launch, or interrupted by the child) and never shows rows.
    assert!(matches!(
        engine
            .execute(
                &run_for(ORG, "destinations", &json!({}), NORMALIZED),
                deadline
            )
            .await,
        Err(QueryError::Refused(_))
    ));
    assert!(matches!(
        engine
            .execute(
                &run_for(ORG, "total", &window(), NORMALIZED),
                Duration::from_millis(1)
            )
            .await,
        Err(QueryError::Failed(
            Failure::QueueExpired | Failure::Deadline
        ))
    ));
    // The other organization's cache is empty: nothing to read.
    assert_eq!(
        engine
            .execute(
                &run_for(
                    "00000000-0000-4000-8000-000000000002",
                    "total",
                    &window(),
                    NORMALIZED
                ),
                deadline
            )
            .await,
        Err(QueryError::SourceUnavailable)
    );
    assert!(scratch_is_empty(&root.0));

    // Per-request child latency (design §5.2): sequential, then waves of two.
    let measure = measure_latency(&engine, &run_for(ORG, "total", &window(), NORMALIZED), 40).await;
    println!("APP012 latency: {measure}");
    if let Some(path) = std::env::var_os("GENUI_QUERY_LATENCY_REPORT") {
        fs::write(path, serde_json::to_vec_pretty(&measure).unwrap()).unwrap();
    }
}

/// Sequential and paired (one wave of two) wall times of `samples` runs.
pub(crate) async fn measure_latency(engine: &Engine, run: &QueryRun, samples: usize) -> Value {
    let deadline = Duration::from_millis(1800);
    let mut walls = Vec::new();
    let mut engine_ms = Vec::new();
    let mut rss = 0u64;
    for _ in 0..samples {
        let result = engine.execute(run, deadline).await.unwrap();
        walls.push(result.wall);
        engine_ms.push(result.engine_elapsed_ms);
        rss = rss.max(result.peak_rss_bytes);
    }
    let mut waves = Vec::new();
    for _ in 0..(samples / 2) {
        let started = Instant::now();
        let (a, b) = tokio::join!(engine.execute(run, deadline), engine.execute(run, deadline));
        a.unwrap();
        b.unwrap();
        waves.push(started.elapsed());
    }
    walls.sort();
    waves.sort();
    engine_ms.sort();
    let ms = |d: Duration| (d.as_secs_f64() * 10_000.0).round() / 10.0;
    json!({
        "samples": samples,
        "sequential_wall_ms": {"p50": ms(percentile(&walls, 50.0)), "p95": ms(percentile(&walls, 95.0)),
            "p99": ms(percentile(&walls, 99.0)), "max": ms(*walls.last().unwrap())},
        "engine_reported_ms": {"p50": engine_ms[engine_ms.len() / 2], "max": engine_ms.last().unwrap()},
        "wave_of_two_wall_ms": {"p50": ms(percentile(&waves, 50.0)), "p99": ms(percentile(&waves, 99.0)),
            "max": ms(*waves.last().unwrap())},
        "peak_rss_bytes": rss,
    })
}

/// Waits (bounded) until `done` holds; the test fails past `limit`.
async fn eventually(limit: Duration, what: &str, mut done: impl FnMut() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(started.elapsed() < limit, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}
/// The child process ids a [`spilling`] engine recorded.
fn recorded_pids(root: &Path) -> Vec<libc::pid_t> {
    fs::read_to_string(root.join("pids"))
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.trim().parse().ok())
        .collect()
}
/// Whether `pid` still names a process (a reaped child does not).
fn alive(pid: libc::pid_t) -> bool {
    // SAFETY: signal 0 only checks that the process exists.
    unsafe { libc::kill(pid, 0) == 0 }
}
/// A child that writes a temporary spill into its scratch, records its pid
/// outside it and then runs until killed.
fn spilling(root: &Path) -> Engine {
    let script = format!(
        "cat >/dev/null; : > spill.tmp; echo $$ >> {}/pids; exec sleep 30",
        root.display()
    );
    fake(root, &script, &[ORG])
}
fn scratch_entries(root: &Path) -> usize {
    fs::read_dir(root.join("scratch")).unwrap().count()
}

/// APP-024 (ADR-009 D9.14, client disconnect): dropping a running query's
/// future, as the server does when the member's request goes away, kills
/// and reaps its child, removes its scratch with the spill in it and frees
/// both of its slots; the run logs one `query.cancelled_after_dispatch`
/// line and nothing else after its dispatch.
#[tokio::test]
async fn a_cancelled_query_kills_its_child_and_frees_scratch_and_slots() {
    let (guard, log) = capture_log();
    let root = Directory::new("cancel");
    let engine = Arc::new(spilling(&root.0));
    let mut running = Vec::new();
    for _ in 0..super::worker::ORGANIZATION_RUNNING {
        let engine = engine.clone();
        running.push(tokio::spawn(async move {
            engine
                .execute(&fake_run(ORG), Duration::from_millis(1800))
                .await
        }));
    }
    eventually(Duration::from_secs(3), "both children", || {
        recorded_pids(&root.0).len() == 2
    })
    .await;
    let pids = recorded_pids(&root.0);
    assert!(pids.iter().all(|pid| alive(*pid)));
    assert_eq!(
        scratch_entries(&root.0),
        2,
        "each child spills in its scratch"
    );
    assert_eq!(engine.running_now().0, 2);
    for task in &running {
        task.abort();
    }
    eventually(Duration::from_secs(2), "both cancellations", || {
        engine.stats().cancelled == 2
    })
    .await;
    // Killed and reaped before the scratch went and the slot came back.
    assert!(pids.iter().all(|pid| !alive(*pid)), "{pids:?}");
    assert!(scratch_is_empty(&root.0));
    assert_eq!(
        engine.running_now(),
        (0, super::worker::TASK_RUNNING),
        "every slot is free again"
    );
    let stats = engine.stats();
    assert_eq!((stats.launched, stats.cancelled), (2, 2), "{stats:?}");
    assert_eq!(log_lines(&log, "query.dispatch").len(), 2);
    let cancelled = log_lines(&log, "query.cancelled_after_dispatch");
    assert_eq!(cancelled.len(), 2, "{cancelled:?}");
    assert!(cancelled
        .iter()
        .all(|line| line.contains("code=\"cancelled\"") && line.contains("view_id=\"total\"")));
    assert!(log_lines(&log, "query.failed_after_dispatch").is_empty());
    drop(guard);

    // The freed slots admit the organization's next run at once.
    let quick = fake(&root.0, &answering("0", ROWS_LINE), &[ORG]);
    let started = Instant::now();
    assert_eq!(
        quick
            .execute(&fake_run(ORG), Duration::from_millis(1800))
            .await
            .map(|r| r.rows),
        Ok(vec![vec![json!("1140000")]])
    );
    assert!(started.elapsed() < Duration::from_millis(1800));
}

/// Every `.fetch-*` entry anywhere under one organization's cache directory.
fn fetch_leftovers(root: &Path, organization: &str) -> Vec<PathBuf> {
    fn walk(directory: &Path, found: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(directory).into_iter().flatten().flatten() {
            if entry.file_name().to_string_lossy().starts_with(".fetch-") {
                found.push(entry.path());
            }
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                walk(&entry.path(), found);
            }
        }
    }
    let mut found = Vec::new();
    walk(&root.join("cache/o").join(organization), &mut found);
    found
}

/// APP-024 review (MAJOR 2): a query cancelled while its uncached revision is
/// being fetched has the fetch child killed and reaped and its partial
/// download removed before its slot is freed, as an engine child's would be;
/// the run logs one `query.refused_before_dispatch` line with code
/// `cancelled` and no engine child ever launches.
#[tokio::test]
async fn a_query_cancelled_during_its_fetch_kills_the_fetch_and_removes_its_temporary() {
    let (guard, log) = capture_log();
    let root = Directory::new("cancel-fetch");
    let directory = root.0.join("cache/o").join(ORG);
    fs::create_dir_all(&directory).unwrap();
    for path in [
        root.0.join("cache"),
        root.0.join("cache/o"),
        directory.clone(),
    ] {
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let mut fetching = settings(&root.0, "/bin/sh", &["-c", &answering("0", ROWS_LINE)]);
    // Like `runtime.py cache`: a partial `.fetch-*` download in the request's
    // `<cache_root>/o/<organization>/`, held open while the transfer runs.
    fetching.fetch = Some((
        "/bin/sh".into(),
        vec![
            "-c".into(),
            format!(
                "request=$(cat); cache_root=$(printf '%s' \"$request\" | sed -n 's/.*\"cache_root\":\"\\([^\"]*\\)\".*/\\1/p'); \
                 mkdir -p \"$cache_root/o/{ORG}\"; printf partial > \"$cache_root/o/{ORG}/.fetch-partial\"; \
                 echo $$ >> {}/pids; exec sleep 30",
                root.0.display()
            ),
        ],
    ));
    let engine = Arc::new(Engine::new(fetching).unwrap());
    let run = run_for(ORG, "total", &window(), &digest_of(b"right"));
    let task = {
        let engine = engine.clone();
        tokio::spawn(async move { engine.execute(&run, Duration::from_millis(1800)).await })
    };
    eventually(Duration::from_secs(3), "the fetch child", || {
        recorded_pids(&root.0).len() == 1 && !fetch_leftovers(&root.0, ORG).is_empty()
    })
    .await;
    let pid = recorded_pids(&root.0)[0];
    assert!(alive(pid));
    assert_eq!(engine.running_now().0, 1, "the fetch holds the run's slot");
    task.abort();
    eventually(Duration::from_secs(2), "the slot", || {
        engine.running_now().0 == 0
    })
    .await;
    // Killed and reaped, and its download gone, before the slot came back.
    assert!(!alive(pid), "the fetch child {pid} is reaped");
    assert_eq!(fetch_leftovers(&root.0, ORG), Vec::<PathBuf>::new());
    let stats = engine.stats();
    assert_eq!((stats.launched, stats.cancelled), (0, 1), "{stats:?}");
    let refused = log_lines(&log, "query.refused_before_dispatch");
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert!(refused[0].contains("code=\"cancelled\""), "{refused:?}");
    assert!(log_lines(&log, "query.dispatch").is_empty());
    drop(guard);
}

/// APP-024, the user's cancellation end to end: a member's request whose
/// connection closes while its query runs (the browser aborted the fetch or
/// left the page) ends the query on the server: hyper drops the handler, and
/// the child is killed and reaped, its scratch removed and its slot freed.
#[tokio::test]
async fn a_closed_connection_cancels_its_running_query() {
    use tokio::io::AsyncWriteExt;
    let root = Directory::new("disconnect");
    let engine = Arc::new(spilling(&root.0));
    let state = engine.clone();
    let router = axum::Router::new().route(
        "/q",
        axum::routing::post(move || {
            let engine = state.clone();
            async move {
                let outcome = engine
                    .execute(&fake_run(ORG), Duration::from_millis(1800))
                    .await;
                format!("{outcome:?}")
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, router).await });
    let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
    stream
        .write_all(b"POST /q HTTP/1.1\r\nhost: 127.0.0.1\r\ncontent-length: 0\r\n\r\n")
        .await
        .unwrap();
    eventually(Duration::from_secs(3), "the child", || {
        recorded_pids(&root.0).len() == 1
    })
    .await;
    let pid = recorded_pids(&root.0)[0];
    assert!(alive(pid) && scratch_entries(&root.0) == 1);
    drop(stream);
    eventually(Duration::from_secs(2), "the cancellation", || {
        engine.stats().cancelled == 1
    })
    .await;
    assert!(!alive(pid));
    assert!(scratch_is_empty(&root.0));
    assert_eq!(engine.running_now(), (0, super::worker::TASK_RUNNING));
    server.abort();
}

/// APP-024 (ADR-009 D9.7, ADR-003): a run authorized before a revocation
/// that then waits for a slot is checked again after the wait and before any
/// child launches. Refused there, it launches nothing, frees its slot at once
/// and returns the authority's own refusal; the next authorized run of the
/// organization still runs.
#[tokio::test]
async fn a_run_revoked_while_waiting_never_launches() {
    let (guard, log) = capture_log();
    let root = Directory::new("reauthorize");
    let engine = Arc::new(fake(&root.0, &answering("0.5", ROWS_LINE), &[ORG]));
    let mut fillers = Vec::new();
    for _ in 0..super::worker::ORGANIZATION_RUNNING {
        let engine = engine.clone();
        fillers.push(tokio::spawn(async move {
            engine
                .execute(&fake_run(ORG), Duration::from_millis(1800))
                .await
        }));
    }
    eventually(Duration::from_secs(2), "both fillers running", || {
        engine.running_now().0 == 2
    })
    .await;
    let checked: Arc<std::sync::Mutex<Option<Instant>>> = Arc::default();
    let at = checked.clone();
    let started = Instant::now();
    let run = fake_run(ORG);
    let outcome = engine
        .execute_reauthorized(
            &run,
            Duration::from_millis(1800),
            Box::pin(async move {
                *at.lock().unwrap() = Some(Instant::now());
                Err(crate::storage::Error::Denied)
            }),
        )
        .await;
    assert!(
        matches!(outcome, Err(crate::storage::Error::Denied)),
        "{outcome:?}"
    );
    let waited = checked.lock().unwrap().unwrap() - started;
    assert!(
        waited >= Duration::from_millis(250),
        "checked only after the wait for a slot ({waited:?})"
    );
    for filler in fillers {
        filler.await.unwrap().unwrap();
    }
    let stats = engine.stats();
    assert_eq!(
        (stats.launched, stats.reauthorization_refused),
        (2, 1),
        "{stats:?}"
    );
    assert_eq!(engine.running_now(), (0, super::worker::TASK_RUNNING));
    let refused = log_lines(&log, "query.refused_before_dispatch");
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert!(refused[0].contains("code=\"reauthorization_refused\""));
    assert_eq!(log_lines(&log, "query.dispatch").len(), 2);
    // A current authority runs as before.
    let outcome = engine
        .execute_reauthorized(
            &run,
            Duration::from_millis(1800),
            Box::pin(async { Ok(()) }),
        )
        .await;
    assert_eq!(
        outcome.unwrap().map(|r| r.rows),
        Ok(vec![vec![json!("1140000")]])
    );
    // A run refused at admission never reaches its authority check.
    let full = Arc::new(fake(&root.0, &answering("1", ROWS_LINE), &[ORG]));
    let mut queue = tokio::task::JoinSet::new();
    for _ in 0..(super::worker::ORGANIZATION_RUNNING + QUEUE) {
        let engine = full.clone();
        queue.spawn(async move {
            engine
                .execute(&fake_run(ORG), Duration::from_millis(1800))
                .await
                .map(|_| ())
        });
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    let reached = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = reached.clone();
    let busy = full
        .execute_reauthorized(
            &run,
            Duration::from_millis(1800),
            Box::pin(async move {
                flag.store(true, std::sync::atomic::Ordering::SeqCst);
                Ok(())
            }),
        )
        .await;
    assert_eq!(busy.unwrap(), Err(QueryError::Busy));
    assert!(!reached.load(std::sync::atomic::Ordering::SeqCst));
    queue.shutdown().await;
    drop(guard);
}

/// APP-024: cross-tenant fairness under load. Three organizations each send
/// [`QUEUE`] short queries at once (a request holding its organization's
/// slot but still waiting for a task slot counts as waiting, so 20 is what
/// each queue admits whatever the others do): no organization is refused,
/// every one makes progress within the interactive deadline, and none takes
/// more than twice another's share of the four task slots.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn three_saturating_organizations_share_the_task_fairly() {
    let root = Directory::new("fairness");
    let organizations = [
        "00000000-0000-4000-8000-000000000001",
        "00000000-0000-4000-8000-000000000002",
        "00000000-0000-4000-8000-000000000003",
    ];
    let engine = Arc::new(fake(&root.0, &answering("0.1", ROWS_LINE), &organizations));
    let mut tasks = tokio::task::JoinSet::new();
    for organization in organizations {
        for _ in 0..QUEUE {
            let engine = engine.clone();
            tasks.spawn(async move {
                let outcome = engine
                    .execute(&fake_run(organization), Duration::from_millis(1800))
                    .await;
                (organization, outcome)
            });
        }
    }
    let mut completed = std::collections::BTreeMap::<&str, usize>::new();
    while let Some(joined) = tasks.join_next().await {
        let (organization, outcome) = joined.unwrap();
        match outcome {
            Ok(result) => {
                assert_eq!(result.rows, vec![vec![json!("1140000")]]);
                *completed.entry(organization).or_default() += 1;
            }
            // Never a number: expired in the queue or past the deadline.
            Err(QueryError::Failed(Failure::QueueExpired | Failure::Deadline)) => {}
            Err(other) => panic!("{organization}: {other:?}"),
        }
    }
    let stats = engine.stats();
    assert_eq!(stats.rejected, 0, "{stats:?}");
    assert_eq!(stats.peak_task_running, 4);
    assert_eq!(stats.peak_organization_running, 2);
    let shares: Vec<usize> = organizations
        .iter()
        .map(|organization| completed.get(organization).copied().unwrap_or(0))
        .collect();
    let (least, most) = (*shares.iter().min().unwrap(), *shares.iter().max().unwrap());
    assert!(least >= 5, "every organization progresses: {shares:?}");
    assert!(
        most <= 2 * least,
        "no organization starves another: {shares:?}"
    );
    assert!(scratch_is_empty(&root.0));
}
