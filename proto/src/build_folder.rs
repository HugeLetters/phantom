//! The rule that keeps a program under test off the person's own data: a Phantom program that runs
//! from Cargo's build folder refuses to start unless `PHANTOM_DATA_DIR` says which data folder it
//! may use. Twice on 2026-12-10 an agent started a build from `target/` with no `PHANTOM_DATA_DIR`;
//! it opened the real data dir, and one run cost the person their Undo (#1088).
//!
//! The GUI, the service and the CLI each call [`require_data_dir`] first, before a window, a
//! service, a file or a socket. Only `PHANTOM_DATA_DIR` is asked for: a service writes nothing into
//! `PHANTOM_DOWNLOAD_DIR`'s folder (every add names its destination, and a fresh data dir has no
//! default one), so a run on its own data dir never reaches the real Downloads.
//!
//! **Build folder:** an ancestor of the executable's real path (`current_exe`, links resolved)
//! holds Cargo's `CACHEDIR.TAG`. Cargo writes it at the root of its target directory (`target/`, a
//! `CARGO_TARGET_DIR`), so everything under it counts: `debug/`, `release/`, a `--target` triple's
//! folder, a `.app` assembled there, nextest's `debug/run/`. It's recognised by its signature line and
//! Cargo's own comment, since other tools write the same tag. An installed or unpacked Phantom is
//! somewhere else and never meets this.

use std::ffi::OsStr;
use std::io::Read;
use std::path::{Path, PathBuf};

/// The first line of every cache directory tag (https://bford.info/cachedir/).
const SIGNATURE: &str = "Signature: 8a477f597d28d172789f06886806bc55";
/// The line only Cargo's tag has.
const CARGO_COMMENT: &str = "# This file is a cache directory tag created by cargo.";
const TAG: &str = "CACHEDIR.TAG";

/// Does nothing for an installed Phantom or one told its data folder. Otherwise prints one line
/// saying what to set and exits 2.
pub fn require_data_dir() {
    let Ok(exe) = std::env::current_exe() else { return };
    if let Some(said) = refusal(&exe, std::env::var_os("PHANTOM_DATA_DIR").as_deref()) {
        eprintln!("{said}");
        std::process::exit(2);
    }
}

/// What to say instead of starting, if the program at `exe` runs from a build folder and
/// `data_dir` (`PHANTOM_DATA_DIR`) isn't set; an empty one isn't a folder, so it isn't set.
pub fn refusal(exe: &Path, data_dir: Option<&OsStr>) -> Option<String> {
    if data_dir.is_some_and(|dir| !dir.is_empty()) {
        return None;
    }
    let folder = build_folder(exe)?;
    let name = exe.file_stem().map_or_else(|| "phantom".into(), |n| n.to_string_lossy());
    Some(format!(
        "{name}: this build runs from Cargo's build folder ({}) and would use your own Phantom data: set PHANTOM_DATA_DIR to a folder of its own, e.g. a new temp folder",
        folder.display()
    ))
}

/// The folder holding Cargo's tag above `exe` (its real path), if any. A path that can't be
/// resolved is judged as it is.
fn build_folder(exe: &Path) -> Option<PathBuf> {
    let real = std::fs::canonicalize(exe).unwrap_or_else(|_| exe.to_owned());
    real.ancestors().skip(1).find(|dir| has_cargo_tag(dir)).map(Path::to_owned)
}

fn has_cargo_tag(dir: &Path) -> bool {
    let mut head = Vec::new();
    // A tag is a few lines: never read more of whatever file is there.
    let read = std::fs::File::open(dir.join(TAG)).and_then(|file| file.take(1024).read_to_end(&mut head));
    read.is_ok() && is_cargos(&head)
}

