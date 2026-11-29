//! The header seam: what each OS puts in the main window's header besides Phantom's toolbar.
//! Every OS shows the Mac's header, one band holding the window buttons and the toolbar, with no
//! title bar of the system's above it. What differs is behind [`WindowFrame`], one adapter each:
//!
//! | OS | the frame Rune gives the window | its window buttons | the main menu (☰) |
//! |---|---|---|---|
//! | macOS ([`Mac`]) | a transparent titlebar (`Chrome`) | the traffic lights, at the left | no: the menu bar |
//! | Linux ([`Gnome`]) | `App::titlebar`: no frame of the compositor's, resize edges | GNOME's, where its `button-layout` puts them | yes |
//! | Windows ([`Windows`]) | not built yet: the one Windows gap here | | |
//!
//! The band's layout ([`crate::views::toolbar::Band`]) is the same on every OS: it reads only the
//! [`Header`]. The window buttons sit where the OS puts them, in its order, in every theme: a
//! theme may restyle them one day, never move them.

use rune::{App, Cx};

use crate::model::Phantom;

/// One OS's way of framing the main window, so that its header band is Phantom's.
pub trait WindowFrame {
    /// The main window's app, with the frame that leaves the band to Phantom: a band `height`
    /// points tall, which only its free room moves.
    fn install(&self, app: App<Phantom>, height: f32) -> App<Phantom>;

    /// Where the window buttons are now, as the OS placed them (none in full screen).
    fn buttons(&self, cx: &Cx<Phantom>) -> Buttons;

    /// Whether the header has the main menu (☰), for want of a menu bar.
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

/// What the band holds besides the toolbar, as the view reads it each frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Header {
    pub buttons: Buttons,
    /// The main menu (☰): on the side away from the buttons.
    pub menu: bool,
}

impl Header {
    pub fn of(frame: &dyn WindowFrame, cx: &Cx<Phantom>) -> Header {
        Header { buttons: frame.buttons(cx), menu: frame.menu() }
    }
}

/// This OS's adapter.
pub fn os() -> Box<dyn WindowFrame> {
    #[cfg(target_os = "macos")]
    return Box::new(Mac);
    #[cfg(target_os = "windows")]
    return Box::new(Windows);
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    return Box::new(Gnome);
}

/// macOS: the toolbar runs under a transparent titlebar, the traffic lights at the band's left
/// (#33), and the menus are the menu bar's.
#[cfg(any(target_os = "macos", test))]
pub struct Mac;

#[cfg(any(target_os = "macos", test))]
impl WindowFrame for Mac {
    fn install(&self, app: App<Phantom>, _: f32) -> App<Phantom> {
        // Only the band's empty parts move the window.
        app.chrome(rune::Chrome { drag_regions: true, ..rune::Chrome::DEFAULT })
    }

    fn buttons(&self, cx: &Cx<Phantom>) -> Buttons {
        Buttons { side: Side::Left, width: cx.titlebar_inset() }
    }

    fn menu(&self) -> bool {
        false
    }
}

/// Linux: Rune's own frame where the compositor draws none (GNOME on Wayland): the window
/// buttons GNOME's `button-layout` names, at the side it puts them, drawn by Rune in GNOME's look;
/// resize edges; the band's free room moves the window, maximizes it on a double click and opens
/// the compositor's window menu on a right click. Where the compositor keeps its own frame (KDE,
/// Sway, X11) the band takes no buttons. There's no menu bar, so the header has the main menu, which
/// a tap of Alt or F10 opens (`views::header_menu`).
#[cfg(any(not(any(target_os = "macos", target_os = "windows")), test))]
pub struct Gnome;

#[cfg(any(not(any(target_os = "macos", target_os = "windows")), test))]
impl WindowFrame for Gnome {
    fn install(&self, app: App<Phantom>, height: f32) -> App<Phantom> {
        // Alt on its own reaches `on_key`, for the main menu.
        app.titlebar(rune::Titlebar::new(height)).modifier_keys()
    }

    fn buttons(&self, cx: &Cx<Phantom>) -> Buttons {
        let insets = cx.chrome_insets();
        match insets.leading > 0.0 {
            true => Buttons { side: Side::Left, width: insets.leading },
            false => Buttons { side: Side::Right, width: insets.trailing },
        }
    }

    fn menu(&self) -> bool {
        true
    }
}

/// WINDOWS GAP (docs/linux-parity.md, "Windows gaps"): Rune's `App::titlebar` draws Windows'
/// caption buttons at the band's right and keeps Aero Snap, so the adapter will be [`Gnome`]'s
/// with the buttons always at the right. Not built or tested yet.
#[cfg(target_os = "windows")]
pub struct Windows;

#[cfg(target_os = "windows")]
impl WindowFrame for Windows {
    fn install(&self, _: App<Phantom>, _: f32) -> App<Phantom> {
        unimplemented!("WINDOWS GAP: the header's frame (docs/linux-parity.md)")
    }

    fn buttons(&self, _: &Cx<Phantom>) -> Buttons {
        unimplemented!("WINDOWS GAP: the header's window buttons (docs/linux-parity.md)")
    }

    fn menu(&self) -> bool {
        unimplemented!("WINDOWS GAP: the header's main menu (docs/linux-parity.md)")
    }
}

/// Another OS's header, as a headless still shows it (`--scene header-…`): the room GNOME's
/// buttons take in Rune's frame, `layout` as GNOME's `button-layout` names them, and the main menu.
/// A run without a window draws no window buttons, so the still shows their room empty.
pub struct Still {
    pub buttons: Buttons,
}

impl Still {
    /// GNOME's `button-layout` (`close,minimize,maximize:`, `appmenu:close`): the side with close
    /// on it, else the one with more buttons, as Rune reads it.
    pub fn gnome(layout: &str) -> Still {
        let count = |names: &str| names.split(',').filter(|n| matches!(n.trim(), "close" | "minimize" | "maximize")).count();
        let (left, right) = layout.split_once(':').unwrap_or((layout, ""));
        let close = |names: &str| names.split(',').any(|n| n.trim() == "close");
        let side = if close(left) || (!close(right) && count(left) > count(right)) { Side::Left } else { Side::Right };
        let n = match side {
            Side::Left => count(left),
            Side::Right => count(right),
        };
        Still { buttons: Buttons { side, width: round_buttons(n) } }
    }
}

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

/// The room `n` of Rune's round buttons take from the window's edge: its padding, a 34 pt cell
/// each and 3 pt between (`caption::round_width` in Rune, which doesn't expose it). Only a still
/// uses this: a real window has Rune's own figure (`Cx::chrome_insets`).
fn round_buttons(n: usize) -> f32 {
    if n == 0 { 0.0 } else { 7.0 + 34.0 * n as f32 + 3.0 * (n - 1) as f32 }
}
