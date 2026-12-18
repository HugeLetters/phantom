//! Shows the App icon ([`super`]) when Phantom runs as a bundle: in the Dock through
//! `NSApplication.applicationIconImage`, and on the bundle through `NSWorkspace.setIcon`, which
//! Finder, Spotlight, Launchpad and launchers read. Both are applied once the app finishes
//! launching (AppKit shows the bundle's icon over an earlier one) and when the choice changes.
//! An icon drawn from the tints kept ([`drawn`]) shows in the Dock (a drawing that keeps
//! Display P3, [`super::wide`], as a PNG tagged Display P3, drawn at 1024 px off the main thread)
//! and on the bundle: a picture at each size, 16 to 512 pt at 1x and 2x ([`BUNDLE_PICTURES`]), as
//! macOS keeps a P3 image whole only when given one per size. `setIcon` is allowed off the main
//! thread, so a drawing is drawn and written by a thread of its own ([`write_drawn`]), one write
//! at a time, the newest asked for winning (a pick on the main thread that comes after it
//! counts as newer). What was written is remembered by a hash of the drawing
//! ([`super::drawn_bundle_id`]), saved in `gui.json` by the main thread alone: the writer reports
//! what it wrote ([`save_pending`]), and one the app quits before saving is just written again at the
//! next launch.
//! When the effective Appearance changes only the Dock swaps a pair's sides: the bundle keeps the
//! side from launch or the last icon change, since each write is a stall of some 50-100 ms that
//! rewrites the signed bundle. Run outside a bundle (`cargo run`), nothing happens.
//!
//! Both halves' pictures are also kept in the app's preferences ([`tile`]), for the Dock tile plugin
//! (the `docktile` crate) to show on a pinned tile once Phantom has quit, the half of the Appearance it
//! watches (#71).
//!
//! The bundle icon is re-applied at every launch, as an install replaces the bundle. A custom
//! icon makes `codesign --verify --strict` refuse the bundle (FinderInfo detritus) while plain
//! `--verify` still passes; `scripts/install-mac.sh` clears it before signing.
//!
use std::cell::RefCell;
use std::ffi::c_void;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Mutex, PoisonError};

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, MainThreadMarker, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication, NSApplicationDidFinishLaunchingNotification, NSBitmapImageRep, NSImage,
    NSWorkspace, NSWorkspaceIconCreationOptions,
};
use objc2_foundation::{
    NSArray, NSData, NSKeyValueObservingOptions, NSNotification, NSNotificationCenter, NSObject, NSObjectNSKeyValueObserverRegistration,
    NSSize, NSString,
};

use crate::settings::file;

use super::tile;
use super::wide::wide;
use super::{
    BUNDLE_PICTURES, BundleStep, Icon, Icons, Manifest, SETTING, WRITTEN, Written, bundle_of, bundle_step, custom_icon_data,
    drawn_bundle_id, fingerprint, resolve,
};

struct State {
    manifest: Manifest,
    bundle: PathBuf,
    /// `None` follows the style.
    choice: Option<Icons>,
    /// What following the style shows: each Appearance's look's own.
    style: Icons,
    /// The icon the Dock shows; `None`, the bundle's own, at launch. A drawing's is [`drawn_id`].
    dock: Option<String>,
    /// The SVG of the icon each half shows, Light then Dark, when it's drawn from the tints kept.
    drawn: [Option<String>; 2],
    /// [`drawn`] has been called: until then a drawing may be there that isn't known yet, and the
    /// bundle's own icon would reset one Phantom wrote.
    drawn_known: bool,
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
    style: &Icons,
    drawn: &'a [Option<String>; 2],
    dark: bool,
) -> DockImage<'a> {
    if let Some(svg) = &drawn[usize::from(dark)] {
        return DockImage::Drawn(svg);
    }
    match resolve(choice, manifest, style, dark) {
        icon if manifest.is_default(icon) => DockImage::Bundle,
        icon => DockImage::Icon(icon),
    }
}

/// The Dock's id of a drawing, as [`State::dock`] keeps it: no icon's id starts so.
fn drawn_id(svg: &str) -> String {
    format!("drawn\n{svg}")
}

/// How long the bundle waits to hear of the drawings after launch, in seconds.
const DRAWINGS_WAIT: i64 = 5;

/// The wait for [`drawn`] is over: with none reported, there are none to show.
fn drawings_unreported() {
    let waiting = STATE.with_borrow_mut(|state| {
        let state = state.as_mut().filter(|state| !state.drawn_known)?;
        state.drawn_known = true;
        Some(())
    });
    if waiting.is_some() {
        apply(Bundle::Write);
    }
}

