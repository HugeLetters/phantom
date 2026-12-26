//! What floats over a window's page, put in order in one place ([ADR 0016]): the page's own popovers and
//! menus, then the one scrim, then the modals on it, those leaving under the one open, then what's
//! anchored in the open one (its popups, menus and tooltips).
//!
//! A modal says it's there by drawing itself ([`Ui::surface`]), as the last thing pushed to the
//! window's overlays so far; whatever is pushed after it hangs on it. [`Ui::root`] puts the rest
//! together. Escape and the focus go to the topmost modal, which is Rune's rule for the last one drawn.
//!
//! [ADR 0016]: ../../../docs/adr/0016-styles-build-input-blocks.md

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rune::{El, Transition, el};

use super::Ui;
use super::surface::{ScrimData, SurfaceData};

/// The scrim's key, in every window.
pub const SCRIM: &str = "modal-scrim";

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
    /// What hangs on the last one.
    hung: Option<Rc<Hung>>,
}

/// What's anchored in a modal, one object with it: drawn as opaque as the modal's content, and kept to
/// leave with it. Its place and its size are the modal's by Rune's rule: an anchored overlay is drawn
/// beside where its anchor is drawn, at the anchor's `El::scale` (a `transform_matrix` it doesn't take).
pub(super) struct Hung {
    key: String,
    pub opacity: Cell<f32>,
    /// In the view before: what changes with it lands at once, and a popup that closes in a modal at
    /// rest fades as it does anywhere.
    was: Cell<f32>,
    els: RefCell<Vec<El>>,
}

impl Hung {
    pub fn on(data: &SurfaceData) -> Rc<Hung> {
        Rc::new(Hung { key: format!("{}-hung", data.key), opacity: Cell::new(1.0), was: Cell::new(1.0), els: RefCell::default() })
    }

    pub fn draw(&self) -> El {
        let opacity = self.opacity.get();
        let moving = self.was.replace(opacity).min(opacity) < 1.0;
        let hung = el()
            .key(self.key.clone())
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .children(self.els.borrow().clone())
            .opacity(opacity)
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
        }
        layer.extend(draw());
        let mut built = modals.0.borrow_mut();
        if let (Some(hung), Some(was)) = (&hung, built.hung.as_ref().filter(|was| was.key == format!("{}-hung", data.key))) {
            hung.was.set(was.opacity.get());
        }
        (built.to, built.hung) = (layer.len(), hung);
    }

    /// The topmost modal so far, for what's pushed after it ([`Ui::with_exit_over`]), in a look whose modals
    /// have an exit.
    pub(super) fn modal_open(&self) -> Option<String> {
        let modals = self.locals.modals().0.borrow();
        modals.hung.as_ref().filter(|_| modals.view == Some(self.locals.view())).map(|hung| hung.key.clone())
    }

    /// The scrim, which stays as it is from the first modal to the last.
    fn scrim(&self, data: &SurfaceData) -> Vec<El> {
        let surface = &self.blocks.surface;
        let (place, window) = (data.place, data.window);
        let Some(takes) = surface.exit else { return vec![(surface.scrim)(self, &ScrimData { place, window, gone: 0.0 })] };
        let ui = self.clone();
        self.with_exit(SCRIM, takes, move |gone| {
            let gone = ((gone * takes - WAITS) / (takes - WAITS)).max(0.0);
            vec![(ui.blocks.surface.scrim)(&ui, &ScrimData { place, window, gone })]
        })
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
            hung.els.replace(over.chain(overlays.split_off(modals.to)).collect());
            overlays.push(hung.draw());
        }
        let under = if shown { modals.from } else { 0 };
        overlays.splice(under..under, leaving.into_iter().map(|(_, el)| el));
        overlays
    }
}

#[cfg(test)]
mod tests {
    use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime};

    use super::*;
    use crate::ui::{Asks, DialogButtons, Locals};

    const KEYS: [&str; 2] = ["lower", "upper"];

    #[derive(Default)]
    struct Window {
        locals: Locals,
        open: [bool; 2],
        note: bool,
    }

    fn view(s: &Window, _: &mut Cx<Window>) -> El {
        s.locals.begin();
        let ui = Ui::phantom(true).in_window(&s.locals);
        let mut layer = vec![el().key("under").absolute(0.0, 0.0).size(10.0, 10.0)];
        for (i, key) in KEYS.into_iter().enumerate().filter(|(i, _)| s.open[*i]) {
            let asks = Asks { key, title: key, name: None, window: Some((600.0, 400.0)) };
            let content = |ui: &Ui| {
                let verb = ui.button(format!("{key}-verb"), "OK").first_focus(true).on_press(|_: &mut Window| {}).build();
                (el().h(20.0), DialogButtons::new(verb))
            };
            let close = move |s: &mut Window| s.open[i] = false;
            ui.dialog(asks, content, close, |_, _, _| false, &mut layer);
        }
        layer.extend(s.note.then(|| el().key("over").absolute(0.0, 0.0).size(10.0, 10.0)));
        ui.root(el().key("page").w_full().h_full(), layer)
    }

    /// The scrim is under both, once; the topmost has the focus and Escape, and the one under it next.
    #[test]
    fn one_scrim_under_all_and_the_keys_are_the_topmost_ones() {
        let state = Window { open: [true, false], note: true, ..Default::default() };
        let mut rt = Runtime::new(state, view, (600.0, 400.0), Env { system_dark: true, scale: 1.0 });
        rt.poll = Some(|s, now, tx| s.locals.poll(now, tx));
        let settle = |rt: &mut Runtime<Window>| {
            rt.frame(1.0 / 60.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);
        };
        let order = |rt: &Runtime<Window>| {
            let keys = ["page", "under", SCRIM, "lower-dialog", "upper-dialog", "over"];
            let elements = rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.key);
            elements.filter(|k| keys.contains(&k.as_str())).collect::<Vec<_>>()
        };
        let focus = |rt: &Runtime<Window>| rt.elements().into_iter().find(|e| e.focused && !e.exiting).map(|e| e.path).unwrap_or_default();
        settle(&mut rt);
        assert_eq!(order(&rt), ["page", "under", SCRIM, "lower-dialog", "over"]);
        rt.update(|s, _| s.open[1] = true);
        settle(&mut rt);
        assert_eq!(order(&rt), ["page", "under", SCRIM, "lower-dialog", "upper-dialog", "over"]);
        assert!(focus(&rt).contains("upper-dialog"), "{}", focus(&rt));
        for (open, focused) in [([true, false], "lower-dialog"), ([false, false], "")] {
            rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
            settle(&mut rt);
            assert_eq!(rt.state.open, open);
            assert!(focus(&rt).contains(focused), "{}", focus(&rt));
        }
        assert_eq!(order(&rt), ["page", "under", "over"]);
    }
}
