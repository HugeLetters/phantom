//! A torrent's row coming to the list and leaving it ([`crate::views`]' `row_motion`): in Phantom Thieves it slams in
//! and slides out, in Persona 3 Reload's two it's a short step, in the other styles it's there and gone at once. Checked on every frame.

use std::collections::BTreeMap;

use proto::{Snapshot, TorrentCommand, TorrentId, TorrentInfo};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::progress::in_style;
use super::wired::every_style;
use super::{app, settle, torrent};
use crate::model::Phantom;
use crate::service::{Connection, Live, MemoryService};
use crate::style::phantom::PHANTOM;
use crate::style::reload::BOTH;
use crate::style::setting::{Setting, Values};
use crate::style::thieves::THIEVES;
use crate::style::{AppStyle, Built, RowMotion, Style};

const TICK: f64 = 1.0 / 120.0;
/// Frames enough for any way to be over.
const WHOLE: usize = 80;
/// A row's height in Phantom Thieves.
const ROW: f32 = 28.0;

fn listed(id: TorrentId) -> TorrentInfo {
    let mut t = torrent(id, &format!("Torrent {id}"));
    (t.status, t.download_bytes_per_sec) = (proto::Status::Paused, 0);
    t
}

fn window(style: &'static dyn AppStyle, count: TorrentId) -> Runtime<Phantom> {
    let mut rt = app(MemoryService::new().with_torrents((0..count).map(listed).collect()).paused());
    in_style(&mut rt, style);
    rt.set_viewport((960.0, 600.0), 2.0);
    for _ in 0..4 {
        settle(&mut rt);
    }
    rt.state.screen.locals.hold_turning(true);
    rt.check_live_only(false);
    rt
}

/// The service's next word: the torrents as `change` leaves them.
fn hear(rt: &mut Runtime<Phantom>, change: impl FnOnce(&mut Vec<TorrentInfo>) + 'static) {
    rt.update(|s, _| {
        let mut torrents = s.torrents.clone();
        change(&mut torrents);
        let (epoch, version) = s.latest;
        s.apply(Live::Snapshot(Snapshot { epoch, version: version + 1, torrents, watching: s.pane.watched(), ..Default::default() }));
    });
}

/// Where each row is seen from the list's top left, by its torrent; those that left apart.
#[derive(Debug, Clone, Default, PartialEq)]
struct Seen {
    rows: BTreeMap<TorrentId, [f32; 2]>,
    left: BTreeMap<TorrentId, [f32; 2]>,
    views: u64,
}

fn seen(rt: &Runtime<Phantom>) -> Seen {
    let mut seen = Seen { views: rt.state.screen.locals.views(), ..Default::default() };
    for e in rt.elements().into_iter().filter(|e| !e.exiting) {
        let Some((above, id)) = e.path.rsplit_once("/viewport/rows/") else { continue };
        let Ok(id) = id.parse() else { continue };
        let rows = if above.ends_with("/leaving") { &mut seen.left } else { &mut seen.rows };
        rows.insert(id, [e.rect[0], e.rect[1]]);
    }
    seen
}

fn frames(rt: &mut Runtime<Phantom>, count: usize) -> Vec<Seen> {
    (0..count)
        .map(|_| {
            rt.frame(TICK);
            seen(rt)
        })
        .collect()
}

fn close(a: [f32; 2], b: [f32; 2]) -> bool {
    (a[0] - b[0]).abs() < 1.0 && (a[1] - b[1]).abs() < 1.0
}

/// Every row in sight before is where it was.
fn stays(at: &str, before: &Seen, after: &Seen) {
    for (id, [x, y]) in before.rows.iter().filter(|(_, at)| (84.0 - ROW..560.0).contains(&at[1])) {
        let Some(now) = after.rows.get(id).or(after.left.get(id)) else { continue };
        assert!((now[1] - y).abs() < 1.0 && (now[0] - x).abs() < 1.0, "{at}: {id} from {:?} to {now:?}", [x, y]);
    }
}

