//! The UI driven like a person would, against `MemoryService` on Rune's virtual clock.

mod asleep;
mod backdrop;
mod band;
mod building;
mod chips;
mod choice;
mod closing_fields;
mod copying;
mod dialogs;
mod divider;
mod exits;
mod fields;
mod files;
mod floats;
mod folders;
mod generated;
mod ghost;
mod grounds;
mod highlight;
mod hover_tips;
mod icon_button;
mod joined_card;
mod jose_dialog;
mod jose_focus;
mod jose_icons;
mod jose_list;
mod jose_menu;
mod jose_palette;
mod jose_settings;
mod jose_sky;
mod kept;
mod layers;
mod lights;
// The menu bar is macOS's alone, its keys and names too.
mod in_front;
mod lengths;
#[cfg(target_os = "macos")]
mod menu_bar;
mod menu_hide;
mod menu_keys;
mod menus;
mod moving;
mod notice_actions;
mod notices;
mod page_cut;
mod palette;
mod palette_in_settings;
mod palette_places;
mod palette_preview;
mod palette_settings;
mod palette_triggers;
mod pane_motion;
mod pictures;
mod placing;
mod power_saving;
mod progress;
mod reach;
mod reload_columns;
mod reload_keys;
mod reload_lettering;
mod reload_motion;
mod reload_notices;
mod reload_opening;
mod reload_palette;
mod reload_plunge;
mod reload_scenery;
mod reload_settings;
mod reload_signs;
mod reload_title;
mod rename_in_place;
mod renaming;
mod resuming;
mod reveal_destination;
mod row_motion;
mod rows;
mod sentences;
mod settings;
mod shaded;
mod shaped;
mod signs;
mod skipping;
mod sliding;
mod space;
mod spare;
mod stars;
mod streaming;
mod surface_told;
mod surfaces;
mod tab;
mod text;
mod thieves_icons;
mod thieves_lists;
mod thieves_names;
mod thieves_palette;
mod thieves_panes;
mod thieves_primary;
mod thieves_text;
mod told;
mod tooltips;
mod undo;
mod undo_place;
mod warning_sign;
mod window;
mod wired;
mod zoom;

use std::path::Path;

use proto::{Action, Content, File, Priority, Status, TorrentCommand, TorrentId, TorrentInfo, Unavailable};
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use rune_kit::{SortDir, TableState};

use crate::commands::{InApp, OnTorrents};
use crate::model::settings::{AppIcon, SettingsWindow};
use crate::model::{Phantom, applying, details_torrent, reveal_target, selected_torrents, shown_torrent, sort};
use crate::platform::{open_files, open_link, open_torrent_files, open_url};
use crate::service::{DiskChange, MemoryService, Probe};
use crate::shortcuts;
use crate::windows::{self, Which, Window};
use crate::{on_key, poll, views};
use std::cell::RefCell;
use std::rc::Rc;

/// A way to leave something in a test: its name, and what does it.
type Route = (&'static str, fn(&mut Runtime<Phantom>));

const MAGNET: &str = "magnet:?xt=urn:btih:00000000000000000000000000000000000000aa&dn=Big+Buck+Bunny";
const FRAME: f64 = 1.0 / 60.0;
/// Reveal's name on this platform: Reveal in Finder on macOS, Show in Files elsewhere.
const REVEAL: &str = client::display::app::reveal();

/// How `paths::path` reads `path` on this system, before any cut: a volume by its name, the home folder as `~`.
pub(crate) fn reads(path: &str) -> String {
    crate::views::paths::shown(std::path::Path::new(path), crate::platform::tilde_home().as_deref(), &crate::platform::volumes()).text
}

/// `path`, written as Unix writes one, as the screen shows it: `C:\Films` for `/Films` on Windows.
pub(crate) fn written(path: &str) -> String {
    proto::platform::native(path).display().to_string()
}

/// A path the screen shows, with `/` between its parts on Windows too.
pub(crate) fn slashed(path: &str) -> String {
    if cfg!(windows) { path.replace('\\', "/") } else { path.to_owned() }
}

pub(crate) fn app(service: MemoryService) -> Runtime<Phantom> {
    app_in(service, true)
}

/// [`app`] in the Dark or the Light Appearance.
pub(crate) fn app_in(service: MemoryService, dark: bool) -> Runtime<Phantom> {
    let env = Env { system_dark: dark, scale: 2.0 };
    let mut rt = Runtime::new(Phantom::new(Box::new(service)), views::view, (960.0, 540.0), env);
    rt.poll = Some(poll);
    rt.on_key = Some(on_key);
    rt.set_tab_visits_controls(true); // as `main`'s `every_window`
    rt.frame(0.0);
    rt.frame(FRAME);
    rt
}

/// Which windows show and which is in front, as macOS keeps them: the app asks through its
/// [`Window`]s; a test closes, clicks and reopens them as a person would ([`Desk`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Showing {
    pub main: bool,
    pub settings: bool,
    /// The window keys go to; none while neither shows.
    pub front: Option<Which>,
}

/// Both windows (#257), each a runtime on Rune's virtual clock with its own state, linked as
/// `main` links them, and which of them shows.
pub(crate) struct Desk {
    pub main: Runtime<Phantom>,
    pub settings: Runtime<SettingsWindow>,
    pub shown: Rc<RefCell<Showing>>,
    /// The window each `on_focus` last heard was in front.
    focused: Option<Which>,
}

/// The app with both windows, the main one showing, against `service`.
pub(crate) fn desk(service: MemoryService) -> Desk {
    let shown = Rc::new(RefCell::new(Showing { main: true, settings: false, front: Some(Which::Main) }));
    let (to_main, main_inbox) = windows::link(|| {});
    let (to_settings, settings_inbox) = windows::link(|| {});
    let raise = |which: Which| {
        let shown = shown.clone();
        move || {
            let mut s = shown.borrow_mut();
            match which {
                Which::Main => s.main = true,
                Which::Settings => s.settings = true,
            }
            s.front = Some(which);
        }
    };
    let closing = shown.clone();
    let settings_window = Window::new(raise(Which::Settings), move || close(&mut closing.borrow_mut(), Which::Settings));
    let looks: Rc<RefCell<crate::style::theme::Looks>> = Rc::default();
    let zoom: Rc<RefCell<crate::model::zoom::Zooms>> = Rc::default();
    let env = Env { system_dark: true, scale: 2.0 };
    let main = Phantom {
        window: Window::new(raise(Which::Main), || {}),
        looks: looks.clone(),
        zoom: zoom.clone(),
        settings: to_settings,
        inbox: main_inbox,
        ..Phantom::new(Box::new(service))
    };
    let mut main = Runtime::new(main, views::view, (960.0, 540.0), env);
    main.poll = Some(poll);
    main.on_key = Some(on_key);
    let state =
        SettingsWindow::new(looks, Default::default(), AppIcon::default(), to_main, settings_inbox, settings_window).with_zoom(zoom);
    let mut settings = Runtime::new(state, views::settings::view, crate::SETTINGS_SIZE, env);
    settings.poll = Some(crate::settings_poll);
    settings.on_key = Some(crate::settings_on_key);
    // As `main`'s `every_window`.
    main.set_tab_visits_controls(true);
    settings.set_tab_visits_controls(true);
    let mut desk = Desk { main, settings, shown, focused: None };
    desk.frame(0.0);
    desk.frame(FRAME);
    desk
}

/// `which` goes: the window in front is the other one, if it shows.
fn close(shown: &mut Showing, which: Which) {
    match which {
        Which::Main => shown.main = false,
        Which::Settings => shown.settings = false,
    }
    if shown.front == Some(which) {
        shown.front = [Which::Main, Which::Settings].into_iter().find(|w| if *w == Which::Main { shown.main } else { shown.settings });
    }
}

impl Desk {
    /// A frame of each window, then what the windows asked of macOS: a window closed, another in
    /// front. Each is told whether it's in front first, as macOS tells it before the keys and
    /// clicks that went to it with the change.
    pub fn frame(&mut self, dt: f64) {
        self.tell_focus();
        self.main.frame(dt);
        self.settings.frame(dt);
        if self.main.shell_request.take() == Some(rune::Shell::Close) {
            close(&mut self.shown.borrow_mut(), Which::Main);
        }
        self.settings.shell_request.take();
        self.tell_focus();
    }

    /// Each window whose being in front changed hears it: the one that lost it first.
    pub fn tell_focus(&mut self) {
        let front = self.shown.borrow().front;
        if front != self.focused {
            for (which, now) in [(self.focused, false), (front, true)] {
                match which {
                    Some(Which::Main) => self.main.update(move |s, tx| crate::on_focus(s, now, tx)),
                    Some(Which::Settings) => self.settings.update(move |s, tx| crate::settings_on_focus(s, now, tx)),
                    None => {}
                }
            }
            self.focused = front;
        }
    }

    /// Frames until what one window posted the other has run, and every spring has landed. The
    /// springs are landed once, for the last frame: [`Runtime::settle_all`] also has that frame build
    /// and lay out its window anew, most of a test's time, while a frame on its own builds only what
    /// changed.
    pub fn settle(&mut self) {
        self.settle_after(3);
    }

    /// [`Self::settle`], with `frames` frames for messages to cross before the springs land.
    pub fn settle_after(&mut self, frames: u64) {
        pane_lands(|| {
            for _ in 0..frames {
                self.frame(FRAME);
            }
            self.main.settle_all();
            self.settings.settle_all();
            self.frame(FRAME);
        });
    }

    /// A frame of both windows, so the service takes what was done, then more until its stream has
    /// sent what that changed, as [`streamed`] does; the caller settles after.
    pub fn stream_in(&mut self, probe: &Probe) {
        self.frame(FRAME);
        frames_until_streamed(probe, || self.frame(FRAME));
    }

    /// Frames for `secs` of the app clock.
    pub fn wait(&mut self, secs: f64) {
        for _ in 0..(secs / FRAME) as usize {
            self.frame(FRAME);
        }
    }

    pub fn shown(&self) -> Showing {
        *self.shown.borrow()
    }

    /// A key, to the window in front; none shows, to nothing.
    pub fn key(&mut self, ev: KeyEvent) {
        match self.shown().front {
            Some(Which::Main) => self.main.key(ev),
            Some(Which::Settings) => self.settings.key(ev),
            None => {}
        }
    }

    /// A click on `which` brings it to the front, as on macOS.
    pub fn front(&mut self, which: Which) {
        let mut shown = self.shown.borrow_mut();
        assert!(if which == Which::Main { shown.main } else { shown.settings }, "{which:?} shows");
        shown.front = Some(which);
    }

    /// The window's close button: Rune runs the `on_close` `main` gives it, and it goes.
    pub fn close_button(&mut self, which: Which) {
        match which {
            Which::Main => {}
            Which::Settings => self.settings.update(crate::settings_on_close),
        }
        close(&mut self.shown.borrow_mut(), which);
    }

    /// The Dock icon clicked: the app's `on_reopen`.
    pub fn reopen(&mut self) {
        self.main.update(|s, tx| {
            crate::on_reopen(s, false, tx);
        });
    }
}

/// Two frames: handlers run during a frame, after that frame's `poll`, so the service's answer
/// to an action lands on the next one (as with the real service, only sooner).
fn settle<S: 'static>(rt: &mut Runtime<S>) {
    // Springs on layout land, and the details pane; the app clock moves only by the frames.
    pane_lands(|| {
        rt.frame(FRAME);
        rt.settle_all();
        rt.frame(FRAME);
    });
}

/// `frames`, in which the details pane is there, or gone, at once.
fn pane_lands(frames: impl FnOnce()) {
    crate::views::pane_motion::SETTLES.set(true);
    frames();
    crate::views::pane_motion::SETTLES.set(false);
}

fn tap<S: 'static>(rt: &mut Runtime<S>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element {key:?}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

/// What the open menu keyed `menu` draws, in order: a choice's label, `None` for a separator. `None`
/// when no such menu is open.
fn drawn_menu(rt: &Runtime<Phantom>, menu: &str) -> Option<Vec<Option<String>>> {
    let elements = rt.elements();
    let surface = elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some(&format!("{menu}-menu")))?;
    let inside = |e: &&rune::ElementInfo| !e.exiting && e.path.starts_with(&format!("{}/", surface.path));
    Some(
        elements
            .iter()
            .filter(inside)
            .filter_map(|e| match (e.role, e.key.as_deref()) {
                ("menuitem", _) => Some(e.label.clone()),
                (_, Some(key)) if key.starts_with("sep") => Some(None),
                _ => None,
            })
            .collect(),
    )
}

/// The rows the open menu `menu` draws itself, not its submenus': each label, and whether an icon
/// is drawn before it. Asserts that every label starts at the same x; `.1` says whether the menu has
/// a gutter, a column left of the labels for an icon or a ✓ (`ui::menu::gutter`).
fn menu_lines(rt: &Runtime<Phantom>, menu: &str) -> (Vec<(String, bool)>, bool) {
    let elements = rt.elements();
    let surface = elements
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(&format!("{menu}-menu")))
        .unwrap_or_else(|| panic!("no menu {menu:?} drawn"));
    let own = |e: &&rune::ElementInfo| {
        !e.exiting
            && e.role.starts_with("menuitem")
            && e.path.strip_prefix(&format!("{}/", surface.path)).is_some_and(|p| !p.contains("-sub-menu"))
    };
    let (mut lines, mut insets) = (Vec::new(), Vec::new());
    for row in elements.iter().filter(own) {
        let label = row.label.clone().unwrap_or_default();
        let under = |c: &&rune::ElementInfo| !c.exiting && c.path.starts_with(&format!("{}/", row.path));
        let text = elements.iter().filter(under).find(|c| c.text.as_deref() == Some(label.as_str())).expect("a row shows its label");
        insets.push(text.rect[0] - row.rect[0]);
        lines.push((label, elements.iter().filter(under).any(|c| c.key.as_deref() == Some("icon"))));
    }
    assert!(!lines.is_empty(), "{menu}: rows drawn");
    assert!(insets.iter().all(|i| (i - insets[0]).abs() < 0.5), "{menu}: every label at the same x: {lines:?} {insets:?}");
    // The kit's row padding is 12 pt; a gutter adds the icon's 14 and the 8 after it.
    (lines, insets[0] > 12.0 + 7.0)
}

/// Clicks the choice of the open menu `menu` whose label starts with `label`.
fn pick_choice(rt: &mut Runtime<Phantom>, menu: &str, label: &str) {
    pick_choice_then(rt, menu, label, settle);
}

/// [`pick_choice`], with `after` for the frames after scrolling to it and after the click: the
/// generated test's take no time on the app clock.
fn pick_choice_then(rt: &mut Runtime<Phantom>, menu: &str, label: &str, after: fn(&mut Runtime<Phantom>)) {
    let elements = rt.elements();
    let item = elements
        .iter()
        .find(|e| {
            !e.exiting
                && e.role.starts_with("menuitem")
                && e.path.contains(menu)
                && e.label.as_deref().is_some_and(|l| l.starts_with(label))
        })
        .unwrap_or_else(|| panic!("no choice {label:?} in {menu}: {:?}", drawn_menu(rt, menu)));
    // A menu that doesn't fit its window scrolls: scroll to the choice first.
    let key = item.key.clone().expect("a choice has a key");
    rt.update(|_, tx| tx.scroll_into_view(key));
    after(rt);
    let item = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.role.starts_with("menuitem") && e.label.as_deref().is_some_and(|l| l.starts_with(label)))
        .unwrap();
    let (x, y) = (item.rect[0] + item.rect[2] / 2.0, item.rect[1] + item.rect[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    after(rt);
}

/// Frames until the fake's stream has sent what changed so far, then [`settle`]: it sends at most
/// one snapshot per [`proto::SNAPSHOTS_EVERY`], as the real service's does, so a change within that
/// of its last waits for it.
pub(crate) fn streamed<S: 'static>(rt: &mut Runtime<S>, probe: &Probe) {
    frames_until_streamed(probe, || {
        rt.frame(FRAME);
    });
    settle(rt);
}

/// Calls `frame`, advancing the app clock a frame, until the fake's stream has sent what changed
/// before.
fn frames_until_streamed(probe: &Probe, mut frame: impl FnMut()) {
    let before = probe.streamed();
    let most = (proto::SNAPSHOTS_EVERY.as_secs_f64() / FRAME).ceil() as usize + 1;
    for _ in 0..most {
        if !probe.holding() || probe.streamed() > before {
            return;
        }
        frame();
    }
    if !probe.holding() || probe.streamed() > before {
        return;
    }
    panic!("the stream sent nothing in {most} frames, holding a change back");
}

fn wait<S: 'static>(rt: &mut Runtime<S>, secs: f64) {
    for _ in 0..(secs / FRAME) as usize {
        rt.frame(FRAME);
    }
}

/// What `key`'s button draws is another thing soon after the pointer comes, before any tooltip's wait is over, and what it was
/// once it's been pressed, dragged off in that time and let go.
fn hears_the_pointer_at_once(rt: &mut Runtime<Phantom>, key: &str) {
    let drawn = |rt: &mut Runtime<Phantom>| rt.capture_subtree_pixels(key).expect("it draws on the CPU").rgba().to_vec();
    let (rest, (x, y)) = (drawn(rt), rt.find(key).expect("the button"));
    rt.pointer_move(x, y);
    wait(rt, 0.3);
    assert!(drawn(rt) != rest, "{key}: hovered");
    rt.pointer_down(x, y);
    rt.frame(FRAME);
    rt.pointer_move(2.0, 2.0);
    rt.pointer_up(2.0, 2.0);
    wait(rt, 2.0);
    assert!(drawn(rt) == rest, "{key}: at rest again");
}

