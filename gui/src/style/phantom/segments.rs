//! Phantom's segments. A choice is the kit's neutral drawing. Tabs, straight on the window (Settings'),
//! are rune-kit's segmented control; on a panel, labels, each a Highlight's tab shape, in the text color
//! when shown, over an accent line, a hairline under them.

use std::rc::Rc;

use rune::{El, el, row, text};
use rune_kit::SegmentedControl;

use kit::{Ground, SegmentsData, SegmentsSlot, SegmentsWiring, Shape, Ui};

pub fn slot() -> SegmentsSlot {
    SegmentsSlot { draw: Rc::new(segments), width: Rc::new(kit::segments::choice_width) }
}

fn segments(ui: &Ui, s: &SegmentsData, lead: Option<El>, wiring: &SegmentsWiring) -> El {
    if !s.tabs {
        return kit::segments::choice(ui, s, wiring);
    }
    match ui.ground() {
        Ground::Main => {
            let labels: Vec<&str> = s.segments.iter().map(|t| t.label.as_str()).collect();
            let control = wiring.segmented(SegmentedControl::new(&labels, Some(s.selected)).label(s.label).fit());
            row().center().child(wiring.hand_over(control.build(ui.tokens())))
        }
        _ => {
            let k = ui.tokens();
            let tabs = s.segments.iter().enumerate().map(|(i, tab)| {
                let on = i == s.selected;
                let color = if on { k.c.text_base } else { k.c.text_muted };
                let label = text(tab.label.clone()).font(k.ty.text_small_medium).color(color);
                let lit = ui.highlight(tab.key.clone(), Shape::Tab).selected(on).on_select(wiring.pick(i)).build(|_| label).focus_ring(
                    2.0,
                    1.0,
                    k.c.border_focus,
                );
                wiring.segment(i, lit)
            });
            let rule = el().key("rule").pin(Some(0.0), None, Some(0.0), Some(0.0)).h(1.0).fill(k.c.border_weak);
            let bar = row().px(ui.spacing().s5).gap(ui.spacing().tabs_gap).child(rule).children(lead).children(tabs);
            wiring.group(bar.key(s.key.to_owned()))
        }
    }
}
