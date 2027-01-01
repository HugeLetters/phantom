//! The Phantom Thieves' button ([SPEC: Buttons](../../design/persona5/SPEC.md#buttons)): a
//! slab cut on the slant over a black shadow, in ransom letters; the primary one paper with red
//! letters, the rest black with paper ones. It's drawn from amounts that spring toward what the
//! button is doing ([ADR 0010]), kept as its local state, as the design sketch draws it
//! (`design/persona5/src/phantom_thieves.rs`, the reference where the spec's words fall short):
//! - **hovered:** the face turns into a living slab whose corners drift, cyan and red copies slide
//!   out from behind it, each drifting on its own wave, and the shadow fades; it swells to 106.4%
//!   and tilts, fresh each activation (a count, so a still repeats);
//! - **pressed:** a red slab wipes in from the right, the letters turning paper on its side of the
//!   wipe, and it shrinks to 92%; let go, the wipe goes back out to the right;
//! - **focused** (the spec has none): a cyan copy held under its lower right, and a slight swell;
//! - **disabled:** the hover goes, the slab and its letters grey out ([`super::palette::grey`]), the
//!   shadow stays, and a deep red stroke strikes it through on the slant, past the slab's ends. A
//!   press that turns the button off (Add, taking the link) shows as any press, its wipe going back
//!   out as it greys.
//!
//! A button whose content is an icon is [`super::icon_button`]'s, and one whose content is a picture [`super::chip`]'s,
//! drawn from this file's pieces.
//!
//! A small button is the same slab at 80% ([`Size::Small`]), a tiny one a lower plate of that scale
//! ([`plate`]). A quiet one ([`Emphasis::Quiet`]) is only its letters, turning red over the list's red zigzag on hover; focused, a cyan tape cut on
//! the slant lies under them; off, they fade and a deep red stroke strikes them through on the
//! slant.
//!
//! An inline button ([`Size::Inline`]) is its plain small text. Hovered or pressed, its letters
//! take the full ink over the quiet button's red zigzag.
//!
//! An icon after the label ([`After::Icon`]) follows it in its ink, and a button's shortcut hint (Undo's Ctrl+Z) follows its label as ransom keys, each on a red chip
//! in white letters ([`shortcut`]); on the press's red the chips go black, and off they sink with
//! the rest.
//!
//! The slab at rest is the sketch's loose cut ([`loose`]), whose top and bottom edges slope, so
//! it looks turned a few degrees even at rest and off. Rune hit-tests a leaned box, not a drawn
//! quad, so the wiring goes on the smallest leaned box holding the slab and its rim ([`cover`]):
//! a click on any part of it lands. It reaches the shape the hover gives it
//! ([`ButtonWiring::reach`]): the pointer is taken where the slab is at rest or is now, so a press
//! shrinking it or a tilt can't move the area out from under the pointer, and the copies, the
//! shadow and the letters take none. It turns Rune's ring off: the cyan copy is the focus
//! ([ADR 0016]).
//!
//! The letters are set in three faces bundled with the style ([`super::fonts`]): Besley Black,
//! Nunito Bold and Jost* Heavy, the same on every platform.
//!
//! [ADR 0010]: ../../docs/adr/0010-component-state-as-eased-amounts.md
//! [ADR 0016]: ../../docs/adr/0016-styles-build-input-blocks.md

use rune::{Color, El, Family, LineCap, Shape, TextStyle, canvas, canvas_with, el, icon, row, text};

use super::fonts;
use super::icon_button::RIM_SMALL;
use super::lettering::MIXED;
use super::palette::Palette;
use super::shapes::{Leaned, Zigzag, activation_seed, clip_convex, cover, inflate, key_seed, living, loose, moved, noise, tilt, turned};
use super::sprung::{Springs, sprung};
use super::text::figures;
use kit::style::oklab::contrast;
use kit::{After, AsksFirst, ButtonData, ButtonWiring, Emphasis, Ground, HalfPicture, Icon, Plain, Size, Spring, Ui};

/// The springs of the spec's table: hover in with a slight overshoot, hover out, press, disabled.
const HOVER_IN: Spring = Spring { omega: 17.0, zeta: 0.62 };
const HOVER_OUT: Spring = Spring { omega: 16.0, zeta: 1.0 };
const PRESS: Spring = Spring { omega: 24.0, zeta: 1.0 };
const DISABLED: Spring = Spring { omega: 13.0, zeta: 1.0 };
/// Focus comes as the hover does.
pub(super) const FOCUS: Spring = HOVER_IN;

/// The room around the slab for its copies, its shadow and its swell.
pub(super) const PAD: f32 = 6.0;

/// A regular button's height with that room.
pub const HEIGHT: f32 = 26.0 + 2.0 * PAD;

/// The band's height: a hovered button, swollen to 106.4% and tilted, with its copies, stays
/// clear of the window's top edge. Below it, the style leaves some room more before the list, whose panel
/// draws past its box ([`kit::style::Spacing::under_toolbar`]). Phantom's is 40.
pub const BAND: f32 = 50.0;

/// The cell of a small Split: its slab (60.8 points). Hovered, its copies reach 7 points past the cell,
/// inside the card's padding. Phantom's is 46.
pub const JOIN: f32 = 64.0;

/// What a button keeps between frames, besides its springs: how many times it was activated, and
/// whether it was active last frame.
#[derive(Default)]
struct Activations {
    count: u32,
    active: bool,
}

/// What kind of button the press's wipe is of: what this one was as the press began. A press may change its kind (a button
/// that asks first turns red), and the wipe goes back out in the colors it came in with.
#[derive(Default)]
struct PressedAs(Option<Emphasis>);

fn pressed_as(ui: &Ui, b: &ButtonData, prs: f32) -> Emphasis {
    let kept = ui.local::<PressedAs>(b.key);
    let mut kept = kept.borrow_mut();
    if !b.flags.pressed && prs <= 0.001 {
        kept.0 = None;
    }
    *kept.0.get_or_insert(b.emphasis)
}

/// A drawing that takes no pointer, pinned over the `w` × `h` box at its top left.
pub(super) fn layer(shape: Shape, w: f32, h: f32) -> El {
    over(canvas(shape), w, h)
}

fn over(canvas: El, w: f32, h: f32) -> El {
    canvas.size(w, h).pin(Some(0.0), Some(0.0), None, None).inert()
}

/// [`layer`] of what `draw` makes of the hover's time, painted again by itself as that goes on ([`drifting`]).
pub(super) fn drifting_layer(ui: &Ui, a: Amounts, w: f32, h: f32, draw: impl Fn(f32) -> Shape + 'static) -> El {
    if drifts(ui, a) {
        over(drifting(ui, a, move |_, t| draw(t)), w, h)
    } else {
        // Drawn here: a window's many buttons at rest needn't be drawn again for each view.
        layer(draw(0.0), w, h)
    }
}

/// Whether the hover's corners and copies drift: at rest it draws no frames.
fn drifts(ui: &Ui, a: Amounts) -> bool {
    !a.at_once && !ui.still() && a.hov > 0.001
}

/// The time they drift by in this frame.
fn drift(ui: &Ui, a: Amounts) -> f32 {
    if drifts(ui, a) { ui.clocks()[1] as f32 } else { 0.0 }
}

/// A canvas of what `draw` makes of its size and of the time the hover's corners and copies drift by. While the hover
/// shows it's painted from the window's clock, with no view built for it.
pub(super) fn drifting(ui: &Ui, a: Amounts, draw: impl Fn([f32; 2], f32) -> Shape + 'static) -> El {
    if drifts(ui, a) {
        ui.canvas_on_clock(|_| 0.0, move |size, t, _| draw(size, t as f32))
    } else {
        canvas_with(move |size, _| draw(size, 0.0))
    }
}

