//! The Phantom Thieves' button ([SPEC: Buttons](../../../../design/persona5/SPEC.md#buttons)): a
//! slab cut on the slant over a black shadow, in ransom letters; the primary one paper with red
//! letters, the rest black with paper ones. It's drawn from amounts that spring toward what the
//! button is doing ([ADR 0010]), kept as its local state:
//! - **hovered:** it swells to 108% and tilts, fresh each activation (a count, so a still repeats),
//!   while cyan and red copies slide out from behind it and the shadow fades;
//! - **pressed:** a red slab wipes in from the right, the letters turning paper on its side of the
//!   wipe, and it shrinks to 92%; let go, the wipe goes back out to the right;
//! - **focused** (the spec has none): a cyan copy held under its lower right, and a slight swell;
//! - **disabled:** the face and rim fade to deep red, the letters dim.
//!
//! The wiring goes on the slab's idle shape, leaned as its cut leans, and reaches the shape the
//! hover gives it ([`Wiring::reach`]): the pointer is taken where the slab is at rest or is now,
//! so a press shrinking it or a tilt can't move the area out from under the pointer, and the
//! copies, the shadow and the letters take none. It turns Rune's ring off: the cyan copy is the
//! focus.
//!
//! The spec's faces are macOS's (Superclarendon, Arial Rounded MT Bold); elsewhere the letters
//! fall back to DejaVu, a stand-in.
//!
//! [ADR 0010]: ../../../../docs/adr/0010-component-state-as-eased-amounts.md
//! [ADR 0016]: ../../../../docs/adr/0016-styles-build-input-blocks.md

use rune::{Color, El, Family, Shape, TextStyle, canvas, el, row, text};

use super::shapes::{activation_seed, clip_convex, cut, inflate, key_seed, moved, noise, tilt};
use crate::ui::{ButtonData, Spring, Ui, Wiring};

/// The springs of the spec's table: hover in with a slight overshoot, hover out, press, disabled.
const HOVER_IN: Spring = Spring { omega: 17.0, zeta: 0.62 };
const HOVER_OUT: Spring = Spring { omega: 16.0, zeta: 1.0 };
const PRESS: Spring = Spring { omega: 24.0, zeta: 1.0 };
const DISABLED: Spring = Spring { omega: 13.0, zeta: 1.0 };
/// Focus comes as the hover does.
const FOCUS: Spring = HOVER_IN;

/// The room around the slab for its copies, its shadow and its swell.
const PAD: f32 = 6.0;

/// The band's height: a hovered button, swollen to 108% and tilted, with its copies, stays
/// clear of the window's top edge. Phantom's is 40.
pub const BAND: f32 = 54.0;

fn hex(s: &str) -> Color {
    rune::color::hex(s).expect("a hex color")
}
fn red() -> Color {
    hex("#e60012")
}
fn deep() -> Color {
    hex("#a8000c")
}
fn black() -> Color {
    hex("#0b0b0b")
}
fn paper() -> Color {
    hex("#f4f2ec")
}
fn cyan() -> Color {
    hex("#3fe0f0")
}

/// What a button keeps between frames, besides its springs: how many times it was activated, and
/// whether it was active last frame.
#[derive(Default)]
struct Activations {
    count: u32,
    active: bool,
}

/// A drawing that takes no pointer, pinned over the `w` × `h` box at its top left.
fn layer(shape: Shape, w: f32, h: f32) -> El {
    canvas(shape).size(w, h).pin(Some(0.0), Some(0.0), None, None).inert()
}

