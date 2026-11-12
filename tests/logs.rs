//! No password, secret, token or session value ever reaches the logs.
//!
//! Alone in its test binary: tracing caches per-callsite interest globally,
//! which makes a thread-local subscriber unreliable when other tests run
//! concurrently in the same process.

mod common;

use std::io::Write;
use std::sync::{Arc, Mutex};

use axum::http::StatusCode;
use common::{MICHEL_PASSWORD, TestApp, TestSite, hidden_value};

/// Collects log output in memory.
#[derive(Clone, Default)]
struct Capture(Arc<Mutex<Vec<u8>>>);

impl Write for Capture {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Capture {
    type Writer = Capture;
    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

#[tokio::test]
async fn no_password_secret_or_token_in_logs() {
    let capture = Capture::default();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(capture.clone())
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);

    let site = TestSite::new();
    let mut env = common::test_env(&site, "http://localhost:8080/edition");
    env.insert("GIT_TOKEN".into(), "jeton-tres-secret-42".into());
    let mut app = TestApp::with_env(site, env).await;

    app.login_as("michel", "mot-de-passe-faux-123").await;
    let ok = app.login_as("michel", MICHEL_PASSWORD).await;
    assert_eq!(ok.status, StatusCode::SEE_OTHER, "{}", ok.body);
    let session_cookie = app.cookies["esquisse_session"].clone();
    let page = app.get("/edition/edit/serie/foret-de-brume").await;
    let csrf = page.csrf();
    let base = hidden_value(&page.body, "base").unwrap();
    app.post(
        "/edition/edit/serie/foret-de-brume",
        &[
            ("csrf", &csrf),
            ("base", &base),
            ("action", "save"),
            ("f.title", "Brume"),
            ("f.date", "2026-09-03"),
        ],
    )
    .await;
    // A failing push, to log Git errors too.
    std::fs::rename(&app.site.remote, app.site.tmp.path().join("parti.git")).unwrap();
    let page = app.get("/edition/edit/serie/littoral-breton").await;
    let base = hidden_value(&page.body, "base").unwrap();
    app.post(
        "/edition/edit/serie/littoral-breton",
        &[
            ("csrf", &csrf),
            ("base", &base),
            ("action", "save"),
            ("f.title", "Côte"),
            ("f.date", "2026-07-21"),
        ],
    )
    .await;

    let logs = String::from_utf8(capture.0.lock().unwrap().clone()).unwrap();
    assert!(logs.contains("échec de connexion"), "{logs}");
    assert!(logs.contains("connexion réussie"));
    assert!(logs.contains("échec de l'enregistrement"));
    for secret in [
        "mot-de-passe-faux-123",
        MICHEL_PASSWORD,
        "jeton-tres-secret-42",
        &"s".repeat(43),
        &session_cookie,
        &csrf,
        "$argon2id$",
    ] {
        assert!(
            !logs.contains(secret),
            "secret trouvé dans les journaux : {secret}\n{logs}"
        );
    }
}
