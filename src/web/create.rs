//! Creating and deleting entries.

use std::path::PathBuf;

use askama::Template;
use axum::Extension;
use axum::Form;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};

use super::edit::{Loaded, title_of};
use super::form_view::{FieldView, field_views};
use super::pages::load_contract;
use super::target::Target;
use super::{AppState, PageCtx, Session, error_page, fr, render};
use crate::content::Document;
use crate::content::form::{Changes, EntryForm, FieldErrors, FormValues};
use crate::content::index::{ENTRY_FILE, is_entry_name};
use crate::content::text::{slugify, unique_slug};
use crate::content::write::write_atomic;
use crate::contract::{ContentType, Field, FieldDefault, FieldKind};
use crate::repo::{Author, Prepared, TxError, TxOutcome};

/// Slug used when a title leaves nothing usable (only symbols or emoji).
const FALLBACK_SLUG: &str = "sans-titre";

#[derive(Template)]
#[template(path = "new.html")]
struct NewPage {
    ctx: PageCtx,
    heading: String,
    action: String,
    fields: Vec<FieldView>,
    has_body: bool,
    body_value: String,
    readonly: bool,
    error: Option<String>,
}

/// Fields of the reduced creation form: the title and the required fields.
fn creation_fields(ct: &ContentType) -> Vec<Field> {
    let mut fields: Vec<Field> = ct
        .fields
        .iter()
        .filter(|f| f.id == "title" || f.required)
        .cloned()
        .collect();
    fields.sort_by_key(|f| f.id != "title");
    fields
}

fn empty_form(ct: &ContentType) -> EntryForm {
    // Invariant: an empty YAML front matter always parses.
    let doc = Document::parse("---\n---\n").unwrap_or_else(|_| unreachable!());
    EntryForm::new(&creation_fields(ct), false, &doc)
}

fn author(session: &Session) -> Author {
    Author {
        name: session.user.name.clone(),
        email: session.user.email.clone(),
    }
}

fn find_type(
    state: &AppState,
    session: &Session,
    type_id: &str,
) -> Result<ContentType, Box<Response>> {
    let contract = load_contract(state, session)?;
    contract.content_type(type_id).cloned().ok_or_else(|| {
        Box::new(error_page(
            state,
            Some(session),
            StatusCode::NOT_FOUND,
            "Page introuvable",
            "Ce type de contenu n'existe pas.",
        ))
    })
}

fn new_page(
    state: &AppState,
    session: &Session,
    ct: &ContentType,
    values: &FormValues,
    errors: &FieldErrors,
    error: Option<String>,
) -> NewPage {
    let form = empty_form(ct);
    NewPage {
        ctx: PageCtx::new(state, Some(session)),
        heading: fr::new_label(&ct.label, fr::feminine(ct)),
        action: state.url(&format!("/new/{}", ct.id)),
        fields: field_views(&form, values, errors),
        has_body: false,
        body_value: String::new(),
        readonly: false,
        error,
    }
}

pub async fn show_new(
    State(state): State<AppState>,
    Extension(session): Extension<Session>,
    Path(type_id): Path<String>,
) -> Response {
    let ct = match find_type(&state, &session, &type_id) {
        Ok(ct) => ct,
        Err(resp) => return *resp,
    };
    // Pre-fill the declared defaults (today's date, typically).
    let today = today(&state);
    let mut values = empty_form(&ct).current().clone();
    for f in creation_fields(&ct) {
        if let Some(v) = default_value(&f, &today) {
            values.fields.insert(f.id.clone(), display_default(&v));
        }
    }
    let page = new_page(&state, &session, &ct, &values, &FieldErrors::new(), None);
    render(StatusCode::OK, &page)
}

fn today(state: &AppState) -> String {
    chrono::DateTime::<chrono::Local>::from(state.clock().now())
        .format("%Y-%m-%d")
        .to_string()
}

