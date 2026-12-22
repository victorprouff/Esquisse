//! Web interface: axum routes and askama templates.
//!
//! Every route lives under the path of `CMS_PUBLIC_URL` (e.g. `/edition`).
//! Pages are rendered on the server and work with plain HTML forms.

mod assets;
mod create;
mod edit;
mod form_view;
pub mod fr;
mod history;
mod login;
mod pages;
mod photos;
mod preview;
pub mod problem;
mod resend;
mod target;

use std::net::SocketAddr;
use std::sync::Arc;

use askama::Template;
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::{ConnectInfo, Request, State};
use axum::http::header::{self, HeaderMap, HeaderValue};
use axum::http::{Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};

use crate::auth::session::{SESSION_COOKIE, SessionKeys};
use crate::auth::throttle::Throttle;
use crate::clock::{Clock, SystemClock};
use crate::config::{Config, User};
use crate::locks::LockManager;
use crate::repo::Repo;

/// Largest accepted form body.
pub const MAX_FORM_BYTES: usize = 2 * 1024 * 1024;
/// Largest accepted photo upload request (several photos without the
/// script; each one is limited to 50 MB on its own).
pub const UPLOAD_MAX_BYTES: usize = 400 * 1024 * 1024;

/// Shared application state.
#[derive(Clone)]
pub struct AppState {
    inner: Arc<Inner>,
}

struct Inner {
    config: Config,
    repo: Repo,
    keys: SessionKeys,
    throttle: Throttle,
    locks: LockManager,
    clock: Arc<dyn Clock>,
    /// Hash verified when the login is unknown, so that the response time
    /// does not reveal which logins exist.
    dummy_hash: String,
    /// Uploaded photos not yet saved.
    pending: crate::images::pending::PendingStore,
    /// Bounds the number of photos processed at once to the number of cores.
    image_slots: tokio::sync::Semaphore,
    /// Last time the working copy was refreshed from the remote.
    last_refresh: std::sync::Mutex<Option<std::time::SystemTime>>,
    /// Hugo previews.
    previewer: crate::preview::Previewer,
    /// Secret part of each user's preview address (user id → token).
    preview_tokens: std::sync::Mutex<std::collections::HashMap<String, String>>,
}

/// Minimum interval between two background refreshes of the working copy.
pub const REFRESH_INTERVAL: std::time::Duration = std::time::Duration::from_secs(30);

impl AppState {
    /// Builds the state with the real clock.
    pub fn new(config: Config, repo: Repo) -> AppState {
        AppState::with_clock(config, repo, Arc::new(SystemClock))
    }

    /// Builds the state with an injectable clock (tests).
    pub fn with_clock(config: Config, repo: Repo, clock: Arc<dyn Clock>) -> AppState {
        let keys = SessionKeys::new(config.secret.expose());
        let pending_root = config.data_dir.join("pending");
        let preview_settings = crate::preview::PreviewSettings::from_config(&config);
        let dummy_hash =
            crate::auth::hash_password("esquisse-dummy-password").unwrap_or_else(|_| String::new());
        AppState {
            inner: Arc::new(Inner {
                throttle: Throttle::new(clock.clone()),
                locks: LockManager::new(clock.clone()),
                keys,
                repo,
                clock,
                config,
                dummy_hash,
                last_refresh: std::sync::Mutex::new(None),
                previewer: crate::preview::Previewer::new(preview_settings),
                preview_tokens: std::sync::Mutex::new(std::collections::HashMap::new()),
                pending: crate::images::pending::PendingStore::new(pending_root),
                image_slots: tokio::sync::Semaphore::new(
                    std::thread::available_parallelism().map_or(2, |n| n.get()),
                ),
            }),
        }
    }

    pub fn config(&self) -> &Config {
        &self.inner.config
    }

    pub fn repo(&self) -> &Repo {
        &self.inner.repo
    }

    pub(crate) fn keys(&self) -> &SessionKeys {
        &self.inner.keys
    }

    pub(crate) fn throttle(&self) -> &Throttle {
        &self.inner.throttle
    }

    /// Edit locks.
    pub fn locks(&self) -> &LockManager {
        &self.inner.locks
    }

    /// Uploaded photos not yet saved.
    pub fn pending(&self) -> &crate::images::pending::PendingStore {
        &self.inner.pending
    }

