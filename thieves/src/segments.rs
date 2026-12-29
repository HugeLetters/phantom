//! The Phantom Thieves' segments. A choice of two is its switch ([`super::two_words`]); any other is the
//! kit's neutral drawing, lit by its Highlight.
//!
//! Tabs (the tabs' design on the desk): each tab a Highlight's tab shape
//! ([`super::highlight`]): the tab picked wipes its red slab in from the left as the one left wipes
//! its own out (the user, `fc196a2b`: the wipe over round 3's one sliding slab), the label on it in
//! white; a zigzag under a tab not picked on hover; the keyboard focus a thin cyan sliver along the
//! tab's foot (the user, desk `4db16bef`).
//!
//! What it lies on says the rest. On a panel (Files and Info) the tabs have nothing under them. On the
//! window (Settings' pages) each has a black plate: the plates step up and down, one touching the next with
//! no line between them, in one off-white edge round them all (the user, desk `18ee82a3`), and the red, the
//! zigzag and the sliver keep inside a tab's own plate.

use std::rc::Rc;

use rune::{El, Shape as Drawing, row};

use super::backdrop::under;
use super::palette::Palette;
use super::shapes::{inflate, moved, noise};
use super::two_words;

use kit::{FIELD_HEIGHT, Ground, Role, SegmentsData, SegmentsSlot, SegmentsWiring, Shape, Ui};

/// How tall a plate is.
const PLATE: f32 = 28.0;
/// The room either side of a plate's label.
const PLATE_PAD: f32 = 13.5;
/// The edge round the plates: how far its off-white, and the black round that, reach.
const RIM: [f32; 2] = [2.2, 4.6];

/// The slot of segments ([`kit::blocks::Blocks::segments`]).
pub fn slot(pal: Palette) -> SegmentsSlot {
    let width = |ui: &Ui, words: &[&str], small: bool| match *words {
        [first, second] => two_words::width([first, second]) + if small { ui.spacing().s2 } else { 0.0 },
        _ => kit::segments::choice_width(ui, words, small),
    };
    let draw = move |ui: &Ui, s: &SegmentsData, lead: Option<El>, wiring: &SegmentsWiring| segments(pal, ui, s, lead, wiring);
    SegmentsSlot { draw: Rc::new(draw), width: Rc::new(width) }
}

fn segments(pal: Palette, ui: &Ui, s: &SegmentsData, lead: Option<El>, wiring: &SegmentsWiring) -> El {
    if s.tabs {
        return tab_bar(pal, ui, s, lead, wiring);
    }
    match wiring.one(|one| two_words::choice(pal, ui, s, one)) {
        // Small, its big word breaks out of its end, toward the focus mark of the field beside it.
        Some(switch) if s.small => row().h(FIELD_HEIGHT).pl(ui.spacing().s2).center_y().child(switch),
        Some(switch) => row().h(ui.spacing().row).center_y().child(switch),
        None => kit::segments::choice(ui, s, wiring),
    }
}

fn tab_bar(pal: Palette, ui: &Ui, t: &SegmentsData, lead: Option<El>, wiring: &SegmentsWiring) -> El {
    if ui.ground() == Ground::Main {
        return plates(pal, ui, t, lead, wiring);
    }
    let tabs = (0..t.segments.len()).map(|i| {
        let label = ui.on(if i == t.selected { Ground::Chosen } else { Ground::Panel }).text(Role::Text, &t.segments[i].label).build();
        tab(ui, t, wiring, i, label)
    });
    let bar = row().px(ui.spacing().s5).gap(ui.spacing().tabs_gap - 2.0 * super::highlight::TAB_REACH);
    wiring.group(bar.children(lead).children(tabs).key(t.key.to_owned()))
}

/// Tab `i`, a Highlight round its `label`.
fn tab(ui: &Ui, t: &SegmentsData, wiring: &SegmentsWiring, i: usize, label: El) -> El {
    // The wiring's focus, a frame late, for the highlight's focus mark.
    let lit = ui
        .highlight(t.segments[i].key.clone(), Shape::Tab)
        .index(i)
        .selected(i == t.selected)
        .cursor(wiring.focused() == Some(i))
        .on_select(wiring.pick(i))
        .build(|_| label)
        .no_focus_ring();
    wiring.segment(i, lit)
}

/// The tabs on the window, each on its plate.
fn plates(pal: Palette, ui: &Ui, t: &SegmentsData, lead: Option<El>, wiring: &SegmentsWiring) -> El {
    let mut widths = Vec::new();
    let tabs: Vec<El> = (0..t.segments.len())
        .map(|i| {
            let ui = ui.on(if i == t.selected { Ground::Chosen } else { Ground::Panel });
            let label = ui.text(Role::Text, &t.segments[i].label);
            let w = (label.width() + 2.0 * PLATE_PAD).ceil();
            widths.push(w);
            (w, label.build())
        })
        .enumerate()
        .map(|(i, (w, label))| tab(ui, t, wiring, i, row().size(w, PLATE).center().child(label)).mt(lift(i)))
        .collect();
    let whole = widths.iter().sum();
    let bar = row().h(PLATE).items_start().child(under(group(pal, &widths), whole, PLATE)).children(tabs);
    row().center().children(lead).child(wiring.group(bar.key(t.key.to_owned())))
}

/// How far tab `i` and its plate step up or down from the bar's line.
fn lift(i: usize) -> f32 {
    [1.5, -2.5, 0.5][i % 3]
}

/// How far right of its foot a plate's side is, `y` points down the bar: every side leans on this one
/// line, so two plates that step past each other still share theirs.
fn side(y: f32) -> f32 {
    5.0 - 5.5 * y / PLATE
}

/// Tab `i`'s plate in its own box, `w` wide.
pub(super) fn plate(i: usize, w: f32) -> [[f32; 2]; 4] {
    let r = |n: u32| noise(i as u32 * 31 + n);
    let at = |x: f32, y: f32| [x + side(y + lift(i)), y];
    [at(0.0, r(2) - 1.0), at(w, r(3) - 1.5), at(w, PLATE), at(0.0, PLATE + r(4))]
}

/// The plates of tabs `widths` wide, beside each other, in one edge.
fn group(pal: Palette, widths: &[f32]) -> Drawing {
    let mut x = 0.0;
    let plates: Vec<_> = widths
        .iter()
        .enumerate()
        .map(|(i, w)| {
            let q = moved(&plate(i, *w), x, lift(i));
            x += w;
            q
        })
        .collect();
    let [rim, edge] = RIM;
    let each =
        |shape: Drawing, out: f32, by: f32, color| plates.iter().fold(shape, |shape, q| shape.fill(moved(&inflate(q, out), by, by), color));
    let shape = each(Drawing::new(), edge, 2.5, pal.black);
    let shape = each(each(each(shape, edge, 0.0, pal.black), rim, 0.0, pal.paper), 0.0, 0.0, pal.black);
    // Two plates meet at the same line, where the off-white under both would show through.
    plates.windows(2).fold(shape, |shape, pair| {
        let ([_, tr, br, _], [tl, _, _, bl]) = (corners(&pair[0]), corners(&pair[1]));
        let (top, foot) = (if tr[1] > tl[1] { tr } else { tl }, if br[1] < bl[1] { br } else { bl });
        shape.fill(vec![[top[0] - 1.0, top[1]], [top[0] + 1.0, top[1]], [foot[0] + 1.0, foot[1]], [foot[0] - 1.0, foot[1]]], pal.black)
    })
}

fn corners(q: &[[f32; 2]]) -> [[f32; 2]; 4] {
    std::array::from_fn(|i| q[i])
}
