//! The plugin: an `NSDockTilePlugIn` the Dock creates once per tile, running or not. It shows the
//! picture kept under [`ICON_KEY`] (or [`DARK_ICON_KEY`], in the dark Appearance) as the tile's
//! content, and tracks changes of it ([`CHANGED`]) and of the Appearance.
//! The class is registered when the library loads ([`REGISTER`]): the Dock finds it by the bundle's
//! `NSPrincipalClass` right after loading, and Rust has no other way to run code at load.
use std::cell::RefCell;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol};
use objc2::{AnyThread, ClassType, MainThreadMarker, Message, define_class, sel};
use objc2_app_kit::{NSApplication, NSDockTile, NSDockTilePlugIn, NSImage, NSImageView, NSView, NSWorkspace};
use objc2_foundation::{
    NSBundle, NSData, NSDictionary, NSDistributedNotificationCenter, NSKeyValueObservingOptions, NSNotification,
    NSNotificationSuspensionBehavior, NSObject, NSObjectNSKeyValueObserverRegistration, NSString, NSUserDefaults,
};

use crate::{CHANGED, DARK_ICON_KEY, ICON_KEY, app_of, is_dark, pick};

/// The system's own notification of a switch between Light and Dark, which the Dock gets too.
const THEME_CHANGED: &str = "AppleInterfaceThemeChangedNotification";

/// The workspace's notification of an app quitting, the Dock's own to hear.
const TERMINATED: &str = "NSWorkspaceDidTerminateApplicationNotification";

/// How many times a notification made the plugin show (for the tests).
static SHOWN_ON_NOTICE: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// Whether the Dock's effective appearance is being watched (KVO), main thread only.
    static WATCHING: RefCell<bool> = const { RefCell::new(false) };
    /// The tile the Dock gave, main thread only.
    static TILE: RefCell<Option<Retained<NSDockTile>>> = const { RefCell::new(None) };
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "PhantomDockTilePlugIn"]
    struct Plugin;

    unsafe impl NSObjectProtocol for Plugin {}

    unsafe impl NSDockTilePlugIn for Plugin {
        #[unsafe(method(setDockTile:))]
        fn set_dock_tile(&self, tile: Option<&NSDockTile>) {
            let me = Send(self.retain());
            let tile = Send(tile.map(|tile| tile.retain()));
            on_main(move || {
                let (me, tile) = (me.0, tile.0);
                let center = NSDistributedNotificationCenter::defaultCenter();
                let workspace = NSWorkspace::sharedWorkspace().notificationCenter();
                // SAFETY: the selector is this class's, taking the notification; the center
                // doesn't retain the plugin, which the Dock keeps while the tile is there.
                unsafe {
                    center.removeObserver(&me);
                    workspace.removeObserver(&me);
                    if tile.is_some() {
                        // The Dock is a background process: a distributed notification not asked for
                        // `DeliverImmediately` waits until it's frontmost, which it never is, and the tile
                        // would show the picture it read at its start. (Showing twice is harmless.)
                        for name in [CHANGED, THEME_CHANGED] {
                            center.addObserver_selector_name_object_suspensionBehavior(
                                &me,
                                sel!(iconChanged:),
                                Some(&NSString::from_str(name)),
                                None,
                                NSNotificationSuspensionBehavior::DeliverImmediately,
                            );
                        }
                        // Phantom quitting: the tile shows what the app kept up to then, read now.
                        workspace.addObserver_selector_name_object(
                            &me,
                            sel!(iconChanged:),
                            Some(&NSString::from_str(TERMINATED)),
                            None,
                        );
                    }
                }
                watch(&me, tile.is_some());
                TILE.set(tile);
                show();
            });
        }
    }

    impl Plugin {
        #[unsafe(method(iconChanged:))]
        fn icon_changed(&self, _: &NSNotification) {
            SHOWN_ON_NOTICE.fetch_add(1, Ordering::Relaxed);
            show();
        }

        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn observe(&self, _: Option<&NSString>, _: Option<&AnyObject>, _: Option<&NSDictionary<NSString, AnyObject>>, _: *mut c_void) {
            show();
        }
    }
);

struct Send<T>(T);
// SAFETY: only moved to the main thread, where it's used; never touched on the way.
unsafe impl<T> core::marker::Send for Send<T> {}

/// The picture the app kept for the tile's Light half (the only one, if none is kept for the Dark) in `defaults`.
pub fn icon_data(defaults: &NSUserDefaults) -> Option<Retained<NSData>> {
    defaults.dataForKey(&NSString::from_str(ICON_KEY))
}

/// The picture the app kept for the tile's Dark half in `defaults`.
pub fn dark_icon_data(defaults: &NSUserDefaults) -> Option<Retained<NSData>> {
    defaults.dataForKey(&NSString::from_str(DARK_ICON_KEY))
}

/// Starts or stops watching the Dock's effective appearance, which `show` reads.
fn watch(plugin: &NSObject, on: bool) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(mtm);
    let key = NSString::from_str("effectiveAppearance");
    WATCHING.with_borrow_mut(|watching| {
        if on == *watching {
            return;
        }
        *watching = on;
        // SAFETY: the plugin implements `observeValueForKeyPath:…`; removed here, before the Dock drops it.
        unsafe {
            if on {
                app.addObserver_forKeyPath_options_context(plugin, &key, NSKeyValueObservingOptions::New, std::ptr::null_mut());
            } else {
                app.removeObserver_forKeyPath(plugin, &key);
            }
        }
    });
}

