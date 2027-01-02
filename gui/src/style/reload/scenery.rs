//! What's behind a window: [`dark_hour`] or [`full_moon`], and what the two share.

use std::cell::Cell;
use std::rc::Rc;

use rune::{Color, El, ElementShader, ShaderSpec, ShaderUniforms, Shape, Transition, canvas_with, el};

use super::dark_hour::dark_hour;
use super::full_moon::{Water, full_moon};
use super::palette::{Look, Palette};
use kit::style::Shader;
use kit::{Amount, Shaders, Ui};

/// What's before each scenery's own shaders.
pub(super) const SHADING: &str = include_str!("shading.wgsl");
/// Seconds once through either one's loop. `shading.wgsl` has the same.
pub(super) const LOOP: f64 = 512.0;
/// The shaders of `look`'s scenery.
pub(super) fn shaders(look: Look) -> Vec<&'static Shader> {
    match look {
        Look::DarkHour => vec![&super::dark_hour::SHADER, &super::dark_hour::HELPER],
        Look::FullMoon => vec![&super::full_moon::SHADER, &super::full_moon::HELPER],
    }
}

/// How many points a unit of the scene is in any window with room for it, and how many units wide and high that room is: the
/// moon's, with some round it (`shading.wgsl` has the same).
const GROWN: f32 = 1.5;
const FITS: [f32; 2] = [384.0, 420.0];

/// How many points a unit of the scene is in a window of `size` points: the same in all but those too narrow or too low for the
/// moon.
pub(super) fn unit([w, h]: [f32; 2]) -> f32 {
    GROWN.min(w / FITS[0]).min(h / FITS[1])
}

/// What Rune may keep of a window's pictures, in bytes (`every_window`). It has room for the scenery of any window that fits a
/// MacBook's screen, and only what's kept is taken: a small window's scenery takes what it always did. Rune's own 32 MiB would
/// keep half of a large window's, and shade the rest on every frame that anything moves. Whatever this is, Rune keeps no
/// picture with a side over 4096 pixels, so a window wider than 2048 points has all of its scenery shaded each time.
pub(crate) const PICTURES: u64 = 96 * 1024 * 1024;
/// How many points that is on a screen with two pixels to one, at 8 bytes a pixel, in whole blocks of [`BLOCK`] points.
const KEPT: f32 = (PICTURES / 8 / 4) as f32;
const BLOCK: f32 = 32.0;

/// What the window keyed `key` has under everything in it, as large as it and taking no pointer. `list`: a list lies
/// straight on it, so it's dimmed enough to read on. `water` is how Full Moon's moves.
pub fn scenery(ui: &Ui, key: &str, pal: &Rc<Palette>, list: bool, water: Water) -> El {
    match pal.look {
        Look::DarkHour => dark_hour(ui, key, list, pal),
        Look::FullMoon => full_moon(ui, key, list, pal, water),
    }
}

/// How far through its loop a scenery is that starts at `start`, and stands there while motion is `reduced`; `turned` is how far
/// it has gone since.
fn moment_at(start: f32, reduced: bool, turned: f32) -> f32 {
    if reduced { start } else { (start + turned).fract() }
}

/// While something else in the window moves, the scenery's pictures are at least so far apart, in seconds: Slow water's pace,
/// and every other picture of Dark Hour's. A new picture costs the graphics chip more than all else in its frame, and a frame
/// that has one as a dialog opens comes late.
const APART: f64 = 2.0 / 15.0;
/// It goes on so for this long after the last movement, so that two close together have one pace.
const HOLDS: f64 = 0.3;
/// Views built closer together than this are the steps of something, and not the service's news, which comes twice a second.
const STEPS: f64 = 0.1;

/// When something in the window last moved, where the scenery's loop is, and which picture of it shows since when.
#[derive(Default)]
pub(super) struct Pace {
    moved: Cell<Option<f64>>,
    built: Cell<Option<f64>>,
    at: Cell<Option<f32>>,
    shown: Cell<Option<(f64, f32)>>,
}

impl Pace {
    /// The pace of `ui`'s window.
    pub fn of(ui: &Ui) -> Rc<Pace> {
        ui.local::<Rc<Pace>>("window\u{0}pace").borrow().clone()
    }

    /// Something moves in the frame at `now`, on the window's clock.
    pub fn moves(&self, now: f64) {
        self.moved.set(Some(now));
    }

    /// The view is built at `now`.
    fn built(&self, now: f64) {
        if self.built.replace(Some(now)).is_some_and(|last| last < now && now - last < STEPS) {
            self.moves(now);
        }
    }

