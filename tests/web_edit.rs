//! Edit form of an entry (step 2.2): generated fields and validation.

mod common;

use axum::http::StatusCode;
use common::{TestApp, html_unescape};

#[tokio::test]
async fn form_is_generated_from_the_contract() {
    let mut app = TestApp::new().await;
    app.login().await;
    let resp = app.get("/edition/edit/serie/renards-a-l-aube").await;
    assert_eq!(resp.status, StatusCode::OK, "{}", resp.body);
    let body = html_unescape(&resp.body);
    assert!(body.contains("<h1>Renards à l'aube"));
    assert!(body.contains("name=\"f.title\" value=\"Renards à l'aube\" required"));
    assert!(
        body.contains("type=\"date\" id=\"f-date\" name=\"f.date\" value=\"2026-10-12\" required")
    );
    assert!(body.contains("name=\"f.location\" value=\"Vexin, Val-d'Oise\""));
    assert!(body.contains("Ex. : Vexin, Val-d'Oise"), "aide affichée");
    // List: one item per line.
    assert!(
        body.contains(
            "name=\"f.tags\" rows=\"3\" data-saved=\"renards\naffût\">\nrenards\naffût</textarea>"
        ),
        "{body}"
    );
    // Nested key.
    assert!(body.contains("id=\"f-fediverse-tootId\" name=\"f.fediverse.tootId\" value=\"\""));
    // Body textarea, with the newline that protects a leading blank line.
    assert!(body.contains("class=\"body-text\" rows=\"14\">\nTrois matins d'affût"));
    // Published entry: both actions, and a cancel button.
    // Published entry: a single action, which updates the site.
    assert!(!body.contains(">Enregistrer</button>"));
    assert!(body.contains(
        "value=\"save\" class=\"button button-primary\">Publier les modifications</button>"
    ));
    assert!(body.contains("value=\"cancel\""));
    assert!(body.contains("name=\"base\" value=\""));
    assert!(body.contains("href=\"/edition/delete/serie/renards-a-l-aube\""));
}

#[tokio::test]
async fn choice_number_and_textarea_fields() {
    let mut app = TestApp::new().await;
    app.login().await;
    let body = html_unescape(&app.get("/edition/edit/page/carnet-vexin").await.body);
    assert!(
        body.contains("<option value=\"\">Texte (par défaut)</option>"),
        "{body}"
    );
    assert!(body.contains("<option value=\"page\" selected>Texte, avec galeries"));
    assert!(body.contains("<option value=\"main\" selected>Oui, menu principal</option>"));
    assert!(body.contains("<option value=\"\">Non</option>"));
    assert!(body.contains("type=\"number\" step=\"1\" inputmode=\"numeric\" id=\"f-weight\" name=\"f.weight\" value=\"15\""));
    assert!(body.contains("name=\"f.description\" rows=\"3\">\n</textarea>"));
    // Shortcodes in the body are shown as is.
    assert!(body.contains("{{< galerie \"DSCF131.jpeg, DSCF132.jpeg, DSCF133.jpeg\" >}}"));
}

#[tokio::test]
async fn validation_errors_keep_the_input() {
    let mut app = TestApp::new().await;
    app.login().await;
    let page = app.get("/edition/edit/serie/foret-de-brume").await;
    let csrf = page.csrf();
    let base = common::hidden_value(&page.body, "base").unwrap();
    let resp = app
        .post(
            "/edition/edit/serie/foret-de-brume",
            &[
                ("csrf", &csrf),
                ("base", &base),
                ("action", "save"),
                ("f.title", "   "),
                ("f.date", "2026-13-45"),
                ("f.location", "Saisie à garder"),
                ("body", "Texte modifié, à garder aussi."),
            ],
        )
        .await;
    assert_eq!(resp.status, StatusCode::UNPROCESSABLE_ENTITY);
    let body = html_unescape(&resp.body);
    assert!(body.contains("Certains champs sont à corriger."));
    assert!(body.contains("Ce champ est obligatoire."));
    assert!(body.contains("Date invalide (format attendu : AAAA-MM-JJ)."));
    assert!(body.contains("value=\"Saisie à garder\""));
    assert!(body.contains(">\nTexte modifié, à garder aussi.</textarea>"));
    // Nothing written.
    let file = std::fs::read_to_string(
        app.repo_dir()
            .join("content/series/foret-de-brume/index.md"),
    )
    .unwrap();
    assert!(file.contains("location: \"Forêt de Rambouillet\""));
}

