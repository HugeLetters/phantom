//! `phantom` with arguments clap refuses, or `--help`, never reaches the service: no data dir,
//! no socket, no service started on whatever data dir the environment names (#1085).

use std::process::Command;

fn run(args: &[&str]) -> (std::process::Output, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_phantom"))
        .args(args)
        .env("PHANTOM_DATA_DIR", dir.path().join("data"))
        .env("PHANTOM_DOWNLOAD_DIR", dir.path().join("downloads"))
        .env("HOME", dir.path().join("home"))
        .env_remove("XDG_DATA_HOME")
        .output()
        .unwrap();
    (out, dir)
}

fn untouched(dir: &tempfile::TempDir) {
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0, "it made files");
}

#[test]
fn an_unknown_flag_or_command_is_refused_before_a_service_starts() {
    for args in [
        &["--bogus"][..],
        &["--version"],
        &["-V"],
        &["--list-scenes"],
        &["--snap", "x.png"],
        &["list", "--bogus"],
        &["bogus"],
        &["add"],
        &[],
    ] {
        let (out, dir) = run(args);
        assert_eq!(out.status.code(), Some(2), "{args:?}: {out:?}");
        untouched(&dir);
    }
}

#[test]
fn help_is_answered_and_starts_nothing() {
    for args in [&["--help"][..], &["-h"], &["help"], &["list", "--help"], &["add", "--help"]] {
        let (out, dir) = run(args);
        assert_eq!(out.status.code(), Some(0), "{args:?}: {out:?}");
        assert!(String::from_utf8_lossy(&out.stdout).contains("Usage:"), "{args:?}: {out:?}");
        untouched(&dir);
    }
}

#[test]
fn service_status_starts_no_service() {
    let (out, dir) = run(&["service", "status"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "service is not running\n");
    untouched(&dir);
}
