//! Lossless front matter editing, checked on every entry of the test site.
//!
//! Written before the implementation (plan, step 2.1).

mod common;

use std::path::{Path, PathBuf};

use esquisse::content::document::{Document, FrontMatterFormat, YamlValue};
use serde_yaml_ng::Value;

/// Every Markdown file of the test site's `content/` folder.
fn content_files() -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "md") {
                out.push(p);
            }
        }
    }
    let mut out = Vec::new();
    walk(&Path::new(common::FIXTURE).join("content"), &mut out);
    out.sort();
    assert!(out.len() >= 10, "{out:?}");
    out
}

fn yaml_files() -> Vec<(PathBuf, String)> {
    content_files()
        .into_iter()
        .map(|p| {
            let raw = std::fs::read_to_string(&p).unwrap();
            (p, raw)
        })
        .filter(|(_, raw)| {
            Document::parse(raw.clone()).unwrap().format() == FrontMatterFormat::Yaml
        })
        .collect()
}

/// Lines that differ between two texts (same number of lines expected).
fn changed_lines(a: &str, b: &str) -> Vec<(String, String)> {
    let la: Vec<&str> = a.split_inclusive('\n').collect();
    let lb: Vec<&str> = b.split_inclusive('\n').collect();
    assert_eq!(
        la.len(),
        lb.len(),
        "nombre de lignes différent :\n{a}\n---\n{b}"
    );
    la.iter()
        .zip(&lb)
        .filter(|(x, y)| x != y)
        .map(|(x, y)| (x.to_string(), y.to_string()))
        .collect()
}

/// Converts a value as the writer intends it to be read back.
fn expected(v: &YamlValue) -> Value {
    match v {
        YamlValue::Str(s) | YamlValue::Text(s) | YamlValue::Date(s) => Value::String(s.clone()),
        YamlValue::Int(i) => Value::Number((*i).into()),
        YamlValue::Bool(b) => Value::Bool(*b),
        YamlValue::List(items) => {
            Value::Sequence(items.iter().cloned().map(Value::String).collect())
        }
        other => other.to_value(),
    }
}

#[test]
fn read_then_write_without_change_is_byte_identical() {
    for (path, raw) in yaml_files() {
        let mut doc = Document::parse(raw.clone()).unwrap();
        // Rewriting every top-level scalar with its own value, and the body
        // with itself, must not change a single byte.
        let keys: Vec<(String, Value)> = doc
            .values()
            .iter()
            .map(|(k, v)| (k.as_str().unwrap().to_string(), v.clone()))
            .collect();
        for (k, v) in keys {
            let value = match v {
                Value::String(s) => YamlValue::Str(s),
                Value::Number(n) if n.is_i64() => YamlValue::Int(n.as_i64().unwrap()),
                Value::Bool(b) => YamlValue::Bool(b),
                _ => continue,
            };
            doc.set(&[k.as_str()], &value).unwrap();
        }
        let body = doc.body().to_string();
        doc.set_body(&body).unwrap();
        assert_eq!(doc.as_str(), raw, "{}", path.display());
    }
}

#[test]
fn changing_the_title_changes_only_the_title_line() {
    for (path, raw) in yaml_files() {
        let mut doc = Document::parse(raw.clone()).unwrap();
        let title = "Nouveau titre : « avec » des # et des 'apostrophes'";
        doc.set(&["title"], &YamlValue::Str(title.into())).unwrap();
        let out = doc.as_str().to_string();
        let changed = changed_lines(&raw, &out);
        assert_eq!(changed.len(), 1, "{} : {changed:#?}", path.display());
        assert!(changed[0].0.starts_with("title:"), "{}", path.display());
        assert!(changed[0].1.starts_with("title: "), "{}", path.display());
        // Round trip.
        let again = Document::parse(out).unwrap();
        assert_eq!(again.get(&["title"]).and_then(Value::as_str), Some(title));
    }
}

