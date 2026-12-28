//! Every colour of the Phantom Thieves, each defined once: the other files here take theirs from
//! it, and hold no colour of their own (a test sees to it). A colour with one job is named for the
//! job; a job done in one of the base colours refers to it, so a new background red, or a new
//! strike, is one line.

use rune::Color;

use super::super::icon::GhostColors;
use super::super::setting::Rgb;
use super::super::theme::Appearance;

fn hex(s: &str) -> Color {
    rune::color::hex(s).expect("a hex color")
}

/// [`red`] and [`white`] as an icon's body writes them, for one that keeps its own colors.
macro_rules! red_hex {
    () => {
        "#e60012"
    };
}
macro_rules! white_hex {
    () => {
        "#ffffff"
    };
}
pub(super) use {red_hex, white_hex};

/// The style's red: the band behind the toolbar and what's chosen, the primary button's letters, the error sign.
pub fn red() -> Color {
    hex(red_hex!())
}
/// The red's darker shade: a strike, and what stands out on the red itself.
pub fn deep_red() -> Color {
    hex("#a8000c")
}
pub fn black() -> Color {
    hex("#0b0b0b")
}
/// The off-white of the slabs, and of the letters on red and black.
pub fn paper() -> Color {
    hex("#f4f2ec")
}
/// The poster behind a window: its wall, the wall's shadows and its off-white shard, a step darker than
/// [`paper`], which lies on it.
pub fn poster_red() -> Color {
    hex("#8a0009")
}
pub fn poster_shade() -> Color {
    hex("#720007")
}
pub fn shard() -> Color {
    hex("#e4e1da")
}
/// The lines of the stars on the poster's black shard, in sRGB bytes: four brightnesses hard to tell apart (the
/// user, 2026-12-25), so the field doesn't look printed.
pub fn star_lines() -> [[u8; 3]; 4] {
    [[0x33, 0x30, 0x2f], [0x38, 0x35, 0x34], [0x3e, 0x3b, 0x39], [0x44, 0x40, 0x3f]]
}
/// The black shard where nothing runs the stars' shader. The tests run none, and see it as the stars' brightest
/// line: what reads on that reads on the stars.
pub fn bare_shard() -> Color {
    if cfg!(test) { hex("#44403f") } else { black() }
}
pub fn cyan() -> Color {
    hex("#3fe0f0")
}
/// The slab under a speed.
pub fn speed_down() -> Color {
    hex("#4fe3e3")
}
pub fn speed_up() -> Color {
    hex("#ff5ec4")
}
/// A shortcut hint's letters on their red chips, the error sign's "!", and the status bar's ghost.
pub fn white() -> Color {
    hex(white_hex!())
}

/// Phantom's App icon where it follows the theme (#1484): in Light an off-white ghost with black
/// eyes on a red tile, in Dark a red ghost with off-white eyes on a black one.
pub fn icon_ghost(half: Appearance) -> GhostColors {
    let [tile, ghost, eyes] = match half {
        Appearance::Light => [red(), paper(), black()],
        Appearance::Dark => [black(), red(), paper()],
    }
    .map(Rgb::of);
    GhostColors { tile, ghost, eyes }
}

/// Every warning (the user, 2026-12-28): its words, its star, the notices' count of them, and the star the status bar's
/// ghost holds up while peers can't connect.
pub fn sign_yellow() -> Color {
    hex("#ffd400")
}

/// The strike through every part that's off.
pub fn off_strike() -> Color {
    deep_red()
}

/// A color greyed for a part that's off, one grey for every part: its lightness kept but pulled
/// toward the middle, its hue gone but for a slight lean to red, which keeps it from looking green
/// beside the red strike.
pub fn grey(c: Color) -> Color {
    let [l, _, _, a] = c.to_oklab();
    Color::from_oklab([0.47 + (l - 0.5) * 0.6, 0.002, 0.0006, a])
}

/// A bare icon that's off, on black and grey; on the red it's [`off_on_red`].
pub fn off_icon() -> Color {
    hex("#a8a5a0")
}
/// What's wrong, as a text on black or on a settings strip.
pub fn error() -> Color {
    hex("#ff4a55")
}
/// The same on a dialog's grey, where [`error`] is hard to read.
pub fn error_on_surface() -> Color {
    hex("#ff9aa0")
}
/// A text that's off (a file not downloaded), and nothing else.
pub fn off_text() -> Color {
    hex("#9a9792")
}
/// The same on a dialog's grey.
pub fn off_text_on_surface() -> Color {
    hex("#b6b3ae")
}

