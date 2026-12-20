//! « Historique » page (step 6.1): publications made with Esquisse and
//! outside it, attached to entries, without any Git detail.

mod common;

use axum::http::StatusCode;
use common::{FilePart, TestApp, git, scrape_form, set_field};

/// The page's text between two markers, for order checks.
fn position(html: &str, needle: &str) -> usize {
    html.find(needle)
        .unwrap_or_else(|| panic!("« {needle} » absent de la page :\n{html}"))
}

/// No commit id (40 hexadecimal characters) anywhere in the page.
fn assert_no_commit_id(html: &str) {
    let hex = |c: char| c.is_ascii_hexdigit();
    let longest = html
        .split(|c: char| !hex(c))
        .map(str::len)
        .max()
        .unwrap_or(0);
    assert!(longest < 40, "identifiant de commit dans la page");
}

#[tokio::test]
async fn publications_are_listed_newest_first_with_their_entries() {
    let mut app = TestApp::new().await;
    app.login().await;

    // A title change.
    let path = "/edition/edit/serie/foret-de-brume";
    let page = app.get(path).await;
    let mut fields = scrape_form(&page.body);
    set_field(&mut fields, "f.title", "Forêt de brume, au matin");
    let resp = app.post_fields(path, &fields, "publish").await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);

    // A new series with a photo.
    let page = app.get("/edition/new/serie").await;
    let csrf = page.csrf();
    let resp = app
        .post(
            "/edition/new/serie",
            &[
                ("csrf", &csrf),
                ("f.title", "Héron"),
                ("f.date", "2026-12-01"),
            ],
        )
        .await;
    let heron = resp.location().to_string();
    let page = app.get(&heron).await;
    let csrf = page.csrf();
    app.post_multipart(
        "/edition/photos/serie/heron",
        &[],
        vec![FilePart {
            field: "photo",
            filename: "heron.jpg",
            bytes: common::jpeg(300, 200, None),
        }],
        &[("x-csrf-token", &csrf), ("accept", "application/json")],
    )
    .await;
    let page = app.get(&heron).await;
    let resp = app
        .post_fields(&heron, &scrape_form(&page.body), "publish")
        .await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);

    let page = app.get("/edition/history").await;
    assert_eq!(page.status, StatusCode::OK);
    let html = &page.body;
    // Newest first; the author's first name is not repeated in the message.
    let publish = position(html, "Publication de la série « Héron »");
    let created = position(html, "Nouvelle série « Héron »");
    let edited = position(
        html,
        "Modification de la série « Forêt de brume, au matin »",
    );
    assert!(publish < created && created < edited, "ordre");
    // Author and date in words (the test clock decides « aujourd'hui » or not).
    assert!(html.contains("<strong>Michel Prouff</strong> · "), "auteur");
    assert!(
        html.contains(" décembre à ") || html.contains("aujourd"),
        "date en clair"
    );
    // Entries, with a link to their form, and what changed.
    assert!(html.contains("href=\"/edition/edit/serie/heron\">Série « Héron »</a> : texte ou informations modifiés, 1 photo ajoutée"), "{html}");
    assert!(html.contains("href=\"/edition/edit/serie/foret-de-brume\">Série « Forêt de brume, au matin »</a> : texte ou informations modifiés"));
    assert!(
        html.contains("Série « Héron »</a> : créée"),
        "accord : une série créée"
    );
    assert!(
        !html.contains("Faite en dehors d'Esquisse")
            || html.find("Faite en dehors").unwrap() > edited,
        "publications d'Esquisse non marquées"
    );
    assert!(
        !html.contains("index.md") && !html.contains("heron.jpg"),
        "noms de fichiers"
    );
    assert_no_commit_id(html);
    // Reachable from every page.
    assert!(
        page.body
            .contains("href=\"/edition/history\">Historique</a>")
    );
}