/// The button's slot ([`crate::ui::blocks::Button`]).
pub fn slab(ui: &Ui, b: &ButtonData, wiring: &Wiring) -> El {
    let f = b.flags;
    let k = if b.small { 0.8 } else { 1.0 };
    let h = 26.0 * k;
    let lean = h * 0.34;
    let hint = b.hint.map(|hint| (hint, hint.chars().count() as f32 * 7.0 * k + 6.0));
    let w = (b.label.chars().count() as f32 * 9.2 + 30.0) * k + hint.map_or(0.0, |(_, w)| w);

    let active = f.hovered || f.pressed;
    let memory = ui.local::<Activations>(b.key);
    let seed = {
        let mut m = memory.borrow_mut();
        if active && !m.active {
            m.count += 1;
        }
        m.active = active;
        activation_seed(b.key, m.count)
    };
    let hov = ui.spring(b.key, "hovered", f32::from(u8::from(active)), if active { HOVER_IN } else { HOVER_OUT });
    let prs = ui.spring(b.key, "pressed", f32::from(u8::from(f.pressed)), PRESS).clamp(0.0, 1.0);
    let dis = ui.spring(b.key, "disabled", f32::from(u8::from(f.disabled)), DISABLED).clamp(0.0, 1.0);
    let foc = ui.spring(b.key, "focused", f32::from(u8::from(f.focused)), FOCUS);

    let slab = cut(w, h, lean, 1.5 * k, key_seed(b.key));
    // The pose: swollen and tilted as the hover comes in, a little swollen while focused, shrunk
    // and tilting less while pressed.
    let e = hov.max(0.0);
    let mut scale = 1.0 + 0.08 * e + 0.03 * foc * (1.0 - e.min(1.0));
    let mut turn = tilt(seed, 0.04, 0.11) * e;
    // The pose before the press: the shape that takes the pointer past the idle one.
    let reach_pose = (scale, turn);
    scale += (0.92 - scale) * prs;
    turn += (tilt(seed, 0.02, 0.05) - turn) * prs;

    // Behind the slab: the copies sliding out, the focus's cyan copy, the shadow fading.
    let d = 4.5 * e;
    let focus_copy = foc.clamp(0.0, 1.0) * (1.0 - e.clamp(0.0, 1.0));
    let mut back = Shape::new();
    if focus_copy > 0.001 {
        back = back.fill(moved(&slab, 4.0, 4.0), cyan().alpha(focus_copy));
    }
    if e > 0.001 {
        back = back.fill(moved(&slab, -d, -d * 0.7), cyan()).fill(moved(&slab, d, d * 0.7), red());
    }
    let shadow = (1.0 - e.clamp(0.0, 1.0)) * (1.0 - dis) * (1.0 - focus_copy);
    back = back.fill(moved(&slab, 4.0, 4.0), black().alpha(shadow));

    // The face, in its rest colors, the red coming in as the wipe from the right.
    let (rest_fill, rest_edge) = if b.primary { (paper(), black()) } else { (black(), paper()) };
    let fill = rest_fill.mix(deep(), dis);
    let edge = rest_edge.mix(black(), prs).mix(deep(), dis);
    let mut face = Shape::new().fill(inflate(&slab, 2.0), edge).fill(slab.clone(), fill);
    let wipe_x = w * (1.0 - prs);
    if wipe_x < w {
        let pressed = vec![[wipe_x, -5.0], [w + 5.0, -5.0], [w + 5.0, h + 5.0], [wipe_x, h + 5.0]];
        for (clip, color) in [(inflate(&slab, 2.0), black()), (slab.clone(), red())] {
            let part = clip_convex(&pressed, &clip);
            if part.len() >= 3 {
                face = face.fill(part, color);
            }
        }
    }
    // Both labels are always there, each clipped to its side of the wipe: a label changing color
    // would pass through red on red ([ADR 0010]).
    let (ink, ground) = if b.primary { (red(), paper()) } else { (paper(), black()) };
    let rest = lettered(b.label, hint, ink.mix(hex("#d2505a"), dis), ground.mix(deep(), dis), key_seed(b.label), k);
    let pressed = lettered(b.label, hint, paper(), red(), key_seed(b.label), k);
    let side = |x: f32, width: f32, label: El| {
        el().pin(Some(x), Some(0.0), None, None)
            .size(width, h)
            .clip_rounded(0.0)
            .child(el().size(w, h).pin(Some(-x), Some(0.0), None, None).center().child(label))
    };
    let labels = el()
        .size(w, h)
        .pin(Some(0.0), Some(0.0), None, None)
        .child(side(0.0, wipe_x, rest))
        .child(side(wipe_x, w - wipe_x, pressed))
        .instant_changes()
        .inert();

    // What takes the pointer is the slab's idle shape, leaned as it's cut, and the shape the hover
    // gives it, swollen and tilted, never shrunk by the press: the area under a pointer that was
    // in it never goes (ADR 0016). Nothing drawn takes it: the copies, the shadow, the letters.
    let angle = (lean / h).atan();
    let slab_box = || el().size(w, h).slant(angle).pin(Some(PAD), Some(PAD), None, None);
    let posed = |(scale, turn): (f32, f32)| {
        el().size(w + 2.0 * PAD, h + 2.0 * PAD).pin(Some(-PAD), Some(-PAD), None, None).scale(scale).rotate(turn).instant_changes()
    };
    let drawn = posed((scale, turn))
        .child(layer(back, w, h).pin(Some(PAD), Some(PAD), None, None))
        .child(slab_box().child(layer(face, w, h)).child(labels))
        .inert();
    let reach = posed(reach_pose).child(wiring.reach(slab_box()));
    // Inside the leaned part, the same box leaned back, so what's in it stands as drawn.
    let upright = el().size(w, h).slant(-angle).child(drawn).child(reach);
    let part = wiring.attach(el().size(w, h).slant(angle).child(upright));
    el().size(w + 2.0 * PAD, h + 2.0 * PAD).child(part.pin(Some(PAD), Some(PAD), None, None))
}

