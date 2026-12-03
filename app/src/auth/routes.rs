//! ADR-006 routes: `GET|POST /signin`, `GET|POST /signin/{handle}`,
//! `GET /auth/callback`, `GET /auth/pending`, `POST /auth/pending/resend`,
//! `POST /auth/signout`, `POST /auth/signout-all`, and the protected
//! workspace entry `GET /workspace`, and APP-074's `GET /invite` and `POST
//! /invite/validate` (`invite.rs`). Refusal order for a `POST`: fetch
//! metadata (403), then the limit (429), then the bounded body (413), then the
//! synchronizer token (403), and only then any hashing, database or provider
//! work. Every protected refusal is the uniform 404.
use super::{
    capability, cookies, csrf, invite, pending, pkce::Pkce, Auth, DeniedView, RecordLink, Route,
    SigninView, WorkspaceItem, WorkspaceView,
};
use crate::{
    http::{self, limits},
    storage::{
        handle_digest, Completion, Error, FlowKind, Lookup, OpenableWork, PendingAdmission,
        TrustedRequest,
    },
};
use axum::{
    body::Body,
    extract::{rejection::PathRejection, ConnectInfo, Path, Request, State},
    http::{header, request::Parts, HeaderValue, StatusCode},
    response::Response,
    routing::{get, post},
    Router,
};
use std::{net::SocketAddr, sync::Arc};

pub fn router(auth: Arc<Auth>) -> Router {
    Router::new()
        .route("/invite", get(invite::entry))
        .route("/invite/validate", post(invite::validate))
        .route("/signin", get(signin_page).post(signin_workspace_start))
        .route(
            "/signin/{handle}",
            get(signin_handle_page).post(signin_start),
        )
        .route("/auth/callback", get(callback))
        .route("/auth/pending", get(pending::page))
        .route("/auth/pending/resend", post(pending::resend))
        .route("/auth/signout", post(signout))
        .route("/auth/signout-all", post(signout_all))
        .route("/workspace", get(workspace))
        .with_state(auth)
}

pub(crate) fn peer(parts: &Parts) -> Option<SocketAddr> {
    parts
        .extensions
        .get::<ConnectInfo<SocketAddr>>()
        .map(|info| info.0)
}

/// Sets the response status only over a successful render; a render failure
/// keeps its own 500.
pub(crate) fn with_status(mut response: Response, status: StatusCode) -> Response {
    if response.status() == StatusCode::OK {
        *response.status_mut() = status;
    }
    response
}
pub(crate) fn add_cookie(response: &mut Response, value: HeaderValue) {
    response.headers_mut().append(header::SET_COOKIE, value);
}
pub(crate) fn clear_all(response: &mut Response) {
    for name in [
        cookies::PRELOGIN,
        cookies::PRE_ACCESS,
        cookies::SESSION,
        cookies::RUN,
        cookies::SHARED_SESSION,
        cookies::SHARED_PRELOGIN,
    ] {
        add_cookie(response, cookies::clear(name));
    }
}

/// A well-formed sign-in handle (no lookup: shape only).
fn handle_action(handle: &str) -> Option<String> {
    (handle.len() <= 64
        && (handle_digest(&super::aliases::canonical(handle)).is_some()
            || super::aliases::alias_shaped(handle)))
    .then(|| format!("/signin/{handle}"))
}

fn signin(auth: &Auth, action: Option<String>, failed: bool) -> Response {
    let response = auth.pages.signin(&SigninView { action, failed });
    if failed {
        with_status(response, StatusCode::BAD_REQUEST)
    } else {
        response
    }
}
/// The uniform neutral failure of the anonymous sign-in steps.
pub(crate) fn neutral_failure(auth: &Auth) -> Response {
    signin(auth, None, true)
}

/// APP-219: one refused sign-in, `auth.signin_refused`, decided at the start
/// (`POST /signin`) or at the return (`GET /auth/callback`), by its kind only:
/// never the handle, an address, a cookie or the provider's words.
pub(crate) fn signin_refused(stage: &'static str, kind: &'static str) {
    tracing::info!(
        event = "auth.signin_refused",
        stage,
        kind,
        "sign-in refused"
    );
}
/// APP-219: one refused admission, `admission.refused`: an invitation code
/// at entry (`invite`, `POST /invite/validate`) or a verified identity's
/// workspace admission at the return (`callback`), by its code only.
pub(crate) fn admission_refused(stage: &'static str, code: &'static str) {
    tracing::info!(
        event = "admission.refused",
        stage,
        code,
        "admission refused"
    );
}

