//! A page that drops from behind its tabs, as the game deals a list's rows out from under the red band: it comes down whole, leaning,
//! past its place and back, and knocks the page left off the foot before it. To a tab on the left it goes the other way: the
//! page picked comes up from the foot, and the one left goes up behind the tabs.

use std::rc::Rc;

use rune::El;

use super::palette::Palette;
use kit::{Pace, PageTurn, PageTurnData, Spring, Ui};

/// It lands a little past its place, as the details pane and a torrent's row do.
const SPRING: Spring = Spring { omega: 25.0, zeta: 0.74 };
/// How far it leans as it sets off, in radians.
const LEANS: f32 = 0.05;
/// How far apart the two pages are on the way.
const APART: f32 = 26.0;

pub fn block(_: Palette) -> PageTurn {
    PageTurn { pace: Pace::Spring(SPRING), draw: Rc::new(draw) }
}

fn draw(_: &Ui, d: PageTurnData) -> Vec<El> {
    let (high, forward) = (d.room[1], d.forward);
    let way = if forward { 1.0 } else { -1.0 };
    // One that goes up goes as far as it's tall, and one that comes down as well, so the two are never far apart.
    let [first, second] = d.tall.clone();
    let by = d.place(move |at| [0.0, if forward { -(second.get().min(high) + APART) * (1.0 - at) } else { (high + APART) * (1.0 - at) }]);
    let off = d.place(move |at| [0.0, if forward { (high + APART) * at } else { -(first.get().min(high) + APART) * at }]);
    // It straightens as it comes, and the one left leans as it's knocked off.
    let lean = d.amount(move |at| -LEANS * way * (1.0 - at));
    let fall = d.amount(move |at| LEANS * way * at);
    let old = d.old.live_offset(&off).live_rotation(&fall).origin(0.0, 0.0).paint_order(-1);
    vec![d.new.live_offset(&by).live_rotation(&lean).origin(0.0, 0.0), old]
}
