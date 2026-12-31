//! A window draws a frame only when something asks for one, unlike the other tests, which draw
//! every frame: what a style draws as it's hovered starts at once in a window that was asleep
//! (#1370), the first time and after another app was in front, in every style. What moves bars do in
//! such a window is in [`super::progress`].

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use rune::{Runtime, Waker};

use super::progress::{in_style, long_list};
use super::{FRAME, app, desk, settle, torrent, wait};
use crate::model::Phantom;
use crate::model::settings::{SettingsWindow, Tab};
use crate::service::MemoryService;
use crate::style::theme::Appearance;
use crate::style::thieves::THIEVES;
use crate::style::{AppStyle, ThemeHalf, begun, styles};
use crate::ui::Locals;

/// How soon a hover shows: well before a tooltip's timer, whose frame would start it too.
const SOON: f64 = 0.2;

/// A window drawn as Rune's host draws it: a frame when the runtime asks for the next one, one of
/// its timers is due or the window is woken, and none otherwise.
pub(super) struct Asleep<S: 'static> {
    pub rt: Runtime<S>,
    woken: Arc<AtomicBool>,
    /// The last frame moved something: the next comes at once.
    animating: bool,
}

impl<S: 'static> Asleep<S> {
    /// `rt`'s window, woken as `main` wires it, `secs` after it was last handed something. Its background stands
    /// still ([`super::stars`] has it move). It's in front, as a window starts.
    pub fn new(rt: Runtime<S>, secs: f64, locals: impl Fn(&S) -> &Locals) -> Self {
        let woken = Arc::new(AtomicBool::new(false));
        let wakes = woken.clone();
        let wake: Waker = Arc::new(move || wakes.store(true, Ordering::Relaxed));
        locals(&rt.state).wake_with(wake);
        locals(&rt.state).hold_turning(true);
        let mut window = Self { rt, woken, animating: false };
        window.rt.window_focus(true);
        window.handle();
        window.pass(secs);
        window
    }

    /// The frame that what reaches the window (input, the service's news) asks for.
    pub fn handle(&mut self) {
        self.animating = self.rt.frame(FRAME);
    }

    /// `secs` go by. Returns how many frames the window draws by itself.
    pub fn pass(&mut self, secs: f64) -> usize {
        let (end, mut frames) = (self.rt.clock() + secs, 0);
        loop {
            let at_once = self.woken.swap(false, Ordering::Relaxed) || self.animating;
            let wait = if at_once || self.rt.has_pending_input() || self.rt.live_pending() {
                FRAME
            } else {
                self.rt.next_wake().map_or(f64::INFINITY, |due| due.as_secs_f64().max(FRAME))
            };
            if self.rt.clock() + wait > end {
                return frames;
            }
            self.animating = self.rt.frame(wait);
            frames += 1;
        }
    }

    pub fn pixels(&mut self) -> Vec<u8> {
        self.rt.capture_subtree_pixels("kit-root").expect("the window draws on the CPU").rgba().to_vec()
    }

    /// The middle of the element whose path ends with `key`.
    pub fn middle(&self, key: &str) -> (f32, f32) {
        let suffix = format!("/{key}");
        let e = self.rt.elements().into_iter().find(|e| !e.exiting && e.path.ends_with(&suffix));
        let [x, y, w, h] = e.unwrap_or_else(|| panic!("no {key:?}")).rect;
        (x + w / 2.0, y + h / 2.0)
    }

    /// `key` hovered shows it soon, then again back from another app.
    fn hovers(&mut self, key: &str, at: &str) {
        let (x, y) = self.middle(key);
        for when in ["the first time", "back from another app"] {
            assert!(self.pass(1.0) < 5, "{at}: asleep before {key} is hovered {when}");
            let rest = self.pixels();
            self.rt.pointer_move(x, y);
            self.handle();
            let frames = self.pass(SOON);
            assert!(self.pixels() != rest, "{at}: {key} hovered {when} draws as at rest after {frames} frames");
            self.rt.pointer_leave();
            self.handle();
            for front in [false, true] {
                self.rt.window_focus(front);
                self.handle();
                self.pass(1.0);
            }
        }
    }
}