/// The sketch's spring on the pose itself, over the amounts': a quick kick with a bounce, its
/// `Spring::new(0.28, 0.45)`.
fn kick() -> Spring {
    let kick = rune::Spring::new(0.28, 0.45);
    Spring { omega: kick.omega(), zeta: kick.zeta() }
}

/// The pose's springs glide in thousandths of their unit, so a spring landing on its target, within
/// [`Ui::spring`]'s thousandth, moves the slab by a millionth: nothing shows.
const FINE: f32 = 1000.0;

/// How big a button is drawn: its box `w` × `h`, the scale of its size, and its hint with the
/// room it takes.
pub(super) fn measure<'a>(b: &ButtonData<'a>) -> (f32, f32, f32, Option<(&'a str, f32)>) {
    let k = match b.size {
        Size::Regular | Size::InRow(_) | Size::Inline => 1.0,
        Size::Small | Size::Tiny => 0.8,
    };
    let h = 26.0 * k;
    let into = match b.after {
        Some(After::Icon(icon)) if b.label.is_empty() => room_of(icon) * k / 0.8,
        Some(After::Icon(icon)) => (INTO_GAP + room_of(icon)) * k / 0.8,
        _ => 0.0,
    };
    if b.size == Size::Tiny {
        let label = rune::text::measure(b.label, &[], figure(), None).0;
        return (label + into + 11.0 + 7.5 * k, h, k, None);
    }
    let hint = match b.after {
        Some(After::Keys(keys)) => Some((keys, keys.chars().count() as f32 * 7.0 * k + 6.0)),
        _ => None,
    };
    // A quiet button is its letters, with a little room either side for the zigzag's ends.
    let room = if matches!(b.emphasis, Emphasis::Quiet { .. }) { 10.0 } else { 30.0 };
    let letters = b.label.chars().count().max(b.asks.map_or(0, |asks| asks.other.chars().count()));
    let w = (letters as f32 * 9.2 + room) * k + into + hint.map_or(0.0, |(_, w)| w);
    (w, h, k, hint)
}

/// The slab's idle shape in its `w` × `h` box, the sketch's loose cut.
pub(super) fn rests(key: &str, w: f32, h: f32) -> Vec<[f32; 2]> {
    loose(w, h, h * 0.5, key_seed(key))
}

/// How wide a label is as [`lettered`] and [`onward`] set it.
fn letters_width(b: &ButtonData, label: &str, hint: Option<&str>, k: f32) -> f32 {
    let letters = set(label, k);
    let words: f32 =
        letters.iter().map(|l| rune::text::measure(&l.glyph, &[], l.font, None).0 + if l.boxed { 2.0 * BOX * k } else { 0.0 }).sum();
    let hint = hint.map_or(0.0, |keys| HINT_GAP * k + shortcut_size(keys, k).0);
    let into = match b.after {
        Some(After::Icon(icon)) => (INTO_GAP + room_of(icon)) * k / 0.8,
        _ => 0.0,
    };
    words + hint + into
}

/// The slab's idle shape in its `w` × `h` box: the sketch's loose cut, its slanted sides moved out where the letters on it would
/// touch them.
fn slab_of(b: &ButtonData) -> Vec<[f32; 2]> {
    let (w, h, k, _) = measure(b);
    clear_of(rests(b.key, w, h), label_ends(b), h, k)
}

/// From where to where in the button's box its label goes, the longer of the two where it asks first.
fn label_ends(b: &ButtonData) -> [f32; 2] {
    let (w, _, k, hint) = measure(b);
    let labels = [Some(b.label), b.asks.map(|asks| asks.other)];
    let widest = labels.into_iter().flatten().map(|label| letters_width(b, label, hint.map(|(keys, _)| keys), k)).fold(0.0, f32::max);
    [(w - widest) / 2.0, (w + widest) / 2.0]
}

/// How far a button's letters keep from its slab's sides, and from where to where down its height the letters are.
const CLEAR: f32 = 2.5;
const LETTERS: [f32; 2] = [0.27, 0.75];
/// How much a side still leans once it's moved, of the height.
const LEAST_LEAN: f32 = 0.15;

/// `slab`, its sides further out where they'd come nearer than [`CLEAR`] to what's on it from `left` to `right`. A side turns
/// about its far corner first, and moves whole once it leans by no more than [`LEAST_LEAN`].
fn clear_of(mut slab: Vec<[f32; 2]>, [left, right]: [f32; 2], h: f32, k: f32) -> Vec<[f32; 2]> {
    // Each side's corner nearest the letters, its other one, which way is out, and the letters' end and height there.
    for (near, far, out, end, y) in [(0, 3, -1.0, left, LETTERS[0] * h), (2, 1, 1.0, right, LETTERS[1] * h)] {
        let ([nx, ny], [fx, fy]) = (slab[near], slab[far]);
        let part = (fy - y) / (fy - ny);
        let over = (end + out * CLEAR * k - (fx + (nx - fx) * part)) * out;
        if over <= 0.0 {
            continue;
        }
        let turns = (over / part).min(((fx - nx) * out - LEAST_LEAN * h).max(0.0));
        let rest = (over - turns * part).clamp(0.0, PAD - RIM);
        slab[near][0] += out * (turns + rest);
        slab[far][0] += out * rest;
    }
    slab
}

/// What [`rests`] draws, and the leaned box that takes the pointer: the smallest that holds the slab and its rim.
#[cfg(any(test, feature = "harness"))]
pub fn idle(key: &str, w: f32, h: f32) -> (Vec<[f32; 2]>, Leaned) {
    let slab = rests(key, w, h);
    let hit = cover(&inflate(&slab, RIM));
    (slab, hit)
}

/// How much a button swells under the pointer.
pub(super) const SWELL: f32 = 0.064;

/// The slab's rim, out from its face.
pub(super) const RIM: f32 = 2.0;

/// The button's slot ([`kit::blocks::Button`]): the slab, or for a quiet button its letters.
pub fn slab(pal: Palette, ui: &Ui, b: &ButtonData, wiring: &ButtonWiring) -> El {
    if let Some(open) = b.opens {
        return super::dropdown::draw(pal, ui, b, wiring, open);
    }
    if let Some(picture) = b.picture {
        return super::chip::draw(pal, ui, b, wiring, picture);
    }
    if let Some(glyph) = b.icon {
        return super::icon_button::draw(pal, ui, b, wiring, glyph);
    }
    let kept = Kept::of(b);
    if b.size == Size::Inline {
        return el().child(sprung(ui, b.key, el(), move |s| inline(pal, s, &kept.data())));
    }
    let (w, h, k, _) = measure(b);
    if let Emphasis::Quiet { .. } = b.emphasis {
        let drawn = sprung(ui, b.key, el().size(w, h), move |s| quiet(pal, s, &kept.data()));
        return wiring.attach(el().size(w, h).child(drawn));
    }
    let tiny = b.size == Size::Tiny;
    let hit = if tiny { cover(&inflate(&plate(w, h, k), RIM_SMALL)) } else { cover(&inflate(&slab_of(b), RIM)) };
    let part = wired(ui, b, wiring, [hit, hit], [w, h], move |s, b, a, seed| face(pal, s.ui, b, a, seed));
    // A plate keeps a little more of the words before it off what it draws past itself, and its copies reach on into the
    // gap its neighbours keep.
    let (before, side_room) = if tiny { (ui.spacing().s1, 0.0) } else { (0.0, PAD) };
    let part = part.pin(Some(before + side_room + hit.x), Some(PAD + hit.y), None, None);
    let button = el().size(before + w + 2.0 * side_room, h + 2.0 * PAD).child(part);
    // A tiny one follows words, which change at once: gliding after them it would cross them.
    if tiny { button.instant_changes() } else { button }
}

/// The slab of a button that isn't quiet, with its letters, in its box, before the pose.
fn face(pal: Palette, ui: &Ui, b: &ButtonData, amounts: Amounts, seed: u32) -> El {
    let (w, h, k, hint) = measure(b);
    let (tiny, emphasis) = (b.size == Size::Tiny, b.emphasis);
    let Amounts { hov, prs, dis, foc, .. } = amounts;
    let trashes = emphasis == Emphasis::Destructive;
    // The press's side of the slab.
    let wiped_as = pressed_as(ui, b, prs);
    let to_paper = wiped_as == Emphasis::Destructive;

    let slab = if tiny { plate(w, h, k) } else { slab_of(b) };
    // How far its rim reaches out, and how far off its shadow and the focus's copy lie.
    let (rim, drop) = if tiny { (RIM_SMALL, 4.0 * k) } else { (RIM, 4.0) };
    let e = hov.max(0.0);
    let living = {
        let slab = slab.clone();
        let ends = (!tiny).then(|| label_ends(b));
        move |t: f32| {
            let face = living_face(&slab, [w, h], k, amounts, t, seed);
            if let Some(ends) = ends { clear_of(face, ends, h, k) } else { face }
        }
    };
    let (outline, colors) = (living.clone(), copy_colors(pal, emphasis, if to_paper { prs } else { 0.0 }, pal.primary));
    let back = drifting_layer(ui, amounts, w, h, move |t| copies(&outline(t), k, amounts, t, colors));
    // Behind the slab, over the copies: the focus's cyan copy, and the shadow fading.
    let focus_copy = foc.clamp(0.0, 1.0) * (1.0 - e.clamp(0.0, 1.0));
    let mut behind = Shape::new();
    if focus_copy > 0.001 {
        behind = behind.fill(moved(&slab, drop, drop), pal.cyan.alpha(focus_copy));
    }
    // Off, the shadow stays, greyed with the slab.
    let shadow = (1.0 - e.clamp(0.0, 1.0)) * (1.0 - focus_copy);
    if !trashes {
        behind = behind.fill(moved(&slab, drop, drop), pal.black.mix(pal.grey(pal.black), dis).alpha(shadow));
    }

    // The face, in its rest colors, the red coming in as the wipe from the right; off, both
    // sides grey out.
    let off = move |c: Color| c.mix(pal.grey(c), dis);
    let (rest_fill, rest_edge, ink) = resting(pal, b);
    let (press_fill, press_edge, pressed_ink) = press_colors(pal, wiped_as);
    let fill = off(rest_fill);
    let edge = off(if trashes { rest_edge } else { rest_edge.mix(pal.black, prs) });
    // Where the wipe crosses the box, over a rim. At rest and whole it's at the box's ends, however the rim drifts.
    let cut = move |rim: &[[f32; 2]]| wipe(rim, w, prs).0.clamp(0.0, w);
    let labels_cut = cut(&inflate(&living(drift(ui, amounts)), rim));
    let face = drifting_layer(ui, amounts, w, h, move |t| {
        let pts = living(t);
        let rim = inflate(&pts, rim);
        let mut face = wiped(&rim, &pts, [w, h], prs, [fill, edge], [off(press_fill), off(press_edge)]);
        if trashes || to_paper {
            // Over all of the box, so its lines run a little past the slab's loose corners.
            let cut = cut(&rim);
            let sides = [(0.0, cut), (cut, w)].into_iter().zip(pal.destructive_hatch).zip([trashes, to_paper]);
            for ((from, to), color) in sides.filter(|(_, hatched)| *hatched).map(|(side, _)| side) {
                for line in hatch([from, to], w, h, k) {
                    face = face.fill(line, off(color));
                }
            }
        }
        face
    });
    // Off, the strike goes through the slab on the slant, over the letters and past the
    // slab's ends.
    let mut strike = Shape::new();
    if dis > 0.001 {
        let at = |x: f32| h * 0.70 + (h * 0.36 - h * 0.70) * (x + 4.0 * k) / (w + 8.0 * k);
        strike = strike.line([-4.0 * k, at(-4.0 * k)], [w + 4.0 * k, at(w + 4.0 * k)], 3.6 * k, LineCap::Butt, pal.off_strike.alpha(dis));
    }
    // Both labels are always there, each clipped to its side of the wipe: a label changing color
    // would pass through red on red ([ADR 0010]). Off, both grey out.
    let (press_ink, press_ground) = (pressed_ink, if to_paper { pal.paper } else { pal.primary });
    // The hint's chips: the primary, black on the wipe's (a destructive slab's are red, as it is); off, they grey out too.
    let keys = |(chip, ink): (Color, Color)| Keys { chip: off(chip), ink: off(ink) };
    let chips = if trashes { (pal.wrong, pal.white) } else { (pal.primary, pal.bright_on_primary) };
    let [rest, pressed] = [(chips, ink, rest_fill), ((pal.black, pal.white), press_ink, press_ground)].map(|(chip, ink, ground)| {
        if tiny {
            let label = text(b.label.to_owned()).key("label").font(figure()).color(off(ink));
            // It leans with the plate at rest, and stands up as the hover straightens it.
            return onward(ui, b, label, off(ink), k).rotate(LEAN * (1.0 - e.min(1.0)));
        }
        let label = lettered(b.label, hint.map(|(h, _)| (h, keys(chip))), off(ink), off(ground), k);
        onward(ui, b, label, off(ink), k)
    });
    let side = |x: f32, width: f32, label: El| {
        el().pin(Some(x), Some(0.0), None, None)
            .size(width, h)
            .clip_rounded(0.0)
            .child(el().size(w, h).pin(Some(-x), Some(0.0), None, None).center().child(label))
    };
    // The labels change sides there too: while it's on its way they're drawn each frame.
    let cut = labels_cut;
    let labels = el()
        .size(w, h)
        .pin(Some(0.0), Some(0.0), None, None)
        .child(side(0.0, cut, rest))
        .child(side(cut, w - cut, pressed))
        .instant_changes()
        .inert();

    el().size(w, h)
        .child(back)
        .child(layer(behind, w, h))
        .child(el().size(w, h).pin(Some(0.0), Some(0.0), None, None).child(face).child(kept(ui, labels)).child(layer(strike, w, h)))
}

/// A button's letters, kept as one picture where only the button itself cuts them. Rune draws each turned letter in a pass
/// of its own: kept, they cost none until they change. But where the button is turned, a picture kept while a wipe or a
/// list's edge cuts it stays cut when more of it shows, letters missing (#1864). So what's kept has the wipe's cut in it,
/// and only on the window itself, where no list scrolls.
fn kept(ui: &Ui, letters: El) -> El {
    if ui.ground() == Ground::Main { letters.cache() } else { letters }
}

/// A button's data, kept to draw it from again without the view ([`sprung`]).
pub(super) struct Kept {
    key: String,
    label: String,
    /// The shortcut after its label.
    keys: Option<String>,
    /// The label it has when it asks, or when it doesn't.
    other: Option<(bool, String)>,
    picture: Option<HalfPicture>,
    /// The rest of it, with none of these.
    rest: ButtonData<'static>,
}

impl Kept {
    pub(super) fn of(b: &ButtonData) -> Kept {
        let (keys, after) = match b.after {
            Some(After::Keys(keys)) => (Some(keys.to_owned()), None),
            Some(After::Icon(icon)) => (None, Some(After::Icon(icon))),
            None => (None, None),
        };
        let ButtonData { icon, selected, emphasis, size, fill, flags, opens, .. } = *b;
        Kept {
            key: b.key.to_owned(),
            label: b.label.to_owned(),
            keys,
            other: b.asks.map(|asks| (asks.now, asks.other.to_owned())),
            picture: b.picture.map(|p| {
                let HalfPicture { side, glyph, of, accent, ref pages, ref texts } = *p;
                HalfPicture { side, glyph, of, accent, pages: pages.clone(), texts: texts.clone() }
            }),
            rest: ButtonData { key: "", label: "", icon, picture: None, selected, emphasis, size, fill, after, flags, opens, asks: None },
        }
    }

    pub(super) fn data(&self) -> ButtonData<'_> {
        ButtonData {
            key: &self.key,
            label: &self.label,
            picture: self.picture.as_ref(),
            after: self.keys.as_deref().map(After::Keys).or(self.rest.after),
            asks: self.other.as_ref().map(|(now, other)| AsksFirst { now: *now, other }),
            ..self.rest
        }
    }
}

