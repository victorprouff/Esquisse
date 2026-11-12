//! Edit locks between two users (step 2.5).

mod common;

use std::collections::HashMap;
use std::time::Duration;

use axum::http::StatusCode;
use common::{TestApp, VICTOR_PASSWORD, hidden_value, html_unescape};

const FORET: &str = "/edition/edit/serie/foret-de-brume";

/// Logs both users in; returns their cookie jars.
async fn two_users(app: &mut TestApp) -> (HashMap<String, String>, HashMap<String, String>) {
    app.login().await;
    let michel = app.cookies.clone();
    app.cookies.clear();
    let resp = app.login_as("victor", VICTOR_PASSWORD).await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER);
    let victor = app.cookies.clone();
    (michel, victor)
}

fn since_text(app: &TestApp) -> String {
    use esquisse::clock::Clock;
    chrono::DateTime::<chrono::Local>::from(app.clock.now())
        .format("%H h %M")
        .to_string()
}

#[tokio::test]
async fn second_user_sees_a_read_only_form() {
    let mut app = TestApp::new().await;
    let (michel, victor) = two_users(&mut app).await;
    let since = since_text(&app);

    app.cookies = michel.clone();
    let page = app.get(FORET).await;
    assert!(!page.body.contains("lock-banner"));

    app.cookies = victor.clone();
    let page = app.get(FORET).await;
    assert_eq!(page.status, StatusCode::OK);
    let body = html_unescape(&page.body);
    assert!(
        body.contains(&format!(
            "Michel Prouff modifie la série « Forêt de brume » depuis {since}."
        )),
        "{body}"
    );
    assert!(!body.contains("Reprendre la main"));
    assert!(!body.contains("value=\"save\""), "pas de barre d'actions");
    assert!(body.contains(" readonly>"));
    // The list shows who is editing.
    let index = html_unescape(&app.get("/edition/").await.body);
    assert!(index.contains("badge-locked\">Michel modifie"));

    // A crafted save from Victor is refused and changes nothing.
    let csrf = page.csrf();
    let base = hidden_value(&page.body, "base").unwrap();
    let resp = app
        .post(
            FORET,
            &[
                ("csrf", &csrf),
                ("base", &base),
                ("action", "save"),
                ("f.title", "Victor"),
                ("f.date", "2026-09-03"),
            ],
        )
        .await;
    assert_eq!(resp.status, StatusCode::CONFLICT);
    let body = html_unescape(&resp.body);
    assert!(body.contains("Vos modifications n'ont pas été enregistrées"));
    assert!(body.contains("value=\"Victor\""), "saisie réaffichée");
    assert_eq!(app.site.remote_log().len(), 1);
    // Nor can he delete it.
    assert_eq!(
        app.get("/edition/delete/serie/foret-de-brume").await.status,
        StatusCode::CONFLICT
    );
    // Other entries stay editable.
    let other = app.get("/edition/edit/serie/littoral-breton").await;
    assert!(!other.body.contains("lock-banner"));
}

#[tokio::test]
async fn activity_extends_and_inactivity_expires() {
    let mut app = TestApp::new().await;
    let (michel, victor) = two_users(&mut app).await;
    app.cookies = michel.clone();
    app.get(FORET).await;
    app.clock.advance(Duration::from_secs(10 * 60));
    app.get(FORET).await; // Michel is still there.
    app.clock.advance(Duration::from_secs(10 * 60));

    app.cookies = victor.clone();
    let body = html_unescape(&app.get(FORET).await.body);
    assert!(body.contains("modifie la série"), "toujours verrouillé");
    assert!(!body.contains("Reprendre la main"));

    app.clock.advance(Duration::from_secs(6 * 60));
    let page = app.get(FORET).await;
    let body = html_unescape(&page.body);
    assert!(
        body.contains("n'a rien fait depuis plus de 15 minutes"),
        "{body}"
    );
    assert!(body.contains("Reprendre la main"));
    // The list no longer shows an expired lock.
    assert!(!app.get("/edition/").await.body.contains("badge-locked"));

    // Taking over.
    let csrf = page.csrf();
    let resp = app
        .post(FORET, &[("csrf", &csrf), ("action", "takeover")])
        .await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER);
    assert_eq!(resp.location(), FORET);
    let page = app.get(FORET).await;
    assert!(!page.body.contains("lock-banner"));
    assert!(page.body.contains("value=\"save\""));

    // Michel comes back: he sees Victor's lock and cannot save.
    app.cookies = michel.clone();
    let page = app.get(FORET).await;
    let body = html_unescape(&page.body);
    assert!(body.contains("Victor Prouff modifie la série"), "{body}");
}

#[tokio::test]
async fn take_over_is_refused_while_the_lock_is_active() {
    let mut app = TestApp::new().await;
    let (michel, victor) = two_users(&mut app).await;
    app.cookies = michel.clone();
    app.get(FORET).await;
    app.cookies = victor.clone();
    let csrf = app.csrf().await;
    let resp = app
        .post(FORET, &[("csrf", &csrf), ("action", "takeover")])
        .await;
    assert_eq!(resp.status, StatusCode::OK);
    assert!(html_unescape(&resp.body).contains("Michel Prouff modifie"));
}

#[tokio::test]
async fn cancel_and_save_release_the_lock() {
    let mut app = TestApp::new().await;
    let (michel, victor) = two_users(&mut app).await;

    // Cancel.
    app.cookies = michel.clone();
    let page = app.get(FORET).await;
    let csrf = page.csrf();
    app.post(FORET, &[("csrf", &csrf), ("action", "cancel")])
        .await;
    app.cookies = victor.clone();
    assert!(!app.get(FORET).await.body.contains("lock-banner"));

    // Victor now holds it; saving (even without change) releases it.
    let page = app.get(FORET).await;
    let csrf = page.csrf();
    let base = hidden_value(&page.body, "base").unwrap();
    let resp = app
        .post(
            FORET,
            &[
                ("csrf", &csrf),
                ("base", &base),
                ("action", "save"),
                ("f.title", "Forêt de brume"),
                ("f.date", "2026-09-03"),
                ("f.location", "Forêt de Rambouillet"),
                (
                    "f.description",
                    "Une matinée de septembre où la brume n'a pas voulu se lever.",
                ),
                ("f.tags", "paysage\nforêt"),
                ("f.fediverse.tootId", ""),
                (
                    "body",
                    "Une matinée de septembre où la brume n'a jamais vraiment levé.\n",
                ),
            ],
        )
        .await;
    assert_eq!(resp.location(), "/edition/?ok=unchanged", "{}", resp.body);
    app.cookies = michel.clone();
    assert!(!app.get(FORET).await.body.contains("lock-banner"));
}

#[tokio::test]
async fn single_pages_are_locked_too() {
    let mut app = TestApp::new().await;
    let (michel, victor) = two_users(&mut app).await;
    app.cookies = michel.clone();
    app.get("/edition/single/a-propos").await;
    app.cookies = victor.clone();
    let body = html_unescape(&app.get("/edition/single/a-propos").await.body);
    assert!(
        body.contains("Michel Prouff modifie la page « À propos »"),
        "{body}"
    );
}
