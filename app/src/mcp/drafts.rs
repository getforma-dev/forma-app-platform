//! Held MCP drafts (APP-099; APP-098 DS-49: in process memory, a restart or
//! a second task loses them). A draft is the action path's resolved,
//! storage-dry-run command ([`crate::actions::resolve::Draft`]: typed values,
//! the server-minted idempotency key, the resolved approver), held for its
//! member and agent token for `DRAFT_TTL` under an unguessable id. The agent
//! commits a draft only by that id: it cannot commit values it did not
//! draft, and the commit re-judges everything in storage.
//!
//! A draft files at most one record: the first `forma_commit` marks it
//! spent; a repeated `forma_commit` of the same id within the TTL resubmits
//! the same command with the same key, which storage answers with the stored
//! outcome (`replayed`), never a second record. An expired id, an unknown
//! id and another member's or another token's id are the same refusal.
//!
//! APP-045 (design D13, R12, SR4: "the user submits every mutation"): a held
//! draft is a proposed command. `forma_commit` executes it only after the
//! member submitted it from the member's own signed-in browser session
//! ([`router`]); the agent's word that "the user confirmed" is never enough.
//! Until then the commit answers `awaiting_submission` and writes nothing. A
//! declined draft is gone: its id is the same refusal as an unknown one.
//! Submit is final: a submitted draft cannot be declined (the canvas lists
//! only unsubmitted drafts), so a commit that read `submitted` never races a
//! withdrawal.
//!
//! - `GET /v1/agent-drafts`: `{"drafts": [...]}`, the session member's live
//!   drafts not yet submitted, newest first, each the tool's draft document
//!   with `draft_id` and `agent` (the token's label).
//! - `POST /v1/agent-drafts/{draft_id}/submit`: 200 `{"draft_id",
//!   "submitted": true}`; submitting again is the same answer.
//! - `POST /v1/agent-drafts/{draft_id}/decline`: 204; the draft is dropped.
//!
//! Refusal order: fetch metadata on the writes (403 `cross_site`), the id
//! shape and any query (uniform 404), the session (uniform 404), then the
//! draft: another member's, an expired and an unknown id alike are the
//! uniform 404. Submitting grants nothing: the commit still runs as the
//! member through the audited command route and re-judges everything.
use super::Mcp;
use crate::{
    actions::resolve::Draft,
    auth::{capability, csrf},
    http::{self, UniformPath},
    sharing,
    storage::AgentCaller,
};
use axum::{
    extract::{Request, State},
    http::{header, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Router,
};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// The member's waiting drafts.
pub const PATH: &str = "/v1/agent-drafts";

/// How long a draft may be committed.
pub const DRAFT_TTL: Duration = Duration::from_secs(600);
/// At most this many live drafts per member, and in the process.
const MAX_PER_MEMBER: usize = 20;
const MAX_TOTAL: usize = 2000;

#[derive(Clone, Debug)]
pub struct Held {
    pub draft: Draft,
    /// The first commit happened (later commits replay it).
    pub spent: bool,
    /// APP-045: the member submitted it from the member's own session.
    pub submitted: bool,
}

struct Entry {
    organization: String,
    principal: String,
    token_id: String,
    /// The token's label, shown to the member beside the draft.
    agent: String,
    created: Instant,
    held: Held,
}

#[derive(Default)]
pub struct Drafts {
    entries: Mutex<HashMap<String, Entry>>,
}

/// A fresh draft id: 128 random bits as 32 lowercase hex digits.
fn fresh_id() -> Option<String> {
    capability::random_hex::<16>()
}
/// The exact shape of a draft id.
pub fn draft_id_shaped(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl Drafts {
    fn prune(entries: &mut HashMap<String, Entry>, now: Instant) {
        entries.retain(|_, entry| now.duration_since(entry.created) < DRAFT_TTL);
    }

    /// Holds `draft` for the caller; `None` when the member or the process
    /// holds too many live drafts, or no random id could be drawn.
    pub fn hold(&self, caller: &AgentCaller, draft: Draft) -> Option<String> {
        self.hold_at(caller, draft, Instant::now())
    }
    pub(crate) fn hold_at(
        &self,
        caller: &AgentCaller,
        draft: Draft,
        now: Instant,
    ) -> Option<String> {
        let mut entries = self.entries.lock().ok()?;
        Self::prune(&mut entries, now);
        let organization = caller.request.organization();
        let principal = caller.request.principal();
        let mine = entries
            .values()
            .filter(|e| e.organization == organization && e.principal == principal)
            .count();
        if mine >= MAX_PER_MEMBER || entries.len() >= MAX_TOTAL {
            return None;
        }
        let id = fresh_id()?;
        entries.insert(
            id.clone(),
            Entry {
                organization: organization.to_owned(),
                principal: principal.to_owned(),
                token_id: caller.token_id.clone(),
                agent: caller.label.clone(),
                created: now,
                held: Held {
                    draft,
                    spent: false,
                    submitted: false,
                },
            },
        );
        Some(id)
    }

    /// The caller's live draft `id`, or nothing (expired, unknown, another
    /// member's or another token's alike).
    pub fn get(&self, caller: &AgentCaller, id: &str) -> Option<Held> {
        self.get_at(caller, id, Instant::now())
    }
    pub(crate) fn get_at(&self, caller: &AgentCaller, id: &str, now: Instant) -> Option<Held> {
        if !draft_id_shaped(id) {
            return None;
        }
        let mut entries = self.entries.lock().ok()?;
        Self::prune(&mut entries, now);
        let entry = entries.get(id)?;
        (entry.organization == caller.request.organization()
            && entry.principal == caller.request.principal()
            && entry.token_id == caller.token_id)
            .then(|| entry.held.clone())
    }

    /// Marks the caller's draft `id` spent (a commit happened), atomically:
    /// true for exactly one caller, the first; false for every later or
    /// concurrent commit of the same draft (review: test-and-set, so two
    /// concurrent commits cannot both attribute and share).
    pub fn spend(&self, caller: &AgentCaller, id: &str) -> bool {
        let Ok(mut entries) = self.entries.lock() else {
            return false;
        };
        match entries.get_mut(id) {
            Some(entry)
                if entry.organization == caller.request.organization()
                    && entry.principal == caller.request.principal()
                    && entry.token_id == caller.token_id =>
            {
                !std::mem::replace(&mut entry.held.spent, true)
            }
            _ => false,
        }
    }

    /// APP-045: the member (`organization`, `principal`, from the member's
    /// own session) submits the live draft `id`, whichever of the member's
    /// tokens drafted it; false for an expired, unknown or another member's
    /// id. Submitting twice is the same answer.
    pub fn submit(&self, organization: &str, principal: &str, id: &str) -> bool {
        self.submit_at(organization, principal, id, Instant::now())
    }
    pub(crate) fn submit_at(
        &self,
        organization: &str,
        principal: &str,
        id: &str,
        now: Instant,
    ) -> bool {
        if !draft_id_shaped(id) {
            return false;
        }
        let Ok(mut entries) = self.entries.lock() else {
            return false;
        };
        Self::prune(&mut entries, now);
        match entries.get_mut(id) {
            Some(entry) if entry.organization == organization && entry.principal == principal => {
                entry.held.submitted = true;
                true
            }
            _ => false,
        }
    }

    /// APP-045: the member declines the live draft `id`: it is dropped, so a
    /// later `forma_commit` of it is the unknown-draft refusal. False for an
    /// expired, unknown or another member's id, for a draft already
    /// submitted (Submit is final) and for one already committed (its record
    /// exists; declining cannot undo it).
    pub fn decline(&self, organization: &str, principal: &str, id: &str) -> bool {
        if !draft_id_shaped(id) {
            return false;
        }
        let Ok(mut entries) = self.entries.lock() else {
            return false;
        };
        Self::prune(&mut entries, Instant::now());
        let own = entries.get(id).is_some_and(|entry| {
            entry.organization == organization
                && entry.principal == principal
                && !entry.held.submitted
                && !entry.held.spent
        });
        own && entries.remove(id).is_some()
    }

    /// APP-045: the member's live drafts not yet submitted, newest first:
    /// (id, the token's label, the draft).
    pub fn waiting(&self, organization: &str, principal: &str) -> Vec<(String, String, Draft)> {
        self.waiting_at(organization, principal, Instant::now())
    }
    pub(crate) fn waiting_at(
        &self,
        organization: &str,
        principal: &str,
        now: Instant,
    ) -> Vec<(String, String, Draft)> {
        let Ok(mut entries) = self.entries.lock() else {
            return Vec::new();
        };
        Self::prune(&mut entries, now);
        let mut mine: Vec<(&String, &Entry)> = entries
            .iter()
            .filter(|(_, e)| {
                e.organization == organization && e.principal == principal && !e.held.submitted
            })
            .collect();
        mine.sort_by(|a, b| b.1.created.cmp(&a.1.created).then_with(|| a.0.cmp(b.0)));
        mine.into_iter()
            .map(|(id, e)| (id.clone(), e.agent.clone(), e.held.draft.clone()))
            .collect()
    }

    /// Live drafts in the process (tests).
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.entries.lock().map(|e| e.len()).unwrap_or(0)
    }
}

/// The member's waiting-drafts routes (module notes).
pub fn router(state: Arc<Mcp>) -> Router {
    Router::new()
        .route(PATH, get(waiting))
        .route("/v1/agent-drafts/{draft}/submit", post(submit))
        .route("/v1/agent-drafts/{draft}/decline", post(decline))
        .with_state(state)
}

fn document(status: StatusCode, value: &Value) -> Response {
    let Ok(bytes) = crate::admission::encode(value) else {
        return http::unavailable();
    };
    let mut response = (status, bytes).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    http::secure(response.headers_mut());
    response
}

async fn waiting(State(state): State<Arc<Mcp>>, request: Request) -> Response {
    if request.uri().query().is_some() {
        return http::not_found();
    }
    let (_, member) = match sharing::session(state.auth(), request.headers()).await {
        Ok(found) => found,
        Err(refused) => return refused,
    };
    let drafts: Vec<Value> = state
        .drafts
        .waiting(member.organization(), member.principal())
        .into_iter()
        .map(|(id, agent, draft)| {
            let mut shown = super::tools::draft_document(&state, &draft);
            shown["draft_id"] = json!(id);
            shown["agent"] = json!(agent);
            shown
        })
        .collect();
    document(StatusCode::OK, &json!({ "drafts": drafts }))
}

/// The write routes' common refusals; the session member on success.
async fn judged(
    state: &Mcp,
    id: &str,
    request: Request,
) -> Result<crate::storage::TrustedRequest, Response> {
    let (parts, _) = request.into_parts();
    if !csrf::same_origin(&parts.headers, state.auth().origin()) {
        return Err(http::cross_site());
    }
    if !draft_id_shaped(id) || parts.uri.query().is_some() {
        return Err(http::not_found());
    }
    sharing::session(state.auth(), &parts.headers)
        .await
        .map(|(_, member)| member)
}

async fn submit(
    State(state): State<Arc<Mcp>>,
    UniformPath(id): UniformPath<String>,
    request: Request,
) -> Response {
    let member = match judged(&state, &id, request).await {
        Ok(member) => member,
        Err(refused) => return refused,
    };
    if !state
        .drafts
        .submit(member.organization(), member.principal(), &id)
    {
        return http::not_found();
    }
    tracing::info!(
        event = "agent_draft.submitted",
        organization_id = member.organization(),
        principal_id = member.principal(),
        "agent draft submitted by the member"
    );
    document(StatusCode::OK, &json!({"draft_id": id, "submitted": true}))
}

async fn decline(
    State(state): State<Arc<Mcp>>,
    UniformPath(id): UniformPath<String>,
    request: Request,
) -> Response {
    let member = match judged(&state, &id, request).await {
        Ok(member) => member,
        Err(refused) => return refused,
    };
    if !state
        .drafts
        .decline(member.organization(), member.principal(), &id)
    {
        return http::not_found();
    }
    tracing::info!(
        event = "agent_draft.declined",
        organization_id = member.organization(),
        principal_id = member.principal(),
        "agent draft declined by the member"
    );
    let mut response = StatusCode::NO_CONTENT.into_response();
    http::secure(response.headers_mut());
    response
}
