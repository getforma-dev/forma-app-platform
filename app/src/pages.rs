//! The binary's server-rendered APP-009/APP-013 pages (sign-in, invitation,
//! pending, denied, workspace and record) and APP-217's error page, shared by
//! `main.rs` and the local dev binary (`genui::dev`, feature `dev-stand`) so
//! both render the same pages. APP-223's beta notice page props live here too,
//! beside the invitation page's notice rows they reuse; `main.rs` serves it.
use crate::auth::{
    self, DeniedView, InviteView, PendingView, ResendResult, SigninView, WorkspaceView,
};
use crate::commands::{Notice, RecordPage, RecordView};
use crate::http::errors::{ErrorPages, ErrorView, Refusal, Viewer};
use axum::{
    http::{header, StatusCode},
    response::{IntoResponse, Response},
};
use forma_ir::PageProps;
use forma_server::{PageHandle, PageResponse, PolicyExtensions, RenderCtx, RenderError};

// APP-009 (ADR-006) pages: typed props only; no page reads a request value.
// APP-074: the invitation entry never shows a submitted code back.
// Trial plan D5: one paragraph of the beta notice (`auth::notice`), with its
// optional bold lead-in split out so the page renders it without markup.
#[derive(PageProps)]
pub struct NoticeParagraphProps {
    pub id: String,
    pub lead: String,
    pub has_lead: bool,
    pub text: String,
}
#[derive(PageProps)]
pub struct InviteProps {
    pub failed: bool,
    /// APP-074 review m4: the ADR-006 window that refused, named.
    pub limit_minute: bool,
    pub limit_day: bool,
    pub limit_service: bool,
    pub unavailable: bool,
    pub described_by: String,
    /// The beta notice shown above the form, and the version the required
    /// `consent` checkbox agrees to (D5).
    pub notice_title: String,
    pub notice_version: String,
    pub notice: Vec<NoticeParagraphProps>,
    pub consent_label: String,
}
impl InviteProps {
    /// The notice paragraphs as typed rows, from the one constant.
    fn notice() -> Vec<NoticeParagraphProps> {
        auth::notice::NOTICE_PARAGRAPHS
            .iter()
            .enumerate()
            .map(|(index, paragraph)| {
                let (lead, text) = auth::notice::lead_in(paragraph);
                NoticeParagraphProps {
                    id: format!("notice-{index}"),
                    lead: lead.unwrap_or("").into(),
                    has_lead: lead.is_some(),
                    text: text.into(),
                }
            })
            .collect()
    }
}
/// APP-223: the public "Beta terms & privacy" page (`GET /notice`,
/// `admin/src/notice/app.tsx`). The title, version and paragraphs come from
/// the one source in `auth::notice`, as the same rows the invitation page
/// shows (`InviteProps::notice`), so the two pages cannot disagree.
#[derive(PageProps)]
pub struct NoticeProps {
    pub notice_title: String,
    pub notice_version: String,
    pub notice: Vec<NoticeParagraphProps>,
}
impl NoticeProps {
    /// The notice members consent to now (`NOTICE_VERSION`).
    pub fn current() -> Self {
        Self {
            notice_title: auth::notice::NOTICE_TITLE.into(),
            notice_version: auth::notice::NOTICE_VERSION.to_string(),
            notice: InviteProps::notice(),
        }
    }
}
#[derive(PageProps)]
pub struct SigninProps {
    pub action: String,
    pub has_action: bool,
    pub failed: bool,
    pub workspace: String,
}
#[derive(PageProps)]
pub struct PendingProps {
    pub csrf_resend: String,
    pub csrf_signout: String,
    pub resend_available: bool,
    pub cooldown_seconds: u32,
    pub held: bool,
    pub hours_remaining: u32,
    pub requested: bool,
    pub unavailable: bool,
}
#[derive(PageProps)]
pub struct DeniedProps {
    pub csrf_signout: String,
}
/// APP-217: the themed error page (`admin/src/error/app.tsx`). The copy is a
/// closed set chosen here from the refusal and the viewer variant; the only
/// value from outside it is the 429 wait, already plain words.
#[derive(PageProps)]
pub struct ErrorProps {
    pub status: u32,
    pub title: String,
    pub text: String,
    /// 404, signed out: "Sign in" and "I have an invitation code".
    pub sign_in: bool,
    /// 404, a member: "Back to your workspace" and "Sign in again".
    pub workspace: bool,
}
impl ErrorProps {
    pub fn new(view: &ErrorView) -> Self {
        let (title, text) = match (view.refusal, view.viewer) {
            (Refusal::NotFound, Some(Viewer::Member)) => (
                "Specimen not found",
                "This page doesn't exist, or it isn't shared with you. Check the link, or ask the person who sent it.".to_owned(),
            ),
            (Refusal::NotFound, Some(Viewer::Guest)) => (
                "Specimen not found",
                "This shared link may have been turned off or may have expired. Ask the person who shared it for a new link.".to_owned(),
            ),
            (Refusal::NotFound, _) => (
                "Specimen not found",
                "Nothing is here, or it's behind the lab door. If someone sent you this link, sign in first, then open the link again.".to_owned(),
            ),
            (Refusal::CrossSite, _) => (
                "Safety interlock tripped",
                "This form was open too long, or it came from another site, so nothing was changed. Go back, refresh the page, and try again.".to_owned(),
            ),
            (Refusal::ViewerReadOnly, _) => (
                "View-only access",
                "You have view-only access in this workspace. Ask an admin for member access to build or edit.".to_owned(),
            ),
            (Refusal::Busy, _) => (
                "Busy right now",
                "We're busy with another change right now, so nothing was done. Wait a few seconds, then refresh this page.".to_owned(),
            ),
            (Refusal::PayloadTooLarge, _) => (
                "Sample too large",
                "That upload is over the size limit, so nothing was saved. Try a smaller file.".to_owned(),
            ),
            (Refusal::TooManyRequests, _) => (
                "Reactor cooling down",
                format!(
                    "Too many requests in a short time. Wait {}, then refresh this page.",
                    view.wait
                ),
            ),
            (Refusal::Unavailable, _) => (
                "Containment field offline",
                "Something on our side is down for a moment. Your data is safe. Try again in a minute.".to_owned(),
            ),
        };
        let not_found = view.refusal == Refusal::NotFound;
        Self {
            status: u32::from(view.refusal.status().as_u16()),
            title: title.into(),
            text,
            sign_in: not_found && matches!(view.viewer, None | Some(Viewer::SignedOut)),
            workspace: (not_found && view.viewer == Some(Viewer::Member))
                || view.refusal == Refusal::ViewerReadOnly,
        }
    }
}
/// APP-217: the error page renderer the uniform layer calls
/// (`http::errors::ErrorPageLayer`). No route serves it: it answers in place
/// of a refusal on any path, as `denied` answers for `/auth/callback`.
pub struct SsrErrorPages {
    pub page: PageHandle<ErrorProps>,
}
impl ErrorPages for SsrErrorPages {
    /// A failed render is logged by code and answered with the original
    /// refusal (the caller's), never `respond`'s 500.
    fn render(&self, view: &ErrorView) -> Option<Response> {
        let props = ErrorProps::new(view);
        let ctx = RenderCtx::new().with_title(format!("{} · Forma", props.title));
        match self.page.render(&props, &ctx) {
            Ok(page) => Some(page.into_response()),
            Err(error) => {
                tracing::error!(code = error.code(), route = "/error", "{error}");
                None
            }
        }
    }
}

