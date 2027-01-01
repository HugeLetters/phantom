//! The details pane's way in and out ([`crate::views`]' `pane_motion`): one piece with the divider, the list's foot
//! riding on it. Checked on every frame, in every style.

use rune::{Key, KeyEvent, Mods, Runtime};

use super::progress::in_style;
use super::wired::every_style;
use super::{app, settle, torrent};
use crate::model::Phantom;
use crate::service::MemoryService;
use crate::style::phantom::PHANTOM;
use crate::style::setting::{Setting, Values};
use crate::style::{AppStyle, Built, PaneMotion, Style};
use crate::ui::{Pace, Spring};

const TICK: f64 = 1.0 / 120.0;

fn service(count: u64) -> MemoryService {
    let mut torrents: Vec<_> = (0..count).map(|i| torrent(i as _, &format!("Torrent {i}"))).collect();
    for t in &mut torrents {
        (t.status, t.download_bytes_per_sec) = (proto::Status::Paused, 0);
    }
    MemoryService::new().with_torrents(torrents).paused()
}

fn window_on(service: MemoryService, style: &'static dyn AppStyle, size: (f32, f32)) -> Runtime<Phantom> {
    let mut rt = app(service);
    in_style(&mut rt, style);
    rt.set_viewport(size, 2.0);
    for _ in 0..4 {
        settle(&mut rt);
    }
    rt.state.screen.locals.hold_turning(true);
    rt.check_live_only(false);
    rt
}

fn window(style: &'static dyn AppStyle, count: u64) -> Runtime<Phantom> {
    window_on(service(count), style, (960.0, 600.0))
}

fn files(count: usize) -> Vec<proto::File> {
    let file = |index| proto::File {
        original: None,
        index,
        path: format!("{index:02} Track.flac").into(),
        size_bytes: 1 << 20,
        progress_bytes: Some(0),
        priority: proto::Priority::Normal,
        missing: false,
        mismatched: false,
        on_disk: false,
        too_big: None,
    };
    (0..count).map(file).collect()
}

fn rect(rt: &Runtime<Phantom>, key: &str) -> Option<[f32; 4]> {
    rt.elements().into_iter().find(|e| !e.exiting && e.path.ends_with(&format!("/{key}"))).map(|e| e.rect)
}

fn press(rt: &mut Runtime<Phantom>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
}

fn escape(rt: &mut Runtime<Phantom>) {
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
}

/// One frame: the list's foot, the top of what the pane takes, the row `row`'s foot, and the views built for it.
#[derive(Debug, Clone, Copy)]
struct Seen {
    foot: f32,
    pane: Option<f32>,
    row: Option<f32>,
    views: u64,
}

fn frames(rt: &mut Runtime<Phantom>, row: &str, count: usize) -> Vec<Seen> {
    let mut views = rt.state.screen.locals.views();
    let one = |_| {
        rt.frame(TICK);
        let now = rt.state.screen.locals.views();
        let all = rt.elements();
        let rect = |key: &str| all.iter().find(|e| !e.exiting && e.path.ends_with(&format!("/{key}"))).map(|e| e.rect);
        let list = rect("list").expect("the list");
        let row = rect(row).map(|r| r[1] + r[3]);
        let seen = Seen { foot: list[1] + list[3], pane: rect("pane-slot").map(|r| r[1]), row, views: now - views };
        views = now;
        seen
    };
    (0..count).map(one).collect()
}

/// [`frames`] until it's there: the view is built for that, and nothing moves any more.
fn way(rt: &mut Runtime<Phantom>, row: &str) -> Vec<Seen> {
    // No more than are looked at: one that's there at once has landed in the first of them.
    let mut seen = frames(rt, row, 8);
    let landed = |last: &[Seen]| {
        last.iter().any(|s| s.views > 0) && last[4..].iter().all(|s| s.views == 0) && last.iter().all(|s| s.foot == last[0].foot)
    };
    while !landed(&seen[seen.len() - 8..]) {
        assert!(seen.len() < 120, "it lands: {seen:?}");
        seen.extend(frames(rt, row, 1));
    }
    seen
}

