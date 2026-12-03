//! Domain-separated content identities: `sha256:` and the lowercase hex of
//! SHA-256(domain || 0x00 || canonical bytes). Hashes are identity, not signatures
//! or authorization.
use super::{canonical, AdmissionError};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Admitted definition content.
pub const APP_DEFINITION: &str = "forma:app-definition:v1";
/// One input schema contract.
pub const INPUT_CONTRACT: &str = "forma:input-contract:v1";
/// One record schema.
pub const RECORD_SCHEMA: &str = "forma:record-schema:v1";
/// One view's typed query.
pub const QUERY: &str = "forma:query:v1";
/// A query receipt without its own `digest`.
pub const QUERY_RECEIPT: &str = "forma:query-receipt:v1";
/// A command request without its `idempotency_key`.
pub const COMMAND_PAYLOAD: &str = "forma:command-payload:v1";
/// Account and exact-grant query attribution (APP-154 additive contract).
pub const SHARED_QUERY_RECEIPT: &str = "forma:shared-query-receipt:v1";
/// One saved-work source binding.
pub const SOURCE_BINDING: &str = "forma:source-binding:v1";
/// A query or job result.
pub const RESULT: &str = "forma:result:v1";
/// A normalized revision's typed rows in their sorted order (edition
/// impl-2026-10-29.2; ADR-009 D9.3 `rows_digest`).
pub const NORMALIZED_ROWS: &str = "forma:normalized-rows:v1";
/// A job's complete payload (edition impl-2026-10-29.2;
/// `genui.jobs.payload_digest`, ADR-009 D9.4).
pub const JOB_PAYLOAD: &str = "forma:job-payload:v1";
/// Every registered domain.
pub const DOMAINS: [&str; 11] = [
    APP_DEFINITION,
    INPUT_CONTRACT,
    RECORD_SCHEMA,
    QUERY,
    QUERY_RECEIPT,
    COMMAND_PAYLOAD,
    SOURCE_BINDING,
    RESULT,
    NORMALIZED_ROWS,
    JOB_PAYLOAD,
    SHARED_QUERY_RECEIPT,
];

/// The identity of canonical bytes within one registered domain:
/// `sha256:` and the lowercase hex of SHA-256(domain || 0x00 || canonical).
///
/// # Panics
///
/// When `domain` is not one of [`DOMAINS`]. Domains are code, never input; an
/// unregistered one would mint identities outside every contract.
pub fn digest(domain: &str, canonical: &[u8]) -> String {
    let mut hasher = domain_hasher(domain);
    hasher.update(canonical);
    identity(hasher)
}

/// The [`NORMALIZED_ROWS`] identity of typed rows streamed in their sorted
/// order: exactly [`digest`] of the forma-json-v1 array of those rows, hashed
/// one row at a time so the stream is never held whole. Each row is one
/// forma-json-v1 value bounded like a document.
pub fn normalized_rows<'a>(
    rows: impl IntoIterator<Item = &'a Value>,
) -> Result<String, AdmissionError> {
    let mut hasher = domain_hasher(NORMALIZED_ROWS);
    hasher.update(b"[");
    for (index, row) in rows.into_iter().enumerate() {
        if index > 0 {
            hasher.update(b",");
        }
        // Encoded as `[row]` so the row's depth is checked one level down, as
        // inside the stream; the brackets are dropped.
        let wrapped = canonical::encode(&Value::Array(vec![row.clone()]))?;
        hasher.update(&wrapped[1..wrapped.len() - 1]);
    }
    hasher.update(b"]");
    Ok(identity(hasher))
}

