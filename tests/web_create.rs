//! Creating and deleting entries (step 2.4).

mod common;

use axum::http::StatusCode;
use common::{TestApp, git, html_unescape};

async fn create(app: &mut TestApp, type_id: &str, fields: &[(&str, &str)]) -> common::TestResponse {
    let page = app.get(&format!("/edition/new/{type_id}")).await;
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    let csrf = page.csrf();
    let mut all = vec![("csrf", csrf.as_str())];
    all.extend_from_slice(fields);
    app.post(&format!("/edition/new/{type_id}"), &all).await
}

#[tokio::test]
async fn creation_form_has_title_and_required_fields() {
    let mut app = TestApp::new().await;
    app.login().await;
    let body = html_unescape(&app.get("/edition/new/serie").await.body);
    assert!(body.contains("<h1>Nouvelle série</h1>"));
    assert!(body.contains("name=\"f.title\""));
    // Required date, pre-filled with today (default = "exif" → today).
    assert!(
        body.contains("name=\"f.date\" value=\"2026-11-12\""),
        "{body}"
    );
    assert!(!body.contains("name=\"f.location\""));
    assert!(!body.contains("name=\"body\""));
    assert_eq!(
        app.get("/edition/new/inconnu").await.status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn create_a_series() {
    let mut app = TestApp::new().await;
    app.login().await;
    let resp = create(
        &mut app,
        "serie",
        &[("f.title", "Printemps à Paris"), ("f.date", "2026-04-02")],
    )
    .await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);
    assert_eq!(resp.location(), "/edition/edit/serie/printemps-a-paris");
    let file = std::fs::read_to_string(
        app.repo_dir()
            .join("content/series/printemps-a-paris/index.md"),
    )
    .unwrap();
    assert_eq!(
        file,
        "---\ntitle: \"Printemps à Paris\"\ndate: 2026-04-02\ndraft: true\n---\n"
    );
    assert_eq!(
        app.site.remote_log()[0],
        "Michel Prouff <michel@example.fr>|Michel : nouvelle série « Printemps à Paris »"
    );
    // The full form opens, as a draft.
    let page = app.get(resp.location()).await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.body.contains("badge-draft"));
    assert!(html_unescape(&app.get("/edition/").await.body).contains("Printemps à Paris"));
}

#[tokio::test]
async fn duplicate_and_excluded_slugs_get_a_suffix() {
    let mut app = TestApp::new().await;
    app.login().await;
    let resp = create(
        &mut app,
        "serie",
        &[("f.title", "Forêt de brume"), ("f.date", "2026-01-01")],
    )
    .await;
    assert_eq!(resp.location(), "/edition/edit/serie/foret-de-brume-2");
    let resp = create(
        &mut app,
        "serie",
        &[("f.title", "Forêt de brume"), ("f.date", "2026-01-01")],
    )
    .await;
    assert_eq!(resp.location(), "/edition/edit/serie/foret-de-brume-3");
    // Pages live in `content/`, where `series` is excluded (and taken).
    let resp = create(&mut app, "page", &[("f.title", "Séries")]).await;
    assert_eq!(resp.location(), "/edition/edit/page/series-2");
    // A title without any usable character.
    let resp = create(&mut app, "page", &[("f.title", "🦊 !")]).await;
    assert_eq!(resp.location(), "/edition/edit/page/sans-titre");
}

#[tokio::test]
async fn missing_required_fields() {
    let mut app = TestApp::new().await;
    app.login().await;
    let resp = create(&mut app, "serie", &[("f.title", ""), ("f.date", "")]).await;
    assert_eq!(resp.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(resp.body.contains("Ce champ est obligatoire."));
    assert_eq!(app.site.remote_log().len(), 1);
}

#[tokio::test]
async fn create_then_delete_leaves_the_repository_clean() {
    let mut app = TestApp::new().await;
    app.login().await;
    let initial = git(&app.site.remote, &["rev-parse", "main"]);
    let resp = create(
        &mut app,
        "serie",
        &[("f.title", "Éphémère"), ("f.date", "2026-11-12")],
    )
    .await;
    assert_eq!(resp.location(), "/edition/edit/serie/ephemere");

    let page = app.get("/edition/delete/serie/ephemere").await;
    assert_eq!(page.status, StatusCode::OK);
    let body = html_unescape(&page.body);
    assert!(
        body.contains("Supprimer définitivement la série « Éphémère » et ses photos ?"),
        "{body}"
    );
    let csrf = page.csrf();
    let resp = app
        .post("/edition/delete/serie/ephemere", &[("csrf", &csrf)])
        .await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);
    assert_eq!(resp.location(), "/edition/?ok=deleted");

    assert!(!app.repo_dir().join("content/series/ephemere").exists());
    assert!(git(&app.repo_dir(), &["status", "--porcelain"]).is_empty());
    let log = app.site.remote_log();
    assert_eq!(
        log[0],
        "Michel Prouff <michel@example.fr>|Michel : suppression de la série « Éphémère »"
    );
    assert_eq!(log.len(), 3);
    let diff = git(
        &app.site.remote,
        &["diff", "--stat", initial.trim(), "main"],
    );
    assert!(diff.trim().is_empty(), "{diff}");
}

#[tokio::test]
async fn deleting_an_existing_series_with_photos() {
    let mut app = TestApp::new().await;
    app.login().await;
    let page = app.get("/edition/delete/serie/nuits-urbaines").await;
    let csrf = page.csrf();
    app.post("/edition/delete/serie/nuits-urbaines", &[("csrf", &csrf)])
        .await;
    let files = git(
        &app.site.remote,
        &["show", "--name-only", "--format=", "main"],
    );
    assert_eq!(files.lines().count(), 10, "index.md et 9 photos : {files}");
    assert!(
        files
            .lines()
            .all(|l| l.starts_with("content/series/nuits-urbaines/"))
    );
}

#[tokio::test]
async fn cannot_delete_outside_the_type_folder() {
    let mut app = TestApp::new().await;
    app.login().await;
    let csrf = app.csrf().await;
    for path in [
        "/edition/delete/page/series",
        "/edition/delete/serie/..",
        "/edition/delete/serie/..%2F..%2Fcontent",
        "/edition/delete/serie/%2E%2E",
        "/edition/delete/page/_index.md",
        "/edition/delete/inconnu/foret-de-brume",
        "/edition/delete/serie/absente",
    ] {
        assert_eq!(
            app.get(path).await.status,
            StatusCode::NOT_FOUND,
            "GET {path}"
        );
        let resp = app.post(path, &[("csrf", &csrf)]).await;
        assert_eq!(resp.status, StatusCode::NOT_FOUND, "POST {path}");
    }
    // Without CSRF token: refused.
    let resp = app.post("/edition/delete/serie/foret-de-brume", &[]).await;
    assert_eq!(resp.status, StatusCode::FORBIDDEN);
    assert_eq!(app.site.remote_log().len(), 1);
    assert!(
        app.repo_dir()
            .join("content/series/foret-de-brume/index.md")
            .is_file()
    );
}
