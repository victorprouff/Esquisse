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
