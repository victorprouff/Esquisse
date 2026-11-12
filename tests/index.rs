//! Content index of the test site.

mod common;

use std::path::Path;

use esquisse::content::{list_entries, single_info};
use esquisse::contract;

#[test]
fn lists_series_pages_and_singles() {
    let site = Path::new(common::FIXTURE);
    let c = contract::load(site).unwrap().contract;

    let series = list_entries(site, c.content_type("serie").unwrap()).unwrap();
    let slugs: Vec<_> = series.iter().map(|e| e.slug.as_str()).collect();
    // date-desc
    assert_eq!(
        slugs,
        [
            "renards-a-l-aube",
            "foret-de-brume",
            "littoral-breton",
            "nuits-urbaines"
        ]
    );
    assert_eq!(series[1].title, "Forêt de brume");
    assert_eq!(series[1].date.as_deref(), Some("2026-09-03"));
    assert!(series.iter().all(|e| e.editable() && !e.draft));

    let pages = list_entries(site, c.content_type("page").unwrap()).unwrap();
    let slugs: Vec<_> = pages.iter().map(|e| e.slug.as_str()).collect();
    // sort = "title": Archives 2024, Carnet d'affût…, Un lapin et un renard
    assert_eq!(slugs, ["archives", "carnet-vexin", "lapinRenard"]);
    let archives = &pages[0];
    assert_eq!(archives.title, "Archives 2024");
    assert!(!archives.editable());
    assert!(archives.problem.as_ref().unwrap().contains("TOML"));
    assert!(pages[1].editable() && pages[2].editable());

    let singles: Vec<_> = c.singles.iter().map(|s| single_info(site, s)).collect();
    assert_eq!(singles.len(), 2);
    assert!(singles.iter().all(|s| s.exists && s.problem.is_none()));
    assert_eq!(singles[1].title.as_deref(), Some("À propos"));
}

#[test]
fn ignores_sections_hidden_and_excluded_folders() {
    let tmp = common::tempdir();
    let site = tmp.path().join("site");
    common::copy_dir(Path::new(common::FIXTURE), &site);
    // Folders that must not be listed.
    for dir in [
        "content/series/_brouillons",
        "content/series/.cache",
        "content/series/sans-index",
    ] {
        std::fs::create_dir_all(site.join(dir)).unwrap();
    }
    std::fs::write(
        site.join("content/series/_brouillons/index.md"),
        "---\n---\n",
    )
    .unwrap();
    std::fs::write(site.join("content/series/.cache/index.md"), "---\n---\n").unwrap();
    // A draft without date, and an invalid front matter.
    std::fs::create_dir_all(site.join("content/series/brouillon")).unwrap();
    std::fs::write(
        site.join("content/series/brouillon/index.md"),
        "---\ntitle: \"Brouillon\"\ndraft: true\n---\n",
    )
    .unwrap();
    std::fs::create_dir_all(site.join("content/series/casse")).unwrap();
    std::fs::write(
        site.join("content/series/casse/index.md"),
        "---\ntitle: [\n---\n",
    )
    .unwrap();

    let c = contract::load(&site).unwrap().contract;
    let series = list_entries(&site, c.content_type("serie").unwrap()).unwrap();
    let slugs: Vec<_> = series.iter().map(|e| e.slug.as_str()).collect();
    assert_eq!(series.len(), 6, "{slugs:?}");
    // Undated entries come last, by title.
    assert_eq!(&slugs[4..], ["brouillon", "casse"]);
    assert!(series[4].draft && series[4].editable());
    assert!(!series[5].editable());

    // `series` is excluded from pages.
    let pages = list_entries(&site, c.content_type("page").unwrap()).unwrap();
    assert!(pages.iter().all(|p| p.slug != "series"));
}
