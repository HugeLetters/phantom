//! The app's zoom (#1018): ⌘+, ⌘− and ⌘0 scale every window, for every theme, as a browser's page
//! zoom does (`Cx::zoom`). One zoom for all windows, kept in `gui.json` under [`SETTING`] as a
//! percent, one of [`STEPS`]; not part of a Look, so no theme or preset carries it.
//!
//! A zoomed view lays out in window points ÷ zoom, so a window's room in view points shrinks as
//! the zoom grows: at 200% a window behaves like one half its size. The themes assume at least
//! the smallest window the layout supports (`MAIN_MIN`, `SETTINGS_MIN`), so a window never
//! shows a zoom that would leave its view smaller than its own minimum ([`Zoom::shown`]). The
//! zoom kept is unchanged by this: the same window made larger shows it in full. (Rune can't
//! raise a window's minimum size once it's open, so growing the minimum with the zoom isn't an
//! option.)
//!
//! Each theme declares the range of zooms it supports ([`crate::theme::Theme::zoom_range`]): a
//! window shows the zoom clamped to the active theme's range and then to the cap, whichever is
//! tighter. The zoom kept never changes with either, so switching to a theme with another range
//! clamps differently and nothing more. The steps offered (⌘+, ⌘−, the View menu, the palette,
//! Settings) are [`STEPS`] within the range, and the items grey out at its ends.

use std::cell::Cell;
use std::ops::RangeInclusive;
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

/// A range of zooms, in percent. Its ends are [`STEPS`], and it holds 100% ([`Zoom::ACTUAL`]): ⌘0
/// must always have somewhere to go.
pub type Range = RangeInclusive<u16>;

/// Every step: what a theme that declares no range supports.
pub const FULL: Range = RangeInclusive::new(50, 200);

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

    /// This zoom as `range` shows it: itself if it's inside, else the range's nearest end.
    pub fn within(self, range: &Range) -> Zoom {
        Zoom(self.0.clamp(*range.start(), *range.end()))
    }

    /// The next step up within `range` (from this zoom as it shows there); none at the top.
    pub fn zoomed_in(self, range: &Range) -> Option<Zoom> {
        let shown = self.within(range).0;
        STEPS.iter().find(|p| **p > shown && range.contains(p)).map(|p| Zoom(*p))
    }

    /// The next step down within `range`; none at the bottom.
    pub fn zoomed_out(self, range: &Range) -> Option<Zoom> {
        let shown = self.within(range).0;
        STEPS.iter().rev().find(|p| **p < shown && range.contains(p)).map(|p| Zoom(*p))
    }

    /// The factor a window of `window` points shows (`min`: the smallest window its layout
    /// supports): this zoom within `range`, but no more than leaves the view at least `min` across
    /// and tall, whichever is tighter. Never below the zoom itself when that's below 1: zooming out
    /// is never held back by the window.
    pub fn shown(self, window: (f32, f32), min: (f32, f32), range: &Range) -> f32 {
        let factor = self.within(range).factor();
        let room = (window.0 / min.0).min(window.1 / min.1);
        if room.is_nan() { factor } else { factor.min(room.max(1.0)) }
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
    pub fn of(self, zoom: Zoom, range: &Range) -> Option<Zoom> {
        match self {
            Step::In => zoom.zoomed_in(range),
            Step::Out => zoom.zoomed_out(range),
            Step::Actual => Some(Zoom::ACTUAL).filter(|a| *a != zoom.within(range)),
        }
    }
}

/// The zoom a window shows and the range it's in: what the commands, the menu and Settings read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Current {
    /// The zoom kept, within `range`.
    pub zoom: Zoom,
    pub range: Range,
}

impl Current {
    pub fn zoomed_in(&self) -> Option<Zoom> {
        self.zoom.zoomed_in(&self.range)
    }

    pub fn zoomed_out(&self) -> Option<Zoom> {
        self.zoom.zoomed_out(&self.range)
    }

    pub fn is_actual(&self) -> bool {
        self.zoom == Zoom::ACTUAL
    }
}

/// The zoom, and the way it's kept: shared by both windows, each change kept in `gui.json`.
pub struct Zooms {
    zoom: Zoom,
    /// The active theme's range, as the last frame drawn said ([`Applied::factor`]).
    range: Range,
    keep: Option<Box<dyn Fn(Zoom)>>,
}

impl Default for Zooms {
    fn default() -> Self {
        Zooms { zoom: Zoom::default(), range: FULL, keep: None }
    }
}

