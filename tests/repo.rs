//! Git working copy tests against a local bare remote.

mod common;

use std::path::Path;

use common::{TestSite, git};
use esquisse::config::GitAuth;
use esquisse::repo::{Author, Remote, Repo, RepoError};

fn remote(site: &TestSite) -> Remote {
    Remote {
        url: site.remote.display().to_string(),
        auth: GitAuth::None,
    }
}

fn author() -> Author {
    Author {
        name: "Michel Prouff".into(),
        email: "michel@example.fr".into(),
    }
}

#[tokio::test]
async fn clone_commit_push() {
    let site = TestSite::new();
    let dir = site.data_dir().join("repo");
    let repo = Repo::clone_or_open(&dir, "main", &remote(&site))
        .await
        .unwrap();
    assert!(repo.has_remote());
    assert!(dir.join("content/series/foret-de-brume/index.md").is_file());

    std::fs::write(dir.join("content/nouveau.md"), "---\ntitle: x\n---\n").unwrap();
    let guard = repo.lock().await;
    repo.add(&guard, &[Path::new("content/nouveau.md")])
        .await
        .unwrap();
    assert!(
        repo.commit(&guard, &author(), "Michel : essai")
            .await
            .unwrap()
    );
    repo.push(&guard).await.unwrap();

    let log = site.remote_log();
    assert_eq!(log.len(), 2);
    assert_eq!(log[0], "Michel Prouff <michel@example.fr>|Michel : essai");
    // Committer is the author too.
    let committer = git(&site.remote, &["log", "-1", "--format=%cn", "main"]);
    assert_eq!(committer.trim(), "Michel Prouff");
    assert!(repo.status().await.unwrap().is_empty());
}

#[tokio::test]
async fn commit_without_changes_does_nothing() {
    let site = TestSite::new();
    let dir = site.data_dir().join("repo");
    let repo = Repo::clone_or_open(&dir, "main", &remote(&site))
        .await
        .unwrap();
    let guard = repo.lock().await;
    let before = repo.head().await.unwrap();
    assert!(!repo.commit(&guard, &author(), "rien").await.unwrap());
    assert_eq!(repo.head().await.unwrap(), before);
}

#[tokio::test]
async fn pull_fetches_a_commit_made_elsewhere() {
    let site = TestSite::new();
    let dir = site.data_dir().join("repo");
    let repo = Repo::clone_or_open(&dir, "main", &remote(&site))
        .await
        .unwrap();
    site.commit_elsewhere(
        "content/ailleurs.md",
        "---\ntitle: ailleurs\n---\n",
        "ailleurs",
    );
    let guard = repo.lock().await;
    repo.pull(&guard).await.unwrap();
    assert!(dir.join("content/ailleurs.md").is_file());
}

#[tokio::test]
async fn reopening_an_existing_clone_pulls() {
    let site = TestSite::new();
    let dir = site.data_dir().join("repo");
    drop(
        Repo::clone_or_open(&dir, "main", &remote(&site))
            .await
            .unwrap(),
    );
    site.commit_elsewhere("content/ailleurs.md", "x\n", "ailleurs");
    let _repo = Repo::clone_or_open(&dir, "main", &remote(&site))
        .await
        .unwrap();
    assert!(dir.join("content/ailleurs.md").is_file());
}

#[tokio::test]
async fn divergence_is_reported_without_loss() {
    let site = TestSite::new();
    let dir = site.data_dir().join("repo");
    let repo = Repo::clone_or_open(&dir, "main", &remote(&site))
        .await
        .unwrap();
    let guard = repo.lock().await;

    std::fs::write(dir.join("content/local.md"), "local\n").unwrap();
    repo.add(&guard, &[Path::new("content/local.md")])
        .await
        .unwrap();
    repo.commit(&guard, &author(), "local").await.unwrap();
    let local_head = repo.head().await.unwrap();

    site.commit_elsewhere("content/ailleurs.md", "ailleurs\n", "ailleurs");

    let err = repo.pull(&guard).await.unwrap_err();
    assert!(matches!(err, RepoError::Diverged), "{err}");
    assert!(err.to_string().contains("divergé"), "{err}");
    assert_eq!(repo.head().await.unwrap(), local_head);
    assert_eq!(
        std::fs::read_to_string(dir.join("content/local.md")).unwrap(),
        "local\n"
    );

    // Pushing is refused (never forced), and the remote keeps its commit.
    let err = repo.push(&guard).await.unwrap_err();
    assert!(matches!(err, RepoError::Rejected), "{err}");
    assert_eq!(site.remote_log()[0], "Test <test@example.fr>|ailleurs");
}