fn every_style() -> impl Iterator<Item = &'static dyn AppStyle> {
    styles().iter().chain(begun()).copied()
}

/// Both windows in `style`: two torrents that are done, whose bar stands still in every style, a service with nothing to
/// send, and Settings on Network.
fn windows(style: &'static dyn AppStyle) -> (Asleep<Phantom>, Asleep<SettingsWindow>) {
    let done = |id, name| proto::TorrentInfo {
        status: proto::Status::Done { reached: None },
        content: Some(proto::Content { size_bytes: 1 << 30, full_size_bytes: 1 << 30, progress_bytes: Some(1 << 30) }),
        download_bytes_per_sec: 0,
        ..torrent(id, name)
    };
    let mut d = desk(MemoryService::new().with_torrents(vec![done(0, "a"), done(1, "b")]).paused());
    d.main.state.looks.borrow_mut().set(Appearance::Dark, ThemeHalf::defaults(style));
    d.settle();
    crate::model::settings::open(&mut d.settings.state);
    crate::model::settings::show_tab(&mut d.settings.state, Tab::Network);
    d.settle();
    settle(&mut d.main);
    (Asleep::new(d.main, 3.0, |s| &s.screen.locals), Asleep::new(d.settings, 3.0, |s| &s.locals))
}

#[test]
fn a_hover_shows_at_once_in_a_window_that_was_asleep() {
    for style in every_style() {
        let (mut main, mut settings) = windows(style);
        // On macOS the main menu is the system's menu bar.
        if cfg!(not(target_os = "macos")) {
            main.hovers("main-menu-button", style.id());
        }
        for key in ["add-file", "viewport/rows/0"] {
            main.hovers(key, style.id());
        }
        settings.hovers("upnp-switch", style.id());
    }
}

/// Nothing keeps a window drawing once what set off has landed.
#[test]
fn a_window_sleeps_again_once_its_springs_have_landed() {
    for style in every_style() {
        let (mut main, _) = windows(style);
        let (x, y) = main.middle("viewport/rows/0");
        main.rt.pointer_move(x, y);
        main.handle();
        main.pass(SOON);
        main.rt.pointer_leave();
        main.handle();
        main.pass(3.0);
        let frames = main.pass(1.0);
        assert!(frames < 5, "{}: {frames} frames in a second at rest", style.id());
    }
}

/// `rt`'s window with its first row chosen, the band landed.
fn chosen(mut rt: Runtime<Phantom>) -> Asleep<Phantom> {
    rt.update(|s, _| s.table.select("0"));
    wait(&mut rt, 2.0);
    Asleep::new(rt, 0.5, |s| &s.screen.locals)
}

/// A chosen row's cyan sliver never rests: it's painted again, and the view isn't built for it.
#[test]
fn a_chosen_rows_sliver_moves_without_building_the_view() {
    let mut rt = app(MemoryService::new().with_torrents(vec![torrent(0, "a"), torrent(1, "b")]).paused());
    in_style(&mut rt, &THIEVES);
    let mut window = chosen(rt);
    let built = window.rt.state.screen.locals.views();
    let mut last = window.pixels();
    for i in 0..20 {
        let frames = window.pass(0.1);
        assert!(frames >= 5, "the sliver moves: {frames} frames in 0.1 s");
        let now = window.pixels();
        assert!(now != last, "and is drawn otherwise at {i}");
        last = now;
    }
    assert_eq!(window.rt.state.screen.locals.views(), built, "the view isn't built again");

    window.rt.set_system_reduced_motion(true);
    window.handle();
    window.pass(1.0);
    assert_eq!(window.pass(1.0), 0, "it stands still under Reduce Motion");
    window.rt.set_system_reduced_motion(false);
    window.handle();
    assert!(window.pass(1.0) > 50, "it moves again");
    window.rt.update(|s, _| s.table.clear_selection());
    window.handle();
    window.pass(2.0);
    assert_eq!(window.pass(1.0), 0, "nothing chosen, the window sleeps");
}

