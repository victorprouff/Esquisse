//! Step 5 acceptance test, server side.
//!
//! Copy of the test site + bare remote. « Carnet du Vexin » saved without a
//! change: no commit. Then a new page: a `#` heading, a task list with one
//! box ticked, a gallery of two uploaded photos and an edge-to-edge photo
//! with a caption, moved above the gallery; « Publier ». The text is the
//! one the editor writes for these steps (tests/editor/etape5-texte.md,
//! produced by editor/test/scenario.test.js). The remote gets one commit
//! with that exact text and the photos; with Hugo, the built page shows the
//! photo, then the gallery, with the caption.

mod common;

use std::process::Command;

use axum::http::StatusCode;
use common::{FilePart, TestApp, git, html_unescape, scrape_form, set_field};

const TEXT: &str = include_str!("editor/etape5-texte.md");
const DIR: &str = "content/une-matinee-au-marais";

#[tokio::test]
async fn write_a_page_with_photos_and_galleries() {
    let mut app = TestApp::new().await;
    app.login().await;

    // 1. An existing page, saved untouched: nothing to commit.
    let vexin = "/edition/edit/page/carnet-vexin";
    let page = app.get(vexin).await;
    let before = git(&app.site.remote, &["rev-parse", "main"]);
    let resp = app
        .post_fields(vexin, &scrape_form(&page.body), "publish")
        .await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);
    assert_eq!(resp.location(), "/edition/?ok=unchanged");
    assert_eq!(git(&app.site.remote, &["rev-parse", "main"]), before);

    // 2. A new page.
    let page = app.get("/edition/new/page").await;
    let csrf = page.csrf();
    let resp = app
        .post(
            "/edition/new/page",
            &[("csrf", &csrf), ("f.title", "Une matinée au marais")],
        )
        .await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);
    let path = resp.location().to_string();
    assert_eq!(path, "/edition/edit/page/une-matinee-au-marais");
    let after_creation = git(&app.site.remote, &["rev-parse", "main"])
        .trim()
        .to_string();

    // 3. Three photos, sent the way the blocks' sheets send them.
    let page = app.get(&path).await;
    let csrf = page.csrf();
    for name in ["heron.jpg", "roseaux.jpg", "etang.jpg"] {
        let resp = app
            .post_multipart(
                "/edition/photos/page/une-matinee-au-marais",
                &[],
                vec![FilePart {
                    field: "photo",
                    filename: name,
                    bytes: common::jpeg(900, 600, None),
                }],
                &[("x-csrf-token", &csrf), ("accept", "application/json")],
            )
            .await;
        assert_eq!(resp.status, StatusCode::OK, "{name} : {}", resp.body);
    }

    // 4. The editor's text, then « Publier ».
    let page = app.get(&path).await;
    let mut fields = scrape_form(&page.body);
    set_field(&mut fields, "body", TEXT);
    let resp = app.post_fields(&path, &fields, "publish").await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);
    assert_eq!(resp.location(), "/edition/?ok=published");

    // One commit: the text, exactly, and the photos, listed.
    let count = git(
        &app.site.remote,
        &["rev-list", "--count", &format!("{after_creation}..main")],
    );
    assert_eq!(count.trim(), "1");
    let mut files: Vec<String> = git(
        &app.site.remote,
        &["show", "--name-only", "--format=", "main"],
    )
    .lines()
    .map(str::to_string)
    .collect();
    files.sort();
    assert_eq!(
        files,
        [
            format!("{DIR}/etang.jpg"),
            format!("{DIR}/heron.jpg"),
            format!("{DIR}/index.md"),
            format!("{DIR}/roseaux.jpg"),
        ]
    );
    let index = git(&app.site.remote, &["show", &format!("main:{DIR}/index.md")]);
    let (front, body) = index[4..].split_once("\n---\n").expect("front matter");
    assert_eq!(body, TEXT, "texte publié à l'identique");
    for name in ["heron.jpg", "roseaux.jpg", "etang.jpg"] {
        let line = format!("  - src: {name}");
        assert!(front.lines().any(|l| l == line), "{front}");
    }

    // 5. The page built by Hugo: the photo, then the gallery.
    if !common::hugo_available() {
        eprintln!("hugo introuvable dans le PATH : vérification de la page compilée ignorée");
        return;
    }
    let _hugo = common::hugo_serial().await;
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
    // Only our page, to keep the build short.
    std::fs::remove_dir_all(published.join("content/series")).unwrap();
    for other in ["carnet-vexin", "lapinRenard"] {
        std::fs::remove_dir_all(published.join("content").join(other)).unwrap();
    }
    let out = Command::new("hugo")
        .arg("--source")
        .arg(&published)
        .arg("--destination")
        .arg(published.join("public"))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let html = html_unescape(
        &std::fs::read_to_string(published.join("public/une-matinee-au-marais/index.html"))
            .unwrap(),
    );
    assert!(
        html.contains("<input checked=\"\" disabled=\"\" type=\"checkbox\">"),
        "case cochée"
    );
    let main = &html[html.find("Revenir au printemps").expect("liste")..];
    let photo = main.find("photo-pleine").expect("photo bord à bord");
    let caption = main
        .find("au lever du soleil</figcaption>")
        .expect("légende");
    let gallery = main.find("data-gallery").expect("galerie");
    assert!(
        photo < caption && caption < gallery,
        "photo puis galerie : {photo} {caption} {gallery}"
    );
    let grid = &main[gallery..];
    let heron = grid.find("heron_").expect("heron dans la galerie");
    let roseaux = grid.find("roseaux_").expect("roseaux dans la galerie");
    assert!(heron < roseaux, "ordre de la galerie");
    assert!(main[photo..gallery].contains("etang_"), "photo de l'étang");
}
