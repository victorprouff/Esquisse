//! Date proposed from the photos' EXIF (step 3.5).

mod common;

use axum::http::StatusCode;
use common::{FilePart, TestApp, html_unescape, scrape_form};

async fn upload(
    app: &mut TestApp,
    slug: &str,
    csrf: &str,
    taken: Option<&str>,
    name: &str,
) -> String {
    let exif = taken.map(|t| common::full_exif(1, t));
    let resp = app
        .post_multipart(
            &format!("/edition/photos/serie/{slug}"),
            &[],
            vec![FilePart {
                field: "photo",
                filename: name,
                bytes: common::jpeg(160, 120, exif.as_ref()),
            }],
            &[("x-csrf-token", csrf), ("accept", "application/json")],
        )
        .await;
    assert_eq!(resp.status, StatusCode::OK, "{}", resp.body);
    resp.body
}

/// Creates a draft series dated today (2026-11-12), returns its edit path.
async fn new_series(app: &mut TestApp) -> String {
    let page = app.get("/edition/new/serie").await;
    let csrf = page.csrf();
    let resp = app
        .post(
            "/edition/new/serie",
            &[
                ("csrf", &csrf),
                ("f.title", "Été"),
                ("f.date", "2026-11-12"),
            ],
        )
        .await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER);
    resp.location().to_string()
}

#[tokio::test]
async fn oldest_shooting_date_is_proposed_for_a_draft() {
    let mut app = TestApp::new().await;
    app.login().await;
    let path = new_series(&mut app).await;
    let page = app.get(&path).await;
    assert!(page.body.contains("data-exif-field=\"f-date\""));
    let csrf = page.csrf();
    let json = upload(&mut app, "ete", &csrf, Some("2026:07:20 07:00:15"), "a.jpg").await;
    assert!(json.contains("\"taken\":\"2026-07-20\""), "{json}");
    upload(&mut app, "ete", &csrf, Some("2026:07:18 06:30:00"), "b.jpg").await;
    upload(&mut app, "ete", &csrf, None, "c.jpg").await;

    let page = app.get(&path).await;
    let body = html_unescape(&page.body);
    assert!(
        body.contains("name=\"f.date\" value=\"2026-07-18\""),
        "{body}"
    );
    assert!(body.contains(
        "Date proposée d'après vos photos : prise de vue la plus ancienne, le 18 juillet 2026."
    ));

    let resp = app
        .post_fields(&path, &scrape_form(&page.body), "save")
        .await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);
    let index =
        std::fs::read_to_string(app.repo_dir().join("content/series/ete/index.md")).unwrap();
    assert!(index.contains("date: 2026-07-18\n"), "{index}");
}

#[tokio::test]
async fn no_proposal_for_published_entries_or_later_photos() {
    let mut app = TestApp::new().await;
    app.login().await;
    // Published entry: never.
    let page = app.get("/edition/edit/serie/foret-de-brume").await;
    assert!(!page.body.contains("data-exif-field"));
    upload(
        &mut app,
        "foret-de-brume",
        &page.csrf(),
        Some("2020:01:01 10:00:00"),
        "a.jpg",
    )
    .await;
    let body = html_unescape(&app.get("/edition/edit/serie/foret-de-brume").await.body);
    assert!(body.contains("name=\"f.date\" value=\"2026-09-03\""));
    assert!(!body.contains("Date proposée"));

    // Draft whose date is already older than the photos: unchanged.
    let path = new_series(&mut app).await;
    let page = app.get(&path).await;
    let mut fields = scrape_form(&page.body);
    common::set_field(&mut fields, "f.date", "2026-01-01");
    app.post_fields(&path, &fields, "save").await;
    let page = app.get(&path).await;
    upload(
        &mut app,
        "ete",
        &page.csrf(),
        Some("2026:07:20 07:00:15"),
        "a.jpg",
    )
    .await;
    let body = html_unescape(&app.get(&path).await.body);
    assert!(
        body.contains("name=\"f.date\" value=\"2026-01-01\""),
        "{body}"
    );
    assert!(!body.contains("Date proposée"));
}

#[tokio::test]
async fn photos_without_date_propose_nothing() {
    let mut app = TestApp::new().await;
    app.login().await;
    let path = new_series(&mut app).await;
    let page = app.get(&path).await;
    upload(&mut app, "ete", &page.csrf(), None, "a.jpg").await;
    let body = html_unescape(&app.get(&path).await.body);
    assert!(body.contains("name=\"f.date\" value=\"2026-11-12\""));
    assert!(!body.contains("Date proposée"));
}