/// `word` as ransom letters in `ink` on a face of `ground`: a serif capital, the rest rounded with
/// some letters in other faces, each tilted a little, a vowel or so lowercase and one letter
/// (never the first) boxed; then the hint, plain. `k` scales it.
fn lettered(word: &str, hint: Option<(&str, f32)>, ink: Color, ground: Color, seed: u32, k: f32) -> El {
    let chars: Vec<char> = word.chars().collect();
    let letters: Vec<usize> = (1..chars.len()).filter(|&i| chars[i].is_alphabetic()).collect();
    let boxed = (!letters.is_empty()).then(|| letters[seed as usize % letters.len()]);
    let vowels: Vec<usize> = letters.iter().copied().filter(|&i| "AEIOUaeiou".contains(chars[i])).collect();
    let pool = if vowels.is_empty() { &letters } else { &vowels };
    let lower = (!pool.is_empty()).then(|| pool[(seed / 7) as usize % pool.len()]);
    let face = |name: &'static str, size: f32, weight: f32| TextStyle::new(size * k, weight).family(Family::Named(name));
    let mut r = row().items_end();
    for (i, ch) in chars.iter().enumerate() {
        let n = seed.wrapping_add(i as u32 * 13);
        let (glyph, font) = if i == 0 {
            (ch.to_uppercase().collect::<String>(), face("Superclarendon, DejaVu Serif", 18.0, 900.0))
        } else if Some(i) == lower {
            (ch.to_lowercase().collect(), face("Superclarendon, DejaVu Serif", 14.5, 900.0))
        } else if noise(n) > 0.6 {
            (ch.to_uppercase().collect(), face("Futura, DejaVu Sans", 14.5, 800.0))
        } else {
            (ch.to_uppercase().collect(), face("Arial Rounded MT Bold, DejaVu Sans", 14.0, 700.0))
        };
        let t = text(glyph).font(font);
        let letter = if Some(i) == boxed { el().fill(ink).px(1.5 * k).child(t.color(ground)) } else { el().child(t.color(ink)) };
        r = r.child(letter.rotate((noise(n + 2) - 0.5) * 0.12).mb(if i == 0 { -1.0 } else { 0.0 }));
    }
    if let Some((hint, _)) = hint {
        r = r.child(text(hint).font(TextStyle::new(11.0 * k, 600.0)).color(ink.alpha(0.7)).ml(6.0 * k));
    }
    r
}
