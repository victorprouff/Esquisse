//! Shared helpers for integration tests.
//!
//! Every test works on a copy of `tests/fixtures/site-photo` in a temporary
//! directory, turned into a Git repository and pushed to a local bare
//! "remote". Nothing touches the network, nor the fixtures themselves.
//!
//! Temporary directories live under `CARGO_TARGET_TMPDIR` (inside the
//! project) rather than `/tmp`: a Hugo installed as a snap cannot see the
//! host's `/tmp`.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;

pub const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/site-photo");

/// Creates a temporary directory under the cargo target directory.
pub fn tempdir() -> tempfile::TempDir {
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    std::fs::create_dir_all(&base).unwrap();
    tempfile::Builder::new()
        .prefix("esquisse-")
        .tempdir_in(base)
        .unwrap()
}

/// Recursively copies a directory.
pub fn copy_dir(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).unwrap();
    for entry in std::fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let target = dst.join(entry.file_name());
        let ty = entry.file_type().unwrap();
        if ty.is_dir() {
            let name = entry.file_name();
            // Hugo outputs from manual runs on the fixture are not part of it.
            if name == "public" || name == "resources" {
                continue;
            }
            copy_dir(&entry.path(), &target);
        } else if ty.is_file() {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// Runs git synchronously in `dir`, panicking on failure; returns stdout.
pub fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.fr"])
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "init.defaultBranch=main",
        ])
        .args(args)
        .env("LC_ALL", "C")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?} a échoué : {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// A copy of the test site with a bare remote.
pub struct TestSite {
    pub tmp: tempfile::TempDir,
    /// Bare repository acting as the remote (`GIT_REPO`).
    pub remote: PathBuf,
    /// Another clone, used to simulate changes made elsewhere.
    pub elsewhere: PathBuf,
}

impl TestSite {
    pub fn new() -> TestSite {
        let tmp = tempdir();
        let seed = tmp.path().join("seed");
        copy_dir(Path::new(FIXTURE), &seed);
        git(&seed, &["init", "--quiet", "-b", "main"]);
        git(&seed, &["add", "--all"]);
        git(&seed, &["commit", "--quiet", "-m", "Site de test"]);
        let remote = tmp.path().join("remote.git");
        git(
            tmp.path(),
            &["init", "--quiet", "--bare", "-b", "main", "remote.git"],
        );
        git(
            &seed,
            &["push", "--quiet", remote.to_str().unwrap(), "main"],
        );
        std::fs::remove_dir_all(&seed).unwrap();
        let elsewhere = tmp.path().join("elsewhere");
        git(
            tmp.path(),
            &[
                "clone",
                "--quiet",
                remote.to_str().unwrap(),
                elsewhere.to_str().unwrap(),
            ],
        );
        TestSite {
            tmp,
            remote,
            elsewhere,
        }
    }

    /// Directory where Esquisse keeps its data (`DATA_DIR`).
    pub fn data_dir(&self) -> PathBuf {
        self.tmp.path().join("data")
    }

    /// Commits a change from the other clone and pushes it to the remote.
    pub fn commit_elsewhere(&self, file: &str, content: &str, message: &str) {
        let path = self.elsewhere.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
        git(&self.elsewhere, &["add", "--all"]);
        git(&self.elsewhere, &["commit", "--quiet", "-m", message]);
        git(&self.elsewhere, &["push", "--quiet", "origin", "main"]);
    }

    /// `git log` of the remote, one line per commit: `author|subject`.
    pub fn remote_log(&self) -> Vec<String> {
        git(&self.remote, &["log", "--format=%an <%ae>|%s", "main"])
            .lines()
            .map(str::to_string)
            .collect()
    }
}

// ---------------------------------------------------------------- HTTP tests

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use esquisse::clock::ManualClock;
use esquisse::config::Config;
use esquisse::repo::Repo;
use esquisse::web::{AppState, router};
use http_body_util::BodyExt;
use tower::ServiceExt;

pub const MICHEL_PASSWORD: &str = "mot de passe de Michel";
pub const VICTOR_PASSWORD: &str = "mot de passe de Victor";

/// Hashes are slow to compute: do it once per test binary.
fn hashes() -> &'static (String, String) {
    static HASHES: OnceLock<(String, String)> = OnceLock::new();
    HASHES.get_or_init(|| {
        (
            esquisse::auth::hash_password(MICHEL_PASSWORD).unwrap(),
            esquisse::auth::hash_password(VICTOR_PASSWORD).unwrap(),
        )
    })
}

