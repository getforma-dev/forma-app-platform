//! `POST /v1/compose` (APP-093; ADR-011 §1, §3; ADR-006; ADR-007 D7.9,
//! D7.14): the authoring route the canvas calls.
//!
//! Request: a same-origin `POST` (fetch metadata, as the JSON query route)
//! under a live workspace session, body `{"intent": "<3..500 characters>"}`
//! of at most 4 KiB, no query string. Answer: `200 application/json`
//! `{"app_id", "work_id", "origin": "retrieved"|"adapted"|"generated",
//! "title", "tailoring", "duration_ms"}` (forma-json-v1; `duration_ms` is the
//! route's own time, APP-116), the saved work the canvas opens at
//! `GET /w/{app_id}/{work_id}`; or a design §9 refusal: the uniform 404 for
//! no, an unknown, an ended or a refused session and for a member storage
//! denies anywhere (a member who may compose nothing is indistinguishable
//! from a stranger); 403 `cross_site`; 413 `payload_too_large`; 422
//! `invalid_intent` (the body); 429 `too_many_requests` with `Retry-After`
//! (`COMPOSE_MEMBER`: 30 per member per hour, ADR-006 limits); 503 `composer_unavailable` when
//! no model key is configured and the organization is not a demo one
//! (neutral; everything else in the service works); 422 `could_not_compose` when the model's output was refused by
//! admission on every attempt, the model failed, or publication lost its
//! race (neutral; nothing of the refused output is disclosed); 429
//! `daily_limit` with `Retry-After` when the app's daily model-call cap is
//! reached (D10; `model::daily_limit`: nothing composed or written); 503
//! `unavailable` for a store outage. The route runs under its own deadline
//! (`COMPOSE_DEADLINE`, `http::uniform_with`) because it waits on the model.
//!
//! Order (APP-093 review M1: nothing of the long deadline is spent before the
//! member is known): fetch metadata → session → composer available → member
//! limit → body (bounded in size and read under `http::HANDLER_DEADLINE`, so
//! a stalled body holds nothing past 5 s) → intent shape → [`compose_for`]:
//! context (one fenced read) → router → (instantiate | adapt | generate) →
//! draft → publish → save. In a demo organization (`Composer::demo_for`) a
//! rehearsed intent skips the router model (`Composer::route`). The
//! structured log records identities, origin, codes, confidence and
//! per-step durations; never the intent text, a definition or the key.
use super::{
    lineage::lineage,
    model::{Caller, Source},
    plan::Decision,
    transform, Composer, GenerationFailure, Origin, TransformFailure, COMPOSE_DEADLINE,
};
use crate::{
    auth::{cookies, csrf, Auth},
    http::{self, limits},
    storage::{
        composer_bindings, ComposerContext, Error, LibraryApp, Lookup, PublishResult,
        PublishedInput, Stores, TrustedRequest, WorkBinding,
    },
};
use axum::{
    extract::{Request, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Router,
};
use serde_json::{json, Value};
use std::{sync::Arc, time::Instant};

/// The route's path (the binary composes it under `http::uniform_with`).
pub const PATH: &str = "/v1/compose";
/// The intent body bound (D7.14 form-sized).
pub const COMPOSE_BODY_LIMIT: usize = 4096;
/// Per member: 30 compositions an hour (APP-101; was 6): a slash command, a chooser click or an
/// instant pick is a composition too, and most use no model call.
pub const COMPOSE_MEMBER: &[limits::Window] = &[limits::per(30, 3600)];

/// The route's state: sessions, limits and stores from [`Auth`]; the
/// composer (disabled when no key is configured).
pub struct Compose {
    auth: Arc<Auth>,
    composer: Arc<Composer>,
}
impl Compose {
    pub fn new(auth: Arc<Auth>, composer: Composer) -> Self {
        Self {
            auth,
            composer: Arc::new(composer),
        }
    }
}

/// APP-101: how far a composition's live transform got.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Tailoring {
    /// The request said nothing beyond the app's defaults (or the pick came
    /// from the router model, which already read the whole request).
    None,
    /// The transform runs in the background; `app.adapted` or `app.kept`
    /// follows on the event stream.
    Pending,
    /// The defaults stay (no model, no authoring app, a refused transform):
    /// the canvas shows a neutral "kept the standard view" note.
    Kept,
    /// This is the adapted work, tailored from the standard `(app, work)`.
    Adapted { from_app: String, from_work: String },
}
impl Tailoring {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Pending => "pending",
            Self::Kept => "kept",
            Self::Adapted { .. } => "adapted",
        }
    }
}

/// The whole background transform, model call and three storage
/// transactions included.
pub const TAILOR_DEADLINE: std::time::Duration = std::time::Duration::from_secs(30);

pub fn router(state: Arc<Compose>) -> Router {
    Router::new().route(PATH, post(compose)).with_state(state)
}

pub fn catalog_router(auth: Arc<Auth>) -> Router {
    Router::new()
        .route("/v1/templates", get(templates))
        .with_state(auth)
}