fn motion(style: &'static dyn AppStyle) -> PaneMotion {
    crate::style::ThemeHalf::defaults(style).build().pane_motion
}

/// Whether its pane takes all its room in one frame, as one that comes with a splash does.
fn at_once(style: &'static dyn AppStyle) -> bool {
    motion(style).enter == Pace::Timed(0.0)
}

/// Whether it gives all of it back in one: its style draws it leaving over the list ([`crate::ui::Ui::with_exit`]), and the
/// view is built as it goes.
fn leaves_at_once(style: &'static dyn AppStyle) -> bool {
    motion(style).leave == Pace::Timed(0.0)
}

/// They meet on every frame, and the foot goes only one way but for a slap's overshoot, no more than 8 points.
fn meets(at: &str, style: &'static dyn AppStyle, seen: &[Seen], up: bool) {
    let feet: Vec<f32> = seen.iter().map(|s| s.foot).collect();
    for (i, s) in seen.iter().enumerate() {
        assert!(s.pane.is_none_or(|top| (top - s.foot).abs() < 0.01), "{at}, frame {i}: {s:?} of {feet:?}");
    }
    let last = *feet.last().expect("frames");
    let enter = motion(style).enter;
    let at_once = if up { at_once(style) } else { leaves_at_once(style) };
    let slaps = matches!(enter, Pace::Spring(spring) if spring.zeta < 1.0);
    let past = if slaps && up { 8.0 } else { 0.0 };
    let least = feet.iter().copied().fold(f32::MAX, f32::min);
    let end = if up { last } else { feet[0] };
    // On its way it goes by half points, and it may stand between two.
    assert!(least >= end - past - 0.25, "{at}: to {least}, past {end}: {feet:?}");
    let far = feet[0] - last > 100.0;
    assert_eq!(slaps && up && far, up && least < last - 1.0, "{at}: only a slap goes past its place: {feet:?}");
    assert!(at_once || feet.windows(2).all(|f| (f[1] - f[0]).abs() < 45.0), "{at}: a jump: {feet:?}");
}

/// The view is built as it sets off (twice: the pane's own tables, or the service's word that no details are sent any
/// more) and once it's there (twice: the list's table hears of its height), never between.
fn built_at_the_ends(at: &str, seen: &[Seen]) {
    let on: Vec<usize> = seen.iter().enumerate().filter(|(_, s)| s.views > 0).map(|(i, _)| i).collect();
    let rests = seen.iter().rposition(|s| (s.foot - seen[seen.len() - 1].foot).abs() > 0.01).expect("it moves") + 1;
    assert!(on.iter().all(|i| *i < 2 || *i >= rests), "{at}: built on {on:?}, at rest from {rests}");
    assert!(on.iter().filter(|i| **i >= rests).count() <= 2, "{at}: built on {on:?}, at rest from {rests}");
}

/// The row whose feet these are moves on every frame as its neighbours do, and stays as the pane lands.
fn no_jump(at: &str, seen: &[Seen], at_once: bool) {
    let feet: Vec<f32> = seen.iter().map(|s| s.row.expect("the row is laid out")).collect();
    assert!(at_once || feet.windows(2).all(|f| (f[1] - f[0]).abs() < 45.0), "{at}: a jump: {feet:?}");
    let land = seen.iter().rposition(|s| s.views > 0).expect("it lands").saturating_sub(2).max(usize::from(at_once));
    assert!(feet[land..].iter().all(|f| (f - feet[feet.len() - 1]).abs() < 8.0), "{at}: it stays as it lands: {feet:?}");
}

#[test]
fn in_every_style_the_lists_foot_rides_on_the_pane_and_no_view_is_built_on_the_way() {
    ride(15, 2);
}

#[test]
fn in_every_style_a_long_lists_foot_rides_on_the_pane_too() {
    ride(1000, 1);
}