/// The issuer whose closed-registry binding `registered` requires. A
/// configured sign-in provider names its own. The dev binary has none
/// (ADR-012): personas are minted locally, and the fixture issuer in that
/// binary's registry is the binding that is checked instead. A release build
/// with no provider registers nothing, so a missing provider cannot skip the
/// check.
pub(crate) fn registration_issuer(auth: &Auth) -> Option<&str> {
    if let Some(provider) = &auth.provider {
        return Some(provider.config.issuer.as_str());
    }
    #[cfg(feature = "dev-stand")]
    {
        Some(crate::dev::DEV_ISSUER)
    }
    #[cfg(not(feature = "dev-stand"))]
    {
        None
    }
}

/// APP-074 review M2: a cookie capability names an organization (its first
/// 16 bytes, not a secret) that the closed registry binds for the configured
/// issuer; anything else is refused before any database transaction.
pub(crate) fn registered(auth: &Auth, cookie: &str) -> bool {
    let (Some(issuer), Some(stores)) = (registration_issuer(auth), &auth.stores) else {
        return false;
    };
    crate::storage::capability_organization(cookie).is_some_and(|organization| {
        stores
            .workspace
            .provider_tenant(&organization, issuer)
            .is_some()
    })
}
/// Before a cookie lookup on `GET /workspace` or `GET /auth/pending`: the
/// class's failed-lookup budget (429) and the registry (the uniform 404,
/// counted as a failure), with no database work. A global budget is not
/// applied here: checked before the lookup it would refuse every member's
/// entry once anonymous failures spent it. `Some` is the refusal to answer.
pub(crate) fn before_lookup(auth: &Auth, class: &str, cookie: &str) -> Option<Response> {
    let key = format!("lookup:{class}");
    if let Err(retry) = auth
        .limits
        .would_admit(&[(&key, limits::LOOKUP_FAILURE_ADDRESS)])
    {
        tracing::info!(outcome = "limited", "auth.cookie_lookup");
        return Some(http::too_many_requests(retry));
    }
    if !registered(auth, cookie) {
        lookup_failed(auth, class);
        return Some(http::not_found());
    }
    None
}
/// One failed cookie lookup (no record, an unregistered organization)
/// counted against the class.
pub(crate) fn lookup_failed(auth: &Auth, class: &str) {
    let _ = auth
        .limits
        .admit(&[(&format!("lookup:{class}"), limits::LOOKUP_FAILURE_ADDRESS)]);
}

async fn signin_page(State(auth): State<Arc<Auth>>, request: Request) -> Response {
    let hint = if request.uri().query() == Some("switch=1") {
        None
    } else {
        cookies::read(request.headers(), cookies::ORGANIZATION_HINT)
    };
    signin(&auth, hint.as_deref().and_then(handle_action), false)
}

/// Treat a workspace address only as a local routing selector. Exact lexical
/// origin/path matching deliberately refuses URL parser repairs (userinfo,
/// dot segments, backslashes, percent escapes and alternate ports). No URL
/// supplied by a visitor is fetched or used as a redirect destination.
pub(crate) fn workspace_handle<'a>(value: &'a str, origin: &str) -> Option<&'a str> {
    if value.len() > 512 {
        return None;
    }
    let value = value.trim();
    let segment = if let Some(path) = value.strip_prefix(origin) {
        path.strip_prefix("/signin/")?
    } else if let Some(segment) = value.strip_prefix("/signin/") {
        segment
    } else {
        value
    };
    (handle_digest(segment).is_some() || super::aliases::alias_shaped(segment)).then_some(segment)
}
/// A path the extractor cannot decode (invalid percent-encoding or UTF-8)
/// is no handle at all: the same page as a malformed one, never axum's
/// plain-text rejection (APP-009 review m2).
fn handle_of(path: Result<Path<String>, PathRejection>) -> String {
    path.map(|Path(handle)| handle).unwrap_or_default()
}

