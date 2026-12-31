//! The progress bar part (design/ui-kit.md §2, part 8) in the app. A change of status changes the
//! status word at once in every style; in Phantom Thieves the bar's shutter starts to close in that
//! same frame, and the bar and its number change at its middle. A bar that moves is painted again
//! without the view being built, and only where it's seen; one that stands still asks for no frame.

use proto::{Status, TorrentFailure};
use rune::Runtime;

use super::asleep::Asleep;
use super::{FRAME, MIB, app, torrent, wait};
use crate::model::Phantom;
use crate::model::layout::Column;
use crate::service::MemoryService;
use crate::style::setting::Values;
use crate::style::theme::Appearance;
use crate::style::thieves::{FINISH, SHUTTER, THIEVES};
use crate::style::{AppStyle, ThemeHalf, begun, styles};

fn every_style() -> impl Iterator<Item = &'static dyn AppStyle> {
    styles().iter().chain(begun()).copied()
}

fn is_jose(style: &'static dyn AppStyle) -> bool {
    style.id() == "joses-shop"
}

fn is_thieves(style: &'static dyn AppStyle) -> bool {
    style.id() == "phantom-thieves"
}

pub(super) fn in_style(rt: &mut Runtime<Phantom>, style: &'static dyn AppStyle) {
    rt.update(|s, _| {
        for half in [Appearance::Light, Appearance::Dark] {
            s.looks.borrow_mut().set(half, ThemeHalf { style, settings: Values::defaults(style.settings()) });
        }
    });
}

fn half() -> Option<proto::Content> {
    Some(proto::Content { size_bytes: 100 * MIB, full_size_bytes: 100 * MIB, progress_bytes: Some(50 * MIB) })
}

/// The list in `style`, one torrent half downloaded, standing at `status`. The service has it Paused,
/// so it reports nothing: what draws a frame is the window's own.
fn list(style: &'static dyn AppStyle, status: Status) -> Runtime<Phantom> {
    let t = proto::TorrentInfo { content: half(), status: Status::Paused, download_bytes_per_sec: 0, ..torrent(7, "Seven") };
    let mut rt = app(MemoryService::new().with_torrents(vec![t]));
    in_style(&mut rt, style);
    wait(&mut rt, 0.5);
    rt.update(|s, _| s.torrents[0].status = status);
    wait(&mut rt, 1.0);
    rt
}

fn fails(rt: &mut Runtime<Phantom>) {
    rt.update(|s, _| {
        s.torrents[0].status = Status::Error { failure: TorrentFailure::DiskFull };
        s.torrents[0].content.as_mut().expect("content").progress_bytes = None;
    });
}

fn has(rt: &Runtime<Phantom>, text: &str) -> bool {
    // A style may set a word in other letters: it's read as it was given.
    rt.elements().iter().any(|e| !e.exiting && [&e.text, &e.label].iter().any(|t| t.as_deref() == Some(text)))
}

fn builds(rt: &Runtime<Phantom>) -> u64 {
    rt.state.screen.locals.views()
}

/// The pixels of the element keyed `key`.
fn pixels(rt: &mut Runtime<Phantom>, key: &str) -> Vec<u8> {
    rt.capture_subtree_pixels(key).expect("the window draws on the CPU").rgba().to_vec()
}

/// `rt`'s window drawing a frame only when something asks for one, as the app's does.
fn asleep(rt: Runtime<Phantom>) -> Asleep<Phantom> {
    Asleep::new(rt, 0.5, |s| &s.screen.locals)
}

#[test]
fn in_every_style_the_status_word_changes_at_once() {
    for style in every_style() {
        let mut rt = list(style, Status::Downloading);
        assert!(has(&rt, "Downloading"), "{}", style.id());
        fails(&mut rt);
        rt.frame(FRAME);
        assert!(has(&rt, "Error") && !has(&rt, "Downloading"), "{}", style.id());
    }
}

