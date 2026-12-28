//! The Surface, a kit part ([design/ui-kit.md](../../../design/ui-kit.md) §2, part 2): the frame
//! something is drawn in over the window. A dialog's or a Settings sheet's so far; menus,
//! popovers and tooltips are still their own.
//!
//! A style's surface block ([`Surface`], [ADR 0016]) gets the pieces, places them and draws the
//! panel, the title, the × and the scrim. Phantom's behaviour comes in the [`SurfaceWiring`]:
//! Escape, the focus kept inside, what × does, what a screen reader hears. The block also says how
//! much of the window its frame leaves ([`Room`]), worked out by the code that draws it. What's on it is
//! built on a ground of its own ([`Ground::Secondary`]). [`phantom`] is Phantom's own.
//!
//! [ADR 0016]: ../../../docs/adr/0016-styles-build-input-blocks.md

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use rune::{BoolHandler, El, KeyEvent, Tx, TxHandler, col, el, row};
use rune_kit::{ControlSize, IconButton, IconButtonVariant, popover};

use super::Ui;
use super::ground::Ground;
use super::layer::Hung;
use super::wiring::{ButtonWiring, Flags, Parts, Press, Tracked, handler};
use super::{Cut, Role};

/// How far over the page a surface is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// A dialog or a sheet: the window under it takes nothing.
    Modal,
}

/// Which of Phantom's surfaces it is, for Phantom's own block alone: each still draws as it did
/// before the kit. Every other style ignores it: what differs for it is in [`SurfaceData`] and [`SurfaceParts`].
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
    /// The widest it gets, where what it holds asks for a width (a sheet's); `None` leaves it to the frame.
    pub width: Option<f32>,
    /// It has a × ([`SurfaceWiring::close`]), which the title leaves room for.
    pub closes: bool,
    pub title: &'a str,
    /// Where in the title a file's or torrent's name is: what a style cuts when it's too long.
    pub name_in_title: Option<Range<usize>>,
    /// How far gone it is, where its style has an exit ([`Surface::exit`]): 0 while it's open, up to 1.
    pub gone: f32,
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
    pub place: SurfacePlace,
    /// The window it covers, when known.
    pub window: Option<(f32, f32)>,
    /// How far gone it is, as [`SurfaceData::gone`].
    pub gone: f32,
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

impl Surface {
    /// Phantom's.
    pub fn phantom() -> Surface {
        Surface { draw: Rc::new(phantom), scrim: Rc::new(phantom_scrim), room: Rc::new(phantom_room), exit: None }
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
    /// What the look's frame for `data` leaves.
    pub(super) fn surface_room(&self, data: &SurfaceData) -> Room {
        (self.blocks.surface.room)(self, data)
    }

    /// A surface drawn as the look draws it, with its behaviour, on `layer`, the window's overlays, holding
    /// what `parts` builds with the surface's own `Ui`. What's pushed there after it is over it, and goes
    /// where it goes.
    pub(super) fn surface<S: 'static>(
        &self,
        data: &SurfaceData,
        parts: impl FnOnce(&Ui) -> SurfaceParts,
        acts: Acts<S>,
        layer: &mut Vec<El>,
    ) {
        self.float(Ground::Secondary, layer, |ui, layer| ui.framed(data, parts(ui), acts, layer));
    }

