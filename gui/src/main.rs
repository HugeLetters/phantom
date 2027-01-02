//! Phantom: the GUI client for the Phantom service. This file only wires the app together: the
//! Rune spec, and which service the app talks to; its demo scenes are in `scenes.rs`.
//!
//! `cargo build && target/debug/phantom-gui` opens the window (build the whole workspace so
//! `phantom-service` is up to date next to it). `scripts/install-mac.sh` installs Phantom.app.
//!
//! Headless runs get an in-memory service: `target/debug/phantom-gui --snap out.png --scene demo`
//! (feature `headless`, on by default; a build without it, what users install, says "not in this
//! build" and exits).
//! To snapshot a real service instead, opt in and point it at a throwaway data dir:
//! `PHANTOM_HEADLESS_SERVICE=1 PHANTOM_DATA_DIR=/tmp/x target/debug/phantom-gui --snap out.png`.

// Windows: no console window behind the app. A build that can run headless keeps one, to print to.
#![cfg_attr(not(feature = "headless"), windows_subsystem = "windows")]

mod bar;
mod changes;
mod commands;
mod listed;
mod menu;
// The menu bar, as data: macOS shows it at the top of the screen, elsewhere the band's main menu.
mod menu_bar;
mod model;
mod notice;
mod overlay;
mod pane;
mod platform;
#[cfg(feature = "headless")]
mod scenes;
mod service;
mod settings;
mod shortcuts;
mod style;
#[cfg(test)]
mod tests;
#[cfg(any(test, not(feature = "headless")))]
mod unaccepted;
mod views;
mod windows;

use std::cell::RefCell;
use std::rc::Rc;

use client::display;
// The shared UI parts, as the app calls them.
use kit as ui;
use rune::{App, AppSpec, ImageCache, Key, KeyEvent, Tx, Waker};

use model::Phantom;
use model::settings::{AppIcon, IconChange, SettingsWindow};
use notice::Notice;
use platform::app_icon::{Icons, Manifest};
use service::{Incoming, Service, SocketService};
use windows::{Inbox, Which, Window};

/// Rune calls this before every frame: drain what the service sent since the last one, in order:
/// live data is applied, answers run.
fn poll(s: &mut Phantom, now: f64, tx: &mut Tx) -> bool {
    // The styles' bundled faces, for every window, at the first frame of whichever comes first.
    style::add_fonts(tx);
    // What Settings asked first: a change made there is older than anything the service sends now.
    let posted = Inbox::run(s, |s| &s.inbox, tx);
    s.screen.listed.frame();
    let incoming = s.service.poll(now);
    let changed = posted || s.desktop.news() || !incoming.is_empty();
    let changed = model::opening::tell_failed(s) || changed;
    for incoming in incoming {
        match incoming {
            Incoming::Live(live) => s.apply(live),
            Incoming::Answer(answer) => answer(s, tx),
        }
    }
    // Also after selections the table doesn't report, such as Cmd-A or a removed row.
    model::follow_selection(&mut *s.service, &s.table, &s.torrents, &mut s.pane);
    model::close_empty_menu(s);
    model::renaming::follow_focus(s);
    model::placing::follow_focus(s);
    model::moving::follow(s, tx);
    platform::menu_bar::sync(s, tx);
    scripted_drag(now, tx);
    // After the answers, so a notice they tell starts its clock in this frame.
    let changed = s.bar.passed(now) || changed;
    // A put-back says Restoring once it has lasted a moment (#468).
    let changed = s.restoring.follow(&s.torrents, now) || changed;
    let changed = model::palette::follow(s, now, tx) || changed;
    #[cfg(feature = "headless")]
    scenes::scripted_tip(now, &s.screen.locals);
    // A block's spring on its way (`ui::Ui::spring`) draws another frame.
    let changed = s.screen.locals.poll(now, tx) || changed;
    views::follow_pane(s, tx);
    if let Some(due) = s.restoring.next_due() {
        tx.wake_after(std::time::Duration::from_secs_f64((due - now).max(0.0)));
    }
    if let Some(due) = s.bar.next_due() {
        tx.wake_after(std::time::Duration::from_secs_f64((due - now).max(0.0)));
    }
    if let Some(after) = s.service.next_wake() {
        tx.wake_after(after);
    }
    changed
}

