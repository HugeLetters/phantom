//! The arguments a build without the `headless` feature (what users install) doesn't take.
//!
//! Rune parses no flags there, so `--list-scenes`, `--snap`, `--help` and the rest would be
//! ignored and the app would open on the person's own data (the 2026-12-10 incident: a release
//! `--list-scenes` ran the real app, its older service fought the installed one, and the Undo was
//! lost). `main` refuses them first, before a window, the service or a file is touched.
//!
//! What a real launch passes has no `--`: a magnet link or a path (a shell, the Linux desktop
//! entry's `%u`, Rune's `magnet://` and `file://` rewrite of them), macOS's own single-dash
//! arguments (`-psn_…`, `-NSDocumentRevisionsDebugMode`), and a relaunch, which passes on what this
//! process was started with. The GUI starts the service with no arguments, and `--write-desktop-entry`
//! (Linux, the first argument only) is answered before this is asked.

use std::ffi::OsString;

/// The first of `args` (without the program's name) this build doesn't take, as the person typed
/// it (a `--flag=value` as `--flag`): every `--…` (all of Rune's headless and harness flags are
/// one, so are the ones it adds later) and Rune's short `-h`.
pub fn unaccepted(args: impl IntoIterator<Item = OsString>) -> Option<String> {
    args.into_iter().find_map(|arg| {
        let arg = arg.to_string_lossy();
        (arg.starts_with("--") || arg == "-h").then(|| arg.split('=').next().unwrap_or_default().to_owned())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    const MAGNET: &str = "magnet:?xt=urn:btih:00000000000000000000000000000000000000aa&dn=Big+Buck+Bunny";

    #[test]
    fn what_a_launch_passes_is_taken() {
        for args in [
            &[][..],
            &[MAGNET],
            &["magnet://?xt=urn:btih:1"],
            &["a.torrent", "/tmp/b c.torrent", "file:///home/u/My%20Downloads/a.torrent"],
            &["./--odd.torrent"],
            &["-psn_0_12345"],
            &["-NSDocumentRevisionsDebugMode", "YES"],
            &["-AppleLanguages", "(en)"],
            &["-"],
        ] {
            assert_eq!(unaccepted(os(args)), None, "{args:?}");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_s_rewrite_of_a_launch_is_taken() {
        let rewritten = crate::platform::launch_args::for_rune(&os(&[MAGNET, "a.torrent"]), std::path::Path::new("/home/u")).unwrap();
        assert_eq!(unaccepted(rewritten), None);
    }

    #[test]
    fn every_flag_rune_understands_is_refused() {
        // The list this build of Rune answers with (empty in a release build without its tooling,
        // which is why `unaccepted` doesn't read it): any flag it adds is a `--` one too.
        #[cfg(feature = "headless")]
        {
            let flags = rune::tooling::flags();
            assert!(flags.len() > 40, "Rune's flag table is empty here: {}", flags.len());
            for flag in flags {
                assert_eq!(unaccepted(os(&[flag.name])), Some(flag.name.to_owned()), "{}", flag.name);
                assert_eq!(unaccepted(os(&["a.torrent", flag.name])), Some(flag.name.to_owned()), "after a path: {}", flag.name);
                if let Some(short) = flag.short {
                    assert_eq!(unaccepted(os(&[short])), Some(short.to_owned()), "{short}");
                }
            }
        }
        for flag in ["--list-scenes", "--list-windows", "--snap", "--tree", "--script", "--help", "--version", "--window", "--playground"] {
            assert_eq!(unaccepted(os(&[flag])), Some(flag.to_owned()));
        }
        assert_eq!(unaccepted(os(&["-h"])), Some("-h".to_owned()));
    }

    #[test]
    fn a_flag_with_its_value_attached_or_unknown_or_bare_is_refused_by_its_name() {
        assert_eq!(unaccepted(os(&["--snap=out.png"])), Some("--snap".to_owned()));
        assert_eq!(unaccepted(os(&["--scene=a=b"])), Some("--scene".to_owned()));
        assert_eq!(unaccepted(os(&[MAGNET, "--nonsense", "--list-scenes"])), Some("--nonsense".to_owned()));
        assert_eq!(unaccepted(os(&["--"])), Some("--".to_owned()), "a bare -- ends nothing here");
    }

    #[test]
    fn linux_s_write_flag_is_answered_before_this_so_anywhere_else_it_is_refused() {
        assert_eq!(unaccepted(os(&["a.torrent", "--write-desktop-entry"])), Some("--write-desktop-entry".to_owned()));
    }

    #[cfg(unix)]
    #[test]
    fn an_argument_that_is_not_utf8_is_judged_all_the_same() {
        use std::os::unix::ffi::OsStringExt;
        assert_eq!(unaccepted([OsString::from_vec(b"--snap\xff".to_vec())]), Some("--snap\u{fffd}".to_owned()));
        assert_eq!(unaccepted([OsString::from_vec(b"\xff.torrent".to_vec())]), None);
    }
}
