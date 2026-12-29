//! A control of two short words, borrowed from the switch of the game's own settings screen: a
//! slanted bar in a black and paper rim, the chosen word big in Jost*, breaking out of the bar askew
//! at its own end, the other small in paper on a black wedge at the bar's other end. Each word
//! stands for a value. The [`switch`] is it with ON and OFF, for true and false; a choice of two
//! ([`choice`], [`either`]) is it with its own.
//!
//! The choice changing swaps the words, each at its own end: the new one grows big there (landing
//! with the choice's overshoot on the first word), the old one shrinks away (into its wedge,
//! hovered), and the old wedge draws back as the new one wipes in. Every part follows the choice's
//! spring, so no frame drops one look for another. The words grow by scaling type set at its
//! resting size, so no frame sets the letters anew.
//!
//! At rest the wedge is a sliver; hovered or focused (the game's selected row), it widens and
//! shows the other word.
//!
//! Disabled, the bar and wedges grey, the word is dark grey in a light grey rim (two greys far
//! enough apart to stay lettered) and a fat deep red strike runs through the bar and the word,
//! rising to the right, past both ends.

use std::rc::Rc;

use rune::{Color, El, Family, Shape, TextStyle, el, row, text};

use super::fonts;
use super::palette::Palette;
use super::shapes::{clip_convex, cut, inflate, key_seed, noise, tilt};
use super::toggle::{amounts, layer, posed};
use kit::wiring::{Flags, Part, Wiring};
use kit::{EitherData, EitherSlot, EitherWiring, SegmentsData, ToggleData, ToggleWiring, Ui, Which};

/// One of the two words.
struct Word<'a, T> {
    word: &'a str,
    /// What it stands for.
    value: T,
    /// How wide it is set at 1 point, before it's narrowed.
    wide: f32,
    /// The bar's color while it's chosen, and its own rim's.
    pale: Color,
}

/// The switch: ON, and OFF, whose bar and rim are grey where ON's are paper, as the game's are.
pub(super) fn switch(pal: Palette, ui: &Ui, t: &ToggleData, wiring: &ToggleWiring) -> El {
    // As wide as the user approved them placed.
    let on = Word { word: "ON", value: true, wide: 1.24, pale: pal.paper };
    let off = Word { word: "OFF", value: false, wide: 1.86, pale: pal.switch_bar };
    two_words(pal, ui, t.key, t.flags, [on, off], t.checked, wiring)
}

/// A choice of two drawn as one control ([`kit::SegmentsWiring::one`]).
pub(super) fn choice(pal: Palette, ui: &Ui, s: &SegmentsData, wiring: &EitherWiring) -> El {
    let chosen = if s.selected == 0 { Which::First } else { Which::Second };
    of_words(pal, ui, s.key, [&s.segments[0].label, &s.segments[1].label], chosen, wiring.flags(), wiring)
}

/// A choice of two ([`kit::blocks::Blocks::either`]).
pub(super) fn either(pal: Palette) -> EitherSlot {
    let draw = move |ui: &Ui, e: &EitherData, wiring: &EitherWiring| of_words(pal, ui, e.key, e.words, e.chosen, e.flags, wiring);
    EitherSlot { draw: Rc::new(draw), width: Rc::new(width) }
}

/// How wide a choice of these two words is.
pub(super) fn width(words: [&str; 2]) -> f32 {
    bar(words.map(measured)) + 2.0 * BAR_RIM
}

/// Neither value of a choice is off, so both words are in ON's colors.
fn of_words(pal: Palette, ui: &Ui, key: &str, [first, second]: [&str; 2], chosen: Which, flags: Flags, wiring: &EitherWiring) -> El {
    let word = |word, value| Word { word, value, wide: measured(word), pale: pal.paper };
    two_words(pal, ui, key, flags, [word(first, Which::First), word(second, Which::Second)], chosen, wiring)
}

