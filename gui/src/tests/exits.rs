//! What leaves the window ([`Ui::with_exit`]): drawn as it was last shown, in its time, and inert.

use std::cell::{Cell, RefCell};

use rune::{Cx, El, Env, Live, Runtime, el};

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
    let ui = crate::style::Look::phantom(true).ui.in_window(&s.locals);
    DRAWN.take();
    let part = |key: &'static str, shows: Option<&'static str>| {
        shows.map(|shows| {
            ui.with_exit(key, 0.2, move |gone| {
                DRAWN.with_borrow_mut(|d| d.push((shows, gone.get())));
                let press = |s: &mut Window| s.pressed.set(s.pressed.get() + 1);
                vec![el().key(key).absolute(0.0, 0.0).size(100.0, 50.0).label(shows).focusable(true).on_press(press)]
            })
        })
    };
    let overlays = [part("a", s.a), part("b", s.b)].into_iter().flatten().flatten().collect();
    ui.root(el().w_full().h_full().on_press(|s: &mut Window| s.under += 1), overlays)
}

fn window() -> Runtime<Window> {
    let mut rt = Runtime::new(Window { a: Some("one"), ..Default::default() }, view, (100.0, 50.0), Env { system_dark: true, scale: 1.0 });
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

/// A press that opens it again may come after the view of that frame is built: what that one drew isn't taken back.
#[test]
fn shown_again_in_a_frame_that_drew_it_leaving_it_is_as_far_gone() {
    let mut rt = window();
    rt.update(|s, _| s.a = None);
    (0..5).for_each(|_| drop(next(&mut rt)));
    let last = next(&mut rt)[0].1;
    rt.update(|s, _| s.a = Some("two"));
    rt.frame(0.0);
    assert_eq!(DRAWN.with_borrow(Clone::clone), [("two", last)]);
    let gone = next(&mut rt)[0].1;
    assert!(gone < last && last - gone < 0.1, "one step back: from {last} to {gone}");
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

/// What's only bound to how far gone it is leaves with a view built as it sets off and one once it's gone, and comes back with
/// one as it's opened again and one once it's there; what's bound has the value it would have been drawn with.
#[test]
fn what_is_bound_to_it_follows_with_no_view_built() {
    thread_local! {
        static BOUND: RefCell<Option<Live<f32>>> = const { RefCell::new(None) };
        static VIEWS: Cell<usize> = const { Cell::new(0) };
    }
    fn view(s: &Window, cx: &mut Cx<Window>) -> El {
        s.locals.begin();
        s.locals.set_reduced(cx.is_reduced_motion());
        VIEWS.set(VIEWS.get() + 1);
        let ui = crate::style::Look::phantom(true).ui.in_window(&s.locals);
        let part = s.a.map(|_| {
            ui.with_exit("a", 0.2, |gone| {
                let shows = gone.live(|gone| 1.0 - gone);
                BOUND.set(Some(shows.clone()));
                vec![el().key("a").absolute(0.0, 0.0).size(100.0, 50.0).live_opacity(&shows)]
            })
        });
        ui.root(el().w_full().h_full(), part.unwrap_or_default())
    }
    let mut rt = Runtime::new(Window { a: Some("one"), ..Default::default() }, view, (100.0, 50.0), Env { system_dark: true, scale: 1.0 });
    rt.poll = Some(|s, now, tx| s.locals.poll(now, tx));
    rt.frame(0.0);
    rt.frame(FRAME);
    let next = |rt: &mut Runtime<Window>| {
        let views = VIEWS.get();
        rt.frame(FRAME);
        (BOUND.with_borrow(|b| b.as_ref().expect("drawn").get()), VIEWS.get() - views)
    };
    let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
    rt.update(|s, _| s.a = None);
    assert_eq!(next(&mut rt), (1.0, 1), "it sets off");
    for frame in 1..6 {
        let (shows, views) = next(&mut rt);
        assert!(near(shows, 1.0 - frame as f32 / 12.0) && views == 0, "{frame}: {shows}, {views} views");
    }
    rt.update(|s, _| s.a = Some("two"));
    for (frame, built) in [(4, 1), (3, 0), (2, 0), (1, 0)] {
        let (shows, views) = next(&mut rt);
        assert!(near(shows, 1.0 - frame as f32 / 12.0) && views == built, "back, {frame}: {shows}, {views} views");
    }
    let landed: usize = (0..3).map(|_| next(&mut rt).1).sum();
    assert_eq!((next(&mut rt), landed), ((1.0, 0), 1), "there, and at rest");
    rt.update(|s, _| s.a = None);
    let all: usize = (0..16).map(|_| next(&mut rt).1).sum();
    assert!(rt.find("a").is_none() && all == 2 && rt.next_wake().is_none(), "gone after {all} views");
}