#[test]
fn the_shutter_moves_in_the_frame_the_status_word_changes_and_the_number_changes_at_its_middle() {
    // From a bar that stands still, so that what moves is the shutter.
    let mut rt = list(&THIEVES, Status::Paused);
    let still = pixels(&mut rt, "progress-bar");
    rt.frame(FRAME);
    assert!(pixels(&mut rt, "progress-bar") == still, "a paused bar stands still");
    fails(&mut rt);
    let mut last = still;
    let mut number = None;
    let frames = (SHUTTER / FRAME) as usize;
    for frame in 0..frames {
        rt.frame(FRAME);
        assert!(has(&rt, "Error"), "the word, from frame 0: {frame}");
        let now = pixels(&mut rt, "progress-bar");
        assert!(now != last, "the shutter moves on frame {frame}");
        last = now;
        assert!(has(&rt, "50%") != has(&rt, "??"), "one number on frame {frame}");
        if has(&rt, "??") {
            number.get_or_insert(frame);
        }
    }
    let number = number.expect("the number changes");
    assert!(number.abs_diff(frames / 2) <= 1, "at the middle: frame {number} of {frames}");
}

#[test]
fn under_reduce_motion_the_bar_changes_with_the_word() {
    let mut rt = list(&THIEVES, Status::Downloading);
    rt.set_system_reduced_motion(true);
    wait(&mut rt, 0.5);
    fails(&mut rt);
    rt.frame(FRAME);
    assert!(has(&rt, "Error") && has(&rt, "??"), "at once");
    let now = pixels(&mut rt, "progress-bar");
    wait(&mut rt, 0.5);
    assert!(pixels(&mut rt, "progress-bar") == now, "and no shutter");
}

#[test]
fn a_moving_bar_is_painted_without_building_the_view_and_a_still_one_draws_no_frame() {
    let error = || Status::Error { failure: TorrentFailure::DiskFull };
    for style in every_style() {
        for (status, moves) in [(Status::Downloading, true), (Status::Seeding, true), (Status::Paused, false), (error(), false)] {
            let at = format!("{}: {status:?}", style.id());
            let twitches = is_thieves(style) && status == error();
            // Every one of the shop's moves, thirty pictures a second.
            let least = if is_jose(style) { 55 } else { 115 };
            let moves = moves && is_thieves(style) || is_jose(style);
            let mut window = asleep(list(style, status));
            let built = builds(&window.rt);
            let frames = window.pass(2.0);
            assert_eq!(builds(&window.rt), built, "{at}: the view isn't built again");
            match (moves, twitches) {
                (true, _) => assert!(frames >= least, "{at}: it moves: {frames} frames"),
                (_, true) => assert!((1..=30).contains(&frames), "{at}: only as it twitches: {frames} frames"),
                _ => assert_eq!(frames, 0, "{at}"),
            }
            window.rt.set_system_reduced_motion(true);
            window.handle();
            window.pass(2.0);
            assert_eq!(window.pass(2.0), 0, "{at}: under Reduce Motion");
        }
    }
}

/// The status of a window at rest changes, as the service would report it.
fn becomes(window: &mut Asleep<Phantom>, status: Status) {
    window.rt.update(|s, _| s.torrents[0].status = status);
    window.handle();
}

#[test]
fn a_bar_that_starts_moving_in_a_window_asleep_goes_on() {
    let mut window = asleep(list(&THIEVES, Status::Paused));
    assert_eq!(window.pass(1.0), 0, "asleep");
    becomes(&mut window, Status::Seeding);
    window.pass(1.0);
    let frames = window.pass(1.0);
    assert!(frames > 50, "the stripes move on: {frames} frames");
    becomes(&mut window, Status::Paused);
    window.pass(1.0);
    assert_eq!(window.pass(1.0), 0, "and asleep again");
}

#[test]
fn a_moving_bar_that_appears_in_a_window_asleep_moves() {
    // Seeding from the start: no change of status sets it off.
    let mut window = asleep(list(&THIEVES, Status::Paused));
    window.rt.update(|s, _| {
        let new = proto::TorrentInfo { id: 8, status: Status::Seeding, ..s.torrents[0].clone() };
        s.torrents.push(new);
    });
    window.handle();
    window.pass(1.0);
    let frames = window.pass(1.0);
    assert!(frames > 50, "its stripes move: {frames} frames");
}

