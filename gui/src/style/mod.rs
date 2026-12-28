//! Phantom's styles ([ADR 0004], [ADR 0011]): the list of them ([`styles`]) and what only this app asks of one
//! ([`AppStyle`]; what every style is, is the kit's, [`kit::style`]), the look one resolves to ([`Look`]), the
//! current theme with its two resolved looks (`theme`), and the saved Look Themes (`saved`).
//!
//! The look a style builds on is handed to it in one place ([`ThemeHalf::build`]): Phantom's. A style declares
//! nothing about the Appearance; which style half each Appearance shows is the theme's.
//!
//! Styles are built in: [`styles`] lists them, and `gui.json` names them by [`Style::id`].
//!
//! [ADR 0004]: ../../../docs/adr/0004-styles-override-building-blocks.md
//! [ADR 0011]: ../../../docs/adr/0011-look-themes.md

pub mod icon;
pub mod phantom;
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
use crate::ui::{Tokens, Ui};
use icon::GhostColors;
// What every style is, by the names the app's code has for it.
pub use kit::style::*;
use setting::{Resolved, Rgb, Values};
use theme::Appearance;

/// What only this app asks of a style, beside what the kit does ([`Style`]): each has an answer that does for most.
pub trait AppStyle: Style {
    /// The id of its App icon in the icons' manifest with `settings`, which "Follow theme" shows.
    fn app_icon(&self, _settings: &Values) -> &'static str {
        "phantom"
    }
    /// The App icons it draws from settings of their own (#417); most draw none.
    fn icons(&self) -> &'static [icon::StyleIcon] {
        &[]
    }
    /// The colors it gives Phantom's ghost where that icon follows the theme (#1484), in the icon
    /// of the `half` it's shown in, `resolved` being what its settings come to. With none, the
    /// ghost can't follow it there.
    fn icon_ghost(&self, _resolved: &Resolved, _half: Appearance) -> Option<GhostColors> {
        None
    }
    /// The screens it lays out itself with `settings`: only as a last resort.
    fn screens(&self, _settings: &Values) -> Screens {
        Screens::phantom()
    }
}

impl AppStyle for phantom::Phantom {
    fn icons(&self) -> &'static [icon::StyleIcon] {
        &icon::ghost::ICONS
    }

    /// Neutral, never the Accent: a tile of its Background, its Text for the ghost, and eyes of the
    /// tile's color, as if cut out of it.
    fn icon_ghost(&self, resolved: &Resolved, _: Appearance) -> Option<GhostColors> {
        let tile = resolved.color("background")?;
        Some(GhostColors { tile, ghost: resolved.color("text")?, eyes: tile })
    }
}

impl AppStyle for thieves::Thieves {
    /// In Light an off-white ghost with black eyes on a red tile, in Dark a red ghost with off-white
    /// eyes on a black one.
    fn icon_ghost(&self, _: &Resolved, half: Appearance) -> Option<GhostColors> {
        use thieves::palette::{black, paper, red};
        let [tile, ghost, eyes] = match half {
            Appearance::Light => [red(), paper(), black()],
            Appearance::Dark => [black(), red(), paper()],
        }
        .map(Rgb::of);
        Some(GhostColors { tile, ghost, eyes })
    }
}

#[cfg(all(debug_assertions, not(test)))]
impl AppStyle for standin::StandIn {
    fn app_icon(&self, _: &Values) -> &'static str {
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

impl ThemeHalf {
    /// Its style's look with its settings, on Phantom's: every style's parent in this app.
    pub fn build(&self) -> Built {
        self.style.build(&self.settings, phantom::built)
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
    /// The id of the style it's of.
    pub style: &'static str,
    pub ui: Ui,
    pub screens: Screens,
    /// As [`AppStyle::app_icon`].
    pub app_icon: &'static str,
    /// As [`Built::resolved`].
    pub resolved: Resolved,
}

impl Look {
    /// `look` as its style builds it.
    pub fn build(look: &ThemeHalf) -> Look {
        let built = look.build();
        let ui = Ui::new(
            Tokens { kit: built.tokens, colors: built.colors },
            built.grounds,
            built.spacing,
            built.blocks,
            (built.motion, built.power_saving, built.pane_motion, built.row_motion),
        );
        let (screens, app_icon) = (look.style.screens(&look.settings), look.style.app_icon(&look.settings));
        Look { style: look.style.id(), ui, screens, app_icon, resolved: built.resolved }
    }

    /// [`ThemeHalf::phantom`], resolved.
    #[cfg(test)]
    pub fn phantom(dark: bool) -> Look {
        Look::build(&ThemeHalf::phantom(dark))
    }
}

/// Every style there is.
pub fn styles() -> &'static [&'static dyn AppStyle] {
    // Phantom Thieves, begun (#1012), in every build: the work in progress shows as it goes.
    #[cfg(all(not(test), not(debug_assertions)))]
    static STYLES: [&dyn AppStyle; 2] = [&phantom::PHANTOM, &thieves::THIEVES];
    // A second style to see the editor's two lists with (#87), in debug builds only.
    #[cfg(all(not(test), debug_assertions))]
    static STYLES: [&dyn AppStyle; 3] = [&phantom::PHANTOM, &standin::STAND_IN, &thieves::THIEVES];
    // A second style, so tests meet a look that isn't Phantom's.
    #[cfg(test)]
    static STYLES: [&dyn AppStyle; 2] = [&phantom::PHANTOM, &tests::SAMPLE];
    #[cfg(test)]
    if BEGUN_LISTED.get() {
        static ALL: [&dyn AppStyle; 3] = [&phantom::PHANTOM, &tests::SAMPLE, &thieves::THIEVES];
        return &ALL;
    }
    &STYLES
}

#[cfg(test)]
thread_local! {
    /// [`styles`] lists [`begun`]'s too, on this thread, as the builds people run do.
    pub static BEGUN_LISTED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The styles begun but not whole (#1012): every build lists them in [`styles`], tests don't,
/// since their generated Settings steps read a button's label as one text, and a style's name
/// must fit Settings' Style dropdown. What every style must pass, they pass too.
#[cfg(test)]
pub fn begun() -> &'static [&'static dyn AppStyle] {
    static BEGUN: [&dyn AppStyle; 1] = [&thieves::THIEVES];
    &BEGUN
}

/// Hands every style's faces ([`Style::fonts`]) to Rune's text engine, once, whichever window draws first: Rune keeps
/// them for the process, and hands them to every window. A file Rune can't read is left out, and its names fall back
/// to the system's.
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
    for file in every.flat_map(|style| style.fonts()) {
        tx.add_font(*file);
    }
}

/// The style `gui.json` names `id`.
pub fn find(id: &str) -> Option<&'static dyn AppStyle> {
    styles().iter().copied().find(|style| style.id() == id)
}

#[cfg(test)]
pub(crate) mod tests;
