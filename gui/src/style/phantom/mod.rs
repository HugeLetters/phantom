//! Phantom, the default style: complete, and what every other style builds on ([`built`]). Its tokens
//! are rune-kit's neutral kit, light or dark as its Tone says, recolored by its Colors (`colors`);
//! its blocks are drawn plainly, most by rune-kit's own controls, a file each, with its own icons; its App icon is the
//! bundle's own, or drawn with a Tile color (`style::icon::ghost`).

mod backdrop;
mod button;
mod chip;
pub mod colors;
mod column_grip;
mod divider;
mod field;
mod highlight;
mod icons;
mod picker;
mod picture;
mod progress;
mod spacing;
mod status;
mod surface;
mod tabs;
mod text;
mod toggle;

use std::rc::Rc;
use std::sync::LazyLock;

use rune_kit::Kit;

use kit::style::setting::{Choice, Kind, Section, Setting, Show, Value, Values};
use kit::style::{Built, Colors, Motion, PaneMotion, Parent, Style};
use kit::{Blocks, Pace};

pub use spacing::spacing;

/// The details pane slides up from the status bar, and back down.
pub const PANE_MOTION: PaneMotion = PaneMotion { enter: Pace::Timed(0.18), leave: Pace::Timed(0.18), lean: 0.0, under: 0.0 };

pub struct Phantom;

pub static PHANTOM: Phantom = Phantom;

/// Light or Dark.
pub const TONE: &str = "tone";

/// How round the corners are: Square, Small or Round.
pub const CORNERS: &str = "corners";

/// Whether things move: On, Off, or as the Mac's Reduce Motion says.
pub const MOTION: &str = "motion";

/// Corners and Motion's section.
static DETAILS: Section = Section { key: "look", title: "Details", folds: false };

/// Tone, then Look (Corners, Motion), then Colors: the bases, then every other color.
static SETTINGS: LazyLock<Vec<Setting>> = LazyLock::new(|| {
    let mut settings = vec![
        Setting::new(
            TONE,
            "Tone",
            Kind::Choice {
                choices: &[Choice { id: "light", label: "Light" }, Choice { id: "dark", label: "Dark" }],
                default: "light",
                show: Show::Segments,
            },
        )
        .with_keywords(&["theme", "appearance", "colors", "palette", "skin", "dark", "light", "mode", "night"]),
        Setting::new(
            CORNERS,
            "Corners",
            Kind::Choice {
                choices: &[
                    Choice { id: "square", label: "Square" },
                    Choice { id: "small", label: "Small" },
                    Choice { id: "round", label: "Round" },
                ],
                default: "small",
                show: Show::Dropdown,
            },
        )
        .in_section(&DETAILS)
        .with_keywords(&["theme", "appearance", "radius", "rounded", "edges", "shape", "skin"]),
        Setting::new(
            MOTION,
            "Motion",
            Kind::Choice {
                choices: &[
                    Choice { id: "follow", label: "Follow Reduce Motion" },
                    Choice { id: "on", label: "On" },
                    Choice { id: "off", label: "Off" },
                ],
                default: "follow",
                show: Show::Dropdown,
            },
        )
        .in_section(&DETAILS)
        .with_keywords(&["theme", "appearance", "animation", "animations", "reduce", "accessibility", "transitions"]),
    ];
    settings.extend(colors::settings());
    settings
});

/// The radius tokens `corners` (one of [`CORNERS`]' choices) gives: Small is the kit's own.
fn radius(corners: Option<Value>) -> rune_kit::Radius {
    match corners {
        Some(Value::Choice("square")) => rune_kit::Radius { xs: 0.0, sm: 0.0, md: 0.0, lg: 0.0, xl: 0.0 },
        Some(Value::Choice("round")) => rune_kit::Radius { xs: 4.0, sm: 7.0, md: 10.0, lg: 14.0, xl: 18.0 },
        _ => Kit::neutral(false).radius,
    }
}

/// What [`MOTION`] says; Follow, the default, is what an unset or unknown value means.
fn motion(value: Option<Value>) -> Motion {
    match value {
        Some(Value::Choice("on")) => Motion::On,
        Some(Value::Choice("off")) => Motion::Off,
        _ => Motion::Follow,
    }
}

impl Style for Phantom {
    fn id(&self) -> &'static str {
        "phantom"
    }

    fn name(&self) -> &'static str {
        "Phantom"
    }

    fn settings(&self) -> &'static [Setting] {
        &SETTINGS
    }

    /// It's whole by itself, and builds on nothing.
    fn build(&self, settings: &Values, _: Parent) -> Built {
        let dark = settings.get(TONE) == Some(Value::Choice("dark"));
        let mut tokens = Kit::neutral(dark);
        tokens.radius = radius(settings.get(CORNERS));
        let resolved = colors::apply(&mut tokens, settings);
        Built {
            colors: Colors::of(&tokens),
            grounds: Default::default(),
            spacing: spacing(),
            tokens,
            blocks: Blocks {
                icons: Rc::new(icons::icon),
                button: Rc::new(button::button),
                toggle: Rc::new(toggle::toggle),
                either: None,
                highlight: Rc::new(highlight::highlight),
                field: Rc::new(field::field),
                progress_bar: Rc::new(progress::bar),
                speed: Rc::new(kit::speed::plain),
                status_dot: status::block(),
                warning_sign: Rc::new(kit::warning::plain),
                tab_bar: Rc::new(tabs::tab_bar),
                band: Rc::new(kit::blocks::no_band),
                surface: surface::block(),
                text: text::block(),
                backdrop: backdrop::block(),
                divider: Rc::new(divider::divider),
                column_grip: Rc::new(column_grip::column_grip),
                page_cut: None,
                picture: Rc::new(picture::picture),
                picker: Rc::new(picker::picker),
                keys: None,
                notice: None,
            },
            motion: motion(settings.get(MOTION)),
            // It has nothing that never stops.
            power_saving: Default::default(),
            pane_motion: PANE_MOTION,
            row_motion: Default::default(),
            resolved,
        }
    }
}

