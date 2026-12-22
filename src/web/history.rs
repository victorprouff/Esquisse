//! « Historique » page (step 6.1): who published what, and when. No commit
//! id, file name or diff: entries by their title, dates in words.

use std::collections::HashMap;

use askama::Template;
use axum::Extension;
use axum::Form;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};

use super::pages::load_contract;
use super::{AppState, PageCtx, Session, error_page, fr, render};
use crate::content::index::{entry_info, single_info};
use crate::contract::Contract;
use crate::history::{self, EntryChange, Owner, PAGE_SIZE, Publication};
use crate::repo::{Author, MOVED_MESSAGE, TxError, TxOutcome};

pub struct EntryLine {
    pub label: String,
    pub href: Option<String>,
    pub what: String,
}

pub struct PublicationRow {
    pub who: String,
    pub when: String,
    pub what: String,
    pub entries: Vec<EntryLine>,
    pub outside: bool,
    pub pending: bool,
    /// Link to the undo confirmation (latest publication only).
    pub undo_href: Option<String>,
}

#[derive(Template)]
#[template(path = "history.html")]
struct HistoryPage {
    ctx: PageCtx,
    heading: String,
    back_href: String,
    back_label: String,
    rows: Vec<PublicationRow>,
    newer_href: Option<String>,
    older_href: Option<String>,
    /// Message after an undo (`?ok=undone`, `?moved=1`): (class, text).
    notice: Option<(String, String)>,
}

/// The entry the history is filtered on (`?entry=serie/printemps` or
/// `?single=accueil`): its path in the site, title and form.
struct Filter {
    /// Query parameter that selects it (`entry=…` or `single=…`).
    param: String,
    path: String,
    heading: String,
    href: String,
}

fn single_filter(state: &AppState, contract: &Contract, id: &str) -> Option<Filter> {
    let single = contract.single(id)?;
    Some(Filter {
        param: format!("single={}", single.id),
        path: single.file.clone(),
        heading: format!("Historique : {}", single.label),
        href: state.url(&format!("/single/{}", single.id)),
    })
}

fn entry_filter(state: &AppState, contract: &Contract, raw: &str) -> Option<Filter> {
    let (kind, name) = raw.split_once('/')?;
    let site = state.repo().dir();
    let ct = contract.content_type(kind)?;
    let info = entry_info(site, ct, name)?;
    Some(Filter {
        param: format!("entry={}/{}", ct.id, info.slug),
        path: format!("{}/{}", ct.folder, info.slug),
        heading: format!(
            "Historique {} « {} »",
            fr::of_definite(&ct.label, fr::feminine(ct)),
            info.title
        ),
        href: state.url(&format!("/edit/{}/{}", ct.id, info.slug)),
    })
}

pub async fn show(
    State(state): State<AppState>,
    Extension(session): Extension<Session>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    state.refresh().await;
    let contract = match load_contract(&state, &session) {
        Ok(c) => c,
        Err(resp) => return *resp,
    };
    let wanted = match (query.get("entry"), query.get("single")) {
        (Some(raw), _) => Some(entry_filter(&state, &contract, raw)),
        (None, Some(id)) => Some(single_filter(&state, &contract, id)),
        (None, None) => None,
    };
    let filter = match wanted {
        Some(found) => match found {
            Some(f) => Some(f),
            None => {
                return error_page(
                    &state,
                    Some(&session),
                    StatusCode::NOT_FOUND,
                    "Page introuvable",
                    "Ce contenu n'existe pas (ou plus).",
                );
            }
        },
        None => None,
    };
    let page_no: usize = query
        .get("page")
        .and_then(|p| p.parse().ok())
        .filter(|p| *p >= 1)
        .unwrap_or(1);
    let q = history::Query {
        skip: (page_no - 1) * PAGE_SIZE,
        path: filter.as_ref().map(|f| f.path.clone()),
    };
    let page = match history::read(state.repo(), &contract, &q).await {
        Ok(p) => p,
        Err(e) => {
            tracing::error!(error = %e, "lecture de l'historique impossible");
            return error_page(
                &state,
                Some(&session),
                StatusCode::INTERNAL_SERVER_ERROR,
                "Historique indisponible",
                "L'historique ne peut pas être lu pour le moment. Vos contenus ne sont pas touchés ; réessayez dans un instant.",
            );
        }
    };
    let now = chrono::DateTime::<chrono::Local>::from(state.clock().now());
    let mut rows: Vec<PublicationRow> = page
        .publications
        .iter()
        .map(|p| row(&state, &contract, p, now))
        .collect();
    // Only the latest publication of the whole site can be undone, and only
    // if Esquisse made it (decisions 2 and 3 of the step 6 plan).
    if filter.is_none() && page_no == 1 {
        if let (Some(first), Some(p)) = (rows.first_mut(), page.publications.first()) {
            if undoable(p) {
                first.undo_href = Some(state.url("/history/undo"));
            }
        }
    }
    let notice = if query.get("ok").is_some_and(|v| v == "undone") {
        Some((
            "notice-ok".to_string(),
            "Publication annulée. Le site sera à jour dans une à deux minutes.".to_string(),
        ))
    } else if query.contains_key("moved") {
        Some(("notice-warn".to_string(), MOVED_MESSAGE.to_string()))
    } else {
        None
    };
    let link = |n: usize| {
        let mut url = state.url("/history");
        let mut params = Vec::new();
        if let Some(f) = &filter {
            params.push(f.param.clone());
        }
        if n > 1 {
            params.push(format!("page={n}"));
        }
        if !params.is_empty() {
            url.push('?');
            url.push_str(&params.join("&"));
        }
        url
    };
    let (heading, back_href, back_label) = match &filter {
        Some(f) => (
            f.heading.clone(),
            f.href.clone(),
            "← Retour au formulaire".to_string(),
        ),
        None => (
            "Historique des publications".to_string(),
            state.url("/"),
            "← Retour à la liste".to_string(),
        ),
    };
    render(
        StatusCode::OK,
        &HistoryPage {
            ctx: PageCtx::new(&state, Some(&session)),
            heading,
            back_href,
            back_label,
            rows,
            newer_href: (page_no > 1).then(|| link(page_no - 1)),
            older_href: page.more.then(|| link(page_no + 1)),
            notice,
        },
    )
}

