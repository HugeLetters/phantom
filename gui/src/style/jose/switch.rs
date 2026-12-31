//! The shop's switch is its door sign, hung from a nail on two cords: dark and askew it reads OFF, turned over it's lemon, hangs straight
//! and reads ON. It turns as such a sign does, round its upright middle line: it narrows to its edge and widens as its other side, so no
//! word is ever mirrored, goes a little past and comes back, and sways on its cords as it settles.

use std::f32::consts::PI;

use rune::{Color, El, LineCap, Shape, canvas_with, el, row, text};

use kit::wiring::Flags;
use kit::{Spring, Ui};

use super::backdrop::behind;
use super::button::{Amounts, amounts};
use super::fonts::face;
use super::palette::{CREAM, INK, LEMON, LEMON_GLOW, PALE_LEMON, PLATE, SHEEN, TAPE};
use super::shapes::{Outline, ease, halo, moved, rounded, star, turned};
use super::toggle::{posed, set};

/// The turn: a little past its place and back.
const TURN: Spring = Spring { omega: 13.0, zeta: 0.55 };
/// What hangs from the cords lags behind the turn and swings longer: the difference is its sway.
const HANG: Spring = Spring { omega: 10.0, zeta: 0.3 };

/// The sign with its nail and cords. The kit keeps a switch 44 points; what's past that is glow.
const SIGN: [f32; 2] = [46.0, 32.0];
const NAIL: [f32; 2] = [23.0, 3.0];
/// The board: its middle under the sign's top, its width and height.
const BOARD: [f32; 3] = [21.0, 44.0, 18.0];
/// How thick it is, as seen edge on.
const THICK: f32 = 3.4;
/// How far off the eye is: the nearer edge of a turning board is the taller one.
const EYE: f32 = 80.0;
/// How far askew it hangs while off, in radians.
const ASKEW: f32 = 0.15;
pub fn switch(ui: &Ui, key: &str, on: bool, f: Flags) -> El {
    let a = amounts(ui, key, f);
    let turn = set(ui, key, "turn", on, TURN);
    let sign = Sign::at(turn, set(ui, key, "hang", on, HANG));
    let [w, h] = SIGN;
    let content = el().size(w, h).child(behind(canvas_with(move |_, _| sign.drawn(a)))).child(sign.word(key));
    el().size(w, h).radius(5.0).focus_ring(2.0, 2.5, ui.tokens().c.border_focus).child(posed(a, content))
}

/// How the board stands at a moment of its turn.
#[derive(Clone, Copy)]
struct Sign {
    /// How far round: 0 shows OFF flat, 1 shows ON flat.
    turn: f32,
    /// How far askew it hangs, its sway in it.
    tilt: f32,
}

impl Sign {
    fn at(turn: f32, hang: f32) -> Sign {
        let tilt = ASKEW * (1.0 - turn.clamp(0.0, 1.0)) + 0.22 * (hang - turn);
        Sign { turn, tilt }
    }

    /// Whether the lemon side is toward the eye.
    fn lit(self) -> bool {
        self.turn > 0.5
    }

    /// How much of its width shows, and how far it's turned from the eye: 0 flat, 1 edge on.
    fn showing(self) -> (f32, f32) {
        let (sin, cos) = (PI * self.turn).sin_cos();
        (cos.abs(), sin.abs())
    }

    /// The end of the board that's coming forward: its right until it's edge on, then its left.
    fn near(self) -> f32 {
        if (self.turn - 0.5).abs() < 1e-3 || (PI * self.turn).sin() * (PI * self.turn).cos() >= 0.0 { 1.0 } else { -1.0 }
    }

    /// Where a point of the face, `x` right and `y` down of the board's middle, is seen.
    fn seen(self, [x, y]: [f32; 2]) -> [f32; 2] {
        let (wide, away) = self.showing();
        let grown = EYE / (EYE - x * self.near() * away);
        [NAIL[0] + x * wide * grown, BOARD[0] + y * grown]
    }

    fn place(self, points: &[[f32; 2]]) -> Outline {
        let flat: Outline = points.iter().map(|p| self.seen(*p)).collect();
        turned(&flat, self.tilt, NAIL)
    }

