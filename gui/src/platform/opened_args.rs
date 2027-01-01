//! Windows: the magnet links and files Phantom is launched with (a clicked link, a double-clicked .torrent file, a shell), from
//! this process's own arguments and from those a later launch hands the running one (`rune::single_instance`). Rune itself
//! delivers only `scheme://…` there, which a magnet link and a path aren't, so it's told to take none and Phantom reads them
//! all. They end in the hooks the Mac's events reach: `platform::open_url` and `platform::open_files`.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// What a launch asks to open.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Asked {
    pub links: Vec<String>,
    pub files: Vec<PathBuf>,
}

/// What `args` (without the program's name) ask to open, a path relative to `cwd`, where that launch was made. Nothing
/// for a launch with a flag: its value may look like either.
pub fn asked(args: &[OsString], cwd: &Path) -> Asked {
    let mut asked = Asked::default();
    if !only_opens(args) {
        return asked;
    }
    for arg in args.iter().filter(|a| !a.is_empty()) {
        match arg.to_str().filter(|a| is_link(a)) {
            Some(link) => asked.links.push(link.to_owned()),
            None => asked.files.push(cwd.join(arg)),
        }
    }
    asked
}

/// Whether `args` hold no flag, so all of them are what to open. A restart leaves those behind: it would add them again.
pub fn only_opens(args: &[OsString]) -> bool {
    !args.iter().any(|a| a.as_encoded_bytes().starts_with(b"-"))
}

/// A magnet link, or any `scheme://…`, which `open_url` refuses by name. `C:\…` and `C://…` are paths.
fn is_link(arg: &str) -> bool {
    let magnet = arg.get(..7).is_some_and(|s| s.eq_ignore_ascii_case("magnet:"));
    magnet || arg.find("://").is_some_and(|at| at >= 2)
}

#[cfg(windows)]
pub use windows::{follow, open_own};

#[cfg(windows)]
mod windows {
    use rune::{App, Tx};

    use super::*;
    use crate::model::Phantom;

    /// Later launches come to this one: the main window comes back, as on a launch with nothing to open.
    pub fn follow(app: App<Phantom>) -> App<Phantom> {
        app.on_open_args(|s, launch, tx| {
            s.window.raise();
            open(s, asked(&launch.args, launch.cwd.as_deref().unwrap_or(Path::new(""))), tx);
        })
    }

    /// What this process was launched with, opened before the main window's first frame.
    pub fn open_own(s: &mut Phantom) {
        let args: Vec<OsString> = std::env::args_os().skip(1).collect();
        let asked = asked(&args, &std::env::current_dir().unwrap_or_default());
        s.inbox.push(move |s, tx| open(s, asked, tx));
    }

    fn open(s: &mut Phantom, asked: Asked, tx: &mut Tx) {
        for link in &asked.links {
            crate::platform::open_url(s, link, tx);
        }
        if !asked.files.is_empty() {
            crate::platform::open_files(s, &asked.files, tx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAGNET: &str = "magnet:?xt=urn:btih:00000000000000000000000000000000000000aa&dn=Big+Buck+Bunny";

    fn of(args: &[&str]) -> Asked {
        asked(&args.iter().map(OsString::from).collect::<Vec<_>>(), Path::new("/from"))
    }

    #[test]
    fn a_launchs_links_and_files_are_told_apart() {
        let whole = if cfg!(windows) { r"C:\My Films\50%.torrent" } else { "/My Films/50%.torrent" };
        let got = of(&[MAGNET, "a b.torrent", "", whole, "MAGNET:?xt=1", "https://example.com/a", "C://x.torrent"]);
        assert_eq!(got.links, [MAGNET, "MAGNET:?xt=1", "https://example.com/a"]);
        let from = |name: &str| Path::new("/from").join(name);
        assert_eq!(got.files, [from("a b.torrent"), PathBuf::from(whole), from("C://x.torrent")]);
    }

    #[test]
    fn a_launch_with_a_flag_opens_nothing() {
        assert_eq!(of(&["--scene", "main", MAGNET]), Asked::default());
        assert_eq!(of(&[]), Asked::default());
    }
}
