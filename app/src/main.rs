use axum::{extract::State, http::StatusCode, response::Response, routing::get, Router};
use forma_ir::PageProps;
use forma_server::{
    assets, load_ir_modules, render_browser_shell, sw, PageConfig, PageHandle, RenderCtx, RouteMode,
};
use genui::auth::{self, Auth, AuthConfig};
use genui::pages::{
    respond, DeniedProps, ErrorProps, InviteProps, NoticeProps, PendingProps, RecordProps,
    SigninProps, SsrErrorPages, SsrPages, WorkspaceProps,
};
use rust_embed::Embed;
use std::{net::SocketAddr, sync::Arc, time::Duration};

#[derive(Embed)]
#[folder = "admin/dist/"]
struct Assets;

#[derive(PageProps)]
struct HomeProps {}
#[derive(PageProps)]
struct AboutProps {}

struct AppState {
    manifest: forma_server::AssetManifest,
    readiness: Arc<genui::readiness::Readiness>,
    home: Option<PageHandle<HomeProps>>,
    about: Option<PageHandle<AboutProps>>,
    /// APP-223: the public beta notice page, served like `/about`.
    notice: Option<PageHandle<NoticeProps>>,
}

fn refuse(message: impl std::fmt::Display) -> ! {
    eprintln!("{message}");
    std::process::exit(1);
}
fn bind_errors<T>(errors: Vec<forma_server::PropsError>) -> T {
    for error in errors {
        eprintln!("{error}");
    }
    std::process::exit(1);
}

/// ADR-007 D7.13: the operator qualification harness exists only in the
/// isolated qualification executable (`--features qualification-harness`);
/// a release binary refuses its configuration instead of starting.
#[cfg(not(feature = "qualification-harness"))]
fn qualification_router() -> Option<Router> {
    if std::env::var_os("GENUI_AUTH_QUALIFICATION_CONFIG_FILE").is_some() {
        refuse("auth qualification harness is not part of this binary (ADR-007 D7.13)");
    }
    None
}
#[cfg(feature = "qualification-harness")]
fn qualification_router() -> Option<Router> {
    std::env::var_os("GENUI_AUTH_QUALIFICATION_CONFIG_FILE").map(|_| {
        genui::auth_qualification::from_environment().unwrap_or_else(|reason| {
            refuse(format!(
                "auth qualification configuration refused: {reason}"
            ))
        })
    })
}

/// One read of the stored member display names into the directory cache
/// (0023, D6); `false` when the store refused, so the caller retries later.
async fn load_display_names(stores: &Arc<genui::storage::Stores>) -> bool {
    match stores.workspace.load_display_names().await {
        Ok(count) => {
            tracing::info!(
                event = "directory.members_loaded",
                count,
                "display names loaded"
            );
            true
        }
        Err(error) => {
            tracing::warn!(event = "directory.members_deferred", code = %error, "display names not loaded yet");
            false
        }
    }
}

#[tokio::main]
async fn main() {
    // APP-219: the logs first, so every later line is one JSON object (or the
    // dev stand's `pretty` text): `GENUI_LOG_FORMAT` and `RUST_LOG`, read once.
    // A render that fails comes back to `home` as a coded error, which `home`
    // logs through `tracing`; forma-server's own security events go there too.
    genui::config::logs::init().unwrap_or_else(|reason| refuse(reason));
    // APP-222 (A13): the deployment's `GENUI_LIMIT_*` windows, validated
    // before any limiter exists; a value outside 1 to 100,000 stops here.
    genui::http::limits::install(
        genui::http::limits::Deployment::from_env().unwrap_or_else(|reason| refuse(reason)),
    );
    // The image names its parser bytes in parser-manifest.json and sets this
    // variable; startup refuses if the guest or host on disk differ (ADR-009
    // D9.1, integrity only). Without it no parse can run.
    if std::env::var_os(genui::imports::sandbox::MANIFEST_ENV).is_some() {
        if let Err(reason) = genui::imports::sandbox::verify_manifest() {
            refuse(format!("parser manifest refused: {reason}"));
        }
    }
    let credential_path =
        std::env::var("GENUI_RUNTIME_CONFIG_FILE").expect("GENUI_RUNTIME_CONFIG_FILE is required");
    let config = genui::config::Config::load(std::path::Path::new(&credential_path))
        .unwrap_or_else(|reason| refuse(format!("configuration refused: {reason}")));
    // A missing registry permits the inert public shell, but never readiness or
    // private data. The managed launcher supplies an explicit empty deny-all
    // registry until real provider bindings are provisioned and reviewed.
    let stores = match std::env::var("GENUI_IDENTITY_REGISTRY_FILE") {
        Ok(registry_path) => {
            let settings = genui::storage::Settings::new(
                credential_path.clone().into(),
                registry_path.into(),
                std::env::var("GENUI_RDS_CA_FILE")
                    .unwrap_or_else(|_| "/etc/ssl/certs/rds-global-bundle.pem".into())
                    .into(),
                config.database_host.clone(),
            );
            Some(Arc::new(
                settings
                    .and_then(genui::storage::Stores::new)
                    .unwrap_or_else(|_| refuse("tenant storage configuration refused")),
            ))
        }
        Err(std::env::VarError::NotPresent) => None,
        Err(_) => refuse("tenant storage configuration refused"),
    };
    drop(config);
    // 0023 (D6): the member display names the synchronous directory label
    // reads, filled once from the database; a store that is not reachable yet
    // is retried by the sweep task below until one fill succeeds.
    let mut names_loaded = false;
    if let Some(stores) = &stores {
        names_loaded = load_display_names(stores).await;
    }
    let name_stores = stores.clone();
    // ADR-006 provider routing; absent: sign-in fails neutrally and every
    // protected route stays the uniform 404.
    let auth_config = match std::env::var(auth::CONFIG_ENV) {
        Ok(path) => Some(
            AuthConfig::load(std::path::Path::new(&path)).unwrap_or_else(|reason| refuse(reason)),
        ),
        Err(std::env::VarError::NotPresent) => None,
        Err(_) => refuse("auth configuration file refused"),
    };
    // ADR-007 D7.14: the load balancer's peers; APP-073's private provider
    // invitation capabilities (absent: no code obtains a signup handoff).
    let proxies = genui::http::proxy::TrustedProxies::from_env().unwrap_or_else(|r| refuse(r));
    let invitations = auth::invite::Invitations::from_env().unwrap_or_else(|r| refuse(r));
    // Check if frontend has been built
    if Assets::get("manifest.json").is_none() {
        eprintln!("\n  Error: Frontend not built yet.\n");
        eprintln!("  Run these commands first:");
        eprintln!("    cd admin");
        eprintln!("    npm ci");
        eprintln!("    npm run build\n");
        std::process::exit(1);
    }

    let manifest = assets::try_load_manifest::<Assets>()
        .unwrap_or_else(|error| refuse(format!("\n  Error: admin/dist/manifest.json: {error}\n")));
    for route in [
        "/",
        "/about",
        "/notice",
        "/invite",
        "/signin",
        "/auth/pending",
        "/auth/callback",
        "/error",
        "/workspace",
        "/record",
        "/w/{app}/{work}",
        "/canvas",
        "/admin",
    ] {
        require_ssr(manifest.route(route).map(|entry| entry.mode))
            .unwrap_or_else(|reason| panic!("required SSR route {route}: {reason}"));
    }
    // Every module the build declared, or no server: a module that is
    // missing, corrupt or from another format version stops the server here,
    // before the port binds, naming its route, file and code.
    let pages = load_ir_modules::<Assets>(&manifest).unwrap_or_else(|errors| {
        for error in errors {
            eprintln!("{error}");
        }
        std::process::exit(1);
    });
    // Compare the declared page props once, then finalize before opening a listener.
    let home_page = match manifest.route("/").map(|route| route.mode) {
        Some(RouteMode::Ssr) => Some(pages.bind::<HomeProps>("home").unwrap_or_else(bind_errors)),
        Some(RouteMode::Browser) => None,
        None => refuse("missing declared route /"),
    };
    let about_page = match manifest.route("/about").map(|route| route.mode) {
        Some(RouteMode::Ssr) => Some(
            pages
                .bind::<AboutProps>("about")
                .unwrap_or_else(bind_errors),
        ),
        Some(RouteMode::Browser) => None,
        None => refuse("missing declared route /about"),
    };
    let notice_page = match manifest.route("/notice").map(|route| route.mode) {
        Some(RouteMode::Ssr) => Some(
            pages
                .bind::<NoticeProps>("notice")
                .unwrap_or_else(bind_errors),
        ),
        Some(RouteMode::Browser) => None,
        None => refuse("missing declared route /notice"),
    };
    let auth_pages = Arc::new(SsrPages {
        auth_origin: auth_config.as_ref().map(|c| c.auth_origin.clone()),
        invite: pages
            .bind::<InviteProps>("invite")
            .unwrap_or_else(bind_errors),
        signin: pages
            .bind::<SigninProps>("signin")
            .unwrap_or_else(bind_errors),
        pending: pages
            .bind::<PendingProps>("pending")
            .unwrap_or_else(bind_errors),
        denied: pages
            .bind::<DeniedProps>("denied")
            .unwrap_or_else(bind_errors),
        workspace: pages
            .bind::<WorkspaceProps>("workspace")
            .unwrap_or_else(bind_errors),
        record: pages
            .bind::<RecordProps>("record")
            .unwrap_or_else(bind_errors),
    });
    // APP-012: the work page.
    let work_page = Arc::new(genui::query::page::SsrWorkPages {
        page: pages
            .bind::<genui::query::page::WorkProps>("work")
            .unwrap_or_else(bind_errors),
    });
    // ADR-011 (APP-092): the pitch canvas.
    let canvas_page = Arc::new(genui::query::canvas::SsrCanvasPages {
        page: pages
            .bind::<genui::query::canvas::CanvasProps>("canvas")
            .unwrap_or_else(bind_errors),
    });
    // Trial plan D4: the organization admin page.
    let org_admin_pages = Arc::new(genui::org_admin::SsrAdminPages {
        page: pages
            .bind::<genui::org_admin::AdminProps>("orgAdmin")
            .unwrap_or_else(bind_errors),
    });
    // APP-217: the themed error page for browser navigations.
    let error_pages = Arc::new(SsrErrorPages {
        page: pages
            .bind::<ErrorProps>("error")
            .unwrap_or_else(bind_errors),
    });
    let shared_pages = Arc::new(genui::sharing::live::SsrSharedPages {
        auth_origin: auth_config.as_ref().map(|c| c.auth_origin.clone()),
        app: pages
            .bind::<genui::sharing::live::SharedPageProps>("shared")
            .unwrap_or_else(bind_errors),
        canvas: pages
            .bind::<genui::sharing::live::SharedCanvasProps>("sharedCanvas")
            .unwrap_or_else(bind_errors),
    });
    pages.finalize().unwrap_or_else(|errors| {
        for error in errors {
            eprintln!("{error}");
        }
        std::process::exit(1);
    });

    // No service worker: no page registers one, and /sw.js serves
    // forma-server's retiring worker, which deletes the caches an earlier
    // Forma worker left on this origin and unregisters itself. To turn a
    // worker on, see `forma_server::sw`.
    sw::configure(sw::ServiceWorker::off()).expect("configured once, before the first page");

    // D7.13: decided once startup state exists and always before the listener
    // binds (where the APP-006 harness was constructed): a release binary
    // refuses the operator qualification configuration here.
    let qualification = qualification_router();
    let shared_broker = std::env::var_os(auth::shared_broker::CONFIG_ENV).map(|path| {
        auth::shared_broker::Client::load(std::path::Path::new(&path))
            .unwrap_or_else(|reason| refuse(reason))
    });
    let auth = Arc::new(
        Auth::new(auth_config, stores.clone(), auth_pages.clone())
            .unwrap_or_else(|reason| refuse(reason))
            .with_trusted_proxies(proxies)
            .with_invitations(invitations)
            .with_shared_broker(shared_broker),
    );
    // APP-012 (ADR-007 D7.10): the confined query engine beside the data
    // store, in the image's private cache and scratch under /run/genui.
    let engine = stores.as_ref().map(|_| {
        Arc::new(
            genui::query::Engine::new(genui::query::EngineSettings::image())
                .unwrap_or_else(|_| refuse("query engine directories refused")),
        ) as Arc<dyn genui::query::Executor>
    });
    let work = Arc::new(
        genui::query::Work::new(auth.clone(), engine, work_page).with_shared_pages(shared_pages),
    );
    // APP-108 (ADR-011 pitch): folders. Objects through the credentialed
    // `runtime.py object` child under the tenant role, the normalizer child,
    // the engine cache, and the sealed parser the image verified at start.
    let box_state = Arc::new(genui::boxes::routes::Boxes {
        auth: auth.clone(),
        work: work.clone(),
        composer: genui::composer::Composer::from_env(),
        store: genui::boxes::store::ObjectStore::image(),
        normalizer: genui::boxes::register::Normalizer::image(),
        parser: if std::env::var_os(genui::imports::sandbox::MANIFEST_ENV).is_some() {
            genui::imports::sandbox::verify_manifest().ok()
        } else {
            None
        },
    });
    genui::boxes::intent::install(box_state.clone());
    // APP-100 (ADR-011 pitch): Slack, from SLACK_BOT_TOKEN and
    // SLACK_SIGNING_SECRET alone (absent: no route is mounted, the paths are
    // the uniform 404, and nothing posts). The approver notifier follows the
    // event hub for the life of the process.
    let slack = genui::slack::Slack::from_env(auth.clone());
    if let Some(slack) = &slack {
        genui::slack::notify::spawn(slack.clone());
    }
    // The product routes, composed once for the binary and the local dev
    // stand (`genui::product`). The model keys come from the environment
    // alone (absent: the model routes answer unavailable, nothing else
    // changes). The organization's realtime stream is named by
    // GENUI_CANVAS_EVENTS_URL (absent: the island subscribes to nothing).
    let (product_routes, long_routes) = genui::product::routes(genui::product::Product {
        auth: auth.clone(),
        work,
        // APP-013: the command route and the record page share the session,
        // vault and synchronizer key with the ADR-006 routes.
        record_page: auth_pages,
        canvas_pages: canvas_page,
        live_events: std::env::var("GENUI_CANVAS_EVENTS_URL")
            .ok()
            .filter(|url| url.starts_with("/v1/"))
            .unwrap_or_default(),
        // DS-40: the canvas demo organizations (with the switch).
        demo_organizations: genui::query::canvas::demo_organizations(),
        composer: genui::composer::Composer::from_env(),
        parser: genui::actions::Parser::from_env(),
        slack,
        customizer: genui::widgets::customize::Customizer::from_env(),
        weather: genui::widgets::weather::OpenMeteo::new(),
        boxes: box_state,
        org_admin_pages,
    });
    let readiness = genui::readiness::Readiness::start(
        credential_path.into(),
        std::env::var("GENUI_HELPER_PATH")
            .unwrap_or_else(|_| "/app/runtime.py".into())
            .into(),
        std::env::var("GENUI_PYTHON").unwrap_or_else(|_| "python3".into()),
        stores,
    );

    let state = Arc::new(AppState {
        manifest,
        readiness,
        home: home_page,
        about: about_page,
        notice: notice_page,
    });

    let app = site(state);
    // The operator harness (feature builds only) replaces the product routes
    // for its isolated run; the two never share a router.
    // APP-076 G8: the uniform 404 for unknown paths and method mismatches
    // alike (no `Allow`), and the D7.14 handler deadline; the long-deadline
    // paths (model waits, the canvas's library reads) under their own.
    let app = match qualification {
        Some(harness) => genui::http::uniform(app.merge(harness)),
        None => genui::http::uniform_with_many(app.merge(product_routes), long_routes),
    };
    // APP-217: a browser navigation that meets a covered refusal gets the
    // themed page in its place; every other caller keeps the JSON.
    let app =
        genui::http::errors::ErrorPageLayer::new(error_pages, auth::cookies::viewer).serve(app);

    // ADR-006 expiry sweep: idle and expired records are destroyed and their
    // provider refresh tokens revoked.
    let sweeper = auth.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(60));
        loop {
            interval.tick().await;
            sweeper.sweep().await;
            if !names_loaded {
                if let Some(stores) = &name_stores {
                    names_loaded = load_display_names(stores).await;
                }
            }
        }
    });

    // Port zero asks the OS for an available port; useful for isolated tests.
    let port = match std::env::var("FORMA_PORT") {
        Ok(value) if !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()) => value
            .parse::<u16>()
            .unwrap_or_else(|_| refuse("FORMA_PORT must be an integer from 0 to 65535")),
        Err(std::env::VarError::NotPresent) => 3000,
        _ => refuse("FORMA_PORT must be an integer from 0 to 65535"),
    };
    let bind_address = match std::env::var("FORMA_BIND_ADDRESS").as_deref() {
        Ok("0.0.0.0") => std::net::Ipv4Addr::UNSPECIFIED,
        Ok("127.0.0.1") | Err(_) => std::net::Ipv4Addr::LOCALHOST,
        _ => refuse("FORMA_BIND_ADDRESS must be 127.0.0.1 or 0.0.0.0"),
    };
    let listener = tokio::net::TcpListener::bind((bind_address, port))
        .await
        .unwrap();
    // Emit readiness only while this process owns the successfully bound socket.
    println!("FORMA_LISTENING http://{}", listener.local_addr().unwrap());
    // D7.14: the peer address reaches the trusted-proxy extraction.
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
    .unwrap();
}

/// The binary's own routes beside the product's: the public pages, health,
/// the favicon, the retiring worker and the assets. `main` merges the product
/// routes and wraps the uniform layer around both.
fn site(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/", get(home))
        .route("/health/live", get(|| async { StatusCode::OK }))
        .route(
            "/health/ready",
            // APP-233: waits briefly for the re-check of refreshed
            // credentials; a 503 here is not logged as a server error.
            get(|State(state): State<Arc<AppState>>| async move {
                genui::http::readiness(state.readiness.answer().await)
            }),
        )
        .route("/about", get(about))
        // APP-223: the public beta notice; any other method is the uniform 404.
        .route("/notice", get(notice))
        .route("/favicon.ico", get(favicon))
        .route("/sw.js", get(sw::serve_sw::<Assets>))
        .route("/_assets/{*filename}", get(assets::serve_asset::<Assets>))
        .with_state(state)
}

async fn home(State(state): State<Arc<AppState>>) -> Response {
    let route = "/";
    // Route mode is fixed at startup; an SSR failure never selects a shell.
    let ctx = RenderCtx::new().with_title("Forma Canvas");
    let rendered = match &state.home {
        Some(home) => home.render(&HomeProps {}, &ctx),
        None => render_browser_shell(
            &PageConfig {
                title: "Forma Canvas",
                route_pattern: route,
                manifest: &state.manifest,
                config_json: None,
                body_class: None,
                personality_css: None,
                body_prefix: None,
            },
            &ctx,
        ),
    };
    respond(route, rendered)
}

async fn about(State(state): State<Arc<AppState>>) -> Response {
    let route = "/about";
    // Route mode is fixed at startup; an SSR failure never selects a shell.
    let ctx = RenderCtx::new().with_title("About");
    let rendered = match &state.about {
        Some(about) => about.render(&AboutProps {}, &ctx),
        None => render_browser_shell(
            &PageConfig {
                title: "About",
                route_pattern: route,
                manifest: &state.manifest,
                config_json: None,
                body_class: None,
                personality_css: None,
                body_prefix: None,
            },
            &ctx,
        ),
    };
    respond(route, rendered)
}

/// APP-223: "Beta terms & privacy", the beta notice every member accepts on
/// the invitation page, from the one source (`NoticeProps::current`). No
/// session is read and no cookie is set.
async fn notice(State(state): State<Arc<AppState>>) -> Response {
    let route = "/notice";
    // Route mode is fixed at startup; an SSR failure never selects a shell.
    let ctx = RenderCtx::new().with_title("Beta terms & privacy");
    let rendered = match &state.notice {
        Some(notice) => notice.render(&NoticeProps::current(), &ctx),
        None => render_browser_shell(
            &PageConfig {
                title: "Beta terms & privacy",
                route_pattern: route,
                manifest: &state.manifest,
                config_json: None,
                body_class: None,
                personality_css: None,
                body_prefix: None,
            },
            &ctx,
        ),
    };
    respond(route, rendered)
}

async fn favicon() -> StatusCode {
    StatusCode::NO_CONTENT
}

