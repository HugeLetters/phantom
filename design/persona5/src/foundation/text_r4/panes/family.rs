//! The palette and a notice on the panes' own paper ([`crate::paper`]), over the window: the family in one
//! picture. The palette's content is its round 3's (branch `1012-p5-palette-r2`).

use super::*;
use crate::paper::{DEPTH, Edge, FOOT, LEFT, Paper, RIGHT, RIM, TOP};

const ROW: f32 = 28.0;

macro_rules! lucide {
    ($static:ident, $name:literal, [$($d:literal),+ $(,)?]) => {
        /// Phantom's own icon, a stand-in.
        static $static: rune::Icon = rune::Icon {
            name: $name,
            view: 24.0,
            body: concat!($(
                r#"<path fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" d=""#,
                $d,
                r#""/>"#
            ),+),
        };
    };
}
lucide!(
    I_PAUSE,
    "p-pause",
    [
        "M15 4h2a1 1 0 0 1 1 1v14a1 1 0 0 1-1 1h-2a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1Z",
        "M7 4h2a1 1 0 0 1 1 1v14a1 1 0 0 1-1 1H7a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1Z"
    ]
);
lucide!(I_CANCEL, "p-cancel", ["M2 12a10 10 0 1 0 20 0a10 10 0 1 0-20 0", "m15 9-6 6", "m9 9 6 6"]);
lucide!(I_OPEN, "p-open", ["M15 3h6v6", "M10 14 21 3", "M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"]);
lucide!(
    I_REVEAL,
    "p-reveal",
    [
        "M10.7 20H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H20a2 2 0 0 1 2 2v4.1",
        "m21 21-1.9-1.9",
        "M14 17a3 3 0 1 0 6 0a3 3 0 1 0-6 0"
    ]
);
lucide!(
    I_MOVE,
    "p-move",
    [
        "M2 9V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H20a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2v-1",
        "M2 13h10",
        "m9 16 3-3-3-3"
    ]
);
lucide!(
    I_RENAME,
    "p-rename",
    [
        "M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.174a2 2 0 0 0-.5.83l-1.321 4.352a.5.5 0 0 0 .623.622l4.353-1.32a2 2 0 0 0 .83-.497z",
        "m15 5 4 4"
    ]
);
lucide!(I_SEARCH, "p-search", ["M3 11a8 8 0 1 0 16 0a8 8 0 1 0-16 0", "m21 21-4.3-4.3"]);

struct Entry {
    heading: Option<&'static str>,
    icon: Option<&'static rune::Icon>,
    label: &'static str,
    place: &'static str,
    value: &'static str,
    keys: &'static str,
}

/// What the app lists with nothing typed.
fn entries() -> Vec<Entry> {
    let e = |icon, label, place, value, keys| Entry { heading: None, icon, label, place, value, keys };
    let head = |h, e: Entry| Entry { heading: Some(h), ..e };
    vec![
        head("Recent", e(None, "Keep awake", "General", "Off", "")),
        e(None, "Edit…", "Appearance ▸ Current theme", "", ""),
        head("Big Buck Bunny (2008)", e(Some(&I_PAUSE), "Pause", "", "", "")),
        e(Some(&I_CANCEL), "Cancel check", "", "", ""),
        e(Some(&I_OPEN), "Open", "", "", "⌘O"),
        e(Some(&I_REVEAL), "Reveal in Finder", "", "", "⇧⌘O"),
        e(Some(&I_MOVE), "Move to…", "", "", ""),
        e(Some(&I_RENAME), "Rename…", "", "", ""),
    ]
}

/// The approved field with the keyboard in it, `w` × `h`: the off-white slab, its black rim, and
/// cyan where the shadow was.
fn field_slab(w: f32, h: f32) -> Shape {
    let slab = cut(w, h, 7.0, 41);
    Shape::new().fill(moved(&slab, 6.0, 5.0), cyan()).fill(inflate(&slab, 2.5), black()).fill(slab, paper())
}
fn caret(h: f32, c: Color) -> El {
    el().size(1.6, h).fill(c)
}
/// The hint after the caret, in the plain face.
fn typed(hint: &str, size: f32, h: f32) -> El {
    let hint = text(hint.to_owned()).font(detail_font(size)).color(hex("#555555")).ml(1.5);
    row().h(h).items_center().child(caret(size * 1.3, black())).child(hint)
}

/// A palette row in a `w`-wide box; the band has 12 points past it each side.
fn palette_row(e: &Entry, i: usize, w: f32, chosen: bool) -> El {
    let ink = if chosen { white() } else { paper() };
    let small = detail_font(12.0);
    let mut r = row().w(w).h(ROW).items_center().pl(10.0).pr(8.0).gap(10.0);
    r = r.child(match e.icon {
        Some(i) => el().size(15.0, 15.0).child(rune::icon(i, 15.0).color(ink)),
        None => el().size(15.0, 15.0),
    });
    r = r.child(text(e.label).font(detail_font(13.5)).color(ink));
    if !e.place.is_empty() {
        r = r.child(text(e.place).font(small).color(ink).mt(1.0));
    }
    r = r.child(el().grow(1.0));
    if !e.value.is_empty() {
        r = r.child(text(e.value).font(number_font(look(Role::Value).size)).color(ink));
    }
    if !e.keys.is_empty() {
        r = r.child(text(e.keys).font(small).color(ink));
    }
    let band = Amounts { band: f32::from(u8::from(chosen)), ..Default::default() };
    el().size(w, ROW).child(layer(highlight_at(band, w, ROW, 23 + i as u32 * 11), w, ROW)).child(at(r, 0.0, 0.0))
}

