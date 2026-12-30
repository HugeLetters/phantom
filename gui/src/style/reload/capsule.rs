//! The one body every control has: a flat pill with a thin edge. What it's doing shows round it, never in it:
//! - **under the pointer:** a flat colored copy of it comes out at its upper right, and nothing else changes;
//! - **pressed** (buttons only): it moves up onto that copy, its letters with it;
//! - **focused:** a thin outline round it, or a tight one round a small round control, which gives way to the copy;
//! - **off:** drained of color, with no edge.
//!
//! The copy and the outline are outside the control's box. The box, which never moves, takes the pointer, and so does
//! the copy while it shows ([`Wiring::reach`]).
//!
//! [`Wiring::reach`]: kit::ButtonWiring::reach

use std::rc::Rc;

use rune::{Color, El, Shape, StateAccess, Tx, TxHandler, el};

use super::motion::{Amounts, PAD, moved};
use super::palette::Palette;
use super::shades::Controls;
use kit::wiring::{Part, Wiring};
use kit::{Ground, Ui};

/// How far up and to the right a control's shadow comes out, and a small round one's.
pub const SHADOW: f32 = 3.0;
pub const SHADOW_SMALL: f32 = 2.6;
/// The thin edge's width.
const EDGE: f32 = 1.2;
/// The focus outline's inner and outer side, from the control's.
const OUTLINE: [f32; 2] = [2.0, 3.6];
/// How far the dark that sets the outline off from the scenery reaches past the control.
const DARK: f32 = 4.7;
/// The same outline's two sides where it's tight ([`Body::tight`]): 27 points across round a control of 22.
const TIGHT: [f32; 2] = [1.05, 2.35];

/// A control's inks where `ui` draws.
#[derive(Clone)]
pub struct Inks {
    pal: Rc<Palette>,
    pub edge: Color,
    /// What sets the keyboard's outline off from the scenery, where it lies on it. A shadow has none: it's flat.
    pub dark: Option<Color>,
}

impl Inks {
    pub fn of(ui: &Ui, pal: &Rc<Palette>) -> Inks {
        let c = &pal.controls;
        let open = ui.ground() == Ground::Main;
        Inks { pal: pal.clone(), edge: if open { c.edge_on_scenery } else { c.edge }, dark: open.then_some(pal.skin.deep) }
    }
}

/// What a body is drawn in.
#[derive(Clone, Copy)]
pub struct Body {
    /// How round its corners are; `None`: as round as it's tall.
    pub round: Option<f32>,
    pub fill: Color,
    /// Its fill pressed.
    pub pressed: Color,
    /// It's there only under the pointer or pressed: at rest its letters stand alone.
    pub bare: bool,
    pub edge: Option<Color>,
    /// Its edge under the pointer, if that's another.
    pub edge_hovered: Option<Color>,
    /// The shadow's color, and how far out it comes.
    pub shadow: Color,
    pub out: f32,
    pub outline: Color,
    pub dark: Option<Color>,
    /// The outline is a tight one, the control under it as it was, with a hairline in this between the two.
    pub tight: Option<Color>,
}

impl Body {
    /// A pill in `inks`.
    pub fn pill(inks: &Inks) -> Body {
        let c = &inks.pal.controls;
        Body {
            round: None,
            fill: c.pill,
            pressed: c.pill_pressed,
            bare: false,
            edge: Some(inks.edge),
            edge_hovered: None,
            shadow: c.shadow,
            out: SHADOW,
            outline: c.outline,
            dark: inks.dark,
            tight: None,
        }
    }

    /// Off.
    pub fn off(self, c: &Controls) -> Body {
        let fill = c.off_fill;
        Body { fill, pressed: fill, edge: None, ..self }
    }

    /// It in a `w` × `h` box whose top left corner is [`PAD`] in from the drawing's.
    pub fn draw(&self, a: Amounts, [w, h]: [f32; 2]) -> Shape {
        let round = self.round.unwrap_or(h / 2.0).min(h / 2.0);
        let at = |x: f32, y: f32| [PAD + x, PAD + y, w, h];
        let (shadow, onto) = (self.out * a.hover.max(a.press), self.out * a.press);
        let [right, down] = moved(self.out, a.press);
        let mut d = Shape::new();
        if a.hover > 0.0 && shadow > onto {
            d = d.rounded_rect(at(shadow, -shadow), round, self.shadow);
        }
        let focus = a.focus * (1.0 - a.hover);
        if focus > 0.0 {
            d = match self.tight {
                Some(hairline) => tight(d, at(right, down), round, focus, self.outline, hairline),
                None => outline(d, at(right, down), round, focus, self.outline, self.dark),
            };
        }
        // Whole before the shadow is far out, so that doesn't show through it.
        let there = if self.bare { (3.0 * a.hover.max(a.press)).min(1.0) } else { 1.0 };
        let fill = self.fill.mix(self.pressed, a.press);
        let fill = fill.alpha(fill.a * there);
        let lit = a.hover * (1.0 - a.press);
        let gives_way = if self.tight.is_some() { 0.0 } else { focus };
        let edge = self.edge.map(|e| self.edge_hovered.map_or(e, |to| e.mix(to, lit)).mix(fill, gives_way));
        face(d, at(right, down), round, fill, edge)
    }
}

