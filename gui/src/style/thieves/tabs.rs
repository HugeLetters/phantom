//! The Phantom Thieves' tab bar (the tabs' design on the desk): each tab a Highlight's tab shape
//! ([`super::highlight`]): the tab picked wipes its red slab in from the left as the one left wipes
//! its own out (the user, `fc196a2b`: the wipe over round 3's one sliding slab), the label on it in
//! paper; a zigzag under a tab not picked on hover; the keyboard focus a thin cyan sliver along the
//! tab's foot (the user, desk `4db16bef`).
//!
//! What it lies on says the rest. On a panel (Files and Info) the tabs have nothing under them. On the
//! window (Settings' pages) each has a black plate: the plates step up and down, one touching the next with
//! no line between them, in one off-white edge round them all (the user, desk `18ee82a3`), and the red, the
//! zigzag and the sliver keep inside a tab's own plate.

use rune::{El, Shape as Drawing, el, row, text};

use super::backdrop::under;
use super::palette::{black, paper};
use super::shapes::{inflate, moved, noise};

use crate::ui::{Ground, Place, Role, Shape, TabsData, TabsWiring, Ui};

/// How tall a plate is.
const PLATE: f32 = 28.0;
/// The room either side of a plate's label.
const PLATE_PAD: f32 = 13.5;
/// The edge round the plates: how far its off-white, and the black round that, reach.
const RIM: [f32; 2] = [2.2, 4.6];

/// The tab bar's slot ([`crate::ui::blocks::TabBar`]).
pub fn tab_bar(ui: &Ui, t: &TabsData, lead: Option<El>, wiring: &TabsWiring) -> El {
    if ui.ground() == Ground::Main {
        return plates(ui, t, lead, wiring);
    }
    let k = ui.tokens();
    let tabs = (0..t.tabs.len()).map(|i| {
        let ink = if i == t.selected { paper() } else { k.c.text_muted };
        tab(ui, t, wiring, i, text(t.tabs[i].label.clone()).font(k.ty.text_small_medium).color(ink))
    });
    let rule = el().key("rule").pin(Some(0.0), None, Some(0.0), Some(0.0)).h(1.0).fill(k.c.border_weak);
    let bar = row().px(ui.spacing().s5).gap(ui.spacing().tabs_gap - 2.0 * super::highlight::TAB_REACH).child(rule);
    wiring.bar(bar.children(lead).children(tabs))
}

/// Tab `i`, a Highlight round its `label`.
fn tab(ui: &Ui, t: &TabsData, wiring: &TabsWiring, i: usize, label: El) -> El {
    // The wiring's focus, a frame late, for the highlight's focus mark.
    let lit = ui
        .highlight(t.tabs[i].key.clone(), Shape::Tab, Place::PaneTab)
        .index(i)
        .selected(i == t.selected)
        .cursor(wiring.focused() == Some(i))
        .on_select(wiring.pick(i))
        .build(|_| label)
        .no_focus_ring();
    wiring.tab(i, lit)
}

/// The tabs on the window, each on its plate.
fn plates(ui: &Ui, t: &TabsData, lead: Option<El>, wiring: &TabsWiring) -> El {
    let mut widths = Vec::new();
    let tabs: Vec<El> = (0..t.tabs.len())
        .map(|i| {
            let ui = ui.on(if i == t.selected { Ground::Chosen } else { Ground::Panel });
            let label = ui.text(Role::Text, &t.tabs[i].label);
            let w = (label.width() + 2.0 * PLATE_PAD).ceil();
            widths.push(w);
            (w, label.build())
        })
        .enumerate()
        .map(|(i, (w, label))| tab(ui, t, wiring, i, row().size(w, PLATE).center().child(label)).mt(lift(i)))
        .collect();
    let whole = widths.iter().sum();
    let bar = row().h(PLATE).items_start().child(under(group(&widths), whole, PLATE)).children(tabs);
    row().center().children(lead).child(wiring.bar(bar))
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
fn group(widths: &[f32]) -> Drawing {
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
    let shape = each(Drawing::new(), edge, 2.5, black());
    let shape = each(each(each(shape, edge, 0.0, black()), rim, 0.0, paper()), 0.0, 0.0, black());
    // Two plates meet at the same line, where the off-white under both would show through.
    plates.windows(2).fold(shape, |shape, pair| {
        let ([_, tr, br, _], [tl, _, _, bl]) = (corners(&pair[0]), corners(&pair[1]));
        let (top, foot) = (if tr[1] > tl[1] { tr } else { tl }, if br[1] < bl[1] { br } else { bl });
        shape.fill(vec![[top[0] - 1.0, top[1]], [top[0] + 1.0, top[1]], [foot[0] + 1.0, foot[1]], [foot[0] - 1.0, foot[1]]], black())
    })
}

fn corners(q: &[[f32; 2]]) -> [[f32; 2]; 4] {
    std::array::from_fn(|i| q[i])
}
