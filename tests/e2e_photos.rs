//! Step 3 acceptance test: create a complete series from the tool.
//!
//! Copy of the test site (migrated theme) + bare remote; log in; « Nouvelle
//! série »; upload three photos (one with GPS and orientation 6); reorder;
//! cover on the second; caption on the first; publish. The remote gets one
//! commit (after the creation) with index.md and three reduced JPEGs without
//! GPS or serial number, orientation applied. With Hugo: the series page
//! shows the photos in the chosen order with the caption, and the home page
//! card uses the cover.

mod common;

use std::io::Cursor;
use std::process::Command;

use axum::http::StatusCode;
use common::{FilePart, TestApp, git, html_unescape, scrape_form, set_field};

const DIR: &str = "content/series/printemps-au-marais";

#[tokio::test]
async fn create_a_complete_series() {
    let mut app = TestApp::new().await;
    app.login().await;

    // 1. Nouvelle série.
    let page = app.get("/edition/new/serie").await;
    let csrf = page.csrf();
    let resp = app
        .post(
            "/edition/new/serie",
            &[
                ("csrf", &csrf),
                ("f.title", "Printemps au marais"),
                ("f.date", "2026-11-12"),
            ],
        )
        .await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);
    let path = resp.location().to_string();
    assert_eq!(path, "/edition/edit/serie/printemps-au-marais");
    let after_creation = git(&app.site.remote, &["rev-parse", "main"])
        .trim()
        .to_string();

    // 2. Three photos: a large one, one with GPS + orientation 6, a PNG.
    let page = app.get(&path).await;
    let csrf = page.csrf();
    let uploads = vec![
        (
            "heron.jpg",
            common::jpeg(
                3200,
                2400,
                Some(&common::full_exif(1, "2026:04:02 06:40:00")),
            ),
        ),
        (
            "IMG_2041.JPG",
            common::jpeg(400, 300, Some(&common::full_exif(6, "2026:04:01 18:05:00"))),
        ),
        ("roseaux.png", common::png_with_alpha(300, 200)),
    ];
    for (name, bytes) in uploads {
        let resp = app
            .post_multipart(
                "/edition/photos/serie/printemps-au-marais",
                &[],
                vec![FilePart {
                    field: "photo",
                    filename: name,
                    bytes,
                }],
                &[("x-csrf-token", &csrf), ("accept", "application/json")],
            )
            .await;
        assert_eq!(resp.status, StatusCode::OK, "{name} : {}", resp.body);
    }

    // 3. Reorder (roseaux first), cover on the second, caption on the first.
    let page = app.get(&path).await;
    let resp = app
        .post_fields(&path, &scrape_form(&page.body), "ph-up:roseaux.jpg")
        .await;
    let resp = app
        .post_fields(&path, &scrape_form(&resp.body), "ph-up:roseaux.jpg")
        .await;
    let resp = app
        .post_fields(&path, &scrape_form(&resp.body), "ph-cover:heron.jpg")
        .await;
    let mut fields = scrape_form(&resp.body);
    let srcs: Vec<String> = fields
        .iter()
        .filter(|(k, _)| k == "ph.src")
        .map(|(_, v)| v.clone())
        .collect();
    assert_eq!(srcs, ["roseaux.jpg", "heron.jpg", "img-2041.jpg"]);
    set_field(&mut fields, "ph.caption", "Les roseaux au lever du jour");
    // The date was proposed from the oldest photo.
    assert!(
        fields.contains(&("f.date".to_string(), "2026-04-01".to_string())),
        "{fields:?}"
    );

    // 4. Publish.
    let resp = app.post_fields(&path, &fields, "publish").await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);
    assert_eq!(resp.location(), "/edition/?ok=published");

    // One commit after the creation, with index.md and three JPEGs.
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
            format!("{DIR}/heron.jpg"),
            format!("{DIR}/img-2041.jpg"),
            format!("{DIR}/index.md"),
            format!("{DIR}/roseaux.jpg"),
        ]
    );
    let subject = git(&app.site.remote, &["log", "-1", "--format=%an|%s", "main"]);
    assert_eq!(
        subject.trim(),
        "Michel Prouff|Michel : publication de la série « Printemps au marais » (3 photos ajoutées)"
    );
    let index = git(&app.site.remote, &["show", &format!("main:{DIR}/index.md")]);
    assert_eq!(
        index,
        "---\ntitle: \"Printemps au marais\"\ndate: 2026-04-01\nphotos:\n  - src: roseaux.jpg\n    caption: Les roseaux au lever du jour\n  - src: heron.jpg\n  - src: img-2041.jpg\ncover: \"heron.jpg\"\n---\n"
    );

    // Reduced, cleaned, oriented.
    let blob = |name: &str| {
        let out = Command::new("git")
            .arg("-C")
            .arg(&app.site.remote)
            .args(["show", &format!("main:{DIR}/{name}")])
            .output()
            .unwrap();
        out.stdout
    };
    let heron = image::load_from_memory(&blob("heron.jpg")).unwrap();
    assert_eq!((heron.width(), heron.height()), (3000, 2250));
    let turned = blob("img-2041.jpg");
    let img = image::load_from_memory(&turned).unwrap();
    assert_eq!(
        (img.width(), img.height()),
        (300, 400),
        "orientation appliquée"
    );
    for name in ["heron.jpg", "img-2041.jpg", "roseaux.jpg"] {
        let bytes = blob(name);
        if let Ok(e) = exif::Reader::new().read_from_container(&mut Cursor::new(&bytes)) {
            assert!(
                e.get_field(exif::Tag::GPSLatitude, exif::In::PRIMARY)
                    .is_none(),
                "{name} : GPS"
            );
            assert!(
                e.get_field(exif::Tag::BodySerialNumber, exif::In::PRIMARY)
                    .is_none(),
                "{name} : série"
            );
        }
        assert!(!bytes.windows(6).any(|w| w == b"SERIE-"), "{name}");
    }

    // 5. The published site, built by Hugo.
    if !Command::new("hugo")
        .arg("version")
        .output()
        .is_ok_and(|o| o.status.success())
    {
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
    // Only our series, to keep the build short.
    for other in [
        "foret-de-brume",
        "littoral-breton",
        "nuits-urbaines",
        "renards-a-l-aube",
    ] {
        std::fs::remove_dir_all(published.join("content/series").join(other)).unwrap();
    }
    for page in ["carnet-vexin", "lapinRenard"] {
        std::fs::remove_dir_all(published.join("content").join(page)).unwrap();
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
        &std::fs::read_to_string(published.join("public/series/printemps-au-marais/index.html"))
            .unwrap(),
    );
    let gallery = &html[html.find("data-gallery").unwrap()..];
    let pos: Vec<usize> = ["roseaux_", "heron_", "img-2041_"]
        .iter()
        .map(|n| gallery.find(n).unwrap_or_else(|| panic!("{n} absente")))
        .collect();
    assert!(pos[0] < pos[1] && pos[1] < pos[2], "{pos:?}");
    assert!(gallery.contains("data-caption=\"Les roseaux au lever du jour\""));
    let home = std::fs::read_to_string(published.join("public/index.html")).unwrap();
    let card = &home[home.find("printemps-au-marais").unwrap()..];
    let card = &card[..card.find("</article>").unwrap_or(card.len())];
    assert!(
        card.contains("heron_"),
        "la carte utilise la couverture : {card}"
    );
}
