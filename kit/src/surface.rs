//! The Surface, a kit part ([design/ui-kit.md](../../design/ui-kit.md) §2, part 2): the frame
//! something is drawn in over the window. A dialog's or a Settings sheet's so far; menus,
//! popovers and tooltips are still their own.
//!
//! A style's surface block ([`Surface`], [ADR 0016]) gets the pieces, places them and draws the
//! panel, the title, the × and the scrim. Phantom's behaviour comes in the [`SurfaceWiring`]:
//! Escape, the focus kept inside, what × does, what a screen reader hears. The block also says how
//! much of the window its frame leaves ([`Room`]), worked out by the code that draws it. What's on it is
//! built on a ground of its own ([`Ground::Secondary`]).
//!
//! [ADR 0016]: ../../docs/adr/0016-styles-build-input-blocks.md

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use rune::{BoolHandler, El, KeyEvent, Live, Tx, TxHandler};

use super::Ui;
use super::amount::Amount;
use super::ground::Ground;
use super::layer::Hung;
use super::wiring::{ButtonWiring, Flags, Parts, Press, Tracked, handler};

/// What a surface is to the window under it, which takes nothing while it's open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// It asks something and has an answer: its × and Escape leave the window as it was.
    Dialog,
    /// A page of the window's own over it, which its own button closes.
    Sheet,
}

/// What a modal is for, said by the screen that opens it, for a style that marks it. Every other
/// style ignores it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModalKind {
    /// It asks which way to go on.
    Question,
    /// Its own action puts something of the person's in the Trash.
    Destructive,
}

/// What a style's surface block draws from.
pub struct SurfaceData<'a> {
    /// The dialog's name; its elements are `<key>-dialog`, `<key>-title`. The key of
    /// its local state ([`Ui::local`]) too: the dialog that asks about one file after another is
    /// one surface until the last.
    pub key: &'a str,
    pub level: Level,
    /// `None`: nothing to mark, as a sheet or a folder browser.
    pub kind: Option<ModalKind>,
    /// The window it's over, when known.
    pub window: Option<(f32, f32)>,
    /// What the window keeps free at its top: Settings' title band, which holds the traffic lights.
    pub top: f32,
    /// The widest it gets, where what it holds asks for a width (a sheet's); `None` leaves it to the frame.
    pub width: Option<f32>,
    /// It has a × ([`SurfaceWiring::close`]), which the title leaves room for.
    pub closes: bool,
    /// What a screen reader hears as the surface's name, so the title that's drawn is silent.
    pub title: &'a str,
    /// Where in the title a file's or torrent's name is: what a style cuts when it's too long.
    pub name_in_title: Option<Range<usize>>,
    /// How far gone it is, where its style has an exit ([`Surface::exit`]): 0 while it's open, up to 1.
    pub gone: Amount,
}

/// What a surface holds, as the screen built it with the surface's own `Ui`.
#[derive(Clone)]
pub struct SurfaceParts {
    pub body: El,
    /// The padding at the body's sides, inside what it clips as it scrolls (a sheet's): its content is that much
    /// narrower than it. 0 where the content is as wide.
    pub body_pad: f32,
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
pub struct ScrimData<'a> {
    /// The key of its local state ([`Ui::local`]).
    pub key: &'a str,
    pub level: Level,
    /// The window it covers, when known.
    pub window: Option<(f32, f32)>,
    /// How far gone it is, as [`SurfaceData::gone`].
    pub gone: Amount,
}

/// Draws the scrim, one per window under all its modals ([`super::layer`]): it comes with the first,
/// stays as it is while one takes another's place, and leaves with the last. The kit keys what it returns, lays it over
/// the window and hides it from screen readers.
pub type DrawScrim = Rc<dyn Fn(&Ui, &ScrimData) -> El>;
/// Draws a surface: every element but the scrim, from the bottom up.
pub type DrawSurface = Rc<dyn Fn(&Ui, &SurfaceData, SurfaceParts, &SurfaceWiring) -> Vec<El>>;
/// How much room the frame that [`DrawSurface`] draws for the same data leaves.
pub type SurfaceRoom = Rc<dyn Fn(&Ui, &SurfaceData) -> Room>;

/// A style's surface block, whole: its frame and the room that leaves.
#[derive(Clone)]
pub struct Surface {
    pub draw: DrawSurface,
    pub scrim: DrawScrim,
    pub room: SurfaceRoom,
    /// How many seconds it's drawn for as it leaves ([`Ui::with_exit`]); `None` leaves by Rune's exit,
    /// if `draw` sets any.
    pub exit: Option<f32>,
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
    pub fn shows(&self, opacity: &Live<f32>) {
        self.hung.opacity.replace(opacity.clone());
    }

