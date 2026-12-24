//! The Surface, a kit part ([design/ui-kit.md](../../../design/ui-kit.md) §2, part 2): the frame
//! something is drawn in over the window. A dialog's or a Settings sheet's so far; menus,
//! popovers and tooltips are still their own.
//!
//! A style's surface block ([`Surface`], [ADR 0016]) gets the pieces, places them and draws the
//! panel, the title, the × and the scrim. Phantom's behaviour comes in the [`SurfaceWiring`]:
//! Escape, the focus kept inside, what × does, what a screen reader hears. The block also says how
//! much of the window its frame leaves ([`Room`]), worked out by the code that draws it, and the
//! tokens of what's on it ([`Ui::on_surface`]). [`phantom`] is Phantom's own.
//!
//! [ADR 0016]: ../../../docs/adr/0016-styles-build-input-blocks.md

use std::borrow::Cow;
use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use rune::{BoolHandler, El, KeyEvent, Tx, TxHandler, col, el, row, text};
use rune_kit::{ControlSize, IconButton, IconButtonVariant, Kit, popover};

use super::Ui;
use super::layer::{Hung, SCRIM};
use super::wiring::{ButtonWiring, Flags, Parts, Press, Tracked, handler};
use crate::style::Colors;

/// How far over the page a surface is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// A dialog or a sheet: the window under it takes nothing.
    Modal,
}

/// Which of Phantom's surfaces it is, for Phantom's own block alone: each still draws as it did
/// before the kit. Every other style ignores it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfacePlace {
    Dialog,
    /// Over Settings: a theme's editor, the App icon's tiles.
    Sheet,
}

/// What a style's surface block draws from.
pub struct SurfaceData<'a> {
    /// The dialog's name; its elements are `<key>-dialog`, `<key>-title`. The key of
    /// its local state ([`Ui::local`]) too: the dialog that asks about one file after another is
    /// one surface until the last.
    pub key: &'a str,
    #[allow(dead_code, reason = "one level so far")]
    pub level: Level,
    pub place: SurfacePlace,
    /// The window it's over, when known.
    pub window: Option<(f32, f32)>,
    /// What the window keeps free at its top: Settings' title band, which holds the traffic lights.
    pub top: f32,
    /// The widest it gets, by Phantom's frame.
    pub width: f32,
    pub title: &'a str,
    /// Where in the title a file's or torrent's name is: what a style cuts when it's too long.
    pub name_in_title: Option<Range<usize>>,
    /// How far gone it is, where its style has an exit ([`Surface::exit`]): 0 while it's open, up to 1.
    pub gone: f32,
}

/// What a surface holds, as the screen built it with the surface's own look ([`Ui::on_surface`]).
#[derive(Clone)]
pub struct SurfaceParts {
    /// A sheet's scrolls, and has the padding `s7` at its sides, inside what it clips.
    pub body: El,
    pub buttons: El,
}

/// What a surface's frame leaves of the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    /// How wide the body is.
    pub width: f32,
    /// How much of the window's height the frame, the title and one row of buttons take, with
    /// what stays free around them.
    pub taken: f32,
}

/// What a style's scrim draws from.
pub struct ScrimData {
    pub place: SurfacePlace,
    /// The window it covers, when known.
    pub window: Option<(f32, f32)>,
    /// How far gone it is, as [`SurfaceData::gone`].
    pub gone: f32,
}

/// Draws the scrim, one per window under all its modals ([`super::layer`]): it comes with the first,
/// stays as it is while one takes another's place, and leaves with the last.
pub type DrawScrim = Rc<dyn Fn(&Ui, &ScrimData) -> El>;
/// Draws a surface: every element but the scrim, from the bottom up.
pub type DrawSurface = Rc<dyn Fn(&Ui, &SurfaceData, SurfaceParts, &SurfaceWiring) -> Vec<El>>;
/// How much room the frame that [`DrawSurface`] draws for the same data leaves.
pub type SurfaceRoom = Rc<dyn Fn(&Ui, &SurfaceData) -> Room>;

/// The colors and fonts of what's on a surface, where they aren't the window's.
#[derive(Clone)]
pub struct SurfaceTokens {
    pub tokens: Kit,
    pub colors: Colors,
}

