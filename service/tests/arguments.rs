//! `phantom-service` with an argument starts nothing: no data dir, no socket, no lock, no log.
//! (A service started on a data dir the environment names fights the installed one: #1085.)

use std::process::Command;

fn run(args: &[&str]) -> (std::process::Output, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_phantom-service"))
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
#[cfg_attr(windows, ignore = "the service refuses to run on Windows yet (docs/platform-parity.md, Windows gaps)")]
fn an_argument_is_refused_before_a_service_starts() {
    for args in [&["--bogus"][..], &["--version"], &["-V"], &["--list-scenes"], &["--snap", "x.png"], &["--agent"], &["x"], &["--"]] {
        let (out, dir) = run(args);
        assert_eq!(out.status.code(), Some(2), "{args:?}: {out:?}");
        assert!(String::from_utf8_lossy(&out.stderr).contains("unexpected argument"), "{args:?}: {out:?}");
        untouched(&dir);
    }
}

#[test]
#[cfg_attr(windows, ignore = "the service refuses to run on Windows yet (docs/platform-parity.md, Windows gaps)")]
fn help_is_answered_and_starts_nothing() {
    for flag in ["--help", "-h"] {
        let (out, dir) = run(&[flag]);
        assert_eq!(out.status.code(), Some(0), "{flag}: {out:?}");
        assert!(String::from_utf8_lossy(&out.stdout).starts_with("usage: phantom-service"), "{out:?}");
        untouched(&dir);
    }
}