async fn signin_handle_page(
    State(auth): State<Arc<Auth>>,
    path: Result<Path<String>, PathRejection>,
) -> Response {
    signin(&auth, handle_action(&handle_of(path)), false)
}

/// The fresh server-side flow and the PAR hand-off (ADR-006 `POST
/// /signin/{handle}`); `Err` is the uniform neutral failure, with its kind
/// for `auth.signin_refused` (APP-219).
async fn start(auth: &Auth, handle: &str, class: &str) -> Result<(String, String), &'static str> {
    let provider = auth.provider.as_ref().ok_or("unconfigured")?;
    let stores = auth.stores.as_ref().ok_or("unconfigured")?;
    let digest = handle_digest(&super::aliases::canonical(handle)).ok_or("malformed")?;
    let organization = stores
        .workspace
        .resolve_handle(&digest)
        .await
        .map_err(|_| "unavailable")?
        .ok_or("unknown_workspace")?;
    let Route {
        tenant_slug,
        client_id,
        ..
    } = provider.config.route(&organization).ok_or("unrouted")?;
    let pkce = Pkce::fresh().ok_or("unavailable")?;
    let sealed = auth
        .sealer
        .seal(&verifier_context(&organization), pkce.verifier.as_bytes())
        .ok_or("unavailable")?;
    let flow = stores
        .workspace
        .begin_flow(&organization, FlowKind::SignIn, &sealed, class)
        .await
        .map_err(|_| "unavailable")?
        .ok_or("flow_refused")?;
    match provider
        .client
        .par(
            tenant_slug,
            client_id,
            &provider.config.callback,
            &flow.state,
            &pkce.challenge,
            None,
        )
        .await
    {
        Ok(request_uri) => Ok((
            flow.cookie,
            provider
                .client
                .authorize_url(tenant_slug, client_id, &request_uri),
        )),
        Err(failure) => {
            tracing::info!(failure = ?failure, "auth.par");
            let _ = stores.workspace.discard_flow(&flow.cookie).await;
            Err("provider")
        }
    }
}
pub(crate) fn verifier_context(organization: &str) -> Vec<u8> {
    format!("forma:prelogin-verifier:v1\0{organization}").into_bytes()
}

async fn signin_start(
    State(auth): State<Arc<Auth>>,
    path: Result<Path<String>, PathRejection>,
    request: Request,
) -> Response {
    signin_attempt(auth, Some(handle_of(path)), request).await
}

async fn signin_workspace_start(State(auth): State<Arc<Auth>>, request: Request) -> Response {
    signin_attempt(auth, None, request).await
}

async fn signin_attempt(auth: Arc<Auth>, handle: Option<String>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    if !csrf::same_origin(&parts.headers, auth.origin()) {
        signin_refused("start", "cross_site");
        return http::cross_site();
    }
    let class = auth.address_class(&parts);
    if let Err(retry) = auth.limits.admit(&[
        (&format!("signin:{class}"), limits::SIGNIN_ADDRESS),
        ("signin:global", limits::SIGNIN_GLOBAL),
    ]) {
        signin_refused("start", "limited");
        return http::too_many_requests(retry);
    }
    let Some(fields) = http::form(body).await else {
        signin_refused("start", "too_large");
        return http::payload_too_large();
    };
    let malformed = |auth: &Auth| {
        signin_refused("start", "malformed");
        neutral_failure(auth)
    };
    let handle = match handle {
        Some(handle) => handle,
        None => match fields.as_slice() {
            [(name, value)] if name == "workspace" => {
                let Some(handle) = workspace_handle(value, auth.origin()) else {
                    return malformed(&auth);
                };
                handle.to_owned()
            }
            _ => return malformed(&auth),
        },
    };
    if handle_action(&handle).is_none() {
        return malformed(&auth);
    }
    match start(&auth, &handle, &class).await {
        Ok((cookie, location)) => {
            let mut response = http::see_other(&location);
            add_cookie(&mut response, cookies::set(cookies::PRELOGIN, &cookie));
            add_cookie(
                &mut response,
                cookies::set(cookies::ORGANIZATION_HINT, &handle),
            );
            response
        }
        Err(kind) => {
            signin_refused("start", kind);
            neutral_failure(&auth)
        }
    }
}

