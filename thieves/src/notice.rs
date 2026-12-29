//! The Phantom Thieves' notice in the status bar ([SPEC: Status bar](../../design/persona5/SPEC.md#status-bar)): the
//! whole of it is one button, its plate at the end drawn as a button's slab is ([`super::button`]), with a count and ›.
//! The plate is small and leans at rest, and its colors tell the worst notice; its hover, press and focus are a button's.

use rune::{Color, El, el, icon, row, text};

use super::backdrop::FOOT_TOP;
use super::button::{self, Cut};
use super::icon_button::RIM_SMALL;
use super::palette::Palette;
use super::shapes::{moved, turned};
use super::text::figures;
use kit::{ButtonData, ButtonWiring, Emphasis, Icon, NoticeData, Tone, Ui};

/// How much of the bar it takes besides its words, more than the bar keeps for a notice: the plate.
pub(super) const ROOM: f32 = 56.0;
/// The plate's height, how it leans, and its figure's size.
const PLATE: f32 = 16.0;
const LEAN: f32 = -0.05;
const FIGURE: f32 = 12.5;
/// ›'s place, and its drawing's size.
const INTO: [f32; 2] = [7.0, 13.0];

/// The slot ([`kit::blocks::Blocks::notice`]).
pub(super) fn draw(pal: Palette, ui: &Ui, d: &NoticeData, b: &ButtonData, wiring: &ButtonWiring) -> El {
    let count = d.count.as_ref().map(|(count, _)| count.as_str());
    let w = count.map_or(0.0, |count| rune::text::measure(count, &[], figures(FIGURE), None).0 + 3.5) + INTO[0] + 11.0;
    let gap = ui.spacing().s3;
    let words = row().gap(gap).center_y().h(ui.spacing().status_line).px(gap).min_w(0.0).shrink();
    let plate = el().key("notice-count").size(w, PLATE).ml(5.0).mr(3.0).child(plate(pal, ui, d, b, w));
    let part = words.children(d.mark.clone()).child(d.line.clone()).child(plate);
    // The plate shows the focus: no ring round the words.
    wiring.attach(part.no_focus_ring())
}

/// The plate's face and ink, by the worst notice; a lone notice's is white.
fn tone(pal: Palette, d: &NoticeData) -> (Color, Color) {
    match d.count {
        Some((_, Tone::Warning)) => (pal.yellow, pal.black),
        Some((_, Tone::Error)) => (pal.paper, pal.error_on_paper),
        _ => (pal.paper, pal.black),
    }
}

/// The count and › in `ink`. The `named` one of the two the button draws is what's found and read out.
fn label(ui: &Ui, d: &NoticeData, ink: Color, named: bool) -> El {
    let count = d.count.as_ref().map(|(count, _)| {
        let count = text(count.clone()).font(figures(FIGURE).lh(PLATE)).color(ink);
        if named { count.key("notice-count-text") } else { count.a11y_hidden() }
    });
    let [w, size] = INTO;
    let into = el().size(w, size).child(icon(ui.icon(Icon::Into), size).color(ink).absolute((w - size) / 2.0, 0.0)).a11y_hidden();
    let into = if named { into.key("notice-open") } else { into };
    row().gap(3.5).center_y().children(count).child(into)
}

/// The plate at rest, `w` wide.
fn shape(w: f32) -> Vec<[f32; 2]> {
    let card = [[0.4, 0.6], [w + 0.4, 0.0], [w - 0.4, PLATE - 0.4], [-0.2, PLATE + 0.4]];
    turned(&card, LEAN, w / 2.0, PLATE / 2.0)
}

/// A small button's slab (0.8 of one), and smaller where the line over the bar, which falls from left to right, leaves too
/// little room for its copies over it.
fn plate(pal: Palette, ui: &Ui, d: &NoticeData, b: &ButtonData, w: f32) -> El {
    let [left, right] = FOOT_TOP;
    let over = left + 0.2 - (right - left) * d.across;
    let k = ((PLATE / 2.0 + over - 0.5 - 0.044 * w) / 17.4).clamp(0.62, 0.8);
    let (bw, bh) = (w + 7.5 * k, 26.0 * k);
    let [x, y] = [(bw - w) / 2.0, (bh - PLATE) / 2.0];
    let (a, seed) = button::amounts(ui, b, ui.reduced_motion());
    let (fill, ink) = tone(pal, d);
    // The count leans with the plate at rest, and stands up as the hover straightens it.
    let turn = LEAN * (1.0 - a.hov.clamp(0.0, 1.0));
    let labels =
        [(ink, true), (button::press_colors(pal, Emphasis::Primary).2, false)].map(|(ink, named)| label(ui, d, ink, named).rotate(turn));
    let cut = Cut { shape: moved(&shape(w), x, y), size: [bw, bh], k, rim: RIM_SMALL, drop: 4.0 * k, colors: [fill, pal.black] };
    let picture = button::picture(pal, ui, a, seed, cut, Emphasis::Primary, labels);
    let (drawn, _) = button::posing(ui, b.key, a, seed, [bw, bh], button::SWELL, picture);
    // Not inert: the count is read out with the line.
    el().size(bw, bh).pin(Some(-x), Some(-y), None, None).child(drawn).instant_changes()
}
