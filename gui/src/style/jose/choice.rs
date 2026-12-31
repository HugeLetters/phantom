//! A choice of a few values, side by side. In the first drawing they share a track of dark glass, and the chosen one lies on a lemon flag,
//! the list's, which slides from one to the next. In the second each is a price tag of its own: the chosen one is lemon, larger and pinned with a star.

use rune::{Color, El, LineCap, Shape as Drawing, canvas_with, row, text};

use kit::wiring::Flags;
use kit::{FIELD_HEIGHT, Glide, HighlightData, HighlightWiring, Moves, SegmentsData, SegmentsWiring, Shape, Spring, Ui};

use super::backdrop::behind;
use super::button::amounts;
use super::fonts::face;
use super::options;
use super::palette::{CREAM, INK, LEMON, LEMON_GLOW, PALE_LEMON, PLATE, SHEEN, SMOKE, TAPE};
use super::shapes::{Outline, halo, inflate, moved, noise, rounded, soft, star, turned};

const SLIDE: Spring = Spring { omega: 17.0, zeta: 0.7 };
const PAD: f32 = 13.0;
/// Between two tags.
const APART: f32 = 5.0;

fn sizes(small: bool) -> (f32, f32) {
    if small { (FIELD_HEIGHT, 12.0) } else { (28.0, 13.5) }
}

pub fn width(words: &[&str], small: bool) -> f32 {
    let widest = words.iter().map(|w| rune::text::advance(w, face(sizes(small).1))).fold(0.0, f32::max).ceil();
    let apart = if options::segments() == 2 { APART * (words.len() as f32 - 1.0) } else { 0.0 };
    words.len() as f32 * (widest + 2.0 * PAD) + apart
}

/// Where the chosen one is, in segments from the first.
#[derive(Clone, Default)]
struct Slide {
    to: f32,
    still: bool,
    glide: Glide,
    at: f32,
}

impl Moves for Slide {
    fn step(&mut self, now: f64) -> bool {
        self.at = if self.still { self.glide.land(self.to, now) } else { self.glide.toward(self.to, SLIDE, now) };
        !self.glide.rests()
    }
}

pub fn choice(ui: &Ui, s: &SegmentsData, wiring: &SegmentsWiring) -> El {
    let which = options::segments();
    let words: Vec<&str> = s.segments.iter().map(|s| s.label.as_str()).collect();
    let (n, (h, size)) = (words.len().max(1), sizes(s.small));
    let whole = width(&words, s.small);
    let apart = if which == 2 { APART } else { 0.0 };
    let each = (whole - apart * (n as f32 - 1.0)) / n as f32;
    let slide = ui.moves::<Slide>(s.key, |slide| (slide.to, slide.still) = (s.selected as f32, ui.reduced_motion()));
    let on_its_way = slide.borrow().on_its_way();
    let draw = move |at: f32| if which == 2 { tags(at, n, [each, h]) } else { track(at, n, [each, h]) };
    let drawing = if on_its_way {
        ui.canvas_on_clock(|_| f64::INFINITY, move |_, _, _| draw(slide.borrow().at))
    } else {
        let at = slide.borrow().at;
        canvas_with(move |_, _| draw(at))
    };
    let segments = (0..words.len()).map(|i| {
        let on = i == s.selected;
        let built = ui.highlight(format!("{}\u{0}{}", s.key, s.segments[i].key), Shape::Segment).index(i).selected(on).takes_focus();
        let built = built.on_select(wiring.pick(i)).build(|ui| {
            // It turns as the flag comes and goes, so no word is in the flag's ink before it's there.
            let (to, key) = (f32::from(u8::from(on)), format!("{}\u{0}{}", s.key, s.segments[i].key));
            let there = if ui.reduced_motion() { to } else { ui.spring(&key, "ink", to, SLIDE).clamp(0.0, 1.0) };
            let away = Color::srgb(if ui.within().hovered { LEMON } else { CREAM });
            let ink = away.mix(Color::srgb(INK), there);
            let word = text(words[i].to_owned()).font(face(size)).color(ink).instant_changes();
            wiring.segment(i, row().w(each).h(h).center().radius(4.0).child(word).focus_ring(2.0, 3.0, ui.tokens().c.border_focus))
        });
        wiring.ordered(i, built)
    });
    let group = wiring.group(row().w(whole).h(h).gap(apart).child(behind(drawing)).children(segments));
    if s.small { group.key(s.key.to_owned()) } else { wiring.hand_over(group) }
}

