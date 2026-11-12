//! Single pages: Accueil and À propos (step 2.6).

mod common;

use axum::http::StatusCode;
use common::{TestApp, git, hidden_value, html_unescape};

#[tokio::test]
async fn edit_the_about_page() {
    let mut app = TestApp::new().await;
    app.login().await;
    let page = app.get("/edition/single/a-propos").await;
    assert_eq!(page.status, StatusCode::OK);
    let csrf = page.csrf();
    let base = hidden_value(&page.body, "base").unwrap();
    let resp = app
        .post(
            "/edition/single/a-propos",
            &[
                ("csrf", &csrf),
                ("base", &base),
                ("action", "publish"),
                ("f.title", "À propos"),
                (
                    "body",
                    "Je m'appelle Victor.\r\n\r\nNouveau paragraphe.\r\n",
                ),
            ],
        )
        .await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);
    assert_eq!(resp.location(), "/edition/?ok=published");
    let file = std::fs::read_to_string(app.repo_dir().join("content/a-propos.md")).unwrap();
    assert_eq!(
        file,
        "---\ntitle: \"À propos\"\n---\nJe m'appelle Victor.\n\nNouveau paragraphe.\n"
    );
    assert_eq!(
        app.site.remote_log()[0],
        "Michel Prouff <michel@example.fr>|Michel : modification de la page « À propos »"
    );
}

#[tokio::test]
async fn edit_the_home_page_title_only() {
    let mut app = TestApp::new().await;
    app.login().await;
    let page = app.get("/edition/single/accueil").await;
    let csrf = page.csrf();
    let base = hidden_value(&page.body, "base").unwrap();
    let body_text = html_unescape(
        page.body
            .split("class=\"body-text\" rows=\"14\">\n")
            .nth(1)
            .unwrap()
            .split("</textarea>")
            .next()
            .unwrap(),
    );
    let resp = app
        .post(
            "/edition/single/accueil",
            &[
                ("csrf", &csrf),
                ("base", &base),
                ("action", "save"),
                ("f.title", "Bienvenue"),
                ("f.description", "Photographie animalière et paysages."),
                ("body", &body_text.replace('\n', "\r\n")),
            ],
        )
        .await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);
    let diff = git(
        &app.site.remote,
        &["show", "--format=", "--unified=0", "main"],
    );
    let changed: Vec<&str> = diff
        .lines()
        .filter(|l| {
            (l.starts_with('+') || l.starts_with('-'))
                && !l.starts_with("+++")
                && !l.starts_with("---")
        })
        .collect();
    assert_eq!(changed, ["-title: \"Accueil\"", "+title: \"Bienvenue\""]);
}

#[tokio::test]
async fn singles_cannot_be_created_or_deleted() {
    let mut app = TestApp::new().await;
    app.login().await;
    for path in [
        "/edition/new/accueil",
        "/edition/delete/accueil/x",
        "/edition/delete/single/accueil",
    ] {
        assert_eq!(app.get(path).await.status, StatusCode::NOT_FOUND, "{path}");
    }
}

#[tokio::test]
async fn missing_single_file_is_reported() {
    let mut app = TestApp::new().await;
    std::fs::remove_file(app.repo_dir().join("content/a-propos.md")).unwrap();
    app.login().await;
    let index = html_unescape(&app.get("/edition/").await.body);
    assert!(index.contains("Le fichier de cette page n'existe pas."));
    assert!(!index.contains("href=\"/edition/single/a-propos\""));
    let resp = app.get("/edition/single/a-propos").await;
    assert_eq!(resp.status, StatusCode::CONFLICT);
}
