//! Phantom's tab bar: straight on the window (Settings') rune-kit's segmented control; on a panel its labels, each a
//! Highlight's tab shape, in the text color when shown, over an accent line, a hairline under them.

use rune::{El, el, row, text};
use rune_kit::SegmentedControl;

use crate::ui::{BandSide, Ground, Shape, TabsData, TabsWiring, Ui};

pub fn tab_bar(ui: &Ui, t: &TabsData, lead: Option<El>, wiring: &TabsWiring) -> El {
    match ui.ground() {
        Ground::Main => {
            let labels: Vec<&str> = t.tabs.iter().map(|t| t.label.as_str()).collect();
            let control = wiring.segmented(SegmentedControl::new(&labels, Some(t.selected)).label(t.label).fit());
            row().center().child(wiring.hand_over(control.build(ui.tokens())))
        }
        _ => {
            let k = ui.tokens();
            let tabs = t.tabs.iter().enumerate().map(|(i, tab)| {
                let on = i == t.selected;
                let color = if on { k.c.text_base } else { k.c.text_muted };
                let label = text(tab.label.clone()).font(k.ty.text_small_medium).color(color);
                let lit = ui.highlight(tab.key.clone(), Shape::Tab).selected(on).on_select(wiring.pick(i)).build(|_| label).focus_ring(
                    2.0,
                    1.0,
                    k.c.border_focus,
                );
                wiring.tab(i, lit)
            });
            let rule = el().key("rule").pin(Some(0.0), None, Some(0.0), Some(0.0)).h(1.0).fill(k.c.border_weak);
            let bar = row().px(ui.spacing().s5).gap(ui.spacing().tabs_gap).child(rule).children(lead).children(tabs);
            wiring.bar(bar)
        }
    }
}

/// Nothing goes in the band's free room: it's only there to drag the window by.
pub fn band(_: &Ui, _: BandSide) -> El {
    el()
}