#[test]
fn a_change_of_status_runs_to_its_end_in_a_window_asleep() {
    // Both bars stand still: only the shutter asks for frames.
    let done = || Status::Done { reached: None };
    let mut window = asleep(list(&THIEVES, Status::Paused));
    assert_eq!(window.pass(1.0), 0, "asleep");
    becomes(&mut window, done());
    let frames = window.pass(1.0);
    let whole = (SHUTTER / FRAME) as usize;
    // The list slides too where the Status column is as wide as the new word, not the old: a few frames more.
    assert!((whole - 2..=whole + 12).contains(&frames), "{frames} frames, of {whole}, then none");
    assert_eq!(window.pass(1.0), 0, "then asleep");
    let fresh = pixels(&mut list(&THIEVES, done()), "progress-bar");
    assert!(pixels(&mut window.rt, "progress-bar") == fresh, "the new bar, open");
}

/// 200 torrents, the first `still` of them paused and the rest seeding: more rows than the window shows.
pub(super) fn long_list(still: u64) -> Runtime<Phantom> {
    let paused = |i| proto::TorrentInfo {
        content: half(),
        status: Status::Paused,
        download_bytes_per_sec: 0,
        ..torrent(i, &format!("Torrent {i:03}"))
    };
    let mut rt = app(MemoryService::new().with_torrents((0..200).map(paused).collect()));
    in_style(&mut rt, &THIEVES);
    rt.update(|s, _| {
        for t in s.torrents.iter_mut().filter(|t| t.id >= still) {
            t.status = Status::Seeding;
        }
    });
    wait(&mut rt, 1.0);
    rt
}

#[test]
fn moving_bars_out_of_sight_or_in_a_hidden_window_draw_no_frames() {
    let below = asleep(long_list(40)).pass(2.0);
    assert_eq!(below, 0, "rows below the list's edge move, those in sight don't");

    let mut window = asleep(long_list(0));
    let shown = window.pass(2.0);
    assert!(shown >= 115, "in sight they move: {shown} frames");
    window.rt.set_live_visible(false);
    window.handle();
    window.handle();
    assert_eq!(window.pass(2.0), 0, "hidden or covered");
    window.rt.set_live_visible(true);
    let again = window.pass(2.0);
    assert!(again >= 110, "shown again they move again: {again} frames");
}

#[test]
fn a_moving_bar_scrolled_into_sight_moves_and_out_of_it_stops() {
    let mut window = asleep(long_list(40));
    window.rt.wheel(400.0, 300.0, -1600.0);
    window.handle();
    let frames = window.pass(3.0);
    assert!(frames > 150, "{frames} frames");
    window.rt.wheel(400.0, 300.0, 5000.0);
    window.handle();
    window.pass(2.0);
    assert_eq!(window.pass(2.0), 0, "back among the still ones");
}

/// The pixels of the number's box on the row, about its number `label`: between its slanted sides, and
/// short of the sliver that pulses at its right end.
fn number_box(rt: &mut Runtime<Phantom>, label: &str) -> Vec<u8> {
    let [x, y, w, h] = rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some(label)).expect("the number").rect;
    let image = rt.capture_subtree_pixels("app").expect("the window draws on the CPU");
    let (width, bytes) = (image.size().0 as usize, image.rgba());
    let px = |v: f32| (v * 2.0).round() as usize;
    let (left, right) = (px(x - 2.0), px(x + w + 2.0));
    (px(y + h / 2.0 - 8.0)..px(y + h / 2.0 + 8.0))
        .flat_map(|row| bytes[(row * width + left) * 4..(row * width + right) * 4].to_vec())
        .collect()
}

/// On Phantom Thieves' selected row the number and its box change in the row's first frame, with no
/// fade, and change back the same way (#1419).
#[test]
fn a_rows_number_takes_its_selected_look_at_once_and_loses_it_at_once() {
    let mut rt = list(&THIEVES, Status::Paused);
    let rest = number_box(&mut rt, "50%");
    rt.update(|s, _| s.table.select("7"));
    rt.frame(FRAME);
    let first = number_box(&mut rt, "50%");
    wait(&mut rt, 1.0);
    let selected = number_box(&mut rt, "50%");
    assert!(selected != rest, "selected draws otherwise");
    assert!(first == selected, "selected from the first frame");
    rt.update(|s, _| s.table.clear_selection());
    rt.frame(FRAME);
    assert!(number_box(&mut rt, "50%") == rest, "at rest from the first frame");
}

