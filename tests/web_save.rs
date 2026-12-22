//! Saving and publishing (step 2.3).

mod common;

use axum::http::StatusCode;
use common::{TestApp, git, hidden_value, html_unescape};

const FORET: &str = "content/series/foret-de-brume/index.md";

/// Opens the edit form and returns its fields as a browser would send them.
async fn form_fields(app: &mut TestApp, path: &str) -> Vec<(String, String)> {
    let page = app.get(path).await;
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    let html = &page.body;
    let mut fields = vec![
        ("csrf".to_string(), page.csrf()),
        ("base".to_string(), hidden_value(html, "base").unwrap()),
    ];
    // Inputs with a value attribute.
    for chunk in html.split("<input").skip(1) {
        let tag = &chunk[..chunk.find('>').unwrap()];
        let Some(name) = attr(tag, "name") else {
            continue;
        };
        if !name.starts_with("f.") {
            continue;
        }
        if tag.contains("type=\"checkbox\"") {
            if tag.contains(" checked") {
                fields.push((name, "on".into()));
            }
            continue;
        }
        fields.push((name, attr(tag, "value").unwrap_or_default()));
    }
    // Textareas (the first newline after the tag is not part of the value).
    for chunk in html.split("<textarea").skip(1) {
        let tag_end = chunk.find('>').unwrap();
        let tag = &chunk[..tag_end];
        let Some(name) = attr(tag, "name") else {
            continue;
        };
        let content = &chunk[tag_end + 1..chunk.find("</textarea>").unwrap()];
        let content = content.strip_prefix('\n').unwrap_or(content);
        fields.push((name, html_unescape(content).replace('\n', "\r\n")));
    }
    // Selects: the selected option.
    for chunk in html.split("<select").skip(1) {
        let tag = &chunk[..chunk.find('>').unwrap()];
        let Some(name) = attr(tag, "name") else {
            continue;
        };
        let body = &chunk[..chunk.find("</select>").unwrap()];
        let selected = body
            .split("<option")
            .skip(1)
            .find(|o| o.contains(" selected"))
            .and_then(|o| attr(o, "value"))
            .unwrap_or_default();
        fields.push((name, selected));
    }
    fields
}

fn attr(tag: &str, name: &str) -> Option<String> {
    let marker = format!("{name}=\"");
    let start = tag.find(&marker)? + marker.len();
    let end = tag[start..].find('"')? + start;
    Some(html_unescape(&tag[start..end]))
}

fn set(fields: &mut Vec<(String, String)>, name: &str, value: &str) {
    match fields.iter_mut().find(|(k, _)| k == name) {
        Some((_, v)) => *v = value.to_string(),
        None => fields.push((name.to_string(), value.to_string())),
    }
}

async fn submit(
    app: &mut TestApp,
    path: &str,
    fields: &[(String, String)],
    action: &str,
) -> common::TestResponse {
    let mut all: Vec<(&str, &str)> = fields
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    all.push(("action", action));
    app.post(path, &all).await
}

#[tokio::test]
async fn saving_a_title_makes_one_commit_touching_one_line() {
    let mut app = TestApp::new().await;
    app.login().await;
    let path = "/edition/edit/serie/foret-de-brume";
    let mut fields = form_fields(&mut app, path).await;
    set(&mut fields, "f.title", "Forêt dans la brume");
    let before = app.site.remote_log().len();
    let resp = submit(&mut app, path, &fields, "save").await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);
    assert_eq!(resp.location(), "/edition/?ok=saved");

    let log = app.site.remote_log();
    assert_eq!(log.len(), before + 1);
    assert_eq!(
        log[0],
        "Michel Prouff <michel@example.fr>|Michel : modification de la série « Forêt dans la brume »"
    );
    let files = git(
        &app.site.remote,
        &["show", "--name-only", "--format=", "main"],
    );
    assert_eq!(files.trim(), FORET);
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
    assert_eq!(
        changed,
        [
            "-title: \"Forêt de brume\"",
            "+title: \"Forêt dans la brume\""
        ]
    );

    let index = app.get("/edition/?ok=saved").await;
    assert!(html_unescape(&index.body).contains("Forêt dans la brume"));
    assert!(
        index
            .body
            .contains("Le site sera à jour dans une à deux minutes.")
    );
}

#[tokio::test]
async fn saving_without_change_makes_no_commit() {
    let mut app = TestApp::new().await;
    app.login().await;
    for path in [
        "/edition/edit/serie/renards-a-l-aube",
        "/edition/edit/page/carnet-vexin",
        "/edition/edit/page/lapinRenard",
        "/edition/single/accueil",
    ] {
        let fields = form_fields(&mut app, path).await;
        let before = app.site.remote_log().len();
        let resp = submit(&mut app, path, &fields, "save").await;
        assert_eq!(resp.status, StatusCode::SEE_OTHER, "{path} : {}", resp.body);
        assert_eq!(resp.location(), "/edition/?ok=unchanged", "{path}");
        assert_eq!(app.site.remote_log().len(), before, "{path}");
        let again = form_fields(&mut app, path).await;
        let resp = submit(&mut app, path, &again, "publish").await;
        assert_eq!(resp.location(), "/edition/?ok=unchanged", "{path}");
    }
    assert!(git(&app.repo_dir(), &["status", "--porcelain"]).is_empty());
    let index = app.get("/edition/?ok=unchanged").await;
    assert!(index.body.contains("Aucune modification."));
}

