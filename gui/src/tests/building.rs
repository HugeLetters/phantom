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
