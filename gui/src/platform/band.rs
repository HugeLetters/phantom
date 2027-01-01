//! The band seam: what each OS puts in the main window's band besides Phantom's toolbar. Every OS
//! shows the Mac's band, one holding the window buttons and the toolbar, with no title bar of the
//! system's above it. What differs is behind [`WindowFrame`], one adapter each:
//!
//! | OS | the frame Rune gives the window | its window buttons | the main menu (☰) |
//! |---|---|---|---|
//! | macOS ([`Mac`]) | a transparent titlebar (`Chrome`) | the traffic lights, at the left | no: the menu bar |
//! | Linux ([`Linux`]) | `App::titlebar`: Rune's own frame where the compositor draws none (resize edges), else the system's | with Rune's frame, GNOME's, where its `button-layout` puts them; with the system's, its own | yes |
//! | Windows ([`Windows`]) | `App::titlebar`: Rune's own frame | minimize, maximize and close, at the right | yes |
//!
//! The band's layout ([`crate::views::toolbar::Band`]) is the same on every OS: it reads only the
//! [`Ends`]. The window buttons keep the OS's order, and on the Mac sit centred in the band
//! (`ui::titlebar`), in every style: a style may restyle them one day, never move them.

use rune::{App, Cx};

use crate::model::Phantom;

/// One OS's way of framing the main window, so that its band is Phantom's.
pub trait WindowFrame {
    /// The main window's app, with the frame that leaves the band to Phantom: a band `height`
    /// points tall, which only its free room moves.
    fn install(&self, app: App<Phantom>, height: f32) -> App<Phantom>;

    /// Where the window buttons are now, as the OS placed them (none in full screen).
    fn buttons(&self, cx: &Cx<Phantom>) -> Buttons;

    /// Whether the band has the main menu (☰), for want of a menu bar.
    fn menu(&self) -> bool;
}

/// Which side of the band.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    pub fn other(self) -> Side {
        match self {
            Side::Left => Side::Right,
            Side::Right => Side::Left,
        }
    }
}

/// The window buttons in the band: the side the OS puts them at and the room they take from that
/// edge of the window, in points. Zero wide where there are none.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Buttons {
    pub side: Side,
    pub width: f32,
}

/// What the OS puts at the band's two ends besides the toolbar, as the view reads it each frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ends {
    pub buttons: Buttons,
    /// The main menu (☰): on the side away from the buttons.
    pub menu: bool,
}

impl Ends {
    pub fn of(frame: &dyn WindowFrame, cx: &Cx<Phantom>) -> Ends {
        Ends { buttons: frame.buttons(cx), menu: frame.menu() }
    }
}

/// Windows, in Settings: the room its band gives up at the right, for what's centred in it (`key`) to end `gap` before the
/// window buttons. Nothing where it does anyway. Elsewhere the buttons never reach it.
pub fn aside<S>(cx: &mut Cx<S>, key: &str, gap: f32) -> f32 {
    if cfg!(not(target_os = "windows")) {
        return 0.0;
    }
    let wide = cx.layout_size(key).map_or(0.0, |[w, _]| w);
    let free = cx.window_size().0 - cx.chrome_insets().trailing - gap;
    (cx.window_size().0 + wide - 2.0 * free).max(0.0)
}

/// Windows: the window buttons' symbols in the color of the words on `ui`'s window, as a style's light half may be dark.
/// Elsewhere they're the system's business.
pub fn symbols<S>(cx: &mut Cx<S>, ui: &crate::ui::Ui) {
    if cfg!(target_os = "windows") {
        cx.caption_color(ui.tokens().c.text_base);
    }
}

/// This OS's adapter.
pub fn os() -> Box<dyn WindowFrame> {
    #[cfg(target_os = "macos")]
    return Box::new(Mac);
    #[cfg(target_os = "windows")]
    return Box::new(Windows);
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    return Box::new(Linux::new());
}

/// macOS: the toolbar runs under a transparent titlebar, the traffic lights at the band's left
/// (#33), and the menus are the menu bar's.
#[cfg(any(target_os = "macos", test))]
pub struct Mac;

#[cfg(any(target_os = "macos", test))]
impl WindowFrame for Mac {
    fn install(&self, app: App<Phantom>, height: f32) -> App<Phantom> {
        // Only the band's empty parts move the window; the lights are centred in it (`ui::titlebar`).
        app.titlebar(crate::ui::titlebar(height, 1.0))
    }

    fn buttons(&self, cx: &Cx<Phantom>) -> Buttons {
        Buttons { side: Side::Left, width: cx.titlebar_inset() }
    }

    fn menu(&self) -> bool {
        false
    }
}

/// Linux, whichever desktop: Rune's own frame where the compositor leaves the window's decorations
/// to the client, and the system's where it draws them. Rune decides from the Wayland protocol, once
/// per process: its own frame only on Wayland and only when the compositor offers no
/// `zxdg_decoration_manager_v1` (GNOME's Mutter, Weston, niri by default); everywhere else (KDE,
/// sway, Hyprland, X11) the window keeps the system's frame, and
/// `RUNE_LINUX_FRAME=0` forces that on Wayland (docs/research/linux-desktops-header.md).
///
/// - **Rune's frame:** the window buttons the portal's GNOME `button-layout` names (minimize,
///   maximize, close at the right when none says), at the side it puts them, drawn by Rune; resize
///   edges; the band's free room moves the window, maximizes it on a double click and opens the
///   compositor's window menu on a right click.
/// - **The system's frame:** above the band, with its own buttons; the band takes none and the ☰ is
///   at its start.
///
/// There's no menu bar, so the band has the main menu, which a tap of Alt or F10 opens
/// (`views::main_menu`). The ☰ stays on the side away from where the buttons are, or were: in
/// full screen Rune reports no insets at all, so the side last seen with buttons is kept
/// (`side`), and a window that opens in full screen has seen none yet.
#[cfg(any(not(any(target_os = "macos", target_os = "windows")), test))]
pub struct Linux {
    /// The side the buttons were last at; the right, where none were yet (the default layout's).
    side: std::cell::Cell<Side>,
}