/// How many pixels a drawing is drawn at for the Dock.
const DRAWN_PX: u32 = 1024;

thread_local! {
    /// Main thread only.
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    /// The thread drawing the Dock's drawings ([`draw_for_dock`]), once started.
    static DRAWER: RefCell<Option<Sender<Vec<String>>>> = const { RefCell::new(None) };
    /// The thread drawing and writing the bundle's drawings ([`write_drawn`]), once started.
    static WRITER: RefCell<Option<Sender<Write>>> = const { RefCell::new(None) };
}

/// The newest write asked for, a pick on the main thread or a drawing's: only it goes ahead.
static NEWEST: AtomicU64 = AtomicU64::new(0);
/// Held by whoever writes the bundle's icon, so there's one write at a time.
static WRITING: Mutex<()> = Mutex::new(());

/// What the writer thread wrote and the main thread has yet to save in `gui.json` ([`save_pending`]);
/// `gui.json` is only ever written from the main thread, so a setting changed there is never lost to a
/// read-modify-write racing on another thread. Until saved, a write on any thread counts it as
/// remembered.
static PENDING: Mutex<Option<(PathBuf, Written)>> = Mutex::new(None);

/// Saves what the writer thread reported, if anything. Main thread only.
pub(crate) fn save_pending() {
    let pending = PENDING.lock().unwrap_or_else(PoisonError::into_inner).take();
    if let Some((gui_json, written)) = pending {
        file::keep_logged_at(&gui_json, WRITTEN, Some(&written));
    }
}

/// What Phantom last wrote: the writer's, not yet saved, else `gui.json`'s.
fn written_at(gui_json: &Path) -> Option<Written> {
    let pending = PENDING.lock().unwrap_or_else(PoisonError::into_inner).clone();
    match pending {
        Some((path, written)) if path == gui_json => Some(written),
        _ => file::read_at(gui_json, WRITTEN),
    }
}

/// Asks for a write: what [`ahead`] is later asked about.
pub(crate) fn ask() -> u64 {
    NEWEST.fetch_add(1, Ordering::SeqCst) + 1
}

