//! Renders the destructive button's round on the build worker, through `scripts/heavy.sh`, which
//! runs only cargo there: `scripts/destructive.sh`, its pictures sent back as base64 on stdout.
//!
//!   env P5_CLIP=1 cargo test --release --test render -- --ignored --nocapture

use std::process::{Command, Stdio};

#[test]
#[ignore = "renders, for the desk"]
fn destructive() {
    let var = |k: &str, or: String| std::env::var(k).unwrap_or(or);
    let work = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("destructive");
    let _ = std::fs::remove_dir_all(&work);
    let out = work.join("out");
    let ok = Command::new("bash")
        .arg("scripts/destructive.sh")
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .env("BIN", env!("CARGO_BIN_EXE_persona5-sketches"))
        .env("OUT", &out)
        .env("WORK", work.join("frames"))
        .env("CLIP", var("P5_CLIP", "1".into()))
        .env("P5_FONT_DIR", var("P5_FONT_DIR", concat!(env!("CARGO_MANIFEST_DIR"), "/fonts").into()))
        .status()
        .unwrap()
        .success();
    println!("ERR {}", std::fs::read_to_string(out.join("err.log")).unwrap_or_default());
    assert!(ok, "destructive.sh failed");
    println!("BEGIN-TAR");
    let sent = Command::new("sh").arg("-c").arg("tar cf - . | base64").current_dir(&out).stdin(Stdio::null()).status().unwrap();
    println!("END-TAR");
    assert!(sent.success());
    let _ = std::fs::remove_dir_all(&work);
}