async fn templates(State(auth): State<Arc<Auth>>, request: Request) -> Response {
    if request.uri().query().is_some() {
        return http::not_found();
    }
    if let Err(response) = member(&auth, request.headers()).await {
        return response;
    }
    // Catalog discovery neither prepares an authoring shell nor calls a model.
    let body = json!({"templates": super::templates::CATALOG.iter().map(|template| template.metadata()).collect::<Vec<_>>()});
    match crate::admission::encode(&body) {
        Ok(bytes) => json_response(bytes),
        Err(_) => http::unavailable(),
    }
}

/// A composed, saved work.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Composed {
    pub app: String,
    pub work: String,
    pub origin: Origin,
    pub title: String,
    /// APP-101: the live transform's state for this composition.
    pub tailoring: Tailoring,
}

/// Why a composition stopped; the HTTP shell maps each to a design §9 answer.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Refused {
    /// The uniform 404: a denial anywhere, or a member who may compose
    /// nothing.
    NotFound,
    /// A store outage (503 `unavailable`).
    StoreUnavailable,
    /// No model key (503 `composer_unavailable`).
    ComposerUnavailable,
    /// A neutral 422 `could_not_compose`; the code is for the log only.
    CouldNotCompose(&'static str),
    /// D10: the daily model-call cap is reached (429 `daily_limit`).
    DailyLimit,
}

/// One composition for a live member, in one phase (module documentation,
/// from the composer-enabled check on): the instant pick and, when the
/// request asks for more, the live transform awaited inline, so the answer
/// is the adapted work (`Tailoring::Adapted`) or the standard one with
/// `Tailoring::Kept`. This is the stable entry other callers use (the MCP
/// tool, the campaigns): `(trusted request, intent)` in, the placed result
/// out. The canvas route uses [`compose_instant`] and runs the [`Tailor`] in
/// the background instead. Everything the model wrote reaches storage only
/// as an [`crate::admission::AdmittedDefinition`]. `source` (APP-222) is the
/// product path every model call of the composition is logged under.
pub async fn compose_for(
    stores: &Stores,
    composer: &Composer,
    member: &TrustedRequest,
    intent: &str,
    source: Source,
) -> Result<Composed, Refused> {
    let (composed, tailor) =
        match compose_instant(stores, composer, member, intent, &Pin::Free, source).await? {
            First::Placed(composed, tailor) => (composed, tailor),
            // `Pin::Free` never asks the member to choose.
            First::Choose(_) => return Err(Refused::CouldNotCompose("near_tie")),
        };
    Ok(match tailor {
        Some(tailor) => tailor.run(stores, composer, member).await,
        None => composed,
    })
}

/// How the caller constrains the routing step (APP-101).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Pin {
    /// Matcher, then the router model for a near tie or no hit.
    Free,
    /// Matcher; a near tie answers [`First::Choose`] instead of a guess
    /// (the canvas's chooser); no hit goes to the router model.
    Chooser,
    /// This library app (a slash command or a chooser click): no routing.
    App(String),
    /// "Build something new": straight to generation.
    Generate,
    /// A first-party admitted starting definition, optionally customized.
    Template(String),
}

/// One app the chooser offers.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Choice {
    pub app: String,
    pub title: String,
    pub purpose: String,
}

/// The first phase's answer.
pub enum First {
    /// The saved work, with the pending transform if any.
    Placed(Composed, Option<Box<Tailor>>),
    /// A near tie under `Pin::Chooser`: the member picks (nothing written).
    Choose(Vec<Choice>),
}

