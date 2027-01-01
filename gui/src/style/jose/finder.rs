//! ⌘P, the command palette: the menus' glass in their rim, under a strip of torn tape one types on; headings on torn lemon
//! labels, the chosen row on the list's flag. A crescent hangs on its side, and the shop's stars float round it ([`super::stars`]).

use rune::{Color, El, LineCap, Shape, TextStyle, canvas_with, el, row};

use kit::blocks::Highlight;
use kit::style::Spacing;
use kit::style::spacing::{PaletteRoom, Sides};
use kit::{BackdropData, Editor, FieldData, Ground, HighlightData, HighlightWiring, PLACEHOLDER_INSET, Ui};

use super::backdrop::behind;
use super::flag::flag;
use super::floats::{At, Coming, Pose};
use super::fonts::face;
use super::menu::{CORNER, crescent, glass, ring_shape, shadow};
use super::palette::{INK, LEMON, LEMON_GLOW, NAVY, PALE_LEMON, SMOKE, TAPE};
use super::shapes::{Outline, crescent as sleeper, ease, flat, glow, moved, tape, turned, wave};
use super::stars;
use super::sway::swaying;
use super::text::by_hand;

/// What a heading lies on while it's stuck to the list's top.
pub const STUCK: u32 = 0x0c1c58;
/// The magnifier, on what one types on.
pub const SEARCH_INK: u32 = NAVY;
/// How long until it has come to rest, its stars popped in.
const COMES: f32 = 0.75;
/// How long its pop takes, a menu's.
const POPS: f32 = 0.26;
/// The smoke behind the words, a menu's.
const SMOKED: f32 = 0.6;
/// How far past the glass the chosen row's flag reaches.
const PAST: f32 = 15.0;

/// How it's laid out.
pub fn room(was: &Spacing) -> Spacing {
    let palette = PaletteRoom {
        search: 52.0,
        search_past: Sides { left: 15.0, top: 10.0, right: 15.0, bottom: 0.0 },
        search_pad: Sides { left: 27.0, top: 0.0, right: 27.0, bottom: 8.0 },
        search_gap: 10.0,
        list: Sides { top: 2.0, ..Sides::default() },
        rows: Sides { left: 12.0, top: 2.0, right: 12.0, bottom: 8.0 },
        heading: Sides { left: 4.0, top: 6.0, right: 10.0, bottom: 0.0 },
        under: 18.0,
    };
    Spacing { palette, palette_row: 30.0, palette_icon: 15.0, ..*was }
}

/// When the palette opened.
#[derive(Default)]
struct Opened(Option<f64>);

const OPENED: &str = "palette\u{0}opened";

/// Whether the palette is what's being drawn on what floats.
pub fn is_open(ui: &Ui) -> bool {
    ui.local::<Opened>(OPENED).borrow().0.is_some()
}

/// Whether `el` holds what's keyed `key`.
fn holds(el: &El, key: &str) -> bool {
    el.key_ref() == Some(key) || el.children.iter().any(|part| holds(part, key))
}

/// The panel behind the search row and the rows. It comes as a menu does.
pub fn panel(ui: &Ui, d: &BackdropData, el: El) -> El {
    let nothing = holds(&el, "empty");
    let coming = Coming::new(ui, d, COMES, |secs| Pose { shows: (secs / 0.09).min(1.0) });
    // It pops as a menu does: the view is built for that until it has.
    let age = coming.secs();
    if age < POPS {
        ui.clock();
    }
    let back = canvas_with(|[w, h], _| shadow(w, h)).blur(12.0);
    let halo = canvas_with(|[w, h], _| ring_shape(w, h, 5.0, Color::srgb(LEMON_GLOW).alpha(0.75))).blur(5.0);
    let smoked = canvas_with(|size, _| smoke(size));
    let rim = coming.drawn(ui, true, move |size, t, at, shape| rim(size, t, at, nothing, shape));
    let float = coming.drawn(ui, true, |size, t, at, shape| stars::foot(at.secs, size, t, over(at.secs, size[0], t, shape)));
    let el = el
        .child(behind(back).paint_order(-5))
        .child(behind(halo).paint_order(-4))
        .child(behind(glass(ui, 3300)).paint_order(-3))
        .child(behind(smoked).paint_order(-2))
        .child(rim)
        .child(float.paint_order(1));
    let el = coming.carried(el).origin(0.5, 0.0).scale(0.95 + 0.05 * stars::snap(age / POPS)).pixel_snap(false);
    // In a box of its own, whose opacity is its leaving's.
    if d.gone > 0.0 { rune::col().shrink().min_h(0.0).child(el).opacity((1.0 - d.gone).max(0.001)).instant_changes() } else { el }
}

