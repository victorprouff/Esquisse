//! Shortcodes (step 5.1): reading and rewriting, against the vectors shared
//! with the editor's script, and on every text of the test site.

mod common;

use std::path::Path;

use esquisse::content::Document;
use esquisse::content::shortcodes::{BlockValues, Quote, blocks, cited_files, parse, rewrite};
use esquisse::contract::{ShortcodeDecl, ShortcodeKind, ShortcodeParam};
use serde_json::Value;

fn vectors() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/shortcodes/vecteurs.json"
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn s(v: &Value) -> String {
    v.as_str().unwrap().to_string()
}

fn strings(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .map(|a| a.iter().map(s).collect())
        .unwrap_or_default()
}

fn decls(v: &Value) -> Vec<ShortcodeDecl> {
    v["shortcodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| ShortcodeDecl {
            id: s(&d["id"]),
            label: s(&d["id"]),
            kind: match d["kind"].as_str().unwrap() {
                "photo" => ShortcodeKind::Photo,
                _ => ShortcodeKind::Gallery,
            },
            src: d.get("src").map(s),
            inner: d.get("inner").and_then(Value::as_bool).unwrap_or(false),
            insert: true,
            caption: d.get("caption").map(s),
            params: strings(d.get("params"))
                .into_iter()
                .map(|id| ShortcodeParam {
                    label: id.clone(),
                    id,
                    options: Vec::new(),
                })
                .collect(),
        })
        .collect()
}

#[test]
fn parse_vectors() {
    let v = vectors();
    for case in v["parse"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let text = s(&case["text"]);
        let tags = parse(&text);
        let want = case["tags"].as_array().unwrap();
        assert_eq!(
            tags.len(),
            want.len(),
            "{name} : nombre de balises {tags:?}"
        );
        for (t, w) in tags.iter().zip(want) {
            assert_eq!(t.source(&text), w["source"].as_str().unwrap(), "{name}");
            assert_eq!(t.name, s(&w["name"]), "{name}");
            let flag = |k: &str| w.get(k).and_then(Value::as_bool).unwrap_or(false);
            assert_eq!(t.closing, flag("closing"), "{name} : closing");
            assert_eq!(
                t.self_closing,
                flag("self_closing"),
                "{name} : self_closing"
            );
            assert_eq!(t.paired, flag("paired"), "{name} : paired");
            let params: Vec<(Option<String>, String, Quote)> = t
                .params
                .iter()
                .map(|p| (p.name.clone(), p.value.clone(), p.quote))
                .collect();
            let want_params: Vec<(Option<String>, String, Quote)> = w["params"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| {
                    let quote = match p[2].as_str().unwrap() {
                        "double" => Quote::Double,
                        "raw" => Quote::Raw,
                        _ => Quote::Bare,
                    };
                    (p[0].as_str().map(str::to_string), s(&p[1]), quote)
                })
                .collect();
            assert_eq!(params, want_params, "{name}");
            // Each parameter's range is its source.
            for p in &t.params {
                assert!(t.source(&text).contains(&text[p.start..p.end]), "{name}");
            }
        }
    }
}

#[test]
fn block_vectors() {
    let v = vectors();
    let decls = decls(&v);
    for case in v["blocks"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let text = s(&case["text"]);
        let tags = parse(&text);
        let got = blocks(&text, &tags, &decls);
        let want = case["blocks"].as_array().unwrap();
        assert_eq!(got.len(), want.len(), "{name} : {got:?}");
        for (b, w) in got.iter().zip(want) {
            assert_eq!(
                tags[b.tag].source(&text),
                w["source"].as_str().unwrap(),
                "{name}"
            );
            let kind = match b.kind {
                ShortcodeKind::Photo => "photo",
                ShortcodeKind::Gallery => "gallery",
            };
            assert_eq!(kind, w["kind"].as_str().unwrap(), "{name}");
            assert_eq!(b.files, strings(w.get("files")), "{name}");
            assert_eq!(b.pattern, w.get("pattern").map(s), "{name}");
            assert_eq!(
                b.all,
                w.get("all").and_then(Value::as_bool).unwrap_or(false),
                "{name}"
            );
            assert_eq!(b.caption, w.get("caption").map(s), "{name}");
            let params: Vec<(String, String)> = w
                .get("params")
                .and_then(Value::as_object)
                .map(|o| o.iter().map(|(k, v)| (k.clone(), s(v))).collect())
                .unwrap_or_default();
            assert_eq!(b.params, params, "{name}");
        }
    }
}