/// Whether the Dock is in the dark Appearance now.
fn dark_now(mtm: MainThreadMarker) -> bool {
    is_dark(&NSApplication::sharedApplication(mtm).effectiveAppearance().name().to_string())
}

/// The app's preferences, by the identifier of the app this plugin sits in.
fn app_defaults() -> Option<Retained<NSUserDefaults>> {
    // SAFETY: a registered class.
    let plugin = unsafe { NSBundle::bundleForClass(Plugin::class()) };
    let path = PathBuf::from(plugin.bundlePath().to_string());
    let app = NSBundle::bundleWithPath(&NSString::from_str(&app_of(&path)?.to_string_lossy()))?;
    let id = app.bundleIdentifier()?;
    // The Dock's copy of the app's preferences is as old as its last read: ask for what's on file now.
    // SAFETY: `NSString` is toll-free bridged to `CFStringRef`.
    unsafe { CFPreferencesAppSynchronize(&raw const *id as *const c_void) };
    NSUserDefaults::initWithSuiteName(NSUserDefaults::alloc(), Some(&id))
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFPreferencesAppSynchronize(application_id: *const c_void) -> u8;
}

/// Puts the kept picture for the Appearance on the tile; none kept, the bundle's own icon.
fn show() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    TILE.with_borrow(|tile| {
        let Some(tile) = tile else { return };
        let kept = app_defaults();
        let data = pick(kept.as_deref().and_then(icon_data), kept.as_deref().and_then(dark_icon_data), dark_now(mtm));
        let image = data.and_then(|data| NSImage::initWithData(NSImage::alloc(), &data));
        let view = image.map(|image| {
            let view = NSImageView::initWithFrame(mtm.alloc(), objc2_foundation::NSRect::new(objc2_foundation::NSPoint::ZERO, tile.size()));
            view.setImage(Some(&image));
            view
        });
        tile.setContentView(view.as_deref().map(|v| -> &NSView { v }));
        tile.display();
    });
}

#[link(name = "System", kind = "dylib")]
unsafe extern "C" {
    static _dispatch_main_q: c_void;
    fn dispatch_async_f(queue: *const c_void, context: *mut c_void, work: extern "C" fn(*mut c_void));
}

type Work = Box<dyn FnOnce()>;

extern "C" fn trampoline(context: *mut c_void) {
    // SAFETY: `context` is the `Box<Work>` `on_main` leaked, taken back once.
    let work = unsafe { Box::from_raw(context.cast::<Work>()) };
    work();
}

/// `work` runs on the main thread, later.
fn on_main(work: impl FnOnce() + 'static) {
    let work: Box<Work> = Box::new(Box::new(work));
    // SAFETY: the main queue lives for the process; `trampoline` frees the context once. The work
    // only touches what's moved to the main thread (`Send`).
    unsafe { dispatch_async_f(&raw const _dispatch_main_q, Box::into_raw(work).cast(), trampoline) };
}

extern "C" fn register() {
    let _ = Plugin::class();
}

/// Runs when the library loads, before the Dock asks for the class.
#[used]
#[unsafe(link_section = "__DATA,__mod_init_func")]
static REGISTER: extern "C" fn() = register;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CLASS;
    use objc2::runtime::AnyClass;

    #[test]
    fn the_class_has_the_name_the_bundle_names() {
        let class: &AnyClass = Plugin::class();
        assert_eq!(class.name().to_str(), Ok(CLASS));
    }

    /// The plugin asks for its notifications to be delivered at once, and hears them while its process
    /// is in the background (what the Dock is): it shows on one.
    #[test]
    fn a_notification_of_a_change_makes_the_plugin_show() {
        let plugin: Retained<Plugin> = unsafe { objc2::msg_send![Plugin::alloc(), init] };
        let center = NSDistributedNotificationCenter::defaultCenter();
        // SAFETY: the selector is the plugin's.
        unsafe {
            center.addObserver_selector_name_object_suspensionBehavior(
                &plugin,
                sel!(iconChanged:),
                Some(&NSString::from_str(CHANGED)),
                None,
                NSNotificationSuspensionBehavior::DeliverImmediately,
            );
            center.postNotificationName_object_userInfo_deliverImmediately(&NSString::from_str(CHANGED), None, None, true);
        }
        let before = SHOWN_ON_NOTICE.load(Ordering::Relaxed);
        let run_loop = objc2_foundation::NSRunLoop::currentRunLoop();
        for _ in 0..100 {
            if SHOWN_ON_NOTICE.load(Ordering::Relaxed) > before {
                break;
            }
            run_loop.runUntilDate(&objc2_foundation::NSDate::dateWithTimeIntervalSinceNow(0.1));
        }
        // SAFETY: the plugin is the observer added above.
        unsafe { center.removeObserver(&plugin) };
        assert!(SHOWN_ON_NOTICE.load(Ordering::Relaxed) > before, "the notification never reached the plugin");
    }

    #[test]
    fn the_kept_picture_is_what_the_plugin_reads() {
        let suite = format!("io.github.hugeletters.phantom.test.{}", std::process::id());
        let defaults = NSUserDefaults::initWithSuiteName(NSUserDefaults::alloc(), Some(&NSString::from_str(&suite))).unwrap();
        assert!(icon_data(&defaults).is_none());
        // SAFETY: `NSData` is a property-list type.
        unsafe { defaults.setObject_forKey(Some(&NSData::with_bytes(b"png")), &NSString::from_str(ICON_KEY)) };
        assert_eq!(icon_data(&defaults).unwrap().to_vec(), b"png");
        defaults.removePersistentDomainForName(&NSString::from_str(&suite));
    }
}