/// A style's surface block, whole: its frame, the room that leaves, and the tokens of what's on it.
#[derive(Clone)]
pub struct Surface {
    pub draw: DrawSurface,
    pub scrim: DrawScrim,
    pub room: SurfaceRoom,
    pub tokens: Option<Rc<SurfaceTokens>>,
    /// How many seconds it's drawn for as it leaves ([`Ui::with_exit`]); `None` leaves by Rune's exit,
    /// if `draw` sets any.
    pub exit: Option<f32>,
}

impl Surface {
    /// Phantom's.
    pub(super) fn phantom() -> Surface {
        Surface { draw: Rc::new(phantom), scrim: Rc::new(phantom_scrim), room: Rc::new(phantom_room), tokens: None, exit: None }
    }
}

/// Puts a behaviour on an element.
type Wire = Rc<dyn Fn(El) -> El>;

/// A surface's behaviour, for the block that draws it.
pub struct SurfaceWiring {
    panel: Wire,
    close: Close,
    hung: Rc<Hung>,
}

/// What a surface's × is wired to.
enum Close {
    /// It has none.
    None,
    Live(ButtonWiring, Wire),
    /// The surface is leaving: the × is drawn as it was.
    Leaving(Flags),
}

impl SurfaceWiring {
    /// Puts the surface's behaviour on `el`, which holds all of it but the scrim: its key and role,
    /// the focus kept inside, Escape, its keys.
    pub fn panel(&self, el: El) -> El {
        (self.panel)(el)
    }

    /// The × that `draw` builds from what it's doing now, with its behaviour on it. `None` for a surface
    /// without one: a sheet has Done.
    pub fn close(&self, draw: impl FnOnce(Flags) -> El) -> Option<El> {
        match &self.close {
            Close::None => None,
            Close::Live(button, returns) => Some(returns(button.attach(draw(button.flags())))),
            Close::Leaving(flags) => Some(draw(*flags)),
        }
    }

    /// The surface's content is drawn this opaque now, and so is what's anchored in it: a popup is one
    /// object with its sheet. It scales with it too where the style scales the surface by `El::scale`.
    /// For a style whose surface has an exit.
    pub fn shows(&self, opacity: f32) {
        self.hung.opacity.set(opacity);
    }

    /// This for the surface as it leaves: it keeps its key, so what's in it stays itself to Rune, and
    /// does nothing.
    fn leaving(&self, key: String) -> SurfaceWiring {
        let close = match &self.close {
            Close::None => Close::None,
            Close::Live(button, _) => Close::Leaving(button.flags()),
            Close::Leaving(flags) => Close::Leaving(*flags),
        };
        SurfaceWiring { panel: Rc::new(move |el| el.key(key.clone())), close, hung: self.hung.clone() }
    }

    /// Makes `el`, drawn past the panel's box, take the pointer as the panel does.
    pub fn reach(&self, el: El) -> El {
        el.chain_on_hover_change_handler(BoolHandler::any(|_, _| {}))
    }
}

/// Hears a key pressed in the surface; whether it took it.
type OnKey<S> = Rc<dyn Fn(&mut S, &KeyEvent, &mut Tx) -> bool>;

/// What a dialog or a sheet does, for [`Ui::surface`].
pub(super) struct Acts<S> {
    /// Escape, and × where it has one.
    pub on_close: Rc<dyn Fn(&mut S)>,
    pub on_key: OnKey<S>,
}

