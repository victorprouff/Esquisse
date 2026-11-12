//! Command line tests: run the real binary.

use std::io::Write;
use std::process::{Command, Stdio};

fn esquisse() -> Command {
    Command::new(env!("CARGO_BIN_EXE_esquisse"))
}

#[test]
fn hash_password_from_stdin_is_verified_by_auth() {
    let mut child = esquisse()
        .arg("hash-password")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"mot de passe secret\n")
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let hash = String::from_utf8(out.stdout).unwrap();
    let hash = hash.trim();
    assert!(hash.starts_with("$argon2id$"), "{hash}");
    assert!(esquisse::auth::verify_password(hash, "mot de passe secret"));
    assert!(!esquisse::auth::verify_password(
        hash,
        "mot de passe secret\n"
    ));
}

#[test]
fn hash_password_rejects_empty_input() {
    let mut child = esquisse()
        .arg("hash-password")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"\n").unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("vide"));
}

#[test]
fn secret_prints_32_random_bytes() {
    let out = esquisse().arg("secret").output().unwrap();
    assert!(out.status.success());
    let s = String::from_utf8(out.stdout).unwrap();
    assert_eq!(s.trim().len(), 43);
}

#[test]
fn check_site_validates_the_fixture_contract() {
    let out = esquisse()
        .args([
            "check",
            "--site",
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/site-photo"),
        ])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{stdout}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(stdout.contains("Contrat valide"), "{stdout}");
    assert!(stdout.contains("2 type(s)"), "{stdout}");
}

#[test]
fn check_without_configuration_lists_every_missing_variable() {
    let out = esquisse()
        .arg("check")
        .env_clear()
        .env("PATH", std::env::var("PATH").unwrap_or_default())
        .output()
        .unwrap();
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    for v in [
        "CMS_USERS",
        "CMS_SECRET",
        "CMS_PUBLIC_URL",
        "GIT_REPO",
        "SITE_PUBLIC_URL",
    ] {
        assert!(stderr.contains(v), "{v} absent : {stderr}");
    }
}

fn site_repo() -> (tempfile::TempDir, std::path::PathBuf) {
    let base = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    std::fs::create_dir_all(&base).unwrap();
    let tmp = tempfile::Builder::new()
        .prefix("esquisse-cli-")
        .tempdir_in(base)
        .unwrap();
    let site = tmp.path().join("site");
    let status = Command::new("cp")
        .args([
            "-r",
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/site-photo"),
        ])
        .arg(&site)
        .status()
        .unwrap();
    assert!(status.success());
    for args in [
        vec!["init", "-q", "-b", "main"],
        vec!["add", "-A"],
        vec![
            "-c",
            "user.name=T",
            "-c",
            "user.email=t@e.fr",
            "commit",
            "-qm",
            "init",
        ],
    ] {
        assert!(
            Command::new("git")
                .arg("-C")
                .arg(&site)
                .args(args)
                .status()
                .unwrap()
                .success()
        );
    }
    (tmp, site)
}

fn full_env(cmd: &mut Command, site: &std::path::Path) {
    let hash = esquisse::auth::hash_password("x").unwrap();
    cmd.env_clear()
        .env("PATH", std::env::var("PATH").unwrap_or_default())
        .env("CMS_USERS", format!("michel:{hash}:Michel:m@example.fr"))
        .env("CMS_SECRET", "k".repeat(40))
        .env("CMS_PUBLIC_URL", "https://photo.example.fr/edition")
        .env("SITE_DIR", site)
        .env("SITE_PUBLIC_URL", "https://photo.example.fr");
}

#[test]
fn check_with_a_full_configuration() {
    let (_tmp, site) = site_repo();
    let mut cmd = esquisse();
    cmd.arg("check");
    full_env(&mut cmd, &site);
    let out = cmd.output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{stdout}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        stdout.contains("Configuration valide (1 compte(s))."),
        "{stdout}"
    );
    assert!(stdout.contains("Contrat valide"), "{stdout}");
}

#[test]
fn check_lists_every_contract_error() {
    let (_tmp, site) = site_repo();
    std::fs::write(
        site.join("cms.toml"),
        "version = 2\n[[types]]\nid = \"x\"\nlable = \"X\"\nfolder = \"../dehors\"\n",
    )
    .unwrap();
    let mut cmd = esquisse();
    cmd.arg("check");
    full_env(&mut cmd, &site);
    let out = cmd.output().unwrap();
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("version 2 inconnue"), "{stderr}");
    assert!(stderr.contains("clé inconnue « lable »"), "{stderr}");
    assert!(stderr.contains("« label » est obligatoire"), "{stderr}");
    assert!(stderr.contains("« ../dehors »"), "{stderr}");
}

#[test]
fn site_dir_that_is_not_a_repository() {
    let base = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    std::fs::create_dir_all(&base).unwrap();
    let tmp = tempfile::Builder::new()
        .prefix("esquisse-cli-")
        .tempdir_in(base)
        .unwrap();
    let mut cmd = esquisse();
    cmd.arg("check");
    full_env(&mut cmd, tmp.path());
    let out = cmd.output().unwrap();
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("n'est pas un dépôt Git"), "{stderr}");
}
