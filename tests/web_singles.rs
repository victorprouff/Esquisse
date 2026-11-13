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
async fn missing_single_page_can_be_created() {
    let mut app = TestApp::new().await;
    // The page is removed from the site elsewhere.
    git(&app.site.elsewhere, &["rm", "-q", "content/a-propos.md"]);
    git(&app.site.elsewhere, &["commit", "-qm", "sans à propos"]);
    git(&app.site.elsewhere, &["push", "-q", "origin", "main"]);
    app.login().await;

    let index = html_unescape(&app.get("/edition/").await.body);
    assert!(
        index.contains("Cette page n'existe pas encore : touchez-la pour la créer."),
        "{index}"
    );
    assert!(index.contains("href=\"/edition/single/a-propos\""));

    let page = app.get("/edition/single/a-propos").await;
    assert_eq!(page.status, StatusCode::OK);
    let body = html_unescape(&page.body);
    assert!(body.contains("Cette page n'existe pas encore sur le site."));
    assert!(body.contains("visible sur le site"));
    assert!(body.contains(">Créer la page</button>"));

    // CSRF is required.
    let resp = app.post("/edition/single/a-propos/create", &[]).await;
    assert_eq!(resp.status, StatusCode::FORBIDDEN);

    let csrf = page.csrf();
    let before = app.site.remote_log().len();
    let resp = app
        .post("/edition/single/a-propos/create", &[("csrf", &csrf)])
        .await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);
    assert_eq!(resp.location(), "/edition/single/a-propos");
    let file = std::fs::read_to_string(app.repo_dir().join("content/a-propos.md")).unwrap();
    // Not a draft: a draft `_index.md` would remove the home page from Hugo.
    assert_eq!(file, "---\ntitle: \"À propos\"\n---\n");
    let log = app.site.remote_log();
    assert_eq!(log.len(), before + 1);
    assert_eq!(
        log[0],
        "Michel Prouff <michel@example.fr>|Michel : création de la page « À propos »"
    );

    // The form opens; creating again does nothing.
    let form = app.get("/edition/single/a-propos").await;
    assert!(form.body.contains("name=\"f.title\" value=\"À propos\""));
    let resp = app
        .post("/edition/single/a-propos/create", &[("csrf", &csrf)])
        .await;
    assert_eq!(resp.location(), "/edition/single/a-propos");
    assert_eq!(app.site.remote_log().len(), before + 1);
    assert!(git(&app.repo_dir(), &["status", "--porcelain"]).is_empty());
}

#[tokio::test]
async fn unknown_single_cannot_be_created() {
    let mut app = TestApp::new().await;
    app.login().await;
    let csrf = app.csrf().await;
    let resp = app
        .post("/edition/single/inconnue/create", &[("csrf", &csrf)])
        .await;
    assert_eq!(resp.status, StatusCode::NOT_FOUND);
}
