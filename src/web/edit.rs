//! Edit page of an entry or a single page.

use askama::Template;
use axum::Extension;
use axum::Form;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};

use super::form_view::{FieldView, field_views};
use super::pages::load_contract;
use super::target::Target;
use super::{AppState, PageCtx, Session, error_page, render};
use crate::content::Document;
use crate::content::form::{EntryForm, FieldErrors, FormValues, fingerprint};

#[derive(Template)]
#[template(path = "edit.html")]
pub struct EditPage {
    pub ctx: PageCtx,
    pub heading: String,
    pub action: String,
    pub base_hash: String,
    pub draft: bool,
    pub delete_href: Option<String>,
    pub fields: Vec<FieldView>,
    pub has_body: bool,
    pub body_value: String,
    pub readonly: bool,
    pub notice: Option<String>,
    pub error: Option<String>,
}

/// A loaded document with its form.
pub struct Loaded {
    pub raw: String,
    pub doc: Document,
    pub form: EntryForm,
}

/// Reads the target's file and builds its form, or explains why it cannot
/// be edited.
pub fn load(state: &AppState, target: &Target) -> Result<Loaded, String> {
    let path = state.repo().dir().join(target.rel_path());
    let raw = std::fs::read_to_string(&path).map_err(|e| {
        tracing::error!(path = %path.display(), error = %e, "lecture impossible");
        "Le fichier de cette page est introuvable ou illisible.".to_string()
    })?;
    let doc = Document::parse(raw.clone()).map_err(|e| format!("Non modifiable ici : {e}."))?;
    if let Some(problem) = crate::content::index::edit_problem(doc.format()) {
        return Err(problem);
    }
    let form = EntryForm::new(target.fields(), target.has_body(), &doc);
    Ok(Loaded { raw, doc, form })
}

/// Title of a document, falling back on a generic name.
pub fn title_of(doc: &Document, target: &Target) -> String {
    doc.summary()
        .title
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| match target {
            Target::Entry { slug, .. } => slug.clone(),
            Target::Single { single } => single.label.clone(),
        })
}

pub struct PageState<'a> {
    pub values: &'a FormValues,
    pub errors: &'a FieldErrors,
    pub base_hash: String,
    pub notice: Option<String>,
    pub error: Option<String>,
    pub readonly: bool,
}

pub fn edit_page(
    state: &AppState,
    session: &Session,
    target: &Target,
    loaded: &Loaded,
    page: PageState<'_>,
) -> EditPage {
    let title = title_of(&loaded.doc, target);
    EditPage {
        ctx: PageCtx::new(state, Some(session)),
        heading: title,
        action: state.url(&target.path()),
        base_hash: page.base_hash,
        draft: loaded.doc.summary().draft,
        delete_href: match target {
            Target::Entry { ct, slug } => Some(state.url(&format!("/delete/{}/{slug}", ct.id))),
            Target::Single { .. } => None,
        },
        fields: field_views(&loaded.form, page.values, page.errors),
        has_body: loaded.form.has_body(),
        body_value: page.values.body.clone(),
        readonly: page.readonly,
        notice: page.notice,
        error: page.error,
    }
}

fn not_found(state: &AppState, session: &Session) -> Response {
    error_page(
        state,
        Some(session),
        StatusCode::NOT_FOUND,
        "Page introuvable",
        "Ce contenu n'existe pas (ou plus). Il a peut-être été renommé ou supprimé.",
    )
}

fn cannot_edit(state: &AppState, session: &Session, message: &str) -> Response {
    error_page(
        state,
        Some(session),
        StatusCode::CONFLICT,
        "Modification impossible",
        message,
    )
}

/// Resolves the target of an entry route.
fn entry_target(
    state: &AppState,
    session: &Session,
    type_id: &str,
    slug: &str,
) -> Result<Target, Box<Response>> {
    let contract = load_contract(state, session)?;
    Target::entry(&contract, state.repo().dir(), type_id, slug)
        .ok_or_else(|| Box::new(not_found(state, session)))
}

/// Resolves the target of a single page route.
fn single_target(state: &AppState, session: &Session, id: &str) -> Result<Target, Box<Response>> {
    let contract = load_contract(state, session)?;
    Target::single(&contract, id).ok_or_else(|| Box::new(not_found(state, session)))
}

pub async fn show_entry(
    State(state): State<AppState>,
    Extension(session): Extension<Session>,
    Path((type_id, slug)): Path<(String, String)>,
) -> Response {
    state.refresh().await;
    match entry_target(&state, &session, &type_id, &slug) {
        Ok(target) => show(&state, &session, &target),
        Err(resp) => *resp,
    }
}

pub async fn show_single(
    State(state): State<AppState>,
    Extension(session): Extension<Session>,
    Path(id): Path<String>,
) -> Response {
    state.refresh().await;
    match single_target(&state, &session, &id) {
        Ok(target) => show(&state, &session, &target),
        Err(resp) => *resp,
    }
}

fn show(state: &AppState, session: &Session, target: &Target) -> Response {
    let loaded = match load(state, target) {
        Ok(l) => l,
        Err(msg) => return cannot_edit(state, session, &msg),
    };
    let page = edit_page(
        state,
        session,
        target,
        &loaded,
        PageState {
            values: loaded.form.current(),
            errors: &FieldErrors::new(),
            base_hash: fingerprint(&loaded.raw),
            notice: None,
            error: None,
            readonly: false,
        },
    );
    render(StatusCode::OK, &page)
}

pub async fn submit_entry(
    State(state): State<AppState>,
    Extension(session): Extension<Session>,
    Path((type_id, slug)): Path<(String, String)>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    match entry_target(&state, &session, &type_id, &slug) {
        Ok(target) => submit(&state, &session, &target, pairs).await,
        Err(resp) => *resp,
    }
}

pub async fn submit_single(
    State(state): State<AppState>,
    Extension(session): Extension<Session>,
    Path(id): Path<String>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    match single_target(&state, &session, &id) {
        Ok(target) => submit(&state, &session, &target, pairs).await,
        Err(resp) => *resp,
    }
}

fn field<'a>(pairs: &'a [(String, String)], name: &str) -> &'a str {
    pairs
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
        .unwrap_or("")
}

async fn submit(
    state: &AppState,
    session: &Session,
    target: &Target,
    pairs: Vec<(String, String)>,
) -> Response {
    let action = field(&pairs, "action");
    if action == "cancel" {
        return Redirect::to(&state.url("/?ok=cancelled")).into_response();
    }
    let base_hash = field(&pairs, "base").to_string();
    let loaded = match load(state, target) {
        Ok(l) => l,
        Err(msg) => return cannot_edit(state, session, &msg),
    };
    let values = loaded.form.submitted(&pairs);
    match loaded.form.validate(&values, loaded.doc.line_ending()) {
        Err(errors) => {
            let page = edit_page(
                state,
                session,
                target,
                &loaded,
                PageState {
                    values: &values,
                    errors: &errors,
                    base_hash,
                    notice: None,
                    error: Some("Certains champs sont à corriger.".to_string()),
                    readonly: false,
                },
            );
            render(StatusCode::UNPROCESSABLE_ENTITY, &page)
        }
        Ok(_changes) => {
            // Saving and publishing: step 2.3.
            let page = edit_page(
                state,
                session,
                target,
                &loaded,
                PageState {
                    values: &values,
                    errors: &FieldErrors::new(),
                    base_hash,
                    notice: Some("Formulaire valide.".to_string()),
                    error: None,
                    readonly: false,
                },
            );
            render(StatusCode::OK, &page)
        }
    }
}
