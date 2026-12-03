//! One exact saved work's immutable presentation. No action supplies code,
//! URLs, grants or another app's component. Projection only removes targets.
//!
//! Published hiding (APP-170, contract edition impl-2026-12-03.2): a saved
//! design may name `hidden` views. The projection applies it for every
//! caller of [`project`] (the member page, the canvas views, the shared page
//! and a connected app), so one saved design looks the same on every device
//! and for every allowed recipient. It is appearance, never authority: it is
//! applied after the caller has decided what the response releases, it can
//! only take IDs out of what that decision allowed, and no route, query,
//! command or grant reads it.
use forma_ir::PageProps;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeSet;

#[derive(PageProps, Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct PresentationActionProps {
    pub id: String,
    pub label: String,
    pub behavior: String,
    pub target: String,
}
#[derive(PageProps, Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PresentationProps {
    pub has_description: bool,
    pub description: String,
    pub mode: String,
    pub accent: String,
    pub density: String,
    pub font: String,
    pub actions: Vec<PresentationActionProps>,
    pub json: String,
}
impl Default for PresentationProps {
    fn default() -> Self {
        Self {
            has_description: false,
            description: String::new(),
            mode: "default".into(),
            accent: "default".into(),
            density: "default".into(),
            font: "default".into(),
            actions: Vec::new(),
            json: "{}".into(),
        }
    }
}
/// The admitted presentation's `hidden` views that this response releases, in
/// their admitted (ascending) order. An ID the response does not release is
/// not named: a recipient never learns of a component from its being hidden.
pub fn published_hidden(value: Option<&Value>, allowed: &BTreeSet<String>) -> Vec<String> {
    value
        .and_then(|value| value.get("hidden"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|id| allowed.contains(*id))
        .map(str::to_owned)
        .collect()
}

/// Only call with re-admitted content and the IDs this response actually
/// releases. Guest callers omit forms and all unavailable components.
/// Published hiding then takes the design's `hidden` views out of the
/// sections and buttons, and names the released ones in `hidden` so the page
/// leaves their parts out of view. Nothing is added: every ID in the result
/// is in `allowed`.
pub fn project(value: Option<&Value>, allowed: &BTreeSet<String>) -> PresentationProps {
    let Some(value) = value else {
        return PresentationProps::default();
    };
    let hidden = published_hidden(Some(value), allowed);
    let shown = |id: &str| allowed.contains(id) && !hidden.iter().any(|item| item == id);
    let mut value = value.clone();
    if let Some(map) = value.as_object_mut() {
        if hidden.is_empty() {
            map.remove("hidden");
        } else {
            map.insert("hidden".into(), json!(hidden));
        }
    }
    let text = |value: Option<&Value>| value.and_then(Value::as_str).unwrap_or_default().to_owned();
    if let Some(sections) = value.get_mut("sections").and_then(Value::as_array_mut) {
        for section in sections.iter_mut() {
            if let Some(ids) = section.get_mut("components").and_then(Value::as_array_mut) {
                ids.retain(|id| id.as_str().is_some_and(&shown));
            }
        }
        sections.retain(|s| {
            s["components"]
                .as_array()
                .is_some_and(|ids| !ids.is_empty())
        });
    }
    if let Some(actions) = value.get_mut("actions").and_then(Value::as_array_mut) {
        actions.retain(|a| a["target"].as_str().is_some_and(&shown));
    }
    let actions = value["actions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|a| PresentationActionProps {
            id: text(a.get("id")),
            label: text(a.get("label")),
            behavior: text(a.get("behavior")),
            target: text(a.get("target")),
        })
        .collect();
    let token = |key| {
        value
            .get("theme")
            .and_then(|v| v.get(key))
            .and_then(Value::as_str)
            .unwrap_or("default")
            .to_owned()
    };
    PresentationProps {
        has_description: !text(value.get("description")).is_empty(),
        description: text(value.get("description")),
        mode: token("mode"),
        accent: token("accent"),
        density: token("density"),
        font: token("font"),
        actions,
        json: serde_json::to_string(&value).unwrap_or_else(|_| "{}".into()),
    }
}