/// A tiny button ([`Size::Tiny`]) is a plate: a small button's slab, its face [`PLATE`] high and leaning at rest by
/// [`LEAN`], its label in the heavy slanted figures.
const PLATE: f32 = 16.0;
const LEAN: f32 = -0.05;
/// The room of an icon after a label: of the narrow ›, and of any other; its drawing's size and the gap before it, in
/// a small button or a tiny one.
const INTO: [f32; 2] = [7.0, 13.0];
const INTO_GAP: f32 = 3.5;

fn room_of(icon: Icon) -> f32 {
    if icon == Icon::Into { INTO[0] } else { INTO[1] }
}

fn figure() -> TextStyle {
    figures(12.5).lh(PLATE)
}

/// The plate's idle shape in its `w` × `h` box.
fn plate(w: f32, h: f32, k: f32) -> Vec<[f32; 2]> {
    let face = w - 7.5 * k;
    let card = [[0.4, 0.6], [face + 0.4, 0.0], [face - 0.4, PLATE - 0.4], [-0.2, PLATE + 0.4]];
    moved(&turned(&card, LEAN, face / 2.0, PLATE / 2.0), 3.75 * k, (h - PLATE) / 2.0)
}

/// `label` with the icon that stands after it ([`After::Icon`]) in `ink`, where there's one.
fn onward(ui: &Ui, b: &ButtonData, label: El, ink: Color, k: f32) -> El {
    let Some(After::Icon(glyph)) = b.after else {
        return label;
    };
    let s = k / 0.8;
    let [w, size] = [room_of(glyph), INTO[1]].map(|side| side * s);
    let drawn = icon(ui.icon(glyph), size).color(ink).absolute((w - size) / 2.0, 0.0);
    let label = (!b.label.is_empty()).then_some(label);
    row().gap(INTO_GAP * s).center_y().children(label).child(el().key("after").size(w, size).child(drawn))
}