    /// Processing slots (one per core).
    pub(crate) fn image_slots(&self) -> &tokio::sync::Semaphore {
        &self.inner.image_slots
    }

    /// Settings of photo processing, from the configuration.
    pub fn image_settings(&self) -> crate::images::Settings {
        crate::images::Settings::new(self.config().image_max_edge, self.config().image_quality)
    }

    /// Cache of interface thumbnails.
    pub fn thumbs_dir(&self) -> std::path::PathBuf {
        self.config().data_dir.join("cache").join("thumbs")
    }

    pub fn clock(&self) -> &Arc<dyn Clock> {
        &self.inner.clock
    }

    /// Hugo previews.
    pub fn previewer(&self) -> &crate::preview::Previewer {
        &self.inner.previewer
    }

    /// Secret token of a user's preview address, created on first use.
    /// The compiled pages are served at `/apercu/<token>/…` without a
    /// session: a sandboxed frame does not send the `SameSite=Strict`
    /// cookie with the page's own images and style sheets.
    /// `None` only if the system's random source fails.
    pub fn preview_token(&self, user: &str) -> Option<String> {
        let mut tokens = self
            .inner
            .preview_tokens
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(t) = tokens.get(user) {
            return Some(t.clone());
        }
        let token = crate::auth::session::new_nonce()?;
        tokens.insert(user.to_string(), token.clone());
        Some(token)
    }

    /// User whose preview a token designates.
    pub fn preview_user(&self, token: &str) -> Option<String> {
        let tokens = self
            .inner
            .preview_tokens
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        tokens
            .iter()
            .find(|(_, t)| crate::auth::session::ct_eq(t.as_bytes(), token.as_bytes()))
            .map(|(u, _)| u.clone())
    }

    /// Forgets a user's preview: address and compiled files (logout).
    pub fn forget_preview(&self, user: &str) {
        self.inner
            .preview_tokens
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(user);
        self.previewer().forget(user);
    }

    /// Fast-forwards the working copy from the remote, at most every
    /// [`REFRESH_INTERVAL`], so that lists show changes made elsewhere.
    /// Best effort: skipped if a write is in progress, errors are logged.
    pub async fn refresh(&self) {
        let repo = self.repo();
        if !repo.has_remote() {
            return;
        }
        let now = self.clock().now();
        {
            let mut last = self
                .inner
                .last_refresh
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some(t) = *last {
                if now.duration_since(t).unwrap_or_default() < REFRESH_INTERVAL {
                    return;
                }
            }
            *last = Some(now);
        }
        let Some(guard) = repo.try_lock() else {
            return;
        };
        if let Err(e) = repo.pull(&guard).await {
            tracing::warn!(error = %e, "mise à jour du dépôt impossible");
        }
    }

    /// Base path of every route (`""` or `/edition`).
    pub fn base(&self) -> &str {
        &self.inner.config.public_url.base_path
    }

    /// Absolute path of a route (`/edition/login`).
    pub fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base())
    }

    /// Builds a `Set-Cookie` header value with the security attributes.
    pub(crate) fn cookie(&self, name: &str, value: &str, max_age: u64) -> HeaderValue {
        let path = if self.base().is_empty() {
            "/"
        } else {
            self.base()
        };
        let secure = if self.inner.config.public_url.secure_cookies {
            "; Secure"
        } else {
            ""
        };
        let s = format!(
            "{name}={value}; Path={path}; HttpOnly; SameSite=Strict{secure}; Max-Age={max_age}"
        );
        // Invariant: names and values are base64url or ASCII constants.
        HeaderValue::from_str(&s).unwrap_or_else(|_| HeaderValue::from_static(""))
    }
}

/// The logged-in user of the current request, with its CSRF token.
#[derive(Debug, Clone)]
pub struct Session {
    pub user: User,
    pub csrf: String,
}

/// Values shared by every page template.
#[derive(Debug, Clone)]
pub struct PageCtx {
    pub base: String,
    pub site_title: String,
    pub user_name: Option<String>,
    pub csrf: String,
    pub version: &'static str,
    /// Esquisse's version (`Cargo.toml`), shown in the footer.
    pub app_version: &'static str,
    /// This response's style nonce (see [`security_headers`]): the editor
    /// gives it to the `<style>` element CodeMirror adds.
    pub csp_nonce: String,
}

