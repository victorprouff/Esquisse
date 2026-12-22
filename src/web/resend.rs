//! A form sent after the session or the page expired is not lost (step
//! 6.3): the page shows what was typed and offers to send it again.

use askama::Template;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::Response;

use super::{AppState, PageCtx, Session, render};

/// A kept field: hidden in the form; the long texts are also shown, to be
/// copied by hand if need be.
pub struct Kept {
    pub name: String,
    pub value: String,
    pub shown: bool,
}

#[derive(Template)]
#[template(path = "resend.html")]
struct ResendPage {
    ctx: PageCtx,
    title: String,
    message: String,
    action: String,
    fields: Vec<Kept>,
    /// Session expired: log in again first, in another tab.
    login_href: Option<String>,
}

/// Whether the request comes from a page of Esquisse itself (`Origin`, or
/// `Referer` failing that). Only then is a « Renvoyer » button offered: a
/// form posted by another site must not get a fresh token by this way.
pub fn same_origin(state: &AppState, headers: &HeaderMap) -> bool {
    let Ok(ours) = url::Url::parse(&state.config().public_url.url) else {
        return false;
    };
    let ours = ours.origin();
    let theirs = headers
        .get(header::ORIGIN)
        .or_else(|| headers.get(header::REFERER))
        .and_then(|v| v.to_str().ok())
        .and_then(|v| url::Url::parse(v).ok());
    theirs.is_some_and(|u| u.origin() == ours)
}

fn kept(body: &[u8]) -> Vec<Kept> {
    url::form_urlencoded::parse(body)
        .filter(|(k, _)| k != "csrf")
        .map(|(k, v)| Kept {
            shown: k == "body" || v.contains('\n') || v.chars().count() > 120,
            name: k.into_owned(),
            value: v.into_owned(),
        })
        .collect()
}

/// Whether a form body carries anything worth keeping.
pub fn worth_keeping(body: &[u8]) -> bool {
    url::form_urlencoded::parse(body).any(|(k, v)| k != "csrf" && !v.trim().is_empty())
}

/// The session expired while the user was typing.
pub fn session_expired(state: &AppState, action: &str, body: &[u8]) -> Response {
    render(
        StatusCode::UNAUTHORIZED,
        &ResendPage {
            ctx: PageCtx::new(state, None),
            title: "Session expirée".to_string(),
            message: "Vous avez été déconnecté pendant la saisie : l'envoi n'a pas été pris en compte. Vos modifications ne sont pas perdues, elles sont gardées sur cette page. Reconnectez-vous dans un nouvel onglet, puis revenez ici et touchez « Renvoyer ».".to_string(),
            action: action.to_string(),
            fields: kept(body),
            login_href: Some(state.url("/login")),
        },
    )
}

/// The form's security token is stale (page open for a long time, or
/// opened before logging in again).
pub fn page_expired(state: &AppState, session: &Session, action: &str, body: &[u8]) -> Response {
    render(
        StatusCode::FORBIDDEN,
        &ResendPage {
            ctx: PageCtx::new(state, Some(session)),
            title: "Page expirée".to_string(),
            message: "Cette page était ouverte depuis longtemps : par sécurité, l'envoi n'a pas été pris en compte. Vos modifications ne sont pas perdues, elles sont gardées sur cette page : touchez « Renvoyer » pour les envoyer.".to_string(),
            action: action.to_string(),
            fields: kept(body),
            login_href: None,
        },
    )
}