/// The two callback parameters, each exactly once and canonical.
pub(crate) fn callback_query(query: Option<&str>) -> Option<(String, String)> {
    let query = query?;
    if query.len() > 256 {
        return None;
    }
    let (mut code, mut state) = (None, None);
    for pair in query.split('&') {
        let (name, value) = pair.split_once('=')?;
        if !crate::storage::capability_shaped(value) {
            return None;
        }
        match name {
            "code" if code.is_none() => code = Some(value.to_owned()),
            "state" if state.is_none() => state = Some(value.to_owned()),
            _ => return None,
        }
    }
    Some((code?, state?))
}

enum Arrival {
    Pending(String),
    Workspace(String),
    /// The pre-access cookie, and the `admission.refused` code (APP-219).
    Denied(String, &'static str),
}

/// ADR-006 `GET /auth/callback`: consume the flow, exchange, verify, mint
/// the pre-access session, then admit or mint the workspace session. `Err`
/// is the neutral failure, with its kind for `auth.signin_refused`.
async fn arrive(
    auth: &Auth,
    cookie: &str,
    code: &str,
    state: &str,
) -> Result<Arrival, &'static str> {
    let provider = auth.provider.as_ref().ok_or("unconfigured")?;
    let stores = auth.stores.as_ref().ok_or("unconfigured")?;
    let flow = stores
        .workspace
        .complete_flow(cookie, state)
        .await
        .map_err(|_| "flow")?;
    let organization = flow.organization().to_owned();
    let verifier = auth
        .sealer
        .open(&verifier_context(&organization), flow.sealed_verifier())
        .and_then(|v| String::from_utf8(v).ok())
        .ok_or("flow")?;
    let route = provider.config.route(&organization).ok_or("unrouted")?;
    let expected_tenant = stores
        .workspace
        .provider_tenant(&organization, &provider.config.issuer)
        .ok_or("unrouted")?;
    let token = provider
        .client
        .exchange(
            &route.tenant_slug,
            &route.client_id,
            &provider.config.callback,
            code,
            &verifier,
        )
        .await
        .map_err(|failure| {
            tracing::info!(failure = ?failure, "auth.exchange");
            "exchange"
        })?;
    // From here a provider session exists: every refusal revokes it.
    let shaped = super::token_shaped(&token);
    let identity = if shaped {
        provider
            .verifier
            .verify(&token.access_token, &expected_tenant)
            .await
            .ok()
    } else {
        None
    };
    let Some(identity) = identity.filter(|identity| {
        identity.issuer == provider.config.issuer
            && identity.tenant_id == expected_tenant
            && identity.subject == token.user.id
            && identity.expires_at == token.expires_at
            && identity.expires_at.saturating_sub(identity.issued_at) == token.expires_in
    }) else {
        tracing::info!("auth.identity_refused");
        if shaped {
            let _ = provider
                .client
                .logout(&route.tenant_slug, &token.refresh_token)
                .await;
        }
        return Err("identity");
    };
    let Some(reference) = auth.vault.insert(&route.tenant_slug, &token) else {
        let _ = provider
            .client
            .logout(&route.tenant_slug, &token.refresh_token)
            .await;
        return Err("unavailable");
    };
    let email_verified = token.user.email_verified;
    drop(token);
    let started = match stores
        .workspace
        .mint_pre_access(&flow, &identity, email_verified, &reference)
        .await
    {
        Ok(started) => started,
        Err(_) => {
            if let Some((slug, refresh)) = auth.vault.take(&reference).await {
                let _ = provider.client.logout(&slug, &refresh).await;
            }
            return Err("unavailable");
        }
    };
    let refused_signup = match started.signup {
        Some(PendingAdmission::ReservationExpired) => Some("reservation_expired"),
        Some(PendingAdmission::Expired) => Some("expired"),
        Some(PendingAdmission::Revoked) => Some("revoked"),
        Some(PendingAdmission::Exhausted) => Some("exhausted"),
        _ => None,
    };
    if let Some(code) = refused_signup {
        return Ok(Arrival::Denied(started.cookie, code));
    }
    if !email_verified {
        return Ok(Arrival::Pending(started.cookie));
    }
    // A refusal here (no admission, a revoked entitlement under the fence, a
    // store failure) leaves the verified identity with the neutral denial.
    let outcome = match stores.workspace.complete_admission(&started.pre).await {
        Ok(Completion::Member(member)) => stores
            .workspace
            .mint_session(&started.pre, &member)
            .await
            .map(Some),
        Ok(Completion::Denied) => Ok(None),
        Err(error) => Err(error),
    };
    match outcome {
        Ok(Some(session)) => Ok(Arrival::Workspace(session)),
        Ok(None) => {
            tracing::info!("auth.admission_denied");
            Ok(Arrival::Denied(started.cookie, "denied"))
        }
        Err(error) => {
            tracing::info!(code = %error, "auth.mint_refused");
            Ok(Arrival::Denied(started.cookie, "session_refused"))
        }
    }
}

