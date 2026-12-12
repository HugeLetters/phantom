//! Keeps the picture of the icon the Dock shows where the Dock tile plugin ([`docktile`], #71) reads
//! it: the app's preferences under [`docktile::ICON_KEY`], the bytes of the icon's image file as
//! they are (the plugin decodes them as AppKit does). The plugin shows it on a pinned tile once
//! Phantom has quit, when the bundle's compiled icon would show; the default icon keeps none.
use objc2_foundation::{NSData, NSDistributedNotificationCenter, NSString, NSUserDefaults};

/// Keeps `picture` (an image file's bytes; `None`, the bundle's own icon) in this app's preferences
/// and tells the plugin.
pub(crate) fn keep(picture: Option<&[u8]>) {
    let defaults = NSUserDefaults::standardUserDefaults();
    if keep_in(&defaults, picture) {
        let name = NSString::from_str(docktile::CHANGED);
        // SAFETY: a notification with no object or info.
        unsafe {
            NSDistributedNotificationCenter::defaultCenter()
                .postNotificationName_object_userInfo_deliverImmediately(&name, None, None, true)
        };
    }
}

/// [`keep`] in `defaults`; whether that changed what's kept.
pub(crate) fn keep_in(defaults: &NSUserDefaults, picture: Option<&[u8]>) -> bool {
    let key = NSString::from_str(docktile::ICON_KEY);
    let kept = docktile::platform::icon_data(defaults);
    if kept.as_deref().map(NSData::to_vec).as_deref() == picture {
        return false;
    }
    match picture {
        // SAFETY: `NSData` is a property-list type, which a default may hold.
        Some(bytes) => unsafe { defaults.setObject_forKey(Some(&NSData::with_bytes(bytes)), &key) },
        None => defaults.removeObjectForKey(&key),
    }
    true
}

/// What the tile's plugin would show from `defaults`.
#[cfg(test)]
fn kept(defaults: &NSUserDefaults) -> Option<objc2::rc::Retained<NSData>> {
    docktile::platform::icon_data(defaults)
}

#[cfg(test)]
mod tests {
    use objc2::AnyThread;

    use super::*;

    fn suite() -> (objc2::rc::Retained<NSUserDefaults>, objc2::rc::Retained<NSString>) {
        let name = NSString::from_str(&format!("io.github.hugeletters.phantom.test.tile.{}", std::process::id()));
        (NSUserDefaults::initWithSuiteName(NSUserDefaults::alloc(), Some(&name)).unwrap(), name)
    }

    #[test]
    fn what_the_app_keeps_is_what_the_plugin_reads_and_none_clears_it() {
        let (defaults, name) = suite();
        assert!(kept(&defaults).is_none());
        assert!(keep_in(&defaults, Some(b"moon")));
        assert_eq!(kept(&defaults).unwrap().to_vec(), b"moon");
        assert!(!keep_in(&defaults, Some(b"moon")), "the same picture changes nothing");
        assert!(keep_in(&defaults, None));
        assert!(kept(&defaults).is_none());
        assert!(!keep_in(&defaults, None));
        defaults.removePersistentDomainForName(&name);
    }
}