/// Environment for a test configuration cloning the test site's remote.
pub fn test_env(site: &TestSite, public_url: &str) -> HashMap<String, String> {
    let (michel, victor) = hashes();
    let mut env = HashMap::new();
    env.insert(
        "CMS_USERS".to_string(),
        format!(
            "michel:{michel}:Michel Prouff:michel@example.fr\nvictor:{victor}:Victor Prouff:victor@example.fr"
        ),
    );
    env.insert("CMS_SECRET".to_string(), "s".repeat(43));
    env.insert("CMS_PUBLIC_URL".to_string(), public_url.to_string());
    env.insert("GIT_REPO".to_string(), site.remote.display().to_string());
    env.insert(
        "SITE_PUBLIC_URL".to_string(),
        "https://photo.example.fr".to_string(),
    );
    env.insert(
        "DATA_DIR".to_string(),
        site.data_dir().display().to_string(),
    );
    env
}

/// A response with its body read.
#[derive(Debug)]
pub struct TestResponse {
    pub status: StatusCode,
    pub headers: axum::http::HeaderMap,
    pub body: String,
}

impl TestResponse {
    pub fn location(&self) -> &str {
        self.headers
            .get(header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
    }

    pub fn set_cookies(&self) -> Vec<String> {
        self.headers
            .get_all(header::SET_COOKIE)
            .iter()
            .map(|v| v.to_str().unwrap().to_string())
            .collect()
    }

    /// Value of the first `name="csrf"` hidden field.
    pub fn csrf(&self) -> String {
        hidden_value(&self.body, "csrf").expect("pas de jeton CSRF dans la page")
    }
}

/// Value of a hidden input in a page.
pub fn hidden_value(html: &str, name: &str) -> Option<String> {
    let marker = format!("name=\"{name}\" value=\"");
    let start = html.find(&marker)? + marker.len();
    let end = html[start..].find('"')? + start;
    Some(html_unescape(&html[start..end]))
}

/// Minimal HTML unescaping for attribute values and text.
pub fn html_unescape(s: &str) -> String {
    s.replace("&#43;", "+")
        .replace("&#47;", "/")
        .replace("&#61;", "=")
        .replace("&#34;", "\"")
        .replace("&#39;", "'")
        .replace("&#60;", "<")
        .replace("&#62;", ">")
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// The application with a cookie jar, driven without a real server.
pub struct TestApp {
    pub site: TestSite,
    pub state: AppState,
    pub router: Router,
    pub clock: Arc<ManualClock>,
    pub cookies: HashMap<String, String>,
}

impl TestApp {
    pub async fn new() -> TestApp {
        let site = TestSite::new();
        let env = test_env(&site, "http://localhost:8080/edition");
        Self::with_env(site, env).await
    }

    pub async fn with_env(site: TestSite, env: HashMap<String, String>) -> TestApp {
        let config = Config::from_lookup(&|name| env.get(name).cloned()).unwrap();
        let repo = Repo::from_config(&config).await.unwrap();
        let clock = Arc::new(ManualClock::default());
        let state = AppState::with_clock(config, repo, clock.clone());
        TestApp {
            router: router(state.clone()),
            site,
            state,
            clock,
            cookies: HashMap::new(),
        }
    }

    /// Working copy used by the application.
    pub fn repo_dir(&self) -> PathBuf {
        self.state.repo().dir().to_path_buf()
    }

    async fn send(&mut self, req: Request<Body>) -> TestResponse {
        let resp = self.router.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let headers = resp.headers().clone();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let response = TestResponse {
            status,
            headers,
            body: String::from_utf8_lossy(&bytes).into_owned(),
        };
        for c in response.set_cookies() {
            let first = c.split(';').next().unwrap();
            let (name, value) = first.split_once('=').unwrap();
            if c.contains("Max-Age=0") || value.is_empty() {
                self.cookies.remove(name);
            } else {
                self.cookies.insert(name.to_string(), value.to_string());
            }
        }
        response
    }

    fn cookie_header(&self) -> String {
        self.cookies
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("; ")
    }

    pub async fn get(&mut self, path: &str) -> TestResponse {
        let req = Request::get(path)
            .header(header::COOKIE, self.cookie_header())
            .body(Body::empty())
            .unwrap();
        self.send(req).await
    }

    pub async fn post(&mut self, path: &str, fields: &[(&str, &str)]) -> TestResponse {
        let body = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(fields)
            .finish();
        let req = Request::post(path)
            .header(header::COOKIE, self.cookie_header())
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(body))
            .unwrap();
        self.send(req).await
    }

    /// Logs in through the real form; returns the login response.
    pub async fn login_as(&mut self, user: &str, password: &str) -> TestResponse {
        let page = self.get("/edition/login").await;
        let csrf = page.csrf();
        self.post(
            "/edition/login",
            &[("username", user), ("password", password), ("csrf", &csrf)],
        )
        .await
    }

    pub async fn login(&mut self) {
        let resp = self.login_as("michel", MICHEL_PASSWORD).await;
        assert_eq!(resp.status, StatusCode::SEE_OTHER, "{}", resp.body);
    }

    /// CSRF token of the logged-in session (read from a page).
    pub async fn csrf(&mut self) -> String {
        self.get("/edition/").await.csrf()
    }
}

// ---------------------------------------------------------------- Test images

use esquisse::images::exif::{ExifData, ExifValue, insert_app1};

/// A gradient image, so that orientation can be checked from the pixels:
/// the top-left corner is dark, the right edge is red.
pub fn gradient(w: u32, h: u32) -> image::RgbImage {
    image::RgbImage::from_fn(w, h, |x, y| {
        image::Rgb([(x * 255 / w.max(1)) as u8, (y * 255 / h.max(1)) as u8, 40])
    })
}

/// EXIF with everything a phone or camera writes, including what must
/// disappear (GPS, serial numbers, software).
pub fn full_exif(orientation: u16, taken: &str) -> ExifData {
    ExifData {
        ifd0: vec![
            (0x010F, ExifValue::Ascii("FUJIFILM".into())),
            (0x0110, ExifValue::Ascii("X-T5".into())),
            (0x0112, ExifValue::Short(vec![orientation])),
            (0x0131, ExifValue::Ascii("Logiciel secret 1.0".into())),
            (0x013B, ExifValue::Ascii("Auteur Privé".into())),
        ],
        exif: vec![
            (0x829A, ExifValue::Rational(vec![(1, 250)])),
            (0x829D, ExifValue::Rational(vec![(28, 10)])),
            (0x8827, ExifValue::Short(vec![400])),
            (0x9003, ExifValue::Ascii(taken.into())),
            (0x920A, ExifValue::Rational(vec![(56, 1)])),
            (0xA431, ExifValue::Ascii("SERIE-BOITIER-123".into())),
            (0xA434, ExifValue::Ascii("XF56mmF1.2 R".into())),
            (0xA435, ExifValue::Ascii("SERIE-OBJECTIF-456".into())),
        ],
        gps: vec![
            (0x0001, ExifValue::Ascii("N".into())),
            (0x0002, ExifValue::Rational(vec![(48, 1), (51, 1), (2, 1)])),
            (0x0003, ExifValue::Ascii("E".into())),
            (0x0004, ExifValue::Rational(vec![(2, 1), (21, 1), (7, 1)])),
        ],
    }
}

/// A JPEG of `w`×`h` pixels, with the given EXIF (if any).
pub fn jpeg(w: u32, h: u32, exif: Option<&ExifData>) -> Vec<u8> {
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90)
        .encode_image(&gradient(w, h))
        .unwrap();
    match exif {
        Some(e) => insert_app1(&out, &e.to_app1()),
        None => out,
    }
}