/// Nothing moves: each row is where it is in the last frame, and none that left is drawn. (More of a long list is
/// laid out a frame later, out of sight.)
fn still(at: &str, seen: &[Seen]) {
    let last = &seen[seen.len() - 1];
    for (i, s) in seen.iter().enumerate() {
        assert!(s.left.is_empty() && !s.rows.is_empty(), "{at}, frame {i}: {:?}", s.left);
        for (id, at_first) in s.rows.iter().filter(|(_, at)| (0.0..600.0).contains(&at[1])) {
            assert_eq!(Some(at_first), last.rows.get(id), "{at}, frame {i}: {id}");
        }
    }
}

/// No row moves sideways, and one that left isn't drawn by us: Rune fades it out where it was, and
/// closes its gap, in every look the same.
fn as_rune_has_it(at: &str, way: &[Seen]) {
    for (i, s) in way.iter().enumerate() {
        assert!(s.left.is_empty(), "{at}, frame {i}");
        assert!(s.rows.iter().all(|(id, [x, _])| *x == way[0].rows[id][0]), "{at}, frame {i}: {s:?}");
    }
}

#[test]
fn a_torrent_added_slams_in_from_the_right_while_the_rows_below_make_room() {
    let mut rt = window(&THIEVES, 6);
    let before = seen(&rt);
    hear(&mut rt, |t| t.insert(2, listed(50)));
    let way = frames(&mut rt, WHOLE);
    let rests = &way[WHOLE - 1];
    stays("as it sets off", &before, &way[0]);
    let x: Vec<f32> = way.iter().map(|s| s.rows[&50][0] - rests.rows[&50][0]).collect();
    assert!(x[0] >= 899.0, "from out of sight: {x:?}");
    let past = x.iter().copied().fold(f32::MAX, f32::min);
    // Its band's point is 9 points from the list's frame (#1864).
    assert!((-8.1..-7.0).contains(&past), "past its place, in the list's frame: {past}");
    // 0.38 s, at 120 frames a second.
    let there = x.iter().rposition(|x| x.abs() > 0.5).expect("it moves");
    assert!((40..=46).contains(&there), "there after {there} frames");
    for (id, by) in [(0, 0.0), (1, 0.0), (2, ROW), (5, ROW)] {
        let y: Vec<f32> = way.iter().map(|s| s.rows[&id][1] - before.rows[&id][1]).collect();
        assert!(y.is_sorted() && (y[WHOLE - 1] - by).abs() < 0.1, "{id}: {y:?}");
        assert!((y[31] - by).abs() < 0.1, "{id} has made room in 0.25 s: {y:?}");
    }
}

#[test]
fn a_torrent_removed_slides_out_to_the_right_and_then_its_gap_closes() {
    let mut rt = window(&THIEVES, 6);
    let before = seen(&rt);
    hear(&mut rt, |t| drop(t.remove(2)));
    let way = frames(&mut rt, WHOLE);
    stays("as it sets off", &before, &way[0]);
    let x: Vec<f32> = way.iter().filter_map(|s| s.left.get(&2)).map(|at| at[0] - before.rows[&2][0]).collect();
    assert!(x.is_sorted() && x[35] < 900.0 && x[37] >= 899.0, "out in 0.3 s: {x:?}");
    let y: Vec<f32> = way.iter().map(|s| before.rows[&3][1] - s.rows[&3][1]).collect();
    assert!(y[..36].iter().all(|y| y.abs() < 0.1), "the gap waits for it: {y:?}");
    assert!(y.is_sorted() && (y[67] - ROW).abs() < 0.1, "and closes in 0.25 s: {y:?}");
    assert!(way[WHOLE - 1].left.is_empty(), "gone");
}

