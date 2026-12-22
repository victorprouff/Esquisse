//! Photo uploads, pending photos and thumbnails (step 3.3).

mod common;

use axum::http::StatusCode;
use common::{FilePart, TestApp, git, hidden_value, html_unescape};

const FORET: &str = "/edition/edit/serie/foret-de-brume";
const UPLOAD: &str = "/edition/photos/serie/foret-de-brume";

fn pending_dir(app: &TestApp, user: &str) -> std::path::PathBuf {
    app.site
        .data_dir()
        .join("pending/serie/foret-de-brume")
        .join(user)
}

/// Fields of the foret-de-brume form, unchanged, as a browser sends them.
fn foret_fields(csrf: &str, base: &str) -> Vec<(String, String)> {
    vec![
        ("csrf".into(), csrf.into()),
        ("base".into(), base.into()),
        ("f.title".into(), "Forêt de brume".into()),
        ("f.date".into(), "2026-09-03".into()),
        ("f.location".into(), "Forêt de Rambouillet".into()),
        (
            "f.description".into(),
            "Une matinée de septembre où la brume n'a pas voulu se lever.".into(),
        ),
        ("f.tags".into(), "paysage\r\nforêt".into()),
        ("f.fediverse.tootId".into(), "".into()),
        (
            "body".into(),
            "Une matinée de septembre où la brume n'a jamais vraiment levé.\r\n".into(),
        ),
    ]
}

async fn open(app: &mut TestApp) -> (String, String) {
    let page = app.get(FORET).await;
    assert_eq!(page.status, StatusCode::OK);
    (page.csrf(), hidden_value(&page.body, "base").unwrap())
}

#[tokio::test]
async fn plain_form_upload_keeps_the_input_and_commits_nothing() {
    let mut app = TestApp::new().await;
    app.login().await;
    let (csrf, base) = open(&mut app).await;
    let page = app.get(FORET).await;
    assert!(page.body.contains("Ajouter des photos"));
    assert!(
        page.body.contains(&format!(
            "formaction=\"/edition/photos/serie/foret-de-brume?csrf={}\"",
            csrf.replace('=', "&#61;")
        )) || page
            .body
            .contains("formaction=\"/edition/photos/serie/foret-de-brume?csrf=")
    );

    let mut fields = foret_fields(&csrf, &base);
    fields[2].1 = "Titre en cours de saisie".into();
    let fields: Vec<(&str, &str)> = fields
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let before = app.site.remote_log().len();
    let resp = app
        .post_multipart(
            &format!("{UPLOAD}?csrf={}", urlencode(&csrf)),
            &fields,
            vec![
                FilePart {
                    field: "photo",
                    filename: "Brume au lever.JPG",
                    bytes: common::jpeg(
                        800,
                        600,
                        Some(&common::full_exif(1, "2026:09:03 07:10:00")),
                    ),
                },
                FilePart {
                    field: "photo",
                    filename: "../../tranquille.png",
                    bytes: common::png_with_alpha(40, 30),
                },
            ],
            &[],
        )
        .await;
    assert_eq!(resp.status, StatusCode::OK, "{}", resp.body);
    let body = html_unescape(&resp.body);
    assert!(
        body.contains("2 photos ajoutées. Elles seront publiées à l'enregistrement."),
        "{body}"
    );
    assert!(
        body.contains("value=\"Titre en cours de saisie\""),
        "saisie conservée"
    );
    assert!(body.contains("brume-au-lever.jpg"));
    assert!(body.contains("tranquille.jpg"));
    assert!(body.contains("À enregistrer"));
    assert_eq!(app.site.remote_log().len(), before, "rien n'est commité");
    assert!(
        pending_dir(&app, "michel")
            .join("brume-au-lever.jpg")
            .is_file()
    );
    assert!(git(&app.repo_dir(), &["status", "--porcelain"]).is_empty());
}