/// A PNG with transparency.
pub fn png_with_alpha(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbaImage::from_fn(w, h, |x, _| {
        image::Rgba([10, 20, 30, if x < w / 2 { 0 } else { 255 }])
    });
    let mut out = Vec::new();
    image::DynamicImage::ImageRgba8(img)
        .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

/// A lossless WebP.
pub fn webp(w: u32, h: u32) -> Vec<u8> {
    let img = image::DynamicImage::ImageRgb8(gradient(w, h)).to_rgba8();
    let mut out = Vec::new();
    image::codecs::webp::WebPEncoder::new_lossless(&mut out)
        .encode(img.as_raw(), w, h, image::ExtendedColorType::Rgba8)
        .unwrap();
    out
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// A PNG header announcing `w`×`h` pixels, with no real pixel data:
/// a "decompression bomb" that must be refused before decoding.
pub fn png_bomb(w: u32, h: u32) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = b"IHDR".to_vec();
    ihdr.extend(w.to_be_bytes());
    ihdr.extend(h.to_be_bytes());
    ihdr.extend([8, 2, 0, 0, 0]);
    out.extend(13u32.to_be_bytes());
    out.extend(&ihdr);
    out.extend(crc32(&ihdr).to_be_bytes());
    // A tiny (and wrong) IDAT, then IEND: enough for a header reader.
    for (name, data) in [
        (&b"IDAT"[..], &b"\x78\x9c\x03\x00\x00\x00\x00\x01"[..]),
        (b"IEND", b""),
    ] {
        let mut chunk = name.to_vec();
        chunk.extend_from_slice(data);
        out.extend((data.len() as u32).to_be_bytes());
        out.extend(&chunk);
        out.extend(crc32(&chunk).to_be_bytes());
    }
    out
}

/// A real photo from `tests/images/`, or `None` (with a message) if absent.
pub fn real_photo(name: &str) -> Option<Vec<u8>> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/images")
        .join(name);
    match std::fs::read(&path) {
        Ok(b) => Some(b),
        Err(_) => {
            eprintln!("photo de test absente ({}) : test ignoré", path.display());
            None
        }
    }
}

