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
    /// HTML id of the date field the script may fill from the photos'
    /// shooting date (draft entries whose field defaults to `exif`).
    pub exif_field: Option<String>,
    /// Where the form is sent to build its preview.
    pub preview_action: String,
    /// A photo the user asked to remove, which the text also shows: the
    /// removal waits for a confirmation.
    pub confirm_remove: Option<String>,
    /// The theme's photo and gallery shortcodes, as JSON, for the text
    /// editor's blocks (`data-shortcodes` on the form).
    pub shortcodes_json: String,
    /// This entry's history (step 6.1) and the link's text.
    pub history_href: String,
    pub history_label: String,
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
    /// Current cover (hidden field `ph.cover`).
    pub cover: String,
    /// The entry has no `photos` list yet: what is shown is what the theme
    /// publishes in that case (every image of the folder, by file name).
    pub implicit: bool,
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
    /// Photo manager state to show instead of the document's (after an
    /// action or a refused save).
    pub photos: Option<crate::content::photos::PhotoForm>,
    pub values: &'a FormValues,
    pub errors: &'a FieldErrors,
    pub base_hash: String,
    pub notice: Option<String>,
    pub error: Option<String>,
    pub readonly: bool,
    pub confirm_remove: Option<String>,
}

pub fn edit_page(
    state: &AppState,
    session: &Session,
    target: &Target,
    loaded: &Loaded,
    page: PageState<'_>,
) -> EditPage {
    let title = title_of(&loaded.doc, target);
    let mut values = page.values.clone();
    let proposal = if page.readonly {
        None
    } else {
        propose_exif_date(state, session, target, loaded, &mut values)
    };
    let mut fields = field_views(&loaded.form, &values, page.errors);
    let exif_field =
        exif_date_field(target, loaded).map(|f| format!("f-{}", f.id.replace('.', "-")));
    if let Some((id, date)) = &proposal {
        if let Some(view) = fields.iter_mut().find(|v| &v.html_id == id) {
            view.hint = Some(format!(
                "Date proposée d'après vos photos : prise de vue la plus ancienne, le {}. Modifiez-la si besoin.",
                super::fr::human_date(date)
            ));
        }
    }
    EditPage {
        ctx: PageCtx::new(state, Some(session)),
        heading: title,
        action: state.url(&target.path()),
        preview_action: state.url(&target.preview_path()),
        confirm_remove: page.confirm_remove,
        shortcodes_json: crate::contract::load(state.repo().dir())
            .map(|l| shortcodes_json(&l.contract.shortcodes))
            .unwrap_or_else(|_| "[]".to_string()),
        base_hash: page.base_hash,
        draft: loaded.doc.summary().draft,
        history_href: match target {
            Target::Entry { ct, slug } => state.url(&format!("/history?entry={}/{slug}", ct.id)),
            Target::Single { single } => state.url(&format!("/history?single={}", single.id)),
        },
        history_label: match target {
            Target::Entry { ct, .. } => format!(
                "Historique {}",
                super::fr::of_definite(&ct.label, super::fr::feminine(ct))
            ),
            Target::Single { single } => format!("Historique : {}", single.label),
        },
        delete_href: match target {
            Target::Entry { ct, slug } => Some(state.url(&format!("/delete/{}/{slug}", ct.id))),
            Target::Single { .. } => None,
        },
        fields,
        has_body: loaded.form.has_body(),
        body_value: values.body.clone(),
        exif_field,
        readonly: page.readonly,
        notice: page.notice,
        error: page.error,
        lock: page.lock,
        photos: photo_section(state, session, target, loaded, page.photos),
    }
}

/// Shortcode declarations as the editor reads them:
/// `[{"id","label","kind","src","inner","insert","caption","params":[{"id","label","options":[{"value","label"}]}]}]`.
pub fn shortcodes_json(decls: &[crate::contract::ShortcodeDecl]) -> String {
    use super::photos::json_str;
    let opt = |v: &Option<String>| v.as_deref().map(json_str).unwrap_or_else(|| "null".into());
    let items: Vec<String> = decls
        .iter()
        .map(|d| {
            let params: Vec<String> = d
                .params
                .iter()
                .map(|p| {
                    let options: Vec<String> = p
                        .options
                        .iter()
                        .map(|o| format!("{{\"value\":{},\"label\":{}}}", json_str(&o.value), json_str(&o.label)))
                        .collect();
                    format!(
                        "{{\"id\":{},\"label\":{},\"options\":[{}]}}",
                        json_str(&p.id),
                        json_str(&p.label),
                        options.join(",")
                    )
                })
                .collect();
            let kind = match d.kind {
                crate::contract::ShortcodeKind::Photo => "photo",
                crate::contract::ShortcodeKind::Gallery => "gallery",
            };
            format!(
                "{{\"id\":{},\"label\":{},\"kind\":\"{kind}\",\"src\":{},\"inner\":{},\"insert\":{},\"caption\":{},\"params\":[{}]}}",
                json_str(&d.id),
                json_str(&d.label),
                opt(&d.src),
                d.inner,
                d.insert,
                opt(&d.caption),
                params.join(",")
            )
        })
        .collect();
    format!("[{}]", items.join(","))
}

