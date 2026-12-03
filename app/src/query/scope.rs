//! APP-025 linked views: what one released view covers, said in words, from
//! the authorized run alone (design §§6.3, 6.5; R6, R7; C06, P06).
//!
//! The query route answers each view with a `scope` member beside its
//! receipt: the filter epoch the run carried, the effective window (the
//! member's window parameter, or the window the view itself declares), the
//! destination parameter (and whether the input can be filtered by one),
//! every result column's declared unit and the
//! denominator of any ratio, plus three lines the canvas shows as they are
//! (`scope_text`, `units_text`, `denominator_text`). Everything comes from
//! the effective typed query the engine ran, the read input's contract
//! fields (the re-admitted definition, never the client) and the receipt's
//! named parameters, so the words cannot disagree with the receipt. The
//! receipt itself is unchanged: this member is display data, not evidence.
use super::record_components::instant;
use crate::storage::QueryRun;
use serde_json::{json, Map, Value};

/// The `scope` member of a released view of `run` whose result has
/// `columns` (in result order).
pub fn scope(run: &QueryRun, columns: &[String]) -> Value {
    scope_of(
        run.query(),
        run.fields(),
        run.parameters(),
        run.filter_epoch(),
        columns,
    )
}

/// [`scope`] over its parts: the effective query, the read input's contract
/// fields, the receipt's named parameters and the filter epoch.
pub(crate) fn scope_of(
    query: &Value,
    fields: &[Value],
    parameters: &[Value],
    filter_epoch: i64,
    columns: &[String],
) -> Value {
    let parameter = |id: &str| {
        parameters
            .iter()
            .find(|p| p["field_id"] == id)
            .and_then(|p| p["value"]["value"].as_str())
            .map(str::to_owned)
    };
    let destination = parameter("destination");
    let window = query.get("window").and_then(|w| {
        let (start, end) = (w.get("start")?.as_str()?, w.get("end")?.as_str()?);
        let seconds = instant(end)? - instant(start)?;
        (seconds > 0).then(|| (start.to_owned(), end.to_owned(), seconds))
    });
    let filterable = fields
        .iter()
        .any(|f| f["id"] == "destination" && f["value_type"]["type"] == "text");
    let units = column_units(query, fields);
    let unit_rows: Vec<(String, String)> = columns
        .iter()
        .filter_map(|c| {
            units
                .get(c)
                .and_then(Value::as_str)
                .map(|u| (c.clone(), u.to_owned()))
        })
        .collect();
    let denominator = ratio_denominator(query);
    let minutes = window
        .as_ref()
        .filter(|(_, _, s)| s % 60 == 0)
        .map(|(_, _, s)| s / 60);

    let mut scope_parts = vec![match &window {
        Some((start, end, seconds)) => window_text(start, end, *seconds),
        None => "all time in the source".to_owned(),
    }];
    if let Some(destination) = &destination {
        scope_parts.push(format!("destination {destination}"));
    } else if filterable {
        scope_parts.push("all destinations".to_owned());
    }
    let units_text = if unit_rows.is_empty() {
        "Units: none declared".to_owned()
    } else {
        format!(
            "Units: {}",
            unit_rows
                .iter()
                .map(|(c, u)| format!("{} in {}", words(c), unit_words(u)))
                .collect::<Vec<_>>()
                .join("; ")
        )
    };
    let denominator_text = match &denominator {
        None => "Denominator: none; totals cover every matching row in this scope".to_owned(),
        Some(d) => match d["kind"].as_str() {
            Some("window_minutes") => match minutes {
                Some(m) => format!(
                    "Denominator: the full {m}-minute window, not the time between the first and last events"
                ),
                None => "Denominator: the window's minutes".to_owned(),
            },
            Some("measure") => format!(
                "Denominator: {}",
                words(d["measure"].as_str().unwrap_or_default())
            ),
            _ => format!(
                "Denominator: {} {}",
                d["value"].as_str().unwrap_or_default(),
                unit_words(d["unit"].as_str().unwrap_or_default())
            ),
        },
    };
    let mut units_object = Map::new();
    for (column, unit) in &unit_rows {
        units_object.insert(column.clone(), json!(unit));
    }
    json!({
        "filter_epoch": filter_epoch,
        "window": window.as_ref().map(|(start, end, seconds)| json!({
            "start": start,
            "end": end,
            "seconds": seconds,
            "declared_by_view": parameter("window_start").is_none(),
        })),
        "destination": destination,
        // The read input has a text `destination` field: the canvas offers
        // a destination cell as a filter only then.
        "filterable": filterable,
        "units": units_object,
        "denominator": denominator.map(|mut d| {
            if d["kind"] == "window_minutes" {
                d["minutes"] = json!(minutes);
            }
            d
        }),
        "scope_text": format!("Scope: {}", scope_parts.join(" · ")),
        "units_text": units_text,
        "denominator_text": denominator_text,
    })
}

