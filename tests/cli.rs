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