pub(crate) fn torrent(id: TorrentId, name: &str) -> TorrentInfo {
    TorrentInfo {
        id,
        info_hash: format!("{id:040x}"),
        name: Some(name.into()),
        status: Status::Downloading,
        content: Some(Content { size_bytes: 1 << 30, full_size_bytes: 1 << 30, progress_bytes: Some(0) }),
        uploaded_bytes: 0,
        download_bytes_per_sec: 1 << 20,
        upload_bytes_per_sec: 0,
        live_peers: 3,
        original_name: None,
        trackers: Vec::new(),
        location: None,
        actions: proto::Actions::default(),
    }
}

const MIB: u64 = 1 << 20;

/// Torrent 0 ("a", one file) and torrent 1 ("Album", three files of 100, 200 and 300 MiB).
fn with_an_album() -> MemoryService {
    let file = |index, path: &str, mib: u64| File {
        original: None,
        index,
        path: path.into(),
        size_bytes: mib * MIB,
        progress_bytes: Some(0),
        priority: Priority::Normal,
        missing: false,
        mismatched: false,
        on_disk: false,
        too_big: None,
    };
    MemoryService::new()
        .with_torrents(vec![torrent(0, "a"), torrent(1, "Album")])
        .with_files(1, vec![file(0, "01 Intro.flac", 100), file(1, "02 Song.flac", 200), file(2, "Cover/front.jpg", 300)])
}

fn shift(key: Key) -> KeyEvent {
    KeyEvent { key, mods: Mods { shift: true, ..Default::default() } }
}

fn files(rt: &Runtime<Phantom>) -> Vec<(String, Priority)> {
    let details = rt.state.pane.details.as_ref().expect("details");
    details.files.iter().map(|f| (f.path.to_string_lossy().into_owned(), f.priority)).collect()
}

fn find_torrent(rt: &Runtime<Phantom>, id: TorrentId) -> &TorrentInfo {
    rt.state.torrents.iter().find(|t| t.id == id).unwrap()
}

/// A button can be pressed: rune-kit takes a disabled one out of the focus order.
fn enabled(rt: &Runtime<Phantom>, key: &str) -> bool {
    let elements = rt.elements();
    let button = elements.iter().position(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key:?}"));
    elements.iter().any(|e| e.parent == Some(button) && e.focusable)
}

/// Row `id`'s toggle, the part that takes its press.
fn toggle_of(rt: &Runtime<Phantom>, id: TorrentId) -> Option<rune::ElementInfo> {
    let inside = format!("/toggle-button-{id}/");
    rt.elements().into_iter().find(|e| !e.exiting && e.test_id.as_deref() == Some(crate::ui::wiring::WIRED) && e.path.contains(&inside))
}

/// What row `id`'s toggle says it does: "Pause" or "Resume"; `None` where it has none.
fn toggle(rt: &Runtime<Phantom>, id: TorrentId) -> Option<String> {
    toggle_of(rt, id).and_then(|e| e.label)
}

/// The element keyed `key` is drawn where a click would reach it, not scrolled out of the list. What's
/// drawn over it but inert, as a refusal's note is, takes no click from it.
fn on_screen<S: 'static>(rt: &Runtime<S>, key: &str) -> bool {
    let Some((x, y)) = rt.find(key) else { return false };
    // What holds a sheet's popups is as large as the window, and takes no pointer.
    let mut picked = rt.elements_at(x, y).into_iter().filter(|picked| !picked.path().ends_with("-hung")).peekable();
    if picked.peek().is_some_and(|picked| picked.path().contains(key)) {
        return true;
    }
    let elements = rt.elements();
    let inert = |path: &str| elements.iter().any(|e| e.inert && e.path == path);
    picked.find(|picked| !inert(picked.path())).is_some_and(|picked| picked.path().contains(key))
}

/// Whether the pointer at `(x, y)` is on torrent `id`'s row.
fn pointed(rt: &Runtime<Phantom>, id: TorrentId, (x, y): (f32, f32)) -> bool {
    let row = format!("/table/viewport/rows/{id}");
    rt.elements_at(x, y).iter().any(|over| over.path().split_once(&row).is_some_and(|(_, rest)| rest.is_empty() || rest.starts_with('/')))
}

/// What the status bar's error notices say, one at a time, oldest first: the short line, then what
/// its view adds.
fn listed(rt: &mut Runtime<Phantom>) -> Vec<Vec<String>> {
    generated::error_lines(rt)
}

fn notice(rt: &Runtime<Phantom>) -> Option<&str> {
    rt.state.bar.newest().map(|n| n.short.as_str())
}

/// Presses the shortcut's first key, as the table has it.
fn shortcut(rt: &mut Runtime<Phantom>, command: impl Into<crate::commands::Command>) {
    rt.key(shortcuts::keys(command)[0].event());
    settle(rt);
}

/// Clicks file row `row`'s priority in the pane.
fn click_priority(rt: &mut Runtime<Phantom>, row: usize) {
    tap(rt, &format!("files/viewport/rows/{row}/priority"));
}

/// Right-clicks torrent `id`'s row.
fn right_click_row(rt: &mut Runtime<Phantom>, id: TorrentId) {
    let (x, y) = rt.find(&format!("{id}/name")).unwrap_or_else(|| panic!("no row {id}"));
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(rt);
}

/// What torrent `id`'s row menu offers, then closed again.
fn row_menu(rt: &mut Runtime<Phantom>, id: TorrentId) -> Vec<String> {
    right_click_row(rt, id);
    let menu = drawn_menu(rt, "row-menu").expect("a row menu").into_iter().flatten().collect();
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    settle(rt);
    menu
}

/// Picks the item starting with `label` from torrent `id`'s row menu.
/// Sends Replace for torrent `id`, as nothing in the menus does: the clash dialog and Resume's ask are
/// its ways in.
fn send_replace(rt: &mut Runtime<Phantom>, id: TorrentId) {
    crate::model::command(&mut *rt.state.service, &[id], TorrentCommand::Replace { keep: Default::default(), asked: None });
}

/// Picks `item` of Copy ▸ in torrent `id`'s row menu.
fn row_copy(rt: &mut Runtime<Phantom>, id: TorrentId, item: &str) {
    right_click_row(rt, id);
    pick_choice(rt, "row-menu", "Copy");
    pick_choice(rt, "row-menu", item);
}

fn row_pick(rt: &mut Runtime<Phantom>, id: TorrentId, label: &str) {
    right_click_row(rt, id);
    pick_choice(rt, "row-menu", label);
}

#[test]
fn a_submitted_magnet_fetches_info_then_downloads() {
    let mut rt = app(MemoryService::new());
    tap(&mut rt, "magnet-field");
    rt.paste(MAGNET);
    rt.key(KeyEvent { key: Key::Enter, mods: Default::default() });
    settle(&mut rt);

    assert_eq!(rt.state.magnet.text, "", "the field empties once the add succeeded");
    assert_eq!(rt.state.torrents.len(), 1);
    let t = &rt.state.torrents[0];
    assert_eq!(t.status, Status::FetchingInfo);
    assert_eq!(t.name.as_deref(), Some("Big Buck Bunny"), "named from the magnet's dn=");
    assert_eq!(notice(&rt), Some("Added the torrent"));
    let id = t.id;

    wait(&mut rt, 3.0);
    let t = &rt.state.torrents[0];
    assert_eq!(t.id, id, "the same torrent, once its info arrived");
    assert_eq!(t.status, Status::Downloading);
    assert!(t.content.unwrap().progress_bytes > Some(0), "and it's downloading");
}

#[test]
fn pasting_with_no_field_focused_adds_the_magnet() {
    let mut rt = app(MemoryService::new());
    rt.paste(MAGNET);
    settle(&mut rt);
    assert_eq!(rt.state.torrents.len(), 1);
}

/// Judged as the link field judges it, before the service: the same words.
#[test]
fn something_that_is_not_a_link_shows_an_error() {
    let mut rt = app(MemoryService::new());
    rt.paste("hello");
    settle(&mut rt);
    assert_eq!(
        listed(&mut rt),
        vec![["Couldn't add the torrent", "hello", "Not a magnet link, a .torrent URL or an info hash"]],
        "an error notice in the status bar"
    );
    assert!(rt.state.torrents.is_empty());
}

/// A bare info hash is added as the magnet link of it.
#[test]
fn a_pasted_info_hash_is_added() {
    let mut rt = app(MemoryService::new());
    rt.paste("00000000000000000000000000000000000000ab");
    settle(&mut rt);
    assert_eq!(rt.state.torrents.iter().map(|t| t.info_hash.as_str()).collect::<Vec<_>>(), ["00000000000000000000000000000000000000ab"]);
}

#[test]
fn adding_a_magnet_already_in_the_list_selects_that_torrent() {
    let torrents: Vec<_> = (0..30).map(|id| torrent(id, &format!("t{id}"))).collect();
    let hash = torrents[29].info_hash.clone();
    let mut rt = app(MemoryService::new().with_torrents(torrents));
    tap(&mut rt, "rows/0");
    assert!(!on_screen(&rt, "rows/29"), "the last row starts out of view");

    rt.paste(format!("magnet:?xt=urn:btih:{hash}&dn=Another+name"));
    settle(&mut rt);
    wait(&mut rt, 1.0);
    assert_eq!(rt.state.torrents.len(), 30, "no second row");
    assert_eq!(notice(&rt), Some("Already in the list"));
    assert_eq!(selected_torrents(&rt.state.table), [29], "the existing row is selected instead");
    assert!(on_screen(&rt, "rows/29"), "and scrolled into view");
}

#[test]
fn pause_and_resume_act_on_the_toggled_row_only() {
    let mut rt = app(MemoryService::new().with_torrents(vec![torrent(0, "a"), torrent(1, "b")]));
    tap(&mut rt, "rows/1/toggle");
    let status = |rt: &Runtime<Phantom>, id| rt.state.torrents.iter().find(|t| t.id == id).unwrap().status.clone();
    assert_eq!(status(&rt, 1), Status::Paused);
    assert_eq!(status(&rt, 0), Status::Downloading, "the other row is untouched");

    tap(&mut rt, "rows/1/toggle");
    assert_eq!(status(&rt, 1), Status::Downloading);
}

#[test]
fn a_torrent_paused_while_fetching_info_lands_paused_and_resumes() {
    let mut rt = app(MemoryService::new());
    rt.paste(MAGNET);
    settle(&mut rt);
    let id = rt.state.torrents[0].id;
    tap(&mut rt, &format!("rows/{id}/toggle"));
    assert_eq!(rt.state.torrents[0].status, Status::FetchingInfo, "still fetching");
    assert!(rt.state.torrents[0].actions.does(Action::Resume));

    wait(&mut rt, 3.0);
    assert_eq!(rt.state.torrents[0].status, Status::Paused, "its info arrived, and it didn't download");
    assert_eq!(rt.state.torrents[0].content.unwrap().progress_bytes, Some(0));
    tap(&mut rt, &format!("rows/{id}/toggle"));
    assert_eq!(rt.state.torrents[0].status, Status::Downloading);
}

#[test]
fn a_complete_torrent_paused_is_done() {
    let mut seeding = torrent(0, "a");
    seeding.status = Status::Seeding;
    seeding.content = seeding.content.map(|c| Content { progress_bytes: Some(c.size_bytes), ..c });
    let mut rt = app(MemoryService::new().with_torrents(vec![seeding]));
    tap(&mut rt, "rows/0/toggle");
    assert_eq!(rt.state.torrents[0].status, Status::Done { reached: None });
}

#[test]
fn backspace_removes_the_selection_at_once_and_keeps_its_files() {
    let service = MemoryService::new().with_torrents(vec![torrent(0, "a"), torrent(1, "b")]);
    let probe = service.probe();
    let mut rt = app(service);
    tap(&mut rt, "rows/0");
    shortcut(&mut rt, OnTorrents::Remove);
    assert_eq!(probe.commands(), [(vec![0], TorrentCommand::Remove)], "a Remove, not a Delete, and nothing asked");
    let names: Vec<_> = rt.state.torrents.iter().map(|t| t.name.clone().unwrap()).collect();
    assert_eq!(names, ["b"]);
    assert_eq!(rt.state.table.selected_len(), 0, "the selection goes with the row");
}

#[test]
fn remove_on_a_torrent_fetching_info_stops_it() {
    let mut rt = app(MemoryService::new().info_after(f64::INFINITY));
    rt.paste(MAGNET);
    settle(&mut rt);
    wait(&mut rt, 5.0);
    assert_eq!(rt.state.torrents[0].status, Status::FetchingInfo, "still fetching");
    let id = rt.state.torrents[0].id;

    tap(&mut rt, &format!("rows/{id}"));
    shortcut(&mut rt, OnTorrents::Remove);
    assert!(rt.state.torrents.is_empty(), "stopped and removed at once");
}

#[test]
fn an_action_applies_to_the_selected_torrents_the_service_lists_it_for() {
    let mut running = torrent(0, "a");
    running.actions =
        proto::Actions::new(|a| if a == Action::Pause { proto::Answer::Does } else { proto::Actions::default().get(a).clone() });
    let mut fetching = torrent(1, "b");
    fetching.actions = proto::Actions::new(|a| match a {
        Action::Remove | Action::Delete => proto::Answer::Does,
        a => proto::Actions::default().get(a).clone(),
    });
    let torrents = [running, fetching];
    let mut table = TableState::new().multi_select(true);
    table.select("1");
    assert_eq!(applying(&torrents, &selected_torrents(&table), Action::Pause), [] as [TorrentId; 0]);
    table.select("0");
    assert_eq!(applying(&torrents, &selected_torrents(&table), Action::Pause), [0]);
}

#[test]
fn sorting_by_size_puts_the_biggest_first_when_descending() {
    let mut torrents = vec![torrent(0, "small"), torrent(1, "big")];
    torrents[1].content.as_mut().unwrap().size_bytes *= 4;
    sort(&mut torrents, "size", SortDir::Descending);
    assert_eq!(torrents[0].name.as_deref(), Some("big"));
}

#[test]
fn a_magnet_link_opened_from_outside_is_added() {
    let mut rt = app(MemoryService::new());
    rt.update(|s, tx| open_url(s, MAGNET, tx));
    settle(&mut rt);
    assert_eq!(rt.state.torrents.len(), 1);
}

/// A magnet in a Linux launch's arguments (`Exec=… %u`, `phantom-gui 'magnet:?…'`) is written for
/// Rune (`launch_args`) and reaches the same `open_url` as the Mac's link event, which adds it.
#[cfg(target_os = "linux")]
#[test]
fn a_magnet_in_a_launchs_arguments_is_added_as_a_link_event_is() {
    use crate::platform::launch_args::for_rune;
    let args = for_rune(&[MAGNET.into()], std::path::Path::new("/")).expect("a magnet is rewritten");
    let delivered = args[0].to_str().unwrap().to_owned();
    assert_ne!(delivered, MAGNET, "Rune only takes `scheme://…`");
    let mut rt = app(MemoryService::new());
    rt.update(move |s, tx| open_url(s, &delivered, tx));
    settle(&mut rt);
    assert_eq!(rt.state.torrents.len(), 1);
}

#[test]
fn other_links_opened_from_outside_are_refused() {
    let mut rt = app(MemoryService::new());
    rt.update(|s, tx| open_url(s, "file:///etc/passwd", tx));
    settle(&mut rt);
    settle(&mut rt);
    let lines = ["Couldn't add the torrent", "file:///etc/passwd", "Phantom only opens magnet links"];
    assert_eq!(listed(&mut rt), vec![lines]);
    assert!(rt.state.torrents.is_empty(), "nothing added");
    assert!(open_link("https://example.com/a.torrent").is_err(), "only magnets");
}