/// The view is built as it sets off and once it has landed, never between.
#[test]
fn no_view_is_built_on_a_rows_way() {
    let mut rt = window(&THIEVES, 6);
    for change in [|t: &mut Vec<TorrentInfo>| t.insert(2, listed(50)), |t: &mut Vec<TorrentInfo>| drop(t.remove(2))] {
        hear(&mut rt, change);
        let way = frames(&mut rt, WHOLE);
        assert_eq!(way[1].views, way[42].views, "built on the way");
        assert!(way[WHOLE - 1].views > way[42].views, "it lands");
        assert_eq!(way[WHOLE - 1].views, way[WHOLE - 8].views, "and rests");
    }
}

#[test]
fn in_every_other_style_a_row_is_there_and_gone_at_once() {
    let slams = |style: &'static dyn AppStyle| crate::style::ThemeHalf::defaults(style).build().row_motion.is_some();
    let others: Vec<_> = every_style().filter(|style| !slams(*style)).collect();
    assert!(others.iter().any(|style| style.id() == "phantom"));
    for style in others {
        let mut rt = window(style, 6);
        hear(&mut rt, |t| t.insert(2, listed(50)));
        still(style.id(), &frames(&mut rt, 20));
        hear(&mut rt, |t| drop(t.remove(3)));
        as_rune_has_it(style.id(), &frames(&mut rt, WHOLE));
    }
}

#[test]
fn only_a_torrent_added_or_removed_moves_a_row() {
    // The app's start.
    let mut rt = app(MemoryService::new().with_torrents((0..6).map(listed).collect()).paused());
    in_style(&mut rt, &THIEVES);
    rt.set_viewport((960.0, 600.0), 2.0);
    let start = frames(&mut rt, 20);
    assert!(start.iter().all(|s| s.rows.len() == 6 && s.left.is_empty()), "the start: {start:?}");
    let apart = |s: &Seen| s.rows.values().zip(s.rows.values().skip(1)).all(|(a, b)| close([a[0], a[1] + ROW], *b));
    assert!(start.iter().all(apart), "the start: {start:?}");

    let mut rt = window(&THIEVES, 100);
    // How the rows stand below one another: a sort shifts their steps to the right, on the spring it always had.
    let heights = |seen: Vec<Seen>| {
        seen.into_iter().map(|s| Seen { rows: s.rows.into_iter().map(|(id, [_, y])| (id, [0.0, y])).collect(), ..s }).collect::<Vec<_>>()
    };
    let sorts: fn(&mut Phantom) = |s| crate::model::sort_by(s, crate::model::layout::Column::Name);
    for _ in 0..2 {
        rt.update(move |s, _| sorts(s));
        still("a sort", &heights(frames(&mut rt, 20)));
    }
    hear(&mut rt, |t| t.reverse());
    still("the service's own order", &heights(frames(&mut rt, 20)));
    rt.update(|_, tx| tx.scroll_to_instant("table/viewport", 0.0, 900.0));
    still("a scroll", &heights(frames(&mut rt, 20)));

    // The service away and back within a frame, and with a view between, with other torrents.
    rt.update(|s, _| {
        s.apply(Live::Connection(Connection::Connecting));
        s.apply(Live::Connection(Connection::Connected { since: std::time::Instant::now() }));
    });
    hear(&mut rt, |t| drop(t.splice(33..36, (500..504).map(listed))));
    let lands = |at: &str, seen: Vec<Seen>| {
        assert!(seen.iter().all(|s| s.left.is_empty() && s.rows.values().all(|at| at[0] < 60.0)), "{at}: {seen:?}");
    };
    lands("a new connection", frames(&mut rt, 20));
    rt.update(|s, _| {
        let (epoch, torrents) = (s.latest.0 + 1, s.torrents[5..].to_vec());
        s.apply(Live::Snapshot(Snapshot { epoch, version: 1, torrents, watching: s.pane.watched(), ..Default::default() }));
    });
    lands("a service started again", frames(&mut rt, 20));

    in_style(&mut rt, &crate::style::phantom::PHANTOM);
    frames(&mut rt, 4);
    in_style(&mut rt, &THIEVES);
    lands("another theme", frames(&mut rt, 20));
}

