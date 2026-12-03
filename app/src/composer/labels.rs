//! APP-121 naming: the label route and the effective names every surface
//! reads (`GET /v1/commands`, MCP `forma_list_apps`, the confirm card's
//! draft title, Slack's card).
//!
//! `POST /v1/apps/{app}/labels` changes one label:
//!
//! - `{"scope":"organization","card":"","name","address","description"}`:
//!   the app's display name, address (`/team-spend`) and description; with
//!   a `card` (`ledger`), that card's display name and description. The
//!   app's owner or an admin only (`Workspace::label_app`); audited
//!   `app.labeled`. There are no editable organization aliases: the only
//!   names beyond the address are system-managed, the catalog's built-in
//!   aliases (`/expense`) and the addresses kept when an owner renames one.
//! - `{"scope":"personal","card","name","aliases"}`: the member's own name
//!   for a card and own shortcuts (`/exp`, `/q3`), on an app they can open
//!   (`Workspace::label_mine`); audited `app.aliased`.
//!
//! Every key but `scope` is optional: an absent key keeps the stored value,
//! `null` or `""` clears it, so the catalog's name shows again. Names are
//! case-insensitive (lowercased) addresses `[a-z][a-z0-9-]{1,31}`. A new
//! organization address (and so a kept one) never takes any name another
//! app answers to: its catalog address or aliases (hidden or not; catalog
//! names always stay with their app), another label's current or kept
//! address, a saved work's `/name`, or a verb or verb alias ([`VERBS`]); an
//! app's display name is never another app's name or display title. Only a
//! library app or an app shared beyond its owner gets an address. Renaming
//! an address keeps the old one (`kept`). A personal shortcut takes none of
//! those either, and one an organization name later takes is dropped when
//! read (the organization's address wins). A label names only a card the
//! app has.
//!
//! Namespaced addresses (APP-121, like `/plugin:skill`): `app:<name>` always
//! names an app (its address, an alias or the member's own shortcut), never
//! by title and never a verb, so it is never ambiguous; `GET /v1/commands`
//! carries each app's full form (`namespaced`) and MCP `app_hint` accepts
//! it ([`pick_listed`]).
//!
//! Refusals: the uniform 404 for no session, an app of another organization,
//! an app the member cannot open and (organization scope) a member who is
//! neither its owner nor an admin; 403 `cross_site`; 413; 422
//! `invalid_label` (also: no such card), `invalid_name`, `verb_name`,
//! `name_taken`, `not_shared` (an address for a private app) or
//! `too_many_labels`; 503.
use crate::{
    auth::{csrf, Auth},
    http::{self, UniformPath},
    storage::{
        self, address_shaped, card_shaped, label_description, label_name, shortcut_shaped, Error,
        LabelChange, Labeled, Labels, NameRules,
    },
};
use axum::{
    extract::{Request, State},
    http::{header, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Router,
};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};

pub const LABELS_PATH: &str = "/v1/apps/{app}/labels";
const BODY_LIMIT: usize = 4096;

/// The canvas verbs and every alias the canvas registers for one
/// (`command-registry.ts` and the modules that register verbs: the
/// seventeen with APP-122's `/shape` and `/ask` and APP-123's `/forma`, the widget verbs, `agents.ts`,
/// `controls.ts`, `notes.ts`, `unite.ts`, `slash.ts`, `box-api.ts`
/// `FOLDER_ALIASES`) and the reserved list names: no address, alias or
/// shortcut may take one. `app/admin/test` checks this list against the
/// canvas's registrations.
pub const VERBS: &[&str] = &[
    "app",
    "card",
    "widget",
    "arrange",
    "unite",
    "split",
    "focus",
    "forma",
    "folder",
    "rename",
    "alias",
    "shape",
    "ask",
    "apps",
    "commands",
    "shortcuts",
    "agent",
    "weather",
    "calculator",
    "clock",
    "note",
    "help",
    "new",
    "agents",
    "mcp",
    "keys",
    "notes",
    "break",
    "fan",
    "storage",
    "box",
    "boxes",
    "folders",
];

pub fn router(auth: Arc<Auth>) -> Router {
    Router::new()
        .route(LABELS_PATH, post(label))
        .route(
            "/v1/work/{app}/{work}/label",
            get(work_label).post(set_work_label),
        )
        .with_state(auth)
}