fn ride(count: u64, rounds: u32) {
    for style in every_style() {
        let mut rt = window(style, count);
        for round in 0..rounds {
            let at = format!("{}, {count}, round {round}", style.id());
            press(&mut rt, "rows/1");
            let seen = way(&mut rt, "rows/1");
            meets(&format!("{at}, in"), style, &seen, true);
            built_at_the_ends(&format!("{at}, in"), &seen);
            assert!(rect(&rt, "details").is_some());
            escape(&mut rt);
            let seen = way(&mut rt, "rows/1");
            meets(&format!("{at}, out"), style, &seen, false);
            if !leaves_at_once(style) {
                built_at_the_ends(&format!("{at}, out"), &seen);
            }
            assert!(rect(&rt, "details").is_none(), "{at}: gone");
        }
    }
}

/// The edge pushes up a selected row it would cover: it's whole on every frame, and goes nowhere as it lands. The
/// pointer, which picked it, is over another row by then, or over the pane: no view is built for that on the way.
#[test]
fn in_every_style_a_selected_row_at_the_foot_is_pushed_up_whole() {
    pushed_up(15, 0.0);
}

#[test]
fn in_every_style_a_selected_row_at_the_foot_of_a_scrolled_list_is_too() {
    pushed_up(1000, 9000.0);
}

fn pushed_up(count: u64, scroll: f32) {
    for style in every_style() {
        let at = format!("{}, {count} from {scroll}", style.id());
        let mut rt = window(style, count);
        rt.update(move |_, tx| tx.scroll_to_instant("table/viewport", 0.0, scroll));
        settle(&mut rt);
        let foot = rect(&rt, "list").map(|r| r[1] + r[3]).expect("the list");
        let whole = |e: &rune::ElementInfo| {
            let row = e.path.split_once("/table/viewport/rows/")?.1.parse::<u64>().ok()?;
            (!e.exiting && e.rect[1] + e.rect[3] <= foot).then_some(row)
        };
        let last = rt.elements().iter().filter_map(whole).max().expect("a whole row");
        let row = format!("table/viewport/rows/{last}");
        press(&mut rt, &row);
        let seen = way(&mut rt, &row);
        let cut: Vec<_> = seen.iter().enumerate().filter(|(_, s)| s.row.is_none_or(|r| r > s.foot + 0.5)).collect();
        assert!(cut.is_empty(), "{at}: cut on {cut:?}");
        no_jump(&at, &seen, at_once(style));
        let there = seen.last().expect("frames");
        assert!((there.foot - there.row.expect("the row")).abs() < 0.3, "{at}: right above the pane: {there:?}");
        // One that's there at once has no way to build none on: the pointer is over it by then.
        if !at_once(style) {
            built_at_the_ends(&at, &seen);
        }
        assert_ne!(rt.state.screen.hot, Some(last as _), "{at}: the pointer isn't on it any more");
        escape(&mut rt);
        let seen = way(&mut rt, &row);
        no_jump(&format!("{at}, out"), &seen, leaves_at_once(style));
        if !leaves_at_once(style) {
            built_at_the_ends(&format!("{at}, out"), &seen);
        }
    }
}

/// Scrolled to its end, the list comes down with the leaving pane, its last row at the edge.
#[test]
fn in_every_style_the_lists_end_comes_down_with_the_pane() {
    for style in every_style() {
        let mut rt = window(style, 1000);
        press(&mut rt, "table/viewport/rows/1");
        way(&mut rt, "rows/1");
        rt.update(|_, tx| tx.scroll_to_instant("table/viewport", 0.0, 1e6));
        settle(&mut rt);
        escape(&mut rt);
        let seen = way(&mut rt, "table/viewport/rows/999");
        let off: Vec<_> = seen.iter().map(|s| s.foot - s.row.expect("the last row")).collect();
        assert!(off.iter().all(|o| (o - off[0]).abs() < 1.0), "{}: {off:?}", style.id());
        no_jump(style.id(), &seen, leaves_at_once(style));
    }
}

/// Turned round midway, it goes on from where it is: no frame moves it further than the frames round it do.
#[test]
fn in_every_style_turned_round_midway_it_goes_on_from_where_it_is() {
    every_style().filter(|s| !at_once(*s)).for_each(turned_round);
}

