//! Clear error messages (step 6.3): what happened, whether the work is safe,
//! what to do; never raw Git output, a server path or a secret.

mod common;

use axum::http::StatusCode;
use common::{TestApp, git, hidden_value, html_unescape, scrape_form, set_field};

const ORIGIN: (&str, &str) = ("origin", "http://localhost:8080");

/// No server path, Git output or commit id in a page.
fn assert_clean(app: &TestApp, body: &str) {
    let tmp = app.site.tmp.path().to_str().unwrap();
    assert!(!body.contains(tmp), "chemin du serveur dans la page");
    for raw in ["fatal:", "error:", "remote:", "/data/"] {
        assert!(!body.contains(raw), "« {raw} » dans la page");
    }
}

fn with_action(fields: &[(String, String)], action: &str) -> Vec<(String, String)> {
    let mut f: Vec<_> = fields
        .iter()
        .filter(|(k, _)| k != "action")
        .cloned()
        .collect();
    f.push(("action".into(), action.into()));
    f
}

#[tokio::test]
async fn refused_credentials_say_who_to_warn() {
    let mut app = TestApp::new().await;
    app.login().await;
    let hook = app.site.remote.join("hooks/pre-receive");
    std::fs::write(
        &hook,
        "#!/bin/sh\necho 'Write access to repository not granted.' >&2\nexit 1\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let path = "/edition/edit/serie/foret-de-brume";
    let mut fields = scrape_form(&app.get(path).await.body);
    set_field(&mut fields, "f.title", "Refusé");
    let resp = app.post_fields(path, &fields, "save").await;
    assert_eq!(resp.status, StatusCode::BAD_GATEWAY);
    let body = html_unescape(&resp.body);
    assert!(
        body.contains("Esquisse n'a plus le droit d'écrire dans le dépôt du site"),
        "{body}"
    );
    assert!(body.contains("Rien n'a été publié ; votre saisie est conservée ci-dessous."));
    assert!(body.contains("Prévenez la personne qui a installé Esquisse."));
    assert!(body.contains("value=\"Refusé\""), "saisie gardée");
    assert_clean(&app, &body);
}

#[tokio::test]
async fn a_disk_that_cannot_be_written_is_explained() {
    use std::os::unix::fs::PermissionsExt;
    let mut app = TestApp::new().await;
    app.login().await;
    let path = "/edition/edit/serie/foret-de-brume";
    let mut fields = scrape_form(&app.get(path).await.body);
    set_field(&mut fields, "f.title", "Disque plein");
    // The entry's folder becomes read-only, as a full disk would refuse.
    let dir = app.repo_dir().join("content/series/foret-de-brume");
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    let resp = app.post_fields(path, &fields, "save").await;
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    let body = html_unescape(&resp.body);
    assert!(
        body.contains(
            "Le serveur ne peut plus écrire sur son disque (plein, ou en lecture seule)."
        ),
        "{body}"
    );
    assert!(body.contains("value=\"Disque plein\""));
    assert!(body.contains("Numéro d'incident : "));
    assert_clean(&app, &body);
    assert!(git(&app.repo_dir(), &["status", "--porcelain"]).is_empty());
}

#[tokio::test]
async fn an_expired_session_keeps_what_was_typed() {
    let mut app = TestApp::new().await;
    app.login().await;
    let path = "/edition/edit/serie/foret-de-brume";
    let mut fields = scrape_form(&app.get(path).await.body);
    set_field(&mut fields, "f.title", "Après la pause");
    set_field(
        &mut fields,
        "body",
        "Un long texte\nécrit pendant une heure.",
    );
    let fields = with_action(&fields, "save");

    // Logged out meanwhile.
    app.cookies.clear();
    let resp = app.post_with_headers(path, &fields, &[ORIGIN]).await;
    assert_eq!(resp.status, StatusCode::UNAUTHORIZED);
    let body = html_unescape(&resp.body);
    assert!(body.contains("Session expirée"));
    assert!(body.contains("Vos modifications ne sont pas perdues"));
    assert!(body.contains("value=\"Après la pause\""));
    assert!(
        body.contains("écrit pendant une heure.</textarea>"),
        "texte à copier"
    );
    assert!(
        body.contains("target=\"_blank\""),
        "reconnexion dans un autre onglet"
    );
    assert_clean(&app, &body);

    // Logged in again in another tab, « Renvoyer » (no token: the page had
    // none), then once more with the fresh token: saved.
    app.login().await;
    let kept: Vec<(String, String)> = scrape_form(&resp.body);
    let resp = app.post_with_headers(path, &kept, &[ORIGIN]).await;
    assert_eq!(resp.status, StatusCode::FORBIDDEN);
    assert!(html_unescape(&resp.body).contains("Page expirée"));
    let again = scrape_form(&resp.body);
    assert!(hidden_value(&resp.body, "csrf").is_some());
    let resp = app.post_with_headers(path, &again, &[ORIGIN]).await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);
    assert!(app.site.remote_log()[0].contains("Après la pause"));
}