/// "2026-10-22, 10:00–10:10 UTC (10 minutes)"; across days, both dates.
fn window_text(start: &str, end: &str, seconds: i64) -> String {
    let clock = |t: &str| {
        let time = &t[11..19];
        time.strip_suffix(":00").unwrap_or(time).to_owned()
    };
    let span = if seconds % 60 == 0 {
        let m = seconds / 60;
        format!("{m} {}", if m == 1 { "minute" } else { "minutes" })
    } else {
        format!("{seconds} seconds")
    };
    if start[..10] == end[..10] {
        format!(
            "{}, {}–{} UTC ({span})",
            &start[..10],
            clock(start),
            clock(end)
        )
    } else {
        format!(
            "{} {} UTC – {} {} UTC ({span})",
            &start[..10],
            clock(start),
            &end[..10],
            clock(end)
        )
    }
}

/// A column or measure id in words: `total_bytes` → "total bytes".
fn words(id: &str) -> String {
    id.replace('_', " ")
}

/// A declared unit in words: `byte` → "bytes", `byte_per_minute` → "bytes
/// per minute", a currency code as it is.
fn unit_words(unit: &str) -> String {
    let mut parts = unit.splitn(2, "_per_");
    let first = parts.next().unwrap_or_default().replace('_', " ");
    let counted = if first.ends_with('s')
        || matches!(first.as_str(), "each" | "percent")
        || first.chars().all(|c| c.is_ascii_uppercase())
    {
        first
    } else {
        format!("{first}s")
    };
    match parts.next() {
        Some(per) => format!("{counted} per {}", per.replace('_', " ")),
        None => counted,
    }
}

