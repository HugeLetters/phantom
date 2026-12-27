//! While the window is resized, each frame lays out all its parts for that frame's size, also when the list's figures
//! refresh in it (#1455).

use rune::Runtime;

use super::progress::in_style;
use super::wired::every_style;
use super::{settle, torrent};
use crate::model::Phantom;
use crate::service::MemoryService;
use crate::style::Style;

const TICK: f64 = 1.0 / 240.0;
const FRAMES: usize = 240;
/// What's below the list: its foot and right edge stay as far from the window's as at rest.
const PARTS: [&str; 2] = ["pane-slot", "status"];

/// How far each of [`PARTS`] ends from the window's right edge and foot.
fn gaps(rt: &Runtime<Phantom>, (w, h): (f32, f32)) -> [[f32; 2]; 2] {
    let all = rt.elements();
    PARTS.map(|key| {
        let part = all.iter().find(|e| !e.exiting && e.path.ends_with(&format!("/{key}")) && !e.path.contains("/list/"));
        let [x, y, wide, tall] = part.unwrap_or_else(|| panic!("no {key}")).rect;
        [w - x - wide, h - y - tall]
    })
}

/// The frames of a resize, out and back, whose parts aren't where the frame's size has them, by how much; and how many
/// frames had figures refreshed.
fn late(mut rt: Runtime<Phantom>, style: &'static dyn Style) -> (Vec<(usize, f32)>, usize) {
    in_style(&mut rt, style);
    let size = |i: usize| {
        let by = (if i <= FRAMES / 2 { i } else { FRAMES - i }) as f32 * 1.5;
        (1100.0 + by, 800.0 + by)
    };
    rt.set_viewport(size(0), 2.0);
    settle(&mut rt);
    let (x, y) = rt.find("rows/1").expect("a row");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..4 {
        settle(&mut rt);
    }
    rt.state.screen.locals.hold_turning(true);
    let rest = gaps(&rt, size(0));
    let (mut late, mut refreshed) = (Vec::new(), 0);
    for i in 1..=FRAMES {
        let before = rt.state.torrents.clone();
        rt.set_viewport(size(i), 2.0);
        rt.frame(TICK);
        refreshed += usize::from(rt.state.torrents != before);
        let now = gaps(&rt, size(i));
        let off = now.iter().flatten().zip(rest.iter().flatten()).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        if off > 0.26 {
            late.push((i, off));
        }
    }
    (late, refreshed)
}

/// The window as `main` makes it: Rune has a change no input caused land at once there, which `Runtime::new` ([`super::app`]) doesn't.
fn as_the_app(service: MemoryService) -> Runtime<Phantom> {
    let mut rt = rune::App::new(crate::spec()).headless_runtime((960.0, 540.0), rune::Env { system_dark: true, scale: 2.0 });
    rt.state = Phantom::new(Box::new(service));
    rt.frame(0.0);
    rt.frame(super::FRAME);
    rt
}

fn service() -> MemoryService {
    MemoryService::new().with_torrents((0..12).map(|i| torrent(i, &format!("Torrent {i}"))).collect())
}

#[test]
fn in_every_style_a_refresh_during_a_resize_leaves_no_part_behind() {
    for style in every_style() {
        let (late, refreshed) = late(as_the_app(service()), style);
        assert!(refreshed > 5, "{}: the figures refresh: {refreshed}", style.id());
        assert!(
            late.is_empty(),
            "{}: {} of {FRAMES} frames late, {refreshed} refreshed: {:?}",
            style.id(),
            late.len(),
            &late[..late.len().min(12)]
        );
    }
}
