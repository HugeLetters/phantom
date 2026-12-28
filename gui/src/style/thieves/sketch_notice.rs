//! Design round (#1012), prototypes: the status bar's notice, three versions (`PT_NOTICE` = A, B or C; else today's).

use rune::{Color, El, Path, Shape, canvas_with, el, icon, row, text};

use super::backdrop::behind;
use super::button::{self, Amounts};
use super::icons;
use super::palette::{black, cyan, error_on_paper, paper, red, sign_yellow, white};
use super::shapes::{Zigzag, clip_convex, inflate, moved, turned};
use super::text::figures;
use crate::ui::{ButtonData, ButtonWiring, Icon, NoticeData, Spring, Tone, Ui};

type Pts = Vec<[f32; 2]>;

/// The mark's size, the gaps, the box's height and the room at its ends.
const MARK: f32 = 16.0;
const GAP: f32 = 6.0;
const H: f32 = 20.0;
/// ›'s place, and its drawing's size.
const INTO: [f32; 2] = [7.0, 13.0];

/// The count's plate and its figure, by the worst notice.
fn colors(tone: Tone) -> (Color, Color) {
    match tone {
        Tone::Warning => (sign_yellow(), black()),
        Tone::Error => (paper(), error_on_paper()),
        _ => (paper(), black()),
    }
}

fn wide(count: &str, size: f32) -> f32 {
    rune::text::measure(count, &[], figures(size), None).0
}

fn figure(count: &str, size: f32, ink: Color) -> El {
    text(count.to_owned()).font(figures(size).lh(16.0)).color(ink).a11y_hidden()
}

fn into(ui: &Ui, ink: Color, step: f32) -> El {
    let [w, size] = INTO;
    el().size(w, size).child(icon(ui.icon(Icon::Into), size).color(ink).absolute((w - size) / 2.0 + step, 0.0)).a11y_hidden()
}

fn drawing(draw: impl Fn(f32, f32) -> Shape + 'static) -> El {
    behind(canvas_with(move |[w, h], _| draw(w, h)).pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)))
}

/// The sign before the words. Over red (`on_red`) the red star lies on a white one.
fn mark(ui: &Ui, d: &NoticeData, on_red: f32) -> Option<El> {
    let (glyph, tone) = d.mark?;
    let ink = match tone {
        Tone::Warning => sign_yellow(),
        Tone::Error => red(),
        _ => paper(),
    };
    let drawn = icon(ui.icon(glyph), MARK).color(ink).a11y_hidden();
    let under = (glyph == Icon::Error && on_red > 0.01).then(|| {
        let [star, ..] = icons::warning_parts();
        behind(rune::canvas(star_at(&star, MARK, 1.34, white().alpha(on_red))).size(MARK, MARK).pin(Some(0.0), Some(0.0), None, None))
    });
    Some(el().size(MARK, MARK).children(under).child(drawn))
}

fn star_at(star: &[[f32; 2]], size: f32, by: f32, color: Color) -> Shape {
    let k = size / 24.0;
    let pts: Pts = star.iter().map(|p| p.map(|v| (12.0 + (v - 12.0) * by) * k)).collect();
    Shape::new().fill_path(&Path::new().polygon(pts), color)
}

/// The slot.
pub fn draw(ui: &Ui, d: &NoticeData, b: &ButtonData, wiring: &ButtonWiring) -> El {
    let (a, _) = button::amounts(ui, b, ui.reduced_motion());
    let drawn = match super::option("PT_NOTICE").as_str() {
        "A" => line(ui, d, a),
        "B" => slab(ui, d, a),
        _ => cards(ui, b, d, a),
    };
    wiring.attach(drawn.no_focus_ring())
}

fn frame(ui: &Ui, d: &NoticeData, on_red: f32) -> El {
    row().gap(GAP).center_y().h(H).px(GAP).min_w(0.0).shrink().children(mark(ui, d, on_red)).child(d.line.clone())
}

/// Where the words start.
fn from(d: &NoticeData) -> f32 {
    if d.mark.is_some() { GAP + MARK + GAP } else { GAP }
}

