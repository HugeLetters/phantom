//! What floats over a window in Phantom Thieves ([SPEC: Floating](../../../../design/persona5/SPEC.md#floating)):
//! the notices' popover and the color picker a sheet of the black paper ([`super::paper`]) in its off-white
//! rim, which pops out of its tail; a tooltip a tilted off-white slip, torn all round, that drops into place.

use rune::{Color, El, Shadow, Shape};

use super::backdrop::kept;
use super::palette::{black, error_on_paper, paper, raised_muted, red, slip_muted};
use super::paper::{Edge, Paper, RIM, Side, depth};
use super::shapes::{inflate, key_seed, moved};
use super::surface;
use crate::style::Tokens;
use crate::ui::{BackdropData, Float, Ui};

/// How long one takes to leave.
pub const CLOSES: f32 = 0.12;
/// How far the popover's tail reaches below it, its rim included.
pub const TAIL: f32 = 20.0;
/// How wide a slip's words get: as many letters to a line as Phantom's, which are narrower.
pub const NOTE: f32 = 340.0;
/// Where the tail's tip is, from the popover's left end: over the mark of the bar's notice.
const TIP: f32 = 18.0;
/// How far apart a slip's bends are.
const TORN: f32 = 9.0;
/// How a slip lies.
const TILT: f32 = -0.03;

/// What's on the black paper: off-white, as on a dialog. The rest is for what Rune still draws there itself, the
/// menus, and for the palette: a straight black box in an off-white line.
pub fn raised(tokens: Tokens) -> Tokens {
    let mut t = boxed(surface::tokens(tokens), black(), paper(), 8.0);
    let c = &mut t.kit.c;
    (c.text_weak, c.text_muted, c.text_faint) = (raised_muted(), raised_muted(), raised_muted());
    c.danger.icon = red();
    t
}

/// What's on a slip: black. The rest is for the tooltips Rune draws, a straight slip.
pub fn slip(tokens: Tokens) -> Tokens {
    let mut t = boxed(surface::tokens(tokens), paper(), paper(), 3.0);
    let c = &mut t.kit.c;
    (c.text_strong, c.text_base, c.icon_base) = (black(), black(), black());
    (c.text_weak, c.text_muted, c.text_faint) = (slip_muted(), slip_muted(), slip_muted());
    (c.danger.icon, c.danger.fg) = (error_on_paper(), error_on_paper());
    t
}

/// The tokens of a square box of `fill` in a line of `edge`, over a hard shadow `off` away.
fn boxed(mut t: Tokens, fill: Color, edge: Color, off: f32) -> Tokens {
    let k = &mut t.kit;
    (k.c.surface_raised, k.c.std_border) = (fill, edge);
    (k.radius.sm, k.radius.md, k.radius.lg) = (0.0, 0.0, 0.0);
    let shadow = vec![Shadow { x: off, y: off, color: black(), ..Default::default() }];
    (k.elevation.md, k.elevation.overlay) = (shadow.clone(), shadow);
    let c = &mut t.colors;
    (c.raised_fill, c.raised_edge, c.tooltip_edge, c.border_on_page) = (fill, edge, edge, edge);
    t
}

/// When it came, until it has settled.
#[derive(Default)]
struct Coming {
    since: Option<f64>,
    settled: bool,
}

/// How long one takes to come, at most.
const COMES: f32 = 0.28;

