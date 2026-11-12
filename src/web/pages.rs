//! Main pages.

use askama::Template;
use axum::Extension;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;

use super::{AppState, PageCtx, Session, render};

pub async fn health() -> &'static str {
    "ok"
}

#[derive(Template)]
#[template(path = "index.html")]
struct IndexPage {
    ctx: PageCtx,
}

pub async fn index(
    State(state): State<AppState>,
    Extension(session): Extension<Session>,
) -> Response {
    render(
        StatusCode::OK,
        &IndexPage {
            ctx: PageCtx::new(&state, Some(&session)),
        },
    )
}