impl PageCtx {
    pub fn new(state: &AppState, session: Option<&Session>) -> PageCtx {
        PageCtx {
            base: state.base().to_string(),
            site_title: crate::contract::site_title(state.repo().dir())
                .unwrap_or_else(|| "Esquisse".to_string()),
            user_name: session.map(|s| s.user.name.clone()),
            csrf: session.map(|s| s.csrf.clone()).unwrap_or_default(),
            version: assets::version(),
            app_version: env!("CARGO_PKG_VERSION"),
            csp_nonce: CSP_NONCE.try_with(Clone::clone).unwrap_or_default(),
        }
    }
}

/// Renders a template, or a plain error if rendering fails.
pub fn render<T: Template>(status: StatusCode, template: &T) -> Response {
    match template.render() {
        Ok(html) => (status, Html(html)).into_response(),
        Err(e) => {
            tracing::error!(error = %e, "échec du rendu d'un gabarit");
            (StatusCode::INTERNAL_SERVER_ERROR, "Erreur interne").into_response()
        }
    }
}

#[derive(Template)]
#[template(path = "error.html")]
struct ErrorPage {
    ctx: PageCtx,
    title: String,
    message: String,
    /// Technical detail, folded under « Détail technique ».
    detail: Option<String>,
}

/// An error page with a title and a message.
pub fn error_page(
    state: &AppState,
    session: Option<&Session>,
    status: StatusCode,
    title: &str,
    message: &str,
) -> Response {
    error_page_detail(state, session, status, title, message, None)
}

/// [`error_page`] with a technical detail, folded. A server error without an
/// incident number gets one, logged with the page's message.
pub fn error_page_detail(
    state: &AppState,
    session: Option<&Session>,
    status: StatusCode,
    title: &str,
    message: &str,
    detail: Option<String>,
) -> Response {
    let mut message = message.to_string();
    if status.is_server_error() && !message.contains("Numéro d'incident") {
        let incident = problem::incident_id();
        tracing::error!(%incident, %status, %title, %message, "page d'erreur");
        message = format!("{message} Numéro d'incident : {incident}.");
    }
    render(
        status,
        &ErrorPage {
            ctx: PageCtx::new(state, session),
            title: title.to_string(),
            message,
            detail,
        },
    )
}

/// Turns a panic in a handler into the 500 page (in French, with an
/// incident number) instead of a dropped connection.
pub async fn catch_panics(State(state): State<AppState>, req: Request, next: Next) -> Response {
    // The handler runs in its own task (so that a panic is caught there);
    // it keeps the response's CSP nonce.
    let nonce = CSP_NONCE.try_with(Clone::clone).unwrap_or_default();
    match tokio::spawn(CSP_NONCE.scope(nonce, next.run(req))).await {
        Ok(resp) => resp,
        Err(e) => {
            let incident = problem::incident_id();
            tracing::error!(%incident, error = %e, "erreur interne (panique)");
            error_page(
                &state,
                None,
                StatusCode::INTERNAL_SERVER_ERROR,
                "Erreur interne",
                &format!(
                    "Une erreur inattendue s'est produite. Si vous étiez en train d'enregistrer, revenez en arrière : votre saisie est peut-être encore dans la page précédente. Prévenez la personne qui a installé Esquisse. Numéro d'incident : {incident}."
                ),
            )
        }
    }
}

/// Reads a cookie from the request headers.
pub fn read_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v.to_string())
}

/// Client address: the last `X-Forwarded-For` entry (added by the reverse
/// proxy) or the socket address.
pub fn client_ip(req_headers: &HeaderMap, connect: Option<&ConnectInfo<SocketAddr>>) -> String {
    if let Some(xff) = req_headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
    {
        if let Some(last) = xff.split(',').map(str::trim).rfind(|s| !s.is_empty()) {
            return last.chars().take(64).collect();
        }
    }
    connect
        .map(|c| c.0.ip().to_string())
        .unwrap_or_else(|| "inconnue".to_string())
}

/// First value of a field in an urlencoded body.
pub fn form_value(body: &[u8], name: &str) -> Option<String> {
    url::form_urlencoded::parse(body)
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.into_owned())
}

