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
#[cfg(test)]
mod tests;
mod theme;
mod ui;
#[cfg(any(test, not(feature = "headless")))]
mod unaccepted;
mod views;
mod windows;

use std::cell::RefCell;
use std::rc::Rc;

use client::display;
use rune::{App, AppSpec, ImageCache, Key, KeyEvent, Tx, Waker, WindowOptions, WindowSpec};

use model::Phantom;
use model::settings::{AppIcon, IconChange, SettingsWindow};
use notice::Notice;
use platform::app_icon::{Icons, Manifest};
use service::{Incoming, Service, SocketService};
use windows::{Inbox, Which, Window};

/// Rune calls this before every frame: drain what the service sent since the last one, in order:
/// live data is applied, answers run.
fn poll(s: &mut Phantom, now: f64, tx: &mut Tx) -> bool {
    // What Settings asked first: a change made there is older than anything the service sends now.
    let posted = Inbox::run(s, |s| &s.inbox, tx);
    let incoming = s.service.poll(now);
    let changed = posted || s.finder.news() || !incoming.is_empty();
    let changed = platform::tell_failed(s) || changed;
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
/// (`shortcuts::in_menu`); Escape closes the status bar's popovers, or else clears
/// the selection, which closes the details pane.
fn on_key(s: &mut Phantom, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if views::main_menu::on_key(s, ev, tx) || shortcuts::in_menu(s, ev, tx) {
        return true;
    }
    match ev.key {
        Key::Command(',') => s.settings.post(|w, _| model::settings::open(w)),
        // The popover first, as the bar's machine says: Escape closes it and nothing else.
        Key::Escape if s.bar.close() || std::mem::take(&mut s.reach_open) => {}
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

/// The window in front is the one keys go to: Edit ▸ Undo follows it. Queued behind what Settings
/// posted, which says when it came to the front, so the newest focus change wins.
fn on_focus(s: &mut Phantom, focused: bool, _: &mut Tx) {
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
fn settings_poll(s: &mut SettingsWindow, _: f64, tx: &mut Tx) -> bool {
    let posted = Inbox::run(s, |s| &s.inbox, tx);
    let screen = model::settings::follow_screen(s);
    model::settings::follow_focus(s);
    model::settings::tell(s);
    // An image file added as an icon that's been read.
    let loaded = model::settings::poll_icons(s);
    // A tile color rendered: it replaces the one shown.
    let drawn = s.app_icon.poll_drawn();
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    offer_dock(s);
    s.size.settle(tx.clock());
    posted || loaded || drawn || screen
}

/// Settings moved, resized or changed screens: an open color picker follows the screen's gamut.
fn settings_placed(s: &mut SettingsWindow, _: rune::WindowPlacement, _: &mut Tx) -> bool {
    model::settings::follow_screen(s)
}

/// Wide color on (#470): a color past sRGB is drawn as Display P3 shows it, on a screen that can.
/// Blending stays in encoded sRGB, so every translucent color looks as it did.
fn wide<S: 'static>(app: App<S>) -> App<S> {
    app.wide_color(true).wide_color_blend(rune::WideColorBlend::Srgb)
}

/// Linux: the dock's icon follows what the App icon shows with the tints kept (`dock_icon`).
#[cfg(target_os = "linux")]
fn offer_dock(s: &SettingsWindow) {
    if let Some([light, dark]) = s.app_icon.shown() {
        platform::dock_icon::offer(light, dark);
    }
}

/// macOS: the Dock shows the icon drawn from the tints kept, where it's drawn (`appkit::drawn`);
/// the rest of what it shows, the choice, it's told as it changes.
#[cfg(target_os = "macos")]
fn offer_dock(s: &SettingsWindow) {
    use platform::dock_icon::Shown;
    if let Some(halves) = s.app_icon.shown() {
        let [light, dark] = halves.map(|half| if let Shown::Drawn(svg) = half { Some(svg) } else { None });
        platform::app_icon::appkit::drawn(light, dark);
    }
}

/// Settings' keys: ⌘W closes it (a Look Preset's sheet first), as Escape does (its page's own, see `views::settings`); ⌘, raises
/// it; ⌘P opens the command palette (where the sheet over it leaves it); ⌘Z, once no field took it as
/// its text's, is the main window's (#221, #255): the newest change, whichever; ⌘Q quits; nothing else
/// of the main window's shortcuts.
fn settings_on_key(s: &mut SettingsWindow, ev: &KeyEvent, tx: &mut Tx) -> bool {
    match ev.key {
        Key::Command(',') => model::settings::open(s),
        Key::Command('w') => model::settings::close_front(s),
        Key::Command('q') => tx.quit(),
        _ if shortcuts::command_of(ev) == Some(commands::InApp::Palette.into()) => {
            if model::palette::opens(s) {
                model::palette::open(s);
            }
        }
        _ if shortcuts::command_of(ev) == Some(commands::InApp::Undo.into()) => s.main.post(|s, _| changes::press(s)),
        _ if shortcuts::command_of(ev).and_then(model::zoom::step_of).is_some() => {
            let step = shortcuts::command_of(ev).and_then(model::zoom::step_of).expect("a zoom key");
            if s.zoom.borrow_mut().step(step) {
                s.main.post(|_, _| {});
            }
        }
        _ => return false,
    }
    true
}

/// Settings in front tells the main window, for Edit ▸ Undo. Losing the front, to the main window or
/// another app, leaves the field being edited, which applies it (#254): a ⌘Z in the main window
/// then takes it as the newest change.
fn settings_on_focus(s: &mut SettingsWindow, focused: bool, _: &mut Tx) {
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
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    offer_dock(s);
    if headless {
        for image in s.app_icon.images.iter().map(|(_, image)| image).chain(s.app_icon.drawn_images()) {
            let _ = image.wait();
        }
        s.app_icon.poll_drawn();
    }
}

/// The App icons and the choice kept in `gui.json`, following `theme`; headless, nothing is kept.
fn app_icon(theme: Icons) -> AppIcon {
    let manifest = Manifest::load(&platform::app_icon::manifest_dir());
    if rune::tooling::headless_run().is_some() {
        return AppIcon::new(manifest, None, theme, |_| {});
    }
    #[cfg(target_os = "macos")]
    let show = |change: IconChange<'_>| match change {
        IconChange::Chose(choice) => platform::app_icon::appkit::choose(choice),
        IconChange::Theme(theme) => platform::app_icon::appkit::follow(theme),
        IconChange::Loaded(icon) => platform::app_icon::appkit::loaded(icon),
        // The tints kept reach the Dock as the icon they draw (`offer_dock`); the bundle shows the
        // icon's own picture.
        IconChange::Added(_) | IconChange::Tints(_) => {}
    };
    // Nothing shows the App icon elsewhere yet: it's only kept.
    #[cfg(not(target_os = "macos"))]
    let show = |_: IconChange<'_>| {};
    kept_app_icon(&settings::file::path(), manifest, theme, show)
}

/// The App icon as the `gui.json` at `path` keeps it, keeping each change there before `show`
/// shows it: the choice, the images added and the icons' own settings, on every platform.
fn kept_app_icon(
    path: &std::path::Path,
    manifest: Option<Manifest>,
    theme: Icons,
    mut show: impl FnMut(IconChange<'_>) + 'static,
) -> AppIcon {
    use platform::app_icon::{ADDED, SETTING};
    let choice = settings::file::read_at(path, SETTING);
    let added: Vec<String> = settings::file::read_at(path, ADDED).unwrap_or_default();
    let tints = settings::file::read_at(path, theme::icon::SETTING).unwrap_or_default();
    let at = path.to_owned();
    AppIcon::new(manifest, choice, theme, move |change| {
        match &change {
            IconChange::Chose(choice) => settings::file::keep_logged_at(&at, SETTING, *choice),
            IconChange::Added(added) => settings::file::keep_logged_at(&at, ADDED, Some(added)),
            IconChange::Tints(tints) => settings::file::keep_logged_at(&at, theme::icon::SETTING, Some(*tints)),
            #[cfg(any(target_os = "macos", test))]
            IconChange::Theme(_) | IconChange::Loaded(_) => {}
        }
        show(change);
    })
    .with_added(added)
    .with_tints(tints)
}

fn spec() -> AppSpec<Phantom> {
    AppSpec {
        on_key: Some(on_key),
        poll: Some(poll),
        min_size: Some(model::zoom::MAIN_MIN),
        #[cfg(feature = "headless")]
        scenes: scenes::MAIN,
        families: FAMILIES,
        ..AppSpec::new("Phantom", (960.0, 540.0), || Phantom::new(headless_service()), views::view)
    }
}

/// The Settings window: hidden until it opens, its own size; scenes show it open on a tab, as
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
    // The main window's band has no Windows frame yet (`platform::band::Windows`), and its
    // stubs are reached on the way to the first frame: refuse before building the app.
    if cfg!(windows) {
        eprintln!("unsupported on Windows: the main window's band (docs/platform-parity.md, Windows gaps)");
        std::process::exit(1);
    }
    // From Cargo's build folder, only on a data dir it was told (#1088): before a window, the service
    // or a file, the desktop entry below included. A headless run picks temp dirs of its own.
    // (Not asked of Rune first in a build without `headless`: `rune::is_headless` answers `--help` itself.)
    #[cfg(feature = "headless")]
    if !rune::is_headless() {
        proto::build_folder::require_data_dir();
    }
    #[cfg(not(feature = "headless"))]
    proto::build_folder::require_data_dir();
    // Linux: `scripts/install-linux.sh` has the installed GUI write its menu entry, and nothing else:
    // as the only argument, so a harness flag after it is refused, not run past a file written.
    #[cfg(target_os = "linux")]
    if std::env::args_os().len() == 2 && std::env::args_os().nth(1).is_some_and(|a| a == platform::desktop_entry::WRITE_FLAG) {
        platform::desktop_entry::write_and_exit();
    }
    #[cfg(not(feature = "headless"))]
    refuse_headless();
    // Before `run`, where `headless_run()` is still `None`: only the arguments say whether this
    // run is headless, and it must never read or write the user's own data.
    let headless = rune::is_headless();
    if headless {
        isolate_headless();
    }
    // Linux: a magnet link or a .torrent path in the arguments (`Exec=… %u`, a shell) is written as
    // Rune delivers it, for this process's own launch and for the running GUI a second one hands it to.
    #[cfg(target_os = "linux")]
    if !headless {
        platform::launch_args::rewrite_and_reexec();
    }
    // Linux: a second launch brings back the running GUI's main window and exits here, before it
    // reads `gui.json` (macOS keeps one process per bundle itself).
    #[cfg(not(target_os = "macos"))]
    if !headless && !platform::instance::claim() {
        return;
    }
    // Linux: the app menu has Phantom from its first launch, pointing at wherever it runs from. Not
    // for a GUI on another data dir (a test's, an agent's): the entry would start the user's own.
    // Its icon is the App icon's, written as it changes (#564).
    #[cfg(target_os = "linux")]
    if !headless && std::env::var_os("PHANTOM_DATA_DIR").is_none() {
        platform::desktop_entry::at_launch();
        if let Some(home) = platform::desktop_entry::data_home() {
            platform::dock_icon::install(home);
        }
    }
    // Before anything reads `gui.json`; the notice shows once the window does.
    let reset = if !headless { settings::repair(&proto::files::data_dir().join("gui.json")) } else { Ok(vec![]) };
    // The toolbar is in the band (#33), framed as the OS frames it (`platform::band`).
    let main_app = platform::band::os().install(wide(App::new(spec())), theme::Spacing::phantom().toolbar);
    let mut app = main_app
        .standard_menus()
        .keep_running()
        .on_open_url(platform::open_url)
        .on_open_files(platform::open_files)
        .on_focus(on_focus)
        .on_reopen(on_reopen);
    let handle = app.handle();
    // Each value of `gui.json` read and kept by its own type, repaired above; the tests open it the same way.
    let settings::Stores { looks, saved, recent, prefs, settings_size, zoom } = settings::Stores::open(&settings::file::path(), headless);
    #[cfg(target_os = "macos")]
    if !headless {
        platform::menu_bar::install(handle.clone());
        platform::app_icon::appkit::install(looks.app_icons());
    }
    // The two windows, each with its own state, and the ways from one to the other (`windows`).
    #[cfg_attr(target_os = "macos", allow(unused_mut))]
    let mut spec = settings_spec();
    // Off macOS Settings opens at the size it was left at (AppKit keeps its frame on the Mac).
    #[cfg(not(target_os = "macos"))]
    {
        spec.size = settings_size.opening(SETTINGS_SIZE, SETTINGS_MIN);
    }
    // The window itself, once it's made: which screen it's on, for the color picker.
    let settings_native: Rc<RefCell<Option<rune::WindowHandle>>> = Rc::default();
    let native = settings_native.clone();
    let settings_app = wide(App::new(spec))
        .titlebar(ui::titlebar(ui::HEADER, 1.0))
        .on_close(settings_on_close)
        .on_focus(settings_on_focus)
        .on_placement(settings_placed)
        .on_window(move |window| {
            #[cfg(target_os = "macos")]
            platform::remember_frame(window, "Settings");
            *native.borrow_mut() = Some(window.clone());
        });
    // Linux: Settings' window is made the first time it opens, not hidden at launch. Wayland has
    // no hidden toplevel: Rune's hidden one is a toplevel without a buffer, which GNOME counts as
    // an open window (a second dot under the dock icon). Closing it destroys it there (Rune).
    #[cfg(not(target_os = "macos"))]
    let settings_app = settings_app.windowless();
    let settings_handle = settings_app.handle();
    let main_wake = handle.clone();
    let (to_main, main_inbox) = windows::link(move || main_wake.wake());
    let (settings_wake, settings_open) = (settings_handle.clone(), settings_handle.clone());
    let (to_settings, settings_inbox) = windows::link(move || settings_wake.wake());
    let settings_window = Window::new(move || settings_open.open(), move || settings_handle.close())
        .with_screen(move || Some(settings_native.borrow().as_ref()?.display()?.wide_color()));
    let looks = Rc::new(RefCell::new(looks));
    let zoom = Rc::new(RefCell::new(zoom));
    let (shared, shared_zoom) = (looks.clone(), zoom.clone());
    let settings_app = settings_app.init(move || {
        let icons = shared.borrow().app_icons();
        SettingsWindow::new(shared, saved, app_icon(icons), to_main, settings_inbox, settings_window)
            .with_size(settings_size)
            .with_zoom(shared_zoom)
    });
    let options = WindowOptions { visible: false, min_size: Some(SETTINGS_MIN), ..Default::default() };
    app.window(WindowSpec::from_app("settings", settings_app).options(options));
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
        // Headless runs keep the fake finder (nothing opens) and keep no recent folders.
        if rune::tooling::headless_run().is_none() {
            app.finder = Box::new(platform::SystemFinder::new(move || wake_for_disk.wake()));
            app.relauncher = Box::new(platform::SystemRelauncher);
            app.recent = recent;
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
