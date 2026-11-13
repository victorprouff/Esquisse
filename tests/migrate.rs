//! `esquisse migrate-photos` and the migrated theme (step 3.6).

mod common;

use std::path::Path;
use std::process::Command;

use esquisse::content::document::Document;
use esquisse::content::migrate::migrate_photos;
use esquisse::content::photos;
use esquisse::contract;

fn site_copy() -> (tempfile::TempDir, std::path::PathBuf) {
    let tmp = common::tempdir();
    let site = tmp.path().join("site");
    common::copy_dir(Path::new(common::FIXTURE), &site);
    (tmp, site)
}

#[test]
fn migration_fills_photos_from_files_and_resources() {
    let (_tmp, site) = site_copy();
    let c = contract::load(&site).unwrap().contract;
    let before =
        std::fs::read_to_string(site.join("content/series/renards-a-l-aube/index.md")).unwrap();

    let dry = migrate_photos(&site, &c, true).unwrap();
    assert_eq!(dry.changed.len(), 6, "{:#?}", dry.lines);
    assert_eq!(
        std::fs::read_to_string(site.join("content/series/renards-a-l-aube/index.md")).unwrap(),
        before,
        "simulation : rien n'est écrit"
    );

    let report = migrate_photos(&site, &c, false).unwrap();
    assert_eq!(report.changed.len(), 6, "{:#?}", report.lines);
    let after =
        std::fs::read_to_string(site.join("content/series/renards-a-l-aube/index.md")).unwrap();
    // Everything that was there is still there, `photos` is added at the end.
    assert!(
        after.starts_with(
            before
                .split("---\n")
                .nth(1)
                .map(|fm| format!("---\n{fm}"))
                .unwrap()
                .as_str()
        ),
        "{after}"
    );
    let doc = Document::parse(after).unwrap();
    let list = photos::read(&doc).unwrap();
    let names: Vec<&str> = list.iter().map(|p| p.src.as_str()).collect();
    assert_eq!(
        names,
        (1..=8)
            .map(|i| format!("photo-0{i}.jpg"))
            .collect::<Vec<_>>()
    );
    assert_eq!(list[0].title, "Premier rayon");
    assert_eq!(list[2].title, "La renarde");
    assert_eq!(
        list[2].caption,
        "Elle a observé l'affût une longue minute avant de repartir."
    );
    assert!(
        doc.get(&["resources"]).is_some(),
        "resources laissée en place"
    );
    assert_eq!(photos::read_cover(&doc).as_deref(), Some("photo-03.jpg"));
    assert!(
        report
            .lines
            .iter()
            .any(|l| l.contains("renards-a-l-aube") && l.contains("2 titre(s) et 1 légende(s)"))
    );

    // The TOML page has no photo: not mentioned. Running again changes nothing.
    let again = migrate_photos(&site, &c, false).unwrap();
    assert!(again.changed.is_empty());
    assert!(
        again.lines.iter().all(|l| l.ends_with("déjà migrée.")),
        "{:#?}",
        again.lines
    );
}

#[test]
fn command_line() {
    let (_tmp, site) = site_copy();
    let out = Command::new(env!("CARGO_BIN_EXE_esquisse"))
        .args(["migrate-photos", "--dry-run"])
        .arg(&site)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{stdout}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        stdout.contains("Simulation : 6 entrée(s) seraient migrées."),
        "{stdout}"
    );
    let out = Command::new(env!("CARGO_BIN_EXE_esquisse"))
        .arg("migrate-photos")
        .arg(&site)
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&out.stdout).contains("6 entrée(s) migrée(s)."));
}

fn hugo_available() -> bool {
    let ok = Command::new("hugo")
        .arg("version")
        .output()
        .is_ok_and(|o| o.status.success());
    if !ok {
        eprintln!("hugo introuvable dans le PATH : vérification du thème ignorée");
    }
    ok
}

#[test]
fn migrated_theme_publishes_exactly_the_photos_list() {
    if !hugo_available() {
        return;
    }
    let (_tmp, site) = site_copy();
    // Keep the build quick: only one series and its photos.
    for other in ["foret-de-brume", "littoral-breton", "nuits-urbaines"] {
        std::fs::remove_dir_all(site.join("content/series").join(other)).unwrap();
    }
    for page in ["carnet-vexin", "lapinRenard"] {
        std::fs::remove_dir_all(site.join("content").join(page)).unwrap();
    }
    let c = contract::load(&site).unwrap().contract;
    migrate_photos(&site, &c, false).unwrap();
    // Reorder, caption, and leave photo-08 out of the list.
    let path = site.join("content/series/renards-a-l-aube/index.md");
    let mut doc = Document::parse(std::fs::read_to_string(&path).unwrap()).unwrap();
    let mut list = photos::read(&doc).unwrap();
    list.retain(|p| p.src != "photo-08.jpg");
    list.swap(0, 4); // photo-05 first
    list[0].caption = "Légende écrite dans Esquisse".into();
    photos::write(&mut doc, &list, Some("photo-05.jpg")).unwrap();
    std::fs::write(&path, doc.as_str()).unwrap();

    let out = Command::new("hugo")
        .arg("--source")
        .arg(&site)
        .arg("--destination")
        .arg(site.join("public"))
        .output()
        .unwrap();
    let log = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.status.success(), "{log}");
    assert!(
        log.contains("« photo-08.jpg » est dans le dossier"),
        "avertissement attendu : {log}"
    );

    let html =
        std::fs::read_to_string(site.join("public/series/renards-a-l-aube/index.html")).unwrap();
    let html = common::html_unescape(&html);
    let gallery = &html[html.find("data-gallery").unwrap()..];
    let order: Vec<usize> = [
        "photo-05_",
        "photo-02_",
        "photo-03_",
        "photo-04_",
        "photo-01_",
    ]
    .iter()
    .map(|n| gallery.find(n).unwrap_or_else(|| panic!("{n} absente")))
    .collect();
    assert!(
        order.windows(2).all(|w| w[0] < w[1]),
        "ordre de la galerie : {order:?}"
    );
    assert!(!gallery.contains("photo-08_"), "photo hors liste publiée");
    assert!(gallery.contains("data-caption=\"Légende écrite dans Esquisse\""));
    assert!(gallery.contains("data-title=\"La renarde\""));
    assert!(html.contains("7 photos"), "compteur");
}
