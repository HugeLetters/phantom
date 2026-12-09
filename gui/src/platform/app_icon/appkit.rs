//! Shows the App icon ([`super`]) when Phantom runs as a bundle: in the Dock through
//! `NSApplication.applicationIconImage`, and on the bundle through `NSWorkspace.setIcon`, which
//! Finder, Spotlight, Launchpad and launchers read. Both are applied once the app finishes
//! launching (AppKit shows the bundle's icon over an earlier one) and when the choice changes.
//! An icon drawn from the tints kept ([`drawn`]) shows in the Dock alone (a drawing that keeps
//! Display P3, [`super::wide`], as a PNG tagged Display P3), drawn at 1024 px off the
//! main thread; the bundle keeps that icon's own picture.
//! When the effective Appearance changes only the Dock swaps a pair's sides: the bundle keeps the
//! side from launch, since each write is a main-thread stall of some 50-100 ms that rewrites the
//! signed bundle. Run outside a bundle (`cargo run`), nothing happens.
//!
//! The bundle icon is re-applied at every launch, as an install replaces the bundle. A custom
//! icon makes `codesign --verify --strict` refuse the bundle (FinderInfo detritus) while plain
//! `--verify` still passes; `scripts/install-mac.sh` clears it before signing.
//!
use std::cell::RefCell;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, MainThreadMarker, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication, NSApplicationDidFinishLaunchingNotification, NSImage, NSWorkspace,
    NSWorkspaceIconCreationOptions,
};
use objc2_foundation::{
    NSArray, NSData, NSKeyValueObservingOptions, NSNotification, NSNotificationCenter, NSObject, NSObjectNSKeyValueObserverRegistration,
    NSString,
};

use crate::settings::file;

use super::wide::wide;
use super::{BundleStep, Icon, Icons, Manifest, SETTING, WRITTEN, Written, bundle_of, bundle_step, custom_icon_data, fingerprint, resolve};

struct State {
    manifest: Manifest,
    bundle: PathBuf,
    /// `None` follows the theme.
    choice: Option<Icons>,
    /// What following the theme shows: each Appearance's look's own.
    theme: Icons,
    /// The icon the Dock shows; `None`, the bundle's own, at launch. A drawing's is [`drawn_id`].
    dock: Option<String>,
    /// The SVG of the icon each half shows, Light then Dark, when it's drawn from the tints kept.
    drawn: [Option<String>; 2],
    /// AppKit has finished launching: before, it would show the bundle's icon over Phantom's.
    launched: bool,
    /// The drawings last turned into PNGs, by SVG: an Appearance flipping back swaps at once.
    rendered: Vec<(String, Vec<u8>)>,
}

/// What the Dock shows in a half.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum DockImage<'a> {
    /// The bundle's own icon: the shipped picture of the default icon.
    Bundle,
    /// An icon's own image.
    Icon(&'a Icon),
    /// The icon drawn from the tints kept, the SVG.
    Drawn(&'a str),
}

/// What the Dock shows in the half `dark` says: the drawing of that half's icon if it's drawn from
/// its tints (`drawn`, Light then Dark), else the icon the choice resolves to, the default one
/// being the bundle's own.
pub(crate) fn dock_image<'a>(
    manifest: &'a Manifest,
    choice: Option<&Icons>,
    theme: &Icons,
    drawn: &'a [Option<String>; 2],
    dark: bool,
) -> DockImage<'a> {
    if let Some(svg) = &drawn[usize::from(dark)] {
        return DockImage::Drawn(svg);
    }
    match resolve(choice, manifest, theme, dark) {
        icon if manifest.is_default(icon) => DockImage::Bundle,
        icon => DockImage::Icon(icon),
    }
}

/// The Dock's id of a drawing, as [`State::dock`] keeps it: no icon's id starts so.
fn drawn_id(svg: &str) -> String {
    format!("drawn\n{svg}")
}

/// How many pixels a drawing is drawn at for the Dock.
const DRAWN_PX: u32 = 1024;

