//! `esquisse health` (step 6.4): probes the running server, under its path.

mod common;

use std::time::Duration;

use esquisse::health::{HealthError, base_path, probe, probe_addr};

#[test]
fn addresses_and_paths() {
    assert_eq!(
        probe_addr("0.0.0.0:8080".parse().unwrap()).to_string(),
        "127.0.0.1:8080"
    );
    assert_eq!(
        probe_addr("[::]:9000".parse().unwrap()).to_string(),
        "[::1]:9000"
    );
    assert_eq!(
        probe_addr("10.0.0.2:80".parse().unwrap()).to_string(),
        "10.0.0.2:80"
    );
    assert_eq!(base_path("https://photo.example.fr/edition/"), "/edition");
    assert_eq!(base_path("https://edition.example.fr"), "");
    assert_eq!(base_path(""), "");
}

#[tokio::test]
async fn running_server_is_healthy_under_its_path_only() {
    let app = common::TestApp::new().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let router = app.router.clone();
    tokio::spawn(async move { axum::serve(listener, router).await });

    let wait = Duration::from_secs(3);
    let ok = tokio::task::spawn_blocking(move || probe(addr, "/edition", wait))
        .await
        .unwrap();
    assert!(ok.is_ok(), "{ok:?}");
    // Wrong path: the server answers, but not 200.
    let wrong = tokio::task::spawn_blocking(move || probe(addr, "", wait))
        .await
        .unwrap();
    assert!(
        matches!(wrong, Err(HealthError::Status { .. })),
        "{wrong:?}"
    );
}

#[test]
fn stopped_server_is_unhealthy() {
    // A port that was just free.
    let addr = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let res = probe(addr, "/edition", Duration::from_secs(1));
    assert!(
        matches!(res, Err(HealthError::Unreachable { .. })),
        "{res:?}"
    );
}
