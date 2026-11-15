//! Photo manager in the edit form, without JavaScript (step 3.4).

mod common;

use axum::http::StatusCode;
use common::{FilePart, TestApp, git, html_unescape, scrape_form, set_field};

const PATH: &str = "/edition/edit/serie/printemps";
const DIR: &str = "content/series/printemps";

/// A series with three listed photos (a, b, c) and one unlisted file (d).
async fn app_with_series() -> TestApp {
    let mut app = TestApp::new().await;
    let index = "---\ntitle: \"Printemps\"\ndate: 2026-04-02\nphotos:\n  - src: a.jpg\n    title: Alpha\n    alt: \"texte alternatif\"\n  - src: b.jpg\n  - src: c.jpg\n    caption: Gamma\n---\nTexte.\n";
    let mut files: Vec<(String, Vec<u8>)> =
        vec![(format!("{DIR}/index.md"), index.as_bytes().to_vec())];
    for n in ["a", "b", "c", "d"] {
        files.push((format!("{DIR}/{n}.jpg"), common::jpeg(120, 90, None)));
    }
    let refs: Vec<(&str, Vec<u8>)> = files.iter().map(|(p, b)| (p.as_str(), b.clone())).collect();
    app.site.commit_files_elsewhere(&refs, "série de test");
    app.login().await;
    app
}

fn order(html: &str) -> Vec<String> {
    scrape_form(html)
        .into_iter()
        .filter(|(k, _)| k == "ph.src")
        .map(|(_, v)| v)
        .collect()
}

#[tokio::test]
async fn manager_shows_listed_and_unlisted_photos() {
    let mut app = app_with_series().await;
    let page = app.get(PATH).await;
    assert_eq!(page.status, StatusCode::OK);
    assert_eq!(order(&page.body), ["a.jpg", "b.jpg", "c.jpg"]);
    let body = html_unescape(&page.body);
    assert!(body.contains("Photos du dossier non publiées"));
    assert!(body.contains("value=\"ph-add:d.jpg\""));
    assert!(body.contains("name=\"ph.title\" value=\"Alpha\""));
    assert!(body.contains("value=\"ph-up:a.jpg\""));
    // The first submit button of the form is the hidden default one (Enter).
    let form = &page.body[page.body.find("<form method=\"post\"").unwrap()..];
    let first_submit = form.find("type=\"submit\"").unwrap();
    assert!(
        form[first_submit..]
            .starts_with("type=\"submit\" name=\"action\" value=\"save\" class=\"default-submit\"")
    );
    assert!(page.body.contains("/static/photos.js"));
    assert_eq!(
        app.get("/edition/static/photos.js").await.status,
        StatusCode::OK
    );
}

#[tokio::test]
async fn actions_reorder_without_saving_and_keep_the_input() {
    let mut app = app_with_series().await;
    let page = app.get(PATH).await;
    let mut fields = scrape_form(&page.body);
    set_field(&mut fields, "f.location", "Saisie en cours");
    let before = app.site.remote_log().len();

    let resp = app.post_fields(PATH, &fields, "ph-down:a.jpg").await;
    assert_eq!(resp.status, StatusCode::OK, "{}", resp.body);
    assert_eq!(order(&resp.body), ["b.jpg", "a.jpg", "c.jpg"]);
    assert!(html_unescape(&resp.body).contains("value=\"Saisie en cours\""));
    let fields = scrape_form(&resp.body);
    let resp = app.post_fields(PATH, &fields, "ph-up:c.jpg").await;
    assert_eq!(order(&resp.body), ["b.jpg", "c.jpg", "a.jpg"]);
    let fields = scrape_form(&resp.body);
    let resp = app.post_fields(PATH, &fields, "ph-add:d.jpg").await;
    assert_eq!(order(&resp.body), ["b.jpg", "c.jpg", "a.jpg", "d.jpg"]);
    assert!(!html_unescape(&resp.body).contains("value=\"ph-add:d.jpg\""));
    assert_eq!(app.site.remote_log().len(), before, "rien n'est enregistré");
}