/// A fresh directory for files opened from outside, removed when dropped.
struct Dir(std::path::PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("phantom-gui-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }

    fn file(&self, name: &str) -> std::path::PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, b"d4:infode").unwrap();
        path
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Opens `paths` as Finder hands them over, and returns how many torrents are listed after.
fn open_from_finder(rt: &mut Runtime<Phantom>, paths: &[std::path::PathBuf]) -> usize {
    let paths = paths.to_vec();
    rt.update(move |s, tx| open_files(s, &paths, tx));
    settle(rt);
    rt.state.torrents.len()
}

#[test]
fn torrent_files_opened_from_outside_are_added() {
    let dir = Dir::new("open");
    let opened = open_torrent_files(&[dir.file("a.torrent"), dir.file("B.TORRENT")]);
    assert_eq!(opened.adds.len(), 2);
    assert!(opened.refused.is_empty());
    let mut rt = app(MemoryService::new());
    assert_eq!(open_from_finder(&mut rt, &[dir.file("a.torrent"), dir.file("B.TORRENT")]), 2);
}

#[test]
fn other_files_opened_from_outside_are_refused() {
    let dir = Dir::new("refuse");
    let folder = dir.0.join("folder.torrent");
    std::fs::create_dir(&folder).unwrap();
    for (path, why) in [
        (dir.file("notes.txt"), "Phantom only opens .torrent files"),
        (dir.file("torrent"), "Phantom only opens .torrent files"),
        (folder, "Phantom only opens .torrent files"),
        (dir.0.join("gone.torrent"), "It isn't on disk"),
    ] {
        let mut rt = app(MemoryService::new());
        assert_eq!(open_from_finder(&mut rt, std::slice::from_ref(&path)), 0, "nothing added for {path:?}");
        let name = path.file_name().unwrap().to_string_lossy();
        assert_eq!(listed(&mut rt), vec![["Couldn't add the torrent", &*name, why]]);
    }
}

#[test]
fn of_several_files_opened_together_the_torrents_are_added_and_the_rest_counted() {
    let dir = Dir::new("several");
    let (txt, gone) = (dir.file("a.txt"), dir.0.join("gone.torrent"));
    let opened = open_torrent_files(&[txt.clone(), dir.file("b.torrent"), gone.clone()]);
    assert_eq!(opened.refused.len(), 2);
    let mut rt = app(MemoryService::new());
    assert_eq!(open_from_finder(&mut rt, &[txt, dir.file("b.torrent"), gone]), 1);
    assert_eq!(listed(&mut rt).len(), 1, "one entry for the batch");
    assert_eq!(listed(&mut rt)[0][0], "Couldn't add 2 of 3");
}

#[test]
fn selecting_a_torrent_shows_its_files() {
    let mut rt = app(with_an_album());
    assert!(rt.find("details").is_none(), "no pane without a selection");
    tap(&mut rt, "rows/1");
    settle(&mut rt);
    assert!(on_screen(&rt, "details"));
    assert_eq!(
        files(&rt),
        [
            ("01 Intro.flac".into(), Priority::Normal),
            ("02 Song.flac".into(), Priority::Normal),
            ("Cover/front.jpg".into(), Priority::Normal),
        ]
    );
    assert!(on_screen(&rt, "files/viewport/rows/2"), "each file is a row");
    assert!(row_menu(&mut rt, 1).contains(&REVEAL.to_owned()));
}

#[test]
fn a_file_set_off_drops_out_of_the_size() {
    let mut rt = app(with_an_album());
    tap(&mut rt, "rows/1");
    settle(&mut rt);
    click_priority(&mut rt, 2);
    settle(&mut rt);

    assert_eq!(files(&rt)[2], ("Cover/front.jpg".into(), Priority::Off));
    let t = find_torrent(&rt, 1);
    assert_eq!(
        (t.content.unwrap().size_bytes, t.content.unwrap().full_size_bytes),
        (300 * MIB, 600 * MIB),
        "Size leaves it out, Full size doesn't"
    );

    click_priority(&mut rt, 2);
    settle(&mut rt);
    assert_eq!(files(&rt)[2].1, Priority::Normal);
    assert_eq!(find_torrent(&rt, 1).content.unwrap().size_bytes, 600 * MIB);
}

#[test]
fn several_selected_files_change_priority_together() {
    let mut rt = app(with_an_album());
    tap(&mut rt, "rows/1");
    settle(&mut rt);
    tap(&mut rt, "files/viewport/rows/0");
    rt.key(shift(Key::Down));
    settle(&mut rt);
    // The first of the two selected: both take its next priority.
    click_priority(&mut rt, 0);
    settle(&mut rt);
    let priorities: Vec<_> = files(&rt).into_iter().map(|(_, p)| p).collect();
    assert_eq!(priorities, [Priority::Off, Priority::Off, Priority::Normal]);
    assert_eq!(find_torrent(&rt, 1).content.unwrap().size_bytes, 300 * MIB);
}

#[test]
fn every_file_off_finishes_the_torrent() {
    let mut rt = app(with_an_album());
    tap(&mut rt, "rows/1");
    settle(&mut rt);
    tap(&mut rt, "files/viewport/rows/0");
    rt.key(KeyEvent { key: Key::Command('a'), mods: Mods { cmd: true, ..Default::default() } });
    click_priority(&mut rt, 0);
    settle(&mut rt);
    assert_eq!(notice(&rt), None, "no refusal");
    assert!(files(&rt).iter().all(|(_, p)| *p == Priority::Off));
    let t = find_torrent(&rt, 1);
    assert_eq!((t.content.unwrap().size_bytes, t.content.unwrap().full_size_bytes), (0, 600 * MIB));
    assert_eq!(t.status, Status::Seeding, "nothing left to get");
    assert_eq!(t.content.unwrap().progress(), Some(1.0));

    click_priority(&mut rt, 0);
    settle(&mut rt);
    assert_eq!(find_torrent(&rt, 1).status, Status::Downloading, "Normal files have more to get");
}

#[test]
fn the_pane_shows_only_while_exactly_one_torrent_is_selected() {
    let mut rt = app(with_an_album());
    tap(&mut rt, "rows/0");
    assert!(on_screen(&rt, "details"));
    rt.key(shift(Key::Down));
    settle(&mut rt);
    assert_eq!(rt.state.table.selected_len(), 2);
    assert!(rt.find("details").is_none(), "two torrents have no one pane");
    assert!(rt.state.pane.watching.is_empty(), "and the service stops sending details");

    rt.key(KeyEvent { key: Key::Up, mods: Mods::default() });
    settle(&mut rt);
    assert!(on_screen(&rt, "details"), "one again");
    shortcut(&mut rt, OnTorrents::Remove);
    assert!(rt.find("details").is_none(), "the removed torrent's pane goes with it");
}

#[test]
fn switching_torrents_with_the_arrows_shows_one_whole_torrent_every_frame() {
    let mut rt = app(with_an_album());
    tap(&mut rt, "rows/0");
    settle(&mut rt);
    rt.key(KeyEvent { key: Key::Down, mods: Mods::default() });
    let mut shown = Vec::new();
    for _ in 0..4 {
        rt.frame(FRAME);
        // Not the new name over no files while its details are on the way: the last torrent,
        // until the new one's details arrive.
        let name = texts(&rt, "details-name").concat();
        let first_file = texts(&rt, "files/viewport/rows/0").into_iter().next().expect("a file");
        assert!(matches!((&*name, &*first_file), ("a", "a") | ("Album", "01 Intro.flac")), "{name} with {first_file}");
        shown.push(name);
    }
    shown.dedup();
    assert_eq!(shown.last().map(String::as_str), Some("Album"), "the new torrent, once its details are in");
}

/// An album with info, and a magnet that's still fetching its info (and never gets it here).
/// Returns the fetching torrent's id.
fn with_an_album_and_a_magnet_fetching() -> (Runtime<Phantom>, proto::TorrentId) {
    let mut rt = app(with_an_album().info_after(f64::INFINITY));
    rt.paste(MAGNET);
    settle(&mut rt);
    let fetching = rt.state.torrents.iter().find(|t| t.status == Status::FetchingInfo).expect("a torrent fetching info").id;
    (rt, fetching)
}

/// What the pane draws now: the name, and whether it has files or says there are none yet.
fn pane_now(rt: &Runtime<Phantom>) -> (String, bool, bool) {
    (texts(rt, "details-name").concat(), on_screen(rt, "no-files"), rt.find("files/viewport/rows/0").is_some())
}

/// #340: a torrent fetching info has no details to wait for, so a switch to it shows it at once,
/// not the torrent before it until its info comes (which can be never).
#[test]
fn switching_to_a_torrent_fetching_info_shows_it_at_once() {
    let (mut rt, fetching) = with_an_album_and_a_magnet_fetching();
    let name = rt.state.torrents.iter().find(|t| t.id == fetching).and_then(|t| t.name.clone()).unwrap_or_default();
    tap(&mut rt, "rows/1");
    settle(&mut rt);
    assert_eq!(pane_now(&rt), ("Album".to_owned(), false, true), "the album's files are shown");

    tap(&mut rt, &format!("rows/{fetching}"));
    rt.frame(FRAME);
    let (shown, no_files, has_files) = pane_now(&rt);
    assert_eq!((no_files, has_files), (true, false), "the empty state on the next frame");
    assert_ne!(shown, "Album", "not the previous torrent");
    assert!(shown.contains(&name) || name.is_empty(), "{shown} is the fetching torrent");
    assert_eq!(rt.state.pane.watching, [fetching], "only it is watched");
}

/// The header says why there are no files (not on disk until its info arrives); the Files tab says
/// only that there are none, so the reason isn't told twice.
#[test]
fn a_torrent_fetching_info_gives_its_reason_once() {
    let (mut rt, fetching) = with_an_album_and_a_magnet_fetching();
    tap(&mut rt, &format!("rows/{fetching}"));
    settle(&mut rt);
    assert_eq!(texts(&rt, "no-files"), ["No files yet"]);
    assert_eq!(texts(&rt, "details-location"), ["Not on disk until its info arrives"]);
}

/// The one-line header's dot stands between the size and where it is: with no size yet there's none.
#[test]
fn a_one_line_header_has_its_dot_only_after_a_size() {
    for style in [&crate::style::phantom::PHANTOM as &'static dyn crate::style::AppStyle, &crate::style::thieves::THIEVES] {
        let (mut rt, fetching) = with_an_album_and_a_magnet_fetching();
        progress::in_style(&mut rt, style);
        for size in [(640.0, 320.0), (960.0, 320.0)] {
            rt.set_viewport(size, 2.0);
            for (id, dots) in [(1, 1), (fetching, 0)] {
                tap(&mut rt, &format!("rows/{id}"));
                settle(&mut rt);
                let said = texts(&rt, "details-header");
                assert_eq!(said.iter().filter(|t| *t == "·").count(), dots, "{}, {size:?}: {said:?}", style.id());
            }
        }
    }
}

#[test]
fn switching_from_a_torrent_fetching_info_to_one_with_info_shows_it_whole() {
    let (mut rt, fetching) = with_an_album_and_a_magnet_fetching();
    tap(&mut rt, &format!("rows/{fetching}"));
    settle(&mut rt);
    assert!(on_screen(&rt, "no-files"));

    tap(&mut rt, "rows/1");
    for _ in 0..4 {
        rt.frame(FRAME);
        let (name, no_files, has_files) = pane_now(&rt);
        // Never the fetching torrent's empty state under the album's name, nor the reverse.
        assert!(matches!((&*name, no_files, has_files), ("Album", false, true)) || no_files && !has_files, "{name} {no_files} {has_files}");
    }
    settle(&mut rt);
    assert_eq!(pane_now(&rt), ("Album".to_owned(), false, true));
}

#[test]
fn switching_between_torrents_with_info_still_lands_whole_after_one_fetching_info_was_shown() {
    let (mut rt, fetching) = with_an_album_and_a_magnet_fetching();
    tap(&mut rt, "rows/0");
    settle(&mut rt);
    tap(&mut rt, &format!("rows/{fetching}"));
    settle(&mut rt);
    tap(&mut rt, "rows/1");
    settle(&mut rt);
    tap(&mut rt, "rows/0");
    for _ in 0..4 {
        rt.frame(FRAME);
        let name = texts(&rt, "details-name").concat();
        let first = texts(&rt, "files/viewport/rows/0").into_iter().next().expect("a file");
        assert!(matches!((&*name, &*first), ("Album", "01 Intro.flac") | ("a", "a")), "{name} with {first}");
    }
}

#[test]
fn reveal_shows_the_file_of_a_single_file_torrent_and_the_folder_of_others() {
    let mut rt = app(with_an_album());
    let target = |rt: &Runtime<Phantom>| {
        let torrent = details_torrent(&rt.state.table, &rt.state.torrents).unwrap();
        reveal_target(torrent).map(Path::to_owned)
    };
    tap(&mut rt, "rows/0");
    settle(&mut rt);
    assert!(target(&rt).unwrap().ends_with("Downloads/a"), "the file itself");
    tap(&mut rt, "rows/1");
    settle(&mut rt);
    let folder = target(&rt).unwrap();
    assert!(folder.ends_with("Downloads/Album"), "the folder: {folder:?}");
    assert!(!folder.ends_with("01 Intro.flac"));
}

/// The row menu's Open and Reveal, and their shortcuts and Return, rest on the disk when the menu
/// opens or the key is pressed (#307): Open on the torrent's location; Reveal on that or, with it
/// gone, on its destination, which it then opens (`tests::reveal_destination`).
#[test]
fn the_row_menu_and_keys_open_and_reveal_only_a_location_on_disk_now() {
    use crate::platform::Show;
    let mut rt = app(with_an_album());
    let shown = finder(&mut rt);
    let location = rt.state.torrents.iter().find(|t| t.id == 1).and_then(reveal_target).map(Path::to_owned).expect("a location");
    let has = |menu: &[String]| (menu.contains(&"Open".to_owned()), menu.contains(&REVEAL.to_owned()));
    assert_eq!(has(&row_menu(&mut rt, 1)), (true, true), "there");

    // The location gone: Open goes, Reveal stays and opens the destination.
    let destination = location.parent().expect("a destination").to_owned();
    shown.lose(&location);
    assert_eq!(has(&row_menu(&mut rt, 1)), (false, true), "location gone");
    shortcut(&mut rt, OnTorrents::Reveal);
    assert_eq!(shown.all(), [(destination.clone(), Show::Open)], "Reveal opens the destination");

    // The destination gone too: neither.
    shown.lose(&destination);
    assert_eq!(has(&row_menu(&mut rt, 1)), (false, false), "gone");
    assert!(row_menu(&mut rt, 1).contains(&"Copy".to_owned()), "the rest stays");
    shortcut(&mut rt, OnTorrents::Open);
    shortcut(&mut rt, OnTorrents::Reveal);
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    settle(&mut rt);
    assert_eq!(shown.all().len(), 1, "nothing more for a location and destination that are gone");

    shown.restore(&location);
    shown.restore(&destination);
    assert_eq!(has(&row_menu(&mut rt, 1)), (true, true), "back");
    shortcut(&mut rt, OnTorrents::Open);
    assert_eq!(shown.all()[1..], [(location, Show::Open)]);
}

/// Return and a double-click are direct requests: on a row whose location is gone they say so, as
/// the failed Open does (the path and why in the list, only fixed words in the line); ⌘O stays
/// silent, and ⇧⌘O opens the destination, also silently (#312).
#[test]
fn return_and_a_double_click_on_a_row_whose_location_is_gone_say_so_and_the_command_keys_do_not() {
    use crate::platform::Show;
    let mut rt = app(with_an_album());
    let shown = finder(&mut rt);
    let location = rt.state.torrents.iter().find(|t| t.id == 1).and_then(reveal_target).map(Path::to_owned).expect("a location");
    let path = location.display().to_string();
    tap(&mut rt, "rows/1");
    settle(&mut rt);
    shown.lose(&location);
    let destination = location.parent().expect("a destination").to_owned();

    shortcut(&mut rt, OnTorrents::Open);
    settle(&mut rt);
    assert_eq!(shown.all(), [], "⌘O opens nothing");
    shortcut(&mut rt, OnTorrents::Reveal);
    settle(&mut rt);
    assert_eq!(shown.all(), [(destination, Show::Open)], "⇧⌘O opens the destination");
    assert_eq!(notice(&rt), None, "⌘O and ⇧⌘O say nothing");

    let enter = shortcuts::keys(OnTorrents::Open)[1].event();
    rt.key(enter.clone());
    settle(&mut rt);
    assert_eq!(notice(&rt), Some("Can't open the file"));
    let lines = listed(&mut rt);
    assert_eq!(lines.len(), 1, "Return: {lines:?}");
    assert!(lines[0].iter().any(|l| l.contains(&path)), "the path is in the list: {lines:?}");
    assert!(lines[0].iter().any(|l| l.contains("It isn't on disk")), "and why: {lines:?}");
    rt.update(|s, _| s.bar.dismiss_all());

    let (x, y) = rt.find("rows/1/name").expect("row 1");
    for _ in 0..2 {
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
    }
    settle(&mut rt);
    assert_eq!(notice(&rt), Some("Can't open the file"), "a double-click");
    let lines = listed(&mut rt);
    assert!(lines[0].iter().any(|l| l.contains(&path)), "the path is in the list: {lines:?}");
    assert_eq!(shown.all().len(), 1, "nothing was opened: only ⇧⌘O's destination");

    shown.restore(&location);
    rt.update(|s, _| s.bar.dismiss_all());
    rt.key(enter);
    settle(&mut rt);
    assert_eq!(shown.all()[1..], [(location, Show::Open)], "there, Return opens it");
    assert_eq!(notice(&rt), None);
}

#[test]
fn reveal_is_off_while_fetching_info() {
    let mut rt = app(MemoryService::new().info_after(f64::INFINITY));
    rt.paste(MAGNET);
    settle(&mut rt);
    let id = rt.state.torrents[0].id;
    tap(&mut rt, &format!("rows/{id}"));
    settle(&mut rt);
    assert!(on_screen(&rt, "details"), "the pane opens, with no files yet");
    assert!(on_screen(&rt, "no-files"));
    assert_eq!(reveal_target(&rt.state.torrents[0]), None);
    assert!(!row_menu(&mut rt, id).contains(&REVEAL.to_owned()));
}

#[test]
fn the_status_bar_speeds_stay_put_when_an_action_runs() {
    // The speeds hug the right edge; acting on a torrent mustn't move them, and the bar shows no
    // "Working…" next to them.
    let mut rt = app(with_an_album());
    let before = rt.find("totals").expect("the totals");
    let id = rt.state.torrents[0].id;
    tap(&mut rt, &format!("rows/{id}/toggle"));
    assert_eq!(rt.find("totals").expect("the totals"), before);
}

/// The texts drawn inside the element at `key`, e.g. a row's cells.
fn texts(rt: &Runtime<Phantom>, key: &str) -> Vec<String> {
    // In a path Rune writes a key's own slash as %2F.
    let escaped = key.replace('/', "%2F");
    rt.elements().into_iter().filter(|e| e.path.contains(key) || e.path.contains(&escaped)).filter_map(said).collect()
}

/// The words of an element that draws text, as a screen reader hears them: a sign is drawn as an icon, so the
/// drawn text lacks its letter (#1434).
fn said(e: rune::ElementInfo) -> Option<String> {
    let text = e.text?;
    Some(e.label.filter(|l| crate::ui::has_sign(l)).unwrap_or(text))
}

/// The album with its second file gone from disk, selected.
fn album_missing_a_song() -> Runtime<Phantom> {
    let mut rt = app(with_an_album().with_missing(1, &[1]));
    tap(&mut rt, "rows/1");
    settle(&mut rt);
    rt
}

#[test]
fn a_torrent_missing_files_says_so_and_marks_each_missing_file() {
    let mut rt = album_missing_a_song();
    assert_eq!(find_torrent(&rt, 1).status, Status::MissingFiles);
    assert!(texts(&rt, "rows/1").contains(&"Missing files".to_owned()), "in the list");
    assert!(texts(&rt, "files/viewport/rows/1").contains(&"Missing".to_owned()), "the missing file is marked");
    for other in ["files/viewport/rows/0", "files/viewport/rows/2"] {
        assert!(!texts(&rt, other).contains(&"Missing".to_owned()), "{other} isn't");
    }
    assert!(row_menu(&mut rt, 1).contains(&"Check".to_owned()));
}

/// The album with the person's own file at its first song's path, and its second gone (#374), selected.
fn album_not_matching() -> Runtime<Phantom> {
    let mut rt = app(with_an_album().with_missing(1, &[1]).with_not_its_own(1, &[0]));
    tap(&mut rt, "rows/1");
    settle(&mut rt);
    rt
}

/// #374: files that aren't the torrent's say so in its row, its pane's line and each file's progress,
/// beside the one missing; Check and Reveal in Finder are offered, and no Replace.
#[test]
fn a_torrent_whose_files_dont_match_says_so_and_marks_each_file() {
    let mut rt = album_not_matching();
    assert_eq!(find_torrent(&rt, 1).status, Status::FilesDontMatch);
    assert!(texts(&rt, "rows/1").contains(&"Files don't match".to_owned()), "in the list");
    assert_eq!(texts(&rt, "details-reason"), ["1 file doesn't match, 1 is gone"]);
    assert!(texts(&rt, "files/viewport/rows/0").contains(&"Doesn't match".to_owned()), "the person's is marked");
    assert!(texts(&rt, "files/viewport/rows/1").contains(&"Missing".to_owned()), "the one gone, as it was");
    assert!(!texts(&rt, "files/viewport/rows/2").iter().any(|t| t == "Doesn't match" || t == "Missing"), "the rest aren't");
    let menu = row_menu(&mut rt, 1);
    for offered in ["Check", REVEAL] {
        assert!(menu.contains(&offered.to_owned()), "{offered} in {menu:?}");
    }
    assert!(!menu.iter().any(|l| l == "Replace" || l.starts_with("Download")), "no Replace in {menu:?}");
}

/// Replace (sent to the service, as Resume's ask does): the person's file goes, the torrent is checked and downloads its own from
/// nothing, the one gone too, as a check of one missing files does; then it's offered no more.
#[test]
fn replace_checks_the_torrent_and_downloads_its_files() {
    let mut rt = album_not_matching();
    send_replace(&mut rt, 1);
    settle(&mut rt);
    assert_eq!(find_torrent(&rt, 1).status, Status::Checking);
    wait(&mut rt, 1.5);
    assert_eq!(find_torrent(&rt, 1).status, Status::Downloading, "checked: the one gone is got from nothing too");
    let details = rt.state.pane.details.as_ref().unwrap();
    assert!(details.files.iter().all(|f| !f.missing && !f.mismatched), "nothing marked");
}

/// The fake decides as the engine (#374, both through `lifecycle::gate`): a Delete of a torrent whose
/// file doesn't match leaves the person's file at its path, as the engine's
/// `delete_of_a_torrent_whose_files_dont_match_leaves_the_persons` does, so the torrent added there
/// again finds theirs, and its file doesn't match.
#[test]
fn a_delete_leaves_the_persons_file_which_the_torrent_added_again_doesnt_match() {
    // Of the size the fake gives a torrent added from a file, so the same torrent is added again.
    let zero = TorrentInfo {
        content: Some(Content { size_bytes: 700 * MIB, full_size_bytes: 700 * MIB, progress_bytes: Some(0) }),
        ..torrent(0, "Zero")
    };
    let mut rt = app(MemoryService::new().with_torrents(vec![zero]).with_not_its_own(0, &[0]));
    settle(&mut rt);
    assert_eq!(find_torrent(&rt, 0).status, Status::FilesDontMatch);
    tap(&mut rt, "rows/0");
    rt.key(shortcuts::keys(OnTorrents::Delete)[0].event());
    wait(&mut rt, 1.0);
    assert!(rt.state.torrents.is_empty(), "deleted");
    tap(&mut rt, "add-file");
    rt.resolve_file_dialog(Some("/tmp/Zero.torrent".into())).unwrap();
    wait(&mut rt, 1.5);
    let added = rt.state.torrents.first().expect("added again");
    assert_eq!(added.status, Status::FilesDontMatch, "the person's file is still at its path");
}

/// Two torrents with a file at one path: the second's doesn't match, and its Replace is
/// refused, as the engine refuses it, naming the first, whose file it is. Nothing moves.
#[test]
fn replace_a_file_another_torrent_uses_is_refused_naming_it() {
    let mut rt = app(MemoryService::new().with_torrents(vec![torrent(0, "Zero"), torrent(1, "Zero")]).with_not_its_own(1, &[0]));
    settle(&mut rt);
    assert_eq!(find_torrent(&rt, 1).status, Status::FilesDontMatch);
    tap(&mut rt, "rows/1");
    settle(&mut rt);
    send_replace(&mut rt, 1);
    settle(&mut rt);
    let notice = rt.state.bar.newest().cloned().expect("told");
    assert_eq!(notice.severity, crate::notice::Severity::Error);
    let told = format!("{} {:?}", notice.short, notice.more);
    assert!(told.contains("Used by another torrent with the same name"), "{told}");
    assert_eq!(find_torrent(&rt, 1).status, Status::FilesDontMatch, "nothing moved");
    assert_eq!(find_torrent(&rt, 0).status, Status::Downloading);
}

#[test]
fn setting_the_missing_file_off_clears_it() {
    let mut rt = album_missing_a_song();
    click_priority(&mut rt, 1);
    settle(&mut rt);
    assert_eq!(find_torrent(&rt, 1).status, Status::Downloading, "nothing missing: running again, as it was");
    assert!(!texts(&rt, "files/viewport/rows/1").contains(&"Missing".to_owned()));
    assert_eq!(files(&rt)[1].1, Priority::Off);
}

#[test]
fn resuming_a_torrent_missing_files_checks_it_then_downloads_them_again() {
    let mut rt = album_missing_a_song();
    tap(&mut rt, "rows/1/toggle");
    assert_eq!(find_torrent(&rt, 1).status, Status::Checking);
    assert!(!texts(&rt, "files/viewport/rows/1").contains(&"Missing".to_owned()), "to download, once checked");
    wait(&mut rt, 1.5);
    assert_eq!(find_torrent(&rt, 1).status, Status::Downloading);
    assert!(rt.state.pane.details.as_ref().unwrap().files.iter().all(|f| !f.missing), "nothing marked");
}

#[test]
fn check_checks_a_torrent_and_leaves_it_running_or_stopped() {
    let mut seeding = torrent(0, "a");
    seeding.status = Status::Seeding;
    seeding.content = seeding.content.map(|c| Content { progress_bytes: Some(c.size_bytes), ..c });
    let mut rt = app(MemoryService::new().with_torrents(vec![seeding, torrent(1, "b")]));
    tap(&mut rt, "rows/0");
    settle(&mut rt);
    row_pick(&mut rt, 0, "Check");
    assert_eq!(find_torrent(&rt, 0).status, Status::Checking);
    assert!(!row_menu(&mut rt, 0).contains(&"Check".to_owned()), "not again while checking");
    wait(&mut rt, 1.5);
    assert_eq!(find_torrent(&rt, 0).status, Status::Seeding);

    tap(&mut rt, "rows/0/toggle");
    row_pick(&mut rt, 0, "Check");
    wait(&mut rt, 1.5);
    assert_eq!(find_torrent(&rt, 0).status, Status::Done { reached: None }, "stopped stays stopped");
    assert_eq!(find_torrent(&rt, 1).status, Status::Downloading, "the other is untouched");
}

#[test]
fn cancel_check_is_offered_only_while_checking_and_puts_the_torrent_back_as_it_was() {
    let mut seeding = torrent(0, "a");
    seeding.status = Status::Seeding;
    seeding.content = seeding.content.map(|c| Content { progress_bytes: Some(c.size_bytes), ..c });
    let mut rt = app(MemoryService::new().with_torrents(vec![seeding]));
    tap(&mut rt, "rows/0");
    settle(&mut rt);
    assert!(!row_menu(&mut rt, 0).contains(&"Cancel check".to_owned()), "nothing to cancel");
    row_pick(&mut rt, 0, "Check");
    assert_eq!(
        row_menu(&mut rt, 0).iter().position(|l| l == "Cancel check"),
        Some(1),
        "first group, after Pause: {:?}",
        row_menu(&mut rt, 0)
    );
    row_pick(&mut rt, 0, "Cancel check");
    settle(&mut rt);
    // As it was before (rule 5): seeding, with all it had.
    let t = find_torrent(&rt, 0);
    let size = t.content.unwrap().size_bytes;
    assert_eq!((&t.status, t.content.unwrap().progress_bytes), (&Status::Seeding, Some(size)), "as before");
    assert!(!row_menu(&mut rt, 0).contains(&"Cancel check".to_owned()), "once it's not checked there's nothing to cancel");
    wait(&mut rt, 1.5);
    assert_eq!(find_torrent(&rt, 0).status, Status::Seeding, "no check after it");
}

/// A check Phantom started itself (here, one under way as the app opens), cancelled, leaves it Unchecked
/// (rule 5): no number, Move refused, and Resume checks it.
#[test]
fn a_check_phantom_started_cancelled_leaves_the_torrent_not_checked_until_it_is_checked_again() {
    let mut checking = torrent(0, "a");
    checking.status = Status::Checking;
    let mut rt = app(MemoryService::new().with_torrents(vec![checking]));
    tap(&mut rt, "rows/0");
    settle(&mut rt);
    assert!(!find_torrent(&rt, 0).actions.does(proto::Action::Move), "no Move during a first check (#843)");
    row_pick(&mut rt, 0, "Cancel check");
    wait(&mut rt, 1.5);
    let t = find_torrent(&rt, 0);
    assert_eq!((&t.status, t.content.unwrap().progress_bytes), (&Status::Unchecked, None), "no number, and it doesn't end as checked");
    assert_eq!(client::display::status(&t.status), "Unchecked");
    assert!(!t.actions.does(proto::Action::Move), "Move refused until a Check");
    // Resume is a check, as from Missing files.
    tap(&mut rt, "rows/0/toggle");
    assert_eq!(find_torrent(&rt, 0).status, Status::Checking);
    wait(&mut rt, 1.5);
    assert_eq!(find_torrent(&rt, 0).status, Status::Downloading);
}

#[test]
fn check_is_off_while_fetching_info() {
    let mut rt = app(MemoryService::new().info_after(f64::INFINITY));
    rt.paste(MAGNET);
    settle(&mut rt);
    let id = rt.state.torrents[0].id;
    tap(&mut rt, &format!("rows/{id}"));
    settle(&mut rt);
    assert!(!row_menu(&mut rt, id).contains(&"Check".to_owned()));
}

/// The color the text `text` is drawn in, inside the element at `key`.
fn text_color(rt: &Runtime<Phantom>, key: &str, text: &str) -> rune::Color {
    let elements = rt.elements();
    let e = elements.iter().find(|e| e.path.contains(key) && e.text.as_deref() == Some(text));
    e.and_then(|e| e.text_color).unwrap_or_else(|| panic!("no {text:?} in {key}"))
}

#[test]
fn missing_files_look_like_an_error_in_the_list_and_the_pane() {
    let mut failed = torrent(2, "c");
    failed.status = Status::Error { failure: proto::TorrentFailure::Librqbit { detail: "disk full".into() } };
    let mut rt = app(with_an_album().with_torrents(vec![failed]).with_missing(1, &[1]));
    tap(&mut rt, "rows/1");
    settle(&mut rt);

    let error = text_color(&rt, "rows/2", "Error");
    assert_eq!(text_color(&rt, "rows/1", "Missing files"), error, "the list shows it as an error");
    assert_ne!(text_color(&rt, "rows/0", "Downloading"), error, "other statuses aren't");
    assert_eq!(text_color(&rt, "files/viewport/rows/1", "Missing"), error, "and so the pane's file mark");
}

#[test]
fn escape_clears_the_selection_and_closes_the_details_pane() {
    let mut rt = app(with_an_album());
    tap(&mut rt, "rows/1");
    assert!(rt.find("details").is_some(), "the pane is open");

    rt.key(KeyEvent { key: Key::Escape, mods: Default::default() });
    settle(&mut rt);
    assert_eq!(rt.state.table.selected_len(), 0);
    assert!(rt.find("details").is_none(), "the pane is closed");
    assert!(rt.state.pane.watching.is_empty(), "and the service stops sending details");
}

#[test]
fn copy_magnet_link_copies_the_info_hash_and_name() {
    let mut rt = app(MemoryService::new().with_torrents(vec![torrent(0, "Big Buck Bunny (2008)")]));
    tap(&mut rt, "rows/0");
    settle(&mut rt);
    row_copy(&mut rt, 0, "Magnet link");
    let copied = rt.copy_request.take().expect("a copy");
    assert_eq!(&*copied, format!("magnet:?xt=urn:btih:{:040x}&dn=Big%20Buck%20Bunny%20%282008%29", 0));
}

#[test]
fn add_is_off_until_the_field_holds_a_link() {
    let mut rt = app(MemoryService::new());
    assert!(!enabled(&rt, "add"), "empty");
    tap(&mut rt, "magnet-field");
    rt.paste("hello");
    settle(&mut rt);
    assert!(!enabled(&rt, "add"), "not a link");

    rt.state.magnet.clear();
    rt.paste("magnet:?xt=urn:btih:abc&dn=x");
    settle(&mut rt);
    assert!(!enabled(&rt, "add"), "a magnet without a whole info hash");

    rt.state.magnet.clear();
    rt.paste(MAGNET);
    settle(&mut rt);
    assert!(enabled(&rt, "add"));
    rt.key(KeyEvent { key: Key::Enter, mods: Default::default() });
    settle(&mut rt);
    assert_eq!(rt.state.torrents.len(), 1);
}

#[test]
fn an_invalid_link_is_not_submitted_with_return() {
    let mut rt = app(MemoryService::new());
    tap(&mut rt, "magnet-field");
    rt.paste("hello");
    rt.key(KeyEvent { key: Key::Enter, mods: Default::default() });
    settle(&mut rt);
    assert_eq!(rt.state.magnet.text, "hello", "the text stays");
    assert!(rt.state.bar.newest().is_none() && rt.state.torrents.is_empty());
}

#[test]
fn what_is_wrong_with_a_link() {
    use crate::model::link_problem;
    use client::LinkProblem::*;
    let hex = "0".repeat(40);
    assert_eq!(link_problem(&hex), None, "a bare info hash");
    assert_eq!(link_problem(&"A2".repeat(16)), None, "or a base32 one");
    assert_eq!(link_problem(" https://example.org/a.torrent "), None);
    assert_eq!(link_problem(&format!("magnet:?dn=x&xt=urn:btih:{hex}")), None);
    assert_eq!(link_problem("https://"), Some(NotALink));
    assert_eq!(link_problem("ftp://example.org/a.torrent"), Some(NotALink));
    assert_eq!(link_problem(&"0".repeat(39)), Some(NotALink), "a short info hash");
    assert_eq!(link_problem("magnet:?xt=urn:btih:abc"), Some(NoInfoHash));
    assert_eq!(link_problem("magnet:?dn=x"), Some(NoInfoHash));
}

#[test]
fn pressing_the_disabled_add_says_why_until_the_text_changes() {
    let mut rt = app(MemoryService::new());
    tap(&mut rt, "magnet-field");
    rt.paste("magnet:?xt=urn:btih:abc");
    settle(&mut rt);
    assert!(rt.find("add-note-content").is_none(), "not before it's pressed");

    tap(&mut rt, "add");
    assert!(rt.find("add-note-content").is_some(), "the reason shows");
    assert!(rt.state.torrents.is_empty() && rt.state.bar.newest().is_none(), "and nothing was added");
    assert!(on_screen(&rt, "add-note-content"));

    tap(&mut rt, "magnet-field");
    rt.paste("0");
    wait(&mut rt, 1.0);
    assert!(rt.find("add-note-content").is_none(), "an edit closes it");
}

/// What's known before anything is sent says so in a tooltip on the button clicked, Add's and
/// Resume's alike: the text in the look's own text color, no error color in it, but for Add's small
/// error icon, which every note about text that isn't allowed has.
#[test]
fn add_clicked_with_text_that_isnt_a_link_says_why_in_a_neutral_tooltip() {
    let mut rt = app(MemoryService::new().with_torrents(vec![torrent(0, "a")]));
    let k = crate::style::Look::phantom(true).ui.tokens().clone();
    tap(&mut rt, "magnet-field");
    rt.paste("hello");
    settle(&mut rt);
    let neutral = |rt: &Runtime<Phantom>, note: &str| {
        let inside: Vec<rune::ElementInfo> = rt.elements().into_iter().filter(|e| !e.exiting && e.path.contains(note)).collect();
        let text = inside.iter().find(|e| e.text.is_some()).unwrap_or_else(|| panic!("{note} shows"));
        assert_eq!(text.text_color, Some(k.c.text_base), "{note}: the text's own color");
        // The icon, keyed `…-icon`, is the one thing in the error color.
        let rest = inside.iter().filter(|e| !e.key.as_deref().is_some_and(|key| key.ends_with("-icon")));
        assert!(rest.into_iter().all(|e| e.fill != k.c.danger.bg && e.text_color != Some(k.c.danger.fg)), "{note}: no error color");
        text.text.clone().unwrap_or_default()
    };
    tap(&mut rt, "add");
    assert_eq!(neutral(&rt, "add-note-content"), "Not a magnet link, a .torrent URL or an info hash");
    assert!(rt.find("add-note-icon").is_some(), "the error icon before the text");
    let note = generated::rect_of(&rt, "add-note-content").expect("the note");
    assert!(note[3] < 40.0, "Add's note is still one line: {note:?}");
}

#[test]
fn return_in_an_invalid_field_says_why_too() {
    let mut rt = app(MemoryService::new());
    tap(&mut rt, "magnet-field");
    rt.paste("hello");
    rt.key(KeyEvent { key: Key::Enter, mods: Default::default() });
    settle(&mut rt);
    assert!(rt.find("add-note-content").is_some());
}

#[test]
fn a_bare_info_hash_is_added() {
    let mut rt = app(MemoryService::new());
    tap(&mut rt, "magnet-field");
    rt.paste("0".repeat(40));
    settle(&mut rt);
    assert!(enabled(&rt, "add"));
    tap(&mut rt, "add");
    assert_eq!(rt.state.torrents.len(), 1);
}

fn without_a_default_destination() -> MemoryService {
    MemoryService::new().with_default_destination(None)
}

/// The folder the picker showing asks for, and where it starts.
fn picker(rt: &Runtime<Phantom>) -> Option<(String, Option<std::path::PathBuf>)> {
    let (kind, options) = rt.file_dialog()?;
    assert_eq!(kind, rune::FileDialogKind::Folder);
    Some((options.title.clone(), options.directory.clone()))
}

fn choose(rt: &mut Runtime<Phantom>, folder: Option<&str>) {
    rt.resolve_file_dialog(folder.map(proto::platform::native)).unwrap();
    settle(rt);
}

#[test]
fn without_a_default_destination_an_add_asks_where_first_suggesting_downloads() {
    let mut rt = app(without_a_default_destination().with_torrents(vec![torrent(0, "a")]));
    rt.paste(MAGNET);
    settle(&mut rt);
    let downloads = proto::platform::downloads().unwrap();
    assert_eq!(picker(&rt), Some(("Choose where to download the torrent".into(), Some(downloads))));
    assert_eq!(rt.state.torrents.len(), 1, "not added yet");

    choose(&mut rt, Some("/Volumes/MyDisk/Films"));
    wait(&mut rt, 3.0);
    assert_eq!(rt.state.torrents.len(), 2);
    tap(&mut rt, "rows/1");
    settle(&mut rt);
    let location = &rt.state.pane.details.as_ref().unwrap().location;
    assert_eq!(*location, proto::platform::test_path("/Volumes/MyDisk/Films/Big Buck Bunny"), "into the chosen folder");
}

#[test]
fn cancelling_the_folder_picker_adds_nothing() {
    let mut rt = app(without_a_default_destination());
    rt.paste(MAGNET);
    settle(&mut rt);
    choose(&mut rt, None);
    wait(&mut rt, 1.0);
    assert!(rt.state.torrents.is_empty());
    assert!(rt.state.bar.newest().is_none(), "nothing to say");
}

#[test]
fn links_and_files_opened_from_outside_ask_too_one_picker_at_a_time() {
    let dir = Dir::new("ask");
    let mut rt = app(without_a_default_destination());
    let files = vec![dir.file("a.torrent"), dir.file("b.torrent")];
    rt.update(move |s, tx| open_files(s, &files, tx));
    rt.update(|s, tx| open_url(s, MAGNET, tx));
    settle(&mut rt);
    assert_eq!(picker(&rt).unwrap().0, "Choose where to download 2 torrents", "files opened together: one question");

    choose(&mut rt, Some("/tmp/one"));
    assert_eq!(rt.state.torrents.len(), 2);
    assert_eq!(picker(&rt).unwrap().0, "Choose where to download the torrent", "then the link's turn");
    choose(&mut rt, Some("/tmp/two"));
    assert_eq!(rt.state.torrents.len(), 3);
    assert!(rt.file_dialog().is_none());
}

#[test]
fn with_a_default_destination_an_add_goes_straight_there() {
    let mut rt = app(MemoryService::new().with_default_destination(Some("/srv/torrents".into())));
    rt.paste(MAGNET);
    settle(&mut rt);
    assert!(rt.file_dialog().is_none());
    assert_eq!(rt.state.torrents.len(), 1);
}

#[test]
fn a_link_that_opens_the_app_asks_only_once_the_service_says_there_is_no_default() {
    for default in [Some("/srv/torrents".into()), None] {
        let env = Env { system_dark: true, scale: 2.0 };
        let service = MemoryService::new().with_default_destination(default.clone());
        let mut rt = Runtime::new(Phantom::new(Box::new(service)), views::view, (960.0, 540.0), env);
        rt.poll = Some(poll);
        rt.update(|s, tx| open_url(s, MAGNET, tx));
        assert!(rt.file_dialog().is_none(), "not asked before the service answers");
        rt.frame(0.0);
        settle(&mut rt);
        assert_eq!(rt.file_dialog().is_some(), default.is_none(), "asked only without a default");
        assert_eq!(rt.state.torrents.len(), if default.is_some() { 1 } else { 0 });
    }
}

fn drive_gone() -> Unavailable {
    Unavailable::DriveNotConnected { name: "MyDisk".into() }
}

/// The album, whose destination is away, selected.
fn album_away(service: MemoryService) -> Runtime<Phantom> {
    let mut rt = app(service.at(0.0, DiskChange::DestinationGone { id: 1, reason: drive_gone() }));
    tap(&mut rt, "rows/1");
    settle(&mut rt);
    rt
}

#[test]
fn a_destination_unavailable_says_why_on_hover_in_the_list_and_in_the_pane() {
    let mut rt = album_away(with_an_album());
    let elements = rt.elements();

    let status = elements.iter().find(|e| e.path.contains("rows/1") && e.text.as_deref() == Some("Destination unavailable"));
    assert_eq!(status.and_then(|e| e.help.as_deref()), Some("Drive MyDisk isn't connected"), "on hover in the list");
    assert!(texts(&rt, "details-header").contains(&"Drive MyDisk isn't connected".to_owned()), "in the pane's header");
    let error = text_color(&rt, "details-header", "Drive MyDisk isn't connected");
    assert_eq!(text_color(&rt, "rows/1", "Destination unavailable"), error, "both as an error");
    let menu = row_menu(&mut rt, 1);
    assert!(!menu.contains(&"Check".to_owned()) && !menu.contains(&REVEAL.to_owned()), "nothing to check or show: {menu:?}");
}

#[test]
fn a_torrent_whose_destination_is_away_can_be_paused_but_its_toggle_is_then_disabled() {
    let mut rt = album_away(with_an_album());
    assert_eq!(toggle(&rt, 1).as_deref(), Some("Pause"), "it's wanted running already");
    tap(&mut rt, "rows/1/toggle");
    assert_eq!(toggle(&rt, 1).as_deref(), Some("Resume"), "it can't start while away: the toggle shows ▶, disabled");
    let off = toggle_of(&rt, 1).unwrap();
    assert_eq!(off.help.as_deref(), Some("Drive MyDisk isn't connected"), "and says why, as the service does");
    tap(&mut rt, "rows/1/toggle");
    assert_eq!(find_torrent(&rt, 1).status, Status::DestinationUnavailable { reason: drive_gone() });
}

#[test]
fn a_torrent_whose_destination_is_away_is_removed_by_backspace_but_not_deleted_by_cmd_backspace() {
    let service = with_an_album();
    let probe = service.probe();
    let mut rt = album_away(service);
    shortcut(&mut rt, OnTorrents::Delete);
    assert!(probe.commands().is_empty(), "its files can't be deleted: {:?}", probe.commands());
    shortcut(&mut rt, OnTorrents::Remove);
    assert_eq!(probe.commands(), [(vec![1], TorrentCommand::Remove)]);
}

#[test]
fn a_torrent_running_when_its_destination_went_checks_and_runs_again_once_it_is_back() {
    let mut rt = album_away(with_an_album().at(2.0, DiskChange::DestinationBack { id: 1 }));
    wait(&mut rt, 2.5);
    assert_eq!(find_torrent(&rt, 1).status, Status::Checking);
    wait(&mut rt, 1.5);
    assert_eq!(find_torrent(&rt, 1).status, Status::Downloading);
}

#[test]
fn a_torrent_paused_before_or_while_its_destination_is_away_stays_paused_once_it_is_back() {
    let mut paused = torrent(2, "c");
    paused.status = Status::Paused;
    let service = with_an_album().with_torrents(vec![paused]).at(0.0, DiskChange::DestinationGone { id: 2, reason: drive_gone() });
    let back = |id| DiskChange::DestinationBack { id };
    let mut rt = album_away(service.at(2.0, back(1)).at(2.0, back(2)));
    tap(&mut rt, "rows/1/toggle");
    wait(&mut rt, 4.0);
    assert_eq!(find_torrent(&rt, 1).status, Status::Paused, "paused while away");
    assert_eq!(find_torrent(&rt, 2).status, Status::Paused, "paused before");
}

#[test]
fn files_deleted_outside_phantom_stop_the_torrent_and_putting_them_back_checks_it() {
    let service = with_an_album();
    let (disk, probe) = (service.disk(), service.probe());
    let mut rt = app(service);
    tap(&mut rt, "rows/1");
    wait(&mut rt, 1.0);
    let before = find_torrent(&rt, 1).content.unwrap().progress_bytes;
    assert!(before > Some(0), "it has downloaded some");

    disk.change(DiskChange::FilesDeleted { id: 1, files: vec![0, 1] });
    settle(&mut rt);
    streamed(&mut rt, &probe);
    assert_eq!(find_torrent(&rt, 1).status, Status::MissingFiles);
    assert!(texts(&rt, "files/viewport/rows/0").contains(&"Missing".to_owned()));

    disk.change(DiskChange::FilesPutBack { id: 1, files: vec![0] });
    wait(&mut rt, 1.5);
    assert_eq!(find_torrent(&rt, 1).status, Status::MissingFiles, "one is still missing");

    disk.change(DiskChange::FilesPutBack { id: 1, files: vec![1] });
    settle(&mut rt);
    streamed(&mut rt, &probe);
    assert_eq!(find_torrent(&rt, 1).status, Status::Checking, "checked once they're all back");
    wait(&mut rt, 1.5);
    let t = find_torrent(&rt, 1);
    assert_eq!(t.status, Status::Downloading, "and runs again, as it was");
    assert!(t.content.unwrap().progress_bytes >= before, "with what they held");
    assert!(rt.state.pane.details.as_ref().unwrap().files.iter().all(|f| !f.missing));
}

#[test]
fn a_change_on_disk_can_wait_for_its_time_on_the_app_clock() {
    let back = DiskChange::FilesPutBack { id: 1, files: vec![1] };
    let mut rt = app(with_an_album().with_missing(1, &[1]).at(2.0, back));
    wait(&mut rt, 1.0);
    assert_eq!(find_torrent(&rt, 1).status, Status::MissingFiles);
    wait(&mut rt, 1.5);
    assert_eq!(find_torrent(&rt, 1).status, Status::Checking, "put back at 2 s");
}

#[test]
fn copying_says_so_in_the_status_bar() {
    let mut rt = app(MemoryService::new().with_torrents(vec![torrent(0, "a")]));
    tap(&mut rt, "rows/0");
    settle(&mut rt);
    row_copy(&mut rt, 0, "Magnet link");
    assert!(rt.copy_request.take().is_some(), "a copy");
    assert_eq!(notice(&rt), Some(client::display::app::copied_magnet()));
}

/// A copied magnet link's notice, told with the first torrent selected; one frame on, so its clock has started.
fn copy_magnet_notice(rt: &mut Runtime<Phantom>) {
    rt.update(|s, tx| crate::model::copy_magnet(s, &crate::model::selection(s), tx));
    rt.frame(FRAME);
}

fn copy_ready() -> Runtime<Phantom> {
    let mut rt = app(MemoryService::new().with_torrents(vec![torrent(0, "a")]));
    tap(&mut rt, "rows/0");
    settle(&mut rt);
    rt
}

fn escape(rt: &mut Runtime<Phantom>) {
    rt.key(KeyEvent { key: Key::Escape, mods: Default::default() });
    // The key lands after a frame's poll: the next frame's poll starts the clocks.
    rt.frame(FRAME);
    rt.frame(FRAME);
}

fn told(rt: &Runtime<Phantom>) -> usize {
    rt.state.bar.len()
}

#[test]
fn the_copy_notice_leaves_by_itself_5_s_after_it_was_told() {
    let mut rt = copy_ready();
    copy_magnet_notice(&mut rt);
    assert_eq!(told(&rt), 1);
    wait(&mut rt, 4.9);
    assert_eq!(told(&rt), 1, "still there at 4.9 s");
    wait(&mut rt, 0.12);
    assert_eq!(told(&rt), 0, "gone at 5 s, with no input to redraw it");
}

#[test]
fn the_copy_notice_stays_while_the_list_is_open_and_goes_5_s_after_it_closes() {
    let mut rt = copy_ready();
    copy_magnet_notice(&mut rt);
    copy_magnet_notice(&mut rt);
    wait(&mut rt, 2.0);
    assert_eq!(told(&rt), 2, "2 s in, the clocks have 3 s left");
    tap(&mut rt, "notice-text");
    assert!(rt.state.bar.is_open());
    wait(&mut rt, 20.0);
    assert_eq!(told(&rt), 2, "open: no clock runs");
    escape(&mut rt);
    assert!(!rt.state.bar.is_open());
    wait(&mut rt, 4.9);
    assert_eq!(told(&rt), 2, "closed: a fresh 5 s, 4.9 s of it is not enough");
    wait(&mut rt, 0.12);
    assert_eq!(told(&rt), 0, "both go at 5 s, whichever the bar shows");
}

#[test]
fn a_copy_told_while_the_list_is_open_starts_no_clock_until_it_closes() {
    let mut rt = copy_ready();
    copy_magnet_notice(&mut rt);
    copy_magnet_notice(&mut rt);
    tap(&mut rt, "notice-text");
    wait(&mut rt, 3.0);
    copy_magnet_notice(&mut rt);
    wait(&mut rt, 10.0);
    assert_eq!(told(&rt), 3);
    escape(&mut rt);
    wait(&mut rt, 4.9);
    assert_eq!(told(&rt), 3);
    wait(&mut rt, 0.12);
    assert_eq!(told(&rt), 0);
}

/// What the service refuses ("No peers have this torrent") is a notice, as any failed add's: no
/// tooltip by Add, and Add as it always is. The link stays in the field, to try again.
#[test]
fn a_refused_add_from_the_field_is_a_notice_and_the_link_stays() {
    let mut rt = app(MemoryService::new().rejecting_links());
    tap(&mut rt, "magnet-field");
    rt.paste(MAGNET);
    rt.key(KeyEvent { key: Key::Enter, mods: Default::default() });
    settle(&mut rt);

    assert_eq!(rt.state.magnet.text, MAGNET, "the link stays");
    assert!(rt.state.add_note.is_none() && rt.find("add-note-content").is_none(), "nothing by Add");
    assert_eq!(
        listed(&mut rt),
        vec![["Couldn't add the torrent", "Big Buck Bunny", "No peers have this torrent", "Try again"]],
        "an error notice, why in its list"
    );
    assert!(enabled(&rt, "add"), "which can be tried again");
}

#[test]
fn files_deleted_during_a_check_are_missing_once_it_ends_unless_put_back_meanwhile() {
    let service = with_an_album();
    let disk = service.disk();
    let mut rt = app(service);
    tap(&mut rt, "rows/1");
    row_pick(&mut rt, 1, "Check");
    disk.change(DiskChange::FilesDeleted { id: 1, files: vec![2] });
    settle(&mut rt);
    assert_eq!(find_torrent(&rt, 1).status, Status::Checking, "the check goes on");
    wait(&mut rt, 1.5);
    assert_eq!(find_torrent(&rt, 1).status, Status::MissingFiles);

    row_pick(&mut rt, 1, "Check");
    disk.change(DiskChange::FilesDeleted { id: 1, files: vec![2] });
    disk.change(DiskChange::FilesPutBack { id: 1, files: vec![2] });
    wait(&mut rt, 1.5);
    assert_eq!(find_torrent(&rt, 1).status, Status::Downloading, "back before the check ended");
}

#[test]
fn files_deleted_while_the_destination_is_away_change_nothing_visible() {
    // Found by the generated test (#85): [DestinationGone, Select, FilesDeleted, Remove{delete}].
    let service = with_an_album();
    let disk = service.disk();
    let mut rt = app(service);
    disk.change(DiskChange::DestinationGone { id: 1, reason: drive_gone() });
    tap(&mut rt, "rows/1");
    settle(&mut rt);
    disk.change(DiskChange::FilesDeleted { id: 1, files: vec![0] });
    settle(&mut rt);
    assert_eq!(find_torrent(&rt, 1).status, Status::DestinationUnavailable { reason: drive_gone() }, "out of reach, not Missing files");
    shortcut(&mut rt, OnTorrents::Delete);
    assert!(rt.state.torrents.iter().any(|t| t.id == 1), "Delete is refused while the destination is away");
    shortcut(&mut rt, OnTorrents::Remove);
    assert!(rt.state.torrents.iter().all(|t| t.id != 1), "Remove still removes it");
}

#[test]
fn a_file_gone_while_the_destination_was_away_makes_the_torrent_missing_files_once_it_is_back_until_resume() {
    // #385: a file Phantom noted isn't made again and downloaded unasked.
    let service = with_an_album();
    let disk = service.disk();
    let mut rt = app(service);
    disk.change(DiskChange::DestinationGone { id: 1, reason: drive_gone() });
    settle(&mut rt);
    disk.change(DiskChange::FilesDeleted { id: 1, files: vec![0] });
    disk.change(DiskChange::DestinationBack { id: 1 });
    wait(&mut rt, 2.5);
    assert_eq!(find_torrent(&rt, 1).status, Status::MissingFiles);
    row_pick(&mut rt, 1, "Resume");
    wait(&mut rt, 2.5);
    assert_eq!(find_torrent(&rt, 1).status, Status::Downloading, "Resume downloads it");
}

#[test]
fn a_paused_torrent_whose_files_went_while_the_destination_was_away_stays_stopped_once_it_is_back() {
    // Seen on #81 and master (#85): "started stopped torrent" after DestinationGone + FilesDeleted.
    let mut paused = torrent(2, "c");
    paused.status = Status::Paused;
    let service = with_an_album().with_torrents(vec![paused]);
    let disk = service.disk();
    let mut rt = app(service);
    disk.change(DiskChange::DestinationGone { id: 2, reason: drive_gone() });
    settle(&mut rt);
    disk.change(DiskChange::FilesDeleted { id: 2, files: vec![0] });
    disk.change(DiskChange::DestinationBack { id: 2 });
    wait(&mut rt, 2.5);
    let status = &find_torrent(&rt, 2).status;
    assert!(!matches!(status, Status::Downloading | Status::Seeding), "stopped, not {status:?}");
}

#[test]
fn a_destination_that_goes_and_comes_back_during_a_check_is_checked_again_and_can_be_moved() {
    // Found by the generated test (#316): [SetFile, Check, DestinationGone(1), DestinationBack(1),
    // DestinationBack(0), RowMenu(1, Move)]. Away, it's out of librqbit, as the engine has it,
    // which ends the check: once back, it's checked again, not away for good.
    let service = with_an_album();
    let disk = service.disk();
    let mut rt = app(service);
    tap(&mut rt, "rows/1");
    row_pick(&mut rt, 1, "Check");
    disk.change(DiskChange::DestinationGone { id: 1, reason: drive_gone() });
    settle(&mut rt);
    disk.change(DiskChange::DestinationBack { id: 1 });
    settle(&mut rt);
    assert_eq!(find_torrent(&rt, 1).status, Status::Checking, "checked again once back");
    // That check is Phantom's own: no Move until it ends (rule 5, #843).
    assert!(!row_menu(&mut rt, 1).iter().any(|l| l.starts_with("Move to")), "Move to… waits for the check");
    wait(&mut rt, 1.5);
    assert_eq!(find_torrent(&rt, 1).status, Status::Downloading);
    assert!(row_menu(&mut rt, 1).iter().any(|l| l.starts_with("Move to")), "Move to… is offered");
}

/// A .torrent file that is BitTorrent v2 only is refused in words a person can use.
#[test]
fn a_v2_only_torrent_file_is_refused_with_its_own_words() {
    const FILE: &str = "/Users/me/Downloads/v2.torrent";
    let mut rt = app(MemoryService::new().v2_only(FILE));
    rt.update(|s, _| crate::model::add(s, vec![crate::service::AddRequest::File(FILE.into())], Vec::new()));
    settle(&mut rt);
    assert_eq!(
        listed(&mut rt),
        vec![["Couldn't add the torrent", "v2.torrent", "BitTorrent v2 only torrents are not supported yet.", "Try again"]]
    );
}

/// An example, not a property: the sequence the generated test shrank to on #107, pinned because
/// #86 promised it passes. A failure and another answer on one frame used to leave the failure
/// shown to no one.
#[test]
fn a_failure_landing_with_another_answer_is_still_shown() {
    const NOBODY: &str = "magnet:?xt=urn:btih:00000000000000000000000000000000000000ff&dn=Nobody";
    let mut rt = app(MemoryService::new().rejecting(NOBODY).adds_after(0.5, 0.5));
    tap(&mut rt, "magnet-field");
    rt.paste(NOBODY);
    settle(&mut rt);
    tap(&mut rt, "add");
    rt.update(|s, _| s.magnet = rune::TextEdit::new(MAGNET));
    rt.update(|_, tx| tx.blur());
    rt.paste(MAGNET);
    wait(&mut rt, 1.5);
    assert_eq!(
        listed(&mut rt),
        vec![["Couldn't add the torrent", "Nobody", "No peers have this torrent", "Try again"]],
        "the link's name, not the link"
    );
}

/// An example, not a property: the sequence the generated test shrank to on #111 (slow details,
/// then back to a torrent shown before, whose file goes). Pinned because its saved seed replays to
/// something else once the generated test's setup grew (late command snapshots, #133). The pane
/// said Missing files with no file marked missing.
#[test]
fn a_torrent_selected_again_while_its_details_are_slow_never_shows_a_status_its_files_contradict() {
    let service = with_an_album().details_after(48.5 * FRAME);
    let disk = service.disk();
    let mut rt = app(service);
    let agree = |rt: &Runtime<Phantom>| {
        let (Some(t), Some(details)) = (shown_torrent(&rt.state.table, &rt.state.torrents, &rt.state.pane), &rt.state.pane.details) else {
            return;
        };
        assert_eq!(details.id, t.id, "the files are the shown torrent's");
        let missing = details.files.iter().any(|f| f.missing);
        assert_eq!(t.status == Status::MissingFiles, missing && t.status != Status::Checking, "{t:?}: {details:?}");
    };
    tap(&mut rt, "rows/1");
    wait(&mut rt, 2.5);
    tap(&mut rt, "rows/0");
    tap(&mut rt, "rows/1");
    disk.change(DiskChange::FilesDeleted { id: 1, files: vec![0] });
    for _ in 0..120 {
        rt.frame(FRAME);
        agree(&rt);
    }
    assert_eq!(rt.state.pane.details.as_ref().map(|d| d.id), Some(1), "and it shows the torrent once its details come");
}

/// An example, not a property: the case #133's review found, which the generated test reaches
/// only rarely (it needs torrents that don't change, a command whose own snapshot lands late, and
/// another torrent selected meanwhile). That snapshot is as new as the latest, but built for the
/// torrent watched before: taken for the pane's, it blanked the pane for good.
#[test]
fn a_late_snapshot_built_for_another_torrent_never_blanks_the_pane() {
    let mut rt = app(with_an_album().paused().stale_answers(1.0));
    tap(&mut rt, "rows/1");
    wait(&mut rt, 0.5);
    click_priority(&mut rt, 0);
    tap(&mut rt, "rows/0");
    for _ in 0..(3.0 / FRAME) as usize {
        rt.frame(FRAME);
        if rt.state.pane.watching == [0] {
            assert_ne!(rt.state.pane.details.as_ref().map(|d| d.id), None, "{:?}", rt.state.pane.state);
        }
    }
    assert_eq!(rt.state.pane.details.as_ref().map(|d| d.id), Some(0), "it shows the torrent selected");
}

/// A click on a file's priority steps it Normal → Off → Normal: for the selected files when it's
/// one of them, else for it alone, whatever the others are.
#[test]
fn a_click_on_a_files_priority_cycles_it_for_the_selection_it_belongs_to() {
    let mut rt = app(with_an_album());
    tap(&mut rt, "rows/1");
    settle(&mut rt);
    tap(&mut rt, "files/viewport/rows/0");
    rt.key(shift(Key::Down));
    settle(&mut rt);
    click_priority(&mut rt, 2);
    let priorities = |rt: &Runtime<Phantom>| files(rt).into_iter().map(|(_, p)| p).collect::<Vec<_>>();
    assert_eq!(priorities(&rt), [Priority::Normal, Priority::Normal, Priority::Off], "not selected: it alone");
    click_priority(&mut rt, 0);
    assert_eq!(priorities(&rt), [Priority::Off, Priority::Off, Priority::Off], "selected: the selection, from it");
    click_priority(&mut rt, 1);
    assert_eq!(priorities(&rt), [Priority::Normal, Priority::Normal, Priority::Off], "and back");
}

/// What's open and revealed in Finder, recorded instead of done.
fn finder(rt: &mut Runtime<Phantom>) -> crate::platform::Shown {
    let shown = crate::platform::Shown::default();
    rt.state.desktop = Box::new(shown.clone());
    shown
}

#[test]
fn each_open_key_opens_the_selected_torrent_and_shift_cmd_o_reveals_it() {
    use crate::platform::Show;
    let mut rt = app(with_an_album());
    let shown = finder(&mut rt);
    tap(&mut rt, "rows/1");
    settle(&mut rt);
    for key in shortcuts::keys(OnTorrents::Open) {
        rt.key(key.event());
        settle(&mut rt);
    }
    shortcut(&mut rt, OnTorrents::Reveal);
    let hows: Vec<Show> = shown
        .all()
        .into_iter()
        .map(|(path, how)| {
            assert!(path.ends_with("Downloads/Album"), "the torrent's folder: {path:?}");
            how
        })
        .collect();
    assert_eq!(hows, [Show::Open, Show::Open, Show::Reveal], "⌘O and Return open; ⇧⌘O reveals");
}

/// Two torrents selected, and where each is on disk, in the list's order.
fn two_selected(rt: &mut Runtime<Phantom>) -> Vec<std::path::PathBuf> {
    tap(rt, "rows/0");
    rt.key(shift(Key::Down));
    settle(rt);
    assert_eq!(selected_torrents(&rt.state.table).len(), 2, "two torrents selected");
    rt.state.torrents.iter().map(|t| t.location.clone().expect("a location").into_path_buf()).collect()
}

/// Open and Reveal act on every selected torrent: Return and ⌘O open each, one open apiece; ⇧⌘O
/// reveals them in one call.
#[test]
fn open_and_reveal_act_on_every_selected_torrent() {
    use crate::platform::Show;
    let mut rt = app(with_an_album());
    let shown = finder(&mut rt);
    let places = two_selected(&mut rt);
    rt.key(shortcuts::keys(OnTorrents::Open)[1].event());
    settle(&mut rt);
    shortcut(&mut rt, OnTorrents::Open);
    shortcut(&mut rt, OnTorrents::Reveal);
    let (a, b) = (places[0].clone(), places[1].clone());
    assert_eq!(
        shown.calls(),
        [
            (Show::Open, vec![a.clone()]),
            (Show::Open, vec![b.clone()]),
            (Show::Open, vec![a.clone()]),
            (Show::Open, vec![b.clone()]),
            (Show::Reveal, vec![a, b])
        ],
        "Return and ⌘O: one open each; ⇧⌘O: one reveal of both"
    );
    assert_eq!(notice(&rt), None, "nothing failed");
}

/// The row menu and the palette offer Open and Reveal while some selected torrent is on disk, and
/// picking one shows those on disk, skipping the rest: a Reveal of one with nothing on disk but its
/// destination shows that (#596), one with neither is skipped.
#[test]
fn open_and_reveal_skip_a_selected_torrent_that_is_not_on_disk() {
    use crate::platform::Show;
    let mut rt = app(with_an_album());
    let shown = finder(&mut rt);
    let places = two_selected(&mut rt);
    let (first, second) = (places[0].clone(), places[1].clone());
    let destination = second.parent().expect("a destination").to_owned();
    shown.lose(&second);
    shortcut(&mut rt, OnTorrents::Open);
    assert_eq!(shown.calls(), [(Show::Open, vec![first.clone()])], "only the one on disk is opened, and nothing said");
    shortcut(&mut rt, OnTorrents::Reveal);
    assert_eq!(
        shown.calls()[1..],
        [(Show::Reveal, vec![first.clone()]), (Show::Open, vec![destination.clone()])],
        "the one on disk is revealed; the other shows where it goes"
    );
    assert_eq!(notice(&rt), None);
    let menu = row_menu(&mut rt, 0);
    assert!(menu.contains(&"Open".to_owned()) && menu.contains(&REVEAL.to_owned()), "offered for the one on disk: {menu:?}");
    let before = shown.calls().len();
    row_pick(&mut rt, 0, "Open");
    assert_eq!(shown.calls()[before..], [(Show::Open, vec![first.clone()])], "the menu's Open skips the other too");
    // Nothing of the second on disk, nor its destination: skipped by Reveal.
    shown.lose(&destination);
    let before = shown.calls().len();
    shortcut(&mut rt, OnTorrents::Reveal);
    assert_eq!(shown.calls()[before..], [(Show::Reveal, vec![first.clone()])], "the one with nothing there is skipped");
    shown.lose(&first);
    let menu = row_menu(&mut rt, 0);
    assert!(!menu.contains(&"Open".to_owned()) && !menu.contains(&REVEAL.to_owned()), "none on disk, none offered: {menu:?}");
}

/// Return opens every selected torrent; a location that's gone is said so, the failures of several
/// in one notice.
#[test]
fn return_with_several_torrents_selected_opens_all_and_says_what_failed_in_one_notice() {
    use crate::platform::Show;
    let mut rt = app(with_an_album());
    let shown = finder(&mut rt);
    let places = two_selected(&mut rt);
    shown.lose(&places[1]);
    rt.key(shortcuts::keys(OnTorrents::Open)[1].event());
    settle(&mut rt);
    assert_eq!(shown.calls(), [(Show::Open, vec![places[0].clone()])], "the one on disk is opened");
    assert_eq!(notice(&rt), Some("Can't open the file"), "the other is said");
    shown.lose(&places[0]);
    let before = rt.state.bar.entries().len();
    rt.key(shortcuts::keys(OnTorrents::Open)[1].event());
    settle(&mut rt);
    assert_eq!(shown.calls().len(), 1, "nothing more opened");
    assert_eq!(notice(&rt), Some("Can't open 2 files"), "both gone: one notice");
    assert_eq!(rt.state.bar.entries().len(), before + 1, "one notice, not one each");
}

/// A double-click opens only the row clicked: its first click selects that row alone, as a click
/// does, so the earlier selection isn't opened.
#[test]
fn a_double_click_with_several_torrents_selected_opens_only_the_row_clicked() {
    use crate::platform::Show;
    let mut rt = app(with_an_album());
    let shown = finder(&mut rt);
    let places = two_selected(&mut rt);
    let (x, y) = rt.find("rows/1/name").expect("row 1");
    for _ in 0..2 {
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
    }
    settle(&mut rt);
    assert_eq!(selected_torrents(&rt.state.table), [1], "the row clicked is the selection");
    assert_eq!(shown.calls(), [(Show::Open, vec![places[1].clone()])], "only that row opens");
}

/// `n` torrents, every one selected, the Finder recording what it's asked.
pub(crate) fn all_selected(n: u64) -> (Runtime<Phantom>, crate::platform::Shown) {
    let mut rt = app(MemoryService::new().with_torrents((0..n).map(|i| torrent(i, &format!("t{i}"))).collect()));
    let shown = finder(&mut rt);
    tap(&mut rt, "rows/0");
    rt.key(KeyEvent { key: Key::Command('a'), mods: Mods { cmd: true, ..Default::default() } });
    settle(&mut rt);
    assert_eq!(selected_torrents(&rt.state.table).len(), n as usize, "every torrent selected");
    (rt, shown)
}

/// Whether the dialog that asks before many are opened is up, and what it asks.
pub(crate) fn open_many_asks(rt: &Runtime<Phantom>) -> Option<String> {
    let elements = rt.elements();
    elements
        .iter()
        .any(|e| e.key.as_deref() == Some("open-many-dialog") && !e.exiting)
        .then(|| elements.iter().find(|e| e.key.as_deref() == Some("open-many-title")).and_then(|e| e.text.clone()).unwrap_or_default())
}

/// Ten items open with no question: Return and ⌘O just open them.
#[test]
fn ten_torrents_open_without_asking() {
    let (mut rt, shown) = all_selected(10);
    rt.key(shortcuts::keys(OnTorrents::Open)[1].event());
    settle(&mut rt);
    shortcut(&mut rt, OnTorrents::Open);
    assert_eq!(open_many_asks(&rt), None, "no dialog");
    assert_eq!(shown.calls().len(), 20, "ten by Return, ten by ⌘O");
}

/// Eleven ask once, by Return, ⌘O and the row menu alike: Cancel opens nothing, Open opens all
/// eleven, and Reveal never asks. While the dialog is up the keys under it do nothing.
#[test]
fn eleven_torrents_ask_before_opening_and_cancel_opens_nothing() {
    let (mut rt, shown) = all_selected(11);
    let routes: [Route; 3] = [
        ("Return", |rt| {
            rt.key(shortcuts::keys(OnTorrents::Open)[1].event());
            settle(rt);
        }),
        ("⌘O", |rt| shortcut(rt, OnTorrents::Open)),
        ("the menu", |rt| row_pick(rt, 0, "Open")),
    ];
    for (route, go) in routes {
        go(&mut rt);
        assert_eq!(open_many_asks(&rt).as_deref(), Some("Open 11 torrents?"), "{route} asks");
        assert_eq!(shown.calls(), [], "{route}: nothing opened yet");
        // The window under it is modal: a command key does nothing.
        shortcut(&mut rt, OnTorrents::Open);
        assert_eq!(shown.calls(), [], "{route}: keys are blocked");
        tap(&mut rt, "open-many-cancel");
        assert_eq!(open_many_asks(&rt), None, "{route}: Cancel closes it");
        assert_eq!(shown.calls(), [], "{route}: and opens nothing");
    }
    shortcut(&mut rt, OnTorrents::Reveal);
    assert_eq!(open_many_asks(&rt), None, "Reveal never asks");
    assert_eq!(shown.calls().len(), 1, "one call for all eleven");
    let before = shown.calls().len();
    shortcut(&mut rt, OnTorrents::Open);
    tap(&mut rt, "open-many-open");
    assert_eq!(open_many_asks(&rt), None, "Open closes it");
    assert_eq!(shown.calls().len(), before + 11, "all eleven opened, one each");
    // Return is its default.
    shortcut(&mut rt, OnTorrents::Open);
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    settle(&mut rt);
    assert_eq!(shown.calls().len(), before + 22, "Return in the dialog opens");
}

/// The dialog lists the first five of the twelve by name and says how many more; its buttons are
/// Cancel and "Open 12", the default rightmost.
#[test]
fn the_open_dialog_lists_five_names_then_how_many_more() {
    let (mut rt, _) = all_selected(12);
    shortcut(&mut rt, OnTorrents::Open);
    assert_eq!(open_many_asks(&rt).as_deref(), Some("Open 12 torrents?"));
    let body = texts(&rt, "open-many-body");
    assert_eq!(body.len(), 6, "{body:?}");
    assert_eq!(body[5], "+7 more");
    let x = |key: &str| rt.find(key).expect(key).0;
    assert!(x("open-many-cancel") < x("open-many-open"), "Cancel, then the default");
    assert_eq!(texts(&rt, "open-many-open"), ["Open 12"]);
    assert_eq!(texts(&rt, "open-many-cancel"), ["Cancel"]);
}

#[test]
fn cmd_backspace_deletes_at_once_and_backspace_removes_at_once() {
    let service = with_an_album();
    let probe = service.probe();
    let mut rt = app(service);
    tap(&mut rt, "rows/0");
    shortcut(&mut rt, OnTorrents::Delete);
    assert_eq!(probe.commands(), [(vec![0], TorrentCommand::Delete)], "a Delete, not a Remove, and no confirmation");
    assert_eq!(rt.state.torrents.iter().map(|t| t.id).collect::<Vec<_>>(), [1], "deleted");
    tap(&mut rt, "rows/1");
    shortcut(&mut rt, OnTorrents::Remove);
    assert_eq!(probe.commands().last(), Some(&(vec![1], TorrentCommand::Remove)), "a Remove, not a Delete");
    assert!(rt.state.torrents.is_empty(), "removed at once");
}

/// A Delete that takes its time leaves the list at once (#190), and is told once it's done.
#[test]
fn a_slow_delete_leaves_the_list_at_once() {
    let mut rt = app(with_an_album().trash_takes(1.0));
    tap(&mut rt, "rows/0");
    shortcut(&mut rt, OnTorrents::Delete);
    settle(&mut rt);
    assert_eq!(rt.state.torrents.iter().map(|t| t.id).collect::<Vec<_>>(), [1], "gone at once");
    let before = rt.state.bar.entries().len();
    for _ in 0..70 {
        rt.frame(FRAME);
    }
    settle(&mut rt);
    assert_eq!(rt.state.torrents.iter().map(|t| t.id).collect::<Vec<_>>(), [1], "deleted");
    assert_eq!(rt.state.bar.entries().len(), before + 1, "told once it's done");
}

/// B2 of #217's review, #468: ⌘Z on a Delete under way lists the torrent again at once, as it was.
/// While the Delete is rolled back its commands are greyed in its row menu and out of the palette
/// (nothing waits behind a put-back); once it's back they're on again, and a Pause, a Check and a
/// Cancel check run as on any torrent, with nothing refused.
#[test]
fn a_torrents_commands_are_off_while_cmd_z_rolls_back_its_delete() {
    let mut rt = app(with_an_album().trash_takes(2.0).undo_takes(1.0));
    tap(&mut rt, "rows/0");
    let was = find_torrent(&rt, 0).status.clone();
    shortcut(&mut rt, OnTorrents::Delete);
    settle(&mut rt);
    assert!(rt.state.torrents.iter().all(|t| t.id != 0), "gone at once");
    shortcut(&mut rt, InApp::Undo);
    settle(&mut rt);
    assert_eq!(find_torrent(&rt, 0).status, was, "back as it was");
    right_click_row(&mut rt, 0);
    let offered = crate::commands::on_torrents_offered(&rt.state);
    let greyed = |c| offered.iter().any(|(x, o)| *x == c && o.comes_back());
    assert!([OnTorrents::Pause, OnTorrents::Check, OnTorrents::Remove, OnTorrents::Delete].into_iter().all(greyed), "{offered:?}");
    assert!(!crate::commands::on_torrents(&rt.state).contains(&OnTorrents::Pause), "not in the palette");
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    settle(&mut rt);
    wait(&mut rt, 4.0);
    row_pick(&mut rt, 0, "Pause");
    settle(&mut rt);
    assert_eq!(find_torrent(&rt, 0).status, Status::Paused, "back: its Pause runs");
    row_pick(&mut rt, 0, "Check");
    settle(&mut rt);
    assert_eq!(find_torrent(&rt, 0).status, Status::Checking);
    row_pick(&mut rt, 0, "Cancel check");
    settle(&mut rt);
    assert_eq!(find_torrent(&rt, 0).status, Status::Paused, "as before its Check");
    assert!(!rt.state.bar.entries().iter().any(|e| e.notice.severity == crate::notice::Severity::Error), "nothing refused them");
}

/// S2 of #217's re-review, #468's review: an undo that can't bring its torrent back takes its row
/// away again, with one notice saying why. Nothing of it stays being put back: while it was, the
/// service refused its commands as such; once refused, a command for it is refused as for a torrent
/// not in the list.
#[test]
fn an_undo_that_fails_takes_its_row_away_with_one_notice() {
    let mut rt = app(with_an_album().undo_refusing("a").undo_takes(1.0));
    tap(&mut rt, "rows/0");
    shortcut(&mut rt, OnTorrents::Delete);
    settle(&mut rt);
    shortcut(&mut rt, InApp::Undo);
    settle(&mut rt);
    assert!(crate::commands::put_back(find_torrent(&rt, 0)), "back at once, being put back");
    let pause = |rt: &mut Runtime<Phantom>| {
        let said: std::sync::Arc<std::sync::Mutex<Option<String>>> = Default::default();
        let answer = said.clone();
        rt.update(move |s, _| {
            let done: crate::service::Done<Vec<(TorrentId, client::Failure)>> =
                Box::new(move |_, failed, _| *answer.lock().unwrap() = Some(format!("{failed:?}")));
            s.service.command(&[0], proto::TorrentCommand::Pause, done);
        });
        settle(rt);
        said.lock().unwrap().clone().unwrap_or_default()
    };
    assert!(pause(&mut rt).contains("BeingPutBack"), "refused while it's put back");
    wait(&mut rt, 2.0);
    assert!(rt.state.torrents.iter().all(|t| t.id != 0), "gone again: its undo was refused");
    let errors: Vec<String> = rt
        .state
        .bar
        .entries()
        .iter()
        .filter(|e| e.notice.severity == crate::notice::Severity::Error)
        .map(|e| e.notice.short.to_string())
        .collect();
    assert!(matches!(&errors[..], [one] if one.starts_with("Couldn't")), "one notice, saying why: {errors:?}");
    let refused = pause(&mut rt);
    assert!(refused.contains("NotInList") && !refused.contains("BeingPutBack"), "not in the list: {refused}");
}

/// #195: a torrent partly deleted while Unchecked shows no progress either, as the engine's.
#[test]
fn a_torrent_partly_deleted_while_unchecked_shows_no_progress() {
    let mut unchecked = torrent(0, "a");
    unchecked.status = Status::Unchecked;
    let mut rt = app(MemoryService::new().with_torrents(vec![unchecked]).trash_partly("a"));
    tap(&mut rt, "rows/0");
    settle(&mut rt);
    assert_eq!(find_torrent(&rt, 0).status, Status::Unchecked);
    shortcut(&mut rt, OnTorrents::Delete);
    settle(&mut rt);
    let t = find_torrent(&rt, 0);
    assert!(matches!(t.status, Status::Error { failure: proto::TorrentFailure::NotTrashed { .. } }), "partly deleted: {:?}", t.status);
    assert_eq!(t.content.unwrap().progress_bytes, None, "no number still");
}

/// A Delete of several goes to every one; those the Trash refused show together, as one entry.
#[test]
fn a_delete_of_several_reports_its_failures_together() {
    let service =
        MemoryService::new().with_torrents(vec![torrent(0, "a"), torrent(1, "b"), torrent(2, "c")]).trash_refusing("a").trash_refusing("c");
    let mut rt = app(service);
    tap(&mut rt, "rows/0");
    rt.key(KeyEvent { key: Key::Command('a'), mods: Mods { cmd: true, ..Default::default() } });
    settle(&mut rt);
    shortcut(&mut rt, OnTorrents::Delete);
    settle(&mut rt);
    assert_eq!(rt.state.torrents.iter().map(|t| t.id).collect::<Vec<_>>(), [0, 2], "b went; a and c stay as they were");
    let entries = listed(&mut rt);
    assert_eq!(entries.len(), 1, "one entry: {entries:?}");
    assert_eq!(entries[0][0], "Couldn't delete 2 of 3");
    let list = &entries[0];
    for name in ["a", "c"] {
        let at = list.iter().position(|l| l == name).unwrap_or_else(|| panic!("{name} named: {entries:?}"));
        assert_eq!(list[at + 1], "It's locked", "its reason, the system's words, under it: {entries:?}");
        assert_eq!(list[at + 2], "Still at:", "{entries:?}");
        assert!(Path::new(&list[at + 3]).is_absolute(), "the path on a line of its own: {entries:?}");
    }
}

/// Remove's key (⌫ on macOS, Delete elsewhere) in the link field is the field's.
#[test]
fn backspace_in_the_link_field_edits_the_text() {
    let mut rt = app(with_an_album());
    tap(&mut rt, "rows/0");
    tap(&mut rt, "magnet-field");
    rt.paste("ab");
    rt.key(KeyEvent { key: Key::Left, mods: Mods::default() });
    shortcut(&mut rt, OnTorrents::Remove);
    assert_eq!(rt.state.magnet.text, if cfg!(target_os = "macos") { "b" } else { "a" }, "the character before the caret, or after it");
    assert_eq!(rt.state.torrents.len(), 2, "the field's, not Remove");
}

#[test]
fn the_row_menu_shows_each_items_shortcut() {
    let mut rt = app(with_an_album());
    tap(&mut rt, "rows/1");
    settle(&mut rt);
    right_click_row(&mut rt, 1);
    generated::assert_labels_aligned(&rt, "row-menu");
    let elements = rt.elements();
    let hint = |label: &str| {
        let item =
            elements.iter().find(|e| e.role == "menuitem" && e.label.as_deref() == Some(label)).unwrap_or_else(|| panic!("no {label}"));
        let inside = format!("{}/", item.path);
        elements.iter().filter(|e| e.path.starts_with(&inside)).filter_map(|e| e.text.clone()).find(|t| t != label)
    };
    assert_eq!(hint("Open"), Some(shortcuts::shown("⌘O")));
    assert_eq!(hint(REVEAL), Some(shortcuts::shown("⇧⌘O")));
    // Remove's and Delete's keys are other ones off macOS: `shortcuts`' tests spell them.
    assert_eq!(hint("Remove (keep files)"), Some(shortcuts::hint(OnTorrents::Remove)));
    assert_eq!(hint(concat!("Delete (files to the ", client::trash!(), ")")), Some(shortcuts::hint(OnTorrents::Delete)));
    assert_eq!(hint("Pause"), Some(shortcuts::shown("Space")));
    assert_eq!(hint("Check"), None);
}

/// A point in the padding of torrent `id`'s `column` cell, left of what it shows: no cell's own
/// element is under it, only the row's.
fn row_padding(rt: &Runtime<Phantom>, id: TorrentId, column: &str) -> (f32, f32) {
    let ([x, y, _, h], _) = rt.presented(&format!("rows/{id}/{column}")).unwrap_or_else(|| panic!("no row {id}"));
    (x + 2.0, y + h / 2.0)
}

/// Right-clicks the padding of torrent `id`'s `column` cell.
fn right_click_padding(rt: &mut Runtime<Phantom>, id: TorrentId, column: &str) {
    let (x, y) = row_padding(rt, id, column);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(rt);
}

/// A right-click anywhere in a row opens its menu, in a cell's padding as on its text.
#[test]
fn a_right_click_on_a_rows_padding_opens_its_menu() {
    let mut rt = app(with_an_album());
    for column in ["name", "size", "toggle"] {
        right_click_padding(&mut rt, 1, column);
        assert!(drawn_menu(&rt, "row-menu").is_some(), "a row menu, from the padding of {column}");
        assert_eq!(selected_torrents(&rt.state.table), [1], "of row 1");
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        settle(&mut rt);
    }
}

/// A right-click on a row that isn't selected selects it alone; on one that is, the selection
/// stays, all of it.
#[test]
fn a_right_click_selects_its_row_unless_it_is_selected() {
    let mut rt = app(MemoryService::new().with_torrents(vec![torrent(0, "a"), torrent(1, "b"), torrent(2, "c")]));
    tap(&mut rt, "rows/0");
    rt.key(shift(Key::Down));
    settle(&mut rt);
    let mut both = selected_torrents(&rt.state.table);
    both.sort();
    assert_eq!(both, [0, 1], "two selected");
    right_click_padding(&mut rt, 1, "name");
    assert!(drawn_menu(&rt, "row-menu").is_some());
    let mut kept = selected_torrents(&rt.state.table);
    kept.sort();
    assert_eq!(kept, [0, 1], "a selected row keeps the selection");
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    settle(&mut rt);
    right_click_padding(&mut rt, 2, "name");
    assert!(drawn_menu(&rt, "row-menu").is_some());
    assert_eq!(selected_torrents(&rt.state.table), [2], "another row is selected alone");
}

/// VoiceOver's Show Context Menu on a row opens its menu, selecting it as a right-click does.
#[test]
fn a_row_offers_show_context_menu() {
    let mut rt = app(with_an_album());
    fn node<'a>(v: &'a serde_json::Value, role: &str, key: &str) -> Option<&'a serde_json::Value> {
        if v["role"] == role && v["key"] == key {
            return Some(v);
        }
        v["children"].as_array()?.iter().find_map(|c| node(c, role, key))
    }
    let tree = serde_json::from_str(&rt.accessibility_json().to_string()).expect("JSON");
    let row = node(&tree, "row", "1").expect("row 1 in the accessibility tree");
    let actions = row["actions"].as_array().expect("its actions");
    assert!(actions.iter().any(|a| a == "context-menu"), "Show Context Menu: {actions:?}");
    assert!(rt.accessibility_action("1", rune::rune_a11y::Action::ShowContextMenu, None));
    settle(&mut rt);
    assert!(drawn_menu(&rt, "row-menu").is_some(), "the row's menu");
    assert_eq!(selected_torrents(&rt.state.table), [1]);
}