fn turned_round(style: &'static dyn AppStyle) {
    let mut rt = window(style, 15);
    press(&mut rt, "rows/1");
    let mut feet: Vec<f32> = frames(&mut rt, "rows/1", 7).iter().map(|s| s.foot).collect();
    escape(&mut rt);
    feet.extend(frames(&mut rt, "rows/1", 4).iter().map(|s| s.foot));
    press(&mut rt, "rows/2");
    feet.extend(way(&mut rt, "rows/1").iter().map(|s| s.foot));
    let step: Vec<f32> = feet.windows(2).map(|f| f[1] - f[0]).collect();
    assert!(step.windows(2).all(|s| (s[1] - s[0]).abs() < 14.0), "{}: {feet:?}", style.id());
}

/// A style's way in may be a spring and its way out timed, or the other way round.
#[test]
fn a_spring_and_a_timed_way_take_over_from_each_other() {
    struct Mixed(PaneMotion);
    impl AppStyle for Mixed {}

    impl Style for Mixed {
        fn id(&self) -> &'static str {
            "mixed"
        }
        fn name(&self) -> &'static str {
            "Mixed"
        }
        fn settings(&self) -> &'static [Setting] {
            PHANTOM.settings()
        }
        fn build(&self, settings: &Values, parent: crate::style::Parent) -> Built {
            Built { pane_motion: self.0, ..PHANTOM.build(settings, parent) }
        }
    }
    const SPRING: Pace = Pace::Spring(Spring { omega: 27.0, zeta: 0.78 });
    const TIMED: Pace = Pace::Timed(0.18);
    static MIXED: [Mixed; 2] = [
        Mixed(PaneMotion { enter: SPRING, leave: TIMED, lean: 0.0, under: 0.0 }),
        Mixed(PaneMotion { enter: TIMED, leave: SPRING, lean: 0.0, under: 0.0 }),
    ];
    for style in &MIXED {
        let mut rt = window(style, 15);
        press(&mut rt, "rows/1");
        meets("in", style, &way(&mut rt, "rows/1"), true);
        escape(&mut rt);
        meets("out", style, &way(&mut rt, "rows/1"), false);
        turned_round(style);
    }
}

#[test]
fn in_every_style_another_torrent_changes_the_contents_alone() {
    for style in every_style() {
        let mut rt = window(style, 15);
        press(&mut rt, "rows/1");
        let there = way(&mut rt, "rows/1").last().expect("frames").foot;
        press(&mut rt, "rows/2");
        let seen = frames(&mut rt, "rows/2", 40);
        assert!(seen.iter().all(|s| s.foot == there && s.pane == Some(there)), "{}: {seen:?}", style.id());
    }
}

/// How opaque each element that stays is.
fn shown(rt: &Runtime<Phantom>) -> Vec<(String, i32)> {
    rt.elements().into_iter().filter(|e| !e.exiting).map(|e| (e.path, (e.opacity * 100.0).round() as i32)).collect()
}

/// A tab's content takes the other's place at once where the look says (#1864): on the first frame nothing of the last tab's
/// is still there fading, and the next one's is whole. In the other styles the two fade through each other.
#[test]
fn in_every_style_the_panes_tabs_change_as_it_says() {
    for style in every_style() {
        let mut rt = window_on(service(3).with_files(1, files(4)), style, (960.0, 600.0));
        press(&mut rt, "rows/1");
        way(&mut rt, "rows/1");
        for (tab, shows) in [("tab-info", "info"), ("tab-files", "files")] {
            press(&mut rt, tab);
            rt.frame(TICK);
            let first = shown(&rt);
            let leaving = rt.elements().iter().any(|e| e.exiting);
            for _ in 0..3 {
                settle(&mut rt);
            }
            let fades = leaving || first != shown(&rt);
            assert_eq!(fades, style.id() != "phantom-thieves", "{}: to {shows}", style.id());
        }
    }
}

