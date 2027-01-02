//! What's behind a window: [`dark_hour`] or [`full_moon`], and what the two share.

use std::cell::Cell;
use std::rc::Rc;

use rune::{Color, El, ElementShader, ShaderSpec, ShaderUniforms, Shape, Transition, canvas_with, el};

use super::dark_hour::dark_hour;
use super::full_moon::{Water, full_moon};
use super::palette::{Look, Palette};
use kit::style::Shader;
use kit::{Shaders, Ui};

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

/// How far through its loop a scenery is that starts at `start` and has `turned` so far since.
fn moment_at(start: f32, turned: f32) -> f32 {
    (start + turned).fract()
}

/// While something else in the window moves, the scenery's pictures are at least so far apart, in seconds: Slow water's pace,
/// and every other picture of Dark Hour's. A new picture costs the graphics chip more than all else in its frame, and a frame
/// that has one as a dialog opens comes late.
const APART: f64 = 2.0 / 15.0;
/// It goes on so for this long after the last movement, so that two close together have one pace.
const HOLDS: f64 = 0.3;
/// Views built closer together than this are the steps of something, and not the service's news, which comes twice a second.
const STEPS: f64 = 0.1;
/// Times this close are one: a frame may come a hair before it's due.
const SAME: f64 = 1e-3;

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

    /// Whether something in the window moves at `now`.
    fn moving(&self, now: f64) -> bool {
        self.moved.get().is_some_and(|moved| now - moved < HOLDS)
    }

    /// Whether the picture that shows gives way at `now` to one that's made while something moves.
    fn spreads(&self, now: f64) -> bool {
        self.moving(now) && self.shown.get().is_none_or(|(since, _)| now - since + SAME >= APART)
    }

    /// The moment of the loop to draw at `now`, when it's at `at`: that, or the one that shows while something moves and it
    /// hasn't for long enough. The loop goes on meanwhile, so what comes next is where it would have been.
    fn picture(&self, at: f32, now: f64) -> f32 {
        // Asked again before the next one is due, by a view being built, it's late for the one it's at.
        let due = self.at.replace(Some(at)) != Some(at);
        if let Some((since, shows)) = self.shown.get()
            && (!due || self.moving(now) && now - since + SAME < APART)
        {
            return shows;
        }
        self.shown.set(Some((now, at)));
        at
    }
}

/// A large window's scenery is shaded in pieces, one above another, and while something else in the window moves a picture of it
/// takes a frame for each: one that shades all of it comes late. Until the last frame a piece is under the one that shows, which
/// hides it. The last piece has no such double, which Rune has no room for: in its frame the whole picture shows. So no two
/// moments of it are ever side by side, and only the picture that's there shows until then.
#[derive(Default)]
struct Pieces {
    /// The moment of the loop that shows; none before the first picture.
    shows: Cell<Option<f32>>,
    /// The one that's being made.
    comes: Cell<Option<Coming>>,
    /// Which of the two pictures Rune keeps of each piece shows, and how large the window was as it was last drawn: in another
    /// all of a picture is shaded at once.
    side: Cell<usize>,
    size: Cell<[f32; 2]>,
}

/// A picture that's being made: its moment of the loop, how many of its pieces are there, and when the last came.
#[derive(Clone, Copy)]
struct Coming {
    at: f32,
    pieces: usize,
    since: f64,
}

/// What to draw of a scenery now: the moment of the loop that shows, which of each piece's pictures that is, and the moment of
/// the picture that's being made, with how many of its pieces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Moments {
    shows: f32,
    side: usize,
    comes: Option<(f32, usize)>,
}

impl Pieces {
    /// What to draw at `now`, when it's the turn of the moment `at`, in a window of `size` points shaded in `of` pieces. `spread`:
    /// a picture begun now takes a frame for each.
    fn step(&self, at: f32, now: f64, size: [f32; 2], of: usize, spread: bool) -> Moments {
        let same = self.size.replace(size) == size;
        let (shows, comes) = match (self.shows.get(), self.comes.get()) {
            (Some(shows), None) if same && spread && of > 1 && shows != at => (shows, Some(Coming { at, pieces: 1, since: now })),
            // Drawn again in the same frame, by a view being built.
            (Some(shows), Some(comes)) if same && now - comes.since < SAME => (shows, Some(comes)),
            (Some(shows), Some(comes)) if same && comes.pieces + 1 < of => {
                (shows, Some(Coming { pieces: comes.pieces + 1, since: now, ..comes }))
            }
            (Some(_), Some(comes)) if same => {
                self.side.set(1 - self.side.get());
                (comes.at, None)
            }
            _ => (at, None),
        };
        self.shows.set(Some(shows));
        self.comes.set(comes);
        Moments { shows, side: self.side.get(), comes: comes.map(|c| (c.at, c.pieces)) }
    }
}

