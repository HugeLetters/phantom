//! The players Open can hand a URL, so a file plays while it downloads (#126). The seam is [`Native`], the two
//! things only the system knows, with one implementation per system; which files stream, the URL and the fall back
//! to a plain Open are shared, above it (`platform/mod.rs`, `Opening`).
//!
//! | | finds the default app | what makes it a player | hands it the URL |
//! |---|---|---|---|
//! | macOS ([`appkit`]) | NSWorkspace | IINA, or its Info.plist declares `http` | AppKit, never on a command line |
//! | Linux ([`freedesktop`]) | `mimeapps.list` and the `.desktop` files | a URL in its `Exec`, and `http` declared | its `Exec` run by argv |
//! | Windows | none | none | none: Open is a plain Open |

use std::path::{Path, PathBuf};

use proto::StreamUrl;

#[cfg(target_os = "macos")]
#[path = "player/appkit.rs"]
pub mod appkit;
#[cfg(target_os = "linux")]
#[path = "player/freedesktop.rs"]
pub mod freedesktop;

/// What the system alone does for Open of an unfinished file. Everything else is the same everywhere.
pub trait Native {
    /// The system's default app for the file at `path`, if it can be given a URL to play; none if it can't, or
    /// there's no default. Read when Open is pressed, on the UI thread: it reads files and starts nothing, and asks
    /// no service that might not answer.
    fn default_for(path: &Path) -> Option<Player>;

    /// Has `player` play `url`, leaving it running; `Err` says why it wasn't started. May wait for the app to
    /// start, so never on the UI thread; a failure has the file opened as any file is.
    fn start(player: &Player, url: &StreamUrl) -> Result<(), String>;
}

/// This system's [`Native`].
#[cfg(target_os = "macos")]
pub type System = appkit::AppKit;
/// This system's [`Native`].
#[cfg(target_os = "linux")]
pub type System = freedesktop::FreeDesktop;
/// This system's [`Native`].
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub type System = Windows;

/// Windows has no player yet (a gap in docs/platform-parity.md): no file has one, so Open is a plain Open.
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub struct Windows;

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
impl Native for Windows {
    fn default_for(_: &Path) -> Option<Player> {
        None
    }

    fn start(_: &Player, _: &StreamUrl) -> Result<(), String> {
        Err("no player on this system".to_owned())
    }
}

/// How an app is given a URL to play.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// IINA, which declares no `http`: it's given its own scheme (the Mac's).
    #[cfg_attr(not(target_os = "macos"), allow(dead_code, reason = "IINA is the Mac's"))]
    Iina,
    /// An app that declares `http` (VLC and mpv do): it's given the URL as it is.
    Http,
}

impl Kind {
    /// What an app of bundle id `bundle_id`, which does or doesn't declare the `http` scheme, is given;
    /// none if it's no player to give a URL (QuickTime Player declares none).
    #[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code, reason = "the Mac's, and the fake's"))]
    pub fn of(bundle_id: &str, declares_http: bool) -> Option<Kind> {
        match bundle_id {
            "com.colliderli.iina" => Some(Self::Iina),
            _ => declares_http.then_some(Self::Http),
        }
    }

    /// What it's given to play `url`.
    #[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code, reason = "the Mac's"))]
    pub fn takes(self, url: &StreamUrl) -> StreamUrl {
        match self {
            Self::Iina => StreamUrl::new(format!("iina://weblink?url={}", encoded(url.as_str()))),
            Self::Http => url.clone(),
        }
    }
}

/// A player: its kind, and the app itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Player {
    pub kind: Kind,
    /// The app: its bundle on the Mac, its `.desktop` file on Linux.
    pub app: PathBuf,
    /// Linux: what to run, as an argv with `%u` where the URL goes (`%%` is a percent sign); empty on the Mac.
    pub command: Vec<String>,
}

/// `text` as a query's value.
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code, reason = "the Mac's"))]
fn encoded(text: &str) -> String {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-._~".contains(&b);
    text.bytes().map(|b| if plain(b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iina_is_known_by_its_id_and_the_rest_by_declaring_http() {
        let url = StreamUrl::new("http://127.0.0.1:51414/0a1b/A%20film.mkv".into());
        let given = |bundle_id, http| Kind::of(bundle_id, http).map(|kind| kind.takes(&url).as_str().to_owned());
        let iina = Some("iina://weblink?url=http%3A%2F%2F127.0.0.1%3A51414%2F0a1b%2FA%2520film.mkv");
        assert_eq!(given("com.colliderli.iina", false).as_deref(), iina);
        assert_eq!(given("com.colliderli.iina", true).as_deref(), iina);
        for vlc in ["org.videolan.vlc", "io.mpv", "any.other"] {
            assert_eq!(given(vlc, true).as_deref(), Some(url.as_str()), "{vlc}");
        }
        assert_eq!(given("com.apple.QuickTimePlayerX", false), None);
    }
}