/// Rows the pane covers on its way are laid out, but no press reaches them.
#[test]
fn in_every_style_a_row_the_pane_covers_takes_no_press() {
    for style in every_style() {
        let mut rt = window(style, 15);
        let (x, y) = rt.find("rows/13").expect("a row");
        press(&mut rt, "rows/1");
        let seen = frames(&mut rt, "rows/1", 14);
        assert!(seen[13].foot < y - 14.0 && rect(&rt, "rows/13").is_some(), "{}: covered, still laid out: {seen:?}", style.id());
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(TICK);
        assert!(rt.state.table.is_selected("1") && !rt.state.table.is_selected("13"), "{}", style.id());
        assert_ne!(rt.state.screen.hot, Some(13), "{}: nor the pointer", style.id());
    }
}

#[test]
fn in_every_style_under_reduce_motion_its_there_and_gone_in_one_frame() {
    for style in every_style() {
        let mut rt = window(style, 15);
        rt.set_system_reduced_motion(true);
        rt.frame(TICK);
        let closed = rect(&rt, "list");
        press(&mut rt, "rows/1");
        let seen = frames(&mut rt, "rows/1", 20);
        assert!(seen[1..].iter().all(|s| s.foot == seen[19].foot), "{}: {seen:?}", style.id());
        escape(&mut rt);
        frames(&mut rt, "rows/1", 2);
        assert_eq!(rect(&rt, "list"), closed, "{}", style.id());
    }
}

/// Nor does a screen reader find it on the screen while the pane is on its way. (Rows are no Tab stops, covered or not.)
#[test]
fn in_every_style_a_row_the_pane_covers_has_no_place_for_a_screen_reader() {
    let placed = |rt: &Runtime<Phantom>| {
        let tree = rt.accessibility_tree();
        let row = tree.nodes.iter().find(|(_, n)| n.role() == rune::rune_a11y::Role::Row && n.author_id() == Some("13"));
        row.expect("row 13 in the accessibility tree").1.bounds().is_some()
    };
    for style in every_style().filter(|s| !at_once(*s)) {
        let mut rt = window(style, 15);
        assert!(placed(&rt), "{}", style.id());
        press(&mut rt, "rows/1");
        frames(&mut rt, "rows/1", 14);
        assert!(!placed(&rt), "{}: covered", style.id());
    }
}

/// Its torrent deleted, the pane leaves as it was, its files with it.
#[test]
fn in_every_style_the_pane_of_a_deleted_torrent_leaves_whole() {
    for style in every_style() {
        let mut rt = window_on(service(15).with_files(1, files(4)), style, (960.0, 600.0));
        press(&mut rt, "rows/1");
        way(&mut rt, "rows/1");
        let drawn = |rt: &Runtime<Phantom>| -> Vec<_> {
            // Where it stood, or over the list, in a style that draws it leaving there.
            let of = |e: &rune::ElementInfo| e.path.split("/details/").nth(1).map(|p| (p.to_owned(), e.text.clone(), e.label.clone()));
            rt.elements().iter().filter(|e| !e.exiting && (e.text.is_some() || e.label.is_some())).filter_map(of).collect()
        };
        // What a style plays over a pane that comes is over.
        frames(&mut rt, "rows/1", 80);
        let whole = drawn(&rt);
        crate::model::command(&mut *rt.state.service, &[1], proto::TorrentCommand::Remove);
        let seen = frames(&mut rt, "rows/2", 8);
        let goes = seen[7].foot > seen[0].foot && seen[7].pane.is_some();
        assert!(leaves_at_once(style) || goes, "{}: on its way: {seen:?}", style.id());
        assert!(rt.state.torrents.iter().all(|t| t.id != 1));
        assert!(!whole.is_empty());
        assert_eq!(drawn(&rt), whole, "{}", style.id());
        assert_eq!(rt.state.pane.left.as_ref().map(|(_, status)| status), Some(&proto::Status::Paused));
        way(&mut rt, "rows/2");
        assert!(rect(&rt, "pane-slot").is_none(), "{}: gone", style.id());
    }
}