#[test]
fn unknown_keys_and_comments_are_preserved() {
    let path = Path::new(common::FIXTURE).join("content/series/renards-a-l-aube/index.md");
    let raw = std::fs::read_to_string(path).unwrap();
    let mut doc = Document::parse(raw.clone()).unwrap();
    doc.set(&["title"], &YamlValue::Str("Autre".into()))
        .unwrap();
    doc.set(&["location"], &YamlValue::Str("Ailleurs".into()))
        .unwrap();
    doc.set(
        &["tags"],
        &YamlValue::List(vec!["un".into(), "deux".into()]),
    )
    .unwrap();
    let out = doc.as_str();
    for line in [
        "  tootId: \"\"   # ID du pouet d'annonce : active les commentaires\n",
        "resources:\n",
        "  - src: \"photo-03.jpg\"\n",
        "      caption: \"Elle a observé l'affût une longue minute avant de repartir.\"\n",
        "cover: \"photo-03.jpg\"\n",
    ] {
        assert!(out.contains(line), "ligne perdue : {line:?}\n{out}");
    }
    assert_eq!(changed_lines(&raw, out).len(), 3);
    // Body untouched.
    assert_eq!(doc.body(), Document::parse(raw).unwrap().body());

    let carnet = Path::new(common::FIXTURE).join("content/carnet-vexin/index.md");
    let raw = std::fs::read_to_string(carnet).unwrap();
    let mut doc = Document::parse(raw.clone()).unwrap();
    doc.set(&["weight"], &YamlValue::Int(25)).unwrap();
    doc.set(&["linkTitle"], &YamlValue::Str("Vexin".into()))
        .unwrap();
    let changed = changed_lines(&raw, doc.as_str());
    assert_eq!(changed.len(), 2, "{changed:#?}");
    assert!(doc.as_str().contains("menus: main\n"));
    assert!(
        doc.as_str()
            .contains("    params:\n      caption: \"Le lapin n'a jamais remarqué le renard.\"\n")
    );
}

#[test]
fn nested_key_changes_only_its_line() {
    for rel in [
        "content/series/renards-a-l-aube/index.md",
        "content/lapinRenard/index.md",
    ] {
        let raw = std::fs::read_to_string(Path::new(common::FIXTURE).join(rel)).unwrap();
        let mut doc = Document::parse(raw.clone()).unwrap();
        doc.set(
            &["fediverse", "tootId"],
            &YamlValue::Str("113456789012345678".into()),
        )
        .unwrap();
        let out = doc.as_str().to_string();
        let changed = changed_lines(&raw, &out);
        assert_eq!(changed.len(), 1, "{rel} : {changed:#?}");
        // The trailing comment of the line is kept.
        assert_eq!(
            changed[0].1,
            "  tootId: \"113456789012345678\"   # ID du pouet d'annonce : active les commentaires\n"
        );
        let again = Document::parse(out).unwrap();
        assert_eq!(
            again.get(&["fediverse", "tootId"]).and_then(Value::as_str),
            Some("113456789012345678")
        );
    }
}

