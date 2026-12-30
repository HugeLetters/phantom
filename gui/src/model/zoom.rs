//! The app's zoom (#1018): ⌘+, ⌘− and ⌘0 scale every window, for every style, as a browser's page
//! zoom does (`Cx::zoom`). One zoom for all windows, kept in `gui.json` under [`SETTING`] as a
//! percent, one of [`STEPS`]; not part of a Look, so no style or theme carries it.
//!
//! A zoomed view lays out in window points ÷ zoom, so a window's room in view points shrinks as
//! the zoom grows: at 200% a window behaves like one half its size. The styles assume at least
//! the smallest window the layout supports (`MAIN_MIN`, `SETTINGS_MIN`), so a window never
//! shows a zoom that would leave its view smaller than its own minimum ([`Zoom::shown`]). The
//! zoom kept is unchanged by this: the same window made larger shows it in full. (Rune can't
//! raise a window's minimum size once it's open, so growing the minimum with the zoom isn't an
//! option.)

use std::cell::Cell;
use std::path::Path;

use rune::Tx;
use serde::{Deserialize, Serialize};

use super::Phantom;
use crate::settings::file;
use crate::windows::Shared;

/// The key in `gui.json`.
pub const SETTING: &str = "zoom";

/// The zooms ⌘+ and ⌘− step through, in percent: a browser's.
pub const STEPS: [u16; 9] = [50, 75, 90, 100, 110, 125, 150, 175, 200];

/// The main window's smallest size, in window points: what its layout supports.
pub const MAIN_MIN: (f32, f32) = (640.0, 320.0);
/// Settings' smallest size.
pub const SETTINGS_MIN: (f32, f32) = (480.0, 320.0);

/// A zoom: one of [`STEPS`], as `gui.json` keeps it (a percent); anything else is invalid there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u16", into = "u16")]
pub struct Zoom(u16);

impl Default for Zoom {
    fn default() -> Self {
        Zoom::ACTUAL
    }
}

impl TryFrom<u16> for Zoom {
    type Error = String;
    fn try_from(percent: u16) -> Result<Self, String> {
        if STEPS.contains(&percent) { Ok(Zoom(percent)) } else { Err(format!("{percent} is no zoom step")) }
    }
}

impl From<Zoom> for u16 {
    fn from(zoom: Zoom) -> u16 {
        zoom.0
    }
}

impl Zoom {
    /// 100%: Actual Size.
    pub const ACTUAL: Zoom = Zoom(100);

    pub fn percent(self) -> u16 {
        self.0
    }

    /// The factor `Cx::zoom` takes.
    pub fn factor(self) -> f32 {
        f32::from(self.0) / 100.0
    }

    fn index(self) -> usize {
        STEPS.iter().position(|p| *p == self.0).expect("a zoom is a step")
    }

    /// The next step up; none at the top.
    pub fn zoomed_in(self) -> Option<Zoom> {
        STEPS.get(self.index() + 1).map(|p| Zoom(*p))
    }

    /// The next step down; none at the bottom.
    pub fn zoomed_out(self) -> Option<Zoom> {
        self.index().checked_sub(1).map(|i| Zoom(STEPS[i]))
    }

    /// The factor a window of `window` points shows (`min`: the smallest window its layout
    /// supports): this zoom, but no more than leaves the view at least `min` across and tall. Never
    /// below the zoom itself when that's below 1: zooming out is never held back.
    pub fn shown(self, window: (f32, f32), min: (f32, f32)) -> f32 {
        let room = (window.0 / min.0).min(window.1 / min.1);
        if room.is_nan() { self.factor() } else { self.factor().min(room.max(1.0)) }
    }
}

/// What a window's zoom changes by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    In,
    Out,
    Actual,
}

impl Step {
    /// What `zoom` becomes, if it changes.
    pub fn of(self, zoom: Zoom) -> Option<Zoom> {
        match self {
            Step::In => zoom.zoomed_in(),
            Step::Out => zoom.zoomed_out(),
            Step::Actual => Some(Zoom::ACTUAL).filter(|a| *a != zoom),
        }
    }
}

