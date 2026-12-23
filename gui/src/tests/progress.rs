//! The progress bar part (design/ui-kit.md §2, part 8) in the app. A change of status changes the
//! status word at once in every style; in Phantom Thieves the bar's shutter starts to close in that
//! same frame, and the bar and its number change at its middle. A bar that moves is painted again
//! without the view being built, and only where it's seen; one that stands still asks for no frame.

use proto::{Status, TorrentFailure};
use rune::Runtime;

use super::{FRAME, MIB, app, torrent, wait};
use crate::model::Phantom;
use crate::service::MemoryService;
use crate::style::setting::Values;
use crate::style::theme::Appearance;
use crate::style::thieves::{SHUTTER, THIEVES};
use crate::style::{Style, ThemeHalf, begun, styles};

fn every_style() -> impl Iterator<Item = &'static dyn Style> {
    styles().iter().chain(begun()).copied()
}

fn is_thieves(style: &'static dyn Style) -> bool {
    style.id() == "phantom-thieves"
}

fn in_style(rt: &mut Runtime<Phantom>, style: &'static dyn Style) {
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
fn list(style: &'static dyn Style, status: Status) -> Runtime<Phantom> {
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
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(text))
}

fn builds(rt: &Runtime<Phantom>) -> u64 {
    rt.state.screen.locals.views()
}

/// The pixels of the element keyed `key`.
fn pixels(rt: &mut Runtime<Phantom>, key: &str) -> Vec<u8> {
    rt.capture_subtree_pixels(key).expect("the window draws on the CPU").rgba().to_vec()
}

/// How many frames the window draws by itself in `seconds`, as Rune's window decides it: the next at
/// once while the last one moves something or left something queued, else when it asked to wake.
fn frames_drawn(rt: &mut Runtime<Phantom>, seconds: f64) -> usize {
    let end = rt.clock() + seconds;
    let (mut frames, mut animating) = (0, false);
    loop {
        let wait = if animating || rt.has_pending_input() || rt.live_pending() {
            FRAME
        } else {
            rt.next_wake().map_or(f64::INFINITY, |w| w.as_secs_f64().max(FRAME))
        };
        if rt.clock() + wait > end {
            return frames;
        }
        animating = rt.frame(wait);
        frames += 1;
    }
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
            let moves = moves && is_thieves(style);
            let mut rt = list(style, status);
            let built = builds(&rt);
            let frames = frames_drawn(&mut rt, 2.0);
            assert_eq!(builds(&rt), built, "{at}: the view isn't built again");
            match (moves, twitches) {
                (true, _) => assert!(frames >= 115, "{at}: it moves: {frames} frames"),
                (_, true) => assert!((1..=30).contains(&frames), "{at}: only as it twitches: {frames} frames"),
                _ => assert_eq!(frames, 0, "{at}"),
            }
            rt.set_system_reduced_motion(true);
            wait(&mut rt, 2.0);
            assert_eq!(frames_drawn(&mut rt, 2.0), 0, "{at}: under Reduce Motion");
        }
    }
}

#[test]
fn a_bar_that_starts_moving_by_itself_goes_on() {
    let mut rt = list(&THIEVES, Status::Paused);
    rt.update(|s, _| s.torrents[0].status = Status::Seeding);
    rt.frame(FRAME);
    let frames = frames_drawn(&mut rt, 1.0);
    assert!(frames > 50, "{frames} frames");
}

#[test]
fn the_shutter_draws_all_its_frames_by_itself() {
    let mut rt = list(&THIEVES, Status::Paused);
    rt.update(|s, _| s.torrents[0].status = Status::Done { reached: None });
    rt.frame(FRAME);
    let frames = frames_drawn(&mut rt, 1.0);
    let whole = (SHUTTER / FRAME) as usize;
    assert!((whole - 1..=whole + 4).contains(&frames), "{frames} frames, of {whole}, then none");
}

/// 200 torrents, the first `still` of them paused and the rest seeding: more rows than the window shows.
fn long_list(still: u64) -> Runtime<Phantom> {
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
    let below = frames_drawn(&mut long_list(40), 2.0);
    assert_eq!(below, 0, "rows below the list's edge move, those in sight don't");

    let mut rt = long_list(0);
    let shown = frames_drawn(&mut rt, 2.0);
    assert!(shown >= 115, "in sight they move: {shown} frames");
    rt.set_live_visible(false);
    rt.frame(FRAME);
    rt.frame(FRAME);
    assert_eq!(frames_drawn(&mut rt, 2.0), 0, "hidden or covered");
    rt.set_live_visible(true);
    let again = frames_drawn(&mut rt, 2.0);
    assert!(again >= 110, "shown again they move again: {again} frames");
}

#[test]
fn a_moving_bar_scrolled_into_sight_moves_and_out_of_it_stops() {
    let mut rt = long_list(40);
    rt.wheel(400.0, 300.0, -1600.0);
    rt.frame(FRAME);
    let frames = frames_drawn(&mut rt, 3.0);
    assert!(frames > 150, "{frames} frames");
    rt.wheel(400.0, 300.0, 5000.0);
    wait(&mut rt, 2.0);
    assert_eq!(frames_drawn(&mut rt, 2.0), 0, "back among the still ones");
}