#[cfg(any(not(any(target_os = "macos", target_os = "windows")), test))]
impl Linux {
    pub fn new() -> Self {
        Self { side: std::cell::Cell::new(Side::Right) }
    }
}

#[cfg(any(not(any(target_os = "macos", target_os = "windows")), test))]
impl WindowFrame for Linux {
    fn install(&self, app: App<Phantom>, height: f32) -> App<Phantom> {
        // Alt on its own reaches `on_key`, for the main menu.
        app.titlebar(rune::Titlebar::new(height)).modifier_keys()
    }

    fn buttons(&self, cx: &Cx<Phantom>) -> Buttons {
        let insets = cx.chrome_insets();
        let (side, width) = match (insets.leading > 0.0, insets.trailing > 0.0) {
            (true, _) => (Side::Left, insets.leading),
            (false, true) => (Side::Right, insets.trailing),
            // The system's frame, or full screen: no buttons now, at the side they were.
            (false, false) => (self.side.get(), 0.0),
        };
        self.side.set(side);
        Buttons { side, width }
    }

    fn menu(&self) -> bool {
        true
    }
}

/// Windows: Rune's own frame, with Windows' minimize, maximize and close at the right, as tall as the band at any zoom, and
/// Windows' snap layouts over maximize; the band's free room moves the window, maximizes it on a double click and opens its
/// menu on a right click. None of the three in full screen. There's no menu bar, so the band has the main menu, as [`Linux`]'s.
#[cfg(any(target_os = "windows", test))]
pub struct Windows;

#[cfg(any(target_os = "windows", test))]
impl WindowFrame for Windows {
    fn install(&self, app: App<Phantom>, height: f32) -> App<Phantom> {
        // Alt on its own reaches `on_key`, for the main menu.
        app.titlebar(rune::Titlebar::new(height)).modifier_keys()
    }

    fn buttons(&self, cx: &Cx<Phantom>) -> Buttons {
        Buttons { side: Side::Right, width: cx.chrome_insets().trailing }
    }

    fn menu(&self) -> bool {
        true
    }
}

#[cfg(feature = "headless")]
/// Another OS's band, as a headless still shows it (`--scene band-linux…`): the room GNOME's
/// buttons take in Rune's frame, `layout` as GNOME's `button-layout` names them, and the main menu.
/// A run without a window draws no window buttons, so the still shows their room empty.
pub struct Still {
    pub buttons: Buttons,
}

#[cfg(feature = "headless")]
impl Still {
    /// GNOME's `button-layout` (`close,minimize,maximize:`, `appmenu:close`) as Rune reads it:
    /// the buttons sit together on the side with close on it, else the side with more of them; a
    /// button's second mention is skipped; a layout splitting them across both sides (for
    /// example `close:minimize,maximize`) draws that one side's only.
    ///
    /// **A copy of Rune's `ButtonLayout::parse`** (`crates/rune-el/src/runtime_pods/titlebar/linux.rs`,
    /// `ButtonLayout::from_sides`, rev `c136049`), which Rune keeps `pub(crate)`. Recheck it when Rune is
    /// updated.
    pub fn gnome(layout: &str) -> Still {
        let (left, right) = layout.split_once(':').unwrap_or((layout, ""));
        let mut seen: Vec<&str> = Vec::new();
        let [left, right] = [left, right].map(|names| {
            let buttons = names.split(',').map(str::trim).filter(|n| matches!(*n, "minimize" | "maximize" | "close"));
            buttons
                .filter(|n| {
                    !seen.contains(n) && {
                        seen.push(n);
                        true
                    }
                })
                .collect::<Vec<_>>()
        });
        let close = |side: &[&str]| side.contains(&"close");
        let leading = close(&left) || (!close(&right) && left.len() > right.len());
        let (side, shown) = if leading { (Side::Left, left) } else { (Side::Right, right) };
        Still { buttons: Buttons { side, width: round_buttons(shown.len()) } }
    }
}

#[cfg(feature = "headless")]
impl Still {
    /// A window that keeps the system's frame (KDE, sway, X11): no window buttons in the band, the
    /// ☰ at its start. A still draws no frame of the system's.
    pub fn system() -> Still {
        Still { buttons: Buttons { side: Side::Right, width: 0.0 } }
    }
}

#[cfg(feature = "headless")]
impl WindowFrame for Still {
    fn install(&self, app: App<Phantom>, _: f32) -> App<Phantom> {
        app
    }

    fn buttons(&self, _: &Cx<Phantom>) -> Buttons {
        self.buttons
    }

    fn menu(&self) -> bool {
        true
    }
}

#[cfg(feature = "headless")]
/// The room `n` of Rune's round buttons take from the window's edge: its padding, a 34 pt cell
/// each and 3 pt between. **A copy of Rune's `caption::round_width`**
/// (`crates/rune-el/src/runtime_pods/titlebar/caption.rs`, and the `ROUND_PAD`, `ROUND_CELL`
/// and `ROUND_GAP` constants there, rev `591bc51`), which is `pub(super)`, at a whole-pixel
/// scale (a still's is 2); recheck it when Rune is updated. Only a still uses this: a real
/// window has Rune's own figure (`Cx::chrome_insets`).
fn round_buttons(n: usize) -> f32 {
    if n == 0 { 0.0 } else { 7.0 + 34.0 * n as f32 + 3.0 * (n - 1) as f32 }
}