/// A row steps in under the pointer frame by frame, and the view is built once for each row the
/// pointer reaches or leaves, not for each frame.
#[test]
fn a_hovered_row_moves_without_building_the_view() {
    let mut rt = app(MemoryService::new().with_torrents(vec![torrent(0, "a"), torrent(1, "b")]).paused());
    in_style(&mut rt, &THIEVES);
    let mut window = Asleep::new(rt, 3.0, |s| &s.screen.locals);
    let left =
        |w: &Asleep<Phantom>| w.rt.elements().into_iter().find(|e| !e.exiting && e.path.ends_with("/0/name")).expect("its name").rect[0];
    let (from, built) = (left(&window), window.rt.state.screen.locals.views());
    let (x, y) = window.middle("viewport/rows/0");
    window.rt.pointer_move(x, y);
    window.handle();
    let (mut at, mut steps) = (from, 0);
    for _ in 0..12 {
        window.pass(FRAME);
        steps += usize::from(left(&window) != at);
        at = left(&window);
    }
    assert!(steps >= 8, "its cells move frame by frame: {steps} of 12");
    window.pass(1.0);
    assert_eq!(left(&window) - from, 8.0, "and land 8 points in");
    let views = window.rt.state.screen.locals.views() - built;
    assert!(views <= 2, "the view is built for the hover, not for its frames: {views} times");
}

/// Two paused torrents in Phantom Thieves, asleep under Reduce Motion.
fn still() -> Asleep<Phantom> {
    let mut rt = app(MemoryService::new().with_torrents(vec![torrent(0, "a"), torrent(1, "b")]).paused());
    in_style(&mut rt, &THIEVES);
    rt.set_system_reduced_motion(true);
    Asleep::new(rt, 3.0, |s| &s.screen.locals)
}

fn cell(window: &Asleep<Phantom>, path: &str) -> [f32; 4] {
    window.rt.elements().into_iter().find(|e| !e.exiting && e.path.ends_with(path)).unwrap_or_else(|| panic!("no {path}")).rect
}

#[test]
fn under_reduce_motion_a_hovered_row_has_stepped_in_at_once() {
    let mut window = still();
    let from = cell(&window, "/0/name")[0];
    let (x, y) = window.middle("viewport/rows/0");
    window.rt.pointer_move(x, y);
    window.handle();
    window.pass(2.5 * FRAME);
    assert_eq!(cell(&window, "/0/name")[0] - from, 8.0);
}

/// Seen on the right of the row, as the band comes in from the left: in the Size cell, left of its
/// figure, whose ink fades to the band's on its own.
#[test]
fn under_reduce_motion_a_chosen_rows_band_is_whole_at_once() {
    let mut window = still();
    let [x, y, _, h] = cell(&window, "/0/size");
    let w = 24.0;
    let seen = |window: &mut Asleep<Phantom>| {
        let pixels = window.rt.capture_subtree_pixels("kit-root").expect("the window draws on the CPU");
        let across = pixels.size().0 as usize;
        let scale = across as f32 / window.rt.viewport().0;
        let at = |v: f32| (v * scale) as usize;
        (at(y)..at(y + h))
            .flat_map(|row| pixels.rgba()[4 * (row * across + at(x))..4 * (row * across + at(x + w))].to_vec())
            .collect::<Vec<u8>>()
    };
    let rest = seen(&mut window);
    window.rt.update(|s, _| s.table.select("0"));
    window.handle();
    window.pass(2.5 * FRAME);
    let shown = seen(&mut window);
    window.pass(1.0);
    assert!(shown != rest, "the band is drawn");
    assert!(seen(&mut window) == shown, "and is whole");
}

#[test]
fn a_chosen_rows_sliver_out_of_sight_draws_no_frames() {
    let mut window = chosen(long_list(200));
    assert!(window.pass(1.0) > 50, "in sight it moves");
    window.rt.wheel(400.0, 300.0, -1600.0);
    window.handle();
    window.pass(1.0);
    assert_eq!(window.pass(1.0), 0, "scrolled out of sight");
    window.rt.wheel(400.0, 300.0, 1600.0);
    window.handle();
    window.pass(1.0);
    assert!(window.pass(1.0) > 50, "back in sight it moves again");
    window.rt.set_live_visible(false);
    window.handle();
    window.handle();
    assert_eq!(window.pass(1.0), 0, "in a hidden window it doesn't");
}
