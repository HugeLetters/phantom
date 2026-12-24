//! Linux: what Phantom is launched with, as Rune can deliver it. A launch from the desktop's
//! `Exec=… %u` or a shell (`phantom-gui 'magnet:?xt=…'`, `phantom-gui a.torrent`) carries a link
//! or a path in its arguments. Rune's single instance (`rune::single_instance`) sorts the
//! arguments of a launch, the first process's own and those a later launch hands the running one,
//! into links for `on_open_url` (`scheme://…` only) and `file://` URIs for `on_open_files`. A
//! `magnet:?…` has no `//` and a plain path isn't a URI, so Rune would drop both, and a magnet
//! sent to a running Phantom would only bring its window back.
//!
//! So `main` re-executes the GUI once with those two written the way Rune takes them
//! ([`for_rune`]); the first process and a later launch (whose arguments Rune then hands the
//! running one) both go through it. The hooks are the Mac's: a `file://` URI reaches
//! `platform::open_files`, and a `magnet://?…` reaches `platform::open_url`, which writes it back
//! as the magnet it was ([`magnet`]).

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::Path;

/// `args` (without the program's name) with each magnet link and each plain path written as Rune
/// delivers them, or `None` when nothing needs to change, which is also what stops the
/// re-execution from repeating: a changed argument is no longer one of those.
///
/// A launch with a flag (`--scene …`, a tooling run) is left whole: a flag may take a value that
/// isn't a path. A path is made absolute against `cwd`, since the running Phantom has another one.
pub fn for_rune(args: &[OsString], cwd: &Path) -> Option<Vec<OsString>> {
    if args.iter().any(|a| a.as_bytes().starts_with(b"-")) {
        return None;
    }
    let mut changed = false;
    let out = args
        .iter()
        .map(|arg| {
            let rewritten = rewrite(arg, cwd);
            changed |= rewritten.is_some();
            rewritten.unwrap_or_else(|| arg.clone())
        })
        .collect();
    changed.then_some(out)
}

fn rewrite(arg: &OsStr, cwd: &Path) -> Option<OsString> {
    let bytes = arg.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    if bytes.len() >= 7 && bytes[..7].eq_ignore_ascii_case(b"magnet:") {
        // Already `magnet://…`: Rune takes it.
        return (!bytes[7..].starts_with(b"//")).then(|| {
            let mut out = b"magnet://".to_vec();
            out.extend_from_slice(&bytes[7..]);
            OsString::from_vec(out)
        });
    }
    // A URI of any scheme (`file://…`, `https://…`) is Rune's to sort.
    if is_uri(bytes) {
        return None;
    }
    let path = cwd.join(arg);
    Some(file_uri(&path).into())
}

/// `path` as a `file://` URI: every byte but a letter, digit, `-._~` and `/` percent-encoded, so
/// spaces, quotes and Unicode reach whoever reads it, and any text around it, unchanged.
pub fn file_uri(path: &Path) -> String {
    let mut uri = String::from("file://");
    for &byte in path.as_os_str().as_encoded_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => uri.push(byte as char),
            _ => uri.push_str(&format!("%{byte:02X}")),
        }
    }
    uri
}

/// Whether `bytes` is `scheme://…`, as Rune's `is_link` reads it.
fn is_uri(bytes: &[u8]) -> bool {
    let Some(at) = bytes.windows(3).position(|w| w == b"://") else { return false };
    at >= 2 && bytes[0].is_ascii_alphabetic() && bytes[..at].iter().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'-' | b'.'))
}

/// `args` without those Rune routes to `on_open_url` and `on_open_files` (a link, a `file:` URI): a
/// restart that passed them on would add the launch's magnet or file again.
pub fn without_routed(args: &[String]) -> Vec<String> {
    let routed = |a: &str| is_uri(a.as_bytes()) || a.get(..5).is_some_and(|p| p.eq_ignore_ascii_case("file:"));
    args.iter().filter(|a| !routed(a)).cloned().collect()
}

/// A link Rune delivered to `on_open_url` as the one that was launched with: `magnet://?…` (what
/// [`for_rune`] wrote) is the magnet `magnet:?…`.
pub fn magnet(url: &str) -> std::borrow::Cow<'_, str> {
    match url.get(..9) {
        Some(head) if head.eq_ignore_ascii_case("magnet://") => format!("magnet:{}", &url[9..]).into(),
        _ => url.into(),
    }
}

