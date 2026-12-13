//! The plugin: an `NSDockTilePlugIn` the Dock creates once per tile, running or not. It shows the
//! picture kept under [`ICON_KEY`] (or [`DARK_ICON_KEY`], in the dark Appearance) as the tile's
//! content, and tracks changes of it ([`CHANGED`]) and of the Appearance.
//! The class is registered when the library loads ([`REGISTER`]): the Dock finds it by the bundle's
//! `NSPrincipalClass` right after loading, and Rust has no other way to run code at load.
use std::cell::RefCell;
use std::ffi::c_void;
use std::path::PathBuf;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol};
use objc2::{AnyThread, ClassType, MainThreadMarker, Message, define_class, sel};
use objc2_app_kit::{NSApplication, NSDockTile, NSDockTilePlugIn, NSImage, NSImageView, NSView, NSWorkspace};
use objc2_foundation::{
    NSBundle, NSData, NSDictionary, NSDistributedNotificationCenter, NSKeyValueObservingOptions, NSNotification,
    NSNotificationSuspensionBehavior, NSObject, NSObjectNSKeyValueObserverRegistration, NSString, NSUserDefaults,
};

use super::log;
use crate::{CHANGED, DARK_ICON_KEY, ICON_KEY, app_of, is_dark, pick};

/// The system's own notification of a switch between Light and Dark, which the Dock gets too.
const THEME_CHANGED: &str = "AppleInterfaceThemeChangedNotification";

