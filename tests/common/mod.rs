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