async fn callback(State(auth): State<Arc<Auth>>, request: Request) -> Response {
    let (parts, _) = request.into_parts();
    // APP-074 review M2: redemption (ADR-003 §public entry) is limited per
    // address class and across the service before the query, the cookie or
    // any database work; a refusal consumes no flow, so the return can be
    // retried after `Retry-After`.
    let class = auth.address_class(&parts);
    if let Err(retry) = auth.limits.admit(&[
        (&format!("callback:{class}"), limits::CALLBACK_ADDRESS),
        ("callback:global", limits::CALLBACK_GLOBAL),
    ]) {
        tracing::info!(outcome = "limited", "auth.callback");
        signin_refused("return", "limited");
        let mut response = with_status(
            auth.pages.signin(&SigninView {
                action: None,
                failed: true,
            }),
            StatusCode::TOO_MANY_REQUESTS,
        );
        response.headers_mut().insert(
            header::RETRY_AFTER,
            HeaderValue::from_str(&retry.max(1).to_string()).expect("decimal"),
        );
        return response;
    }
    let failed = |auth: &Auth| {
        let mut response = neutral_failure(auth);
        add_cookie(&mut response, cookies::clear(cookies::PRELOGIN));
        response
    };
    let (Some((code, state)), Some(cookie)) = (
        callback_query(parts.uri.query()),
        cookies::read(&parts.headers, cookies::PRELOGIN),
    ) else {
        signin_refused("return", "malformed");
        return failed(&auth);
    };
    // An organization the closed registry does not bind has no flow.
    if !registered(&auth, &cookie) {
        signin_refused("return", "unregistered");
        return failed(&auth);
    }
    let arrival = arrive(&auth, &cookie, &code, &state).await;
    // One pre-access record and one workspace session per browser: a new
    // arrival replaces (destroys and revokes) the records the browser's
    // earlier cookies named; an earlier workspace session ends exactly as a
    // sign-out does, with its epoch advance (APP-009 review m1).
    if let (Ok(_), Some(stores)) = (&arrival, &auth.stores) {
        if let Some(earlier) = cookies::read(&parts.headers, cookies::PRE_ACCESS) {
            if let Ok(Some(ended)) = stores.workspace.destroy_pre_access(&earlier).await {
                auth.revoke(&ended).await;
            }
        }
        if let Some(earlier) = cookies::read(&parts.headers, cookies::SESSION) {
            match stores.workspace.sign_out(&earlier).await {
                Ok(Some(signed)) => {
                    tracing::info!(epoch = signed.epoch, "auth.superseded");
                    auth.revoke(&signed.ended).await;
                }
                Ok(None) => {}
                Err(error) => tracing::info!(code = %error, "auth.supersede_failed"),
            }
        }
    }
    match arrival {
        Ok(Arrival::Pending(pre)) => {
            let mut response = http::see_other("/auth/pending");
            add_cookie(&mut response, cookies::clear(cookies::PRELOGIN));
            add_cookie(&mut response, cookies::clear(cookies::SESSION));
            add_cookie(&mut response, cookies::set(cookies::PRE_ACCESS, &pre));
            response
        }
        Ok(Arrival::Workspace(session)) => {
            let mut response = http::see_other("/workspace");
            add_cookie(&mut response, cookies::clear(cookies::PRELOGIN));
            add_cookie(&mut response, cookies::clear(cookies::PRE_ACCESS));
            add_cookie(&mut response, cookies::set(cookies::SESSION, &session));
            response
        }
        Ok(Arrival::Denied(pre, code)) => {
            admission_refused("callback", code);
            let mut response = denied(&auth, &pre);
            add_cookie(&mut response, cookies::clear(cookies::PRELOGIN));
            add_cookie(&mut response, cookies::clear(cookies::SESSION));
            add_cookie(&mut response, cookies::set(cookies::PRE_ACCESS, &pre));
            response
        }
        Err(kind) => {
            signin_refused("return", kind);
            failed(&auth)
        }
    }
}