#[tokio::test]
async fn single_pages_have_a_form() {
    let mut app = TestApp::new().await;
    app.login().await;
    let resp = app.get("/edition/single/accueil").await;
    assert_eq!(resp.status, StatusCode::OK);
    let body = html_unescape(&resp.body);
    assert!(body.contains("name=\"f.title\" value=\"Accueil\""));
    assert!(body.contains("name=\"f.description\""));
    assert!(body.contains("Renards au petit matin"));
    assert!(
        !body.contains("/delete/"),
        "pas de suppression d'une page unique"
    );
}

#[tokio::test]
async fn unknown_or_forbidden_entries() {
    let mut app = TestApp::new().await;
    app.login().await;
    for path in [
        "/edition/edit/serie/absente",
        "/edition/edit/inconnu/foret-de-brume",
        "/edition/edit/serie/..",
        "/edition/edit/serie/..%2F..%2Fhugo.toml",
        "/edition/edit/serie/_index.md",
        "/edition/edit/page/series",
        "/edition/edit/serie/.git",
        "/edition/single/inconnue",
    ] {
        let resp = app.get(path).await;
        assert_eq!(resp.status, StatusCode::NOT_FOUND, "{path}");
    }
    let resp = app.get("/edition/edit/page/archives").await;
    assert_eq!(resp.status, StatusCode::CONFLICT);
    assert!(html_unescape(&resp.body).contains("Non modifiable ici"));
}

#[tokio::test]
async fn readonly_complex_values() {
    let mut app = TestApp::new().await;
    std::fs::write(
        app.repo_dir()
            .join("content/series/nuits-urbaines/index.md"),
        "---\ntitle: \"Nuits\"\ndate: 2026-05-02\ntags:\n  ville: oui\n---\nx\n",
    )
    .unwrap();
    app.login().await;
    let body = html_unescape(&app.get("/edition/edit/serie/nuits-urbaines").await.body);
    assert!(
        body.contains("Valeur trop complexe pour ce formulaire"),
        "{body}"
    );
    assert!(!body.contains("name=\"f.tags\""));
}

/// The title and the date share a line; the summary comes before the
/// keywords, whatever the contract's order; the list carries its saved
/// value for the labels (static/fields.js).
#[tokio::test]
async fn compact_form() {
    let mut app = TestApp::new().await;
    // A contract with the keywords and the date in other places.
    let path = app.repo_dir().join("themes/galerie/cms.toml");
    let contract = std::fs::read_to_string(&path).unwrap();
    let table = |id: &str| {
        let at = contract.find(&format!("  id = \"{id}\"\n")).unwrap();
        let start = contract[..at].rfind("  [[types.fields]]").unwrap();
        let end = start + contract[start..].find("\n\n").unwrap() + 2;
        contract[start..end].to_string()
    };
    let (title, date, tags) = (table("title"), table("date"), table("tags"));
    let moved = contract
        .replacen(&date, "", 1)
        .replacen(&tags, "", 1)
        .replacen(&title, &format!("{tags}{title}"), 1)
        .replacen(
            &table("description"),
            &format!("{}{date}", table("description")),
            1,
        );
    std::fs::write(&path, moved).unwrap();
    app.login().await;
    let page = app.get("/edition/edit/serie/renards-a-l-aube").await;
    let body = &page.body;
    let at = |s: &str| body.find(s).unwrap_or_else(|| panic!("{s} : {body}"));
    assert!(at("class=\"field-row\"") < at("id=\"f-title\""));
    assert!(at("id=\"f-title\"") < at("id=\"f-date\""));
    assert!(at("id=\"f-date\"") < at("id=\"f-location\""));
    assert!(at("id=\"f-description\"") < at("id=\"f-tags\""));
    assert_eq!(body.matches("class=\"field-row\"").count(), 1);
    assert!(body.contains("name=\"f.tags\" rows=\"3\" data-saved=\""));
    assert!(body.contains("/edition/static/fields.js?v="));
    let script = app.get("/edition/static/fields.js").await;
    assert_eq!(script.status, StatusCode::OK);
}
