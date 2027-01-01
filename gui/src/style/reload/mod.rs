//! Persona 3 Reload (#12): two styles, [`FULL_MOON`] and [`DARK_HOUR`], of one implementation, [`Reload`], given its
//! [`Look`]. They share every shape, face and motion. A look has its colors and its scenery; a style, the settings that mean
//! something in it.
//!
//! Every color of both is in one table by what it's for ([`shades`]). A person picks the Tone and two colors, and the table's are
//! worked out from those ([`rule`]) once for a change of settings, into the [`Palette`] all else is drawn from.
//!
//! What's here is only what everything else lies on: the scenery behind their windows, the open list, the nearly opaque
//! details pane, how a row shows it's selected, the progress bars and status words, the controls ([`capsule`]), the modals
//! ([`surface`]) and how they open ([`opening`]), how the details pane comes and goes ([`plunge`], [`way`]), the list's column
//! titles ([`columns`]) and the grip over the pane ([`divider`]), Settings' small round buttons and swatches ([`disc`]) and its
//! color picker ([`picker`]), what floats ([`float`]), the open notice ([`notice`]), how it and the command palette come and go
//! ([`wipe`]), the icons and the signs. Every other block is still Phantom's, their parent, in these colors.
//! `design/persona3/SPEC.md` says what each part looks like and why. Listed in Settings while they're begun; tests meet them
//! only through `style::begun`.

mod backdrop;
mod button;
mod capsule;
mod circles;
mod columns;
mod dark_hour;
mod disc;
mod divider;
mod field;
mod float;
mod flock;
mod foam;
pub mod fonts;
pub(crate) mod full_moon;
mod highlight;
mod icons;
mod keys;
mod motion;
mod notice;
mod opening;
mod palette;
mod picker;
mod plunge;
mod progress;
pub(super) mod rule;
pub(crate) mod scenery;
mod segments;
mod shades;
mod shutter;
mod signs;
mod slabs;
mod surface;
mod text;
mod toggle;
mod tokens;
mod tris;
mod water;
mod way;
mod wipe;

use std::rc::Rc;

use rune::Color;

use full_moon::Water;
use kit::style::setting::{Choice, Kind, Setting, Show, Value, Values};
use kit::style::{Built, Colors, Motion, PaneMotion, Parent, PowerSaving, RowMotion, Sides, Spacing, Style};
use kit::{Backdrop, Blocks, Ground, Grounds, HighlightFlags, Pace, Ui};
#[cfg(test)]
pub use palette::{DARK, LIGHT, SECONDARY, TONE};
pub use palette::{GHOST, PRIMARY};
use palette::{Look, Palette};
/// How far the title bar reaches past the name over the details.
#[cfg(test)]
pub use text::PAST as TITLE_PAST;
#[cfg(test)]
pub use tris::tests::SEED;

/// What a text or a bar lies on, as this style draws a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum On {
    /// Whatever isn't a selected row.
    Scenery,
    /// A selected row's strip, dark by night.
    Strip,
    /// The bar of the selected row the keyboard is on.
    Bar,
}

fn on(ui: &Ui) -> On {
    match (ui.ground(), has_bar(ui.within())) {
        (Ground::Chosen, true) => On::Bar,
        (Ground::Chosen, false) => On::Strip,
        _ => On::Scenery,
    }
}

/// Whether a row or an item doing `f` has the white bar: it's selected, and the keys move from it.
fn has_bar(f: HighlightFlags) -> bool {
    f.selected && (f.focused || f.sole)
}

impl On {
    /// Plain text's.
    fn ink(self, pal: &Palette) -> Color {
        match self {
            On::Scenery => pal.skin.ink,
            On::Strip => pal.skin.strip_ink,
            On::Bar => pal.skin.on_bar,
        }
    }
}

/// How Full Moon's water moves. Dark Hour has none, and no such setting.
pub const WATER: &str = "water";
pub const SMOOTH: &str = "smooth";
pub const FAST: &str = "fast";
pub const SLOW: &str = "slow";

/// The setting [`WATER`].
const WATER_SETTING: Setting = Setting::new(
    WATER,
    "Water",
    Kind::Choice {
        choices: &[Choice { id: SMOOTH, label: "Smooth" }, Choice { id: FAST, label: "Fast" }, Choice { id: SLOW, label: "Slow" }],
        default: SMOOTH,
        show: Show::Segments,
    },
)
.with_keywords(&["background", "motion", "animation", "speed", "pace", "blue"]);

static FULL_MOONS: [Setting; 6] =
    [palette::TONE_SETTING, palette::PRIMARY_SETTING, palette::SECONDARY_SETTING, WATER_SETTING, Motion::SETTING, PowerSaving::SETTING];