fn work_label_json(label: &storage::WorkLabel) -> Value {
    json!({"name":label.name,"version":label.version,"can_name":label.can_name,"scope":"work"})
}

async fn work_label(
    State(auth): State<Arc<Auth>>,
    UniformPath((app, work)): UniformPath<(String, String)>,
    request: Request,
) -> Response {
    if request.uri().query().is_some()
        || !storage::valid_identifier(&app)
        || !storage::valid_identifier(&work)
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
    match stores.workspace.work_label(&member, &app, &work).await {
        Ok(label) => {
            let mut body = work_label_json(&label);
            body["scope"] = json!(if super::matcher::seeded_work(&work) {
                "library"
            } else {
                "work"
            });
            document(StatusCode::OK, &body)
        }
        Err(Error::Denied) => http::not_found(),
        Err(_) => http::unavailable(),
    }
}

fn work_label_body(bytes: &[u8]) -> Option<(Option<String>, i64)> {
    let value = crate::admission::decode(bytes).ok()?;
    let body = value.as_object()?;
    if body.len() != 2 {
        return None;
    }
    let name = match body.get("name")? {
        Value::Null => None,
        Value::String(text) => label_name(text)?,
        _ => return None,
    };
    let version = body.get("expected_version")?.as_i64()?;
    (0..9_007_199_254_740_991)
        .contains(&version)
        .then_some((name, version))
}

async fn set_work_label(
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
    {
        return http::not_found();
    }
    if super::matcher::seeded_work(&work) {
        return http::not_found();
    }
    let (_, member) = match crate::sharing::session(&auth, &parts.headers).await {
        Ok(found) => found,
        Err(refused) => return refused,
    };
    // ADR-021 (APP-226): a work's name is a write.
    if !member.can(crate::storage::Capability::Write) {
        return http::viewer_read_only();
    }
    if let Err(retry) = auth
        .limits
        .admit_member_write(member.organization(), member.principal())
    {
        return http::too_many_requests(retry);
    }
    let Some(stores) = &auth.stores else {
        return http::not_found();
    };
    let Some(bytes) = http::bounded(body, BODY_LIMIT).await else {
        return http::payload_too_large();
    };
    let Some((name, version)) = work_label_body(&bytes) else {
        return http::problem(StatusCode::UNPROCESSABLE_ENTITY, "invalid_label");
    };
    match stores
        .workspace
        .label_work(&member, &app, &work, name.as_deref(), version)
        .await
    {
        Ok(storage::WorkLabelResult::Saved(label)) => document(
            StatusCode::OK,
            &json!({"saved":true,"label":work_label_json(&label)}),
        ),
        Ok(storage::WorkLabelResult::Unchanged(label)) => document(
            StatusCode::OK,
            &json!({"saved":false,"label":work_label_json(&label)}),
        ),
        Ok(storage::WorkLabelResult::Conflict) => {
            http::problem(StatusCode::CONFLICT, "version_conflict")
        }
        Err(Error::Denied) => http::not_found(),
        Err(_) => http::unavailable(),
    }
}

/// One library app's catalog names: its address, then its aliases, and
/// its display title (the sidecar's `command.title`, else its title).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CatalogNames {
    pub names: Vec<String>,
    pub title: String,
}