thread_local! {
    /// Main thread only.
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    /// The thread drawing the Dock's drawings ([`draw_for_dock`]), once started.
    static DRAWER: RefCell<Option<Sender<String>>> = const { RefCell::new(None) };
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "PhantomAppIcon"]
    struct Observer;

    impl Observer {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn did_finish_launching(&self, _: &NSNotification) {
            guarded(|| {
                STATE.with_borrow_mut(|state| state.as_mut().map(|state| state.launched = true));
                apply(Bundle::Write);
                let Some(mtm) = MainThreadMarker::new() else { return };
                let key = NSString::from_str("effectiveAppearance");
                // SAFETY: the observer implements the KVO callback and lives for the process; no context.
                unsafe {
                    NSApplication::sharedApplication(mtm).addObserver_forKeyPath_options_context(
                        self,
                        &key,
                        NSKeyValueObservingOptions::empty(),
                        std::ptr::null_mut(),
                    );
                }
            });
        }

        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn appearance_changed(&self, _: Option<&NSString>, _: Option<&AnyObject>, _: Option<&AnyObject>, _: *mut c_void) {
            guarded(|| apply(Bundle::Keep));
        }
    }
);

/// Before Rune's event loop starts, on the main thread, with what following the theme shows.
/// Does nothing outside a bundle, without its manifest, or if called again.
pub fn install(theme: Icons) {
    if MainThreadMarker::new().is_none() || STATE.with_borrow(Option::is_some) {
        return;
    }
    let Some(state) = State::load(theme) else { return };
    STATE.set(Some(state));
    // SAFETY: `init` on a fresh NSObject subclass with no ivars (objc2's way to make one).
    let observer: Retained<Observer> = unsafe { msg_send![Observer::alloc(), init] };
    // SAFETY: never released, as neither the notification center nor KVO retains it.
    let observer: &'static Observer = unsafe { &*Retained::into_raw(observer) };
    // SAFETY: the selector is the observer's, taking the notification; it's never freed.
    unsafe {
        NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
            observer,
            sel!(applicationDidFinishLaunching:),
            Some(NSApplicationDidFinishLaunchingNotification),
            None,
        );
    }
}

/// Shows a new choice at once, in the Dock and on the bundle; `gui.json` already keeps it
/// (`kept_app_icon` in `main.rs`). Outside a bundle, nothing shows.
pub fn choose(choice: Option<&Icons>) {
    let shown = STATE.with_borrow_mut(|state| {
        let state = state.as_mut()?;
        state.choice = choice.cloned();
        Some(())
    });
    if shown.is_some() {
        apply(Bundle::Write);
    }
}

/// An added image has been read: the Dock and the bundle show it if the choice names it.
pub fn loaded(icon: &Icon) {
    let named = STATE.with_borrow_mut(|state| {
        let state = state.as_mut()?;
        state.manifest.add_file(icon.clone());
        let names = |choice: &Icons| [true, false].into_iter().any(|dark| choice.side(dark) == icon.id);
        state.choice.as_ref().is_some_and(names).then_some(())
    });
    if named.is_some() {
        apply(Bundle::Write);
    }
}

/// The SVG of the icon each half shows, Light then Dark, when it's drawn from the tints kept
/// ([`crate::model::settings::AppIcon::shown`]): the Dock shows it, drawn off the main thread, from
/// launch and after a Customize sheet's Done. Called every frame of Settings: only a change does
/// anything.
pub fn drawn(light: Option<&str>, dark: Option<&str>) {
    let changed = STATE.with_borrow_mut(|state| {
        let state = state.as_mut()?;
        let new = [light, dark];
        if state.drawn.iter().map(Option::as_deref).eq(new) {
            return None;
        }
        state.drawn = new.map(|svg| svg.map(str::to_owned));
        Some(())
    });
    if changed.is_some() {
        apply(Bundle::Keep);
    }
}

/// Shows what following the theme now shows, if that's what's chosen; the bundle too.
pub fn follow(theme: &Icons) {
    let changed = STATE.with_borrow_mut(|state| {
        let state = state.as_mut().filter(|state| state.theme != *theme)?;
        state.theme = theme.clone();
        Some(())
    });
    if changed.is_some() {
        apply(Bundle::Write);
    }
}

impl State {
    fn load(theme: Icons) -> Option<State> {
        let bundle = bundle_of(&std::env::current_exe().ok()?)?;
        let manifest = Manifest::load(&bundle.join("Contents/Resources"))?;
        // An image file the choice names shows once it's read ([`loaded`]), off the main thread;
        // until then its half shows the theme's icon.
        let choice: Option<Icons> = file::read_at(&file::path(), SETTING);
        Some(State { manifest, bundle, choice, theme, dock: None, drawn: [None, None], launched: false, rendered: Vec::new() })
    }

