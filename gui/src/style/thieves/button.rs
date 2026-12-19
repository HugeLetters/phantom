//! The Phantom Thieves' button ([SPEC: Buttons](../../../../design/persona5/SPEC.md#buttons)): a
//! slab cut on the slant over a black shadow, in ransom letters; the primary one paper with red
//! letters, the rest black with paper ones. It's drawn from amounts that spring toward what the
//! button is doing ([ADR 0010]), kept as its local state, as the design sketch draws it
//! (`design/persona5/src/phantom_thieves.rs`, the reference where the spec's words fall short):
//! - **hovered:** the face turns into a living slab whose corners drift, cyan and red copies slide
//!   out from behind it, each drifting on its own wave, and the shadow fades; it swells to 108%
//!   and tilts, fresh each activation (a count, so a still repeats);
//! - **pressed:** a red slab wipes in from the right, the letters turning paper on its side of the
//!   wipe, and it shrinks to 92%; let go, the wipe goes back out to the right;
//! - **focused** (the spec has none): a cyan copy held under its lower right, and a slight swell;
//! - **disabled:** the hover goes, the face and rim fade to deep red, a hatch comes in and the
//!   letters dim. A press that turns the button off (Add, taking the link) leaves the red wipe in
//!   as it dims, so the letters never sit on a face passing through pink; it goes out to the
//!   right once the button is on again.
//!
//! The wiring goes on the slab's idle shape, leaned as its cut leans, and reaches the shape the
//! hover gives it ([`Wiring::reach`]): the pointer is taken where the slab is at rest or is now,
//! so a press shrinking it or a tilt can't move the area out from under the pointer, and the
//! copies, the shadow and the letters take none. It turns Rune's ring off: the cyan copy is the
//! focus. The idle slab is a leaned parallelogram, where the sketch cuts a looser quad: Rune
//! hit-tests a leaned box, and the idle shape is the one that takes the pointer ([ADR 0016]).
//!
//! The spec's faces are macOS's (Superclarendon, Arial Rounded MT Bold, Futura and the rest);
//! elsewhere the letters fall back to DejaVu, a stand-in.
//!
//! [ADR 0010]: ../../../../docs/adr/0010-component-state-as-eased-amounts.md
//! [ADR 0016]: ../../../../docs/adr/0016-styles-build-input-blocks.md

use rune::{Color, El, Family, Shape, TextStyle, canvas, el, row, text};

use super::shapes::{activation_seed, clip_convex, cut, hatch, inflate, key_seed, living, moved, noise, tilt};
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

/// What a button keeps between frames, besides its springs: how many times it was activated,
/// whether it was active last frame, and whether a press is keeping its wipe in while it's off.
#[derive(Default)]
struct Activations {
    count: u32,
    active: bool,
    spent: bool,
}

/// A drawing that takes no pointer, pinned over the `w` × `h` box at its top left.
fn layer(shape: Shape, w: f32, h: f32) -> El {
    canvas(shape).size(w, h).pin(Some(0.0), Some(0.0), None, None).inert()
}

