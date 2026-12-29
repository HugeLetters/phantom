//! Every colour of the Phantom Thieves, each named here once: the other files here take theirs from
//! a [`Palette`], and hold no colour of their own (a test sees to it).
//!
//! Seven are the main ones: the primary, black, paper, the dialogs' grey, cyan, pink and yellow. Every other one is a
//! shade of a main one ([`Main::shade`]): the same distance from it in lightness, strength and hue as today's is from
//! today's. So a main colour at its default gives today's shades to the byte, and another takes them all along. The primary
//! is the only one a person can change. What's wrong or takes something away is the default's red whatever it is: a green
//! Delete warns of nothing.
//!
//! A palette is a value: the look is built with one, its blocks hold it, and hand it to all that draws. Two looks with
//! different colours can be alive at once.

use rune::Color;

use kit::style::oklab::{contrast, fits_srgb, oklch};
use kit::style::setting::{Resolved, Rgb, Value, Values};

/// The setting of the primary (#1690).
pub const KEY: &str = "primary";

/// The primary as it comes: the game's red. Also what's wrong or takes something away, whatever the primary.
pub const PRIMARY: u32 = 0xe60012;
const BLACK: u32 = 0x0b0b0b;
const PAPER: u32 = 0xf4f2ec;
const SURFACE: u32 = 0x424242;
const CYAN: u32 = 0x3fe0f0;

/// The contrast heavy letters and marks in the primary keep with what they're on: about what the game's red has on black, which is less.
const MARK: f32 = 4.0;
/// What the ink on a color keeps before it turns from paper to black: the look's own ink is paper, though black may read a little
/// better.
const INK: f32 = 3.2;
/// What a slab keeps with the black it lies on: a chosen row shows, however dark the primary.
const SLAB: f32 = 1.6;
/// How far a slab is from a dialog's grey, in OKLab.
const APART: f32 = 0.08;
/// What letters and marks in the primary get on paper where they'd have less than [`MARK`]: more than it, as a pale color's just
/// dark enough to read looks like what's off.
const DARKENED: f32 = 6.0;
/// What a strike keeps with the black, and the paper greyed, that it crosses.
const STRIKE: f32 = 2.0;

/// A main colour: as it comes, and as it is.
#[derive(Clone, Copy)]
struct Main {
    default: Color,
    now: Color,
}

impl Main {
    fn new(default: u32) -> Main {
        let default = Color::srgb(default);
        Main { default, now: default }
    }

    /// What's to this colour as `today` is to its default: as far of the way to white, or to black, as much
    /// stronger or weaker in proportion, and as far round in hue, in OKLab.
    fn shade(self, today: u32) -> Color {
        let today = Color::srgb(today);
        if self.now == self.default {
            return today;
        }
        let [(l, c, h), (l0, c0, h0), (lt, ct, ht)] = [self.now, self.default, today].map(oklch);
        let (c, h) = (c * ct / c0.max(1e-4), (h + ht - h0).to_radians());
        let l = if lt > l0 { l + (1.0 - l) * (lt - l0) / (1.0 - l0) } else { l * lt / l0 };
        let lab = [l, c * h.cos(), c * h.sin(), 1.0];
        if fits_srgb(self.now) { Color::from_oklab_mapped(lab) } else { Color::from_oklab_unclamped(lab).map_gamut_p3() }
    }
}

/// `c` with its lightness `l`, in OKLab.
fn at_lightness(c: Color, l: f32) -> Color {
    let [_, a, b, alpha] = c.to_oklab();
    let lab = [l, a, b, alpha];
    if fits_srgb(c) { Color::from_oklab_mapped(lab) } else { Color::from_oklab_unclamped(lab).map_gamut_p3() }
}

