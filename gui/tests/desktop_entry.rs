//! Linux: `phantom-gui --write-desktop-entry`, as `scripts/install-linux.sh` runs it, writes the
//! menu entry for the executable it is into `$XDG_DATA_HOME`, and nothing else there.
#![cfg(target_os = "linux")]

use std::path::Path;
use std::process::Command;

const APP_ID: &str = "io.github.hugeletters.phantom";

/// The files under `dir`, relative to it, sorted.
fn files(dir: &Path) -> Vec<String> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                out.push(path.strip_prefix(root).unwrap().display().to_string());
            }
        }
    }
    let mut out = vec![];
    walk(dir, dir, &mut out);
    out.sort();
    out
}

#[test]
fn the_gui_writes_its_menu_entry_into_the_data_home() {
    // A copy in a folder with a space, as a friend's unpacked tarball may be.
    let apps = tempfile::tempdir().unwrap();
    let dir = apps.path().join("My Apps");
    std::fs::create_dir(&dir).unwrap();
    let exe = dir.join("phantom-gui");
    std::fs::copy(env!("CARGO_BIN_EXE_phantom-gui"), &exe).unwrap();

    let home = tempfile::tempdir().unwrap();
    let data_home = tempfile::tempdir().unwrap();
    let run = || {
        Command::new(&exe)
            .arg("--write-desktop-entry")
            .env("HOME", home.path())
            .env("XDG_DATA_HOME", data_home.path())
            .env_remove("PHANTOM_DATA_DIR")
            .status()
            .unwrap()
    };
    assert!(run().success());

    // `update-desktop-database`, when installed, adds its cache beside the entry (the entry's `MimeType`).
    let files = |dir: &Path| files(dir).into_iter().filter(|f| f != "applications/mimeinfo.cache").collect::<Vec<_>>();
    let desktop = format!("applications/{APP_ID}.desktop");
    let entry = std::fs::read_to_string(data_home.path().join(&desktop)).unwrap();
    // The icon's name is the app id and a hash of the picture (`desktop_entry::icon_name`).
    let name = entry.lines().find_map(|l| l.strip_prefix("Icon=")).unwrap();
    assert!(name.strip_prefix(APP_ID).and_then(|h| h.strip_prefix('-')).is_some_and(|h| h.len() == 8), "{entry}");
    let icon = format!("icons/hicolor/scalable/apps/{name}.svg");
    assert_eq!(files(data_home.path()), [desktop.clone(), icon.clone()], "the entry and its icon, nothing else");
    assert!(entry.contains(&format!("\nExec=\"{}\" %u\n", exe.display())), "{entry}");
    assert!(entry.contains(&format!("\nTryExec={}\n", exe.display())), "{entry}");
    assert!(entry.contains(&format!("\nStartupWMClass={APP_ID}\n")), "{entry}");
    assert!(entry.contains("\nMimeType=x-scheme-handler/magnet;application/x-bittorrent;\n"), "{entry}");
    let cache = data_home.path().join("applications/mimeinfo.cache");
    let tool = Command::new("update-desktop-database").arg("--version").output().is_ok_and(|o| o.status.success());
    if tool {
        let cache = std::fs::read_to_string(cache).expect("update-desktop-database ran, so its cache is there");
        assert!(cache.contains(&format!("x-scheme-handler/magnet={APP_ID}.desktop")), "{cache}");
    } else {
        eprintln!("SKIPPED the mimeinfo.cache check: update-desktop-database isn't installed here");
    }
    assert!(std::fs::read_to_string(data_home.path().join(&icon)).unwrap().starts_with("<svg"));
    assert!(files(home.path()).is_empty(), "HOME untouched: XDG_DATA_HOME is where the entry goes");

    // Run again from the same place: nothing is rewritten.
    let modified = std::fs::metadata(data_home.path().join(&desktop)).unwrap().modified().unwrap();
    assert!(run().success());
    assert_eq!(std::fs::metadata(data_home.path().join(&desktop)).unwrap().modified().unwrap(), modified);
}
