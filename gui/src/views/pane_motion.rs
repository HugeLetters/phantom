//! SKETCH, not for merging: how the details pane comes and goes, picked with `PANE_MOTION`
//! (`today`, `slide`, `instant` or `slap`).

use rune::{El, col};

use crate::ui::{Spring, Ui};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Today,
    Slide,
    Instant,
    Slap,
}

pub fn mode() -> Mode {
    match std::env::var("PANE_MOTION").as_deref() {
        Ok("slide") => Mode::Slide,
        Ok("instant") => Mode::Instant,
        Ok("slap") => Mode::Slap,
        _ => Mode::Today,
    }
}

/// How long a slide takes.
const TAKES: f64 = 0.18;
/// Phantom Thieves' own: it lands a little past its place, leaning, and goes without either.
const SLAP_IN: Spring = Spring { omega: 27.0, zeta: 0.78 };
const SLAP_OUT: Spring = Spring { omega: 34.0, zeta: 1.0 };
const LEAN: f32 = 0.045;

/// How far in the pane is, and it as last drawn, for its way out.
#[derive(Default)]
pub struct Going {
    seen: bool,
    from: f32,
    speed: f32,
    to: f32,
    began: Option<f64>,
    last: Option<(El, f32)>,
}

impl Going {
    /// Where it is `t` seconds after it set off, and how fast it goes: a cubic from where and as fast as it
    /// was, which lands at rest after `TAKES`.
    fn at(&self, t: f64) -> [f32; 2] {
        let s = (t / TAKES).clamp(0.0, 1.0) as f32;
        let (v, d) = (self.speed * TAKES as f32, self.to - self.from);
        let (a, b) = (v - 2.0 * d, 3.0 * d - 2.0 * v);
        [self.from + v * s + b * s * s + a * s * s * s, (v + 2.0 * b * s + 3.0 * a * s * s) / TAKES as f32]
    }
}

/// The pane and the divider, `shown` as one piece with its height, in the room they take of the list now;
/// and whether they're on their way.
pub fn slot(ui: &Ui, shown: Option<(El, f32)>, behind_foot: f32) -> (Option<El>, bool) {
    let going = ui.local::<Going>("pane-motion");
    let mut g = going.borrow_mut();
    let to = if shown.is_some() { 1.0 } else { 0.0 };
    if let Some(shown) = shown {
        g.last = Some(shown);
    }
    let first = !std::mem::replace(&mut g.seen, true);
    let mut lean = 0.0;
    let p = if first || ui.reduced_motion() {
        (g.from, g.to, g.speed, g.began) = (to, to, 0.0, None);
        to
    } else if mode() == Mode::Slap {
        let p = ui.spring("pane-motion", "in", to, if to > 0.5 { SLAP_IN } else { SLAP_OUT });
        lean = LEAN * (1.0 - p).max(0.0);
        p.max(0.0)
    } else {
        if to != g.to {
            let now = ui.clock();
            let [at, speed] = g.began.map_or([g.to, 0.0], |b| g.at(now - b));
            (g.from, g.speed, g.to, g.began) = (at, speed, to, Some(now));
        }
        match g.began {
            Some(began) => {
                let t = ui.clock() - began;
                if t >= TAKES {
                    g.began = None;
                    to
                } else {
                    g.at(t)[0].clamp(0.0, 1.0)
                }
            }
            None => to,
        }
    };
    if to == 0.0 && p < 1e-3 {
        g.last = None;
        return (None, false);
    }
    let Some((piece, height)) = g.last.clone() else { return (None, false) };
    if p == 1.0 {
        return (Some(piece.h(height)), false);
    }
    let m = ui.spacing().margin;
    let seen = (p * height * 2.0).round() / 2.0;
    let piece = piece.h(height);
    let piece = if lean > 0.0 { piece.origin(0.0, 1.0).rotate(lean) } else { piece };
    let piece = if to == 0.0 { piece.inert().a11y_hidden() } else { piece };
    // It goes in under the window's foot, cut there.
    let slot = col().key("pane-slot").self_stretch().mx(-m).px(m).h(seen + behind_foot).mb(-behind_foot).clip_rounded(0.0).child(piece);
    (Some(slot), true)
}
