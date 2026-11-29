//! Settings' window opens at the size it was left at, off macOS, where AppKit keeps its whole
//! frame instead (`platform::remember_frame`). Wayland lets no app place its windows, so only the
//! size is kept, in `gui.json` ([`SETTING`]): a moment after the window stops resizing, and as it
//! closes. A headless run keeps it nowhere.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::settings::file;

/// The key in `gui.json`.
pub const SETTING: &str = "settings_window_size";

/// How long after its last resize the size is kept: a drag resizes the window every frame.
pub const SETTLE: f64 = 0.5;

/// A window's size in points, both sides finite and above zero, as `gui.json` keeps it
/// (`[width, height]`); anything else is invalid there, and the window opens at its default.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "[f32; 2]", into = "[f32; 2]")]
pub struct Size([f32; 2]);

impl TryFrom<[f32; 2]> for Size {
    type Error = String;
    fn try_from(size: [f32; 2]) -> Result<Self, String> {
        if size.iter().all(|side| side.is_finite() && *side > 0.0) { Ok(Size(size)) } else { Err("not a size above zero".into()) }
    }
}

impl From<Size> for [f32; 2] {
    fn from(size: Size) -> [f32; 2] {
        size.0
    }
}

impl Size {
    /// The size, at least `min` on each side.
    pub fn at_least(self, min: (f32, f32)) -> (f32, f32) {
        (self.0[0].max(min.0), self.0[1].max(min.1))
    }
}

/// The size Settings' window was left at, and the one it's resizing to until it's kept.
#[derive(Default)]
pub struct WindowSize {
    kept: Option<Size>,
    /// The size it was last laid out at, and when that's kept unless it resizes again.
    pending: Option<(Size, f64)>,
    keep: Option<Box<dyn Fn(Size)>>,
}

impl WindowSize {
    /// `kept` as read, each change kept by `keep`.
    pub fn new(kept: Option<Size>, keep: impl Fn(Size) + 'static) -> Self {
        WindowSize { kept, pending: None, keep: Some(Box::new(keep)) }
    }

    /// The size the `gui.json` at `path` keeps (an invalid one is none), each change kept there.
    pub fn kept_in(path: &Path) -> Self {
        let path = path.to_owned();
        Self::new(file::read_at(&path, SETTING), move |size| file::keep_logged_at(&path, SETTING, Some(&size)))
    }

    /// The size kept, if any.
    #[cfg(test)]
    pub fn kept(&self) -> Option<Size> {
        self.kept
    }

    /// The size the window opens at: the one kept, at least `min`, else `default`.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    pub fn opening(&self, default: (f32, f32), min: (f32, f32)) -> (f32, f32) {
        self.kept.map_or(default, |size| size.at_least(min))
    }

    /// The window was laid out at `size` at `now`: it's kept at `now + SETTLE`, unless it resizes
    /// again before. True when that's a change, so the caller asks to be woken then.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    pub fn resized(&mut self, (width, height): (f32, f32), now: f64) -> bool {
        let Ok(size) = Size::try_from([width.round(), height.round()]) else { return false };
        if self.pending.map_or(self.kept, |(pending, _)| Some(pending)) == Some(size) {
            return false;
        }
        self.pending = Some((size, now + SETTLE));
        true
    }

    /// Keeps the size the window resized to, once it's due at `now`.
    pub fn settle(&mut self, now: f64) {
        if self.pending.is_some_and(|(_, due)| now >= due) {
            self.flush();
        }
    }

    /// Keeps the size the window resized to now: it closes.
    pub fn flush(&mut self) {
        let Some((size, _)) = self.pending.take() else { return };
        if self.kept != Some(size) {
            self.kept = Some(size);
            if let Some(keep) = &self.keep {
                keep(size);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_kept_is_one_above_zero() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gui.json");
        for bad in [serde_json::json!([0.0, 400.0]), serde_json::json!([-5.0, 400.0]), serde_json::json!("big"), serde_json::json!([600.0])]
        {
            std::fs::write(&path, serde_json::to_vec(&serde_json::json!({ (SETTING): bad })).unwrap()).unwrap();
            assert_eq!(WindowSize::kept_in(&path).kept(), None, "{bad} is no size");
        }
        std::fs::write(&path, br#"{"settings_window_size": [720.0, 510.0]}"#).unwrap();
        assert_eq!(WindowSize::kept_in(&path).kept(), Some(Size([720.0, 510.0])));
    }

    #[test]
    fn it_opens_at_the_size_kept_at_least_the_minimum() {
        let size = |kept: Option<[f32; 2]>| WindowSize::new(kept.map(Size), |_| {}).opening((600.0, 460.0), (480.0, 320.0));
        assert_eq!(size(None), (600.0, 460.0), "none kept: the default");
        assert_eq!(size(Some([720.0, 510.0])), (720.0, 510.0));
        assert_eq!(size(Some([100.0, 900.0])), (480.0, 900.0), "never under the minimum");
        assert_eq!(size(Some([700.0, 20.0])), (700.0, 320.0));
    }

    /// A drag resizes it every frame: only where it stops is kept, once, [`SETTLE`] later, or at
    /// once if the window closes first.
    #[test]
    fn the_size_is_kept_once_it_stops_resizing_or_the_window_closes() {
        let kept = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let log = kept.clone();
        let mut size = WindowSize::new(None, move |s| log.borrow_mut().push(<[f32; 2]>::from(s)));
        assert!(size.resized((600.0, 460.0), 0.0));
        assert!(size.resized((640.4, 470.0), 0.1));
        assert!(!size.resized((640.0, 470.2), 0.2), "the same, to the point");
        size.settle(0.5);
        assert!(kept.borrow().is_empty(), "still due at 0.6");
        size.settle(0.6);
        assert_eq!(*kept.borrow(), [[640.0, 470.0]]);
        assert!(!size.resized((640.0, 470.0), 1.0), "as kept");
        size.settle(2.0);
        assert!(size.resized((700.0, 500.0), 3.0));
        size.flush();
        assert_eq!(*kept.borrow(), [[640.0, 470.0], [700.0, 500.0]], "closing keeps it at once");
        assert_eq!(size.kept(), Some(Size([700.0, 500.0])));
    }
}
