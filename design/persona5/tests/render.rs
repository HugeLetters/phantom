//! Renders sketch scenes on the Linux worker, where `scripts/heavy.sh` runs only cargo commands:
//!
//!   heavy.sh 1200 env P5_JOBS='...' cargo test --release --test render -- --ignored --nocapture
//!
//! `P5_JOBS` is a shell script run in a temp folder, with `$BIN` the built sketch, `$SRC` this
//! crate's folder and `$OUT` an empty folder. What it leaves in `$OUT` is printed as a base64
//! tar between two marker lines.

use std::process::Command;

#[test]
#[ignore = "renders pictures; needs P5_JOBS"]
fn render() {
    let jobs = std::env::var("P5_JOBS").expect("P5_JOBS");
    let dir = std::env::temp_dir().join(format!("p5-render-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("out")).unwrap();
    let script = format!("set -euo pipefail\n{jobs}\necho; echo P5-TAR-BEGIN; tar -C \"$OUT\" -c . | base64; echo P5-TAR-END");
    let status = Command::new("nice")
        .args(["-n", "19", "ionice", "-c3", "bash", "-c", &script])
        .current_dir(&dir)
        .env("BIN", env!("CARGO_BIN_EXE_persona5-sketches"))
        .env("SRC", env!("CARGO_MANIFEST_DIR"))
        .env("OUT", dir.join("out"))
        .status()
        .unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(status.success(), "{status}");
}
