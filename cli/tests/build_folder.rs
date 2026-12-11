//! `phantom` run from Cargo's build folder with no `PHANTOM_DATA_DIR` refuses before it connects
//! to, starts, restarts or replaces a service: that service would be the person's own (#1088).
//! This test's binary is in `target/`, so it is the case.

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Runs the program as a person's shell would from `target/`: no `PHANTOM_DATA_DIR`, and a `HOME` that
/// is a fresh temp dir (so a start that isn't refused harms nothing). Killed after 20 s, which is
/// itself a failure: a refusal is at once, and a program that started would never exit.
fn run(args: &[&str], data_dir: Option<&str>) -> (std::process::Output, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_phantom"));
    command
        .args(args)
        .env("HOME", dir.path())
        .env("XDG_DATA_HOME", dir.path().join("xdg"))
        .env_remove("PHANTOM_DATA_DIR")
        .env_remove("PHANTOM_DOWNLOAD_DIR")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(data_dir) = data_dir {
        command.env("PHANTOM_DATA_DIR", data_dir);
    }
    let mut child = command.spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() > deadline {
            child.kill().unwrap();
            panic!("{args:?} didn't exit: it started");
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    child.stdout.take().unwrap().read_to_end(&mut stdout).unwrap();
    child.stderr.take().unwrap().read_to_end(&mut stderr).unwrap();
    (std::process::Output { status, stdout, stderr }, dir)
}

/// Exit 2 with one line naming what to set, and nothing made: not in `HOME`, nor beside it.
fn refused(args: &[&str], data_dir: Option<&str>) {
    let (out, dir) = run(args, data_dir);
    let said = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "{args:?}: {out:?}");
    assert!(said.contains("PHANTOM_DATA_DIR") && said.trim_end().lines().count() == 1, "{args:?}: {said}");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0, "{args:?}: a refused start made files");
}

#[test]
fn every_command_is_refused_before_it_reaches_a_service() {
    for args in [&["list"][..], &["ls"], &["watch"], &["stop"], &["add", "magnet:?xt=urn:btih:00"], &["pause", "1"], &["remove", "1"]] {
        refused(args, None);
    }
}

#[test]
fn an_empty_data_dir_names_no_folder() {
    refused(&["stop"], Some(""));
}

#[test]
fn help_and_a_bad_command_are_answered_without_one() {
    let (out, _dir) = run(&["--help"], None);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let (out, _dir) = run(&["--bogus"], None);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(!String::from_utf8_lossy(&out.stderr).contains("PHANTOM_DATA_DIR"), "{out:?}");
}

#[test]
fn told_a_data_dir_it_goes_on_to_the_service() {
    let data = tempfile::tempdir().unwrap();
    let (out, _dir) = run(&["stop"], Some(data.path().join("data").to_str().unwrap()));
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stdout).contains("not running"), "{out:?}");
}
