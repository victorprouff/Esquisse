//! Theme contract: resolution, parsing and validation.

mod common;

use std::path::Path;

use esquisse::contract::{self, ContractError, FieldDefault, FieldKind, Sort};

fn site_copy() -> (tempfile::TempDir, std::path::PathBuf) {
    let tmp = common::tempdir();
    let site = tmp.path().join("site");
    common::copy_dir(Path::new(common::FIXTURE), &site);
    (tmp, site)
}

#[test]
fn fixture_contract_is_valid() {
    let loaded = contract::load(Path::new(common::FIXTURE)).unwrap();
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    let c = loaded.contract;
    assert!(c.source.ends_with("themes/galerie/cms.toml"));
    let ids: Vec<_> = c.types.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["serie", "page"]);
    let singles: Vec<_> = c.singles.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(singles, ["accueil", "a-propos"]);

    let serie = c.content_type("serie").unwrap();
    assert_eq!(serie.label_plural, "Séries");
    assert_eq!(serie.folder, "content/series");
    assert!(serie.photos && serie.body);
    assert_eq!(serie.sort, Sort::DateDesc);
    let date = serie.fields.iter().find(|f| f.id == "date").unwrap();
    assert_eq!(date.kind, FieldKind::Date);
    assert!(date.required);
    assert_eq!(date.default, Some(FieldDefault::Exif));
    let toot = serie.fields.last().unwrap();
    assert_eq!(toot.path, ["fediverse", "tootId"]);

    let page = c.content_type("page").unwrap();
    assert_eq!(page.exclude, ["series"]);
    assert_eq!(page.sort, Sort::Title);
    let layout = page.fields.iter().find(|f| f.id == "layout").unwrap();
    assert_eq!(layout.options.len(), 2);
    assert_eq!(layout.options[1].value, "gallery");
    assert_eq!(layout.empty_choice_label(), Some("Texte (par défaut)"));
    assert_eq!(c.single("accueil").unwrap().file, "content/_index.md");

    // Shortcodes shown as blocks by the editor.
    let photo = c.shortcode("photo").unwrap();
    assert_eq!(photo.kind, contract::ShortcodeKind::Photo);
    assert_eq!(photo.src.as_deref(), Some("src"));
    assert_eq!(photo.caption.as_deref(), Some("legende"));
    assert_eq!(photo.params[0].id, "taille");
    assert_eq!(photo.params[0].options.len(), 3);
    let galerie = c.shortcode("galerie").unwrap();
    assert_eq!(galerie.kind, contract::ShortcodeKind::Gallery);
    assert!(galerie.src.is_none() && galerie.params.is_empty());
}

#[test]
fn every_invalid_contract_reports_the_expected_messages() {
    let (_tmp, site) = site_copy();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/contracts");
    let mut count = 0;
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "toml"))
        .collect();
    files.sort();
    for path in files {
        let text = std::fs::read_to_string(&path).unwrap();
        let expected: Vec<&str> = text
            .lines()
            .filter_map(|l| l.strip_prefix("# attendu : "))
            .collect();
        assert!(
            !expected.is_empty(),
            "{} : aucune ligne « # attendu : »",
            path.display()
        );
        let err = contract::parse(&text, &site, &path)
            .map(|_| ())
            .expect_err(&format!("{} devrait être invalide", path.display()));
        let message = err.to_string();
        for e in expected {
            assert!(
                message.contains(e),
                "{} : message attendu absent : « {e} »\nmessages obtenus :\n{message}",
                path.display()
            );
        }
        count += 1;
    }
    assert!(count >= 9);
}

