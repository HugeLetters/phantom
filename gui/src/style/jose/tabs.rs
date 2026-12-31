//! A panel's tabs, Files and Info, and a window's: words on the night, the one shown marked. Picking another slides the mark there, stretched as a
//! comet is on its way. Three drawings of the mark, until the user picks (#1324, round 4): a gold crescent the word lies in, a panel of the shop's
//! awning, or a sheet of lemon paper over a cream one. What lies under the words, the mark too, is
//! one drawing, the first tab's, so it's under every word and right whatever stands before the tabs. A choice is [`super::choice`]'s.

use std::rc::Rc;

use rune::{Color, El, LineCap, Path, Shape as Drawing, canvas_with, row, text};

use kit::{Glide, Moves, SegmentsData, SegmentsSlot, SegmentsWiring, Shape, Spring, Ui};

use super::backdrop::behind;
use super::fonts::face;
use super::options;
use super::palette::{CREAM, INK, LEMON, LEMON_GLOW, PALE_LEMON, SHEEN, SMOKE};
use super::shapes::{Outline, glow, moved, rounded, soft, star, turned};
use super::text::edged;

const SLIDE: Spring = Spring { omega: 15.0, zeta: 0.72 };
/// The room under a tab's word.
pub const UNDER: f32 = 7.0;

pub fn slot() -> SegmentsSlot {
    SegmentsSlot {
        draw: Rc::new(|ui, s, lead, wiring| if s.tabs { tabs(ui, s, lead, wiring) } else { super::choice::choice(ui, s, wiring) }),
        width: Rc::new(|_, words, small| super::choice::width(words, small)),
    }
}

/// The mark's left end, from the first tab's, and how long it is.
#[derive(Clone, Default)]
struct Mark {
    to: [f32; 2],
    still: bool,
    left: Glide,
    long: Glide,
    at: [f32; 2],
    speed: f32,
}

impl Moves for Mark {
    fn step(&mut self, now: f64) -> bool {
        let go = |g: &mut Glide, to: f32| if self.still { g.land(to, now) } else { g.toward(to, SLIDE, now) };
        let [left, long] = self.to;
        self.at = [go(&mut self.left, left), go(&mut self.long, long)];
        self.speed = self.left.speed();
        !(self.left.rests() && self.long.rests())
    }
}

/// The mark where it is now, in the box of the first tab's word; `y` is that box's middle.
fn drawn(which: u8, mark: &Mark, y: f32, shape: Drawing) -> Drawing {
    let ([at, long], pull) = (mark.at, (mark.speed * 0.012).clamp(-7.0, 7.0));
    // Longer on its way.
    let (left, right) = (at - 0.4 * pull.abs(), at + long + 0.4 * pull.abs());
    match which {
        1 => cradle(shape, [left, right], y, pull),
        2 => panel(shape, [left, right], y, pull),
        _ => paper(shape, [left, right], y, pull, at),
    }
}

/// A crescent on its back that holds the word, rocking as it goes, a star at one of its horns.
fn cradle(shape: Drawing, [left, right]: [f32; 2], y: f32, pull: f32) -> Drawing {
    let (l, r) = (left - 12.0, right + 12.0);
    let at = [(l + r) / 2.0, y - 3.0];
    let moon = moved(&turned(&moon((r - l) / 2.0, 16.5, 4.4), pull * 0.016, [0.0, 0.0]), at[0], at[1]);
    let horn = turned(&[[(r - l) / 2.0 + 0.5, -3.4]], pull * 0.016, [0.0, 0.0])[0];
    let lemon = Color::srgb(LEMON);
    let shape = lit(shape, &moon).fill_path(&Path::new().polygon(moon), lemon);
    shape.fill(star([at[0] + horn[0], at[1] + horn[1]], 4.6, 0.25 + pull * 0.2), Color::srgb(SHEEN))
}

/// A glow round a crescent: `glow` would fill the hollow of it.
fn lit(shape: Drawing, moon: &Outline) -> Drawing {
    let foot = moon[..moon.len() / 2].to_vec();
    (1..=9).rev().fold(shape, |shape, k| {
        shape.stroke_with(foot.clone(), false, 2.0 + 1.2 * k as f32, LineCap::Round, Color::srgb(LEMON_GLOW).alpha(0.05))
    })
}