// APP-076 G9: the member's openable works, resolved by the auth route.
#[derive(PageProps)]
pub struct RecordLinkProps {
    pub id: String,
    pub label: String,
    pub href: String,
}
#[derive(PageProps)]
pub struct WorkspaceItemProps {
    pub id: String,
    pub title: String,
    pub href: String,
    /// ADR-011: the work's group on the canvas (`/canvas#g-{work}`).
    pub canvas: String,
    pub has_records: bool,
    pub records: Vec<RecordLinkProps>,
}
#[derive(PageProps)]
pub struct WorkspaceProps {
    pub csrf_signout: String,
    pub csrf_signout_all: String,
    pub has_items: bool,
    pub items: Vec<WorkspaceItemProps>,
    /// APP-026: the company home's recent works and suggestions
    /// (`auth::home_sections`), cut from the authorized listing.
    pub has_recent: bool,
    pub recent: Vec<WorkspaceItemProps>,
    pub has_suggested: bool,
    pub suggested: Vec<WorkspaceItemProps>,
}

/// One listed work as the workspace page's props.
fn workspace_item_props(item: &auth::WorkspaceItem) -> WorkspaceItemProps {
    WorkspaceItemProps {
        id: item.href.clone(),
        title: item.title.clone(),
        href: item.href.clone(),
        canvas: format!(
            "/canvas#g-{}",
            item.href.rsplit('/').next().unwrap_or_default()
        ),
        has_records: !item.records.is_empty(),
        records: item
            .records
            .iter()
            .map(|record| RecordLinkProps {
                id: record.href.clone(),
                label: record.label.clone(),
                href: record.href.clone(),
            })
            .collect(),
    }
}
// APP-013 record page (D7.16): typed rows and premise fields; the key and the
// token are minted per render by the route, never read from the request.
#[derive(PageProps)]
pub struct FieldRowProps {
    pub label: String,
    pub input_mode: String,
    pub id: String,
    pub kind: String,
    pub value: String,
    pub input: String,
    pub spec: String,
    pub spec_input: String,
    pub options: String,
    pub nullable: bool,
    pub writable: bool,
    /// Writable as free text (no picker).
    pub has_text: bool,
    pub read_only: bool,
    /// ADR-020 (APP-205): a reference picker over the readable records.
    pub has_choices: bool,
    /// APP-205: a reference with nothing to choose (a disabled select).
    pub no_choices: bool,
    /// ADR-020 §9 (APP-208): a multi-select, one checkbox per declared
    /// value (`choices`), the held ones checked, posted under one name.
    pub has_checkboxes: bool,
    pub choices: Vec<RecordChoiceProps>,
}
/// APP-205: one option of the record page's reference picker.
#[derive(PageProps)]
pub struct RecordChoiceProps {
    pub id: String,
    pub value: String,
    pub label: String,
    pub selected: bool,
}
#[derive(PageProps)]
pub struct RecordProps {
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
    pub fields: Vec<FieldRowProps>,
    pub command: String,
    pub action: String,
    pub can_write: bool,
    pub csrf: String,
    pub idempotency_key: String,
    pub committed: bool,
    pub replayed: bool,
    pub conflict: bool,
    pub stale: bool,
    pub in_flight: bool,
    pub busy: bool,
    pub refused: bool,
    pub unknown: bool,
}

