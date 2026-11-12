//! Step 2 acceptance test, end to end: copy of the test site and a bare
//! remote; log in; change the title of « Forêt de brume »; the remote gets
//! exactly one commit, by Michel Prouff, touching only that file and only
//! the `title` line. If `hugo` is installed, the published site shows the
//! new title.

mod common;

use std::path::Path;
use std::process::Command;

use axum::http::StatusCode;
use common::{TestApp, git, hidden_value, html_unescape};

const FILE: &str = "content/series/foret-de-brume/index.md";
const NEW_TITLE: &str = "Forêt de brume, à l'aube";

#[tokio::test]
async fn correcting_a_title_updates_the_site() {
    let mut app = TestApp::new().await;
    let before = git(&app.site.remote, &["rev-parse", "main"])
        .trim()
        .to_string();

    // Log in through the real form.
    let resp = app.login_as("michel", common::MICHEL_PASSWORD).await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER);

    // Open the series and submit the form with only the title changed.
    let page = app.get("/edition/edit/serie/foret-de-brume").await;
    assert_eq!(page.status, StatusCode::OK);
    let csrf = page.csrf();
    let base = hidden_value(&page.body, "base").unwrap();
    let value = |name: &str| {
        let marker = format!("name=\"{name}\" value=\"");
        let start = page.body.find(&marker).unwrap() + marker.len();
        let end = page.body[start..].find('"').unwrap() + start;
        html_unescape(&page.body[start..end])
    };
    let textarea = |name: &str| {
        let marker = format!("name=\"{name}\"");
        let after = &page.body[page.body.find(&marker).unwrap()..];
        let content = &after[after.find('>').unwrap() + 2..after.find("</textarea>").unwrap()];
        html_unescape(content).replace('\n', "\r\n")
    };
    let fields = [
        ("csrf", csrf),
        ("base", base),
        ("action", "publish".to_string()),
        ("f.title", NEW_TITLE.to_string()),
        ("f.date", value("f.date")),
        ("f.location", value("f.location")),
        ("f.description", textarea("f.description")),
        ("f.tags", textarea("f.tags")),
        ("f.fediverse.tootId", value("f.fediverse.tootId")),
        ("body", textarea("body")),
    ];
    let pairs: Vec<(&str, &str)> = fields.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let resp = app.post("/edition/edit/serie/foret-de-brume", &pairs).await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);

    // Exactly one new commit on the remote…
    let count = git(
        &app.site.remote,
        &["rev-list", "--count", &format!("{before}..main")],
    );
    assert_eq!(count.trim(), "1");
    // …by Michel Prouff…
    let author = git(&app.site.remote, &["log", "-1", "--format=%an", "main"]);
    assert_eq!(author.trim(), "Michel Prouff");
    // …touching only this file…
    let files = git(&app.site.remote, &["diff", "--name-only", &before, "main"]);
    assert_eq!(files.trim(), FILE);
    // …and only the title line.
    let diff = git(&app.site.remote, &["diff", "--unified=0", &before, "main"]);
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
            "+title: \"Forêt de brume, à l'aube\""
        ]
    );

    // Build the published site with Hugo, if available.
    let hugo = std::env::var("HUGO_BIN").unwrap_or_else(|_| "hugo".to_string());
    let available = Command::new(&hugo)
        .arg("version")
        .output()
        .is_ok_and(|o| o.status.success());
    if !available {
        eprintln!("hugo introuvable dans le PATH : vérification du site compilé ignorée");
        return;
    }
    let tmp = common::tempdir();
    let published = tmp.path().join("publie");
    git(
        tmp.path(),
        &[
            "clone",
            "--quiet",
            app.site.remote.to_str().unwrap(),
            published.to_str().unwrap(),
        ],
    );
    let out = Command::new(&hugo)
        .args(["--quiet", "--source"])
        .arg(&published)
        .args(["--destination"])
        .arg(published.join("public"))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "hugo a échoué : {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let html = std::fs::read_to_string(
        Path::new(&published).join("public/series/foret-de-brume/index.html"),
    )
    .unwrap();
    let html = html_unescape(&html);
    assert!(
        html.contains(NEW_TITLE),
        "nouveau titre absent de la page publiée"
    );
}