/// Files that come once it's on its way make it taller: it goes on to there, with no jump.
#[test]
fn in_every_style_files_that_come_late_turn_no_corner() {
    for style in every_style().filter(|s| !at_once(*s)) {
        let mut rt = window_on(service(3).with_files(1, files(12)).details_after(0.06), style, (960.0, 600.0));
        press(&mut rt, "rows/1");
        let seen = way(&mut rt, "rows/1");
        let views: Vec<_> = seen.iter().enumerate().filter(|(_, s)| s.views > 0).map(|(i, _)| i).collect();
        assert!(views.iter().any(|i| (5..18).contains(i)), "{}: they came on the way: {views:?}", style.id());
        let feet: Vec<f32> = seen.iter().map(|s| s.foot).collect();
        let step: Vec<f32> = feet.windows(2).map(|f| f[1] - f[0]).collect();
        assert!(step.windows(2).all(|s| (s[1] - s[0]).abs() < 14.0), "{}: {feet:?}", style.id());
        let mut at_once = window_on(service(3).with_files(1, files(12)), style, (960.0, 600.0));
        press(&mut at_once, "rows/1");
        assert_eq!(feet.last(), way(&mut at_once, "rows/1").last().map(|s| &s.foot), "{}: as tall in the end", style.id());
    }
}

/// Dragged by the divider, it's there at once: only its coming and going moves.
#[test]
fn in_every_style_a_drag_of_the_divider_is_followed_at_once() {
    for style in every_style() {
        let mut rt = window(style, 15);
        press(&mut rt, "rows/1");
        let there = way(&mut rt, "rows/1").last().expect("frames").foot;
        let (x, y) = rt.find("divider").expect("the divider");
        rt.pointer_down(x, y);
        rt.pointer_move(x, y + 40.0);
        let seen = frames(&mut rt, "rows/1", 3);
        assert!(seen[1].foot - there > 30.0 && seen[1].foot == seen[2].foot, "{}: from {there}: {seen:?}", style.id());
    }
}

#[test]
fn in_every_style_in_the_smallest_window_they_ride_together_too() {
    for style in every_style() {
        let mut rt = window_on(service(15), style, (640.0, 320.0));
        press(&mut rt, "rows/1");
        let seen = way(&mut rt, "rows/1");
        meets(&format!("{}, in", style.id()), style, &seen, true);
        escape(&mut rt);
        let seen = way(&mut rt, "rows/1");
        meets(&format!("{}, out", style.id()), style, &seen, false);
    }
}

/// Its way out from where it stands: no frame of it is further from there than one of the way's steps.
fn leaves_from_where_it_stands(at: &str, style: &'static dyn AppStyle, rt: &mut Runtime<Phantom>) {
    let stands = rect(rt, "list").map(|r| r[1] + r[3]).expect("the list");
    escape(rt);
    let mut seen = vec![Seen { foot: stands, pane: None, row: None, views: 0 }];
    seen.extend(way(rt, "rows/1"));
    meets(at, style, &seen, false);
}

/// Open as the window draws its first frame, as when it's closed and opened again on a selection.
#[test]
fn in_every_style_a_pane_open_from_the_first_frame_leaves_from_where_it_stands() {
    for style in every_style() {
        let mut rt = Runtime::new(
            Phantom::new(Box::new(service(15))),
            crate::views::view,
            (960.0, 600.0),
            rune::Env { system_dark: true, scale: 2.0 },
        );
        rt.poll = Some(crate::poll);
        rt.on_key = Some(crate::on_key);
        in_style(&mut rt, style);
        rt.state.table.select("1");
        rt.check_live_only(false);
        for _ in 0..4 {
            settle(&mut rt);
        }
        rt.state.screen.locals.hold_turning(true);
        assert!(rect(&rt, "details").is_some(), "{}: open", style.id());
        leaves_from_where_it_stands(style.id(), style, &mut rt);
    }
}

#[test]
fn in_every_style_a_pane_dragged_taller_leaves_from_where_it_stands() {
    for style in every_style() {
        let mut rt = window(style, 15);
        press(&mut rt, "rows/1");
        way(&mut rt, "rows/1");
        let (x, y) = rt.find("divider").expect("the divider");
        rt.pointer_down(x, y);
        rt.pointer_move(x, y - 100.0);
        rt.pointer_up(x, y - 100.0);
        settle(&mut rt);
        leaves_from_where_it_stands(style.id(), style, &mut rt);
    }
}