/// The first phase (APP-101): the pick, saved and announced (`app.placed`),
/// with the pending [`Tailor`] when the request says more than the picked
/// app's defaults and a transform can be drafted for this member; or, under
/// [`Pin::Chooser`], the near-tie candidates.
pub(crate) async fn compose_instant(
    stores: &Stores,
    composer: &Composer,
    member: &TrustedRequest,
    intent: &str,
    pin: &Pin,
    source: Source,
) -> Result<First, Refused> {
    let started = Instant::now();
    let deadline = tokio::time::Instant::now() + COMPOSE_DEADLINE;
    let refused = |code: &'static str, origin: Option<Origin>, refusal: Refused| {
        log_refused(member, code, origin, started);
        refusal
    };
    // APP-215, APP-222: every model call of this composition is the member's.
    let caller = Caller::member(member);
    // DS-53, DS-03: the demo flag for the rehearsed transform and for the
    // matcher's nearest candidate when no model is configured.
    let demo = composer.demo_for(member.organization());
    let template = match pin {
        Pin::Template(id) => Some(super::templates::find(id).ok_or_else(|| {
            refused(
                "unknown_template",
                None,
                Refused::CouldNotCompose("unknown_template"),
            )
        })?),
        _ => None,
    };
    let instantiate = template.is_some_and(|template| intent.trim() == template.description);
    if !instantiate && !composer.available_for(member.organization()) {
        return Err(refused(
            "composer_unavailable",
            None,
            Refused::ComposerUnavailable,
        ));
    }
    let context = match stores.workspace.prepare_composer(member).await {
        Ok(context) => context,
        Err(error) => return Err(refused("context_denied", None, storage_refusal(&error))),
    };
    if context.library.is_empty() && context.authoring.is_none() {
        // Nothing this member may compose: indistinguishable from a stranger.
        return Err(refused("nothing_composable", None, Refused::NotFound));
    }

    if let Some(template) = template {
        let authoring = context.authoring.as_ref().ok_or_else(|| {
            refused(
                "no_authoring_app",
                Some(Origin::Adapted),
                Refused::CouldNotCompose("no_authoring_app"),
            )
        })?;
        // The fixed definition is admitted before it can become a model input.
        let base = template
            .instantiate(member.organization(), &authoring.app)
            .map_err(|error| {
                refused(
                    error.code,
                    Some(Origin::Adapted),
                    Refused::CouldNotCompose(error.code),
                )
            })?;
        let planned = if instantiate {
            base
        } else {
            let base_content = template.content();
            let generated = composer
                .generate_from_template(
                    intent,
                    &base_content,
                    &context.sources,
                    member.organization(),
                    &authoring.app,
                    deadline,
                    &caller,
                    source,
                )
                .await
                .map_err(|error| match error {
                    GenerationFailure::Model(super::model::ModelError::Unavailable) => {
                        Refused::ComposerUnavailable
                    }
                    GenerationFailure::Model(super::model::ModelError::DailyCap) => refused(
                        "model_daily_cap",
                        Some(Origin::Adapted),
                        Refused::DailyLimit,
                    ),
                    _ => refused(
                        "template_customization_refused",
                        Some(Origin::Adapted),
                        Refused::CouldNotCompose("template_customization_refused"),
                    ),
                })?;
            let content = crate::admission::decode(&generated.planned.admitted.canonical)
                .map_err(|_| Refused::StoreUnavailable)?;
            template
                .plan(content, member.organization(), &authoring.app)
                .map_err(|error| {
                    refused(
                        error.code,
                        Some(Origin::Adapted),
                        Refused::CouldNotCompose(error.code),
                    )
                })?
        };
        return draft_publish_save(stores, member, &context, planned, intent, started, true)
            .await
            .map(|composed| First::Placed(composed, None));
    }

    // Step 1: the router.
    let routed = Instant::now();
    let exclude = context.authoring.as_ref().map(|a| a.app.as_str());
    if *pin == Pin::Chooser && composer.matcher_on() {
        let found = super::matcher::pick(intent, &context.library, exclude);
        if found.reason == "near_tie" && found.ranked.len() >= 2 {
            tracing::info!(
                event = "composer.routed",
                organization_id = member.organization(),
                principal_id = member.principal(),
                library_size = context.library.len(),
                decision = "choose",
                choices = found.ranked.len(),
                duration_ms = elapsed_ms(routed),
                "intent routed"
            );
            return Ok(First::Choose(
                found
                    .ranked
                    .iter()
                    .map(|index| {
                        let app = &context.library[*index];
                        Choice {
                            app: app.app.clone(),
                            title: app.title.clone(),
                            purpose: super::matcher::purpose(app),
                        }
                    })
                    .collect(),
            ));
        }
    }
    let routing = match pin {
        Pin::App(app) => match context.library.iter().position(|item| &item.app == app) {
            Some(index) => Ok((Decision::Retrieve { index }, "pinned")),
            None => return Err(refused("unknown_pin", None, Refused::NotFound)),
        },
        Pin::Generate => Ok((Decision::Generate, "requested")),
        Pin::Template(_) => unreachable!("template composition is handled above"),
        Pin::Free | Pin::Chooser => {
            composer
                .route_for(intent, &context.library, exclude, demo, &caller, source)
                .await
        }
    };
    let (decision, confidence) = match routing {
        Ok(decision) => decision,
        Err(super::model::ModelError::Unavailable) if !composer.enabled() => {
            // No confident pick and no model to ask (APP-101).
            return Err(refused(
                "composer_unavailable",
                None,
                Refused::ComposerUnavailable,
            ));
        }
        Err(super::model::ModelError::DailyCap) => {
            // D10: generation would be refused by the same cap.
            return Err(refused("model_daily_cap", None, Refused::DailyLimit));
        }
        Err(error) => {
            // The library cannot be consulted; generation is still possible.
            tracing::warn!(
                event = "composer.router_failed",
                code = error.code(),
                organization_id = member.organization(),
                duration_ms = elapsed_ms(routed),
                "router failed"
            );
            (Decision::Generate, "router_failed")
        }
    };
    tracing::info!(
        event = "composer.routed",
        organization_id = member.organization(),
        principal_id = member.principal(),
        library_size = context.library.len(),
        decision = match &decision {
            Decision::Retrieve { .. } => "retrieve",
            Decision::Adapt { .. } => "adapt",
            Decision::Generate => "generate",
        },
        confidence,
        duration_ms = elapsed_ms(routed),
        "intent routed"
    );

    let composed = match decision {
        Decision::Retrieve { index } => {
            let library = &context.library[index];
            // D10 (review M3): a request that needs the live transform asks
            // the cap first. At the cap it is the 429 every model route
            // answers, before the standard work is placed, rather than a
            // silent `kept`.
            let tailors = matches!(confidence, "matched" | "pinned")
                && transform::wants(intent, library)
                && context.authoring.is_some()
                && context.owner_publish_policy.is_some()
                && !(demo && transform::rehearsed(intent).is_some());
            if tailors && composer.enabled() && composer.daily_cap_reached_for(&caller).await {
                return Err(refused(
                    "model_daily_cap",
                    Some(Origin::Adapted),
                    Refused::DailyLimit,
                ));
            }
            let standard = retrieve(stores, member, &context, library, intent, started).await?;
            if !matches!(confidence, "matched" | "pinned") || !transform::wants(intent, library) {
                return Ok(First::Placed(standard, None));
            }
            // APP-101: the request says more than the defaults.
            // DS-53: a rehearsed transform tailors without a model.
            let rehearsed = demo && transform::rehearsed(intent).is_some();
            let (Some(_), Some(_)) = (
                context.authoring.as_ref(),
                context.owner_publish_policy.as_deref(),
            ) else {
                log_kept(member, "no_authoring_app", started);
                return Ok(First::Placed(
                    Composed {
                        tailoring: Tailoring::Kept,
                        ..standard
                    },
                    None,
                ));
            };
            if !composer.enabled() && !rehearsed {
                log_kept(member, "unavailable", started);
                return Ok(First::Placed(
                    Composed {
                        tailoring: Tailoring::Kept,
                        ..standard
                    },
                    None,
                ));
            }
            lineage().begin(member.organization(), member.principal(), &standard.work);
            let tailor = Tailor {
                intent: intent.to_owned(),
                library: library.clone(),
                context: ComposerContext {
                    library: Vec::new(),
                    ..context.clone()
                },
                standard: standard.clone(),
                demo,
                source,
            };
            return Ok(First::Placed(
                Composed {
                    tailoring: Tailoring::Pending,
                    ..standard
                },
                Some(Box::new(tailor)),
            ));
        }
        Decision::Adapt { index, title } => 'adapt: {
            let library = &context.library[index];
            let Some(authoring) = context.authoring.as_ref() else {
                // No app to draft on: the library app as it is.
                break 'adapt retrieve(stores, member, &context, library, intent, started).await;
            };
            let description = format!("Adapted from {} for: {}", library.title, intent);
            match super::plan::plan_adapted(
                library,
                &title,
                &description,
                member.organization(),
                &authoring.app,
            ) {
                Ok(planned) => {
                    draft_publish_save(stores, member, &context, planned, intent, started, true)
                        .await
                }
                Err(refusal) => Err(refused(
                    refusal.code,
                    Some(Origin::Adapted),
                    Refused::CouldNotCompose(refusal.code),
                )),
            }
        }
        Decision::Generate => {
            let Some(authoring) = context.authoring.as_ref() else {
                return Err(refused(
                    "no_authoring_app",
                    Some(Origin::Generated),
                    Refused::CouldNotCompose("no_authoring_app"),
                ));
            };
            let generating = Instant::now();
            match composer
                .generate(
                    intent,
                    &context.sources,
                    member.organization(),
                    &authoring.app,
                    deadline,
                    &caller,
                    source,
                )
                .await
            {
                Ok(generated) => {
                    tracing::info!(
                        event = "composer.generated",
                        organization_id = member.organization(),
                        principal_id = member.principal(),
                        attempts = generated.refused.len() + 1,
                        refused_codes = ?generated.refused,
                        view_count = generated.planned.admitted.view_count,
                        definition_digest = generated.planned.admitted.digest,
                        duration_ms = elapsed_ms(generating),
                        "definition generated and admitted"
                    );
                    draft_publish_save(
                        stores,
                        member,
                        &context,
                        generated.planned,
                        intent,
                        started,
                        true,
                    )
                    .await
                }
                Err(GenerationFailure::Refused(codes)) => {
                    tracing::info!(
                        event = "composer.generation_refused",
                        organization_id = member.organization(),
                        principal_id = member.principal(),
                        attempts = codes.len(),
                        refused_codes = ?codes,
                        duration_ms = elapsed_ms(generating),
                        "every generation attempt refused by admission"
                    );
                    Err(refused(
                        "admission_refused",
                        Some(Origin::Generated),
                        Refused::CouldNotCompose("admission_refused"),
                    ))
                }
                Err(GenerationFailure::OutOfTime) => Err(refused(
                    "out_of_time",
                    Some(Origin::Generated),
                    Refused::CouldNotCompose("out_of_time"),
                )),
                Err(GenerationFailure::Model(super::model::ModelError::DailyCap)) => Err(refused(
                    "model_daily_cap",
                    Some(Origin::Generated),
                    Refused::DailyLimit,
                )),
                Err(GenerationFailure::Model(error)) => Err(refused(
                    error.code(),
                    Some(Origin::Generated),
                    Refused::CouldNotCompose(error.code()),
                )),
            }
        }
    };
    composed.map(|composed| First::Placed(composed, None))
}