/// The zoom, and the way it's kept: shared by both windows, each change kept in `gui.json`.
#[derive(Default)]
pub struct Zooms {
    zoom: Zoom,
    keep: Option<Box<dyn Fn(Zoom)>>,
}

impl Zooms {
    pub fn new(zoom: Option<Zoom>, keep: impl Fn(Zoom) + 'static) -> Self {
        Zooms { zoom: zoom.unwrap_or_default(), keep: Some(Box::new(keep)) }
    }

    /// The zoom the `gui.json` at `path` keeps (an invalid one is none), each change kept there.
    pub fn kept_in(path: &Path) -> Self {
        let path = path.to_owned();
        Self::new(file::read_at(&path, SETTING), move |zoom| file::keep_logged_at(&path, SETTING, Some(&zoom)))
    }

    /// As [`Self::kept_in`], and a change kept nowhere: a headless run shows what the file has.
    pub fn read_in(path: &Path) -> Self {
        Zooms { zoom: file::read_at(path, SETTING).unwrap_or_default(), keep: None }
    }

    pub fn get(&self) -> Zoom {
        self.zoom
    }

    /// Takes `step`, kept; whether it changed anything.
    pub fn step(&mut self, step: Step) -> bool {
        let Some(zoom) = step.of(self.zoom) else { return false };
        self.zoom = zoom;
        if let Some(keep) = &self.keep {
            keep(zoom);
        }
        true
    }
}

/// Takes `step` in the main window: the zoom changes for both windows, Settings told to redraw.
pub fn apply(s: &mut Phantom, step: Step, _: &mut Tx) {
    if s.zoom.borrow_mut().step(step) {
        s.settings.post(|_, _| {});
    }
}

/// The zoom a window's view is laid out at, so the view can tell the window's size from its own
/// (`Cx::window_size` is in view points, the window's over the zoom).
#[derive(Default)]
pub struct Applied(Cell<Option<Built>>);

/// How the view was last built.
#[derive(Clone, Copy)]
struct Built {
    /// The display's scale times the zoom (`Cx::env`).
    scale: f32,
    /// The zoom it was laid out at.
    at: f32,
    /// The zoom it asked for. Rune lays the view out at it once it's done building, and may first
    /// build again at the old one (a list whose rows in sight changed): `scale` tells which it is.
    asked: f32,
}