/// The APP-009 pages, rendered as complete `PageResponse`s (fresh nonce,
/// CSP and `no-store` together). The auth module decides status and cookies.
pub struct SsrPages {
    /// The configured fAuth origin: the two anonymous forms' `POST` answers
    /// `303` there, and Chromium and WebKit judge `form-action` on every hop
    /// of a form submission's redirect chain (APP-009 review M1).
    pub auth_origin: Option<String>,
    pub invite: PageHandle<InviteProps>,
    pub signin: PageHandle<SigninProps>,
    pub pending: PageHandle<PendingProps>,
    pub denied: PageHandle<DeniedProps>,
    pub workspace: PageHandle<WorkspaceProps>,
    pub record: PageHandle<RecordProps>,
}
impl RecordPage for SsrPages {
    fn record(&self, view: &RecordView) -> Response {
        let notice = |expected: Notice| view.notice == Some(expected);
        respond(
            "/record",
            self.record.render(
                &RecordProps {
                    app: view.app.clone(),
                    work: view.work.clone(),
                    collection: view.collection.clone(),
                    record_id: view.record_id.clone(),
                    schema: view.schema.clone(),
                    schema_version: view.schema_version.clone(),
                    publication: view.publication.clone(),
                    work_version: view.work_version.clone(),
                    version: view.version.clone(),
                    exists: view.exists,
                    fields: view
                        .fields
                        .iter()
                        .map(|row| {
                            // APP-090: a reference picker, a multi-select's
                            // boxes, or an enum's declared values as a select
                            // (the same `value.{field}` name and values the
                            // text box posted); a text box only otherwise.
                            let choices = crate::commands::offered_choices(row);
                            let multi = row.kind == "multi_enum";
                            let has_choices = row.writable && !choices.is_empty() && !multi;
                            FieldRowProps {
                                label: crate::commands::field_label(row),
                                input_mode: if row.kind == "money" {
                                    "decimal"
                                } else {
                                    "text"
                                }
                                .into(),
                                id: row.id.clone(),
                                kind: row.kind.clone(),
                                value: row.value.clone(),
                                input: row.input.clone(),
                                spec: row.spec.clone(),
                                spec_input: row.spec_input.clone(),
                                // APP-090 review: the joined values ("a | b")
                                // were a hint for the free-text box; beside a
                                // select that lists them they only repeat the
                                // values in internal notation.
                                options: if has_choices {
                                    String::new()
                                } else {
                                    row.options.clone()
                                },
                                nullable: row.nullable,
                                writable: row.writable,
                                has_choices,
                                no_choices: row.writable && row.nothing_to_choose,
                                has_checkboxes: row.writable && multi,
                                has_text: row.writable
                                    && choices.is_empty()
                                    && !row.nothing_to_choose
                                    && !multi,
                                read_only: !row.writable,
                                choices: choices
                                    .into_iter()
                                    .enumerate()
                                    .map(|(index, choice)| RecordChoiceProps {
                                        id: format!("o{index}"),
                                        value: choice.value,
                                        label: choice.label,
                                        selected: choice.selected,
                                    })
                                    .collect(),
                            }
                        })
                        .collect(),
                    command: view.command.clone(),
                    action: view.action.clone(),
                    can_write: view.can_write,
                    csrf: view.csrf.clone(),
                    idempotency_key: view.idempotency_key.clone(),
                    committed: notice(Notice::Committed),
                    replayed: notice(Notice::Replayed),
                    conflict: notice(Notice::Conflict),
                    stale: notice(Notice::Stale),
                    in_flight: notice(Notice::InFlight),
                    busy: notice(Notice::Busy),
                    refused: notice(Notice::Refused),
                    unknown: notice(Notice::Unknown),
                },
                &RenderCtx::new().with_title("Record"),
            ),
        )
    }
}
impl SsrPages {
    /// A page whose form hands off to the auth origin: `form-action 'self'`
    /// plus that exact origin (forma-server `PolicyExtensions::form_action`).
    /// Without a configured origin the form fails neutrally and stays `'self'`.
    fn handoff(&self, title: &str) -> RenderCtx {
        let ctx = RenderCtx::new().with_title(title);
        match &self.auth_origin {
            Some(origin) => ctx.with_policy(PolicyExtensions::new().form_action(origin.clone())),
            None => ctx,
        }
    }
}
impl auth::Pages for SsrPages {
    fn invite(&self, view: &InviteView) -> Response {
        respond(
            "/invite",
            self.invite.render(
                &InviteProps {
                    failed: view.failed,
                    limit_minute: view.limited == Some(auth::InviteLimit::Minute),
                    limit_day: view.limited == Some(auth::InviteLimit::Day),
                    limit_service: view.limited == Some(auth::InviteLimit::Service),
                    unavailable: view.unavailable,
                    described_by: if view.failed || view.limited.is_some() || view.unavailable {
                        "invite-error"
                    } else {
                        "invite-help"
                    }
                    .into(),
                    notice_title: auth::notice::NOTICE_TITLE.into(),
                    notice_version: auth::notice::NOTICE_VERSION.to_string(),
                    notice: InviteProps::notice(),
                    consent_label: auth::notice::CONSENT_LABEL.into(),
                },
                &self.handoff("Enter your invitation code"),
            ),
        )
    }
    fn signin(&self, view: &SigninView) -> Response {
        respond(
            "/signin",
            self.signin.render(
                &SigninProps {
                    action: view.action.clone().unwrap_or_default(),
                    has_action: view.action.is_some(),
                    failed: view.failed,
                    workspace: view
                        .action
                        .as_deref()
                        .and_then(|action| action.strip_prefix("/signin/"))
                        .filter(|segment| {
                            crate::storage::handle_digest(segment).is_some()
                                || auth::aliases::alias_shaped(segment)
                        })
                        .unwrap_or_default()
                        .to_owned(),
                },
                &self.handoff("Sign in"),
            ),
        )
    }
    fn pending(&self, view: &PendingView) -> Response {
        respond(
            "/auth/pending",
            self.pending.render(
                &PendingProps {
                    csrf_resend: view.csrf_resend.clone(),
                    csrf_signout: view.csrf_signout.clone(),
                    resend_available: view.resend_available,
                    cooldown_seconds: view.cooldown_seconds,
                    held: view.hours_remaining > 0,
                    hours_remaining: view.hours_remaining,
                    requested: view.result == Some(ResendResult::Requested),
                    unavailable: view.result == Some(ResendResult::Unavailable),
                },
                &RenderCtx::new().with_title("Confirm your email address"),
            ),
        )
    }
    fn denied(&self, view: &DeniedView) -> Response {
        respond(
            "/auth/callback",
            self.denied.render(
                &DeniedProps {
                    csrf_signout: view.csrf_signout.clone(),
                },
                &RenderCtx::new().with_title("No access"),
            ),
        )
    }
    fn workspace(&self, view: &WorkspaceView) -> Response {
        let (recent, suggested) = auth::home_sections(&view.items);
        respond(
            "/workspace",
            self.workspace.render(
                &WorkspaceProps {
                    csrf_signout: view.csrf_signout.clone(),
                    csrf_signout_all: view.csrf_signout_all.clone(),
                    has_items: !view.items.is_empty(),
                    items: view.items.iter().map(workspace_item_props).collect(),
                    has_recent: !recent.is_empty(),
                    recent: recent.into_iter().map(workspace_item_props).collect(),
                    has_suggested: !suggested.is_empty(),
                    suggested: suggested.into_iter().map(workspace_item_props).collect(),
                },
                &RenderCtx::new().with_title("Workspace"),
            ),
        )
    }
}

/// A `PageResponse` sends the HTML with the policy for its nonce,
/// `Cache-Control: no-store` and the document security headers. Forma logs
/// nothing: a failure is counted here by code and route and answered with our
/// own error, never an empty shell.
pub fn respond(route: &str, rendered: Result<PageResponse, RenderError>) -> Response {
    match rendered {
        Ok(page) => page.into_response(),
        Err(error) => {
            tracing::error!(code = error.code(), route, "{error}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                [
                    (header::CACHE_CONTROL, "no-store"),
                    (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
                ],
                "Internal Server Error",
            )
                .into_response()
        }
    }
}