/// `c` as it is where it keeps `least` contrast with `ground`; else as much lighter on black, or darker on paper, as gives that.
fn reads_on(ground: Color, c: Color, least: f32) -> Color {
    if contrast(c, ground) >= least {
        return c;
    }
    let end = if ground.luminance() < 0.18 { 1.0 } else { 0.0 };
    let (mut short, mut enough) = (c.to_oklab()[0], end);
    for _ in 0..12 {
        let l = (short + enough) / 2.0;
        if contrast(at_lightness(c, l), ground) >= least { enough = l } else { short = l }
    }
    at_lightness(c, enough)
}

/// `c` as a slab: as it is where it shows on `black` and on `surface`; else as much lighter as does.
fn slab(c: Color, black: Color, surface: Color) -> Color {
    let c = reads_on(black, c, SLAB);
    let [[l, a, b, _], [l0, a0, b0, _]] = [c, surface].map(Color::to_oklab);
    if (l - l0).hypot(a - a0).hypot(b - b0) < APART { at_lightness(c, l0 + APART) } else { c }
}

/// `c` as letters or a mark on `paper`.
fn mark_on_paper(paper: Color, c: Color) -> Color {
    if contrast(c, paper) >= MARK { c } else { reads_on(paper, c, DARKENED) }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    // The main ones.
    /// As it's set or, near black, as much lighter as shows on black and on a dialog's grey: the band behind what's chosen, a pressed
    /// button's slab, a shortcut's chip.
    pub primary: Color,
    pub black: Color,
    /// The off-white of the slabs, and of the letters on the primary and on black.
    pub paper: Color,
    /// The slabs of a dialog.
    pub surface: Color,
    pub cyan: Color,
    /// The slab under an upload's speed.
    pub speed_up: Color,
    /// Every warning (the user, 2026-12-28): its words, its star, the notices' count of them, and the star the status
    /// bar's ghost holds up while peers can't connect.
    pub yellow: Color,

    // The primary where it's letters or a mark, not a slab: as it is where it reads, else lighter or darker.
    /// On black, and on a dialog's grey.
    pub primary_on_black: Color,
    pub primary_on_paper: Color,

    // What's on a slab of the primary ([`Palette::ink_on`]).
    /// Letters and signs: paper, or black where paper doesn't read.
    pub on_primary: Color,
    /// The same where they're in white: a row's letters, a shortcut's.
    pub bright_on_primary: Color,
    /// A strike, a zigzag and what's hovered: black, or paper on a primary near black.
    pub mark_on_primary: Color,

    // The primary's shades.
    /// A strike, and what stands out on the primary itself.
    pub primary_deep: Color,
    /// The strike through every part that's off.
    pub off_strike: Color,
    /// The poster behind a window: its wall, and the wall's shadows.
    pub poster: Color,
    pub poster_shade: Color,
    // What's wrong or takes something away: [`PRIMARY`] and its shades, whatever the primary is set to, as a green Delete
    // warns of nothing.
    /// Signs, a failed bar and its number, a refused field's copy and the status bar's lost ghost, on black and on paper.
    pub wrong: Color,
    /// What's wrong, as a text on black or on a settings strip; on a dialog's grey, where that's hard to read; and on
    /// a tooltip's off-white slip, where that's too light and letters in the primary just short of readable.
    pub error: Color,
    pub error_on_surface: Color,
    pub error_on_paper: Color,
    /// A destructive button's slab, and its letters where the slab is paper: pressed.
    pub destructive: Color,
    /// The hatch over that slab, and over its paper while it's pressed.
    pub destructive_hatch: [Color; 2],
    /// Which way the grey of what's off leans ([`Palette::grey`]), in OKLab.
    lean: [f32; 2],

    // Paper's.
    /// A shortcut hint's letters on their chips, the error sign's "!", and the status bar's ghost.
    pub white: Color,
    /// The poster's off-white shard, a step darker than the paper that lies on it.
    pub shard: Color,
    /// The lines of the stars on the poster's black shard, in sRGB bytes: four brightnesses hard to tell apart (the
    /// user, 2026-12-25), so the field doesn't look printed.
    pub star_lines: [[u8; 3]; 4],
    /// The black shard where nothing runs the stars' shader. The tests run none, and see it as the stars' brightest
    /// line: what reads on that reads on the stars.
    pub bare_shard: Color,
    /// A bare icon that's off, on black and grey; on the primary it's `off_on_primary`.
    pub off_icon: Color,
    /// A text that's off (a file not downloaded), and nothing else; and on a dialog's grey.
    pub off_text: Color,
    pub off_text_on_surface: Color,
    /// A paused progress bar's blocks; and in a row that's off, whose track and number's block are `off_text`.
    pub frozen: Color,
    pub off_frozen: Color,
    /// A progress bar's "??", where the number is unknown.
    pub unknown_number: Color,
    /// The quieter text on a dialog, on the black of a popover, and on a tooltip's slip. The rest is paper, and black.
    pub surface_muted: Color,
    pub raised_muted: Color,
    pub slip_muted: Color,
    /// The field's placeholder.
    pub placeholder: Color,
    /// The switch's bar, set off.
    pub switch_bar: Color,
    /// An off switch's words: the big one's ink and rim, and the small one's ink. Solid, so the
    /// ground behind the switch never tints them.
    pub off_words: [Color; 3],
    /// The letters of a text button that's off on the primary, where the off grey is hard to read: the small
    /// off word's.
    pub off_on_primary: Color,
    /// An off switch's wedges and bar rim.
    pub off_switch_rim: Color,
    /// The wipe of an off, ticked checkbox.
    pub off_wipe: Color,

    // The dialogs' grey's.
    /// The line between two rows of a list.
    pub row_line: Color,
    /// The lines over the window behind a dialog.
    pub scrim_lines: Color,

    // Cyan's.
    /// The slab under a download's speed.
    pub speed_down: Color,

    // See-through.
    /// The line between a menu's groups, and the shadow a menu casts, which what's under it shows through.
    pub menu_rule: Color,
    pub menu_shadow: Color,
}