/// Runs `write` alone, if `asked` (from [`ask`]) is still the newest; whether it ran.
pub(crate) fn ahead(asked: u64, write: impl FnOnce()) -> bool {
    let _one_at_a_time = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    let newest = NEWEST.load(Ordering::SeqCst) == asked;
    if newest {
        write();
    }
    newest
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
                // Settings reports the drawings on its first frame; if it never does (nothing to show
                // yet), the bundle is written as it stands rather than never.
                main_thread::run_after(DRAWINGS_WAIT, || guarded(drawings_unreported));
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

/// Before Rune's event loop starts, on the main thread, with what following the style shows.
/// Does nothing outside a bundle, without its manifest, or if called again.
pub fn install(style: Icons) {
    if MainThreadMarker::new().is_none() || STATE.with_borrow(Option::is_some) {
        return;
    }
    let Some(state) = State::load(style) else { return };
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
/// ([`crate::model::settings::AppIcon::shown`]): the Dock and the bundle show it, drawn off the main
/// thread, from launch and after a Customize sheet's Done. Called every frame of Settings: only a
/// change does anything (the first call tells what there is to show, and writes the bundle).
pub fn drawn(light: Option<&str>, dark: Option<&str>) {
    let changed = STATE.with_borrow_mut(|state| {
        let state = state.as_mut()?;
        let new = [light, dark];
        if state.drawn_known && state.drawn.iter().map(Option::as_deref).eq(new) {
            return None;
        }
        state.drawn_known = true;
        state.drawn = new.map(|svg| svg.map(str::to_owned));
        Some(())
    });
    if changed.is_some() {
        apply(Bundle::Write);
    }
}

/// Shows what following the style now shows, if that's what's chosen; the bundle too.
pub fn follow(style: &Icons) {
    let changed = STATE.with_borrow_mut(|state| {
        let state = state.as_mut().filter(|state| state.style != *style)?;
        state.style = style.clone();
        Some(())
    });
    if changed.is_some() {
        apply(Bundle::Write);
    }
}

impl State {
    fn load(style: Icons) -> Option<State> {
        let bundle = bundle_of(&std::env::current_exe().ok()?)?;
        let manifest = Manifest::load(&bundle.join("Contents/Resources"))?;
        // An image file the choice names shows once it's read ([`loaded`]), off the main thread;
        // until then its half shows the style's icon.
        let choice: Option<Icons> = file::read_at(&file::path(), SETTING);
        Some(State {
            manifest,
            bundle,
            choice,
            style,
            dock: None,
            drawn: [None, None],
            drawn_known: false,
            launched: false,
            rendered: Vec::new(),
        })
    }

    fn apply(&mut self, dark: bool, bundle: Bundle) {
        if !self.launched {
            return;
        }
        // The bundle waits to hear of the drawings: its own icon would reset a drawing written last time.
        let bundle = if self.drawn_known { bundle } else { Bundle::Keep };
        // `None`: the bundle's own icon, which Phantom shows by touching nothing.
        let target = Some(resolve(self.choice.as_ref(), &self.manifest, &self.style, dark)).filter(|icon| !self.manifest.is_default(icon));
        let drawn = match dock_image(&self.manifest, self.choice.as_ref(), &self.style, &self.drawn, dark) {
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
            self.keep_for_tile();
            return;
        }
        let image = match target {
            Some(icon) if drawn.is_none() => match image(&icon.bytes) {
                Some(image) => Some(image),
                None => return eprintln!("phantom: the app icon {} isn't an image", icon.id),
            },
            _ => None,
        };
        if id != self.dock {
            self.dock = id;
            match &drawn {
                Some(svg) => match self.rendered.iter().find(|(s, _)| s == svg) {
                    Some((_, png)) => set_dock_icon(dock_picture(png).as_deref()),
                    None => draw_for_dock(vec![svg.clone()]),
                },
                None => set_dock_icon(image.as_deref()),
            }
        }
        // After the Dock's own ask: the newest ask wins, and this one has the other half too.
        self.keep_for_tile();
        if bundle == Bundle::Write {
            match drawn {
                Some(svg) => write_drawn(file::path(), self.bundle.clone(), svg),
                None => {
                    // A write of its own, after any drawing asked for before.
                    let asked = ask();
                    ahead(asked, || update_bundle(&file::path(), &self.bundle, target, image.as_deref()));
                }
            }
        }
    }
}

impl State {
    /// Keeps both halves' pictures for the Dock tile plugin ([`tile`]), which picks by the Appearance it
    /// watches once Phantom has quit. A drawing not yet drawn is asked for, and kept when it arrives
    /// ([`drawn_arrived`]); nothing is kept until the drawings are known and every half is there.
    fn keep_for_tile(&self) {
        if !self.drawn_known {
            return;
        }
        let (mut pictures, mut missing) = ([None, None], Vec::new());
        for dark in [false, true] {
            pictures[usize::from(dark)] = match dock_image(&self.manifest, self.choice.as_ref(), &self.style, &self.drawn, dark) {
                DockImage::Bundle => None,
                DockImage::Icon(icon) => Some(icon.bytes.as_slice()),
                DockImage::Drawn(svg) => match self.rendered.iter().find(|(s, _)| s == svg) {
                    Some((_, png)) => Some(png.as_slice()),
                    None => {
                        missing.push(svg.to_owned());
                        None
                    }
                },
            };
        }
        if missing.is_empty() {
            tile::keep(pictures[0], pictures[1], &self.manifest.default().bytes);
        } else {
            draw_for_dock(missing);
        }
    }
}

/// Has the drawings `svgs` drawn for the Dock, on a thread of its own that draws the newest asked
/// for; each shows once drawn ([`drawn_arrived`]) if the Dock is still to show it.
fn draw_for_dock(svgs: Vec<String>) {
    DRAWER.with_borrow_mut(|drawer| {
        if drawer.is_none() {
            let (to_drawer, asked) = std::sync::mpsc::channel::<Vec<String>>();
            let spawned = std::thread::Builder::new().name("phantom-dock-drawing".into()).spawn(move || {
                let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
                while let Ok(mut svgs) = asked.recv() {
                    // Only the newest ask counts.
                    while let Ok(newer) = asked.try_recv() {
                        svgs = newer;
                    }
                    for svg in svgs {
                        match drawn_png(&svg, &cache) {
                            Some(png) => main_thread::run(move || drawn_arrived(svg, png)),
                            None => eprintln!("phantom: the app icon's drawing can't be drawn"),
                        }
                    }
                }
            });
            match spawned {
                Ok(_) => *drawer = Some(to_drawer),
                Err(e) => return eprintln!("phantom: couldn't start the Dock icon's drawer: {e}"),
            }
        }
        if let Some(drawer) = drawer {
            let _ = drawer.send(svgs);
        }
    });
}

/// The drawing `svg` is drawn, as `png`: the Dock shows it if it's still the one to show.
fn drawn_arrived(svg: String, png: Vec<u8>) {
    guarded(|| {
        STATE.with_borrow_mut(|state| {
            let Some(state) = state else { return };
            if state.dock.as_deref() == Some(drawn_id(&svg).as_str()) {
                set_dock_icon(dock_picture(&png).as_deref());
            }
            // The two last, a pair's halves.
            state.rendered.retain(|(s, _)| *s != svg);
            state.rendered.insert(0, (svg, png));
            state.rendered.truncate(2);
            state.keep_for_tile();
        });
    });
}

/// `svg` drawn [`DRAWN_PX`] pixels square with `cache`, as a PNG; `None` if it can't be drawn.
/// Safe on any thread.
pub(crate) fn drawn_png(svg: &str, cache: &rune::ImageCache) -> Option<Vec<u8>> {
    drawn_png_at(svg, DRAWN_PX, cache)
}

/// [`drawn_png`] at `px` pixels square.
fn drawn_png_at(svg: &str, px: u32, cache: &rune::ImageCache) -> Option<Vec<u8>> {
    // A drawing that keeps P3 is drawn as P3's bytes, and its PNG tagged Display P3, so the Dock
    // shows the color as it is.
    let wide = wide(svg);
    let image = cache.svg(wide.as_deref().unwrap_or(svg).as_bytes().to_vec(), px as f32, 1.0);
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

    #[link(name = "System", kind = "dylib")]
    unsafe extern "C" {
        fn dispatch_time(when: u64, delta: i64) -> u64;
        fn dispatch_after_f(when: u64, queue: *const c_void, context: *mut c_void, work: extern "C" fn(*mut c_void));
    }

    /// `work` runs on the main thread after `seconds`.
    pub fn run_after(seconds: i64, work: impl FnOnce() + Send + 'static) {
        let work: Box<Work> = Box::new(Box::new(work));
        // SAFETY: as `run`; `DISPATCH_TIME_NOW` is 0.
        unsafe {
            dispatch_after_f(dispatch_time(0, seconds * 1_000_000_000), &raw const _dispatch_main_q, Box::into_raw(work).cast(), trampoline)
        };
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
/// Main thread: it saves in `gui.json` itself.
pub(crate) fn update_bundle(gui_json: &Path, bundle: &Path, target: Option<&Icon>, image: Option<&NSImage>) {
    save_pending();
    write_bundle(gui_json, bundle, target.map(|icon| icon.id.as_str()), || image, Keep::Here);
}

/// [`update_bundle`] for a drawing: `svg`, drawn at each size ([`drawn_icon`]) only if it's to be
/// written, since a drawing already on the bundle is left. Off the main thread: what it wrote is
/// left for the main thread to save in `gui.json` ([`Keep::Later`]).
pub(crate) fn update_bundle_drawn(gui_json: &Path, bundle: &Path, svg: &str) {
    write_bundle(gui_json, bundle, Some(&drawn_bundle_id(svg)), || drawn_icon(svg), Keep::Later);
}

/// Where what was written is remembered.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Keep {
    /// In `gui.json`, now: the main thread.
    Here,
    /// By the main thread, soon ([`PENDING`]).
    Later,
}

/// Sets, keeps or resets the bundle's custom icon: `id` names the icon to show, `image` makes it
/// when it's to be written; `None` is the bundle's own.
fn write_bundle<I: Deref<Target = NSImage>>(
    gui_json: &Path,
    bundle: &Path,
    id: Option<&str>,
    image: impl FnOnce() -> Option<I>,
    keep: Keep,
) {
    let data = custom_icon_data(bundle);
    let current = std::fs::read(&data).ok().map(|bytes| fingerprint(&bytes));
    let written = written_at(gui_json);
    let saved = match bundle_step(id, current, written.as_ref()) {
        BundleStep::Leave => return,
        BundleStep::Set(id) => {
            let Some(image) = image() else { return eprintln!("phantom: the app icon {id} can't be drawn for {}", bundle.display()) };
            set_bundle_icon(bundle, Some(&image)).then(|| match std::fs::read(&data) {
                Ok(bytes) => {
                    let written = Written { id: id.to_owned(), fingerprint: fingerprint(&bytes) };
                    match keep {
                        Keep::Here => file::keep_at(gui_json, WRITTEN, Some(&written)),
                        Keep::Later => {
                            *PENDING.lock().unwrap_or_else(PoisonError::into_inner) = Some((gui_json.to_owned(), written));
                            // If the app quits first, the next launch writes the icon again.
                            main_thread::run(|| guarded(save_pending));
                            Ok(())
                        }
                    }
                }
                // Not remembered, so the next launch writes it again rather than mistaking it for the user's.
                Err(e) => {
                    eprintln!("phantom: can't read back the icon written to {}: {e}", bundle.display());
                    Ok(())
                }
            })
        }
        BundleStep::Reset => set_bundle_icon(bundle, None).then(|| file::keep_at::<Written>(gui_json, WRITTEN, None)),
    };
    match saved {
        None => eprintln!("phantom: macOS refused to change the icon of {}", bundle.display()),
        Some(Err(e)) => eprintln!("phantom: {e}"),
        Some(Ok(())) => {}
    }
}

/// What the writer thread is asked: `svg` on `bundle`, as of write `asked`.
struct Write {
    asked: u64,
    gui_json: PathBuf,
    bundle: PathBuf,
    svg: String,
}

/// Has the drawing `svg` drawn and written as the bundle's icon, on a thread of its own, one at a
/// time, the newest asked for (by this or a pick on the main thread, [`ask`]) winning.
fn write_drawn(gui_json: PathBuf, bundle: PathBuf, svg: String) {
    let asked = ask();
    WRITER.with_borrow_mut(|writer| {
        if writer.is_none() {
            let (to_writer, writes) = std::sync::mpsc::channel::<Write>();
            let spawned = std::thread::Builder::new().name("phantom-bundle-icon".into()).spawn(move || {
                while let Ok(mut write) = writes.recv() {
                    // Only the newest counts.
                    while let Ok(newer) = writes.try_recv() {
                        write = newer;
                    }
                    let Write { asked, gui_json, bundle, svg } = write;
                    ahead(asked, || {
                        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| update_bundle_drawn(&gui_json, &bundle, &svg))).is_err()
                        {
                            eprintln!("phantom: writing the app icon's drawing panicked");
                        }
                    });
                }
            });
            match spawned {
                Ok(_) => *writer = Some(to_writer),
                Err(e) => return eprintln!("phantom: couldn't start the bundle icon's writer: {e}"),
            }
        }
        if let Some(writer) = writer {
            let _ = writer.send(Write { asked, gui_json, bundle, svg });
        }
    });
}

/// The drawing `svg` as an icon: a picture at each of [`BUNDLE_PICTURES`], drawn at its own size
/// (not scaled from one), as Display P3 if the drawing keeps it. `None` if one can't be drawn.
/// Safe on any thread.
pub(crate) fn drawn_icon(svg: &str) -> Option<Retained<NSImage>> {
    let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
    let icon = NSImage::initWithSize(NSImage::alloc(), NSSize::new(512.0, 512.0));
    let mut drawn: Vec<(u32, Vec<u8>)> = Vec::new();
    for (points, px) in BUNDLE_PICTURES {
        if !drawn.iter().any(|(done, _)| *done == px) {
            drawn.push((px, drawn_png_at(svg, px, &cache)?));
        }
        let png = &drawn.iter().find(|(done, _)| *done == px)?.1;
        let picture = NSBitmapImageRep::initWithData(NSBitmapImageRep::alloc(), &NSData::with_bytes(png))?;
        // The picture's size in points, whatever its pixels.
        picture.setSize(NSSize::new(f64::from(points), f64::from(points)));
        icon.addRepresentation(&picture);
    }
    Some(icon)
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

/// How big a drawing is for the Dock, in points: its [`DRAWN_PX`] pixels at 2x. The PNG has no
/// resolution, so AppKit would take it as 1024 pt and draw it at 2048 px, 32 MB at 8 bytes a pixel
/// (#478); the Dock's largest tile (128 pt magnified, 256 px on a Retina display) needs a quarter
/// of that, so the Dock and the app switcher show it as they did.
const DOCK_PT: f64 = (DRAWN_PX / 2) as f64;

/// A drawing's PNG as the Dock shows it: [`DOCK_PT`] points square, its pixels untouched (P3 stays P3).
pub(crate) fn dock_picture(png: &[u8]) -> Option<Retained<NSImage>> {
    let picture = image(png)?;
    picture.setSize(NSSize::new(DOCK_PT, DOCK_PT));
    Some(picture)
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