/// How tall the bar is, and how wide, at least: the switch's.
const BAR: (f32, f32) = (76.0, 14.0);
/// How the bar leans: less than the button's slab, as the game's do.
const BAR_LEAN: f32 = 0.2;
/// How much of the bar the other value's black wedge takes: at rest, and holding its word.
const SLIVER: f32 = 0.14;
const WEDGE: f32 = 0.4;
/// The bar's rim: black, then a paper line outside it, as the game rims it.
const BAR_RIM: f32 = 3.0;
/// How narrow the big word's letters are set: the game's are tall and narrow.
const NARROW: f32 = 0.72;
/// The words' sizes: the chosen one's, breaking out of the bar, and the other's, on its wedge.
const BIG: f32 = 24.0;
const SMALL: f32 = 9.0;
/// How far the big word breaks out past its end of the bar, and the room a word keeps from the
/// wedge's edge.
const OUT: f32 = 4.0;
const CLEAR: f32 = 3.0;

/// How wide the bar is for words so wide ([`Word::wide`]): the switch's, or as wide as the longer one
/// needs to stand clear of the other's widest wedge while it's big, and in its own while it's small.
fn bar(wide: [f32; 2]) -> f32 {
    let wide = wide[0].max(wide[1]) * NARROW;
    let big = (wide * BIG - OUT + CLEAR) / (1.0 - WEDGE);
    let small = (wide * SMALL + 2.0 * CLEAR) / WEDGE;
    BAR.0.max(big).max(small).ceil()
}

/// How wide `word` is set at 1 point ([`Word::wide`]), its letters as [`big_word`] sizes them at most.
fn measured(word: &str) -> f32 {
    let width = |i: usize, ch: char| rune::text::measure(&ch.to_string(), &[], letter(BIG * if i == 0 { FIRST } else { LATER }), None).0;
    word.chars().enumerate().map(|(i, ch)| width(i, ch)).sum::<f32>() / BIG
}

