//! The empty list as Phantom's own: the ghost of the status bar, grown to the height of the sheet and past its foot, comes up out of
//! a red shard in the same pose he has below. What there is to say stands beside him, large on a slab thrown askew, with the hint
//! and what to press under it.

use rune::{El, Shape, canvas, col, el, row};

use kit::{Nothing, NothingData, Tone, Ui};
use thieves::coming::{Coming, coming, slam};
use thieves::palette::Palette;
use thieves::shapes::key_seed;
use thieves::title::{Title, title};

/// How far in from the area's top and foot the sheet is whole.
const WHOLE: [f32; 2] = [4.5, 2.0];

pub fn draw(pal: Palette, ui: &Ui, d: &NothingData) -> Option<El> {
    let come = coming(ui, d.key, d.shown, key_seed(d.title))?;
    let [w, h] = d.room;
    // The words' side and his.
    let split = if w < 760.0 { 0.60 } else { 0.57 };
    let small = h < 300.0;

    let tone = match d.what {
        Nothing::Empty => Tone::Good,
        Nothing::Waiting => Tone::Muted,
        Nothing::Lost => Tone::Error,
        Nothing::Outdated => Tone::Warning,
    };
    // The area's foot cuts his hem, as he comes up from behind it. With the star in his hand he's a little smaller, and further left.
    let star = d.what == Nothing::Outdated;
    let tall = (h * 1.03).min(w * 0.56) * if star { 0.94 } else { 1.0 };
    let x = w * (split + 1.0) / 2.0 - tall * if star { 0.60 } else { 0.50 };
    let top = h - tall * 0.93;
    let rises = come.live(move |t| [0.0, (1.0 - slam(t, 0.06, 0.30, 1.5)) * (h - top)]);
    let ghost = super::ghost::large(pal, ui, d.key, tone, tall).absolute(x, top).live_offset(&rises).paint_order(1);

    let most = w * split - if small { 26.0 } else { 44.0 };
    let words = Title { text: d.title, room: [most, if small { 84.0 } else { h * 0.42 }], most: (h * 0.17).max(74.0) };
    let gone = move |t: f32, from: f32| [-(1.0 - slam(t, from, 0.22, 1.2)) * w * split, 0.0];
    let slab = title(pal, &words).live_offset(&come.live(move |t| gone(t, 0.03)));
    let hint = el().live_offset(&come.live(move |t| gone(t, 0.09))).child((d.hint)(ui, (most - 20.0).min(370.0)));
    let action = d.action.clone().map(|action| row().mt(ui.spacing().s3).live_offset(&come.live(move |t| gone(t, 0.13))).child(action));
    let gap = if small { 18.0 } else { 30.0 };
    let left = col().absolute(if small { 18.0 } else { w * 0.045 }, 0.0).w(most).h(h).justify_center().items_start().gap(gap);
    let left = left.child(slab).child(col().pl(6.0).gap(ui.spacing().s3).items_start().child(hint).children(action)).paint_order(2);

    let sheet = el().pin(Some(-4.0), Some(WHOLE[0]), Some(-4.0), Some(WHOLE[1])).clip_rounded(0.0);
    let inner = el().size(w, h).absolute(4.0, -WHOLE[0]);
    Some(sheet.child(inner.child(shard(pal, &come, d.what, [w, h], split)).child(ghost).child(left)))
}

/// The shard he comes out of: down the right of the sheet, leaning as the poster's do, a strip of it broken off before it.
fn shard(pal: Palette, come: &Coming, what: Nothing, [w, h]: [f32; 2], split: f32) -> El {
    const PAST: f32 = 40.0;
    let lean = (h * 0.34).min(w * 0.20);
    let at = |x: f32, y: f32| [x + lean * (0.5 - y / h), y];
    let x = w * split;
    let wide = (w * 0.012).clamp(7.0, 16.0);
    let main = vec![at(x + wide * 2.0, -PAST), [w + PAST, -PAST], [w + PAST, h + PAST], at(x + wide * 2.0, h + PAST)];
    let strip = vec![at(x - wide * 0.4, -PAST), at(x + wide, -PAST), at(x + wide * 0.4, h + PAST), at(x - wide * 1.6, h + PAST)];
    let shape = match what {
        // His red and a red shard would be one.
        Nothing::Lost => Shape::new().fill(strip, pal.primary).fill(main, pal.paper),
        // There's only his outline yet, and the shard's.
        Nothing::Waiting => Shape::new().fill(strip, pal.primary),
        Nothing::Empty | Nothing::Outdated => Shape::new().fill(strip, pal.paper).fill(main, pal.primary),
    };
    let by = come.live(move |t| [(1.0 - slam(t, 0.0, 0.2, 0.0)) * (w * (1.0 - split) + lean), 0.0]);
    canvas(shape).size(w, h).absolute(0.0, 0.0).inert().live_offset(&by)
}