#[tokio::test]
async fn saving_writes_order_cover_titles_and_deletes_removed_files() {
    let mut app = app_with_series().await;
    let page = app.get(PATH).await;
    let fields = scrape_form(&page.body);
    let resp = app.post_fields(PATH, &fields, "ph-cover:b.jpg").await;
    let fields = scrape_form(&resp.body);
    let resp = app.post_fields(PATH, &fields, "ph-remove:a.jpg").await;
    assert_eq!(order(&resp.body), ["b.jpg", "c.jpg"]);
    let mut fields = scrape_form(&resp.body);
    // Title of the first remaining photo (b).
    set_field(&mut fields, "ph.title", "Bêta : le retour");
    let resp = app.post_fields(PATH, &fields, "save").await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);

    let index = std::fs::read_to_string(app.repo_dir().join(DIR).join("index.md")).unwrap();
    assert_eq!(
        index,
        "---\ntitle: \"Printemps\"\ndate: 2026-04-02\nphotos:\n  - src: b.jpg\n    title: \"Bêta : le retour\"\n  - src: c.jpg\n    caption: Gamma\ncover: \"b.jpg\"\n---\nTexte.\n"
    );
    assert!(
        !app.repo_dir().join(DIR).join("a.jpg").exists(),
        "fichier retiré supprimé"
    );
    assert!(
        app.repo_dir().join(DIR).join("d.jpg").exists(),
        "fichier hors liste intact"
    );
    let log = app.site.remote_log();
    assert_eq!(
        log[0],
        "Michel Prouff <michel@example.fr>|Michel : modification de la série « Printemps » (1 photo retirée)"
    );
    let files = git(
        &app.site.remote,
        &["show", "--name-status", "--format=", "main"],
    );
    assert!(
        files.contains("D\tcontent/series/printemps/a.jpg"),
        "{files}"
    );
    assert!(git(&app.repo_dir(), &["status", "--porcelain"]).is_empty());
}

#[tokio::test]
async fn untouched_manager_changes_nothing() {
    let mut app = app_with_series().await;
    let page = app.get(PATH).await;
    let before = app.site.remote_log().len();
    let resp = app
        .post_fields(PATH, &scrape_form(&page.body), "save")
        .await;
    assert_eq!(resp.location(), "/edition/?ok=unchanged", "{}", resp.body);
    assert_eq!(app.site.remote_log().len(), before);
}

#[tokio::test]
async fn pending_photos_can_be_ordered_and_removed() {
    let mut app = app_with_series().await;
    let page = app.get(PATH).await;
    let csrf = page.csrf();
    for name in ["neuve.jpg", "autre.jpg"] {
        app.post_multipart(
            "/edition/photos/serie/printemps",
            &[],
            vec![FilePart {
                field: "photo",
                filename: name,
                bytes: common::jpeg(200, 150, None),
            }],
            &[("x-csrf-token", &csrf), ("accept", "application/json")],
        )
        .await;
    }
    let page = app.get(PATH).await;
    assert_eq!(
        order(&page.body),
        ["a.jpg", "b.jpg", "c.jpg", "neuve.jpg", "autre.jpg"]
    );
    let fields = scrape_form(&page.body);
    let resp = app.post_fields(PATH, &fields, "ph-remove:autre.jpg").await;
    let pending = app.site.data_dir().join("pending/serie/printemps/michel");
    assert!(
        !pending.join("autre.jpg").exists(),
        "photo en attente effacée"
    );
    let fields = scrape_form(&resp.body);
    let resp = app.post_fields(PATH, &fields, "ph-up:neuve.jpg").await;
    let resp = app
        .post_fields(PATH, &scrape_form(&resp.body), "ph-cover:neuve.jpg")
        .await;
    let resp = app
        .post_fields(PATH, &scrape_form(&resp.body), "publish")
        .await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);
    let index = std::fs::read_to_string(app.repo_dir().join(DIR).join("index.md")).unwrap();
    assert!(
        index.contains("photos:\n  - src: a.jpg\n    title: Alpha\n    alt: texte alternatif\n  - src: b.jpg\n  - src: neuve.jpg\n  - src: c.jpg\n    caption: Gamma\ncover: \"neuve.jpg\"\n"),
        "{index}"
    );
    assert!(app.repo_dir().join(DIR).join("neuve.jpg").is_file());
    assert!(!app.repo_dir().join(DIR).join("autre.jpg").exists());
    assert!(!pending.exists());
}