/// The primary `settings` have by hand.
pub fn chosen(settings: &Values) -> Option<Rgb> {
    match settings.get(KEY) {
        Some(Value::Color(rgb)) => rgb,
        _ => None,
    }
}

impl Default for Palette {
    fn default() -> Palette {
        Palette::of(Color::srgb(PRIMARY))
    }
}

impl Palette {
    /// The look's colours with this primary.
    pub fn of(primary: Color) -> Palette {
        let main = Main::new;
        let [primary, black, paper, surface, cyan] =
            [Main { now: primary, ..main(PRIMARY) }, main(BLACK), main(PAPER), main(SURFACE), main(CYAN)];
        let band = slab(primary.now, black.now, surface.now);
        let primary_deep = primary.shade(0xa8000c);
        let on_primary = ink(band, paper.now, black.now);
        let dark_ink = on_primary == black.now;
        let mark_on_primary = if contrast(black.now, band) >= STRIKE { black.now } else { paper.now };
        // The poster stands out from the black it's behind, and its shadows from its wall, however dark the primary.
        let poster = primary.shade(0x8a0009);
        let poster = at_least(poster, WALL);
        let poster_shade = primary.shade(0x720007);
        let poster_shade = at_least(poster_shade, WALL - 0.055);
        let star_lines = [0x33302f, 0x383534, 0x3e3b39, 0x44403f].map(|line| paper.shade(line));
        let off_words = [0x343331, 0x959393, 0xd1cfca].map(|word| paper.shade(word));
        Palette {
            primary: band,
            black: black.now,
            paper: paper.now,
            surface: surface.now,
            cyan: cyan.now,
            speed_up: Color::srgb(0xff5ec4),
            yellow: Color::srgb(0xffd400),

            primary_on_black: reads_on(black.now, primary.now, MARK),
            primary_on_paper: mark_on_paper(paper.now, primary.now),
            on_primary,
            bright_on_primary: if dark_ink { black.now } else { paper.shade(0xffffff) },
            mark_on_primary,

            primary_deep,
            off_strike: reads_on(greyed(paper.now, [0.0; 2]), reads_on(black.now, primary_deep, STRIKE), STRIKE),
            poster,
            poster_shade,
            wrong: Color::srgb(PRIMARY),
            error: Color::srgb(0xff4a55),
            error_on_surface: Color::srgb(0xff9aa0),
            error_on_paper: Color::srgb(0xdc0011),
            destructive: Color::srgb(0xc8000f),
            destructive_hatch: [Color::srgb(0x8a0a12), Color::srgb(0xe3c4bf)],
            lean: lean(primary),

            white: paper.shade(0xffffff),
            shard: paper.shade(0xe4e1da),
            star_lines: star_lines.map(bytes),
            bare_shard: if cfg!(any(test, feature = "harness")) { star_lines[3] } else { black.now },
            off_icon: paper.shade(0xa8a5a0),
            off_text: paper.shade(0x9a9792),
            off_text_on_surface: paper.shade(0xb6b3ae),
            frozen: paper.shade(0x9a9a9a),
            off_frozen: paper.shade(0x646464),
            unknown_number: paper.shade(0x777777),
            surface_muted: paper.shade(0xdedede),
            raised_muted: paper.shade(0xc2c2c2),
            slip_muted: paper.shade(0x555555),
            placeholder: paper.shade(0x555555),
            switch_bar: paper.shade(0xc4c1ba),
            off_words,
            off_on_primary: if dark_ink { paper.shade(0x54524e) } else { off_words[2] },
            off_switch_rim: paper.shade(0x54524e),
            off_wipe: paper.shade(0x77746e),

            row_line: surface.shade(0x333333),
            scrim_lines: surface.shade(0x3c3c3c),

            speed_down: cyan.shade(0x4fe3e3),

            menu_rule: paper.now.alpha(0.3),
            menu_shadow: black.now.alpha(0.7),
        }
    }

