//! Settings' window as `main` wires it: only the main window shows at launch, and ⌘, (Ctrl+, off
//! macOS), the palette's Settings… and Settings' close button open and close it, again after a
//! close too. Each case is a headless run of the whole app (`--desktop`, every window with its own
//! state), whose `--tree` says which windows show at its `--at`.
//!
//! Settings' window is made the first time it opens, not hidden at launch (`windows::closed`).
//! Headless the two look the same: `open_events.rs` tells them apart on the Mac, a compositor's
//! trace (`WAYLAND_DEBUG=1`) on Linux.

use std::path::Path;
use std::process::Command;

/// A gray `w`×`h` PNG, uncompressed: the backdrop `--desktop` draws the windows over.
fn backdrop(path: &Path, (w, h): (u32, u32)) {
    fn crc(bytes: &[u8]) -> u32 {
        !bytes.iter().fold(!0u32, |c, b| (0..8).fold(c ^ u32::from(*b), |c, _| if c & 1 == 1 { (c >> 1) ^ 0xedb8_8320 } else { c >> 1 }))
    }
    let row: Vec<u8> = std::iter::once(0).chain((0..w).flat_map(|_| [128, 128, 128])).collect();
    let raw: Vec<u8> = (0..h).flat_map(|_| row.clone()).collect();
    // zlib with stored deflate blocks of at most 65535 bytes, then Adler-32.
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65535).collect();
    for (i, block) in blocks.iter().enumerate() {
        let len = block.len() as u16;
        z.push(u8::from(i + 1 == blocks.len()));
        z.extend(len.to_le_bytes());
        z.extend((!len).to_le_bytes());
        z.extend(*block);
    }
    let (a, b) = raw.iter().fold((1u32, 0u32), |(a, b), x| ((a + u32::from(*x)) % 65521, (b + a + u32::from(*x)) % 65521));
    z.extend(((b << 16) | a).to_be_bytes());
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut header = w.to_be_bytes().to_vec();
    header.extend(h.to_be_bytes());
    header.extend([8, 2, 0, 0, 0]);
    for (kind, data) in [(&b"IHDR"[..], header), (b"IDAT", z), (b"IEND", vec![])] {
        png.extend((data.len() as u32).to_be_bytes());
        let body: Vec<u8> = kind.iter().chain(&data).copied().collect();
        png.extend(&body);
        png.extend(crc(&body).to_be_bytes());
    }
    std::fs::write(path, png).unwrap();
}

/// Which windows show at `at` seconds, after `script`'s events: `(key, focused)`, the main
/// window's key is `main`.
fn showing(script: &str, at: f64) -> Vec<(String, bool)> {
    let dir = tempfile::tempdir().unwrap();
    let path = |name: &str| dir.path().join(name);
    backdrop(&path("backdrop.png"), (320, 200));
    std::fs::write(path("script.json"), script).unwrap();
    let mut gui = Command::new(env!("CARGO_BIN_EXE_phantom-gui"));
    // Linux's GPU driver (Mesa) keeps its shader cache in `~/.cache`.
    #[cfg(not(target_os = "macos"))]
    gui.env("XDG_CACHE_HOME", path("cache"));
    let out = gui
        .arg("--desktop")
        .arg(path("backdrop.png"))
        .arg("--script")
        .arg(path("script.json"))
        .args(["--scale", "1", "--at", &at.to_string()])
        .arg("--snap")
        .arg(path("snap.png"))
        .arg("--tree")
        .arg(path("tree.json"))
        .env("PHANTOM_DATA_DIR", path("data"))
        .env("PHANTOM_DOWNLOAD_DIR", path("downloads"))
        .output()
        .unwrap();
    assert!(out.status.success(), "the headless run failed: {}\n{}", out.status, String::from_utf8_lossy(&out.stderr));
    let tree: serde_json::Value = serde_json::from_slice(&std::fs::read(path("tree.json")).unwrap()).unwrap();
    let windows = tree["windows"].as_array().expect("the tree lists the windows");
    windows.iter().filter(|w| w["visible"] == true).map(|w| (w["key"].as_str().unwrap().to_owned(), w["focused"] == true)).collect()
}