thread_local! {
    /// The main window, in a headless run only: for [`scripted_drag`].
    static MAIN: RefCell<Option<rune::AppHandle<Phantom>>> = const { RefCell::new(None) };
}

/// How long a scripted drag of the main window takes.
const DRAG: f64 = 0.6;

/// Headless GIFs only: Rune draws no title bar to drag there, so a script's mark `drag-main DX DY`
/// moves the main window by DX, DY points over [`DRAG`] seconds from the mark, eased, as a person
/// dragging it by its title bar would.
fn scripted_drag(now: f64, tx: &mut Tx) {
    let Some(run) = rune::tooling::headless_run() else { return };
    for (name, at) in run.marks() {
        let Some(by) = name.strip_prefix("drag-main ") else { continue };
        let by: Vec<f32> = by.split(' ').filter_map(|v| v.parse().ok()).collect();
        let (&[dx, dy], Some(start)) = (by.as_slice(), run.windows_at(at).into_iter().find(|w| w.key == "main")) else { continue };
        if now < at {
            tx.wake_after(std::time::Duration::from_secs_f64(at - now));
            continue;
        }
        let f = ((now - at) / DRAG).min(1.0) as f32;
        let f = f * f * (3.0 - 2.0 * f);
        let (x, y) = ((start.frame[0] + dx * f) * run.scale(), (start.frame[1] + dy * f) * run.scale());
        MAIN.with_borrow(|main| main.iter().for_each(|main| main.set_position((x.round() as i32, y.round() as i32))));
        if f < 1.0 {
            tx.wake_after(std::time::Duration::from_millis(16));
        }
    }
}

/// The main window's keys. ⌘W closes the window (File ▸ Close Window is the same key), Settings
/// staying as it is, and keeps downloading; ⌘Q quits (the service follows once no client is left);
/// ⌘, opens Settings, as the menu item does; ⌘Z undoes the newest change, a torrent action or a
/// setting's (through the shortcut table); a key an open menu shows runs its item
/// (`shortcuts::in_menu`); Escape closes the status bar's popover, or else clears
/// the selection, which closes the details pane.
fn on_key(s: &mut Phantom, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if views::main_menu::on_key(s, ev, tx) || shortcuts::in_menu(s, ev, tx) {
        return true;
    }
    match ev.key {
        Key::Command(',') => s.settings.post(|w, _| model::settings::open(w)),
        // The popover first, as the bar's machine says: Escape closes it and nothing else.
        Key::Escape if s.bar.close() => {}
        // (← and → step the popover's notices while the focus is inside it: its own handler.)
        Key::Escape => {
            s.table.clear_selection();
            s.add_note = None;
        }
        Key::Command('w') => tx.close_window(),
        Key::Command('q') => tx.quit(),
        _ => return shortcuts::on_key(s, ev, tx),
    }
    true
}

/// After each frame the main window drew: its open tooltip, for a look that draws its own ([`ui::Locals::hovered`]).
fn drawn(rt: &rune::Runtime<Phantom>) {
    rt.state.screen.locals.hovered(rt.help_tooltip());
}

/// [`drawn`], of Settings.
fn settings_drawn(rt: &rune::Runtime<SettingsWindow>) {
    rt.state.locals.hovered(rt.help_tooltip());
}

/// The window in front is the one keys go to: Edit ▸ Undo follows it. Queued behind what Settings
/// posted, which says when it came to the front, so the newest focus change wins.
fn on_focus(s: &mut Phantom, focused: bool, _: &mut Tx) {
    s.screen.locals.set_focused(focused);
    if focused {
        s.inbox.push(|s, _| s.front = Which::Main);
    }
}

