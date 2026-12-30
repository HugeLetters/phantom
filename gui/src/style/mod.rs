//! Phantom's styles ([ADR 0004], [ADR 0011]): the list of them ([`styles`]) and what only this app asks of one
//! ([`AppStyle`]; what every style is, is the kit's, [`kit::style`]), the look one resolves to ([`Look`]), the
//! current theme with its two resolved looks (`theme`), and the saved Look Themes (`saved`).
//!
//! The look a style builds on is handed to it in one place ([`ThemeHalf::build`]): Phantom's. A style declares
//! nothing about the Appearance; which style half each Appearance shows is the theme's.
//!
//! Styles are built in: [`styles`] lists them, and `gui.json` names them by [`Style::id`].
//!
//! [ADR 0004]: ../../../docs/adr/0004-themes-override-building-blocks.md
//! [ADR 0011]: ../../../docs/adr/0011-look-presets.md

pub mod icon;
#[cfg(any(debug_assertions, test))]
pub mod jose;
pub mod phantom;
pub mod reload;
pub mod saved;
#[cfg(all(debug_assertions, not(test)))]
pub mod standin;
pub mod theme;
pub mod thieves;

use std::fmt;
use std::rc::Rc;

use proto::TorrentInfo;
use rune::El;

use crate::model::Phantom;
use crate::ui::Ui;
use icon::IconColors;
use icon::ghost::{self, GHOST};
use icon::persona3;
// What every style is, by the names the app's code has for it.
pub use kit::style::*;
use setting::{Resolved, Values};
use theme::Appearance;

/// What only this app asks of a style, beside what the kit does ([`Style`]): each has an answer that does for most.
pub trait AppStyle: Style {
    /// The id of its App icon in the icons' manifest with `settings` in the `half` it's shown in, which "Follow theme"
    /// shows.
    fn app_icon(&self, _settings: &Values, _half: Appearance) -> &'static str {
        "phantom"
    }
    /// Registers the colors it gives App icons (#1701), a function for each icon. One it leaves out has nothing to follow in it.
    fn icon_colors(&self, _icons: &mut IconColors) {}
    /// The screens it lays out itself with `settings`: only as a last resort.
    fn screens(&self, _settings: &Values) -> Screens {
        Screens::phantom()
    }
}

impl AppStyle for phantom::Phantom {
    /// Neutral, never the Accent: a tile of its Background, its Text for the ghost, and eyes of the
    /// tile's color, as if cut out of it.
    fn icon_colors(&self, icons: &mut IconColors) {
        icons.register(&GHOST, |look| {
            let [tile, ghost] = ["background", "text"].map(|key| look.settings.color(key).expect("one of its colors"));
            ghost::Colors { tile, ghost, eyes: tile }
        });
    }
}

impl AppStyle for reload::Reload {
    fn app_icon(&self, _: &Values, _: Appearance) -> &'static str {
        self.app_icon
    }

    /// Persona 3's icons in its primary color, Phantom's ghost in colors of its own.
    fn icon_colors(&self, icons: &mut IconColors) {
        for icon in &persona3::ICONS {
            icons.register(icon, |look| persona3::Colors { primary: look.settings.color(reload::PRIMARY).expect("one of its colors") });
        }
        icons.register(&GHOST, |look| {
            let [tile, ghost, eyes] = reload::GHOST.map(|key| look.settings.color(key).expect("one of its colors"));
            ghost::Colors { tile, ghost, eyes }
        });
    }
}

#[cfg(any(debug_assertions, test))]
impl AppStyle for jose::Jose {}

#[cfg(all(debug_assertions, not(test)))]
impl AppStyle for standin::StandIn {
    fn app_icon(&self, _: &Values, _: Appearance) -> &'static str {
        "dark-hour"
    }
}

/// The details pane of the torrent shown. It takes the app: its files' table reaches its state
/// and handlers through it, and the shape the window leaves it (its header's lines, its width).
pub type DetailsScreen = Rc<dyn Fn(&Phantom, &Ui, &TorrentInfo, crate::views::PaneShape) -> El>;

/// The command palette (#33), while it's open: what it draws goes into the overlays' layer. Its
/// third argument is the window's size, when known.
pub type PaletteScreen = Rc<dyn Fn(&Phantom, &Ui, Option<(f32, f32)>, &mut Vec<El>)>;

/// The screens a style may lay out itself, built like its blocks. One of its own shows the same data, or less,
/// never something else.
#[derive(Clone)]
pub struct Screens {
    pub details: DetailsScreen,
    pub palette: PaletteScreen,
}

impl Screens {
    /// The screens as `views` lays them out.
    pub fn phantom() -> Screens {
        Screens { details: Rc::new(crate::views::details_pane), palette: Rc::new(crate::views::palette::overlay) }
    }
}

/// A style with its settings, as one Appearance shows it.
#[derive(Clone)]
pub struct ThemeHalf {
    pub style: &'static dyn AppStyle,
    /// Values for `style`'s settings.
    pub settings: Values,
}

impl PartialEq for ThemeHalf {
    fn eq(&self, other: &Self) -> bool {
        self.style.id() == other.style.id() && self.settings == other.settings
    }
}

impl fmt::Debug for ThemeHalf {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let settings: Vec<_> = self.settings.iter().map(|(s, v)| (s.key, v)).collect();
        f.debug_struct("ThemeLook").field("theme", &self.style.id()).field("settings", &settings).finish()
    }
}