/// Its settings at their defaults, in the Tone `dark` says.
pub fn values(dark: bool) -> Values {
    let mut settings = Values::defaults(&SETTINGS);
    settings.set(TONE, Value::Choice(if dark { "dark" } else { "light" }));
    settings
}

/// What the other styles build on ([`Parent`]): Phantom at its defaults, in the Tone `dark` says.
pub fn built(dark: bool) -> Built {
    PHANTOM.build(&values(dark), built)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use super::*;
    use crate::style::{Look, ThemeHalf};

    fn radii(corners: &str, dark: bool) -> [f32; 5] {
        let mut look = ThemeHalf::phantom(dark);
        assert!(look.settings.set(
            CORNERS,
            Value::Choice(match corners {
                "square" => "square",
                "round" => "round",
                _ => "small",
            })
        ));
        let r = Look::build(&look).ui.tokens().radius;
        [r.xs, r.sm, r.md, r.lg, r.xl]
    }

    #[test]
    fn small_is_the_kits_own_radii_and_the_default() {
        for dark in [false, true] {
            let kit = Kit::neutral(dark).radius;
            assert_eq!(radii("small", dark), [kit.xs, kit.sm, kit.md, kit.lg, kit.xl]);
            assert_eq!(Look::build(&ThemeHalf::phantom(dark)).ui.tokens().radius.md, kit.md);
        }
        assert_eq!(radii("small", false), [2.0, 4.0, 6.0, 8.0, 10.0]);
    }

    #[test]
    fn square_and_round_change_every_radius_token() {
        for dark in [false, true] {
            assert_eq!(radii("square", dark), [0.0; 5]);
            assert_eq!(radii("round", dark), [4.0, 7.0, 10.0, 14.0, 18.0]);
        }
    }

    /// A style that draws everything itself starts from the kit's neutral basis: the very tokens, lengths and
    /// motion Phantom has with nothing set, in both Tones.
    #[test]
    fn at_its_defaults_it_stands_on_the_kits_neutral_basis() {
        for dark in [false, true] {
            let (built, neutral) = (built(dark), kit::Tokens::neutral(dark));
            assert_eq!(format!("{:#?}", built.tokens), format!("{:#?}", neutral.kit), "dark: {dark}");
            assert_eq!(built.colors, neutral.colors, "dark: {dark}");
            assert_eq!(built.spacing, kit::style::Spacing::neutral());
            assert_eq!(built.motion, Motion::default());
        }
    }

    /// Whether a window drawn in `motion`'s look reduces motion, when the Mac does or doesn't.
    fn reduced(motion: &str, system: bool) -> bool {
        let mut look = ThemeHalf::phantom(false);
        assert!(look.settings.set(
            MOTION,
            Value::Choice(match motion {
                "on" => "on",
                "off" => "off",
                _ => "follow",
            })
        ));
        type Seen = (Rc<Look>, Rc<Cell<Option<bool>>>);
        let seen = Rc::new(Cell::new(None));
        let state = (Rc::new(Look::build(&look)), seen.clone());
        let view = |s: &Seen, cx: &mut rune::Cx<Seen>| {
            s.0.ui.motion(cx);
            s.1.set(Some(cx.is_reduced_motion()));
            rune::el()
        };
        let mut rt = rune::Runtime::new(state, view, (100.0, 100.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.set_system_reduced_motion(system);
        rt.frame(0.0);
        seen.get().expect("the view ran")
    }

    #[test]
    fn each_value_gives_its_rune_motion_state() {
        for system in [false, true] {
            assert!(!reduced("on", system), "On moves even when the Mac reduces motion (system {system})");
            assert!(reduced("off", system), "Off lands at once (system {system})");
        }
    }

    #[test]
    fn follow_is_the_macs_reduce_motion() {
        assert!(reduced("follow", true), "Follow with Reduce Motion on: no motion");
        assert!(!reduced("follow", false));
    }

    /// The default is Follow, and the look it builds touches nothing of Rune's state: as before.
    #[test]
    fn the_default_is_follow_and_the_same_as_before() {
        assert_eq!(motion(Values::defaults(&SETTINGS).get(MOTION)), Motion::Follow);
        assert_eq!(Motion::default(), Motion::Follow);
        for system in [false, true] {
            assert_eq!(Motion::Follow.reduced(system), system);
            let look = ThemeHalf::phantom(false);
            type Seen = (Rc<Look>, Rc<Cell<Option<bool>>>);
            let seen = Rc::new(Cell::new(None));
            let state = (Rc::new(Look::build(&look)), seen.clone());
            let view = |s: &Seen, cx: &mut rune::Cx<Seen>| {
                s.0.ui.motion(cx);
                s.1.set(Some(cx.is_reduced_motion()));
                rune::el()
            };
            let mut rt = rune::Runtime::new(state, view, (100.0, 100.0), rune::Env { system_dark: false, scale: 1.0 });
            rt.set_system_reduced_motion(system);
            rt.frame(0.0);
            assert_eq!(seen.get(), Some(system));
        }
    }
}