/// How a default value is shown in the form.
fn display_default(v: &crate::content::document::YamlValue) -> String {
    use crate::content::document::YamlValue;
    match v {
        YamlValue::Str(s) | YamlValue::Text(s) | YamlValue::Date(s) => s.clone(),
        YamlValue::Int(i) => i.to_string(),
        YamlValue::Bool(true) => "on".to_string(),
        YamlValue::Bool(false) => String::new(),
        YamlValue::List(items) => items.join("\n"),
        YamlValue::Records(_) => String::new(),
    }
}

/// Value written for a default declared in the contract.
fn default_value(field: &Field, today: &str) -> Option<crate::content::document::YamlValue> {
    use crate::content::document::YamlValue;
    Some(match field.default.as_ref()? {
        FieldDefault::Today | FieldDefault::Exif => YamlValue::Date(today.to_string()),
        FieldDefault::Text(s) => match field.kind {
            FieldKind::Date => YamlValue::Date(s.clone()),
            FieldKind::Textarea => YamlValue::Text(s.clone()),
            _ => YamlValue::Str(s.clone()),
        },
        FieldDefault::Int(i) => YamlValue::Int(*i),
        FieldDefault::Bool(b) => YamlValue::Bool(*b),
        FieldDefault::List(items) => YamlValue::List(items.clone()),
    })
}

/// Text of a new entry: fields in contract order (entered values, else
/// defaults), then `draft: true`.
fn new_entry_text(ct: &ContentType, changes: &Changes, today: &str) -> Result<String, TxError> {
    use crate::content::document::YamlValue;
    let invalid = |e: crate::content::ContentError| {
        TxError::Invalid(super::problem::content_failure(
            &e,
            "Création impossible",
            "Rien n'a été publié.",
        ))
    };
    let mut doc = Document::parse("---\n---\n").map_err(invalid)?;
    for f in &ct.fields {
        let entered = changes
            .fields
            .iter()
            .find(|c| c.path == f.path)
            .and_then(|c| c.value.clone());
        // An unchecked box is not worth writing in a new entry.
        let entered = entered.filter(|v| *v != YamlValue::Bool(false));
        if let Some(value) = entered.or_else(|| default_value(f, today)) {
            doc.set(&f.path, &value).map_err(invalid)?;
        }
    }
    doc.set(&["draft"], &YamlValue::Bool(true))
        .map_err(invalid)?;
    Ok(doc.into_string())
}

