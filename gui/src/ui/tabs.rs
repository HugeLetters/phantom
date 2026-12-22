//! The tab bar, a kit part's use ([design/ui-kit.md](../../../design/ui-kit.md) §2, part 7,
//! Segments: tabs), and what a style puts in the titlebar band's free room (a logo).
//!
//! The tab bar is headless in Phantom: the screen gives its tabs, the one shown and what a pick
//! does; the [`TabsWiring`] carries the behaviour (each tab's key, role, name and press, Tab
//! reaching the shown tab, the arrows picking the one beside it); the look's `tab_bar` slot draws
//! it all ([ADR 0016]). Phantom's own slot draws each [`TabsPlace`] as before the kit: Settings'
//! tabs as rune-kit's `SegmentedControl`, the details pane's as labels over an accent line.
//!
//! [ADR 0016]: ../../../docs/adr/0016-styles-build-input-blocks.md

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rune::{BoolHandler, El, Tx, TxHandler, el, row, text};
use rune_kit::SegmentedControl;

use super::{On, Place, Shape, Ui, keyed};

/// Which free room of the band, either side of the link field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BandSide {
    /// Between the field and what's at the band's left end: the traffic lights on the Mac; off it,
    /// the window buttons or the ☰ (whichever sits at the left).
    Left,
    /// Between Add file… and what's at the band's right end: on the Mac, Resume; off it, the ☰ or
    /// the window buttons (whichever sits at the right).
    Right,
}

/// Which of Phantom's tab bars it is, for Phantom's own slot alone: each still draws as it did
/// before the tab bar was a slot. Every other style ignores it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabsPlace {
    /// Settings' pages, in the window's title band: rune-kit's segmented control.
    Settings,
    /// The details pane's Files and Info: labels over an accent line, a hairline under the bar.
    Pane,
}

/// One tab: what it's found by and its label.
pub struct Tab {
    pub key: String,
    pub label: String,
}

/// What a style's tab bar slot draws from ([`super::blocks::TabBar`]).
pub struct TabsData<'a> {
    /// The bar's key, and its local state's ([`Ui::local`]): unique in the window.
    #[allow(dead_code, reason = "part of the slot; no style that ships keeps state of its own for the bar now")]
    pub key: &'a str,
    /// What the tab list is named, for a screen reader.
    pub label: &'a str,
    pub tabs: &'a [Tab],
    /// The tab shown.
    pub selected: usize,
    /// Phantom's own place for it ([`TabsPlace`]): only Phantom's slot reads it.
    pub place: TabsPlace,
}

/// What a pick runs, on the window's state `S`, kept apart from its type.
type Picks<S> = Rc<dyn Fn(&mut S, usize, &mut Tx)>;

/// Hands a bar's [`Picks`] (as `dyn Any`) to a segmented control, for the `S` it was made for.
type ToSegmented = Rc<dyn Fn(&dyn Any, SegmentedControl) -> SegmentedControl>;

/// Which tab has the keyboard focus, kept between frames: the bar's local state.
#[derive(Default)]
struct Focus {
    tab: Option<usize>,
}

/// A tab bar's behaviour, handed to the slot that draws it: put [`Self::tab`] on each tab and
/// [`Self::bar`] on the row holding them, or hand the picks to rune-kit's segmented control
/// ([`Self::segmented`]) and put it in place ([`Self::hand_over`]).
pub struct TabsWiring {
    key: String,
    label: String,
    labels: Vec<String>,
    keys: Vec<String>,
    selected: usize,
    /// One press per tab: picks it.
    picks: Vec<TxHandler>,
    /// The picks as rune-kit's segmented control takes them: `Picks<S>`.
    kit: Rc<dyn Any>,
    /// Hands `kit` to a segmented control, `S` known.
    segmented: ToSegmented,
    handed: Cell<bool>,
    focus: Rc<RefCell<Focus>>,
}

impl TabsWiring {
    /// The tab with the keyboard focus, shown (focus from a click shows nothing), as the wiring
    /// last saw it: a style draws the focus mark from it, as a highlight's from its flag.
    pub fn focused(&self) -> Option<usize> {
        self.focus.borrow().tab
    }

    /// The press that picks tab `i`, for a style's own element (a Highlight's select).
    pub fn pick(&self, i: usize) -> TxHandler {
        self.picks[i].clone()
    }

    /// Puts tab `i`'s behaviour on `tab`: its key, the tab role, its name and whether it's shown,
    /// focus (Tab reaches the shown tab; in the bar, the arrows move to the tab beside it, which
    /// picks it, wrapping), and a pointer cursor. Its press is the pick's ([`Self::pick`]): give it
    /// to the element that takes the click, as a Highlight's select.
    pub fn tab(&self, i: usize, tab: El) -> El {
        let on = i == self.selected;
        let tab = tab
            .key(self.keys[i].clone())
            .cursor(rune::Cursor::Pointer)
            .role("tab")
            .label(self.labels[i].clone())
            .checked(on)
            .focusable(true)
            .focus_selected(on)
            .position_in_set(i + 1, self.labels.len());
        let focus = self.focus.clone();
        let tab = tab.chain_on_focus_change_handler(BoolHandler::any(move |on, tx| {
            let mut f = focus.borrow_mut();
            if on && tx.focus_visible() {
                f.tab = Some(i);
            } else if f.tab == Some(i) {
                f.tab = None;
            }
        }));
        super::tab_stop(tab)
    }