/// A change of status changes the number's colour at the shutter's middle, with no fade.
#[test]
fn a_new_statuss_number_takes_its_colour_at_once() {
    let mut rt = list(&THIEVES, Status::Paused);
    fails(&mut rt);
    let mut frames = 0;
    while !has(&rt, "??") {
        rt.frame(FRAME);
        frames += 1;
        assert!(frames < 60, "the number changes");
    }
    let first = number_box(&mut rt, "??");
    wait(&mut rt, 1.0);
    assert!(number_box(&mut rt, "??") == first, "red from its first frame");
}

/// The list in Phantom Thieves, its one torrent all there, standing at `status`.
fn full(status: Status) -> Runtime<Phantom> {
    let content = half().map(|c| proto::Content { progress_bytes: Some(c.size_bytes), ..c });
    let t = proto::TorrentInfo { content, status: Status::Paused, download_bytes_per_sec: 0, ..torrent(7, "Seven") };
    let mut rt = app(MemoryService::new().with_torrents(vec![t]));
    in_style(&mut rt, &THIEVES);
    wait(&mut rt, 0.5);
    rt.update(|s, _| s.torrents[0].status = status);
    wait(&mut rt, 1.0);
    rt
}

fn done() -> Status {
    Status::Done { reached: None }
}

/// What's cut into the bar, along the middle of each row of chequers: how many dark pixels there are
/// between the white's ends, how far before the bar's right end the leftmost is, in points, the colour of
/// a square's middle, and how long the white is along the top row.
struct Chequers {
    dark: usize,
    from: f32,
    color: Option<[u8; 3]>,
    white: f32,
}

fn chequers(rt: &mut Runtime<Phantom>) -> Chequers {
    let bar = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("progress-bar")).expect("a bar");
    let [x, y, w, _] = bar.rect;
    let image = rt.capture_subtree_pixels("app").expect("the window draws on the CPU");
    let (width, bytes) = (image.size().0 as usize, image.rgba());
    let px = |v: f32| (v * 2.0).round() as usize;
    let mut found = Chequers { dark: 0, from: 0.0, color: None, white: 0.0 };
    // The bar is 2.5 points down its element, and a row of chequers 4 high.
    for (row, line) in [4.5, 8.5, 12.5].into_iter().enumerate() {
        let at = px(y + line);
        let pixel = |col: usize| &bytes[(at * width + col) * 4..][..3];
        // Green tells paper from both black and red.
        let light: Vec<usize> = (px(x - 9.0)..px(x + w + 6.0)).filter(|&c| pixel(c)[1] > 128).collect();
        let (Some(&first), Some(&last)) = (light.first(), light.last()) else { continue };
        if row == 0 {
            found.white = (last - first) as f32 / 2.0;
        }
        for col in (first..last).filter(|&c| pixel(c)[1] <= 128) {
            found.dark += 1;
            found.from = found.from.max(x + w - col as f32 / 2.0);
            if pixel(col - 2)[1] <= 128 && pixel(col + 2)[1] <= 128 {
                let p = pixel(col);
                found.color = Some([p[0], p[1], p[2]]);
            }
        }
    }
    found
}

#[test]
fn only_a_full_done_bar_ends_in_chequers() {
    let finish = chequers(&mut full(done()));
    // Squares of 4 points, two in each of three rows within the white.
    assert!((36..=56).contains(&finish.dark) && finish.from < 18.0, "{} dark from {}", finish.dark, finish.from);
    assert!(has(&full(done()), "100%"), "the number stays");
    // Waiting to move keeps Downloading's full bar, with no squares.
    let mut waiting = full(Status::WaitingToMove { reached: None });
    assert!(pixels(&mut waiting, "progress-bar") != pixels(&mut full(done()), "progress-bar"));
}

