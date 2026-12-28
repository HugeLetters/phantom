//! Phantom Thieves' icons beside Phantom's.

use rune::Icon as Drawing;

use crate::style::{Look, ThemeHalf, thieves::THIEVES};
use crate::ui::Icon;

/// The paths' numbers, x and y in turn.
fn numbers(drawing: &Drawing) -> Vec<f32> {
    let paths = drawing.body.split(r#" d=""#).skip(1);
    let d: String = paths.map(|path| path.split_once('"').expect("a path's end").0).collect();
    d.split(['M', 'L', 'Z', ' ']).filter(|n| !n.is_empty()).map(|n| n.parse().expect("a number")).collect()
}

#[test]
fn every_icon_is_cut_out_inside_its_box() {
    let (drawn, phantoms) = (ThemeHalf::defaults(&THIEVES).build().blocks, Look::phantom(true).ui);
    for &i in Icon::ALL {
        let drawing = drawn.icon(i);
        assert!(!std::ptr::eq(drawing, phantoms.icon(i)), "{i:?} is Phantom's");
        let at = numbers(drawing);
        assert!(!at.is_empty() && at.len().is_multiple_of(2), "{i:?}");
        assert!(at.iter().all(|v| (0.0..=drawing.view).contains(v)), "{i:?} leaves its box: {at:?}");
    }
}
