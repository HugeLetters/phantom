//! What floats over a window's page, put in order in one place ([ADR 0016]): the page's own popovers and
//! menus, then the one scrim, then the modals on it, those leaving under the one open, then what's
//! anchored in the open one (its popups, menus and tooltips).
//!
//! A modal says it's there by drawing itself ([`Ui::surface`]), as the last thing pushed to the
//! window's overlays so far; whatever is pushed after it hangs on it. [`Ui::root`] puts the rest
//! together. Escape and the focus go to the topmost modal, which is Rune's rule for the last one drawn.
//!
//! [ADR 0016]: ../../docs/adr/0016-styles-build-input-blocks.md

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rune::{El, Live, Transition, el};

use super::Ui;
use super::amount::Amount;
use super::surface::{ScrimData, SurfaceData};

/// The scrim's key, in every window.
const SCRIM: &str = "modal-scrim";

/// How long the scrim waits for the next modal before it leaves, in seconds: one that opens a frame or
/// two after another closed finds it as it was.
const WAITS: f32 = 0.05;

/// A window's modals, as the view being built has them.
#[derive(Default)]
pub(super) struct Modals(RefCell<Built>);

#[derive(Default)]
struct Built {
    /// The view these are of.
    view: Option<u64>,
    /// Where in the overlays the first modal starts, right over the scrim, and the last one ends.
    from: usize,
    to: usize,
    /// What hangs on the last one, and what hung on the last one of the view before.
    hung: Option<Rc<Hung>>,
    before: Option<Rc<Hung>>,
}

/// What's anchored in a modal, one object with it: drawn as opaque as the modal's content, and kept to
/// leave with it. Its place and its size are the modal's by Rune's rule: an anchored overlay is drawn
/// beside where its anchor is drawn, at the anchor's `El::scale` (a `transform_matrix` it doesn't take).
pub(super) struct Hung {
    key: String,
    pub opacity: RefCell<Live<f32>>,
    /// In the view before: what changes with it lands at once, and a popup that closes in a modal at
    /// rest fades as it does anywhere.
    was: Cell<f32>,
    /// Those of the view before, until this one's are on the layer: they're pushed after the modal is drawn.
    els: RefCell<Vec<El>>,
}

impl Hung {
    pub fn on(data: &SurfaceData) -> Rc<Hung> {
        Rc::new(Hung {
            key: format!("{}-hung", data.key),
            opacity: RefCell::new(Live::new(1.0)),
            was: Cell::new(1.0),
            els: RefCell::default(),
        })
    }

    pub fn holds(&self) -> bool {
        !self.els.borrow().is_empty()
    }

    pub fn draw(&self) -> El {
        let shows = self.opacity.borrow();
        let opacity = shows.get();
        let moving = self.was.replace(opacity).min(opacity) < 1.0;
        let hung = el()
            .key(self.key.clone())
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .children(self.els.borrow().clone())
            .live_opacity(&*shows)
            .transition(Transition::none());
        if moving { hung.instant_changes() } else { hung }
    }
}

impl Ui {
    /// Puts a modal, drawn by `draw`, on `layer`, the window's overlays: over the scrim, which comes
    /// with the first. `hung` is what holds what's anchored in it, in a style whose modals have an exit.
    pub(super) fn modal(&self, data: &SurfaceData, layer: &mut Vec<El>, hung: Option<Rc<Hung>>, draw: impl FnOnce() -> Vec<El>) {
        let modals = self.locals.modals();
        let first = modals.0.borrow().view != Some(self.locals.view());
        if first {
            layer.extend(self.scrim(data));
            let mut built = modals.0.borrow_mut();
            (built.view, built.from) = (Some(self.locals.view()), layer.len());
            built.before = built.hung.take();
        }
        if let (Some(hung), Some(was)) = (&hung, modals.0.borrow().before.as_ref().filter(|was| was.key == format!("{}-hung", data.key))) {
            hung.was.set(was.opacity.borrow().get());
            hung.els.replace(was.els.take());
        }
        layer.extend(draw());
        let mut built = modals.0.borrow_mut();
        (built.to, built.hung) = (layer.len(), hung);
    }

    /// The scrim, which stays as it is from the first modal to the last.
    fn scrim(&self, data: &SurfaceData) -> Vec<El> {
        let surface = &self.blocks.surface;
        let (level, window) = (data.level, data.window);
        let draw = move |ui: &Ui, gone: Amount| {
            let scrim = (ui.blocks.surface.scrim)(ui, &ScrimData { key: SCRIM, level, window, gone });
            vec![scrim.key(SCRIM).absolute(0.0, 0.0).w_full().h_full().a11y_hidden()]
        };
        let Some(takes) = surface.exit else { return draw(self, Amount::default()) };
        let ui = self.clone();
        self.with_exit(SCRIM, takes, move |gone| draw(&ui, gone.map(move |gone, _| ((gone * takes - WAITS) / (takes - WAITS)).max(0.0))))
    }

    /// `overlays` in their order, with what's leaving.
    pub(super) fn floating(&self, mut overlays: Vec<El>) -> Vec<El> {
        let (over, leaving): (Vec<_>, Vec<_>) = self.leaving().into_iter().partition(|(over, _)| over.is_some());
        let modals = self.locals.modals().0.borrow();
        // With no modal open, what's leaving is under whatever is.
        let shown = modals.view == Some(self.locals.view());
        if let Some(hung) = modals.hung.as_ref().filter(|_| shown) {
            // What leaves over a modal that isn't the topmost any more is that one's to draw, as it leaves.
            let over = over.into_iter().filter(|(over, _)| over.as_ref() == Some(&hung.key)).map(|(_, el)| el);
            let open = overlays.split_off(modals.to);
            self.locals.exits().hang(&open, &hung.key);
            let held = !hung.els.replace(over.chain(open).collect()).is_empty();
            if hung.holds() && !held {
                // The modal is drawn without knowing of its first popup: once more, for a style that asks.
                self.locals.keep_drawing();
            }
            overlays.push(hung.draw());
        }
        let under = if shown { modals.from } else { 0 };
        overlays.splice(under..under, leaving.into_iter().map(|(_, el)| el));
        overlays
    }
}
