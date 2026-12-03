//! APP-013: the declared record command over HTTP (ADR-007 D7.9, D7.14,
//! D7.15, D7.16; design §9) and the server-rendered record page whose form
//! carries a per-render idempotency key.
//!
//! `POST /v1/work/{app}/{work}/commands/{command}` takes the contract's
//! `command_request` as JSON (≤ 256 KiB) with the key in the `Idempotency-Key`
//! header, or the record page's form (the key in its hidden field, the
//! synchronizer token tied to the workspace session). Answers: 200 with the
//! `command_outcome` document for `Committed` and `Replayed`; 409 `conflict`
//! with the authorized `recovery_view`; 412 `stale` with the work's current
//! revision; 409 `in_flight` and 409 `busy` with `Retry-After: 2`; 400 for a
//! missing or malformed key or body; 413 over the body limit; 404 for every
//! absent, foreign or unauthorized target; 503 `unknown_outcome` when the
//! COMMIT's answer was lost (the client re-reads by key: `GET
//! /v1/work/{app}/{work}/commands/{command}/outcomes/{key}`), 503 `unavailable`
//! for a store outage. The organization and principal come from the session,
//! never from the body or the path. Rendering is the binary's (`RecordPage`).
pub mod payload;
pub mod routes;

#[cfg(test)]
mod tests;

use crate::storage::{RecordCommand, RecordDetail, RecordsListing, Refusal};
use axum::response::Response;

/// ADR-020: what a member reads for storage's typed refusals, on every
/// surface that words one (the canvas copy in `canvas/commands.ts` is the
/// same text; MCP and Slack carry the code with it).
pub fn refusal_copy(refusal: Refusal) -> &'static str {
    match refusal {
        Refusal::RequirementNotMet => "Not saved: the item this refers to is no longer open.",
        Refusal::Unchanged => "Already locked in: your entry already holds these values.",
        Refusal::Locked => {
            "This entry was already reviewed, so it can't be changed. Ask the person who reviewed it."
        }
    }
}

/// A form notice the record page shows after a redirect (closed set).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Notice {
    Committed,
    Replayed,
    Conflict,
    Stale,
    InFlight,
    Busy,
    Refused,
    /// The COMMIT's answer was lost: the record page shows the current state.
    Unknown,
}
impl Notice {
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "committed" => Self::Committed,
            "replayed" => Self::Replayed,
            "conflict" => Self::Conflict,
            "stale" => Self::Stale,
            "in_flight" => Self::InFlight,
            "busy" => Self::Busy,
            "refused" => Self::Refused,
            "unknown" => Self::Unknown,
            _ => return None,
        })
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Committed => "committed",
            Self::Replayed => "replayed",
            Self::Conflict => "conflict",
            Self::Stale => "stale",
            Self::InFlight => "in_flight",
            Self::Busy => "busy",
            Self::Refused => "refused",
            Self::Unknown => "unknown",
        }
    }
}

/// One field row of the record page: the current value as text, and the
/// form input for it when the shown command writes it. `spec` is the
/// published field's `value_type` as compact JSON, echoed by the form so that
/// the route can type the submitted text; storage re-judges it against the
/// published schema, so a tampered spec only fails.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FieldRow {
    pub id: String,
    pub kind: String,
    pub value: String,
    pub input: String,
    pub spec: String,
    /// The echo's input name, `spec.<field>`.
    pub spec_input: String,
    pub options: String,
    pub nullable: bool,
    pub writable: bool,
    /// ADR-020 (APP-205): a writable reference field's picker, filled by
    /// [`fill_references`]: the target collection's records the member may
    /// read, newest first, one selected. ADR-020 §9 (APP-208): a
    /// `multi_enum` field's checkboxes, the declared values in declaration
    /// order, those the record holds selected. Empty for every other field.
    pub choices: Vec<FieldChoice>,
    /// APP-205: a writable reference field whose target input is not bound
    /// in the work, or of which the member can read nothing: the form shows
    /// a disabled select, "Nothing to choose yet", and posts no value.
    pub nothing_to_choose: bool,
}

/// One option of a reference picker: value = the record id, label = the
/// record's first text value (at most [`REFERENCE_LABEL_CHARACTERS`]) or
/// "Record".
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FieldChoice {
    pub value: String,
    pub label: String,
    pub selected: bool,
}