#[test]
fn add_file_picks_a_torrent_file_and_adds_it_from_its_button_or_shift_cmd_a() {
    let mut rt = app(MemoryService::new());
    let help = rt.elements().into_iter().find(|e| e.path.ends_with("add-file")).and_then(|e| e.help);
    assert_eq!(help.as_deref(), Some(format!("Add a .torrent file ({})", shortcuts::shown("⇧⌘A")).as_str()));
    tap(&mut rt, "add-file");
    let (kind, options) = rt.file_dialog().expect("a picker");
    assert_eq!((kind, options.title.as_str()), (rune::FileDialogKind::Open, "Add torrent file"));
    rt.resolve_file_dialog(Some("/tmp/Sintel.torrent".into())).unwrap();
    settle(&mut rt);
    assert_eq!(rt.state.torrents.iter().map(|t| t.display_name()).collect::<Vec<_>>(), ["Sintel"]);
    shortcut(&mut rt, InApp::AddFile);
    assert!(rt.file_dialog().is_some(), "⇧⌘A opens it too");
    rt.resolve_file_dialog(None).unwrap();
}

/// The service's settings reset at its start come with its snapshots, and show as a warning once.
#[test]
fn settings_the_service_reset_show_from_its_snapshot() {
    let mut rt = app(MemoryService::new().with_reset(&["upnp"]));
    settle(&mut rt);
    let notice = rt.state.bar.newest().cloned().expect("a notice");
    assert_eq!(notice.short, client::display::settings::settings_reset_line());
    let id = rt.state.bar.entries()[0].id;
    rt.state.bar.dismiss(id);
    wait(&mut rt, 1.0);
    assert!(rt.state.bar.newest().is_none(), "told of once");
}

