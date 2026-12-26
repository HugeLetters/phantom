//! Leaving in a style's own way ([ADR 0016]). To the app something closed is gone at once: its view no
//! longer draws it, and nothing says so. [`Ui::with_exit`] keeps how it was last drawn, in the
//! window's local state, and draws it on while it leaves, on the window's clock, for as long and in
//! whatever way its style likes. Rune's own exits (`El::transition`) are presets, a fade, a scale, a
//! slide, and play only for what the window's input caused.
//!
//! What leaves is a picture: it takes no pointer, key or focus, and a screen reader doesn't find it.
//!
//! [ADR 0016]: ../../../docs/adr/0016-styles-build-input-blocks.md

use std::cell::RefCell;
use std::rc::Rc;

use rune::El;

use super::Ui;

/// A window's parts that have an exit, shown or leaving, in the order they were first shown.
#[derive(Default)]
pub(super) struct Exits(RefCell<Vec<Exit>>);

struct Exit {
    key: String,
    /// The modal it's over, by its [`Hung`](super::layer::Hung)'s key: it leaves over that one, not under it.
    over: Option<String>,
    draw: Rc<dyn Fn(f32) -> Vec<El>>,
    takes: f32,
    /// How far gone it is: 0 shown, 1 dropped.
    gone: f32,
    /// The view that last showed it.
    shown: u64,
    leaving: bool,
    /// The clock when `gone` was last worked out.
    at: f64,
}

impl Ui {
    /// What `draw` returns, over the page (a dialog, a menu), with an exit of `takes` seconds: once the
    /// view no longer calls this for `key`, the window's [`Ui::root`] draws it from `draw` as it was
    /// last handed here. `draw` gets how far gone it is: 0 while it's shown, then up to 1. Shown again on
    /// its way out, it comes back from where it is. With Reduce Motion it goes at once.
    ///
    /// The first call of `draw` is the one that's shown; any later one is its leaving.
    pub fn with_exit(&self, key: &str, takes: f32, draw: impl Fn(f32) -> Vec<El> + 'static) -> Vec<El> {
        self.with_exit_over(key, takes, None, draw)
    }

    /// [`Self::with_exit`] of what's over the modal `over` ([`Ui::modal_open`]), if one is open: it leaves over
    /// it too. If that modal goes first, it goes with it, as what hangs on it does ([`super::layer`]).
    pub(super) fn with_exit_over(&self, key: &str, takes: f32, over: Option<String>, draw: impl Fn(f32) -> Vec<El> + 'static) -> Vec<El> {
        let exits = self.locals.exits();
        if self.reduced_motion() {
            exits.0.borrow_mut().retain(|e| e.key != key);
            return draw(0.0);
        }
        let draw: Rc<dyn Fn(f32) -> Vec<El>> = Rc::new(draw);
        let (at, shown) = (self.locals.now(), self.locals.view());
        let mut kept = exits.0.borrow_mut();
        let gone = match kept.iter_mut().find(|e| e.key == key) {
            Some(e) => {
                let gone = (e.gone - (at - e.at) as f32 / e.takes).max(0.0);
                *e = Exit { key: std::mem::take(&mut e.key), over, draw: draw.clone(), takes, gone, shown, leaving: false, at };
                gone
            }
            None => {
                kept.push(Exit { key: key.to_owned(), over, draw: draw.clone(), takes, gone: 0.0, shown, leaving: false, at });
                0.0
            }
        };
        drop(kept);
        if gone > 0.0 {
            self.locals.keep_drawing();
        }
        draw(gone)
    }