/// One publication as the page shows it.
fn row(
    state: &AppState,
    contract: &Contract,
    p: &Publication,
    now: chrono::DateTime<chrono::Local>,
) -> PublicationRow {
    let c = &p.commit;
    PublicationRow {
        who: c.author.clone(),
        when: fr::human_moment(c.date.with_timezone(&chrono::Local), now),
        what: summary(&c.author, &c.subject),
        entries: p
            .entries
            .iter()
            .filter_map(|e| entry_line(state, contract, e))
            .collect(),
        outside: p.outside,
        pending: p.pending,
        undo_href: None,
    }
}

/// The commit message without the author's first name that Esquisse puts in
/// front (« Michel : nouvelle série… » by Michel → « Nouvelle série… »).
pub fn summary(author: &str, subject: &str) -> String {
    let first = author.split_whitespace().next().unwrap_or(author);
    let text = subject
        .strip_prefix(first)
        .and_then(|rest| rest.strip_prefix(" : "))
        .unwrap_or(subject)
        .trim();
    let mut chars = text.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => "(sans description)".to_string(),
    }
}

fn entry_line(state: &AppState, contract: &Contract, e: &EntryChange) -> Option<EntryLine> {
    let site = state.repo().dir();
    let (label, href, feminine) = match &e.owner {
        Owner::Single { id } => {
            let single = contract.single(id)?;
            let exists = single_info(site, single).exists;
            (
                single.label.clone(),
                exists.then(|| state.url(&format!("/single/{id}"))),
                fr::is_feminine(&single.label),
            )
        }
        Owner::Entry { type_id, slug } => {
            let ct = contract.content_type(type_id)?;
            let feminine = fr::feminine(ct);
            match entry_info(site, ct, slug) {
                Some(info) => (
                    format!("{} « {} »", ct.label, info.title),
                    Some(state.url(&format!("/edit/{type_id}/{slug}"))),
                    feminine,
                ),
                None => (format!("{} « {slug} »", ct.label), None, feminine),
            }
        }
    };
    let e_ = if feminine { "e" } else { "" };
    let mut parts = Vec::new();
    if e.created {
        parts.push(format!("créé{e_}"));
    } else if e.deleted {
        parts.push(format!("supprimé{e_}"));
    } else if e.edited {
        parts.push("texte ou informations modifiés".to_string());
    }
    let photos = |n: usize, what: &str| match n {
        0 => None,
        1 => Some(format!("1 photo {what}")),
        n => Some(format!("{n} photos {what}s")),
    };
    parts.extend(photos(e.photos_added, "ajoutée"));
    if !e.deleted {
        parts.extend(photos(e.photos_removed, "retirée"));
    }
    parts.extend(photos(e.photos_replaced, "remplacée"));
    Some(EntryLine {
        label,
        href,
        what: parts.join(", "),
    })
}

// ------------------------------------------------------------------ Undo

/// Whether Esquisse may undo a publication: made with it, inside the folders
/// of the contract, not a merge (rule 2: never write outside them).
fn undoable(p: &Publication) -> bool {
    !p.outside && !p.entries.is_empty()
}

