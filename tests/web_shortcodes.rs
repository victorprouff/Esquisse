//! Shortcodes in the edit form (step 5.1): warning when the saved text cites
//! a photo the folder does not have, confirmation before removing a photo
//! the text shows.

mod common;

use axum::http::StatusCode;
use common::{TestApp, html_unescape, scrape_form, set_field};

const EDIT: &str = "/edition/edit/page/carnet-vexin";

async fn form(app: &mut TestApp) -> Vec<(String, String)> {
    let page = app.get(EDIT).await;
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    scrape_form(&page.body)
}

fn body_of(fields: &[(String, String)]) -> String {
    fields
        .iter()
        .find(|(k, _)| k == "body")
        .map(|(_, v)| v.clone())
        .unwrap()
}

#[tokio::test]
async fn saving_a_text_citing_a_missing_photo_warns() {
    let mut app = TestApp::new().await;
    app.login().await;

    // A plain change: the notebook's photos all exist, no warning.
    let mut fields = form(&mut app).await;
    set_field(&mut fields, "f.title", "Carnet d'affût, revu");
    let resp = app.post_fields(EDIT, &fields, "save").await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);
    assert!(!resp.location().contains("missing"), "{}", resp.location());

    // A photo that is not in the folder: saved, with a warning.
    let mut fields = form(&mut app).await;
    let body = body_of(&fields);
    set_field(
        &mut fields,
        "body",
        &format!("{body}\r\n{{{{< photo \"absente.jpeg\" >}}}}\r\n"),
    );
    let resp = app.post_fields(EDIT, &fields, "save").await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);
    let location = resp.location().to_string();
    assert!(location.contains("missing=absente.jpeg"), "{location}");
    let index = app.get(&location).await;
    let html = html_unescape(&index.body);
    assert!(html.contains("le texte cite des photos introuvables dans son dossier (absente.jpeg)"));
    // Saved all the same.
    let raw =
        std::fs::read_to_string(app.repo_dir().join("content/carnet-vexin/index.md")).unwrap();
    assert!(raw.contains("{{< photo \"absente.jpeg\" >}}"));
}

#[tokio::test]
async fn removing_a_photo_placed_in_the_text_asks_first() {
    let mut app = TestApp::new().await;
    app.login().await;
    let fields = form(&mut app).await;

    // DSCF135 is placed twice in the text: the removal waits.
    let page = app
        .post_fields(EDIT, &fields, "ph-remove:DSCF135.jpeg")
        .await;
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    let html = html_unescape(&page.body);
    assert!(html.contains("La photo « DSCF135.jpeg » est aussi placée dans le texte"));
    let after = scrape_form(&page.body);
    assert!(
        after
            .iter()
            .any(|(k, v)| k == "ph.src" && v == "DSCF135.jpeg")
    );

    // "Garder la photo": nothing changes.
    let kept = app.post_fields(EDIT, &after, "ph-keep:DSCF135.jpeg").await;
    assert!(!html_unescape(&kept.body).contains("est aussi placée dans le texte"));
    assert!(
        scrape_form(&kept.body)
            .iter()
            .any(|(k, v)| k == "ph.src" && v == "DSCF135.jpeg")
    );

    // "Retirer quand même": removed from the list.
    let removed = app
        .post_fields(EDIT, &after, "ph-remove-anyway:DSCF135.jpeg")
        .await;
    assert_eq!(removed.status, StatusCode::OK);
    assert!(
        !scrape_form(&removed.body)
            .iter()
            .any(|(k, v)| k == "ph.src" && v == "DSCF135.jpeg")
    );

    // A photo the text does not show goes at once.
    let gone = app
        .post_fields(EDIT, &fields, "ph-remove:DSCF136.jpeg")
        .await;
    assert!(!html_unescape(&gone.body).contains("est aussi placée dans le texte"));
    assert!(
        !scrape_form(&gone.body)
            .iter()
            .any(|(k, v)| k == "ph.src" && v == "DSCF136.jpeg")
    );

    // The text as typed counts, even unsaved: once the block is gone from
    // the text, the photo goes without a question.
    let mut edited = fields.clone();
    let body = body_of(&edited)
        .replace("{{< photo \"DSCF135.jpeg\" >}}", "")
        .replace(
            "{{< photo src=\"DSCF135.jpeg\" legende=`Il a dit \"non\"` >}}",
            "",
        );
    set_field(&mut edited, "body", &body);
    let page = app
        .post_fields(EDIT, &edited, "ph-remove:DSCF135.jpeg")
        .await;
    assert!(!html_unescape(&page.body).contains("est aussi placée dans le texte"));
}