#[tokio::test]
async fn photo_actions_need_the_lock() {
    let mut app = app_with_series().await;
    let page = app.get(PATH).await; // Michel holds the lock.
    let fields = scrape_form(&page.body);
    app.cookies.clear();
    app.login_as("victor", common::VICTOR_PASSWORD).await;
    let csrf = app.csrf().await;
    let mut fields = fields;
    set_field(&mut fields, "csrf", &csrf);
    let resp = app.post_fields(PATH, &fields, "ph-remove:a.jpg").await;
    assert_eq!(resp.status, StatusCode::CONFLICT);
}

/// Series written before `photos` existed: Esquisse must show what the
/// theme publishes (every image of the folder), not "nothing published".
#[tokio::test]
async fn unmigrated_series_shows_what_the_site_publishes() {
    let mut app = TestApp::new().await;
    app.login().await;
    let path = "/edition/edit/serie/renards-a-l-aube";
    let page = app.get(path).await;
    let expected: Vec<String> = (1..=8).map(|i| format!("photo-0{i}.jpg")).collect();
    assert_eq!(order(&page.body), expected);
    let body = html_unescape(&page.body);
    assert!(
        !body.contains("Photos du dossier non publiées"),
        "rien n'est « non publié »"
    );
    assert!(body.contains("pas encore de liste de photos"));
    assert!(
        body.contains("name=\"ph.title\" value=\"La renarde\""),
        "titres repris de resources"
    );
    assert!(body.contains("is-cover"), "couverture affichée");

    // Saving without touching the photos writes no list.
    let before = app.site.remote_log().len();
    let resp = app
        .post_fields(path, &scrape_form(&page.body), "save")
        .await;
    assert_eq!(resp.location(), "/edition/?ok=unchanged", "{}", resp.body);
    assert_eq!(app.site.remote_log().len(), before);

    // A real change writes the complete list: the site keeps its 8 photos.
    let page = app.get(path).await;
    let resp = app
        .post_fields(path, &scrape_form(&page.body), "ph-up:photo-08.jpg")
        .await;
    let resp = app
        .post_fields(path, &scrape_form(&resp.body), "save")
        .await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);
    let index = std::fs::read_to_string(
        app.repo_dir()
            .join("content/series/renards-a-l-aube/index.md"),
    )
    .unwrap();
    let doc = esquisse::content::Document::parse(index).unwrap();
    let list = esquisse::content::photos::read(&doc).unwrap();
    let names: Vec<&str> = list.iter().map(|p| p.src.as_str()).collect();
    assert_eq!(names.len(), 8);
    assert_eq!(names[6], "photo-08.jpg");
    assert_eq!(list[2].title, "La renarde");
    assert_eq!(
        esquisse::content::photos::read_cover(&doc).as_deref(),
        Some("photo-03.jpg")
    );
    assert!(doc.get(&["resources"]).is_some(), "resources intacte");
    let files = git(
        &app.site.remote,
        &["show", "--name-only", "--format=", "main"],
    );
    assert_eq!(
        files.trim(),
        "content/series/renards-a-l-aube/index.md",
        "aucun fichier supprimé"
    );
}