    fn apply(&mut self, dark: bool, bundle: Bundle) {
        if !self.launched {
            return;
        }
        // `None`: the bundle's own icon, which Phantom shows by touching nothing. The bundle never
        // shows a drawing: it's the Dock's alone.
        let target = Some(resolve(self.choice.as_ref(), &self.manifest, &self.theme, dark)).filter(|icon| !self.manifest.is_default(icon));
        let drawn = match dock_image(&self.manifest, self.choice.as_ref(), &self.theme, &self.drawn, dark) {
            DockImage::Drawn(svg) => Some(svg.to_owned()),
            DockImage::Bundle | DockImage::Icon(_) => None,
        };
        let id = match &drawn {
            Some(svg) => Some(drawn_id(svg)),
            None => target.map(|icon| icon.id.clone()),
        };
        // The bundle may lag the Dock (an Appearance change only swaps the Dock), so a write
        // goes ahead even when the Dock already shows the icon.
        if id == self.dock && bundle == Bundle::Keep {
            return;
        }
        let image = match target {
            None => None,
            Some(icon) => match image(&icon.bytes) {
                Some(image) => Some(image),
                None => return eprintln!("phantom: the app icon {} isn't an image", icon.id),
            },
        };
        if id != self.dock {
            self.dock = id;
            match drawn {
                Some(svg) => match self.rendered.iter().find(|(s, _)| *s == svg) {
                    Some((_, png)) => set_dock_icon(self::image(png).as_deref()),
                    None => draw_for_dock(svg),
                },
                None => set_dock_icon(image.as_deref()),
            }
        }
        if bundle == Bundle::Write {
            update_bundle(&file::path(), &self.bundle, target, image.as_deref());
        }
    }
}

/// Has the drawing `svg` drawn for the Dock, on a thread of its own that draws the newest asked
/// for; it shows once drawn ([`drawn_arrived`]) if the Dock is still to show it.
fn draw_for_dock(svg: String) {
    DRAWER.with_borrow_mut(|drawer| {
        if drawer.is_none() {
            let (to_drawer, asked) = std::sync::mpsc::channel::<String>();
            let spawned = std::thread::Builder::new().name("phantom-dock-drawing".into()).spawn(move || {
                let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
                while let Ok(mut svg) = asked.recv() {
                    // Only the newest counts.
                    while let Ok(newer) = asked.try_recv() {
                        svg = newer;
                    }
                    match drawn_png(&svg, &cache) {
                        Some(png) => main_thread::run(move || drawn_arrived(svg, png)),
                        None => eprintln!("phantom: the app icon's drawing can't be drawn"),
                    }
                }
            });
            match spawned {
                Ok(_) => *drawer = Some(to_drawer),
                Err(e) => return eprintln!("phantom: couldn't start the Dock icon's drawer: {e}"),
            }
        }
        if let Some(drawer) = drawer {
            let _ = drawer.send(svg);
        }
    });
}

/// The drawing `svg` is drawn, as `png`: the Dock shows it if it's still the one to show.
fn drawn_arrived(svg: String, png: Vec<u8>) {
    guarded(|| {
        STATE.with_borrow_mut(|state| {
            let Some(state) = state else { return };
            if state.dock.as_deref() == Some(drawn_id(&svg).as_str()) {
                set_dock_icon(image(&png).as_deref());
            }
            // The two last, a pair's halves.
            state.rendered.retain(|(s, _)| *s != svg);
            state.rendered.insert(0, (svg, png));
            state.rendered.truncate(2);
        });
    });
}

/// `svg` drawn [`DRAWN_PX`] pixels square with `cache`, as a PNG; `None` if it can't be drawn.
/// Safe on any thread.
pub(crate) fn drawn_png(svg: &str, cache: &rune::ImageCache) -> Option<Vec<u8>> {
    // A drawing that keeps P3 is drawn as P3's bytes, and its PNG tagged Display P3, so the Dock
    // shows the color as it is.
    let wide = wide(svg);
    let image = cache.svg(wide.as_deref().unwrap_or(svg).as_bytes().to_vec(), DRAWN_PX as f32, 1.0);
    image.wait().ok()?;
    let (w, h, rgba) = image.to_rgba()?;
    png_of_rgba(w, h, &rgba, wide.is_some())
}