#[tokio::test]
async fn reset_keep_drops_an_unpushed_commit() {
    let site = TestSite::new();
    let dir = site.data_dir().join("repo");
    let repo = Repo::clone_or_open(&dir, "main", &remote(&site))
        .await
        .unwrap();
    let guard = repo.lock().await;
    let before = repo.head().await.unwrap();
    std::fs::write(dir.join("content/local.md"), "local\n").unwrap();
    repo.add(&guard, &[Path::new("content/local.md")])
        .await
        .unwrap();
    repo.commit(&guard, &author(), "local").await.unwrap();
    repo.reset_keep(&guard, &before).await.unwrap();
    assert_eq!(repo.head().await.unwrap(), before);
    assert!(!dir.join("content/local.md").exists());
}

#[tokio::test]
async fn not_a_repository_and_wrong_branch() {
    let site = TestSite::new();
    let err = Repo::open(site.tmp.path(), "main", None).await.unwrap_err();
    assert!(matches!(err, RepoError::NotARepo(_)), "{err}");

    let err = Repo::open(&site.elsewhere, "prod", None).await.unwrap_err();
    assert!(err.to_string().contains("« prod »"), "{err}");
}

#[tokio::test]
async fn clone_into_non_empty_dir_is_refused() {
    let site = TestSite::new();
    let dir = site.data_dir().join("repo");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("fichier"), "x").unwrap();
    let err = Repo::clone_or_open(&dir, "main", &remote(&site))
        .await
        .unwrap_err();
    assert!(matches!(err, RepoError::DirNotEmpty(_)), "{err}");
}

#[tokio::test]
async fn clone_failure_is_explicit() {
    let site = TestSite::new();
    let dir = site.data_dir().join("repo");
    let bad = Remote {
        url: site.tmp.path().join("absent.git").display().to_string(),
        auth: GitAuth::None,
    };
    let err = Repo::clone_or_open(&dir, "main", &bad).await.unwrap_err();
    let msg = err.to_string();
    assert!(
        msg.contains("git clone") && msg.contains("a échoué"),
        "{msg}"
    );
}

#[tokio::test]
async fn local_repository_without_remote() {
    let site = TestSite::new();
    // `elsewhere` has an origin; build a purely local repository.
    let local = site.tmp.path().join("local");
    common::copy_dir(Path::new(common::FIXTURE), &local);
    git(&local, &["init", "--quiet", "-b", "main"]);
    git(&local, &["add", "--all"]);
    git(&local, &["commit", "--quiet", "-m", "init"]);
    let repo = Repo::open(&local, "main", None).await.unwrap();
    assert!(!repo.has_remote());
    let guard = repo.lock().await;
    repo.pull(&guard).await.unwrap();
    std::fs::write(local.join("x.md"), "x").unwrap();
    repo.add(&guard, &[Path::new("x.md")]).await.unwrap();
    assert!(repo.commit(&guard, &author(), "x").await.unwrap());
    repo.push(&guard).await.unwrap();
}

mod transactions {
    use super::*;
    use esquisse::repo::{Prepared, TxError, TxOutcome};
    use std::path::PathBuf;

    fn step_writing(dir: &Path, file: &str, content: &str) -> Prepared {
        std::fs::write(dir.join(file), content).unwrap();
        Prepared {
            add: vec![PathBuf::from(file)],
            remove: Vec::new(),
            message: format!("écrit {file}"),
        }
    }

