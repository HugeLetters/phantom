//! Design round (#1012), prototypes: the status bar's notice, round 3 (`PT_NOTICE` = 1 or 2; else today's). One notice's ›
//! is an ordinary button's slab in both; with a count, 1 is a stack of cards, 2 the same ordinary button.

use rune::{Color, El, Shape, canvas_with, el, icon, row, text};

use super::backdrop::behind;
use super::button::{self, Amounts};
use super::icon_button::RIM_SMALL;
use super::palette::{black, cyan, error_on_paper, paper, red, sign_yellow};
use super::shapes::{inflate, moved, turned};
use super::text::figures;
use crate::ui::{ButtonData, ButtonWiring, Emphasis, Icon, NoticeData, Spring, Tone, Ui};

type Pts = Vec<[f32; 2]>;

/// The mark's size, the gaps, the box's height and the room at its ends.
const MARK: f32 = 16.0;
const GAP: f32 = 6.0;
const H: f32 = 20.0;
/// The plate's height, how it leans, and its figure's size.
const PLATE: f32 = 16.0;
const LEAN: f32 = -0.05;
const FIGURE: f32 = 12.5;
/// ›'s place, and its drawing's size.
const INTO: [f32; 2] = [7.0, 13.0];

/// The slot.
pub fn draw(ui: &Ui, d: &NoticeData, b: &ButtonData, wiring: &ButtonWiring) -> El {
    let (a, seed) = button::amounts(ui, b, ui.reduced_motion());
    let count = d.count.as_ref().map(|(count, _)| count.as_str());
    let w = count.map_or(0.0, |count| rune::text::measure(count, &[], figures(FIGURE), None).0 + 3.5) + INTO[0] + 11.0;
    let drawn = if count.is_some() && super::option("PT_NOTICE") == "1" { cards(ui, b, d, a, w) } else { slab(ui, b, d, a, seed, w) };
    let part = el().key("notice-count").size(w, PLATE).ml(5.0).mr(3.0).child(drawn);
    let words = row().gap(GAP).center_y().h(H).px(GAP).min_w(0.0).shrink().children(mark(ui, d)).child(d.line.clone());
    wiring.attach(words.child(part).no_focus_ring())
}

/// The sign before the words.
fn mark(ui: &Ui, d: &NoticeData) -> Option<El> {
    let (glyph, tone) = d.mark?;
    let ink = match tone {
        Tone::Warning => sign_yellow(),
        Tone::Error => red(),
        _ => paper(),
    };
    Some(icon(ui.icon(glyph), MARK).color(ink).a11y_hidden())
}

/// The plate and its figure, by the worst notice.
fn colors(d: &NoticeData) -> (Color, Color) {
    match d.count {
        Some((_, Tone::Warning)) => (sign_yellow(), black()),
        Some((_, Tone::Error)) => (paper(), error_on_paper()),
        _ => (paper(), black()),
    }
}

/// The count and › in `ink`.
fn label(ui: &Ui, d: &NoticeData, ink: Color) -> El {
    let count = d.count.as_ref().map(|(count, _)| text(count.clone()).font(figures(FIGURE).lh(16.0)).color(ink).a11y_hidden());
    let [w, size] = INTO;
    let into = el().size(w, size).child(icon(ui.icon(Icon::Into), size).color(ink).absolute((w - size) / 2.0, 0.0)).a11y_hidden();
    row().gap(3.5).center_y().children(count).child(into)
}

/// The plate at rest, `w` wide.
fn plate(w: f32) -> Pts {
    turned(&card(w), LEAN, w / 2.0, PLATE / 2.0)
}

fn card(w: f32) -> Pts {
    vec![[0.4, 0.6], [w + 0.4, 0.0], [w - 0.4, PLATE - 0.4], [-0.2, PLATE + 0.4]]
}

/// How much black there is over the plate, to the line over the bar, which falls from left to right.
fn over(d: &NoticeData) -> f32 {
    9.2 - 5.0 * d.across
}