#[test]
fn a_torrent_an_undo_brings_back_slams_in() {
    let mut rt = window(&THIEVES, 6);
    crate::model::command(&mut *rt.state.service, &[2], TorrentCommand::Remove);
    frames(&mut rt, WHOLE);
    assert!(!seen(&rt).rows.contains_key(&2));
    rt.key(crate::shortcuts::keys(crate::commands::InApp::Undo)[0].event());
    let back = (0..60).find_map(|_| frames(&mut rt, 1).pop().filter(|s| s.rows.contains_key(&2))).expect("it's back");
    assert!(back.rows[&2][0] > 800.0, "{back:?}");
    assert!(frames(&mut rt, WHOLE).pop().expect("frames").rows[&2][0] < 60.0);
}

#[test]
fn fifty_at_once_take_as_long_as_one() {
    let mut rt = window(&THIEVES, 1000);
    hear(&mut rt, |t| drop(t.splice(3..3, (2000..2050).map(listed))));
    let way = frames(&mut rt, WHOLE);
    still("after 0.4 s", &way[48..]);
    hear(&mut rt, |t| drop(t.drain(3..53)));
    let way = frames(&mut rt, WHOLE);
    still("after 0.57 s", &way[69..]);
    assert!(way[0].left.len() < 20, "only those in sight are drawn leaving: {}", way[0].left.len());
}

#[test]
fn a_row_thats_leaving_takes_no_press_and_no_key() {
    let mut rt = window(&THIEVES, 6);
    let (x, y) = rt.find("rows/2").expect("a row");
    rt.pointer_move(x, y);
    hear(&mut rt, |t| drop(t.remove(2)));
    let way = frames(&mut rt, 6);
    assert!(way[5].left.contains_key(&2), "still in sight");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    frames(&mut rt, 1);
    assert!(rt.state.table.selected().next().is_none(), "its press goes nowhere");
    assert!(rt.elements().iter().filter(|e| e.path.contains("/leaving/")).all(|e| e.inert && !e.focusable));
    let read = rt.accessibility_tree();
    let rows = read.nodes.iter().filter(|(_, n)| n.role() == rune::rune_a11y::Role::Row && n.author_id() == Some("2"));
    assert_eq!(rows.count(), 0, "nor does a screen reader find it");
    // The keys walk over the torrents there are.
    rt.update(|s, tx| {
        s.table.select("1");
        tx.focus("table", true);
    });
    frames(&mut rt, 1);
    rt.key(KeyEvent { key: Key::Down, mods: Mods::default() });
    frames(&mut rt, 1);
    assert_eq!(rt.state.table.selected().collect::<Vec<_>>(), ["3"]);
}

/// The selected one removed: its details pane goes down on its own way, the rows on theirs, together.
#[test]
fn a_selected_torrent_removed_leaves_with_its_pane() {
    let mut rt = window(&THIEVES, 30);
    super::tap(&mut rt, "rows/3");
    frames(&mut rt, WHOLE);
    let before = seen(&rt);
    rt.update(|s, _| {
        let ids = crate::model::selection(s);
        crate::model::remove(s, &ids, false)
    });
    let way = frames(&mut rt, WHOLE);
    assert!(rt.state.table.selected().next().is_none(), "the selection goes at once, as ever");
    let set_off = way.iter().position(|s| !s.left.is_empty()).expect("it leaves");
    stays("as it sets off", &before, &way[set_off]);
    let last = &way[WHOLE - 1];
    assert!(last.left.is_empty() && (before.rows[&4][1] - last.rows[&4][1] - ROW).abs() < 0.1);
}

#[test]
fn under_reduce_motion_a_row_is_there_and_gone_at_once() {
    let mut rt = window(&THIEVES, 6);
    rt.set_system_reduced_motion(true);
    frames(&mut rt, 2);
    hear(&mut rt, |t| t.insert(2, listed(50)));
    still("added", &frames(&mut rt, 20));
    hear(&mut rt, |t| drop(t.remove(3)));
    as_rune_has_it("removed", &frames(&mut rt, WHOLE));
}