    /// The palette `settings` make: the primary's, if it's set.
    pub fn from_settings(settings: &Values) -> Palette {
        chosen(settings).map_or_else(Palette::default, |rgb| Palette::of(rgb.color()))
    }

    /// The palette of a look that came to `resolved`.
    pub fn from_resolved(resolved: &Resolved) -> Palette {
        resolved.color(KEY).map_or_else(Palette::default, |rgb| Palette::of(rgb.color()))
    }

    /// The ink on a slab of `c`: paper, the look's own, or black where paper doesn't read.
    pub fn ink_on(&self, c: Color) -> Color {
        ink(c, self.paper, self.black)
    }

    /// The other of paper and black.
    pub fn against(&self, ink: Color) -> Color {
        if contrast(ink, self.black) > contrast(ink, self.paper) { self.black } else { self.paper }
    }

    /// A color greyed for a part that's off, one grey for every part: its lightness kept but pulled
    /// toward the middle, its hue gone but for a slight lean to the primary, which keeps it from looking the
    /// opposite of it beside the strike.
    pub fn grey(&self, c: Color) -> Color {
        greyed(c, self.lean)
    }
}

/// How light the poster's wall is at least, in OKLab.
const WALL: f32 = 0.32;

fn at_least(c: Color, l: f32) -> Color {
    if c.to_oklab()[0] < l { at_lightness(c, l) } else { c }
}

/// [`Palette::ink_on`].
fn ink(on: Color, paper: Color, black: Color) -> Color {
    let reads = contrast(paper, on);
    if reads >= INK || reads > contrast(black, on) { paper } else { black }
}

/// [`Palette::grey`], leaning by `lean`.
fn greyed(c: Color, [a, b]: [f32; 2]) -> Color {
    let [l, _, _, alpha] = c.to_oklab();
    Color::from_oklab([0.47 + (l - 0.5) * 0.6, a, b, alpha])
}

