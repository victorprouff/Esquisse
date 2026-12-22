//! Authentication over HTTP: login, protected pages, CSRF, throttling.

mod common;

use std::time::Duration;

use axum::http::StatusCode;
use common::{MICHEL_PASSWORD, TestApp, TestSite};

#[tokio::test]
async fn health_needs_no_session() {
    let mut app = TestApp::new().await;
    let resp = app.get("/edition/health").await;
    assert_eq!(resp.status, StatusCode::OK);
    assert_eq!(resp.body, "ok");
}

#[tokio::test]
async fn protected_page_redirects_to_login() {
    let mut app = TestApp::new().await;
    let resp = app.get("/edition/").await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER);
    assert_eq!(resp.location(), "/edition/login");
    // The bare base path and the root redirect too.
    assert_eq!(app.get("/edition").await.status, StatusCode::SEE_OTHER);
    assert_eq!(app.get("/").await.location(), "/edition/");
}

#[tokio::test]
async fn successful_login() {
    let mut app = TestApp::new().await;
    let page = app.get("/edition/login").await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.body.contains("autocomplete=\"current-password\""));
    let resp = app.login_as("michel", MICHEL_PASSWORD).await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);
    assert_eq!(resp.location(), "/edition/");
    let cookie = resp
        .set_cookies()
        .into_iter()
        .find(|c| c.starts_with("esquisse_session="))
        .unwrap();
    assert!(cookie.contains("HttpOnly"), "{cookie}");
    assert!(cookie.contains("SameSite=Strict"), "{cookie}");
    assert!(cookie.contains("Path=/edition"), "{cookie}");
    assert!(cookie.contains("Max-Age=1209600"), "{cookie}");
    // http://localhost: no Secure attribute.
    assert!(!cookie.contains("Secure"), "{cookie}");

    let index = app.get("/edition/").await;
    assert_eq!(index.status, StatusCode::OK);
    assert!(index.body.contains("Michel Prouff"));
    // Logged-in users are sent from the login page to the list.
    assert_eq!(
        app.get("/edition/login").await.status,
        StatusCode::SEE_OTHER
    );
}

#[tokio::test]
async fn cookies_are_secure_over_https() {
    let site = TestSite::new();
    let env = common::test_env(&site, "https://photo.example.fr/edition");
    let mut app = TestApp::with_env(site, env).await;
    let page = app.get("/edition/login").await;
    assert!(page.set_cookies()[0].contains("; Secure"));
    let resp = app.login_as("michel", MICHEL_PASSWORD).await;
    assert!(resp.set_cookies().iter().all(|c| c.contains("; Secure")));
}

#[tokio::test]
async fn failed_login() {
    let mut app = TestApp::new().await;
    let resp = app.login_as("michel", "mauvais").await;
    assert_eq!(resp.status, StatusCode::UNAUTHORIZED);
    assert!(resp.body.contains("Identifiant ou mot de passe incorrect."));
    assert!(!app.cookies.contains_key("esquisse_session"));
    // The login is kept in the form, the password is not.
    assert!(resp.body.contains("value=\"michel\""));
    assert!(!resp.body.contains("mauvais"));

    // Unknown login: same message.
    let resp = app.login_as("inconnu", "x").await;
    assert_eq!(resp.status, StatusCode::UNAUTHORIZED);
    assert!(resp.body.contains("Identifiant ou mot de passe incorrect."));
}

#[tokio::test]
async fn login_without_csrf_is_refused() {
    let mut app = TestApp::new().await;
    let resp = app
        .post(
            "/edition/login",
            &[("username", "michel"), ("password", MICHEL_PASSWORD)],
        )
        .await;
    assert_eq!(resp.status, StatusCode::FORBIDDEN);
    assert!(!app.cookies.contains_key("esquisse_session"));
}

#[tokio::test]
async fn post_without_csrf_is_refused() {
    let mut app = TestApp::new().await;
    app.login().await;
    let resp = app.post("/edition/logout", &[]).await;
    assert_eq!(resp.status, StatusCode::FORBIDDEN);
    assert!(resp.body.contains("jeton de sécurité"));
    let resp = app.post("/edition/logout", &[("csrf", "faux")]).await;
    assert_eq!(resp.status, StatusCode::FORBIDDEN);
    assert!(app.cookies.contains_key("esquisse_session"));

    let csrf = app.csrf().await;
    let resp = app.post("/edition/logout", &[("csrf", &csrf)]).await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER);
    assert!(!app.cookies.contains_key("esquisse_session"));
    assert_eq!(app.get("/edition/").await.status, StatusCode::SEE_OTHER);
}