/// Scrolled down, what comes or goes above moves nothing in sight.
#[test]
fn rows_out_of_sight_above_move_nothing() {
    for scrolled in [900.0, 910.0] {
        let mut rt = window(&THIEVES, 100);
        rt.update(move |_, tx| tx.scroll_to_instant("table/viewport", 0.0, scrolled));
        settle(&mut rt);
        let before = seen(&rt);
        let in_sight =
            |s: &Seen| s.rows.iter().filter(|(_, at)| (100.0..500.0).contains(&at[1])).map(|(id, at)| (*id, at[1])).collect::<Vec<_>>();
        hear(&mut rt, |t| t.insert(2, listed(5000)));
        let way = frames(&mut rt, 30);
        assert!(
            way.iter().all(|s| in_sight(s) == in_sight(&before)),
            "added above, from {scrolled}: {:?} {:?}",
            in_sight(&before),
            in_sight(&way[0])
        );
        hear(&mut rt, |t| drop(t.remove(1)));
        let way = frames(&mut rt, 30);
        assert!(
            way.iter().all(|s| in_sight(s) == in_sight(&before)),
            "removed above, from {scrolled}: {:?} {:?}",
            in_sight(&before),
            in_sight(&way[0])
        );
        assert!(way.iter().all(|s| s.left.is_empty()));
    }
}

/// No row in sight jumps as one in sight leaves a scrolled list: from the middle, the first in sight, and its end.
#[test]
fn in_a_scrolled_list_the_rows_set_off_from_where_they_are() {
    for (scrolled, row) in [(900.0, 40), (910.0, 32), (896.0, 32), (1e6, 95), (1e6, 99)] {
        let at = format!("row {row} from {scrolled}");
        let mut rt = window(&THIEVES, 100);
        rt.update(move |_, tx| tx.scroll_to_instant("table/viewport", 0.0, scrolled));
        settle(&mut rt);
        let before = seen(&rt);
        hear(&mut rt, move |t| drop(t.remove(row)));
        let way = frames(&mut rt, WHOLE);
        stays(&at, &before, &way[0]);
        for pair in way.windows(2) {
            for (id, [_, y]) in &pair[0].rows {
                let jump = pair[1].rows.get(id).map_or(0.0, |at| at[1] - y);
                assert!(jump.abs() < 12.0, "{at}: {id} jumps by {jump}");
            }
        }
        still(&at, &way[69..]);
    }
}

#[test]
fn the_first_torrent_slams_in_and_the_last_slides_out() {
    let mut rt = window(&THIEVES, 1);
    hear(&mut rt, |t| t.clear());
    let way = frames(&mut rt, WHOLE);
    assert!(way[10].left.contains_key(&0) && way[WHOLE - 1].left.is_empty(), "{way:?}");
    assert!(rt.find("table").is_none(), "then the empty list's words");
    hear(&mut rt, |t| t.push(listed(7)));
    let way = frames(&mut rt, WHOLE);
    assert!(way[1].rows[&7][0] > 700.0 && way[WHOLE - 1].rows[&7][0] < 60.0, "{way:?}");
}

/// Added and removed again midway, and the other way round: it goes on from where it is.
#[test]
fn a_row_turned_round_midway_goes_on_from_where_it_is() {
    let mut rt = window(&THIEVES, 6);
    hear(&mut rt, |t| drop(t.remove(2)));
    let out = frames(&mut rt, 26).pop().expect("frames");
    hear(&mut rt, |t| t.insert(2, listed(2)));
    let back = frames(&mut rt, 1).pop().expect("a frame");
    assert!((back.rows[&2][0] - out.left[&2][0]).abs() < 60.0, "{out:?} {back:?}");
    assert!((back.rows[&3][1] - out.rows[&3][1]).abs() < 1.0);
    let on = frames(&mut rt, 7).pop().expect("frames");
    hear(&mut rt, |t| drop(t.remove(2)));
    let out = frames(&mut rt, 1).pop().expect("a frame");
    assert!((out.left[&2][0] - on.rows[&2][0]).abs() < 60.0, "{on:?} {out:?}");
}