#[test]
fn the_chequers_keep_their_size_and_only_the_white_stretches() {
    let at = |width: f32| {
        let mut rt = full(done());
        rt.update(|s, _| {
            s.prefs.resize_to(Column::Progress, width, None);
            s.prefs.end_resize(false);
        });
        wait(&mut rt, 1.0);
        chequers(&mut rt)
    };
    let (narrow, wide) = (at(110.0), at(260.0));
    assert!(wide.white > narrow.white + 100.0, "{} then {}", narrow.white, wide.white);
    assert!(narrow.dark.abs_diff(wide.dark) <= 4, "{} then {} dark", narrow.dark, wide.dark);
    assert!((narrow.from - wide.from).abs() <= 0.5, "{} then {} from the end", narrow.from, wide.from);
}

#[test]
fn on_a_selected_row_the_squares_are_red() {
    let mut rt = full(done());
    let [r, ..] = chequers(&mut rt).color.expect("a square");
    assert!(r < 40, "black at rest: {r}");
    rt.update(|s, _| s.table.select("7"));
    wait(&mut rt, 1.0);
    let [r, g, _] = chequers(&mut rt).color.expect("a square");
    assert!(r > 180 && g < 40, "red on the band: {r}, {g}");
}

#[test]
fn a_done_bar_is_heard_as_a_full_one() {
    // What a screen reader is told of the bar: all but where it is, which the Status column's words move.
    fn find(node: &rune::rune_json::Value) -> Option<String> {
        if node["role"] == "progress-indicator" {
            let children = node["children"].as_array().map_or(0, |c| c.len());
            let [role, value, range] = ["role", "value", "range"].map(|k| node[k].to_string());
            return Some(format!("{role} {value} {range}, {children} under it"));
        }
        node["children"].as_array()?.iter().find_map(find)
    }
    let heard = |status: Status| find(&full(status).accessibility_json()).expect("the bar is heard");
    let done = heard(done());
    assert!(done.contains("100%"), "{done}");
    assert_eq!(done, heard(Status::WaitingToMove { reached: None }));
}

#[test]
fn a_row_first_shown_done_draws_no_frame() {
    let content = half().map(|c| proto::Content { progress_bytes: Some(c.size_bytes), ..c });
    let t = proto::TorrentInfo { content, status: done(), download_bytes_per_sec: 0, ..torrent(7, "Seven") };
    let mut rt = app(MemoryService::new().with_torrents(vec![t]));
    in_style(&mut rt, &THIEVES);
    wait(&mut rt, 1.0);
    let first = pixels(&mut rt, "progress-bar");
    let mut window = asleep(rt);
    assert_eq!(window.pass(2.0), 0);
    assert!(pixels(&mut window.rt, "progress-bar") == first && first == pixels(&mut full(done()), "progress-bar"));
}

#[test]
fn the_change_to_done_runs_once_and_ends_at_the_finish_line() {
    for from in [Status::Downloading, Status::Paused, Status::Seeding] {
        let mut window = asleep(full(from.clone()));
        window.pass(1.0);
        becomes(&mut window, done());
        window.pass(0.05);
        let coming = pixels(&mut window.rt, "progress-bar");
        let frames = window.pass(1.0);
        let whole = ((FINISH - 0.05) / FRAME) as usize;
        assert!((whole - 2..=whole + 12).contains(&frames), "{from:?}: {frames} frames of {whole}");
        let come = pixels(&mut window.rt, "progress-bar");
        assert!(coming != come, "{from:?}: on its way");
        assert!(come == pixels(&mut full(done()), "progress-bar"), "{from:?}: as it stands");
        // The next report says Done still.
        becomes(&mut window, done());
        window.pass(0.1);
        assert!(pixels(&mut window.rt, "progress-bar") == come, "{from:?}: once");
        assert_eq!(window.pass(1.0), 0, "{from:?}: at rest");
    }
}

#[test]
fn under_reduce_motion_the_finish_bar_is_simply_there() {
    let mut rt = full(Status::Seeding);
    rt.set_system_reduced_motion(true);
    wait(&mut rt, 0.5);
    rt.update(|s, _| s.torrents[0].status = done());
    rt.frame(FRAME);
    let first = pixels(&mut rt, "progress-bar");
    assert!(first == pixels(&mut full(done()), "progress-bar"), "from the first frame");
}