    fn drawn(self, a: Amounts) -> Shape {
        let [_, w, h] = BOARD;
        let (half, tall) = (w / 2.0, h / 2.0);
        let (wide, away) = self.showing();
        let k = self.turn.clamp(0.0, 1.0);
        let lit = self.lit();
        let pale = Color::srgb(PALE_LEMON);
        let face = self.place(&moved(&rounded(w, h, 2.5), -half, -tall));
        // The cords go to where they're tied, and cross over as it turns.
        let cords = self.place(&[[-half + 6.0, -tall + 1.0], [half - 6.0, -tall + 1.0]]);
        let mut shape = cords.iter().fold(Shape::new(), |shape, at| shape.line(NAIL, *at, 1.1, LineCap::Round, pale.alpha(0.9)));
        shape = halo(shape, &face, 6.0, Color::srgb(LEMON_GLOW), 0.5 * k + 0.4 * a.over.min(1.0));
        // Its thickness, at the end that's coming forward.
        let (near, out) = (self.near() * half, self.near() * THICK * away);
        let ends = self.place(&[[near, -tall + 0.8], [near, tall - 0.8]]);
        let past = |[x, y]: [f32; 2]| [x + out * self.tilt.cos(), y + out * self.tilt.sin()];
        if away > 0.02 {
            let side = vec![ends[0], past(ends[0]), past(ends[1]), ends[1]];
            let gold = Color::srgb(TAPE).mix(Color::srgb(0xb9a022), 1.0 - away * away);
            shape = shape.fill(side, gold);
        }
        shape = if lit {
            let under = self.place(&moved(&rounded(w, h, 2.0), -half + 1.5, -tall + 2.2));
            // Turning, its face is out of the light.
            let lemon = Color::srgb(LEMON).mix(Color::srgb(0xc9b12a), 0.6 * away);
            shape.fill(under, Color::srgb(TAPE).alpha(wide)).fill(face.clone(), lemon)
        } else {
            let plate = shape.fill(face.clone(), Color::srgb(PLATE));
            plate.stroke_with(face.clone(), true, 1.4, LineCap::Round, pale.alpha(0.8))
        };
        // A sheen runs across it as it turns, and its edge flashes when it's all there is to see.
        let gleam = ease(0.15, 0.75, away) * (1.0 - ease(0.93, 1.0, away));
        if gleam > 0.01 {
            let x = -half + w * (if lit { k - 0.5 } else { k + 0.5 }) * 1.1;
            let at = |x: f32| x.clamp(-half + 1.5, half - 1.5);
            let band =
                self.place(&[[at(x), -tall + 1.0], [at(x + 7.0), -tall + 1.0], [at(x + 2.0), tall - 1.0], [at(x - 5.0), tall - 1.0]]);
            shape = shape.fill(band, Color::srgb(SHEEN).alpha(0.55 * gleam));
        }
        let flash = ease(0.85, 1.0, away);
        if flash > 0.01 {
            let line = [past(ends[0]), past(ends[1])];
            shape = shape.line(line[0], line[1], 1.4, LineCap::Round, Color::WHITE.alpha(flash));
            let middle = [(line[0][0] + line[1][0]) / 2.0, line[0][1] * 0.72 + line[1][1] * 0.28];
            shape = shape.fill(star(middle, 4.5 * flash, 0.3), Color::WHITE.alpha(flash));
        }
        shape.fill(star(NAIL, 3.6, 0.0), Color::srgb(LEMON))
    }

    /// What the switch `key` says, squeezed with its face. Each side's word is an element of its own: a color changing on one eases,
    /// under Reduce Motion too.
    fn word(self, key: &str) -> El {
        let (says, ink) = if self.lit() { ("ON", INK) } else { ("OFF", CREAM) };
        let (wide, _) = self.showing();
        let [w, h] = SIGN;
        let middle = self.place(&[[0.0, 0.0]])[0];
        let (sin, cos) = self.tilt.sin_cos();
        let word = text(says.to_owned()).font(face(13.5)).color(Color::srgb(ink)).opacity(ease(0.1, 0.4, wide));
        let word = word.key(format!("{key}-{says}"));
        let pose = [cos * wide, sin * wide, -sin, cos, middle[0] - w / 2.0, middle[1] - h / 2.0];
        row().size(w, h).center().transform_matrix(pose).child(word).absolute(0.0, 0.0).inert().instant_changes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// It turns round its upright middle: full width flat, none edge on, its height never less than the board's far end's, and its right
    /// side always to the right, so its words are never mirrored, past either end too.
    #[test]
    fn the_sign_turns_sideways_and_is_never_mirrored() {
        for step in -20..=120 {
            let sign = Sign::at(step as f32 / 100.0, step as f32 / 100.0);
            let [left, right] = [sign.seen([-20.0, 0.0]), sign.seen([20.0, 0.0])];
            assert!(right[0] >= left[0] - 1e-3, "mirrored at {step}%");
            assert_eq!(sign.lit(), step > 50);
        }
        let width = |turn: f32| Sign::at(turn, turn).seen([20.0, 0.0])[0] - Sign::at(turn, turn).seen([-20.0, 0.0])[0];
        assert!((width(0.0) - 40.0).abs() < 1e-3 && (width(1.0) - 40.0).abs() < 1e-3 && width(0.5) < 1e-3);
        assert!(Sign::at(0.0, 0.0).tilt == ASKEW && Sign::at(1.0, 1.0).tilt == 0.0);
    }
}