/// The Dock icon (or opening Phantom again from Finder) brings the main window back, whatever else
/// shows, as Window ▸ Phantom does.
fn on_reopen(s: &mut Phantom, _: bool, _: &mut Tx) -> bool {
    s.window.raise();
    true
}

/// Rune calls this before every frame of Settings: what the main window posted, then a field that
/// lost the focus applies its text, and the main window hears what it should know of Settings.
fn settings_poll(s: &mut SettingsWindow, now: f64, tx: &mut Tx) -> bool {
    style::add_fonts(tx);
    let posted = Inbox::run(s, |s| &s.inbox, tx);
    let screen = model::settings::follow_screen(s);
    model::settings::follow_focus(s);
    model::settings::keep_picker_in_sight(s, tx);
    model::settings::tell(s);
    // An image file added as an icon that's been read.
    let loaded = model::settings::poll_icons(s);
    // A tile color rendered: it replaces the one shown.
    let drawn = s.app_icon.poll_drawn();
    platform::dock_icon::follow(&s.app_icon);
    s.size.settle(tx.clock());
    let previewed = model::palette::follow(s, now, tx);
    #[cfg(feature = "headless")]
    scenes::scripted_tip(now, &s.locals);
    let moving = s.locals.poll(now, tx);
    previewed || posted || loaded || drawn || screen || moving
}

/// Settings moved, resized or changed screens: an open color picker follows the screen's gamut.
fn settings_placed(s: &mut SettingsWindow, _: rune::WindowPlacement, _: &mut Tx) -> bool {
    model::settings::follow_screen(s)
}

/// What every window of the app is set up with. Tab reaches every control, with macOS's Keyboard
/// navigation off too. Wide color is on (#470): a color past sRGB is drawn as Display P3 shows it,
/// on a screen that can; blending stays in encoded sRGB, so every translucent color looks as it did.
/// Rune has room to keep a large window's scenery.
fn every_window<S: 'static>(app: App<S>) -> App<S> {
    app.tab_visits_controls(true)
        .wide_color(true)
        .wide_color_blend(rune::WideColorBlend::Srgb)
        .layer_cache_budget(style::reload::scenery::PICTURES)
}

/// Settings' keys: ⌘W closes it (a theme's sheet first), as Escape does (its page's own, see `views::settings`); ⌘, raises
/// it; ⌘P opens the command palette; the app's other keys (⌘Z, once no field took it as its text's, the
/// zoom's, Add file…'s) do what they do in the main window (#221, #255); ⌘Q quits; nothing of the
/// list's shortcuts.
fn settings_on_key(s: &mut SettingsWindow, ev: &KeyEvent, tx: &mut Tx) -> bool {
    match ev.key {
        Key::Command(',') => model::settings::open(s),
        Key::Command('w') => model::settings::close_front(s),
        Key::Command('q') => tx.quit(),
        _ => match shortcuts::command_of(ev) {
            Some(commands::Command::App(commands::InApp::Palette)) => model::palette::open(s),
            Some(commands::Command::App(c)) => model::settings::palette::run_in_app(s, c),
            _ => return false,
        },
    }
    true
}

/// Settings in front tells the main window, for Edit ▸ Undo. Losing the front, to the main window or
/// another app, leaves the field being edited, which applies it (#254): a ⌘Z in the main window
/// then takes it as the newest change.
fn settings_on_focus(s: &mut SettingsWindow, focused: bool, _: &mut Tx) {
    s.locals.set_focused(focused);
    if focused {
        s.main.post(|s, _| s.front = Which::Settings);
    } else {
        model::settings::left_window(s);
    }
}

/// Settings' close button (and any close Rune runs it for): the field being edited is applied.
fn settings_on_close(s: &mut SettingsWindow, _: &mut Tx) {
    model::settings::closed(s);
    s.size.flush();
}

