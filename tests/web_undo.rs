//! Undoing the last publication (step 6.2): a new commit that reverts it,
//! never a rewrite; refused when it would be unsafe.

mod common;

use std::path::Path;

use axum::http::StatusCode;
use common::{FilePart, TestApp, git, scrape_form, set_field};

/// Confirms the undo from its page; returns the POST response.
async fn undo(app: &mut TestApp) -> common::TestResponse {
    let page = app.get("/edition/history/undo").await;
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    let csrf = page.csrf();
    let id = common::hidden_value(&page.body, "id").expect("identifiant confirmé");
    app.post("/edition/history/undo", &[("csrf", &csrf), ("id", &id)])
        .await
}

fn remote_file(app: &TestApp, path: &str) -> Option<Vec<u8>> {
    let out = std::process::Command::new("git")
        .args(["show", &format!("main:{path}")])
        .current_dir(&app.site.remote)
        .output()
        .unwrap();
    out.status.success().then_some(out.stdout)
}

/// Publishes from the other clone, brought up to date first.
fn publish_elsewhere(app: &TestApp, file: &str, content: &str, message: &str) {
    git(&app.site.elsewhere, &["pull", "--quiet", "origin", "main"]);
    app.site.commit_elsewhere(file, content, message);
}

fn head(dir: &Path) -> String {
    git(dir, &["rev-parse", "HEAD"]).trim().to_string()
}

async fn new_series_with_photo(app: &mut TestApp) {
    let page = app.get("/edition/new/serie").await;
    let csrf = page.csrf();
    let resp = app
        .post(
            "/edition/new/serie",
            &[
                ("csrf", &csrf),
                ("f.title", "Héron"),
                ("f.date", "2026-12-01"),
            ],
        )
        .await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);
    let page = app.get("/edition/edit/serie/heron").await;
    let csrf = page.csrf();
    app.post_multipart(
        "/edition/photos/serie/heron",
        &[],
        vec![FilePart {
            field: "photo",
            filename: "heron.jpg",
            bytes: common::jpeg(300, 200, None),
        }],
        &[("x-csrf-token", &csrf), ("accept", "application/json")],
    )
    .await;
    let page = app.get("/edition/edit/serie/heron").await;
    let resp = app
        .post_fields(
            "/edition/edit/serie/heron",
            &scrape_form(&page.body),
            "publish",
        )
        .await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);
}

#[tokio::test]
async fn undoing_an_edit_restores_the_file_byte_for_byte_and_can_be_undone() {
    let mut app = TestApp::new().await;
    app.login().await;
    let file = "content/series/foret-de-brume/index.md";
    let before = remote_file(&app, file).unwrap();

    let path = "/edition/edit/serie/foret-de-brume";
    let page = app.get(path).await;
    let mut fields = scrape_form(&page.body);
    set_field(&mut fields, "f.title", "Forêt de brume, au matin");
    let resp = app.post_fields(path, &fields, "publish").await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);
    let edited = remote_file(&app, file).unwrap();
    assert_ne!(edited, before);

    // The button is on the latest publication only.
    let history = app.get("/edition/history").await.body;
    assert_eq!(history.matches("Annuler cette publication").count(), 1);
    // The confirmation says what will happen.
    let confirm = app.get("/edition/history/undo").await.body;
    assert!(
        confirm.contains(
            "Série « Forêt de brume, au matin » reviendra à sa version précédente (publiée "
        ),
        "{confirm}"
    );

    let resp = undo(&mut app).await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);
    assert_eq!(resp.location(), "/edition/history?ok=undone");
    assert_eq!(remote_file(&app, file).unwrap(), before, "octet pour octet");
    let log = app.site.remote_log();
    assert_eq!(
        log[0],
        "Michel Prouff <michel@example.fr>|Michel : annulation de la dernière publication (modification de la série « Forêt de brume, au matin »)"
    );
    assert!(
        log[1].ends_with("Michel : modification de la série « Forêt de brume, au matin »"),
        "pas de réécriture : {log:?}"
    );
    let page = app.get("/edition/history?ok=undone").await.body;
    assert!(page.contains("Publication annulée."));

    // Undoing the undo brings the edit back.
    let resp = undo(&mut app).await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);
    assert_eq!(remote_file(&app, file).unwrap(), edited);
}

#[tokio::test]
async fn undoing_a_creation_removes_the_entry_and_undoing_a_deletion_restores_it() {
    let mut app = TestApp::new().await;
    app.login().await;
    new_series_with_photo(&mut app).await;
    // Latest = the publish with the photo; undo it, then the creation.
    let resp = undo(&mut app).await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);
    assert!(remote_file(&app, "content/series/heron/heron.jpg").is_none());
    assert!(remote_file(&app, "content/series/heron/index.md").is_some());
    // Latest is now the undo itself: undoing it would bring the photo back.
    let confirm = app.get("/edition/history/undo").await.body;
    assert!(
        confirm.contains("la photo retirée sera remise."),
        "{confirm}"
    );

    let page = app.get("/edition/new/serie").await;
    let csrf = page.csrf();
    app.post(
        "/edition/new/serie",
        &[
            ("csrf", &csrf),
            ("f.title", "Aigrette"),
            ("f.date", "2026-12-02"),
        ],
    )
    .await;
    let confirm = app.get("/edition/history/undo").await.body;
    assert!(
        confirm.contains("Série « Aigrette » sera supprimée du site."),
        "{confirm}"
    );
    let resp = undo(&mut app).await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);
    assert!(remote_file(&app, "content/series/aigrette/index.md").is_none());
    assert!(!app.repo_dir().join("content/series/aigrette").exists());
    assert_eq!(
        app.get("/edition/edit/serie/aigrette").await.status,
        StatusCode::NOT_FOUND
    );

    // A deletion, undone: folder and photos are back.
    let count = |app: &TestApp| {
        std::fs::read_dir(app.repo_dir().join("content/series/nuits-urbaines"))
            .map(|d| d.count())
            .unwrap_or(0)
    };
    let photos_before = count(&app);
    let page = app.get("/edition/delete/serie/nuits-urbaines").await;
    let csrf = page.csrf();
    app.post("/edition/delete/serie/nuits-urbaines", &[("csrf", &csrf)])
        .await;
    assert!(remote_file(&app, "content/series/nuits-urbaines/index.md").is_none());
    let confirm = app.get("/edition/history/undo").await.body;
    assert!(
        confirm.contains("Série « Nuits urbaines » sera rétablie, avec ses 9 photos."),
        "{confirm}"
    );
    let resp = undo(&mut app).await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);
    assert!(remote_file(&app, "content/series/nuits-urbaines/index.md").is_some());
    assert_eq!(count(&app), photos_before);
}

