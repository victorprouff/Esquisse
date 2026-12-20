//! The text editor in the edit form (step 5.3): the page loads it where the
//! text can be changed, keeps the plain text area (used without the script,
//! and always the one that is sent), and the text area's contract does not
//! change: every entry of the test site sent back unchanged makes no commit.

mod common;

use axum::http::StatusCode;
use common::{TestApp, VICTOR_PASSWORD, git, scrape_form};

/// Every editable page of the list: entries and single pages.
async fn editable_pages(app: &mut TestApp) -> Vec<String> {
    let index = app.get("/edition/").await;
    let mut pages: Vec<String> = index
        .body
        .split("href=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .filter(|href| href.starts_with("/edition/edit/") || href.starts_with("/edition/single/"))
        .map(str::to_string)
        .collect();
    pages.sort();
    pages.dedup();
    pages
}

#[tokio::test]
async fn every_entry_sent_back_unchanged_makes_no_commit() {
    let mut app = TestApp::new().await;
    app.login().await;
    let pages = editable_pages(&mut app).await;
    assert!(pages.len() >= 6, "{pages:?}");
    let mut with_text = 0;
    for path in &pages {
        let page = app.get(path).await;
        assert_eq!(page.status, StatusCode::OK, "{path}");
        if page.body.contains("class=\"body-text\"") {
            with_text += 1;
        }
        let fields = scrape_form(&page.body);
        let before = app.site.remote_log().len();
        let resp = app.post_fields(path, &fields, "save").await;
        assert_eq!(resp.status, StatusCode::SEE_OTHER, "{path} : {}", resp.body);
        assert_eq!(resp.location(), "/edition/?ok=unchanged", "{path}");
        assert_eq!(app.site.remote_log().len(), before, "{path}");
    }
    assert!(with_text >= 5, "pages avec un texte : {with_text}");
    assert!(git(&app.repo_dir(), &["status", "--porcelain"]).is_empty());
}

#[tokio::test]
async fn the_page_loads_the_editor_and_keeps_the_text_area() {
    let mut app = TestApp::new().await;
    app.login().await;
    let page = app.get("/edition/edit/page/carnet-vexin").await;
    assert_eq!(page.status, StatusCode::OK);
    // The editor, deferred, from Esquisse itself.
    assert!(
        page.body.contains("/edition/static/editor.js?v="),
        "script de l'éditeur"
    );
    // The text area stays: without the script it is the text field, with it
    // it is hidden and still sent.
    assert!(
        page.body
            .contains("<textarea id=\"body\" name=\"body\" class=\"body-text\"")
    );
    // The nonce the editor gives to its one <style> element.
    assert!(page.body.contains("<meta name=\"csp-nonce\" content=\""));

    // Someone else edits (Michel opened the page above): read-only page
    // for Victor, no editor.
    app.cookies.clear();
    app.login_as("victor", VICTOR_PASSWORD).await;
    let locked = app.get("/edition/edit/page/carnet-vexin").await;
    assert_eq!(locked.status, StatusCode::OK);
    assert!(locked.body.contains(" readonly"), "page en lecture seule");
    assert!(!locked.body.contains("static/editor.js"));
}
