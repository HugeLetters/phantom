//! The players Open can hand a URL, so a file plays while it downloads (#126): an app that declares the
//! `http` scheme, or IINA, and the URL each takes. The URL reaches one through AppKit, never on a command line, where `ps` would
//! show it to every user of the Mac.

use std::path::PathBuf;

use proto::StreamUrl;

/// How an app is given a URL to play.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// IINA, which declares no `http`: it's given its own scheme.
    Iina,
    /// An app that declares `http` among its URL schemes (VLC and mpv do): it's given the URL as it is.
    Http,
}

impl Kind {
    /// What an app of bundle id `bundle_id`, which does or doesn't declare the `http` scheme, is given;
    /// none if it's no player to give a URL (QuickTime Player declares none).
    pub fn of(bundle_id: &str, declares_http: bool) -> Option<Kind> {
        match bundle_id {
            "com.colliderli.iina" => Some(Self::Iina),
            _ => declares_http.then_some(Self::Http),
        }
    }

    /// What it's given to play `url`.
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

    use objc2::runtime::AnyObject;
    use objc2_app_kit::{NSWorkspace, NSWorkspaceLaunchOptions};
    use objc2_foundation::{NSArray, NSBundle, NSDictionary, NSString, NSURL, ns_string};
    use proto::StreamUrl;

    use super::{Kind, Player};

    /// Whether the app's Info.plist lists `http` under `CFBundleURLTypes` → `CFBundleURLSchemes`.
    pub fn declares_http(app: &NSBundle) -> bool {
        let Some(types) = app.objectForInfoDictionaryKey(ns_string!("CFBundleURLTypes")) else { return false };
        let Some(types) = types.downcast_ref::<NSArray>() else { return false };
        let schemes = ns_string!("CFBundleURLSchemes");
        let key: &AnyObject = schemes;
        types.iter().any(|kind| {
            let list = kind.downcast_ref::<NSDictionary>().and_then(|d| d.objectForKey(key));
            let Some(list) = list else { return false };
            list.downcast_ref::<NSArray>().is_some_and(|list| {
                list.iter().any(|s| s.downcast_ref::<NSString>().is_some_and(|s| s.to_string().eq_ignore_ascii_case("http")))
            })
        })
    }

    /// The system's default app for the file at `path`, if it's a player (it declares `http`, or is IINA);
    /// none for a folder. Read when Open is pressed, not on every render: one Info.plist of the app the
    /// file is about to be opened by anyway.
    pub fn default_for(path: &Path) -> Option<Player> {
        if !path.is_file() {
            return None;
        }
        let app = NSWorkspace::sharedWorkspace().URLForApplicationToOpenURL(&*NSURL::from_file_path(path)?)?;
        let bundle = NSBundle::bundleWithURL(&app)?;
        let kind = Kind::of(&bundle.bundleIdentifier()?.to_string(), declares_http(&bundle))?;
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
