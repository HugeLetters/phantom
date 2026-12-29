//! Persona 5: Phantom Thieves ([design/persona5/SPEC.md](../../design/persona5/SPEC.md)),
//! begun: its button, the first block a style builds itself ([ADR 0016]), its text field, its switch
//! and checkbox, its Highlight (rows, items, tabs, segments), its progress bars, its
//! texts, the poster behind its windows with their panels and plates, what floats over them, and a band tall enough for the
//! button to swell and tilt in. It draws dark in Light and in Dark, on the kit's neutral basis, and takes
//! nothing from its parent: its settings are its primary color ([`palette::KEY`]), [`NAMES`], [`Motion::SETTING`]
//! and [`POWER_SAVING`]. In every build,
//! listed in Settings under its own name while it's begun, so the work shows as it goes (tests meet it
//! only through `style::begun`).
//!
//! [ADR 0016]: ../../docs/adr/0016-styles-build-input-blocks.md

mod backdrop;
mod button;
mod chip;
mod column_grip;
mod cut;
mod divider;
mod dropdown;
pub mod field;
mod float;
pub mod fonts;
mod highlight;
mod icon_button;
mod icons;
mod lettering;
#[cfg(test)]
mod motion_tests;
mod notice;
pub mod page_cut;
pub mod palette;
mod paper;
mod picker;
mod picture;
mod progress;
mod segments;
pub mod shapes;
mod slabs;
mod speed;
mod stars;
mod surface;
mod text;
mod toggle;
mod two_words;
mod warning;

#[cfg(any(test, feature = "harness"))]
pub use button::idle;
#[cfg(any(test, feature = "harness"))]
pub use picture::CUTS as PICTURES_CUT;
#[cfg(any(test, feature = "harness"))]
pub use progress::{FINISH, SHUTTER};
#[cfg(any(test, feature = "harness"))]
pub use shapes::{Leaned, inflate};

pub use icons::warning_parts;

use std::rc::Rc;

use palette::Palette;

use kit::style::setting::{Choice, Kind, Resolved, Rgb, Setting, Show, Value, Values};
use kit::style::{Built, CardRows, Motion, PaneMotion, Parent, PowerSaving, RowMotion, Spacing, Style};
use kit::{Backdrop, Blocks, DrawnNotice, Ground, Grounds, Pace, Spring, Tokens};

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

/// How names are set: in ransom letters, or plain with the inverted letter or without it.
pub const NAMES: &str = "names";

/// When the stars, the bars' stripes and arrows and a button's drift stand still (#1439).
pub const POWER_SAVING: &str = "power-saving";

static SETTINGS: [Setting; 4] = [
    Setting::new(palette::KEY, "Primary color", Kind::Color { follows: None }).with_keywords(&["red", "accent", "color"]),
    Setting::new(
        NAMES,
        "Names",
        Kind::Choice {
            choices: &[
                Choice { id: "ransom", label: "Ransom" },
                Choice { id: "inverted", label: "Inverted only" },
                Choice { id: "plain", label: "Plain" },
            ],
            default: "ransom",
            show: Show::Dropdown,
        },
    )
    .with_keywords(&["letters", "cut-out", "font", "torrent name"]),
    Motion::SETTING,
    Setting::new(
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
    .with_keywords(&["battery", "low power", "motion", "animation"]),
];

/// What [`NAMES`] says; Ransom, the default, is what an unset or unknown value means.
fn names(value: Option<Value>) -> text::Names {
    match value {
        Some(Value::Choice("inverted")) => text::Names::Inverted,
        Some(Value::Choice("plain")) => text::Names::Plain,
        _ => text::Names::Ransom,
    }
}

/// What [`POWER_SAVING`] says; On battery, the default, is what an unset or unknown value means.
fn power_saving(value: Option<Value>) -> PowerSaving {
    match value {
        Some(Value::Choice("always")) => PowerSaving::Always,
        Some(Value::Choice("never")) => PowerSaving::Never,
        _ => PowerSaving::OnBattery,
    }
}

/// Its look at its defaults, for its own tests, which have no app to hand it a parent.
#[cfg(test)]
fn built() -> Built {
    fn none(_: bool) -> Built {
        unreachable!("a whole style asked for its parent")
    }
    THIEVES.build(&Values::defaults(THIEVES.settings()), none)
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

    fn fonts(&self) -> &'static [&'static [u8]] {
        &fonts::FILES
    }

    /// It's whole by itself, and builds on nothing.
    fn build(&self, settings: &Values, _: Parent) -> Built {
        let pal = Palette::from_settings(settings);
        let mut resolved = Resolved::default();
        resolved.set_color(palette::KEY, palette::chosen(settings).unwrap_or(Rgb::of(pal.primary)));
        let on = || surface::signed(pal, Tokens::neutral(true));
        let window = on();
        Built {
            tokens: window.kit,
            colors: window.colors,
            blocks: Blocks {
                icons: Rc::new(icons::icon),
                button: Rc::new(move |ui, b, wiring| button::slab(pal, ui, b, wiring)),
                field: Rc::new(move |ui, d, editor, wiring| field::slab(pal, ui, d, editor, wiring)),
                toggle: Rc::new(move |ui, t, wiring| toggle::toggle(pal, ui, t, wiring)),
                highlight: Rc::new(move |ui, h, content, wiring| highlight::highlight(pal, ui, h, content, wiring)),
                progress_bar: Rc::new(move |ui, d| progress::bar(pal, ui, d)),
                segments: segments::slot(pal),
                surface: surface::block(pal),
                text: text::block(pal, names(settings.get(NAMES))),
                backdrop: Backdrop {
                    draw: Rc::new(move |ui, d, el| backdrop::backdrop(pal, ui, d, el)),
                    exit: Some(float::CLOSES),
                    draws_tips: true,
                    header_lines: false,
                    cuts_scroll: true,
                    scroll_thumb: Some(backdrop::SCROLL_THUMB),
                },
                divider: Rc::new(move |ui, d, gap| divider::divider(pal, ui, d, gap)),
                column_grip: Rc::new(move |ui, d, hovered, grip| column_grip::column_grip(pal, ui, d, hovered, grip)),
                page_cut: Some(page_cut::block(pal)),
                picture: Rc::new(move |ui, d| picture::picture(pal, ui, d)),
                picker: Rc::new(move |ui, d, field| picker::picker(pal, ui, d, field)),
                notice: Some(DrawnNotice {
                    draw: Rc::new(move |ui, d, b, wiring| notice::draw(pal, ui, d, b, wiring)),
                    room: notice::ROOM,
                }),
                mark: warning::block(pal, Rc::new(kit::mark::plain)),
            },
            grounds: Grounds {
                panel: Some(surface::plated(pal, on())),
                secondary: Some(surface::tokens(pal, on())),
                raised: Some(float::raised(pal, on())),
                slip: Some(float::slip(pal, on())),
                // What sits on the red band reads in paper, as the design's selected rows and tabs do; in a
                // dialog's list or the palette's, whose own text is paper, in white.
                chosen: Rc::new(move |list| {
                    Some(if matches!(list, Ground::Secondary | Ground::Raised) { pal.bright_on_primary } else { pal.on_primary })
                }),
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
                picker_apart: picture::PICKER_APART,
                tail: float::TAIL,
                note: float::NOTE,
                field_text: field::TEXT,
                field_margin: field::MARGIN,
                ..Spacing::neutral()
            },
            motion: Motion::chosen(settings.get(Motion::KEY)),
            power_saving: power_saving(settings.get(POWER_SAVING)),
            pane_motion: SLAP,
            row_motion: Some(SLAM),
            resolved,
        }
    }
}