/// The options a field's form control offers, shared by the record page and
/// the canvas form card so that both show the same control. A field with
/// `choices` (a reference picker, a multi-select's checkboxes) offers those.
/// Otherwise a field with `options` (an enum's declared values, or the one
/// value an unconditional initial rule fixes) offers those values in order,
/// each its own label (APP-090: the enum is a select with the same input name
/// and values as the old text box). The select never picks a value the
/// member did not choose (APP-090 review): a field that may be empty offers
/// "Not set" (the empty value, which posts as null) first, selected while it
/// is empty; a held value no longer among the declared values stays offered
/// and selected, first, so a submit keeps it; only a field that must hold a
/// value and holds none starts on its first value. Empty means a text box.
/// Nothing here authorizes: storage judges the submitted value.
pub fn offered_choices(row: &FieldRow) -> Vec<FieldChoice> {
    if !row.choices.is_empty() {
        return row.choices.clone();
    }
    if row.options.is_empty() {
        return Vec::new();
    }
    let declared: Vec<&str> = row.options.split(" | ").collect();
    let mut offered = Vec::with_capacity(declared.len() + 2);
    if !row.value.is_empty() && !declared.contains(&row.value.as_str()) {
        offered.push(FieldChoice {
            value: row.value.clone(),
            label: row.value.clone(),
            selected: true,
        });
    }
    if row.nullable {
        offered.push(FieldChoice {
            value: String::new(),
            label: "Not set".to_owned(),
            selected: row.value.is_empty(),
        });
    }
    let first_by_default = row.value.is_empty() && !row.nullable;
    offered.extend(
        declared
            .iter()
            .enumerate()
            .map(|(index, value)| FieldChoice {
                value: (*value).to_owned(),
                label: (*value).to_owned(),
                selected: *value == row.value || (first_by_default && index == 0),
            }),
    );
    offered
}

/// APP-205: at most this many records in one picker.
pub const REFERENCE_CHOICES: usize = 200;
/// APP-205: a picker label's bound, in Unicode scalar values.
pub const REFERENCE_LABEL_CHARACTERS: usize = 100;

/// What the record page shows; the binary renders it with typed props.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecordView {
    pub app: String,
    pub work: String,
    pub collection: String,
    pub record_id: String,
    pub schema: String,
    pub schema_version: String,
    pub publication: String,
    pub work_version: String,
    pub version: String,
    pub exists: bool,
    pub fields: Vec<FieldRow>,
    /// The command the form submits (the schema's first declared command
    /// admitting the record's state), or empty.
    pub command: String,
    pub action: String,
    /// `record_write` on the work now and a command to offer: the form shows.
    pub can_write: bool,
    pub csrf: String,
    /// D7.16: a fresh 128-bit key per render, in the form's hidden field.
    pub idempotency_key: String,
    pub notice: Option<Notice>,
}

pub trait RecordPage: Send + Sync {
    fn record(&self, view: &RecordView) -> Response;
}

/// Exact human decimal -> canonical minor units. This is a form boundary;
/// the JSON command API continues to accept integer minor_units unchanged.
/// The admitted money type currently uses USD exponent2; bounded exponent
/// handling prevents a forged form spec from creating an oversized value.
pub(crate) fn money_minor_units(raw: &str, exponent: u64) -> Option<String> {
    if exponent > 6 || raw.len() > 64 {
        return None;
    }
    let raw = raw.trim();
    let (negative, raw) = raw.strip_prefix('-').map_or((false, raw), |v| (true, v));
    let (whole, fraction) = raw.split_once('.').unwrap_or((raw, ""));
    if whole.is_empty() && fraction.is_empty()
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || !fraction.bytes().all(|b| b.is_ascii_digit())
        || fraction.len() > exponent as usize
        || exponent == 0 && raw.contains('.')
    {
        return None;
    }
    let mut digits = format!(
        "{whole}{fraction}{}",
        "0".repeat(exponent as usize - fraction.len())
    );
    digits = digits.trim_start_matches('0').to_owned();
    if digits.is_empty() {
        digits.push('0');
    }
    if digits.len() > 38 {
        return None;
    }
    Some(format!(
        "{}{digits}",
        if negative && digits != "0" { "-" } else { "" }
    ))
}
fn money_major_units(minor: &str, exponent: u64) -> Option<String> {
    if exponent > 6 {
        return None;
    }
    let (negative, digits) = minor
        .strip_prefix('-')
        .map_or((false, minor), |v| (true, v));
    if digits.is_empty()
        || digits.len() > 38
        || !digits.bytes().all(|b| b.is_ascii_digit())
        || digits.len() > 1 && digits.starts_with('0')
        || negative && digits == "0"
    {
        return None;
    }
    if exponent == 0 {
        return Some(minor.to_owned());
    }
    let padded = format!("{digits:0>width$}", width = exponent as usize + 1);
    let split = padded.len() - exponent as usize;
    Some(format!(
        "{}{}.{}",
        if negative { "-" } else { "" },
        &padded[..split],
        &padded[split..]
    ))
}
/// A human label, separate from the stable schema field ID.
pub fn field_label(field: &FieldRow) -> String {
    let label = field.id.replace('_', " ");
    if field.kind == "money" {
        let spec: serde_json::Value = serde_json::from_str(&field.spec).unwrap_or_default();
        if let Some(currency) = spec.get("currency").and_then(serde_json::Value::as_str) {
            return format!("{label} ({currency})");
        }
    }
    label
}

