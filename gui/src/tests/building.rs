//! What building the main view goes through (#1904): a torrent out of sight costs next to nothing, as the view is built for
//! every key, press and change.

use super::wired::{every_style, in_style_with};
use super::{FRAME, app, settle, torrent};
use crate::commands::LOOKED_UP;
use crate::model::opening::{Item, OpenMany, What};
use crate::platform::Show;
use crate::service::MemoryService;
use crate::views::table::MEASURED;

/// How many status words one build of the view measures for their column, and how many times it looks the selection up, with
/// `n` torrents in one status.
fn built(n: u64) -> [usize; 2] {
    let mut rt = app(MemoryService::new().with_torrents((0..n).map(|id| torrent(id, &format!("Torrent {id}"))).collect()).stalled());
    rt.check_live_only(false);
    settle(&mut rt);
    rt.update(|s, _| s.table.select("1"));
    settle(&mut rt);
    let before = (MEASURED.get(), LOOKED_UP.get(), rt.state.screen.locals.views());
    rt.update(|_, _| {});
    rt.frame(FRAME);
    assert_eq!(rt.state.screen.locals.views() - before.2, 1, "the view is built once");
    [MEASURED.get() - before.0, LOOKED_UP.get() - before.1]
}

/// The rule: a build measures each status word once, and looks the selection up for the window, never for a row: as often
/// for three torrents as for more than are in sight.
#[test]
fn a_build_does_no_more_for_more_torrents() {
    let few = built(3);
    assert_eq!(few[0], 1, "one status among them, measured once");
    for n in [40, 400] {
        assert_eq!(built(n), few, "{n} torrents: words measured, and looks at the selection");
    }
}

/// The rule: nothing in a resting row keeps Rune from dropping it, so the list scrolls with no view built, in every style.
/// With the pointer on it only Persona 3's styles build, for the row it left: the pointer moves the others' rows itself.
#[test]
fn the_list_scrolls_with_no_view_built_in_every_style() {
    for (style, on_it) in every_style().flat_map(|style| [(style, false), (style, true)]) {
        let torrents = (0..200).map(|id| torrent(id, &format!("Torrent {id}"))).collect();
        let mut rt = in_style_with(style, MemoryService::new().with_torrents(torrents).paused());
        rt.check_live_only(false);
        if on_it {
            rt.pointer_move(400.0, 300.0);
        }
        settle(&mut rt);
        let (built, first) = (rt.state.screen.locals.views(), rt.find("toggle-button-0").is_some());
        for _ in 0..40 {
            rt.wheel(400.0, 300.0, -48.0);
            rt.frame(FRAME);
        }
        assert!(first && rt.find("toggle-button-0").is_none() && rt.find("toggle-button-60").is_some(), "{}: it scrolled far", style.id());
        let most = u64::from(on_it && !["phantom", "phantom-thieves", "joses-shop"].contains(&style.id()));
        let views = rt.state.screen.locals.views() - built;
        assert!(views <= most, "{}, the pointer on it: {on_it}: {views} views built", style.id());
    }
}

/// The rule: what's behind the list moves on without the view, in a frame that brings new rows too (#1903). Rune builds the
/// whole view for a frame with both, if what moves is a region drawn anew.
#[test]
fn the_list_scrolls_over_what_moves_with_no_view_built_in_every_style() {
    let mut built = Vec::new();
    for style in every_style() {
        let id = style.id();
        let torrents = (0..400).map(|id| torrent(id, &format!("Torrent {id}"))).collect();
        let mut rt = in_style_with(style, MemoryService::new().with_torrents(torrents).paused());
        rt.check_live_only(false);
        rt.state.screen.locals.hold_turning(false);
        rt.window_focus(true);
        (0..30).for_each(|_| _ = rt.frame(FRAME));
        let (before, mut pictures, mut last) = (rt.state.screen.locals.views(), 0, Vec::new());
        for _ in 0..120 {
            rt.wheel(400.0, 300.0, -48.0);
            rt.frame(FRAME);
            let now: Vec<_> = rt.element_shaders().iter().map(|s| s.params[0]).collect();
            pictures += usize::from(now != std::mem::replace(&mut last, now.clone()));
        }
        assert!(rt.find("toggle-button-0").is_none(), "{id}: it scrolled");
        assert!(last.is_empty() || pictures >= 10, "{id}: {pictures} pictures in 2 s");
        built.push((id, pictures, rt.state.screen.locals.views() - before));
    }
    assert!(built.iter().filter(|(_, pictures, _)| *pictures > 0).count() >= 4, "{built:?}: it moves in four styles");
    assert!(built.iter().all(|(.., views)| *views == 0), "a style, its pictures and the views built: {built:?}");
}
/// The rule: what the pointer or a file opened shows no focus, so the focus its first button takes, or gives up as it
/// closes, builds no second view.
#[test]
fn a_dialog_opens_and_closes_in_one_build_in_every_style() {
    for style in every_style() {
        let mut rt = in_style_with(style, MemoryService::new().stalled());
        rt.check_live_only(false);
        let film = Item { path: "/srv/Film.mkv".into(), of: Some(1), unfinished: None, how: Show::Open };
        for (way, asks) in [("opens", Some(OpenMany { what: What::Torrents, items: vec![film] })), ("closes", None)] {
            let built = rt.state.screen.locals.views();
            rt.update(|s, _| s.open_many = asks);
            rt.frame(FRAME);
            assert_eq!(rt.state.screen.locals.views() - built, 1, "{}: it {way}", style.id());
            settle(&mut rt);
        }
    }
}