/// [`Palette::lean`]: as far round from the primary's hue as today's is from red's, and none for a primary with no hue.
fn lean(primary: Main) -> [f32; 2] {
    const RED: [f32; 2] = [0.002, 0.0006];
    if primary.now == primary.default {
        return RED;
    }
    let [(_, c, h), (_, c0, h0)] = [primary.now, primary.default].map(oklch);
    let (sin, cos) = (h - h0).to_radians().sin_cos();
    let k = (c / c0).min(1.0);
    [k * (RED[0] * cos - RED[1] * sin), k * (RED[0] * sin + RED[1] * cos)]
}

fn bytes(c: Color) -> [u8; 3] {
    match Rgb::of(c) {
        Rgb::Srgb(bytes) | Rgb::DisplayP3(bytes) => bytes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kit::style::Style;

    /// WCAG's contrast for a text, which the error's reds keep.
    const TEXT: f32 = 4.5;

    /// With the primary as it comes, every colour is the one it was as a table, to the byte: the main ones, and
    /// their shades.
    #[test]
    fn by_default_every_colour_is_todays() {
        let p = Palette::default();
        let [ink, rim, small] = p.off_words;
        let [hatch, pressed_hatch] = p.destructive_hatch;
        let table = [
            ("primary", p.primary, "#e60012"),
            ("primary_deep", p.primary_deep, "#a8000c"),
            ("black", p.black, "#0b0b0b"),
            ("paper", p.paper, "#f4f2ec"),
            ("poster", p.poster, "#8a0009"),
            ("poster_shade", p.poster_shade, "#720007"),
            ("shard", p.shard, "#e4e1da"),
            ("bare_shard", p.bare_shard, "#44403f"),
            ("cyan", p.cyan, "#3fe0f0"),
            ("speed_down", p.speed_down, "#4fe3e3"),
            ("speed_up", p.speed_up, "#ff5ec4"),
            ("white", p.white, "#ffffff"),
            ("yellow", p.yellow, "#ffd400"),
            ("off_strike", p.off_strike, "#a8000c"),
            ("off_icon", p.off_icon, "#a8a5a0"),
            ("error", p.error, "#ff4a55"),
            ("error_on_surface", p.error_on_surface, "#ff9aa0"),
            ("error_on_paper", p.error_on_paper, "#dc0011"),
            ("off_text", p.off_text, "#9a9792"),
            ("off_text_on_surface", p.off_text_on_surface, "#b6b3ae"),
            ("row_line", p.row_line, "#333333"),
            ("frozen", p.frozen, "#9a9a9a"),
            ("off_frozen", p.off_frozen, "#646464"),
            ("unknown_number", p.unknown_number, "#777777"),
            ("surface", p.surface, "#424242"),
            ("surface_muted", p.surface_muted, "#dedede"),
            ("raised_muted", p.raised_muted, "#c2c2c2"),
            ("slip_muted", p.slip_muted, "#555555"),
            ("scrim_lines", p.scrim_lines, "#3c3c3c"),
            ("destructive", p.destructive, "#c8000f"),
            ("destructive_hatch, at rest", hatch, "#8a0a12"),
            ("destructive_hatch, pressed", pressed_hatch, "#e3c4bf"),
            ("placeholder", p.placeholder, "#555555"),
            ("switch_bar", p.switch_bar, "#c4c1ba"),
            ("off_words, the big ink", ink, "#343331"),
            ("off_words, its rim", rim, "#959393"),
            ("off_words, the small ink", small, "#d1cfca"),
            ("off_on_primary", p.off_on_primary, "#d1cfca"),
            ("off_switch_rim", p.off_switch_rim, "#54524e"),
            ("off_wipe", p.off_wipe, "#77746e"),
        ];
        for (name, color, was) in table {
            assert_eq!(color, rune::color::hex(was).expect("a hex color"), "{name}");
        }
        assert_eq!(p.star_lines, [[0x33, 0x30, 0x2f], [0x38, 0x35, 0x34], [0x3e, 0x3b, 0x39], [0x44, 0x40, 0x3f]]);
        assert_eq!((p.menu_rule, p.menu_shadow), (p.paper.alpha(0.3), p.black.alpha(0.7)));
        let grey = |c: Color| {
            let [l, _, _, a] = c.to_oklab();
            Color::from_oklab([0.47 + (l - 0.5) * 0.6, 0.002, 0.0006, a])
        };
        assert_eq!([p.paper, p.primary, p.black].map(|c| p.grey(c)), [p.paper, p.primary, p.black].map(grey));
    }

    /// The rule itself gives today's bytes, not only the short way it takes at the default: with a primary a hair off
    /// the default, no shade is more than one step from today's.
    #[test]
    fn a_shade_is_worked_out_and_not_only_looked_up() {
        let red = Color::srgb(PRIMARY);
        let near = Main { default: red, now: Color { r: red.r - 1e-6, ..red } };
        for today in [0xa8000c, 0x8a0009, 0x720007, 0xff4a55, 0xff9aa0, 0xdc0011, 0xc8000f, 0x8a0a12, 0xe3c4bf] {
            let [is, was] = [near.shade(today), Color::srgb(today)].map(bytes);
            assert!(is.iter().zip(was).all(|(a, b)| a.abs_diff(b) <= 1), "{today:06x}: {is:?} for {was:?}");
        }
    }

    #[test]
    fn the_off_grey_leans_to_the_primary_and_keeps_its_order_of_lightness() {
        let p = Palette::default();
        for c in [p.paper, p.primary, p.black] {
            let [_, a, b, alpha] = p.grey(c).to_oklab();
            assert!(a > 0.001 && a < 0.004, "{c:?} leans {a} to red: a little, not a hue");
            assert!(b.abs() < 1e-3, "{c:?} leans {b} to yellow or blue");
            assert!((alpha - 1.0).abs() < 1e-3, "{c:?} loses its opacity");
        }
        let [lp, lr, lb] = [p.paper, p.primary, p.black].map(|c| p.grey(c).to_oklab()[0]);
        assert!(lp > lr && lr > lb, "paper {lp}, red {lr}, black {lb}: still light to dark");
        let blue = Palette::of(Color::srgb(0x1e5bd8));
        let [_, _, b, _] = blue.grey(blue.paper).to_oklab();
        assert!(b < -0.001 && b > -0.004, "beside a blue strike it leans {b} to blue");
    }

    /// Primaries of every hue, from near black to near white, strong and weak, the greys, and one past sRGB.
    fn primaries() -> Vec<Color> {
        let hues = (0..12).map(|i| (i as f32 * 30.0).to_radians());
        let of = |h: f32| [0.12, 0.25, 0.4, 0.55, 0.7, 0.85, 0.97].map(|l| [0.05, 0.15, 0.25].map(|c| [l, c * h.cos(), c * h.sin(), 1.0]));
        let greys = (0..=20).map(|i| [i as f32 / 20.0, 0.0, 0.0, 1.0]);
        let named = [0x1e5bd8, 0x0a8f4a, 0x7a2bd6, 0xffd400, 0x202020, 0xffffff, 0x0b1a4a, 0xc01030, PRIMARY].map(Color::srgb);
        let all = hues.flat_map(of).flatten().chain(greys).map(Color::from_oklab_mapped);
        all.chain(named).chain([Color::p3(0.0, 1.0, 0.0), Color::p3(1.0, 0.0, 0.0)]).collect()
    }

    /// A green Delete warns of nothing: what's wrong or takes something away is the game's red whatever the primary.
    #[test]
    fn what_warns_stays_red_whatever_the_primary() {
        let red = |p: Palette| {
            let [hatch, pressed] = p.destructive_hatch;
            [p.wrong, p.error, p.error_on_surface, p.error_on_paper, p.destructive, hatch, pressed]
        };
        for primary in primaries() {
            assert_eq!(red(Palette::of(primary)), red(Palette::default()), "{primary:?}");
        }
    }

    /// Whatever the primary, what's written reads on what it's on, a chosen row shows on the black, and the poster's shadows on
    /// its wall.
    #[test]
    fn it_reads_with_every_primary() {
        for primary in primaries() {
            let p = Palette::of(primary);
            let paper_off = greyed(p.paper, [0.0; 2]);
            for (what, ink, on, least) in [
                ("on the primary", p.on_primary, p.primary, INK),
                ("a row's letters", p.bright_on_primary, p.primary, INK),
                ("a mark on the primary", p.mark_on_primary, p.primary, 1.99),
                ("a chosen row's number", p.ink_on(p.primary_deep), p.primary_deep, INK),
                ("the primary on black", p.primary_on_black, p.black, MARK),
                ("the primary on paper", p.primary_on_paper, p.paper, MARK),
                ("a sign or a failed bar on black", p.wrong, p.black, MARK),
                ("one on paper", p.wrong, p.paper, MARK),
                ("an error", p.error, p.black, TEXT),
                ("an error in a dialog", p.error_on_surface, p.surface, TEXT),
                ("an error on paper", p.error_on_paper, p.paper, TEXT),
                ("a destructive button", p.ink_on(p.destructive), p.destructive, INK),
                ("it pressed", p.destructive, p.paper, TEXT),
                ("the band", p.primary, p.black, SLAB),
                ("a destructive slab", p.destructive, p.black, SLAB),
                ("a strike on what's off", p.off_strike, paper_off, STRIKE),
                ("a strike on black", p.off_strike, p.black, STRIKE),
            ] {
                let is = contrast(ink, on);
                assert!(is >= least - 0.02, "{primary:?}: {what} {ink:?} has {is} on {on:?}, not {least}");
            }
            let surface = p.surface.to_oklab();
            for slab in [p.primary, p.destructive] {
                let far = slab.to_oklab().iter().zip(surface).map(|(a, b)| (a - b).powi(2)).sum::<f32>().sqrt();
                assert!(far > APART - 0.005, "{primary:?}: {slab:?} sinks into a dialog's grey");
            }
            let [wall, shadow] = [p.poster, p.poster_shade].map(|c| c.to_oklab()[0]);
            assert!(wall - shadow > 0.03, "{primary:?}: the wall is {wall}, its shadow {shadow}");
        }
    }

    /// The palette a look has is its settings': none stored at the default, and the look's own color when it's set.
    #[test]
    fn the_setting_is_the_primary() {
        let mut settings = Values::defaults(Style::settings(&crate::THIEVES));
        assert_eq!(Palette::from_settings(&settings), Palette::default());
        assert!(!settings.json().contains_key(KEY), "a default isn't stored");
        let blue = Rgb::Srgb([0x1e, 0x5b, 0xd8]);
        assert!(settings.set(KEY, Value::Color(Some(blue))));
        assert_eq!(Palette::from_settings(&settings), Palette::of(blue.color()));
        // The default's red, set by hand, is the default.
        assert!(settings.set(KEY, Value::Color(Some(Rgb::Srgb([0xe6, 0, 0x12])))));
        assert_eq!(Palette::from_settings(&settings), Palette::default());
    }
    #[test]
    fn a_disabled_switch_letters_in_greys() {
        for c in Palette::default().off_words {
            let [_, a, b, alpha] = c.to_oklab();
            assert!(a.abs() < 0.01 && b.abs() < 0.01, "{c:?} is tinted: {a}, {b}");
            assert!((alpha - 1.0).abs() < 1e-3, "{c:?} lets the ground through");
        }
    }

    #[test]
    fn colours_are_written_here_alone() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        for entry in std::fs::read_dir(folder).expect("the style's folder") {
            let path = entry.expect("an entry").path();
            if path.extension().is_none_or(|e| e != "rs") || path.ends_with("palette.rs") {
                continue;
            }
            // A setting's kind is no color.
            let source = std::fs::read_to_string(&path).expect("a source file").replace("Kind::Color {", "");
            for made in ["hex(\"", "Color::from", "Color::rgb", "Color {"] {
                assert!(!source.contains(made), "{}: {made} belongs in palette.rs", path.display());
            }
        }
    }
}