/// Every library app's catalog names, by app id.
pub fn catalog_names() -> &'static BTreeMap<String, CatalogNames> {
    static NAMES: OnceLock<BTreeMap<String, CatalogNames>> = OnceLock::new();
    NAMES.get_or_init(|| {
        storage::library_sidecar()
            .unwrap_or_default()
            .iter()
            .filter_map(|entry| {
                let app = entry.get("app_id")?.as_str()?.to_owned();
                let command = entry.get("command")?;
                let mut names = vec![command.get("slug")?.as_str()?.to_owned()];
                names.extend(
                    command
                        .get("aliases")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .map(str::to_owned),
                );
                let title = command
                    .get("title")
                    .or_else(|| entry.get("title"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                Some((app, CatalogNames { names, title }))
            })
            .collect()
    })
}

/// The rules a label write of `app` is judged by: its own catalog names
/// (kept forever), every name and display title of every other catalog
/// app, the verbs, and whether `app` is a library app.
pub fn rules_for(app: &str) -> NameRules {
    let catalog = catalog_names();
    let others = || catalog.iter().filter(|(id, _)| id.as_str() != app);
    NameRules {
        own: catalog
            .get(app)
            .map(|entry| entry.names.clone())
            .unwrap_or_default(),
        others: others()
            .flat_map(|(_, entry)| entry.names.iter().cloned())
            .collect(),
        titles: others()
            .map(|(_, entry)| entry.title.to_lowercase())
            .filter(|title| !title.is_empty())
            .collect(),
        verbs: VERBS.iter().map(|verb| (*verb).to_owned()).collect(),
        library: catalog.contains_key(app),
    }
}

/// One card's labels as one member sees them.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CardNaming {
    pub card: String,
    pub name: Option<String>,
    pub description: Option<String>,
    pub my_name: Option<String>,
    pub mine: Vec<String>,
}

/// One app's labels as one member sees them; `None` fields fall back to the catalog.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Naming {
    pub name: Option<String>,
    pub description: Option<String>,
    pub address: Option<String>,
    /// The addresses kept when the app's address was renamed (system-managed).
    pub kept: Vec<String>,
    /// The member's own shortcuts that no organization name takes.
    pub mine: Vec<String>,
    pub cards: Vec<CardNaming>,
    pub can_label: bool,
}

/// Every organization name: the catalog's and the labels' current and kept addresses.
fn organization_names(labels: &Labels) -> BTreeSet<String> {
    catalog_names()
        .values()
        .flat_map(|entry| entry.names.iter())
        .cloned()
        .chain(
            labels
                .organization
                .iter()
                .flat_map(|l| l.address.iter().chain(&l.kept).cloned()),
        )
        .collect()
}

/// `app`'s naming for this member (module notes).
pub fn naming(labels: &Labels, app: &str) -> Naming {
    let taken = organization_names(labels);
    let free = |list: &[String]| -> Vec<String> {
        list.iter()
            .filter(|alias| !taken.contains(*alias))
            .cloned()
            .collect()
    };
    let mut naming = Naming {
        can_label: labels.labelable.contains(app),
        ..Naming::default()
    };
    for label in labels.organization.iter().filter(|l| l.app == app) {
        if label.card.is_empty() {
            naming.name = label.name.clone();
            naming.description = label.description.clone();
            naming.address = label.address.clone();
            naming.kept = label.kept.clone();
        } else {
            naming.cards.push(CardNaming {
                card: label.card.clone(),
                name: label.name.clone(),
                description: label.description.clone(),
                ..CardNaming::default()
            });
        }
    }
    for mine in labels.mine.iter().filter(|l| l.app == app) {
        if mine.card.is_empty() {
            naming.mine = free(&mine.aliases);
            continue;
        }
        let at = match naming.cards.iter().position(|c| c.card == mine.card) {
            Some(at) => at,
            None => {
                naming.cards.push(CardNaming {
                    card: mine.card.clone(),
                    ..CardNaming::default()
                });
                naming.cards.len() - 1
            }
        };
        naming.cards[at].my_name = mine.name.clone();
        naming.cards[at].mine = free(&mine.aliases);
    }
    naming.cards.sort_by(|a, b| a.card.cmp(&b.card));
    naming
}

/// The address, aliases (catalog, kept addresses, then the member's own) and
/// title an app is shown with, from its catalog slug, aliases and title.
pub fn effective(
    naming: &Naming,
    slug: &str,
    aliases: &[String],
    title: &str,
) -> (String, Vec<String>, String) {
    let address = naming.address.clone().unwrap_or_else(|| slug.to_owned());
    let mut seen = BTreeSet::from([address.clone()]);
    let all = std::iter::once(slug.to_owned())
        .chain(aliases.iter().cloned())
        .chain(naming.kept.iter().cloned())
        .chain(naming.mine.iter().cloned())
        .filter(|name| seen.insert(name.clone()))
        .collect();
    (
        address,
        all,
        naming.name.clone().unwrap_or_else(|| title.to_owned()),
    )
}