    /// What this view no longer shows and is still on its way out, for the window's root: each drawing, and
    /// the modal it's over.
    pub(super) fn leaving(&self) -> Vec<(Option<String>, El)> {
        let exits = self.locals.exits();
        let (now, view, reduced) = (self.locals.now(), self.locals.view(), self.reduced_motion());
        exits.0.borrow_mut().retain_mut(|e| {
            if e.shown == view {
                return true;
            }
            if e.leaving {
                e.gone += (now - e.at) as f32 / e.takes;
            }
            // It sets off from now, however long the window slept with it shown.
            (e.leaving, e.at) = (true, now);
            !reduced && e.gone < 1.0
        });
        // Drawn with nothing borrowed: a part may hold others with exits.
        let gone: Vec<_> = exits.0.borrow().iter().filter(|e| e.leaving).map(|e| (e.over.clone(), e.draw.clone(), e.gone)).collect();
        if !gone.is_empty() {
            self.locals.keep_drawing();
        }
        let drawn = |(over, draw, gone): (Option<String>, Rc<dyn Fn(f32) -> Vec<El>>, f32)| {
            draw(gone).into_iter().map(move |el| (over.clone(), el.inert().a11y_hidden()))
        };
        gone.into_iter().flat_map(drawn).collect()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use rune::{Cx, Env, Runtime, el};

    use super::*;
    use crate::ui::Locals;

    const FRAME: f64 = 1.0 / 60.0;

    thread_local! {
        /// Each frame's drawings: what was drawn and how far gone.
        static DRAWN: RefCell<Vec<(&'static str, f32)>> = const { RefCell::new(Vec::new()) };
    }

    #[derive(Default)]
    struct Window {
        locals: Locals,
        /// What each part shows, by its key; `None` once closed.
        a: Option<&'static str>,
        b: Option<&'static str>,
        under: usize,
        pressed: Cell<usize>,
    }

    fn view(s: &Window, cx: &mut Cx<Window>) -> El {
        s.locals.begin();
        s.locals.set_reduced(cx.is_reduced_motion());
        let ui = Ui::phantom(true).in_window(&s.locals);
        DRAWN.take();
        let part = |key: &'static str, shows: Option<&'static str>| {
            shows.map(|shows| {
                ui.with_exit(key, 0.2, move |gone| {
                    DRAWN.with_borrow_mut(|d| d.push((shows, gone)));
                    let press = |s: &mut Window| s.pressed.set(s.pressed.get() + 1);
                    vec![el().key(key).absolute(0.0, 0.0).size(100.0, 50.0).label(shows).focusable(true).on_press(press)]
                })
            })
        };
        let overlays = [part("a", s.a), part("b", s.b)].into_iter().flatten().flatten().collect();
        ui.root(el().w_full().h_full().on_press(|s: &mut Window| s.under += 1), overlays)
    }

    fn window() -> Runtime<Window> {
        let mut rt =
            Runtime::new(Window { a: Some("one"), ..Default::default() }, view, (100.0, 50.0), Env { system_dark: true, scale: 1.0 });
        rt.poll = Some(|s, now, tx| s.locals.poll(now, tx));
        rt.frame(0.0);
        rt.frame(FRAME);
        rt
    }

    /// What the next frame draws.
    fn next(rt: &mut Runtime<Window>) -> Vec<(&'static str, f32)> {
        rt.frame(FRAME);
        DRAWN.with_borrow(Clone::clone)
    }

    fn click(rt: &mut Runtime<Window>) {
        rt.pointer_down(50.0, 25.0);
        rt.pointer_up(50.0, 25.0);
        rt.frame(FRAME);
    }

    #[test]
    fn it_leaves_as_last_shown_in_its_time_and_is_dropped() {
        let mut rt = window();
        assert_eq!(next(&mut rt), [("one", 0.0)]);
        // However long the window slept with it shown.
        rt.frame(60.0);
        rt.update(|s, _| s.a = None);
        let gone: Vec<_> = std::iter::repeat_with(|| next(&mut rt)).take_while(|drawn| !drawn.is_empty()).flatten().collect();
        assert!(gone.iter().all(|(shows, _)| *shows == "one"), "{gone:?}");
        assert!(gone[0].1 == 0.0 && gone.is_sorted_by(|a, b| a.1 < b.1) && gone.last().unwrap().1 > 0.9, "{gone:?}");
        assert!((12..=13).contains(&gone.len()), "0.2 s of frames: {}", gone.len());
        rt.frame(FRAME);
        assert!(rt.find("a").is_none() && rt.next_wake().is_none(), "gone, and the window sleeps");
    }

    #[test]
    fn leaving_it_takes_no_click_and_no_focus_and_no_screen_reader_finds_it() {
        let mut rt = window();
        rt.update(|_, tx| tx.focus("a", true));
        next(&mut rt);
        click(&mut rt);
        assert_eq!((rt.state.pressed.get(), rt.state.under), (1, 0), "shown, it's live");
        rt.update(|s, _| s.a = None);
        next(&mut rt);
        click(&mut rt);
        assert_eq!((rt.state.pressed.get(), rt.state.under), (1, 1), "the click goes to what's under it");
        let part = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("a")).expect("still drawn");
        assert!(part.inert && !part.focused && !part.focusable, "{part:?}");
    }

    #[test]
    fn shown_again_on_its_way_out_it_comes_back_from_where_it_is() {
        let mut rt = window();
        rt.update(|s, _| s.a = None);
        let mut last = 0.0;
        for _ in 0..6 {
            last = next(&mut rt)[0].1;
        }
        assert!(last > 0.3, "{last}");
        rt.update(|s, _| s.a = Some("two"));
        let back: Vec<_> = (0..12).map(|_| next(&mut rt)).collect();
        for drawn in back {
            let [("two", gone)] = drawn[..] else { panic!("the new one alone: {drawn:?}") };
            assert!(gone <= last && last - gone < 0.1, "no jump: from {last} to {gone}");
            last = gone;
        }
        assert_eq!(last, 0.0);
        click(&mut rt);
        assert_eq!(rt.state.pressed.get(), 1, "and it's live");
    }

    #[test]
    fn one_leaves_under_the_next() {
        let mut rt = window();
        rt.update(|s, _| (s.a, s.b) = (None, Some("next")));
        next(&mut rt);
        let drawn = next(&mut rt);
        assert!(matches!(drawn[..], [("next", 0.0), ("one", gone)] if gone > 0.0), "{drawn:?}");
        let elements = rt.elements();
        let at = |key: &str| elements.iter().position(|e| e.key.as_deref() == Some(key)).expect("drawn");
        assert!(at("a") < at("b"), "the one leaving is under the one shown");
    }

    #[test]
    fn with_reduce_motion_it_goes_at_once_even_on_its_way() {
        let mut rt = window();
        rt.update(|s, _| s.a = None);
        next(&mut rt);
        assert_eq!(next(&mut rt).len(), 1, "on its way");
        rt.set_system_reduced_motion(true);
        rt.update(|_, _| {});
        next(&mut rt);
        assert_eq!(next(&mut rt), []);
        rt.update(|s, _| s.a = Some("one"));
        next(&mut rt);
        rt.update(|s, _| s.a = None);
        assert_eq!(next(&mut rt), []);
    }

    #[test]
    fn hidden_on_its_way_out_its_gone_once_the_window_shows() {
        let mut rt = window();
        rt.update(|s, _| s.a = None);
        next(&mut rt);
        next(&mut rt);
        rt.set_live_visible(false);
        rt.set_live_visible(true);
        rt.frame(5.0);
        assert!(rt.find("a").is_none());
    }
}