/// The smoke in the glass, thick behind the words and thinner to the right, where the sky shows.
fn smoke([w, h]: [f32; 2]) -> Shape {
    const BANDS: usize = 12;
    (0..BANDS).fold(Shape::new(), |shape, k| {
        // At whole points: between two that meet inside a pixel a seam shows.
        let [from, to] = [k, k + 1].map(|k| (w * k as f32 / BANDS as f32).round());
        let thick = SMOKED - 0.2 * ease(0.45, 1.0, k as f32 / (BANDS - 1) as f32);
        // The first and last keep inside the round corners.
        let ends = |x: f32| if (CORNER..=w - CORNER).contains(&x) { 0.0 } else { 2.8 };
        shape.fill(vec![[from, ends(from)], [to, ends(to)], [to, h - ends(to)], [from, h - ends(from)]], Color::srgb(SMOKE).alpha(thick))
    })
}

/// The glass's rim, and the crescent that hangs on its side, over the stars at its foot.
fn rim([w, h]: [f32; 2], t: f64, at: At, nothing: bool, shape: Shape) -> Shape {
    let mut shape = ring_shape_on(shape, w, h);
    let came = stars::pop(at.secs, 0.14, 0.3);
    // A short panel has no side to hang it on.
    let r = 23.0 * came.min(1.1);
    if h > 170.0 && r > 0.6 {
        let middle = [w + 3.0, h - 86.0];
        let turn = 2.5 + 0.05 * wave(t, 0.7, 0.0) - 2.4 * (1.0 - came.min(1.0));
        for out in [5.0, 2.5] {
            shape = shape.fill_path_gradient(&crescent(middle, r, turn, out), flat(Color::srgb(LEMON_GLOW).alpha(0.2)));
        }
        shape = shape.fill_path(&crescent(middle, r, turn, 0.0), Color::srgb(stars::MOON));
    }
    if nothing { asleep([w * 0.72, h - 23.0], t, shape) } else { shape }
}

/// The stars over the panel's top corners, past the ends of the tape, where nothing is written.
fn over(age: f32, w: f32, t: f64, shape: Shape) -> Shape {
    let top = [
        ([w + 22.0, 14.0], 15.0, 0.2, LEMON, 4.0),
        ([-22.0, 16.0], 9.0, -0.2, stars::PALE, 4.5),
        ([w + 46.0, 40.0], 6.5, 0.4, stars::PALE, 5.0),
    ];
    top.into_iter().zip(0..).fold(shape, |shape, (([x, y], r, turn, color, reach), i)| {
        let ([dx, dy], lean) = stars::bob(t, 131 + i * 13, reach);
        stars::gold_star(shape, [x + dx, y + dy], r * stars::pop(age, 0.18 + 0.04 * i as f32, 0.36), turn + lean, color)
    })
}

/// The menus' thin rim round a `w` × `h` glass.
fn ring_shape_on(shape: Shape, w: f32, h: f32) -> Shape {
    let mut ring = super::shapes::rounded(w, h, CORNER);
    ring.push(ring[0]);
    shape.stroke(ring, 1.5, Color::srgb(LEMON))
}

/// A moon asleep, where nothing's found: the list's paused bar has the same.
fn asleep(at: [f32; 2], t: f64, mut shape: Shape) -> Shape {
    shape = sleeper(at, 11.0, -0.5).into_iter().fold(shape, |shape, piece| shape.fill(piece, Color::srgb(LEMON)));
    for k in 0..3 {
        let up = (0.5 + 0.5 * wave(t, 1.3, k as f32 * 1.4)) * 2.0;
        let (x, y, s) = (at[0] + 15.0 + 9.0 * k as f32, at[1] - 2.0 - 5.0 * k as f32 - up, 2.4 + 0.9 * k as f32);
        let z = vec![[x - s, y - s], [x + s, y - s], [x - s, y + s], [x + s, y + s]];
        shape = shape.stroke_with(z, false, 1.5, LineCap::Round, Color::srgb(PALE_LEMON));
    }
    shape
}

/// The search row: the tape one types on.
pub fn search(ui: &Ui, el: El) -> El {
    ui.local::<Opened>(OPENED).borrow_mut().0.get_or_insert_with(|| ui.clocks()[0]);
    el.child(behind(canvas_with(|[w, h], _| {
        let strip = turned(&tape(w, h - 10.0, 57), -0.004, [w / 2.0, h / 2.0]);
        let shape = Shape::new().fill_gradient(moved(&strip, 2.0, 5.0), flat(Color::BLACK.alpha(0.5)));
        let shape = glow(shape, &strip, 7.0, Color::srgb(LEMON_GLOW), 0.4).fill_gradient(strip.clone(), flat(Color::srgb(TAPE)));
        // A lemon line under what's typed.
        shape.line([54.0, h - 17.5], [w - 30.0, h - 19.0], 2.0, LineCap::Round, Color::srgb(0xe0c400))
    })))
}