#[cfg(test)]
thread_local! {
    /// How many times a style half was built, for its look or for a color of it.
    pub static BUILT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl ThemeHalf {
    /// Its style's look with its settings, on Phantom's: every style's parent in this app.
    pub fn build(&self) -> Built {
        #[cfg(test)]
        BUILT.set(BUILT.get() + 1);
        self.style.build(&self.settings, phantom::built)
    }

    /// As [`AppStyle::app_icon`], shown as `half`.
    pub fn app_icon(&self, half: Appearance) -> &'static str {
        self.style.app_icon(&self.settings, half)
    }

    /// What its style works its settings out to be, for Settings: each color, and the warnings.
    pub fn resolved(&self) -> Resolved {
        self.build().resolved
    }

    /// Phantom in the Tone `dark` says.
    pub fn phantom(dark: bool) -> ThemeHalf {
        ThemeHalf { style: &phantom::PHANTOM, settings: phantom::values(dark) }
    }

    /// `style` at its defaults.
    #[cfg(test)]
    pub fn defaults(style: &'static dyn AppStyle) -> ThemeHalf {
        ThemeHalf { style, settings: Values::defaults(style.settings()) }
    }
}

/// A style half resolved: what the views draw with.
pub struct Look {
    pub ui: Ui,
    pub screens: Screens,
    /// As [`Built::resolved`].
    pub resolved: Resolved,
    /// As [`AppStyle::icon_colors`] registers them.
    pub icon_colors: IconColors,
}

impl Look {
    /// `look` as its style builds it.
    pub fn build(look: &ThemeHalf) -> Look {
        let mut built = look.build();
        let resolved = std::mem::take(&mut built.resolved);
        let screens = look.style.screens(&look.settings);
        let mut icon_colors = IconColors::default();
        look.style.icon_colors(&mut icon_colors);
        Look { ui: Ui::of(built), screens, resolved, icon_colors }
    }

    /// [`ThemeHalf::phantom`], resolved.
    #[cfg(test)]
    pub fn phantom(dark: bool) -> Look {
        Look::build(&ThemeHalf::phantom(dark))
    }
}

/// Every style there is.
pub fn styles() -> &'static [&'static dyn AppStyle] {
    // Phantom Thieves (#1012) and Persona 3 Reload's two (#12), begun, in every build: the work in progress shows as it
    // goes.
    #[cfg(all(not(test), not(debug_assertions)))]
    static STYLES: [&dyn AppStyle; 4] = [&phantom::PHANTOM, &thieves::THIEVES, &reload::FULL_MOON, &reload::DARK_HOUR];
    // In debug builds only: a second style to see the editor's two lists with (#87), and Jose's shop (#1324), begun, until
    // the user takes it.
    #[cfg(all(not(test), debug_assertions))]
    static STYLES: [&dyn AppStyle; 6] =
        [&phantom::PHANTOM, &standin::STAND_IN, &thieves::THIEVES, &reload::FULL_MOON, &reload::DARK_HOUR, &jose::JOSE];
    // A second style, so tests meet a look that isn't Phantom's.
    #[cfg(test)]
    static STYLES: [&dyn AppStyle; 2] = [&phantom::PHANTOM, &tests::SAMPLE];
    #[cfg(test)]
    if BEGUN_LISTED.get() {
        static ALL: [&dyn AppStyle; 6] =
            [&phantom::PHANTOM, &tests::SAMPLE, &thieves::THIEVES, &reload::FULL_MOON, &reload::DARK_HOUR, &jose::JOSE];
        return &ALL;
    }
    &STYLES
}

#[cfg(test)]
thread_local! {
    /// [`styles`] lists [`begun`]'s too, on this thread, as the builds people run do.
    pub static BEGUN_LISTED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The styles begun but not whole (#1012, #12, #1324): the builds that have them list them in [`styles`], tests don't,
/// since their generated Settings steps read a button's label as one text, and a style's name
/// must fit Settings' Style dropdown. What every style must pass, they pass too.
#[cfg(test)]
pub fn begun() -> &'static [&'static dyn AppStyle] {
    static BEGUN: [&dyn AppStyle; 4] = [&thieves::THIEVES, &reload::FULL_MOON, &reload::DARK_HOUR, &jose::JOSE];
    &BEGUN
}

/// Hands every style's faces ([`Style::fonts`]) to Rune's text engine, once, whichever window draws first: Rune keeps
/// them for the process, and hands them to every window. A file two styles share is handed over once. A file Rune can't
/// read is left out, and its names fall back to the system's.
pub fn add_fonts(tx: &mut rune::Tx) {
    thread_local! {
        static DONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    if DONE.replace(true) {
        return;
    }
    let every = styles().iter();
    #[cfg(test)]
    let every = every.chain(begun());
    let mut handed = Vec::new();
    for file in every.flat_map(|style| style.fonts()) {
        if !handed.contains(&file.as_ptr()) {
            handed.push(file.as_ptr());
            tx.add_font(*file);
        }
    }
}

/// The style `gui.json` names `id`.
pub fn find(id: &str) -> Option<&'static dyn AppStyle> {
    styles().iter().copied().find(|style| style.id() == id)
}

#[cfg(test)]
pub(crate) mod tests;