impl Zooms {
    pub fn new(zoom: Option<Zoom>, keep: impl Fn(Zoom) + 'static) -> Self {
        Zooms { zoom: zoom.unwrap_or_default(), keep: Some(Box::new(keep)), ..Zooms::default() }
    }

    /// The zoom the `gui.json` at `path` keeps (an invalid one is none), each change kept there.
    pub fn kept_in(path: &Path) -> Self {
        let path = path.to_owned();
        Self::new(file::read_at(&path, SETTING), move |zoom| file::keep_logged_at(&path, SETTING, Some(&zoom)))
    }

    /// As [`Self::kept_in`], and a change kept nowhere: a headless run shows what the file has.
    pub fn read_in(path: &Path) -> Self {
        Zooms { zoom: file::read_at(path, SETTING).unwrap_or_default(), ..Zooms::default() }
    }

    /// The zoom as kept, whatever the theme's range.
    #[cfg(test)]
    pub fn kept(&self) -> Zoom {
        self.zoom
    }

    /// The zoom kept, as the active theme's range shows it.
    pub fn get(&self) -> Zoom {
        self.zoom.within(&self.range)
    }

    /// What the commands and the menu read: the zoom shown and the range it's in.
    pub fn current(&self) -> Current {
        Current { zoom: self.get(), range: self.range.clone() }
    }

    /// The active theme's range, which every step stays within.
    pub fn fit(&mut self, range: Range) {
        self.range = range;
    }

    /// The factor a window of `window` points shows ([`Zoom::shown`]).
    pub fn shown(&self, window: (f32, f32), min: (f32, f32)) -> f32 {
        self.zoom.shown(window, min, &self.range)
    }

