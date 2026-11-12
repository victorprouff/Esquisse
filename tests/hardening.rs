//! Robustness and security checks beyond the plan's minimum.

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use common::{TestApp, git, hidden_value, html_unescape};
use esquisse::config::Config;
use esquisse::repo::Repo;
use esquisse::web::{AppState, router};
use tower::ServiceExt;

#[tokio::test]
async fn oversized_forms_are_refused() {
    let mut app = TestApp::new().await;
    app.login().await;
    let csrf = app.csrf().await;
    let huge = "x".repeat(3 * 1024 * 1024);
    let resp = app
        .post(
            "/edition/edit/serie/foret-de-brume",
            &[("csrf", &csrf), ("body", &huge)],
        )
        .await;
    assert_eq!(resp.status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(app.site.remote_log().len(), 1);
}

#[tokio::test]
async fn concurrent_saves_are_serialised() {
    let mut app = TestApp::new().await;
    app.login().await;
    let cookie = app
        .cookies
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("; ");
    let mut requests = Vec::new();
    for (slug, title, date) in [
        ("foret-de-brume", "Brume A", "2026-09-03"),
        ("littoral-breton", "Côte B", "2026-07-21"),
        ("nuits-urbaines", "Nuit C", "2026-05-02"),
    ] {
        let page = app.get(&format!("/edition/edit/serie/{slug}")).await;
        let body = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs([
                ("csrf", page.csrf()),
                ("base", hidden_value(&page.body, "base").unwrap()),
                ("action", "save".into()),
                ("f.title", title.into()),
                ("f.date", date.into()),
            ])
            .finish();
        let req = Request::post(format!("/edition/edit/serie/{slug}"))
            .header(header::COOKIE, &cookie)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(body))
            .unwrap();
        requests.push(app.router.clone().oneshot(req));
    }
    let responses = futures_join(requests).await;
    for r in responses {
        assert_eq!(r.unwrap().status(), StatusCode::SEE_OTHER);
    }
    let log = app.site.remote_log();
    assert_eq!(log.len(), 4, "{log:#?}");
    assert!(git(&app.repo_dir(), &["status", "--porcelain"]).is_empty());
}

/// Runs futures concurrently on the current runtime.
async fn futures_join<F, T>(futs: Vec<F>) -> Vec<T>
where
    F: std::future::Future<Output = T> + Send + 'static,
    T: Send + 'static,
{
    let handles: Vec<_> = futs.into_iter().map(tokio::spawn).collect();
    let mut out = Vec::new();
    for h in handles {
        out.push(h.await.unwrap());
    }
    out
}

#[tokio::test]
async fn crlf_files_keep_their_line_endings() {
    let mut app = TestApp::new().await;
    let crlf = "---\r\ntitle: \"Hiver\"\r\ndate: 2026-01-10\r\n---\r\nNeige.\r\nFroid.\r\n";
    app.site
        .commit_elsewhere("content/series/hiver/index.md", crlf, "crlf");
    app.login().await;
    let page = app.get("/edition/edit/serie/hiver").await;
    let csrf = page.csrf();
    let base = hidden_value(&page.body, "base").unwrap();
    let resp = app
        .post(
            "/edition/edit/serie/hiver",
            &[
                ("csrf", &csrf),
                ("base", &base),
                ("action", "save"),
                ("f.title", "Hiver blanc"),
                ("f.date", "2026-01-10"),
                ("body", "Neige.\r\nFroid.\r\nGlace.\r\n"),
            ],
        )
        .await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);
    let file =
        std::fs::read_to_string(app.repo_dir().join("content/series/hiver/index.md")).unwrap();
    assert_eq!(
        file,
        "---\r\ntitle: \"Hiver blanc\"\r\ndate: 2026-01-10\r\n---\r\nNeige.\r\nFroid.\r\nGlace.\r\n"
    );
}

#[tokio::test]
async fn invalid_yaml_entry_is_listed_and_explained() {
    let mut app = TestApp::new().await;
    app.site.commit_elsewhere(
        "content/series/cassee/index.md",
        "---\ntitle: \"Cassée\"\ndate: 2026-01-01\nlieu: a: b\n---\n",
        "cassée",
    );
    app.login().await;
    let index = html_unescape(&app.get("/edition/").await.body);
    assert!(index.contains("Cassée") || index.contains("cassee"));
    assert!(
        index.contains("l'en-tête YAML est invalide à la ligne 4 du fichier"),
        "{index}"
    );
    assert_eq!(
        app.get("/edition/edit/serie/cassee").await.status,
        StatusCode::NOT_FOUND.max(StatusCode::CONFLICT)
    );
}

#[tokio::test]
async fn removed_account_loses_its_session() {
    let mut app = TestApp::new().await;
    app.login().await;
    let mut env = common::test_env(&app.site, "http://localhost:8080/edition");
    let users = env["CMS_USERS"]
        .lines()
        .filter(|l| l.starts_with("victor:"))
        .collect::<Vec<_>>()
        .join("\n");
    env.insert("CMS_USERS".into(), users);
    let config = Config::from_lookup(&|n| env.get(n).cloned()).unwrap();
    let repo = Repo::open(&app.repo_dir(), "main", None).await.unwrap();
    let state = AppState::with_clock(config, repo, app.clock.clone());
    app.router = router(state);
    let resp = app.get("/edition/").await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER);
    assert_eq!(resp.location(), "/edition/login");
    assert!(!app.cookies.contains_key("esquisse_session"));
}

#[tokio::test]
async fn changing_the_secret_invalidates_sessions() {
    let mut app = TestApp::new().await;
    app.login().await;
    let mut env = common::test_env(&app.site, "http://localhost:8080/edition");
    env.insert("CMS_SECRET".into(), "t".repeat(43));
    let config = Config::from_lookup(&|n| env.get(n).cloned()).unwrap();
    let repo = Repo::open(&app.repo_dir(), "main", None).await.unwrap();
    app.router = router(AppState::with_clock(config, repo, app.clock.clone()));
    assert_eq!(app.get("/edition/").await.status, StatusCode::SEE_OTHER);
}