/// Origin `retrieved`: a new saved work of the library app's newest
/// publication, bound under the member's own authority.
async fn retrieve(
    stores: &Stores,
    member: &TrustedRequest,
    context: &ComposerContext,
    library: &LibraryApp,
    intent: &str,
    started: Instant,
) -> Result<Composed, Refused> {
    let Some(bindings) =
        composer_bindings(&library.inputs, &library.record_schemas, &context.sources)
    else {
        log_refused(member, "unbindable", Some(Origin::Retrieved), started);
        return Err(Refused::CouldNotCompose("unbindable"));
    };
    save(
        stores,
        member,
        &library.app,
        &library.publication,
        &bindings,
        Origin::Retrieved,
        &library.title,
        intent,
        started,
        true,
    )
    .await
}

/// Origins `adapted` and `generated`: draft the admitted definition on the
/// authoring app, owner-publish it, save a work bound under the member's
/// authority. `announce`: publish `app.placed` (the live transform announces
/// `app.adapted` itself instead).
async fn draft_publish_save(
    stores: &Stores,
    member: &TrustedRequest,
    context: &ComposerContext,
    planned: super::plan::Planned,
    intent: &str,
    started: Instant,
    announce: bool,
) -> Result<Composed, Refused> {
    draft_publish_save_initialized(
        stores, member, context, planned, intent, started, announce, None,
    )
    .await
}
#[allow(clippy::too_many_arguments)]
async fn draft_publish_save_initialized(
    stores: &Stores,
    member: &TrustedRequest,
    context: &ComposerContext,
    planned: super::plan::Planned,
    intent: &str,
    started: Instant,
    announce: bool,
    initial: Option<&crate::storage::DataCopyInit>,
) -> Result<Composed, Refused> {
    let origin = planned.origin;
    let refused = |code: &'static str, refusal: Refused| {
        log_refused(member, code, Some(origin), started);
        Err(refusal)
    };
    let Some(authoring) = context.authoring.as_ref() else {
        return refused(
            "no_authoring_app",
            Refused::CouldNotCompose("no_authoring_app"),
        );
    };
    let Some(policy) = context.owner_publish_policy.as_deref() else {
        return refused(
            "no_owner_publish_policy",
            Refused::CouldNotCompose("no_owner_publish_policy"),
        );
    };
    let step = Instant::now();
    let revision = match stores
        .workspace
        .create_definition_revision(member, &authoring.app, &planned.admitted)
        .await
    {
        Ok(revision) => revision,
        Err(error) => return refused("draft_refused", storage_refusal(&error)),
    };
    let publication = match stores
        .control
        .publish(member, &authoring.app, &revision.revision, policy)
        .await
    {
        Ok(PublishResult::Published(publication)) => publication,
        Ok(PublishResult::Stale(_)) => {
            return refused("publish_stale", Refused::CouldNotCompose("publish_stale"))
        }
        Err(error) => return refused("publish_refused", storage_refusal(&error)),
    };
    tracing::info!(
        event = "composer.published",
        organization_id = member.organization(),
        app_id = authoring.app,
        revision_id = revision.revision,
        publication_id = publication.publication_id,
        definition_digest = publication.definition_digest,
        origin = origin.as_str(),
        duration_ms = elapsed_ms(step),
        "composed definition published"
    );
    // Review M5: from here to the saved work, a cut (the route deadline, a
    // dropped connection) or a refusal leaves a published revision without a
    // work. The guard announces it in the log on every exit but a save.
    let mut orphan = PublishedGuard {
        organization: member.organization().to_owned(),
        app: authoring.app.clone(),
        revision: revision.revision.clone(),
        publication: publication.publication_id.clone(),
        origin,
        armed: true,
    };
    // The published inputs are the admitted content's; bind them.
    let Ok(content) = crate::admission::decode(&planned.admitted.canonical) else {
        return Err(Refused::StoreUnavailable);
    };
    let inputs = published_inputs(&content);
    let schemas = record_schemas(&content);
    let Some(bindings) = composer_bindings(&inputs, &schemas, &context.sources) else {
        return refused("unbindable", Refused::CouldNotCompose("unbindable"));
    };
    let saved = save_initialized(
        stores,
        member,
        &authoring.app,
        &publication.publication_id,
        &bindings,
        origin,
        &planned.title,
        intent,
        started,
        announce,
        initial,
    )
    .await;
    if saved.is_ok() {
        orphan.armed = false;
    }
    saved
}