/// A crescent on its back about its horns' middle, `half` as wide as from there to a horn, `deep` and at most `thick`.
fn moon(half: f32, deep: f32, thick: f32) -> Outline {
    const BENDS: usize = 40;
    let on = |i: usize, deep: f32| {
        let a = std::f32::consts::PI * i as f32 / BENDS as f32;
        // Flatter underneath than half a circle, so a long word lies in it too.
        [half * a.cos(), deep * a.sin().max(0.0).powf(0.72)]
    };
    (0..=BENDS).map(|i| on(i, deep)).chain((0..=BENDS).rev().map(|i| on(i, deep - thick))).collect()
}

/// Where the awning's panels are: from the top of the bar to under the word.
const POLE: f32 = 13.5;
const HEM: f32 = 10.5;
const SCALLOP: f32 = 9.0;

/// A panel of an awning, its hem in scallops that swing by `swing`.
fn hung([left, right]: [f32; 2], y: f32, swing: f32) -> Outline {
    let n = ((right - left) / SCALLOP).round().max(1.0) as usize;
    let each = (right - left) / n as f32;
    let hem = (0..n).rev().flat_map(|i| {
        (0..=8).map(move |k| {
            let a = std::f32::consts::PI * k as f32 / 8.0;
            [left + each * (i as f32 + 0.5 + 0.5 * a.cos()) + swing, y + HEM - 4.0 + a.sin() * 4.6]
        })
    });
    [[left, y - POLE], [right, y - POLE]].into_iter().chain(hem).collect()
}

fn panel(shape: Drawing, [left, right]: [f32; 2], y: f32, pull: f32) -> Drawing {
    let sheet = hung([left - 9.0, right + 9.0], y, -pull * 0.5);
    let shape = glow(shape, &sheet, 5.0, Color::srgb(LEMON_GLOW), 0.3).fill_path(&Path::new().polygon(sheet), Color::srgb(LEMON));
    // Light along the fold at the pole.
    shape.line([left - 9.0, y - POLE + 0.4], [right + 9.0, y - POLE + 0.4], 2.2, LineCap::Butt, Color::srgb(CREAM))
}

/// A sheet of lemon paper over a cream one, both askew their own way, as a button's when it's pointed at.
fn paper(shape: Drawing, [left, right]: [f32; 2], y: f32, pull: f32, at: f32) -> Drawing {
    let (l, r) = (left - 11.0, right + 11.0);
    let lean = pull * 0.9;
    // Its corners differ a little from tab to tab.
    let off = |k: f32| (at * 0.05 + k).sin() * 1.1;
    let sheet = [
        [l + 3.0 + lean, y - 11.5 + off(0.0)],
        [r + 2.0 + lean, y - 13.0 + off(1.3)],
        [r - 4.0 - lean, y + 11.5 + off(2.1)],
        [l - 1.0 - lean, y + 12.5 + off(3.7)],
    ];
    let under =
        [[l + 9.0, y - 8.0], [r + 6.5 + lean, y - 9.0 + off(2.0)], [r + 1.0 - lean, y + 15.0], [l + 5.0 - lean, y + 14.0 + off(0.7)]];
    let [sheet, under] = [soft(&sheet, 1.6), soft(&under, 1.6)];
    let shape = shape.fill(moved(&sheet, 2.0, 4.0), Color::BLACK.alpha(0.35)).fill(under, Color::srgb(CREAM));
    shape.fill(sheet, Color::srgb(LEMON))
}

/// The keyboard's ring, round the whole mark: closer it would be lemon on lemon.
fn ring(long: f32, past: f32, y: f32, color: Color) -> Drawing {
    let round = moved(&rounded(long + 2.0 * past + 11.0, 35.0, 5.0), -past - 5.0, y - 17.5);
    Drawing::new().stroke_with(round, true, 2.0, LineCap::Round, color)
}

/// What every tab has under its word, shown or not: the word goes from `left` to `right`.
fn at_rest(which: u8, shape: Drawing, [left, right]: [f32; 2], y: f32) -> Drawing {
    match which {
        // A new moon, waiting for its light.
        1 => shape.fill_path(&new_moon([left, right], y), Color::srgb(PALE_LEMON).alpha(0.2)),
        2 => {
            let sheet = hung([left - 9.0, right + 9.0], y, 0.0);
            let shape = shape.fill_path(&Path::new().polygon(sheet.clone()), Color::srgb(SMOKE).alpha(0.72));
            let shape = shape.stroke_with(sheet[2..].to_vec(), false, 1.2, LineCap::Round, Color::srgb(PALE_LEMON).alpha(0.4));
            // Opaque and a little into the next panel's, so no joint shows.
            let pole = Color::srgb(CREAM).mix(Color::srgb(SMOKE), 0.15);
            shape.line([left - 9.0, y - POLE + 0.4], [right + 9.5, y - POLE + 0.4], 2.2, LineCap::Butt, pole)
        }
        _ => shape,
    }
}