/// The chosen one's flag, over a segment `w` wide from `x`, a swallowtail at its left and a point at its right.
fn flag(x: f32, [w, h]: [f32; 2]) -> Outline {
    let (l, r) = (x - 1.0, x + w - 3.0);
    let top = [[l, -2.4], [l + w * 0.3, -3.4], [l + w * 0.65, -1.6], [r, -2.8]];
    let foot = [[r, h + 2.0], [l + w * 0.65, h + 3.2], [l + w * 0.3, h + 1.4], [l, h + 2.4]];
    top.into_iter().chain([[r + 5.0, h * 0.5 - 0.4]]).chain(foot).chain([[l + 6.0, h * 0.5]]).collect()
}

fn track(at: f32, n: usize, [w, h]: [f32; 2]) -> Drawing {
    let frame = rounded(w * n as f32, h, 4.0);
    let shape = Drawing::new().fill(frame.clone(), Color::srgb(SMOKE).alpha(0.8));
    let shape = shape.stroke_with(frame, true, 1.3, LineCap::Round, Color::srgb(PALE_LEMON).alpha(0.6));
    let flag = flag(at * w, [w, h]);
    halo(shape, &flag, 6.0, Color::srgb(LEMON_GLOW), 0.35).fill(flag, Color::srgb(LEMON))
}

fn tags(at: f32, n: usize, [w, h]: [f32; 2]) -> Drawing {
    (0..n).fold(Drawing::new(), |shape, i| {
        let near = (1.0 - (at - i as f32).abs()).clamp(0.0, 1.0);
        let middle = [i as f32 * (w + APART) + w / 2.0, h / 2.0];
        let r = |k: u32| noise(i as u32 * 7 + k) - 0.5;
        // A tag: its top corners cut, each hung a little askew.
        let cut = [
            [-w / 2.0 + 7.0, -h / 2.0],
            [w / 2.0 - 7.0, -h / 2.0],
            [w / 2.0, -h / 2.0 + 6.0],
            [w / 2.0, h / 2.0],
            [-w / 2.0, h / 2.0],
            [-w / 2.0, -h / 2.0 + 6.0],
        ];
        let tag = moved(&turned(&soft(&cut, 1.8), 0.05 * r(3) + if i % 2 == 0 { -0.02 } else { 0.02 }, [0.0, 0.0]), middle[0], middle[1]);
        let mut shape = shape.fill(tag.clone(), Color::srgb(PLATE).alpha(0.9));
        shape = shape.stroke_with(tag.clone(), true, 1.0, LineCap::Round, Color::srgb(PALE_LEMON).alpha(0.4));
        if near > 0.01 {
            let lit = inflate(&tag, 2.4 * near);
            shape = halo(shape, &lit, 6.0, Color::srgb(LEMON_GLOW), 0.35 * near);
            shape = shape.fill(moved(&lit, 1.8, 2.4), Color::srgb(TAPE).alpha(near)).fill(lit, Color::srgb(LEMON).alpha(near));
            let pin = [middle[0] - w / 2.0 + 4.0, 1.0];
            shape = shape.fill(star(pin, 6.8 * near, -0.2), Color::srgb(SMOKE)).fill(star(pin, 5.2 * near, -0.2), Color::srgb(TAPE));
        }
        shape
    })
}

/// One segment's own part, over what its choice draws: under the pointer a wash of lemon, and on the chosen one a sheen, as on a row's flag.
pub fn segment(ui: &Ui, d: &HighlightData, content: El, wiring: &HighlightWiring) -> El {
    let f = d.flags;
    let a = amounts(ui, d.key, Flags { hovered: f.hovered && !f.selected && !f.off, ..Flags::default() });
    let to = f32::from(u8::from(f.selected));
    let chosen = if ui.reduced_motion() { to } else { ui.spring(d.key, "chosen", to, SLIDE).clamp(0.0, 1.0) };
    let over = a.over.min(1.0);
    let wash = canvas_with(move |[w, h], _| {
        let mut shape = Drawing::new();
        if over > 0.003 {
            let pane = moved(&rounded(w - 6.0, h - 6.0, 3.0), 3.0, 3.0);
            shape = shape.fill(pane, Color::srgb(LEMON).alpha(0.2 * over));
        }
        if chosen > 0.003 {
            // Past its word.
            let sheen = vec![[w - 9.0, 1.5], [w - 4.0, 1.5], [w - 7.5, h - 1.5], [w - 12.5, h - 1.5]];
            shape = shape.fill(sheen, Color::srgb(SHEEN).alpha(0.75 * chosen * chosen));
        }
        shape
    });
    wiring.attach(content.child(behind(wash)))
}
