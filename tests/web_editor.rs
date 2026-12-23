//! The text editor in the edit form (step 5.3): the page loads it where the
//! text can be changed, keeps the plain text area (used without the script,
//! and always the one that is sent), and the text area's contract does not
//! change: every entry of the test site sent back unchanged makes no commit.

mod common;

use axum::http::StatusCode;
use common::{FilePart, TestApp, VICTOR_PASSWORD, git, html_unescape, scrape_form, set_field};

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

/// Step 5.4: the page gives the editor the theme's photo and gallery
/// blocks, as JSON in `data-shortcodes` on the form.
#[tokio::test]
async fn the_page_gives_the_editor_its_blocks() {
    let mut app = TestApp::new().await;
    app.login().await;
    let page = app.get("/edition/edit/page/carnet-vexin").await;
    let raw = page
        .body
        .split("data-shortcodes=\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .expect("data-shortcodes sur le formulaire");
    let decls: serde_json::Value = serde_json::from_str(&html_unescape(raw)).expect("JSON");
    let decls = decls.as_array().unwrap();
    let ids: Vec<&str> = decls.iter().map(|d| d["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["galerie", "photo"]);
    let photo = &decls[1];
    assert_eq!(photo["kind"], "photo");
    assert_eq!(photo["src"], "src");
    assert_eq!(photo["caption"], "legende");
    assert_eq!(photo["params"][0]["id"], "taille");
    assert_eq!(photo["params"][0]["options"][2]["value"], "pleine");
    assert_eq!(photo["params"][0]["options"][2]["label"], "Bord à bord");
    assert_eq!(decls[0]["kind"], "gallery");
    assert!(decls[0]["src"].is_null());
    assert_eq!(decls[0]["inner"], false);
    assert_eq!(decls[0]["insert"], true);
}

/// Step 5.4: a photo sent from a block's sheet (same route as the photo
/// manager), then the block the editor writes: the commit has the text,
/// the photo file, and the photo in the entry's `photos` list.
#[tokio::test]
async fn a_block_inserted_with_a_new_photo_is_published_with_it() {
    let mut app = TestApp::new().await;
    app.login().await;
    let path = "/edition/edit/page/carnet-vexin";
    let page = app.get(path).await;
    let csrf = page.csrf();
    let sent = app
        .post_multipart(
            "/edition/photos/page/carnet-vexin",
            &[],
            vec![FilePart {
                field: "photo",
                filename: "aube.jpg",
                bytes: common::jpeg(400, 300, None),
            }],
            &[("x-csrf-token", &csrf), ("accept", "application/json")],
        )
        .await;
    assert_eq!(sent.status, StatusCode::OK, "{}", sent.body);
    assert!(sent.body.contains("\"name\":\"aube.jpg\""), "{}", sent.body);

    // The page now lists the pending photo (the editor's catalog).
    let page = app.get(path).await;
    assert!(page.body.contains("data-src=\"aube.jpg\""));
    let mut fields = scrape_form(&page.body);
    let body = fields.iter().find(|(k, _)| k == "body").unwrap().1.clone();
    // What insertBlock writes after the last paragraph (editor/test/blocks.test.js).
    let block = "{{< photo src=\"aube.jpg\" legende=\"Au matin\" taille=\"pleine\" >}}";
    let new_body = format!("{}\n\n{block}\n", body.trim_end_matches('\n'));
    set_field(&mut fields, "body", &new_body);
    let before = app.site.remote_log().len();
    let resp = app.post_fields(path, &fields, "publish").await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);
    assert!(!resp.location().contains("missing"), "{}", resp.location());
    assert_eq!(app.site.remote_log().len(), before + 1, "un commit");

    let dir = app.repo_dir().join("content/carnet-vexin");
    let index = std::fs::read_to_string(dir.join("index.md")).unwrap();
    assert!(index.ends_with(&format!("\n\n{block}\n")), "{index}");
    assert!(index.contains("  - src: aube.jpg\n"), "{index}");
    assert!(dir.join("aube.jpg").is_file());
    let files = git(
        &app.repo_dir(),
        &["show", "--name-only", "--format=", "HEAD"],
    );
    assert!(files.contains("content/carnet-vexin/aube.jpg"), "{files}");
    assert!(files.contains("content/carnet-vexin/index.md"), "{files}");
}

/// Step 5.5: without the script, the page is a complete form: the plain
/// text area (Source mode's equivalent) is sent and saved as typed, and
/// « Aperçu » opens the compiled page in a new tab.
#[tokio::test]
async fn the_page_works_without_the_script() {
    let mut app = TestApp::new().await;
    app.login().await;
    let path = "/edition/edit/page/carnet-vexin";
    let page = app.get(path).await;
    assert!(page.body.contains("<textarea"), "zone de texte");
    assert!(page.body.contains("name=\"body\""), "zone de texte envoyée");
    let preview = page
        .body
        .split("<button")
        .find(|b| b.contains("id=\"preview-button\""))
        .expect("bouton Aperçu");
    assert!(preview.contains("formtarget=\"_blank\""), "{preview}");
    assert!(
        preview.contains("formaction=\"/edition/preview/"),
        "{preview}"
    );

    let mut fields = scrape_form(&page.body);
    let body = fields.iter().find(|(k, _)| k == "body").unwrap().1.clone();
    let typed = body.replacen(
        "{{< photo \"DSCF135.jpeg\" >}}",
        "{{< photo src=\"DSCF135.jpeg\" taille=\"large\" >}}",
        1,
    );
    assert_ne!(typed, body);
    set_field(&mut fields, "body", &typed);
    let resp = app.post_fields(path, &fields, "publish").await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);
    let index =
        std::fs::read_to_string(app.repo_dir().join("content/carnet-vexin/index.md")).unwrap();
    // Sent as a browser sends a text area (\r\n); saved with the file's \n.
    assert!(index.ends_with(&typed.replace("\r\n", "\n")), "{index}");
    let diff = git(&app.repo_dir(), &["show", "--format=", "-U0", "HEAD"]);
    let changed: Vec<&str> = diff
        .lines()
        .filter(|l| {
            (l.starts_with('+') || l.starts_with('-'))
                && !l.starts_with("+++")
                && !l.starts_with("---")
        })
        .collect();
    assert_eq!(
        changed,
        [
            "-{{< photo \"DSCF135.jpeg\" >}}",
            "+{{< photo src=\"DSCF135.jpeg\" taille=\"large\" >}}"
        ]
    );
}
