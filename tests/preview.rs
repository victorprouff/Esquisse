//! Preview builds (step 4.1): the working copy is copied, the unsaved entry
//! is written into the copy, and Hugo compiles it.
//!
//! Every test needs Hugo; without it they are skipped with a message.
//! Hugo's image cache is shared by the tests (and kept between runs, under
//! the cargo target directory): only the very first run is slow.

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::Duration;

use common::{TestSite, copy_dir, git};
use esquisse::content::Document;
use esquisse::content::write::write_atomic;
use esquisse::content::yaml::YamlValue;
use esquisse::preview::{PreviewError, PreviewSettings, Previewer};
use esquisse::repo::Repo;

const BASE: &str = "http://localhost:8080/edition/apercu/victor/";
const SERIES: &str = "content/series/foret-de-brume/index.md";

fn hugo_bin() -> String {
    std::env::var("HUGO_BIN").unwrap_or_else(|_| "hugo".to_string())
}

fn hugo_available() -> bool {
    let ok = Command::new(hugo_bin())
        .arg("version")
        .output()
        .is_ok_and(|o| o.status.success());
    if !ok {
        eprintln!("hugo introuvable dans le PATH : test d'aperçu ignoré");
    }
    ok
}

/// Hugo caches shared by the tests of this file, kept between runs.
fn shared_cache() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("hugo-cache-apercu")
}

/// Tests run one at a time: they share Hugo's image cache, which the
/// service itself never writes from two builds at once.
async fn serial() -> tokio::sync::MutexGuard<'static, ()> {
    static LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
        .lock()
        .await
}

struct Env {
    site: TestSite,
    clone: PathBuf,
    repo: Repo,
    previewer: Previewer,
}

impl Env {
    async fn new() -> Env {
        let site = TestSite::new();
        let clone = site.tmp.path().join("clone");
        git(
            site.tmp.path(),
            &[
                "clone",
                "--quiet",
                site.remote.to_str().unwrap(),
                clone.to_str().unwrap(),
            ],
        );
        let repo = Repo::open(&clone, "main", None).await.unwrap();
        let previewer = Previewer::new(settings(&site.data_dir()));
        Env {
            site,
            clone,
            repo,
            previewer,
        }
    }

    fn workspace(&self) -> PathBuf {
        self.previewer.workspace("victor").unwrap()
    }
}

fn settings(data: &Path) -> PreviewSettings {
    PreviewSettings {
        hugo_bin: PathBuf::from(hugo_bin()),
        root: data.join("preview"),
        cache_dir: shared_cache().join("cache"),
        resources_dir: shared_cache().join("resources"),
        timeout: Duration::from_secs(300),
    }
}

/// Overlay changing a front matter value of a content file.
fn set_value(
    rel: &'static str,
    key: &'static str,
    value: YamlValue,
) -> impl FnOnce(&Path) -> Result<(), PreviewError> + Send + 'static {
    move |dir: &Path| {
        let path = dir.join(rel);
        let mut doc = Document::parse(std::fs::read_to_string(&path).unwrap()).unwrap();
        doc.set(&[key], &value).unwrap();
        write_atomic(&path, doc.as_str()).unwrap();
        Ok(())
    }
}

fn no_overlay(_: &Path) -> Result<(), PreviewError> {
    Ok(())
}