const OPEN: &str = r#"{"t": 0.2, "type": "key", "name": ",", "cmd": true}"#;
const CLOSE: &str = r#"{"t": 0.8, "close_request": true}"#;

#[test]
fn settings_opens_and_closes_as_main_wires_it() {
    let palette = r#"[
        {"t": 0.2, "type": "key", "name": "p", "cmd": true},
        {"t": 0.5, "type": "type", "text": "settings"},
        {"t": 1.0, "type": "key", "name": "Enter"}
    ]"#;
    let reopen = format!(r#"[{OPEN}, {CLOSE}, {{"t": 1.2, "type": "key", "name": ",", "cmd": true}}]"#);
    // A case: its name, the script, when to look, and each window and whether it's open.
    type Case = (&'static str, String, f64, Vec<(&'static str, bool)>);
    let cases: Vec<Case> = vec![
        ("at launch", "[]".into(), 0.5, vec![("main", true)]),
        ("⌘,", format!("[{OPEN}]"), 0.8, vec![("main", false), ("settings", true)]),
        ("its close button", format!("[{OPEN}, {CLOSE}]"), 1.4, vec![("main", true)]),
        ("⌘, after a close", reopen, 1.8, vec![("main", false), ("settings", true)]),
        ("the palette's Settings…", palette.into(), 1.6, vec![("main", false), ("settings", true)]),
    ];
    // Side by side: each run mostly waits on its GPU start.
    let runs: Vec<_> =
        cases.into_iter().map(|(name, script, at, want)| (name, want, std::thread::spawn(move || showing(&script, at)))).collect();
    for (name, want, run) in runs {
        let got = run.join().unwrap();
        let want: Vec<(String, bool)> = want.into_iter().map(|(k, f)| (k.to_owned(), f)).collect();
        assert_eq!(got, want, "{name}: the windows showing, and whether each is focused");
    }
}

/// A picture of a Settings scene is of an open window: the line over a sheet's buttons follows a `Live` value, which Rune
/// leaves unread in a closed one, and was drawn with nothing to scroll (#1632).
#[test]
fn a_scene_of_settings_is_drawn_in_an_open_window() {
    let dir = tempfile::tempdir().unwrap();
    let path = |name: &str| dir.path().join(name);
    let mut gui = Command::new(env!("CARGO_BIN_EXE_phantom-gui"));
    #[cfg(not(target_os = "macos"))]
    gui.env("XDG_CACHE_HOME", path("cache"));
    let out = gui
        .args(["--window", "settings", "--scene", "settings-customize-different-icons"])
        .args(["--size", "700x500", "--scale", "1", "--at", "0.5"])
        .arg("--snap")
        .arg(path("snap.png"))
        .arg("--tree")
        .arg(path("tree.json"))
        .env("PHANTOM_DATA_DIR", path("data"))
        .env("PHANTOM_DOWNLOAD_DIR", path("downloads"))
        .output()
        .unwrap();
    assert!(out.status.success(), "the headless run failed: {}\n{}", out.status, String::from_utf8_lossy(&out.stderr));
    let tree = std::fs::read(path("tree.json")).unwrap();
    let tree: serde_json::Value = serde_json::from_slice(&tree).unwrap();
    let rule = element(&tree, "body-rule").expect("the line under the sheet's body");
    assert_eq!(rule["opacity"], 0.0, "all of the sheet shows: {rule}");
}

/// The first element keyed `key` in `tree` that says how opaque it is.
fn element<'a>(tree: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
    if tree["key"] == key && tree["opacity"].is_number() {
        return Some(tree);
    }
    match tree {
        serde_json::Value::Array(items) => items.iter().find_map(|v| element(v, key)),
        serde_json::Value::Object(fields) => fields.values().find_map(|v| element(v, key)),
        _ => None,
    }
}