const OUTSIDE_MESSAGE: &str =
    "Cette modification a été faite en dehors d'Esquisse : elle ne peut pas être annulée ici.";

/// Why the publication cannot be undone now, if it cannot.
fn refusal(
    state: &AppState,
    contract: &Contract,
    p: &Publication,
    session: &Session,
) -> Option<String> {
    if !undoable(p) {
        return Some(OUTSIDE_MESSAGE.to_string());
    }
    for e in &p.entries {
        let key = history::lock_key(&e.owner);
        if let Some(holder) = state.locks().holder(&key) {
            if holder.user_id != session.user.id {
                let what = match &e.owner {
                    Owner::Entry { type_id, slug } => contract.content_type(type_id).map(|ct| {
                        let title = entry_info(state.repo().dir(), ct, slug)
                            .map(|i| i.title)
                            .unwrap_or_else(|| slug.clone());
                        format!("{} « {title} »", fr::definite(&ct.label, fr::feminine(ct)))
                    }),
                    Owner::Single { id } => contract
                        .single(id)
                        .map(|single| format!("la page « {} »", single.label)),
                }
                .unwrap_or_else(|| "ce contenu".to_string());
                return Some(format!(
                    "{} modifie {what} : attendez la fin de sa modification pour annuler.",
                    holder.user_name
                ));
            }
        }
    }
    None
}

/// What undoing the publication will do, one sentence per entry.
async fn effects(state: &AppState, contract: &Contract, p: &Publication) -> Vec<String> {
    let id = &p.commit.id;
    let now = chrono::DateTime::<chrono::Local>::from(state.clock().now());
    let mut out = Vec::new();
    for e in &p.entries {
        let Some(line) = entry_line(state, contract, e) else {
            continue;
        };
        let feminine = match &e.owner {
            Owner::Single { id } => contract
                .single(id)
                .is_some_and(|s| fr::is_feminine(&s.label)),
            Owner::Entry { type_id, .. } => {
                contract.content_type(type_id).is_some_and(fr::feminine)
            }
        };
        let e_ = if feminine { "e" } else { "" };
        // A deleted entry is named by its title before the deletion.
        let mut label = line.label.clone();
        if e.deleted {
            if let (Owner::Entry { type_id, .. }, Some(file)) =
                (&e.owner, history::owner_file(contract, &e.owner))
            {
                if let (Some(ct), Some(title)) = (
                    contract.content_type(type_id),
                    history::title_at(state.repo(), &format!("{id}^"), &file).await,
                ) {
                    label = format!("{} « {title} »", ct.label);
                }
            }
        }
        let n_photos = |n: usize| match n {
            1 => "sa photo".to_string(),
            n => format!("ses {n} photos"),
        };
        let sentence = if e.created {
            match e.photos_added {
                0 => format!("{label} sera supprimé{e_} du site."),
                n => format!("{label} sera supprimé{e_} du site, avec {}.", n_photos(n)),
            }
        } else if e.deleted {
            match e.photos_removed {
                0 => format!("{label} sera rétabli{e_}."),
                n => format!("{label} sera rétabli{e_}, avec {}.", n_photos(n)),
            }
        } else {
            let mut parts = Vec::new();
            if e.edited {
                let path = history::owner_file(contract, &e.owner).unwrap_or_default();
                parts.push(
                    match history::previous_change(state.repo(), id, &path).await {
                        Some(t) => format!(
                            "reviendra à sa version précédente (publiée {})",
                            fr::human_moment(t.with_timezone(&chrono::Local), now)
                        ),
                        None => "reviendra à sa version précédente".to_string(),
                    },
                );
            }
            let photos = |n: usize, one: &str, many: &str| match n {
                0 => None,
                1 => Some(one.to_string()),
                n => Some(many.replace("{n}", &n.to_string())),
            };
            parts.extend(photos(
                e.photos_added,
                "la photo ajoutée sera retirée",
                "les {n} photos ajoutées seront retirées",
            ));
            parts.extend(photos(
                e.photos_removed,
                "la photo retirée sera remise",
                "les {n} photos retirées seront remises",
            ));
            parts.extend(photos(
                e.photos_replaced,
                "la photo remplacée retrouvera sa version précédente",
                "les {n} photos remplacées retrouveront leur version précédente",
            ));
            if e.edited {
                let first = parts.remove(0);
                if parts.is_empty() {
                    format!("{label} {first}.")
                } else {
                    format!("{label} {first} ; {}.", parts.join(" ; "))
                }
            } else {
                format!("{label} : {}.", parts.join(" ; "))
            }
        };
        out.push(sentence);
    }
    out
}