#[tokio::test]
async fn post_without_session_redirects_to_login() {
    let mut app = TestApp::new().await;
    let resp = app.post("/edition/logout", &[("csrf", "x")]).await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER);
    assert_eq!(resp.location(), "/edition/login");
}

#[tokio::test]
async fn throttling_after_five_failures() {
    let mut app = TestApp::new().await;
    for _ in 0..5 {
        let resp = app.login_as("michel", "mauvais").await;
        assert_eq!(resp.status, StatusCode::UNAUTHORIZED);
    }
    // Even the right password is refused while the delay runs.
    let resp = app.login_as("michel", MICHEL_PASSWORD).await;
    assert_eq!(resp.status, StatusCode::TOO_MANY_REQUESTS, "{}", resp.body);
    assert!(resp.body.contains("Trop de tentatives"));
    assert!(!app.cookies.contains_key("esquisse_session"));

    app.clock.advance(Duration::from_secs(6));
    let resp = app.login_as("michel", MICHEL_PASSWORD).await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);
}

#[tokio::test]
async fn throttling_by_ip_covers_other_logins() {
    let mut app = TestApp::new().await;
    for i in 0..5 {
        app.login_as(&format!("inconnu{i}"), "x").await;
    }
    // Same (unknown) IP, different login: still throttled.
    let resp = app.login_as("victor", common::VICTOR_PASSWORD).await;
    assert_eq!(resp.status, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn sessions_slide_and_expire() {
    let mut app = TestApp::new().await;
    app.login().await;
    let first = app.cookies["esquisse_session"].clone();

    // After two hours of activity the cookie is renewed.
    app.clock.advance(Duration::from_secs(2 * 3600));
    let resp = app.get("/edition/").await;
    assert_eq!(resp.status, StatusCode::OK);
    assert_ne!(app.cookies["esquisse_session"], first);

    // 13 days later: still valid thanks to the renewal.
    app.clock.advance(Duration::from_secs(13 * 24 * 3600));
    assert_eq!(app.get("/edition/").await.status, StatusCode::OK);

    // 15 days without activity: expired.
    app.clock.advance(Duration::from_secs(15 * 24 * 3600));
    let resp = app.get("/edition/").await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER);
}

#[tokio::test]
async fn csrf_token_survives_session_renewal() {
    let mut app = TestApp::new().await;
    app.login().await;
    let csrf = app.csrf().await;
    app.clock.advance(Duration::from_secs(2 * 3600));
    app.get("/edition/").await;
    let resp = app.post("/edition/logout", &[("csrf", &csrf)]).await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER);
}

#[tokio::test]
async fn security_headers_are_set() {
    let mut app = TestApp::new().await;
    let resp = app.get("/edition/login").await;
    let csp = resp.headers["content-security-policy"].to_str().unwrap();
    assert!(csp.contains("default-src 'self'"));
    assert!(csp.contains("frame-ancestors 'none'"));
    assert!(csp.contains("script-src 'self';"));
    assert!(!csp.contains("unsafe"), "{csp}");
    assert_eq!(resp.headers["x-content-type-options"], "nosniff");
    assert_eq!(resp.headers["cache-control"], "no-store");

    // Styles: a nonce drawn for each response, given to the page for the
    // editor's one <style> element.
    let nonce = csp
        .split("'nonce-")
        .nth(1)
        .and_then(|r| r.split('\'').next())
        .expect("nonce de style")
        .to_string();
    assert!(nonce.len() >= 20);
    assert!(
        resp.body
            .contains(&format!("<meta name=\"csp-nonce\" content=\"{nonce}\">"))
    );
    let again = app.get("/edition/login").await;
    let csp2 = again.headers["content-security-policy"].to_str().unwrap();
    assert!(!csp2.contains(&nonce), "un nonce par réponse");
}

#[tokio::test]
async fn static_files_are_served() {
    let mut app = TestApp::new().await;
    let css = app.get("/edition/static/style.css").await;
    assert_eq!(css.status, StatusCode::OK);
    assert!(
        css.headers["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/css")
    );
    assert_eq!(
        app.get("/edition/static/manifest.webmanifest").await.status,
        StatusCode::OK
    );
    assert_eq!(
        app.get("/edition/static/absent.js").await.status,
        StatusCode::NOT_FOUND
    );
}
