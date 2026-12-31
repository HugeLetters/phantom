//! The icons of Jose's shop (#1324).

use crate::style::jose::JOSE;
use crate::style::{Look, ThemeHalf};
use crate::ui::Icon;

#[test]
fn every_icon_is_the_shops_and_inside_its_box() {
    let (drawn, phantoms) = (ThemeHalf::defaults(&JOSE).build().blocks, Look::phantom(true).ui);
    for &i in Icon::ALL {
        let drawing = drawn.icon(i);
        assert!(!std::ptr::eq(drawing, phantoms.icon(i)), "{i:?} is Phantom's");
        let (_, d) = drawing.body.split_once(r#" d=""#).expect("a path");
        let d = d.split_once('"').expect("a path's end").0;
        let at =
            d.split(|c: char| c == ' ' || c.is_ascii_uppercase()).filter(|n| !n.is_empty()).map(|n| n.parse::<f32>().expect("a number"));
        let at: Vec<f32> = at.collect();
        assert!(!at.is_empty() && at.len().is_multiple_of(2), "{i:?}");
        assert!(at.iter().all(|v| (0.0..=drawing.view).contains(v)), "{i:?} leaves its box: {at:?}");
    }
}