/// A file part of a multipart request.
pub struct FilePart<'a> {
    pub field: &'a str,
    pub filename: &'a str,
    pub bytes: Vec<u8>,
}

impl TestApp {
    /// Sends a `multipart/form-data` POST (photo uploads).
    pub async fn post_multipart(
        &mut self,
        path: &str,
        fields: &[(&str, &str)],
        files: Vec<FilePart<'_>>,
        extra_headers: &[(&str, &str)],
    ) -> TestResponse {
        let boundary = "----esquisse-test-boundary-7MA4YWxkTrZu0gW";
        let mut body: Vec<u8> = Vec::new();
        for (k, v) in fields {
            body.extend(
                format!(
                    "--{boundary}\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n"
                )
                .as_bytes(),
            );
        }
        for f in files {
            body.extend(
                format!(
                    "--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"; filename=\"{}\"\r\nContent-Type: application/octet-stream\r\n\r\n",
                    f.field, f.filename
                )
                .as_bytes(),
            );
            body.extend(f.bytes);
            body.extend(b"\r\n");
        }
        body.extend(format!("--{boundary}--\r\n").as_bytes());
        let mut req = Request::post(path)
            .header(header::COOKIE, self.cookie_header())
            .header(
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary}"),
            );
        for (k, v) in extra_headers {
            req = req.header(*k, *v);
        }
        self.send(req.body(Body::from(body)).unwrap()).await
    }
}

/// Value of an attribute in a tag.
pub fn attr(tag: &str, name: &str) -> Option<String> {
    let marker = format!(" {name}=\"");
    let start = tag.find(&marker)? + marker.len();
    let end = tag[start..].find('"')? + start;
    Some(html_unescape(&tag[start..end]))
}

/// Fields of the first `<form method="post">` of a page, in document order,
/// as a browser would send them (no file inputs, no buttons, unchecked
/// boxes omitted). Textarea values: browsers send CRLF line endings.
pub fn scrape_form(html: &str) -> Vec<(String, String)> {
    let start = html
        .find("<form method=\"post\"")
        .expect("pas de formulaire");
    let end = html[start..]
        .find("</form>")
        .map(|e| start + e)
        .unwrap_or(html.len());
    let form = &html[start..end];
    let mut out = Vec::new();
    let mut pos = 0;
    loop {
        let next = ["<input", "<textarea", "<select"]
            .iter()
            .filter_map(|t| form[pos..].find(t).map(|i| (pos + i, *t)))
            .min_by_key(|(i, _)| *i);
        let Some((i, kind)) = next else { break };
        let tag_end = i + form[i..].find('>').unwrap();
        let tag = &form[i..tag_end];
        pos = tag_end + 1;
        let Some(name) = attr(tag, "name") else {
            continue;
        };
        if tag.contains(" disabled") {
            continue;
        }
        match kind {
            "<input" => {
                let ty = attr(tag, "type").unwrap_or_else(|| "text".into());
                match ty.as_str() {
                    "file" | "submit" => {}
                    "checkbox" => {
                        if tag.contains(" checked") {
                            out.push((name, attr(tag, "value").unwrap_or_else(|| "on".into())));
                        }
                    }
                    _ => out.push((name, attr(tag, "value").unwrap_or_default())),
                }
            }
            "<textarea" => {
                let close = pos + form[pos..].find("</textarea>").unwrap();
                let content = &form[pos..close];
                let content = content.strip_prefix('\n').unwrap_or(content);
                // Like a browser: CR LF in the page becomes LF, then the
                // value is sent with CR LF line endings.
                let value = html_unescape(content)
                    .replace("\r\n", "\n")
                    .replace('\n', "\r\n");
                out.push((name, value));
                pos = close;
            }
            _ => {
                let close = pos + form[pos..].find("</select>").unwrap();
                let selected = form[pos..close]
                    .split("<option")
                    .skip(1)
                    .find(|o| o.contains(" selected"))
                    .and_then(|o| attr(o, "value"))
                    .unwrap_or_default();
                out.push((name, selected));
                pos = close;
            }
        }
    }
    out
}