/// An ordinary button's hover, press and focus ([`button`]) on the plate: all but its shape at rest and its colors. It's a
/// small button's size (0.8), and less where the line over the bar leaves too little room for its copies.
fn slab(ui: &Ui, b: &ButtonData, d: &NoticeData, a: Amounts, seed: u32, w: f32) -> El {
    let k = ((PLATE / 2.0 + over(d) - 0.5 - 0.044 * w) / 17.4).clamp(0.62, 0.8);
    let (bw, bh) = (w + 7.5 * k, 26.0 * k);
    let [x, y] = [(bw - w) / 2.0, (bh - PLATE) / 2.0];
    let (fill, ink) = colors(d);
    let m = a.hov.clamp(0.0, 1.0);

    let idle = moved(&plate(w), x, y);
    let face = move |t: f32| button::living_face(&idle, [bw, bh], k, a, t, seed);
    let outline = face.clone();
    let behind = button::drifting_layer(ui, a, bw, bh, move |t| {
        let pts = outline(t);
        let focus = a.foc.clamp(0.0, 1.0) * (1.0 - m);
        let copies = button::copies(&pts, k, a, t, button::copy_colors(Emphasis::Primary, a.prs, red()));
        copies.fill(moved(&pts, 4.0 * k, 4.0 * k), cyan().alpha(focus))
    });
    let (press_fill, press_edge, press_ink) = button::press_colors(Emphasis::Primary);
    let rim = inflate(&face(button::drift(ui, a)), RIM_SMALL);
    let top = button::drifting_layer(ui, a, bw, bh, move |t| {
        let pts = face(t);
        button::wiped(&inflate(&pts, RIM_SMALL), &pts, [bw, bh], a.prs, [fill, black()], [press_fill, press_edge])
    });
    // The label on either side of the press's wipe, as a button's letters.
    let cut = button::wipe(&rim, bw, a.prs).0.clamp(0.0, bw);
    let side = |from: f32, wide: f32, ink: Color| {
        let label = label(ui, d, ink).rotate(LEAN * (1.0 - m));
        let whole = el().size(bw, bh).pin(Some(-from), Some(0.0), None, None).center().child(label);
        el().size(wide, bh).pin(Some(from), Some(0.0), None, None).clip_rounded(0.0).child(whole)
    };
    let labels = [side(0.0, cut, ink), side(cut, bw - cut, press_ink)];

    let (_, mut pose) = button::stance(a, seed, button::SWELL);
    if !a.at_once {
        pose = button::kicked(ui, b.key, pose.0, pose.1);
    }
    el().size(bw, bh)
        .pin(Some(-x), Some(-y), None, None)
        .transform_matrix(button::pose(pose.0, pose.1))
        .pixel_snap(false)
        .child(behind)
        .child(top)
        .children(labels)
        .instant_changes()
        .inert()
}

/// How a card behind the plate lies: its turn, how far right it is, and how far its highest corner is over the plate's box.
#[derive(Clone, Copy)]
struct Lies {
    turn: f32,
    right: f32,
    up: f32,
}

impl Lies {
    fn toward(self, to: Lies, k: f32) -> Lies {
        let mix = |a: f32, b: f32| a + (b - a) * k;
        Lies { turn: mix(self.turn, to.turn), right: mix(self.right, to.right), up: mix(self.up, to.up) }
    }

    fn card(self, w: f32) -> Pts {
        let turned = turned(&card(w), self.turn, w / 2.0, PLATE / 2.0);
        let top = turned.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
        moved(&turned, self.right, -self.up - top)
    }
}

/// 1. The plate on a stack: at rest one white card's edge shows behind it, leaning a little clockwise. Under the pointer that
/// card leans on the same way, and one more comes from behind it, leaning further. The plate stays. Pressed, it's as hovered;
/// the keyboard's focus is a cyan shadow under it.
fn cards(ui: &Ui, b: &ButtonData, d: &NoticeData, a: Amounts, w: f32) -> El {
    let (fill, ink) = colors(d);
    let (e, m, foc) = (a.hov, a.hov.clamp(0.0, 1.0), a.foc.clamp(0.0, 1.0));
    // The second card starts once the first is on its way, and goes back with it.
    let to = f32::from(u8::from((b.flags.hovered || b.flags.pressed) && e > 0.4));
    let f = if ui.reduced_motion() { e } else { ui.spring(b.key, "second card", to, Spring { omega: 18.0, zeta: 0.75 }) };
    let room = (over(d) - 0.4).max(3.1);
    // A narrow plate's cards turn more, to show as much.
    let more = (36.0 / w).clamp(1.0, 1.25);
    let rest = Lies { turn: 0.06, right: 3.6, up: 2.5 };
    let second = Lies { turn: 0.36 * more, right: 5.0, up: room.min(6.4) };
    let first = Lies { turn: 0.18 * more, right: 3.4, up: rest.up + 0.1 * (second.up - rest.up) };
    let under = canvas_with(move |_, _| {
        let put = |s: Shape, q: Pts, color: Color| s.fill(inflate(&q, 0.9), black()).fill(q, color);
        let near = rest.toward(first, e);
        let (mut s, top, by) = (Shape::new(), plate(w), 3.4 * foc);
        if foc > 0.01 {
            // Under the cards, and at rest of the first too: over them, it would leave shreds of them.
            let near = rest.toward(first, e).card(w);
            let closed = near.iter().zip(&top).map(|(a, b)| [a[0] + (b[0] - a[0]) * m, a[1] + (b[1] - a[1]) * m]);
            s = s.fill(moved(&closed.collect::<Pts>(), by, by), cyan()).fill(moved(&top, by, by), cyan());
        }
        if f > 0.01 {
            let far = near.toward(second, f);
            s = put(s, Lies { up: far.up.min(room), ..far }.card(w), paper());
        }
        s = put(s, near.card(w), paper());
        put(s, top, fill)
    });
    let under = behind(under.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)));
    el().size(w, PLATE).center().child(under).child(label(ui, d, ink).rotate(LEAN))
}