    /// The moment of the loop to draw at `now`, when it's at `at`: that, or the one that shows while something moves and it
    /// hasn't for long enough. The loop goes on meanwhile, so what comes next is where it would have been.
    fn picture(&self, at: f32, now: f64) -> f32 {
        /// A frame may come a hair before it's due.
        const EARLY: f64 = 1e-3;
        // Asked again before the next one is due, by a view being built, it's late for the one it's at.
        let due = self.at.replace(Some(at)) != Some(at);
        let moving = self.moved.get().is_some_and(|moved| now - moved < HOLDS);
        if let Some((since, shows)) = self.shown.get()
            && (!due || moving && now - since + EARLY < APART)
        {
            return shows;
        }
        self.shown.set(Some((now, at)));
        at
    }
}

/// [`Ui::turning`] for a scenery that starts at `start` of its loop, and stands there while motion is reduced, its pictures
/// further apart while something else in the window moves. `draw` reads how far through the loop that is ([`Amount::get`]): bound
/// to it, the shaders would run again on every frame that anything moves ([`Amount::live`]).
pub(super) fn turning(ui: &Ui, key: &str, times: [f64; 2], start: f32, draw: impl Fn(&Amount) -> El + 'static) -> El {
    let (pace, reduced) = (Pace::of(ui), ui.reduced_motion());
    pace.built(ui.clocks()[0]);
    ui.turning(key, el(), times, move |at, _| {
        let pace = pace.clone();
        draw(&at.map(move |at, now| moment_at(start, reduced, pace.picture(at, now))))
    })
}

/// How large the window is, in points, as its view was last built.
pub(super) fn size(ui: &Ui) -> [f32; 2] {
    ui.window_size().map_or([960.0, 600.0], Into::into)
}

/// The strips a window `size` points large is shaded in, from its top: where each begins and how high it is, if it isn't the
/// rest. It's one if Rune can keep a picture of it. Of a larger window it would keep none, and shade all of it again on every
/// frame that anything moves: so there's one as high as can be kept, and one more, shaded each time or kept too where a point
/// is one pixel.
fn strips([w, h]: [f32; 2]) -> Vec<(f32, Option<f32>)> {
    let blocks = |points: f32| (points / BLOCK).ceil() * BLOCK;
    if blocks(w) * blocks(h) <= KEPT {
        return vec![(0.0, None)];
    }
    let first = (KEPT / blocks(w) / BLOCK).floor() * BLOCK;
    vec![(0.0, Some(first)), (first, None)]
}

/// What the shader `spec` draws in a window of `size` points, as large as it. `values` is what the shader is given for a strip
/// of it: where that begins, and how high the window is, or 0 and 0 for the whole window. `helper` is the strip's [`helper`], if
/// the shader has one: it's told where the strip begins and how large it is. Where no shader runs there's nothing, and the
/// window's own ground shows. `shaders` is what the window can do with them ([`Ui::shaders`]).
pub(super) fn drawn(
    size: [f32; 2],
    shaders: Shaders,
    spec: &ShaderSpec,
    values: impl Fn([f32; 2]) -> ShaderUniforms,
    helper: impl Fn(f32, [f32; 2]) -> Option<El>,
) -> El {
    let strips = strips(size);
    let whole = strips.len() == 1;
    el().w_full().h_full().children(strips.into_iter().map(|(top, high)| {
        let part = if whole { [0.0; 2] } else { [top, size[1]] };
        let shaded = shaders.on(el().w_full().h_full(), ElementShader::new(spec).uniforms(values(part)));
        let shaded = shaded.children(helper(top, [size[0], high.unwrap_or(size[1] - top)]));
        let side = Some(0.0);
        let strip = match high {
            Some(high) => el().pin(side, Some(top), side, None).h(high),
            None => el().pin(side, Some(top), side, side),
        };
        shaders.keep(strip.instant_changes().child(shaded))
    }))
}

/// Pixels along the side of a square of a scenery's that a helper has one pixel for (`shading.wgsl` has the same).
const COARSE: f32 = 16.0;

/// How many points of a helper have a pixel for each square of `points` of a strip: one more than the strip's share, so that its
/// last square has one however many pixels a point is.
pub(super) fn squares(points: f32) -> f32 {
    (points / COARSE).ceil() + 1.0
}

/// A strip's helper, of `size` points: a small picture that `spec` draws from `values` just before the strip's own shader
/// draws, which finds it under its picture, from its top left corner (`shading.wgsl`). What costs a pixel much to work out,
/// and is in few places or changes slowly from one pixel to the next, is worked out here for a few of them.
pub(super) fn helper(shaders: Shaders, [w, h]: [f32; 2], spec: &ShaderSpec, values: ShaderUniforms) -> El {
    let helper = el().pin(Some(0.0), Some(0.0), None, None).w(w).h(h).instant_changes();
    shaders.on(helper, ElementShader::new(spec).uniforms(values))
}