/// Re-executes this program with its arguments as [`for_rune`] writes them, when they need it.
/// Returns only when nothing needed changing or the program couldn't be started again (then it
/// goes on as it was, and a magnet launch is lost, as it was before this).
pub fn rewrite_and_reexec() {
    use std::os::unix::process::CommandExt;
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let Ok(cwd) = std::env::current_dir() else { return };
    let Some(args) = for_rune(&args, &cwd) else { return };
    // Not `current_exe()`: it names a binary replaced underneath (an update) "<path> (deleted)",
    // while this link still runs the image this process started from.
    let mut command = std::process::Command::new("/proc/self/exe");
    command.args(args);
    if let Some(argv0) = std::env::args_os().next() {
        command.arg0(argv0);
    }
    eprintln!("phantom-gui: couldn't pass the launch's arguments on: {}", command.exec());
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAGNET: &str = "magnet:?xt=urn:btih:00000000000000000000000000000000000000aa&dn=Big+Buck+Bunny";

    fn os(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    #[test]
    fn a_magnet_is_written_with_the_slashes_rune_takes_and_comes_back_as_it_was() {
        let out = for_rune(&os(&[MAGNET]), Path::new("/home/u")).unwrap();
        assert_eq!(out, os(&["magnet://?xt=urn:btih:00000000000000000000000000000000000000aa&dn=Big+Buck+Bunny"]));
        assert_eq!(magnet(out[0].to_str().unwrap()), MAGNET);
        assert_eq!(magnet(MAGNET), MAGNET, "a link that isn't rewritten stays");
        assert_eq!(for_rune(&os(&["MAGNET:?xt=urn:btih:1"]), Path::new("/")).unwrap(), os(&["magnet://?xt=urn:btih:1"]));
    }

    #[test]
    fn a_path_becomes_an_absolute_file_uri_that_decodes_to_it() {
        let cwd = Path::new("/home/u/My Downloads");
        assert_eq!(for_rune(&os(&["a.torrent"]), cwd).unwrap(), os(&["file:///home/u/My%20Downloads/a.torrent"]));
        assert_eq!(for_rune(&os(&["/tmp/50%.torrent"]), cwd).unwrap(), os(&["file:///tmp/50%25.torrent"]));
        assert_eq!(for_rune(&os(&["../x/é #.torrent"]), cwd).unwrap(), os(&["file:///home/u/My%20Downloads/../x/%C3%A9%20%23.torrent"]));
    }

    #[test]
    fn what_rune_already_takes_and_launches_with_flags_are_left_alone() {
        let cwd = Path::new("/home/u");
        assert_eq!(for_rune(&os(&[]), cwd), None, "a plain launch");
        assert_eq!(for_rune(&os(&["file:///tmp/a.torrent", "magnet://?xt=urn:btih:1", "https://example.com/a"]), cwd), None);
        assert_eq!(for_rune(&os(&["--scene", "main", MAGNET]), cwd), None, "a tooling run: its values aren't paths");
        assert_eq!(for_rune(&os(&["--snap", "out.png"]), cwd), None);
    }

    /// What Rune does with a `file://` URI (`file_uri::file_path`): its path, percent-decoded.
    fn decoded(uri: &OsStr) -> std::path::PathBuf {
        let rest = uri.as_bytes().strip_prefix(b"file://").expect("a file URI");
        let mut out = Vec::new();
        let mut i = 0;
        while i < rest.len() {
            if rest[i] == b'%' {
                out.push(u8::from_str_radix(std::str::from_utf8(&rest[i + 1..i + 3]).unwrap(), 16).unwrap());
                i += 3;
            } else {
                out.push(rest[i]);
                i += 1;
            }
        }
        std::path::PathBuf::from(OsString::from_vec(out))
    }

    use proptest::prelude::*;

    proptest! {
        /// Any bytes in a name and any folder: the URI decodes (as Rune decodes it) to the folder
        /// joined with the name, and rewriting the result changes nothing more.
        #[test]
        fn a_files_uri_decodes_to_the_path_that_was_given_and_the_rewrite_is_a_fixed_point(
            name in prop::collection::vec(1..=255u8, 1..24),
            folder in prop::collection::vec(1..=255u8, 0..24),
        ) {
            let name = OsString::from_vec(name);
            let cwd = std::path::PathBuf::from(OsString::from_vec([b"/".as_slice(), &folder].concat()));
            // What isn't a path to rewrite: a flag, a magnet or any `scheme://` is left to Rune.
            let Some(rewritten) = for_rune(std::slice::from_ref(&name), &cwd) else {
                let bytes = name.as_bytes();
                prop_assert!(bytes.starts_with(b"-") || bytes.len() >= 7 && bytes[..7].eq_ignore_ascii_case(b"magnet:") || is_uri(bytes));
                return Ok(());
            };
            prop_assert_eq!(decoded(&rewritten[0]), cwd.join(&name));
            prop_assert_eq!(for_rune(&rewritten, &cwd), None);
        }
    }

    #[test]
    fn a_files_uri_decodes_to_the_path_that_was_given() {
        let cwd = Path::new("/home/u/Mu sic");
        for name in ["a.torrent", "100% #1 é.torrent", "sub/x y.torrent", "/abs/dir/ü.torrent"] {
            let uri = for_rune(&os(&[name]), cwd).unwrap().remove(0);
            assert_eq!(decoded(&uri), cwd.join(name), "{name}");
        }
    }

    #[test]
    fn a_file_uri_encodes_all_but_the_plain_bytes() {
        assert_eq!(file_uri(Path::new("/home/me/My Films/it's #1.mkv")), "file:///home/me/My%20Films/it%27s%20%231.mkv");
        assert_eq!(file_uri(Path::new("/é")), "file:///%C3%A9");
    }

    #[test]
    fn a_restart_leaves_out_what_rune_routes() {
        let args = ["--x", "magnet://?xt=urn:btih:1", "FILE:///a.torrent", "ftp://h/a", "plain", "c:d"].map(String::from);
        assert_eq!(without_routed(&args), ["--x", "plain", "c:d"]);
    }

    /// The result is a fixed point, so the re-executed process doesn't re-execute again.
    #[test]
    fn rewriting_twice_changes_nothing_more() {
        let cwd = Path::new("/home/u");
        let once = for_rune(&os(&[MAGNET, "a.torrent", "file:///x.torrent"]), cwd).unwrap();
        assert_eq!(once.len(), 3);
        assert_eq!(for_rune(&once, cwd), None);
    }
}