/// Runs work on the main thread, through libdispatch's main queue, which AppKit's run loop drains.
mod main_thread {
    use std::ffi::c_void;

    #[link(name = "System", kind = "dylib")]
    unsafe extern "C" {
        static _dispatch_main_q: c_void;
        fn dispatch_async_f(queue: *const c_void, context: *mut c_void, work: extern "C" fn(*mut c_void));
    }

    type Work = Box<dyn FnOnce() + Send>;

    extern "C" fn trampoline(context: *mut c_void) {
        // SAFETY: `context` is the `Box<Work>` `run` leaked, taken back once.
        let work = unsafe { Box::from_raw(context.cast::<Work>()) };
        work();
    }

    /// `work` runs on the main thread, later.
    pub fn run(work: impl FnOnce() + Send + 'static) {
        let work: Box<Work> = Box::new(Box::new(work));
        // SAFETY: the main queue lives for the process; `trampoline` frees the context once.
        unsafe { dispatch_async_f(&raw const _dispatch_main_q, Box::into_raw(work).cast(), trampoline) };
    }
}

/// Whether [`apply`] also writes the bundle icon, or only swaps the Dock's.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Bundle {
    Write,
    Keep,
}

fn apply(bundle: Bundle) {
    let dark = is_dark();
    STATE.with_borrow_mut(|state| {
        if let Some(state) = state {
            state.apply(dark, bundle);
        }
    });
}

/// Callbacks from AppKit can't unwind.
fn guarded(f: impl FnOnce()) {
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).is_err() {
        eprintln!("phantom: app icon handler panicked");
    }
}

/// Sets, keeps or resets the bundle's custom icon, remembering in the `gui.json` at `gui_json` the
/// one Phantom wrote.
pub(crate) fn update_bundle(gui_json: &Path, bundle: &Path, target: Option<&Icon>, image: Option<&NSImage>) {
    let data = custom_icon_data(bundle);
    let current = std::fs::read(&data).ok().map(|bytes| fingerprint(&bytes));
    let written: Option<Written> = file::read_at(gui_json, WRITTEN);
    let saved = match bundle_step(target, current, written.as_ref()) {
        BundleStep::Leave => return,
        BundleStep::Set(icon) => set_bundle_icon(bundle, image).then(|| match std::fs::read(&data) {
            Ok(bytes) => file::keep_at(gui_json, WRITTEN, Some(&Written { id: icon.id.clone(), fingerprint: fingerprint(&bytes) })),
            // Not remembered, so the next launch writes it again rather than mistaking it for the user's.
            Err(e) => {
                eprintln!("phantom: can't read back the icon written to {}: {e}", bundle.display());
                Ok(())
            }
        }),
        BundleStep::Reset => set_bundle_icon(bundle, None).then(|| file::keep_at::<Written>(gui_json, WRITTEN, None)),
    };
    match saved {
        None => eprintln!("phantom: macOS refused to change the icon of {}", bundle.display()),
        Some(Err(e)) => eprintln!("phantom: {e}"),
        Some(Ok(())) => {}
    }
}

fn is_dark() -> bool {
    let Some(mtm) = MainThreadMarker::new() else { return false };
    // SAFETY: AppKit's constant names, read-only.
    let names = unsafe { NSArray::from_slice(&[NSAppearanceNameAqua, NSAppearanceNameDarkAqua]) };
    let best = NSApplication::sharedApplication(mtm).effectiveAppearance().bestMatchFromAppearancesWithNames(&names);
    // SAFETY: as above.
    best.is_some_and(|name| &*name == unsafe { NSAppearanceNameDarkAqua })
}

/// An `NSImage` of an icon's bytes; `None` if AppKit can't read them.
pub(crate) fn image(bytes: &[u8]) -> Option<Retained<NSImage>> {
    NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(bytes))
}

/// `None` gives the Dock back the bundle's icon.
// Not `rune::set_app_icon`, which can't take `None`; replace with Rune's own support (#70).
fn set_dock_icon(image: Option<&NSImage>) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    // SAFETY: `nil` is documented to restore the bundle's icon.
    unsafe { NSApplication::sharedApplication(mtm).setApplicationIconImage(image) };
}