/// Builds the photo manager, for entries of a type with photos.
fn photo_section(
    state: &AppState,
    session: &Session,
    target: &Target,
    loaded: &Loaded,
    form: Option<crate::content::photos::PhotoForm>,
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
        cover: String::new(),
        implicit: false,
    };
    let listed = match crate::content::photos::effective(&loaded.doc, &dir) {
        Ok(e) => {
            section.implicit = !e.explicit;
            e.list
        }
        Err(reason) => {
            section.problem = Some(format!(
                "La liste des photos de cette entrée ne peut pas être gérée ici ({reason}). Elle est conservée telle quelle."
            ));
            Vec::new()
        }
    };
    let form = form.unwrap_or_else(|| {
        crate::content::photos::PhotoForm::from_doc(&listed, cover, &state.pending().list(&key))
    });
    for p in &form.items {
        section.items.push(PhotoView {
            thumb: super::photos::thumb_url(state, target, &p.src, p.pending, 320),
            cover: form.cover.as_deref() == Some(p.src.as_str()),
            src: p.src.clone(),
            title: p.title.clone(),
            caption: p.caption.clone(),
            pending: p.pending,
        });
    }
    section.cover = form.cover.clone().unwrap_or_default();
    if section.problem.is_none() {
        for name in super::photos::folder_images(&dir) {
            if !form.items.iter().any(|p| !p.pending && p.src == name) {
                section.unlisted.push(PhotoView {
                    thumb: super::photos::thumb_url(state, target, &name, false, 320),
                    cover: form.cover.as_deref() == Some(name.as_str()),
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
pub(super) fn entry_target(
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
pub(super) fn single_target(
    state: &AppState,
    session: &Session,
    id: &str,
) -> Result<Target, Box<Response>> {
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
            photos: None,
            confirm_remove: None,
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
    if let Some(photo_action) = crate::content::photos::PhotoAction::parse(action) {
        return photo_action_page(state, session, target, &pairs, &photo_action);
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
                    photos: submitted_photos(state, session, target, &pairs),
                    confirm_remove: None,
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

/// Everything needed to write a submission into a working copy: owned, so
/// that the same step can run in a save transaction or in a preview copy.
#[derive(Clone)]
pub struct Submission {
    pub target: Target,
    pub pairs: Vec<(String, String)>,
    pub base_hash: String,
    pub publish: bool,
    /// Author's short name, for the commit message.
    pub short: String,
    /// The entry has a photo manager.
    pub photo_entry: bool,
    pub photo_form: Option<crate::content::photos::PhotoForm>,
    /// Pending photos: name and path of the processed file.
    pub pending: Vec<(String, std::path::PathBuf)>,
}

/// What [`write_submission`] wrote.
pub struct Written {
    pub prepared: Prepared,
    pub still_draft: bool,
}

impl Submission {
    pub fn new(
        state: &AppState,
        session: &Session,
        target: &Target,
        pairs: &[(String, String)],
        base_hash: String,
        publish: bool,
    ) -> Submission {
        let pending_key = super::photos::pending_key(target, session);
        let pending = pending_key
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
        Submission {
            target: target.clone(),
            pairs: pairs.to_vec(),
            base_hash,
            publish,
            short: session.user.short_name().to_string(),
            photo_entry: pending_key.is_some(),
            photo_form: submitted_photos(state, session, target, pairs),
            pending,
        }
    }
}

/// Writes a validated submission into the working copy `dir`: the entry's
/// file and its photos (pending ones copied in, removed ones listed for
/// deletion). `None` if nothing changes. Used by the save transaction and,
/// on a copy, by the preview: what is previewed is what would be published.
pub fn write_submission(
    dir: &std::path::Path,
    sub: &Submission,
) -> Result<Option<Written>, TxError> {
    let target = &sub.target;
    let rel = target.rel_path();
    let fields = target.fields();
    let has_body = target.has_body();
    let pairs = sub.pairs.as_slice();
    let base_hash = &sub.base_hash;
    let publish = sub.publish;
    let photo_entry = sub.photo_entry;
    let photo_form = &sub.photo_form;
    let pending = &sub.pending;
    let short = &sub.short;
    let path = dir.join(&rel);
    let raw = std::fs::read_to_string(&path).map_err(|_| {
        TxError::Conflict(
            "Ce contenu a été supprimé ou déplacé ailleurs entre-temps. Votre saisie est conservée ci-dessous.".to_string(),
        )
    })?;
    if fingerprint(&raw) != *base_hash {
        return Err(TxError::Conflict(CONFLICT_MESSAGE.to_string()));
    }
    let mut doc = Document::parse(raw.clone()).map_err(|e| TxError::Invalid(e.to_string()))?;
    let form = EntryForm::new(fields, has_body, &doc);
    let values = form.submitted(pairs);
    let changes = form
        .validate(&values, doc.line_ending())
        .map_err(|_| TxError::Invalid("Certains champs sont à corriger.".to_string()))?;
    let invalid = |e: crate::content::ContentError| {
        TxError::Invalid(super::problem::content_failure(
            &e,
            "Enregistrement impossible",
            "Rien n'a été publié ; votre saisie est conservée ci-dessous.",
        ))
    };
    apply(&mut doc, &changes).map_err(invalid)?;
    let was_draft = doc.summary().draft;
    if publish && was_draft {
        // Hugo's default is "not a draft": the key is removed rather
        // than set to false.
        doc.remove(&["draft"]).map_err(invalid)?;
    }
    // Photos: the manager's state if the form carried it, otherwise
    // pending photos are appended to the list.
    let mut added = Vec::new();
    let mut removed = Vec::new();
    if photo_entry && (photo_form.is_some() || !pending.is_empty()) {
        let entry_folder = path
            .parent()
            .map(std::path::Path::to_path_buf)
            .unwrap_or_default();
        let effective = crate::content::photos::effective(&doc, &entry_folder).map_err(|reason| {
            TxError::Invalid(format!(
                "Les photos n'ont pas pu être enregistrées : la liste des photos de cette entrée est mal formée ({reason})."
            ))
        })?;
        let current = effective.list.clone();
        let form = photo_form.clone().unwrap_or_else(|| {
            let names: Vec<String> = pending.iter().map(|(n, _)| n.clone()).collect();
            crate::content::photos::PhotoForm::from_doc(
                &current,
                crate::content::photos::read_cover(&doc),
                &names,
            )
        });
        let mut renames: Vec<(String, String)> = Vec::new();
        for item in &form.items {
            if item.pending {
                let Some((_, source)) = pending.iter().find(|(n, _)| *n == item.src) else {
                    return Err(TxError::Invalid(format!(
                        "La photo « {} » n'est plus en attente : envoyez-la de nouveau.",
                        item.src
                    )));
                };
                let final_name = crate::images::unique_name(&item.src, |n| {
                    entry_folder.join(n).exists()
                        || renames.iter().any(|(_, f)| f == n)
                        || form.items.iter().any(|i| !i.pending && i.src == n)
                });
                let bytes = std::fs::read(source)
                    .map_err(|e| TxError::Invalid(format!("Photo en attente illisible ({e}).")))?;
                crate::content::write::write_bytes_atomic(&entry_folder.join(&final_name), &bytes)
                    .map_err(invalid)?;
                added.push(rel.with_file_name(&final_name));
                renames.push((item.src.clone(), final_name));
            } else if !entry_folder.join(&item.src).is_file() {
                return Err(TxError::Invalid(format!(
                    "La photo « {} » n'existe plus dans le dossier : rechargez la page.",
                    item.src
                )));
            }
        }
        // Photos taken out of the list: their file is deleted.
        for p in &current {
            let kept = form.items.iter().any(|i| !i.pending && i.src == p.src);
            if !kept && entry_folder.join(&p.src).is_file() {
                removed.push(rel.with_file_name(&p.src));
            }
        }
        let rename = |n: &str| {
            renames
                .iter()
                .find(|(a, _)| a == n)
                .map(|(_, b)| b.clone())
                .unwrap_or_else(|| n.to_string())
        };
        let list = form.to_photos(&current, &rename);
        let cover = form.cover.as_deref().map(rename);
        // An entry without `photos` gets one only if the photos really
        // changed: otherwise the theme keeps showing the folder as is.
        let unchanged = !effective.explicit
            && list == current
            && cover == crate::content::photos::read_cover(&doc);
        if !unchanged {
            crate::content::photos::write(&mut doc, &list, cover.as_deref()).map_err(invalid)?;
        }
    }
    let still_draft = doc.summary().draft;
    if doc.as_str() == raw && added.is_empty() && removed.is_empty() {
        return Ok(None);
    }
    write_atomic(&path, doc.as_str()).map_err(invalid)?;
    let what = if publish && was_draft {
        "publication"
    } else {
        "modification"
    };
    let title = title_of(&doc, target);
    let mut notes = Vec::new();
    match added.len() {
        0 => {}
        1 => notes.push("1 photo ajoutée".to_string()),
        n => notes.push(format!("{n} photos ajoutées")),
    }
    match removed.len() {
        0 => {}
        1 => notes.push("1 photo retirée".to_string()),
        n => notes.push(format!("{n} photos retirées")),
    }
    let photos_note = if notes.is_empty() {
        String::new()
    } else {
        format!(" ({})", notes.join(", "))
    };
    let mut add = vec![rel.clone()];
    add.extend(added);
    Ok(Some(Written {
        prepared: Prepared {
            add,
            remove: removed,
            message: format!(
                "{short} : {what} {}{photos_note}",
                target.describe_of(&title)
            ),
        },
        still_draft,
    }))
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
    let pending_key = super::photos::pending_key(target, session);
    let sub = Submission::new(state, session, target, pairs, base_hash, publish);
    let mut still_draft = false;
    let result = state
        .repo()
        .transaction(&author, |dir| {
            Ok(write_submission(dir, &sub)?.map(|w| {
                still_draft = w.still_draft;
                w.prepared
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
            let mut url = format!("/?ok={code}");
            let missing = missing_photos(state, target);
            if !missing.is_empty() {
                let q = url::form_urlencoded::Serializer::new(String::new())
                    .append_pair("missing", &missing.join(", "))
                    .finish();
                url.push('&');
                url.push_str(&q);
            }
            Redirect::to(&state.url(&url)).into_response()
        }
        Err(e) => {
            let (status, message) = match &e {
                TxError::Conflict(m) => (StatusCode::CONFLICT, m.clone()),
                TxError::Invalid(m) => (StatusCode::UNPROCESSABLE_ENTITY, m.clone()),
                TxError::Repo(err) => {
                    tracing::error!(error = %err, target = %target.path(), "échec de l'enregistrement");
                    (
                        StatusCode::BAD_GATEWAY,
                        super::problem::repo_failure(
                            err,
                            "Rien n'a été publié ; votre saisie est conservée ci-dessous.",
                        ),
                    )
                }
            };
            redisplay(state, session, target, pairs, status, message)
        }
    }
}

/// Photos cited by the blocks of the saved text that are not in the
/// entry's folder: Hugo will not find them (only a page bundle, `index.md`
/// or `_index.md`, has files of its own).
fn missing_photos(state: &AppState, target: &Target) -> Vec<String> {
    let Ok(contract) = crate::contract::load(state.repo().dir()) else {
        return Vec::new();
    };
    let path = state.repo().dir().join(target.rel_path());
    let Some(doc) = std::fs::read_to_string(&path)
        .ok()
        .and_then(|raw| Document::parse(raw).ok())
    else {
        return Vec::new();
    };
    let bundle = path
        .file_name()
        .is_some_and(|n| n == "index.md" || n == "_index.md");
    let folder = path.parent().map(std::path::Path::to_path_buf);
    crate::content::shortcodes::cited_files(doc.body(), &contract.contract.shortcodes)
        .into_iter()
        .filter(|f| {
            !bundle
                || !crate::content::photos::is_safe_src(f)
                || !folder.as_ref().is_some_and(|d| d.join(f).is_file())
        })
        .collect()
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
            photos: submitted_photos(state, session, target, pairs),
            confirm_remove: None,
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
            photos: submitted_photos(state, session, target, pairs),
            confirm_remove: None,
        },
    );
    render(StatusCode::CONFLICT, &page)
}

/// Applies a photo manager action (move, cover, remove, add) and shows the
/// form again, with everything typed so far. Nothing is saved.
fn photo_action_page(
    state: &AppState,
    session: &Session,
    target: &Target,
    pairs: &[(String, String)],
    action: &crate::content::photos::PhotoAction,
) -> Response {
    let loaded = match load(state, target) {
        Ok(l) => l,
        Err(msg) => return cannot_edit(state, session, &msg),
    };
    let Some(key) = super::photos::pending_key(target, session) else {
        return redisplay(state, session, target, pairs, StatusCode::OK, String::new());
    };
    let folder = state
        .repo()
        .dir()
        .join(target.rel_path())
        .parent()
        .map(std::path::Path::to_path_buf)
        .unwrap_or_default();
    let mut form = crate::content::photos::PhotoForm::from_pairs(pairs).unwrap_or_else(|| {
        crate::content::photos::PhotoForm::from_doc(
            &crate::content::photos::effective(&loaded.doc, &folder)
                .map(|e| e.list)
                .unwrap_or_default(),
            crate::content::photos::read_cover(&loaded.doc),
            &state.pending().list(&key),
        )
    });
    let values = loaded.form.submitted(pairs);
    // A photo the text also shows: ask first (without the script; the
    // script asks on its own and sends `ph-remove-anyway`).
    let mut confirm_remove = None;
    if let crate::content::photos::PhotoAction::Remove(src) = action {
        let decls = crate::contract::load(state.repo().dir())
            .map(|l| l.contract.shortcodes)
            .unwrap_or_default();
        if crate::content::shortcodes::cited_files(&values.body, &decls).contains(src) {
            confirm_remove = Some(src.clone());
        }
    }
    if confirm_remove.is_none() {
        if let Some(gone) = form.apply(action, |n| folder.join(n).is_file()) {
            state.pending().remove(&key, &gone);
        }
    }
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
            error: None,
            readonly: false,
            lock: None,
            photos: Some(form),
            confirm_remove,
        },
    );
    render(StatusCode::OK, &page)
}

/// Photo state carried by a submitted form, completed with pending photos
/// it does not mention yet.
fn submitted_photos(
    state: &AppState,
    session: &Session,
    target: &Target,
    pairs: &[(String, String)],
) -> Option<crate::content::photos::PhotoForm> {
    let form = crate::content::photos::PhotoForm::from_pairs(pairs)?;
    let pending = super::photos::pending_key(target, session)
        .map(|k| state.pending().list(&k))
        .unwrap_or_default();
    Some(form.with_pending(&pending))
}

/// The `date` field of a draft photo entry declared with `default = "exif"`.
fn exif_date_field<'a>(target: &'a Target, loaded: &Loaded) -> Option<&'a crate::contract::Field> {
    let Target::Entry { ct, .. } = target else {
        return None;
    };
    if !ct.photos || !loaded.doc.summary().draft {
        return None;
    }
    ct.fields.iter().find(|f| {
        f.kind == crate::contract::FieldKind::Date
            && f.default == Some(crate::contract::FieldDefault::Exif)
    })
}

/// Oldest shooting date (`AAAA-MM-JJ`) of the user's pending photos.
pub fn oldest_pending_date(state: &AppState, session: &Session, target: &Target) -> Option<String> {
    let key = super::photos::pending_key(target, session)?;
    state
        .pending()
        .list(&key)
        .iter()
        .filter_map(|n| state.pending().path(&key, n))
        .filter_map(|p| {
            // EXIF sits at the start of the files Esquisse writes.
            use std::io::Read;
            let mut head = Vec::new();
            std::fs::File::open(p)
                .ok()?
                .take(256 * 1024)
                .read_to_end(&mut head)
                .ok()?;
            crate::images::exif::read_kept(&head).taken
        })
        .min()
        .map(|d| d.format("%Y-%m-%d").to_string())
}

/// Pre-fills the date of a draft with the oldest shooting date of the
/// photos being added, when it is earlier than the date shown (which is
/// typically the creation day). Returns the field's HTML id and the date.
fn propose_exif_date(
    state: &AppState,
    session: &Session,
    target: &Target,
    loaded: &Loaded,
    values: &mut FormValues,
) -> Option<(String, String)> {
    let field = exif_date_field(target, loaded)?;
    let oldest = oldest_pending_date(state, session, target)?;
    let current = values.get(&field.id).to_string();
    if !current.is_empty() && oldest.as_str() >= current.as_str() {
        return None;
    }
    values.fields.insert(field.id.clone(), oldest.clone());
    Some((format!("f-{}", field.id.replace('.', "-")), oldest))
}
