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
use crate::content::form::{EntryForm, FieldErrors, FormValues, apply, fingerprint};
use crate::content::write::write_atomic;
use crate::locks::{Holder, LockState};
use crate::repo::{Author, CONFLICT_MESSAGE, Prepared, TxError, TxOutcome};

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
    pub lock: Option<LockView>,
    pub photos: Option<PhotoSection>,
}

/// A photo in the photo manager.
pub struct PhotoView {
    pub src: String,
    pub thumb: String,
    pub title: String,
    pub caption: String,
    /// Uploaded, not yet saved.
    pub pending: bool,
    pub cover: bool,
}

/// Photo manager of an entry whose type has `photos = true`.
pub struct PhotoSection {
    /// Published photos, in order, then pending ones.
    pub items: Vec<PhotoView>,
    /// Images of the folder that are not in `photos` (not published).
    pub unlisted: Vec<PhotoView>,
    /// Upload URL for the plain form (CSRF token in the query string).
    pub upload_action: String,
    /// Same, for the script (token sent in a header).
    pub upload_url: String,
    /// Why the list cannot be managed here, if it cannot.
    pub problem: Option<String>,
}

/// Messages shown above the form.
#[derive(Default)]
pub struct Notices {
    pub notice: Option<String>,
    pub error: Option<String>,
}

/// Lock banner shown when someone else is editing.
pub struct LockView {
    pub message: String,
    pub can_take: bool,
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
    pub lock: Option<LockView>,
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
        lock: page.lock,
        photos: photo_section(state, session, target, loaded),
    }
}

/// Builds the photo manager, for entries of a type with photos.
fn photo_section(
    state: &AppState,
    session: &Session,
    target: &Target,
    loaded: &Loaded,
) -> Option<PhotoSection> {
    let Target::Entry { ct, slug } = target else {
        return None;
    };
    if !ct.photos {
        return None;
    }
    let key = super::photos::pending_key(target, session)?;
    let dir = state.repo().dir().join(&ct.folder).join(slug);
    let cover = crate::content::photos::read_cover(&loaded.doc);
    let base = state.url(&format!("/photos/{}/{slug}", ct.id));
    let mut section = PhotoSection {
        items: Vec::new(),
        unlisted: Vec::new(),
        upload_action: format!("{base}?csrf={}", session.csrf),
        upload_url: base,
        problem: None,
    };
    let listed = match crate::content::photos::read(&loaded.doc) {
        Ok(list) => list,
        Err(reason) => {
            section.problem = Some(format!(
                "La liste des photos de cette entrée ne peut pas être gérée ici ({reason}). Elle est conservée telle quelle."
            ));
            Vec::new()
        }
    };
    for p in &listed {
        section.items.push(PhotoView {
            thumb: super::photos::thumb_url(state, target, &p.src, false, 320),
            cover: cover.as_deref() == Some(p.src.as_str()),
            src: p.src.clone(),
            title: p.title.clone(),
            caption: p.caption.clone(),
            pending: false,
        });
    }
    for name in state.pending().list(&key) {
        section.items.push(PhotoView {
            thumb: super::photos::thumb_url(state, target, &name, true, 320),
            cover: false,
            src: name,
            title: String::new(),
            caption: String::new(),
            pending: true,
        });
    }
    if section.problem.is_none() {
        for name in super::photos::folder_images(&dir) {
            if !listed.iter().any(|p| p.src == name) {
                section.unlisted.push(PhotoView {
                    thumb: super::photos::thumb_url(state, target, &name, false, 320),
                    cover: cover.as_deref() == Some(name.as_str()),
                    src: name,
                    title: String::new(),
                    caption: String::new(),
                    pending: false,
                });
            }
        }
    }
    Some(section)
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
        Ok(target) => {
            if !state.repo().dir().join(target.rel_path()).exists() {
                return super::create::single_missing(&state, &session, &target);
            }
            show(&state, &session, &target)
        }
        Err(resp) => *resp,
    }
}

fn show(state: &AppState, session: &Session, target: &Target) -> Response {
    let loaded = match load(state, target) {
        Ok(l) => l,
        Err(msg) => return cannot_edit(state, session, &msg),
    };
    let user = &session.user;
    let lock = match state
        .locks()
        .acquire(&target.lock_key(), &user.id, &user.name)
    {
        LockState::Acquired => None,
        LockState::HeldByOther { holder, expired } => Some(lock_view(
            target,
            &title_of(&loaded.doc, target),
            &holder,
            expired,
        )),
    };
    let readonly = lock.is_some();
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
            readonly,
            lock,
        },
    );
    render(StatusCode::OK, &page)
}

/// « 14 h 32 », in the server's local time.
fn local_time(t: std::time::SystemTime) -> String {
    chrono::DateTime::<chrono::Local>::from(t)
        .format("%H h %M")
        .to_string()
}