/// A saved theme's name is the user's: the settings-reset line says "a saved theme", the
/// list has the name.
#[test]
fn a_reset_of_a_saved_theme_names_it_in_the_list_not_the_line() {
    let reset = [r#"saved_presets."Calm Evenings With A Long Name".dark"#.to_owned(), "upnp".to_owned()];
    let notice = crate::model::settings::reset_notice(&reset, "gui.json").expect("a reset");
    assert_eq!(notice.short, "Invalid settings were reset");
    let mut rt = app(MemoryService::new());
    rt.update(move |s, _| s.bar.tell(notice.clone()));
    settle(&mut rt);
    let id = rt.state.bar.entries()[0].id;
    generated::show_notice(&mut rt, id);
    let list = generated::texts_under(&rt, &format!("notice/{id}")).join("\n");
    assert!(list.contains("Style in Dark of Calm Evenings With A Long Name"), "{list}");
}

/// Examples, not properties: a notice's buttons are closures, which can't be generated or
/// compared, so they're checked through what's drawn (#120, #87): the list shows the notice's line,
/// what it lists, and its buttons, the first the default, each pressed like any button.
#[test]
fn a_notice_prints_its_short_line_and_the_list_draws_its_buttons() {
    use crate::notice::{Notice, NoticeAction};

    assert_eq!(format!("{:?}", Notice::new("3 settings were reset")), "Notice(\"3 settings were reset\")");
    assert!(!Notice::new("x").has_list());
    let mut rt = app(MemoryService::new());
    let actions = vec![NoticeAction::new(REVEAL, |s: &mut Phantom| s.bar.tell(Notice::new("Revealed")))];
    let told = Notice::warning("Settings reset").with_text("Your settings file was unreadable.").with_actions(actions);
    rt.update(move |s, _| s.bar.tell(told.clone()));
    settle(&mut rt);
    tap(&mut rt, "notice-text");
    let id = rt.state.bar.entries()[0].id;
    assert_eq!(texts(&rt, &format!("notice/{id}")), vec!["Settings reset", "Your settings file was unreadable.", REVEAL]);
    tap(&mut rt, "notice-action/0");
    assert_eq!(notice(&rt), Some("Revealed"), "the action runs on the state");
}

/// An example, not a property: colors are what's drawn, which only a comparison of draws
/// shows. The status bar's words are in the text's color whatever the severity; a warning and an
/// error have a mark before them, a receipt none (#87).
#[test]
fn the_status_bar_shows_a_notice_s_severity_in_a_mark_not_in_its_words() {
    use crate::notice::Notice;
    let mut colors = Vec::new();
    let mut marks = Vec::new();
    for notice in [Notice::new("Same words"), Notice::warning("Same words"), Notice::error("Same words")] {
        let mut rt = app(MemoryService::new());
        rt.update(move |s, _| s.bar.tell(notice.clone()));
        settle(&mut rt);
        colors.push(text_color(&rt, "notice", "Same words"));
        marks.push(rt.find("notice-mark").is_some());
    }
    assert!(colors[0] == colors[1] && colors[1] == colors[2], "{colors:?}");
    assert_eq!(marks, [false, true, true]);
}

/// An example, not a property, for the reason above: the settings-reset notice explains; its
/// Reveal in Finder shows the copy of the file as it was, and its Open settings opens the sheet on
/// the tab of the setting reset (#72).
#[test]
fn the_settings_reset_notice_reveals_the_copy_and_opens_settings_on_the_tab_of_what_was_reset() {
    use crate::model::settings::{Tab, reset_notice};
    use crate::platform::{Show, Shown};

    fn reset() -> crate::notice::Notice {
        reset_notice(&["app_icon".into()], "gui.json").expect("one was reset")
    }
    assert!(reset_notice(&[], "gui.json").is_none());
    assert_eq!(reset().short, "Invalid settings were reset", "the line in fixed words, the settings named in the list");
    let (to_settings, inbox) = windows::link(|| {});
    let mut rt = app(MemoryService::new());
    rt.state.settings = to_settings;
    rt.update(|s, _| s.bar.tell(reset()));
    settle(&mut rt);
    tap(&mut rt, "notice-text");
    let id = rt.state.bar.entries()[0].id;
    let drawn = texts(&rt, &format!("notice/{id}"));
    assert_eq!(
        drawn[1..4],
        ["Reset to the default:", "App icon", "Kept as gui.invalid.json"],
        "what was reset, and where the file is kept"
    );
    assert_eq!(drawn[4..], ["Open settings", REVEAL]);
    let shown = Shown::default();
    rt.state.desktop = Box::new(shown.clone());
    tap(&mut rt, "notice-action/1");
    assert_eq!(shown.all(), vec![(proto::files::data_dir().join("gui.invalid.json"), Show::Reveal)]);
    tap(&mut rt, "notice-action/0");
    // What it asked of Settings, run there.
    let settings = SettingsWindow::new(Rc::default(), Default::default(), AppIcon::default(), windows::detached(), inbox, Window::none());
    let mut settings = Runtime::new(settings, views::settings::view, crate::SETTINGS_SIZE, Env { system_dark: true, scale: 2.0 });
    settings.poll = Some(crate::settings_poll);
    settings.frame(0.0);
    assert_eq!(settings.state.sheet.as_ref().map(|sheet| sheet.tab), Some(Tab::Appearance));
}

/// The path of the element focused now, if any.
fn focus_path<S: 'static>(rt: &Runtime<S>) -> Option<String> {
    rt.elements().into_iter().find(|e| e.focused && !e.exiting).map(|e| e.path)
}