use crate::{
    auth::{csrf, Auth},
    http::{self, UniformPath},
    storage::{self, Error},
};
use axum::{
    extract::{Request, State},
    http::{header, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use std::sync::Arc;

pub fn router(auth: Arc<Auth>) -> Router {
    Router::new()
        .route("/v1/work/{app}/{work}/presentation", get(read).post(save))
        .with_state(auth)
}
fn document(value: Value) -> Response {
    let mut response = (
        StatusCode::OK,
        serde_json::to_vec(&value).unwrap_or_default(),
    )
        .into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    http::secure(response.headers_mut());
    response
}
fn descriptor(value: &storage::WorkPresentation) -> Value {
    let components: Vec<_> = value.content["views"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|v| json!({"id":v["id"],"title":v["title"],"kind":v["kind"]}))
        .collect();
    json!({"publication_id":value.publication,"definition_digest":value.digest,"work_version":value.version,"can_edit":value.can_edit,"presentation":value.content.get("presentation"),"components":components})
}
async fn read(
    State(auth): State<Arc<Auth>>,
    UniformPath((app, work)): UniformPath<(String, String)>,
    request: Request,
) -> Response {
    if request.uri().query().is_some()
        || !storage::valid_identifier(&app)
        || !storage::valid_identifier(&work)
        || super::matcher::seeded_work(&work)
    {
        return http::not_found();
    }
    let (_, member) = match crate::sharing::session(&auth, request.headers()).await {
        Ok(found) => found,
        Err(refused) => return refused,
    };
    let Some(stores) = &auth.stores else {
        return http::not_found();
    };
    match stores
        .workspace
        .work_presentation(&member, &app, &work)
        .await
    {
        Ok(value) => document(descriptor(&value)),
        Err(Error::Denied) => http::not_found(),
        Err(_) => http::unavailable(),
    }
}
fn edit_body(bytes: &[u8]) -> Option<(String, String, i64, Value)> {
    let value = crate::admission::decode(bytes).ok()?;
    let map = value.as_object()?;
    if map.len() != 4 {
        return None;
    }
    let publication = map.get("expected_publication_id")?.as_str()?;
    let digest = map.get("expected_definition_digest")?.as_str()?;
    let version = map.get("expected_work_version")?.as_i64()?;
    if !storage::valid_identifier(publication)
        || !digest.starts_with("sha256:")
        || digest.len() != 71
        || !digest[7..]
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        || !(1..9_007_199_254_740_991).contains(&version)
    {
        return None;
    }
    let presentation = map.get("presentation")?;
    if !presentation.is_object() {
        return None;
    }
    Some((
        publication.to_owned(),
        digest.to_owned(),
        version,
        presentation.clone(),
    ))
}
async fn save(
    State(auth): State<Arc<Auth>>,
    UniformPath((app, work)): UniformPath<(String, String)>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    if !csrf::same_origin(&parts.headers, auth.origin()) {
        return http::cross_site();
    }
    if parts.uri.query().is_some()
        || !storage::valid_identifier(&app)
        || !storage::valid_identifier(&work)
        || super::matcher::seeded_work(&work)
    {
        return http::not_found();
    }
    let (_, member) = match crate::sharing::session(&auth, &parts.headers).await {
        Ok(found) => found,
        Err(refused) => return refused,
    };
    if let Err(retry) = auth
        .limits
        .admit_member_write(member.organization(), member.principal())
    {
        return http::too_many_requests(retry);
    }
    let Some(stores) = &auth.stores else {
        return http::not_found();
    };
    if parts
        .headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .map(str::trim)
        != Some("application/json")
    {
        return http::problem(StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_media_type");
    }
    let Some(bytes) = http::bounded(body, 32_768).await else {
        return http::payload_too_large();
    };
    let Some((publication, digest, version, presentation)) = edit_body(&bytes) else {
        return http::problem(StatusCode::UNPROCESSABLE_ENTITY, "invalid_presentation");
    };
    let expected = match stores
        .workspace
        .work_presentation(&member, &app, &work)
        .await
    {
        Ok(value) if value.can_edit => value,
        Ok(_) | Err(Error::Denied) => return http::not_found(),
        Err(_) => return http::unavailable(),
    };
    if expected.publication != publication
        || expected.digest != digest
        || expected.version != version
    {
        return http::problem(StatusCode::CONFLICT, "version_conflict");
    }
    let mut content = expected.content.clone();
    content["presentation"] = presentation;
    let admitted = match super::plan::admit(&content, member.organization(), &app) {
        Ok(value) => value,
        Err(_) => return http::problem(StatusCode::UNPROCESSABLE_ENTITY, "invalid_presentation"),
    };
    if admitted.digest == expected.digest {
        return document(descriptor(&expected));
    }
    let result = async {
        let revision = stores
            .workspace
            .create_definition_revision(&member, &app, &admitted)
            .await?;
        let published = stores
            .control
            .publish(&member, &app, &revision.revision, &expected.policy)
            .await?;
        let storage::PublishResult::Published(published) = published else {
            return Ok(None);
        };
        if !stores
            .workspace
            .adopt_presentation(&member, &app, &work, &expected, &published.publication_id)
            .await?
        {
            return Ok(None);
        }
        stores
            .workspace
            .work_presentation(&member, &app, &work)
            .await
            .map(Some)
    }
    .await;
    match result {
        Ok(Some(value)) => document(descriptor(&value)),
        Ok(None) => http::problem(StatusCode::CONFLICT, "version_conflict"),
        Err(Error::Denied) => http::not_found(),
        Err(_) => http::unavailable(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn guest_projection_drops_forms_actions_and_sections_without_inventing_targets() {
        let value = json!({"version":1,"description":"Safe text","sections":[{"id":"data","components":["ledger"]},{"id":"edit","components":["add"]}],"actions":[{"id":"create","label":"Add","behavior":"dialog","target":"add"},{"id":"browse","label":"Browse","behavior":"navigate","target":"ledger"}],"theme":{"mode":"dark","accent":"violet","density":"compact","font":"mono"}});
        let projected = project(Some(&value), &BTreeSet::from(["ledger".into()]));
        let json: Value = serde_json::from_str(&projected.json).unwrap();
        assert_eq!(projected.actions.len(), 1);
        assert_eq!(projected.actions[0].target, "ledger");
        assert_eq!(json["sections"].as_array().unwrap().len(), 1);
        assert_eq!(projected.font, "mono");
        assert_eq!(value["actions"].as_array().unwrap().len(), 2);
    }
    /// Every component ID a projected presentation names, wherever it is.
    fn named(projected: &PresentationProps) -> BTreeSet<String> {
        let json: Value = serde_json::from_str(&projected.json).unwrap();
        let mut ids = BTreeSet::new();
        for section in json["sections"].as_array().into_iter().flatten() {
            for id in section["components"].as_array().unwrap() {
                ids.insert(id.as_str().unwrap().to_owned());
            }
        }
        for action in json["actions"].as_array().into_iter().flatten() {
            ids.insert(action["target"].as_str().unwrap().to_owned());
        }
        for id in json["hidden"].as_array().into_iter().flatten() {
            ids.insert(id.as_str().unwrap().to_owned());
        }
        for action in &projected.actions {
            ids.insert(action.target.clone());
        }
        ids
    }
    /// A design over five views; `hidden` names two of them.
    fn design(hidden: Option<Value>) -> Value {
        let mut value = json!({"version":1,"description":"Safe text","sections":[{"id":"top","title":"Top","components":["total","count"]},{"id":"history","components":["ledger","notes"]}],"actions":[{"id":"create","label":"Add","behavior":"dialog","target":"add"},{"id":"browse","label":"Browse","behavior":"navigate","target":"ledger"}],"theme":{"mode":"dark","accent":"violet","density":"compact"}});
        if let Some(hidden) = hidden {
            value["hidden"] = hidden;
        }
        value
    }
    const VIEWS: [&str; 5] = ["add", "count", "ledger", "notes", "total"];
    #[test]
    fn published_hiding_never_widens_what_any_response_releases() {
        // APP-170: for every set of components a response could release (a
        // member, a read-only member without forms, a guest with a narrower
        // share, a revoked recipient with none) the design with `hidden`
        // names a subset of what the same design names without it, and never
        // a component outside the released set.
        let shown = design(None);
        let hiding = design(Some(json!(["count", "notes"])));
        for mask in 0u32..(1 << VIEWS.len()) {
            let allowed: BTreeSet<String> = VIEWS
                .iter()
                .enumerate()
                .filter(|(bit, _)| mask & (1 << bit) != 0)
                .map(|(_, id)| (*id).to_owned())
                .collect();
            let without = project(Some(&shown), &allowed);
            let with = project(Some(&hiding), &allowed);
            let hidden = published_hidden(Some(&hiding), &allowed);
            assert!(named(&without).is_subset(&allowed), "{allowed:?}");
            assert!(named(&with).is_subset(&allowed), "{allowed:?}");
            // What is shown with hiding is what was shown without it, less the
            // hidden views: nothing appears because something else is hidden.
            let json: Value = serde_json::from_str(&with.json).unwrap();
            let mut visible = named(&with);
            for id in &hidden {
                visible.remove(id);
            }
            let mut expected = named(&without);
            expected.retain(|id| !hidden.contains(id));
            assert_eq!(visible, expected, "{allowed:?}");
            // The hidden list is the released hidden views and nothing more.
            let listed: Vec<&str> = json["hidden"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|id| id.as_str().unwrap())
                .collect();
            assert_eq!(
                listed,
                hidden.iter().map(String::as_str).collect::<Vec<_>>()
            );
            assert!(hidden.iter().all(|id| allowed.contains(id)), "{allowed:?}");
            assert_eq!(json.get("hidden").is_some(), !hidden.is_empty());
            // No hidden view keeps a section slot or a button.
            for section in json["sections"].as_array().into_iter().flatten() {
                let ids = section["components"].as_array().unwrap();
                assert!(!ids.is_empty());
                assert!(ids
                    .iter()
                    .all(|id| !hidden.contains(&id.as_str().unwrap().to_owned())));
            }
            assert!(with
                .actions
                .iter()
                .all(|action| !hidden.contains(&action.target)));
            // Theme and text are the design's, whatever is hidden.
            assert_eq!(
                (&with.mode, &with.accent, &with.description),
                (&without.mode, &without.accent, &without.description)
            );
        }
    }
    #[test]
    fn a_guest_never_learns_of_a_hidden_component_outside_its_share() {
        // The shared page releases no form and only the shared views. A hidden
        // form and a hidden unshared view are not named to the guest.
        let mut value = design(Some(json!(["add", "notes"])));
        value["actions"] =
            json!([{"id":"browse","label":"Browse","behavior":"navigate","target":"ledger"}]);
        value["sections"][1]["components"] = json!(["ledger", "notes", "add"]);
        let guest = BTreeSet::from(["ledger".to_owned(), "total".to_owned()]);
        let projected = project(Some(&value), &guest);
        assert!(!projected.json.contains("\"add\""));
        assert!(!projected.json.contains("notes"));
        assert!(!projected.json.contains("hidden"));
        assert_eq!(
            named(&projected),
            BTreeSet::from(["ledger".to_owned(), "total".to_owned()])
        );
        // The member who may write sees the same design with both left out of view.
        let member: BTreeSet<String> = VIEWS.iter().map(|id| (*id).to_owned()).collect();
        let projected = project(Some(&value), &member);
        let json: Value = serde_json::from_str(&projected.json).unwrap();
        assert_eq!(json["hidden"], json!(["add", "notes"]));
        assert_eq!(json["sections"][1]["components"], json!(["ledger"]));
    }
    /// A saved work over the five views of `design`; `add` is its form.
    fn outline(presentation: Value, can_write: bool) -> crate::storage::WorkOutline {
        crate::storage::WorkOutline {
            presentation: Some(presentation),
            title: "Ledger".into(),
            description: String::new(),
            views: Vec::new(),
            parts: VIEWS
                .iter()
                .enumerate()
                .map(|(row, id)| crate::storage::WorkPart {
                    id: (*id).into(),
                    title: (*id).into(),
                    kind: if *id == "add" { "form" } else { "summary" }.into(),
                    row: row as u32,
                    width: 12,
                    ..Default::default()
                })
                .collect(),
            can_window: false,
            can_destination: false,
            definition_digest: String::new(),
            collections: Vec::new(),
            can_write,
            sample_data: false,
            query_inputs: Default::default(),
        }
    }
    fn document(projected: &PresentationProps) -> Value {
        serde_json::from_str(&projected.json).unwrap()
    }
    #[test]
    fn the_member_page_applies_a_hidden_design_to_what_it_releases() {
        // The member page's own caller (`query::page::props`), not `project`
        // alone: it decides the release (a form only for a member who may
        // write) and the design is applied to that.
        use crate::query::page;
        let page = |can_write| {
            page::props(
                &outline(design(Some(json!(["count", "notes"]))), can_write),
                "/w/a/w".into(),
                "Q".repeat(43),
                &page::FormValues::default(),
                false,
                Vec::new(),
                page::WorkChrome::default(),
            )
            .presentation
        };
        let writer = document(&page(true));
        assert_eq!(writer["hidden"], json!(["count", "notes"]));
        assert_eq!(
            writer["sections"],
            json!([{"id":"top","title":"Top","components":["total"]},{"id":"history","components":["ledger"]}])
        );
        assert_eq!(writer["actions"].as_array().unwrap().len(), 2);
        // A member who may not write receives no form: its button goes, and
        // the hidden components stay out of the sections as for the writer.
        let reader = page(false);
        assert!(!reader.json.contains("\"add\""));
        assert_eq!(
            reader
                .actions
                .iter()
                .map(|action| action.target.as_str())
                .collect::<Vec<_>>(),
            ["ledger"]
        );
        let reader = document(&reader);
        assert_eq!(reader["hidden"], writer["hidden"]);
        assert_eq!(reader["sections"], writer["sections"]);
    }
    #[test]
    fn the_shared_page_names_no_hidden_component_outside_its_share() {
        // The shared page's own caller (`sharing::live::shared_presentation`)
        // with a design that hides one shared and one unshared component.
        let outline = outline(design(Some(json!(["count", "notes"]))), true);
        let share = |views: &[&str]| {
            let views: Vec<String> = views.iter().map(|id| (*id).to_owned()).collect();
            crate::sharing::live::shared_presentation(&outline, &views)
        };
        // The share holds the list, one hidden summary and (wrongly) the form.
        let guest = share(&["add", "count", "ledger"]);
        for outside in ["notes", "total", "\"add\""] {
            assert!(!guest.json.contains(outside), "{outside}: {}", guest.json);
        }
        let json = document(&guest);
        // Only the released hidden ID is named, and it is in no section or button.
        assert_eq!(json["hidden"], json!(["count"]));
        assert_eq!(
            json["sections"],
            json!([{"id":"history","components":["ledger"]}])
        );
        assert_eq!(
            guest
                .actions
                .iter()
                .map(|action| action.target.as_str())
                .collect::<Vec<_>>(),
            ["ledger"]
        );
        assert_eq!(
            named(&guest),
            BTreeSet::from(["count".to_owned(), "ledger".to_owned()])
        );
        // A share without the hidden summary does not learn that it exists.
        let narrower = share(&["ledger"]);
        assert!(!narrower.json.contains("hidden") && !narrower.json.contains("count"));
        assert_eq!(named(&narrower), BTreeSet::from(["ledger".to_owned()]));
    }
    #[test]
    fn a_design_without_hidden_projects_as_it_did_before_the_edition() {
        // Old-version compatibility: an earlier design has no `hidden`, and its
        // projection carries no such member and is otherwise untouched.
        let value = design(None);
        let member: BTreeSet<String> = VIEWS.iter().map(|id| (*id).to_owned()).collect();
        let projected = project(Some(&value), &member);
        assert_eq!(
            serde_json::from_str::<Value>(&projected.json).unwrap(),
            value
        );
        assert!(published_hidden(Some(&value), &member).is_empty());
        assert!(published_hidden(None, &member).is_empty());
        assert_eq!(project(None, &member), PresentationProps::default());
    }
    #[test]
    fn edit_body_is_closed_and_has_exact_work_premises() {
        let mut v = json!({"expected_publication_id":"00000000-0000-4000-8000-000000000001","expected_definition_digest":format!("sha256:{}","a".repeat(64)),"expected_work_version":1,"presentation":{"version":1}});
        assert!(edit_body(&serde_json::to_vec(&v).unwrap()).is_some());
        v["owner"] = json!("me");
        assert!(edit_body(&serde_json::to_vec(&v).unwrap()).is_none());
    }

    // The tests below are the focused checks of the 2026-12-03 composed-app
    // closure (APP-155 box 2, APP-156 boxes 2, 3 and 7, APP-157 boxes 2 and 5).
    // They run the real admission and the real projection over the catalog's
    // templates; nothing here is a fixture of one app.
    const ORG: &str = "00000000-0000-4000-8000-000000000001";
    const APP: &str = "00000000-0000-4000-8000-000000000011";
    fn template(id: &str) -> Value {
        crate::composer::templates::find(id).unwrap().content()
    }
    fn admits(content: &Value) -> bool {
        crate::composer::plan::admit(content, ORG, APP).is_ok()
    }
    fn stored(content: &Value) -> Value {
        let admitted = crate::composer::plan::admit(content, ORG, APP).unwrap();
        crate::admission::decode(&admitted.canonical).unwrap()
    }
    fn with(content: &Value, pointer: &str, value: Value) -> Value {
        let mut changed = content.clone();
        *changed.pointer_mut(pointer).unwrap() = value;
        changed
    }
    fn view_ids(content: &Value) -> BTreeSet<String> {
        content["views"]
            .as_array()
            .unwrap()
            .iter()
            .map(|view| view["id"].as_str().unwrap().to_owned())
            .collect()
    }
    fn action(id: &str, label: &str, behavior: &str, target: &str) -> Value {
        json!({"id": id, "label": label, "behavior": behavior, "target": target})
    }

    #[test]
    fn presentation_admission_refuses_unknown_versions_keys_tokens_and_excess_as_a_whole() {
        let dining = template("dining-tracker");
        assert!(admits(&dining));
        // An unknown version, a raw style, a URL or an unlisted token in a
        // closed slot refuses the whole definition.
        for (pointer, value) in [
            ("/presentation/version", json!(2)),
            ("/presentation/version", json!("1")),
            ("/presentation/theme/mode", json!("sepia")),
            ("/presentation/theme/accent", json!("#00ff00")),
            (
                "/presentation/theme/accent",
                json!("url(https://example.invalid/a.css)"),
            ),
            ("/presentation/theme/density", json!("12px")),
            (
                "/presentation/theme/font",
                json!("https://fonts.example.invalid/a.woff2"),
            ),
            ("/presentation/theme", json!("body{display:none}")),
            ("/presentation/description", json!({"html": "<b>x</b>"})),
            (
                "/presentation/actions/0/behavior",
                json!("javascript:alert(1)"),
            ),
            (
                "/presentation/actions/0/target",
                json!("https://example.invalid/add"),
            ),
            (
                "/presentation/actions/0/target",
                json!("11111111-1111-4111-8111-111111111111/add"),
            ),
        ] {
            assert!(
                !admits(&with(&dining, pointer, value.clone())),
                "accepted {pointer} = {value}"
            );
        }
        // An unknown key at any level refuses, whatever it is called.
        for (pointer, key) in [
            ("/presentation", "css"),
            ("/presentation", "renderer_version"),
            ("/presentation/theme", "background"),
            ("/presentation/sections/0", "style"),
            ("/presentation/actions/0", "url"),
            ("/presentation/actions/0", "command_id"),
            ("/presentation/actions/0", "work_id"),
        ] {
            let mut changed = dining.clone();
            changed.pointer_mut(pointer).unwrap()[key] = json!("x");
            assert!(!admits(&changed), "accepted unknown key {pointer}/{key}");
        }
        let mut unversioned = dining.clone();
        unversioned["presentation"]
            .as_object_mut()
            .unwrap()
            .remove("version");
        assert!(!admits(&unversioned));
        // Text bounds count characters: the bound admits, one more refuses.
        for (pointer, bound) in [
            ("/presentation/description", 1000),
            ("/presentation/actions/0/label", 80),
            ("/presentation/sections/1/title", 120),
        ] {
            assert!(
                admits(&with(&dining, pointer, json!("é".repeat(bound)))),
                "{pointer} at its bound"
            );
            assert!(
                !admits(&with(&dining, pointer, json!("é".repeat(bound + 1)))),
                "{pointer} over its bound"
            );
        }
        // Eight actions admit and a ninth refuses; every one is otherwise valid.
        let views = view_ids(&dining);
        let placed: Vec<String> = dining["presentation"]["sections"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|section| section["components"].as_array().unwrap())
            .map(|id| id.as_str().unwrap().to_owned())
            .collect();
        let mut candidates: Vec<Value> = views
            .iter()
            .enumerate()
            .map(|(i, target)| action(&format!("open_{i}"), "Open", "dialog", target))
            .collect();
        candidates.extend(
            placed
                .iter()
                .enumerate()
                .map(|(i, target)| action(&format!("go_{i}"), "Go", "navigate", target)),
        );
        assert!(candidates.len() >= 9);
        assert!(admits(&with(
            &dining,
            "/presentation/actions",
            json!(candidates[..8])
        )));
        assert!(!admits(&with(
            &dining,
            "/presentation/actions",
            json!(candidates[..9])
        )));
        // Two actions under two ids admit; the same two under one id refuse,
        // and so do two actions of one behavior on one target.
        let pair = |first: &str, second: &str| {
            json!([
                action(first, "Add", "dialog", "add"),
                action(second, "Guide", "navigate", "guide")
            ])
        };
        assert!(admits(&with(
            &dining,
            "/presentation/actions",
            pair("a", "b")
        )));
        assert!(!admits(&with(
            &dining,
            "/presentation/actions",
            pair("a", "a")
        )));
        assert!(!admits(&with(
            &dining,
            "/presentation/actions",
            json!([
                action("a", "Add", "dialog", "add"),
                action("b", "Add again", "dialog", "add")
            ])
        )));
        // Two sections may not share an id.
        let sections = |first: &str, second: &str| {
            json!([
                {"id": first, "components": ["guide", "total", "budget"]},
                {"id": second, "components": ["monthly", "restaurants", "ledger"]}
            ])
        };
        assert!(admits(&with(
            &dining,
            "/presentation/sections",
            sections("a", "b")
        )));
        assert!(!admits(&with(
            &dining,
            "/presentation/sections",
            sections("a", "a")
        )));
        // Markup in a text slot is admitted as text and stays one string.
        let hostile = "<script>alert(1)</script><style>*{display:none}</style>";
        let kept = stored(&with(&dining, "/presentation/description", json!(hostile)));
        assert_eq!(
            project(kept.get("presentation"), &views).description,
            hostile
        );
    }

    #[test]
    fn a_definition_without_presentation_admits_and_keeps_every_part_in_the_default_rendering() {
        for template in crate::composer::templates::CATALOG {
            let mut content = template.content();
            content.as_object_mut().unwrap().remove("presentation");
            let kept = stored(&content);
            assert!(kept.get("presentation").is_none(), "{}", template.id);
            // The fallback is the admitted layout, and it names every view.
            let laid: BTreeSet<String> = kept["default_layout"]
                .as_array()
                .unwrap()
                .iter()
                .map(|slot| slot["view_id"].as_str().unwrap().to_owned())
                .collect();
            assert_eq!(laid, view_ids(&kept), "{}", template.id);
            let props = project(kept.get("presentation"), &view_ids(&kept));
            assert_eq!(props, PresentationProps::default(), "{}", template.id);
            assert!(props.actions.is_empty() && !props.has_description);
            assert_eq!(
                (
                    props.mode.as_str(),
                    props.accent.as_str(),
                    props.density.as_str(),
                    props.font.as_str(),
                    props.json.as_str()
                ),
                ("default", "default", "default", "default", "{}")
            );
        }
    }

    #[test]
    fn two_unrelated_apps_take_relabelled_and_retargeted_actions_through_one_path() {
        for (id, label) in [
            ("dining-tracker", "Log a meal"),
            ("equipment-requests", "Ask for a laptop"),
        ] {
            let mut content = template(id);
            content["presentation"]["actions"] = json!([
                action("open_form", label, "dialog", "add"),
                action("read_guide", "How this works", "navigate", "guide")
            ]);
            let kept = stored(&content);
            assert_eq!(stored(&kept), kept, "{id} round trip");
            let all = view_ids(&kept);
            let props =
                |id: &str, label: &str, behavior: &str, target: &str| PresentationActionProps {
                    id: id.into(),
                    label: label.into(),
                    behavior: behavior.into(),
                    target: target.into(),
                };
            assert_eq!(
                project(kept.get("presentation"), &all).actions,
                vec![
                    props("open_form", label, "dialog", "add"),
                    props("read_guide", "How this works", "navigate", "guide")
                ],
                "{id}"
            );
            // A reader who is not released the form keeps only read navigation;
            // the form's action leaves no label, id or target behind.
            let mut readable = all.clone();
            readable.remove("add");
            let reader = project(kept.get("presentation"), &readable);
            assert_eq!(
                reader.actions,
                vec![props("read_guide", "How this works", "navigate", "guide")],
                "{id}"
            );
            assert!(
                !reader.json.contains("open_form") && !reader.json.contains(label),
                "{id}"
            );
            // Each button is relabelled and retargeted on its own: the two
            // swap targets here, and each keeps its id.
            content["presentation"]["actions"] = json!([
                action("open_form", "Read the guide", "dialog", "guide"),
                action("read_guide", "Add one", "dialog", "add")
            ]);
            let retargeted = stored(&content);
            assert_eq!(
                project(retargeted.get("presentation"), &all).actions,
                vec![
                    props("open_form", "Read the guide", "dialog", "guide"),
                    props("read_guide", "Add one", "dialog", "add")
                ],
                "{id}"
            );
        }
    }

    #[test]
    fn appearance_tokens_change_no_action_section_or_data_content() {
        let base = template("dining-tracker");
        let admitted = stored(&base);
        let all = view_ids(&admitted);
        let mut guest = all.clone();
        guest.remove("add");
        let data = |mut value: Value| {
            value.as_object_mut().unwrap().remove("presentation");
            value
        };
        // Everything a projection carries apart from the four tokens.
        let rest = |props: &PresentationProps| {
            let mut json: Value = serde_json::from_str(&props.json).unwrap();
            json.as_object_mut().unwrap().remove("theme");
            (props.actions.clone(), props.description.clone(), json)
        };
        let member_rest = rest(&project(admitted.get("presentation"), &all));
        let guest_rest = rest(&project(admitted.get("presentation"), &guest));
        assert_eq!(member_rest.0.len(), 1);
        assert!(guest_rest.0.is_empty());
        let mut combinations = 0;
        for mode in ["default", "light", "dark"] {
            for accent in [
                "default", "green", "crimson", "amber", "cyan", "violet", "rose", "ice", "slate",
            ] {
                for density in ["default", "compact", "comfortable", "spacious"] {
                    for font in [None, Some("default"), Some("mono")] {
                        let mut theme = json!({"mode": mode, "accent": accent, "density": density});
                        if let Some(font) = font {
                            theme["font"] = json!(font);
                        }
                        let kept = stored(&with(&base, "/presentation/theme", theme));
                        assert_eq!(data(kept.clone()), data(admitted.clone()));
                        let member = project(kept.get("presentation"), &all);
                        assert_eq!(
                            (
                                member.mode.as_str(),
                                member.accent.as_str(),
                                member.density.as_str(),
                                member.font.as_str()
                            ),
                            (mode, accent, density, font.unwrap_or("default"))
                        );
                        assert_eq!(rest(&member), member_rest);
                        let reader = project(kept.get("presentation"), &guest);
                        assert_eq!(rest(&reader), guest_rest);
                        let nobody = project(kept.get("presentation"), &BTreeSet::new());
                        let json: Value = serde_json::from_str(&nobody.json).unwrap();
                        assert!(nobody.actions.is_empty());
                        assert_eq!(json["sections"], json!([]));
                        assert_eq!(json["actions"], json!([]));
                        combinations += 1;
                    }
                }
            }
        }
        // 324 theme objects: 216 distinct token combinations (3 modes, 9
        // accents, 4 densities, 2 fonts), each also run with the font left out.
        assert_eq!(combinations, 3 * 9 * 4 * 3);
    }
}
