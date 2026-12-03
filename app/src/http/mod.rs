//! The shared HTTP contract (ADR-007 D7.14, D7.15; design §9; ADR-006):
//! `application/problem+json` refusals carrying only a stable `code`, the
//! uniform 404 for unknown and protected paths alike, `no-store` and
//! `nosniff` on every non-page response, form bodies bounded at 4 KiB and
//! JSON bodies at 64 KiB (256 KiB on the command route) with 413
//! `payload_too_large`, and the 5 s handler deadline. APP-009 added what its
//! routes need; APP-074 adds the invitation limits, the JSON bounds and the
//! trusted-proxy restriction to the load balancer's peers.
pub mod allowances;
pub mod errors;
pub mod limits;
pub mod proxy;

use axum::{
    body::{to_bytes, Body},
    extract::{FromRequestParts, MatchedPath, Path, Request},
    http::{header, request::Parts, HeaderMap, HeaderValue, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    Router,
};
use std::time::Duration;

/// D7.14: auth and admission forms.
pub const FORM_BODY_LIMIT: usize = 4096;
/// D7.14: JSON query routes.
pub const JSON_BODY_LIMIT: usize = 64 * 1024;
/// D7.14: the JSON command route (32 values of up to 2,000 characters).
pub const COMMAND_BODY_LIMIT: usize = 256 * 1024;
/// D7.14: every handler.
pub const HANDLER_DEADLINE: Duration = Duration::from_secs(5);

/// How a bounded body read ended short of bytes.
#[derive(Debug, Eq, PartialEq)]
pub enum BodyRefused {
    /// More than the bound, or the stream failed.
    TooLarge,
    /// The bytes did not arrive within the deadline (composer review M1).
    Stalled,
}

/// A request body of at most `limit` bytes arriving within `deadline`: a
/// caller that trickles or stalls holds a route no longer than any other
/// handler. Routes read it only after the session check, so an anonymous
/// caller spends nothing.
pub async fn read_bounded(
    body: Body,
    limit: usize,
    deadline: Duration,
) -> Result<axum::body::Bytes, BodyRefused> {
    match tokio::time::timeout(deadline, to_bytes(body, limit)).await {
        Ok(Ok(bytes)) => Ok(bytes),
        Ok(Err(_)) => Err(BodyRefused::TooLarge),
        Err(_) => Err(BodyRefused::Stalled),
    }
}

/// `Cache-Control: no-store`, `X-Content-Type-Options: nosniff` and
/// `Referrer-Policy: no-referrer` (a redirect may carry a front-channel
/// capability such as fAuth's `request_uri`).
pub fn secure(headers: &mut HeaderMap) {
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
}

/// A design §9 refusal: status, `application/problem+json`,
/// `{"code":…,"status":…}` as forma-json-v1 (contract `problem` requires
/// `status` for every code; APP-013 review M2).
pub fn problem(status: StatusCode, code: &'static str) -> Response {
    problem_with(status, code, serde_json::Value::Null)
}
/// A design §9 refusal carrying its class-specific authorized members
/// (ADR-007 D7.15: the recovery view on 409, the current revision on 412):
/// `status`, `code` and `extra`'s members, as forma-json-v1 (contract
/// `problem`). A member that is not forma-json-v1 makes the answer a plain
/// `unavailable`, never a partial body.
pub fn problem_with(status: StatusCode, code: &'static str, extra: serde_json::Value) -> Response {
    let mut body = serde_json::Map::new();
    body.insert("status".into(), serde_json::Value::from(status.as_u16()));
    body.insert("code".into(), serde_json::Value::from(code));
    if let serde_json::Value::Object(members) = extra {
        body.extend(members);
    }
    let Ok(bytes) = crate::admission::encode(&serde_json::Value::Object(body)) else {
        return unavailable();
    };
    let mut response = (status, bytes).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/problem+json"),
    );
    secure(response.headers_mut());
    response
}
/// The uniform refusal: unknown, anonymous, pre-access, expired, revoked and
/// foreign callers of a protected route are indistinguishable (ADR-006).
pub fn not_found() -> Response {
    problem(StatusCode::NOT_FOUND, "not_found")
}
/// ADR-006: a failed fetch-metadata or synchronizer-token check.
pub fn cross_site() -> Response {
    problem(StatusCode::FORBIDDEN, "cross_site")
}
/// ADR-021 (APP-226): a viewer's request for a write, share, connect or AI
/// route; the member is known and current, their role is read-only.
pub fn viewer_read_only() -> Response {
    problem(StatusCode::FORBIDDEN, "viewer_read_only")
}
pub fn payload_too_large() -> Response {
    problem(StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large")
}
/// A store or provider outage, or the handler deadline (design §9: 503).
pub fn unavailable() -> Response {
    problem(StatusCode::SERVICE_UNAVAILABLE, "unavailable")
}
/// A server-side limit (ADR-006 limits; design §9: 429 with `Retry-After`).
pub fn too_many_requests(retry_after: u64) -> Response {
    let mut response = problem(StatusCode::TOO_MANY_REQUESTS, "too_many_requests");
    response.headers_mut().insert(
        header::RETRY_AFTER,
        HeaderValue::from_str(&retry_after.max(1).to_string()).expect("decimal"),
    );
    response
}
/// How long a `busy` answer asks the caller to wait (ADR-007 D7.9).
pub const BUSY_RETRY_SECONDS: u64 = 2;
/// ADR-007 D7.9: a request that waited past `lock_timeout` on an
/// authorization fence, such as session resolution while an operator
/// membership change holds the member's row (APP-086). 409 `busy` with
/// `retry_after_seconds` in the body (contract `problem`) and the same
/// seconds in `Retry-After`. Nothing was judged or written; the same request
/// may be sent again.
pub fn busy() -> Response {
    let mut response = problem_with(
        StatusCode::CONFLICT,
        "busy",
        serde_json::json!({"retry_after_seconds": BUSY_RETRY_SECONDS}),
    );
    response
        .headers_mut()
        .insert(header::RETRY_AFTER, HeaderValue::from(BUSY_RETRY_SECONDS));
    response
}
/// `303 See Other` with the security headers.
pub fn see_other(location: &str) -> Response {
    let mut response = StatusCode::SEE_OTHER.into_response();
    if let Ok(value) = HeaderValue::from_str(location) {
        response.headers_mut().insert(header::LOCATION, value);
    }
    secure(response.headers_mut());
    response
}

/// Router fallback and method-mismatch answer: the uniform 404.
pub async fn fallback() -> Response {
    not_found()
}

/// The binary's composition of a product router (APP-076 G8): the uniform
/// 404 for unknown paths and for a method the matched route does not serve,
/// the D7.14 handler deadline, and no `Allow` header on any answer. axum's
/// method router adds `Allow` to whatever its method-mismatch fallback
/// returns, after every layer of the inner router, so a wrong method on an
/// existing route would differ from an unknown path by that one header and
/// disclose the route's shape; the outer router removes it, making the two
/// byte-identical (ADR-006; ADR-007 D7.9). No route of this service answers
/// `OPTIONS` or `405`, so no answer needs `Allow`.
pub fn uniform(router: Router) -> Router {
    let inner = router
        .fallback(fallback)
        .method_not_allowed_fallback(fallback)
        .layer(middleware::from_fn(deadline))
        .layer(middleware::from_fn(server_errors));
    Router::new()
        .fallback_service(inner)
        .layer(middleware::from_fn(errors::error_pages))
        .layer(middleware::map_response(finish))
        .layer(middleware::from_fn(request_id))
}
/// APP-215 (infrastructure review M4): `Strict-Transport-Security` on every
/// answer of the service, one year with subdomains and no `preload`. The
/// service is HTTPS-only behind the load balancer (no port-80 listener), but
/// without this header a browser told `http://beta.getforma.dev` by a captive
/// portal or a link tries plaintext first. It is set on the outermost layer
/// so the uniform 404, every refusal, page, asset and JSON answer carries it;
/// a browser ignores the header on a plain-HTTP answer, so the loopback dev
/// listeners are unaffected.
pub const STRICT_TRANSPORT_SECURITY: &str = "max-age=31536000; includeSubDomains";
/// `uniform`, plus routes that wait on an external model and so run under
/// `COMPOSE_DEADLINE` instead of the D7.14 handler deadline (APP-093's
/// `POST /v1/compose`; ADR-011 §4 relaxes the deadline for that one route).
/// Those routes keep every other property: a method mismatch on them is the
/// uniform 404 and no answer carries `Allow` (the `long` router answers the
/// whole `long_path` as one service, so its method router's `Allow` is
/// removed by the outer layer like the inner router's).
#[cfg(test)]
pub fn uniform_with(router: Router, long_path: &'static str, long: Router) -> Router {
    uniform_with_many(router, vec![(long_path, long)])
}
/// `uniform_with` for several long-deadline paths (ADR-011 scenarios: the
/// composer's `/v1/compose` and the action path's `/v1/act` both wait on a
/// model). Each path is one service under `long_deadline`.
pub fn uniform_with_many(router: Router, long: Vec<(&'static str, Router)>) -> Router {
    let inner = router
        .fallback(fallback)
        .method_not_allowed_fallback(fallback)
        .layer(middleware::from_fn(deadline))
        .layer(middleware::from_fn(server_errors));
    let mut outer = Router::new();
    let any_long = !long.is_empty();
    for (path, long) in long {
        let long = long
            .fallback(fallback)
            .method_not_allowed_fallback(fallback)
            .layer(middleware::from_fn(long_deadline));
        outer = outer.route_service(path, long.into_service::<Body>());
    }
    // APP-219: a long path's server errors are logged here, under the path
    // it is mounted at; inside, axum would append the inner router's own
    // template to it (`MatchedPath` concatenates through `route_service`).
    if any_long {
        outer = outer.route_layer(middleware::from_fn(server_errors));
    }
    outer
        .fallback_service(inner)
        .layer(middleware::from_fn(errors::error_pages))
        .layer(middleware::map_response(finish))
        .layer(middleware::from_fn(request_id))
}
/// The pass over every answer just inside `request_id`, which is the
/// outermost layer: no `Allow` (G8) and the transport security header
/// (APP-215). Inside `finish`, APP-217's `errors::error_pages` gives a browser
/// navigation the themed page for a covered refusal; `finish` runs after it,
/// so that page carries HSTS and no `Allow` like the JSON.
async fn finish(mut response: Response) -> Response {
    response.headers_mut().remove(header::ALLOW);
    response.headers_mut().insert(
        header::STRICT_TRANSPORT_SECURITY,
        HeaderValue::from_static(STRICT_TRANSPORT_SECURITY),
    );
    response
}

/// APP-219 item 4: the response header carrying the request's id.
pub const REQUEST_ID: header::HeaderName = header::HeaderName::from_static("x-request-id");

/// APP-219 item 4, the outermost pass: every request gets a fresh id,
/// generated here (32 lowercase hex digits, 128 random bits), every line it
/// logs carries it as `request_id` (`config::logs::in_request`), and every
/// answer (page, JSON, refusal, themed error page or 5xx) sends it back as
/// `x-request-id`, so the id a user reports finds the request's lines.
///
/// An incoming `x-request-id` is ignored, never echoed or logged: the id is
/// the service's own, so a caller can neither forge another request's id nor
/// put its own text into a log line or a header. The header is appended last,
/// after `finish`, with the same name on every answer, so the uniform 404's
/// header order is unchanged (only the value differs, as `Date` does).
///
/// The id is scoped to the request's own task. `config::logs::in_request`
/// names what that leaves out: spawned work not carried with
/// `in_current_request`, the events pump, and a streaming body polled after
/// this pass has returned.
pub async fn request_id(request: Request, next: Next) -> Response {
    let id = new_request_id();
    let mut response = crate::config::logs::in_request(id.clone(), next.run(request)).await;
    if let Ok(value) = HeaderValue::from_str(&id) {
        response.headers_mut().insert(REQUEST_ID, value);
    }
    response
}
/// A fresh request id: 16 bytes from the system's random source, as hex.
/// Should that source ever fail, a process counter keeps ids distinct (an id
/// is a log key, not a secret).
fn new_request_id() -> String {
    use ring::rand::SecureRandom as _;
    static FALLBACK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let mut bytes = [0u8; 16];
    if ring::rand::SystemRandom::new().fill(&mut bytes).is_err() {
        let count = FALLBACK.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        bytes[8..].copy_from_slice(&count.to_be_bytes());
    }
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
/// A well-formed request id, as this service generates them.
pub fn is_request_id(value: &str) -> bool {
    value.len() == 32
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// The value `fixed_request_id` puts in place of an answer's request id.
pub const FIXED_REQUEST_ID: &str = "<request-id>";
/// Test support for the uniform-refusal checks (APP-219): an answer's headers,
/// in their own order, with its request id checked and replaced by
/// `FIXED_REQUEST_ID`, so whole header sets compare across answers. The id is
/// fresh on every answer, like `Date`, and says nothing about the case that
/// was answered; any other difference of name, value, count or order still
/// shows, and so does an answer that lost its id.
///
/// Panics unless the headers carry exactly one `x-request-id` and it is
/// well-formed (`is_request_id`). Takes any header iterator (`&HeaderMap`, or
/// one filtered of `Date`); the map is rebuilt, never edited in place, because
/// `HeaderMap::remove` moves the last header and the order is on the wire.
#[track_caller]
pub fn fixed_request_id<'a>(
    headers: impl IntoIterator<Item = (&'a header::HeaderName, &'a HeaderValue)>,
) -> HeaderMap {
    let mut fixed = HeaderMap::new();
    let mut ids = 0;
    for (name, value) in headers {
        if name == REQUEST_ID {
            assert!(
                value.to_str().is_ok_and(is_request_id),
                "a malformed request id: {value:?}"
            );
            ids += 1;
            fixed.append(name.clone(), HeaderValue::from_static(FIXED_REQUEST_ID));
        } else {
            fixed.append(name.clone(), value.clone());
        }
    }
    assert_eq!(ids, 1, "exactly one request id on every answer: {fixed:?}");
    fixed
}

/// A path extractor whose every rejection is the uniform 404 (APP-076 G7):
/// a segment that does not percent-decode to UTF-8, or does not deserialize
/// into `T`, names no resource, so a protected route answers it exactly as an
/// unknown path, never with axum's `400 text/plain` (which carries none of
/// the security headers). Every product route with path parameters extracts
/// through this; `GET|POST /signin/{handle}` is anonymous and keeps its
/// neutral sign-in page for an undecodable handle (APP-009 review m2).
pub struct UniformPath<T>(pub T);
impl<T, S> FromRequestParts<S> for UniformPath<T>
where
    T: serde::de::DeserializeOwned + Send,
    S: Send + Sync,
{
    type Rejection = Response;
    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Response> {
        match Path::<T>::from_request_parts(parts, state).await {
            Ok(Path(value)) => Ok(Self(value)),
            Err(_) => Err(not_found()),
        }
    }
}

/// D7.14 handler deadline; a request that outlives it is unavailable.
pub async fn deadline(request: Request, next: Next) -> Response {
    // APP-108: the folder routes that parse, normalize or call a model run
    // under the composer's deadline (their paths carry ids, so they cannot
    // be `uniform_with_many`'s static long paths).
    let budget = if crate::boxes::routes::long_path(request.uri().path())
        || crate::boxes::data_copy::long_path(request.uri().path())
        || crate::actions::assistant::long_path(request.uri().path())
    {
        COMPOSE_DEADLINE
    } else {
        HANDLER_DEADLINE
    };
    tokio::time::timeout(budget, next.run(request))
        .await
        .unwrap_or_else(|_| unavailable())
}
/// APP-219: every 5xx a route answers (the handler's own, or the deadline's
/// 503 just inside this layer) is logged once as `http.server_error`, with
/// the status and the route **template** axum matched (`MatchedPath`, such
/// as `/w/{app}/{work}`), never the raw path, which can carry an identifier
/// or a capability; a request no route matched logs `unmatched`. Logging
/// only: the answer, its headers included, is passed on untouched (the
/// uniform 404 compares headers, `errors.rs`). A 503 that carries
/// [`NotReady`] is a readiness state, not a fault, and is not logged here.
pub async fn server_errors(request: Request, next: Next) -> Response {
    let route = request.extensions().get::<MatchedPath>().cloned();
    let method = request.method().clone();
    let response = next.run(request).await;
    let status = response.status();
    if status.is_server_error() && response.extensions().get::<NotReady>().is_none() {
        tracing::error!(
            event = "http.server_error",
            status = status.as_u16(),
            route = route.as_ref().map_or(UNMATCHED, MatchedPath::as_str),
            method = method.as_str(),
            "the service answered a server error"
        );
    }
    response
}
/// APP-233: marks `/health/ready`'s 503, which says the service is not ready
/// (a credential refresh being re-checked, or credentials that fail), so
/// [`server_errors`] leaves it out of `http.server_error`. Readiness logs its
/// own changes as `readiness.changed`.
#[derive(Clone, Copy, Debug)]
pub struct NotReady;
/// `/health/ready`'s answer: 200, or 503 marked [`NotReady`].
pub fn readiness(ready: bool) -> Response {
    if ready {
        StatusCode::OK.into_response()
    } else {
        let mut response = StatusCode::SERVICE_UNAVAILABLE.into_response();
        response.extensions_mut().insert(NotReady);
        response
    }
}
/// The `route` of a server error no route matched.
pub const UNMATCHED: &str = "unmatched";
/// The composer's deadline (APP-093): the whole `POST /v1/compose`, model
/// calls included.
pub const COMPOSE_DEADLINE: Duration = crate::composer::COMPOSE_DEADLINE;
async fn long_deadline(request: Request, next: Next) -> Response {
    tokio::time::timeout(COMPOSE_DEADLINE, next.run(request))
        .await
        .unwrap_or_else(|_| unavailable())
}

/// An `application/x-www-form-urlencoded` body of at most 4 KiB, as pairs.
/// `None` (anything larger) is answered with 413 `payload_too_large`; the
/// caller judges the fields.
pub async fn form(body: Body) -> Option<Vec<(String, String)>> {
    let bytes = to_bytes(body, FORM_BODY_LIMIT).await.ok()?;
    Some(url::form_urlencoded::parse(&bytes).into_owned().collect())
}

/// A request body of at most `limit` bytes (`JSON_BODY_LIMIT` or
/// `COMMAND_BODY_LIMIT` for the JSON routes). `None` (anything larger) is
/// answered with 413 `payload_too_large`; the caller parses the bytes.
pub async fn bounded(body: Body, limit: usize) -> Option<axum::body::Bytes> {
    to_bytes(body, limit).await.ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ADR-007 D7.9 (APP-086): the one busy answer of a session route. 409
    /// `busy`, the same seconds in the body and in `Retry-After`, the
    /// security headers of every refusal, and a body the contract's
    /// `problem` definition accepts.
    #[tokio::test]
    async fn busy_is_409_with_retry_after_in_the_header_and_the_body() {
        let response = busy();
        assert_eq!(response.status(), StatusCode::CONFLICT);
        assert_eq!(response.headers()[header::RETRY_AFTER], "2");
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "application/problem+json"
        );
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        assert_eq!(
            response.headers()[header::X_CONTENT_TYPE_OPTIONS],
            "nosniff"
        );
        assert!(response.headers().get(header::SET_COOKIE).is_none());
        let bytes = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .unwrap();
        assert_eq!(
            bytes.as_ref(),
            b"{\"code\":\"busy\",\"retry_after_seconds\":2,\"status\":409}"
        );
        let value = crate::admission::decode(&bytes).unwrap();
        crate::admission::validate::admit_problem(&value).expect("contract problem");
    }

    /// APP-219: a 5xx is logged as `http.server_error` with the route
    /// template, never the raw path (a marker in the path appears in no
    /// line), on the short and the long-deadline routers alike; a request no
    /// route matched logs `unmatched`; other statuses log nothing; and the
    /// answer's headers are those of the same router without the layer.
    #[tokio::test]
    async fn a_server_error_logs_the_route_template_never_the_raw_path() {
        use axum::routing::get;
        use tower::ServiceExt;
        const MARKER: &str = "zq7-path-marker-4417";
        let lines = crate::config::logs::testing::Lines::default();
        let _logs = tracing::subscriber::set_default(lines.subscriber());
        let boom = || async { (StatusCode::INTERNAL_SERVER_ERROR, "boom").into_response() };
        let app = uniform_with_many(
            Router::new()
                .route("/v1/boom/{id}", get(boom))
                .route("/v1/fine/{id}", get(|| async { StatusCode::OK })),
            vec![(
                "/v1/long/{id}",
                Router::new().route("/v1/long/{id}", get(|| async { unavailable() })),
            )],
        );
        let request = |path: String| Request::builder().uri(path).body(Body::empty()).unwrap();
        let boomed = app
            .clone()
            .oneshot(request(format!("/v1/boom/{MARKER}")))
            .await
            .unwrap();
        assert_eq!(boomed.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let long = app
            .clone()
            .oneshot(request(format!("/v1/long/{MARKER}")))
            .await
            .unwrap();
        assert_eq!(long.status(), StatusCode::SERVICE_UNAVAILABLE);
        for path in [format!("/v1/fine/{MARKER}"), format!("/nowhere/{MARKER}")] {
            let answer = app.clone().oneshot(request(path)).await.unwrap();
            assert!(!answer.status().is_server_error());
        }
        // A 5xx no route matched (a fallback of its own here: the uniform
        // fallback is a 404).
        let unrouted = Router::new()
            .fallback(|| async { StatusCode::BAD_GATEWAY })
            .layer(middleware::from_fn(server_errors))
            .oneshot(request(format!("/{MARKER}")))
            .await
            .unwrap();
        assert_eq!(unrouted.status(), StatusCode::BAD_GATEWAY);
        let text = lines.text();
        assert!(!text.contains(MARKER), "no raw path is logged: {text}");
        let events = lines.events("http.server_error");
        let seen: Vec<(u64, &str)> = events
            .iter()
            .map(|e| (e["status"].as_u64().unwrap(), e["route"].as_str().unwrap()))
            .collect();
        assert_eq!(
            seen,
            [
                (500, "/v1/boom/{id}"),
                (503, "/v1/long/{id}"),
                (502, UNMATCHED)
            ],
            "{text}"
        );
        assert!(events
            .iter()
            .all(|e| e["level"] == "ERROR" && e["method"] == "GET"));
        // Logging only: the same answer, headers included, without the layer.
        let bare = Router::new()
            .route("/v1/boom/{id}", get(boom))
            .oneshot(request(format!("/v1/boom/{MARKER}")))
            .await
            .unwrap();
        let logged = Router::new()
            .route("/v1/boom/{id}", get(boom))
            .layer(middleware::from_fn(server_errors))
            .oneshot(request(format!("/v1/boom/{MARKER}")))
            .await
            .unwrap();
        assert_eq!(bare.status(), logged.status());
        assert_eq!(bare.headers(), logged.headers());
    }

    /// APP-233: `/health/ready`'s 503 is a readiness state, not a server
    /// fault: it logs no `http.server_error`, while any other 503 on the same
    /// router still does, and the answer is the plain 503 it was.
    #[tokio::test]
    async fn the_readiness_503_is_not_a_server_error() {
        use axum::routing::get;
        use tower::ServiceExt;
        let lines = crate::config::logs::testing::Lines::default();
        let _logs = tracing::subscriber::set_default(lines.subscriber());
        let app = uniform(
            Router::new()
                .route("/health/ready", get(|| async { readiness(false) }))
                .route("/v1/down", get(|| async { unavailable() })),
        );
        let request = |path: &str| Request::builder().uri(path).body(Body::empty()).unwrap();
        let ready = app.clone().oneshot(request("/health/ready")).await.unwrap();
        assert_eq!(ready.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(to_bytes(ready.into_body(), 64).await.unwrap().is_empty());
        let down = app.clone().oneshot(request("/v1/down")).await.unwrap();
        assert_eq!(down.status(), StatusCode::SERVICE_UNAVAILABLE);
        let routes: Vec<_> = lines
            .events("http.server_error")
            .iter()
            .map(|e| e["route"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(routes, ["/v1/down"], "{}", lines.text());
        assert_eq!(readiness(true).status(), StatusCode::OK);
        assert!(readiness(true).extensions().get::<NotReady>().is_none());
    }

    /// The shared rule of the uniform-refusal checks: two answers that differ
    /// only in their request ids compare equal, in order; a different header
    /// value, an extra header, a missing, malformed or doubled id does not
    /// pass.
    #[test]
    fn fixed_request_id_hides_only_a_single_well_formed_id() {
        let answer = |id: &[&'static str], cache: &'static str| {
            let mut headers = HeaderMap::new();
            headers.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
            for id in id {
                headers.append(REQUEST_ID, HeaderValue::from_static(id));
            }
            headers.insert(header::CONTENT_LENGTH, HeaderValue::from_static("0"));
            headers
        };
        const A: &str = "0123456789abcdef0123456789abcdef";
        const B: &str = "fedcba9876543210fedcba9876543210";
        let fixed = fixed_request_id(&answer(&[A], "no-store"));
        assert_eq!(fixed, fixed_request_id(&answer(&[B], "no-store")));
        assert_eq!(
            fixed.iter().collect::<Vec<_>>(),
            [
                (
                    &header::CACHE_CONTROL,
                    &HeaderValue::from_static("no-store")
                ),
                (&REQUEST_ID, &HeaderValue::from_static(FIXED_REQUEST_ID)),
                (&header::CONTENT_LENGTH, &HeaderValue::from_static("0")),
            ],
            "every header kept, in order, the id under its own name"
        );
        assert_ne!(fixed, fixed_request_id(&answer(&[B], "private")));
        let mut extra = answer(&[B], "no-store");
        extra.insert(header::ALLOW, HeaderValue::from_static("GET"));
        assert_ne!(fixed, fixed_request_id(&extra));
        for refused in [
            answer(&[], "no-store"),
            answer(&[A, B], "no-store"),
            answer(&["0123456789ABCDEF0123456789ABCDEF"], "no-store"),
            answer(&["0123456789abcdef"], "no-store"),
            answer(&[FIXED_REQUEST_ID], "no-store"),
        ] {
            assert!(
                std::panic::catch_unwind(|| fixed_request_id(&refused)).is_err(),
                "{refused:?}"
            );
        }
    }

    /// APP-219 item 4: every answer (success, refusal, the uniform 404, a
    /// handler 5xx, the long router's 503) carries a fresh, well-formed
    /// `x-request-id`; the lines a request logs carry the same id, its
    /// `http.server_error` included; a line outside any request carries none;
    /// and a caller's own `x-request-id` (JSON-breaking text, oversized, a
    /// well-formed id, duplicated) is ignored: never echoed, never logged.
    #[tokio::test]
    async fn every_answer_carries_a_fresh_request_id_and_its_lines_carry_it() {
        use axum::routing::get;
        use tower::ServiceExt;
        let lines = crate::config::logs::testing::Lines::default();
        let _logs = tracing::subscriber::set_default(lines.subscriber());
        let app = uniform_with_many(
            Router::new()
                .route(
                    "/v1/fine",
                    get(|| async {
                        tracing::info!(event = "auth.signin_refused", kind = "test");
                        StatusCode::OK
                    }),
                )
                .route("/v1/refuse", get(|| async { cross_site() }))
                .route(
                    "/v1/boom",
                    get(|| async { (StatusCode::INTERNAL_SERVER_ERROR, "boom").into_response() }),
                ),
            vec![(
                "/v1/long",
                Router::new().route("/v1/long", get(|| async { unavailable() })),
            )],
        );
        let send = |path: &str, incoming: &[&str]| {
            let mut request = Request::builder().uri(path);
            for value in incoming {
                request = request.header("x-request-id", *value);
            }
            let request = request.body(Body::empty()).unwrap();
            let app = app.clone();
            async move {
                let answer = app.oneshot(request).await.unwrap();
                let ids: Vec<String> = answer
                    .headers()
                    .get_all(REQUEST_ID)
                    .iter()
                    .map(|value| value.to_str().unwrap().to_owned())
                    .collect();
                assert_eq!(ids.len(), 1, "exactly one id: {ids:?}");
                assert!(is_request_id(&ids[0]), "{ids:?}");
                (answer.status(), ids[0].clone())
            }
        };
        tracing::info!(event = "outside.request");
        let mut seen = std::collections::HashSet::new();
        let mut ids = std::collections::HashMap::new();
        for (path, status) in [
            ("/v1/fine", 200),
            ("/v1/refuse", 403),
            ("/nowhere", 404),
            ("/v1/boom", 500),
            ("/v1/long", 503),
        ] {
            let (answered, id) = send(path, &[]).await;
            assert_eq!(answered.as_u16(), status, "{path}");
            assert!(seen.insert(id.clone()), "a fresh id per request");
            ids.insert(path, id);
        }
        const FORGED: &str = "0123456789abcdef0123456789abcdef";
        const BREAKING: &str = "zq7\",\"level\":\"INFO\",\"event\":\"forged";
        let oversized = "zq7".repeat(3000);
        let mut hostile = Vec::new();
        for incoming in [
            vec![BREAKING],
            vec![oversized.as_str()],
            vec![FORGED],
            vec![FORGED, BREAKING],
        ] {
            let (answered, id) = send("/v1/boom", &incoming).await;
            assert_eq!(answered, StatusCode::INTERNAL_SERVER_ERROR);
            assert!(!incoming.contains(&id.as_str()), "never echoed");
            assert!(seen.insert(id.clone()), "a fresh id per request");
            hostile.push(id);
        }
        let text = lines.text();
        assert!(!text.contains("zq7") && !text.contains(FORGED), "{text}");
        let outside = lines.events("outside.request");
        assert_eq!(outside.len(), 1);
        assert!(outside[0].get("request_id").is_none(), "{text}");
        let refused = lines.events("auth.signin_refused");
        assert_eq!(refused.len(), 1);
        assert_eq!(refused[0]["request_id"], ids["/v1/fine"].as_str());
        let errors: Vec<(String, u64)> = lines
            .events("http.server_error")
            .iter()
            .map(|e| {
                (
                    e["request_id"].as_str().unwrap().to_owned(),
                    e["status"].as_u64().unwrap(),
                )
            })
            .collect();
        let mut expected = vec![
            (ids["/v1/boom"].clone(), 500),
            (ids["/v1/long"].clone(), 503),
        ];
        expected.extend(hostile.into_iter().map(|id| (id, 500)));
        assert_eq!(errors, expected, "{text}");
    }

    #[tokio::test]
    async fn refusals_are_problem_json_with_a_stable_code_and_no_store() {
        for (response, status, code) in [
            (not_found(), 404, "not_found"),
            (cross_site(), 403, "cross_site"),
            (payload_too_large(), 413, "payload_too_large"),
            (unavailable(), 503, "unavailable"),
            (too_many_requests(7), 429, "too_many_requests"),
        ] {
            assert_eq!(response.status().as_u16(), status);
            let headers = response.headers().clone();
            assert_eq!(headers[header::CONTENT_TYPE], "application/problem+json");
            assert_eq!(headers[header::CACHE_CONTROL], "no-store");
            assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
            let body = to_bytes(response.into_body(), 1024).await.unwrap();
            assert_eq!(
                body,
                format!("{{\"code\":\"{code}\",\"status\":{status}}}").as_bytes()
            );
        }
        assert_eq!(too_many_requests(7).headers()[header::RETRY_AFTER], "7");
    }

    /// APP-076 G7/G8: an undecodable segment, a wrong method on a mounted
    /// route and an unknown path answer byte-identical uniform 404s, with no
    /// `Allow` and the same header set.
    #[tokio::test]
    async fn method_mismatch_and_undecodable_paths_are_the_uniform_404() {
        use axum::routing::{get, post};
        use tower::ServiceExt as _;
        async fn named(UniformPath((a, b)): UniformPath<(String, String)>) -> String {
            format!("{a}/{b}")
        }
        let app = uniform(
            Router::new()
                .route("/x/{a}/{b}", post(named))
                .route("/y", get(|| async { "y" })),
        );
        let send = |method: &str, uri: &str| {
            let app = app.clone();
            let request = Request::builder()
                .method(method)
                .uri(uri)
                .body(Body::empty())
                .unwrap();
            async move {
                let response = app.oneshot(request).await.unwrap();
                let status = response.status();
                // APP-219: fresh per answer, like `Date`; checked, then fixed.
                let headers = fixed_request_id(
                    response
                        .headers()
                        .iter()
                        .filter(|(name, _)| *name != header::DATE),
                );
                let body = to_bytes(response.into_body(), 1024).await.unwrap();
                (status, headers, body)
            }
        };
        let unknown = send("GET", "/nothing-here").await;
        assert_eq!(unknown.0, StatusCode::NOT_FOUND);
        assert_eq!(unknown.2, &b"{\"code\":\"not_found\",\"status\":404}"[..]);
        assert!(unknown.1.get(header::ALLOW).is_none());
        // APP-215 (infra M4): the uniform 404 carries HSTS, one year with
        // subdomains and no preload.
        assert_eq!(
            unknown.1[header::STRICT_TRANSPORT_SECURITY],
            "max-age=31536000; includeSubDomains"
        );
        for (method, uri) in [
            ("GET", "/x/a/b"),
            ("PUT", "/x/a/b"),
            ("DELETE", "/y"),
            ("POST", "/y"),
            ("POST", "/x/%FF/b"),
            ("POST", "/x/a/%C3%28"),
        ] {
            assert_eq!(send(method, uri).await, unknown, "{method} {uri}");
        }
        let served = send("POST", "/x/a%20b/c").await;
        assert_eq!((served.0, &served.2[..]), (StatusCode::OK, &b"a b/c"[..]));
        // A served answer carries HSTS as well, whatever the handler set.
        assert_eq!(
            served.1[header::STRICT_TRANSPORT_SECURITY],
            STRICT_TRANSPORT_SECURITY
        );
        assert!(!STRICT_TRANSPORT_SECURITY.contains("preload"));
        let y = send("GET", "/y").await;
        assert_eq!(y.0, StatusCode::OK);
        assert_eq!(
            y.1[header::STRICT_TRANSPORT_SECURITY],
            STRICT_TRANSPORT_SECURITY
        );
    }

    #[tokio::test]
    async fn forms_are_bounded_at_four_kibibytes() {
        let ok = form(Body::from("csrf=a&x=b")).await.unwrap();
        assert_eq!(
            ok,
            vec![("csrf".into(), "a".into()), ("x".into(), "b".into())]
        );
        assert!(form(Body::from(vec![b'a'; FORM_BODY_LIMIT]))
            .await
            .is_some());
        assert!(form(Body::from(vec![b'a'; FORM_BODY_LIMIT + 1]))
            .await
            .is_none());
    }

    #[tokio::test]
    async fn json_bodies_are_bounded_at_64_and_256_kibibytes() {
        for limit in [JSON_BODY_LIMIT, COMMAND_BODY_LIMIT] {
            assert_eq!(
                bounded(Body::from(vec![b'{'; limit]), limit)
                    .await
                    .map(|b| b.len()),
                Some(limit)
            );
            assert!(bounded(Body::from(vec![b'{'; limit + 1]), limit)
                .await
                .is_none());
        }
        assert_eq!((JSON_BODY_LIMIT, COMMAND_BODY_LIMIT), (65_536, 262_144));
    }
}
