//! Persona 5: Phantom Thieves ([design/persona5/SPEC.md](../../../../design/persona5/SPEC.md)),
//! begun: its button, the first block a style builds itself ([ADR 0016]), its text field, its switch
//! and checkbox, its Highlight (rows, items, tabs, segments), its progress bars, the ghost in its status bar, its
//! texts, the poster behind its windows with their panels and plates, what floats over them, and a band tall enough for the
//! button to swell and tilt in. Everything else is its parent's, drawn dark in Light and in Dark:
//! its one setting is [`POWER_SAVING`]. In every build,
//! listed in Settings under its own name while it's begun, so the work shows as it goes (tests meet it
//! only through [`super::begun`]).
//!
//! [ADR 0016]: ../../../../docs/adr/0016-styles-build-input-blocks.md

mod backdrop;
mod button;
mod chip;
mod cut;
mod divider;
mod dropdown;
pub(crate) mod field;
mod float;
pub mod fonts;
mod ghost;
mod highlight;
mod icon_button;
mod icons;
mod lettering;
pub(crate) mod page_cut;
pub(crate) mod palette;
mod paper;
mod picture;
mod progress;
mod shapes;
mod sketch_colors;
mod sketch_column;
mod sketch_notice;
mod slabs;
mod speed;
mod stars;
mod surface;
mod tabs;
mod text;
mod toggle;
mod two_words;
mod warning;

#[cfg(test)]
pub use button::idle;
#[cfg(test)]
pub use picture::CUTS as PICTURES_CUT;
#[cfg(test)]
pub use progress::{FINISH, SHUTTER};
#[cfg(test)]
pub use shapes::{Leaned, inflate};

use std::rc::Rc;

use super::icon::GhostColors;
use super::setting::{Choice, Kind, Resolved, Setting, Show, Value, Values};
use super::theme::Appearance;
use super::{Built, CardRows, PaneMotion, Parent, PowerSaving, RowMotion, Spacing, Style};
use crate::ui::{Backdrop, Blocks, Ground, Grounds, Pace, Spring, Tokens};

/// The room either side of a cell's content, as in the approved picture: its letters are heavier than Phantom's
/// and need the rest.
const CELL_PAD: f32 = 8.0;

/// The details pane is slapped on: it lands a little past its place, leaning on its way; it goes without either. It
/// comes from behind the status bar's torn top.
const SLAP: PaneMotion = PaneMotion {
    enter: Pace::Spring(Spring { omega: 27.0, zeta: 0.78 }),
    leave: Pace::Spring(Spring { omega: 34.0, zeta: 1.0 }),
    lean: 0.045,
    under: 26.0,
};

/// A torrent's row slams in from out of sight, too far at first, and slides back out: the approved design's times.
const SLAM: RowMotion = RowMotion { far: 900.0, out_of_sight: true, enter: 0.38, past: 1.9, leave: 0.3, room: 0.25 };

/// When the stars, the bars' stripes and arrows and a button's drift stand still (#1439).
pub const POWER_SAVING: &str = "power-saving";

static SETTINGS: [Setting; 1] = [Setting::new(
    POWER_SAVING,
    "Power saving",
    Kind::Choice {
        choices: &[
            Choice { id: "on-battery", label: "On battery" },
            Choice { id: "always", label: "Always" },
            Choice { id: "never", label: "Never" },
        ],
        default: "on-battery",
        show: Show::Dropdown,
    },
)
.with_keywords(&["battery", "low power", "motion", "animation"])];

/// What [`POWER_SAVING`] says; On battery, the default, is what an unset or unknown value means.
fn power_saving(value: Option<Value>) -> PowerSaving {
    match value {
        Some(Value::Choice("always")) => PowerSaving::Always,
        Some(Value::Choice("never")) => PowerSaving::Never,
        _ => PowerSaving::OnBattery,
    }
}

/// Design round (#1012): which version is drawn, from the environment.
pub(crate) fn option(name: &str) -> String {
    std::env::var(name).unwrap_or_default()
}

pub struct Thieves;

pub static THIEVES: Thieves = Thieves;