static DARK_HOURS: [Setting; 5] =
    [palette::TONE_SETTING, palette::PRIMARY_SETTING, palette::SECONDARY_SETTING, Motion::SETTING, PowerSaving::SETTING];

/// What [`WATER`] says; Smooth, the default, is what an unset or unknown value means.
fn water(value: Option<Value>) -> Water {
    match value {
        Some(Value::Choice(FAST)) => Water::Fast,
        Some(Value::Choice(SLOW)) => Water::Slow,
        _ => Water::Smooth,
    }
}

/// A list's row: the edge's room over 26.5 points of white.
const ROW: f32 = highlight::HEADROOM + 26.5;

/// A torrent's row comes in a short step from the right and leaves the same way; its room is there, and gone, at once: a gap
/// that closed slower would lay the row that left over the next one.
const ROWS: RowMotion = RowMotion { far: 36.0, out_of_sight: false, enter: 0.14, past: 0.0, leave: 0.07, room: 0.0 };

/// One of the two styles: its look, and what goes with it.
pub struct Reload {
    look: Look,
    id: &'static str,
    name: &'static str,
    settings: &'static [Setting],
    /// The id of the App icon that goes with it.
    pub app_icon: &'static str,
}

/// Blue, under water.
pub static FULL_MOON: Reload =
    Reload { look: Look::FullMoon, id: "full-moon", name: "Persona 3: Full Moon", settings: &FULL_MOONS, app_icon: "full-moon" };

/// Green, under the moon.
pub static DARK_HOUR: Reload =
    Reload { look: Look::DarkHour, id: "dark-hour", name: "Persona 3: Dark Hour", settings: &DARK_HOURS, app_icon: "dark-hour" };

#[cfg(test)]
pub static BOTH: [&Reload; 2] = [&FULL_MOON, &DARK_HOUR];

/// Its name, for a test to say which of [`BOTH`] it's at.
#[cfg(test)]
impl std::fmt::Display for Reload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name)
    }
}