    /// The frame round `parts`, on the surface's own ground.
    fn framed<S: 'static>(&self, data: &SurfaceData, parts: SurfaceParts, acts: Acts<S>, layer: &mut Vec<El>) {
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
                tab_stop: false,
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
        let &SurfaceData { level, place, window, top, width, closes, .. } = data;
        let name = data.name_in_title.clone();
        let leaving = wiring.leaving(key_of(data));
        let open = Cell::new(Some(wiring));
        self.with_exit(&format!("{key}\u{0}surface"), takes, move |gone| {
            let data =
                SurfaceData { key: &key, level, place, window, top, width, closes, title: &title, name_in_title: name.clone(), gone };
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

/// The widest a surface gets that asks for no width.
const WIDTH: f32 = 520.0;
/// Two lines of a dialog's title, and its row of buttons.
const TITLE_LINE: f32 = 20.0;
const BUTTONS: f32 = 28.0;

fn phantom_room(ui: &Ui, data: &SurfaceData) -> Room {
    let (s7, width) = (ui.spacing.s7, data.width.unwrap_or(WIDTH));
    Room {
        width: data.window.map_or(width, |(w, _)| width.min(w - 2.0 * s7)) - 2.0 * s7,
        // The margin and the padding, over and under; the title; the gaps round the body.
        taken: 4.0 * s7 + 2.0 * TITLE_LINE + 2.0 * ui.spacing.dialog_gap + BUTTONS,
    }
}

/// In Dark it's lighter than the window, with a hairline border, so it stands out from what it covers.
fn phantom_dialog(ui: &Ui, data: &SurfaceData, parts: SurfaceParts, wiring: &SurfaceWiring) -> Vec<El> {
    let k = &ui.k;
    let key = data.key;
    let dismiss = wiring.close(|_| {
        IconButton::new(k.glyph.close)
            .variant(IconButtonVariant::Ghost)
            .control_size(ControlSize::Regular)
            .label("Close")
            .build(k)
            .size(ui.spacing.dismiss, ui.spacing.dismiss)
    });
    // Beside the ×, which hangs out by 2 points.
    let room = phantom_room(ui, data).width - ui.spacing.s6 - (ui.spacing.dismiss - 2.0);
    let title = ui.text(Role::Title, data.title).cut(Cut::Wrap).room(room).line(TITLE_LINE).build().key(format!("{key}-title"));
    let head = row()
        .key("header")
        .w_full()
        .gap(ui.spacing.s6)
        .items_start()
        .child(col().grow(1.0).min_w(0.0).child(title))
        .children(dismiss.map(|x| x.mt(-2.0).mr(-2.0)));
    let panel = col()
        .w_full()
        .max_w(data.width.unwrap_or(WIDTH))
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
    let scrim = el().fill(ui.k.c.scrim);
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
        .child(ui.text(Role::Title, data.title).line(16.0).build());
    let panel = col()
        .w_full()
        .shrink()
        .min_h(0.0)
        .max_w(data.width.unwrap_or(WIDTH))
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

#[cfg(test)]
mod tests {
    use rune::{Cx, Env, Runtime};

    use super::*;
    use crate::style::{Look, ThemeHalf, thieves::THIEVES};
    use crate::ui::Locals;

    struct Window {
        ui: Ui,
        locals: Locals,
        place: SurfacePlace,
        width: Option<f32>,
        closes: bool,
        pad: f32,
    }

    /// The sides of the body's content and of the buttons, whether there's a ×, and the picture.
    fn drawn(place: SurfacePlace, width: Option<f32>, closes: bool, pad: f32) -> ([[f32; 2]; 2], bool, Vec<u8>) {
        let view = |s: &Window, cx: &mut Cx<Window>| {
            s.locals.begin();
            let ui = s.ui.in_window(&s.locals);
            // As Reduce Motion has it: open at once.
            ui.motion(cx);
            let data = SurfaceData {
                key: "t",
                level: Level::Modal,
                place: s.place,
                window: Some((900.0, 500.0)),
                top: 0.0,
                width: s.width,
                closes: s.closes,
                title: "Title",
                name_in_title: None,
                gone: 0.0,
            };
            let content = el().key("content").w_full().h(60.0).fill(rune::Color::WHITE);
            let body = col().key("body").w_full().px(s.pad).child(content);
            let parts = |_: &Ui| SurfaceParts { body, body_pad: s.pad, buttons: el().key("buttons").w_full().h(28.0) };
            let acts = Acts { on_close: Rc::new(|_: &mut Window| {}), on_key: Rc::new(|_: &mut Window, _: &KeyEvent, _: &mut Tx| false) };
            let mut layer = Vec::new();
            ui.surface(&data, parts, acts, &mut layer);
            ui.root(el().key("page").w_full().h_full(), layer)
        };
        let ui = Look::build(&ThemeHalf::defaults(&THIEVES)).ui;
        let state = Window { ui, locals: Locals::default(), place, width, closes, pad };
        let mut rt = Runtime::new(state, view, (900.0, 500.0), Env { system_dark: true, scale: 1.0 });
        rt.poll = Some(|s, now, tx| s.locals.poll(now, tx));
        rt.set_system_reduced_motion(true);
        for _ in 0..3 {
            rt.frame(1.0 / 60.0);
            rt.settle_all();
        }
        let elements = rt.elements();
        let sides = |key: &str| {
            let [x, _, w, _] = elements.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}")).rect;
            [x, x + w]
        };
        let found = ([sides("content"), sides("buttons")], elements.iter().any(|e| e.key.as_deref() == Some("close")));
        let root = rt.capture_subtree_pixels("kit-root").expect("the window draws on the CPU").rgba().to_vec();
        (found.0, found.1, root)
    }

    /// Phantom Thieves' frame goes by what it's told of a surface, never by which of Phantom's it is (#1552): its
    /// width, whether it closes, and its body's padding, each alone.
    #[test]
    fn a_style_draws_a_surface_by_what_its_told() {
        for (width, closes, pad) in [(None, true, 0.0), (Some(700.0), false, 16.0), (Some(600.0), true, 24.0), (None, false, 9.0)] {
            let what = format!("{width:?} wide, closes: {closes}, padded {pad}");
            let [dialog, sheet] = [SurfacePlace::Dialog, SurfacePlace::Sheet].map(|place| drawn(place, width, closes, pad));
            assert!(dialog.2 == sheet.2, "{what}: the same picture");
            let ([content, buttons], has_close, _) = dialog;
            assert_eq!(content, buttons, "{what}: the body's content is in line with the buttons");
            assert_eq!(content[1] - content[0], width.unwrap_or(484.0), "{what}");
            assert_eq!(has_close, closes, "{what}");
        }
    }
}