/// One app as a hint may name it: its id, address, aliases and display title.
pub struct Listed<'a> {
    pub app: &'a str,
    pub address: &'a str,
    pub aliases: &'a [String],
    pub title: &'a str,
}

/// The app a name or address names (`/team-spend`, `expense`, `Team spend`,
/// `app:expenses`), in passes: an exact address, then an alias, then a
/// display title only when exactly one app has it (case-insensitive). A
/// label's display name never wins over another app's address or alias.
/// The namespaced form `app:<name>` matches an address or alias only.
pub fn pick_listed(listed: &[Listed<'_>], hint: &str) -> Option<String> {
    let wanted = hint.trim().trim_start_matches('/').to_lowercase();
    let (wanted, namespaced) = match wanted.strip_prefix("app:") {
        Some(name) => (name.trim().to_owned(), true),
        None => (wanted, false),
    };
    if wanted.is_empty() {
        return None;
    }
    if let Some(app) = listed.iter().find(|app| app.address == wanted) {
        return Some(app.app.to_owned());
    }
    if let Some(app) = listed.iter().find(|app| app.aliases.contains(&wanted)) {
        return Some(app.app.to_owned());
    }
    if namespaced {
        return None;
    }
    let mut titled = listed
        .iter()
        .filter(|app| app.title.to_lowercase() == wanted);
    match (titled.next(), titled.next()) {
        (Some(app), None) => Some(app.app.to_owned()),
        _ => None,
    }
}

/// `naming` as the JSON the canvas reads beside a `GET /v1/commands` entry.
pub fn naming_json(naming: &Naming) -> Map<String, Value> {
    let mut map = Map::new();
    map.insert(
        "description".into(),
        json!(naming.description.clone().unwrap_or_default()),
    );
    map.insert("kept".into(), json!(naming.kept));
    map.insert("mine".into(), json!(naming.mine));
    map.insert("can_label".into(), json!(naming.can_label));
    map.insert(
        "cards".into(),
        Value::Array(
            naming
                .cards
                .iter()
                .map(|card| {
                    json!({
                        "card": card.card,
                        "name": card.name,
                        "description": card.description,
                        "my_name": card.my_name,
                        "mine": card.mine,
                    })
                })
                .collect(),
        ),
    );
    map
}

/// The display title of `app` for this member: the organization's label, else `fallback`.
pub async fn title_of(
    stores: &storage::Stores,
    member: &storage::TrustedRequest,
    app: &str,
    fallback: String,
) -> String {
    match stores.workspace.labels(member).await {
        Ok(labels) => naming(&labels, app).name.unwrap_or(fallback),
        Err(_) => fallback,
    }
}

/// The parsed request body (module notes); `None` is `invalid_label`.
#[derive(Debug, Default, Eq, PartialEq)]
pub struct Body {
    pub personal: bool,
    pub card: String,
    pub change: LabelChange,
}

fn optional_text(
    value: &Value,
    shape: fn(&str) -> Option<Option<String>>,
) -> Option<Option<String>> {
    match value {
        Value::Null => Some(None),
        Value::String(text) => shape(text),
        _ => None,
    }
}

/// A list of a member's shortcuts (`["/Exp", "e"]`), each shaped; `None` refuses all.
pub fn names(value: &Value) -> Option<Vec<String>> {
    match value {
        Value::Null => Some(Vec::new()),
        Value::Array(list) if list.len() <= storage::MAX_LABEL_ALIASES => list
            .iter()
            .map(|item| item.as_str().and_then(shortcut_shaped))
            .collect(),
        _ => None,
    }
}

/// Parses a label body. `Err(code)` names the 422 problem.
pub fn parse_body(bytes: &[u8]) -> Result<Body, &'static str> {
    let value: Value = serde_json::from_slice(bytes).map_err(|_| "invalid_label")?;
    let object = value.as_object().ok_or("invalid_label")?;
    let personal = match object.get("scope").and_then(Value::as_str) {
        Some("organization") => false,
        Some("personal") => true,
        _ => return Err("invalid_label"),
    };
    let card = match object.get("card") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(card)) if card_shaped(card) => card.clone(),
        _ => return Err("invalid_label"),
    };
    let allowed: &[&str] = match (personal, card.is_empty()) {
        (true, _) => &["scope", "card", "name", "aliases"],
        (false, true) => &["scope", "card", "name", "description", "address"],
        (false, false) => &["scope", "card", "name", "description"],
    };
    if object.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err("invalid_label");
    }
    let mut change = LabelChange::default();
    if let Some(name) = object.get("name") {
        change.name = Some(optional_text(name, label_name).ok_or("invalid_label")?);
    }
    if let Some(description) = object.get("description") {
        change.description =
            Some(optional_text(description, label_description).ok_or("invalid_label")?);
    }
    if let Some(address) = object.get("address") {
        change.address = Some(match address {
            Value::Null => None,
            Value::String(text) if text.trim().is_empty() => None,
            Value::String(text) => Some(address_shaped(text).ok_or("invalid_name")?),
            _ => return Err("invalid_label"),
        });
    }
    if let Some(aliases) = object.get("aliases") {
        change.aliases = Some(names(aliases).ok_or("invalid_name")?);
    }
    Ok(Body {
        personal,
        card,
        change,
    })
}

