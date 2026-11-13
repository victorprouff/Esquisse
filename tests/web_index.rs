//! The list of contents (home page of the interface).

mod common;

use std::time::Duration;

use axum::http::StatusCode;
use common::{TestApp, html_unescape};

#[tokio::test]
async fn shows_existing_series_pages_and_singles() {
    let mut app = TestApp::new().await;
    app.login().await;
    let resp = app.get("/edition/").await;
    assert_eq!(resp.status, StatusCode::OK);
    let body = html_unescape(&resp.body);

    assert!(
        body.contains("Séries <span class=\"count\">(4)</span>"),
        "{body}"
    );
    assert!(body.contains("Pages et articles <span class=\"count\">(3)</span>"));
    assert!(body.contains("Nouvelle série"));
    assert!(body.contains("Nouvelle page"));
    for title in [
        "Renards à l'aube",
        "Forêt de brume",
        "Littoral breton",
        "Nuits urbaines",
    ] {
        assert!(body.contains(title), "{title} absent");
    }
    assert!(body.contains("3 septembre 2026"));
    assert!(body.contains("href=\"/edition/edit/serie/foret-de-brume\""));
    // Series appear newest first.
    let a = body.find("Renards à l'aube").unwrap();
    let b = body.find("Nuits urbaines").unwrap();
    assert!(a < b);

    // TOML page: listed, not editable, with an explanation.
    assert!(body.contains("Archives 2024"));
    assert!(body.contains("Non modifiable ici"));
    assert!(!body.contains("/edit/page/archives"));

    // Single pages.
    assert!(body.contains("href=\"/edition/single/accueil\""));
    assert!(body.contains("href=\"/edition/single/a-propos\""));
    assert!(body.contains("Voir le site"));

    // Site title from hugo.toml and the logout button.
    assert!(body.contains("Victor Prouff — Photographie"));
    assert!(body.contains("Se déconnecter"));
}

#[tokio::test]
async fn shows_drafts_and_flash_messages() {
    let mut app = TestApp::new().await;
    app.site.commit_elsewhere(
        "content/series/brouillon/index.md",
        "---\ntitle: \"Mon brouillon\"\ndraft: true\n---\n",
        "brouillon",
    );
    app.login().await;
    // The clone was made before the commit: the list refreshes it.
    let resp = app.get("/edition/?ok=saved").await;
    let body = html_unescape(&resp.body);
    assert!(body.contains("Mon brouillon"), "{body}");
    assert!(body.contains("badge-draft\">Brouillon"));
    assert!(body.contains("Enregistré. Le site sera à jour dans une à deux minutes."));
    // Unknown codes show nothing.
    let resp = app.get("/edition/?ok=%3Cscript%3E").await;
    assert!(!resp.body.contains("<script>"));
}

#[tokio::test]
async fn refresh_is_rate_limited() {
    let mut app = TestApp::new().await;
    app.login().await;
    app.get("/edition/").await;
    app.site.commit_elsewhere(
        "content/series/nouvelle/index.md",
        "---\ntitle: \"Arrivée d'ailleurs\"\n---\n",
        "ailleurs",
    );
    let body = html_unescape(&app.get("/edition/").await.body);
    assert!(
        !body.contains("Arrivée d'ailleurs"),
        "pas de pull à chaque requête"
    );
    app.clock.advance(Duration::from_secs(31));
    let body = html_unescape(&app.get("/edition/").await.body);
    assert!(body.contains("Arrivée d'ailleurs"));
}

#[tokio::test]
async fn invalid_contract_is_explained() {
    let mut app = TestApp::new().await;
    app.login().await;
    std::fs::write(
        app.repo_dir().join("themes/galerie/cms.toml"),
        "version = 3\n",
    )
    .unwrap();
    let resp = app.get("/edition/").await;
    assert_eq!(resp.status, StatusCode::INTERNAL_SERVER_ERROR);
    let body = html_unescape(&resp.body);
    assert!(body.contains("Contrat d'édition invalide"));
    assert!(body.contains("version 3 inconnue"));
}

#[tokio::test]
async fn unknown_pages_are_404() {
    let mut app = TestApp::new().await;
    let resp = app.get("/edition/nimporte/quoi").await;
    assert_eq!(resp.status, StatusCode::NOT_FOUND);
    assert!(resp.body.contains("Page introuvable"));
}

#[tokio::test]
async fn pages_are_light() {
    let mut app = TestApp::new().await;
    app.login().await;
    let html = app.get("/edition/").await.body.len();
    let css = app.get("/edition/static/style.css").await.body.len();
    assert!(html + css < 100 * 1024, "page de {html} + {css} octets");
}

#[tokio::test]
async fn declared_gender_is_used_for_wording() {
    let mut app = TestApp::new().await;
    std::fs::write(
        app.repo_dir().join("cms.toml"),
        "version = 1\n[[types]]\nid = \"article\"\nlabel = \"Article\"\nfolder = \"content/series\"\ngender = \"m\"\n  [[types.fields]]\n  id = \"title\"\n  label = \"Titre\"\n  kind = \"text\"\n[[types]]\nid = \"carnet\"\nlabel = \"Article\"\nfolder = \"content\"\nexclude = [\"series\"]\n",
    )
    .unwrap();
    app.login().await;
    let body = html_unescape(&app.get("/edition/").await.body);
    // Declared: « Nouvel article ». Not declared: the heuristic (wrong here).
    assert!(body.contains(">Nouvel article</a>"), "{body}");
    assert!(body.contains(">Nouvelle article</a>"), "{body}");
    let page = app.get("/edition/delete/article/foret-de-brume").await;
    assert!(
        html_unescape(&page.body)
            .contains("Supprimer définitivement l'article « Forêt de brume » ?")
    );
}