/// Builds the application router. Routes are registered with the base path
/// as an explicit prefix (axum's `nest` would not serve `/edition/`).
pub fn router(state: AppState) -> Router {
    let base = state.base().to_string();
    let p = |path: &str| format!("{base}{path}");

    let protected = Router::new()
        .route(&p("/"), get(pages::index))
        .route(&p("/logout"), post(login::logout))
        .route(
            &p("/edit/{type_id}/{slug}"),
            get(edit::show_entry).post(edit::submit_entry),
        )
        .route(
            &p("/new/{type_id}"),
            get(create::show_new).post(create::submit_new),
        )
        .route(
            &p("/delete/{type_id}/{slug}"),
            get(create::show_delete).post(create::submit_delete),
        )
        .route(
            &p("/photos/{type_id}/{slug}"),
            post(photos::upload).layer(axum::extract::DefaultBodyLimit::max(UPLOAD_MAX_BYTES)),
        )
        .route(&p("/thumb/{type_id}/{slug}/{name}"), get(photos::thumb))
        .route(
            &p("/preview/entry/{type_id}/{slug}"),
            post(preview::request_entry),
        )
        .route(&p("/preview/single/{id}"), post(preview::request_single))
        .route(&p("/history"), get(history::show))
        .route(
            &p("/history/undo"),
            get(history::show_undo).post(history::submit_undo),
        )
        .route(&p("/single/{id}/create"), post(create::create_single))
        .route(
            &p("/single/{id}"),
            get(edit::show_single).post(edit::submit_single),
        )
        .layer(middleware::from_fn_with_state(
            state.clone(),
            require_session,
        ));

    let mut app = Router::new()
        .route(&p("/health"), get(pages::health))
        .route(
            &p("/login"),
            get(login::login_page).post(login::login_submit),
        )
        .route(&p("/static/{file}"), get(assets::serve))
        .route(&p("/apercu/{token}"), get(preview::serve_bare))
        .route(&p("/apercu/{token}/"), get(preview::serve_root))
        .route(&p("/apercu/{token}/{*path}"), get(preview::serve_file))
        .merge(protected);
    if !base.is_empty() {
        let index = p("/");
        let to_index = move || {
            let index = index.clone();
            async move { Redirect::to(&index) }
        };
        app = app
            .route(&base, get(to_index.clone()))
            .route("/", get(to_index));
    }
    app.fallback(not_found)
        .layer(middleware::from_fn_with_state(state.clone(), catch_panics))
        .layer(middleware::from_fn(security_headers))
        .with_state(state)
}

async fn not_found(State(state): State<AppState>) -> Response {
    error_page(
        &state,
        None,
        StatusCode::NOT_FOUND,
        "Page introuvable",
        "Cette page n'existe pas (ou plus).",
    )
}

tokio::task_local! {
    /// Nonce of the response being built, for [`PageCtx`].
    static CSP_NONCE: String;
}

/// Adds security headers to every response.
///
/// Styles: the policy allows the site's own files and, through a nonce
/// drawn for each response, the one `<style>` element the text editor's
/// library (CodeMirror) needs. No inline script, no `'unsafe-inline'`.
async fn security_headers(req: Request, next: Next) -> Response {
    let is_static = req.uri().path().contains("/static/");
    let nonce = crate::auth::session::new_nonce().unwrap_or_default();
    let mut resp = CSP_NONCE.scope(nonce.clone(), next.run(req)).await;
    let h = resp.headers_mut();
    // Preview pages set their own policy (sandbox, framed by Esquisse).
    if !h.contains_key(header::CONTENT_SECURITY_POLICY) {
        let style = if nonce.is_empty() {
            "'self'".to_string()
        } else {
            format!("'self' 'nonce-{nonce}'")
        };
        let policy = format!(
            "default-src 'self'; img-src 'self' data:; style-src {style}; script-src 'self'; \
             object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'"
        );
        if let Ok(v) = HeaderValue::from_str(&policy) {
            h.insert(header::CONTENT_SECURITY_POLICY, v);
        }
    }
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    if !h.contains_key(header::REFERRER_POLICY) {
        h.insert(
            header::REFERRER_POLICY,
            HeaderValue::from_static("same-origin"),
        );
    }
    if !h.contains_key(header::X_FRAME_OPTIONS) {
        h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    }
    if !is_static && !h.contains_key(header::CACHE_CONTROL) {
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    resp
}

fn is_urlencoded(headers: &HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("application/x-www-form-urlencoded"))
}