#[tokio::test]
async fn a_stale_token_offers_to_send_again_only_to_our_own_pages() {
    let mut app = TestApp::new().await;
    app.login().await;
    let path = "/edition/edit/serie/foret-de-brume";
    let mut fields = scrape_form(&app.get(path).await.body);
    set_field(&mut fields, "f.title", "Jeton périmé");
    set_field(&mut fields, "csrf", "perime");
    let fields = with_action(&fields, "save");

    let resp = app.post_with_headers(path, &fields, &[ORIGIN]).await;
    assert_eq!(resp.status, StatusCode::FORBIDDEN);
    let body = html_unescape(&resp.body);
    assert!(body.contains("Page expirée") && body.contains("Renvoyer"));
    assert!(body.contains("value=\"Jeton périmé\""));
    let resp = app
        .post_with_headers(path, &scrape_form(&resp.body), &[ORIGIN])
        .await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);

    // Posted by another site: plain refusal, nothing to send again.
    let resp = app
        .post_with_headers(path, &fields, &[("origin", "https://ailleurs.example")])
        .await;
    assert_eq!(resp.status, StatusCode::FORBIDDEN);
    assert!(!resp.body.contains("Renvoyer"));
    assert!(!resp.body.contains("Jeton périmé"));
}

async fn boum() -> &'static str {
    panic!("boum")
}

#[tokio::test]
async fn error_pages_are_in_french_in_the_layout() {
    let mut app = TestApp::new().await;
    app.login().await;
    let resp = app.get("/edition/nulle-part").await;
    assert_eq!(resp.status, StatusCode::NOT_FOUND);
    assert!(resp.body.contains("Page introuvable") && resp.body.contains("Retour à la liste"));
    // Every page tells which version runs (step 6.5).
    assert!(
        resp.body
            .contains(&format!("Esquisse {}</footer>", env!("CARGO_PKG_VERSION")))
    );

    // A broken theme contract: explained, detail folded, incident number.
    std::fs::write(
        app.repo_dir().join("themes/galerie/cms.toml"),
        "version = 1\n[[types]]\nid = \"x\"\n",
    )
    .unwrap();
    let resp = app.get("/edition/").await;
    assert_eq!(resp.status, StatusCode::INTERNAL_SERVER_ERROR);
    let body = html_unescape(&resp.body);
    assert!(
        body.contains("Les contenus déjà publiés ne sont pas touchés"),
        "{body}"
    );
    assert!(body.contains("<summary>Détail technique</summary>"));
    assert!(body.contains("Numéro d'incident : "));
    git(
        &app.repo_dir(),
        &["checkout", "--", "themes/galerie/cms.toml"],
    );

    // A panic: the 500 page, not a dropped connection.
    use axum::routing::get;
    use tower::ServiceExt;
    let router = axum::Router::new()
        .route("/boum", get(boum))
        .layer(axum::middleware::from_fn_with_state(
            app.state.clone(),
            esquisse::web::catch_panics,
        ))
        .with_state(app.state.clone());
    let resp = router
        .oneshot(
            axum::http::Request::get("/boum")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let bytes = http_body_util::BodyExt::collect(resp.into_body())
        .await
        .unwrap()
        .to_bytes();
    let body = html_unescape(&String::from_utf8_lossy(&bytes));
    assert!(body.contains("Erreur interne") && body.contains("Numéro d'incident : "));
    assert!(!body.contains("boum"), "pas de détail");
}