pub async fn submit_new(
    State(state): State<AppState>,
    Extension(session): Extension<Session>,
    Path(type_id): Path<String>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let ct = match find_type(&state, &session, &type_id) {
        Ok(ct) => ct,
        Err(resp) => return *resp,
    };
    let form = empty_form(&ct);
    let values = form.submitted(&pairs);
    let changes = match form.validate(&values, "\n") {
        Ok(c) => c,
        Err(errors) => {
            let page = new_page(
                &state,
                &session,
                &ct,
                &values,
                &errors,
                Some("Certains champs sont à corriger.".to_string()),
            );
            return render(StatusCode::UNPROCESSABLE_ENTITY, &page);
        }
    };
    let title = values.get("title").trim().to_string();
    let base_slug = {
        let s = slugify(&title);
        if s.is_empty() {
            FALLBACK_SLUG.to_string()
        } else {
            s
        }
    };
    let today = today(&state);
    let label = ct.label.clone();
    let feminine = fr::feminine(&ct);
    let short = session.user.short_name().to_string();
    let mut created_slug = String::new();

    let result = state
        .repo()
        .transaction(&author(&session), |dir| {
            let folder = dir.join(&ct.folder);
            // The slug must be a valid entry name of the type, and free on disk.
            let slug = unique_slug(&base_slug, |s| {
                !is_entry_name(&ct, s) || std::fs::symlink_metadata(folder.join(s)).is_ok()
            });
            let entry_dir = folder.join(&slug);
            std::fs::create_dir(&entry_dir).map_err(|e| {
                TxError::Invalid(super::problem::failure(
                    super::problem::classify_io(&e),
                    &e,
                    "Rien n'a été publié.",
                ))
            })?;
            let text = new_entry_text(&ct, &changes, &today)?;
            if let Err(e) = write_atomic(&entry_dir.join(ENTRY_FILE), &text) {
                let _ = std::fs::remove_dir_all(&entry_dir);
                return Err(TxError::Invalid(super::problem::content_failure(
                    &e,
                    "Création impossible",
                    "Rien n'a été publié.",
                )));
            }
            created_slug = slug.clone();
            let shown = if title.is_empty() {
                slug.clone()
            } else {
                title.clone()
            };
            Ok(Some(Prepared {
                add: vec![PathBuf::from(&ct.folder).join(&slug).join(ENTRY_FILE)],
                remove: Vec::new(),
                message: format!(
                    "{short} : {} « {shown} »",
                    fr::new_label_lower(&label, feminine)
                ),
            }))
        })
        .await;

    match result {
        Ok(TxOutcome::Unchanged) => Redirect::to(&state.url("/")).into_response(),
        Ok(TxOutcome::Committed) => {
            tracing::info!(user = %session.user.id, r#type = %ct.id, slug = %created_slug, "entrée créée");
            Redirect::to(&state.url(&format!("/edit/{}/{created_slug}", ct.id))).into_response()
        }
        Err(e) => {
            let (status, message) = match &e {
                TxError::Conflict(m) | TxError::Invalid(m) => (StatusCode::CONFLICT, m.clone()),
                TxError::Repo(err) => {
                    tracing::error!(error = %err, "échec de la création");
                    (
                        StatusCode::BAD_GATEWAY,
                        super::problem::repo_failure(err, "Rien n'a été publié."),
                    )
                }
            };
            let page = new_page(
                &state,
                &session,
                &ct,
                &values,
                &FieldErrors::new(),
                Some(message),
            );
            render(status, &page)
        }
    }
}

#[derive(Template)]
#[template(path = "delete.html")]
struct DeletePage {
    ctx: PageCtx,
    question: String,
    action: String,
    back: String,
}

fn entry(
    state: &AppState,
    session: &Session,
    type_id: &str,
    slug: &str,
) -> Result<(Target, Loaded), Box<Response>> {
    let contract = load_contract(state, session)?;
    let target = Target::entry(&contract, state.repo().dir(), type_id, slug).ok_or_else(|| {
        Box::new(error_page(
            state,
            Some(session),
            StatusCode::NOT_FOUND,
            "Page introuvable",
            "Ce contenu n'existe pas (ou plus).",
        ))
    })?;
    let loaded = super::edit::load(state, &target).map_err(|msg| {
        Box::new(error_page(
            state,
            Some(session),
            StatusCode::CONFLICT,
            "Suppression impossible",
            &msg,
        ))
    })?;
    Ok((target, loaded))
}

/// Deleting is refused while someone else edits the entry.
fn check_lock(
    state: &AppState,
    session: &Session,
    target: &Target,
    loaded: &Loaded,
) -> Result<(), Box<Response>> {
    match state
        .locks()
        .check_write(&target.lock_key(), &session.user.id)
    {
        Ok(()) => Ok(()),
        Err(holder) => {
            let expired = state.locks().active_holder(&target.lock_key()).is_none();
            let view =
                super::edit::lock_view(target, &title_of(&loaded.doc, target), &holder, expired);
            Err(Box::new(error_page(
                state,
                Some(session),
                StatusCode::CONFLICT,
                "Suppression impossible pour l'instant",
                &view.message,
            )))
        }
    }
}

pub async fn show_delete(
    State(state): State<AppState>,
    Extension(session): Extension<Session>,
    Path((type_id, slug)): Path<(String, String)>,
) -> Response {
    let (target, loaded) = match entry(&state, &session, &type_id, &slug) {
        Ok(x) => x,
        Err(resp) => return *resp,
    };
    if let Err(resp) = check_lock(&state, &session, &target, &loaded) {
        return *resp;
    }
    let Target::Entry { ct, .. } = &target else {
        return error_page(
            &state,
            Some(&session),
            StatusCode::NOT_FOUND,
            "Page introuvable",
            "",
        );
    };
    let title = title_of(&loaded.doc, &target);
    let what = if ct.photos { " et ses photos" } else { "" };
    let page = DeletePage {
        ctx: PageCtx::new(&state, Some(&session)),
        question: format!(
            "Supprimer définitivement {} « {title} »{what} ?",
            fr::definite(&ct.label, fr::feminine(ct))
        ),
        action: state.url(&format!("/delete/{}/{slug}", ct.id)),
        back: state.url(&target.path()),
    };
    render(StatusCode::OK, &page)
}

pub async fn submit_delete(
    State(state): State<AppState>,
    Extension(session): Extension<Session>,
    Path((type_id, slug)): Path<(String, String)>,
) -> Response {
    let (target, loaded) = match entry(&state, &session, &type_id, &slug) {
        Ok(x) => x,
        Err(resp) => return *resp,
    };
    if let Err(resp) = check_lock(&state, &session, &target, &loaded) {
        return *resp;
    }
    let Target::Entry { ct, slug } = &target else {
        return error_page(
            &state,
            Some(&session),
            StatusCode::NOT_FOUND,
            "Page introuvable",
            "",
        );
    };
    let title = title_of(&loaded.doc, &target);
    let short = session.user.short_name().to_string();
    let rel = PathBuf::from(&ct.folder).join(slug);
    let site = state.repo().dir().to_path_buf();

    let result = state
        .repo()
        .transaction(&author(&session), |dir| {
            // Checked again after the pull, and never outside the type folder.
            let entry_dir = dir.join(&rel);
            let inside = match (
                std::fs::canonicalize(&entry_dir),
                std::fs::canonicalize(site.join(&ct.folder)),
            ) {
                (Ok(e), Ok(f)) => e.parent() == Some(f.as_path()),
                _ => false,
            };
            if !inside || !is_entry_name(ct, slug) || !entry_dir.join(ENTRY_FILE).is_file() {
                return Err(TxError::Conflict(
                    "Ce contenu n'existe plus : il a peut-être déjà été supprimé.".to_string(),
                ));
            }
            Ok(Some(Prepared {
                add: Vec::new(),
                remove: vec![rel.clone()],
                message: format!(
                    "{short} : suppression {} « {title} »",
                    fr::of_definite(&ct.label, fr::feminine(ct))
                ),
            }))
        })
        .await;

    match result {
        Ok(_) => {
            state.locks().forget(&target.lock_key());
            state.pending().clear_entry(&ct.id, slug);
            tracing::info!(user = %session.user.id, r#type = %ct.id, %slug, "entrée supprimée");
            Redirect::to(&state.url("/?ok=deleted")).into_response()
        }
        Err(e) => {
            let (status, message) = match &e {
                TxError::Repo(err) => (
                    StatusCode::BAD_GATEWAY,
                    super::problem::repo_failure(err, "Rien n'a été supprimé sur le site."),
                ),
                other => (
                    StatusCode::CONFLICT,
                    format!("{other} Rien n'a été supprimé sur le site."),
                ),
            };
            error_page(
                &state,
                Some(&session),
                status,
                "Suppression impossible",
                &message,
            )
        }
    }
}

#[derive(Template)]
#[template(path = "single_create.html")]
struct SingleCreatePage {
    ctx: PageCtx,
    label: String,
    file: String,
    action: String,
}

/// Page shown for a single page whose file does not exist yet.
pub fn single_missing(state: &AppState, session: &Session, target: &Target) -> Response {
    let Target::Single { single } = target else {
        return error_page(
            state,
            Some(session),
            StatusCode::NOT_FOUND,
            "Page introuvable",
            "",
        );
    };
    render(
        StatusCode::OK,
        &SingleCreatePage {
            ctx: PageCtx::new(state, Some(session)),
            label: single.label.clone(),
            file: single.file.clone(),
            action: state.url(&format!("/single/{}/create", single.id)),
        },
    )
}

/// Text of a new single page: declared defaults, the label as title if the
/// page has a `title` field without default. Never a draft: in Hugo, a
/// draft `content/_index.md` removes the home page from the site.
fn new_single_text(fields: &[Field], label: &str, today: &str) -> Result<String, TxError> {
    use crate::content::document::YamlValue;
    let invalid =
        |e: crate::content::ContentError| TxError::Invalid(format!("Création impossible : {e}."));
    let mut doc = Document::parse("---\n---\n").map_err(invalid)?;
    for f in fields {
        let value = default_value(f, today)
            .or_else(|| (f.id == "title").then(|| YamlValue::Str(label.to_string())));
        if let Some(value) = value {
            doc.set(&f.path, &value).map_err(invalid)?;
        }
    }
    Ok(doc.into_string())
}

pub async fn create_single(
    State(state): State<AppState>,
    Extension(session): Extension<Session>,
    Path(id): Path<String>,
) -> Response {
    let contract = match load_contract(&state, &session) {
        Ok(c) => c,
        Err(resp) => return *resp,
    };
    let Some(single) = contract.single(&id).cloned() else {
        return error_page(
            &state,
            Some(&session),
            StatusCode::NOT_FOUND,
            "Page introuvable",
            "Cette page n'existe pas.",
        );
    };
    let today = today(&state);
    let short = session.user.short_name().to_string();
    let rel = PathBuf::from(&single.file);
    let site = state.repo().dir().to_path_buf();

    let result = state
        .repo()
        .transaction(&author(&session), |dir| {
            let path = dir.join(&rel);
            if path.exists() {
                // Created meanwhile (elsewhere, or a double click): just open it.
                return Ok(None);
            }
            // The contract guarantees a relative path inside the site; check
            // again that its folder exists and does not lead outside.
            let parent_ok = path.parent().is_some_and(|p| {
                match (std::fs::canonicalize(p), std::fs::canonicalize(&site)) {
                    (Ok(p), Ok(s)) => p.starts_with(s),
                    _ => false,
                }
            });
            if !parent_ok {
                return Err(TxError::Invalid(format!(
                    "Le dossier de « {} » n'existe pas dans le site.",
                    single.file
                )));
            }
            let text = new_single_text(&single.fields, &single.label, &today)?;
            write_atomic(&path, &text).map_err(|e| {
                TxError::Invalid(super::problem::content_failure(
                    &e,
                    "Création impossible",
                    "Rien n'a été publié.",
                ))
            })?;
            Ok(Some(Prepared {
                add: vec![rel.clone()],
                remove: Vec::new(),
                message: format!("{short} : création de la page « {} »", single.label),
            }))
        })
        .await;

    match result {
        Ok(_) => {
            tracing::info!(user = %session.user.id, single = %single.id, "page unique créée");
            Redirect::to(&state.url(&format!("/single/{}", single.id))).into_response()
        }
        Err(e) => {
            let (status, message) = match &e {
                TxError::Repo(err) => (
                    StatusCode::BAD_GATEWAY,
                    super::problem::repo_failure(err, "Rien n'a été publié."),
                ),
                other => (
                    StatusCode::CONFLICT,
                    format!("{other} Rien n'a été publié."),
                ),
            };
            error_page(
                &state,
                Some(&session),
                status,
                "Création impossible",
                &message,
            )
        }
    }
}