#[derive(Template)]
#[template(path = "undo.html")]
struct UndoPage {
    ctx: PageCtx,
    what: String,
    who: String,
    when: String,
    effects: Vec<String>,
    /// Commit the user confirms: the undo is refused if it is no longer the
    /// latest one.
    id: String,
    refusal: Option<String>,
    action: String,
    back: String,
}

async fn latest(
    state: &AppState,
    session: &Session,
) -> Result<(Contract, Publication), Box<Response>> {
    state.refresh().await;
    let contract = load_contract(state, session)?;
    match history::latest(state.repo(), &contract).await {
        Ok(Some(p)) => Ok((contract, p)),
        Ok(None) => Err(Box::new(error_page(
            state,
            Some(session),
            StatusCode::NOT_FOUND,
            "Rien à annuler",
            "Aucune publication pour l'instant.",
        ))),
        Err(e) => {
            tracing::error!(error = %e, "lecture de l'historique impossible");
            Err(Box::new(error_page(
                state,
                Some(session),
                StatusCode::INTERNAL_SERVER_ERROR,
                "Historique indisponible",
                "L'historique ne peut pas être lu pour le moment. Vos contenus ne sont pas touchés ; réessayez dans un instant.",
            )))
        }
    }
}

/// Confirmation page: what the undo will do, in words.
pub async fn show_undo(
    State(state): State<AppState>,
    Extension(session): Extension<Session>,
) -> Response {
    let (contract, p) = match latest(&state, &session).await {
        Ok(x) => x,
        Err(resp) => return *resp,
    };
    let now = chrono::DateTime::<chrono::Local>::from(state.clock().now());
    let c = &p.commit;
    let page = UndoPage {
        ctx: PageCtx::new(&state, Some(&session)),
        what: summary(&c.author, &c.subject),
        who: c.author.clone(),
        when: fr::human_moment(c.date.with_timezone(&chrono::Local), now),
        effects: effects(&state, &contract, &p).await,
        id: c.id.clone(),
        refusal: refusal(&state, &contract, &p, &session),
        action: state.url("/history/undo"),
        back: state.url("/history"),
    };
    let status = if page.refusal.is_some() {
        StatusCode::CONFLICT
    } else {
        StatusCode::OK
    };
    render(status, &page)
}

/// Undoes the latest publication with a new one (`git revert`).
pub async fn submit_undo(
    State(state): State<AppState>,
    Extension(session): Extension<Session>,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let (contract, p) = match latest(&state, &session).await {
        Ok(x) => x,
        Err(resp) => return *resp,
    };
    let moved = || Redirect::to(&state.url("/history?moved=1")).into_response();
    if form.get("id") != Some(&p.commit.id) {
        return moved();
    }
    if let Some(message) = refusal(&state, &contract, &p, &session) {
        return error_page(
            &state,
            Some(&session),
            StatusCode::CONFLICT,
            "Annulation impossible pour l'instant",
            &message,
        );
    }
    let what = summary(&p.commit.author, &p.commit.subject);
    let message = format!(
        "{} : annulation de la dernière publication ({})",
        session.user.short_name(),
        fr::lower_first(&what)
    );
    let author = Author {
        name: session.user.name.clone(),
        email: session.user.email.clone(),
    };
    match state
        .repo()
        .revert_last(&author, &p.commit.id, &message)
        .await
    {
        Ok(outcome) => {
            if outcome == TxOutcome::Committed {
                // Entries the undo removed: same clean-up as a deletion.
                for e in p.entries.iter().filter(|e| e.created) {
                    state.locks().forget(&history::lock_key(&e.owner));
                    if let Owner::Entry { type_id, slug } = &e.owner {
                        state.pending().clear_entry(type_id, slug);
                    }
                }
                tracing::info!(user = %session.user.id, "dernière publication annulée");
            }
            Redirect::to(&state.url("/history?ok=undone")).into_response()
        }
        Err(TxError::Conflict(_)) => moved(),
        Err(e) => {
            tracing::error!(error = %e, "échec de l'annulation");
            error_page(
                &state,
                Some(&session),
                StatusCode::BAD_GATEWAY,
                "Annulation impossible",
                &match &e {
                    TxError::Repo(err) => {
                        super::problem::repo_failure(err, "Rien n'a été modifié sur le site.")
                    }
                    other => format!("{other} Rien n'a été modifié sur le site."),
                },
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::summary;

    #[test]
    fn summaries() {
        assert_eq!(
            summary("Michel Prouff", "Michel : nouvelle série « Printemps »"),
            "Nouvelle série « Printemps »"
        );
        assert_eq!(
            summary("Victor", "Thème : nouvelle police"),
            "Thème : nouvelle police"
        );
        assert_eq!(
            summary("Victor", "Victor : écrit à la main"),
            "Écrit à la main"
        );
        assert_eq!(summary("Victor", ""), "(sans description)");
    }
}