#[test]
fn every_write_parses_back_to_the_written_value() {
    let values = [
        ("title", YamlValue::Str("Un titre: avec deux-points".into())),
        ("title", YamlValue::Str("#hashtag".into())),
        ("title", YamlValue::Str("true".into())),
        ("title", YamlValue::Str("2026".into())),
        ("title", YamlValue::Str("  espaces  ".into())),
        ("title", YamlValue::Str("guillemets \" et \\ barre".into())),
        ("title", YamlValue::Str("- tiret".into())),
        ("title", YamlValue::Str("Simple".into())),
        (
            "description",
            YamlValue::Text("Ligne 1\nLigne 2\n\n  Ligne 4 indentée".into()),
        ),
        (
            "description",
            YamlValue::Text("  commence par des espaces\net continue".into()),
        ),
        ("description", YamlValue::Text("Une seule ligne".into())),
        ("date", YamlValue::Date("2026-11-12".into())),
        ("weight", YamlValue::Int(-3)),
        ("draft", YamlValue::Bool(true)),
        (
            "tags",
            YamlValue::List(vec!["a, b".into(), "c\"d".into(), "".into()]),
        ),
        ("nouvelle", YamlValue::Str("clé ajoutée".into())),
        ("fediverse.tootId", YamlValue::Str("1".into())),
        ("profond.a.b", YamlValue::Str("créé".into())),
    ];
    for (path, raw) in yaml_files() {
        for (key, value) in &values {
            let mut doc = Document::parse(raw.clone()).unwrap();
            let keypath: Vec<&str> = key.split('.').collect();
            if let Err(e) = doc.set(&keypath, value) {
                panic!("{} : {key} : {e}", path.display());
            }
            let again = Document::parse(doc.as_str().to_string())
                .unwrap_or_else(|e| panic!("{} : {key} : {e}\n{}", path.display(), doc.as_str()));
            assert_eq!(
                again.get(&keypath),
                Some(&expected(value)),
                "{} : {key}\n{}",
                path.display(),
                doc.as_str()
            );
            // Other values are unchanged.
            let before = Document::parse(raw.clone()).unwrap();
            for (k, v) in before.values() {
                if k.as_str() != Some(keypath[0]) {
                    assert_eq!(again.values().get(k), Some(v), "{} : {k:?}", path.display());
                }
            }
            assert_eq!(again.body(), before.body(), "{}", path.display());
        }
    }
}

#[test]
fn removing_keys() {
    let raw = std::fs::read_to_string(
        Path::new(common::FIXTURE).join("content/series/renards-a-l-aube/index.md"),
    )
    .unwrap();
    let mut doc = Document::parse(raw.clone()).unwrap();
    doc.remove(&["location"]).unwrap();
    assert!(!doc.as_str().contains("location:"));
    assert_eq!(doc.as_str().lines().count(), raw.lines().count() - 1);
    // Removing a key that does not exist changes nothing.
    let before = doc.as_str().to_string();
    doc.remove(&["absent"]).unwrap();
    doc.remove(&["fediverse", "absent"]).unwrap();
    assert_eq!(doc.as_str(), before);
    // Removing the only child of a mapping removes the parent as well.
    doc.remove(&["fediverse", "tootId"]).unwrap();
    assert!(!doc.as_str().contains("fediverse"), "{}", doc.as_str());
    assert!(
        doc.as_str()
            .contains("resources:\n  - src: \"photo-01.jpg\"\n")
    );
    Document::parse(doc.as_str().to_string()).unwrap();
}

#[test]
fn body_is_replaced_and_endings_kept() {
    let raw =
        std::fs::read_to_string(Path::new(common::FIXTURE).join("content/lapinRenard/index.md"))
            .unwrap();
    assert!(!raw.ends_with('\n'));
    let mut doc = Document::parse(raw.clone()).unwrap();
    doc.set(&["title"], &YamlValue::Str("T".into())).unwrap();
    assert!(!doc.as_str().ends_with('\n'), "pas de saut de ligne ajouté");
    doc.set_body("Nouveau texte.\n").unwrap();
    assert!(doc.as_str().ends_with("---\nNouveau texte.\n"));
}

/// Small deterministic generator (no extra dependency).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn pick<'a>(&mut self, items: &'a [&'a str]) -> &'a str {
        items[(self.next() % items.len() as u64) as usize]
    }
}