/// Decodes the App icons to draw; a headless run waits for them, so its frames show them.
fn setup(s: &mut SettingsWindow, waker: Waker) {
    s.locals.wake_with(waker.clone());
    let headless = rune::tooling::headless_run().is_some();
    // The image files added as icons are read off the main thread: the window opens at once. A
    // headless run reads them first, to draw them.
    if !headless {
        s.app_icon.load_in_background(waker.clone());
    }
    s.app_icon.load_images(Rc::new(ImageCache::new(waker)));
    s.app_icon.load();
    model::settings::poll_icons(s);
    s.app_icon.redraw(&s.looks.borrow());
    platform::dock_icon::follow(&s.app_icon);
    if headless {
        for image in s.app_icon.images.iter().map(|(_, image)| image).chain(s.app_icon.drawn_images()) {
            let _ = image.wait();
        }
        s.app_icon.poll_drawn();
    }
}

/// The App icons and the choice kept in `gui.json`, following `style`; headless, nothing is kept.
fn app_icon(style: Icons) -> AppIcon {
    let manifest = Manifest::load(&platform::app_icon::manifest_dir());
    if rune::tooling::headless_run().is_some() {
        return AppIcon::new(manifest, None, style, |_| {});
    }
    kept_app_icon(&settings::file::path(), manifest, style, platform::show_app_icon)
}

