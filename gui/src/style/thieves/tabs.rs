//! The Phantom Thieves' tab bar (the tabs' design on the desk): each tab a Highlight's tab shape
//! ([`super::highlight`]): the tab picked wipes its red slab in from the left as the one left wipes
//! its own out (the user, `fc196a2b`: the wipe over round 3's one sliding slab), the label on it in
//! paper; a zigzag under a tab not picked on hover; the keyboard focus a thin cyan sliver along the
//! tab's foot (the user, desk `4db16bef`).
//!
//! Every tab bar is drawn this way: Settings' pages and the details pane's Files and Info.

use rune::{Color, El, el, row, text};

use crate::ui::{On, Place, Shape, TabsData, TabsPlace, TabsWiring, Ui};

/// How tall a Settings tab is: the segmented control's height.
const SETTINGS_TAB: f32 = 28.0;

/// The label's ink on the slab: paper, as the design sets it.
fn paper() -> Color {
    rune::color::hex("#f4f2ec").expect("a hex color")
}

/// The tab bar's slot ([`crate::ui::blocks::TabBar`]).
pub fn tab_bar(ui: &Ui, t: &TabsData, lead: Option<El>, wiring: &TabsWiring) -> El {
    let k = ui.tokens();
    // The wiring's focus, a frame late, for the highlight's focus mark.
    let focused = wiring.focused();
    let tabs = t.tabs.iter().enumerate().map(|(i, tab)| {
        let on = i == t.selected;
        let ink = if on { paper() } else { k.c.text_muted };
        let label = text(tab.label.clone()).font(k.ty.text_small_medium).color(ink);
        let lit = ui
            .highlight(tab.key.clone(), Shape::Tab, On::Ground, Place::PaneTab)
            .index(i)
            .selected(on)
            .cursor(focused == Some(i))
            .on_select(wiring.pick(i))
            .build(label)
            .no_focus_ring();
        wiring.tab(i, lit)
    });
    match t.place {
        TabsPlace::Settings => row().center().child(wiring.bar(row().h(SETTINGS_TAB).children(tabs))),
        TabsPlace::Pane => {
            let rule = el().key("rule").pin(Some(0.0), None, Some(0.0), Some(0.0)).h(1.0).fill(k.c.border_weak);
            let bar = row().px(ui.spacing().s5).gap(ui.spacing().tabs_gap - 2.0 * super::highlight::TAB_REACH).child(rule);
            wiring.bar(bar.children(lead).children(tabs))
        }
    }
}
