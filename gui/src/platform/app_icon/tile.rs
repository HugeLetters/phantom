//! Keeps the picture of the icon the Dock shows where the Dock tile plugin ([`docktile`], #71) reads
//! it: the app's preferences under [`docktile::ICON_KEY`] and [`docktile::DARK_ICON_KEY`], the bytes
//! of the icon's image file as they are (the plugin decodes them as AppKit does). The plugin shows
//! it on a pinned tile once Phantom has quit, when the bundle's compiled icon would show: the
//! Dark half's in the dark Appearance, which it watches, else the Light's ([`docktile::pick`]).
//! One icon for both halves keeps one picture; the default icon keeps none.
use objc2_foundation::{NSData, NSDistributedNotificationCenter, NSString, NSUserDefaults};

/// Keeps the pictures of the two halves (image files' bytes; `None`, the bundle's own icon, whose
/// picture is `bundle`) in this app's preferences and tells the plugin.
pub(crate) fn keep(light: Option<&[u8]>, dark: Option<&[u8]>, bundle: &[u8]) {
    let defaults = NSUserDefaults::standardUserDefaults();
    let (kept_light, kept_dark) = docktile::halves(light, dark, Some(bundle));
    let changed = keep_in(&defaults, (kept_light, kept_dark));
    docktile::platform::log(&format!(
        "app kept {}: {:?} bytes, {}: {:?} bytes, changed {changed}",
        docktile::ICON_KEY,
        kept_light.map(<[u8]>::len),
        docktile::DARK_ICON_KEY,
        kept_dark.map(<[u8]>::len),
    ));
    if changed {
        let name = NSString::from_str(docktile::CHANGED);
        // SAFETY: a notification with no object or info.
        unsafe {
            NSDistributedNotificationCenter::defaultCenter()
                .postNotificationName_object_userInfo_deliverImmediately(&name, None, None, true)
        };
        docktile::platform::log(&format!("app posted {}", docktile::CHANGED));
    }
}

/// [`keep`] in `defaults`, the pictures as [`docktile::halves`] says; whether that changed what's kept.
pub(crate) fn keep_in(defaults: &NSUserDefaults, (light, dark): (Option<&[u8]>, Option<&[u8]>)) -> bool {
    let set = |key: &str, kept: Option<objc2::rc::Retained<NSData>>, picture: Option<&[u8]>| {
        if kept.as_deref().map(NSData::to_vec).as_deref() == picture {
            return false;
        }
        let key = NSString::from_str(key);
        match picture {
            // SAFETY: `NSData` is a property-list type, which a default may hold.
            Some(bytes) => unsafe { defaults.setObject_forKey(Some(&NSData::with_bytes(bytes)), &key) },
            None => defaults.removeObjectForKey(&key),
        }
        true
    };
    let light = set(docktile::ICON_KEY, docktile::platform::icon_data(defaults), light);
    let dark = set(docktile::DARK_ICON_KEY, docktile::platform::dark_icon_data(defaults), dark);
    let changed = light || dark;
    if changed {
        // Onto the preferences daemon now: the plugin reads there, perhaps as the app quits.
        defaults.synchronize();
    }
    changed
}

/// What the tile's plugin would show from `defaults`.
#[cfg(test)]
mod tests {
    use objc2::AnyThread;

    use super::*;

    fn suite() -> (objc2::rc::Retained<NSUserDefaults>, objc2::rc::Retained<NSString>) {
        let name = NSString::from_str(&format!("io.github.hugeletters.phantom.test.tile.{}", std::process::id()));
        (NSUserDefaults::initWithSuiteName(NSUserDefaults::alloc(), Some(&name)).unwrap(), name)
    }

    fn kept(defaults: &NSUserDefaults) -> (Option<Vec<u8>>, Option<Vec<u8>>) {
        let bytes = |data: Option<objc2::rc::Retained<NSData>>| data.map(|data| data.to_vec());
        (bytes(docktile::platform::icon_data(defaults)), bytes(docktile::platform::dark_icon_data(defaults)))
    }

    #[test]
    fn what_the_app_keeps_is_what_the_plugin_reads_and_none_clears_it() {
        let (defaults, name) = suite();
        assert_eq!(kept(&defaults), (None, None));
        assert!(keep_in(&defaults, (Some(b"moon"), None)));
        assert_eq!(kept(&defaults), (Some(b"moon".to_vec()), None));
        assert!(!keep_in(&defaults, (Some(b"moon"), None)), "the same picture changes nothing");
        assert!(keep_in(&defaults, (None, None)));
        assert_eq!(kept(&defaults), (None, None));
        assert!(!keep_in(&defaults, (None, None)));
        defaults.removePersistentDomainForName(&name);
    }

    #[test]
    fn a_pair_keeps_both_halves_and_one_icon_drops_the_dark_one() {
        let (defaults, name) = suite();
        assert!(keep_in(&defaults, docktile::halves(Some(b"sun"), Some(b"moon"), Some(b"own"))));
        assert_eq!(kept(&defaults), (Some(b"sun".to_vec()), Some(b"moon".to_vec())));
        assert!(keep_in(&defaults, docktile::halves(Some(b"sun"), None, Some(b"own"))));
        assert_eq!(kept(&defaults), (Some(b"sun".to_vec()), Some(b"own".to_vec())));
        assert!(keep_in(&defaults, docktile::halves(Some(b"sun"), Some(b"sun"), Some(b"own"))));
        assert_eq!(kept(&defaults), (Some(b"sun".to_vec()), None));
        defaults.removePersistentDomainForName(&name);
    }
}