    #[tokio::test]
    async fn push_refused_once_is_reapplied() {
        let site = TestSite::new();
        let dir = site.data_dir().join("repo");
        let repo = Repo::clone_or_open(&dir, "main", &remote(&site))
            .await
            .unwrap();
        let mut calls = 0;
        let outcome = repo
            .transaction(&author(), |d| {
                calls += 1;
                if calls == 1 {
                    // A concurrent push lands between our pull and our push.
                    site.commit_elsewhere("content/concurrent.md", "x\n", "concurrent");
                }
                Ok(Some(step_writing(d, "content/a.md", "a\n")))
            })
            .await
            .unwrap();
        assert_eq!(outcome, TxOutcome::Committed);
        assert_eq!(calls, 2);
        let log = site.remote_log();
        assert_eq!(
            log[0],
            "Michel Prouff <michel@example.fr>|écrit content/a.md"
        );
        assert_eq!(log[1], "Test <test@example.fr>|concurrent");
        assert!(dir.join("content/concurrent.md").is_file());
        assert!(repo.status().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn push_refused_twice_is_a_conflict_without_residue() {
        let site = TestSite::new();
        let dir = site.data_dir().join("repo");
        let repo = Repo::clone_or_open(&dir, "main", &remote(&site))
            .await
            .unwrap();
        let mut calls = 0;
        let err = repo
            .transaction(&author(), |d| {
                calls += 1;
                site.commit_elsewhere(&format!("content/c{calls}.md"), "x\n", "concurrent");
                Ok(Some(step_writing(d, "content/nouveau.md", "a\n")))
            })
            .await
            .unwrap_err();
        assert!(matches!(err, TxError::Conflict(_)), "{err}");
        assert!(err.to_string().contains("modifié ailleurs"));
        assert!(!dir.join("content/nouveau.md").exists());
        assert!(repo.status().await.unwrap().is_empty());
        assert!(site.remote_log().iter().all(|l| !l.contains("nouveau")));
    }

    #[tokio::test]
    async fn failed_step_and_unchanged_step() {
        let site = TestSite::new();
        let dir = site.data_dir().join("repo");
        let repo = Repo::clone_or_open(&dir, "main", &remote(&site))
            .await
            .unwrap();
        let out = repo.transaction(&author(), |_| Ok(None)).await.unwrap();
        assert_eq!(out, TxOutcome::Unchanged);
        // A step that writes identical content: nothing to commit.
        let original = std::fs::read_to_string(dir.join("hugo.toml")).unwrap();
        let out = repo
            .transaction(&author(), |d| {
                Ok(Some(step_writing(d, "hugo.toml", &original)))
            })
            .await
            .unwrap();
        assert_eq!(out, TxOutcome::Unchanged);
        let err = repo
            .transaction(&author(), |_| Err(TxError::Invalid("non".into())))
            .await
            .unwrap_err();
        assert_eq!(err.to_string(), "non");
        assert_eq!(site.remote_log().len(), 1);
    }
}

#[tokio::test]
async fn startup_warnings_after_a_crash() {
    let site = TestSite::new();
    let dir = site.data_dir().join("repo");
    let repo = Repo::clone_or_open(&dir, "main", &remote(&site))
        .await
        .unwrap();
    assert!(repo.health_warnings().await.is_empty());
    // A commit that never got pushed, and a file written but not committed.
    let guard = repo.lock().await;
    std::fs::write(dir.join("content/a.md"), "a\n").unwrap();
    repo.add(&guard, &[Path::new("content/a.md")])
        .await
        .unwrap();
    repo.commit(&guard, &author(), "a").await.unwrap();
    std::fs::write(dir.join("content/b.md"), "b\n").unwrap();
    drop(guard);
    let warnings = repo.health_warnings().await;
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(warnings[0].contains("content/b.md"));
    assert!(warnings[1].starts_with("1 commit(s) local(aux)"));
    assert_eq!(repo.unpushed_count().await.unwrap(), 1);
}