/// Banner describing someone else's lock.
pub fn lock_view(target: &Target, title: &str, holder: &Holder, expired: bool) -> LockView {
    let what = target.describe(title);
    let since = local_time(holder.since);
    if expired {
        LockView {
            message: format!(
                "{} modifiait {what} depuis {since}, mais n'a rien fait depuis plus de 15 minutes. Vous pouvez reprendre la main : ses modifications non enregistrées seront perdues.",
                holder.user_name
            ),
            can_take: true,
        }
    } else {
        LockView {
            message: format!(
                "{} modifie {what} depuis {since}. Vous pouvez consulter, mais pas modifier, tant qu'elle ou il n'a pas terminé.",
                holder.user_name
            ),
            can_take: false,
        }
    }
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
    let key = target.lock_key();
    let user = &session.user;
    match action {
        "cancel" => {
            state.locks().release(&key, &user.id);
            if let Some(k) = super::photos::pending_key(target, session) {
                state.pending().clear(&k);
            }
            return Redirect::to(&state.url("/?ok=cancelled")).into_response();
        }
        "takeover" => {
            if state.locks().take_over(&key, &user.id, &user.name).is_ok() {
                tracing::info!(user = %user.id, target = %target.path(), "verrou repris");
                return Redirect::to(&state.url(&target.path())).into_response();
            }
            return show(state, session, target);
        }
        _ => {}
    }
    if let Err(holder) = state.locks().check_write(&key, &user.id) {
        return locked(state, session, target, &pairs, &holder);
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
                    lock: None,
                },
            );
            render(StatusCode::UNPROCESSABLE_ENTITY, &page)
        }
        Ok(_) => {
            save(
                state,
                session,
                target,
                &pairs,
                base_hash,
                action == "publish",
            )
            .await
        }
    }
}

/// Writes, commits and pushes a validated submission.
async fn save(
    state: &AppState,
    session: &Session,
    target: &Target,
    pairs: &[(String, String)],
    base_hash: String,
    publish: bool,
) -> Response {
    let author = Author {
        name: session.user.name.clone(),
        email: session.user.email.clone(),
    };
    let rel = target.rel_path();
    let fields = target.fields().to_vec();
    let has_body = target.has_body();
    let short = session.user.short_name().to_string();
    let mut still_draft = false;
    let pending_key = super::photos::pending_key(target, session);
    let pending: Vec<(String, std::path::PathBuf)> = pending_key
        .as_ref()
        .map(|k| {
            state
                .pending()
                .list(k)
                .into_iter()
                .filter_map(|n| state.pending().path(k, &n).map(|p| (n, p)))
                .collect()
        })
        .unwrap_or_default();

    let result = state
        .repo()
        .transaction(&author, |dir| {
            let path = dir.join(&rel);
            let raw = std::fs::read_to_string(&path).map_err(|_| {
                TxError::Conflict(
                    "Ce contenu a été supprimé ou déplacé ailleurs entre-temps. Votre saisie est conservée ci-dessous.".to_string(),
                )
            })?;
            if fingerprint(&raw) != base_hash {
                return Err(TxError::Conflict(CONFLICT_MESSAGE.to_string()));
            }
            let mut doc = Document::parse(raw.clone()).map_err(|e| TxError::Invalid(e.to_string()))?;
            let form = EntryForm::new(&fields, has_body, &doc);
            let values = form.submitted(pairs);
            let changes = form
                .validate(&values, doc.line_ending())
                .map_err(|_| TxError::Invalid("Certains champs sont à corriger.".to_string()))?;
            let invalid = |e: crate::content::ContentError| {
                TxError::Invalid(format!("Enregistrement impossible : {e}."))
            };
            apply(&mut doc, &changes).map_err(invalid)?;
            let was_draft = doc.summary().draft;
            if publish && was_draft {
                // Hugo's default is "not a draft": the key is removed rather
                // than set to false.
                doc.remove(&["draft"]).map_err(invalid)?;
            }
            // Pending photos join the entry folder and the end of the list.
            let mut added = Vec::new();
            if !pending.is_empty() {
                let entry_folder = path.parent().map(std::path::Path::to_path_buf).unwrap_or_default();
                let mut list = crate::content::photos::read(&doc).map_err(|reason| {
                    TxError::Invalid(format!(
                        "Les photos n'ont pas pu être ajoutées : la liste des photos de cette entrée est mal formée ({reason})."
                    ))
                })?;
                let cover = crate::content::photos::read_cover(&doc);
                for (name, source) in &pending {
                    let final_name = crate::images::unique_name(name, |n| {
                        entry_folder.join(n).exists() || list.iter().any(|p| p.src == n)
                    });
                    let bytes = std::fs::read(source).map_err(|e| {
                        TxError::Invalid(format!("Photo en attente illisible ({e})."))
                    })?;
                    crate::content::write::write_bytes_atomic(&entry_folder.join(&final_name), &bytes)
                        .map_err(invalid)?;
                    added.push(rel.with_file_name(&final_name));
                    list.push(crate::content::photos::Photo::new(final_name));
                }
                crate::content::photos::write(&mut doc, &list, cover.as_deref()).map_err(invalid)?;
            }
            still_draft = doc.summary().draft;
            if doc.as_str() == raw && added.is_empty() {
                return Ok(None);
            }
            write_atomic(&path, doc.as_str()).map_err(invalid)?;
            let what = if publish && was_draft {
                "publication"
            } else {
                "modification"
            };
            let title = title_of(&doc, target);
            let photos_note = match added.len() {
                0 => String::new(),
                1 => " (1 photo ajoutée)".to_string(),
                n => format!(" ({n} photos ajoutées)"),
            };
            let mut add = vec![rel.clone()];
            add.extend(added);
            Ok(Some(Prepared {
                add,
                remove: Vec::new(),
                message: format!("{short} : {what} {}{photos_note}", target.describe_of(&title)),
            }))
        })
        .await;

    match result {
        Ok(TxOutcome::Unchanged) => {
            state.locks().release(&target.lock_key(), &session.user.id);
            Redirect::to(&state.url("/?ok=unchanged")).into_response()
        }
        Ok(TxOutcome::Committed) => {
            state.locks().release(&target.lock_key(), &session.user.id);
            if let Some(k) = &pending_key {
                state.pending().clear(k);
            }
            tracing::info!(user = %session.user.id, target = %target.path(), publish, "contenu enregistré");
            let code = if publish {
                "published"
            } else if still_draft {
                "draft"
            } else {
                "saved"
            };
            Redirect::to(&state.url(&format!("/?ok={code}"))).into_response()
        }
        Err(e) => {
            let (status, message) = match &e {
                TxError::Conflict(m) => (StatusCode::CONFLICT, m.clone()),
                TxError::Invalid(m) => (StatusCode::UNPROCESSABLE_ENTITY, m.clone()),
                TxError::Repo(err) => {
                    tracing::error!(error = %err, target = %target.path(), "échec de l'enregistrement");
                    (
                        StatusCode::BAD_GATEWAY,
                        format!(
                            "L'enregistrement a échoué ({err}). Rien n'a été publié ; votre saisie est conservée ci-dessous. Réessayez dans un instant."
                        ),
                    )
                }
            };
            redisplay(state, session, target, pairs, status, message)
        }
    }
}