impl Ui {
    /// This `Ui` for what sits on a surface: in the surface's own tokens where the look's surface
    /// has any (Phantom Thieves' off-white on its grey slabs), else this one as it is.
    pub fn on_surface(&self, _: Level) -> Cow<'_, Ui> {
        match &self.blocks.surface.tokens {
            None => Cow::Borrowed(self),
            Some(own) => Cow::Owned(Ui { k: own.tokens.clone(), colors: own.colors.clone(), ..self.clone() }),
        }
    }

    /// What the look's frame for `data` leaves.
    pub(super) fn surface_room(&self, data: &SurfaceData) -> Room {
        (self.blocks.surface.room)(self, data)
    }

    /// A surface drawn as the look draws it, with its behaviour, on `layer`, the window's overlays.
    /// What's pushed there after it is over it, and goes where it goes.
    pub(super) fn surface<S: 'static>(&self, data: &SurfaceData, parts: SurfaceParts, acts: Acts<S>, layer: &mut Vec<El>) {
        let Acts { on_close, on_key } = acts;
        let sheet = data.place == SurfacePlace::Sheet;
        let key = key_of(data);
        let label = sheet.then(|| data.title.to_owned());
        let dismiss = on_close.clone();
        let panel: Wire = Rc::new(move |el| {
            let (dismiss, on_key) = (dismiss.clone(), on_key.clone());
            let el = el.key(key.clone()).role("dialog");
            let el = match &label {
                // A dialog's title is in it as text.
                None => el.on_key(move |s: &mut S, ev: &KeyEvent, tx: &mut Tx| on_key(s, ev, tx)),
                Some(label) => el.label(label.clone()),
            };
            el.modal(true, move |s: &mut S| dismiss(s)).modal_click_outside(false)
        });
        let close = (!sheet).then(|| {
            let (press, kit) = (on_close.clone(), on_close.clone());
            let parts = Parts {
                key: "close".to_owned(),
                label: "Close".to_owned(),
                disabled: false,
                press: Some(TxHandler::new(move |s: &mut S, _: &mut Tx| press(s))),
                when_disabled: None,
                first_focus: false,
                tab_stop: false,
                default: false,
            };
            let kit = Press::new(Some(handler(move |s: &mut S, _: &mut Tx| kit(s))));
            let button = ButtonWiring::new(kit, parts, self.local::<Tracked>("close"), self.locals.clone());
            // With the focus, Return presses it, rather than the dialog's own default.
            let returns: Wire = Rc::new(move |el| {
                let on_close = on_close.clone();
                el.on_key(move |s: &mut S, ev: &KeyEvent, _: &mut Tx| {
                    let enter = matches!(ev.key, rune::Key::Enter) && ev.mods == rune::Mods::default();
                    if enter {
                        on_close(s);
                    }
                    enter
                })
            });
            Close::Live(button, returns)
        });
        let hung = Hung::on(data);
        let wiring = SurfaceWiring { panel, close: close.unwrap_or(Close::None), hung: hung.clone() };
        let surface = &self.blocks.surface;
        match surface.exit {
            None => self.modal(data, layer, None, || (surface.draw)(self, data, parts, &wiring)),
            Some(takes) => self.modal(data, layer, Some(hung), || self.leaves_by_itself(data, parts, wiring, takes)),
        }
    }

    /// The surface in a style that draws its exit: kept with everything it's drawn from, as the model
    /// has let go of it by then, and its behaviour on it only while it's open.
    fn leaves_by_itself(&self, data: &SurfaceData, parts: SurfaceParts, wiring: SurfaceWiring, takes: f32) -> Vec<El> {
        let (ui, key, title) = (self.clone(), data.key.to_owned(), data.title.to_owned());
        let &SurfaceData { level, place, window, top, width, .. } = data;
        let name = data.name_in_title.clone();
        let leaving = wiring.leaving(key_of(data));
        let open = Cell::new(Some(wiring));
        self.with_exit(&format!("{key}\u{0}surface"), takes, move |gone| {
            let data = SurfaceData { key: &key, level, place, window, top, width, title: &title, name_in_title: name.clone(), gone };
            let draw = |wiring: &SurfaceWiring| (ui.blocks.surface.draw)(&ui, &data, parts.clone(), wiring);
            match open.take() {
                Some(open) => draw(&open),
                None => draw(&leaving).into_iter().chain([leaving.hung.draw()]).collect(),
            }
        })
    }
}

/// The key of the element that holds all of a surface but its scrim.
fn key_of(data: &SurfaceData) -> String {
    format!("{}-{}", data.key, if data.place == SurfacePlace::Sheet { "sheet" } else { "dialog" })
}

/// Phantom's frame, each [`SurfacePlace`] as before the kit.
fn phantom(ui: &Ui, data: &SurfaceData, parts: SurfaceParts, wiring: &SurfaceWiring) -> Vec<El> {
    match data.place {
        SurfacePlace::Dialog => phantom_dialog(ui, data, parts, wiring),
        SurfacePlace::Sheet => phantom_sheet(ui, data, parts, wiring),
    }
}

/// Two lines of a dialog's title, and its row of buttons.
const TITLE_LINE: f32 = 20.0;
const BUTTONS: f32 = 28.0;