/// Requires a valid session; checks the CSRF token of every `POST`;
/// renews the session cookie (sliding expiry).
async fn require_session(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let now = state.clock().now();
    let data =
        read_cookie(req.headers(), SESSION_COOKIE).and_then(|c| state.keys().verify(&c, now));
    let Some(data) = data else {
        // A form sent after the session expired: keep what was typed.
        if req.method() == Method::POST && is_urlencoded(req.headers()) {
            let same_origin = resend::same_origin(&state, req.headers());
            let action = req.uri().to_string();
            if let Ok(bytes) = to_bytes(req.into_body(), MAX_FORM_BYTES).await {
                if same_origin && resend::worth_keeping(&bytes) {
                    return resend::session_expired(&state, &action, &bytes);
                }
            }
        }
        return Redirect::to(&state.url("/login")).into_response();
    };
    let Some(user) = state.config().user(&data.user).cloned() else {
        // The account was removed from CMS_USERS.
        let mut resp = Redirect::to(&state.url("/login")).into_response();
        resp.headers_mut()
            .append(header::SET_COOKIE, state.cookie(SESSION_COOKIE, "", 0));
        return resp;
    };
    let session = Session {
        csrf: state.keys().csrf_token(&data.nonce),
        user,
    };

    let mut req = req;
    if req.method() == Method::POST {
        let content_type = req
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();
        let header_token = req
            .headers()
            .get("x-csrf-token")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let same_origin = resend::same_origin(&state, req.headers());
        let action = req.uri().to_string();
        let mut kept_form = None;
        let token = if content_type.starts_with("multipart/form-data") {
            // Photo uploads: the body may weigh hundreds of megabytes and is
            // streamed to the handler; the token comes from the header (JS)
            // or from the form's action URL (plain form).
            header_token.or_else(|| {
                req.uri()
                    .query()
                    .and_then(|q| form_value(q.as_bytes(), "csrf"))
            })
        } else {
            let (parts, body) = req.into_parts();
            let bytes = match to_bytes(body, MAX_FORM_BYTES).await {
                Ok(b) => b,
                Err(_) => {
                    return error_page(
                        &state,
                        Some(&session),
                        StatusCode::PAYLOAD_TOO_LARGE,
                        "Envoi trop volumineux",
                        "Le formulaire envoyé dépasse 2 Mo : il n'a pas été pris en compte et rien n'a été publié. Revenez en arrière (votre saisie est encore dans la page précédente) et raccourcissez le texte, ou découpez-le en plusieurs publications.",
                    );
                }
            };
            let token = if content_type.starts_with("application/x-www-form-urlencoded") {
                kept_form = Some(bytes.clone());
                form_value(&bytes, "csrf")
            } else {
                header_token
            };
            req = Request::from_parts(parts, Body::from(bytes));
            token
        };
        if !token.is_some_and(|t| state.keys().check_csrf(&data.nonce, &t)) {
            tracing::warn!(user = %session.user.id, "requête POST refusée : jeton CSRF absent ou invalide");
            if let Some(bytes) = kept_form.filter(|b| same_origin && resend::worth_keeping(b)) {
                return resend::page_expired(&state, &session, &action, &bytes);
            }
            return error_page(
                &state,
                Some(&session),
                StatusCode::FORBIDDEN,
                "Action refusée",
                "Le jeton de sécurité de ce formulaire est absent ou périmé. Rechargez la page, puis recommencez.",
            );
        }
    }

    req.extensions_mut().insert(session);
    let mut resp = next.run(req).await;
    if state.keys().needs_refresh(&data, now) {
        let value = state.keys().refresh(&data, now);
        resp.headers_mut().append(
            header::SET_COOKIE,
            state.cookie(
                SESSION_COOKIE,
                &value,
                crate::auth::session::SESSION_TTL.as_secs(),
            ),
        );
    }
    resp
}

/// Starts the HTTP server and runs until Ctrl-C or SIGTERM.
pub async fn serve(state: AppState) -> std::io::Result<()> {
    let addr = state.config().listen;
    let app = router(state.clone());
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!(%addr, url = %state.config().public_url.url, "Esquisse est prêt");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
    tracing::info!("arrêt demandé");
}