/// `None` removes the custom icon: both the `Icon\r` file and the custom-icon flag. A write is
/// followed by `noteFileSystemChanged`, which tells the Dock (and others caching the bundle's icon)
/// to read it again; `setIcon` alone leaves a pinned tile showing the old one once the app quits.
pub(crate) fn set_bundle_icon(bundle: &Path, image: Option<&NSImage>) -> bool {
    let path = NSString::from_str(&bundle.to_string_lossy());
    let workspace = NSWorkspace::sharedWorkspace();
    let set = workspace.setIcon_forFile_options(image, &path, NSWorkspaceIconCreationOptions::empty());
    if set {
        workspace.noteFileSystemChanged_(&path);
    }
    set
}

/// ImageIO and CoreFoundation, for [`scaled_png`]: thread-safe, unlike AppKit's drawing.
mod imageio {
    use std::ffi::{c_char, c_void};

    pub type Ref = *const c_void;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        pub static kCFTypeDictionaryKeyCallBacks: c_void;
        pub static kCFTypeDictionaryValueCallBacks: c_void;
        pub static kCFBooleanTrue: Ref;
        pub fn CFRelease(cf: Ref);
        pub fn CFDataCreateWithBytesNoCopy(allocator: Ref, bytes: *const u8, length: isize, deallocator: Ref) -> Ref;
        pub static kCFAllocatorNull: Ref;
        pub fn CFDataCreate(allocator: Ref, bytes: *const u8, length: isize) -> Ref;
        pub fn CFDataCreateMutable(allocator: Ref, capacity: isize) -> Ref;
        pub fn CFDataGetLength(data: Ref) -> isize;
        pub fn CFDataGetBytePtr(data: Ref) -> *const u8;
        pub fn CFNumberCreate(allocator: Ref, kind: isize, value: *const c_void) -> Ref;
        pub fn CFStringCreateWithCString(allocator: Ref, bytes: *const c_char, encoding: u32) -> Ref;
        pub fn CFDictionaryCreate(
            allocator: Ref,
            keys: *const Ref,
            values: *const Ref,
            count: isize,
            key_callbacks: *const c_void,
            value_callbacks: *const c_void,
        ) -> Ref;
    }

    #[link(name = "ImageIO", kind = "framework")]
    unsafe extern "C" {
        pub static kCGImageSourceCreateThumbnailFromImageAlways: Ref;
        pub static kCGImageSourceCreateThumbnailWithTransform: Ref;
        pub static kCGImageSourceThumbnailMaxPixelSize: Ref;
        pub fn CGImageSourceCreateWithData(data: Ref, options: Ref) -> Ref;
        pub fn CGImageSourceCreateThumbnailAtIndex(source: Ref, index: usize, options: Ref) -> Ref;
        pub fn CGImageDestinationCreateWithData(data: Ref, kind: Ref, count: usize, options: Ref) -> Ref;
        pub fn CGImageDestinationAddImage(destination: Ref, image: Ref, properties: Ref);
        pub fn CGImageDestinationFinalize(destination: Ref) -> bool;
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        pub static kCGColorSpaceDisplayP3: Ref;
        pub fn CGColorSpaceCreateDeviceRGB() -> Ref;
        pub fn CGColorSpaceCreateWithName(name: Ref) -> Ref;
        pub fn CGDataProviderCreateWithCFData(data: Ref) -> Ref;
        pub fn CGImageCreate(
            width: usize,
            height: usize,
            bits_per_component: usize,
            bits_per_pixel: usize,
            bytes_per_row: usize,
            space: Ref,
            bitmap_info: u32,
            provider: Ref,
            decode: *const f64,
            should_interpolate: bool,
            intent: i32,
        ) -> Ref;
    }

    /// `kCGImageAlphaLast`: RGBA, not premultiplied.
    pub const ALPHA_LAST: u32 = 3;
    /// `kCGRenderingIntentDefault`.
    pub const INTENT_DEFAULT: i32 = 0;

    /// The CoreFoundation objects made for one task, released together.
    #[derive(Default)]
    pub struct Made(Vec<Ref>);

    impl Made {
        /// Keeps `r` to release, unless it's null.
        pub fn keep(&mut self, r: Ref) -> Ref {
            if !r.is_null() {
                self.0.push(r);
            }
            r
        }
    }

    impl Drop for Made {
        fn drop(&mut self) {
            for r in self.0.drain(..).rev() {
                // SAFETY: each is an object this task created, released once.
                unsafe { CFRelease(r) };
            }
        }
    }

    /// The CGImage `image` as a PNG; `None` if ImageIO can't write it.
    ///
    /// # Safety
    /// `image` is a live CGImage.
    pub unsafe fn png(image: Ref, made: &mut Made) -> Option<Vec<u8>> {
        // SAFETY: the objects made here are released with `made`; the bytes copied out before.
        unsafe {
            let out = made.keep(CFDataCreateMutable(std::ptr::null(), 0));
            let png = made.keep(CFStringCreateWithCString(std::ptr::null(), c"public.png".as_ptr(), 0x0800_0100));
            let destination = made.keep(CGImageDestinationCreateWithData(out, png, 1, std::ptr::null()));
            if destination.is_null() {
                return None;
            }
            CGImageDestinationAddImage(destination, image, std::ptr::null());
            if !CGImageDestinationFinalize(destination) {
                return None;
            }
            Some(std::slice::from_raw_parts(CFDataGetBytePtr(out), CFDataGetLength(out) as usize).to_vec())
        }
    }
}