    /// Takes `step` within the range, kept; whether it changed anything.
    pub fn step(&mut self, step: Step) -> bool {
        let Some(zoom) = step.of(self.zoom, &self.range) else { return false };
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

/// The step a command is, if it's a zoom command.
pub fn step_of(command: crate::commands::Command) -> Option<Step> {
    use crate::commands::{Command, InApp};
    match command {
        Command::App(InApp::ZoomIn) => Some(Step::In),
        Command::App(InApp::ZoomOut) => Some(Step::Out),
        Command::App(InApp::ActualSize) => Some(Step::Actual),
        _ => None,
    }
}

/// The zoom a window last showed, so its view can tell its size in window points from the view's
/// (`Cx::window_size` is in view points, the window's over the zoom).
#[derive(Default)]
pub struct Applied(Cell<Option<f32>>);

impl Applied {
    /// The factor for the window whose view is `view` points across, in the active theme's
    /// `range`, kept for the next frame.
    pub fn factor(&self, zooms: &Shared<Zooms>, view: (f32, f32), min: (f32, f32), range: Range) -> f32 {
        let was = self.0.get().unwrap_or(1.0);
        zooms.borrow_mut().fit(range);
        let k = zooms.borrow().shown((view.0 * was, view.1 * was), min);
        self.0.set(Some(k));
        k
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
        while let Some(next) = zoom.zoomed_in(&FULL) {
            zoom = next;
            seen.push(zoom.percent());
        }
        assert_eq!(seen, [100, 110, 125, 150, 175, 200]);
        assert_eq!(zoom.zoomed_in(&FULL), None, "200% is the top");
        while let Some(next) = zoom.zoomed_out(&FULL) {
            zoom = next;
        }
        assert_eq!(zoom.percent(), 50);
        assert_eq!(zoom.zoomed_out(&FULL), None, "50% is the bottom");
        assert_eq!(Step::Actual.of(at(150), &FULL), Some(Zoom::ACTUAL));
        assert_eq!(Step::Actual.of(Zoom::ACTUAL, &FULL), None, "already actual size");
    }

    const PHANTOM: Range = 75..=200;

    #[test]
    fn the_steps_stay_within_the_range_and_stop_at_its_ends() {
        let mut zoom = Zoom::ACTUAL;
        while let Some(next) = zoom.zoomed_out(&PHANTOM) {
            zoom = next;
        }
        assert_eq!(zoom.percent(), 75, "the bottom is the range's");
        assert_eq!(zoom.zoomed_out(&PHANTOM), None);
        assert_eq!(zoom.zoomed_in(&PHANTOM), Some(at(90)));
        let narrow = 90..=125;
        assert_eq!(at(125).zoomed_in(&narrow), None, "the top is the range's");
        assert_eq!(at(110).zoomed_in(&narrow), Some(at(125)));
        assert_eq!(Step::Actual.of(at(125), &narrow), Some(Zoom::ACTUAL), "every range holds 100%");
        // A zoom kept outside the range is shown at its end, and steps from there.
        assert_eq!(at(50).within(&PHANTOM), at(75));
        assert_eq!(at(200).within(&narrow), at(125));
        assert_eq!(at(50).zoomed_out(&PHANTOM), None, "nothing below what's shown");
        assert_eq!(at(50).zoomed_in(&PHANTOM), Some(at(90)));
        assert_eq!(at(200).zoomed_in(&narrow), None);
        assert_eq!(at(200).zoomed_out(&narrow), Some(at(110)));
        assert_eq!(Step::Actual.of(at(50), &PHANTOM), Some(Zoom::ACTUAL), "75% shown is not actual size");
    }

    #[test]
    fn a_zoom_shows_the_tighter_of_the_theme_and_the_window() {
        let big = (2000.0, 1200.0);
        assert_eq!(at(50).shown(big, MAIN_MIN, &PHANTOM), 0.75, "the theme's floor");
        assert_eq!(at(50).shown(big, MAIN_MIN, &FULL), 0.5);
        assert_eq!(at(200).shown(big, MAIN_MIN, &(75..=150)), 1.5, "the theme's top");
        assert_eq!(at(200).shown((960.0, 480.0), MAIN_MIN, &(75..=175)), 1.5, "the window's cap, tighter than the theme's 1.75");
        assert_eq!(at(200).shown((1280.0, 640.0), MAIN_MIN, &(75..=175)), 1.75, "the theme's, tighter than the window's 2");
        assert_eq!(at(50).shown(MAIN_MIN, MAIN_MIN, &PHANTOM), 0.75, "a small window doesn't hold the floor back");
    }

    #[test]
    fn a_zooms_current_follows_the_range_it_was_fitted_to() {
        let mut zooms = Zooms::default();
        while zooms.step(Step::Out) {}
        assert_eq!(zooms.get().percent(), 50);
        zooms.fit(PHANTOM);
        assert_eq!((zooms.get().percent(), zooms.kept().percent()), (75, 50), "clamped when shown, kept as it was");
        let now = zooms.current();
        assert!(now.zoomed_out().is_none() && now.zoomed_in().is_some() && !now.is_actual());
        assert!(!zooms.step(Step::Out), "nothing below the floor");
        zooms.fit(FULL);
        assert_eq!(zooms.get().percent(), 50, "and back");
    }

    #[test]
    fn a_window_never_shows_a_view_smaller_than_its_minimum() {
        let min = MAIN_MIN;
        // At its minimum a window shows no zoom in, whatever is kept.
        for p in STEPS.iter().filter(|p| **p >= 100) {
            assert_eq!(at(*p).shown(min, min, &FULL), 1.0, "{p}%");
        }
        // Half as large again as the minimum: up to 150%.
        assert_eq!(at(200).shown((960.0, 480.0), min, &FULL), 1.5);
        assert_eq!(at(125).shown((960.0, 480.0), min, &FULL), 1.25);
        // The height limits too.
        assert_eq!(at(200).shown((1280.0, 400.0), min, &FULL), 1.25);
        // Large enough for it: shown in full.
        assert_eq!(at(200).shown((1280.0, 640.0), min, &FULL), 2.0);
        // Zooming out is never held back, nor is a window not yet laid out (no size).
        assert_eq!(at(50).shown(min, min, &FULL), 0.5);
        assert_eq!(at(75).shown((0.0, 0.0), min, &FULL), 0.75);
        // Whatever the window and zoom, the view keeps at least the minimum, or the window is below it already.
        for p in STEPS {
            for (w, h) in [(640.0, 320.0), (700.0, 900.0), (1000.0, 340.0), (2000.0, 1200.0)] {
                let k = at(p).shown((w, h), min, &FULL);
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
        let first = applied.factor(&zooms, (960.0, 600.0), MAIN_MIN, FULL);
        assert_eq!(first, 1.5, "the first frame is unzoomed: the view is the window");
        let next = applied.factor(&zooms, (960.0 / first, 600.0 / first), MAIN_MIN, FULL);
        assert_eq!(next, first, "and it holds as the view shrinks to what the zoom leaves");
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