    /// Puts the bar's behaviour on the row holding the tabs: the tab list, named, its arrows moving
    /// between the tabs.
    pub fn bar(&self, row: El) -> El {
        row.key(self.key.clone()).role("tablist").label(self.label.clone()).focus_group()
    }

    /// `control` with the picks on it: rune-kit's segmented control, for a style that draws the
    /// bar as one. Then [`Self::hand_over`] what it builds.
    pub fn segmented(&self, control: SegmentedControl) -> SegmentedControl {
        assert!(!self.handed.replace(true), "tab bar {}: its picks are handed out once", self.key);
        (self.segmented)(&*self.kit, control)
    }

    /// Puts a kit component that has its own tabs' behaviour in place, keyed as the bar.
    pub fn hand_over(&self, built: El) -> El {
        keyed(&self.key, built)
    }
}

impl Ui {
    /// A tab bar keyed `key`, named `label` for a screen reader, at Phantom's `place`: `tabs`, the
    /// `selected` one shown; picking one calls `on_pick` with its index. `lead` is what the screen
    /// puts in the bar before the tabs (the details pane's one-line header), drawn as is.
    #[allow(clippy::too_many_arguments)]
    pub fn tab_bar<S: 'static>(
        &self,
        key: &str,
        label: &str,
        place: TabsPlace,
        tabs: Vec<Tab>,
        selected: usize,
        lead: Option<El>,
        on_pick: impl Fn(&mut S, usize) + Clone + 'static,
    ) -> El {
        let picks = (0..tabs.len())
            .map(|i| {
                let on_pick = on_pick.clone();
                TxHandler::new(move |s: &mut S, _: &mut Tx| on_pick(s, i))
            })
            .collect();
        let kit: Picks<S> = Rc::new(move |s: &mut S, i, _: &mut Tx| on_pick(s, i));
        let wiring = TabsWiring {
            key: key.to_owned(),
            label: label.to_owned(),
            labels: tabs.iter().map(|t| t.label.clone()).collect(),
            keys: tabs.iter().map(|t| t.key.clone()).collect(),
            selected,
            picks,
            kit: Rc::new(kit),
            segmented: Rc::new(|kit: &dyn Any, control: SegmentedControl| {
                let kit = kit.downcast_ref::<Picks<S>>().expect("the picks of the bar's window").clone();
                control.on_pick(move |s: &mut S, i, tx| kit(s, i, tx))
            }),
            handed: Cell::new(false),
            focus: self.local::<Focus>(&format!("{key}\u{0}tabs focus")),
        };
        let data = TabsData { key, label, tabs: &tabs, selected, place };
        (self.blocks.tab_bar)(self, &data, lead, &wiring)
    }

    /// What the look draws in the band's free room on `side` (a style's logo); the screen
    /// keeps the room a place to drag the window by.
    pub fn band(&self, side: BandSide) -> El {
        (self.blocks.band)(self, side)
    }
}

/// Phantom's tab bar: Settings' as rune-kit's segmented control; the pane's as its labels, each a
/// Highlight's tab shape, in the text color when shown, over an accent line, a hairline under them.
pub(super) fn phantom_tab_bar(ui: &Ui, t: &TabsData, lead: Option<El>, wiring: &TabsWiring) -> El {
    match t.place {
        TabsPlace::Settings => {
            let labels: Vec<&str> = t.tabs.iter().map(|t| t.label.as_str()).collect();
            let control = wiring.segmented(SegmentedControl::new(&labels, Some(t.selected)).label(t.label).fit());
            row().center().child(wiring.hand_over(control.build(&ui.k)))
        }
        TabsPlace::Pane => {
            let k = &ui.k;
            let tabs = t.tabs.iter().enumerate().map(|(i, tab)| {
                let on = i == t.selected;
                let color = if on { k.c.text_base } else { k.c.text_muted };
                let label = text(tab.label.clone()).font(k.ty.text_small_medium).color(color);
                let lit = ui
                    .highlight(tab.key.clone(), Shape::Tab, On::Ground, Place::PaneTab)
                    .selected(on)
                    .on_select(wiring.pick(i))
                    .build(label)
                    .focus_ring(2.0, 1.0, k.c.border_focus);
                wiring.tab(i, lit)
            });
            let rule = el().key("rule").pin(Some(0.0), None, Some(0.0), Some(0.0)).h(1.0).fill(k.c.border_weak);
            let bar = row().px(ui.spacing().s5).gap(ui.spacing.tabs_gap).child(rule).children(lead).children(tabs);
            wiring.bar(bar)
        }
    }
}

/// Phantom puts nothing in the band's free room: it's only there to drag the window by.
pub(super) fn phantom_band(_: &Ui, _: BandSide) -> El {
    el()
}
