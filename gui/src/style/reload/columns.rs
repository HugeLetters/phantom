//! The list's column titles. The one it's sorted by lies on a flat triangle that points the way it sorts, as in the game's
//! lists; one under the pointer, pressed or dragged, on a soft box of the look's light, stronger with each.
//!
//! The triangle is behind the words, in the header's background, which draws what the grips said of their titles. A box is
//! its grip's, over them, and has the title once more on it. A table without grips, as the files', has neither.

use std::cell::RefCell;
use std::rc::Rc;

use rune::{El, Live, Shape, Transition, canvas_with, el, row};
use rune_kit::SortDir;

use super::palette::Palette;
use kit::{Glide, GripData, Icon, Moves, Role, Spring, Ui};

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

/// The triangle of the header being built, if it's sorted: which way, the middle of the words and their arrow from the
/// header's left, and how wide they are.
type Sorted = Rc<RefCell<Option<(SortDir, [f32; 2])>>>;
const SORTED: &str = "columns\u{0}sorted";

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
fn strength(d: &GripData, hovered: bool) -> f32 {
    match (d.dragged, d.pressed, hovered) {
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

/// The header's background in `pal`, on `el`.
pub fn header(ui: &Ui, el: El, pal: &Palette) -> El {
    let (sorted, ink, all) = (Sorted::default(), pal.skin.sorted, Some(0.0));
    // The grips are built after this, and it's drawn after them.
    *ui.local::<Sorted>(SORTED).borrow_mut() = sorted.clone();
    let drawing = canvas_with(move |[_, h], _| match *sorted.borrow() {
        Some((way, words)) => Shape::new().fill(triangle(way, words, h), ink),
        None => Shape::new(),
    });
    el.child(drawing.pin(all, all, all, all).instant_changes())
}

/// The column grip's slot ([`kit::ColumnGrip`]), in `pal`.
pub fn column_grip(ui: &Ui, d: &GripData, hovered: bool, grip: El, pal: &Palette) -> El {
    let ([w, h], skin) = ([d.width, ui.spacing().table_header], &pal.skin);
    // One that isn't quiet is in the plain ink, as the sorted one is in the header.
    let title = ui.text(Role::Column, d.title);
    let words = title.width() + if d.sorted.is_some() { GAP + ARROW } else { 0.0 };
    let middle = if d.end { w - d.pad - words / 2.0 } else { d.pad + words / 2.0 };
    if let Some(way) = d.sorted {
        ui.local::<Sorted>(SORTED).borrow().replace(Some((way, [d.start + middle, words])));
    }

    let (to, still) = (pal.boxed(strength(d, hovered)), ui.reduced_motion());
    let glow = ui.moves::<Glow>(&format!("{}\u{0}title", d.key), |g| (g.to, g.still) = (to, still));
    let glow = glow.borrow();
    if to == 0.0 && !glow.on_its_way() {
        return grip;
    }
    let layer = || el().size(w, h).pin(Some(0.0), Some(0.0), None, None).instant_changes();
    // By default an element fades in and out, and the box would twice.
    let over = layer().transition(Transition::none()).inert().a11y_hidden();
    let over = over.child(layer().radius(ui.tokens().radius.sm).fill(skin.light).live_opacity(&glow.at));
    // As the box goes, a quiet title is quiet at once.
    if to == 0.0 && d.sorted.is_none() {
        return grip.child(over);
    }
    let ink = title.ink();
    let line = row().size(w, h).center_y().gap(GAP).px(d.pad).pin(Some(0.0), Some(0.0), None, None);
    let line = if d.end { line.justify_end() } else { line }.child(title.build());
    let (over, line) = match d.sorted {
        None => (over, line),
        Some(way) => {
            let sorted = skin.sorted;
            let behind = canvas_with(move |[_, h], _| Shape::new().fill(triangle(way, [middle, words], h), sorted));
            let arrow = if way == SortDir::Ascending { Icon::SortAscending } else { Icon::SortDescending };
            let over = over.child(behind.size(w, h).pin(Some(0.0), Some(0.0), None, None).instant_changes());
            (over, line.child(rune::icon(ui.icon(arrow), ARROW).color(ink)))
        }
    };
    grip.child(over.child(line))
}