#[tokio::test]
async fn drafts_stay_drafts_until_published() {
    let mut app = TestApp::new().await;
    app.site.commit_elsewhere(
        "content/series/printemps/index.md",
        "---\ntitle: \"Printemps\"\ndate: 2026-11-12\ndraft: true\n---\n",
        "brouillon",
    );
    app.login().await;
    let path = "/edition/edit/serie/printemps";
    let page = app.get(path).await;
    assert!(page.body.contains(">Publier</button>"));
    assert!(page.body.contains(">Enregistrer</button>"));
    assert!(page.body.contains("badge-draft"));

    let mut fields = form_fields(&mut app, path).await;
    set(&mut fields, "f.location", "Vexin");
    let resp = submit(&mut app, path, &fields, "save").await;
    assert_eq!(resp.location(), "/edition/?ok=draft");
    let file =
        std::fs::read_to_string(app.repo_dir().join("content/series/printemps/index.md")).unwrap();
    assert!(file.contains("draft: true"));

    let fields = form_fields(&mut app, path).await;
    let resp = submit(&mut app, path, &fields, "publish").await;
    assert_eq!(resp.location(), "/edition/?ok=published");
    let file =
        std::fs::read_to_string(app.repo_dir().join("content/series/printemps/index.md")).unwrap();
    assert_eq!(
        file,
        "---\ntitle: \"Printemps\"\ndate: 2026-11-12\nlocation: \"Vexin\"\n---\n"
    );
    assert_eq!(
        app.site.remote_log()[0],
        "Michel Prouff <michel@example.fr>|Michel : publication de la série « Printemps »"
    );
    // Published: the button wording changes.
    assert!(
        app.get(path)
            .await
            .body
            .contains("Publier les modifications")
    );
}

#[tokio::test]
async fn change_made_elsewhere_is_detected_and_input_kept() {
    let mut app = TestApp::new().await;
    app.login().await;
    let path = "/edition/edit/serie/foret-de-brume";
    let mut fields = form_fields(&mut app, path).await;
    // Someone edits the same file from elsewhere meanwhile.
    let original = std::fs::read_to_string(app.repo_dir().join(FORET)).unwrap();
    app.site.commit_elsewhere(
        FORET,
        &original.replace("Rambouillet", "Fontainebleau"),
        "ailleurs",
    );
    set(&mut fields, "f.title", "Ma saisie précieuse");
    let resp = submit(&mut app, path, &fields, "save").await;
    assert_eq!(resp.status, StatusCode::CONFLICT, "{}", resp.body);
    let body = html_unescape(&resp.body);
    assert!(body.contains("Le site a été modifié ailleurs entre-temps : rechargez la page."));
    assert!(body.contains("value=\"Ma saisie précieuse\""));
    assert_eq!(app.site.remote_log()[0], "Test <test@example.fr>|ailleurs");
    assert!(git(&app.repo_dir(), &["status", "--porcelain"]).is_empty());
}

#[tokio::test]
async fn change_elsewhere_on_another_file_is_merged() {
    let mut app = TestApp::new().await;
    app.login().await;
    let path = "/edition/edit/serie/foret-de-brume";
    let mut fields = form_fields(&mut app, path).await;
    app.site.commit_elsewhere(
        "content/series/littoral-breton/index.md",
        "---\ntitle: \"Côte\"\n---\n",
        "ailleurs",
    );
    set(&mut fields, "f.title", "Brume");
    let resp = submit(&mut app, path, &fields, "save").await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);
    let log = app.site.remote_log();
    assert!(log[0].ends_with("« Brume »"));
    assert_eq!(log[1], "Test <test@example.fr>|ailleurs");
}

#[tokio::test]
async fn unreachable_remote_publishes_nothing_and_keeps_input() {
    let mut app = TestApp::new().await;
    app.login().await;
    let path = "/edition/edit/serie/foret-de-brume";
    let mut fields = form_fields(&mut app, path).await;
    let head = git(&app.repo_dir(), &["rev-parse", "HEAD"]);
    std::fs::rename(&app.site.remote, app.site.tmp.path().join("ailleurs.git")).unwrap();
    set(&mut fields, "f.title", "Saisie hors ligne");
    let resp = submit(&mut app, path, &fields, "save").await;
    assert_eq!(resp.status, StatusCode::BAD_GATEWAY, "{}", resp.body);
    let body = html_unescape(&resp.body);
    // Step 6.3: what happened, that nothing is lost, what to do; no raw
    // Git output, no server path.
    assert!(
        body.contains("Le dépôt du site est injoignable pour le moment"),
        "{body}"
    );
    assert!(body.contains("Rien n'a été publié ; votre saisie est conservée ci-dessous."));
    assert!(body.contains("Réessayez dans quelques minutes."));
    assert!(body.contains("Numéro d'incident : "));
    assert!(!body.contains("fatal") && !body.contains(app.site.tmp.path().to_str().unwrap()));
    assert!(body.contains("value=\"Saisie hors ligne\""));
    assert_eq!(git(&app.repo_dir(), &["rev-parse", "HEAD"]), head);
    assert!(git(&app.repo_dir(), &["status", "--porcelain"]).is_empty());
}

#[tokio::test]
async fn cancel_writes_nothing() {
    let mut app = TestApp::new().await;
    app.login().await;
    let path = "/edition/edit/serie/foret-de-brume";
    let mut fields = form_fields(&mut app, path).await;
    set(&mut fields, "f.title", "Abandon");
    let resp = submit(&mut app, path, &fields, "cancel").await;
    assert_eq!(resp.location(), "/edition/?ok=cancelled");
    assert!(git(&app.repo_dir(), &["status", "--porcelain"]).is_empty());
}
