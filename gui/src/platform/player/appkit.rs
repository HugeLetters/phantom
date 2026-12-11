//! The Mac's players: the default app from NSWorkspace, and IINA by its bundle id or any app whose Info.plist declares `http`,
//! given the URL through AppKit (never on a command line, where `ps` would show it).

use std::path::Path;

use objc2::runtime::AnyObject;
use objc2_app_kit::{NSWorkspace, NSWorkspaceLaunchOptions};
use objc2_foundation::{NSArray, NSBundle, NSDictionary, NSString, NSURL, ns_string};
use proto::StreamUrl;

use super::{Kind, Native, Player};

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
    Some(Player { kind, app: app.to_file_path()?, command: Vec::new() })
}

/// Has `player` play `url`; `Err` says why it wasn't handed it. Waits for the app to start, so never on
/// the main thread.
pub fn play(player: &Player, url: &StreamUrl) -> Result<(), String> {
    let url = NSURL::URLWithString(&NSString::from_str(player.kind.takes(url).as_str()));
    let (Some(url), Some(app)) = (url, NSURL::from_file_path(&player.app)) else {
        return Err(format!("{} can't be given a link", player.app.display()));
    };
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
    started.map(drop).map_err(|e| e.localizedDescription().to_string())
}

/// The Mac's side: NSWorkspace and the app's Info.plist.
pub struct AppKit;

impl Native for AppKit {
    fn default_for(path: &Path) -> Option<Player> {
        default_for(path)
    }

    fn start(player: &Player, url: &StreamUrl) -> Result<(), String> {
        play(player, url)
    }
}
