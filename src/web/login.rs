//! Login and logout.

use std::net::SocketAddr;

use askama::Template;
use axum::Extension;
use axum::Form;
use axum::extract::{ConnectInfo, State};
use axum::http::StatusCode;
use axum::http::header::{self, HeaderMap};
use axum::response::{IntoResponse, Redirect, Response};

use super::{AppState, PageCtx, Session, client_ip, read_cookie, render};
use crate::auth::session::{LOGIN_COOKIE, SESSION_COOKIE, SESSION_TTL, new_nonce};

/// Lifetime of the login form's nonce cookie.
const LOGIN_COOKIE_TTL: u64 = 3600;

#[derive(Template)]
#[template(path = "login.html")]
struct LoginPage {
    ctx: PageCtx,
    csrf: String,
    username: String,
    error: Option<String>,
}

fn login_csrf_nonce(nonce: &str) -> String {
    format!("login|{nonce}")
}

/// Renders the login form with a fresh pre-login nonce cookie.
fn login_form(
    state: &AppState,
    status: StatusCode,
    username: &str,
    error: Option<String>,
) -> Response {
    let Some(nonce) = new_nonce() else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "Erreur interne").into_response();
    };
    let page = LoginPage {
        ctx: PageCtx::new(state, None),
        csrf: state.keys().csrf_token(&login_csrf_nonce(&nonce)),
        username: username.to_string(),
        error,
    };
    let mut resp = render(status, &page);
    resp.headers_mut().append(
        header::SET_COOKIE,
        state.cookie(LOGIN_COOKIE, &nonce, LOGIN_COOKIE_TTL),
    );
    resp
}

pub async fn login_page(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let now = state.clock().now();
    let logged_in = read_cookie(&headers, SESSION_COOKIE)
        .and_then(|c| state.keys().verify(&c, now))
        .is_some_and(|d| state.config().user(&d.user).is_some());
    if logged_in {
        return Redirect::to(&state.url("/")).into_response();
    }
    login_form(&state, StatusCode::OK, "", None)
}

pub async fn login_submit(
    State(state): State<AppState>,
    connect: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let get = |name: &str| {
        fields
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
            .unwrap_or("")
    };
    let username = get("username").trim().to_string();
    let password = get("password").to_string();
    let token = get("csrf");

    // CSRF: the token must match the pre-login cookie.
    let csrf_ok = read_cookie(&headers, LOGIN_COOKIE)
        .is_some_and(|nonce| state.keys().check_csrf(&login_csrf_nonce(&nonce), token));
    if !csrf_ok {
        return login_form(
            &state,
            StatusCode::FORBIDDEN,
            &username,
            Some("Le formulaire a expiré. Saisissez à nouveau votre mot de passe.".to_string()),
        );
    }

    let ip = client_ip(&headers, connect.as_ref().map(|c| &c.0));
    let keys = vec![
        format!("login:{}", username.to_lowercase()),
        format!("ip:{ip}"),
    ];
    if let Err(wait) = state.throttle().check(&keys) {
        tracing::warn!(login = ?username, %ip, "connexion freinée après plusieurs échecs");
        let secs = wait.as_secs().max(1);
        let msg = if secs < 120 {
            format!("Trop de tentatives. Réessayez dans {secs} secondes.")
        } else {
            format!(
                "Trop de tentatives. Réessayez dans {} minutes.",
                secs.div_ceil(60)
            )
        };
        return login_form(&state, StatusCode::TOO_MANY_REQUESTS, &username, Some(msg));
    }

    let user = state.config().user(&username).cloned();
    let hash = user
        .as_ref()
        .map(|u| u.hash.expose().clone())
        .unwrap_or_else(|| state.inner.dummy_hash.clone());
    let verified =
        tokio::task::spawn_blocking(move || crate::auth::verify_password(&hash, &password))
            .await
            .unwrap_or(false);

    match user {
        Some(user) if verified => {
            state.throttle().success(&keys);
            tracing::info!(user = %user.id, %ip, "connexion réussie");
            let Some(nonce) = new_nonce() else {
                return (StatusCode::INTERNAL_SERVER_ERROR, "Erreur interne").into_response();
            };
            let cookie = state.keys().issue(&user.id, &nonce, state.clock().now());
            let mut resp = Redirect::to(&state.url("/")).into_response();
            let h = resp.headers_mut();
            h.append(
                header::SET_COOKIE,
                state.cookie(SESSION_COOKIE, &cookie, SESSION_TTL.as_secs()),
            );
            h.append(header::SET_COOKIE, state.cookie(LOGIN_COOKIE, "", 0));
            resp
        }
        _ => {
            state.throttle().failure(&keys);
            tracing::warn!(login = ?username, %ip, "échec de connexion");
            login_form(
                &state,
                StatusCode::UNAUTHORIZED,
                &username,
                Some("Identifiant ou mot de passe incorrect.".to_string()),
            )
        }
    }
}

pub async fn logout(
    State(state): State<AppState>,
    Extension(session): Extension<Session>,
) -> Response {
    tracing::info!(user = %session.user.id, "déconnexion");
    state.forget_preview(&session.user.id);
    let mut resp = Redirect::to(&state.url("/login")).into_response();
    resp.headers_mut()
        .append(header::SET_COOKIE, state.cookie(SESSION_COOKIE, "", 0));
    resp
}