/// [`Ui::turning`] for a scenery that starts at `start` of its loop, and stands there while motion is reduced, its pictures
/// further apart while something else in the window moves, and made in [`Pieces`]. `draw` is given the moments of the loop as
/// numbers: bound to them, the shaders would run again on every frame that anything moves ([`kit::Amount::live`]).
pub(super) fn turning(ui: &Ui, key: &str, times: [f64; 2], start: f32, draw: impl Fn(Moments) -> El + 'static) -> El {
    let (pace, size) = (Pace::of(ui), size(ui));
    pace.built(ui.clocks()[0]);
    if ui.reduced_motion() {
        let still = Moments { shows: start, side: 0, comes: None };
        return ui.turning(key, el(), times, move |_, _| draw(still));
    }
    let (pieces, of) = (ui.local::<Rc<Pieces>>(key).borrow().clone(), strips(size).len());
    let spreads = pace.clone();
    let frames = move |now| if spreads.spreads(now) { of } else { 1 };
    ui.turning_over(key, el(), times, frames, move |at, now| {
        let picture = pace.clone();
        let moment = at.map(move |at, now| moment_at(start, picture.picture(at, now))).get();
        draw(pieces.step(moment, now, size, of, pace.moving(now)))
    })
}

/// How large the window is, in points, as its view was last built.
pub(super) fn size(ui: &Ui) -> [f32; 2] {
    ui.window_size().map_or([960.0, 600.0], Into::into)
}

/// How many points of a window one piece of its scenery is for ([`Pieces`]). A smaller window's is shaded at once: that takes the
/// graphics chip less than a frame's time, even while its clock is low.
const PIECE: f32 = 650_000.0;

/// The strips a window `size` points large is shaded in, from its top: where each begins and how high it is, if it isn't the
/// rest. It's one in a small window. In a larger one Rune keeps two pictures of each but the last ([`Pieces`]), so they're as low
/// as there's room for. Of a window larger than it can keep a picture of, it would keep none, and shade all of it again on
/// every frame that anything moves: so there's one as high as can be kept, and one more, shaded each time or kept too where a
/// point is one pixel.
fn strips([w, h]: [f32; 2]) -> Vec<(f32, Option<f32>)> {
    let blocks = |points: f32| (points / BLOCK).ceil() * BLOCK;
    let keeps = KEPT / blocks(w);
    if blocks(h) > keeps {
        let first = (keeps / BLOCK).floor() * BLOCK;
        return vec![(0.0, Some(first)), (first, None)];
    }
    let most = ((w * h / PIECE).ceil() as usize).max(1);
    // How high each strip is but the last, of so many.
    let high = |of: usize| {
        let room = ((keeps - blocks(h)) / (of - 1) as f32 / BLOCK).floor();
        (h / of as f32 / BLOCK).round().min(room) * BLOCK
    };
    let highest = |of: usize| if of == 1 { h } else { high(of).max(h - high(of) * (of - 1) as f32) };
    let of = (1..=most).min_by(|a, b| highest(*a).total_cmp(&highest(*b))).unwrap_or(1);
    (0..of).map(|n| if of == 1 { (0.0, None) } else { (n as f32 * high(of), (n + 1 < of).then(|| high(of))) }).collect()
}