/// The workspace's notification of an app quitting, the Dock's own to hear.
const TERMINATED: &str = "NSWorkspaceDidTerminateApplicationNotification";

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
            log(&format!("setDockTile: tile {}, main thread {}", tile.is_some(), MainThreadMarker::new().is_some()));
            let me = Send(self.retain());
            let tile = Send(tile.map(|tile| tile.retain()));
            on_main(move || {
                let (me, tile) = (me.0, tile.0);
                log(&format!("setDockTile on main: tile {:?}", tile.as_ref().map(|tile| tile.size())));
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
        fn icon_changed(&self, notification: &NSNotification) {
            log(&format!("notification: {}", notification.name()));
            show();
        }

        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn observe(&self, _: Option<&NSString>, _: Option<&AnyObject>, _: Option<&NSDictionary<NSString, AnyObject>>, _: *mut c_void) {
            log("effectiveAppearance changed (KVO)");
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

/// Whether the system is in the dark Appearance now: the global `AppleInterfaceStyle` default
/// (`Dark`, or absent), which the Dock's helper process sees change, unlike its own
/// `NSApp.effectiveAppearance` (logged alongside).
fn dark_now(mtm: MainThreadMarker) -> bool {
    let app = NSApplication::sharedApplication(mtm).effectiveAppearance().name().to_string();
    let key = NSString::from_str("AppleInterfaceStyle");
    // SAFETY: CF constants and a toll-free bridged key; the copied value is ours to release.
    let style = unsafe {
        CFPreferencesAppSynchronize(kCFPreferencesAnyApplication);
        let value = CFPreferencesCopyAppValue(&raw const *key as *const c_void, kCFPreferencesAnyApplication);
        Retained::from_raw(value as *mut AnyObject).and_then(|value| value.downcast::<NSString>().ok()).map(|s| s.to_string())
    };
    let dark = style.as_deref().is_some_and(is_dark);
    log(&format!("appearance: AppleInterfaceStyle {style:?}, NSApp {app}, dark {dark}"));
    dark
}

/// The path of this plugin's bundle (`….docktileplugin`), from the library's own file: the class is
/// registered at run time, so `bundleForClass` can't tell which image it's from and answers the
/// host's main bundle.
fn plugin_path() -> Option<PathBuf> {
    let mut info = DlInfo { fname: std::ptr::null(), fbase: std::ptr::null(), sname: std::ptr::null(), saddr: std::ptr::null() };
    // SAFETY: an address in this image, and room for the answer.
    if unsafe { dladdr(register as *const c_void, &mut info) } == 0 || info.fname.is_null() {
        return None;
    }
    // SAFETY: `dladdr` gives a C string that lives as long as the image.
    let library = PathBuf::from(unsafe { std::ffi::CStr::from_ptr(info.fname) }.to_string_lossy().into_owned());
    // `X.docktileplugin/Contents/MacOS/PhantomDockTile`
    Some(library.parent()?.parent()?.parent()?.to_path_buf())
}

#[repr(C)]
struct DlInfo {
    fname: *const std::ffi::c_char,
    fbase: *const c_void,
    sname: *const std::ffi::c_char,
    saddr: *const c_void,
}

#[link(name = "System", kind = "dylib")]
unsafe extern "C" {
    fn dladdr(address: *const c_void, info: *mut DlInfo) -> i32;
}

/// The app's preferences, by the identifier of the app this plugin sits in.
fn app_defaults() -> Option<Retained<NSUserDefaults>> {
    // SAFETY: a registered class.
    let by_class = unsafe { NSBundle::bundleForClass(Plugin::class()) }.bundlePath().to_string();
    let path = plugin_path();
    log(&format!("plugin at {path:?} (bundleForClass says {by_class})"));
    let Some(app) = path.as_deref().and_then(app_of) else {
        log("no app around the plugin: nothing to read");
        return None;
    };
    let Some(id) = NSBundle::bundleWithPath(&NSString::from_str(&app.to_string_lossy())).and_then(|app| app.bundleIdentifier()) else {
        log(&format!("no bundle identifier for {}", app.display()));
        return None;
    };
    // The Dock's copy of the app's preferences is as old as its last read: ask for what's on file now.
    // SAFETY: `NSString` is toll-free bridged to `CFStringRef`.
    let synced = unsafe { CFPreferencesAppSynchronize(&raw const *id as *const c_void) };
    log(&format!("reading preferences of {id} (synchronize {synced}), home {}", std::env::var("HOME").unwrap_or_default()));
    let defaults = NSUserDefaults::initWithSuiteName(NSUserDefaults::alloc(), Some(&id));
    if defaults.is_none() {
        log("no defaults for that suite");
    }
    defaults
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFPreferencesAnyApplication: *const c_void;
    fn CFPreferencesAppSynchronize(application_id: *const c_void) -> u8;
    fn CFPreferencesCopyAppValue(key: *const c_void, application_id: *const c_void) -> *mut c_void;
}

/// Puts the kept picture for the Appearance on the tile; none kept, the bundle's own icon.
fn show() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    TILE.with_borrow(|tile| {
        let Some(tile) = tile else {
            log("show: no tile");
            return;
        };
        let kept = app_defaults();
        let (light, dark) = (kept.as_deref().and_then(icon_data), kept.as_deref().and_then(dark_icon_data));
        let size = |data: &Option<Retained<NSData>>| data.as_ref().map(|data| data.length());
        log(&format!("read {ICON_KEY}: {:?} bytes, {DARK_ICON_KEY}: {:?} bytes", size(&light), size(&dark)));
        let data = pick(light, dark, dark_now(mtm));
        let image = data.and_then(|data| NSImage::initWithData(NSImage::alloc(), &data));
        log(&format!("show: image {:?} on a tile of {:?}", image.as_ref().map(|image| image.size()), tile.size()));
        let view = image.map(|image| {
            let view = NSImageView::initWithFrame(mtm.alloc(), objc2_foundation::NSRect::new(objc2_foundation::NSPoint::ZERO, tile.size()));
            view.setWantsLayer(true);
            view.setImage(Some(&image));
            view
        });
        tile.setContentView(view.as_deref().map(|v| -> &NSView { v }));
        tile.display();
        log("show: displayed");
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
    log(&format!("loaded in pid {} ({})", std::process::id(), std::env::args().next().unwrap_or_default()));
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

    #[test]
    fn the_plugin_finds_its_own_library() {
        // A test binary sits in `target/debug/deps`: three levels up is `target`'s parent.
        let exe = std::env::current_exe().unwrap().canonicalize().unwrap();
        let found = plugin_path().unwrap().canonicalize().unwrap();
        assert_eq!(found, exe.parent().unwrap().parent().unwrap().parent().unwrap());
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