/// The control: `first` at the bar's left end, `second` at its right, the one whose value is `chosen`
/// big. `key` and `flags` are the control's.
fn two_words<T: PartialEq, P: Part>(
    pal: Palette,
    ui: &Ui,
    key: &str,
    flags: Flags,
    [first, second]: [Word<T>; 2],
    chosen: T,
    wiring: &Wiring<P>,
) -> El {
    let a = &amounts(ui, key, flags, first.value == chosen);
    // The words grey by colour: a narrowed, tilted word drawn under an opacity goes through a
    // coarse layer and blurs.
    let [off_ink, off_rim, off_small] = pal.off_words;
    let d = a.off;
    let (w, h) = (bar([first.wide, second.wide]), BAR.1);
    let lean = h * BAR_LEAN;
    let bar = cut(w, h, lean, 0.5, key_seed(key));
    // How chosen the first word is.
    let on = a.on.clamp(0.0, 1.0);
    let pale = second.pale.mix(first.pale, on).mix(pal.grey(pal.paper), d);
    let rim_ink = pal.black.mix(pal.off_switch_rim, d);
    // How selected it is: the game's selected row, here the hover or the focus.
    let picked = a.hovered.max(a.focused).clamp(0.0, 1.0);
    let wedge = w * (SLIVER + (WEDGE - SLIVER) * picked);
    // The paper patch between the wedges: each wedge is out as far as its word is small.
    let (left, right) = (wedge * (1.0 - on), w - wedge * on);
    // The wedges narrow toward the bar's foot, their inner edges leaning against the bar's.
    let back = h * 0.25;
    let left_wedge = vec![[-20.0, -2.0], [left + back, -2.0], [left - back, h + 2.0], [-20.0, h + 2.0]];
    let right_wedge = vec![[right - back, -2.0], [w + 20.0, -2.0], [w + 20.0, h + 2.0], [right + back, h + 2.0]];
    let mut face = Shape::new().fill(inflate(&bar, BAR_RIM), pale).fill(inflate(&bar, BAR_RIM - 1.2), rim_ink).fill(bar.clone(), pale);
    for (side, out) in [(left_wedge, left), (right_wedge, w - right)] {
        let part = clip_convex(&side, &bar);
        if out > 0.01 && part.len() >= 3 {
            face = face.fill(part, rim_ink);
        }
    }
    // Each word stands on its own end of the bar: the first's left edge, the second's right. Big, it
    // breaks out past that end a little; small, it's in the middle of its wedge at its widest.
    let full = w * WEDGE;
    let ends = |wide: f32, at_left: bool| -> (f32, f32) {
        let small = wide * SMALL * NARROW;
        if at_left { (-OUT, full / 2.0 - small / 2.0) } else { (w + OUT, w - full / 2.0 + small / 2.0) }
    };
    // Every copy is always there, in its own ink, shown by its opacity, which lands at once: Rune
    // eases a colour, and a word coming into the tree fades in, either greying a word as it comes.
    let mut over = el().size(w, h);
    for (Word { word, wide, pale, .. }, at_left) in [(first, true), (second, false)] {
        // How chosen this word is, with the choice's overshoot: its size, place and ink follow it.
        let mine = if at_left { a.on } else { 1.0 - a.on };
        let m = mine.clamp(0.0, 1.0);
        let size = SMALL + (BIG - SMALL) * mine.max(0.0);
        let (at_big, at_small) = ends(wide, at_left);
        let x = at_small + (at_big - at_small) * m;
        // Big, it's black in its value's own rim; small, paper. It changes ink at once, while it's
        // hardly bigger than the small word: a narrowed, tilted word drawn half seen goes through
        // a coarse layer and blurs, a grey ghost over the bar.
        let big_seen = if m > 0.06 { 1.0 } else { 0.0 };
        let small_seen = (1.0 - big_seen) * ((picked - 0.5) * 2.0).clamp(0.0, 1.0);
        let rim = pale.mix(off_rim, d);
        let big_ink = pal.black.mix(off_ink, d);
        let small_ink = pal.paper.mix(off_small, d);
        let seed = key_seed(key) ^ key_seed(word);
        // Askew, as the game's words sit: each its own way, a little low, breaking out of the
        // bar's foot.
        let turn = tilt(seed, 0.09, 0.15);
        // Room for the widest word, so no line is set tighter than its letters.
        let (bw, bh) = (BIG * wide.max(3.0), BIG * 2.0);
        for (ink, rim, seen, set) in [(big_ink, rim, big_seen, BIG), (small_ink, rim.alpha(0.0), small_seen, SMALL)] {
            // Set at its resting size and grown by scaling it as one picture: type set at each
            // size on the way snaps its baseline to whole pixels, and a word creeping to rest
            // (the second has no overshoot to carry it there) hopped up and down.
            let k = size / set;
            let lettered = big_word(word, set, ink, rim, seed);
            let line =
                row().size(bw, bh).center_y().pin(Some(if at_left { x } else { x - bw }), Some(h / 2.0 - bh / 2.0 + 1.0 * m), None, None);
            let placed = if at_left { line.origin(0.0, 0.5) } else { line.justify_end().origin(1.0, 0.5) };
            let placed = placed.child(lettered).scale_xy(NARROW * k, k).rotate(turn * m).pixel_snap(false);
            over = over.child(placed.opacity(seen).instant_changes());
        }
    }
    if d > 0.001 {
        // A fat deep red strike through the bar and its word, rising to the right.
        let strike = Shape::new().line([-9.0, h * 1.15], [w + 9.0, h * -0.15], 5.0, rune::LineCap::Butt, pal.off_strike.alpha(d));
        over = over.child(layer(strike, w, h));
    }
    let behind = a.back(pal, &inflate(&bar, BAR_RIM), 3.5);
    wiring.attach(posed(wiring, (w, h), BAR_RIM, BAR_LEAN, behind, face, Some(over.instant_changes()), a.poses(0.06)))
}

/// How much larger than its size a word's first letter is set, and the later ones at most.
const FIRST: f32 = 1.1;
const LATER: f32 = 1.02;

/// The face of a letter set at `size`.
fn letter(size: f32) -> TextStyle {
    TextStyle::new(size, 800.0).family(Family::Named(fonts::GEOMETRIC)).lh(size)
}

/// A word as the game letters its ON and OFF: heavy letters in Jost*, the first a little larger,
/// each tilted and set off its line a little, in `ink`, in a thick `rim`.
fn big_word(word: &str, size: f32, ink: Color, rim: Color, seed: u32) -> El {
    let mut r = row().items_center();
    for (i, ch) in word.chars().enumerate() {
        let n = seed.wrapping_add(i as u32 * 13);
        let grow = if i == 0 { FIRST } else { 0.94 + 0.08 * noise(n + 5) };
        let mut letter = text(ch.to_string()).font(letter(size * grow)).color(ink);
        if rim.a > 0.01 {
            letter = letter.text_stroke(size * 0.1, rim);
        }
        let lift = (noise(n + 7) - 0.5) * size * 0.12;
        r = r.child(letter.rotate((noise(n + 2) - 0.5) * 0.22).mt(lift));
    }
    r
}
