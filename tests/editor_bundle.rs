//! static/editor.js is built from editor/ by `npm run build` and versioned,
//! so that building Esquisse needs no Node. These tests catch a forgotten
//! rebuild (sources changed since) and a hand-edited bundle, and check how
//! the file is served.

mod common;

use std::path::{Path, PathBuf};

use axum::http::StatusCode;
use common::TestApp;
use sha2::{Digest, Sha256};

const STALE: &str = "static/editor.js n'est plus à jour : lancez `npm run build` dans editor/";

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Same computation as `sourcesDigest` in editor/build.mjs.
fn sources_digest() -> String {
    let editor = root().join("editor");
    let mut files: Vec<String> = ["package.json", "package-lock.json", "build.mjs"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    files.extend(walk(&editor, "src"));
    files.sort();
    let mut h = Sha256::new();
    for f in files {
        let bytes = std::fs::read(editor.join(&f)).unwrap();
        h.update(format!("{f}\n{}\n", bytes.len()));
        h.update(&bytes);
    }
    hex(&h.finalize())
}

fn walk(base: &Path, dir: &str) -> Vec<String> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(base.join(dir)).unwrap() {
        let e = e.unwrap();
        let rel = format!("{dir}/{}", e.file_name().to_string_lossy());
        if e.file_type().unwrap().is_dir() {
            out.extend(walk(base, &rel));
        } else {
            out.push(rel);
        }
    }
    out
}

fn recorded(key: &str) -> String {
    let path: PathBuf = root().join("static/editor.js.sources");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("{STALE}"));
    text.lines()
        .filter(|l| !l.starts_with('#'))
        .find_map(|l| l.strip_prefix(&format!("{key} ")))
        .map(str::to_string)
        .unwrap_or_else(|| panic!("{STALE} (empreinte « {key} » absente)"))
}

#[test]
fn bundle_matches_its_sources() {
    assert_eq!(sources_digest(), recorded("sources"), "{STALE}");
}

#[test]
fn bundle_was_not_edited_by_hand() {
    let js = std::fs::read(root().join("static/editor.js")).unwrap();
    assert_eq!(
        hex(&Sha256::digest(&js)),
        recorded("editor.js"),
        "static/editor.js a été modifié à la main : modifiez editor/src/ puis lancez `npm run build` dans editor/"
    );
}

#[test]
fn bundle_is_csp_friendly() {
    let js = std::fs::read_to_string(root().join("static/editor.js")).unwrap();
    // No code built from strings (the policy has no 'unsafe-eval').
    for forbidden in ["eval(", "new Function("] {
        assert!(!js.contains(forbidden), "{forbidden} dans static/editor.js");
    }
    // No address outside Esquisse (no CDN).
    assert!(
        !js.contains("https://cdn"),
        "adresse de CDN dans static/editor.js"
    );
}

#[tokio::test]
async fn bundle_is_served_compressed_and_cached() {
    let mut app = TestApp::new().await;
    // The current version, as the pages link the style sheet.
    let login = app.get("/edition/login").await;
    let version = login
        .body
        .split("style.css?v=")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .expect("lien vers la feuille de style versionnée")
        .to_string();
    let url = format!("/edition/static/editor.js?v={version}");
    let header = |r: &common::TestResponse, name: &str| {
        r.headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
    };

    let plain = app.get(&url).await;
    assert_eq!(plain.status, StatusCode::OK);
    assert_eq!(
        header(&plain, "cache-control").as_deref(),
        Some("public, max-age=31536000, immutable")
    );
    assert_eq!(header(&plain, "content-encoding").as_deref(), None);
    assert_eq!(
        plain.body.len(),
        std::fs::metadata(root().join("static/editor.js"))
            .unwrap()
            .len() as usize
    );

    let gz = app
        .get_with_headers(&url, &[("accept-encoding", "gzip, deflate, br")])
        .await;
    assert_eq!(gz.status, StatusCode::OK);
    assert_eq!(header(&gz, "content-encoding").as_deref(), Some("gzip"));
    assert_eq!(header(&gz, "vary").as_deref(), Some("accept-encoding"));

    // An old or missing version: cached for a day only.
    let old = app.get("/edition/static/editor.js?v=ancienne").await;
    assert_eq!(
        header(&old, "cache-control").as_deref(),
        Some("public, max-age=86400")
    );
}