/// Replaces (or adds) the first field `name`.
pub fn set_field(fields: &mut Vec<(String, String)>, name: &str, value: &str) {
    match fields.iter_mut().find(|(k, _)| k == name) {
        Some((_, v)) => *v = value.to_string(),
        None => fields.push((name.to_string(), value.to_string())),
    }
}

impl TestSite {
    /// Commits binary and text files from the other clone, and pushes.
    pub fn commit_files_elsewhere(&self, files: &[(&str, Vec<u8>)], message: &str) {
        for (path, bytes) in files {
            let full = self.elsewhere.join(path);
            std::fs::create_dir_all(full.parent().unwrap()).unwrap();
            std::fs::write(full, bytes).unwrap();
        }
        git(&self.elsewhere, &["add", "--all"]);
        git(&self.elsewhere, &["commit", "--quiet", "-m", message]);
        git(&self.elsewhere, &["push", "--quiet", "origin", "main"]);
    }
}

impl TestApp {
    /// Posts form fields plus an `action`.
    pub async fn post_fields(
        &mut self,
        path: &str,
        fields: &[(String, String)],
        action: &str,
    ) -> TestResponse {
        let mut pairs: Vec<(&str, &str)> = fields
            .iter()
            .filter(|(k, _)| k != "action")
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        pairs.push(("action", action));
        self.post(path, &pairs).await
    }
}

impl TestApp {
    /// Posts urlencoded fields with extra request headers.
    pub async fn post_with_headers(
        &mut self,
        path: &str,
        fields: &[(String, String)],
        extra_headers: &[(&str, &str)],
    ) -> TestResponse {
        let body = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(fields)
            .finish();
        let mut req = Request::post(path)
            .header(header::COOKIE, self.cookie_header())
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
        for (k, v) in extra_headers {
            req = req.header(*k, *v);
        }
        self.send(req.body(Body::from(body)).unwrap()).await
    }

    /// GET with extra request headers.
    pub async fn get_with_headers(
        &mut self,
        path: &str,
        extra_headers: &[(&str, &str)],
    ) -> TestResponse {
        let mut req = Request::get(path).header(header::COOKIE, self.cookie_header());
        for (k, v) in extra_headers {
            req = req.header(*k, *v);
        }
        self.send(req.body(Body::empty()).unwrap()).await
    }
}

/// Whether Hugo can be run; prints why a test is skipped otherwise.
pub fn hugo_available() -> bool {
    let hugo = std::env::var("HUGO_BIN").unwrap_or_else(|_| "hugo".to_string());
    let ok = Command::new(hugo)
        .arg("version")
        .output()
        .is_ok_and(|o| o.status.success());
    if !ok {
        eprintln!("hugo introuvable dans le PATH : test d'aperçu ignoré");
    }
    ok
}

/// Makes the application's Hugo image cache (`DATA_DIR/cache/hugo-resources`)
/// a link to a cache shared by the tests and kept between runs: without it,
/// each test would spend half a minute processing the site's photos.
/// Tests using it must not run Hugo at the same time (see [`hugo_serial`]).
pub fn share_hugo_cache(data_dir: &Path) {
    let shared = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("hugo-cache-apercu");
    for sub in ["resources", "cache"] {
        std::fs::create_dir_all(shared.join(sub)).unwrap();
    }
    std::fs::create_dir_all(data_dir.join("cache")).unwrap();
    for (link, to) in [("hugo-resources", "resources"), ("hugo", "cache")] {
        let link = data_dir.join("cache").join(link);
        if !link.exists() {
            std::os::unix::fs::symlink(shared.join(to), link).unwrap();
        }
    }
}

/// Serialises the tests of a binary that run Hugo on the shared cache.
pub async fn hugo_serial() -> tokio::sync::MutexGuard<'static, ()> {
    static LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
        .lock()
        .await
}