/// ADR-006: a verified identity with no admission: sign-out only.
pub(crate) fn denied(auth: &Auth, pre_cookie: &str) -> Response {
    with_status(
        auth.pages.denied(&DeniedView {
            csrf_signout: auth.csrf.token(csrf::Form::SignOut, pre_cookie),
        }),
        StatusCode::FORBIDDEN,
    )
}

/// One listed work as the page shows it (APP-076 G9): the work page
/// `/w/{app}/{work}` and, with `record_write`, the APP-013 record page
/// `/work/{app}/{work}/records/{collection}/{record}` of a fresh record id
/// minted per render (a canonical UUID v4, which the record page shows as an
/// absent record at version 0 with its `create` form).
pub(crate) fn workspace_item(work: &OpenableWork) -> WorkspaceItem {
    let (app, id) = (&work.app, &work.work);
    let records = if work.can_write {
        work.collections
            .iter()
            .filter_map(|(collection, schema)| {
                Some(RecordLink {
                    label: format!("New {schema} record"),
                    href: format!(
                        "/work/{app}/{id}/records/{collection}/{}",
                        capability::random_uuid()?
                    ),
                })
            })
            .collect()
    } else {
        Vec::new()
    };
    WorkspaceItem {
        title: work.title.clone(),
        href: format!("/w/{app}/{id}"),
        records,
        catalog: work.catalog,
    }
}
/// The member's openable works; a denial or a store failure is the empty
/// listing (the page's neutral "nothing to open yet"), so the entry and its
/// sign-out stay reachable and nothing about the refusal is shown.
async fn listing(auth: &Auth, request: &TrustedRequest) -> Vec<WorkspaceItem> {
    let Some(stores) = &auth.stores else {
        return Vec::new();
    };
    match stores.data.openable_works(request).await {
        Ok(works) => works.iter().map(workspace_item).collect(),
        Err(Error::Denied) => Vec::new(),
        Err(error) => {
            tracing::info!(code = %error, "workspace.listing_unavailable");
            Vec::new()
        }
    }
}

/// The protected workspace entry: a live workspace session, the uniform 404
/// for no, an unknown, an ended or a refused session, 409 `busy` with
/// `Retry-After` when the lookup waited past `lock_timeout` on the member's
/// row (D7.9, APP-086), or 503 when the workspace store itself is
/// unavailable or saturated (the APP-012 query routes answer the same).
async fn workspace(State(auth): State<Arc<Auth>>, request: Request) -> Response {
    let (parts, _) = request.into_parts();
    let Some(cookie) = cookies::read(&parts.headers, cookies::SESSION) else {
        return http::not_found();
    };
    let class = auth.address_class(&parts);
    if let Some(refused) = before_lookup(&auth, &class, &cookie) {
        return refused;
    }
    let Some(stores) = &auth.stores else {
        return http::not_found();
    };
    let live = |reference: &str| auth.vault.contains(reference);
    match stores.workspace.resolve_session(&cookie, &live).await {
        Ok(Lookup::Live(request)) => {
            let items = listing(&auth, &request).await;
            auth.pages.workspace(&WorkspaceView {
                csrf_signout: auth.csrf.token(csrf::Form::SignOut, &cookie),
                csrf_signout_all: auth.csrf.token(csrf::Form::SignOutAll, &cookie),
                items,
            })
        }
        Ok(Lookup::Ended(ended)) => {
            auth.revoke(&ended).await;
            http::not_found()
        }
        Ok(Lookup::Absent) => {
            lookup_failed(&auth, &class);
            http::not_found()
        }
        // D7.9 (APP-086): the cookie named a stored session and its member
        // row is held; not a failed lookup, so it is not counted as one.
        Ok(Lookup::Busy) => http::busy(),
        Err(Error::Denied) => http::not_found(),
        Err(_) => http::unavailable(),
    }
}