/// The face's corners at the hover's time `t`: `slab`'s, or, as the hover comes in, the living slab's, 4 points in from
/// the `w` × `h` box at the sides and 3 at the top and bottom, its corners drifting at most 2 points
/// so its edges stay clear of what's on it. Drawn by [`drifting`].
pub(super) fn living_face(slab: &[[f32; 2]], [w, h]: [f32; 2], k: f32, a: Amounts, t: f32, seed: u32) -> Vec<[f32; 2]> {
    let e = a.hov.max(0.0);
    if e <= 0.001 {
        return slab.to_vec();
    }
    let tight = moved(&living(w - 8.0 * k, h - 6.0 * k, 2.0 * k, t, seed), 4.0 * k, 3.0 * k);
    let m = e.min(1.0);
    slab.iter().zip(tight).map(|(a, b)| [a[0] + (b[0] - a[0]) * m, a[1] + (b[1] - a[1]) * m]).collect()
}

/// The two copies that drift out from behind the face `pts` as the hover comes in, each on its
/// own wave, at the hover's time `t`.
pub(super) fn copies(pts: &[[f32; 2]], k: f32, a: Amounts, t: f32, (far, near): (Color, Color)) -> Shape {
    let e = a.hov.max(0.0);
    if e <= 0.001 {
        return Shape::new();
    }
    let d = |n: u32| e * k * (3.0 + 3.0 * (0.5 + 0.5 * (t * (2.0 + n as f32) + n as f32).sin()));
    Shape::new().fill(moved(pts, -d(1), -d(2) * 0.7), far).fill(moved(pts, d(3), d(4) * 0.7), near)
}

/// The two copies' colors: the cyan one (pressed, a destructive slab is paper, so its paper copy
/// goes red), then `near`, which is red too where it would be a destructive slab's primary one.
pub(super) fn copy_colors(pal: Palette, emphasis: Emphasis, prs: f32, near: Color) -> (Color, Color) {
    let near = if emphasis == Emphasis::Destructive && near == pal.primary { pal.wrong } else { near };
    (if emphasis == Emphasis::Destructive { pal.paper.mix(pal.destructive, prs) } else { pal.cyan }, near)
}

/// `b`'s face, rim and letters at rest: its kind's, but a tiny secondary one is white with black.
pub(super) fn resting(pal: Palette, b: &ButtonData) -> (Color, Color, Color) {
    match b.emphasis {
        Emphasis::Secondary if b.size == Size::Tiny => (pal.paper, pal.black, pal.black),
        emphasis => rest_colors(pal, emphasis),
    }
}

/// A slab's face, rim and letters at rest.
pub(super) fn rest_colors(pal: Palette, emphasis: Emphasis) -> (Color, Color, Color) {
    match emphasis {
        Emphasis::Primary => (pal.paper, pal.black, pal.primary_on_paper),
        Emphasis::Destructive => (pal.destructive, pal.destructive, pal.ink_on(pal.destructive)),
        Emphasis::Secondary | Emphasis::Quiet { .. } => (pal.black, pal.paper, pal.paper),
        Emphasis::Warning => (pal.yellow, pal.black, pal.black),
        Emphasis::Error => (pal.paper, pal.black, pal.error_on_paper),
    }
}

/// The face, rim and letters the press's wipe brings.
pub(super) fn press_colors(pal: Palette, emphasis: Emphasis) -> (Color, Color, Color) {
    if emphasis == Emphasis::Destructive { (pal.paper, pal.paper, pal.destructive) } else { (pal.primary, pal.black, pal.on_primary) }
}

/// The face `pts` over its `rim`, the press's colors wiped in over both from the right as far as
/// `prs`.
pub(super) fn wiped(
    rim: &[[f32; 2]],
    pts: &[[f32; 2]],
    [w, h]: [f32; 2],
    prs: f32,
    [fill, edge]: [Color; 2],
    [press_fill, press_edge]: [Color; 2],
) -> Shape {
    let mut face = Shape::new().fill(rim.to_vec(), edge).fill(pts.to_vec(), fill);
    if prs > 0.001 {
        let (x, to) = wipe(rim, w, prs);
        let pressed = vec![[x, -5.0], [to + 1.0, -5.0], [to + 1.0, h + 5.0], [x, h + 5.0]];
        for (clip, color) in [(rim, press_edge), (pts, press_fill)] {
            let part = clip_convex(&pressed, clip);
            if part.len() >= 3 {
                face = face.fill(part, color);
            }
        }
    }
    face
}

