//! Settings opens at the size it was left at, off macOS (`model::settings::size`): the size is kept
//! in `gui.json` a moment after a resize stops, and at once when the window closes; the next start
//! opens it at that size. AppKit keeps the Mac's frame, so there nothing is written.

use std::path::Path;

use super::super::desk;
use super::open_with_shortcut;
use crate::model::settings::size::{self, WindowSize};
use crate::service::MemoryService;
use crate::settings::file;
use crate::windows::Which;

/// The size `gui.json` at `path` keeps, as written.
fn kept(path: &Path) -> Option<serde_json::Value> {
    file::read_at(path, size::SETTING)
}

#[cfg(not(target_os = "macos"))]
#[test]
fn settings_keeps_the_size_it_was_left_at_and_the_next_start_opens_at_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("gui.json");
    let mut d = desk(MemoryService::new());
    d.settings.state.size = WindowSize::kept_in(&path);
    open_with_shortcut(&mut d);

    d.settings.set_viewport((720.0, 510.0), 2.0);
    d.wait(0.2);
    assert_ne!(kept(&path), Some(serde_json::json!([720.0, 510.0])), "not while it may still be resizing");
    d.wait(size::SETTLE);
    assert_eq!(kept(&path), Some(serde_json::json!([720.0, 510.0])), "kept once it stopped");

    d.settings.set_viewport((800.5, 520.0), 2.0);
    // Laid out at it, well before it would be kept.
    d.settle();
    assert_eq!(kept(&path), Some(serde_json::json!([720.0, 510.0])));
    d.close_button(Which::Settings);
    assert_eq!(kept(&path), Some(serde_json::json!([801.0, 520.0])), "closing keeps it at once, to the point");

    let next = crate::settings::Stores::open(&path, false).settings_size;
    assert_eq!(next.opening(crate::SETTINGS_SIZE, crate::SETTINGS_MIN), (801.0, 520.0), "the next start opens it there");
}

/// The Mac's Settings keeps its frame through AppKit: Phantom writes no size of its own.
#[cfg(target_os = "macos")]
#[test]
fn the_mac_keeps_no_size_of_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("gui.json");
    let mut d = desk(MemoryService::new());
    d.settings.state.size = WindowSize::kept_in(&path);
    open_with_shortcut(&mut d);
    d.settings.set_viewport((720.0, 510.0), 2.0);
    d.wait(1.0);
    d.close_button(Which::Settings);
    assert_eq!(kept(&path), None);
}