/// Every file of a directory tree, relative path → content.
fn tree(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let e = e.unwrap();
            let p = e.path();
            if e.file_name() == ".git" {
                continue;
            }
            if e.file_type().unwrap().is_dir() {
                walk(root, &p, out);
            } else {
                let rel = p.strip_prefix(root).unwrap().to_string_lossy().into_owned();
                out.insert(rel, std::fs::read(&p).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

fn page(build: &esquisse::preview::Build, rel: &str) -> String {
    let addr = build.page_of(Path::new(rel)).expect("page connue de Hugo");
    std::fs::read_to_string(build.public_dir.join(addr).join("index.html")).unwrap()
}

#[tokio::test]
async fn unchanged_preview_is_the_published_site() {
    if !hugo_available() {
        return;
    }
    let _serial = serial().await;
    let env = Env::new().await;
    let build = env
        .previewer
        .build(&env.repo, "victor", BASE, no_overlay)
        .await
        .unwrap();

    // Reference: Hugo run by hand on another copy of the same commit.
    let reference = env.site.tmp.path().join("reference");
    copy_dir(&env.clone, &reference);
    let out = Command::new(hugo_bin())
        .env("HUGO_RESOURCEDIR", shared_cache().join("resources"))
        .arg("--source")
        .arg(&reference)
        .arg("--destination")
        .arg(reference.join("public"))
        .args([
            "--baseURL",
            BASE,
            "--buildDrafts",
            "--buildFuture",
            "--quiet",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let (got, want) = (tree(&build.public_dir), tree(&reference.join("public")));
    assert_eq!(
        got.keys().collect::<Vec<_>>(),
        want.keys().collect::<Vec<_>>()
    );
    for (k, v) in &want {
        assert!(got[k] == *v, "fichier différent dans l'aperçu : {k}");
    }

    // Page addresses, relative to the preview root.
    assert_eq!(
        build.page_of(Path::new(SERIES)),
        Some("series/foret-de-brume/")
    );
    assert_eq!(build.page_of(Path::new("content/_index.md")), Some(""));
    // Internal links point to the preview.
    assert!(page(&build, SERIES).contains("/edition/apercu/victor/"));
}

#[tokio::test]
async fn unsaved_changes_show_and_the_working_copy_is_untouched() {
    if !hugo_available() {
        return;
    }
    let _serial = serial().await;
    let env = Env::new().await;
    let before = tree(&env.clone);
    let head = git(&env.clone, &["rev-parse", "HEAD"]);

    let build = env
        .previewer
        .build(
            &env.repo,
            "victor",
            BASE,
            set_value(SERIES, "title", YamlValue::Str("Brume d'aperçu".into())),
        )
        .await
        .unwrap();
    assert!(common::html_unescape(&page(&build, SERIES)).contains("Brume d'aperçu"));

    // The working copy and its history did not move.
    assert!(tree(&env.clone) == before, "le clone a été modifié");
    assert_eq!(git(&env.clone, &["rev-parse", "HEAD"]), head);
    assert_eq!(git(&env.clone, &["status", "--porcelain"]), "");
    assert_eq!(env.site.remote_log().len(), 1);

    // The next build starts again from the working copy.
    let build = env
        .previewer
        .build(&env.repo, "victor", BASE, no_overlay)
        .await
        .unwrap();
    let html = common::html_unescape(&page(&build, SERIES));
    assert!(!html.contains("Brume d'aperçu"));
    assert!(html.contains("Forêt de brume"));
}

#[tokio::test]
async fn drafts_and_new_photos_are_shown() {
    if !hugo_available() {
        return;
    }
    let _serial = serial().await;
    let env = Env::new().await;
    let photo = common::jpeg(800, 600, None);
    let build = env
        .previewer
        .build(&env.repo, "victor", BASE, move |dir: &Path| {
            let folder = dir.join("content/series/foret-de-brume");
            std::fs::write(folder.join("nouvelle-photo.jpg"), &photo).unwrap();
            let path = folder.join("index.md");
            let mut doc = Document::parse(std::fs::read_to_string(&path).unwrap()).unwrap();
            doc.set(&["draft"], &YamlValue::Bool(true)).unwrap();
            let mut list = esquisse::content::photos::effective(&doc, &folder)
                .unwrap()
                .list;
            list.insert(
                0,
                esquisse::content::photos::Photo::new("nouvelle-photo.jpg"),
            );
            esquisse::content::photos::write(&mut doc, &list, None).unwrap();
            write_atomic(&path, doc.as_str()).unwrap();
            Ok(())
        })
        .await
        .unwrap();
    let html = page(&build, SERIES);
    assert!(html.contains("nouvelle-photo"), "photo ajoutée absente");
    assert!(
        !env.clone
            .join("content/series/foret-de-brume/nouvelle-photo.jpg")
            .exists()
    );
}

#[tokio::test]
async fn hugo_errors_and_warnings_are_reported() {
    if !hugo_available() {
        return;
    }
    let _serial = serial().await;
    let env = Env::new().await;

    // A shortcode citing a missing photo: built, with a warning.
    let build = env
        .previewer
        .build(&env.repo, "victor", BASE, |dir: &Path| {
            let path = dir.join(SERIES);
            let mut raw = std::fs::read_to_string(&path).unwrap();
            raw.push_str("\n{{< photo \"absente.jpeg\" >}}\n");
            std::fs::write(&path, raw).unwrap();
            Ok(())
        })
        .await
        .unwrap();
    assert!(
        build
            .warnings
            .iter()
            .any(|w| w.contains("absente.jpeg") && w.contains("introuvable")),
        "{:?}",
        build.warnings
    );

    // A broken template: the build fails with Hugo's message, paths short.
    let err = env
        .previewer
        .build(&env.repo, "victor", BASE, |dir: &Path| {
            let path = dir.join("themes/galerie/layouts/_shortcodes/photo.html");
            std::fs::write(path, "{{ if }}").unwrap();
            Ok(())
        })
        .await
        .unwrap_err();
    let message = err.to_string();
    assert!(matches!(err, PreviewError::Build(_)), "{err:?}");
    assert!(message.starts_with("Hugo n'a pas pu construire l'aperçu"));
    assert!(message.contains("photo.html"), "{message}");
    assert!(
        !message.contains(&env.workspace().display().to_string()),
        "{message}"
    );

    // An overlay error is passed on as is.
    let err = env
        .previewer
        .build(&env.repo, "victor", BASE, |_: &Path| {
            Err(PreviewError::Prepare(
                "Le site a été modifié ailleurs.".into(),
            ))
        })
        .await
        .unwrap_err();
    assert_eq!(err.to_string(), "Le site a été modifié ailleurs.");
}

#[tokio::test]
async fn only_the_latest_request_is_built() {
    if !hugo_available() {
        return;
    }
    let _serial = serial().await;
    let env = std::sync::Arc::new(Env::new().await);
    let started = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));

    let request = |title: &'static str, slow: bool| {
        let env = env.clone();
        let started = started.clone();
        tokio::spawn(async move {
            env.previewer
                .build(&env.repo, "victor", BASE, move |dir: &Path| {
                    started.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    if slow {
                        std::thread::sleep(Duration::from_millis(800));
                    }
                    set_value(SERIES, "title", YamlValue::Str(title.into()))(dir)
                })
                .await
        })
    };
    let first = request("Première", true);
    tokio::time::sleep(Duration::from_millis(300)).await;
    let second = request("Deuxième", false);
    tokio::time::sleep(Duration::from_millis(50)).await;
    let third = request("Troisième", false);

    assert!(first.await.unwrap().is_ok());
    assert!(matches!(
        second.await.unwrap(),
        Err(PreviewError::Superseded)
    ));
    let build = third.await.unwrap().unwrap();
    assert!(page(&build, SERIES).contains("Troisième"));
    // The second request never wrote anything.
    assert_eq!(started.load(std::sync::atomic::Ordering::SeqCst), 2);
}

#[tokio::test]
async fn files_removed_from_the_working_copy_leave_the_preview() {
    if !hugo_available() {
        return;
    }
    let _serial = serial().await;
    let env = Env::new().await;
    let build = env
        .previewer
        .build(&env.repo, "victor", BASE, no_overlay)
        .await
        .unwrap();
    assert!(build.page_of(Path::new("content/a-propos.md")).is_some());

    git(&env.clone, &["rm", "--quiet", "content/a-propos.md"]);
    git(&env.clone, &["commit", "--quiet", "-m", "Sans à propos"]);
    let build = env
        .previewer
        .build(&env.repo, "victor", BASE, no_overlay)
        .await
        .unwrap();
    assert!(build.page_of(Path::new("content/a-propos.md")).is_none());
    assert!(!env.workspace().join("site/content/a-propos.md").exists());
    assert!(!build.public_dir.join("a-propos").exists());
}

#[tokio::test]
async fn timeout_and_missing_hugo() {
    let tmp = common::tempdir();
    let site = TestSite::new();
    let clone = tmp.path().join("clone");
    git(
        tmp.path(),
        &[
            "clone",
            "--quiet",
            site.remote.to_str().unwrap(),
            clone.to_str().unwrap(),
        ],
    );
    let repo = Repo::open(&clone, "main", None).await.unwrap();

    let mut s = settings(&tmp.path().join("data"));
    s.hugo_bin = PathBuf::from("hugo-qui-n-existe-pas");
    let err = Previewer::new(s.clone())
        .build(&repo, "victor", BASE, no_overlay)
        .await
        .unwrap_err();
    assert!(matches!(err, PreviewError::HugoMissing(_)), "{err:?}");
    assert!(err.to_string().contains("HUGO_BIN"));

    // A "Hugo" that never ends is stopped.
    let fake = tmp.path().join("hugo-lent");
    std::fs::write(&fake, "#!/bin/sh\nsleep 30\n").unwrap();
    std::fs::set_permissions(&fake, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    s.hugo_bin = fake;
    s.timeout = Duration::from_millis(300);
    let started = std::time::Instant::now();
    let err = Previewer::new(s)
        .build(&repo, "victor", BASE, no_overlay)
        .await
        .unwrap_err();
    assert!(matches!(err, PreviewError::Timeout(_)), "{err:?}");
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[tokio::test]
async fn workspaces_are_named_safely_and_cleaned() {
    let tmp = common::tempdir();
    let p = Previewer::new(settings(&tmp.path().join("data")));
    assert!(p.workspace("..").is_none());
    assert!(p.workspace("a/b").is_none());
    assert!(p.workspace("").is_none());
    let ws = p.workspace("michel").unwrap();
    std::fs::create_dir_all(ws.join("site")).unwrap();

    assert_eq!(p.cleanup(Duration::from_secs(3600)), 0);
    assert!(ws.exists());
    std::thread::sleep(Duration::from_millis(20));
    assert_eq!(p.cleanup(Duration::from_millis(1)), 1);
    assert!(!ws.exists());

    std::fs::create_dir_all(ws.join("site")).unwrap();
    p.forget("michel");
    assert!(!ws.exists());
    p.forget("personne"); // no workspace: nothing to do, no panic
}
