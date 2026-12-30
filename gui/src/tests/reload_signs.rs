//! Full Moon's and Dark Hour's icons and signs.

use rune::{Env, Runtime};

use crate::style::reload::BOTH;
use crate::style::{Look, ThemeHalf};
use crate::ui::{Icon, Mark, MarkData, Tone, Ui};

#[test]
fn every_icon_has_a_drawing_of_the_set() {
    let phantoms = Look::phantom(true).ui;
    for style in BOTH {
        let drawn = ThemeHalf::defaults(style).build().blocks;
        for &i in Icon::ALL {
            let drawing = drawn.icon(i);
            assert!(!std::ptr::eq(drawing, phantoms.icon(i)), "{style}: {i:?} is Phantom's");
            assert!(drawing.name.starts_with("reload-"), "{style}: {i:?} is {}", drawing.name);
        }
    }
}

#[test]
fn each_tones_dot_has_its_shape() {
    let view = |(ui, tone): &(Ui, Tone), _: &mut rune::Cx<(Ui, Tone)>| {
        ui.mark(MarkData { key: "status-dot", mark: Mark::Dot, tone: *tone, live: true })
    };
    for style in BOTH {
        let ui = Look::build(&ThemeHalf::defaults(style)).ui;
        for (tone, shape) in
            [(Tone::Good, "dot-disc"), (Tone::Muted, "dot-ring"), (Tone::Warning, "dot-warning"), (Tone::Error, "dot-error")]
        {
            let mut rt = Runtime::new((ui.clone(), tone), view, (100.0, 100.0), Env { system_dark: true, scale: 2.0 });
            rt.frame(0.0);
            let keys: Vec<String> = rt.elements().into_iter().filter_map(|e| e.key).filter(|k| k.starts_with("dot-")).collect();
            assert_eq!(keys, [shape], "{style}: {tone:?}");
            // The triangle's foot is wider than the others: it keeps more room after it.
            let wide = kit::natural_width(&ui.mark(MarkData { key: "status-dot", mark: Mark::Dot, tone, live: true }));
            assert_eq!(wide, if tone == Tone::Warning { 10.0 } else { 7.0 }, "{style}: {tone:?}");
        }
    }
}