fn phantom_room(ui: &Ui, data: &SurfaceData) -> Room {
    let s7 = ui.spacing.s7;
    Room {
        width: data.window.map_or(data.width, |(w, _)| data.width.min(w - 2.0 * s7)) - 2.0 * s7,
        // The margin and the padding, over and under; the title; the gaps round the body.
        taken: 4.0 * s7 + 2.0 * TITLE_LINE + 2.0 * ui.spacing.dialog_gap + BUTTONS,
    }
}

/// In Dark it's lighter than the window, with a hairline border, so it stands out from what it covers.
fn phantom_dialog(ui: &Ui, data: &SurfaceData, parts: SurfaceParts, wiring: &SurfaceWiring) -> Vec<El> {
    let k = &ui.k;
    let c = &k.c;
    let key = data.key;
    let dismiss = wiring.close(|_| {
        IconButton::new(k.glyph.close)
            .variant(IconButtonVariant::Ghost)
            .control_size(ControlSize::Regular)
            .label("Close")
            .build(k)
            .size(ui.spacing.dismiss, ui.spacing.dismiss)
    });
    let title = text(data.title.to_owned()).key(format!("{key}-title")).font(k.ty.ui_medium.lh(TITLE_LINE)).color(c.text_base).wrap();
    let head = row()
        .key("header")
        .w_full()
        .gap(ui.spacing.s6)
        .items_start()
        .child(col().grow(1.0).min_w(0.0).child(title))
        .children(dismiss.map(|x| x.mt(-2.0).mr(-2.0)));
    let panel = col()
        .w_full()
        .max_w(data.width)
        .padding(ui.spacing.s7)
        .gap(ui.spacing.dialog_gap)
        .child(head)
        .child(parts.body)
        .child(parts.buttons);
    // Dark: a wash of the text's color over the raised surface, lifting it off the window.
    let panel = match ui.colors.dialog_wash {
        Some(wash) => panel.radius(k.radius.lg).fill(wash),
        None => panel,
    };
    let panel = popover::raised(k, wiring.panel(panel), k.radius.lg);
    let panel = match ui.colors.dialog_fill {
        Some(fill) => panel.fill(fill),
        None => panel,
    };
    let panel = panel.border(1.0, ui.colors.dialog_edge).token_motion(k.motion.overlay);
    vec![el().key(format!("{key}-layer")).absolute(0.0, 0.0).w_full().h_full().padding(ui.spacing.s7).center().child(panel)]
}

fn phantom_scrim(ui: &Ui, data: &ScrimData) -> El {
    let scrim = el().key(SCRIM).absolute(0.0, 0.0).w_full().h_full().fill(ui.k.c.scrim).a11y_hidden();
    match data.place {
        SurfacePlace::Dialog => scrim,
        SurfacePlace::Sheet => scrim.token_motion(ui.k.motion.overlay),
    }
}

/// What a sheet keeps free under it.
const SHEET_MARGIN: f32 = 20.0;

fn phantom_sheet(ui: &Ui, data: &SurfaceData, parts: SurfaceParts, wiring: &SurfaceWiring) -> Vec<El> {
    let k = &ui.k;
    let key = data.key;
    let header = row()
        .key("header")
        .w_full()
        .px(ui.spacing.s7)
        .pt(ui.spacing.s7)
        .pb(ui.spacing.s4)
        .child(text(data.title.to_owned()).font(k.ty.ui_medium.lh(16.0)).color(k.c.text_base));
    let panel = col()
        .w_full()
        .shrink()
        .min_h(0.0)
        .max_w(data.width)
        .radius(k.radius.md)
        .fill(k.c.layer_01)
        .box_shadow(rune::Shadow { spread: 0.5, color: k.c.border_base, ..Default::default() })
        .child(header)
        .child(parts.body)
        .child(col().w_full().px(ui.spacing.s7).py(ui.spacing.s5).child(parts.buttons))
        .token_motion(k.motion.overlay);
    let layer = col()
        .key(format!("{key}-layer"))
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .px(ui.spacing.s7)
        // Under the title band, so the traffic lights in it never sit on the sheet.
        .pt(data.top)
        .pb(SHEET_MARGIN)
        .justify_center()
        .items_center()
        .child(wiring.panel(panel));
    vec![layer]
}