#[test]
fn rewrite_vectors() {
    let v = vectors();
    let decls = decls(&v);
    for case in v["rewrite"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let text = s(&case["text"]);
        let tags = parse(&text);
        let all = blocks(&text, &tags, &decls);
        let block = &all[case["block"].as_u64().unwrap() as usize];
        let tag = &tags[block.tag];
        let decl = decls.iter().find(|d| d.id == tag.name).unwrap();
        let w = &case["values"];
        let values = BlockValues {
            files: strings(w.get("files")),
            caption: w.get("caption").map(s).unwrap_or_default(),
            params: w
                .get("params")
                .and_then(Value::as_object)
                .map(|o| o.iter().map(|(k, v)| (k.clone(), s(v))).collect())
                .unwrap_or_default(),
        };
        let out = rewrite(&text, tag, decl, &values);
        assert_eq!(out, s(&case["expected"]), "{name}");
        // What was written reads back as what was asked.
        let again = blocks(&out, &parse(&out), &decls);
        let b = &again[case["block"].as_u64().unwrap() as usize];
        if block.pattern.is_none() || !values.files.is_empty() {
            assert_eq!(b.files, values.files, "{name} : relecture");
        }
        assert_eq!(
            b.caption.clone().unwrap_or_default(),
            values.caption,
            "{name} : relecture"
        );
    }
}

/// Every text of the test site: each block rewritten with its own values
/// gives back the text byte for byte.
#[test]
fn every_text_of_the_site_is_kept() {
    let site = Path::new(common::FIXTURE);
    let contract = esquisse::contract::load(site).unwrap().contract;
    assert_eq!(contract.shortcodes.len(), 2);
    let mut seen = 0;
    for path in markdown_files(&site.join("content")) {
        let raw = std::fs::read_to_string(&path).unwrap();
        let Ok(doc) = Document::parse(raw.clone()) else {
            continue;
        };
        let body = doc.body().to_string();
        let tags = parse(&body);
        for b in blocks(&body, &tags, &contract.shortcodes) {
            seen += 1;
            let tag = &tags[b.tag];
            let decl = contract.shortcode(&tag.name).unwrap();
            let values = BlockValues {
                files: if b.pattern.is_some() || b.all {
                    Vec::new()
                } else {
                    b.files.clone()
                },
                caption: b.caption.clone().unwrap_or_default(),
                params: b.params.clone(),
            };
            assert_eq!(
                rewrite(&body, tag, decl, &values),
                body,
                "{} : {}",
                path.display(),
                tag.source(&body)
            );
        }
    }
    assert_eq!(seen, 4, "les quatre blocs du carnet du Vexin");
}

#[test]
fn cited_files_of_the_vexin_notebook() {
    let site = Path::new(common::FIXTURE);
    let contract = esquisse::contract::load(site).unwrap().contract;
    let raw = std::fs::read_to_string(site.join("content/carnet-vexin/index.md")).unwrap();
    let doc = Document::parse(raw).unwrap();
    assert_eq!(
        cited_files(doc.body(), &contract.shortcodes),
        [
            "DSCF131.jpeg",
            "DSCF132.jpeg",
            "DSCF133.jpeg",
            "DSCF135.jpeg",
            "DSCF134.jpeg"
        ]
    );
}

fn markdown_files(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            out.extend(markdown_files(&p));
        } else if p.extension().is_some_and(|x| x == "md") {
            out.push(p);
        }
    }
    out
}