/// What the shader `spec` draws in a window of `size` points at `moments` of the loop, as large as it. `values` is what the
/// shader is given for a moment and a strip of the window: where that begins, and how high the window is, or 0 and 0 for the
/// whole window. `helper` is the strip's [`helper`]: it's told the moment, where the strip begins and how large it is. Where no
/// shader runs there's nothing, and the window's own ground shows. `shaders` is what the window can do with them
/// ([`Ui::shaders`]).
pub(super) fn drawn(
    size: [f32; 2],
    moments: Moments,
    shaders: Shaders,
    spec: &ShaderSpec,
    values: impl Fn(f32, [f32; 2]) -> ShaderUniforms,
    helper: impl Fn(f32, f32, [f32; 2]) -> El,
) -> El {
    let strips = strips(size);
    let whole = strips.len() == 1;
    // Rune keeps a picture of a strip by its key: whichever of its two is under the other, neither is shaded again.
    let strip = |n: usize, side: usize, at: f32| {
        let (top, high) = strips[n];
        let part = if whole { [0.0; 2] } else { [top, size[1]] };
        let shaded = shaders.on(el().w_full().h_full(), ElementShader::new(spec).uniforms(values(at, part)));
        let shaded = shaded.child(helper(at, top, [size[0], high.unwrap_or(size[1] - top)]));
        let edge = Some(0.0);
        let (strip, side) = match high {
            Some(high) => (el().pin(edge, Some(top), edge, None).h(high), side),
            None => (el().pin(edge, Some(top), edge, edge), 0),
        };
        shaders.keep(strip.instant_changes().child(shaded)).key(format!("{n}-{side}"))
    };
    let (coming, made) = moments.comes.unwrap_or_default();
    el().w_full()
        .h_full()
        .children((0..made).map(|n| strip(n, 1 - moments.side, coming)))
        .children((0..strips.len()).map(|n| strip(n, moments.side, moments.shows)))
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

    /// What Rune takes to keep a picture this large, `scale` pixels to a point: it rounds each side up to 64 pixels.
    fn bytes(w: f32, h: f32, scale: f32) -> f32 {
        let side = |points: f32| (points * scale / 64.0).ceil() * 64.0;
        side(w) * side(h) * 8.0
    }

    /// What shows changes all at once, when the last piece is there.
    #[test]
    fn a_picture_shows_once_all_its_pieces_are_there() {
        let (pieces, size) = (Pieces::default(), [1728.0, 1080.0]);
        let step = |at, now, spread| {
            let m = pieces.step(at, now, size, 3, spread);
            (m.shows, m.side, m.comes)
        };
        assert_eq!(step(0.1, 0.0, true), (0.1, 0, None), "the first at once");
        assert_eq!(step(0.2, 1.0, true), (0.1, 0, Some((0.2, 1))));
        assert_eq!(step(0.2, 1.0 + 1e-9, true), (0.1, 0, Some((0.2, 1))), "the same frame again");
        assert_eq!(step(0.2, 1.016, true), (0.1, 0, Some((0.2, 2))));
        assert_eq!(step(0.2, 1.033, false), (0.2, 1, None), "begun in pieces, it ends so");
        assert_eq!(step(0.2, 1.05, true), (0.2, 1, None), "nothing to do");
        assert_eq!(step(0.3, 2.0, false), (0.3, 1, None), "at once while nothing else moves");
        assert_eq!(step(0.4, 3.0, true), (0.3, 1, Some((0.4, 1))));
        let other = pieces.step(0.5, 3.016, [1440.0, 900.0], 2, true);
        assert_eq!(other, Moments { shows: 0.5, side: 1, comes: None }, "at once in a window of another size");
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
        let many = |w, h| strips([w, h]).len();
        assert_eq!([many(480.0, 300.0), many(960.0, 600.0), many(1728.0, 360.0)], [1; 3], "a small window's at once");
        for (w, h) in [(1280.0, 800.0), (1440.0, 900.0), (1728.0, 1080.0), (1728.0, 1117.0), (1800.0, 1169.0), (1920.0, 1080.0)] {
            let strips = strips([w, h]);
            let (last, twice) = strips.split_last().expect("one at least");
            assert!(!twice.is_empty(), "{w} by {h}: in pieces");
            let mut top = 0.0;
            let mut kept = 0.0;
            for (at, high) in twice {
                let high = high.expect("only the last is the rest");
                assert_eq!((*at, high % BLOCK), (top, 0.0), "one begins where the other ends, a whole pixel whatever a point is");
                kept += 2.0 * bytes(w, high, 2.0);
                top += high;
            }
            assert_eq!(*last, (top, None));
            assert!(kept + bytes(w, h - top, 2.0) <= PICTURES as f32, "{w} by {h}: two pictures of each but the last");
            let highest = twice.iter().filter_map(|s| s.1).fold(h - top, f32::max);
            assert!(highest < 0.62 * h, "{w} by {h}: {highest} at once");
        }
        for (w, h) in [(2560.0, 1440.0), (1800.0, 2000.0)] {
            let [(0.0, Some(first)), (top, None)] = strips([w, h])[..] else { panic!("{w} by {h}: two strips") };
            assert_eq!(top, first, "one begins where the other ends");
            let fits = |high| bytes(w, high, 2.0) <= PICTURES as f32;
            assert!(fits(first) && !fits(first + BLOCK), "{w} by {h}: {first} is all there's room for");
        }
    }
}