/// `el` on its paper, as it lies now.
pub fn float(ui: &Ui, d: &BackdropData, kind: Float, el: El) -> El {
    let seed = key_seed(d.key);
    let sheet = kept(ui, d.key, move |w, h| match kind {
        Float::Popover { tail } => sheet(w, h, seed, tail),
        Float::Tip => torn(w, h, seed),
    });
    let u = {
        let coming = ui.local::<Coming>(d.key);
        let mut coming = coming.borrow_mut();
        coming.settled |= ui.reduced_motion();
        if coming.settled {
            COMES
        } else {
            let now = ui.clock();
            let u = (now - *coming.since.get_or_insert(now)) as f32;
            coming.settled = u >= COMES;
            u
        }
    };
    let gone = ease_out(d.gone);
    // Never quite 0: Rune takes what's at 0 as hidden, and the focus would miss it.
    let shown = (ease_out(u / 0.06) * (1.0 - gone)).max(0.001);
    let el = el.child(sheet).opacity(shown).instant_changes().pixel_snap(false);
    // In a box of its own, whose scale is what it hangs on's: a dialog that opens carries its popups along.
    let el = match kind {
        // It grows from its tail's tip, near its left end, or from its middle.
        Float::Popover { tail } => {
            let (x, y) = if tail { (0.045, 1.0) } else { (0.5, 0.5) };
            el.origin(x, y).scale((0.6 + 0.4 * snap(u / COMES)) * (1.0 - 0.06 * gone))
        }
        Float::Tip => {
            let to_go = 1.0 - snap(u / 0.26);
            el.origin(0.1, 0.0).offset(0.0, -6.0 * to_go).rotate(TILT - 0.06 * to_go)
        }
    };
    rune::el().child(el)
}

fn ease_out(x: f32) -> f32 {
    1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3)
}

/// Eases out, past 1 by a tenth and back.
fn snap(x: f32) -> f32 {
    let (x, over) = (x.clamp(0.0, 1.0) - 1.0, 1.9);
    1.0 + (over + 1.0) * x.powi(3) + over * x * x
}

/// Paper over a `w` × `h` box, its edges wandering as far into the box as out of it.
fn cut(w: f32, h: f32, every: f32, seed: u32, up_from: Option<f32>) -> Paper {
    let half = depth(1.0) / 2.0;
    let edges = Side::ALL.map(|side| Edge { every, ..Edge::of(seed, side) });
    Paper { ragged: 1.0, left: half, right: w - half, top: [half; 2], foot: h - half, edges, up_from }
}

fn sheet(w: f32, h: f32, seed: u32, tail: bool) -> Shape {
    // One with a tail grows up from it.
    let outline = cut(w, h, Edge::EVERY, seed, tail.then_some(h)).outline();
    let point = [[TIP - 16.0, h - 4.0], [TIP + 16.0, h - 4.0], [TIP, h + 18.0]];
    let shape = Shape::new().fill(moved(&outline.face, 8.0, 7.0), black());
    let shape = if tail { shape.fill(inflate(&point, RIM), paper()) } else { shape };
    let shape = shape.fill(inflate(&outline.face, RIM / 2.0), black());
    let shape = Side::ALL.into_iter().fold(shape, |shape, side| outline.band(shape, side, [0.0, RIM], paper()));
    if tail { shape.fill(point.to_vec(), black()) } else { shape }
}

fn torn(w: f32, h: f32, seed: u32) -> Shape {
    let face = cut(w, h, TORN, seed, None).outline().face;
    Shape::new().fill(moved(&face, 3.0, 3.0), black()).fill(face, paper())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A popover as tall as its notice: as it grows up from its tail no bend moves, seen from its foot.
    #[test]
    fn a_popover_grows_up_from_its_tail_and_moves_no_bend() {
        let kept = |h: f32| -> Vec<[f32; 2]> {
            let face = cut(400.0, h, Edge::EVERY, 7, Some(h)).outline().face;
            // Clear of the top, whose corners take bends in.
            face.into_iter().map(|[x, y]| [x, h - y]).filter(|p| p[1] < 90.0).collect()
        };
        let first = kept(140.0);
        assert!(first.len() > 14, "{first:?}");
        for h in 141..400 {
            let now = kept(h as f32);
            assert_eq!(now.len(), first.len(), "{h} tall");
            for (a, b) in first.iter().zip(&now) {
                assert!((a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01, "{h} tall: {a:?} went to {b:?}");
            }
        }
    }
}