/// ADR-020 §6 (APP-205): fills the picker of every writable `reference`
/// field of `view` from `listing`, the work's records as the member may read
/// them (`own_rows`), newest commit first. The field's `target_input`
/// resolves through the work's records `bindings` (`RecordDetail::bindings`)
/// to its collection; the choices are that collection's records in the
/// listing's order, at most [`REFERENCE_CHOICES`], labelled by their first
/// text value. The record the field already holds is selected; otherwise the
/// first, the current record of ADR-020 §3 (the most recently touched). An
/// unbound target or an empty readable set leaves the picker empty and
/// `nothing_to_choose` set. Nothing here authorizes: storage judges the
/// submitted reference (`compatible`, then any `requires` guard under
/// `own_rows`).
pub fn fill_references(
    view: &mut RecordView,
    bindings: &[(String, String)],
    listing: &RecordsListing,
) {
    for row in view
        .fields
        .iter_mut()
        .filter(|row| row.writable && row.kind == "reference")
    {
        let spec: serde_json::Value = serde_json::from_str(&row.spec).unwrap_or_default();
        let target = spec
            .get("target_input")
            .and_then(serde_json::Value::as_str)
            .and_then(|input| bindings.iter().find(|(bound, _)| bound == input))
            .map(|(_, collection)| collection.as_str());
        let mut choices: Vec<FieldChoice> = target
            .map(|collection| {
                listing
                    .records
                    .iter()
                    .filter(|record| record.collection == collection)
                    .take(REFERENCE_CHOICES)
                    .map(|record| FieldChoice {
                        value: record.record_id.clone(),
                        label: reference_label(&record.values),
                        selected: false,
                    })
                    .collect()
            })
            .unwrap_or_default();
        let held = choices.iter().position(|choice| choice.value == row.value);
        if let Some(choice) = choices.get_mut(held.unwrap_or(0)) {
            choice.selected = true;
        }
        row.nothing_to_choose = choices.is_empty();
        row.choices = choices;
    }
}

/// A picker label: the record's first `text` value, at most
/// [`REFERENCE_LABEL_CHARACTERS`], or "Record" when it has none (or it is
/// blank).
pub fn reference_label(values: &serde_json::Value) -> String {
    values
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item.get("value"))
        .filter(|value| value.get("type").and_then(serde_json::Value::as_str) == Some("text"))
        .filter_map(|value| value.get("value").and_then(serde_json::Value::as_str))
        .next()
        .filter(|text| !text.trim().is_empty())
        .map(|text| text.chars().take(REFERENCE_LABEL_CHARACTERS).collect())
        .unwrap_or_else(|| "Record".to_owned())
}

/// Whether the view's form writes a reference field (its picker needs the
/// work's listing).
pub fn writes_reference(view: &RecordView) -> bool {
    view.can_write
        && view
            .fields
            .iter()
            .any(|row| row.writable && row.kind == "reference")
}

/// The text a form input carries for a stored value, and the text back.
fn value_text(value: &serde_json::Value) -> String {
    let get = |key: &str| {
        value
            .get(key)
            .map(|v| match v {
                serde_json::Value::String(s) => s.clone(),
                other => other.to_string(),
            })
            .unwrap_or_default()
    };
    match value.get("type").and_then(serde_json::Value::as_str) {
        Some("null") => String::new(),
        // ADR-020 §9 (APP-208): a multi-select reads as its values joined.
        Some("multi_enum") => multi_enum_text(value),
        Some("decimal") => get("coefficient"),
        Some("money") => money_major_units(
            &get("minor_units"),
            value
                .get("minor_unit_exponent")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(99),
        )
        .unwrap_or_default(),
        Some("reference") => get("record_id"),
        _ => get("value"),
    }
}

/// ADR-020 §9 (APP-208): a `multi_enum` value as people read it, its
/// values joined by ", " (the `records_list` cell, the record page, the
/// records card). Storage admitted the values, so each is a declared id.
pub fn multi_enum_text(value: &serde_json::Value) -> String {
    value
        .get("values")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(serde_json::Value::as_str)
        .collect::<Vec<_>>()
        .join(", ")
}