/// A click on Add, then the focus goes nowhere before the add lands (a click on the window's
/// background, Escape out of something): the field doesn't take it back, as it isn't Add's to
/// give. (Found by the generated test, which had `Parked` survive a blur.)
#[test]
fn the_link_field_does_not_take_the_focus_the_person_dropped_while_an_add_was_on_its_way() {
    let service = MemoryService::new().adds_after(0.5, 0.5).with_default_destination(Some("/srv/torrents".into()));
    let mut rt = app(service);
    tap(&mut rt, "magnet-field");
    rt.paste(MAGNET);
    settle(&mut rt);
    tap(&mut rt, "add");
    rt.update(|_, tx| tx.blur());
    rt.frame(0.0);
    for _ in 0..60 {
        rt.frame(FRAME);
    }
    assert_eq!(rt.state.torrents.len(), 1, "the add landed");
    assert_eq!(focus_path(&rt), None);
}

/// A click on Add, then a row's menu opened and closed again before the add lands: the menu gives
/// the focus back to Add, so the link field takes it as the add lands. (Found by the generated
/// test, which had the menu count as the person moving the focus.)
#[test]
fn a_row_menu_opened_and_closed_while_an_add_is_on_its_way_leaves_the_focus_on_add() {
    let service = with_an_album().adds_after(0.5, 0.5).with_default_destination(Some("/srv/torrents".into()));
    let mut rt = app(service);
    tap(&mut rt, "magnet-field");
    rt.paste(MAGNET);
    settle(&mut rt);
    tap(&mut rt, "add");
    assert!(focus_path(&rt).is_some_and(|p| p.ends_with("add/#0")), "the click left the focus on Add");
    right_click_row(&mut rt, 0);
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    settle(&mut rt);
    assert!(focus_path(&rt).is_some_and(|p| p.ends_with("add/#0")), "the menu gave the focus back to Add");
    for _ in 0..60 {
        rt.frame(FRAME);
    }
    assert_eq!(rt.state.torrents.len(), 3, "the add landed");
    assert!(focus_path(&rt).is_some_and(|p| p.contains("magnet-field")), "the field took the focus: {:?}", focus_path(&rt));
}