fn urlencode(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

#[tokio::test]
async fn saving_commits_text_and_photos_together() {
    let mut app = TestApp::new().await;
    app.login().await;
    let (csrf, base) = open(&mut app).await;
    for (name, bytes) in [
        ("a.jpg", common::jpeg(300, 200, None)),
        ("b.jpg", common::webp(60, 40)),
    ] {
        let resp = app
            .post_multipart(
                UPLOAD,
                &[],
                vec![FilePart {
                    field: "photo",
                    filename: name,
                    bytes,
                }],
                &[("x-csrf-token", &csrf), ("accept", "application/json")],
            )
            .await;
        assert_eq!(resp.status, StatusCode::OK, "{}", resp.body);
        assert!(
            resp.body.starts_with("{\"ok\":true,\"name\":"),
            "{}",
            resp.body
        );
    }
    let fields = foret_fields(&csrf, &base);
    let mut pairs: Vec<(&str, &str)> = fields
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    pairs.push(("action", "save"));
    let resp = app.post(FORET, &pairs).await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);

    let log = app.site.remote_log();
    assert_eq!(
        log[0],
        "Michel Prouff <michel@example.fr>|Michel : modification de la série « Forêt de brume » (2 photos ajoutées)"
    );
    let files = git(
        &app.site.remote,
        &["show", "--name-only", "--format=", "main"],
    );
    let mut files: Vec<&str> = files.lines().collect();
    files.sort();
    assert_eq!(
        files,
        [
            "content/series/foret-de-brume/a.jpg",
            "content/series/foret-de-brume/b.jpg",
            "content/series/foret-de-brume/index.md"
        ]
    );
    let index = std::fs::read_to_string(
        app.repo_dir()
            .join("content/series/foret-de-brume/index.md"),
    )
    .unwrap();
    // Not migrated yet: the 8 photos the site already showed, then the new ones.
    let mut expected = String::from("photos:\n");
    for i in 1..=8 {
        expected.push_str(&format!("  - src: photo-0{i}.jpg\n"));
    }
    expected.push_str("  - src: a.jpg\n  - src: b.jpg\n");
    assert!(index.contains(&expected), "{index}");
    assert!(
        index.contains("cover: \"photo-01.jpg\""),
        "couverture d'origine conservée"
    );
    assert!(!pending_dir(&app, "michel").exists(), "attente vidée");
    assert!(git(&app.repo_dir(), &["status", "--porcelain"]).is_empty());
}

#[tokio::test]
async fn cancel_drops_pending_photos() {
    let mut app = TestApp::new().await;
    app.login().await;
    let (csrf, _) = open(&mut app).await;
    app.post_multipart(
        UPLOAD,
        &[],
        vec![FilePart {
            field: "photo",
            filename: "a.jpg",
            bytes: common::jpeg(100, 80, None),
        }],
        &[("x-csrf-token", &csrf), ("accept", "application/json")],
    )
    .await;
    assert!(pending_dir(&app, "michel").is_dir());
    let resp = app
        .post(FORET, &[("csrf", &csrf), ("action", "cancel")])
        .await;
    assert_eq!(resp.location(), "/edition/?ok=cancelled");
    assert!(!pending_dir(&app, "michel").exists());
    assert_eq!(app.site.remote_log().len(), 1);
}

#[tokio::test]
async fn refused_uploads() {
    let mut app = TestApp::new().await;
    app.login().await;
    let (csrf, _) = open(&mut app).await;
    let file = || {
        vec![FilePart {
            field: "photo",
            filename: "a.jpg",
            bytes: common::jpeg(100, 80, None),
        }]
    };

    // No CSRF token.
    let resp = app.post_multipart(UPLOAD, &[], file(), &[]).await;
    assert_eq!(resp.status, StatusCode::FORBIDDEN);
    let resp = app
        .post_multipart(&format!("{UPLOAD}?csrf=faux"), &[], file(), &[])
        .await;
    assert_eq!(resp.status, StatusCode::FORBIDDEN);

    let json = [
        ("x-csrf-token", csrf.as_str()),
        ("accept", "application/json"),
    ];
    // Not a photo, HEIC, too large.
    let resp = app
        .post_multipart(
            UPLOAD,
            &[],
            vec![FilePart {
                field: "photo",
                filename: "x.jpg",
                bytes: b"pas une image".to_vec(),
            }],
            &json,
        )
        .await;
    assert_eq!(resp.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        resp.body.contains("Ce fichier n'est pas une photo"),
        "{}",
        resp.body
    );
    let heic = b"\x00\x00\x00\x18ftypheic\x00\x00\x00\x00mif1heic".to_vec();
    let resp = app
        .post_multipart(
            UPLOAD,
            &[],
            vec![FilePart {
                field: "photo",
                filename: "IMG_1.HEIC",
                bytes: heic,
            }],
            &json,
        )
        .await;
    assert!(resp.body.contains("HEIC"), "{}", resp.body);
    let big = vec![0xFFu8; 51 * 1024 * 1024];
    let resp = app
        .post_multipart(
            UPLOAD,
            &[],
            vec![FilePart {
                field: "photo",
                filename: "big.jpg",
                bytes: big,
            }],
            &json,
        )
        .await;
    assert!(
        resp.body
            .contains("Photo trop volumineuse (plus de 50 Mo)."),
        "{}",
        resp.body
    );
    // Entries without such a folder, or forbidden names.
    let resp = app
        .post_multipart("/edition/photos/serie/..", &[], file(), &json)
        .await;
    assert_eq!(resp.status, StatusCode::NOT_FOUND);
    assert!(
        !pending_dir(&app, "michel").exists()
            || std::fs::read_dir(pending_dir(&app, "michel"))
                .unwrap()
                .count()
                == 0
    );
}