fn document(status: StatusCode, value: &Value) -> Response {
    match crate::admission::encode(value) {
        Ok(bytes) => {
            let mut response = (status, bytes).into_response();
            response.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            );
            http::secure(response.headers_mut());
            response
        }
        Err(_) => http::unavailable(),
    }
}

fn answer<T>(labeled: Result<Labeled<T>, Error>, view: impl Fn(&T) -> Value) -> Response {
    match labeled {
        Ok(Labeled::Saved(label)) => document(
            StatusCode::OK,
            &json!({"saved": true, "label": view(&label)}),
        ),
        Ok(Labeled::Unchanged(label)) => document(
            StatusCode::OK,
            &json!({"saved": false, "label": view(&label)}),
        ),
        Ok(Labeled::Refused(code)) => http::problem(StatusCode::UNPROCESSABLE_ENTITY, code),
        Err(Error::Denied) => http::not_found(),
        Err(_) => http::unavailable(),
    }
}

/// `POST /v1/apps/{app}/labels`.
async fn label(
    State(auth): State<Arc<Auth>>,
    UniformPath(app): UniformPath<String>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    if !csrf::same_origin(&parts.headers, auth.origin()) {
        return http::cross_site();
    }
    if !storage::valid_identifier(&app) || parts.uri.query().is_some() {
        return http::not_found();
    }
    let (_, member) = match crate::sharing::session(&auth, &parts.headers).await {
        Ok(found) => found,
        Err(refused) => return refused,
    };
    // ADR-021 (review MINOR-3): a label is a write; a viewer, the app's
    // demoted owner included, is refused before storage.
    if !member.can(crate::storage::Capability::Write) {
        return http::viewer_read_only();
    }
    if let Err(retry_after) = auth
        .limits
        .admit_member_write(member.organization(), member.principal())
    {
        return http::too_many_requests(retry_after);
    }
    let Some(stores) = &auth.stores else {
        return http::not_found();
    };
    let Some(bytes) = http::bounded(body, BODY_LIMIT).await else {
        return http::payload_too_large();
    };
    let body = match parse_body(&bytes) {
        Ok(body) => body,
        Err(code) => return http::problem(StatusCode::UNPROCESSABLE_ENTITY, code),
    };
    let rules = rules_for(&app);
    let response = if body.personal {
        let result = stores
            .workspace
            .label_mine(
                &member,
                &app,
                &body.card,
                body.change.name,
                body.change.aliases,
                &rules,
            )
            .await;
        answer(
            result,
            |label| json!({"app_id": label.app, "card": label.card, "name": label.name, "aliases": label.aliases}),
        )
    } else {
        let result = stores
            .workspace
            .label_app(&member, &app, &body.card, &body.change, &rules)
            .await;
        answer(
            result,
            |label| json!({"app_id": label.app, "card": label.card, "name": label.name, "description": label.description, "address": label.address, "kept": label.kept}),
        )
    };
    if response.status() == StatusCode::OK {
        tracing::info!(
            event = if body.personal {
                "app.aliased"
            } else {
                "app.labeled"
            },
            organization_id = member.organization(),
            principal_id = member.principal(),
            app_id = app,
            "label changed"
        );
    }
    response
}

