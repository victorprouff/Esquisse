//! Smoke test: the crate builds and the test harness runs.

#[test]
fn crate_builds() {
    // The binary target exists and is built alongside the tests.
    assert!(std::path::Path::new(env!("CARGO_BIN_EXE_esquisse")).exists());
}