/// The line between two rows of a list.
pub fn row_line() -> Color {
    hex("#333333")
}
/// A paused progress bar's blocks.
pub fn frozen() -> Color {
    hex("#9a9a9a")
}
/// The same in a row that's off, whose track and number's block are [`off_text`].
pub fn off_frozen() -> Color {
    hex("#646464")
}
/// A progress bar's "??", where the number is unknown.
pub fn unknown_number() -> Color {
    hex("#777777")
}

/// The slabs of a dialog.
pub fn surface() -> Color {
    hex("#424242")
}
/// The quieter text on them; the rest is [`paper`].
pub fn surface_muted() -> Color {
    hex("#dedede")
}
/// The quieter text on the black of a popover.
pub fn raised_muted() -> Color {
    hex("#c2c2c2")
}
/// The line between a menu's groups, and the shadow a menu casts, which what's under it shows through.
pub fn menu_rule() -> Color {
    paper().alpha(0.3)
}
pub fn menu_shadow() -> Color {
    black().alpha(0.7)
}
/// The quieter text on a tooltip's off-white slip.
pub fn slip_muted() -> Color {
    hex("#555555")
}
/// What's wrong, on it: [`error`] is too light there, and letters in [`red`] are just short of readable.
pub fn error_on_paper() -> Color {
    hex("#dc0011")
}
/// The lines over the window behind a dialog.
pub fn scrim_lines() -> Color {
    hex("#3c3c3c")
}

/// A destructive button's slab, and its letters where the slab is paper.
pub fn destructive() -> Color {
    hex("#c8000f")
}
/// The hatch over that slab, and over its paper while it's pressed.
pub fn destructive_hatch() -> [Color; 2] {
    [hex("#8a0a12"), hex("#e3c4bf")]
}

/// The field's placeholder.
pub fn placeholder() -> Color {
    hex("#555555")
}
/// The switch's bar, set off.
pub fn switch_bar() -> Color {
    hex("#c4c1ba")
}
/// An off switch's words: the big one's ink and rim, and the small one's ink. Fixed, so the
/// ground behind the switch never tints them.
pub fn off_words() -> [Color; 3] {
    [hex("#343331"), hex("#959393"), hex("#d1cfca")]
}
/// The letters of a text button that's off on [`red`], where the off grey is hard to read: the small
/// off word's.
pub fn off_on_red() -> Color {
    off_words()[2]
}
/// An off switch's wedges and bar rim.
pub fn off_switch_rim() -> Color {
    hex("#54524e")
}
/// The red wipe of an off, ticked checkbox.
pub fn off_wipe() -> Color {
    hex("#77746e")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_off_grey_leans_red_and_keeps_its_order_of_lightness() {
        for c in [paper(), red(), black()] {
            let [_, a, b, alpha] = grey(c).to_oklab();
            assert!(a > 0.001 && a < 0.004, "{c:?} leans {a} to red: a little, not a hue");
            assert!(b.abs() < 1e-3, "{c:?} leans {b} to yellow or blue");
            assert!((alpha - 1.0).abs() < 1e-3, "{c:?} loses its opacity");
        }
        let [lp, lr, lb] = [paper(), red(), black()].map(|c| grey(c).to_oklab()[0]);
        assert!(lp > lr && lr > lb, "paper {lp}, red {lr}, black {lb}: still light to dark");
    }

    #[test]
    fn a_disabled_switch_letters_in_greys() {
        for c in off_words() {
            let [_, a, b, alpha] = c.to_oklab();
            assert!(a.abs() < 0.01 && b.abs() < 0.01, "{c:?} is tinted: {a}, {b}");
            assert!((alpha - 1.0).abs() < 1e-3, "{c:?} lets the ground through");
        }
    }

    #[test]
    fn colours_are_written_here_alone() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/style/thieves");
        for entry in std::fs::read_dir(folder).expect("the style's folder") {
            let path = entry.expect("an entry").path();
            if path.extension().is_none_or(|e| e != "rs") || path.ends_with("palette.rs") {
                continue;
            }
            let source = std::fs::read_to_string(&path).expect("a source file");
            for made in ["hex(\"", "Color::from", "Color::rgb", "Color {"] {
                assert!(!source.contains(made), "{}: {made} belongs in palette.rs", path.display());
            }
        }
    }
}