#[test]
fn fuzz_strings_round_trip() {
    let pieces = [
        "a",
        "Z",
        "é",
        "œ",
        " ",
        "  ",
        ":",
        ": ",
        "#",
        " #",
        "'",
        "\"",
        "\\",
        "-",
        "- ",
        "[",
        "]",
        "{",
        "}",
        ",",
        "&",
        "*",
        "!",
        "|",
        ">",
        "%",
        "@",
        "`",
        "?",
        "\t",
        "true",
        "null",
        "~",
        "0",
        "1.5",
        "0x1F",
        "2026-01-01",
        "…",
        "🦊",
        "\u{2028}",
        "---",
        "...",
        "\n",
        "\n\n",
        "\r\n",
        "  \n",
    ];
    let bases = [
        "---\ntitle: \"x\"\nfediverse:\n  tootId: \"\"   # c\nresources:\n  - src: a\n---\nCorps\n",
        "---\r\ntitle: plain\r\ntags:\r\n- a\r\n---\r\n",
        "---\n---\n",
        "Pas d'en-tête du tout.\n",
        "\u{feff}---\ntitle: x\n---\n",
    ];
    let mut rng = Rng(0x2545F4914F6CDD1D);
    for i in 0..3000 {
        let n = 1 + (rng.next() % 6) as usize;
        let s: String = (0..n).map(|_| rng.pick(&pieces)).collect();
        let base = bases[i % bases.len()];
        let multiline = s.contains('\n');
        let (path, value): (Vec<&str>, YamlValue) = match i % 4 {
            0 => (vec!["title"], YamlValue::Str(s.replace(['\n', '\r'], " "))),
            1 => (
                vec!["description"],
                YamlValue::Text(s.replace("\r\n", "\n").replace('\r', "")),
            ),
            2 => (
                vec!["fediverse", "tootId"],
                YamlValue::Str(s.replace(['\n', '\r'], "")),
            ),
            _ => (vec!["tags"], YamlValue::List(vec![s.clone(), "b".into()])),
        };
        let mut doc = Document::parse(base.to_string()).unwrap();
        doc.set(&path, &value)
            .unwrap_or_else(|e| panic!("{s:?} ({multiline}) dans {base:?} : {e}"));
        let again = Document::parse(doc.as_str().to_string()).unwrap();
        assert_eq!(
            again.get(&path),
            Some(&expected(&value)),
            "{s:?}\n{}",
            doc.as_str()
        );
        assert_eq!(
            again.body(),
            Document::parse(base.to_string()).unwrap().body()
        );
    }
}

#[test]
fn file_without_front_matter_gets_one_only_when_needed() {
    let mut doc = Document::parse("Texte seul.\n".to_string()).unwrap();
    doc.set_body("Texte seul.\n").unwrap();
    doc.remove(&["title"]).unwrap();
    assert_eq!(doc.as_str(), "Texte seul.\n");
    doc.set(&["title"], &YamlValue::Str("Titre".into()))
        .unwrap();
    assert_eq!(doc.as_str(), "---\ntitle: \"Titre\"\n---\nTexte seul.\n");
}

#[test]
fn crlf_and_bom_files_keep_their_bytes() {
    let raw = "\u{feff}---\r\ntitle: \"A\"\r\ndate: 2026-01-01\r\n---\r\nCorps\r\nfin";
    let mut doc = Document::parse(raw.to_string()).unwrap();
    doc.set(&["title"], &YamlValue::Str("A".into())).unwrap();
    assert_eq!(doc.as_str(), raw);
    doc.set(&["location"], &YamlValue::Str("Ici".into()))
        .unwrap();
    assert_eq!(
        doc.as_str(),
        "\u{feff}---\r\ntitle: \"A\"\r\ndate: 2026-01-01\r\nlocation: \"Ici\"\r\n---\r\nCorps\r\nfin"
    );
}

#[test]
fn toml_files_are_never_modified() {
    let raw = std::fs::read_to_string(Path::new(common::FIXTURE).join("content/archives/index.md"))
        .unwrap();
    let mut doc = Document::parse(raw.clone()).unwrap();
    assert!(doc.set(&["title"], &YamlValue::Str("x".into())).is_err());
    assert!(doc.set_body("x").is_err());
    assert!(doc.remove(&["title"]).is_err());
    assert_eq!(doc.as_str(), raw);
}
