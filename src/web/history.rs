//! « Historique » page (step 6.1): who published what, and when. No commit
//! id, file name or diff: entries by their title, dates in words.

use std::collections::HashMap;

use askama::Template;
use axum::Extension;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::Response;

use super::pages::load_contract;
use super::{AppState, PageCtx, Session, error_page, fr, render};
use crate::content::index::{entry_info, single_info};
use crate::contract::Contract;
use crate::history::{self, EntryChange, Owner, PAGE_SIZE, Publication};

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
    let rows = page
        .publications
        .iter()
        .map(|p| row(&state, &contract, p, now))
        .collect();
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