/// A click on Add, then a row's menu read for the shortcut of Open and closed, the focus taken off
/// the field (as the generated test does, to press the shortcut), and Open pressed, all before the
/// add lands: the focus is nowhere with Add on, so it's not Add's to give, and the field doesn't
/// take it. (Found by the generated test, which counted a `Hint` leave as a menu that gives the
/// focus back to Add.)
#[test]
fn a_shortcut_pressed_with_the_focus_dropped_while_an_add_is_on_its_way_leaves_it_there() {
    let service = with_an_album().adds_after(0.5, 0.5).with_default_destination(Some("/srv/torrents".into()));
    let mut rt = app(service);
    tap(&mut rt, "magnet-field");
    rt.paste(MAGNET);
    settle(&mut rt);
    tap(&mut rt, "add");
    right_click_row(&mut rt, 0);
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    settle(&mut rt);
    rt.update(|_, tx| tx.blur());
    rt.key(shortcuts::keys(OnTorrents::Open)[0].event());
    settle(&mut rt);
    for _ in 0..60 {
        rt.frame(FRAME);
    }
    assert_eq!(rt.state.torrents.len(), 3, "the add landed");
    assert_eq!(focus_path(&rt), None);
}

/// A click on Add, then a click on a file's priority with no pane open: nothing is there to
/// click, so nothing takes the focus, and the field takes it from Add as the add lands. (Found by
/// the generated test, which had that click count as the person moving the focus.)
#[test]
fn a_click_on_a_files_priority_with_no_pane_open_while_an_add_is_on_its_way_leaves_the_focus_on_add() {
    let service = with_an_album().adds_after(0.5, 0.5).with_default_destination(Some("/srv/torrents".into()));
    let mut rt = app(service);
    tap(&mut rt, "magnet-field");
    rt.paste(MAGNET);
    settle(&mut rt);
    tap(&mut rt, "add");
    assert!(focus_path(&rt).is_some_and(|p| p.ends_with("add/#0")), "the click left the focus on Add");
    assert!(rt.find("files/viewport/rows/0/priority").is_none(), "no pane is open");
    generated::press(&mut rt, "files/viewport/rows/0/priority");
    assert!(focus_path(&rt).is_some_and(|p| p.ends_with("add/#0")), "the click moved no focus");
    for _ in 0..60 {
        rt.frame(FRAME);
    }
    assert_eq!(rt.state.torrents.len(), 3, "the add landed");
    assert!(focus_path(&rt).is_some_and(|p| p.contains("magnet-field")), "the field took the focus: {:?}", focus_path(&rt));
}