/// `rgba`, `w` by `h` pixels, not premultiplied, as a PNG, tagged Display P3 if `p3` (the bytes
/// are P3's, [`wide`]), else untagged. Safe on any thread.
pub(crate) fn png_of_rgba(w: u32, h: u32, rgba: &[u8], p3: bool) -> Option<Vec<u8>> {
    use imageio::*;
    if rgba.len() != (w as usize) * (h as usize) * 4 {
        return None;
    }
    let mut made = Made::default();
    // SAFETY: `rgba` outlives every object made here (released with `made` before returning); the
    // data wraps it without copying or freeing it.
    unsafe {
        let data = made.keep(CFDataCreateWithBytesNoCopy(std::ptr::null(), rgba.as_ptr(), rgba.len() as isize, kCFAllocatorNull));
        let provider = made.keep(CGDataProviderCreateWithCFData(data));
        let space = made.keep(if p3 { CGColorSpaceCreateWithName(kCGColorSpaceDisplayP3) } else { CGColorSpaceCreateDeviceRGB() });
        if provider.is_null() || space.is_null() {
            return None;
        }
        let image = made.keep(CGImageCreate(
            w as usize,
            h as usize,
            8,
            32,
            w as usize * 4,
            space,
            ALPHA_LAST,
            provider,
            std::ptr::null(),
            true,
            INTENT_DEFAULT,
        ));
        if image.is_null() {
            return None;
        }
        png(image, &mut made)
    }
}

/// `bytes`, an image in any format the system reads, decoded once and scaled to fit `max` px on
/// its long side (never up), as a PNG; `None` if they aren't an image. Any size goes in, and only
/// the scaled image comes out. Safe on any thread.
pub(crate) fn scaled_png(bytes: &[u8], max: u32) -> Option<Vec<u8>> {
    use imageio::*;
    // SAFETY: each CoreFoundation object created here is released before returning; the callbacks
    // and keys are the frameworks' own statics, which live for the process.
    unsafe {
        let mut release = Vec::new();
        let mut keep = |r: Ref| {
            if !r.is_null() {
                release.push(r);
            }
            r
        };
        let data = keep(CFDataCreate(std::ptr::null(), bytes.as_ptr(), bytes.len() as isize));
        let source = keep(CGImageSourceCreateWithData(data, std::ptr::null()));
        let out = (|| {
            if source.is_null() {
                return None;
            }
            let max = max as i32;
            let number = keep(CFNumberCreate(std::ptr::null(), 9, (&raw const max).cast()));
            let keys = [
                kCGImageSourceCreateThumbnailFromImageAlways,
                kCGImageSourceCreateThumbnailWithTransform,
                kCGImageSourceThumbnailMaxPixelSize,
            ];
            let values = [kCFBooleanTrue, kCFBooleanTrue, number];
            let options = keep(CFDictionaryCreate(
                std::ptr::null(),
                keys.as_ptr(),
                values.as_ptr(),
                3,
                &raw const kCFTypeDictionaryKeyCallBacks,
                &raw const kCFTypeDictionaryValueCallBacks,
            ));
            let image = keep(CGImageSourceCreateThumbnailAtIndex(source, 0, options));
            if image.is_null() {
                return None;
            }
            png(image, &mut Made::default())
        })();
        for r in release {
            CFRelease(r);
        }
        out
    }
}
