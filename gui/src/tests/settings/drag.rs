//! What a drag in a color picker makes the app do again, counted (#1683): each move is one color, and what doesn't
//! depend on it isn't worked out anew.

use std::cell::Cell;
use std::rc::Rc;

use super::{Desk, appearance_tab, press};
use crate::model::settings::Side;
use crate::style::oklab::{Gamut, HUES};
use crate::style::theme::{Looks, Theme};
use crate::style::{BEGUN_LISTED, BUILT, ThemeHalf, thieves::THIEVES};
use crate::tests::FRAME;

/// What a frame took: style halves built, hues worked out, views of Settings built.
type Work = [usize; 3];

fn work(d: &Desk) -> Work {
    [BUILT.get(), HUES.get(), d.settings.state.locals.views() as usize]
}

/// The work of a frame in which the pointer, held in `field`, goes on by `by` in `moves` steps.
fn moved(d: &mut Desk, field: &str, moves: usize, by: (f32, f32)) -> Work {
    let (x, y) = d.settings.find(field).expect("its picker is open");
    d.settings.pointer_move(x, y);
    d.settings.pointer_down(x, y);
    d.settle();
    let before = work(d);
    for i in 1..=moves {
        let part = i as f32 / moves as f32;
        d.settings.pointer_move(x + by.0 * part, y + by.1 * part);
    }
    d.settings.frame(FRAME);
    let after = work(d);
    if field.ends_with("square") {
        let mark = |e: &rune::ElementInfo| !e.exiting && e.path.contains(field) && e.rect[2..] == [12.0, 12.0];
        // Phantom Thieves' mark is a shape, not an element.
        if let Some(e) = d.settings.elements().into_iter().find(mark) {
            let off = (e.rect[0] + 6.0 - x - by.0).abs().max((e.rect[1] + 6.0 - y - by.1).abs());
            assert!(off < 0.1, "{field}'s mark is {off} points from the pointer in the frame of its move");
        }
    }
    d.settings.pointer_up(x + by.0, y + by.1);
    d.settle();
    std::array::from_fn(|i| after[i] - before[i])
}

/// The square's width and the bar's: a hue a column, worked out once an image.
const COLUMNS: [usize; 2] = [304, 16];
/// The two saved themes' chips show their halves' colors.
const CHIPS: usize = 4;

#[test]
fn a_drag_in_the_theme_sheets_picker_builds_only_the_look_it_changes() {
    for gamut in [Gamut::P3, Gamut::Srgb] {
        for edit in ["active-edit", "preset-0-edit"] {
            let mut d = appearance_tab();
            let kept = Rc::new(Cell::new(0));
            let keep = kept.clone();
            *d.main.state.looks.borrow_mut() = Looks::new(Theme::fresh(), move |_: &Theme| keep.set(keep.get() + 1));
            d.settings.state.screen = gamut;
            press(&mut d, edit);
            press(&mut d, "edit-accent-light-swatch");
            for (part, by, columns) in [("square", (40.0, 20.0), COLUMNS[1]), ("bar", (0.0, 30.0), COLUMNS[0])] {
                for moves in [1, 3] {
                    let [built, hues, views] = moved(&mut d, &format!("edit-accent-light-{part}"), moves, by);
                    let at = format!("{edit}, {part}, {moves} moves, {gamut:?}");
                    assert!(built <= moves + CHIPS, "{at}: {built} halves built");
                    assert!(hues <= columns + 2 * moves, "{at}: {hues} hues worked out");
                    assert_eq!(views, 1, "{at}: views built");
                }
            }
            assert_eq!(kept.get(), 0, "{edit}: nothing is written before Done");
        }
    }
}

#[test]
fn a_drag_in_the_app_icons_picker_builds_no_look() {
    BEGUN_LISTED.set(true);
    for thieves in [false, true] {
        let mut d = appearance_tab();
        if thieves {
            let half = ThemeHalf::defaults(&THIEVES);
            *d.main.state.looks.borrow_mut() = Looks::new(Theme { light: half.clone(), dark: half }, |_: &Theme| {});
            d.settle();
        }
        d.settings.state.screen = Gamut::P3;
        d.settings.update(|s, _| crate::model::settings::customize::open(s));
        d.settle();
        d.settings.update(|s, _| crate::model::settings::customize::open_picker(s, Side::Both, "tile"));
        d.settle();
        for (part, by, columns) in [("square", (40.0, 20.0), COLUMNS[1]), ("bar", (0.0, 30.0), COLUMNS[0])] {
            let [built, hues, views] = moved(&mut d, &format!("customize-tile-both-{part}"), 1, by);
            // A look that isn't Phantom's takes the ghost's colors from a fresh one's, a half each, for the icon shown
            // and for the one kept.
            let ghosts = if thieves { 4 } else { 0 };
            assert!(built <= CHIPS + ghosts, "thieves {thieves}, {part}: {built} halves built");
            assert!(hues <= columns + 2, "thieves {thieves}, {part}: {hues} hues worked out");
            assert_eq!(views, 1, "thieves {thieves}, {part}: views built");
        }
    }
    BEGUN_LISTED.set(false);
}
