//! The list of Jose's shop (#1324): its rows lie on a flag that sways without the view, a title says what the pointer does to it, and
//! what moves for ever stands still under Reduce Motion.

use proto::{Content, TorrentInfo};
use rune::Runtime;

use super::asleep::Asleep;
use super::progress::in_style;
use super::{FRAME, app, settle, tap, torrent, wait, with_an_album};
use crate::model::Phantom;
use crate::model::layout::Column;
use crate::service::MemoryService;
use crate::style::jose::JOSE;

/// The list in the shop, its sky held still, so that what's drawn again is the list's.
fn window() -> Runtime<Phantom> {
    let mut rt = app(with_an_album().paused());
    in_style(&mut rt, &JOSE);
    settle(&mut rt);
    rt.state.screen.locals.hold_turning(true);
    settle(&mut rt);
    rt
}

fn pixels(rt: &mut Runtime<Phantom>, key: &str) -> Vec<u8> {
    rt.capture_subtree_pixels(key).expect("the window draws on the CPU").rgba().to_vec()
}

fn title(rt: &Runtime<Phantom>, column: Column) -> (f32, f32) {
    let path = format!("table/header/{}/inner/title/place", column.id());
    let [x, y, w, h] =
        rt.elements().into_iter().find(|e| !e.exiting && e.path.ends_with(&path)).unwrap_or_else(|| panic!("no {path}")).rect;
    (x + w / 2.0, y + h / 2.0)
}

#[test]
fn a_chosen_rows_flag_sways_without_the_view_and_stands_still_under_reduce_motion() {
    let mut rt = window();
    tap(&mut rt, "rows/0");
    wait(&mut rt, 1.0);
    let mut window = Asleep::new(rt, 0.5, |s| &s.screen.locals);
    let (built, before) = (window.rt.state.screen.locals.views(), pixels(&mut window.rt, "rows/0"));
    let frames = window.pass(2.0);
    assert!((55..=65).contains(&frames), "thirty a second: {frames} in 2 s");
    assert_eq!(window.rt.state.screen.locals.views(), built, "no view is built for it");
    assert!(pixels(&mut window.rt, "rows/0") != before, "it sways");
    window.rt.set_system_reduced_motion(true);
    window.handle();
    window.pass(2.0);
    assert_eq!(window.pass(5.0), 0, "under Reduce Motion the window sleeps");
}

#[test]
fn a_title_draws_the_pointer_the_press_and_the_sort_each_its_own_way() {
    let mut rt = window();
    let (x, y) = title(&rt, Column::Size);
    let mut seen: Vec<Vec<u8>> = Vec::new();
    let mut look = |rt: &mut Runtime<Phantom>, what: &str| {
        for _ in 0..60 {
            rt.frame(FRAME);
        }
        let now = pixels(rt, "table/header");
        assert!(!seen.contains(&now), "{what} looks like nothing before it");
        seen.push(now);
    };
    look(&mut rt, "at rest");
    rt.pointer_move(x, y);
    look(&mut rt, "under the pointer");
    rt.pointer_down(x, y);
    look(&mut rt, "pressed");
    rt.pointer_up(x, y);
    look(&mut rt, "sorted");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    look(&mut rt, "sorted the other way");
}

/// A paused bar shows its first moon however little is there, as SPEC has the smallest stub (#1895): its start is drawn as
/// that of a bar half there.
#[test]
fn a_paused_bar_is_never_without_a_moon() {
    let start = |percent: u64| {
        let content = Content { size_bytes: 1000, full_size_bytes: 1000, progress_bytes: Some(percent * 10) };
        let t = TorrentInfo { content: Some(content), status: proto::Status::Paused, download_bytes_per_sec: 0, ..torrent(1, "Album") };
        let mut rt = app(MemoryService::new().with_torrents(vec![t]).paused());
        // The z's stand still.
        rt.set_system_reduced_motion(true);
        in_style(&mut rt, &JOSE);
        settle(&mut rt);
        settle(&mut rt);
        let bar = rt.capture_subtree_pixels("progress-bar").expect("the window draws on the CPU");
        let row = bar.size().0 as usize * 4;
        // The first moon's room, short of the second: 12 points by the bar's height of 12.
        let wide = bar.size().1 as usize * 4;
        bar.rgba().chunks(row).flat_map(|row| row[..wide].to_vec()).collect::<Vec<u8>>()
    };
    let half = start(50);
    for percent in [0, 1, 5, 9] {
        assert!(start(percent) == half, "{percent} %");
    }
}
