//! Preview routes (step 4.2): the form is sent to `/preview/…`, Hugo builds
//! the site with the unsaved changes, and the page is served under a secret
//! address, isolated from Esquisse.
//!
//! Tests that run Hugo are skipped without it; they share Hugo's image cache
//! (see `common::share_hugo_cache`) and run one at a time.

mod common;

use axum::http::StatusCode;
use common::{
    FilePart, MICHEL_PASSWORD, TestApp, VICTOR_PASSWORD, git, html_unescape, scrape_form, set_field,
};

const EDIT: &str = "/edition/edit/serie/foret-de-brume";
const PREVIEW: &str = "/edition/preview/entry/serie/foret-de-brume";
const JSON: (&str, &str) = ("accept", "application/json");

async fn app() -> TestApp {
    let app = TestApp::new().await;
    common::share_hugo_cache(&app.site.data_dir());
    app
}

/// The edit form of the series, as the browser would send it, with a new title.
async fn form_with_title(app: &mut TestApp, title: &str) -> Vec<(String, String)> {
    let page = app.get(EDIT).await;
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    assert!(page.body.contains(&format!("formaction=\"{PREVIEW}\"")));
    let mut fields = scrape_form(&page.body);
    set_field(&mut fields, "f.title", title);
    fields
}

/// Value of a string key in a small JSON answer.
fn json_value(body: &str, key: &str) -> Option<String> {
    let start = body.find(&format!("\"{key}\":\""))? + key.len() + 4;
    let end = start + body[start..].find('"')?;
    Some(body[start..end].replace("\\u003c", "<"))
}

#[tokio::test]
async fn plain_form_opens_the_compiled_page() {
    if !common::hugo_available() {
        return;
    }
    let _serial = common::hugo_serial().await;
    let mut app = app().await;
    app.login().await;
    let before = git(&app.repo_dir(), &["rev-parse", "HEAD"]);
    let fields = form_with_title(&mut app, "Brume, en aperçu").await;

    let resp = app.post_with_headers(PREVIEW, &fields, &[]).await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);
    let url = resp.location().to_string();
    assert!(url.starts_with("/edition/apercu/"), "{url}");
    assert!(url.ends_with("/series/foret-de-brume/"), "{url}");

    // The page shows the unsaved title, with the scroll script added.
    let page = app.get(&url).await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(html_unescape(&page.body).contains("Brume, en aperçu"));
    assert!(page.body.contains("/edition/static/preview-frame.js?v="));
    // `integrity` cannot be checked from a sandboxed page: removed.
    assert!(
        !page.body.contains("integrity="),
        "attribut integrity restant"
    );
    assert_eq!(page.headers["access-control-allow-origin"], "*");
    // Isolated from Esquisse, framed only by it, no address leaked.
    let csp = page.headers["content-security-policy"].to_str().unwrap();
    assert!(csp.starts_with("sandbox allow-scripts"), "{csp}");
    assert!(!csp.contains("allow-same-origin"), "{csp}");
    assert!(csp.contains("frame-ancestors 'self'"), "{csp}");
    assert_eq!(page.headers["x-frame-options"], "SAMEORIGIN");
    assert_eq!(page.headers["referrer-policy"], "no-referrer");
    assert_eq!(page.headers["cache-control"], "no-store");

    // Nothing saved: no commit, working copy clean, entry unchanged.
    assert_eq!(git(&app.repo_dir(), &["rev-parse", "HEAD"]), before);
    assert_eq!(git(&app.repo_dir(), &["status", "--porcelain"]), "");
    assert_eq!(app.site.remote_log().len(), 1);
    let raw = std::fs::read_to_string(
        app.repo_dir()
            .join("content/series/foret-de-brume/index.md"),
    )
    .unwrap();
    assert!(raw.contains("title: \"Forêt de brume\""));

    // The page's files are served without the session (a sandboxed frame
    // does not send it), and revalidated rather than downloaded again.
    let token_root = &url[..url.find("/series/").unwrap() + 1];
    let mut anonymous = TestApp {
        cookies: Default::default(),
        ..app
    };
    let css = page
        .body
        .split("href=\"")
        .skip(1)
        .map(|s| &s[..s.find('"').unwrap()])
        .find(|h| h.ends_with(".css"))
        .expect("feuille de style")
        .to_string();
    let css_resp = anonymous.get(&css).await;
    assert_eq!(css_resp.status, StatusCode::OK, "{css}");
    assert!(
        css_resp.headers["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/css")
    );
    let etag = css_resp.headers["etag"].to_str().unwrap().to_string();
    let again = anonymous
        .get_with_headers(&css, &[("if-none-match", &etag)])
        .await;
    assert_eq!(again.status, StatusCode::NOT_MODIFIED);

    // Folder without its slash: redirected, so relative links work.
    let bare = format!("{token_root}series");
    let resp = anonymous.get(&bare).await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER);
    assert_eq!(resp.location(), format!("{bare}/"));
    // Nothing outside the compiled site.
    for evil in ["..%2F..%2Fsite%2Fhugo.toml", "../../site/hugo.toml"] {
        let resp = anonymous.get(&format!("{token_root}{evil}")).await;
        assert_eq!(resp.status, StatusCode::NOT_FOUND, "{evil}");
        assert!(!resp.body.contains("baseURL"), "{evil}");
    }
    // An unknown token shows the "expired" message.
    let resp = anonymous
        .get("/edition/apercu/jeton-inconnu/series/foret-de-brume/")
        .await;
    assert_eq!(resp.status, StatusCode::NOT_FOUND);
    assert!(resp.body.contains("Cet aperçu n'existe plus"));
}