fn is_cargos(tag: &[u8]) -> bool {
    let tag = String::from_utf8_lossy(tag);
    let mut lines = tag.lines().map(str::trim_end);
    lines.next() == Some(SIGNATURE) && lines.any(|line| line == CARGO_COMMENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What Cargo writes at the root of a target directory.
    const CARGOS: &str = "Signature: 8a477f597d28d172789f06886806bc55\n# This file is a cache directory tag created by cargo.\n# For information about cache directory tags see https://bford.info/cachedir/\n";

    /// A folder tagged as Cargo's, and the executable at `path` under it.
    fn built(root: &Path, tag: &str, path: &str) -> PathBuf {
        std::fs::write(root.join(TAG), tag).unwrap();
        let exe = root.join(path);
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, "").unwrap();
        exe
    }

    fn refused(exe: &Path) -> bool {
        refusal(exe, None).is_some()
    }

    #[test]
    fn every_place_cargo_puts_a_binary_is_a_build_folder() {
        for path in [
            "debug/phantom-gui",
            "release/phantom",
            "debug/run/phantom-service/phantom-service",
            "debug/deps/gui-0123abcd",
            "x86_64-unknown-linux-gnu/release/phantom-service",
            "aarch64-apple-darwin/release/Phantom.app/Contents/MacOS/Phantom",
            "release/Phantom.app/Contents/MacOS/phantom-service",
            "release/phantom-gui.exe",
        ] {
            // A custom CARGO_TARGET_DIR is the same: the tag is at its root, wherever that is.
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().join("elsewhere/my target");
            std::fs::create_dir_all(&root).unwrap();
            let exe = built(&root, CARGOS, path);
            let said = refusal(&exe, None).unwrap_or_else(|| panic!("{path} isn't refused"));
            assert!(said.contains("PHANTOM_DATA_DIR") && !said.contains('\n'), "{said}");
        }
    }

    #[test]
    fn a_tag_with_windows_line_ends_is_cargos_too() {
        assert!(is_cargos(CARGOS.replace('\n', "\r\n").as_bytes()));
    }

    #[test]
    fn a_program_told_its_data_folder_starts() {
        let dir = tempfile::tempdir().unwrap();
        let exe = built(dir.path(), CARGOS, "debug/phantom");
        assert_eq!(refusal(&exe, Some(OsStr::new("/tmp/data"))), None);
        assert!(refusal(&exe, Some(OsStr::new(""))).is_some(), "an empty one names no folder");
    }

    #[test]
    fn an_installed_program_is_never_refused() {
        let dir = tempfile::tempdir().unwrap();
        for path in ["Applications/Phantom.app/Contents/MacOS/Phantom", ".local/lib/phantom/phantom-gui", "unpacked/phantom-0.1.0/phantom"]
        {
            let exe = dir.path().join(path);
            std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
            std::fs::write(&exe, "").unwrap();
            assert!(!refused(&exe), "{path}");
        }
    }

    #[test]
    fn a_tag_that_isnt_cargos_doesnt_make_a_build_folder() {
        for tag in [
            // Another tool's: the same signature, its own comment (`tar --exclude-caches`, venvs, backup tools).
            "Signature: 8a477f597d28d172789f06886806bc55\n# This file is a cache directory tag created by someone else.\n",
            "Signature: 8a477f597d28d172789f06886806bc55\n",
            // Cargo's comment without the signature first.
            "# This file is a cache directory tag created by cargo.\nSignature: 8a477f597d28d172789f06886806bc55\n",
            "Signature: 0000000000000000000000000000000\n# This file is a cache directory tag created by cargo.\n",
            "",
            "\0\u{1}\u{2}",
        ] {
            let dir = tempfile::tempdir().unwrap();
            let exe = built(dir.path(), tag, "debug/phantom");
            assert!(!refused(&exe), "{tag:?}");
        }
    }

    #[test]
    fn a_folder_named_like_the_tag_is_no_tag() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("bin/phantom");
        std::fs::create_dir_all(dir.path().join(TAG)).unwrap();
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, "").unwrap();
        assert!(!refused(&exe));
    }

    #[test]
    fn a_missing_executable_is_judged_by_where_it_would_be() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(TAG), CARGOS).unwrap();
        assert!(refused(&dir.path().join("debug/gone")));
    }

    #[cfg(unix)]
    #[test]
    fn links_are_followed_to_where_the_program_really_is() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("target");
        std::fs::create_dir(&target).unwrap();
        let built_exe = built(&target, CARGOS, "release/phantom");
        std::fs::create_dir(dir.path().join("bin")).unwrap();
        let link = dir.path().join("bin/phantom");
        symlink(&built_exe, &link).unwrap();
        assert!(refused(&link), "a link to a build is a build");

        // The other way round: an installed program a build folder links to is installed.
        let installed = dir.path().join("lib/phantom");
        std::fs::create_dir(installed.parent().unwrap()).unwrap();
        std::fs::write(&installed, "").unwrap();
        let from_target = target.join("release/installed");
        symlink(&installed, &from_target).unwrap();
        assert!(!refused(&from_target));
    }
}