/// The rows under their headings, `w` wide; and their height.
fn rows(w: f32, now: usize) -> (El, f32) {
    let (mut e, mut y) = (el(), 0.0);
    for (i, one) in entries().iter().enumerate() {
        if let Some(h) = one.heading {
            y += if i > 0 { 5.0 } else { 0.0 };
            let strip = moved(&cut(w + 14.0, 23.0, 11.0, 5 + i as u32), -7.0, 0.0);
            e = e.child(at(layer(Shape::new().fill(strip, paper()), w, 23.0), 0.0, y));
            let words = set_line(h, look(Role::Heading), black(), paper(), w - 40.0).0;
            e = e.child(at(row().h(23.0).items_center().child(words), 14.0, y - 0.5));
            y += 26.0;
        }
        e = e.child(at(palette_row(one, i, w, i == now), 0.0, y));
        y += ROW;
    }
    (e.size(w, y), y)
}

/// A sheet as the notice and the palette have it: a `w` × `h` box, its edges out of it as far as in.
fn boxed(ragged: f32, w: f32, h: f32, seed: u32) -> Paper {
    let half = DEPTH * ragged / 2.0;
    let edges = [LEFT, FOOT, RIGHT, TOP].map(|side| Edge::of(seed, side));
    Paper { ragged, left: half, right: w - half, top: [half; 2], foot: h - half, edges, up_from: None }
}

/// The approved palette (its round 3, 2) on the shared paper, at raggedness 1.6.
pub fn palette() -> El {
    let (win_w, win_h) = crate::win();
    let (w, top) = (440.0, 48.0);
    let x = (win_w - w) / 2.0;
    let (list, lh) = rows(w - 24.0, 4);
    let h = lh + 40.0;
    let face = boxed(1.6, w, h, 556).outline().face;
    let sh = Shape::new().fill(moved(&face, 9.0, 8.0), black().alpha(0.8)).fill(inflate(&face, RIM), paper()).fill(face, black());
    let card = el().size(w, h).child(layer(sh, w, h)).child(at(list, 12.0, 30.0));
    let from = top + 12.0;
    let behind = el().size(win_w, win_h - from).clip_rounded(0.0).child(at(card, x, 5.0));
    let (fw, fh) = (w + 34.0, 36.0);
    let field = el()
        .size(fw, fh)
        .child(layer(field_slab(fw, fh), fw, fh))
        .child(at(rune::icon(&I_SEARCH, 16.0).color(black()), 15.0, 10.0))
        .child(at(typed("Type a command or a setting", 15.5, fh), 42.0, 0.0))
        .rotate(-0.012);
    el().size(win_w, win_h).child(at(behind, 0.0, from)).child(at(field, x - 17.0, top - 4.0))
}

/// The approved notice (the popover's 1) on the shared paper, at raggedness 1, over the status bar.
pub fn notice(s: &S) -> El {
    let (win_w, win_h) = crate::win();
    let (w, h) = (P_W, P_H);
    let tx = 164.0;
    let face = boxed(1.0, w, h, 141).outline().face;
    let tail = vec![[tx - 18.0, h - 4.0], [tx + 14.0, h - 4.0], [tx - 2.0, h + 18.0]];
    let sh = Shape::new()
        .fill(moved(&face, 8.0, 7.0), black())
        .fill(inflate(&tail, RIM), paper())
        .fill(inflate(&face, RIM), paper())
        .fill(face, black())
        .fill(tail, black());
    let star = |r: f32| {
        let q = burst(r, r, r * 0.55, r, 7, 0.3, 9);
        let mark = el().size(2.0 * r, 2.0 * r).center().child(layer(Shape::new().fill(q, red()), 2.0 * r, 2.0 * r));
        mark.child(text("!").font(face_of(r * 1.2)).color(paper()))
    };
    let small = |t: &str| text(t.to_owned()).font(detail_font(12.5)).color(hex("#c2c2c2"));
    let words = col()
        .gap(2.0)
        .child(small("Phantom started with an empty list"))
        .child(small("The damaged file was saved as:"))
        .child(small("~/Library/Application Support/Phantom/records.invalid.db"));
    let card = el()
        .size(w, h + 22.0)
        .child(layer(sh, w + 10.0, h + 24.0))
        .child(at(star(10.0), 16.0, 14.0))
        .child(at(text("Couldn't read the torrent list").font(detail_font(14.5)).color(paper()), 46.0, 13.0))
        .child(at(text("✕").font(TextStyle::new(13.0, 700.0)).color(paper()), w - 34.0, 14.0))
        .child(at(words, 46.0, 38.0))
        .child(at(button(s, &PARTS, "p-show", "SHOW IN FILES", false, |_| {}), w - 16.0 - button_box("SHOW IN FILES"), h - 43.0));
    let line = row()
        .h(24.0)
        .items_center()
        .gap(6.0)
        .child(star(8.0))
        .child(text("Couldn't read the torrent list  ›").font(detail_font(13.0)).color(paper()));
    el().size(win_w, win_h).child(at(line, 40.0 + tx - 10.0, win_h - 30.0)).child(at(card, 40.0, win_h - 29.0 - 20.0 - h))
}

fn face_of(size: f32) -> TextStyle {
    TextStyle::new(size, 900.0)
}