/// A drawing in `inks`, as large as what it's put in, behind it, taking no pointer: the same element each time the view is built,
/// so its shape is cut again only for another size or other colors. `draw` may depend on nothing else but `key`.
pub(super) fn kept<const N: usize>(ui: &Ui, key: &str, inks: [Color; N], draw: impl Fn([Color; N], f32, f32) -> Shape + 'static) -> El {
    let kept = ui.local::<Option<(Vec<Color>, El)>>(key);
    let mut kept = kept.borrow_mut();
    match &*kept {
        Some((of, drawing)) if of[..] == inks => drawing.clone(),
        _ => kept.insert((inks.to_vec(), behind(canvas_with(move |[w, h], _| draw(inks, w, h))))).1.clone(),
    }
}

/// As good as clear: Rune takes what's at 0 as hidden, doesn't lay it out and gives it no focus.
pub(super) const HIDDEN: f32 = 0.002;
/// As good as opaque, but drawn as one, so a part of it can be erased.
pub(super) const AS_ONE: f32 = 0.9999;

/// `el` as large as its parent at every moment, there and gone at once.
pub(super) fn filling(el: El) -> El {
    el.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).instant_changes().transition(Transition::none())
}

/// `drawing` under what else is in its parent and as large as it, taking no pointer and unheard.
pub(super) fn behind(drawing: El) -> El {
    let all = Some(0.0);
    drawing.pin(all, all, all, all).instant_changes().paint_order(-1).inert().a11y_hidden()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether Rune has room to keep a picture this large, `scale` pixels to a point: it rounds each side up to 64 pixels.
    fn fits(w: f32, h: f32, scale: f32) -> bool {
        let side = |points: f32| (points * scale / 64.0).ceil() * 64.0;
        side(w) * side(h) * 8.0 <= PICTURES as f32
    }

    /// Windows side by side show the same moon.
    #[test]
    fn the_moon_is_as_large_in_every_window_it_fits_in() {
        for size in [[576.0, 630.0], [613.0, 904.0], [809.0, 904.0], [1440.0, 904.0], [2560.0, 1440.0]] {
            assert_eq!(unit(size), GROWN, "{size:?}");
        }
        assert_eq!(unit([480.0, 1200.0]), 480.0 / 384.0, "too narrow");
        assert_eq!(unit([1728.0, 600.0]), 600.0 / 420.0, "too low");
        let [wide, high] = FITS;
        assert!(SHADING.contains(&format!("const GROWN: f32 = {GROWN:.1};")));
        assert!(SHADING.contains(&format!("const FITS: vec2<f32> = vec2<f32>({wide:.1}, {high:.1});")));
        // Its middle and its radius: as much room on its left as on its right.
        assert!(SHADING.contains("const MOON: vec3<f32> = vec3<f32>(-192.0, 146.0, 132.0);"));
        assert_eq!(wide, 2.0 * 192.0);
    }

    #[test]
    fn the_shaders_have_squares_as_large_as_a_helper_is_laid_out_for() {
        assert!(SHADING.contains(&format!("const COARSE: i32 = {COARSE};")));
    }

    /// Without it every frame of a large window shades all of its scenery again: 8 ms of the graphics chip's time, at 1728 by
    /// 1080 points, for a list that scrolls.
    #[test]
    fn rune_keeps_as_much_of_the_scenery_as_it_has_room_for() {
        for (w, h) in [(1440.0, 900.0), (1728.0, 1117.0), (1800.0, 1169.0), (1920.0, 1243.0)] {
            assert_eq!(strips([w, h]), [(0.0, None)], "all of a MacBook's screen, {w} by {h}");
        }
        for (w, h) in
            [(480.0, 300.0), (960.0, 600.0), (960.0, 1067.0), (1440.0, 860.0), (1728.0, 1080.0), (2560.0, 1440.0), (1800.0, 2000.0)]
        {
            let strips = strips([w, h]);
            assert_eq!(strips.len(), if fits(w, h, 2.0) { 1 } else { 2 }, "{w} by {h}");
            let first = strips[0].1.unwrap_or(h);
            assert!(fits(w, first, 2.0) && first <= h, "{w} by {h}: {first}");
            if let [_, (top, rest)] = strips[..] {
                assert_eq!((top, rest), (first, None), "one begins where the other ends");
                assert!(!fits(w, first + BLOCK, 2.0), "{w} by {h}: {first} is all there's room for");
            }
        }
    }
}