impl Applied {
    /// The factor for the window whose view is `view` points across at `scale` pixels a point, kept
    /// for the next build.
    pub fn factor(&self, zooms: &Shared<Zooms>, view: (f32, f32), scale: f32, min: (f32, f32)) -> f32 {
        let at = self.0.get().map_or(1.0, |last| if last.scale == scale { last.at } else { last.asked });
        let asked = zooms.borrow().get().shown((view.0 * at, view.1 * at), min);
        self.0.set(Some(Built { scale, at, asked }));
        asked
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(percent: u16) -> Zoom {
        Zoom::try_from(percent).unwrap()
    }

    #[test]
    fn only_a_step_is_a_zoom() {
        for p in STEPS {
            assert!(Zoom::try_from(p).is_ok(), "{p}");
        }
        for p in [0, 49, 99, 133, 201, 1000] {
            assert!(Zoom::try_from(p).is_err(), "{p}");
        }
    }

    #[test]
    fn zooming_steps_through_the_ends_and_stops_there() {
        let mut zoom = Zoom::ACTUAL;
        let mut seen = vec![zoom.percent()];
        while let Some(next) = zoom.zoomed_in() {
            zoom = next;
            seen.push(zoom.percent());
        }
        assert_eq!(seen, [100, 110, 125, 150, 175, 200]);
        assert_eq!(zoom.zoomed_in(), None, "200% is the top");
        while let Some(next) = zoom.zoomed_out() {
            zoom = next;
        }
        assert_eq!(zoom.percent(), 50);
        assert_eq!(zoom.zoomed_out(), None, "50% is the bottom");
        assert_eq!(Step::Actual.of(at(150)), Some(Zoom::ACTUAL));
        assert_eq!(Step::Actual.of(Zoom::ACTUAL), None, "already actual size");
    }

    #[test]
    fn a_window_never_shows_a_view_smaller_than_its_minimum() {
        let min = MAIN_MIN;
        // At its minimum a window shows no zoom in, whatever is kept.
        for p in STEPS.iter().filter(|p| **p >= 100) {
            assert_eq!(at(*p).shown(min, min), 1.0, "{p}%");
        }
        // Half as large again as the minimum: up to 150%.
        assert_eq!(at(200).shown((960.0, 480.0), min), 1.5);
        assert_eq!(at(125).shown((960.0, 480.0), min), 1.25);
        // The height limits too.
        assert_eq!(at(200).shown((1280.0, 400.0), min), 1.25);
        // Large enough for it: shown in full.
        assert_eq!(at(200).shown((1280.0, 640.0), min), 2.0);
        // Zooming out is never held back, nor is a window not yet laid out (no size).
        assert_eq!(at(50).shown(min, min), 0.5);
        assert_eq!(at(75).shown((0.0, 0.0), min), 0.75);
        // Whatever the window and zoom, the view keeps at least the minimum, or the window is below it already.
        for p in STEPS {
            for (w, h) in [(640.0, 320.0), (700.0, 900.0), (1000.0, 340.0), (2000.0, 1200.0)] {
                let k = at(p).shown((w, h), min);
                assert!(w / k >= min.0 - 0.01 && h / k >= min.1 - 0.01 || k <= 1.0, "{p}% in {w}x{h}");
            }
        }
    }

    #[test]
    fn a_view_reads_its_window_from_the_zoom_it_showed() {
        // A 960x600 window at 200%: the view is 480x300 once it's shown at 1.5... 640 wide, 400 tall.
        let zooms: Shared<Zooms> = Shared::default();
        while zooms.borrow_mut().step(Step::In) {}
        let applied = Applied::default();
        let first = applied.factor(&zooms, (960.0, 600.0), 2.0, MAIN_MIN);
        assert_eq!(first, 1.5, "the first frame is unzoomed: the view is the window");
        let next = applied.factor(&zooms, (960.0 / first, 600.0 / first), 2.0 * first, MAIN_MIN);
        assert_eq!(next, first, "and it holds as the view shrinks to what the zoom leaves");
    }

    #[test]
    fn a_view_built_twice_at_the_old_zoom_asks_for_the_same_one_again() {
        let zooms: Shared<Zooms> = Shared::default();
        while zooms.borrow_mut().step(Step::In) {}
        let applied = Applied::default();
        let build = |window: f32, at: f32, display: f32| applied.factor(&zooms, (window / at, 1000.0 / at), display * at, MAIN_MIN);
        build(1280.0, 1.0, 2.0);
        build(1280.0, 2.0, 2.0);
        for _ in 0..3 {
            assert_eq!(build(960.0, 2.0, 2.0), 1.5);
        }
        assert_eq!(build(960.0, 1.5, 2.0), 1.5, "and laid out at it");
        assert_eq!(build(960.0, 1.5, 1.0), 1.5, "on a display of another scale, too");
        assert_eq!(build(800.0, 1.5, 1.0), 1.25, "and dragged on there");
    }

    #[test]
    fn a_step_is_kept_and_read_back_and_an_invalid_one_is_none() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gui.json");
        let mut zooms = Zooms::kept_in(&path);
        assert_eq!(zooms.get(), Zoom::ACTUAL);
        assert!(zooms.step(Step::In));
        assert_eq!(Zooms::kept_in(&path).get().percent(), 110);
        assert_eq!(Zooms::read_in(&path).get().percent(), 110);
        assert!(zooms.step(Step::Actual));
        assert!(!zooms.step(Step::Actual), "nothing to keep when nothing changes");
        for bad in [serde_json::json!(133), serde_json::json!("big"), serde_json::json!(-1)] {
            std::fs::write(&path, serde_json::to_vec(&serde_json::json!({ (SETTING): bad })).unwrap()).unwrap();
            assert_eq!(Zooms::kept_in(&path).get(), Zoom::ACTUAL, "{bad}");
        }
    }
}