#[cfg(test)]
mod tests {
    #[test]
    fn work_name_body_is_closed_bounded_and_optimistic() {
        assert_eq!(
            super::work_label_body(br#"{"name":"Team equipment","expected_version":0}"#),
            Some((Some("Team equipment".into()), 0))
        );
        assert_eq!(
            super::work_label_body(br#"{"name":null,"expected_version":4}"#),
            Some((None, 4))
        );
        for body in [
            br#"{"name":"A","expected_version":-1}"#.as_slice(),
            br#"{"name":"A","expected_version":0,"app_id":"x"}"#,
            br#"{"name":"A"}"#,
            br#"{"name":"A","name":"B","expected_version":0}"#,
            br#"{"name":"bad\u0000name","expected_version":0}"#,
        ] {
            assert!(super::work_label_body(body).is_none());
        }
    }
    use super::*;
    use crate::storage::{Label, MemberLabel};

    const EXPENSES: &str = "00000000-0000-4000-8000-000000001681";

    #[test]
    fn bodies_are_closed_and_shaped() {
        let body =
            parse_body(br#"{"scope":"organization","name":"Team spend","address":"/Team-Spend"}"#)
                .unwrap();
        assert!(!body.personal && body.card.is_empty());
        assert_eq!(body.change.name, Some(Some("Team spend".into())));
        assert_eq!(body.change.address, Some(Some("team-spend".into())));
        assert_eq!(
            body.change.description, None,
            "absent keys keep the stored value"
        );
        let card = parse_body(
            br#"{"scope":"organization","card":"total","name":"Q3 spend","description":null}"#,
        )
        .unwrap();
        assert_eq!(card.card, "total");
        assert_eq!(card.change.description, Some(None));
        // A card has no address; a personal label no description; no extra keys.
        for bad in [
            &br#"{"scope":"organization","card":"total","address":"q3"}"#[..],
            br#"{"scope":"personal","description":"x"}"#,
            br#"{"scope":"organization","name":"x","grants":["admin"]}"#,
            // No editable organization aliases (2026-10-31 decision).
            br#"{"scope":"organization","aliases":["team"]}"#,
            br#"{"scope":"everyone","name":"x"}"#,
            br#"{"scope":"organization","card":"Total"}"#,
            br#"{"scope":"organization","name":"a\u0007b"}"#,
        ] {
            assert_eq!(parse_body(bad).err(), Some("invalid_label"));
        }
        assert_eq!(
            parse_body(br#"{"scope":"personal","aliases":["/Exp","team spend"]}"#).err(),
            Some("invalid_name")
        );
        let mine = parse_body(br#"{"scope":"personal","aliases":["/EXP","e"]}"#).unwrap();
        assert_eq!(
            mine.change.aliases,
            Some(vec!["exp".to_owned(), "e".to_owned()])
        );
    }

    #[test]
    fn rules_know_the_catalog_and_the_verbs() {
        let rules = rules_for(EXPENSES);
        assert_eq!(
            rules.own[..2],
            ["expenses".to_owned(), "expense".to_owned()]
        );
        assert!(!rules.others.contains("expenses") && rules.others.contains("time-off"));
        // Every name another app answers to, its hidden aliases among them
        // (Vendor spend's /spend), stays with that app.
        for name in ["spend", "vendors", "vendor-spend-breakdown", "pto", "claim"] {
            assert_eq!(rules.others.contains(name), name != "claim", "{name}");
        }
        assert!(rules.titles.contains("time off") && !rules.titles.contains("expenses"));
        assert!(rules.library && !rules_for("00000000-0000-4000-8000-00000000e0a1").library);
        for verb in ["card", "app", "rename", "alias", "weather"] {
            assert!(rules.verbs.contains(verb), "{verb}");
        }
        // The canvas's verb aliases (review finding 4).
        for alias in [
            "agents", "mcp", "keys", "notes", "break", "fan", "storage", "box", "boxes", "folders",
        ] {
            assert!(VERBS.contains(&alias), "{alias}");
        }
    }

    #[test]
    fn a_hint_names_an_address_then_an_alias_then_one_title() {
        let none: Vec<String> = Vec::new();
        let expense_aliases = vec!["expenses".to_owned(), "expense".to_owned()];
        let vendor_aliases = vec!["spend".to_owned(), "vendors".to_owned()];
        let listed = [
            // Another app labeled "Expenses": its name never wins.
            Listed {
                app: "vendor",
                address: "vendor-spend-breakdown",
                aliases: &vendor_aliases,
                title: "Expenses",
            },
            Listed {
                app: "expenses",
                address: "team-spend",
                aliases: &expense_aliases,
                title: "Team spend",
            },
            Listed {
                app: "notes",
                address: "notes",
                aliases: &none,
                title: "Shared",
            },
            Listed {
                app: "other",
                address: "other",
                aliases: &none,
                title: "Shared",
            },
        ];
        assert_eq!(
            pick_listed(&listed, "/expenses").as_deref(),
            Some("expenses")
        );
        assert_eq!(
            pick_listed(&listed, "Expenses").as_deref(),
            Some("expenses")
        );
        assert_eq!(
            pick_listed(&listed, "/team-spend").as_deref(),
            Some("expenses")
        );
        assert_eq!(
            pick_listed(&listed, "team spend").as_deref(),
            Some("expenses")
        );
        assert_eq!(pick_listed(&listed, "spend").as_deref(), Some("vendor"));
        assert_eq!(
            pick_listed(&listed, "shared"),
            None,
            "two apps share the title"
        );
        assert_eq!(pick_listed(&listed, "  "), None);
        // The namespaced form names an address or alias, never a title.
        assert_eq!(
            pick_listed(&listed, "/app:expenses").as_deref(),
            Some("expenses")
        );
        assert_eq!(
            pick_listed(&listed, "app:team-spend").as_deref(),
            Some("expenses")
        );
        assert_eq!(pick_listed(&listed, "app:notes").as_deref(), Some("notes"));
        assert_eq!(pick_listed(&listed, "app:team spend"), None);
        assert_eq!(pick_listed(&listed, "app:"), None);
    }

    #[test]
    fn the_organization_address_wins_over_a_personal_alias() {
        let labels = Labels {
            organization: vec![
                Label {
                    app: EXPENSES.into(),
                    card: String::new(),
                    name: Some("Team spend".into()),
                    address: Some("team-spend".into()),
                    ..Label::default()
                },
                Label {
                    app: EXPENSES.into(),
                    card: "total".into(),
                    name: Some("Q3 spend".into()),
                    ..Label::default()
                },
            ],
            mine: vec![
                MemberLabel {
                    app: EXPENSES.into(),
                    card: String::new(),
                    name: None,
                    aliases: vec!["exp".into(), "team-spend".into(), "pto".into()],
                },
                MemberLabel {
                    app: EXPENSES.into(),
                    card: "total".into(),
                    name: None,
                    aliases: vec!["q3".into()],
                },
            ],
            labelable: BTreeSet::new(),
        };
        let naming = naming(&labels, EXPENSES);
        assert_eq!(
            naming.mine,
            ["exp"],
            "/team-spend and /pto are organization names"
        );
        assert!(!naming.can_label);
        assert_eq!(naming.cards[0].name.as_deref(), Some("Q3 spend"));
        assert_eq!(naming.cards[0].mine, ["q3"]);
        let (address, aliases, title) = effective(
            &naming,
            "expenses",
            &["expense".into(), "claim".into()],
            "Expenses",
        );
        assert_eq!(address, "team-spend");
        assert_eq!(aliases, ["expenses", "expense", "claim", "exp"]);
        assert_eq!(title, "Team spend");
        // Catalog names always stay with their app: Vendor spend keeps /spend.
        let vendor = super::naming(&labels, "00000000-0000-4000-8000-000000001081");
        let (_, kept, _) = effective(
            &vendor,
            "vendor-spend-breakdown",
            &["vendor-spend".into(), "spend".into()],
            "Vendor spend",
        );
        assert_eq!(kept, ["vendor-spend", "spend"]);
        // No labels: everything falls back to the catalog.
        let plain = super::naming(&Labels::default(), EXPENSES);
        assert_eq!(
            effective(&plain, "expenses", &["expense".into()], "Expenses"),
            ("expenses".into(), vec!["expense".into()], "Expenses".into())
        );
    }
}