/// The App icon as the `gui.json` at `path` keeps it, keeping each change there before `show`
/// shows it: the choice, the images added and the icons' own settings, on every platform.
fn kept_app_icon(
    path: &std::path::Path,
    manifest: Option<Manifest>,
    style: Icons,
    mut show: impl FnMut(IconChange<'_>) + 'static,
) -> AppIcon {
    use platform::app_icon::{ADDED, SETTING};
    let choice = settings::file::read_at(path, SETTING);
    let added: Vec<String> = settings::file::read_at(path, ADDED).unwrap_or_default();
    let tints = settings::file::read_at(path, style::icon::SETTING).unwrap_or_default();
    let at = path.to_owned();
    AppIcon::new(manifest, choice, style, move |change| {
        match &change {
            IconChange::Chose(choice) => settings::file::keep_logged_at(&at, SETTING, *choice),
            IconChange::Added(added) => settings::file::keep_logged_at(&at, ADDED, Some(added)),
            IconChange::Tints(tints) => settings::file::keep_logged_at(&at, style::icon::SETTING, Some(*tints)),
            #[cfg(any(target_os = "macos", test))]
            IconChange::Style(_) | IconChange::Loaded(_) => {}
        }
        show(change);
    })
    .with_added(added)
    .with_tints(tints)
}

fn spec() -> AppSpec<Phantom> {
    AppSpec {
        setup: Some(|s, waker| s.screen.locals.wake_with(waker)),
        on_key: Some(on_key),
        poll: Some(poll),
        min_size: Some(model::zoom::MAIN_MIN),
        #[cfg(feature = "headless")]
        scenes: scenes::MAIN,
        families: FAMILIES,
        ..AppSpec::new("Phantom", (960.0, 540.0), || Phantom::new(headless_service()), views::view)
    }
}

/// The Settings window: closed until it opens, its own size; scenes show it open on a tab, as
/// already answered (`--window settings --scene settings-network`).
fn settings_spec() -> AppSpec<SettingsWindow> {
    AppSpec {
        setup: Some(setup),
        on_key: Some(settings_on_key),
        poll: Some(settings_poll),
        min_size: Some(SETTINGS_MIN),
        #[cfg(feature = "headless")]
        scenes: scenes::SETTINGS,
        families: FAMILIES,
        ..AppSpec::new("Settings", SETTINGS_SIZE, SettingsWindow::detached, views::settings::view)
    }
}

/// Sans and mono are both Inter: a number cell is set in mono with tabular figures, and the columns
/// are as wide as Inter's. (Rune's default mono is the system's monospaced face, a third wider.)
const FAMILIES: (&str, &str) = ("Inter", "Inter");

/// The size Settings first opens at, then as it was left; and the smallest it gets.
const SETTINGS_SIZE: (f32, f32) = (600.0, 460.0);
const SETTINGS_MIN: (f32, f32) = model::zoom::SETTINGS_MIN;

/// What a headless run talks to: the in-memory fake, which never touches real torrents.
#[cfg(feature = "headless")]
fn headless_service() -> Box<dyn Service> {
    Box::new(service::MemoryService::new())
}

/// A build without the `headless` feature (what users install) has no headless run: `main` exits
/// before one ([`refuse_headless`]).
#[cfg(not(feature = "headless"))]
fn headless_service() -> Box<dyn Service> {
    unreachable!("a build without `headless` has no headless run")
}

/// The arguments of a headless run or of Rune's harness, which a build without the `headless`
/// feature (what users install) doesn't have, and any other `--` argument it doesn't take
/// ([`unaccepted`]): it says so and exits 2 rather than open the app on the person's own data.
/// Rune parses no flags in a release build without its tooling, so they're looked for here.
#[cfg(not(feature = "headless"))]
fn refuse_headless() {
    if let Some(flag) =
        unaccepted::unaccepted(std::env::args_os().skip(1)).or_else(|| rune::is_headless().then(|| "a headless run".to_owned()))
    {
        eprintln!("{flag}: not in this build");
        std::process::exit(2);
    }
}

/// A headless run (a still, a GIF, a script) never touches the user's own data dir, `gui.json` or
/// Downloads: unless the caller already points `PHANTOM_DATA_DIR` and `PHANTOM_DOWNLOAD_DIR`
/// somewhere, they go to a fresh temp dir.
fn isolate_headless() {
    if std::env::var_os("PHANTOM_DATA_DIR").is_some() && std::env::var_os("PHANTOM_DOWNLOAD_DIR").is_some() {
        return;
    }
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let root = std::env::temp_dir().join(format!("phantom-headless-{}-{nanos}", std::process::id()));
    for (var, dir) in [("PHANTOM_DATA_DIR", "data"), ("PHANTOM_DOWNLOAD_DIR", "downloads")] {
        if std::env::var_os(var).is_none() {
            // SAFETY: first thing in `main`, before any other thread exists.
            unsafe { std::env::set_var(var, root.join(dir)) };
        }
    }
}

fn main() {
    platform::launch::refuse_unfinished();
    // From Cargo's build folder, only on a data dir it was told (#1088): before a window, the service
    // or a file, the desktop entry below included. A headless run picks temp dirs of its own.
    // (Not asked of Rune first in a build without `headless`: `rune::is_headless` answers `--help` itself.)
    #[cfg(feature = "headless")]
    if !rune::is_headless() {
        proto::build_folder::require_data_dir();
    }
    #[cfg(not(feature = "headless"))]
    proto::build_folder::require_data_dir();
    platform::launch::write_entry_if_asked();
    #[cfg(not(feature = "headless"))]
    refuse_headless();
    // Before `run`, where `headless_run()` is still `None`: only the arguments say whether this
    // run is headless, and it must never read or write the user's own data.
    let headless = rune::is_headless();
    if headless {
        isolate_headless();
    }
    if !platform::launch::at_launch(headless) {
        return;
    }
    // Before anything reads `gui.json`; the notice shows once the window does.
    let reset = if !headless { settings::repair(&proto::files::data_dir().join("gui.json")) } else { Ok(vec![]) };
    #[cfg(windows)]
    timed::install();
    style::shipped::hand_over();
    // The toolbar is in the band (#33), framed as the OS frames it (`platform::band`).
    let main_app = platform::band::os().install(every_window(App::new(spec())), style::phantom::spacing().toolbar);
    let mut app = platform::launch::follow(main_app)
        .standard_menus()
        .keep_running()
        .on_open_url(platform::open_url)
        .on_open_files(platform::open_files)
        .on_focus(on_focus)
        .on_frame_drawn(drawn)
        .on_reopen(on_reopen);
    let handle = app.handle();
    // Each value of `gui.json` read and kept by its own type, repaired above; the tests open it the same way.
    let settings::Stores { looks, saved, recent, prefs, settings_size, zoom } = settings::Stores::open(&settings::file::path(), headless);
    platform::launch::install_shell(handle.clone(), looks.app_icons(), headless);
    // The two windows, each with its own state, and the ways from one to the other (`windows`).
    let mut spec = settings_spec();
    // Where the system keeps its frame (macOS) Settings opens as AppKit has it; elsewhere at the size it was left at.
    if !platform::KEEPS_SETTINGS_FRAME {
        spec.size = settings_size.opening(SETTINGS_SIZE, SETTINGS_MIN);
    }
    // The window itself, once it's made: which screen it's on, for the color picker.
    let settings_native: Rc<RefCell<Option<rune::WindowHandle>>> = Rc::default();
    let native = settings_native.clone();
    let settings_app = every_window(App::new(spec))
        .titlebar(ui::titlebar(ui::HEADER, 1.0))
        .on_close(settings_on_close)
        .on_focus(settings_on_focus)
        .on_frame_drawn(settings_drawn)
        .on_placement(settings_placed)
        .on_window(move |window| {
            platform::remember_frame(window, "Settings");
            *native.borrow_mut() = Some(window.clone());
        });
    let settings_handle = settings_app.handle();
    let main_wake = handle.clone();
    let (to_main, main_inbox) = windows::link(move || main_wake.wake());
    let (settings_wake, settings_open) = (settings_handle.clone(), settings_handle.clone());
    let (to_settings, settings_inbox) = windows::link(move || settings_wake.wake());
    let settings_closes = settings_handle.clone();
    let settings_window = Window::new(move || settings_open.open(), move || settings_closes.close())
        .with_screen(move || Some(settings_native.borrow().as_ref()?.display()?.wide_color()));
    // Both windows look again when the system's power changes; a headless run has none to follow.
    let (main_power, settings_power) = (handle.clone(), settings_handle.clone());
    let power = if headless {
        platform::power::Power::default()
    } else {
        platform::power::follow(move || {
            main_power.wake();
            settings_power.wake();
        })
    };
    // And when Phantom stops being the app in front, or is again.
    let (main_front, settings_front) = (handle.clone(), settings_handle.clone());
    let wake_both = move || {
        main_front.wake();
        settings_front.wake();
    };
    let front = if headless { platform::front::Front::new(wake_both) } else { platform::front::follow(wake_both) };
    let (for_settings, settings_in_front) = (power.clone(), front.clone());
    let looks = Rc::new(RefCell::new(looks));
    let zoom = Rc::new(RefCell::new(zoom));
    let (shared, shared_zoom) = (looks.clone(), zoom.clone());
    let settings_app = settings_app.init(move || {
        let icons = shared.borrow().app_icons();
        let settings = SettingsWindow::new(shared, saved, app_icon(icons), to_main, settings_inbox, settings_window)
            .with_size(settings_size)
            .with_zoom(shared_zoom);
        settings.locals.follow_power(move || for_settings.state());
        settings.locals.follow_front(move |keys| settings_in_front.is_with(Which::Settings, keys));
        settings
    });
    app.window(windows::closed::window("settings", settings_app, SETTINGS_MIN));
    app.init(move || {
        let raise = handle.clone();
        let window = Window::new(move || raise.open(), || {});
        if rune::tooling::headless_run().is_some() {
            MAIN.set(Some(handle.clone()));
        }
        let wake_for_disk = handle.clone();
        let wake = move || handle.wake();
        let service: Box<dyn Service> = if rune::tooling::headless_run().is_none() {
            Box::new(SocketService::start(wake))
        } else if std::env::var_os("PHANTOM_HEADLESS_SERVICE").is_some() {
            Box::new(SocketService::start_loaded(wake))
        } else {
            headless_service()
        };
        let mut app = Phantom { window, looks, zoom, settings: to_settings, inbox: main_inbox, prefs, ..Phantom::new(service) };
        app.screen.locals.follow_power(move || power.state());
        app.screen.locals.follow_front(move |keys| front.is_with(Which::Main, keys));
        // Headless runs keep the fake finder (nothing opens) and keep no recent folders.
        if rune::tooling::headless_run().is_none() {
            app.desktop = Box::new(platform::SystemDesktop::new(move || wake_for_disk.wake()));
            app.relauncher = Box::new(platform::SystemRelauncher);
            app.recent = recent;
            platform::launch::open_own(&mut app);
        }
        match &reset {
            Ok(reset) => {
                if let Some(notice) = model::settings::reset_notice(reset, "gui.json") {
                    app.bar.tell(notice);
                }
            }
            Err(e) => {
                let file = proto::files::data_dir().join("gui.json");
                let notice = Notice::error(display::settings::cant_read_gui_json())
                    .with_listing(display::settings::gui_json_listing(&file, &e.to_string()));
                app.bar.tell(notice.with_actions(vec![notice::NoticeAction::reveal(&file)]));
            }
        }
        app
    })
    .run();
}

#[cfg(windows)]
mod timed {
    use std::ffi::{CString, c_char, c_void};

    use rune::gpu::dx12::{Dx12WgslCompilerHooks, RootSignatureBindings, ShaderStageKind, register_wgsl_compiler};
    use rune::gpu::wgsl_hooks::{self, HlslEmitRequest};

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryA(name: *const c_char) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *mut c_void;
    }
    type Compile = unsafe extern "system" fn(*const c_void, usize, *const c_char, *const c_void, *const c_void, *const c_char, *const c_char, u32, u32, *mut *mut c_void, *mut *mut c_void) -> i32;
    #[repr(C)]
    struct Blob {
        _unknown: [usize; 3],
        data: unsafe extern "system" fn(*mut c_void) -> *const u8,
        size: unsafe extern "system" fn(*mut c_void) -> usize,
    }

    /// As Rune does, but ours as for a graphics card.
    fn compile(source: &str, entry: &str, stage: ShaderStageKind, b: &RootSignatureBindings, constants: &[(&str, f64)], paired_vertex: Option<(&str, &str)>) -> Result<Vec<u8>, String> {
        let t = std::time::Instant::now();
        let hlsl = (wgsl_hooks::get().ok_or("none")?.emit_hlsl)(&HlslEmitRequest {
            source,
            entry_point: Some(entry),
            resource_map: &b.resource_map,
            sampler_index_buffers: &b.sampler_index_buffers,
            immediates_register: b.immediates.map(|(s, r, _)| (s, r)),
            special_constants_register: b.special_constants,
            constants,
            paired_vertex,
        })?
        .source;
        let ours = source.contains("fn rune_vs_main");
        let (e, p) = (CString::new(entry).unwrap(), if stage == ShaderStageKind::Vertex { c"vs_5_1" } else { c"ps_5_1" });
        let (mut code, mut errors) = (std::ptr::null_mut(), std::ptr::null_mut());
        // SAFETY: throwaway; D3DCompile's own signature, and the blob it returns.
        let out = unsafe {
            let f: Compile = std::mem::transmute(GetProcAddress(LoadLibraryA(c"d3dcompiler_47.dll".as_ptr()), c"D3DCompile".as_ptr()));
            let null = std::ptr::null();
            let flags = if ours { 1 << 15 } else { 1 << 2 };
            if f(hlsl.as_ptr().cast(), hlsl.len(), null.cast(), null, null, e.as_ptr(), p.as_ptr(), flags, 0, &mut code, &mut errors) < 0 {
                return Err("failed".into());
            }
            let blob = &**code.cast::<*const Blob>();
            std::slice::from_raw_parts((blob.data)(code), (blob.size)(code)).to_vec()
        };
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis();
        eprintln!("{} {now} {} {entry} {}", if ours { "OURS" } else { "RUNES" }, t.elapsed().as_millis(), source.len());
        Ok(out)
    }
    pub fn install() {
        assert!(register_wgsl_compiler(Dx12WgslCompilerHooks { compile }));
    }
}