/// A. A line of text: the theme's red zigzag under the words, as under a text button's; the count on a slanted plate.
fn line(ui: &Ui, d: &NoticeData, a: Amounts) -> El {
    let e = a.hov.clamp(0.0, 1.0);
    let from = from(d);
    let mut end = GAP + INTO[0] + GAP;
    let count = d.count.as_ref().map(|(count, tone)| {
        let (plate, ink) = colors(*tone);
        let w = wide(count, 12.5) + 13.0;
        end += w + GAP;
        let plate = drawing(move |w, h| Shape::new().fill(vec![[3.6, 0.3], [w + 0.4, 0.0], [w - 3.2, h], [-0.4, h - 0.5]], plate));
        el().key("notice-count").size(w, 16.0).center().child(plate).child(figure(count, 12.5, ink))
    });
    let (prs, foc) = (a.prs, a.foc.clamp(0.0, 1.0) * (1.0 - e));
    let under = drawing(move |w, h| {
        let to = w - end;
        let mut s = Shape::new();
        if foc > 0.001 {
            let tape = vec![[from - 2.0, h - 2.6], [to + 3.0, h - 4.2], [to + 1.0, h + 1.4], [from - 4.0, h + 2.4]];
            s = s.fill(tape, cyan().alpha(foc));
        }
        if e > 0.001 {
            s = Zigzag { x0: from, x1: to, y: h - 1.4, pitch: 7.0, amp: 2.8 }.draw(s, 1.9 + 1.1 * prs, red().alpha(e));
        }
        s
    });
    let step = 2.5 * a.hov.max(0.0);
    frame(ui, d, 0.0).child(under).children(count).child(into(ui, paper().mix(red(), prs), step))
}

/// B. The icon buttons' slab: nothing at rest, a black slab under the pointer that turns red when pressed. The count and ›
/// share a tag, which becomes the slab's end.
fn slab(ui: &Ui, d: &NoticeData, a: Amounts) -> El {
    let e = a.hov.max(0.0);
    let foc = a.foc.clamp(0.0, 1.0);
    let there = e.max(foc).max(a.prs).clamp(0.0, 1.06);
    let m = there.min(1.0);
    let (plate, ink) = d.count.as_ref().map_or((black(), paper()), |(_, tone)| colors(*tone));
    let counted = d.count.is_some();
    let tag = d.count.as_ref().map_or(0.0, |(count, _)| wide(count, 12.5) + 12.0 + 4.0 + INTO[0]);
    let prs = a.prs;
    let time = button::drift(ui, a);
    let under = drawing(move |w, h| {
        let mut s = Shape::new();
        // The slab, a little out of the box, and what's cut from its end for the tag.
        let q: Pts = vec![[2.6, -0.8], [w + 4.6, 0.6], [w + 0.6, h + 1.4], [-1.4, h + 0.2]];
        let x = w - tag - 4.0;
        if there > 0.02 {
            // It opens from its middle line, as wide as it will be: the words stand in it from the first moment.
            let open = |p: &[f32; 2]| [w / 2.0 + (p[0] - w / 2.0) * (0.9 + 0.1 * m), h / 2.0 + (p[1] - h / 2.0) * m];
            let slab: Pts = q.iter().map(open).collect();
            s = s.fill(moved(&slab, 3.4, 3.2), cyan().alpha(foc * (1.0 - e.min(1.0))));
            if e > 0.001 {
                let wave = |n: f32| e * (3.0 + 0.7 * (time * (2.0 + n) + n).sin());
                s = s.fill(moved(&slab, -wave(1.0), -wave(2.0) * 0.55), cyan()).fill(moved(&slab, wave(3.0), wave(4.0) * 0.55), red());
            }
            let rim = inflate(&slab, 1.5);
            s = s.fill(rim.clone(), paper()).fill(slab.clone(), black());
            if prs > 0.001 {
                let to = w + 8.0 - (w + 16.0) * prs;
                let wiped = clip_convex(&slab, &[[to + 3.0, -9.0], [w + 20.0, -9.0], [w + 20.0, h + 9.0], [to - 3.0, h + 9.0]]);
                if wiped.len() > 2 {
                    s = s.fill(wiped, red());
                }
            }
        }
        if counted {
            // The tag: 16 points tall at rest, the slab's whole end as it opens.
            let rest = [[x + 3.4, 2.2], [w - 0.6, 2.0], [w - 4.0, h - 2.0], [x - 0.6, h - 2.4]];
            let full = [[x + 4.0, -0.8 + 1.4 * x / (w + 4.6)], [w + 4.6, 0.6], [w + 0.6, h + 1.4], [x - 1.6, h + 0.2 + 1.4 * x / w]];
            let tag: Pts = rest.iter().zip(full).map(|(a, b)| [a[0] + (b[0] - a[0]) * m, a[1] + (b[1] - a[1]) * m]).collect();
            s = s.fill(tag, plate);
        }
        s
    });
    let step = 1.5 * a.hov.max(0.0);
    let frame = frame(ui, d, prs).child(under);
    match &d.count {
        Some((count, _)) => {
            let tagged = row().key("notice-count").gap(4.0).center_y().ml(11.0).child(figure(count, 12.5, ink)).child(into(ui, ink, step));
            frame.child(tagged)
        }
        None => frame.child(into(ui, paper(), step)),
    }
}