#[test]
fn all_errors_are_listed_at_once() {
    let (_tmp, site) = site_copy();
    let text = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/contracts/valeurs.toml"),
    )
    .unwrap();
    match contract::parse(&text, &site, Path::new("valeurs.toml")) {
        Err(ContractError::Invalid { errors, .. }) => assert!(errors.len() >= 10, "{errors:#?}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn root_contract_replaces_the_theme_contract() {
    let (_tmp, site) = site_copy();
    std::fs::write(
        site.join("cms.toml"),
        "version = 1\n[[singles]]\nid = \"accueil\"\nlabel = \"Accueil\"\nfile = \"content/_index.md\"\n",
    )
    .unwrap();
    let loaded = contract::load(&site).unwrap();
    assert_eq!(loaded.contract.source, site.join("cms.toml"));
    assert!(loaded.contract.types.is_empty());
    assert_eq!(loaded.contract.singles.len(), 1);
}

#[test]
fn theme_as_array_and_config_toml_fallback() {
    let (_tmp, site) = site_copy();
    let hugo = std::fs::read_to_string(site.join("hugo.toml")).unwrap();
    let hugo = hugo.replace("theme = \"galerie\"", "theme = [\"galerie\", \"autre\"]");
    std::fs::remove_file(site.join("hugo.toml")).unwrap();
    std::fs::write(site.join("config.toml"), hugo).unwrap();
    let path = contract::resolve(&site).unwrap();
    assert!(path.ends_with("themes/galerie/cms.toml"));
}

#[test]
fn missing_contract_has_a_clear_message() {
    let (_tmp, site) = site_copy();
    std::fs::remove_file(site.join("themes/galerie/cms.toml")).unwrap();
    let err = contract::load(&site).unwrap_err();
    assert_eq!(
        err.to_string(),
        "Ce site n'a pas de contrat d'édition (cms.toml)"
    );
}

#[test]
fn missing_hugo_config_is_reported() {
    let (_tmp, site) = site_copy();
    std::fs::remove_file(site.join("hugo.toml")).unwrap();
    let err = contract::load(&site).unwrap_err();
    assert!(
        err.to_string().contains("configuration Hugo introuvable"),
        "{err}"
    );
}

#[test]
fn missing_single_file_is_only_a_warning() {
    let (_tmp, site) = site_copy();
    std::fs::remove_file(site.join("content/a-propos.md")).unwrap();
    let loaded = contract::load(&site).unwrap();
    assert_eq!(loaded.warnings.len(), 1);
    assert!(loaded.warnings[0].contains("content/a-propos.md"));
}

#[cfg(unix)]
#[test]
fn symlink_leading_outside_is_refused() {
    let (tmp, site) = site_copy();
    let outside = tmp.path().join("dehors");
    std::fs::create_dir_all(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, site.join("content/lien")).unwrap();
    let text = "version = 1\n[[types]]\nid = \"x\"\nlabel = \"X\"\nfolder = \"content/lien\"\n";
    let err = contract::parse(text, &site, Path::new("cms.toml")).unwrap_err();
    assert!(err.to_string().contains("mène hors du site"), "{err}");
}

/// Until step 5, `[[shortcodes]]` were accepted and ignored; they are now
/// validated (see `tests/contracts/shortcodes.toml`). A minimal declaration
/// is enough, and a contract without any stays valid.
#[test]
fn shortcodes_minimal_declaration() {
    let (_tmp, site) = site_copy();
    let head =
        "version = 1\n[[singles]]\nid = \"a\"\nlabel = \"A\"\nfile = \"content/_index.md\"\n";
    let c = contract::parse(head, &site, Path::new("cms.toml"))
        .unwrap()
        .contract;
    assert!(c.shortcodes.is_empty());
    let text = format!(
        "{head}[[shortcodes]]\nid = \"galerie\"\nlabel = \"Galerie\"\nkind = \"gallery\"\n"
    );
    let c = contract::parse(&text, &site, Path::new("cms.toml"))
        .unwrap()
        .contract;
    assert_eq!(c.shortcodes.len(), 1);

    // The form of steps 1 to 4 (no `kind`): still valid, the shortcode
    // stays text, with a warning saying how to make it a block.
    let old = format!(
        "{head}[[shortcodes]]\nid = \"galerie\"\nlabel = \"Galerie\"\nformat = \"libre\"\n"
    );
    let loaded = contract::parse(&old, &site, Path::new("cms.toml")).unwrap();
    assert!(loaded.contract.shortcodes.is_empty());
    assert_eq!(loaded.warnings.len(), 1, "{:?}", loaded.warnings);
    assert!(loaded.warnings[0].contains("sans « kind », ce shortcode reste affiché en texte"));
}

/// A gallery whose list is between two tags (`inner`), kept out of the
/// insert buttons (`insert = false`).
#[test]
fn shortcode_with_its_list_between_the_tags() {
    let (_tmp, site) = site_copy();
    let head =
        "version = 1\n[[singles]]\nid = \"a\"\nlabel = \"A\"\nfile = \"content/_index.md\"\n";
    let parse = |keys: &str| {
        let text = format!("{head}[[shortcodes]]\nid = \"gallery\"\nlabel = \"Galerie\"\n{keys}");
        contract::parse(&text, &site, Path::new("cms.toml"))
    };
    // `src` is not needed for other parameters: the list is not one.
    let params = "[[shortcodes.params]]\nid = \"rows\"\nlabel = \"Rangées\"\n";
    let c = parse(&format!(
        "kind = \"gallery\"\ninner = true\ninsert = false\n{params}"
    ))
    .unwrap()
    .contract;
    assert!(c.shortcodes[0].inner && !c.shortcodes[0].insert);
    let c = parse("kind = \"gallery\"\n").unwrap().contract;
    assert!(!c.shortcodes[0].inner && c.shortcodes[0].insert);

    let photo = format!(
        "{:?}",
        parse("kind = \"photo\"\ninner = true\n").unwrap_err()
    );
    assert!(photo.contains("« inner » n'a de sens que"), "{photo}");
    let both = parse("kind = \"gallery\"\ninner = true\nsrc = \"src\"\n").unwrap_err();
    assert!(format!("{both:?}").contains("s'excluent"), "{both:?}");
}

#[test]
fn gender_is_optional_and_parsed() {
    let (_tmp, site) = site_copy();
    let text = "version = 1\n[[types]]\nid = \"a\"\nlabel = \"Livre\"\nfolder = \"content\"\ngender = \"m\"\n[[types]]\nid = \"b\"\nlabel = \"Photo\"\nfolder = \"content/series\"\ngender = \"f\"\n[[types]]\nid = \"c\"\nlabel = \"Série\"\nfolder = \"content/series\"\n";
    let c = contract::parse(text, &site, Path::new("cms.toml"))
        .unwrap()
        .contract;
    use esquisse::contract::Gender;
    assert_eq!(c.types[0].gender, Some(Gender::Masculine));
    assert_eq!(c.types[1].gender, Some(Gender::Feminine));
    assert_eq!(c.types[2].gender, None);
}
