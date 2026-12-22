//! Main pages: health check and the list of contents.

use std::collections::HashMap;

use askama::Template;
use axum::Extension;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::Response;

use super::{AppState, PageCtx, Session, fr, render};
use crate::content::index::{date_key, list_entries, single_info};
use crate::contract::{self, Contract};

pub async fn health() -> &'static str {
    "ok"
}

/// Message shown after a redirect, chosen by a code in the query string
/// (`?ok=saved`): no server-side flash storage.
pub fn flash_message(code: &str) -> Option<&'static str> {
    Some(match code {
        "saved" => "Enregistré. Le site sera à jour dans une à deux minutes.",
        "published" => "Publié. Le site sera à jour dans une à deux minutes.",
        "draft" => "Brouillon enregistré. Il n'est pas visible sur le site.",
        "deleted" => "Supprimé. Le site sera à jour dans une à deux minutes.",
        "unchanged" => "Aucune modification.",
        "cancelled" => "Modifications abandonnées.",
        _ => return None,
    })
}

pub struct EntryRow {
    pub href: Option<String>,
    pub title: String,
    pub date: Option<String>,
    pub draft: bool,
    pub note: Option<String>,
    /// « Michel modifie », when someone else holds the edit lock.
    pub locked_by: Option<String>,
}

pub struct TypeSection {
    pub id: String,
    pub label_plural: String,
    pub new_label: String,
    pub new_href: String,
    pub count: usize,
    pub entries: Vec<EntryRow>,
    pub error: Option<String>,
}

pub struct SingleRow {
    pub href: Option<String>,
    pub label: String,
    pub note: Option<String>,
    pub locked_by: Option<String>,
}

/// Short name of whoever else is editing `key`, if anyone.
fn locked_by(state: &AppState, session: &Session, key: &str) -> Option<String> {
    state
        .locks()
        .active_holder(key)
        .filter(|h| h.user_id != session.user.id)
        .map(|h| {
            let first = h
                .user_name
                .split_whitespace()
                .next()
                .unwrap_or(&h.user_name);
            format!("{first} modifie")
        })
}

#[derive(Template)]
#[template(path = "index.html")]
struct IndexPage {
    ctx: PageCtx,
    flash: Option<&'static str>,
    /// Photos cited by the saved text but not found (`?missing=…`).
    missing: Option<String>,
    sections: Vec<TypeSection>,
    singles: Vec<SingleRow>,
    site_url: String,
}

/// Loads the contract, or renders the page explaining why it cannot be.
pub fn load_contract(state: &AppState, session: &Session) -> Result<Contract, Box<Response>> {
    contract::load(state.repo().dir())
        .map(|l| l.contract)
        .map_err(|e| {
            tracing::error!(error = %e, "contrat de thème inutilisable");
            Box::new(super::error_page_detail(
                state,
                Some(session),
                StatusCode::INTERNAL_SERVER_ERROR,
                "Contrat d'édition invalide",
                "Le thème du site a été modifié et Esquisse ne sait plus quoi y éditer (fichier cms.toml). Les contenus déjà publiés ne sont pas touchés et le site reste en ligne. Prévenez la personne qui gère le thème : le détail ci-dessous lui dira quoi corriger.",
                Some(e.to_string()),
            ))
        })
}

pub async fn index(
    State(state): State<AppState>,
    Extension(session): Extension<Session>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    state.refresh().await;
    let contract = match load_contract(&state, &session) {
        Ok(c) => c,
        Err(resp) => return *resp,
    };
    let site = state.repo().dir();

    let sections = contract
        .types
        .iter()
        .map(|ct| {
            let (entries, error) = match list_entries(site, ct) {
                Ok(list) => (list, None),
                Err(e) => {
                    tracing::error!(error = %e, "lecture d'un dossier de contenu impossible");
                    (
                        Vec::new(),
                        Some(format!("Impossible de lire ce dossier : {e}")),
                    )
                }
            };
            TypeSection {
                id: ct.id.clone(),
                label_plural: ct.label_plural.clone(),
                new_label: fr::new_label(&ct.label, fr::feminine(ct)),
                new_href: state.url(&format!("/new/{}", ct.id)),
                count: entries.len(),
                entries: entries
                    .into_iter()
                    .map(|e| EntryRow {
                        href: e
                            .editable()
                            .then(|| state.url(&format!("/edit/{}/{}", ct.id, e.slug))),
                        date: date_key(&e.date).map(fr::human_date),
                        locked_by: locked_by(&state, &session, &format!("{}/{}", ct.id, e.slug)),
                        title: e.title,
                        draft: e.draft,
                        note: e.problem,
                    })
                    .collect(),
                error,
            }
        })
        .collect();

    let singles = contract
        .singles
        .iter()
        .map(|s| {
            let info = single_info(site, s);
            let note = if info.exists {
                info.problem.clone()
            } else {
                Some("Cette page n'existe pas encore : touchez-la pour la créer.".to_string())
            };
            SingleRow {
                href: info
                    .problem
                    .is_none()
                    .then(|| state.url(&format!("/single/{}", s.id))),
                label: s.label.clone(),
                note,
                locked_by: locked_by(&state, &session, &format!("single/{}", s.id)),
            }
        })
        .collect();

    render(
        StatusCode::OK,
        &IndexPage {
            ctx: PageCtx::new(&state, Some(&session)),
            flash: query.get("ok").and_then(|c| flash_message(c)),
            missing: query
                .get("missing")
                .filter(|m| !m.trim().is_empty())
                .map(|m| m.chars().take(300).collect()),
            sections,
            singles,
            site_url: state.config().site_public_url.clone(),
        },
    )
}