/// The button's part, leaned to `hit` (in the `w` × `h` slab's box), posed and wired, with what
/// `picture` draws in that box from its amounts and seed on it ([`sprung`]); the caller pins it where `hit` is.
/// `past`, posed, takes the pointer too: where it's more than `hit`, only while the hover shows.
///
/// What takes the pointer is the leaned box that holds the slab's idle shape and its rim, and that
/// box as the hover poses it, swollen and tilted, never shrunk by the press: the area under a pointer
/// that was in it never goes (ADR 0016). Nothing drawn takes it: the copies, the shadow, the letters.
/// Rune hit-tests a leaned box, not a drawn quad, so the box holds all of it: a click on any part of
/// the slab lands, a little past its looser corners too.
pub(super) fn wired(
    ui: &Ui,
    b: &ButtonData,
    wiring: &ButtonWiring,
    areas: [Leaned; 2],
    size: [f32; 2],
    picture: impl Fn(&Springs, &ButtonData, Amounts, u32) -> El + 'static,
) -> El {
    posed(ui, b, wiring, areas, size, SWELL, move |s, b, a, seed| (picture(s, b, a, seed), SWELL))
}

/// [`wired`], swelling by `swell` as the hover comes in; on the way there, by what `picture` says too.
pub(super) fn posed(
    ui: &Ui,
    b: &ButtonData,
    wiring: &ButtonWiring,
    [hit, past]: [Leaned; 2],
    [w, h]: [f32; 2],
    swell: f32,
    picture: impl Fn(&Springs, &ButtonData, Amounts, u32) -> (El, f32) + 'static,
) -> El {
    let kept = Kept::of(b);
    // What takes the pointer past the idle shape goes where the hover puts it at once: nothing of it shows.
    let (landed, seed) = amounts_by(ui, b, |_, to, _| to);
    let past = if landed.hov > 0.0 { past } else { hit };
    let (scale, turn) = landed.pose(swell, seed);
    let past_box = el().size(past.w, past.h).slant(past.angle).pin(Some(PAD + past.x), Some(PAD + past.y), None, None);
    let frame = || el().size(w + 2.0 * PAD, h + 2.0 * PAD).pin(Some(-PAD), Some(-PAD), None, None);
    // The drawn pose eases on the sketch's kick, over the amounts' own springs, and is drawn as
    // one matrix: the slab and its letters turn and scale as one picture. Under Rune's `scale`,
    // text set at a scale other than 1 lands on whole pixels as the scale comes to rest, each
    // letter its own way, and leaves them as it moves off: the letters hopped half a pixel as a
    // hover or a press settled, and as the next began. It isn't snapped to whole pixels either:
    // Phantom moves it every frame, and a snap landing as a spring settles shows as the same hop
    // (Rune: `El::pixel_snap`). At rest the matrix is the identity, and Rune draws it as it is.
    let drawn = sprung(ui, b.key, frame(), move |s| {
        let b = &kept.data();
        let (amounts, seed) = amounts(s, b);
        let (picture, swell) = picture(s, b, amounts, seed);
        // Pressed, it's shrunk and tilts less.
        let (mut scale, mut turn) = amounts.pose(swell, seed);
        scale += (0.92 - scale) * amounts.prs;
        turn += (tilt(seed, 0.02, 0.05) - turn) * amounts.prs;
        if !amounts.at_once {
            (scale, turn) = kicked(s, scale, turn);
        }
        el().size(w + 2.0 * PAD, h + 2.0 * PAD)
            .transform_matrix(pose(scale, turn))
            .pixel_snap(false)
            .child(el().size(w, h).pin(Some(PAD), Some(PAD), None, None).child(picture))
    });
    let reach = frame().scale(scale).rotate(turn).instant_changes().child(wiring.reach(past_box));
    // Inside the leaned part, the same box leaned back, so what's in it stands as drawn; in it,
    // the slab's box where it sits.
    let slab_box = el().size(w, h).pin(Some(-hit.x), Some(-hit.y), None, None).child(drawn).child(reach);
    let upright = el().size(hit.w, hit.h).slant(-hit.angle).child(slab_box);
    wiring.attach(el().size(hit.w, hit.h).slant(hit.angle).child(upright))
}

/// `scale` and `turn` eased on the sketch's kick.
pub(super) fn kicked(s: &Springs, scale: f32, turn: f32) -> (f32, f32) {
    let scale = 1.0 + s.spring("pose scale", (scale - 1.0) * FINE, kick()) / FINE;
    (scale, s.spring("pose turn", turn * FINE, kick()) / FINE)
}

/// The matrix of a slab swollen by `scale` and turned by `turn`.
pub(super) fn pose(scale: f32, turn: f32) -> [f32; 6] {
    let (sin, cos) = turn.sin_cos();
    [scale * cos, scale * sin, -scale * sin, scale * cos, 0.0, 0.0]
}

/// The springs of a button's amounts, and the seed of this activation. Under Reduce Motion each amount is where
/// it's going, with no spring.
pub(super) fn amounts(s: &Springs, b: &ButtonData) -> (Amounts, u32) {
    amounts_by(s.ui, b, |name, to, spring| s.spring(name, to, spring))
}