/// The sketch's springs on the pose itself, over the amounts': a quick kick with a bounce.
fn kick() -> rune::Spring {
    rune::Spring::new(0.28, 0.45)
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
    let on = !f.disabled;
    let memory = ui.local::<Activations>(b.key);
    let (seed, spent) = {
        let mut m = memory.borrow_mut();
        if active && !m.active {
            m.count += 1;
        }
        m.active = active;
        // A press keeps its wipe in if the button goes off with it; on again, it goes.
        if f.pressed {
            m.spent = true;
        } else if on {
            m.spent = false;
        }
        (activation_seed(b.key, m.count), m.spent)
    };
    // Off, it's drawn neither hovered nor pressed, as the sketch's disabled look wants.
    let hovering = active && on;
    let hov = ui.spring(b.key, "hovered", f32::from(u8::from(hovering)), if hovering { HOVER_IN } else { HOVER_OUT });
    let prs = ui.spring(b.key, "pressed", f32::from(u8::from(f.pressed && on)), PRESS).clamp(0.0, 1.0);
    let wipe = ui.spring(b.key, "wipe", f32::from(u8::from(f.pressed || (f.disabled && spent))), PRESS).clamp(0.0, 1.0);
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

    // Hovered, the face turns into the living slab, 4 points in from the box at the sides and 3
    // at the top and bottom, its corners drifting at most 2 points so its edges stay clear of the
    // letters; the copies drift out from behind it, each on its own wave. Both move with the
    // window's clock, read only while the hover shows, so a button at rest draws no frames.
    let mut face_pts = slab.clone();
    let mut back = Shape::new();
    if e > 0.001 {
        let t = ui.clock() as f32;
        let tight = moved(&living(w - 8.0 * k, h - 6.0 * k, 2.0 * k, t, seed), 4.0 * k, 3.0 * k);
        let m = e.min(1.0);
        face_pts = slab.iter().zip(tight).map(|(a, b)| [a[0] + (b[0] - a[0]) * m, a[1] + (b[1] - a[1]) * m]).collect();
        let d = |n: u32| e * k * (3.0 + 3.0 * (0.5 + 0.5 * (t * (2.0 + n as f32) + n as f32).sin()));
        back = back.fill(moved(&face_pts, -d(1), -d(2) * 0.7), cyan()).fill(moved(&face_pts, d(3), d(4) * 0.7), red());
    }
    // Behind the slab, over the copies: the focus's cyan copy, and the shadow fading.
    let focus_copy = foc.clamp(0.0, 1.0) * (1.0 - e.clamp(0.0, 1.0));
    let mut behind = Shape::new();
    if focus_copy > 0.001 {
        behind = behind.fill(moved(&slab, 4.0, 4.0), cyan().alpha(focus_copy));
    }
    let shadow = (1.0 - e.clamp(0.0, 1.0)) * (1.0 - dis) * (1.0 - focus_copy);
    behind = behind.fill(moved(&slab, 4.0, 4.0), black().alpha(shadow));

    // The face, in its rest colors, the red coming in as the wipe from the right; off, both
    // sides dim to the deep red under a hatch.
    let (rest_fill, rest_edge) = if b.primary { (paper(), black()) } else { (black(), paper()) };
    let fill = rest_fill.mix(deep(), dis);
    let edge = rest_edge.mix(black(), wipe).mix(deep(), dis);
    let rim = inflate(&face_pts, 2.0);
    let mut face = Shape::new().fill(rim.clone(), edge).fill(face_pts.clone(), fill);
    let wipe_x = w * (1.0 - wipe);
    if wipe_x < w {
        let pressed = vec![[wipe_x, -5.0], [w + 5.0, -5.0], [w + 5.0, h + 5.0], [wipe_x, h + 5.0]];
        for (clip, color) in [(&rim, black().mix(deep(), dis)), (&face_pts, red().mix(deep(), dis))] {
            let part = clip_convex(&pressed, clip);
            if part.len() >= 3 {
                face = face.fill(part, color);
            }
        }
    }
    if dis > 0.001 {
        for line in hatch(w, h, 5.0 * k, 1.2 * k, &face_pts) {
            face = face.fill(line, hex("#8a0a12").alpha(dis));
        }
    }
    // Both labels are always there, each clipped to its side of the wipe: a label changing color
    // would pass through red on red ([ADR 0010]). Off, both dim to the same ink.
    let dim = hex("#d2505a");
    let (ink, ground) = if b.primary { (red(), paper()) } else { (paper(), black()) };
    let rest = lettered(b.label, hint, ink.mix(dim, dis), ground.mix(deep(), dis), k);
    let pressed = lettered(b.label, hint, paper().mix(dim, dis), red().mix(deep(), dis), k);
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
    let frame = || el().size(w + 2.0 * PAD, h + 2.0 * PAD).pin(Some(-PAD), Some(-PAD), None, None);
    // The drawn pose eases on the sketch's kick, over the amounts' own springs. It isn't snapped
    // to whole pixels: Phantom moves it every frame, and a snap landing as a spring settles shows
    // as the letters jumping a pixel (Rune: `El::pixel_snap`).
    let drawn = frame()
        .scale(scale)
        .scale_motion(kick())
        .rotate(turn)
        .rotate_motion(kick())
        .pixel_snap(false)
        .child(layer(back, w, h).pin(Some(PAD), Some(PAD), None, None))
        .child(layer(behind, w, h).pin(Some(PAD), Some(PAD), None, None))
        .child(slab_box().child(layer(face, w, h)).child(labels))
        .inert();
    let reach = frame().scale(reach_pose.0).rotate(reach_pose.1).instant_changes().child(wiring.reach(slab_box()));
    // Inside the leaned part, the same box leaned back, so what's in it stands as drawn.
    let upright = el().size(w, h).slant(-angle).child(drawn).child(reach);
    let part = wiring.attach(el().size(w, h).slant(angle).child(upright));
    el().size(w + 2.0 * PAD, h + 2.0 * PAD).child(part.pin(Some(PAD), Some(PAD), None, None))
}

