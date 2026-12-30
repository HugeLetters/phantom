//! A table's column titles. The one it's sorted by lies on a flat triangle that points the way it sorts, as in the game's
//! lists; one under the pointer, pressed or dragged, on a soft box of the look's light, stronger with each.
//!
//! Both lie under the words.

use rune::{El, Live, Shape, Transition, canvas_with, el};
use rune_kit::SortDir;

use super::palette::Palette;
use kit::{Glide, Moves, Role, Spring, TitleData, Ui};

/// How opaque the box is under the pointer, pressed and dragged.
pub const POINTED: f32 = 0.15;
pub const PRESSED: f32 = 0.23;
pub const DRAGGED: f32 = 0.31;
/// It comes and goes as a row's light does.
const LIT: Spring = Spring { omega: 50.0, zeta: 1.0 };

/// The triangle: how far past the words and their arrow its flat side reaches at either end, and how far past the header's
/// foot its tip goes when it points down: into the first row's room, and under its bar. The list ends at the header's top.
const WIDER: f32 = 27.0;
const TIP: f32 = 3.5;
/// The arrow and the room before it, as the table sets them.
const ARROW: f32 = 14.0;
const GAP: f32 = 2.0;

/// How opaque a title's box is, or the grip of [`super::divider`]: on its way `to` there, or there at once if things are `still`.
#[derive(Clone)]
pub struct Glow {
    pub to: f32,
    pub still: bool,
    pub at: Live<f32>,
    glide: Glide,
}

impl Default for Glow {
    fn default() -> Glow {
        Glow { to: 0.0, still: false, at: Live::new(0.0), glide: Glide::default() }
    }
}

impl Moves for Glow {
    fn step(&mut self, now: f64) -> bool {
        let at = if self.still { self.glide.land(self.to, now) } else { self.glide.toward(self.to, LIT, now) };
        self.at.set(at.clamp(0.0, 1.0));
        !self.glide.rests()
    }
}

/// How opaque the box is of a title that's doing this.
fn strength(d: &TitleData) -> f32 {
    match (d.dragged, d.pressed(), d.hovered()) {
        (true, ..) => DRAGGED,
        (_, true, _) => PRESSED,
        (.., true) => POINTED,
        _ => 0.0,
    }
}

/// The triangle behind words this wide round `middle`, in a header `h` tall.
fn triangle(way: SortDir, [middle, words]: [f32; 2], h: f32) -> [[f32; 2]; 3] {
    let reach = words / 2.0 + WIDER;
    let (flat, tip) = if way == SortDir::Descending { (1.0, h + TIP) } else { (h, 0.0) };
    [[middle - reach, flat], [middle + reach, flat], [middle, tip]]
}

/// The column title's slot ([`kit::ColumnTitle`]), in `pal`.
pub fn column_title(ui: &Ui, d: &TitleData, place: El, pal: &Palette) -> El {
    let (h, skin, all) = (ui.spacing().table_header, &pal.skin, Some(0.0));
    let (to, still) = (pal.boxed(strength(d)), ui.reduced_motion());
    let glow = ui.moves::<Glow>(&d.key, |g| (g.to, g.still) = (to, still));
    let glow = glow.borrow();

    // Pointed at, a title is in the plain ink, as the sorted one is.
    let words = d.words(ui);
    let words = if to > 0.0 { ui.text(Role::Column, d.title) } else { words };
    let (ink, long) = (words.ink(), words.width() + if d.sorted.is_some() { GAP + ARROW } else { 0.0 });
    let (end, pad, sorted) = (d.end, d.pad, skin.sorted);
    let behind = d.sorted.map(|way| {
        let drawing = canvas_with(move |[w, h], _| {
            let middle = if end { w - pad - long / 2.0 } else { pad + long / 2.0 };
            Shape::new().fill(triangle(way, [middle, long], h), sorted)
        });
        drawing.pin(all, all, all, all).inert().instant_changes()
    });
    let lit = (to > 0.0 || glow.on_its_way()).then(|| {
        // By default an element fades in and out, and the box would twice.
        let lit = el().key("lit").h(h).pin(all, all, all, None).instant_changes().transition(Transition::none()).inert();
        lit.radius(ui.tokens().radius.sm).fill(skin.light).live_opacity(&glow.at)
    });
    place.children(lit).children(behind).child(words.in_cell()).children(d.mark(ui, ink))
}