#[tokio::test]
async fn undo_is_refused_when_unsafe() {
    let mut app = TestApp::new().await;
    app.login().await;
    new_series_with_photo(&mut app).await;

    // CSRF required.
    let page = app.get("/edition/history/undo").await;
    let id = common::hidden_value(&page.body, "id").unwrap();
    let resp = app.post("/edition/history/undo", &[("id", &id)]).await;
    assert_eq!(resp.status, StatusCode::FORBIDDEN);

    // Someone published meanwhile: nothing is undone.
    let csrf = page.csrf();
    publish_elsewhere(
        &app,
        "content/a-propos.md",
        "---\ntitle: À propos\n---\nAilleurs.\n",
        "Victor : à propos",
    );
    let remote_before = app.site.remote_log();
    let resp = app
        .post("/edition/history/undo", &[("csrf", &csrf), ("id", &id)])
        .await;
    assert_eq!(resp.location(), "/edition/history?moved=1");
    assert_eq!(app.site.remote_log(), remote_before);
    let page = app.get("/edition/history?moved=1").await.body;
    assert!(
        page.contains("Quelqu&#39;un a publié entre-temps")
            || page.contains("Quelqu'un a publié entre-temps")
    );

    // Entry being edited by someone else (even an expired lock).
    let page = app.get("/edition/edit/serie/heron").await;
    let fields = scrape_form(&page.body);
    let resp = app
        .post_fields(
            "/edition/edit/serie/heron",
            &{
                let mut f = fields.clone();
                set_field(&mut f, "f.title", "Héron cendré");
                f
            },
            "publish",
        )
        .await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);
    app.state.locks().forget("serie/heron");
    app.state
        .locks()
        .acquire("serie/heron", "victor", "Victor Prouff");
    let page = app.get("/edition/history/undo").await;
    assert_eq!(page.status, StatusCode::CONFLICT);
    assert!(
        page.body.contains(
            "Victor Prouff modifie la série « Héron cendré » : attendez la fin de sa modification"
        ),
        "{}",
        page.body
    );
    assert!(!page.body.contains("name=\"id\""), "pas de bouton");
    app.state.locks().forget("serie/heron");

    // A theme change pushed from elsewhere: no button, refused.
    publish_elsewhere(
        &app,
        "themes/galerie/layouts/note.html",
        "note",
        "Thème : une note",
    );
    // Past the refresh interval: the pages see the remote's new state.
    app.clock.advance(std::time::Duration::from_secs(31));
    let history = app.get("/edition/history").await.body;
    assert!(!history.contains("Annuler cette publication"));
    let page = app.get("/edition/history/undo").await;
    assert_eq!(page.status, StatusCode::CONFLICT);
    assert!(
        page.body.contains("faite en dehors d&#39;Esquisse")
            || page.body.contains("faite en dehors d'Esquisse")
    );
    let id = head(&app.site.remote);
    let csrf = page.csrf();
    let before = app.site.remote_log();
    let resp = app
        .post("/edition/history/undo", &[("csrf", &csrf), ("id", &id)])
        .await;
    assert_eq!(resp.status, StatusCode::CONFLICT);
    assert_eq!(app.site.remote_log(), before);
}

#[tokio::test]
async fn a_failed_push_leaves_nothing_behind() {
    let mut app = TestApp::new().await;
    app.login().await;
    let path = "/edition/edit/serie/foret-de-brume";
    let page = app.get(path).await;
    let mut fields = scrape_form(&page.body);
    set_field(&mut fields, "f.title", "Brume");
    app.post_fields(path, &fields, "publish").await;
    let local = head(&app.repo_dir());

    // The remote refuses every push.
    let hook = app.site.remote.join("hooks/pre-receive");
    std::fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let resp = undo(&mut app).await;
    assert_eq!(resp.status, StatusCode::BAD_GATEWAY, "{}", resp.body);
    assert!(
        resp.body.contains("Rien n&#39;a été modifié")
            || resp.body.contains("Rien n'a été modifié")
    );
    assert_eq!(head(&app.repo_dir()), local, "commit local retiré");
    assert_eq!(
        git(&app.repo_dir(), &["status", "--porcelain"]),
        "",
        "copie propre"
    );

    // Once the remote accepts again, it works.
    std::fs::remove_file(&hook).unwrap();
    let resp = undo(&mut app).await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);
}