#[tokio::test]
async fn outside_changes_deletions_and_pending_publications_are_marked() {
    let mut app = TestApp::new().await;
    // A theme change pushed from elsewhere, by someone with an odd name.
    let elsewhere = app.site.elsewhere.clone();
    std::fs::write(elsewhere.join("themes/galerie/layouts/note.html"), "note").unwrap();
    git(&elsewhere, &["add", "--all"]);
    git(
        &elsewhere,
        &[
            "-c",
            "user.name=Ève & \"Cie\"",
            "commit",
            "--quiet",
            "-m",
            "Thème : une note",
        ],
    );
    git(&elsewhere, &["push", "--quiet", "origin", "main"]);
    app.login().await;

    // A deletion.
    let page = app.get("/edition/delete/serie/nuits-urbaines").await;
    let csrf = page.csrf();
    let resp = app
        .post("/edition/delete/serie/nuits-urbaines", &[("csrf", &csrf)])
        .await;
    assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);

    // A local commit that could not be pushed yet.
    let repo = app.repo_dir();
    std::fs::write(
        repo.join("content/a-propos.md"),
        "---\ntitle: À propos\n---\nEn attente.\n",
    )
    .unwrap();
    git(
        &repo,
        &[
            "commit",
            "--quiet",
            "-am",
            "Michel : modification de la page « À propos »",
        ],
    );

    let html = app.get("/edition/history").await.body;
    // Made by « Test »: the message keeps its first name.
    let pending = position(&html, "Michel : modification de la page « À propos »");
    assert!(
        html[pending..]
            .find("Pas encore en ligne")
            .is_some_and(|p| p < 400),
        "{html}"
    );
    // Deleted: no link any more.
    assert!(
        html.contains("<li>Série « nuits-urbaines » : supprimée</li>"),
        "{html}"
    );
    // Outside Esquisse, author escaped.
    let theme = position(&html, "Thème : une note");
    assert!(
        html[theme..].contains("Faite en dehors d&#39;Esquisse")
            || html[theme..].contains("Faite en dehors d'Esquisse")
    );
    let shown = &html[position(&html, "Thème : une note")..];
    assert!(
        shown.contains("<strong>Ève &#38; "),
        "nom échappé : {}",
        &shown[..300]
    );
    assert_no_commit_id(&html);
}

#[tokio::test]
async fn history_of_one_entry_and_pages() {
    let mut app = TestApp::new().await;
    // 35 publications elsewhere on one page, one on a series.
    for i in 0..35 {
        app.site.commit_elsewhere(
            "content/carnet-vexin/notes.txt",
            &format!("note {i}"),
            &format!("Victor : note {i}"),
        );
    }
    app.site.commit_elsewhere(
        "content/series/foret-de-brume/index.md",
        "---\ntitle: Forêt\n---\n",
        "Victor : forêt",
    );
    app.login().await;

    // Whole history: 30 per page.
    let first = app.get("/edition/history").await.body;
    assert_eq!(first.matches("class=\"history-item\"").count(), 30);
    assert!(first.contains("href=\"/edition/history?page=2\">Plus ancien"));
    assert!(!first.contains("Plus récent"));
    let second = app.get("/edition/history?page=2").await.body;
    assert!(second.contains("href=\"/edition/history\">← Plus récent"));
    assert!(second.contains("Victor : note 4"), "suite de la liste");

    // One entry: only its publications; link from its form.
    let form = app.get("/edition/edit/serie/foret-de-brume").await.body;
    assert!(
        form.contains(
            "href=\"/edition/history?entry=serie/foret-de-brume\">Historique de la série</a>"
        ),
        "{form}"
    );
    let one = app
        .get("/edition/history?entry=serie/foret-de-brume")
        .await
        .body;
    assert!(
        one.contains("<h1>Historique de la série « Forêt »</h1>"),
        "{one}"
    );
    assert!(one.contains("Victor : forêt") && !one.contains("note 3"));
    assert!(one.contains("← Retour au formulaire"));

    // A single page.
    let form = app.get("/edition/single/a-propos").await;
    assert_eq!(form.status, StatusCode::OK);
    assert!(
        form.body
            .contains("href=\"/edition/history?single=a-propos\">Historique : À propos</a>")
    );
    let single = app.get("/edition/history?single=a-propos").await;
    assert_eq!(single.status, StatusCode::OK);
    assert!(single.body.contains("<h1>Historique : À propos</h1>"));

    // Unknown or unsafe filters.
    for bad in [
        "/edition/history?entry=serie/absente",
        "/edition/history?entry=serie/..%2F..",
        "/edition/history?entry=inconnu/x",
        "/edition/history?single=absente",
    ] {
        assert_eq!(app.get(bad).await.status, StatusCode::NOT_FOUND, "{bad}");
    }
}