/// Each result column's declared unit: an input field's `value_type.unit`
/// (a money field's currency), followed through `project`, `aggregate`
/// (group fields keep theirs; `sum`, `min` and `max` keep their field's;
/// `count` declares none), `time_bucket` (its output has none) and `ratio`
/// (its `output_unit`). A column without one is absent.
fn column_units(query: &Value, fields: &[Value]) -> Map<String, Value> {
    let mut units = Map::new();
    for field in fields {
        let (Some(id), value_type) = (field["id"].as_str(), &field["value_type"]) else {
            continue;
        };
        let unit = value_type["unit"]
            .as_str()
            .or_else(|| value_type["currency"].as_str());
        if let Some(unit) = unit {
            units.insert(id.to_owned(), json!(unit));
        }
    }
    let field_id = |reference: &Value| reference["field_id"].as_str().map(str::to_owned);
    for operation in query["operations"].as_array().into_iter().flatten() {
        match operation["type"].as_str() {
            Some("project") => {
                let kept: Vec<String> = operation["fields"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(field_id)
                    .collect();
                units.retain(|name, _| kept.contains(name));
            }
            Some("aggregate") => {
                let mut next = Map::new();
                for group in operation["group_by"].as_array().into_iter().flatten() {
                    if let Some(name) = field_id(group) {
                        if let Some(unit) = units.get(&name) {
                            next.insert(name, unit.clone());
                        }
                    }
                }
                for measure in operation["measures"].as_array().into_iter().flatten() {
                    let (Some(id), Some(op)) =
                        (measure["id"].as_str(), measure["operation"].as_str())
                    else {
                        continue;
                    };
                    if matches!(op, "sum" | "min" | "max") {
                        if let Some(unit) = field_id(&measure["field"]).and_then(|f| units.get(&f))
                        {
                            next.insert(id.to_owned(), unit.clone());
                        }
                    }
                }
                units = next;
            }
            Some("time_bucket") => {
                if let Some(source) = field_id(&operation["field"]) {
                    units.remove(&source);
                }
                if let Some(output) = operation["output_field"].as_str() {
                    units.remove(output);
                }
            }
            Some("ratio") => {
                if let (Some(output), Some(unit)) = (
                    operation["output_field"].as_str(),
                    operation["output_unit"].as_str(),
                ) {
                    units.insert(output.to_owned(), json!(unit));
                }
            }
            _ => {}
        }
    }
    units
}

/// The denominator of the query's (last) ratio: `{"kind": "window_minutes"}`,
/// `{"kind": "measure", "measure": id}` or `{"kind": "constant", "value",
/// "unit"}`, with the ratio's numerator and output column.
fn ratio_denominator(query: &Value) -> Option<Value> {
    let ratio = query["operations"]
        .as_array()?
        .iter()
        .rev()
        .find(|op| op["type"] == "ratio")?;
    let d = &ratio["denominator"];
    let mut out = match d["type"].as_str()? {
        "window_minutes" => json!({"kind": "window_minutes"}),
        "measure" => json!({"kind": "measure", "measure": d["id"]}),
        "constant" => json!({"kind": "constant", "value": d["value"], "unit": d["unit"]}),
        _ => return None,
    };
    out["numerator"] = ratio["numerator"].clone();
    out["output_field"] = ratio["output_field"].clone();
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn events() -> Vec<Value> {
        vec![
            json!({"id": "time", "value_type": {"type": "timestamp"}, "nullable": false}),
            json!({"id": "destination", "value_type": {"type": "text"}, "nullable": false}),
            json!({"id": "bytes", "value_type": {"type": "integer", "unit": "byte"}, "nullable": false}),
        ]
    }
    fn total(window: bool, destination: bool) -> Value {
        let mut operations = vec![json!({"type": "aggregate", "group_by": [], "measures": [
            {"id": "total_bytes", "operation": "sum", "field": {"input_id": "events", "field_id": "bytes"}},
            {"id": "connections", "operation": "count", "field": {"input_id": "events", "field_id": "destination"}}]})];
        if destination {
            operations.insert(
                0,
                json!({"type": "filter", "field": {"input_id": "events", "field_id": "destination"},
                "comparison": "eq", "value": {"type": "text", "value": "198.51.100.7"}}),
            );
        }
        let mut query = json!({"operator_version": 1, "inputs": ["events"], "operations": operations, "null_policy": "unknown"});
        if window {
            query["window"] = json!({"start": "2026-10-22T10:00:00Z", "end": "2026-10-22T10:10:00Z", "bounds": "half_open"});
        }
        query
    }
    fn named(window: bool, destination: bool) -> Vec<Value> {
        let mut out = Vec::new();
        if destination {
            out.push(json!({"field_id": "destination", "value": {"type": "text", "value": "198.51.100.7"}}));
        }
        if window {
            out.push(json!({"field_id": "window_end", "value": {"type": "timestamp", "value": "2026-10-22T10:10:00Z"}}));
            out.push(json!({"field_id": "window_start", "value": {"type": "timestamp", "value": "2026-10-22T10:00:00Z"}}));
        }
        out
    }
    fn cols(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| (*n).to_owned()).collect()
    }

    #[test]
    fn a_destination_total_names_its_window_destination_units_and_no_denominator() {
        let scope = scope_of(
            &total(true, true),
            &events(),
            &named(true, true),
            3,
            &cols(&["total_bytes", "connections"]),
        );
        assert_eq!(scope["filter_epoch"], 3);
        assert_eq!(scope["destination"], "198.51.100.7");
        assert_eq!(scope["filterable"], true);
        assert_eq!(scope["window"]["seconds"], 600);
        assert_eq!(scope["window"]["declared_by_view"], false);
        assert_eq!(scope["units"], json!({"total_bytes": "byte"}));
        assert_eq!(scope["denominator"], Value::Null);
        assert_eq!(
            scope["scope_text"],
            "Scope: 2026-10-22, 10:00–10:10 UTC (10 minutes) · destination 198.51.100.7"
        );
        assert_eq!(scope["units_text"], "Units: total bytes in bytes");
        assert_eq!(
            scope["denominator_text"],
            "Denominator: none; totals cover every matching row in this scope"
        );
    }

    #[test]
    fn a_cleared_filter_says_all_destinations_and_no_window_says_all_time() {
        let scope = scope_of(
            &total(false, false),
            &events(),
            &[],
            4,
            &cols(&["total_bytes"]),
        );
        assert_eq!(scope["destination"], Value::Null);
        assert_eq!(scope["window"], Value::Null);
        assert_eq!(
            scope["scope_text"],
            "Scope: all time in the source · all destinations"
        );
        // An input with no destination field never mentions destinations.
        let scope = scope_of(
            &total(false, false),
            &events()[2..],
            &[],
            0,
            &cols(&["total_bytes"]),
        );
        assert_eq!(scope["scope_text"], "Scope: all time in the source");
        assert_eq!(scope["filterable"], false);
    }

    #[test]
    fn a_rate_shows_its_view_window_as_the_denominator_and_its_output_unit() {
        let mut query = total(true, false);
        query["operations"].as_array_mut().unwrap().push(json!({"type": "ratio", "numerator": "total_bytes",
            "denominator": {"type": "window_minutes"}, "output_field": "bytes_per_minute",
            "output_unit": "byte_per_minute", "zero_denominator": "error", "rounding": "exact_rational"}));
        let scope = scope_of(
            &query,
            &events(),
            &named(false, true),
            1,
            &cols(&["total_bytes", "bytes_per_minute"]),
        );
        assert_eq!(scope["window"]["declared_by_view"], true);
        assert_eq!(
            scope["denominator"],
            json!({"kind": "window_minutes", "minutes": 10, "numerator": "total_bytes", "output_field": "bytes_per_minute"})
        );
        assert_eq!(
            scope["denominator_text"],
            "Denominator: the full 10-minute window, not the time between the first and last events"
        );
        assert_eq!(
            scope["units_text"],
            "Units: total bytes in bytes; bytes per minute in bytes per minute"
        );
        let mut by_measure = query.clone();
        by_measure["operations"][1]["denominator"] =
            json!({"type": "measure", "id": "connections"});
        assert_eq!(
            scope_of(&by_measure, &events(), &[], 0, &[])["denominator_text"],
            "Denominator: connections"
        );
        let mut constant = query;
        constant["operations"][1]["denominator"] =
            json!({"type": "constant", "value": "1000", "unit": "byte"});
        assert_eq!(
            scope_of(&constant, &events(), &[], 0, &[])["denominator_text"],
            "Denominator: 1000 bytes"
        );
    }

    #[test]
    fn units_follow_projection_buckets_groups_and_money() {
        let fields = vec![
            json!({"id": "time", "value_type": {"type": "timestamp"}, "nullable": false}),
            json!({"id": "amount", "value_type": {"type": "money", "currency": "USD", "minor_unit_exponent": 2}, "nullable": false}),
            json!({"id": "bytes", "value_type": {"type": "integer", "unit": "byte"}, "nullable": false}),
        ];
        let query = json!({"operations": [
            {"type": "time_bucket", "field": {"input_id": "i", "field_id": "time"}, "seconds": 3600, "timezone": "UTC", "output_field": "hour"},
            {"type": "aggregate", "group_by": [{"input_id": "i", "field_id": "hour"}], "measures": [
                {"id": "spend", "operation": "sum", "field": {"input_id": "i", "field_id": "amount"}},
                {"id": "largest", "operation": "max", "field": {"input_id": "i", "field_id": "bytes"}}]}]});
        let scope = scope_of(
            &query,
            &fields,
            &[],
            0,
            &cols(&["hour", "spend", "largest"]),
        );
        assert_eq!(scope["units"], json!({"spend": "USD", "largest": "byte"}));
        assert_eq!(scope["units_text"], "Units: spend in USD; largest in bytes");
        let projected = json!({"operations": [{"type": "project", "fields": [{"input_id": "i", "field_id": "time"}]}]});
        assert_eq!(
            scope_of(&projected, &fields, &[], 0, &cols(&["time"]))["units_text"],
            "Units: none declared"
        );
    }

    #[test]
    fn a_window_across_days_names_both_dates() {
        assert_eq!(
            window_text("2026-10-22T23:30:00Z", "2026-10-23T00:30:30Z", 3630),
            "2026-10-22 23:30 UTC – 2026-10-23 00:30:30 UTC (3630 seconds)"
        );
    }
}