/// The field on it: nothing of its own but its letters.
pub fn field(ui: &Ui, d: &FieldData, editor: Editor) -> El {
    let (size, h) = (17.0, 32.0);
    let editor =
        editor.font(face(size)).ink(Color::srgb(INK)).selection(Color::srgb(0x2f6bff)).plain_after(ui, d.prefix, Color::srgb(NAVY));
    let field = row().w_full().h(h).child(editor.h(h));
    if !d.flags.empty || d.placeholder.is_empty() {
        return field;
    }
    let words = rune::text(d.placeholder.to_owned()).font(face(size)).color(Color::srgb(0x2b3f8c)).truncate();
    field.child(row().pin(Some(PLACEHOLDER_INSET), Some(0.0), Some(PLACEHOLDER_INSET), Some(0.0)).center_y().inert().child(words))
}

/// The longest words a heading sets by hand: the narrowest panel has room for them.
const HAND_SET: f32 = 270.0;

/// A heading: hand-set capitals on a torn lemon label. One too long for that, a torrent's name, is set straight and cut.
pub fn heading(words: &str, font: TextStyle, ink: Color) -> El {
    let capitals = words.to_uppercase();
    let long = capitals.chars().map(|c| rune::text::advance(&c.to_string(), font)).sum::<f32>();
    let label = if long > HAND_SET {
        rune::text(capitals).font(font).color(ink).truncate_middle().min_w(0.0).shrink()
    } else {
        by_hand(&capitals, font, ink, false)
    };
    let drawn = canvas_with(|[w, h], _| {
        let strip = moved(&turned(&tape(w + 24.0, h + 2.0, 31), -0.012, [w / 2.0, h / 2.0]), -12.0, -1.0);
        Shape::new().fill(moved(&strip, 1.0, 2.5), Color::BLACK.alpha(0.4)).fill(strip, Color::srgb(LEMON))
    });
    // The label's torn ends reach past the words, and past them there's room.
    row().px(8.0).child(row().min_w(0.0).shrink().child(behind(drawn)).child(label)).child(el().grow(1.0))
}

/// Since when a row is chosen.
#[derive(Default)]
struct Lit(Option<f64>);

/// A row of the palette.
pub fn highlight(ui: &Ui, d: &HighlightData, content: El, wiring: &HighlightWiring, _: &Highlight) -> El {
    let (lit, still) = (d.flags.selected, ui.reduced_motion());
    let now = ui.clocks()[0];
    let since = {
        let state = ui.local::<Lit>(d.key);
        let mut state = state.borrow_mut();
        state.0 = lit.then(|| state.0.unwrap_or(now));
        state.0
    };
    // The view is built for the flag's coming, over in a moment.
    if !still && since.is_some_and(|at| now - at < 0.16) {
        ui.clock();
    }
    let out = match since {
        Some(at) if !still => 0.6 + 0.4 * ease(0.0, 0.12, (now - at) as f32),
        _ => 1.0,
    };
    let faint = d.flags.hovered && !lit;
    let drawn = swaying(ui, move || lit, move |size, t, shape| on_glass(size, t, out, (lit, faint), shape));
    let content = content.grow(1.0).instant_changes().px(0.0);
    let inside = ui.spacing().s5;
    let place = row().w_full().instant_changes().paint_order(i16::from(lit));
    let place = match content.key_ref() {
        Some(key) => place.key(key.to_owned()),
        None => place,
    };
    let words = row().w_full().pl(inside + if lit { 7.0 } else { 0.0 }).pr(inside).child(content).instant_changes();
    // All of the row takes the pointer, wherever its words are.
    let words = wiring.attach(words.no_focus_ring());
    place.child(behind(drawn)).child(words)
}

/// A row on the glass: the menus' flag, past the glass's sides.
fn on_glass([w, h]: [f32; 2], t: f64, out: f32, (lit, faint): (bool, bool), shape: Shape) -> Shape {
    let whole = moved(&flag(t, w + 2.0 * PAST, h - 1.0), -PAST, 0.5);
    if !lit {
        return if faint { shape.fill_gradient(whole, flat(Color::srgb(LEMON).alpha(0.2))) } else { shape };
    }
    let whole: Outline = whole.into_iter().map(|[x, y]| [-PAST + (x + PAST) * out, y]).collect();
    glow(shape, &whole, 7.0, Color::srgb(LEMON_GLOW), 0.45).fill_gradient(whole, flat(Color::srgb(LEMON)))
}

/// Whether a highlight is a row of the palette: a menu's are lit by the focus.
pub fn is_row(ui: &Ui, d: &HighlightData) -> bool {
    d.shape == kit::Shape::Item && !d.lit_by_focus && ui.ground() == Ground::Raised
}