/// [`amounts`], each where `at` has it of what it's called, where it's going and its spring.
pub(super) fn amounts_by(ui: &Ui, b: &ButtonData, at: impl Fn(&'static str, f32, Spring) -> f32) -> (Amounts, u32) {
    let f = b.flags;
    let at_once = ui.reduced_motion();
    // A dropdown whose list is open stays pressed: the pointer is on the list, not on it.
    let open = b.opens == Some(true);
    let active = f.hovered || f.pressed || open;
    let memory = ui.local::<Activations>(b.key);
    let seed = {
        let mut m = memory.borrow_mut();
        if active && !m.active {
            m.count += 1;
        }
        m.active = active;
        activation_seed(b.key, m.count)
    };
    // Off, it's drawn neither hovered nor pressed, as the sketch's disabled look wants.
    let hovering = active && !f.disabled;
    let amount = |name, on: bool, spring| {
        let target = f32::from(u8::from(on));
        if at_once { target } else { at(name, target, spring) }
    };
    let hov = amount("hovered", hovering, if hovering { HOVER_IN } else { HOVER_OUT });
    // A press shows even as it turns the button off: the wipe comes in, then goes as it dims.
    let prs = amount("pressed", f.pressed || open, PRESS).clamp(0.0, 1.0);
    let dis = amount("disabled", f.disabled, DISABLED).clamp(0.0, 1.0);
    let foc = amount("focused", f.focused, FOCUS);
    (Amounts { hov, prs, dis, foc, at_once }, seed)
}

impl Amounts {
    /// How much it's scaled and turned before a press: swollen by `swell` and tilted as the hover comes in, a little
    /// swollen while focused.
    pub(super) fn pose(self, swell: f32, seed: u32) -> (f32, f32) {
        let e = self.hov.max(0.0);
        (1.0 + swell * e + 0.03 * self.foc * (1.0 - e.min(1.0)), tilt(seed, 0.032, 0.088) * e)
    }
}

/// A destructive slab's hatch from `x0` to `x1` of its `w` × `h` box: lines at 45°, 5 apart.
fn hatch([x0, x1]: [f32; 2], w: f32, h: f32, k: f32) -> Vec<Vec<[f32; 2]>> {
    let (pitch, half) = (5.0 * k, 1.2 * k / (2.0 * std::f32::consts::SQRT_2));
    if x1 <= x0 {
        return Vec::new();
    }
    let clip = [[x0, 0.0], [x1, 0.0], [x1, h], [x0, h]];
    (0..)
        .map(|i| -h - pitch + i as f32 * pitch)
        .take_while(|x| *x < w + pitch)
        .map(|x| {
            let (a, b) = ([x - pitch, h + pitch], [x + h + pitch, -pitch]);
            let quad = [[a[0] - half, a[1] - half], [b[0] - half, b[1] - half], [b[0] + half, b[1] + half], [a[0] + half, a[1] + half]];
            clip_convex(&quad, &clip)
        })
        .filter(|line| line.len() >= 3)
        .collect()
}

/// Where the press's wipe stands at `prs`, from the right, and where it ends. It starts and ends
/// past the rim, whose loose corners reach past the `w`-wide box, so no sliver of it is left on the
/// rim as the press's spring settles.
pub(super) fn wipe(rim: &[[f32; 2]], w: f32, prs: f32) -> (f32, f32) {
    let (from, to) = rim.iter().fold((0.0, w), |(lo, hi): (f32, f32), p| (lo.min(p[0]), hi.max(p[0])));
    (to - (to - from) * prs, to)
}

/// A button's springs, each 0–1 but for the hover's overshoot.
#[derive(Clone, Copy)]
pub(super) struct Amounts {
    pub(super) hov: f32,
    pub(super) prs: f32,
    pub(super) dis: f32,
    pub(super) foc: f32,
    /// Nothing moves on its own: no spring, no drifting corner or copy.
    pub(super) at_once: bool,
}

/// A quiet button ([`Emphasis::Quiet`]): only its ransom letters, in the window's ink (muted, for
/// what shouldn't draw the eye). Hovered, they turn red over the list's red zigzag, which thickens
/// while it's pressed. Focused, a cyan tape cut on the slant lies under them, as the slab's focus
/// is its cyan copy. Off, the hover goes, the letters fade to half and a deep red stroke strikes
/// them through on the slant, rising to the right. On the style's red, where red and see-through
/// letters sink in, hover and off take other colors ([`QuietColors::of`]).
fn quiet(pal: Palette, s: &Springs, b: &ButtonData) -> El {
    let (ui, a) = (s.ui, amounts(s, b).0);
    let (w, h, k, hint) = measure(b);
    let e = a.hov.clamp(0.0, 1.0);
    let colors = QuietColors::of(pal, ui, b.emphasis == Emphasis::Quiet { muted: true }, e, a.dis);
    let letters = lettered(b.label, hint.map(|(h, _)| (h, colors.keys)), colors.ink, colors.ground, k);
    let letters = onward(ui, b, letters, colors.ink, k);
    let focus = a.foc.clamp(0.0, 1.0) * (1.0 - e) * (1.0 - a.dis);
    let mut under = Shape::new();
    if focus > 0.001 {
        let (top, foot) = (h - 6.0 * k, h - 1.0 * k);
        let tape = vec![[3.0 * k, top], [w - 1.0 * k, top - 1.0 * k], [w - 3.0 * k, foot], [1.0 * k, foot + 0.5 * k]];
        under = under.fill(tape, pal.cyan.alpha(focus));
    }
    if e > 0.001 {
        under = zigzag(under, w, h, k, (2.0 + a.prs) * k, colors.zigzag.alpha(e));
    }
    let mut over = Shape::new();
    if a.dis > 0.001 {
        over = over.line([2.0 * k, h * 0.62], [w - 2.0 * k, h * 0.42], 2.0 * k, LineCap::Butt, colors.strike.alpha(a.dis));
    }
    el().size(w, h)
        .child(layer(under, w, h))
        .child(kept(ui, el().size(w, h).pin(Some(0.0), Some(0.0), None, None).center().child(letters).instant_changes()))
        .child(layer(over, w, h))
}

/// An inline button ([`Size::Inline`]): its label as it is, with no ransom letters to move the
/// line. Hovered or pressed, the letters take the full ink, never red, over the quiet button's
/// zigzag, which thickens while it's pressed. At rest it's the text alone.
fn inline(pal: Palette, s: &Springs, b: &ButtonData) -> El {
    let (ui, a, muted) = (s.ui, amounts(s, b).0, b.emphasis == Emphasis::Quiet { muted: true });
    let e = a.hov.clamp(0.0, 1.0);
    let colors = QuietColors::of(pal, ui, muted, e, 0.0);
    let font = ui.tokens().ty.text_small;
    let ink = if muted { ui.tokens().c.text_muted } else { ui.tokens().c.text_base };
    let ink = ink.mix(ui.tokens().c.text_base, e);
    let (w, h) = rune::text::measure(b.label, &[], font, None);
    // Its foot below the text's, where the zigzag clears the letters.
    let h = h + 4.0;
    // Always there: what comes and goes has Rune fade the label as a new one, or build the view as it leaves.
    let mut under = Shape::new();
    if e > 0.001 {
        under = zigzag(under, w, h, 0.8, 1.6 + 0.8 * a.prs, colors.zigzag.alpha(e));
    }
    let label = text(b.label.to_owned()).font(font).color(ink);
    el().child(layer(under, w, h)).child(onward(ui, b, label, ink, 0.8))
}

/// A quiet button's colors.
struct QuietColors {
    ink: Color,
    /// The boxed letter's.
    ground: Color,
    zigzag: Color,
    strike: Color,
    keys: Keys,
}

impl QuietColors {
    /// Its colors on `ui`'s ground, hovered by `e` and off by `dis`. On a chosen row, the style's red,
    /// whose ink is light: hovered, the letters turn black, and the zigzag with them; off, they're a
    /// solid pale grey struck through in black; the hint's chips are dark.
    fn of(pal: Palette, ui: &Ui, muted: bool, e: f32, dis: f32) -> QuietColors {
        let c = &ui.tokens().c;
        let base = if muted { c.text_muted } else { c.text_base };
        // The boxed letter: the window's ground in the ink's box, so whichever of the two reads there.
        let ground = if contrast(base, pal.black) > contrast(base, pal.paper) { pal.black } else { pal.paper };
        if ui.ground() == Ground::Chosen {
            let mark = pal.mark_on_primary;
            return QuietColors {
                ink: base.mix(mark, e).mix(pal.off_on_primary, dis),
                ground: ground.mix(pal.against(mark), e).mix(pal.against(pal.off_on_primary), dis),
                zigzag: mark,
                strike: mark,
                keys: Keys {
                    chip: pal.primary.mix(pal.black, e).mix(pal.grey(pal.black), dis),
                    ink: pal.bright_on_primary.mix(pal.white, e).mix(pal.grey(pal.white), dis),
                },
            };
        }
        // The hint's chips stay red as the letters turn red on hover; off, they fade with them.
        let fade = 1.0 - 0.45 * dis;
        let primary = if ground == pal.paper { pal.primary_on_paper } else { pal.primary_on_black };
        QuietColors {
            ink: base.mix(primary, e).mix(base.alpha(0.55), dis),
            ground,
            zigzag: primary,
            strike: pal.off_strike,
            keys: Keys { chip: pal.primary.alpha(fade), ink: pal.bright_on_primary.alpha(fade) },
        }
    }
}

/// The list's red zigzag ([`Zigzag`]) under a `w` × `h` box, in steps about 6 points long, its
/// line `width` thick.
fn zigzag(shape: Shape, w: f32, h: f32, k: f32, width: f32, color: Color) -> Shape {
    Zigzag { x0: 4.0 * k, x1: w - 4.0 * k, y: h - 3.0 * k, pitch: 6.0 * k, amp: 3.5 * k }.draw(shape, width, color)
}

/// A letter of a button's label as it's set ([`set`]).
struct Letter {
    glyph: String,
    font: TextStyle,
    /// In the other color, in a box of the ink.
    boxed: bool,
    turn: f32,
}

/// How far a boxed letter's box goes on past it at each side.
const BOX: f32 = 1.5;

/// `word` as ransom letters, as the sketch sets them: a serif
/// capital, the rest rounded with some letters in other faces, each tilted a little; at least one
/// letter and at most half go lowercase (vowels first), and one letter (never the first) is boxed.
/// The letters are picked from the word in capitals, so a label sets
/// alike whatever its case. `k` scales it.
fn set(word: &str, k: f32) -> Vec<Letter> {
    let upper = word.to_uppercase();
    let seed = key_seed(&upper);
    let chars: Vec<char> = upper.chars().collect();
    let cap = 10.5;
    let after: Vec<usize> = (1..chars.len()).filter(|&i| chars[i].is_alphabetic()).collect();
    let boxed = (!after.is_empty()).then(|| after[seed as usize % after.len()]);
    // Which letters go lowercase: some vowels, by chance, and always at least one.
    let vowel = |i: &usize| "AEIOU".contains(chars[*i]);
    let mut lower: Vec<usize> = after.iter().copied().filter(|i| vowel(i) && noise(seed.wrapping_add(*i as u32 * 13) + 9) > 0.35).collect();
    if lower.is_empty() && !after.is_empty() {
        let vowels: Vec<usize> = after.iter().copied().filter(vowel).collect();
        let pool = if vowels.is_empty() { &after } else { &vowels };
        lower.push(pool[(seed / 7) as usize % pool.len()]);
    }
    lower.truncate((after.len() / 2).max(1));
    let face = |name: &'static str, size: f32, weight: f32| TextStyle::new(size * k, weight).family(Family::Named(name));
    let letter = |(i, ch): (usize, &char)| {
        let n = seed.wrapping_add(i as u32 * 13);
        let (glyph, font) = if i == 0 {
            (ch.to_string(), face(fonts::SERIF, 18.0, 900.0))
        } else if lower.contains(&i) {
            (ch.to_lowercase().collect(), face(fonts::SERIF, 14.5, 900.0))
        } else if noise(n) > 0.6 {
            let (name, weight, ratio) = MIXED[(noise(n + 4) * MIXED.len() as f32) as usize % MIXED.len()];
            (ch.to_string(), face(name, cap / ratio, weight))
        } else {
            (ch.to_string(), face(fonts::ROUNDED, 14.0, 700.0))
        };
        Letter { glyph, font, boxed: Some(i) == boxed, turn: (noise(n + 2) - 0.5) * 0.12 }
    };
    chars.iter().enumerate().map(letter).collect()
}

/// `word` as ransom letters ([`set`]) in `ink` on a face of `ground`, then the hint ([`shortcut`]). `k` scales it.
fn lettered(word: &str, hint: Option<(&str, Keys)>, ink: Color, ground: Color, k: f32) -> El {
    let mut r = row().items_end();
    for (i, Letter { glyph, font, boxed, turn }) in set(word, k).into_iter().enumerate() {
        let t = text(glyph).font(font);
        let letter = if boxed { el().fill(ink).px(BOX * k).child(t.color(ground)) } else { el().child(t.color(ink)) };
        r = r.child(letter.rotate(turn).mb(if i == 0 { -1.0 } else { 0.0 }));
    }
    if let Some((hint, keys)) = hint {
        r = r.child(shortcut(hint, keys, k).ml(HINT_GAP * k).mb(2.0 * k));
    }
    r
}

/// A shortcut hint's colors: its chips and their letters.
#[derive(Clone, Copy)]
struct Keys {
    chip: Color,
    ink: Color,
}

/// How big a hint's letters are, against the ransom letters of a button's label.
const HINT: f32 = 0.75;
/// The gap before a hint.
const HINT_GAP: f32 = 6.0;

/// A shortcut hint as ransom keys, each on its own chip. `k` scales it.
fn shortcut(hint: &str, keys: Keys, k: f32) -> El {
    let mut r = row().items_center().gap(CHIP_GAP * k * HINT);
    for (i, key) in kit::keys_of(hint).into_iter().enumerate() {
        r = r.child(chip(i, key, keys, k));
    }
    r
}

/// A shortcut in a menu, the palette or a tooltip ([`kit::Role::Key`]) is a button's hint this much larger: 75% of the
/// text beside it, as the hint is of the button's letters.
const KEY: f32 = 1.25;
/// How far a chip's edges are from its letter, and from the chip before it.
const CHIP_PAD: f32 = 2.5;
const CHIP_GAP: f32 = 2.0;
/// The narrowest a chip is: a comma's is still seen as a key.
const CHIP_LEAST: f32 = 11.0;

/// The face of the key at place `i` in its row: one of three, in turn. `s` scales it.
fn chip_face(i: usize, s: f32) -> TextStyle {
    const FACES: [(&str, f32, f32); 3] = [(fonts::SERIF, 11.5, 900.0), (fonts::GEOMETRIC, 10.5, 800.0), (fonts::ROUNDED, 11.0, 700.0)];
    let (name, size, weight) = FACES[i % FACES.len()];
    TextStyle::new(size * s, weight).family(Family::Named(name))
}

/// The chip of the key at place `i`, turned a little either way. `k` scales it.
fn chip(i: usize, key: &str, keys: Keys, k: f32) -> El {
    let s = k * HINT;
    let t = text(key.to_owned()).font(chip_face(i, s)).color(keys.ink);
    let turn = if i.is_multiple_of(2) { -0.065 } else { 0.078 };
    el().fill(keys.chip).px(CHIP_PAD * s).min_w(CHIP_LEAST * s).center().child(t).rotate(turn)
}

/// A shortcut's colors on `ui`'s ground: the primary's chips, on its own band black ones, and on grey ones in what's
/// off, whose row dims the letters with its own words.
fn key_colors(pal: Palette, ui: &Ui) -> Keys {
    let (chip, ink) = match ui.ground() {
        Ground::Chosen => (pal.mark_on_primary, pal.against(pal.mark_on_primary)),
        _ => (pal.primary, pal.bright_on_primary),
    };
    Keys { chip: if ui.is_off() { pal.grey(chip) } else { chip }, ink }
}

/// The face of a shortcut's first key, and its ink.
pub(super) fn key_plain(pal: Palette, ui: &Ui) -> Plain {
    Plain { font: chip_face(0, KEY * HINT), ink: key_colors(pal, ui).ink }
}

/// A shortcut, its keys on their chips.
pub(super) fn keys(pal: Palette, ui: &Ui, keys: &str) -> El {
    shortcut(keys, key_colors(pal, ui), KEY)
}

/// How large [`shortcut`] is.
fn shortcut_size(keys: &str, k: f32) -> (f32, f32) {
    let s = k * HINT;
    let chips = kit::keys_of(keys).into_iter().enumerate().map(|(i, key)| rune::text::measure(key, &[], chip_face(i, s), None));
    let (w, h, n) = chips
        .fold((0.0, 0.0, 0.0), |(w, h, n), (cw, ch)| (w + f32::max(cw + 2.0 * CHIP_PAD * s, CHIP_LEAST * s), f32::max(h, ch), n + 1.0));
    (w + CHIP_GAP * s * f32::max(n - 1.0, 0.0), h)
}

/// How large [`keys`] is.
pub(super) fn keys_size(keys: &str) -> (f32, f32) {
    shortcut_size(keys, KEY)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wipe_starts_and_ends_past_every_corner_of_the_rim() {
        for key in ["add", "add-file", "notice-action", "clash-cancel", "folders-move"] {
            for (w, h) in [(57.6, 26.0), (120.0, 26.0), (40.0, 20.8)] {
                let rim = inflate(&idle(key, w, h).0, RIM);
                let left = rim.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min);
                let right = rim.iter().map(|p| p[0]).fold(f32::NEG_INFINITY, f32::max);
                // The spring's tail: what's left of the wipe on the rim is too thin to see.
                assert!(wipe(&rim, w, 0.002).0 > right - 0.5, "{key} {w}: a sliver on the right as it leaves");
                assert!(wipe(&rim, w, 1.0).0 <= left + 1e-3, "{key} {w}: a sliver on the left while held");
            }
        }
    }

    /// Of every button with letters, none touches its slab's slanted sides, at rest and as the hover reshapes it; the slabs
    /// that have room for theirs are the sketch's (#1864).
    #[test]
    fn a_buttons_letters_keep_clear_of_its_sides() {
        let button = |key, label, size| ButtonData {
            key,
            label,
            icon: None,
            picture: None,
            selected: false,
            emphasis: Emphasis::Secondary,
            size,
            fill: false,
            after: None,
            flags: Default::default(),
            opens: None,
            asks: None,
        };
        let mut moved = 0;
        let labels =
            ["Add", "Move", "New Folder…", "Cancel", "Rename…", "Use Existing", "Replace", "Edit…", "Choose…", "Clear", "Actual Size"];
        for (key, label) in
            ["add", "folders-move", "folders-new", "clash-rename", "choose-folder"].into_iter().flat_map(|key| labels.map(|l| (key, l)))
        {
            for size in [Size::Regular, Size::Small] {
                let b = button(key, label, size);
                let ((w, h, k, _), at) = (measure(&b), format!("{label}, keyed {key}, {size:?}"));
                let wide = letters_width(&b, label, None, k);
                let (slab, drawn) = (slab_of(&b), rests(key, w, h));
                moved += usize::from(slab != drawn);
                for (hov, t) in [(0.0, 0.0), (0.5, 0.3), (1.0, 0.0), (1.0, 1.3), (1.1, 2.9)] {
                    let a = Amounts { hov, prs: 0.0, dis: 0.0, foc: 0.0, at_once: false };
                    let p = clear_of(living_face(&slab, [w, h], k, a, t, 7), label_ends(&b), h, k);
                    for y in [LETTERS[0] * h, LETTERS[1] * h] {
                        let side = |(a, b): ([f32; 2], [f32; 2])| a[0] + (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]);
                        let (left, right) = (side((p[0], p[3])), side((p[1], p[2])));
                        assert!((w - wide) / 2.0 >= left + CLEAR * k - 0.01, "{at}, hovered {hov}: {left}");
                        assert!((w + wide) / 2.0 <= right - CLEAR * k + 0.01, "{at}, hovered {hov}: {right}");
                    }
                }
            }
        }
        assert!((20..80).contains(&moved), "some have to, most don't: {moved} of 110");
    }

    #[test]
    fn a_quiet_button_reads_on_the_styles_red() {
        let pal = Palette::default();
        let ui = Ui::of(super::super::built());
        for muted in [false, true] {
            // Elsewhere hovering turns the letters red, as the zigzag is.
            let hovered = QuietColors::of(pal, &ui, muted, 1.0, 0.0);
            assert!(contrast(hovered.ink, pal.primary) < 1.001 && hovered.zigzag == pal.primary, "muted {muted}");
        }
        // Chosen in the window's lists, and in a dialog's.
        for (list, muted) in [Ground::Panel, Ground::Secondary].into_iter().flat_map(|g| [(g, false), (g, true)]) {
            let ui = ui.on(list).on(Ground::Chosen).into_owned();
            for (state, e, dis) in [("hovered", 1.0, 0.0), ("off", 0.0, 1.0)] {
                let q = QuietColors::of(pal, &ui, muted, e, dis);
                let line = if dis > 0.0 { q.strike } else { q.zigzag };
                for (what, color, on) in [
                    ("letters", q.ink, pal.primary),
                    ("boxed letter", q.ground, q.ink),
                    ("zigzag or strike", line, pal.primary),
                    ("hint's chips", q.keys.chip, pal.primary),
                    ("hint's letters", q.keys.ink, q.keys.chip),
                ] {
                    let ratio = contrast(color, on);
                    assert!(color.a == 1.0 && ratio >= 3.0, "{what}, {state}, muted {muted}: {ratio}");
                }
            }
            let [hovered, off] =
                [(1.0, 0.0), (0.0, 1.0)].map(|(e, dis)| contrast(QuietColors::of(pal, &ui, muted, e, dis).ink, pal.primary));
            assert!(off < hovered, "off is the weaker, muted {muted}: {off}, {hovered}");
        }
    }

    use kit::{HalfPicture, Icon, Locals, PictureOf};

    const KINDS: [&str; 12] =
        ["primary", "secondary", "destructive", "warning", "error", "small", "tiny", "after", "icon", "quiet-icon", "picture", "dropdown"];

    struct One {
        ui: Ui,
        locals: Locals,
        kind: &'static str,
    }

    fn one(s: &One, _: &mut rune::Cx<One>) -> El {
        let pal = Palette::default();
        s.locals.begin();
        let ui = s.ui.in_window(&s.locals);
        let button = ui.button("p", if matches!(s.kind, "icon" | "quiet-icon" | "picture") { "" } else { "Replace" });
        let button = match s.kind {
            "primary" => button.primary(),
            "destructive" => button.destructive(),
            "warning" => button.warning(),
            "error" => button.error(),
            "small" => button.small(),
            "tiny" => button.tiny().icon_after(Icon::Into),
            "after" => button.icon_after(Icon::Into),
            "icon" => button.icon(Icon::Close),
            "quiet-icon" => button.icon(Icon::Close).muted(),
            "picture" => button.picture(HalfPicture {
                side: kit::CHIP,
                glyph: Icon::Dark,
                of: PictureOf::Appearance,
                pages: Vec::new(),
                texts: Vec::new(),
                accent: pal.primary,
            }),
            "dropdown" => button.opens(false),
            _ => button,
        };
        el().key("all").w_full().h_full().center().child(button.on_press(|_: &mut One| {}).build())
    }

    /// Hovered, and pressed, every kind of button is painted otherwise on each frame, and the view is built for that alone,
    /// neither for its springs nor for what drifts once they've landed.
    #[test]
    fn a_hovered_button_drifts_without_building_the_view() {
        for kind in KINDS {
            let ui = Ui::of(super::super::built());
            let state = One { ui, locals: Locals::default(), kind };
            let mut rt = rune::Runtime::new(state, one, (200.0, 100.0), rune::Env { system_dark: true, scale: 2.0 });
            rt.poll = Some(|s, now, tx| s.locals.poll(now, tx));
            rt.state.locals.set_focused(true);
            let goes = |rt: &mut rune::Runtime<One>, frames: usize| {
                let built = rt.state.locals.views();
                let mut changed = 0;
                let mut last = Vec::new();
                for _ in 0..frames {
                    rt.frame(1.0 / 60.0);
                    let now = rt.capture_subtree_pixels("all").expect("drawn without a graphics chip").rgba().to_vec();
                    changed += usize::from(now != last);
                    last = now;
                }
                (rt.state.locals.views() - built, changed)
            };
            goes(&mut rt, 30);
            for press in [false, true] {
                if press {
                    rt.pointer_down(100.0, 50.0);
                } else {
                    rt.pointer_move(100.0, 50.0);
                }
                let (views, changed) = goes(&mut rt, 90);
                // A press gives the focus too, told in a view of its own.
                assert!(views <= 2, "{kind}, pressed: {press}: {views} views");
                assert!(changed >= 80, "{kind}, pressed: {press}: painted {changed} times in 90 frames");
                let (views, changed) = goes(&mut rt, 60);
                assert_eq!(views, 0, "{kind}, pressed: {press}");
                assert!(changed >= 55, "{kind}, pressed: {press}: painted {changed} times in 60 frames");
            }
        }
    }
}