impl Style for Reload {
    fn id(&self) -> &'static str {
        self.id
    }

    fn name(&self) -> &'static str {
        self.name
    }

    fn settings(&self) -> &'static [Setting] {
        self.settings
    }

    fn fonts(&self) -> &'static [&'static [u8]] {
        &fonts::FILES
    }

    fn build(&self, settings: &Values, parent: Parent) -> Built {
        let pal = Rc::new(Palette::from_settings(self.look, settings));
        let water = water(settings.get(WATER));
        let parent = parent(!pal.light);
        let tokens = tokens::tokens(parent.tokens, &pal);
        let colors = Colors::of(&tokens);
        let backdrops = parent.blocks.backdrop.draw.clone();
        let (pictures, pickers) = (parent.blocks.picture.clone(), parent.blocks.picker.clone());
        // One for each block that draws.
        let [rows, grounds, bars, presses, fields, flips, grips, gaps, chosen, discs, picks] = [(); 11].map(|()| pal.clone());
        Built {
            blocks: Blocks {
                highlight: Rc::new(move |ui, h, content, wiring| highlight::highlight(ui, h, content, wiring, &rows)),
                slides: &highlight::SLIDES,
                backdrop: Backdrop {
                    draw: Rc::new(move |ui, d, el| backdrop::backdrop(ui, d, el, &grounds, water, &backdrops)),
                    exit: Some(wipe::LEAVES),
                    // Its own, so a shortcut in one is in rings ([`keys`]).
                    draws_tips: true,
                    table_lines: Color::TRANSPARENT,
                    cuts_scroll: false,
                    scroll_thumb: Some(float::SCROLL_BAR),
                },
                text: text::block(&pal, parent.blocks.text.plain.clone()),
                progress_bar: Rc::new(move |ui, d| progress::bar(ui, d, &bars)),
                button: Rc::new(move |ui, b, wiring| button::button(ui, b, wiring, &presses)),
                field: Rc::new(move |ui, d, editor, wiring| field::field(ui, d, editor, wiring, &fields)),
                toggle: Rc::new(move |ui, t, wiring| toggle::toggle(ui, t, wiring, &flips)),
                segments: segments::slot(&pal),
                surface: surface::block(&pal),
                column_title: Rc::new(move |ui, d, place| columns::column_title(ui, d, place, &grips)),
                divider: Rc::new(move |ui, d, gap| divider::divider(ui, d, gap, &gaps)),
                icons: Rc::new(icons::icon),
                mark: signs::block(&pal),
                picture: Rc::new(move |ui, d| disc::picture(ui, d, &discs, &pictures)),
                picker: Rc::new(move |ui, d, field| picker::picker(ui, d, field, &picks, &pickers)),
                ..parent.blocks
            },
            grounds: float::grounds(
                Grounds {
                    chosen: Rc::new(move |ui| match (ui.ground(), has_bar(ui.within())) {
                        // A menu's lit row keeps its ink ([`float`]).
                        (Ground::Raised, false) => None,
                        (_, bar) => Some(if bar { On::Bar } else { On::Strip }.ink(&chosen)),
                    }),
                    ..Default::default()
                },
                &tokens,
                &colors,
                &pal,
            ),
            // The list's rows run to the window's sides, and a one-line pane header's size starts clear of the name's
            // bar: the only room kept there is the rename field's.
            spacing: Spacing {
                list_bleed: parent.spacing.margin,
                row: ROW,
                palette_row: ROW,
                // As much under the last row as each keeps over it.
                palette: kit::style::spacing::PaletteRoom {
                    list: Sides { bottom: highlight::HEADROOM, ..parent.spacing.palette.list },
                    ..parent.spacing.palette
                },
                // The path is clear of the bar's foot by the same means.
                field_text: field::TEXT,
                field_margin: Sides { right: text::PAST, bottom: text::FOOT - 2.0, ..field::MARGIN },
                menu_pad: float::MENU_PAD,
                menu_rule: float::MENU_RULE,
                ..parent.spacing
            },
            // All of it is there at once, and all of the list as it closes: the splash is how it comes, and it's wiped away over
            // the list ([`plunge`]).
            pane_motion: PaneMotion { enter: Pace::Timed(0.0), leave: Pace::Timed(0.0), ..parent.pane_motion },
            row_motion: Some(ROWS),
            shaders: scenery::shaders(self.look),
            motion: Motion::chosen(settings.get(Motion::KEY)),
            power_saving: PowerSaving::chosen(settings.get(PowerSaving::KEY)),
            resolved: pal.resolved.clone(),
            tokens,
            colors,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::app_icon::{Manifest, manifest_dir};
    use crate::style::ThemeHalf;
    use crate::style::theme::Appearance;

    /// The ids are what `gui.json` names them by.
    #[test]
    fn each_has_an_id_an_app_icon_and_settings_of_its_own() {
        let icons = Manifest::load(&manifest_dir()).expect("the shipped icons");
        for (style, id, settings) in
            [(&FULL_MOON, "full-moon", vec![TONE, PRIMARY, SECONDARY, WATER]), (&DARK_HOUR, "dark-hour", vec![TONE, PRIMARY, SECONDARY])]
        {
            let settings = [settings, vec![Motion::KEY, PowerSaving::KEY]].concat();
            assert_eq!(style.id(), id);
            assert_eq!(style.settings().iter().map(|s| s.key).collect::<Vec<_>>(), settings, "{style}");
            let half = ThemeHalf::defaults(style);
            for appearance in Appearance::BOTH {
                assert_eq!(half.app_icon(appearance), id, "{style}");
            }
            assert!(icons.icon(id).is_some(), "{style}'s ships");
        }
    }

    /// Phantom's ghost on Follow theme: lit on a dark tile by night, dark on a bright one by day, in the picked color, and it and
    /// its eyes read whatever that is.
    #[test]
    fn phantoms_ghost_takes_the_styles_colors_and_reads_in_any() {
        use crate::style::Look;
        use crate::style::icon::ghost::GHOST;
        use kit::style::oklab::contrast;
        use kit::style::setting::Rgb;
        for style in BOTH {
            let ghost = |tone, primary| {
                let mut theme = ThemeHalf::defaults(style);
                assert!(theme.settings.set(TONE, Value::Choice(tone)) && theme.settings.set(PRIMARY, Value::Color(primary)));
                GHOST.colors(&Look::build(&theme), Appearance::Light).expect("it gives it colors")
            };
            for tone in [DARK, LIGHT] {
                let todays = ghost(tone, None);
                assert!((todays.tile.color().luminance() < todays.ghost.color().luminance()) == (tone == DARK), "{style}, {tone}");
                assert_ne!(ghost(tone, Some(Rgb::Srgb([0xe0, 0x1e, 0x2c]))), todays, "{style}, {tone}: a picked color counts");
                let hues =
                    (0..360).step_by(20).flat_map(|hue| [(0.6, 0.2), (0.3, 0.1), (0.9, 0.05)].map(|(l, c)| rune::oklch(l, c, hue as f32)));
                let grays = [0x808080, 0x101018, 0xf4f4f4].map(Color::srgb);
                for pick in hues.chain(grays).map(|c| Some(Rgb::of(c))).chain([None]) {
                    let icon = ghost(tone, pick);
                    let [tile, ghost, eyes] = [icon.tile, icon.ghost, icon.eyes].map(Rgb::color);
                    let least = contrast(tile, ghost).min(contrast(eyes, ghost));
                    assert!(least >= 4.5, "{style}, {tone}, {pick:?}: {least:.2}:1");
                }
            }
        }
    }
}