/// Shows the form again with the submitted values and an error message.
fn redisplay(
    state: &AppState,
    session: &Session,
    target: &Target,
    pairs: &[(String, String)],
    status: StatusCode,
    message: String,
) -> Response {
    redisplay_with(
        state,
        session,
        target,
        pairs,
        status,
        Notices {
            notice: None,
            error: Some(message),
        },
    )
}

/// Shows the form again with the submitted values and messages.
pub fn redisplay_with(
    state: &AppState,
    session: &Session,
    target: &Target,
    pairs: &[(String, String)],
    status: StatusCode,
    notices: Notices,
) -> Response {
    let message = notices.error.clone().unwrap_or_default();
    let loaded = match load(state, target) {
        Ok(l) => l,
        Err(msg) => return cannot_edit(state, session, &format!("{message} {msg}")),
    };
    let values = loaded.form.submitted(pairs);
    let page = edit_page(
        state,
        session,
        target,
        &loaded,
        PageState {
            values: &values,
            errors: &FieldErrors::new(),
            base_hash: field(pairs, "base").to_string(),
            notice: notices.notice,
            error: notices.error,
            readonly: false,
            lock: None,
        },
    );
    render(status, &page)
}

/// Refuses a write because someone else holds the lock; shows the input
/// (read-only, still selectable) so that nothing typed is lost.
fn locked(
    state: &AppState,
    session: &Session,
    target: &Target,
    pairs: &[(String, String)],
    holder: &Holder,
) -> Response {
    let loaded = match load(state, target) {
        Ok(l) => l,
        Err(msg) => return cannot_edit(state, session, &msg),
    };
    let expired = state.locks().active_holder(&target.lock_key()).is_none();
    let values = loaded.form.submitted(pairs);
    let title = title_of(&loaded.doc, target);
    let page = edit_page(
        state,
        session,
        target,
        &loaded,
        PageState {
            values: &values,
            errors: &FieldErrors::new(),
            base_hash: field(pairs, "base").to_string(),
            notice: None,
            error: Some(
                "Vos modifications n'ont pas été enregistrées. Elles sont affichées ci-dessous : copiez ce que vous voulez garder."
                    .to_string(),
            ),
            readonly: true,
            lock: Some(lock_view(target, &title, holder, expired)),
        },
    );
    render(StatusCode::CONFLICT, &page)
}
