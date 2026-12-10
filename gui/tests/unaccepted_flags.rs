//! A build without the `headless` feature (what users install) refuses every headless or harness
//! flag, and any other `--` argument it doesn't take, before a window, the service or a file is
//! touched: with no `PHANTOM_DATA_DIR` in 2026-12-10, a release `--list-scenes` ignored the flag,
//! started the app on the person's data, and its older service fought the installed one.
//!
//! Only this build has the refusal (a headless one takes the flags), so the test is built with
//! `cargo test -p gui --no-default-features --test unaccepted_flags` (CI's Linux tests job does).
#![cfg(not(feature = "headless"))]

use std::process::Command;

/// Run with its data and download folders in a fresh temp dir, which it must leave as it was: empty.
fn run(args: &[&str]) -> (std::process::Output, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir(&home).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_phantom-gui"))
        .args(args)
        .env("PHANTOM_DATA_DIR", dir.path().join("data"))
        .env("PHANTOM_DOWNLOAD_DIR", dir.path().join("downloads"))
        // Not the person's: nothing here may reach `~`.
        .env("HOME", &home)
        .env_remove("XDG_DATA_HOME")
        .output()
        .unwrap();
    (out, dir)
}

fn leaves_nothing(dir: &tempfile::TempDir) {
    let mut left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
    left.sort();
    assert_eq!(left, ["home"], "a refused launch made files");
    assert_eq!(std::fs::read_dir(dir.path().join("home")).unwrap().count(), 0, "a refused launch wrote to HOME");
}

#[test]
fn every_flag_rune_has_is_refused_before_anything_starts() {
    let flags: &[&[&str]] = &[
        &["--list-scenes"],
        &["--list-windows"],
        &["--list-stories"],
        &["--help"],
        &["-h"],
        &["--version"],
        &["--snap", "out.png"],
        &["--snap=out.png"],
        &["--tree", "t.json"],
        &["--script", "s.json"],
        &["--scene", "demo"],
        &["--window", "settings"],
        &["--out", "frames"],
        &["--playground"],
        &["--realtime"],
        &["--hot"],
        &["--window-script", "s.json"],
        &["--inspect-socket", "s.sock"],
        &["--nonsense"],
        &["--"],
    ];
    for args in flags {
        let (out, dir) = run(args);
        let flag = args[0].split('=').next().unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}: {out:?}");
        assert_eq!(String::from_utf8_lossy(&out.stderr), format!("{flag}: not in this build\n"), "{args:?}");
        assert!(out.stdout.is_empty(), "{args:?}");
        leaves_nothing(&dir);
    }
}

#[test]
fn a_flag_after_a_link_or_a_path_is_refused_too() {
    for args in [&["magnet:?xt=urn:btih:1", "--list-scenes"][..], &["a.torrent", "--list-windows"], &["-psn_0_1", "--snap", "x.png"]] {
        let (out, dir) = run(args);
        assert_eq!(out.status.code(), Some(2), "{args:?}: {out:?}");
        let flag = args.iter().find(|a| a.starts_with("--")).unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stderr), format!("{flag}: not in this build\n"), "{args:?}");
        leaves_nothing(&dir);
    }
}

/// The install script's `phantom-gui --write-desktop-entry` is the one argument a launch passes that
/// starts nothing: it writes the menu entry and exits. With another argument after it, it's refused.
#[cfg(target_os = "linux")]
#[test]
fn the_menu_entry_flag_writes_alone_and_is_refused_with_company() {
    let (out, dir) = run(&["--write-desktop-entry", "--snap", "x.png"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert_eq!(String::from_utf8_lossy(&out.stderr), "--write-desktop-entry: not in this build\n");
    leaves_nothing(&dir);

    let (out, dir) = run(&["--write-desktop-entry"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let apps = dir.path().join("home/.local/share/applications");
    assert!(std::fs::read_dir(apps).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().ends_with(".desktop")), "no entry written");
}