/// C, round 2. The count and › on the top card of a small stack, one white card's edge behind it. Under the pointer the
/// stack opens as a hand of cards: that card, then one more, turn up round the top card's bottom left corner. Pressed, it
/// stays as it was; the keyboard's focus is a cyan shadow of the top card.
fn cards(ui: &Ui, b: &ButtonData, d: &NoticeData, a: Amounts) -> El {
    let (plate, ink) = d.count.as_ref().map_or((paper(), black()), |(_, tone)| colors(*tone));
    let count = d.count.as_ref().map(|(count, _)| count.clone());
    let words = count.as_ref().map_or(0.0, |count| wide(count, 12.5) + 3.5);
    let several = count.is_some();
    let w = words + INTO[0] + 11.0;
    // The second card starts once the first is on its way, and goes back with it.
    let (e, foc) = (a.hov, a.foc);
    let to = f32::from(u8::from((b.flags.hovered || b.flags.pressed) && e > 0.45));
    let f = if ui.reduced_motion() { e } else { ui.spring(b.key, "second card", to, Spring { omega: 18.0, zeta: 0.7 }) };
    // The line over the bar falls from left to right: the hand opens as far as there's black over it, an edge and a hair less.
    let rise = (9.2 - 5.0 * d.across - 0.9 + 0.025 * (38.0 - w)).clamp(3.0, 7.4);
    let split = super::option("PT_FAN") == "2";
    let under = drawing(move |w, h| {
        let q = [[0.4, 0.6], [w + 0.4, 0.0], [w - 0.4, h - 0.4], [-0.2, h + 0.4]];
        let card = |turn: f32, dx: f32, dy: f32| moved(&turned(&q, turn, w / 2.0, h / 2.0), dx, dy);
        let top = card(LEAN, 0.0, 0.0);
        // A card turned so far round the top one's bottom left corner that its right end is `rise` higher.
        let open = |rise: f32| -> Pts {
            let turn = (w - (w * w - 2.0 * h * rise).max(0.0).sqrt()) / h;
            let mut card = turned(&top, -turn, top[3][0], top[3][1]);
            // A wide card's other end would show as a scratch beside the top one.
            if several {
                card[0][0] = card[0][0].max(top[0][0] + 0.4);
            }
            card
        };
        let between = |a: &Pts, b: &Pts, k: f32| -> Pts {
            a.iter().zip(b).map(|(a, b)| [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k]).collect()
        };
        let put = |s: Shape, q: Pts, color: Color| s.fill(inflate(&q, 0.8), black()).fill(q, color);
        let rest = if several { card(0.06, 3.6, -2.0) } else { top.clone() };
        let (first, second) = if split { (card(0.2, 6.0, -2.4), open(rise)) } else { (open(0.55 * rise), open(rise)) };
        let near = between(&rest, &first, e);
        let mut s = Shape::new();
        if foc > 0.01 {
            // Under the whole stack as it lies closed, so the card behind keeps its edge.
            let by = 3.4 * foc;
            s = s.fill(moved(&between(&rest, &top, e.clamp(0.0, 1.0)), by, by), cyan()).fill(moved(&top, by, by), cyan());
        }
        if f > 0.01 {
            let from = if split { &top } else { &near };
            s = put(s, between(from, &second, f), paper());
        }
        if several || e > 0.01 {
            s = put(s, near, paper());
        }
        s.fill(inflate(&top, 0.9), black()).fill(top, plate)
    });
    let label = row().gap(3.5).center_y().rotate(LEAN).children(count.map(|count| figure(&count, 12.5, ink))).child(into(ui, ink, 0.0));
    let card = el().key("notice-count").size(w, 16.0).ml(3.0).mr(3.0).center().child(under).child(label);
    frame(ui, d, 0.0).child(card)
}

/// How the top card leans.
const LEAN: f32 = -0.05;