// A missing or Browser output must not become a successful application shell.
fn require_ssr(mode: Option<RouteMode>) -> Result<(), &'static str> {
    match mode {
        Some(RouteMode::Ssr) => Ok(()),
        Some(RouteMode::Browser) => Err("unexpected Browser output"),
        None => Err("missing route"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use auth::Pages as _;
    use axum::body::to_bytes;
    use axum::http::header;
    use genui::auth::{
        DeniedView, InviteView, PendingView, ResendResult, SigninView, WorkspaceView,
    };
    use genui::commands::{self, Notice, RecordPage as _, RecordView};

    #[test]
    fn required_native_routes_refuse_browser_and_missing_outputs() {
        assert!(require_ssr(Some(RouteMode::Ssr)).is_ok());
        assert_eq!(
            require_ssr(Some(RouteMode::Browser)),
            Err("unexpected Browser output")
        );
        assert_eq!(require_ssr(None), Err("missing route"));
    }

    const AUTH_ORIGIN: &str = "https://auth.getforma.dev";
    fn policy(headers: &axum::http::HeaderMap) -> String {
        headers[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap()
            .to_owned()
    }
    fn form_action(headers: &axum::http::HeaderMap) -> String {
        policy(headers)
            .split(';')
            .map(str::trim)
            .find(|d| d.starts_with("form-action"))
            .unwrap()
            .to_owned()
    }

    // APP-138: the public entry is native, with no scaffold Counter island.
    #[tokio::test]
    async fn home_is_native_and_keeps_the_invitation_entry() {
        let manifest = assets::try_load_manifest::<Assets>().unwrap();
        let modules = load_ir_modules::<Assets>(&manifest).unwrap();
        let home = modules.bind::<HomeProps>("home").unwrap();
        modules.bind::<AboutProps>("about").unwrap();
        modules.bind::<InviteProps>("invite").unwrap();
        modules.bind::<SigninProps>("signin").unwrap();
        modules.bind::<PendingProps>("pending").unwrap();
        modules.bind::<DeniedProps>("denied").unwrap();
        modules.bind::<WorkspaceProps>("workspace").unwrap();
        modules.bind::<RecordProps>("record").unwrap();
        modules
            .bind::<genui::query::page::WorkProps>("work")
            .unwrap();
        modules
            .bind::<genui::query::canvas::CanvasProps>("canvas")
            .unwrap();
        modules
            .bind::<genui::sharing::live::SharedPageProps>("shared")
            .unwrap();
        modules
            .bind::<genui::sharing::live::SharedCanvasProps>("sharedCanvas")
            .unwrap();
        let _ = modules.bind::<genui::org_admin::AdminProps>("orgAdmin");
        let _ = modules.bind::<ErrorProps>("error");
        let _ = modules.bind::<NoticeProps>("notice");
        modules.finalize().unwrap();
        let ctx = RenderCtx::new().with_title("Forma Canvas");
        let (status, headers, body) = html(respond("/", home.render(&HomeProps {}, &ctx))).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers["cache-control"], "no-store");
        assert!(body.contains("href=\"/invite\"") && body.contains("href=\"/signin\""));
        assert!(!body.contains("<script") && !body.contains("data-forma-island"));
        assert!(manifest.route("/").unwrap().js.is_empty());
    }

    fn pages() -> SsrPages {
        let manifest = assets::try_load_manifest::<Assets>().expect("admin/dist built");
        for route in [
            "/invite",
            "/signin",
            "/auth/pending",
            "/auth/callback",
            "/workspace",
            "/record",
        ] {
            require_ssr(manifest.route(route).map(|entry| entry.mode)).unwrap();
        }
        let pages = load_ir_modules::<Assets>(&manifest).unwrap();
        let ssr = SsrPages {
            auth_origin: Some(AUTH_ORIGIN.into()),
            invite: pages.bind::<InviteProps>("invite").unwrap(),
            signin: pages.bind::<SigninProps>("signin").unwrap(),
            pending: pages.bind::<PendingProps>("pending").unwrap(),
            denied: pages.bind::<DeniedProps>("denied").unwrap(),
            workspace: pages.bind::<WorkspaceProps>("workspace").unwrap(),
            record: pages.bind::<RecordProps>("record").unwrap(),
        };
        // Bind every native owner before finalizing the complete page set.
        let _ = pages.bind::<HomeProps>("home");
        let _ = pages.bind::<AboutProps>("about");
        let _ = pages.bind::<genui::query::page::WorkProps>("work");
        let _ = pages.bind::<genui::query::canvas::CanvasProps>("canvas");
        pages
            .bind::<genui::sharing::live::SharedPageProps>("shared")
            .unwrap();
        pages
            .bind::<genui::sharing::live::SharedCanvasProps>("sharedCanvas")
            .unwrap();
        let _ = pages.bind::<genui::org_admin::AdminProps>("orgAdmin");
        let _ = pages.bind::<ErrorProps>("error");
        let _ = pages.bind::<NoticeProps>("notice");
        pages.finalize().unwrap();
        ssr
    }
    async fn html(response: Response) -> (StatusCode, axum::http::HeaderMap, String) {
        let status = response.status();
        let headers = response.headers().clone();
        let body = to_bytes(response.into_body(), 1 << 20).await.unwrap();
        (status, headers, String::from_utf8(body.to_vec()).unwrap())
    }

    /// APP-217: the complete page set, finalized, with the error page and the
    /// organization admin page beside the APP-009 pages.
    fn lab_pages() -> (SsrPages, SsrErrorPages, genui::org_admin::SsrAdminPages) {
        let manifest = assets::try_load_manifest::<Assets>().expect("admin/dist built");
        require_ssr(manifest.route("/error").map(|entry| entry.mode)).unwrap();
        // The page links its CSS and fetches no script.
        assert!(manifest.route("/error").unwrap().js.is_empty());
        let pages = load_ir_modules::<Assets>(&manifest).unwrap();
        let ssr = SsrPages {
            auth_origin: Some(AUTH_ORIGIN.into()),
            invite: pages.bind::<InviteProps>("invite").unwrap(),
            signin: pages.bind::<SigninProps>("signin").unwrap(),
            pending: pages.bind::<PendingProps>("pending").unwrap(),
            denied: pages.bind::<DeniedProps>("denied").unwrap(),
            workspace: pages.bind::<WorkspaceProps>("workspace").unwrap(),
            record: pages.bind::<RecordProps>("record").unwrap(),
        };
        let errors = SsrErrorPages {
            page: pages.bind::<ErrorProps>("error").unwrap(),
        };
        let admin = genui::org_admin::SsrAdminPages {
            page: pages
                .bind::<genui::org_admin::AdminProps>("orgAdmin")
                .unwrap(),
        };
        let _ = pages.bind::<HomeProps>("home");
        let _ = pages.bind::<AboutProps>("about");
        let _ = pages.bind::<genui::query::page::WorkProps>("work");
        let _ = pages.bind::<genui::query::canvas::CanvasProps>("canvas");
        let _ = pages.bind::<genui::sharing::live::SharedPageProps>("shared");
        let _ = pages.bind::<genui::sharing::live::SharedCanvasProps>("sharedCanvas");
        let _ = pages.bind::<NoticeProps>("notice");
        pages.finalize().unwrap();
        (ssr, errors, admin)
    }

    const NAVIGATE: &[(&str, &str)] = &[
        ("sec-fetch-mode", "navigate"),
        ("sec-fetch-dest", "document"),
        ("sec-fetch-site", "same-origin"),
        ("accept", "text/html,application/xhtml+xml,*/*;q=0.8"),
    ];
    type Answer = (StatusCode, axum::http::HeaderMap, String);
    async fn send(app: &Router, method: &str, uri: &str, headers: &[(&str, &str)]) -> Answer {
        use tower::ServiceExt as _;
        let mut request = axum::http::Request::builder().method(method).uri(uri);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let request = request.body(axum::body::Body::empty()).unwrap();
        let (status, all, body) = html(app.clone().oneshot(request).await.unwrap()).await;
        // Rebuilt in order: `HeaderMap::remove` would move the last header.
        // APP-219: the request id is fresh per answer, like `Date`; it is
        // checked well-formed and kept in place under a fixed value, so the
        // header order is still compared.
        let headers =
            genui::http::fixed_request_id(all.iter().filter(|(name, _)| *name != header::DATE));
        (status, headers, body)
    }
    /// The answer as hyper writes it (status, every header in map order,
    /// body) with its one per-response nonce replaced, so two answers compare
    /// byte for byte and header for header, in order, apart from that fresh
    /// value. A `HeaderMap`'s own equality ignores order, and the order is on
    /// the wire.
    type Wire = (StatusCode, Vec<(String, String)>, String);
    fn without_nonce(answer: &Answer) -> Wire {
        let (status, headers, body) = answer;
        let nonce = policy(headers)
            .split('\'')
            .find_map(|source| source.strip_prefix("nonce-"))
            .expect("a nonce source")
            .to_owned();
        assert!(nonce.len() >= 16);
        let headers = headers
            .iter()
            .map(|(name, value)| {
                let value = value.to_str().unwrap().replace(&nonce, "NONCE");
                (name.as_str().to_owned(), value)
            })
            .collect();
        (*status, headers, body.replace(&nonce, "NONCE"))
    }
    /// The production composition: the uniform layer over the organization
    /// admin routes (a protected route with a `UniformPath` segment) and
    /// four refusals, with the error page and the binary's cookie test.
    fn lab_app(errors: SsrErrorPages) -> Router {
        use axum::routing::post;
        let (ssr, _, admin) = lab_pages();
        let auth = Arc::new(Auth::new(None, None, Arc::new(ssr)).unwrap());
        let router = genui::http::uniform(
            Router::new()
                .route("/health/live", get(|| async { StatusCode::OK }))
                .route("/forbidden", post(|| async { genui::http::cross_site() }))
                .route(
                    "/large",
                    post(|| async { genui::http::payload_too_large() }),
                )
                .route(
                    "/busy",
                    get(|| async { genui::http::too_many_requests(300) }),
                )
                .route("/down", get(|| async { genui::http::unavailable() }))
                .route("/held", get(|| async { genui::http::busy() }))
                .merge(genui::org_admin::router(Arc::new(
                    genui::org_admin::OrgAdmin {
                        auth,
                        pages: Arc::new(admin),
                    },
                ))),
        );
        genui::http::errors::ErrorPageLayer::new(Arc::new(errors), auth::cookies::viewer)
            .serve(router)
    }

    /// APP-217 (ADR-006): for the same request headers, an unknown path, the
    /// protected `/admin` without access, a wrong method on it and an
    /// undecodable segment of its remove route are one themed 404 per viewer
    /// variant, byte for byte apart from the fresh nonce, with the complete
    /// page policy, no cookie and nothing from the request. Without
    /// navigation headers they stay the exact JSON refusal.
    #[tokio::test]
    async fn browser_navigations_get_one_themed_404_whatever_the_path() {
        let (ssr, errors, _) = lab_pages();
        let app = lab_app(errors);
        // APP-223: the shared site footer, as the renderer puts it on another
        // page; the page's own copy is judged without it.
        let (_, _, signin) = html(ssr.signin(&SigninView {
            action: None,
            failed: false,
        }))
        .await;
        let shared_footer = site_footer(&signin).to_owned();
        const MARKER: &str = "zq7MARKERx9";
        let json = r#"{"code":"not_found","status":404}"#;
        let requests = [
            ("GET", format!("/specimen-{MARKER}/{MARKER}?q={MARKER}")),
            ("GET", "/admin".to_owned()),
            ("GET", format!("/admin?notice={MARKER}")),
            ("DELETE", "/admin".to_owned()),
            ("POST", "/admin/members/%FF/remove".to_owned()),
            ("POST", format!("/admin/members/{MARKER}/remove")),
        ];
        let signed_out: &[&str] = &[
            "href=\"/signin\"",
            ">Sign in<",
            "href=\"/invite\"",
            ">I have an invitation code<",
        ];
        let member: &[&str] = &[
            "href=\"/\">Back to your workspace<",
            ">Sign in again<",
            "if your session ended",
        ];
        for (cookie, words, buttons, count) in [
            (
                None,
                "If someone sent you this link, sign in first, then open the link again.",
                signed_out,
                2,
            ),
            (
                Some("__Host-genui_session=abc"),
                "Check the link, or ask the person who sent it.",
                member,
                2,
            ),
            (
                Some("__Host-genui_shared=abc"),
                "Ask the person who shared it for a new link.",
                &[][..],
                0,
            ),
        ] {
            let mut headers = NAVIGATE.to_vec();
            headers.extend(cookie.map(|cookie| ("cookie", cookie)));
            let first = send(&app, "GET", &requests[0].1, &headers).await;
            let (status, head, body) = &first;
            assert_eq!(*status, StatusCode::NOT_FOUND);
            assert_eq!(head[header::CONTENT_TYPE], "text/html; charset=utf-8");
            let csp = policy(head);
            for directive in [
                "default-src 'none'",
                "frame-ancestors 'none'",
                "img-src 'self' data:",
                "form-action 'self'",
            ] {
                assert!(csp.contains(directive), "{directive} in {csp}");
            }
            assert_eq!(head[header::CACHE_CONTROL], "no-store");
            assert_eq!(head[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
            assert_eq!(head[header::REFERRER_POLICY], "no-referrer");
            assert_eq!(
                head[header::STRICT_TRANSPORT_SECURITY],
                genui::http::STRICT_TRANSPORT_SECURITY
            );
            assert!(head.get(header::SET_COOKIE).is_none());
            assert!(head.get(header::ALLOW).is_none());
            // The wire order: the refusal's headers, then the page's, then
            // HSTS from `finish` and the request id (APP-219) last (the
            // Report-Only policy is a debug build's).
            let order: Vec<&str> = head
                .keys()
                .map(|name| name.as_str())
                .filter(|name| *name != "content-security-policy-report-only")
                .collect();
            assert_eq!(
                order,
                [
                    "cache-control",
                    "x-content-type-options",
                    "referrer-policy",
                    "content-type",
                    "content-security-policy",
                    "permissions-policy",
                    "cross-origin-opener-policy",
                    "strict-transport-security",
                    "x-request-id",
                ]
            );
            assert!(body.starts_with("<!DOCTYPE html>\n<html lang=\"en\">"));
            assert!(body.contains("<title>Specimen not found · Forma</title>"));
            assert_eq!(body.matches("<h1").count(), 1);
            assert!(body.contains(">Specimen not found</h1>"));
            assert!(body.contains("CONTAINMENT BREACH · ERROR <span>404</span>"));
            assert!(body.contains(words), "{cookie:?}: {body}");
            assert_eq!(site_footer(body), shared_footer, "{cookie:?}");
            let page = without_site_footer(body);
            for button in buttons {
                assert!(page.contains(button), "{button} for {cookie:?}");
            }
            assert_eq!(body.matches("class=\"lab-button").count(), count);
            assert!(body.contains("src=\"/_assets/forma-isotope.svg\""));
            assert!(body.contains("holding a glowing green capsule\""));
            assert!(body.contains("href=\"mailto:support@getforma.dev\""));
            assert!(body.contains("type=\"checkbox\"") && body.contains("for=\"lab-surge\""));
            // Tab order: the brand link, the buttons, the mascot toggle, then
            // the site footer's links (its mail link is the first on the page).
            let at = |needle: &str| body.find(needle).unwrap();
            let toggle = at("id=\"lab-surge\"");
            assert!(at("class=\"forma-brand\"") < toggle && toggle < at("href=\"mailto:"));
            if let Some(last) = body.rfind("class=\"lab-button") {
                assert!(last < toggle);
            }
            assert!(!body.contains("<script") && !body.contains("data-forma-island"));
            // The only absolute links are the shared footer's own.
            assert!(!body.contains("<form") && !page.contains("://"));
            assert!(!body.contains(MARKER) && !format!("{head:?}").contains(MARKER));
            let expected = without_nonce(&first);
            for (method, uri) in &requests[1..] {
                let answer = send(&app, method, uri, &headers).await;
                assert!(!answer.2.contains(MARKER), "{method} {uri}");
                assert_eq!(
                    without_nonce(&answer),
                    expected,
                    "{method} {uri} {cookie:?}"
                );
            }
            // Not navigations: the exact refusal, whichever way the path missed.
            for mut fetch in [
                vec![("sec-fetch-mode", "cors"), ("sec-fetch-dest", "empty")],
                vec![
                    ("sec-fetch-mode", "no-cors"),
                    ("sec-fetch-dest", "image"),
                    ("accept", "image/*"),
                ],
                vec![
                    ("sec-fetch-mode", "navigate"),
                    ("sec-fetch-dest", "iframe"),
                    ("accept", "text/html"),
                ],
                vec![("accept", "*/*")],
            ] {
                // Same-origin, as a page's own fetch is: the remove route
                // judges fetch metadata before its session (403 otherwise).
                fetch.push(("sec-fetch-site", "same-origin"));
                fetch.extend(cookie.map(|cookie| ("cookie", cookie)));
                for (method, uri) in &requests {
                    let (status, head, body) = send(&app, method, uri, &fetch).await;
                    assert_eq!(
                        (status, body.as_str()),
                        (StatusCode::NOT_FOUND, json),
                        "{method} {uri} {fetch:?}"
                    );
                    assert_eq!(head[header::CONTENT_TYPE], "application/problem+json");
                    assert!(head.get(header::CONTENT_SECURITY_POLICY).is_none());
                }
            }
        }
        // An older browser with no fetch metadata asking for HTML gets the
        // page; one asking for anything gets the JSON.
        let old = send(&app, "GET", "/admin", &[("accept", "text/html")]).await;
        assert_eq!(old.0, StatusCode::NOT_FOUND);
        assert!(old.2.contains(">Specimen not found</h1>"));
        assert!(without_site_footer(&old.2).contains(">Sign in<"));
        let any = send(&app, "GET", "/admin", &[("accept", "*/*")]).await;
        assert_eq!(any.2, json);
        // A served answer is untouched.
        let live = send(&app, "GET", "/health/live", NAVIGATE).await;
        assert_eq!((live.0, live.2.as_str()), (StatusCode::OK, ""));
    }

    /// APP-217: 403, 409 `busy` (APP-086), 413, 429 and 503 keep their status
    /// and headers, show their own words, and are the same page for every
    /// viewer.
    #[tokio::test]
    async fn the_other_refusals_are_their_own_page_for_everyone() {
        let (_, errors, _) = lab_pages();
        let app = lab_app(errors);
        let member = [NAVIGATE, &[("cookie", "__Host-genui_session=abc")]].concat();
        let guest = [NAVIGATE, &[("cookie", "__Host-genui_shared=abc")]].concat();
        for (method, uri, status, title, words) in [
            (
                "POST",
                "/forbidden",
                403,
                "Safety interlock tripped",
                "or it came from another site, so nothing was changed. Go back, refresh the page, and try again.",
            ),
            (
                "GET",
                "/held",
                409,
                "Busy right now",
                "We're busy with another change right now, so nothing was done. Wait a few seconds, then refresh this page.",
            ),
            (
                "POST",
                "/large",
                413,
                "Sample too large",
                "That upload is over the size limit, so nothing was saved. Try a smaller file.",
            ),
            (
                "GET",
                "/busy",
                429,
                "Reactor cooling down",
                "Too many requests in a short time. Wait about 5 minutes, then refresh this page.",
            ),
            (
                "GET",
                "/down",
                503,
                "Containment field offline",
                "Something on our side is down for a moment. Your data is safe. Try again in a minute.",
            ),
        ] {
            let answer = send(&app, method, uri, NAVIGATE).await;
            let (code, head, body) = &answer;
            assert_eq!(code.as_u16(), status, "{uri}");
            assert_eq!(head[header::CONTENT_TYPE], "text/html; charset=utf-8");
            assert!(policy(head).contains("frame-ancestors 'none'"));
            assert_eq!(head[header::CACHE_CONTROL], "no-store");
            assert!(body.contains(&format!("<title>{title} · Forma</title>")), "{uri}");
            assert!(body.contains(&format!(">{title}</h1>")), "{uri}");
            assert!(body.contains(words), "{uri}: {body}");
            assert!(body.contains(&format!("ERROR <span>{status}</span>")));
            assert!(!body.contains("class=\"lab-button") && !body.contains("<script"));
            for other in [&member, &guest] {
                let theirs = send(&app, method, uri, other).await;
                assert_eq!(without_nonce(&theirs), without_nonce(&answer), "{uri}");
            }
        }
        assert_eq!(
            send(&app, "GET", "/busy", NAVIGATE).await.1[header::RETRY_AFTER],
            "300"
        );
        assert_eq!(
            send(&app, "GET", "/held", NAVIGATE).await.1[header::RETRY_AFTER],
            "2"
        );
        // The JSON callers of the same routes are unchanged.
        let fetch = [("sec-fetch-mode", "cors"), ("sec-fetch-dest", "empty")];
        let held = send(&app, "GET", "/held", &fetch).await;
        assert_eq!(
            held.2,
            r#"{"code":"busy","retry_after_seconds":2,"status":409}"#
        );
        assert_eq!(held.1[header::RETRY_AFTER], "2");
        let busy = send(&app, "GET", "/busy", &fetch).await;
        assert_eq!(busy.2, r#"{"code":"too_many_requests","status":429}"#);
        assert_eq!(busy.1[header::RETRY_AFTER], "300");
    }

    /// APP-223: the one site footer in a rendered page: exactly one, from its
    /// opening tag to its own `</footer>` (it holds no other footer).
    fn site_footer(body: &str) -> &str {
        const OPEN: &str = "<footer class=\"site-footer\">";
        assert_eq!(body.matches(OPEN).count(), 1, "exactly one site footer");
        let start = body.find(OPEN).unwrap();
        let end = start + body[start..].find("</footer>").unwrap() + "</footer>".len();
        &body[start..end]
    }
    /// The page with its site footer taken out, to judge the page's own copy.
    fn without_site_footer(body: &str) -> String {
        body.replacen(site_footer(body), "", 1)
    }

    /// APP-223: every page the binary binds, finalized together, and the
    /// binary's own routes (`site`, as `main` composes them) under `uniform`.
    struct AllPages {
        site: Router,
        auth: SsrPages,
        errors: SsrErrorPages,
        admin: genui::org_admin::SsrAdminPages,
        work: genui::query::page::SsrWorkPages,
        canvas: genui::query::canvas::SsrCanvasPages,
        shared: genui::sharing::live::SsrSharedPages,
    }
    fn all_pages() -> AllPages {
        let manifest = assets::try_load_manifest::<Assets>().expect("admin/dist built");
        require_ssr(manifest.route("/notice").map(|entry| entry.mode)).unwrap();
        // The notice page links its CSS and fetches no script.
        assert!(manifest.route("/notice").unwrap().js.is_empty());
        let pages = load_ir_modules::<Assets>(&manifest).unwrap();
        // No stores: readiness never probes, and `/health/ready` stays 503.
        let readiness = genui::readiness::Readiness::start(
            Default::default(),
            Default::default(),
            String::new(),
            None,
        );
        let state = AppState {
            manifest: assets::try_load_manifest::<Assets>().unwrap(),
            readiness,
            home: Some(pages.bind::<HomeProps>("home").unwrap()),
            about: Some(pages.bind::<AboutProps>("about").unwrap()),
            notice: Some(pages.bind::<NoticeProps>("notice").unwrap()),
        };
        let all = AllPages {
            site: genui::http::uniform(site(Arc::new(state))),
            auth: SsrPages {
                auth_origin: Some(AUTH_ORIGIN.into()),
                invite: pages.bind::<InviteProps>("invite").unwrap(),
                signin: pages.bind::<SigninProps>("signin").unwrap(),
                pending: pages.bind::<PendingProps>("pending").unwrap(),
                denied: pages.bind::<DeniedProps>("denied").unwrap(),
                workspace: pages.bind::<WorkspaceProps>("workspace").unwrap(),
                record: pages.bind::<RecordProps>("record").unwrap(),
            },
            errors: SsrErrorPages {
                page: pages.bind::<ErrorProps>("error").unwrap(),
            },
            admin: genui::org_admin::SsrAdminPages {
                page: pages
                    .bind::<genui::org_admin::AdminProps>("orgAdmin")
                    .unwrap(),
            },
            work: genui::query::page::SsrWorkPages {
                page: pages.bind::<genui::query::page::WorkProps>("work").unwrap(),
            },
            canvas: genui::query::canvas::SsrCanvasPages {
                page: pages
                    .bind::<genui::query::canvas::CanvasProps>("canvas")
                    .unwrap(),
            },
            shared: genui::sharing::live::SsrSharedPages {
                auth_origin: None,
                app: pages
                    .bind::<genui::sharing::live::SharedPageProps>("shared")
                    .unwrap(),
                canvas: pages
                    .bind::<genui::sharing::live::SharedCanvasProps>("sharedCanvas")
                    .unwrap(),
            },
        };
        pages.finalize().unwrap();
        all
    }

    /// APP-223: every document-style page carries the one site footer, once,
    /// byte for byte the same, after its `<main>` (so it is the page's
    /// contentinfo landmark); every error page and viewer gets the same one.
    /// The full-screen canvas pages and the workspace entry carry none, and
    /// the canvas links the notice and About in a new tab instead.
    #[tokio::test]
    async fn document_pages_carry_the_one_site_footer_and_the_canvas_none() {
        use genui::http::errors::{ErrorPages as _, ErrorView, Refusal, Viewer};
        use genui::org_admin::AdminPages as _;
        use genui::query::canvas::CanvasPages as _;
        use genui::query::page::WorkPages as _;
        use genui::sharing::live::SharedPages as _;
        let all = all_pages();
        let mut pages: Vec<(String, String)> = Vec::new();
        for path in ["/", "/about", "/notice"] {
            let (status, _, body) = send(&all.site, "GET", path, &[]).await;
            assert_eq!(status, StatusCode::OK, "{path}");
            pages.push((path.into(), body));
        }
        let record = RecordView {
            app: "00000000-0000-4000-8000-0000000000c9".into(),
            work: "00000000-0000-4000-8000-0000000000cd".into(),
            collection: "00000000-0000-4000-8000-0000000000ce".into(),
            record_id: "00000000-0000-4000-8000-0000000000f0".into(),
            schema: "decision".into(),
            schema_version: "1".into(),
            publication: "00000000-0000-4000-8000-0000000000cc".into(),
            work_version: "1".into(),
            version: "1".into(),
            exists: true,
            fields: Vec::new(),
            command: "record_decision".into(),
            action: "/v1/work/00000000-0000-4000-8000-0000000000c9/work/commands/record_decision"
                .into(),
            can_write: true,
            csrf: "C".repeat(43),
            idempotency_key: "0123456789abcdef0123456789abcdef".into(),
            notice: None,
        };
        let auth = &all.auth;
        for (name, response) in [
            (
                "/signin",
                auth.signin(&SigninView {
                    action: None,
                    failed: false,
                }),
            ),
            (
                "/signin/{handle}",
                auth.signin(&SigninView {
                    action: Some("/signin/mrswmz3infvgw3dnnzxxa4lsom".into()),
                    failed: true,
                }),
            ),
            ("/invite", auth.invite(&InviteView::default())),
            (
                "/auth/pending",
                auth.pending(&PendingView {
                    csrf_resend: "R".repeat(43),
                    csrf_signout: "S".repeat(43),
                    resend_available: true,
                    cooldown_seconds: 0,
                    hours_remaining: 0,
                    result: None,
                }),
            ),
            (
                "/auth/callback",
                auth.denied(&DeniedView {
                    csrf_signout: "D".repeat(43),
                }),
            ),
            ("/record", auth.record(&record)),
            (
                "/admin",
                all.admin.page(&genui::org_admin::AdminProps::default()),
            ),
            (
                "/w/{app}/{work}",
                all.work.work(&genui::query::page::WorkProps::default()),
            ),
            (
                "/s/{share}",
                all.shared
                    .app(&genui::sharing::live::SharedPageProps::default()),
            ),
        ] {
            let (status, _, body) = html(response).await;
            assert_eq!(status, StatusCode::OK, "{name}");
            pages.push((name.into(), body));
        }
        for (refusal, viewer) in [
            (Refusal::NotFound, Some(Viewer::SignedOut)),
            (Refusal::NotFound, Some(Viewer::Member)),
            (Refusal::NotFound, Some(Viewer::Guest)),
            (Refusal::CrossSite, None),
            (Refusal::Busy, None),
            (Refusal::PayloadTooLarge, None),
            (Refusal::TooManyRequests, None),
            (Refusal::Unavailable, None),
        ] {
            let view = ErrorView {
                refusal,
                viewer,
                wait: "about 5 minutes".into(),
            };
            let page = all.errors.render(&view).expect("the error page renders");
            pages.push((format!("/error {refusal:?} {viewer:?}"), html(page).await.2));
        }
        assert_eq!(pages.len(), 3 + 9 + 8);
        let footer = site_footer(&pages[0].1).to_owned();
        for (name, body) in &pages {
            let count = body.matches("<footer class=\"site-footer\">").count();
            assert_eq!(count, 1, "{name}: one site footer");
            assert_eq!(site_footer(body), footer, "{name}");
            let at = body.find("<footer class=\"site-footer\">").unwrap();
            let main = body.rfind("</main>").expect("a main landmark");
            assert!(main < at, "{name}: the footer follows the page's main");
            assert_eq!(body.matches("aria-label=\"Footer\"").count(), 1, "{name}");
        }
        // The full-screen canvas pages and the workspace entry: no footer.
        let canvas = html(
            all.canvas
                .canvas(&genui::query::canvas::CanvasProps::default()),
        )
        .await;
        assert_eq!(canvas.0, StatusCode::OK);
        let shared_canvas = html(
            all.shared
                .canvas(&genui::sharing::live::SharedCanvasProps::default()),
        )
        .await;
        assert_eq!(shared_canvas.0, StatusCode::OK);
        let workspace = html(auth.workspace(&WorkspaceView {
            csrf_signout: "W".repeat(43),
            csrf_signout_all: "A".repeat(43),
            items: Vec::new(),
        }))
        .await;
        for (name, body) in [
            ("/canvas", &canvas.2),
            ("/shared", &shared_canvas.2),
            ("/workspace", &workspace.2),
        ] {
            assert!(
                !body.contains("site-footer") && !body.contains("aria-label=\"Footer\""),
                "{name}"
            );
        }
        // The canvas's Help menu: Feedback, then the notice and About in a
        // new tab, so the canvas keeps its state. One menu in place of the
        // Feedback link keeps the top bar no wider than before.
        let help = canvas
            .2
            .split("<details class=\"cv-help-menu\">")
            .nth(1)
            .expect("the Help menu");
        let help = &help[..help.find("</details>").unwrap()];
        assert_eq!(
            help,
            concat!(
                r#"<summary class="cv-link" title="Feedback, the beta terms and About">Help</summary>"#,
                r#"<div class="cv-help-list">"#,
                r#"<a href="mailto:feedback@getforma.dev" title="Send feedback to feedback@getforma.dev">Feedback</a>"#,
                r#"<a href="/notice" target="_blank" rel="noopener">Beta terms</a>"#,
                r#"<a href="/about" target="_blank" rel="noopener">About</a>"#,
                "</div>",
            )
        );
        assert_eq!(
            canvas
                .2
                .matches("href=\"mailto:feedback@getforma.dev\"")
                .count(),
            1
        );
    }

    /// APP-224: which items the canvas top bar keeps, in order, and where the
    /// collapsible ones go. Create app, Library, Help, the name menu and Sign
    /// out are always in the bar (`canvas.css` never hides them above phone
    /// width). Connected apps, Workspace and, for an admin, Admin are in the
    /// bar and again in the name menu's panel, after its form, for the widths
    /// where the bar's copy is hidden (`data-nav`); a non-admin gets no Admin
    /// link in either place. The organization label carries its full name as
    /// its title, so the ellipsis loses nothing.
    #[tokio::test]
    async fn canvas_top_bar_keeps_its_controls_and_its_menus_take_the_rest() {
        use genui::query::canvas::{CanvasPages as _, CanvasProps};
        let all = all_pages();
        const ORG: &str = "Northwind Regional Community Health Cooperative of the Greater Valley";
        for admin in [false, true] {
            let props = CanvasProps {
                can_build: true,
                can_build_mode: "true".into(),
                csrf_signout: "S".repeat(43),
                csrf_display_name: "N".repeat(43),
                has_live: true,
                live_events: "/v1/events".into(),
                has_organization: true,
                organization: ORG.into(),
                member_label: "Maximiliana Konstantinopoulou-Villanueva".into(),
                member_initials: "MK".into(),
                is_org_admin: admin,
                ..CanvasProps::default()
            };
            let (status, _, body) = html(all.canvas.canvas(&props)).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(
                body.matches(&format!("<span class=\"cv-org\" title=\"{ORG}\">"))
                    .count(),
                1
            );
            let bar = &body[body.find("<div class=\"cv-top-status\">").expect("the bar")..];
            let bar = &bar[..bar.find("</header>").unwrap()];
            let admin_link = r#"<a class="cv-link" href="/admin" data-nav="admin">Admin</a>"#;
            let menu_admin = r#"<a href="/admin" data-nav="admin">Admin</a>"#;
            let mut order = vec![
                "data-create-app>Create app</button>",
                "id=\"cv-summary\"",
                "id=\"cv-live\"",
                "id=\"cv-library-toggle\"",
                r#"<a class="cv-link" href="/shared" data-nav="shared">Connected apps</a>"#,
                "role=\"status\" data-connected-status>",
                r#"<a class="cv-link" href="/workspace" data-nav="workspace">Workspace</a>"#,
            ];
            if admin {
                order.push(admin_link);
            }
            order.extend([
                "<details class=\"cv-help-menu\">",
                "<details class=\"cv-name-menu\">",
                "<div class=\"cv-name-panel\">",
                "action=\"/me/name\" class=\"cv-name-form\"",
                "<div class=\"cv-name-nav\">",
                r#"<a href="/shared" data-nav="shared">Connected apps</a>"#,
                r#"<a href="/workspace" data-nav="workspace">Workspace</a>"#,
            ]);
            if admin {
                order.push(menu_admin);
            }
            order.extend([
                "class=\"cv-avatar\"",
                "action=\"/auth/signout\" class=\"cv-signout\"",
            ]);
            let mut after = 0;
            for marker in &order {
                assert_eq!(
                    bar.matches(marker).count(),
                    1,
                    "admin {admin}: once: {marker}"
                );
                let at = bar.find(marker).unwrap();
                assert!(at >= after, "admin {admin}: in order: {marker}");
                after = at;
            }
            assert_eq!(bar.matches("data-nav=").count(), if admin { 6 } else { 4 });
            assert_eq!(
                body.matches("href=\"/admin\"").count(),
                if admin { 2 } else { 0 }
            );
            // The live chip keeps its words, for the dot's accessible label.
            assert!(bar.contains("role=\"status\"") && bar.contains("data-live-text"));
        }
    }

    /// APP-223: the footer's links are exactly these, in this order: plain
    /// links, the three external ones with `rel="noopener"`, none opening a
    /// new tab, and nothing else in the footer is a link. Three labeled
    /// groups in one "Footer" navigation, then the brand mark (not a link,
    /// hidden from assistive technology) and the line.
    #[tokio::test]
    async fn the_site_footer_links_are_pinned() {
        let all = all_pages();
        let (_, _, body) = send(&all.site, "GET", "/about", &[]).await;
        let footer = site_footer(&body);
        let links: Vec<&str> = footer
            .split("<a ")
            .skip(1)
            .map(|rest| &rest[..rest.find("</a>").expect("a closed link")])
            .collect();
        assert_eq!(
            links,
            [
                r#"href="/">Home"#,
                r#"href="/about">About"#,
                r#"href="/signin">Sign in"#,
                r#"href="/invite">Have an invitation?"#,
                r#"href="https://getforma.dev" rel="noopener">Forma Stack"#,
                r#"href="https://getforma.dev/blog/" rel="noopener">Blog"#,
                r#"href="https://getforma.dev/labs/" rel="noopener">Server lab"#,
                r#"href="mailto:support@getforma.dev">Contact"#,
                r#"href="/notice">Beta terms &amp; privacy"#,
                r#"href="/.well-known/security.txt">Security"#,
            ]
        );
        assert_eq!(footer.matches("href=").count(), links.len());
        for absent in [
            "target=", "<form", "<script", "<img", "<input", "<button", " id=",
        ] {
            assert!(!footer.contains(absent), "{absent}");
        }
        assert!(footer.starts_with(
            r#"<footer class="site-footer"><nav class="site-footer-nav" aria-label="Footer">"#
        ));
        let headings: Vec<&str> = footer
            .split("<h2 class=\"site-footer-heading\">")
            .skip(1)
            .map(|rest| &rest[..rest.find("</h2>").unwrap()])
            .collect();
        assert_eq!(headings, ["Forma Canvas", "Forma", "Help &amp; legal"]);
        assert!(footer.contains(r#"<span class="site-footer-brand" aria-hidden="true"><span class="forma-mark-tile"><span class="forma-mark"></span></span><span>forma<span class="forma-dot">.</span></span></span>"#));
        assert!(footer.ends_with(
            "<span>© 2026 Forma · Forma Canvas is in private beta.</span></p></footer>"
        ));
    }

    /// APP-223: `GET /notice` is public: the complete page policy, no cookie,
    /// and the notice members accept, its version and every paragraph in
    /// order from the one source, the same rows the invitation page shows.
    /// `HEAD` answers with no body; any other method is the uniform 404, as
    /// for `/about` and an unknown path.
    #[tokio::test]
    async fn notice_page_is_public_and_shows_the_one_beta_notice() {
        let all = all_pages();
        let (status, head, body) = send(&all.site, "GET", "/notice", &[]).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(head[header::CONTENT_TYPE], "text/html; charset=utf-8");
        let csp = policy(&head);
        for directive in [
            "default-src 'none'",
            "frame-ancestors 'none'",
            "form-action 'self'",
            "'nonce-",
        ] {
            assert!(csp.contains(directive), "{directive} in {csp}");
        }
        assert_eq!(head[header::CACHE_CONTROL], "no-store");
        assert_eq!(head[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        // The page contract every SSR page carries (refusals alone use `no-referrer`):
        // `/notice` answers exactly as `/about` does.
        let (_, about, _) = send(&all.site, "GET", "/about", &[]).await;
        assert_eq!(
            head[header::REFERRER_POLICY],
            about[header::REFERRER_POLICY]
        );
        assert_eq!(
            head[header::STRICT_TRANSPORT_SECURITY],
            genui::http::STRICT_TRANSPORT_SECURITY
        );
        assert!(head.get(header::SET_COOKIE).is_none());
        assert!(body.contains("<title>Beta terms &amp; privacy</title>"));
        assert_eq!(body.matches("<h1").count(), 1);
        assert!(body.contains(">Beta terms &amp; privacy</h1>"));
        assert!(body.contains("<p class=\"lede\">This is the notice every member accepts when joining. Questions or data requests: <a href=\"mailto:privacy@getforma.dev\">privacy@getforma.dev</a>.</p>"));
        let version = auth::notice::NOTICE_VERSION;
        assert!(body.contains(&format!("data-notice-version=\"{version}\"")));
        assert!(body.contains(&format!("Beta notice, version <span>{version}</span>")));
        assert!(body.contains(&format!(
            "<h2 id=\"notice-title\">{}</h2>",
            auth::notice::NOTICE_TITLE
        )));
        let (_, _, invite) = html(all.auth.invite(&InviteView::default())).await;
        let mut after = 0;
        for paragraph in auth::notice::NOTICE_PARAGRAPHS {
            let shown = match auth::notice::lead_in(paragraph) {
                (Some(lead), text) => format!("<p><strong>{lead}</strong> {text}</p>"),
                (None, text) => format!("<p>{text}</p>"),
            };
            let at = body[after..]
                .find(&shown)
                .unwrap_or_else(|| panic!("in order: {shown:.60}"));
            after += at + shown.len();
            assert!(
                invite.contains(&shown),
                "as the invitation shows it: {shown:.60}"
            );
        }
        let page = without_site_footer(&body);
        assert!(!page.contains("<script") && !page.contains("<form"));
        assert!(!page.contains("data-forma-island"));
        let (status, head_only, empty) = send(&all.site, "HEAD", "/notice", &[]).await;
        assert_eq!((status, empty.as_str()), (StatusCode::OK, ""));
        assert_eq!(head_only[header::CONTENT_TYPE], "text/html; charset=utf-8");
        assert!(head_only.get(header::SET_COOKIE).is_none());
        let json = r#"{"code":"not_found","status":404}"#;
        let (_, unknown, _) = send(&all.site, "GET", "/no-such-page", &[]).await;
        for method in ["POST", "PUT", "PATCH", "DELETE"] {
            for path in ["/notice", "/about"] {
                let (status, head, body) = send(&all.site, method, path, &[]).await;
                assert_eq!(
                    (status, body.as_str()),
                    (StatusCode::NOT_FOUND, json),
                    "{method} {path}"
                );
                assert_eq!(head, unknown, "{method} {path}");
                // Header order too (review of PR #149, MINOR 1): `HeaderMap` equality ignores it.
                assert_eq!(
                    head.keys().collect::<Vec<_>>(),
                    unknown.keys().collect::<Vec<_>>(),
                    "order"
                );
                assert!(head.get(header::ALLOW).is_none());
            }
        }
    }

    /// APP-223: RFC 9116's `GET /.well-known/security.txt`, as the product
    /// router merges it under the uniform layer and the error-page layer: the
    /// exact bytes as `text/plain` with the non-page headers and HSTS, no
    /// cookie and no page policy. A browser navigation gets the same text
    /// (it is not a refusal). `HEAD` has no body; any other method is the
    /// uniform 404.
    #[tokio::test]
    async fn security_txt_is_the_exact_static_file() {
        let (_, errors, _) = lab_pages();
        let app = genui::http::errors::ErrorPageLayer::new(Arc::new(errors), auth::cookies::viewer)
            .serve(genui::http::uniform(genui::product::security_txt()));
        let path = "/.well-known/security.txt";
        assert_eq!(path, genui::product::SECURITY_TXT_PATH);
        let expected = "Contact: mailto:security@getforma.dev\n\
                        Expires: 2027-11-01T00:00:00.000Z\n\
                        Preferred-Languages: en\n\
                        Canonical: https://beta.getforma.dev/.well-known/security.txt\n";
        assert_eq!(genui::product::SECURITY_TXT, expected);
        let plain = send(&app, "GET", path, &[]).await;
        let navigation = send(&app, "GET", path, NAVIGATE).await;
        for (status, head, body) in [&plain, &navigation] {
            assert_eq!((*status, body.as_str()), (StatusCode::OK, expected));
            assert_eq!(head[header::CONTENT_TYPE], "text/plain; charset=utf-8");
            assert_eq!(head[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
            assert_eq!(head[header::REFERRER_POLICY], "no-referrer");
            assert_eq!(head[header::CACHE_CONTROL], "no-store");
            assert_eq!(
                head[header::STRICT_TRANSPORT_SECURITY],
                genui::http::STRICT_TRANSPORT_SECURITY
            );
            assert!(head.get(header::SET_COOKIE).is_none());
            assert!(head.get(header::CONTENT_SECURITY_POLICY).is_none());
        }
        let (status, head, body) = send(&app, "HEAD", path, &[]).await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, ""));
        assert_eq!(head[header::CONTENT_TYPE], "text/plain; charset=utf-8");
        let json = r#"{"code":"not_found","status":404}"#;
        let (_, unknown, _) = send(&app, "GET", "/.well-known/other.txt", &[]).await;
        for method in ["POST", "PUT", "PATCH", "DELETE"] {
            let (status, head, body) = send(&app, method, path, &[]).await;
            assert_eq!(
                (status, body.as_str()),
                (StatusCode::NOT_FOUND, json),
                "{method}"
            );
            assert_eq!(head, unknown, "{method}");
            // Header order too (review of PR #149, MINOR 1): `HeaderMap` equality ignores it.
            assert_eq!(
                head.keys().collect::<Vec<_>>(),
                unknown.keys().collect::<Vec<_>>(),
                "order"
            );
            assert!(head.get(header::ALLOW).is_none());
        }
        // A browser that posts to it gets the themed 404 like any wrong method.
        let (status, head, body) = send(&app, "POST", path, NAVIGATE).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(head[header::CONTENT_TYPE], "text/html; charset=utf-8");
        assert!(body.contains(">Specimen not found</h1>"));
    }

    /// The shared entry submits locally, then redirects to the configured
    /// provider. The originating document must permit that exact second hop.
    #[tokio::test]
    async fn shared_auth_entry_keeps_the_exact_provider_form_policy() {
        const AUTH_ORIGIN: &str = "https://localhost:7697";
        use genui::sharing::live::{
            SharedCanvasProps, SharedPageProps, SharedPages, SsrSharedPages,
        };
        let manifest = assets::try_load_manifest::<Assets>().unwrap();
        let modules = load_ir_modules::<Assets>(&manifest).unwrap();
        modules.bind::<HomeProps>("home").unwrap();
        modules.bind::<AboutProps>("about").unwrap();
        modules.bind::<InviteProps>("invite").unwrap();
        modules.bind::<SigninProps>("signin").unwrap();
        modules.bind::<PendingProps>("pending").unwrap();
        modules.bind::<DeniedProps>("denied").unwrap();
        modules.bind::<WorkspaceProps>("workspace").unwrap();
        modules.bind::<RecordProps>("record").unwrap();
        modules
            .bind::<genui::query::page::WorkProps>("work")
            .unwrap();
        modules
            .bind::<genui::query::canvas::CanvasProps>("canvas")
            .unwrap();
        let mut pages = SsrSharedPages {
            auth_origin: Some(AUTH_ORIGIN.into()),
            app: modules.bind::<SharedPageProps>("shared").unwrap(),
            canvas: modules.bind::<SharedCanvasProps>("sharedCanvas").unwrap(),
        };
        let _ = modules.bind::<genui::org_admin::AdminProps>("orgAdmin");
        let _ = modules.bind::<ErrorProps>("error");
        let _ = modules.bind::<NoticeProps>("notice");
        modules.finalize().unwrap();
        let key = "11111111-1111-4111-8111-111111111111.22222222-2222-4222-8222-222222222222";
        let mut entry = SharedPageProps {
            title: "Shared app".into(),
            share_id: key.into(),
            needs_sign_in: true,
            can_sign_up: true,
            sign_in_action: format!("/auth/shared/{key}/start"),
            sign_in_csrf: "synthetic-csrf".into(),
            ..Default::default()
        };
        let mut fixtures = serde_json::Map::new();
        for (name, signup) in [("anonymous", true), ("verification_pending", false)] {
            entry.can_sign_up = signup;
            let (status, headers, body) = html(pages.app(&entry)).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(
                form_action(&headers),
                format!("form-action 'self' {AUTH_ORIGIN}")
            );
            assert!(headers[header::CACHE_CONTROL]
                .to_str()
                .unwrap()
                .contains("no-store"));
            let csp = policy(&headers);
            assert!(csp.contains("frame-ancestors 'none'") && csp.contains("nonce-"));
            assert!(body.contains(&format!("action=\"{}\"", entry.sign_in_action)));
            assert!(body.contains("value=\"sign_in\""));
            assert_eq!(body.contains("value=\"sign_up\""), signup);
            fixtures.insert(name.into(), serde_json::json!({
                "body": body,
                "headers": headers.iter().map(|(k,v)| (k.to_string(),v.to_str().unwrap().to_owned())).collect::<std::collections::BTreeMap<_,_>>()
            }));
        }
        // Wrong-account neutral entry has the same handoff with signout too.
        entry.can_sign_out = true;
        assert_eq!(
            form_action(&html(pages.app(&entry)).await.1),
            format!("form-action 'self' {AUTH_ORIGIN}")
        );
        entry.needs_sign_in = false;
        for available in [false, true] {
            entry.available = available;
            assert_eq!(
                form_action(&html(pages.app(&entry)).await.1),
                "form-action 'self'"
            );
        }
        assert_eq!(
            form_action(&html(pages.canvas(&SharedCanvasProps::default())).await.1),
            "form-action 'self'"
        );
        // An absent provider cannot widen the policy. It is also the browser
        // negative control: the same native form's external redirect is blocked.
        pages.auth_origin = None;
        entry.needs_sign_in = true;
        entry.available = false;
        entry.can_sign_up = true;
        let (_, headers, body) = html(pages.app(&entry)).await;
        assert_eq!(form_action(&headers), "form-action 'self'");
        fixtures.insert("no_provider".into(), serde_json::json!({
            "body": body,
            "headers": headers.iter().map(|(k,v)| (k.to_string(),v.to_str().unwrap().to_owned())).collect::<std::collections::BTreeMap<_,_>>()
        }));
        // Invalid origins are rejected by AuthConfig before renderer wiring;
        // shared_entry_origin_is_an_exact_trusted_configuration_value covers it.
        if let Some(path) = std::env::var_os("GENUI_SHARED_ENTRY_FIXTURE") {
            std::fs::write(path, serde_json::to_vec_pretty(&fixtures).unwrap()).unwrap();
        }
    }

    /// APP-074: the invitation entry renders natively with no script and
    /// `no-store`; one labeled, keyboard-reachable code field posts to
    /// `/invite/validate`; the neutral refusal and the limit are announced
    /// and tied to the field; no code value is ever rendered. Trial plan D5:
    /// the whole beta notice (version `NOTICE_VERSION`, from the one
    /// constant) is on the page, and the form carries the required `consent`
    /// checkbox with value `1`, the only value attribute on the page.
    #[tokio::test]
    async fn invite_page_renders_entry_refusal_and_limit_without_javascript() {
        let pages = pages();
        let (status, headers, body) = html(pages.invite(&InviteView::default())).await;
        assert_eq!(status, StatusCode::OK);
        assert!(headers[header::CACHE_CONTROL]
            .to_str()
            .unwrap()
            .contains("no-store"));
        assert!(headers.contains_key(header::CONTENT_SECURITY_POLICY));
        assert_eq!(
            form_action(&headers),
            format!("form-action 'self' {AUTH_ORIGIN}"),
            "the 303 to the auth origin is a hop of this form's submission"
        );
        assert!(body.contains("action=\"/invite/validate\""));
        assert!(body.contains("method=\"post\""));
        assert!(body.contains("for=\"invite-code\"") && body.contains("id=\"invite-code\""));
        assert!(body.contains("name=\"code\"") && body.contains("autocomplete=\"off\""));
        assert!(!body.contains("<script src"));
        assert!(!body.contains("role=\"alert\""));
        assert!(body.contains("aria-describedby=\"invite-help\""));
        // D5: the notice, in full and from the constant, and the consent box.
        assert!(body.contains(auth::notice::NOTICE_TITLE));
        for paragraph in auth::notice::NOTICE_PARAGRAPHS {
            let (lead, text) = auth::notice::lead_in(paragraph);
            assert!(body.contains(text), "{text:.40}");
            if let Some(lead) = lead {
                assert!(body.contains(&format!("<strong>{lead}</strong>")), "{lead}");
            }
        }
        assert!(body.contains(&format!(
            "data-notice-version=\"{}\"",
            auth::notice::NOTICE_VERSION
        )));
        assert!(body.contains("name=\"consent\"") && body.contains("type=\"checkbox\""));
        assert!(body.contains("id=\"invite-consent\"") && body.contains("for=\"invite-consent\""));
        assert!(body.contains(auth::notice::CONSENT_LABEL));
        assert!(body.contains("value=\"1\""));
        assert_eq!(
            body.matches("value=\"").count(),
            1,
            "only the consent checkbox carries a value; a code is never rendered"
        );
        assert!(
            body.matches("required").count() >= 2,
            "the code and the consent are required"
        );
        let (_, _, refused) = html(pages.invite(&InviteView {
            failed: true,
            ..InviteView::default()
        }))
        .await;
        assert!(refused.contains("role=\"alert\"") && refused.contains("could not be used"));
        assert!(refused.contains("aria-describedby=\"invite-error\""));
        assert!(refused.contains("id=\"invite-error\"") && refused.contains("<form"));
        // APP-074 review m4: each limit names its window; an outage is a page.
        for (window, says) in [
            (auth::InviteLimit::Minute, "in the last minute"),
            (auth::InviteLimit::Day, "today. Try again tomorrow"),
            (auth::InviteLimit::Service, "across the service today"),
        ] {
            let (_, _, limited) = html(pages.invite(&InviteView {
                limited: Some(window),
                ..InviteView::default()
            }))
            .await;
            assert!(limited.contains("Too many attempts") && limited.contains("role=\"alert\""));
            assert!(limited.contains(says), "{window:?}");
            assert!(limited.contains("aria-describedby=\"invite-error\""));
            assert!(
                !limited.contains("could not be used") && !limited.contains("Wait a few minutes")
            );
        }
        let (_, _, unavailable) = html(pages.invite(&InviteView {
            unavailable: true,
            ..InviteView::default()
        }))
        .await;
        assert!(
            unavailable.contains("unavailable right now") && unavailable.contains("role=\"alert\"")
        );
        assert!(unavailable.contains("<form") && !unavailable.contains("Too many attempts"));
    }

    /// The four APP-009 pages render natively with their typed props, no
    /// script, a fresh nonce policy and `no-store`; forms carry exactly the
    /// synchronizer token and post to the ADR-006 routes.
    #[tokio::test]
    async fn auth_pages_render_typed_props_without_javascript() {
        let pages = pages();
        let (status, headers, body) = html(pages.signin(&SigninView {
            action: Some("/signin/mrswmz3infvgw3dnnzxxa4lsom".into()),
            failed: false,
        }))
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(headers[header::CACHE_CONTROL]
            .to_str()
            .unwrap()
            .contains("no-store"));
        assert!(headers.contains_key(header::CONTENT_SECURITY_POLICY));
        // APP-009 review M1: the sign-in form's 303 goes to the auth origin.
        assert_eq!(
            form_action(&headers),
            format!("form-action 'self' {AUTH_ORIGIN}")
        );
        assert!(policy(&headers).contains("frame-ancestors 'none'"));
        assert!(body.contains("action=\"/signin\""));
        assert!(body.contains("name=\"workspace\""));
        assert!(body.contains("value=\"mrswmz3infvgw3dnnzxxa4lsom\""));
        assert!(body.contains("Switch workspace"));
        assert!(body.contains("method=\"post\""));
        assert!(!body.contains("<script src"));
        assert!(!body.contains("could not continue"));
        let (_, _, body) = html(pages.signin(&SigninView {
            action: None,
            failed: true,
        }))
        .await;
        assert!(body.contains("could not continue") && body.contains("<form"));
        assert!(body.contains("action=\"/signin\"") && body.contains("name=\"workspace\""));
        assert!(!body.contains("Switch workspace"));
        let (_, _, entry) = html(pages.signin(&SigninView {
            action: None,
            failed: false,
        }))
        .await;
        assert!(entry.contains("name=\"workspace\"") && entry.contains("required"));
        assert!(!entry.contains("could not continue") && !entry.contains("<script src"));
        let (_, pending_headers, body) = html(pages.pending(&PendingView {
            csrf_resend: "R".repeat(43),
            csrf_signout: "S".repeat(43),
            resend_available: true,
            cooldown_seconds: 0,
            hours_remaining: 23,
            result: Some(ResendResult::Requested),
        }))
        .await;
        assert!(body.contains("action=\"/auth/pending/resend\""));
        assert_eq!(
            form_action(&pending_headers),
            "form-action 'self'",
            "same-origin forms keep the strict default"
        );
        assert!(body.contains(&format!("value=\"{}\"", "R".repeat(43))));
        assert!(body.contains(&format!("value=\"{}\"", "S".repeat(43))));
        assert!(body.contains(">23<") && body.contains("was requested"));
        assert!(!body.contains("could not be requested"));
        let (_, _, body) = html(pages.pending(&PendingView {
            csrf_resend: "R".repeat(43),
            csrf_signout: "S".repeat(43),
            resend_available: false,
            cooldown_seconds: 41,
            hours_remaining: 0,
            result: Some(ResendResult::Unavailable),
        }))
        .await;
        assert!(body.contains(">41<") && body.contains("could not be requested"));
        assert!(!body.contains("/auth/pending/resend") && !body.contains("is held"));
        let (_, _, body) = html(pages.denied(&DeniedView {
            csrf_signout: "D".repeat(43),
        }))
        .await;
        assert!(body.contains("action=\"/auth/signout\"") && body.contains(&"D".repeat(43)));
        let (_, _, body) = html(pages.workspace(&WorkspaceView {
            csrf_signout: "W".repeat(43),
            csrf_signout_all: "A".repeat(43),
            items: Vec::new(),
        }))
        .await;
        assert!(body.contains("action=\"/auth/signout-all\"") && body.contains(&"A".repeat(43)));
        // APP-076 G9: an empty listing is the neutral line and no list.
        assert!(body.contains("Nothing to open yet.") && !body.contains("class=\"openable\""));
        // APP-026: no recent work and no suggestions, no empty headings.
        assert!(!body.contains("Recent work") && !body.contains("Suggested for you"));
        assert!(!body.contains("<script src"));
        let work = "/w/00000000-0000-4000-8000-000000000065/00000000-0000-4000-8000-0000000000f2";
        let record = "/work/00000000-0000-4000-8000-0000000000c9/00000000-0000-4000-8000-0000000000cd/records/00000000-0000-4000-8000-0000000000ce/00000000-0000-4000-8000-0000000013b1";
        let (status, _, body) = html(pages.workspace(&WorkspaceView {
            csrf_signout: "W".repeat(43),
            csrf_signout_all: "A".repeat(43),
            items: vec![
                auth::WorkspaceItem {
                    title: "Northstar <operations>".into(),
                    href: work.into(),
                    records: Vec::new(),
                    catalog: false,
                },
                auth::WorkspaceItem {
                    title: "Spend Review".into(),
                    href: record.split("/records/").next().unwrap().replacen("/work/", "/w/", 1),
                    records: vec![auth::RecordLink {
                        label: "New decision record".into(),
                        href: record.into(),
                    }],
                    catalog: true,
                },
            ],
        }))
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(!body.contains("Nothing to open yet."));
        assert!(body.contains(&format!("href=\"{work}\"")));
        // ADR-011: each work opens on the canvas too.
        assert!(body.contains("href=\"/canvas\"") && body.contains("Open the canvas"));
        assert!(body.contains("href=\"/canvas#g-00000000-0000-4000-8000-0000000000f2\""));
        assert!(
            body.contains(&format!("href=\"{record}\"")) && body.contains("New decision record")
        );
        // Titles are text, never markup.
        assert!(body.contains("Northstar &lt;operations&gt;") && !body.contains("<operations>"));
        // APP-026: the company home leads with recent work, then the
        // permitted Library entries as suggestions; each list holds only its
        // own items (cut from the authorized listing, `auth::home_sections`).
        let section = |id: &str| {
            let start = body
                .find(&format!("id=\"{id}\""))
                .unwrap_or_else(|| panic!("{id}"));
            let rest = &body[start..];
            rest[..rest.find("</section>").unwrap()].to_owned()
        };
        let recent = section("home-recent");
        let suggested = section("home-suggested");
        assert!(recent.contains("Recent work") && recent.contains(&format!("href=\"{work}\"")));
        assert!(!recent.contains("Spend Review"));
        assert!(suggested.contains("Suggested for you") && suggested.contains("Spend Review"));
        assert!(!suggested.contains("Northstar"));
        // Workspace props carry no provenance: generated or uploaded work
        // must not be presented as an operator-seeded library definition.
        assert_eq!(body.matches("Saved work.").count(), 2);
        assert!(!body.contains("Seeded definition"));
        assert!(!body.contains("Sources seeded by the operator"));
        assert!(!body.contains("<script src"));
    }

    /// APP-030: the record page tells the states of a command apart. A
    /// record not yet filed, a pending command (the same command still in
    /// flight, or the record busy), a committed one (new, or already
    /// stored), a refused one, an unconfirmed result and a conflict (the
    /// record changed, or the saved app moved) each show their own one
    /// message and no other state's. After any of them the form carries the
    /// record's current version, so a resubmission cannot overwrite a newer
    /// record without a conflict; no message speaks of a payment.
    #[tokio::test]
    async fn record_page_tells_absent_pending_committed_failed_unknown_and_conflict_apart() {
        let pages = pages();
        let view = RecordView {
            app: "00000000-0000-4000-8000-000000003001".into(),
            work: "00000000-0000-4000-8000-000000003011".into(),
            collection: "00000000-0000-4000-8000-000000003012".into(),
            record_id: "00000000-0000-4000-8000-0000000030b1".into(),
            schema: "entries".into(),
            schema_version: "1".into(),
            publication: "00000000-0000-4000-8000-000000003013".into(),
            work_version: "1".into(),
            version: "7".into(),
            exists: true,
            fields: vec![commands::FieldRow {
                id: "title".into(),
                kind: "text".into(),
                value: "Site visit".into(),
                input: "value.title".into(),
                spec: "{\"type\":\"text\"}".into(),
                spec_input: "spec.title".into(),
                options: String::new(),
                nullable: false,
                writable: true,
                choices: Vec::new(),
                nothing_to_choose: false,
            }],
            command: "revise".into(),
            action: "/v1/work/00000000-0000-4000-8000-000000003001/00000000-0000-4000-8000-000000003011/commands/revise".into(),
            can_write: true,
            csrf: "C".repeat(43),
            idempotency_key: "0123456789abcdef0123456789abcdef".into(),
            notice: None,
        };
        // (state, its message, announced as an alert)
        let states = [
            (Notice::Committed, "The command was committed", false),
            (Notice::Replayed, "had already been committed", false),
            (
                Notice::Conflict,
                "The record changed before your command",
                true,
            ),
            (Notice::Stale, "moved to a newer revision", true),
            (Notice::InFlight, "still being committed", true),
            (Notice::Busy, "The record was busy", true),
            (Notice::Refused, "The command was refused", true),
            (Notice::Unknown, "could not be confirmed", true),
        ];
        let current_version = |body: &str| {
            body.contains("name=\"expected_record_version\" value=\"7\"")
                || body.contains("value=\"7\" name=\"expected_record_version\"")
        };
        for (state, message, alert) in states {
            let mut shown = view.clone();
            shown.notice = Some(state);
            let (status, _, body) = html(pages.record(&shown)).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            assert!(body.contains(message), "{}: {body}", state.name());
            for (other, text, _) in states {
                assert!(
                    other == state || !body.contains(text),
                    "{} also shows {}",
                    state.name(),
                    other.name()
                );
            }
            assert_eq!(
                body.matches("class=\"notice\"").count(),
                1,
                "{}",
                state.name()
            );
            assert_eq!(
                body.matches("role=\"alert\"").count(),
                usize::from(alert),
                "{}",
                state.name()
            );
            assert_eq!(
                body.matches("role=\"status\"").count(),
                usize::from(!alert),
                "{}",
                state.name()
            );
            // Recovery is the form again: the record's current version and
            // one key, so storage judges the resubmission against the record
            // as it is now.
            assert!(current_version(&body), "{}", state.name());
            assert_eq!(body.matches("0123456789abcdef0123456789abcdef").count(), 1);
            assert!(body.contains("Record version") && !body.contains("No record committed yet"));
            let lower = body.to_lowercase();
            for word in ["payment", "paid", "charged", "refund"] {
                assert!(!lower.contains(word), "{} speaks of {word}", state.name());
            }
        }
        // No command yet: no message at all.
        let (_, _, body) = html(pages.record(&view)).await;
        assert_eq!(body.matches("class=\"notice\"").count(), 0);
        assert!(current_version(&body));
        // A record not yet filed says so, and its form expects version 0.
        let mut absent = view.clone();
        absent.exists = false;
        absent.version = "0".into();
        let (_, _, body) = html(pages.record(&absent)).await;
        assert!(body.contains("No record committed yet") && !body.contains("Record version"));
        assert!(
            body.contains("name=\"expected_record_version\" value=\"0\"")
                || body.contains("value=\"0\" name=\"expected_record_version\"")
        );
        assert_eq!(body.matches("class=\"notice\"").count(), 0);
        // A reader without write access is offered no form in any state.
        let mut reader = view.clone();
        reader.can_write = false;
        reader.notice = Some(Notice::Conflict);
        let (_, _, body) = html(pages.record(&reader)).await;
        assert!(!body.contains("<form") && body.contains("The record changed before your command"));
    }

    /// APP-013 (D7.16): the record page renders its field rows and a form
    /// carrying exactly the per-render key, the token and the premise as
    /// hidden fields, without JavaScript; a reader without record_write sees
    /// no form; a notice flag shows its one message.
    #[tokio::test]
    async fn record_page_renders_rows_and_the_keyed_form_without_javascript() {
        let pages = pages();
        let row = |id: &str, kind: &str, value: &str, options: &str| commands::FieldRow {
            id: id.into(),
            kind: kind.into(),
            value: value.into(),
            input: format!("value.{id}"),
            spec: format!("{{\"type\":\"{kind}\"}}"),
            spec_input: format!("spec.{id}"),
            options: options.into(),
            nullable: id == "priority",
            writable: true,
            choices: Vec::new(),
            nothing_to_choose: false,
        };
        let view = RecordView {
            app: "00000000-0000-4000-8000-0000000000c9".into(),
            work: "00000000-0000-4000-8000-0000000000cd".into(),
            collection: "00000000-0000-4000-8000-0000000000ce".into(),
            record_id: "00000000-0000-4000-8000-0000000000f0".into(),
            schema: "decision".into(),
            schema_version: "1".into(),
            publication: "00000000-0000-4000-8000-0000000000cc".into(),
            work_version: "1".into(),
            version: "1".into(),
            exists: true,
            fields: vec![
                row(
                    "status",
                    "enum",
                    "needs_context",
                    "needs_context | reviewed",
                ),
                row("note", "text", "Review required", ""),
                row("priority", "enum", "", "low | high"),
            ],
            command: "record_decision".into(),
            action: "/v1/work/00000000-0000-4000-8000-0000000000c9/work/commands/record_decision"
                .into(),
            can_write: true,
            csrf: "C".repeat(43),
            idempotency_key: "0123456789abcdef0123456789abcdef".into(),
            notice: Some(Notice::Conflict),
        };
        let (status, headers, body) = html(pages.record(&view)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert!(headers[header::CACHE_CONTROL]
            .to_str()
            .unwrap()
            .contains("no-store"));
        assert!(!body.contains("<script src"));
        assert!(body.contains("Review required"));
        // APP-090 review: the joined values were the text box's hint; beside
        // the select they are not repeated (the select lists them).
        assert!(!body.contains("needs_context | reviewed"), "{body}");
        assert!(body.contains("name=\"value.status\"") && body.contains("name=\"spec.note\""));
        // APP-090: the enum is a select under the same name, offering the
        // declared values in order with the held one selected; the text
        // field keeps its text box.
        let status = &body[body
            .find("<select id=\"value.status\"")
            .expect("status select")..];
        let status = &status[..status.find("</select>").unwrap()];
        assert!(status.contains("name=\"value.status\""), "{status}");
        let needs = status
            .find("value=\"needs_context\"")
            .expect("needs_context");
        let reviewed = status.find("value=\"reviewed\"").expect("reviewed");
        assert!(
            needs < reviewed && status.matches("<option").count() == 2,
            "{status}"
        );
        assert_eq!(status.matches(" selected").count(), 1, "{status}");
        assert!(status[needs..reviewed].contains(" selected"), "{status}");
        assert!(!body.contains("type=\"text\" id=\"value.status\""));
        // APP-090 review: an enum that may be empty and is empty stays empty:
        // "Not set" (the empty value, posted as null) first and selected, so
        // a submit that edits only the note does not write "low".
        let priority = &body[body
            .find("<select id=\"value.priority\"")
            .expect("priority select")..];
        let priority = &priority[..priority.find("</select>").unwrap()];
        assert_eq!(priority.matches("<option").count(), 3, "{priority}");
        assert_eq!(priority.matches(" selected").count(), 1, "{priority}");
        let unset = priority.find(">Not set<").expect("Not set");
        assert!(
            unset < priority.find("value=\"low\"").unwrap(),
            "{priority}"
        );
        let first = &priority[priority.find("<option").unwrap()..unset];
        assert!(
            first.contains("value=\"\"") && first.contains(" selected"),
            "{priority}"
        );
        assert!(body.contains("id=\"value.note\"") && !body.contains("<select id=\"value.note\""));
        assert_eq!(body.matches("0123456789abcdef0123456789abcdef").count(), 1);
        assert!(body.contains(&format!("value=\"{}\"", "C".repeat(43))));
        assert!(
            body.contains("name=\"expected_record_version\" value=\"1\"")
                || body.contains("value=\"1\" name=\"expected_record_version\"")
        );
        assert!(body.contains("The record changed before your command"));
        assert!(!body.contains("was committed"));
        let mut reader = view.clone();
        reader.can_write = false;
        reader.notice = None;
        let (_, _, body) = html(pages.record(&reader)).await;
        assert!(!body.contains("<form") && body.contains("not change it"));
        assert!(!body.contains("The record changed"));
        // APP-013 review m2 and m3: the refused notice; a field the offered
        // command does not write is text, not an input.
        let mut narrow = view.clone();
        narrow.notice = Some(Notice::Refused);
        narrow.fields[1].writable = false;
        let (_, _, body) = html(pages.record(&narrow)).await;
        assert!(
            body.contains("The command was refused") && !body.contains("could not be confirmed")
        );
        assert!(body.contains("name=\"value.status\"") && !body.contains("name=\"value.note\""));
        assert!(!body.contains("name=\"spec.note\""));
        // ADR-020 (APP-205): a reference is a picker of the records the
        // member may read, valued by record id and read as the record's
        // label, the current one selected; an empty target is a disabled
        // select with no value; text fields keep their text box.
        let mut picker = view.clone();
        picker.notice = None;
        let mut item = row("item", "reference", "", "");
        item.choices = vec![
            commands::FieldChoice {
                value: "00000000-0000-4000-8000-0000000000a3".into(),
                label: "Third <item>".into(),
                selected: true,
            },
            commands::FieldChoice {
                value: "00000000-0000-4000-8000-0000000000a2".into(),
                label: "Record".into(),
                selected: false,
            },
        ];
        let mut nothing = row("other", "reference", "", "");
        nothing.nothing_to_choose = true;
        picker.fields = vec![item, nothing, row("note", "text", "", "")];
        let (status, _, body) = html(pages.record(&picker)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let select = &body[body.find("<select id=\"value.item\"").expect("a picker")..];
        let select = &select[..select.find("</select>").unwrap()];
        assert!(select.contains("name=\"value.item\""), "{select}");
        assert!(
            select.contains("value=\"00000000-0000-4000-8000-0000000000a3\" selected")
                && select.contains(">Third &lt;item&gt;</option>"),
            "{select}"
        );
        assert!(!select.contains("value=\"00000000-0000-4000-8000-0000000000a2\" selected"));
        assert!(!body.contains("type=\"text\" id=\"value.item\""));
        let at = body
            .find("id=\"value.other\" name=\"value.other\"")
            .expect("a disabled picker");
        let empty = &body[body[..at].rfind("<select").unwrap()..];
        let empty = &empty[..empty.find("</select>").unwrap()];
        assert!(
            empty.contains("disabled") && empty.contains(">Nothing to choose yet</option>"),
            "{empty}"
        );
        assert!(body.contains("name=\"value.note\""));
        // ADR-020 §9 (APP-208): a multi-select is a checkbox group under the
        // field's one input name, one box per declared value in declaration
        // order, the held ones checked, after an empty hidden sentinel; no
        // select and no text box; its spec is echoed once.
        let mut boxes = view.clone();
        boxes.notice = None;
        let mut tags = row("tags", "multi_enum", "red, blue", "red | green | blue");
        tags.spec = r#"{"type":"multi_enum","values":["red","green","blue"]}"#.into();
        tags.choices = ["red", "green", "blue"]
            .into_iter()
            .map(|value| commands::FieldChoice {
                value: value.into(),
                label: value.into(),
                selected: value != "green",
            })
            .collect();
        boxes.fields = vec![tags, row("note", "text", "", "")];
        let (status, _, body) = html(pages.record(&boxes)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let group = &body[body
            .find("<span class=\"choices\"")
            .expect("a checkbox group")..];
        let group = &group[..group.find("</span>").unwrap()];
        // The sentinel's empty value renders as a bare `value` attribute
        // (HTML: the empty string); it is the group's first input.
        let sentinel = &group[group.find("<input").unwrap()..];
        let sentinel = &sentinel[..sentinel.find('>').unwrap()];
        assert!(
            sentinel.contains("type=\"hidden\"")
                && sentinel.contains("name=\"value.tags\"")
                && (sentinel.contains(" value ")
                    || sentinel.ends_with(" value")
                    || sentinel.contains("value=\"\"")),
            "the empty sentinel: {group}"
        );
        let checkbox = |value: &str| -> String {
            let at = group
                .find(&format!("value=\"{value}\""))
                .unwrap_or_else(|| panic!("a box for {value}: {group}"));
            let start = group[..at].rfind("<input").unwrap();
            let end = at + group[at..].find('>').unwrap();
            group[start..end].to_owned()
        };
        for value in ["red", "green", "blue"] {
            let box_ = checkbox(value);
            assert!(
                box_.contains("type=\"checkbox\"") && box_.contains("name=\"value.tags\""),
                "{box_}"
            );
            assert_eq!(box_.contains("checked"), value != "green", "{box_}");
        }
        assert!(
            group.find("value=\"red\"").unwrap() < group.find("value=\"green\"").unwrap()
                && group.find("value=\"green\"").unwrap() < group.find("value=\"blue\"").unwrap(),
            "declaration order"
        );
        assert!(!body.contains("<select id=\"value.tags\""));
        assert!(!body.contains("type=\"text\" id=\"value.tags\""));
        assert_eq!(body.matches("name=\"spec.tags\"").count(), 1);
        assert!(body.contains("red | green | blue") && body.contains("name=\"value.note\""));
    }

    /// APP-012: the native work page renders each view state from typed
    /// props, with no script; only `ready` shows a value, `ready` and
    /// `empty` show their receipt, and a failed, denied, loading or idle view
    /// shows its message and nothing that could be read as a number.
    #[tokio::test]
    async fn work_page_renders_every_view_state_without_a_fabricated_zero() {
        use axum::response::IntoResponse;
        use genui::query::page::{self as work, Outcome, Reason, SsrWorkPages, WorkPages as _};
        use genui::query::{QueryReceipt, WorkerResult};
        use serde_json::json;
        let manifest = assets::try_load_manifest::<Assets>().expect("admin/dist built");
        require_ssr(manifest.route("/w/{app}/{work}").map(|entry| entry.mode)).unwrap();
        let pages = load_ir_modules::<Assets>(&manifest).unwrap();
        let ssr = SsrWorkPages {
            page: pages.bind::<work::WorkProps>("work").unwrap(),
        };
        // The other pages are bound only so finalize judges the whole build.
        let _ = pages.bind::<HomeProps>("home");
        let _ = pages.bind::<AboutProps>("about");
        let _ = pages.bind::<SigninProps>("signin");
        let _ = pages.bind::<PendingProps>("pending");
        let _ = pages.bind::<DeniedProps>("denied");
        let _ = pages.bind::<WorkspaceProps>("workspace");
        let _ = pages.bind::<InviteProps>("invite");
        let _ = pages.bind::<RecordProps>("record");
        let _ = pages.bind::<genui::query::canvas::CanvasProps>("canvas");
        let shared_page = pages
            .bind::<genui::sharing::live::SharedPageProps>("shared")
            .unwrap();
        pages
            .bind::<genui::sharing::live::SharedCanvasProps>("sharedCanvas")
            .unwrap();
        let _ = pages.bind::<genui::org_admin::AdminProps>("orgAdmin");
        let _ = pages.bind::<ErrorProps>("error");
        let _ = pages.bind::<NoticeProps>("notice");
        pages.finalize().unwrap();
        let view = |id: &str, kind: &str| genui::storage::WorkView {
            id: id.into(),
            title: id.into(),
            kind: kind.into(),
            integer_columns: Vec::new(),
            column_types: Default::default(),
            own_window: false,
        };
        let result = |columns: &[&str], rows: Vec<Vec<serde_json::Value>>| WorkerResult {
            columns: columns.iter().map(|c| (*c).to_owned()).collect(),
            integer_columns: columns
                .iter()
                .filter(|c| matches!(**c, "total_bytes" | "bytes"))
                .map(|c| (*c).to_owned())
                .collect(),
            column_types: Default::default(),
            result_digest: genui::query::worker::result_digest(&rows).unwrap(),
            rows,
            truncated_page: false,
            engine_elapsed_ms: 0,
            wall: Duration::ZERO,
            peak_rss_bytes: 0,
        };
        let receipt = |result: &WorkerResult, digest: &str| QueryReceipt {
            digest: digest.into(),
            document: json!({"digest": digest, "result_digest": result.result_digest, "view_id": "total",
                "source_revisions": [], "parameters": [], "provenance": {}}),
        };
        let total = result(&["total_bytes"], vec![vec![json!("1140000")]]);
        let nothing = result(&["total_bytes"], vec![vec![serde_json::Value::Null]]);
        let buckets = result(
            &["minute", "destination", "bytes"],
            vec![vec![
                json!("2026-10-22T10:00:00Z"),
                json!("203.0.113.9"),
                json!("60000"),
            ]],
        );
        // APP-093 review M4: a money column is shown as currency, its exact
        // minor units kept as the hover title.
        let mut spend = result(
            &["claims", "total_amount"],
            vec![vec![json!("240"), json!("26262004")]],
        );
        spend.column_types = [
            (
                "claims".to_owned(),
                genui::query::worker::ColumnType::Integer,
            ),
            (
                "total_amount".to_owned(),
                genui::query::worker::ColumnType::Money {
                    currency: "USD".into(),
                    minor_unit_exponent: 2,
                },
            ),
        ]
        .into();
        let (ready_receipt, empty_receipt, timeline_receipt, spend_receipt) = (
            receipt(&total, "sha256:receipt-ready"),
            receipt(&nothing, "sha256:receipt-empty"),
            receipt(&buckets, "sha256:receipt-timeline"),
            receipt(&spend, "sha256:receipt-spend"),
        );
        let cards = vec![
            work::card(
                &view("ready", "summary"),
                Outcome::Released(&total, &ready_receipt),
            ),
            work::card(
                &view("spend", "summary"),
                Outcome::Released(&spend, &spend_receipt),
            ),
            work::card(
                &view("timeline", "timeline"),
                Outcome::Released(&buckets, &timeline_receipt),
            ),
            work::card(
                &view("empty", "summary"),
                Outcome::Released(&nothing, &empty_receipt),
            ),
            work::card(
                &view("failed", "summary"),
                Outcome::Failed(Reason::Deadline),
            ),
            work::card(
                &view("unavailable", "summary"),
                Outcome::Failed(Reason::SourceUnavailable),
            ),
            work::card(&view("denied", "summary"), Outcome::Denied),
            work::card(&view("loading", "summary"), Outcome::Loading),
            work::card(&view("idle", "summary"), Outcome::Idle),
        ];
        let outline = genui::storage::WorkOutline {
            title: "Northstar egress".into(),
            presentation: None,
            description: String::new(),
            views: vec![],
            parts: cards
                .iter()
                .enumerate()
                .map(|(row, card)| genui::storage::WorkPart {
                    id: card.id.clone(),
                    title: card.title.clone(),
                    kind: card.kind.clone(),
                    row: row as u32,
                    width: 12,
                    runnable: true,
                    ..Default::default()
                })
                .collect(),
            can_window: true,
            can_destination: true,
            definition_digest: String::new(),
            collections: vec![("collection".into(), "Claim".into())],
            can_write: true,
            sample_data: false,
            query_inputs: Default::default(),
        };
        let form = work::FormValues {
            window_start: "2026-10-22T10:00".into(),
            window_end: "2026-10-22T10:10".into(),
            destination: String::new(),
        };
        let props = work::props(
            &outline,
            "/w/a/w".into(),
            "Q".repeat(43),
            &form,
            false,
            cards,
            work::WorkChrome {
                records: Vec::new(),
                canvas: "/canvas#g-w".into(),
                ..Default::default()
            },
        );
        let (status, headers, body) = html(ssr.work(&props)).await;
        // Evidence: the rendered page of every state (synthetic props).
        if let Some(path) = std::env::var_os("GENUI_WORK_PAGE_SNAPSHOT") {
            std::fs::write(path, &body).unwrap();
        }
        assert_eq!(status, StatusCode::OK);
        assert!(headers[header::CACHE_CONTROL]
            .to_str()
            .unwrap()
            .contains("no-store"));
        assert!(headers.contains_key(header::CONTENT_SECURITY_POLICY));
        assert!(!body.contains("<script src"));
        assert!(body.contains("action=\"/w/a/w\"") && body.contains("method=\"post\""));
        assert!(body.contains(&format!("value=\"{}\"", "Q".repeat(43))));
        assert!(body.contains("value=\"2026-10-22T10:00\""));
        assert!(!body.contains("was not accepted"));
        let section = |id: &str| -> String {
            let start = body
                .find(&format!("data-view=\"{id}\""))
                .unwrap_or_else(|| panic!("{id}"));
            let rest = &body[start..];
            // Native interactive pages add stable text anchors. Judge the
            // rendered badge/content independently of those hydration markers.
            let mut tail = &rest[..rest.find("</section>").unwrap()];
            let mut content = String::new();
            while let Some(start) = tail.find("<!--") {
                content.push_str(&tail[..start]);
                let end = tail[start..].find("-->").unwrap();
                tail = &tail[start + end + 3..];
            }
            content.push_str(tail);
            content
        };
        let ready = section("ready");
        assert!(ready.contains("data-state=\"ready\"") && ready.contains(">1,140,000<"));
        assert!(ready.contains("sha256:receipt-ready") && ready.contains("<details"));
        // APP-090: the receipt of a ready or empty result starts expanded.
        let opened = |html: &str| {
            let tag = &html[html.find("<details class=\"receipt\"").expect("receipt")..];
            tag[..tag.find('>').unwrap()].contains(" open")
        };
        assert!(opened(&ready), "{ready}");
        assert!(ready.contains(&total.result_digest));
        let spend = section("spend");
        assert!(spend.contains(">$262,620.04<") && spend.contains("title=\"26262004\""));
        assert!(!spend.contains(">26,262,004<"));
        let timeline = section("timeline");
        assert!(timeline.contains("<table") && timeline.contains(">60,000<"));
        assert!(timeline.contains("title=\"60000\""));
        assert!(timeline.contains(">minute<") && timeline.contains("sha256:receipt-timeline"));
        let empty = section("empty");
        assert!(empty.contains("data-state=\"empty\"") && empty.contains("No rows matched"));
        assert!(empty.contains("sha256:receipt-empty"));
        assert!(opened(&empty), "{empty}");
        for (id, state, words) in [
            ("empty", "empty", "No rows matched"),
            ("failed", "failed", "No number is shown"),
            ("unavailable", "failed", "source revision is not available"),
            ("denied", "denied", "Nothing is shown"),
            ("loading", "loading", "Nothing is shown until"),
            ("idle", "idle", "Not run yet"),
        ] {
            let html = section(id);
            assert!(html.contains(&format!("data-state=\"{state}\"")), "{id}");
            assert!(html.contains(words), "{id}");
            assert!(!html.contains("class=\"value\""), "{id} shows a value");
            assert!(!html.contains(">0<") && !html.contains("1,140,000"), "{id}");
            if id != "empty" {
                assert!(!html.contains("<details"), "{id} shows a receipt");
            }
        }
        // The queued-out card keeps the `loading` state key but is labelled
        // busy: nothing is loading on a no-JS page (APP-012 review m7).
        let loading = section("loading");
        assert!(loading.contains("<span class=\"badge\">busy</span>"));
        assert!(!loading.contains("<span class=\"badge\">loading</span>"));
        assert!(section("idle").contains("<span class=\"badge\">idle</span>"));
        // A records-only work has no source-query form. It offers the canvas
        // and a new-record link (APP-135).
        let only = work::props(
            &outline,
            "/w/a/w".into(),
            "Q".repeat(43),
            &work::FormValues::default(),
            false,
            Vec::new(),
            work::WorkChrome {
                records: work::record_links(&outline, "app", "work"),
                canvas: work::canvas_href("work"),
                ..Default::default()
            },
        );
        assert!(only.records_only && only.has_records && !only.has_query);
        let (_, _, records_body) = html(ssr.work(&only)).await;
        assert!(!records_body.contains("Window start"));
        assert!(!records_body.contains("Run views"));
        assert!(records_body.contains("Changes appear here and on your canvas."));
        assert!(records_body.contains("Open on the canvas"));
        assert!(records_body.contains("/canvas#g-work"));
        assert!(records_body.contains("New Claim record"));
        assert!(records_body.contains("/work/app/work/records/collection/"));
        // APP-098 DS-84: a work that reads the library's synthetic sample
        // source says so on its own page, as its canvas chip does; any other
        // work shows no such note.
        assert!(!only.sample_data && !records_body.contains("data-sample-data"));
        let sample = work::props(
            &genui::storage::WorkOutline {
                sample_data: true,
                ..outline.clone()
            },
            "/w/a/w".into(),
            "Q".repeat(43),
            &work::FormValues::default(),
            false,
            Vec::new(),
            work::WorkChrome {
                canvas: work::canvas_href("work"),
                ..Default::default()
            },
        );
        assert!(sample.sample_data);
        let (_, _, sample_body) = html(ssr.work(&sample)).await;
        let note = &sample_body[sample_body
            .find("data-sample-data")
            .unwrap_or_else(|| panic!("no sample note: {sample_body}"))..];
        let note = &note[..note.find("</p>").unwrap()];
        assert!(
            note.contains(">Sample data<")
                && note.contains("synthetic sample data")
                && note.contains("Records you file are your own"),
            "{note}"
        );
        // APP-098 DS-40: inside a listed demo organization the work page says
        // its organization, people and records are synthetic, as the canvas
        // does; elsewhere it says nothing.
        assert!(!sample_body.contains("data-demo-data"));
        let demo = work::props(
            &outline,
            "/w/a/w".into(),
            "Q".repeat(43),
            &work::FormValues::default(),
            false,
            Vec::new(),
            work::WorkChrome {
                canvas: work::canvas_href("work"),
                demo: true,
                ..Default::default()
            },
        );
        assert!(demo.demo_data);
        // In a demo organization the Synthetic data note wins over the sample
        // note, whose "Records you file are your own" would contradict it.
        let both = work::props(
            &genui::storage::WorkOutline {
                sample_data: true,
                ..outline.clone()
            },
            "/w/a/w".into(),
            "Q".repeat(43),
            &work::FormValues::default(),
            false,
            Vec::new(),
            work::WorkChrome {
                demo: true,
                ..Default::default()
            },
        );
        assert!(both.demo_data && !both.sample_data);
        let (_, _, demo_body) = html(ssr.work(&demo)).await;
        let demo_note = &demo_body[demo_body
            .find("data-demo-data")
            .unwrap_or_else(|| panic!("no demo note: {demo_body}"))..];
        let demo_note = &demo_note[..demo_note.find("</p>").unwrap()];
        assert!(
            demo_note.contains(">Synthetic data<") && demo_note.contains("made up for the demo"),
            "{demo_note}"
        );
        // APP-144: the admitted form and current records are real native HTML;
        // values remain escaped and commands retain their existing route/key.
        let mut document = only.clone();
        document.forms = vec![genui::query::canvas::FormCardProps {
            id: "form-claim".into(),
            title: "File a claim".into(),
            command: "file_claim".into(),
            action: "/v1/work/app/work/commands/file_claim".into(),
            idempotency_key: "a".repeat(32),
            collection: "collection".into(),
            fields: vec![genui::query::canvas::FormFieldProps {
                id: "description".into(),
                label: "Description".into(),
                input: "value.description".into(),
                value: "<script>untrusted()</script>".into(),
                spec: r#"{"type":"text"}"#.into(),
                spec_input: "spec.description".into(),
                has_text: true,
                writable: true,
                ..Default::default()
            }],
            submit: "File claim".into(),
            ..Default::default()
        }];
        document.forms[0]
            .fields
            .push(genui::query::canvas::FormFieldProps {
                id: "status".into(),
                kind: "enum".into(),
                label: "Status".into(),
                input: "value.status".into(),
                value: "reviewed".into(),
                writable: true,
                has_choices: true,
                spec: r#"{"type":"enum","values":["needs_context","reviewed"]}"#.into(),
                spec_input: "spec.status".into(),
                choices: vec![
                    genui::query::canvas::ChoiceProps {
                        id: "first".into(),
                        value: "needs_context".into(),
                        label: "needs_context".into(),
                        selected: false,
                    },
                    genui::query::canvas::ChoiceProps {
                        id: "current".into(),
                        value: "reviewed".into(),
                        label: "reviewed".into(),
                        selected: true,
                    },
                ],
                ..Default::default()
            });
        document.forms[0]
            .fields
            .push(genui::query::canvas::FormFieldProps {
                id: "item".into(),
                kind: "reference".into(),
                label: "Item".into(),
                input: "value.item".into(),
                // `form_card` carries the selected record as the value.
                value: "00000000-0000-4000-8000-0000000000a3".into(),
                writable: true,
                has_choices: true,
                spec: r#"{"target_input":"items","type":"reference"}"#.into(),
                spec_input: "spec.item".into(),
                choices: vec![
                    genui::query::canvas::ChoiceProps {
                        id: "o0".into(),
                        value: "00000000-0000-4000-8000-0000000000a3".into(),
                        label: "Third item".into(),
                        selected: true,
                    },
                    genui::query::canvas::ChoiceProps {
                        id: "o1".into(),
                        value: "00000000-0000-4000-8000-0000000000a2".into(),
                        label: "Second item".into(),
                        selected: false,
                    },
                ],
                ..Default::default()
            });
        document.forms[0]
            .fields
            .push(genui::query::canvas::FormFieldProps {
                id: "other".into(),
                kind: "reference".into(),
                label: "Other".into(),
                input: "value.other".into(),
                writable: true,
                no_choices: true,
                spec: r#"{"target_input":"elsewhere","type":"reference"}"#.into(),
                spec_input: "spec.other".into(),
                ..Default::default()
            });
        // ADR-020 §9 (APP-208): a multi-select is a checkbox group.
        document.forms[0]
            .fields
            .push(genui::query::canvas::FormFieldProps {
                id: "tags".into(),
                kind: "multi_enum".into(),
                label: "Tags".into(),
                input: "value.tags".into(),
                value: "red, blue".into(),
                writable: true,
                has_checkboxes: true,
                spec: r#"{"type":"multi_enum","values":["red","green","blue"]}"#.into(),
                spec_input: "spec.tags".into(),
                choices: ["red", "green", "blue"]
                    .into_iter()
                    .enumerate()
                    .map(|(index, value)| genui::query::canvas::ChoiceProps {
                        id: format!("o{index}"),
                        value: value.into(),
                        label: value.into(),
                        selected: value != "green",
                    })
                    .collect(),
                ..Default::default()
            });
        document.record_cards = vec![genui::query::canvas::RecordsCardProps {
            id: "claims".into(),
            title: "Claims".into(),
            collection: "collection".into(),
            has_rows: true,
            rows: vec![genui::query::canvas::RecordRowProps {
                id: "claim-one".into(),
                href: "/work/app/work/records/collection/record".into(),
                version: "1".into(),
                commit_sequence: "7".into(),
                cells: vec![work::CellProps {
                    id: "description".into(),
                    text: "Admitted saved record".into(),
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        }];
        document.parts = vec![genui::query::page::PartProps {
            id: "form-claim".into(),
            title: "New Claim record".into(),
            kind: "form".into(),
            class: "document-part document-column-0 document-width-12 document-row-1".into(),
            is_form: true,
            forms: document.forms.clone(),
            ..Default::default()
        }];
        // Shared native HTML uses the same finite layout/data vocabulary but
        // its props cannot carry a form, member link, selector or Ask context.
        let shared = genui::sharing::live::SharedPageProps {
            title: "Shared app".into(),
            available: true,
            parts: vec![
                genui::sharing::live::SharedPartProps {
                    id: "guide".into(),
                    title: "Guide".into(),
                    text: "<script>hostile note</script>".into(),
                    class: "document-part document-column-0 document-width-6 document-row-1".into(),
                    is_note: true,
                    ..Default::default()
                },
                genui::sharing::live::SharedPartProps {
                    id: "write".into(),
                    title: "Save".into(),
                    class: "document-part document-column-6 document-width-6 document-row-1".into(),
                    is_form: true,
                    message: "This form is view only in a shared app.".into(),
                    ..Default::default()
                },
                genui::sharing::live::SharedPartProps {
                    id: "ready".into(),
                    title: "Total".into(),
                    class: "document-part document-column-0 document-width-12 document-row-2"
                        .into(),
                    views: vec![props
                        .views
                        .iter()
                        .find(|v| v.id == "ready")
                        .unwrap()
                        .clone()],
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let (_, _, shared_body) = html(
            shared_page
                .render(&shared, &RenderCtx::new())
                .unwrap()
                .into_response(),
        )
        .await;
        assert!(
            shared_body.find("data-document-part=\"guide\"").unwrap()
                < shared_body.find("data-document-part=\"write\"").unwrap()
        );
        assert!(shared_body.contains("document-column-6 document-width-6 document-row-1"));
        assert!(
            shared_body.contains("&lt;script&gt;hostile note&lt;/script&gt;")
                && !shared_body.contains("<script>hostile")
        );
        assert!(
            shared_body.contains("This form is view only")
                && shared_body.contains("sha256:receipt-ready")
        );
        assert!(
            !shared_body.contains("data-command")
                && !shared_body.contains("data-ask-")
                && !shared_body.contains("/work/")
                && !shared_body.contains("<select")
        );
        // APP-098 DS-84: a shared work that reads the library's synthetic
        // sample source says so to its guest; any other shows no note.
        assert!(!shared_body.contains("data-sample-data"));
        let (_, _, sample_shared) = html(
            shared_page
                .render(
                    &genui::sharing::live::SharedPageProps {
                        sample_data: true,
                        ..shared.clone()
                    },
                    &RenderCtx::new(),
                )
                .unwrap()
                .into_response(),
        )
        .await;
        assert!(!sample_shared.contains("data-demo-data"));
        let (_, _, demo_shared) = html(
            shared_page
                .render(
                    &genui::sharing::live::SharedPageProps {
                        demo_data: true,
                        ..shared.clone()
                    },
                    &RenderCtx::new(),
                )
                .unwrap()
                .into_response(),
        )
        .await;
        assert!(
            demo_shared.contains("data-demo-data") && demo_shared.contains(">Synthetic data<"),
            "no demo note on the guest page"
        );
        let note = &sample_shared[sample_shared
            .find("data-sample-data")
            .unwrap_or_else(|| panic!("no sample note: {sample_shared}"))..];
        let note = &note[..note.find("</p>").unwrap()];
        assert!(
            note.contains(">Sample data<") && note.contains("synthetic sample data"),
            "{note}"
        );
        let (_, headers, document_body) = html(ssr.work(&document)).await;
        assert!(headers[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap()
            .contains("require-trusted-types-for"));
        assert!(document_body.contains("data-document-form=\"form-claim\""));
        assert!(document_body.contains("action=\"/v1/work/app/work/commands/file_claim\""));
        assert!(
            document_body.contains("value=\"reviewed\" selected"),
            "native SSR marks the existing enum value, not the first option"
        );
        assert!(!document_body.contains("value=\"needs_context\" selected"));
        // ADR-020 (APP-205): the native form's reference picker reads as the
        // records' labels with the current record selected; an empty target
        // is a disabled select.
        let picker = &document_body[document_body.find("name=\"value.item\"").expect("a picker")..];
        let picker = &picker[..picker.find("</select>").unwrap()];
        assert!(
            picker.contains("value=\"00000000-0000-4000-8000-0000000000a3\" selected")
                && picker.contains("Third item")
                && picker.contains("Second item")
                && !picker.contains("value=\"00000000-0000-4000-8000-0000000000a2\" selected"),
            "the native picker: {picker}"
        );
        let at = document_body
            .find("name=\"value.other\"")
            .expect("a disabled picker");
        let empty = &document_body[document_body[..at].rfind("<select").unwrap()..];
        let empty = &empty[..empty.find("</select>").unwrap()];
        assert!(
            empty.contains("disabled") && empty.contains(">Nothing to choose yet</option>"),
            "{empty}"
        );
        // ADR-020 §9 (APP-208): the native form's multi-select is a checkbox
        // group (an empty hidden sentinel, then one box per declared value in
        // declaration order, the held ones checked) under one input name, with
        // no select and no text box for it.
        let group = &document_body[document_body
            .find("<fieldset class=\"document-choices\"")
            .expect("a checkbox group")..];
        let group = &group[..group.find("</fieldset>").unwrap()];
        assert_eq!(group.matches("name=\"value.tags\"").count(), 4, "{group}");
        assert!(
            group.contains("type=\"hidden\"")
                && group.contains("<legend>")
                && group.contains(">Tags<"),
            "{group}"
        );
        let red = group.find("value=\"red\"").unwrap();
        let green = group.find("value=\"green\"").unwrap();
        let blue = group.find("value=\"blue\"").unwrap();
        assert!(red < green && green < blue, "declaration order: {group}");
        let box_ = |at: usize| {
            &group[group[..at].rfind("<input").unwrap()..at + group[at..].find('>').unwrap()]
        };
        assert!(box_(red).contains("type=\"checkbox\"") && box_(red).contains("checked"));
        assert!(!box_(green).contains("checked"), "{}", box_(green));
        assert!(box_(blue).contains("checked"));
        assert!(!document_body.contains("<select name=\"value.tags\""));
        assert!(!document_body.contains("name=\"value.tags\" type=\"text\""));
        assert!(document_body.contains(&format!("value=\"{}\"", "a".repeat(32))));
        assert!(!document_body.contains("<script>untrusted()"));
        assert!(document_body.contains("&lt;script&gt;untrusted()&lt;/script&gt;"));
        assert!(
            document_body.contains("Admitted saved record")
                && document_body.contains("Commit ")
                && document_body.contains(">7<")
        );
        assert!(document_body.contains("/work/app/work/records/collection/record"));
        document.forms.clear();
        document.parts[0].forms.clear();
        let (_, _, read_only) = html(ssr.work(&document)).await;
        assert!(read_only.contains("Admitted saved record"));
        assert!(!read_only.contains("data-document-form=\"form-claim\""));
        let mut no_records = outline.clone();
        no_records.collections.clear();
        no_records.can_write = false;
        let blank = work::props(
            &no_records,
            "/w/a/w".into(),
            "Q".repeat(43),
            &work::FormValues::default(),
            true,
            Vec::new(),
            work::WorkChrome {
                records: Vec::new(),
                canvas: work::canvas_href("work"),
                ..Default::default()
            },
        );
        assert!(!blank.records_only && !blank.has_query && blank.form_error);
        let (_, _, blank_body) = html(ssr.work(&blank)).await;
        assert!(!blank_body.contains("This work keeps records."));
        assert!(!blank_body.contains("Window start"));
        assert!(blank_body.contains("was not accepted"));
        // A refused window echoes the form, says nothing ran, and runs nothing.
        let mut refused = props.clone();
        refused.form_error = true;
        refused.views = vec![work::card(&view("total", "summary"), Outcome::Idle)];
        refused.parts = vec![work::PartProps {
            id: "total".into(),
            class: "document-part document-column-0 document-width-12 document-row-1".into(),
            views: refused.views.clone(),
            ..Default::default()
        }];
        let (_, _, body) = html(ssr.work(&refused)).await;
        assert!(body.contains("was not accepted") && !body.contains("class=\"value\""));
    }

    /// APP-028: the trusted renderer catalog. Every registered renderer kind
    /// (admission's `RENDERERS`: the nine launch kinds and the six records
    /// kinds) is placed on one work document whose every title, label, value,
    /// column name, note, form field, filter, record text and receipt is
    /// hostile: a script, an attribute break, HTML entities, a comment break,
    /// an SVG break, bidi controls and a 2,000-character value. The native
    /// SSR page renders each kind's content, every hostile string arrives as
    /// escaped text and never as markup, and chart geometry is numbers only.
    /// The same props, serialized as the document route serializes them for
    /// the island (`Accept: application/json`, routes.rs `work_page`), must
    /// equal `admin/test/fixtures/renderer-catalog.json`, which
    /// `admin/test/renderer-catalog.test.ts` renders through the adoption
    /// renderer. `GENUI_RENDERER_CATALOG_FIXTURE=write` rewrites the fixture;
    /// `GENUI_RENDERER_CATALOG_MEASURE=<path>` records render timings.
    #[tokio::test]
    async fn renderer_catalog_renders_every_kind_escaped_on_native_ssr() {
        use genui::admission::validate::{RECORD_KINDS, RENDERERS, RENDERER_VERSION};
        use genui::query::canvas::{ChoiceProps, FormCardProps, FormFieldProps};
        use genui::query::page::{self as work, Outcome, SsrWorkPages, WorkPages as _};
        use genui::query::record_components::{
            RecordCellProps, RecordColumnProps, RecordComponentProps, RecordFilterProps,
            RecordGroupProps, RecordOptionProps, RecordRowProps,
        };
        use genui::query::worker::ColumnType;
        use genui::query::{QueryReceipt, WorkerResult};
        use serde_json::{json, Value};
        let manifest = assets::try_load_manifest::<Assets>().expect("admin/dist built");
        require_ssr(manifest.route("/w/{app}/{work}").map(|entry| entry.mode)).unwrap();
        let pages = load_ir_modules::<Assets>(&manifest).unwrap();
        let ssr = SsrWorkPages {
            page: pages.bind::<work::WorkProps>("work").unwrap(),
        };
        // The other pages are bound only so finalize judges the whole build.
        let _ = pages.bind::<HomeProps>("home");
        let _ = pages.bind::<AboutProps>("about");
        let _ = pages.bind::<SigninProps>("signin");
        let _ = pages.bind::<PendingProps>("pending");
        let _ = pages.bind::<DeniedProps>("denied");
        let _ = pages.bind::<WorkspaceProps>("workspace");
        let _ = pages.bind::<InviteProps>("invite");
        let _ = pages.bind::<RecordProps>("record");
        let _ = pages.bind::<genui::query::canvas::CanvasProps>("canvas");
        let _ = pages.bind::<genui::sharing::live::SharedPageProps>("shared");
        let _ = pages.bind::<genui::sharing::live::SharedCanvasProps>("sharedCanvas");
        let _ = pages.bind::<genui::org_admin::AdminProps>("orgAdmin");
        let _ = pages.bind::<ErrorProps>("error");
        let _ = pages.bind::<NoticeProps>("notice");
        pages.finalize().unwrap();

        // The catalog is exactly the registered set at renderer version 1: a
        // new kind fails here until it has its renderer, its admission
        // contract and its place in this proof.
        const LAUNCH: [&str; 9] = [
            "summary", "table", "detail", "timeline", "chart", "filter", "form", "note", "status",
        ];
        assert_eq!(RENDERER_VERSION, 1);
        assert_eq!(
            RENDERERS.to_vec(),
            [LAUNCH.as_slice(), RECORD_KINDS.as_slice()].concat()
        );

        // The island adopts only a document whose path is `/w/<uuid>/<uuid>`
        // (work/document.ts `startDocument`), so the catalog page carries
        // real identifiers.
        const APP: &str = "0a0a0a0a-0a0a-4a0a-8a0a-0a0a0a0a0a0a";
        const WORK: &str = "0b0b0b0b-0b0b-4b0b-8b0b-0b0b0b0b0b0b";
        let path = format!("/w/{APP}/{WORK}");
        let action = format!("/v1/work/{APP}/{WORK}/commands/file_claim");

        const SCRIPT: &str = "<script>alert(1)</script>";
        const ATTRIBUTE: &str = "\"><img src=x onerror=alert(2)>";
        const ENTITY: &str = "&lt;b&gt;&amp;&#x3C;i&#x3E;";
        const COMMENT: &str = "--><!--<script>alert(3)</script>";
        const SVG: &str = "</svg><svg onload=alert(4)>";
        const BIDI: &str = "\u{202E}fdp.exe\u{202C}\u{2066}x\u{2069}\u{200F}";
        let hostile = |tag: &str| format!("{tag} {SCRIPT}{ATTRIBUTE}{ENTITY}{COMMENT}{SVG}{BIDI}");
        // Admission's longest text (TEXT_CHARACTERS), ending in markup.
        let long = format!("{}{SCRIPT}", "W".repeat(2000 - SCRIPT.len()));
        assert_eq!(long.chars().count(), 2000);

        let integer = |columns: &[&String]| {
            columns
                .iter()
                .map(|column| ((*column).clone(), ColumnType::Integer))
                .collect()
        };
        let released =
            |columns: Vec<String>, integers: &[&String], rows: Vec<Vec<Value>>| WorkerResult {
                integer_columns: integers.iter().map(|c| (*c).clone()).collect(),
                column_types: integer(integers),
                result_digest: genui::query::worker::result_digest(&rows).unwrap(),
                columns,
                rows,
                truncated_page: false,
                engine_elapsed_ms: 0,
                wall: Duration::ZERO,
                peak_rss_bytes: 0,
            };
        let (label, amount) = (hostile("column"), hostile("amount"));
        let one = |value: &str| {
            released(
                vec![label.clone(), amount.clone()],
                &[&amount],
                vec![vec![json!(value), json!("1140000")]],
            )
        };
        let results: Vec<(&str, WorkerResult)> = vec![
            ("summary", one(&hostile("summary value"))),
            ("status", one(&hostile("status value"))),
            (
                "detail",
                released(
                    vec![label.clone(), hostile("note"), amount.clone()],
                    &[&amount],
                    vec![vec![
                        json!(hostile("detail value")),
                        json!(long),
                        json!("42"),
                    ]],
                ),
            ),
            (
                "table",
                released(
                    vec![label.clone(), amount.clone()],
                    &[&amount],
                    (0..3)
                        .map(|n| {
                            vec![
                                json!(hostile(&format!("row {n}"))),
                                json!(format!("{}", n + 1)),
                            ]
                        })
                        .collect(),
                ),
            ),
            (
                "filter",
                released(
                    vec![label.clone(), amount.clone()],
                    &[&amount],
                    vec![
                        vec![json!(long), json!("7")],
                        vec![json!(hostile("filter value")), json!("9")],
                    ],
                ),
            ),
            (
                "chart",
                released(
                    vec![label.clone(), amount.clone()],
                    &[&amount],
                    (0..3)
                        .map(|n| {
                            vec![
                                json!(hostile(&format!("bar {n}"))),
                                json!(format!("{}", (n + 1) * 10)),
                            ]
                        })
                        .collect(),
                ),
            ),
            (
                // 30 timed points: drawn as an area under a line.
                "timeline",
                released(
                    vec!["minute".into(), label.clone(), amount.clone()],
                    &[&amount],
                    (0..30)
                        .map(|n| {
                            vec![
                                json!(format!("2026-10-22T10:{n:02}:00Z")),
                                json!(hostile("point")),
                                json!(format!("{}", 60_000 + n * 1_000)),
                            ]
                        })
                        .collect(),
                ),
            ),
        ];
        let receipts: Vec<QueryReceipt> = results
            .iter()
            .map(|(kind, result)| QueryReceipt {
                digest: format!("sha256:receipt-{kind}"),
                document: json!({"digest": format!("sha256:receipt-{kind}"), "result_digest": result.result_digest,
                    "view_id": kind, "label": hostile("receipt"), "source_revisions": [], "parameters": [], "provenance": {}}),
            })
            .collect();
        let cards: Vec<_> = results
            .iter()
            .zip(&receipts)
            .map(|((kind, result), receipt)| {
                work::card(
                    &genui::storage::WorkView {
                        id: (*kind).into(),
                        title: hostile(kind),
                        kind: (*kind).into(),
                        integer_columns: result.integer_columns.iter().cloned().collect(),
                        column_types: result.column_types.clone(),
                        own_window: false,
                    },
                    Outcome::Released(result, receipt),
                )
            })
            .collect();
        for card in &cards {
            assert!(card.ready, "{}", card.id);
        }

        let record = |kind: &str| RecordComponentProps {
            card_id: format!("card-{kind}"),
            id: kind.into(),
            title: hostile(kind),
            kind: kind.into(),
            state: "ready".into(),
            message: hostile("message"),
            schema: "items".into(),
            ready: true,
            has_receipt: true,
            receipt_digest: format!("sha256:records-{kind}"),
            receipt_json: serde_json::to_string_pretty(
                &json!({"label": hostile("record receipt")}),
            )
            .unwrap(),
            server_time: "2026-12-03T11:55:01Z".into(),
            ..Default::default()
        };
        let group = |n: usize| RecordGroupProps {
            id: format!("g{n}"),
            label: hostile(&format!("group {n}")),
            value: format!("{}", 12 * (n + 1)),
            raw: hostile("group raw"),
            width: format!("{}%", 40 * (n + 1)),
        };
        let records = vec![
            RecordComponentProps {
                has_table: true,
                columns: vec![RecordColumnProps {
                    id: "c0".into(),
                    label: hostile("record column"),
                }],
                rows: vec![RecordRowProps {
                    id: "r0".into(),
                    version: "2".into(),
                    cells: vec![RecordCellProps {
                        id: "r0c0".into(),
                        text: long.clone(),
                        raw: hostile("cell raw"),
                    }],
                }],
                has_filters: true,
                filters: vec![
                    RecordFilterProps {
                        id: "f-text".into(),
                        label: hostile("text filter"),
                        is_text: true,
                        value: hostile("typed"),
                        ..Default::default()
                    },
                    RecordFilterProps {
                        id: "f-enum".into(),
                        label: hostile("enum filter"),
                        is_enum: true,
                        options: vec![RecordOptionProps {
                            value: hostile("option value"),
                            label: hostile("option"),
                            selected: true,
                        }],
                        ..Default::default()
                    },
                    RecordFilterProps {
                        id: "f-date".into(),
                        label: hostile("date filter"),
                        is_date: true,
                        start: "2026-01-01".into(),
                        end: "2026-12-31".into(),
                        ..Default::default()
                    },
                ],
                ..record("records_list")
            },
            RecordComponentProps {
                has_summary: true,
                summary: "1,234".into(),
                summary_raw: hostile("summary raw"),
                ..record("record_summary")
            },
            RecordComponentProps {
                has_groups: true,
                groups: vec![group(0), group(1)],
                population: hostile("population"),
                ..record("record_trend")
            },
            RecordComponentProps {
                has_groups: true,
                groups: vec![group(0)],
                ..record("record_ranking")
            },
            RecordComponentProps {
                has_budget: true,
                budget: hostile("budget"),
                remaining: hostile("remaining"),
                ratio: hostile("ratio"),
                ..record("record_budget")
            },
            RecordComponentProps {
                has_countdown: true,
                countdown_state: "open".into(),
                countdown_target: "2026-12-03T12:00:00Z".into(),
                countdown_text: "4:59".into(),
                ..record("countdown")
            },
        ];
        let form = FormCardProps {
            id: "form".into(),
            component: "form".into(),
            title: hostile("form"),
            command: "file_claim".into(),
            action: action.clone(),
            csrf: "Q".repeat(43),
            idempotency_key: "a".repeat(32),
            collection: "collection".into(),
            schema: "items".into(),
            schema_version: "1".into(),
            record_version: "0".into(),
            work_version: "3".into(),
            fields: vec![
                FormFieldProps {
                    id: "description".into(),
                    label: hostile("field"),
                    input: "value.description".into(),
                    value: long.clone(),
                    spec: r#"{"type":"text"}"#.into(),
                    spec_input: "spec.description".into(),
                    has_text: true,
                    writable: true,
                    ..Default::default()
                },
                FormFieldProps {
                    id: "status".into(),
                    kind: "enum".into(),
                    label: hostile("choice field"),
                    input: "value.status".into(),
                    value: hostile("choice"),
                    spec: r#"{"type":"enum"}"#.into(),
                    spec_input: "spec.status".into(),
                    has_choices: true,
                    writable: true,
                    choices: vec![ChoiceProps {
                        id: "o0".into(),
                        value: hostile("choice"),
                        label: hostile("choice label"),
                        selected: true,
                    }],
                    ..Default::default()
                },
            ],
            submit: hostile("submit"),
            ..Default::default()
        };
        let outline = genui::storage::WorkOutline {
            title: hostile("title"),
            presentation: None,
            description: String::new(),
            views: vec![],
            parts: RENDERERS
                .iter()
                .enumerate()
                .map(|(row, kind)| genui::storage::WorkPart {
                    id: (*kind).into(),
                    title: hostile(kind),
                    kind: (*kind).into(),
                    text: if *kind == "note" {
                        long.clone()
                    } else {
                        String::new()
                    },
                    schema: "items".into(),
                    row: row as u32,
                    width: 12,
                    runnable: !matches!(*kind, "form" | "note"),
                    ..Default::default()
                })
                .collect(),
            can_window: true,
            can_destination: true,
            definition_digest: String::new(),
            collections: vec![("collection".into(), "items".into())],
            can_write: true,
            sample_data: false,
            query_inputs: Default::default(),
        };
        let build = || {
            work::props(
                &outline,
                path.clone(),
                "Q".repeat(43),
                &work::FormValues::default(),
                false,
                cards.clone(),
                work::WorkChrome {
                    app: APP.into(),
                    work: WORK.into(),
                    forms: vec![form.clone()],
                    record_components: records.clone(),
                    canvas: "/canvas#g-work".into(),
                    can_write: true,
                    ..Default::default()
                },
            )
        };
        let props = build();
        assert_eq!(props.parts.len(), RENDERERS.len());

        // Chart geometry is numbers built from released integers, never text.
        let number = |text: &str| text.parse::<f64>().is_ok_and(f64::is_finite);
        let svg_path = |d: &str| {
            !d.is_empty()
                && d.chars()
                    .all(|c| c.is_ascii_digit() || " .,-MLZ".contains(c))
        };
        for id in ["chart", "timeline"] {
            let card = cards.iter().find(|card| card.id == id).unwrap();
            assert!(card.has_chart, "{id} has no chart");
            let chart = &card.chart;
            assert!(
                chart.view_box.split(' ').all(number),
                "{id}: {}",
                chart.view_box
            );
            for bar in &chart.bars {
                assert!(
                    [&bar.x, &bar.y, &bar.width, &bar.height]
                        .iter()
                        .all(|v| number(v)),
                    "{id}: {bar:?}"
                );
                assert!(matches!(bar.class.as_str(), "cv-bar" | "cv-bar is-peak"));
            }
            for line in &chart.grid {
                assert!(number(&line.y) && number(&line.label_y), "{id}: {line:?}");
            }
            for tick in &chart.ticks {
                assert!(
                    number(&tick.x) && matches!(tick.anchor.as_str(), "start" | "middle" | "end"),
                    "{id}: {tick:?}"
                );
            }
            if chart.has_line {
                assert!(svg_path(&chart.line) && svg_path(&chart.area), "{id}");
            }
        }
        let chart = &cards.iter().find(|card| card.id == "chart").unwrap().chart;
        assert!(chart.has_bars && chart.bars.len() == 3 && !chart.has_line);
        let timeline = &cards
            .iter()
            .find(|card| card.id == "timeline")
            .unwrap()
            .chart;
        assert!(timeline.has_line && !timeline.has_bars);

        let (status, headers, body) = html(ssr.work(&props)).await;
        if let Some(snapshot) = std::env::var_os("GENUI_RENDERER_CATALOG_SNAPSHOT") {
            std::fs::write(snapshot, &body).unwrap();
        }
        assert_eq!(status, StatusCode::OK);
        assert!(headers.contains_key(header::CONTENT_SECURITY_POLICY));
        assert!(headers[header::CACHE_CONTROL]
            .to_str()
            .unwrap()
            .contains("no-store"));

        // The hooks the island adopts (work/document.ts `startDocument`): the
        // root with its identity, the regions a refresh swaps, every part and
        // the form a refresh keeps. Without one, adoption stops or a refresh
        // fails with "missing region".
        let root = &body[body.find("<main ").unwrap()..];
        let root = &root[..root.find('>').unwrap()];
        for hook in [
            " data-document ".to_owned(),
            format!(" data-app=\"{APP}\""),
            format!(" data-work=\"{WORK}\""),
            format!(" data-path=\"{path}\""),
            format!(" data-csrf=\"{}\"", "Q".repeat(43)),
        ] {
            assert!(root.contains(&hook), "root {hook}: {root}");
        }
        let uuid =
            |id: &str| id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-');
        let segments: Vec<&str> = path.split('/').collect();
        assert!(
            matches!(segments.as_slice(), ["", "w", app, work] if uuid(app) && uuid(work)),
            "startDocument adopts only /w/<uuid>/<uuid>: {path}"
        );
        for hook in [
            "data-document-parts>",
            "data-document-records>",
            "data-document-state>",
            "data-document-title>",
            "data-document-form=\"form\"",
        ] {
            assert_eq!(body.matches(hook).count(), 1, "{hook}");
        }
        for kind in RENDERERS {
            assert_eq!(
                body.matches(&format!("data-document-part=\"{kind}\""))
                    .count(),
                1,
                "{kind} part hook"
            );
        }

        // Every kind's part is on the page with its own content.
        let part = |id: &str| -> &str {
            let start = body
                .find(&format!("id=\"part-{id}\""))
                .unwrap_or_else(|| panic!("no part {id}"));
            let rest = &body[start..];
            let end = rest[1..]
                .find("id=\"part-")
                .map_or(rest.len(), |end| end + 1);
            &rest[..end]
        };
        for kind in RENDERERS {
            let html = part(kind);
            assert!(html.contains(&format!("data-kind=\"{kind}\"")), "{kind}");
            assert!(
                html.contains(&format!("{kind} &lt;script&gt;alert(1)&lt;/script&gt;")),
                "{kind} title"
            );
        }
        for kind in ["summary", "status", "detail"] {
            let html = part(kind);
            assert!(
                html.contains("data-state=\"ready\"") && html.contains("class=\"value\""),
                "{kind}"
            );
            assert!(html.contains("<dl") && !html.contains("<table"), "{kind}");
        }
        assert!(part("summary").contains(">1,140,000<"));
        assert!(part("detail").contains(">42<") && part("detail").contains(&"W".repeat(1975)));
        for kind in ["table", "filter", "timeline", "chart"] {
            let html = part(kind);
            assert!(html.contains("<table") && html.contains("<thead"), "{kind}");
            assert!(
                html.contains(&format!("sha256:receipt-{kind}")),
                "{kind} receipt"
            );
        }
        assert!(part("filter").contains(">9<") && part("filter").contains(&"W".repeat(1975)));
        for kind in ["chart", "timeline"] {
            let html = part(kind);
            assert!(html.contains("<svg class=\"document-chart-svg\""), "{kind}");
            assert!(html.contains("<figcaption"), "{kind}");
        }
        assert_eq!(part("chart").matches("<rect").count(), 3);
        assert!(part("timeline").contains("class=\"document-line\""));
        let form_html = part("form");
        assert!(form_html.contains(&format!("action=\"{action}\"")));
        assert!(form_html.contains("name=\"value.description\"") && form_html.contains("<select"));
        assert!(
            part("note").contains("class=\"view document-note\"")
                && part("note").contains(&"W".repeat(1975))
        );
        assert!(
            part("records_list").contains("<table")
                && part("records_list").contains("record-filter")
        );
        assert!(part("record_summary").contains(">1,234<"));
        assert!(
            part("record_trend").contains("record-groups")
                && part("record_ranking").contains("record-groups")
        );
        assert!(part("record_budget").contains("record-budget"));
        assert!(
            part("countdown").contains("role=\"timer\"") && part("countdown").contains(">4:59<")
        );

        // No hostile string is markup: each dangerous fragment appears only
        // escaped, as many times escaped as at all; entities are re-escaped,
        // bidi controls stay verbatim inside their text.
        assert!(!body.contains(SCRIPT) && !body.contains(ATTRIBUTE) && !body.contains(SVG));
        assert!(!body.contains(COMMENT) && !body.contains(ENTITY));
        for (core, escaped) in [
            ("alert(1)", "&lt;script&gt;alert(1)"),
            // `"` is escaped in attributes; text needs no escape for it.
            ("onerror=alert(2)", "&gt;&lt;img src=x onerror=alert(2)&gt;"),
            (
                "alert(3)",
                "--&gt;&lt;!--&lt;script&gt;alert(3)&lt;/script&gt;",
            ),
            ("onload=alert(4)", "&lt;/svg&gt;&lt;svg onload=alert(4)&gt;"),
        ] {
            let all = body.matches(core).count();
            assert!(all > RENDERERS.len(), "{core}: {all}");
            assert_eq!(
                all,
                body.matches(escaped).count(),
                "{core} unescaped somewhere"
            );
        }
        // Attributes, read with a tokenizer that knows quotes: were `"` left
        // unescaped in an attribute, the attribute-break string would close
        // its value early and leave `&gt;&lt;img`, `src=x` and `onerror=…`
        // as attributes of their own, which the name allowlist refuses. Every
        // value that carries the break carries it as `&quot;&gt;&lt;img`.
        const NAMES: [&str; 46] = [
            "action",
            "aria-hidden",
            "aria-label",
            "aria-live",
            "as",
            "autocomplete",
            "charset",
            "class",
            "content",
            "crossorigin",
            "d",
            "disabled",
            "for",
            "height",
            "hidden",
            "href",
            "id",
            "inputmode",
            "integrity",
            "lang",
            "maxLength",
            "method",
            "name",
            "nonce",
            // APP-090: a ready or empty view's receipt starts expanded.
            "open",
            "pathLength",
            "rel",
            "role",
            "rx",
            "scope",
            "selected",
            "src",
            "step",
            "tabindex",
            "text-anchor",
            "title",
            "type",
            "value",
            "viewBox",
            "width",
            "x",
            "x1",
            "x2",
            "y",
            "y1",
            "y2",
        ];
        let allowed = |name: &str| {
            NAMES.contains(&name)
                || name.strip_prefix("data-").is_some_and(|rest| {
                    !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
                })
        };
        let bytes = body.as_bytes();
        let space = |b: u8| b.is_ascii_whitespace();
        let mut carriers = std::collections::BTreeSet::new();
        let mut tags = 0;
        let mut opened = 0;
        let mut at = 0;
        while let Some(offset) = body[at..].find('<') {
            let start = at + offset;
            let rest = &body[start..];
            if rest.starts_with("<!--") {
                at = start + rest.find("-->").unwrap() + 3;
                continue;
            }
            if rest.starts_with("</") || rest.starts_with("<!") {
                at = start + rest.find('>').unwrap() + 1;
                continue;
            }
            let length = rest[1..]
                .find(|c: char| !c.is_ascii_alphanumeric())
                .unwrap();
            assert!(length > 0, "a bare `<` at byte {start}");
            let tag = &rest[1..=length];
            let mut i = start + 1 + length;
            loop {
                while space(bytes[i]) {
                    i += 1;
                }
                if bytes[i] == b'>' {
                    i += 1;
                    break;
                }
                if bytes[i..].starts_with(b"/>") {
                    i += 2;
                    break;
                }
                let end = i + body[i..]
                    .find(|c: char| c.is_ascii_whitespace() || matches!(c, '=' | '>' | '/'))
                    .unwrap();
                let name = &body[i..end];
                assert!(allowed(name), "<{tag} {name}>");
                i = end;
                // `open` is the receipt's own bare boolean: on no other
                // element, and never with a value a string could reach.
                if name == "open" {
                    assert!(tag == "details" && bytes[i] != b'=', "<{tag} open>");
                    opened += 1;
                }
                if bytes[i] != b'=' {
                    continue;
                }
                i += 1;
                assert_ne!(bytes[i], b'\'', "<{tag} {name}> is single-quoted");
                let value = if bytes[i] == b'"' {
                    let close = i + 1 + body[i + 1..].find('"').unwrap();
                    let value = &body[i + 1..close];
                    i = close + 1;
                    value
                } else {
                    let end = i + body[i..]
                        .find(|c: char| c.is_ascii_whitespace() || c == '>')
                        .unwrap();
                    let value = &body[i..end];
                    i = end;
                    value
                };
                assert!(
                    !value.contains('"') && !value.contains('<'),
                    "<{tag} {name}={value}>"
                );
                if value.contains("onerror=alert(2)") {
                    assert!(
                        value.contains("&quot;&gt;&lt;img src=x onerror=alert(2)&gt;"),
                        "<{tag} {name}={value}>"
                    );
                    carriers.insert(format!("{tag} {name}"));
                }
            }
            tags += 1;
            // A script's body is raw text: the state is checked below.
            if tag == "script" {
                i += body[i..].find("</script>").unwrap();
            }
            at = i;
        }
        assert!(tags > 500, "{tags} start tags");
        assert!(
            opened > 0 && opened == body.matches("<details class=\"receipt\" open>").count(),
            "{opened} open attributes"
        );
        for carrier in [
            "dd title",
            "option value",
            "section aria-label",
            "input value",
            "td title",
        ] {
            assert!(
                carriers.contains(carrier),
                "no hostile `{carrier}`: {carriers:?}"
            );
        }

        // The only comments are the renderer's own hydration anchors, and
        // the only scripts are the island's entry and its data-free state.
        let mut rest = body.as_str();
        while let Some(start) = rest.find("<!--") {
            let end = rest[start..].find("-->").unwrap() + start;
            let marker = rest[start + 4..end].trim_start_matches('/');
            assert!(
                marker.len() > 3
                    && marker.starts_with("f:")
                    && matches!(marker.as_bytes()[2], b'i' | b'l' | b's' | b't')
                    && marker[3..].bytes().all(|b| b.is_ascii_digit()),
                "comment {marker}"
            );
            rest = &rest[end + 3..];
        }
        assert_eq!(body.matches("<script").count(), 2);
        let state = &body[body.find("data-island-state>").unwrap()..];
        let state = &state[..state.find("</script>").unwrap()];
        assert!(
            !state.contains("alert(") && !state.contains('\u{202E}'),
            "{state}"
        );
        assert!(body.contains("&amp;lt;b&amp;gt;&amp;amp;&amp;#x3C;i&amp;#x3E;"));
        assert!(body.matches(BIDI).count() > RENDERERS.len());
        for tag in [
            "<img",
            "<iframe",
            "<object",
            "<embed",
            "<foreignObject",
            "javascript:",
        ] {
            assert!(!body.contains(tag), "{tag}");
        }

        // The island's refresh receives these same props as JSON.
        let wire = serde_json::to_string_pretty(&props).unwrap() + "\n";
        let fixture = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/admin/test/fixtures/renderer-catalog.json"
        );
        if std::env::var("GENUI_RENDERER_CATALOG_FIXTURE").as_deref() == Ok("write") {
            std::fs::write(fixture, &wire).unwrap();
        }
        assert_eq!(
            std::fs::read_to_string(fixture).expect("renderer-catalog.json"),
            wire,
            "props drifted from the adoption fixture: rerun with GENUI_RENDERER_CATALOG_FIXTURE=write and the admin test"
        );

        // A guard on the measured baseline (120,812 B of HTML and 134,380 B
        // of JSON on 2026-12-03): a page or refresh that doubles fails here,
        // while the timings below stay a measurement, not a gate.
        const SIZE: usize = 256 * 1024;
        assert!(body.len() < SIZE, "catalog page {} B", body.len());
        let document_bytes = serde_json::to_vec(&props).unwrap().len();
        assert!(document_bytes < SIZE, "catalog document {document_bytes} B");

        // Route budget: building the props, rendering the complete
        // PageResponse and reading its body, and the island's JSON.
        if let Some(path) = std::env::var_os("GENUI_RENDERER_CATALOG_MEASURE") {
            const RUNS: usize = 200;
            let mut page = Vec::with_capacity(RUNS);
            let mut document = Vec::with_capacity(RUNS);
            for _ in 0..RUNS {
                let started = std::time::Instant::now();
                let props = build();
                let (_, _, body) = html(ssr.work(&props)).await;
                page.push(started.elapsed());
                assert!(!body.is_empty());
                let started = std::time::Instant::now();
                let bytes = serde_json::to_vec(&build()).unwrap();
                document.push(started.elapsed());
                assert!(!bytes.is_empty());
            }
            let summary = |mut runs: Vec<Duration>| {
                runs.sort_unstable();
                let at = |q: f64| {
                    runs[((runs.len() - 1) as f64 * q).round() as usize].as_secs_f64() * 1e3
                };
                json!({"runs": runs.len(), "p50_ms": at(0.5), "p95_ms": at(0.95), "max_ms": at(1.0)})
            };
            let report = json!({
                "ticket": "APP-028",
                "profile": if cfg!(debug_assertions) { "debug" } else { "release" },
                "kinds": RENDERERS,
                "page_html_bytes": body.len(),
                "document_json_bytes": document_bytes,
                "page_render": summary(page),
                "document_json": summary(document),
            });
            std::fs::write(path, serde_json::to_string_pretty(&report).unwrap() + "\n").unwrap();
        }
    }

    /// ADR-011 (APP-092, APP-094): the canvas page renders every group, its
    /// app card, its view cards with their values and always-visible receipt
    /// identities, and its record form, in the HTML itself (the island only
    /// adds pan/zoom and runs views again); a failed or denied card shows no
    /// number; the page ships the one canvas island and `no-store`.
    #[tokio::test]
    async fn canvas_page_renders_groups_cards_and_receipts_without_javascript() {
        use genui::query::canvas::{self, CanvasPages as _, SsrCanvasPages};
        use genui::query::page::{self as work, Outcome, Reason};
        use genui::query::{QueryReceipt, WorkerResult};
        use serde_json::json;
        let manifest = assets::try_load_manifest::<Assets>().expect("admin/dist built");
        require_ssr(manifest.route("/canvas").map(|entry| entry.mode)).unwrap();
        let pages = load_ir_modules::<Assets>(&manifest).unwrap();
        let ssr = SsrCanvasPages {
            page: pages.bind::<canvas::CanvasProps>("canvas").unwrap(),
        };
        let _ = pages.bind::<HomeProps>("home");
        let _ = pages.bind::<AboutProps>("about");
        let _ = pages.bind::<SigninProps>("signin");
        let _ = pages.bind::<PendingProps>("pending");
        let _ = pages.bind::<DeniedProps>("denied");
        let _ = pages.bind::<WorkspaceProps>("workspace");
        let _ = pages.bind::<InviteProps>("invite");
        let _ = pages.bind::<RecordProps>("record");
        let _ = pages.bind::<work::WorkProps>("work");
        pages
            .bind::<genui::sharing::live::SharedPageProps>("shared")
            .unwrap();
        pages
            .bind::<genui::sharing::live::SharedCanvasProps>("sharedCanvas")
            .unwrap();
        let _ = pages.bind::<genui::org_admin::AdminProps>("orgAdmin");
        let _ = pages.bind::<ErrorProps>("error");
        let _ = pages.bind::<NoticeProps>("notice");
        pages.finalize().unwrap();
        let (app, northstar, spend) = (
            "00000000-0000-4000-8000-000000000065",
            "00000000-0000-4000-8000-0000000000f2",
            "00000000-0000-4000-8000-0000000000cd",
        );
        let view = |id: &str, kind: &str, integers: &[&str]| genui::storage::WorkView {
            id: id.into(),
            title: id.into(),
            kind: kind.into(),
            integer_columns: integers.iter().map(|c| (*c).to_owned()).collect(),
            column_types: Default::default(),
            own_window: false,
        };
        let result = |columns: &[&str], rows: Vec<Vec<serde_json::Value>>| WorkerResult {
            columns: columns.iter().map(|c| (*c).to_owned()).collect(),
            integer_columns: columns
                .iter()
                .filter(|c| matches!(**c, "total_bytes" | "bytes"))
                .map(|c| (*c).to_owned())
                .collect(),
            column_types: Default::default(),
            result_digest: genui::query::worker::result_digest(&rows).unwrap(),
            rows,
            truncated_page: false,
            engine_elapsed_ms: 0,
            wall: Duration::ZERO,
            peak_rss_bytes: 0,
        };
        let receipt = |result: &WorkerResult, digest: &str| QueryReceipt {
            digest: digest.into(),
            document: json!({"digest": digest, "result_digest": result.result_digest,
                "mode": "published", "principal_id": "00000000-0000-4000-8000-0000000000aa",
                "membership_epoch": 4, "policy_epoch": 1,
                "source_revisions": [{"input_id": "events", "source_id": "s", "source_revision_id": "r", "source_digest": "sha256:source"}],
                "parameters": [{"field_id": "window", "value": {"type": "text", "value": "2026-10-22T10:00:00Z/2026-10-22T10:10:00Z"}}],
                "provenance": {}}),
        };
        let total = result(&["total_bytes"], vec![vec![json!("1140000")]]);
        let buckets = result(
            &["minute", "destination", "bytes"],
            vec![
                vec![
                    json!("2026-10-22T10:00:00Z"),
                    json!("203.0.113.9"),
                    json!("60000"),
                ],
                vec![
                    json!("2026-10-22T10:10:00Z"),
                    json!("198.51.100.99"),
                    json!("900000"),
                ],
            ],
        );
        let (total_receipt, timeline_receipt) = (
            receipt(&total, "sha256:receipt-total"),
            receipt(&buckets, "sha256:receipt-timeline"),
        );
        let card = |v: &genui::storage::WorkView, outcome| {
            canvas::canvas_card(app, northstar, v, work::card(v, outcome))
        };
        let (total_view, timeline_view, failed_view, denied_view) = (
            view("total", "summary", &["total_bytes"]),
            view("timeline", "timeline", &["bytes"]),
            view("failed", "summary", &["total_bytes"]),
            view("denied", "summary", &["total_bytes"]),
        );
        let field = |id: &str, kind: &str, options: &str, writable: bool| commands::FieldRow {
            id: id.into(),
            kind: kind.into(),
            value: String::new(),
            input: format!("value.{id}"),
            spec: format!("{{\"type\":\"{kind}\"}}"),
            spec_input: format!("spec.{id}"),
            options: options.into(),
            nullable: false,
            writable,
            choices: Vec::new(),
            nothing_to_choose: false,
        };
        let record = RecordView {
            app: app.into(),
            work: spend.into(),
            collection: "00000000-0000-4000-8000-0000000000ce".into(),
            record_id: "00000000-0000-4000-8000-0000000013b1".into(),
            schema: "decision".into(),
            schema_version: "1".into(),
            publication: "00000000-0000-4000-8000-0000000000cc".into(),
            work_version: "1".into(),
            version: "0".into(),
            exists: false,
            fields: vec![
                field("status", "enum", "needs_context | reviewed", true),
                field("note", "text", "", true),
                commands::FieldRow {
                    choices: vec![commands::FieldChoice {
                        value: "00000000-0000-4000-8000-0000000000a3".into(),
                        label: "Third item".into(),
                        selected: true,
                    }],
                    ..field("item", "reference", "", true)
                },
                commands::FieldRow {
                    nothing_to_choose: true,
                    ..field("other", "reference", "", true)
                },
                // ADR-020 §9 (APP-208): a multi-select, two of three held.
                commands::FieldRow {
                    value: "red, blue".into(),
                    spec: r#"{"type":"multi_enum","values":["red","green","blue"]}"#.into(),
                    choices: ["red", "green", "blue"]
                        .into_iter()
                        .map(|value| commands::FieldChoice {
                            value: value.into(),
                            label: value.into(),
                            selected: value != "green",
                        })
                        .collect(),
                    ..field("tags", "multi_enum", "red | green | blue", true)
                },
            ],
            command: "record_decision".into(),
            action: format!("/v1/work/{app}/{spend}/commands/record_decision"),
            can_write: true,
            csrf: "C".repeat(43),
            idempotency_key: "0123456789abcdef0123456789abcdef".into(),
            notice: None,
        };
        let group = |work: &str, title: &str| canvas::GroupProps {
            id: format!("g-{work}"),
            app: app.into(),
            work: work.into(),
            app_card: format!("a-{work}"),
            title: title.into(),
            label: canvas::SEEDED_LABEL.into(),
            origins: canvas::seeded_origins(),
            href: format!("/w/{app}/{work}"),
            csrf: "Q".repeat(43),
            ..canvas::GroupProps::default()
        };
        let mut first = group(northstar, "Northstar <egress>");
        first.window_start = "2026-10-22T10:00:00".into();
        first.restored = true;
        first.has_cards = true;
        first.cards = vec![
            card(&total_view, Outcome::Released(&total, &total_receipt)),
            card(
                &timeline_view,
                Outcome::Released(&buckets, &timeline_receipt),
            ),
            card(&failed_view, Outcome::Failed(Reason::Deadline)),
            card(&denied_view, Outcome::Denied),
        ];
        let mut second = group(spend, "Spend Review");
        second.has_forms = true;
        second.forms = canvas::form_card(spend, &record).into_iter().collect();
        let groups = vec![first, second];
        let props = canvas::CanvasProps {
            can_build: true,
            can_build_mode: "true".into(),
            csrf_signout: "S".repeat(43),
            has_groups: true,
            summary: canvas::summary(&groups),
            groups,
            live_events: "/v1/events".into(),
            has_live: true,
            has_organization: true,
            organization: "Northstar <Labs>".into(),
            member_label: "Member ba92f4c5".into(),
            member_initials: "BA".into(),
            demo: true,
            demo_mode: "on".into(),
            ..canvas::CanvasProps::default()
        };
        // APP-104: the library pane, metadata only: categories, numbered
        // apps and cards (a library app by its capability prefix; any other
        // work under "My apps").
        let library = canvas::library(vec![
            canvas::LibrarySource {
                artifact_kind: Some("card".into()),
                app: app.into(),
                work: spend.into(),
                title: "Spend <Review>".into(),
                grouping: None,
                cards: vec![(
                    format!("a-{spend}"),
                    "App card".into(),
                    "app".into(),
                    "app".into(),
                )],
            },
            canvas::LibrarySource {
                artifact_kind: None,
                app: app.into(),
                work: northstar.into(),
                title: "Northstar egress".into(),
                grouping: Some((
                    2,
                    "outbound-traffic".into(),
                    "security".into(),
                    "traffic".into(),
                )),
                cards: vec![
                    (
                        format!("a-{northstar}"),
                        "App card".into(),
                        "app".into(),
                        "app".into(),
                    ),
                    (
                        format!("c-{northstar}-total"),
                        "Total".into(),
                        "number".into(),
                        "summary".into(),
                    ),
                ],
            },
        ]);
        let props = canvas::CanvasProps {
            can_build: true,
            can_build_mode: "true".into(),
            has_library: true,
            library_summary: canvas::library_summary(&library),
            library,
            member_key: canvas::member_key("org", "principal"),
            artifact_kinds_loaded: true,
            ..props
        };
        let response = ssr.canvas(&props);
        let (status, headers, body) = html(response).await;
        if let Some(path) = std::env::var_os("GENUI_CANVAS_PAGE_SNAPSHOT") {
            std::fs::write(path, &body).unwrap();
        }
        assert_eq!(status, StatusCode::OK);
        assert!(headers[header::CACHE_CONTROL]
            .to_str()
            .unwrap()
            .contains("no-store"));
        assert!(headers.contains_key(header::CONTENT_SECURITY_POLICY));
        // The content is in the HTML: everything asserted below sits in the
        // body before the one module script (the island's).
        let start = body.find("<body").unwrap();
        let end = body.find("<script type=\"module\"").unwrap();
        assert_eq!(body.matches("<script type=\"module\"").count(), 1);
        // Text read as a person sees it: the native renderer's hydration
        // markers (`<!--f:…-->`) are removed.
        let mut content = String::new();
        let mut rest = &body[start..end];
        while let Some(open) = rest.find("<!--") {
            content.push_str(&rest[..open]);
            rest = &rest[open..];
            rest = &rest[rest.find("-->").map_or(rest.len(), |close| close + 3)..];
        }
        content.push_str(rest);
        let content = content.as_str();
        assert!(content.contains("2 apps · 5 cards"));
        assert!(content.contains("Northstar &lt;egress&gt;") && !content.contains("<egress>"));
        // The honest provenance: origin chips, the sentence as their title and
        // for screen readers.
        assert_eq!(content.matches(canvas::SEEDED_LABEL).count(), 4);
        assert_eq!(content.matches(">Retrieved from library<").count(), 2);
        // The top bar: the organization (escaped; no picker), the member's
        // avatar, and the live chip the island reveals once subscribed.
        assert!(content.contains(">Northstar &lt;Labs&gt;<") && !content.contains("<Labs>"));
        assert!(content.contains(">BA<") && content.contains("aria-label=\"Member ba92f4c5\""));
        assert!(
            content.contains("id=\"cv-live\"")
                && content.contains("data-live-events=\"/v1/events\"")
        );
        // GENUI_DEMO_MODE: the small-print synthetic-data label and the
        // island's demo-safe layout flag.
        assert!(content.contains("Synthetic data") && content.contains("data-demo=\"on\""));
        // APP-171: a member's canvas carries no dev-only experiment.
        assert!(!content.contains("app-icons"));
        assert!(content.contains(&format!("id=\"g-{northstar}\"")));
        assert!(content.contains(&format!("action=\"/w/{app}/{northstar}\"")));
        assert!(content.contains("value=\"2026-10-22T10:00:00\""));
        let section = |id: &str| -> String {
            let start = content
                .find(&format!("data-view=\"{id}\""))
                .unwrap_or_else(|| panic!("{id}"));
            let rest = &content[start..];
            rest[..rest.find("</article>").unwrap()].to_owned()
        };
        let ready = section("total");
        // One insight, compact with its unit; the exact value beside it.
        assert!(ready.contains("data-state=\"ready\"") && ready.contains(">1.14 MB<"));
        assert!(ready.contains(">1,140,000 bytes<") && ready.contains("title=\"1,140,000 bytes\""));
        assert!(ready.contains(&format!(
            "data-query=\"/v1/work/{app}/{northstar}/queries/total\""
        )));
        assert!(ready.contains("data-integers=\"total_bytes\""));
        // The receipt is always on the card: its compact line (seal, digest
        // prefix, source count, time) is the <details> summary, visible
        // closed; opening it shows every field in full, without JavaScript.
        let receipt = &ready[ready.find("class=\"cv-receipt\"").expect("receipt")..];
        let line = &receipt[..receipt.find("</summary>").unwrap()];
        assert!(
            line.contains(">Verified<")
                && line.contains(">receipt-<")
                && line.contains(">1 source<")
        );
        assert!(line.contains("title=\"sha256:receipt-total\"") && line.contains(" UTC<"));
        assert!(receipt.contains("Membership epoch") && receipt.contains(&total.result_digest));
        assert!(
            receipt.contains("Source revision (events)") && receipt.contains("Parameter window")
        );
        assert!(receipt.contains("Receipt document (JSON)"));
        // The timeline is a server-rendered SVG chart, its rows folded beneath.
        let timeline = section("timeline");
        assert!(
            timeline.contains("<svg class=\"cv-chart-svg\"")
                && timeline.contains("viewBox=\"0 0 560 188\"")
        );
        assert!(
            timeline.contains("class=\"cv-bar is-peak\"")
                && timeline
                    .contains("<title>Oct 22, 10:10 · 198.51.100.99 · 900,000 bytes</title>")
        );
        assert!(timeline.contains("Oct 22, 10:00–10:10 UTC. Peak 900 KB at 10:10."));
        assert!(timeline.contains("<details class=\"cv-rows\"") && timeline.contains("<table"));
        assert!(timeline.contains(">60 KB<") && timeline.contains("title=\"60,000 bytes\""));
        assert!(
            timeline.contains(">Oct 22, 10:00<") && timeline.contains("sha256:receipt-timeline")
        );
        for (id, state) in [("failed", "failed"), ("denied", "denied")] {
            let html = section(id);
            assert!(html.contains(&format!("data-state=\"{state}\"")), "{id}");
            assert!(
                !html.contains("value\"") && !html.contains("cv-receipt") && !html.contains("<svg"),
                "{id}"
            );
            assert!(
                !html.contains("1,140,000") && !html.contains("MB") && !html.contains(">0<"),
                "{id}"
            );
        }
        // The record form posts to the audited command route, keyed, without JS.
        assert!(content.contains(&format!(
            "action=\"/v1/work/{app}/{spend}/commands/record_decision\""
        )));
        assert_eq!(
            content.matches("0123456789abcdef0123456789abcdef").count(),
            1
        );
        assert!(content.contains("name=\"value.status\"") && content.contains(">reviewed<"));
        assert!(content.contains("name=\"spec.note\"") && content.contains("New decision record"));
        // ADR-020 (APP-205): the canvas form's reference picker and the
        // disabled picker of an empty target.
        assert!(
            content.contains("value=\"00000000-0000-4000-8000-0000000000a3\" selected")
                && content.contains(">Third item</option>"),
            "the canvas picker"
        );
        let at = content
            .find("name=\"value.other\"")
            .expect("a disabled picker");
        let empty = &content[content[..at].rfind("<select").unwrap()..];
        let empty = &empty[..empty.find("</select>").unwrap()];
        assert!(
            empty.contains("disabled") && empty.contains(">Nothing to choose yet</option>"),
            "{empty}"
        );
        // ADR-020 §9 (APP-208): the canvas form's multi-select is a checkbox
        // group under one input name (an empty hidden sentinel, then one box
        // per declared value in declaration order, the held ones checked), with
        // no select and no text box for it; the spec is echoed once.
        let group = &content[content
            .find("<span class=\"cv-choices\"")
            .expect("a checkbox group")..];
        let group = &group[..group.find("</span>").unwrap()];
        assert_eq!(group.matches("name=\"value.tags\"").count(), 4, "{group}");
        assert!(group.contains("type=\"hidden\""), "{group}");
        let red = group.find("value=\"red\"").unwrap();
        let green = group.find("value=\"green\"").unwrap();
        let blue = group.find("value=\"blue\"").unwrap();
        assert!(red < green && green < blue, "declaration order: {group}");
        let box_ = |at: usize| {
            &group[group[..at].rfind("<input").unwrap()..at + group[at..].find('>').unwrap()]
        };
        assert!(box_(red).contains("type=\"checkbox\"") && box_(red).contains("checked"));
        assert!(!box_(green).contains("checked"), "{}", box_(green));
        assert!(box_(blue).contains("checked"));
        assert!(!content.contains("<select name=\"value.tags\""));
        assert!(!content.contains("name=\"value.tags\" type=\"text\""));
        assert_eq!(content.matches("name=\"spec.tags\"").count(), 1);
        assert!(content.contains(">Record decision</button>"));
        assert!(content.contains(&format!("value=\"{}\"", "C".repeat(43))));
        assert!(content.contains("action=\"/auth/signout\"") && content.contains(&"S".repeat(43)));
        // No organization picker; the intent bar posts nowhere but the page.
        assert!(!content.to_lowercase().contains("organization picker"));
        assert!(content.contains("From idea to") && content.contains("working app."));
        // APP-124: the empty canvas's three ways to start; the third is a
        // file picker (and a drop target) that makes a folder of the files.
        assert!(content.contains("data-empty-describe") && content.contains("Describe an app"));
        assert!(content.contains("Bring your files") && content.contains("data-empty-upload-pick"));
        assert!(content.contains("type=\"file\"") && content.contains("data-empty-upload"));
        // APP-019: the limits are on the choice itself, before any transfer.
        assert!(
            content.contains("data-upload-limits")
                && content.contains("Up to 20 files, 20 MB each")
        );
        // The library pane: categories in order, numbers, the card ids the
        // island toggles, the command slug, and titles escaped.
        let security = content.find(">Security<").expect("security category");
        let mine = content.find(">My apps<").expect("my apps category");
        assert!(security < mine);
        assert!(content.contains(&format!("id=\"lib-{northstar}\"")));
        assert!(content.contains(&format!("data-card=\"c-{northstar}-total\"")));
        // The pane says "number". The drop preview sizes a summary, so the
        // row keeps that canvas kind beside the label.
        assert!(content.contains("data-canvas-kind=\"summary\""));
        assert!(
            content.contains(">1.1<")
                && content.contains(">2.0<")
                && content.contains(">/traffic<")
        );
        assert!(content.contains("Spend &lt;Review&gt;") && !content.contains("<Review>"));
        // APP-169: a saved kind is `card` or `app`; a work with nothing saved
        // has no attribute at all (never an empty value), and the canvas says
        // the kinds were read.
        let row = |work: &str| -> String {
            let start = content.find(&format!("id=\"lib-{work}\"")).unwrap();
            let rest = &content[start..];
            rest[..rest.find('>').unwrap()].to_owned()
        };
        assert!(row(spend).contains("data-artifact-kind=\"card\""));
        assert!(!row(northstar).contains("data-artifact-kind"));
        assert!(!content.contains("data-artifact-kind=\"\""));
        assert!(content.contains("data-artifact-kinds=\"true\""));
        assert!(content.contains("Apps, widgets and standalone cards you can use."));
        assert!(!content.contains("2 apps · 3 cards"));
        // An empty canvas offers creation intents that require no installed
        // apps, so a new customer is not sent to an absent Expense app.
        let empty = canvas::CanvasProps {
            can_build: true,
            can_build_mode: "true".into(),
            csrf_signout: "S".repeat(43),
            summary: canvas::summary(&[]),
            ..canvas::CanvasProps::default()
        };
        let (_, _, body) = html(ssr.canvas(&empty)).await;
        assert!(body.contains("data-intent=\"/forma Create a book club reading list\""));
        assert!(body.contains("data-intent=\"/folder new My project\""));
        assert!(!body.contains("Review expenses over $200"));
        assert!(!body.contains("class=\"cv-group\""));
        // No stream configured: no live chip; no organization read: no name.
        assert!(!body.contains("id=\"cv-live\"") && !body.contains("class=\"cv-org\""));
        assert!(!body.contains("Synthetic data") && !body.contains("data-demo=\"on\""));
        // Trial plan D12: feedback by mail from the top bar. D4: no Admin
        // link unless the member is an organization admin. D6: the name form
        // is always in the top bar; the first-sign-in prompt only without a
        // name.
        assert!(body.contains("href=\"mailto:feedback@getforma.dev\""));
        assert!(!body.contains("href=\"/admin\""));
        assert!(body.contains("action=\"/me/name\""));
        assert!(!body.contains("What should others call you?"));
        let admin = canvas::CanvasProps {
            is_org_admin: true,
            needs_name: true,
            csrf_display_name: "N".repeat(43),
            ..empty.clone()
        };
        let (_, _, body) = html(ssr.canvas(&admin)).await;
        assert!(body.contains("href=\"/admin\""));
        assert!(body.contains("What should others call you?"));
        assert_eq!(body.matches("action=\"/me/name\"").count(), 2);
        assert_eq!(body.matches(&"N".repeat(43)).count(), 2);
        assert!(!body.contains("class=\"cv-name-notice\""));
        // Review m2: a refused name comes back as the prompt with plain words.
        let refused = canvas::CanvasProps {
            needs_name: true,
            has_name_notice: true,
            name_notice: genui::member_name::NameNotice::Invalid.words().into(),
            ..empty.clone()
        };
        let (_, _, body) = html(ssr.canvas(&refused)).await;
        assert!(body.contains("class=\"cv-name-notice\""));
        assert!(
            body.contains("That name can&#39;t be used.")
                || body.contains("That name can't be used.")
        );
        let named = canvas::CanvasProps {
            display_name: "Ana <María>".into(),
            ..empty.clone()
        };
        let (_, _, body) = html(ssr.canvas(&named)).await;
        assert!(
            body.contains("value=\"Ana &lt;María&gt;\""),
            "the chosen name, escaped"
        );
        // APP-169: an explicit `app` is rendered as such. Kinds that could
        // not be read leave the canvas without `data-artifact-kinds`, so the
        // island keeps this browser's choices.
        let unread = canvas::CanvasProps {
            has_library: true,
            library: canvas::library(vec![canvas::LibrarySource {
                artifact_kind: Some("app".into()),
                app: app.into(),
                work: spend.into(),
                title: "Spend".into(),
                grouping: None,
                cards: vec![(
                    format!("a-{spend}"),
                    "App card".into(),
                    "app".into(),
                    "app".into(),
                )],
            }]),
            ..canvas::CanvasProps::default()
        };
        let (_, _, body) = html(ssr.canvas(&unread)).await;
        assert!(body.contains("data-artifact-kind=\"app\""));
        assert!(!body.contains("data-artifact-kinds"));
    }

    /// Trial plan D4: the organization admin page renders natively, no
    /// script: the members table as text, each active member's Remove form
    /// with the synchronizer token and a required confirmation, the notice,
    /// the feedback link and the page security headers.
    #[tokio::test]
    async fn org_admin_page_renders_the_members_table_without_javascript() {
        use genui::org_admin::{AdminMemberProps, AdminPages as _, AdminProps, SsrAdminPages};
        let manifest = assets::try_load_manifest::<Assets>().expect("admin/dist built");
        require_ssr(manifest.route("/admin").map(|entry| entry.mode)).unwrap();
        let pages = load_ir_modules::<Assets>(&manifest).unwrap();
        let ssr = SsrAdminPages {
            page: pages.bind::<AdminProps>("orgAdmin").unwrap(),
        };
        let _ = pages.bind::<HomeProps>("home");
        let _ = pages.bind::<AboutProps>("about");
        let _ = pages.bind::<SigninProps>("signin");
        let _ = pages.bind::<PendingProps>("pending");
        let _ = pages.bind::<DeniedProps>("denied");
        let _ = pages.bind::<WorkspaceProps>("workspace");
        let _ = pages.bind::<InviteProps>("invite");
        let _ = pages.bind::<RecordProps>("record");
        let _ = pages.bind::<genui::query::page::WorkProps>("work");
        let _ = pages.bind::<genui::query::canvas::CanvasProps>("canvas");
        let _ = pages.bind::<genui::sharing::live::SharedPageProps>("shared");
        let _ = pages.bind::<genui::sharing::live::SharedCanvasProps>("sharedCanvas");
        let _ = pages.bind::<ErrorProps>("error");
        let _ = pages.bind::<NoticeProps>("notice");
        pages.finalize().unwrap();
        let student = "00000000-0000-4000-8000-0000000000b2";
        let member = |id: &str, label: &str, removable: bool| AdminMemberProps {
            id: id.into(),
            label: label.into(),
            note: "front row".into(),
            status: if removable { "Active" } else { "Removed" }.into(),
            role: "Member".into(),
            role_code: "member".into(),
            changeable: removable,
            fixed_role: !removable,
            options: if removable {
                vec![
                    genui::org_admin::RoleOptionProps {
                        value: "member".into(),
                        label: "Member".into(),
                        selected: true,
                    },
                    genui::org_admin::RoleOptionProps {
                        value: "viewer".into(),
                        label: "Viewer".into(),
                        selected: false,
                    },
                ]
            } else {
                Vec::new()
            },
            confirm_role: false,
            role_select_label: format!("Role for {label}"),
            role_action: format!("/admin/members/{id}/role"),
            csrf_role: "Q".repeat(43),
            consent: "Notice v1, 2026-11-29".into(),
            last_active: "2026-11-29 14:03 UTC".into(),
            apps: "2".into(),
            works: "3".into(),
            records: "41".into(),
            uploads: "1".into(),
            removable,
            action: format!("/admin/members/{id}/remove"),
            csrf: "R".repeat(43),
            confirm_label: format!("Yes, remove {label}"),
        };
        let props = AdminProps {
            organization: "Weekend <class>".into(),
            summary: "2 members · 1 active".into(),
            has_notice: true,
            notice: "You can't remove the last owner of this organization.".into(),
            notice_kind: "refused".into(),
            has_members: true,
            empty: false,
            members: vec![
                member(student, "Ana <b>bold</b>", true),
                member("00000000-0000-4000-8000-0000000000c3", "Bea", false),
            ],
            csrf_signout: "S".repeat(43),
        };
        let (status, headers, body) = html(ssr.page(&props)).await;
        assert_eq!(status, StatusCode::OK);
        assert!(headers[header::CACHE_CONTROL]
            .to_str()
            .unwrap()
            .contains("no-store"));
        assert!(policy(&headers).contains("frame-ancestors 'none'"));
        assert!(!body.contains("<script src"));
        assert!(body.contains("Weekend &lt;class&gt;"));
        assert!(body.contains("Ana &lt;b&gt;bold&lt;/b&gt;") && !body.contains("<b>bold"));
        assert!(body.contains("You can't remove the last owner of this organization."));
        for cell in [
            "front row",
            "Notice v1, 2026-11-29",
            "2026-11-29 14:03 UTC",
            ">41<",
        ] {
            assert!(body.contains(cell), "{cell}");
        }
        assert!(body.contains(&format!("action=\"/admin/members/{student}/remove\"")));
        assert_eq!(
            body.matches(&"R".repeat(43)).count(),
            1,
            "only the active row"
        );
        assert!(body.contains("name=\"confirm\"") && body.contains("value=\"remove\""));
        assert!(body.contains("required"));
        // ADR-021: the Role column, the legend and the helper line; the
        // select on the active row only, with exactly the offered roles, the
        // current one selected; no confirmation box when no owner or admin
        // role is in play.
        assert!(body.contains("<th scope=\"col\">Role</th>"));
        assert!(body.contains("Helpers such as assistants: make them Members and give them Reviewer on the apps they help with."));
        for word in [
            "<strong>Owner</strong>",
            "<strong>Admin</strong>",
            "<strong>Manager</strong>",
            "<strong>Member</strong>",
            "<strong>Viewer</strong>",
        ] {
            assert!(body.contains(word), "{word}");
        }
        assert!(body.contains(&format!("action=\"/admin/members/{student}/role\"")));
        assert_eq!(
            body.matches("<select name=\"role\"").count(),
            1,
            "only the active row"
        );
        assert_eq!(body.matches(&"Q".repeat(43)).count(), 1);
        assert!(
            body.contains("<option value=\"member\" selected")
                || body.contains("<option selected value=\"member\"")
                || body.contains("value=\"member\" selected=\"\""),
            "{}",
            &body[body.find("<select").unwrap()..body.find("</select>").unwrap()]
        );
        assert!(body.contains("<option value=\"viewer\""));
        assert!(!body.contains("<option value=\"owner\""));
        assert!(
            !body.contains("value=\"role\""),
            "no confirmation box for a member/viewer change"
        );
        assert!(body.contains("Change role"));
        assert!(body.contains("href=\"mailto:feedback@getforma.dev\""));
        assert!(body.contains("action=\"/auth/signout\""));
        let (_, _, empty) = html(ssr.page(&AdminProps {
            empty: true,
            ..AdminProps::default()
        }))
        .await;
        assert!(empty.contains("No members yet.") && !empty.contains("<table"));
    }
}