/// A torrent removed from inside its own pane, with the files focused: the pane goes with it, and
/// the focus goes to the list while another torrent is there to focus, else (an empty list shows
/// no list) nowhere (#364).
#[test]
fn a_removed_torrent_leaves_the_focus_on_the_list_if_one_is_left() {
    let focused =
        |rt: &Runtime<Phantom>| -> Vec<String> { rt.elements().into_iter().filter(|e| e.focused && !e.exiting).map(|e| e.path).collect() };
    let mut rt = app(with_an_album());
    tap(&mut rt, "rows/1");
    settle(&mut rt);
    tap(&mut rt, "files/viewport/rows/0");
    assert!(focused(&rt).iter().any(|p| p.contains("files")), "the files have the focus");
    rt.update(|s, tx| crate::commands::run_on_torrents(s, OnTorrents::Remove, &crate::model::selection(s), tx));
    settle(&mut rt);
    assert_eq!(rt.state.table.selected_len(), 0, "no torrent is selected");
    assert_eq!(focused(&rt), ["kit-root/app/body/list/table"], "the list has the focus");

    // The last one removed: no list to take it.
    tap(&mut rt, "rows/0");
    shortcut(&mut rt, OnTorrents::Remove);
    assert!(rt.state.torrents.is_empty());
    assert_eq!(focused(&rt), Vec::<String>::new(), "nowhere");
}

/// What had the focus going (a notice dismissed from its popover or by its own Undo, the rename
/// field done) leaves it nowhere, not on a neighbour (the file list, say), where the next ⌘⌫ would
/// act on files (#381).
#[test]
fn what_leaves_with_the_focus_hands_it_to_no_neighbour() {
    use crate::notice::{Notice, NoticeAction};
    let focused =
        |rt: &Runtime<Phantom>| -> Vec<String> { rt.elements().into_iter().filter(|e| e.focused && !e.exiting).map(|e| e.path).collect() };
    let nowhere = |rt: &Runtime<Phantom>, why: &str| assert_eq!(focused(rt), Vec::<String>::new(), "{why}");
    let open = || {
        let mut rt = app(with_an_album());
        tap(&mut rt, "rows/1");
        settle(&mut rt);
        assert!(rt.find("files").is_some(), "the pane shows its files");
        rt
    };

    let mut rt = open();
    rt.update(|s, _| s.bar.tell(Notice::new("One")));
    rt.update(|s, _| s.bar.tell(Notice::new("Two")));
    settle(&mut rt);
    tap(&mut rt, "notice-text");
    tap(&mut rt, "notice-dismiss-all");
    settle(&mut rt);
    nowhere(&rt, "Dismiss all");

    let mut rt = open();
    rt.update(|s, _| {
        let undo = NoticeAction::new("Undo", |s: &mut Phantom| s.bar.dismiss_all());
        s.bar.tell(Notice::new("Removed").with_actions(vec![undo]));
    });
    settle(&mut rt);
    tap(&mut rt, "notice-text");
    tap(&mut rt, "notice-action/0");
    settle(&mut rt);
    nowhere(&rt, "a notice's button that dismisses it");

    for key in [Key::Enter, Key::Escape] {
        let mut rt = open();
        rt.update(|s, tx| crate::commands::run_on_torrents(s, OnTorrents::Rename, &crate::model::selection(s), tx));
        settle(&mut rt);
        assert!(focused(&rt).iter().any(|p| p.contains("rename-field")), "the field has the focus");
        rt.key(KeyEvent { key: key.clone(), mods: Mods::default() });
        settle(&mut rt);
        assert!(rt.find("rename-field").is_none(), "{key:?} closes it");
        nowhere(&rt, "the rename field, done");
    }

    // The palette, after a Tab in it: back where the focus was, or nowhere.
    let leave: [Route; 3] = [
        ("Escape", |rt| rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() })),
        ("Return", |rt| rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() })),
        ("a click outside", |rt| {
            rt.pointer_down(4.0, 500.0);
            rt.pointer_up(4.0, 500.0);
        }),
    ];
    for (how, leave) in leave {
        for list in [false, true] {
            let mut rt = open();
            rt.update(move |_, tx| if list { tx.focus("table", false) } else { tx.blur() });
            settle(&mut rt);
            let before = focused(&rt);
            assert_eq!(before.is_empty(), !list);
            rt.update(|s, _| {
                crate::model::palette::open(s);
                // What Return runs does nothing of its own to the focus.
                s.palette.query.text = "Pause".into();
            });
            settle(&mut rt);
            rt.key(KeyEvent { key: Key::Tab, mods: Mods::default() });
            settle(&mut rt);
            leave(&mut rt);
            settle(&mut rt);
            assert!(!rt.state.palette.is_open(), "{how} closes it");
            assert_eq!(focused(&rt), before, "the palette, closed by {how}");
        }
    }
}

/// A restart's first snapshot is sent at once, not held for `SNAPSHOTS_EVERY` since the last: the
/// real service sends a new epoch's first as soon as it has it.
#[test]
fn a_restarts_snapshot_is_not_held() {
    let torrents = vec![crate::scenes::t(0, "T0", Status::Downloading, 0, 1 << 30, 0, 0, 0)];
    let service = MemoryService::new().with_torrents(torrents);
    let (disk, probe) = (service.disk(), service.probe());
    let mut rt = app(service);
    streamed(&mut rt, &probe);
    let (before, epoch) = (probe.streamed(), probe.latest().map(|s| s.epoch));
    disk.change(crate::service::DiskChange::Restarted);
    // One frame, far short of `SNAPSHOTS_EVERY`.
    rt.frame(FRAME);
    assert!(probe.streamed() > before, "the restart's snapshot was held");
    assert_ne!(probe.latest().map(|s| s.epoch), epoch, "it is of a new epoch");
}

/// What the tooltip says once the pointer rests on the middle of `rect`, if there's one.
fn hovered(rt: &mut Runtime<Phantom>, [x, y, w, h]: [f32; 4]) -> Option<String> {
    rt.pointer_leave();
    settle(rt);
    rt.pointer_move(x + w / 2.0, y + h / 2.0);
    for _ in 0..60 {
        rt.frame(FRAME);
    }
    rt.help_tooltip().map(|(text, _)| text.to_owned())
}