/// The submitted synchronizer token: `None` for an oversize body (413),
/// `Some("")` when the form carries none or other fields.
async fn body_token(body: Body) -> Option<String> {
    let fields = http::form(body).await?;
    Some(csrf::submitted(&fields).unwrap_or_default().to_owned())
}

/// ADR-006 `POST /auth/signout` (any session; idempotent). The workspace
/// record is destroyed with the epoch advance first, then the provider token.
async fn signout(State(auth): State<Arc<Auth>>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    if !csrf::same_origin(&parts.headers, auth.origin()) {
        return http::cross_site();
    }
    let session = cookies::read(&parts.headers, cookies::SESSION);
    let pre = cookies::read(&parts.headers, cookies::PRE_ACCESS);
    let shared = cookies::read(&parts.headers, cookies::SHARED_SESSION);
    let Some(token) = body_token(body).await else {
        return http::payload_too_large();
    };
    let done = || {
        let mut response = http::see_other("/");
        clear_all(&mut response);
        response
    };
    if session.is_none() && pre.is_none() && shared.is_none() {
        return done();
    }
    let tied = session
        .iter()
        .chain(pre.iter())
        .any(|cookie| auth.csrf.verify(csrf::Form::SignOut, cookie, &token));
    if !tied {
        return http::cross_site();
    }
    if super::shared::end_browser(&auth, &parts.headers)
        .await
        .is_err()
    {
        return http::unavailable();
    }
    if let Some(stores) = &auth.stores {
        if let Some(cookie) = &session {
            match stores.workspace.sign_out(cookie).await {
                Ok(Some(signed)) => {
                    tracing::info!(epoch = signed.epoch, "auth.sign_out");
                    auth.revoke(&signed.ended).await;
                }
                Ok(None) => {}
                Err(_) => return http::unavailable(),
            }
        }
        if let Some(cookie) = &pre {
            match stores.workspace.destroy_pre_access(cookie).await {
                Ok(Some(ended)) => auth.revoke(&ended).await,
                Ok(None) => {}
                Err(_) => return http::unavailable(),
            }
        }
    }
    done()
}

/// ADR-006 `POST /auth/signout-all` (workspace session): every session of
/// the member in this organization, one epoch advance.
async fn signout_all(State(auth): State<Arc<Auth>>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    if !csrf::same_origin(&parts.headers, auth.origin()) {
        return http::cross_site();
    }
    let Some(cookie) = cookies::read(&parts.headers, cookies::SESSION) else {
        return http::not_found();
    };
    let Some(token) = body_token(body).await else {
        return http::payload_too_large();
    };
    if !auth.csrf.verify(csrf::Form::SignOutAll, &cookie, &token) {
        return http::cross_site();
    }
    let Some(stores) = &auth.stores else {
        return http::not_found();
    };
    let live = |reference: &str| auth.vault.contains(reference);
    let request = match stores.workspace.resolve_session(&cookie, &live).await {
        Ok(Lookup::Live(request)) => request,
        Ok(Lookup::Ended(ended)) => {
            auth.revoke(&ended).await;
            return http::not_found();
        }
        Ok(Lookup::Busy) => return http::busy(),
        Ok(Lookup::Absent) | Err(_) => return http::not_found(),
    };
    match stores.workspace.sign_out_all(&request).await {
        Ok((epoch, ended)) => {
            tracing::info!(epoch, sessions = ended.len(), "auth.sign_out_all");
            for record in &ended {
                auth.revoke(record).await;
            }
            if super::shared::end_browser(&auth, &parts.headers)
                .await
                .is_err()
            {
                return http::unavailable();
            }
            let mut response = http::see_other("/");
            clear_all(&mut response);
            response
        }
        Err(_) => http::unavailable(),
    }
}

#[cfg(test)]
mod registration_tests {
    use super::registration_issuer;
    use crate::auth::tests::TestPages;
    use crate::auth::Auth;
    use std::sync::Arc;

    #[test]
    fn a_release_build_without_a_provider_names_no_issuer() {
        let auth = Auth::new(None, None, Arc::new(TestPages)).unwrap();
        #[cfg(not(feature = "dev-stand"))]
        assert!(registration_issuer(&auth).is_none());
        #[cfg(feature = "dev-stand")]
        assert_eq!(registration_issuer(&auth), Some(crate::dev::DEV_ISSUER));
    }
}