#[tokio::test]
async fn script_gets_the_address_and_warnings() {
    if !common::hugo_available() {
        return;
    }
    let _serial = common::hugo_serial().await;
    let mut app = app().await;
    app.login().await;
    let mut fields = form_with_title(&mut app, "Brume").await;
    let body = fields
        .iter()
        .find(|(k, _)| k == "body")
        .map(|(_, v)| v.clone())
        .unwrap();
    set_field(
        &mut fields,
        "body",
        &format!("{body}\r\n\r\n{{{{< photo \"absente.jpeg\" >}}}}\r\n"),
    );
    let resp = app.post_with_headers(PREVIEW, &fields, &[JSON]).await;
    assert_eq!(resp.status, StatusCode::OK, "{}", resp.body);
    assert!(
        resp.body
            .starts_with(r#"{"ok":true,"url":"/edition/apercu/"#)
    );
    assert!(resp.body.contains("absente.jpeg"), "{}", resp.body);
    let url = json_value(&resp.body, "url").unwrap();
    assert!(url.ends_with("/series/foret-de-brume/"));

    // The token stays the same for the user, and is forgotten at logout.
    let resp = app.post_with_headers(PREVIEW, &fields, &[JSON]).await;
    assert_eq!(json_value(&resp.body, "url").unwrap(), url);
    let csrf = app.csrf().await;
    app.post("/edition/logout", &[("csrf", &csrf)]).await;
    let resp = app.get(&url).await;
    assert_eq!(resp.status, StatusCode::NOT_FOUND);
    assert!(resp.body.contains("Cet aperçu n'existe plus"));
}

#[tokio::test]
async fn pending_photos_and_removals_are_previewed() {
    if !common::hugo_available() {
        return;
    }
    let _serial = common::hugo_serial().await;
    let mut app = app().await;
    app.login().await;
    let page = app.get(EDIT).await;
    let csrf = page.csrf();
    let resp = app
        .post_multipart(
            "/edition/photos/serie/foret-de-brume",
            &[],
            vec![FilePart {
                field: "photo",
                filename: "Nouvelle Photo.jpg",
                bytes: common::jpeg(640, 480, None),
            }],
            &[("x-csrf-token", &csrf), JSON],
        )
        .await;
    assert_eq!(resp.status, StatusCode::OK, "{}", resp.body);

    let page = app.get(EDIT).await;
    let mut fields = scrape_form(&page.body);
    // Take photo-02 out of the list, as the "Retirer" button would.
    let at = fields
        .iter()
        .position(|(k, v)| k == "ph.src" && v == "photo-02.jpg")
        .expect("photo-02 dans le formulaire");
    // ph.src, ph.pending, ph.title, ph.caption are repeated per photo.
    fields.drain(at..at + 4);
    let resp = app.post_with_headers(PREVIEW, &fields, &[JSON]).await;
    assert_eq!(resp.status, StatusCode::OK, "{}", resp.body);
    let url = json_value(&resp.body, "url").unwrap();
    let html = app.get(&url).await.body;
    assert!(html.contains("nouvelle-photo"), "photo en attente absente");
    assert!(!html.contains("photo-02"), "photo retirée encore présente");

    // Nothing of it reached the working copy.
    let folder = app.repo_dir().join("content/series/foret-de-brume");
    assert!(folder.join("photo-02.jpg").exists());
    assert!(!folder.join("nouvelle-photo.jpg").exists());
    assert_eq!(git(&app.repo_dir(), &["status", "--porcelain"]), "");
}

#[tokio::test]
async fn preview_needs_session_csrf_and_lock() {
    let mut app = app().await;
    // No session: back to the login page.
    let resp = app.post_with_headers(PREVIEW, &[], &[]).await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER);
    assert!(resp.location().ends_with("/login"));

    // Victor edits the series.
    app.login_as("victor", VICTOR_PASSWORD).await;
    let fields = form_with_title(&mut app, "Titre de Victor").await;
    let csrf = app.csrf().await;
    app.post("/edition/logout", &[("csrf", &csrf)]).await;

    // Michel cannot preview it (the lock is Victor's).
    let resp = app.login_as("michel", MICHEL_PASSWORD).await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER);
    let mut michel = fields.clone();
    set_field(&mut michel, "csrf", &app.csrf().await);
    let resp = app.post_with_headers(PREVIEW, &michel, &[JSON]).await;
    assert_eq!(resp.status, StatusCode::CONFLICT, "{}", resp.body);
    assert!(resp.body.contains("Victor"), "{}", resp.body);

    // Without the CSRF token: refused.
    let no_csrf: Vec<(String, String)> = michel.into_iter().filter(|(k, _)| k != "csrf").collect();
    let resp = app.post_with_headers(PREVIEW, &no_csrf, &[]).await;
    assert_eq!(resp.status, StatusCode::FORBIDDEN);

    // Unknown entry.
    let csrf = app.csrf().await;
    let resp = app
        .post_with_headers(
            "/edition/preview/entry/serie/n-existe-pas",
            &[("csrf".into(), csrf)],
            &[JSON],
        )
        .await;
    assert_eq!(resp.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn edit_page_without_script_has_the_preview_button() {
    let mut app = app().await;
    app.login().await;
    let page = app.get("/edition/single/a-propos").await;
    assert!(
        page.body
            .contains("formaction=\"/edition/preview/single/a-propos\" formtarget=\"_blank\""),
        "{}",
        page.body
    );
    // Esquisse's own pages still refuse to be framed.
    assert_eq!(page.headers["x-frame-options"], "DENY");
}

#[tokio::test]
async fn edit_page_has_the_preview_panel_and_script() {
    let mut app = app().await;
    app.login().await;
    let page = app.get(EDIT).await;
    let body = &page.body;
    assert!(body.contains("/edition/static/preview.js?v="));
    assert!(body.contains("id=\"preview-panel\""));
    // The frame is sandboxed without `allow-same-origin`.
    let frame = &body[body.find("<iframe").unwrap()..];
    let frame = &frame[..frame.find('>').unwrap()];
    assert!(frame.contains("sandbox=\"allow-scripts"), "{frame}");
    assert!(!frame.contains("allow-same-origin"), "{frame}");
    assert!(body.contains("Retour à l'édition"));

    for script in ["preview.js", "preview-frame.js"] {
        let resp = app.get(&format!("/edition/static/{script}")).await;
        assert_eq!(resp.status, StatusCode::OK, "{script}");
        assert!(
            resp.headers["content-type"]
                .to_str()
                .unwrap()
                .starts_with("text/javascript")
        );
    }

    // A read-only page (TOML front matter) has no preview script.
    let page = app.get("/edition/edit/page/archives").await;
    assert!(page.body.contains("Non modifiable"), "{}", page.body);
    assert!(!page.body.contains("preview.js"));
}