impl Style for Thieves {
    fn id(&self) -> &'static str {
        "phantom-thieves"
    }

    fn name(&self) -> &'static str {
        "Persona 5: Phantom Thieves"
    }

    fn settings(&self) -> &'static [Setting] {
        &SETTINGS
    }

    fn icon_ghost(&self, _: &Resolved, half: Appearance) -> Option<GhostColors> {
        Some(palette::icon_ghost(half))
    }

    fn fonts(&self) -> &'static [&'static [u8]] {
        &fonts::FILES
    }

    fn build(&self, settings: &Values, parent: Parent) -> Built {
        let parent = parent(true);
        let on = || surface::warned(Tokens { kit: parent.tokens.clone(), colors: parent.colors.clone() });
        let window = on();
        Built {
            tokens: window.kit,
            colors: window.colors,
            blocks: Blocks {
                icons: Rc::new(icons::icon),
                button: Rc::new(button::slab),
                field: Rc::new(field::slab),
                toggle: Rc::new(toggle::toggle),
                either: Some(two_words::either()),
                highlight: Rc::new(highlight::highlight),
                progress_bar: Rc::new(progress::bar),
                speed: speed::block(parent.blocks.speed.clone()),
                tab_bar: Rc::new(tabs::tab_bar),
                surface: surface::block(),
                text: text::block(),
                backdrop: Backdrop {
                    draw: Rc::new(backdrop::backdrop),
                    exit: Some(float::CLOSES),
                    draws_tips: true,
                    header_lines: false,
                    cuts_scroll: true,
                },
                divider: Rc::new(divider::divider),
                page_cut: Some(page_cut::block()),
                picture: Rc::new(picture::picture),
                notice: (!option("PT_NOTICE").is_empty()).then(|| Rc::new(sketch_notice::draw) as crate::ui::blocks::NoticeSlot),
                column_grip: (!option("PT_COLUMN").is_empty()).then(|| Rc::new(sketch_column::draw) as crate::ui::blocks::GripSlot),
                swatch: (!option("PT_COLOR").is_empty()).then(|| Rc::new(sketch_colors::swatch) as crate::ui::blocks::SwatchSlot),
                picker: (!option("PT_COLOR").is_empty()).then(|| Rc::new(sketch_colors::picker) as crate::ui::blocks::PickerSlot),
                keys: Some(Rc::new(button::key_chips)),
                status_dot: ghost::block(),
                warning_sign: warning::block(parent.blocks.warning_sign.clone()),
                ..parent.blocks
            },
            grounds: Grounds {
                panel: Some(surface::plated(on())),
                secondary: Some(surface::tokens(on())),
                raised: Some(float::raised(on())),
                slip: Some(float::slip(on())),
                // What sits on the red band reads in paper, as the design's selected rows and tabs do; in a
                // dialog's list or the palette's, whose own text is paper, in white.
                chosen: |list| Some(if matches!(list, Ground::Secondary | Ground::Raised) { palette::white() } else { palette::paper() }),
            },
            // Room for a hovered button, swollen and tilted, below the window's top and over the list's
            // panel, and at the end of a theme's lines for Split; its field's text 12 points into its slab; and the poster
            // showing round every panel and plate, with room for their rims.
            spacing: Spacing {
                toolbar: button::BAND,
                under_toolbar: 4.0,
                margin: 18.0,
                list_bleed: backdrop::BLACK,
                dialog_bleed: 12.0,
                divider: 20.0,
                foot: 10.0,
                page_top: 12.0,
                card_rows: CardRows::Gap(9.0),
                under_head: Some(backdrop::UNDER_HEAD),
                cell_pad: CELL_PAD,
                row_step: highlight::ROW_STEP,
                join_cell: button::JOIN,
                palette_icon: 15.0,
                palette_section: 26.0,
                palette: float::PALETTE_ROOM,
                menu_pad: float::MENU_PAD,
                menu_bleed: highlight::MENU_BLEED,
                menu_rule: float::MENU_RULE,
                tail: float::TAIL,
                note: float::NOTE,
                field_text: field::TEXT,
                field_margin: field::MARGIN,
                ..parent.spacing
            },
            power_saving: power_saving(settings.get(POWER_SAVING)),
            pane_motion: SLAP,
            row_motion: Some(SLAM),
            resolved: Resolved::default(),
            ..parent
        }
    }
}
