//! The name over the details in Persona 3 Reload's two styles (#12), on its white bar, beside the size.

use rune::Runtime;

use super::generated::rect_of;
use super::progress::in_style;
use super::{MIB, app, settle, tap, torrent};
use crate::model::Phantom;
use crate::service::MemoryService;
use crate::style::reload::{BOTH, Reload, TITLE_PAST};
use proto::{File, Priority};

/// The pane of a torrent named `name` in `look`, part of it off where `off`.
fn window(look: &'static Reload, name: &str, off: bool) -> Runtime<Phantom> {
    let file = |index, size_bytes, priority| File {
        original: None,
        index,
        path: format!("part {index}").into(),
        size_bytes,
        progress_bytes: Some(0),
        priority,
        missing: false,
        mismatched: false,
        on_disk: false,
        too_big: None,
    };
    let mut service = MemoryService::new().with_torrents(vec![torrent(0, name)]);
    if off {
        service = service.with_files(0, vec![file(0, 1741 * MIB, Priority::Normal), file(1, 4198 * MIB, Priority::Off)]);
    }
    let mut rt = app(service);
    in_style(&mut rt, look);
    tap(&mut rt, "rows/0");
    settle(&mut rt);
    rt
}

/// The bar grows with the name, which is shortened only when no room is left before the size: the bar's end stays short of
/// the size, however wide either is.
#[test]
fn the_title_bar_grows_with_the_name_up_to_the_size() {
    // What may be left over beside a cut name: the gap, the bar's reach, and a character or two the cut can't use.
    const LEFT_OVER: f32 = 24.0 + TITLE_PAST + 32.0;
    let long = "The.Long.Way.Home.2011.Complete.Series.Remastered.Extended.Directors.Cut.2160p.UHD.BluRay.Remux.HDR.DV.TrueHD.Atmos";
    for look in BOTH {
        for off in [false, true] {
            for name in ["Sintel", long] {
                let mut rt = window(look, name, off);
                for width in [640.0, 960.0, 1728.0] {
                    rt.set_viewport((width, 600.0), 2.0);
                    settle(&mut rt);
                    settle(&mut rt);
                    let text = rect_of(&rt, "details-name").expect("the name");
                    let side = rect_of(&rt, "details-side").expect("the size");
                    let free = side[0] - text[0] - text[2];
                    let cut = super::generated::texts_under(&rt, "details-name").concat().contains('…');
                    assert!(free >= TITLE_PAST + 8.0, "{look}, {width}, off: {off}: the bar clear of the size: {free} free");
                    assert_eq!(cut, name == long, "{look}, {width}, off: {off}: {name}");
                    if cut {
                        assert!(free <= LEFT_OVER, "{look}, {width}, off: {off}: the name takes the room: {free} free");
                    }
                }
            }
        }
    }
}