#[tokio::test]
async fn upload_needs_the_edit_lock() {
    let mut app = TestApp::new().await;
    app.login().await;
    let michel = app.cookies.clone();
    app.get(FORET).await; // Michel takes the lock.
    app.cookies.clear();
    app.login_as("victor", common::VICTOR_PASSWORD).await;
    let csrf = app.csrf().await;
    let resp = app
        .post_multipart(
            UPLOAD,
            &[],
            vec![FilePart {
                field: "photo",
                filename: "a.jpg",
                bytes: common::jpeg(100, 80, None),
            }],
            &[("x-csrf-token", &csrf), ("accept", "application/json")],
        )
        .await;
    assert_eq!(resp.status, StatusCode::CONFLICT);
    assert!(
        html_unescape(&resp.body).contains("Michel Prouff modifie ce contenu"),
        "{}",
        resp.body
    );
    assert!(!pending_dir(&app, "victor").exists());
    app.cookies = michel;
}

#[tokio::test]
async fn thumbnails_are_generated_and_cached() {
    let mut app = TestApp::new().await;
    app.login().await;
    let resp = app
        .get("/edition/thumb/serie/foret-de-brume/photo-01.jpg?w=320")
        .await;
    assert_eq!(resp.status, StatusCode::OK);
    assert_eq!(resp.headers["content-type"], "image/jpeg");
    let cache = app.site.data_dir().join("cache/thumbs");
    assert_eq!(std::fs::read_dir(&cache).unwrap().count(), 1);
    // Second request: from the cache (same bytes).
    let again = app
        .get("/edition/thumb/serie/foret-de-brume/photo-01.jpg?w=320")
        .await;
    assert_eq!(again.body.len(), resp.body.len());
    assert_eq!(std::fs::read_dir(&cache).unwrap().count(), 1);
    // Unsupported widths fall back to 320 (no cache growth).
    app.get("/edition/thumb/serie/foret-de-brume/photo-01.jpg?w=5000")
        .await;
    assert_eq!(std::fs::read_dir(&cache).unwrap().count(), 1);
    for bad in [
        "/edition/thumb/serie/foret-de-brume/index.md",
        "/edition/thumb/serie/foret-de-brume/absente.jpg",
        "/edition/thumb/serie/foret-de-brume/..%2F..%2F..%2Fhugo.toml",
        "/edition/thumb/serie/..%2Fseries/photo-01.jpg",
        "/edition/thumb/serie/foret-de-brume/photo-01.jpg?pending=1",
    ] {
        assert_eq!(app.get(bad).await.status, StatusCode::NOT_FOUND, "{bad}");
    }
    // Thumbnails of pending photos, for their owner.
    let (csrf, _) = open(&mut app).await;
    let resp = app
        .post_multipart(
            UPLOAD,
            &[],
            vec![FilePart {
                field: "photo",
                filename: "neuve.jpg",
                bytes: common::jpeg(900, 600, None),
            }],
            &[("x-csrf-token", &csrf), ("accept", "application/json")],
        )
        .await;
    assert!(
        resp.body.contains(
            "\"thumb\":\"/edition/thumb/serie/foret-de-brume/neuve.jpg?w=320&pending=1\""
        ),
        "{}",
        resp.body
    );
    let t = app
        .get("/edition/thumb/serie/foret-de-brume/neuve.jpg?w=320&pending=1")
        .await;
    assert_eq!(t.status, StatusCode::OK);
    assert!(t.body.len() < 40_000);
}