/// APP-108: drafts, owner-publishes and saves an admitted definition built
/// outside the composer's own routing (a box's derived app or data card),
/// through the same path every generated definition takes; announces
/// `app.placed`.
pub(crate) async fn publish_planned(
    stores: &Stores,
    member: &TrustedRequest,
    context: &ComposerContext,
    planned: super::plan::Planned,
    intent: &str,
) -> Result<Composed, Refused> {
    draft_publish_save(
        stores,
        member,
        context,
        planned,
        intent,
        Instant::now(),
        true,
    )
    .await
}

/// Source-derived apps are saved together with their full editable data copy.
pub(crate) async fn publish_initialized(
    stores: &Stores,
    member: &TrustedRequest,
    context: &ComposerContext,
    planned: super::plan::Planned,
    intent: &str,
    initial: &crate::storage::DataCopyInit,
) -> Result<Composed, Refused> {
    draft_publish_save_initialized(
        stores,
        member,
        context,
        planned,
        intent,
        Instant::now(),
        false,
        Some(initial),
    )
    .await
}

/// A published revision not yet saved as a work (review M5). Dropped armed
/// (a refusal, the route deadline cancelling the future, a lost connection),
/// it logs `composer.publication_orphaned` with the ids, so the orphan is
/// announced and the operator can see it; a drafted-but-unsaved publication is
/// harmless to readers (no work names it) and is recorded as APP-097 debt.
struct PublishedGuard {
    organization: String,
    app: String,
    revision: String,
    publication: String,
    origin: Origin,
    armed: bool,
}
impl Drop for PublishedGuard {
    fn drop(&mut self) {
        if self.armed {
            tracing::warn!(
                event = "composer.publication_orphaned",
                organization_id = self.organization,
                app_id = self.app,
                revision_id = self.revision,
                publication_id = self.publication,
                origin = self.origin.as_str(),
                "published revision has no saved work"
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn save(
    stores: &Stores,
    member: &TrustedRequest,
    app: &str,
    publication: &str,
    bindings: &[WorkBinding],
    origin: Origin,
    title: &str,
    intent: &str,
    started: Instant,
    announce: bool,
) -> Result<Composed, Refused> {
    save_initialized(
        stores,
        member,
        app,
        publication,
        bindings,
        origin,
        title,
        intent,
        started,
        announce,
        None,
    )
    .await
}
#[allow(clippy::too_many_arguments)]
async fn save_initialized(
    stores: &Stores,
    member: &TrustedRequest,
    app: &str,
    publication: &str,
    bindings: &[WorkBinding],
    origin: Origin,
    title: &str,
    intent: &str,
    started: Instant,
    announce: bool,
    initial: Option<&crate::storage::DataCopyInit>,
) -> Result<Composed, Refused> {
    match stores
        .workspace
        .create_work_initialized(member, app, publication, intent, bindings, initial)
        .await
    {
        Ok(work) => {
            // APP-095: the organization's event stream learns that an app was
            // placed (ids only; every subscriber is re-authorized at delivery).
            if announce {
                crate::events::hub().app_placed(member.organization(), app, &work.work);
            }
            tracing::info!(
                event = "composer.composed",
                organization_id = member.organization(),
                principal_id = member.principal(),
                app_id = app,
                work_id = work.work,
                origin = origin.as_str(),
                duration_ms = elapsed_ms(started),
                "app composed"
            );
            Ok(Composed {
                app: app.to_owned(),
                work: work.work,
                origin,
                title: title.to_owned(),
                tailoring: Tailoring::None,
            })
        }
        Err(error) => {
            log_refused(member, "save_refused", Some(origin), started);
            Err(storage_refusal(&error))
        }
    }
}

/// APP-101: the second phase of a composition, the live transform of the
/// standard work the instant pick saved (module notes of
/// `composer::transform`). Owned, so the route can run it after answering.
/// The member is passed to [`Tailor::run`] (a `TrustedRequest` has no
/// clone by design; the route moves its own into the background task).
pub struct Tailor {
    intent: String,
    library: LibraryApp,
    /// The member's authoring app, policy and sources (no library list).
    context: ComposerContext,
    standard: Composed,
    demo: bool,
    /// The composition's product path (APP-222).
    source: Source,
}
impl Tailor {
    /// Runs the transform under [`TAILOR_DEADLINE`]: the adapted work
    /// (drafted on the member's authoring app, owner-published, saved,
    /// shared as the standard work was, `app.adapted` announced), or the
    /// standard work with `Tailoring::Kept` and `app.kept` announced. Never
    /// an error the member sees.
    pub async fn run(
        self,
        stores: &Stores,
        composer: &Composer,
        member: &TrustedRequest,
    ) -> Composed {
        let started = Instant::now();
        let organization = member.organization().to_owned();
        let outcome = match tokio::time::timeout(
            TAILOR_DEADLINE,
            self.tailor(stores, composer, member, started),
        )
        .await
        {
            Ok(outcome) => outcome,
            Err(_) => Err(("out_of_time", "none")),
        };
        match outcome {
            Ok(composed) => composed,
            Err((code, source)) => {
                tracing::info!(
                    event = "composer.transform_kept",
                    code,
                    source,
                    organization_id = organization,
                    principal_id = member.principal(),
                    duration_ms = elapsed_ms(started),
                    "the transform kept the standard view"
                );
                lineage().kept(&organization, &self.standard.work);
                crate::events::hub().app_kept(
                    &organization,
                    &self.standard.app,
                    &self.standard.work,
                );
                Composed {
                    tailoring: Tailoring::Kept,
                    ..self.standard.clone()
                }
            }
        }
    }

    async fn tailor(
        &self,
        stores: &Stores,
        composer: &Composer,
        member: &TrustedRequest,
        started: Instant,
    ) -> Result<Composed, (&'static str, &'static str)> {
        let organization = member.organization();
        let (parsed, source) = composer
            .transform(
                &self.intent,
                &self.library,
                self.demo,
                &Caller::member(member),
                self.source,
            )
            .await
            .map_err(|failure| match failure {
                TransformFailure::Model(error) => (error.code(), "model"),
                TransformFailure::Refused(refusal) => (refusal.code, "model"),
            })?;
        let modeled = elapsed_ms(started);
        let authoring = self
            .context
            .authoring
            .as_ref()
            .map(|a| a.app.clone())
            .ok_or(("no_authoring_app", source))?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let (planned, chips) =
            transform::plan_transformed(&self.library, &parsed, organization, &authoring, now)
                .map_err(|refusal| (refusal.code, source))?
                .ok_or(("nothing_to_change", source))?;
        let composed = draft_publish_save(
            stores,
            member,
            &self.context,
            planned,
            &self.intent,
            started,
            false,
        )
        .await
        .map_err(|_| ("save_refused", source))?;
        // A teammate the member already shared the standard work with gets
        // the adapted one too (`composer::lineage`), under the member's own
        // share authority, before the announcement is judged.
        let shares = lineage().adapted(
            organization,
            &self.standard.work,
            &composed.app,
            &composed.work,
        );
        for (grantee, role) in shares {
            let shared = stores
                .workspace
                .share_work(
                    member,
                    &composed.app,
                    &composed.work,
                    crate::storage::Audience::Member(&grantee),
                    role,
                    crate::storage::ShareMode::Ensure,
                )
                .await;
            tracing::info!(
                event = "composer.adapted_shared",
                organization_id = organization,
                outcome = if shared.is_ok() { "shared" } else { "refused" },
                "adapted work shared as the standard work was"
            );
        }
        crate::events::hub().app_adapted(
            organization,
            &composed.app,
            &composed.work,
            &self.standard.app,
            &self.standard.work,
        );
        tracing::info!(
            event = "composer.transformed",
            organization_id = organization,
            principal_id = member.principal(),
            source,
            chips = chips.len(),
            model_ms = modeled,
            duration_ms = elapsed_ms(started),
            "the standard work was adapted to the request"
        );
        Ok(Composed {
            origin: Origin::Adapted,
            tailoring: Tailoring::Adapted {
                from_app: self.standard.app.clone(),
                from_work: self.standard.work.clone(),
            },
            ..composed
        })
    }
}

fn log_kept(request: &TrustedRequest, code: &str, started: Instant) {
    tracing::info!(
        event = "composer.transform_kept",
        code,
        organization_id = request.organization(),
        principal_id = request.principal(),
        duration_ms = elapsed_ms(started),
        "the transform kept the standard view"
    );
}

fn storage_refusal(error: &Error) -> Refused {
    match error {
        Error::Denied => Refused::NotFound,
        _ => Refused::StoreUnavailable,
    }
}

fn log_refused(request: &TrustedRequest, code: &str, origin: Option<Origin>, started: Instant) {
    tracing::info!(
        event = "composer.refused",
        code,
        organization_id = request.organization(),
        principal_id = request.principal(),
        origin = origin.map(Origin::as_str),
        duration_ms = elapsed_ms(started),
        "composition refused"
    );
}

fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// The admitted content's inputs as published inputs (id, kind, contract
/// digest, fields), for binding.
pub(super) fn published_inputs(content: &Value) -> Vec<PublishedInput> {
    content
        .get("inputs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|input| {
            let canonical = crate::admission::encode(input).ok()?;
            Some(PublishedInput {
                id: input.get("id")?.as_str()?.to_owned(),
                kind: input.get("kind")?.as_str()?.to_owned(),
                contract_digest: crate::admission::digest::digest(
                    crate::admission::digest::INPUT_CONTRACT,
                    &canonical,
                ),
                fields: input.get("fields")?.clone(),
            })
        })
        .collect()
}
pub(super) fn record_schemas(content: &Value) -> Vec<(String, Value)> {
    content
        .get("record_schemas")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|schema| {
            Some((
                schema.get("id")?.as_str()?.to_owned(),
                schema.get("fields")?.clone(),
            ))
        })
        .collect()
}

// --- The HTTP shell ---

fn problem(status: StatusCode, code: &'static str) -> Response {
    http::problem(status, code)
}

/// A live workspace session and its trusted request, as the query route.
async fn member(auth: &Auth, headers: &HeaderMap) -> Result<TrustedRequest, Response> {
    let cookie = cookies::read(headers, cookies::SESSION).ok_or_else(http::not_found)?;
    let stores = auth.stores.as_ref().ok_or_else(http::not_found)?;
    let live = |reference: &str| auth.vault.contains(reference);
    match stores.workspace.resolve_session(&cookie, &live).await {
        // ADR-021 (APP-226): every composer route builds; a viewer is refused.
        Ok(Lookup::Live(request)) if !request.can(crate::storage::Capability::Build) => {
            Err(http::viewer_read_only())
        }
        Ok(Lookup::Live(request)) => Ok(request),
        Ok(Lookup::Ended(ended)) => {
            auth.revoke(&ended).await;
            Err(http::not_found())
        }
        Ok(Lookup::Absent) => Err(http::not_found()),
        Ok(Lookup::Busy) => Err(http::busy()),
        Err(Error::Denied) => Err(http::not_found()),
        Err(_) => Err(http::unavailable()),
    }
}

/// APP-101: `{"intent"}` with at most one of `"app_id": "<uuid>"` (a slash
/// command or a chooser click) or `"generate": true` ("Build something
/// new"); nothing else. Without either, a near tie answers the chooser.
pub(super) fn body_request(bytes: &[u8]) -> Option<(String, Pin)> {
    let value = crate::admission::decode(bytes).ok()?;
    let object = value.as_object()?;
    let intent = super::prompt::intent(object.get("intent")?.as_str()?)?.to_owned();
    let pin = match (
        object.get("app_id"),
        object.get("generate"),
        object.get("template_id"),
        object.len(),
    ) {
        (None, None, None, 1) => Pin::Chooser,
        (Some(Value::String(app)), None, None, 2) if crate::storage::valid_identifier(app) => {
            Pin::App(app.clone())
        }
        (None, Some(Value::Bool(true)), None, 2) => Pin::Generate,
        (None, None, Some(Value::String(id)), 2) if super::templates::find(id).is_some() => {
            Pin::Template(id.clone())
        }
        _ => return None,
    };
    Some((intent, pin))
}

/// `{"intent": "<text>"}` alone (the pre-APP-101 shape, kept for the tests).
#[cfg(test)]
pub(super) fn body_intent(bytes: &[u8]) -> Option<String> {
    body_request(bytes)
        .filter(|(_, pin)| *pin == Pin::Chooser)
        .map(|(intent, _)| intent)
}

fn json_response(body: Vec<u8>) -> Response {
    let mut response = (StatusCode::OK, body).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    http::secure(response.headers_mut());
    response
}

pub(super) use crate::http::BodyRefused;

/// The intent body: at most `COMPOSE_BODY_LIMIT` bytes, arriving within
/// `deadline`; a caller that trickles or stalls holds the route no longer
/// than any other handler.
pub(super) async fn read_body(
    body: axum::body::Body,
    deadline: std::time::Duration,
) -> Result<axum::body::Bytes, BodyRefused> {
    http::read_bounded(body, COMPOSE_BODY_LIMIT, deadline).await
}

/// `POST /v1/compose` (order in the module notes).
async fn compose(State(state): State<Arc<Compose>>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    if !csrf::same_origin(&parts.headers, state.auth.origin()) {
        return http::cross_site();
    }
    // Review M1: the session first, so an anonymous caller spends nothing of
    // the long deadline (the body is not read until the member is known).
    let member = match member(&state.auth, &parts.headers).await {
        Ok(member) => member,
        Err(refusal) => return refusal,
    };
    let started = Instant::now();
    let key = format!("compose:{}:{}", member.organization(), member.principal());
    if let Err(retry_after) = state.auth.limits.admit(&[(&key, COMPOSE_MEMBER)]) {
        log_refused(&member, "too_many_requests", None, started);
        return http::too_many_requests(retry_after);
    }
    let bytes = match read_body(body, http::HANDLER_DEADLINE).await {
        Ok(bytes) => bytes,
        Err(BodyRefused::TooLarge) => {
            log_refused(&member, "payload_too_large", None, started);
            return http::payload_too_large();
        }
        Err(BodyRefused::Stalled) => {
            // A body that never arrives is answered as any refusal of this
            // member's request shape: neutrally, with nothing composed.
            log_refused(&member, "body_stalled", None, started);
            return http::not_found();
        }
    };
    let Some((intent, pin)) = body_request(&bytes).filter(|_| parts.uri.query().is_none()) else {
        log_refused(&member, "invalid_intent", None, started);
        return problem(StatusCode::UNPROCESSABLE_ENTITY, "invalid_intent");
    };
    let Some(stores) = state.auth.stores.clone() else {
        return http::not_found();
    };
    // APP-101: the pick answers now; the transform follows on the stream.
    match compose_instant(
        &stores,
        &state.composer,
        &member,
        &intent,
        &pin,
        Source::Canvas,
    )
    .await
    {
        Ok(First::Choose(choices)) => {
            let body = json!({
                "choices": choices.iter().map(|choice| json!({
                    "app_id": choice.app,
                    "title": choice.title,
                    "purpose": choice.purpose,
                })).collect::<Vec<_>>(),
            });
            match crate::admission::encode(&body) {
                Ok(bytes) => json_response(bytes),
                Err(_) => http::unavailable(),
            }
        }
        Ok(First::Placed(composed, tailor)) => {
            if let Some(tailor) = tailor {
                let composer = state.composer.clone();
                let stores = stores.clone();
                // APP-219 item 4: the transform outlives this answer on its
                // own task; it logs (`model.call`, `composer.transform_kept`)
                // under the id of the request that started it.
                tokio::spawn(crate::config::logs::in_current_request(async move {
                    tailor.run(&stores, &composer, &member).await;
                }));
            }
            let body = json!({
                "app_id": composed.app,
                "work_id": composed.work,
                "origin": composed.origin.as_str(),
                "title": composed.title,
                "tailoring": composed.tailoring.as_str(),
                // APP-116: the route's own time, for the canvas timing chip.
                "duration_ms": u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            });
            match crate::admission::encode(&body) {
                Ok(bytes) => json_response(bytes),
                Err(_) => http::unavailable(),
            }
        }
        Err(Refused::NotFound) => http::not_found(),
        Err(Refused::StoreUnavailable) => http::unavailable(),
        Err(Refused::ComposerUnavailable) => {
            problem(StatusCode::SERVICE_UNAVAILABLE, "composer_unavailable")
        }
        Err(Refused::CouldNotCompose(_)) => {
            problem(StatusCode::UNPROCESSABLE_ENTITY, "could_not_compose")
        }
        Err(Refused::DailyLimit) => super::model::daily_limit_for(&Caller::member(&member)),
    }
}