/// Added above the first row while the list stands at its top: Rune keeps that row where it is as far as the list can
/// scroll, in every look. No row jumps, whether the list already scrolled, begins to, or is too short to.
#[test]
fn rows_added_above_the_first_one_make_no_row_jump() {
    for (count, above, below) in [(100, 1, 0), (16, 1, 9), (16, 3, 0), (17, 2, 0), (6, 2, 0)] {
        let at = format!("{above} above {count}, {below} below");
        let mut rt = window(&THIEVES, count);
        let before = seen(&rt);
        hear(&mut rt, move |t| {
            drop(t.splice(0..0, (500..500 + above).map(listed)));
            t.extend((600..600 + below).map(listed));
        });
        let way = frames(&mut rt, WHOLE);
        stays(&at, &before, &way[0]);
        for pair in way.windows(2) {
            for (id, [_, y]) in &pair[0].rows {
                let jump = pair[1].rows.get(id).map_or(0.0, |at| at[1] - y);
                assert!(jump.abs() < 6.0 * (above + below) as f32, "{at}: {id} jumps by {jump}");
            }
        }
        still(&at, &way[48..]);
    }
}

/// The distance, the times and the overshoot are the style's to say.
#[test]
fn a_styles_own_values_say_how_a_row_moves() {
    struct Drifts;
    impl AppStyle for Drifts {}

    impl Style for Drifts {
        fn id(&self) -> &'static str {
            "drifts"
        }
        fn name(&self) -> &'static str {
            "Drifts"
        }
        fn settings(&self) -> &'static [Setting] {
            PHANTOM.settings()
        }
        fn build(&self, settings: &Values, parent: crate::style::Parent) -> Built {
            let drift = RowMotion { far: 28.0, out_of_sight: false, enter: 0.1, past: 0.0, past_most: 0.0, leave: 0.1, room: 0.2 };
            Built { row_motion: Some(drift), ..PHANTOM.build(settings, parent) }
        }
    }
    let mut rt = window(&Drifts, 6);
    let before = seen(&rt);
    hear(&mut rt, |t| t.insert(2, listed(50)));
    let way = frames(&mut rt, WHOLE);
    let rests = &way[WHOLE - 1];
    let x: Vec<f32> = way.iter().map(|s| s.rows[&50][0] - rests.rows[&50][0]).collect();
    assert!((x[0] - 28.0).abs() < 0.1 && x.iter().all(|x| *x > -0.1), "{x:?}");
    assert!((9..=13).contains(&x.iter().rposition(|x| *x > 0.1).expect("it moves")), "{x:?}");
    let y: Vec<f32> = way.iter().map(|s| s.rows[&5][1] - before.rows[&5][1]).collect();
    assert!(y[14] < y[WHOLE - 1] - 0.1 && y[26] == y[WHOLE - 1], "the rows below take longer than the row: {y:?}");
    hear(&mut rt, |t| drop(t.remove(2)));
    let way = frames(&mut rt, WHOLE);
    let gone = way.iter().rposition(|s| s.left.contains_key(&50)).expect("it leaves");
    assert!((34..=38).contains(&gone), "gone and its gap closed after {gone} frames");
    let far = way.iter().filter_map(|s| s.left.get(&50)).map(|at| at[0] - rests.rows[&50][0]).fold(0.0, f32::max);
    assert!((far - 28.0).abs() < 0.1, "to {far}");
}

/// No two rows lie on each other in any frame, one that leaves included: each is a row's height from the next.
fn apart(at: &str, way: &[Seen]) {
    for (i, s) in way.iter().enumerate() {
        let mut y: Vec<f32> = s.rows.values().chain(s.left.values()).map(|at| at[1]).collect();
        y.sort_by(f32::total_cmp);
        assert!(y.windows(2).all(|w| w[1] - w[0] > STEP - 0.1), "{at}, frame {i}: {s:?}");
    }
}