/// Heavy and serif faces mixed, as the pause menu mixes them, each with its cap height: the
/// sketch's set. Elsewhere than macOS each falls back to DejaVu.
const MIXED: [(&str, f32, f32); 6] = [
    ("Futura, DejaVu Sans", 800.0, 0.70),
    ("Superclarendon, DejaVu Serif", 900.0, 0.72),
    ("Arial Rounded MT Bold, DejaVu Sans", 700.0, 0.72),
    ("Times New Roman, DejaVu Serif", 700.0, 0.66),
    ("Arial Black, DejaVu Sans", 900.0, 0.72),
    ("Impact, DejaVu Sans", 400.0, 0.79),
];

/// `word` as ransom letters in `ink` on a face of `ground`, as the sketch sets them: a serif
/// capital, the rest rounded with some letters in other faces, each tilted a little; at least one
/// letter and at most half go lowercase (vowels first), and one letter (never the first) is boxed;
/// then the hint, plain. The letters are picked from the word in capitals, so a label sets alike
/// whatever its case. `k` scales it.
fn lettered(word: &str, hint: Option<(&str, f32)>, ink: Color, ground: Color, k: f32) -> El {
    let upper = word.to_uppercase();
    let seed = key_seed(&upper);
    let chars: Vec<char> = upper.chars().collect();
    let cap = 10.5;
    let after: Vec<usize> = (1..chars.len()).filter(|&i| chars[i].is_alphabetic()).collect();
    let boxed = (!after.is_empty()).then(|| after[seed as usize % after.len()]);
    // Which letters go lowercase: some vowels, by chance, and always at least one.
    let vowel = |i: &usize| "AEIOU".contains(chars[*i]);
    let mut lower: Vec<usize> =
        after.iter().copied().filter(|i| vowel(i) && noise(seed.wrapping_add(*i as u32 * 13) + 9) > 0.35).collect();
    if lower.is_empty() && !after.is_empty() {
        let vowels: Vec<usize> = after.iter().copied().filter(vowel).collect();
        let pool = if vowels.is_empty() { &after } else { &vowels };
        lower.push(pool[(seed / 7) as usize % pool.len()]);
    }
    lower.truncate((after.len() / 2).max(1));
    let face = |name: &'static str, size: f32, weight: f32| TextStyle::new(size * k, weight).family(Family::Named(name));
    let mut r = row().items_end();
    for (i, ch) in chars.iter().enumerate() {
        let n = seed.wrapping_add(i as u32 * 13);
        let (glyph, font) = if i == 0 {
            (ch.to_string(), face("Superclarendon, DejaVu Serif", 18.0, 900.0))
        } else if lower.contains(&i) {
            (ch.to_lowercase().collect(), face("Superclarendon, DejaVu Serif", 14.5, 900.0))
        } else if noise(n) > 0.6 {
            let (name, weight, ratio) = MIXED[(noise(n + 4) * MIXED.len() as f32) as usize % MIXED.len()];
            (ch.to_string(), face(name, cap / ratio, weight))
        } else {
            (ch.to_string(), face("Arial Rounded MT Bold, DejaVu Sans", 14.0, 700.0))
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