/// A pill `fill`ed at `rect` with its thin `edge` inside it.
pub fn face(d: Shape, [x, y, w, h]: [f32; 4], round: f32, fill: Color, edge: Option<Color>) -> Shape {
    let Some(edge) = edge else { return d.rounded_rect([x, y, w, h], round, fill) };
    let inside = [x + EDGE, y + EDGE, w - 2.0 * EDGE, h - 2.0 * EDGE];
    d.rounded_rect([x, y, w, h], round, edge).rounded_rect(inside, (round - EDGE).max(0.0), fill)
}

/// The keyboard's outline round what's at `rect`, as strong as `much`.
pub fn outline(d: Shape, rect: [f32; 4], round: f32, much: f32, ink: Color, dark: Option<Color>) -> Shape {
    let d = match dark {
        Some(dark) => d.rounded_rect(grown(rect, DARK), round + DARK, dark.alpha(much)),
        None => d,
    };
    ring(d, rect, round, OUTLINE, ink.alpha(much))
}

/// The same, tight: right outside what's at `rect`, a `hairline` between them.
fn tight(d: Shape, rect: [f32; 4], round: f32, much: f32, ink: Color, hairline: Color) -> Shape {
    let [inner, _] = TIGHT;
    let d = d.rounded_rect(grown(rect, inner), round + inner, hairline.alpha(much));
    ring(d, rect, round, TIGHT, ink.alpha(much))
}

/// A line `wide` in `ink` just inside what's at `rect`, over whatever is there.
pub fn edged(d: Shape, rect: [f32; 4], round: f32, wide: f32, ink: Color) -> Shape {
    ring(d, rect, round, [-wide, 0.0], ink)
}

fn grown([x, y, w, h]: [f32; 4], by: f32) -> [f32; 4] {
    [x - by, y - by, w + 2.0 * by, h + 2.0 * by]
}

/// What's between two outlines of `rect`, each this far out from it.
fn ring(d: Shape, rect: [f32; 4], round: f32, sides: [f32; 2], ink: Color) -> Shape {
    let ring = sides.iter().fold(rune::Path::new(), |p, by| rounded(p, grown(rect, *by), (round + by).max(0.0)));
    d.fill_path_with(&ring, rune::FillRule::EvenOdd, ink)
}

/// `path` with a rectangle whose corners are `r` round.
fn rounded(path: rune::Path, [x, y, w, h]: [f32; 4], r: f32) -> rune::Path {
    let r = r.min(w / 2.0).min(h / 2.0);
    // How far a quarter circle's handles are from its ends.
    let k = r * (1.0 - 0.552_284_8);
    let (x1, y1) = (x + w, y + h);
    path.move_to([x + r, y])
        .line_to([x1 - r, y])
        .cubic_to([x1 - k, y], [x1, y + k], [x1, y + r])
        .line_to([x1, y1 - r])
        .cubic_to([x1, y1 - k], [x1 - k, y1], [x1 - r, y1])
        .line_to([x + r, y1])
        .cubic_to([x + k, y1], [x, y1 - k], [x, y1 - r])
        .line_to([x, y + r])
        .cubic_to([x, y + k], [x + k, y], [x + r, y])
        .close()
}

/// The shadow's place over the control's box, `out` up and to the right, taking the pointer for the control.
pub fn reach<P: Part>(wiring: &Wiring<P>, out: f32, round: f32) -> El {
    wiring.reach(el().key("reach").radius(round).pin(Some(out), Some(-out), Some(-out), Some(out)).instant_changes())
}

/// How many times a control was pressed.
#[derive(Default)]
pub struct Presses(pub u32);

/// `press`, counted for the control keyed `key`, so a click over before a frame saw it held still shows.
pub fn counted(ui: &Ui, key: &str, press: TxHandler) -> TxHandler {
    let presses = ui.local::<Presses>(key);
    TxHandler::from_erased(move |state: StateAccess<'_>, tx: &mut Tx| {
        presses.borrow_mut().0 += 1;
        press.call(state, tx);
    })
}