/// What a tab that isn't shown has more of under the pointer.
fn pointed_at(which: u8, long: f32, y: f32) -> Drawing {
    let (shape, light) = (Drawing::new(), Color::srgb(PALE_LEMON));
    match which {
        1 => shape.fill_path(&new_moon([0.0, long], y), light.alpha(0.5)),
        2 => shape.stroke_with(hung([-9.0, long + 9.0], y, 0.0)[2..].to_vec(), false, 1.2, LineCap::Round, light.alpha(0.85)),
        _ => shape,
    }
}

fn new_moon([left, right]: [f32; 2], y: f32) -> Path {
    Path::new().polygon(moved(&moon((right - left) / 2.0 + 12.0, 16.5, 4.4), (left + right) / 2.0, y - 3.0))
}

fn tabs(ui: &Ui, s: &SegmentsData, lead: Option<El>, wiring: &SegmentsWiring) -> El {
    let which = options::tabs();
    let font = face(14.0);
    // How far the mark reaches past its word, and the room between two words. The awning's panels hang side by side.
    let (past, gap) = match which {
        1 => (12.0, 30.0),
        2 => (9.0, 18.0),
        _ => (11.0, 26.0),
    };
    let widths: Vec<f32> = s.segments.iter().map(|tab| rune::text::measure(&tab.label, &[], font, None).0).collect();
    let from = |i: usize| widths[..i].iter().map(|w| w + gap).sum::<f32>();
    let spans: Rc<[[f32; 2]]> = (0..widths.len()).map(|i| [from(i), from(i) + widths[i]]).collect();
    let mark = widths.get(s.selected).map(|long| {
        let to = [from(s.selected), *long];
        ui.moves::<Mark>(&format!("{}\u{0}mark", s.key), |mark| (mark.to, mark.still) = (to, ui.reduced_motion()))
    });
    // Where the mark is now, for the words' ink.
    let lies = mark.as_ref().map(|mark| mark.borrow().at).unwrap_or_default();
    let mut under = mark.map(|mark| {
        let on_its_way = mark.borrow().on_its_way();
        let spans = spans.clone();
        let all = move |y: f32, shape: Drawing| {
            let shape = spans.iter().fold(shape, |shape, span| at_rest(which, shape, *span, y));
            drawn(which, &mark.borrow(), y, shape)
        };
        behind(if on_its_way {
            ui.canvas_on_clock(|_| f64::INFINITY, move |[_, h], _, shape| all(h / 2.0, shape))
        } else {
            canvas_with(move |[_, h], _| all(h / 2.0, Drawing::new()))
        })
    });
    let tabs: Vec<El> = (0..s.segments.len())
        .map(|i| {
            let (on, long, key) = (i == s.selected, widths[i], s.segments[i].key.clone());
            // Its ink turns as the mark comes under it. The spring has the view built while the mark moves.
            if !ui.reduced_motion() {
                ui.spring(&key, "shown", f32::from(u8::from(on)), SLIDE);
            }
            let [left, right] = spans[i];
            let covered = ((lies[0] + lies[1]).min(right) - lies[0].max(left)).max(0.0) / long.max(1.0);
            let there = ((covered - 0.35) / 0.3).clamp(0.0, 1.0);
            let under = under.take();
            let tab = ui.highlight(key, Shape::Tab).selected(on).takes_focus().on_select(wiring.pick(i)).build(|ui| {
                let hovered = ui.within().hovered && !on;
                let color = ui.tokens().c.border_focus;
                let ring =
                    ui.within().focused.then(|| behind(canvas_with(move |[_, h], _| ring(long, past, h / 2.0, color))).paint_order(1));
                let away = Color::srgb(if hovered { LEMON } else { CREAM });
                let ink = away.mix(Color::srgb(if which == 1 { LEMON } else { INK }), there);
                let word = text(s.segments[i].label.clone()).font(font).color(ink).instant_changes();
                let word = if there < 0.5 || which == 1 { edged(word) } else { word };
                let lit = hovered.then(|| behind(canvas_with(move |[_, h], _| pointed_at(which, long, h / 2.0))));
                // The word first: what comes and goes before it would make it a new one, which fades in.
                row().px(past).child(row().child(word).children(under).children(lit).children(ring))
            });
            wiring.segment(i, tab.no_focus_ring())
        })
        .collect();
    let ends = ui.spacing().s5 + ui.spacing().pane_ends;
    wiring.group(row().px((ends - past).max(0.0)).gap(gap - 2.0 * past).children(lead).children(tabs).key(s.key.to_owned()))
}
