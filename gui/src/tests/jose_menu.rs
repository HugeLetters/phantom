//! The menus of Jose's shop (#1324): the lit row's flag comes and sways without the view, and under Reduce Motion nothing in the
//! menu moves.

use rune::Runtime;

use super::asleep::Asleep;
use super::progress::in_style;
use super::{FRAME, app, right_click_row, settle, wait, with_an_album};
use crate::model::Phantom;
use crate::style::jose::JOSE;

/// A torrent's menu open in the shop, its sky held still, so that what's drawn again is the menu's and the list's.
fn open() -> Runtime<Phantom> {
    let mut rt = app(with_an_album().paused());
    in_style(&mut rt, &JOSE);
    settle(&mut rt);
    rt.state.screen.locals.hold_turning(true);
    right_click_row(&mut rt, 1);
    wait(&mut rt, 1.0);
    rt
}

#[test]
fn a_lit_rows_flag_moves_without_the_view_and_the_menu_stands_still_under_reduce_motion() {
    let mut rt = open();
    let [x, y, w, h] = rt.elements().into_iter().find(|e| !e.exiting && e.role == "menuitem").expect("an item").rect;
    rt.pointer_move(x + w / 2.0, y + h / 2.0);
    wait(&mut rt, 1.0);
    let mut window = Asleep::new(rt, 0.5, |s| &s.screen.locals);
    let built = window.rt.state.screen.locals.views();
    let frames = window.pass(2.0);
    assert!((55..=65).contains(&frames), "thirty a second: {frames} in 2 s");
    assert_eq!(window.rt.state.screen.locals.views(), built, "no view is built for what sways");
    window.rt.set_system_reduced_motion(true);
    window.handle();
    window.pass(2.0);
    assert_eq!(window.pass(5.0), 0, "under Reduce Motion the window sleeps");
}

#[test]
fn a_menu_too_tall_for_the_window_has_its_thumb_inside_the_pane() {
    let mut rt = open();
    rt.set_viewport((640.0, 240.0), 2.0);
    wait(&mut rt, 1.0);
    let rect = |key: &str| rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).expect("drawn").rect;
    let ([x, _, w, _], [left, _, wide, _]) = (rect("row-menu-menu"), rect("look-thumb"));
    assert!(left >= x && left + wide <= x + w, "the thumb at {left}..{}, the pane at {x}..{}", left + wide, x + w);
}

/// A submenu opened while its menu is on the way in grows with it: its box stays in proportion to the menu's.
#[test]
fn a_submenu_opened_as_its_menu_comes_grows_with_it() {
    let mut rt = app(with_an_album().paused());
    in_style(&mut rt, &JOSE);
    settle(&mut rt);
    rt.state.screen.locals.hold_turning(true);
    let (x, y) = rt.find("1/name").expect("the row");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    (0..2).for_each(|_| _ = rt.frame(FRAME));
    let [x, y, w, h] = rt.elements().into_iter().find(|e| e.label.as_deref() == Some("Copy")).expect("Copy").rect;
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    let widths = |rt: &Runtime<Phantom>| {
        // The rows' boxes: the one the menu's role is on stands round the pane, unscaled.
        let drawn = rt.elements().into_iter().filter(|e| !e.exiting);
        let menus: Vec<f32> = drawn.filter(|e| e.key.as_deref().is_some_and(|k| k.ends_with("-menu"))).map(|e| e.rect[2]).collect();
        <[f32; 2]>::try_from(menus).ok()
    };
    let seen: Vec<[f32; 2]> = (0..30)
        .filter_map(|_| {
            rt.frame(FRAME);
            widths(&rt)
        })
        .collect();
    let [menu, sub] = *seen.last().expect("the menu and its submenu");
    for [m, s] in &seen {
        assert!((s / m - sub / menu).abs() < 0.005, "the submenu at {s} beside its menu at {m}; at rest {sub} beside {menu}: {seen:?}");
    }
}

/// The sky and the status bar's flag go on behind an open menu, and no view is built for their pictures.
#[test]
fn the_sky_and_the_flag_move_behind_a_menu_without_the_view() {
    let mut rt = app(with_an_album().paused());
    in_style(&mut rt, &JOSE);
    right_click_row(&mut rt, 1);
    rt.state.screen.locals.hold_turning(false);
    rt.window_focus(true);
    wait(&mut rt, 1.0);
    let (views, drawn) = (rt.state.screen.locals.views(), rt.retained_stats().splices);
    wait(&mut rt, 1.0);
    assert_eq!(rt.state.screen.locals.views(), views, "no view is built");
    assert!(rt.retained_stats().splices > drawn + 20, "the sky moved");
    assert!(rt.elements().iter().any(|e| e.role == "menu"), "the menu is open");
}
