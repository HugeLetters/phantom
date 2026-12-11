//! The players Open can hand a URL, so a file plays while it downloads (#126): which apps they are, and
//! the URL each takes. The URL reaches one through AppKit, never on a command line, where `ps` would
//! show it to every user of the Mac.

use std::path::PathBuf;

use proto::StreamUrl;

/// An app known to play a URL: the one place that says which. QuickTime Player and Infuse aren't,
/// not having been tried.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Iina,
    Vlc,
    Mpv,
}

impl Kind {
    /// The one whose bundle id is `bundle_id`, if it's one.
    pub fn of(bundle_id: &str) -> Option<Kind> {
        match bundle_id {
            "com.colliderli.iina" => Some(Self::Iina),
            "org.videolan.vlc" => Some(Self::Vlc),
            "io.mpv" => Some(Self::Mpv),
            _ => None,
        }
    }

    /// What it's given to play `url`: IINA its own scheme, as it declares no `http`.
    pub fn takes(self, url: &StreamUrl) -> StreamUrl {
        match self {
            Self::Iina => StreamUrl::new(format!("iina://weblink?url={}", encoded(url.as_str()))),
            Self::Vlc | Self::Mpv => url.clone(),
        }
    }
}

/// A player: its kind, and the app itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Player {
    pub kind: Kind,
    pub app: PathBuf,
}

/// `text` as a query's value.
fn encoded(text: &str) -> String {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-._~".contains(&b);
    text.bytes().map(|b| if plain(b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

#[cfg(target_os = "macos")]
pub mod appkit {
    use std::path::Path;

    use objc2_app_kit::{NSWorkspace, NSWorkspaceLaunchOptions};
    use objc2_foundation::{NSArray, NSBundle, NSDictionary, NSString, NSURL};
    use proto::StreamUrl;

    use super::{Kind, Player};

    /// The system's default app for the file at `path`, if it's a player; none for a folder.
    pub fn default_for(path: &Path) -> Option<Player> {
        if !path.is_file() {
            return None;
        }
        let app = NSWorkspace::sharedWorkspace().URLForApplicationToOpenURL(&*NSURL::from_file_path(path)?)?;
        let kind = Kind::of(&NSBundle::bundleWithURL(&app)?.bundleIdentifier()?.to_string())?;
        Some(Player { kind, app: app.to_file_path()? })
    }

    /// Has `player` play `url`; whether it was handed it. Waits for the app to start, so never on the
    /// main thread.
    pub fn play(player: &Player, url: &StreamUrl) -> bool {
        let url = NSURL::URLWithString(&NSString::from_str(player.kind.takes(url).as_str()));
        let (Some(url), Some(app)) = (url, NSURL::from_file_path(&player.app)) else { return false };
        // The one that isn't deprecated says it failed to a block, which takes the crate `block2`.
        #[expect(deprecated)]
        // SAFETY: the configuration is empty.
        let started = unsafe {
            NSWorkspace::sharedWorkspace().openURLs_withApplicationAtURL_options_configuration_error(
                &NSArray::from_slice(&[&*url]),
                &app,
                NSWorkspaceLaunchOptions::Default,
                &NSDictionary::new(),
            )
        };
        started.is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_player_is_given_the_url_as_it_takes_one() {
        let url = StreamUrl::new("http://127.0.0.1:51414/0a1b/A%20film.mkv".into());
        let given = |bundle_id| Kind::of(bundle_id).map(|kind| kind.takes(&url).as_str().to_owned());
        assert_eq!(
            given("com.colliderli.iina").as_deref(),
            Some("iina://weblink?url=http%3A%2F%2F127.0.0.1%3A51414%2F0a1b%2FA%2520film.mkv")
        );
        assert_eq!(given("org.videolan.vlc").as_deref(), Some(url.as_str()));
        assert_eq!(given("io.mpv").as_deref(), Some(url.as_str()));
        for other in ["com.apple.QuickTimePlayerX", "com.firecore.infuse", "com.apple.finder", ""] {
            assert_eq!(given(other), None, "{other}");
        }
    }
}