/// A row's height in Persona 3 Reload.
const STEP: f32 = 30.0;

/// Persona 3 Reload: a short step from the right, its room there at once; out the same way, then the rows below go up at once.
#[test]
fn in_persona_3_reload_a_row_takes_a_short_step_and_no_row_lies_on_another() {
    for look in BOTH {
        let mut rt = window(look, 8);
        // In the middle, five at once, and the last.
        for (at, count) in [(2, 1), (3, 5), (8, 1)] {
            let what = format!("{look}: {count} at {at}");
            let before = seen(&rt);
            hear(&mut rt, move |t| drop(t.splice(at..at, (50..50 + count).map(listed))));
            let way = frames(&mut rt, WHOLE);
            apart(&what, &way);
            still(&what, &way[19..]);
            let rests = &way[WHOLE - 1];
            for id in 50..50 + count {
                let x: Vec<f32> = way.iter().map(|s| s.rows[&id][0] - rests.rows[&id][0]).collect();
                assert!((x[0] - 36.0).abs() < 0.1 && x.is_sorted_by(|a, b| a >= b) && x[14] > 0.0, "{what}: {x:?}");
            }
            for (id, at) in &before.rows {
                assert!(way.iter().all(|s| s.rows[id] == rests.rows[id]), "{what}: {id} from {at:?} moves once");
            }

            let before = seen(&rt);
            hear(&mut rt, move |t| t.retain(|t| !(50..50 + count).contains(&t.id)));
            let way = frames(&mut rt, WHOLE);
            apart(&what, &way);
            stays(&what, &before, &way[0]);
            let gone = way.iter().position(|s| s.left.is_empty()).expect("they leave");
            assert!((8..=10).contains(&gone), "{what}: gone after {gone} frames");
            // The gap is there until then, and closes in the frame they're gone.
            assert!(way[..gone].iter().all(|s| s.rows.iter().all(|(id, at)| close(*at, before.rows[id]))), "{what}: {way:?}");
            still(&what, &way[gone..]);
            let far = way[gone - 1].left.iter().map(|(id, at)| at[0] - before.rows[id][0]).fold(0.0, f32::max);
            assert!((20.0..=36.1).contains(&far), "{what}: {far}");
        }
    }
}

/// Undone as it still leaves, it comes back from where it is; and the first torrent of an empty list steps in too.
#[test]
fn in_persona_3_reload_a_row_turned_round_and_the_first_one_step_in() {
    for look in BOTH {
        let mut rt = window(look, 6);
        hear(&mut rt, |t| drop(t.remove(2)));
        let out = frames(&mut rt, 5).pop().expect("frames");
        hear(&mut rt, |t| t.insert(2, listed(2)));
        let way = frames(&mut rt, WHOLE);
        apart("turned round", &way);
        assert!((way[0].rows[&2][0] - out.left[&2][0]).abs() < 12.0, "{look}: {out:?} {:?}", way[0]);
        assert!(way.iter().all(|s| s.rows.len() == 6), "{look}: it's there in every frame");

        let mut rt = window(look, 0);
        hear(&mut rt, |t| t.push(listed(7)));
        let way = frames(&mut rt, WHOLE);
        let x: Vec<f32> = way.iter().filter_map(|s| s.rows.get(&7)).map(|at| at[0]).collect();
        assert!(x.len() >= WHOLE - 1 && (x[0] - x[x.len() - 1] - 36.0).abs() < 0.1, "{look}: {x:?}");
    }
}

#[test]
fn in_persona_3_reload_reduce_motion_has_a_row_there_and_gone_at_once() {
    for look in BOTH {
        let mut rt = window(look, 6);
        rt.set_system_reduced_motion(true);
        frames(&mut rt, 2);
        hear(&mut rt, |t| t.insert(2, listed(50)));
        still("added", &frames(&mut rt, 20));
        hear(&mut rt, |t| drop(t.remove(3)));
        as_rune_has_it("removed", &frames(&mut rt, WHOLE));
    }
}