/// APP-020: the deterministic normal form of one admitted typed query, the
/// value the engine receives and a receipt's `predicate_digest` names. Two
/// spellings of one query have one normal form, so one canonical encoding
/// (forma-json-v1, which already fixes member order, whitespace and string
/// escapes) and one [`QUERY`] identity.
///
/// The grammar leaves exactly two orders without meaning, and the normal
/// form fixes both:
///
/// 1. `inputs` is a set (the contract's `uniqueItems`); every field reference
///    names its own input. It is sorted.
/// 2. Adjacent `filter` operations are one conjunction. Each maximal run of
///    them is sorted by its canonical bytes, and an exact repeat is dropped.
///
/// Every other order is meaning and is kept: the operations of the pipeline,
/// `project` fields and `aggregate` groups and measures (the result's column
/// order), and `sort` fields (precedence). Literals have one admitted
/// spelling each (admission refuses `+7`, `007` and a zone offset), so none is
/// rewritten. Normalizing a normal form changes nothing.
///
/// Because `inputs` is sorted, its order carries nothing: `inputs[0]` of a
/// normal form is the first id in byte order, not "the primary input".
/// Single-input views are the only ones that run today, so readers of
/// `inputs[0]` (`storage::Parameters::apply`, `storage::view_query`) are
/// safe. When `lookup` runs (APP-020 clause 1), it must name each side by its
/// field references (`left.input_id`, `right.input_id`), never by position
/// in `inputs` (APP-020 review).
///
/// The value is not judged here: admission did that. A value that is not a
/// query object with an `inputs` array of strings and an `operations` array
/// is refused.
pub fn normal_query(query: &Value) -> Result<Value, AdmissionError> {
    let refused = |path: &str, rule: &str| AdmissionError::Encoding(format!("{path}: {rule}"));
    let mut normal = query
        .as_object()
        .cloned()
        .ok_or_else(|| refused("$", "expected a query object"))?;
    let mut inputs: Vec<&str> = query
        .get("inputs")
        .and_then(Value::as_array)
        .and_then(|inputs| inputs.iter().map(Value::as_str).collect())
        .ok_or_else(|| refused("$.inputs", "expected input ids"))?;
    inputs.sort_unstable();
    normal.insert("inputs".into(), Value::from(inputs));
    let operations = query
        .get("operations")
        .and_then(Value::as_array)
        .ok_or_else(|| refused("$.operations", "expected operations"))?;
    let mut ordered: Vec<Value> = Vec::with_capacity(operations.len());
    let mut run: Vec<(Vec<u8>, &Value)> = Vec::new();
    let flush = |run: &mut Vec<(Vec<u8>, &Value)>, ordered: &mut Vec<Value>| {
        run.sort_by(|left, right| left.0.cmp(&right.0));
        run.dedup_by(|next, kept| next.0 == kept.0);
        ordered.extend(run.drain(..).map(|(_, operation)| operation.clone()));
    };
    for operation in operations {
        if operation.get("type").and_then(Value::as_str) == Some("filter") {
            run.push((canonical::encode(operation)?, operation));
        } else {
            flush(&mut run, &mut ordered);
            ordered.push(operation.clone());
        }
    }
    flush(&mut run, &mut ordered);
    normal.insert("operations".into(), Value::Array(ordered));
    Ok(Value::Object(normal))
}

/// The [`QUERY`] identity of a typed query's [`normal_query`] form: equal for
/// every spelling of one query, and different whenever anything that carries
/// meaning differs.
pub fn normal_query_digest(query: &Value) -> Result<String, AdmissionError> {
    Ok(digest(QUERY, &canonical::encode(&normal_query(query)?)?))
}

fn domain_hasher(domain: &str) -> Sha256 {
    assert!(DOMAINS.contains(&domain), "unregistered digest domain");
    let mut hasher = Sha256::new();
    hasher.update(domain.as_bytes());
    hasher.update([0]);
    hasher
}

fn identity(hasher: Sha256) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut identity = String::with_capacity(71);
    identity.push_str("sha256:");
    for byte in hasher.finalize().iter() {
        identity.push(char::from(HEX[usize::from(byte >> 4)]));
        identity.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    identity
}
