//! DEMO: runs scripts/demo-folders.sh with this build's binary, so the stills render where `cargo test` runs.
#[test]
fn render() {
    let status = std::process::Command::new("bash")
        .arg("../scripts/demo-folders.sh")
        .env("BIN", env!("CARGO_BIN_EXE_phantom-gui"))
        .status()
        .expect("bash runs");
    assert!(status.success());
}
