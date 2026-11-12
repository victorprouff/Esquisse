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