    /// Whether something is anchored in the surface, known from that one's second frame: it takes its scale from an
    /// `El::scale`, and none from a scale bound to a value.
    pub fn holds_popups(&self) -> bool {
        self.hung.holds()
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
pub struct Acts<S> {
    /// Escape, and × where it has one.
    pub on_close: Rc<dyn Fn(&mut S)>,
    pub on_key: OnKey<S>,
}

impl Ui {
    /// What the look's frame for `data` leaves.
    pub(super) fn surface_room(&self, data: &SurfaceData) -> Room {
        (self.blocks.surface.room)(self, data)
    }

    /// A surface drawn as the look draws it, with its behaviour, on `layer`, the window's overlays, holding
    /// what `parts` builds with the surface's own `Ui`. What's pushed there after it is over it, and goes
    /// where it goes.
    pub fn surface<S: 'static>(&self, data: &SurfaceData, parts: impl FnOnce(&Ui) -> SurfaceParts, acts: Acts<S>, layer: &mut Vec<El>) {
        self.float(Ground::Secondary, layer, |ui, layer| ui.framed(data, parts(ui), acts, layer));
    }

    /// The frame round `parts`, on the surface's own ground.
    fn framed<S: 'static>(&self, data: &SurfaceData, parts: SurfaceParts, acts: Acts<S>, layer: &mut Vec<El>) {
        let Acts { on_close, on_key } = acts;
        let sheet = data.level == Level::Sheet;
        let key = key_of(data);
        let title = data.title.to_owned();
        let dismiss = on_close.clone();
        let panel: Wire = Rc::new(move |el| {
            let (dismiss, on_key) = (dismiss.clone(), on_key.clone());
            let el = super::heard::part(el.key(key.clone()).role("dialog").label(title.clone()));
            let el = if sheet { el } else { el.on_key(move |s: &mut S, ev: &KeyEvent, tx: &mut Tx| on_key(s, ev, tx)) };
            el.modal(true, move |s: &mut S| dismiss(s)).modal_click_outside(false)
        });
        let close = data.closes.then(|| {
            let (press, kit) = (on_close.clone(), on_close.clone());
            let parts = Parts {
                key: "close".to_owned(),
                label: "Close".to_owned(),
                disabled: false,
                press: Some(TxHandler::new(move |s: &mut S, _: &mut Tx| press(s))),
                when_disabled: None,
                takes_focus: true,
                first_focus: false,
                default: false,
                on_part: None,
            };
            let kit = Press::new(Some(handler(move |s: &mut S, _: &mut Tx| kit(s))), None);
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
        let parts = SurfaceParts { body: super::heard::whole(parts.body), buttons: super::heard::whole(parts.buttons), ..parts };
        match self.blocks.surface.exit {
            None => self.modal(data, layer, None, || self.surface_drawn(data, parts, &wiring)),
            Some(takes) => self.modal(data, layer, Some(hung), || self.leaves_by_itself(data, parts, wiring, takes)),
        }
    }

    /// What the look draws, of which a screen reader hears the panel, by its title, and in it the × and the `parts`.
    fn surface_drawn(&self, data: &SurfaceData, parts: SurfaceParts, wiring: &SurfaceWiring) -> Vec<El> {
        (self.blocks.surface.draw)(self, data, parts, wiring).into_iter().map(super::heard::only).collect()
    }

    /// The surface in a style that draws its exit: kept with everything it's drawn from, as the model
    /// has let go of it by then, and its behaviour on it only while it's open.
    fn leaves_by_itself(&self, data: &SurfaceData, parts: SurfaceParts, wiring: SurfaceWiring, takes: f32) -> Vec<El> {
        let (ui, key, title) = (self.clone(), data.key.to_owned(), data.title.to_owned());
        let &SurfaceData { level, kind, window, top, width, closes, .. } = data;
        let name = data.name_in_title.clone();
        let leaving = wiring.leaving(key_of(data));
        let open = Cell::new(Some(wiring));
        self.with_exit(&format!("{key}\u{0}surface"), takes, move |gone| {
            let name_in_title = name.clone();
            let gone = gone.clone();
            let data = SurfaceData { key: &key, level, kind, window, top, width, closes, title: &title, name_in_title, gone };
            let draw = |wiring: &SurfaceWiring| ui.surface_drawn(&data, parts.clone(), wiring);
            match open.take() {
                Some(open) => draw(&open),
                None => draw(&leaving).into_iter().chain([leaving.hung.draw()]).collect(),
            }
        })
    }
}

/// The key of the element that holds all of a surface but its scrim.
fn key_of(data: &SurfaceData) -> String {
    format!("{}-{}", data.key, if data.level == Level::Sheet { "sheet" } else { "dialog" })
}