/// The page's rows from a storage detail: the form shows the first declared
/// command storage would admit on the record's current state (a `create` on
/// an absent record; on an existing one an `update`, or a `create` one of
/// whose declared transitions starts at the field's current value, as
/// `storage::commands::compose` requires), and no form when none would.
pub fn view(
    app: &str,
    work: &str,
    detail: &RecordDetail,
    csrf: String,
    idempotency_key: String,
    notice: Option<Notice>,
) -> RecordView {
    let mut view = view_for_command(app, work, detail, csrf, idempotency_key, None);
    view.notice = notice;
    view
}

/// A declared form selects its own command, never a different command which
/// happens to sort first. Storage still judges the actual submitted record.
pub fn view_for_command(
    app: &str,
    work: &str,
    detail: &RecordDetail,
    csrf: String,
    idempotency_key: String,
    selected: Option<&str>,
) -> RecordView {
    let current = |field: &str| {
        detail
            .fields
            .iter()
            .find(|f| f.id == field)
            .and_then(|f| f.value.get("value"))
            .and_then(serde_json::Value::as_str)
    };
    let admits = |c: &&RecordCommand| match (detail.version, c.operation.as_str()) {
        (0, operation) => operation == "create",
        (_, "update") => true,
        (_, "create") => c
            .transitions
            .iter()
            .any(|(field, from, _)| current(field) == Some(from.as_str())),
        _ => false,
    };
    // ADR-011 scenarios: on an absent record a pure `create` (no declared
    // transitions, the one that files a new record) is offered before a
    // transition-only `create` such as `decide`, whatever their ids sort as.
    let command = detail
        .commands
        .iter()
        .filter(|command| selected.is_none_or(|id| command.id == id))
        .filter(admits)
        .min_by_key(|c| (detail.version == 0 && !c.transitions.is_empty()) as u8)
        .cloned();
    let fields = detail
        .fields
        .iter()
        .map(|field| {
            let kind = field
                .value_type
                .get("type")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("text")
                .to_owned();
            // The first unconditional initial rule always wins when it is
            // first for this field. Later guarded/default rules cannot change
            // that value. A guard before it depends on the draft, so retain
            // the declared choices and let the audited command judge them.
            let initial = command
                .as_ref()
                .filter(|_| detail.version == 0)
                .and_then(|c| {
                    c.rules
                        .initial
                        .iter()
                        .find(|(id, _, _)| id == &field.id)
                        .filter(|(_, _, guard)| guard.is_none())
                        .map(|(_, value, _)| value.as_str())
                });
            let options = initial.map(str::to_owned).unwrap_or_else(|| {
                field
                    .value_type
                    .get("values")
                    .and_then(serde_json::Value::as_array)
                    .map(|values| {
                        values
                            .iter()
                            .filter_map(serde_json::Value::as_str)
                            .collect::<Vec<_>>()
                            .join(" | ")
                    })
                    .unwrap_or_default()
            });
            // ADR-020 §9 (APP-208): a multi-select's checkboxes are the
            // declared values in declaration order, those the record holds
            // checked. The form posts the checked ones under one input name.
            let choices = if kind == "multi_enum" {
                let held: Vec<&str> = field
                    .value
                    .get("values")
                    .and_then(serde_json::Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(serde_json::Value::as_str)
                    .collect();
                field
                    .value_type
                    .get("values")
                    .and_then(serde_json::Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(serde_json::Value::as_str)
                    .map(|value| FieldChoice {
                        value: value.to_owned(),
                        label: value.to_owned(),
                        selected: held.contains(&value),
                    })
                    .collect()
            } else {
                Vec::new()
            };
            FieldRow {
                id: field.id.clone(),
                kind,
                value: initial
                    .map(str::to_owned)
                    .unwrap_or_else(|| value_text(&field.value)),
                input: format!("value.{}", field.id),
                spec: serde_json::to_string(&field.value_type).unwrap_or_default(),
                spec_input: format!("spec.{}", field.id),
                options,
                nullable: field.nullable,
                writable: command
                    .as_ref()
                    .is_some_and(|c| c.writable_fields.contains(&field.id)),
                choices,
                nothing_to_choose: false,
            }
        })
        .collect();
    RecordView {
        app: app.to_owned(),
        work: work.to_owned(),
        collection: detail.collection.clone(),
        record_id: detail.record_id.clone(),
        schema: detail.schema.clone(),
        schema_version: detail.schema_version.to_string(),
        publication: detail.publication.clone(),
        work_version: detail.work_version.to_string(),
        version: detail.version.to_string(),
        exists: detail.version > 0,
        fields,
        action: command
            .as_ref()
            .map(|c| format!("/v1/work/{app}/{work}/commands/{}", c.id))
            .unwrap_or_default(),
        can_write: detail.can_write && command.is_some(),
        command: command.map(|c| c.id).unwrap_or_default(),
        csrf,
        idempotency_key,
        notice: None,
    }
}
