//! PROOF ONLY: the menu as rune-kit draws it, before Phantom's own rows.
#![allow(dead_code)]
use super::menu::*;
use super::{Ground, Ui, note_words, shorten_middle};
use client::display::Sentence;
use rune::{El, HasPopup, Tx, el, row};
use rune_kit::{MenuEntry, MenuItem, Placement};
type OnSub<S> = std::rc::Rc<dyn Fn(&mut S, &str, bool)>;
thread_local! { pub static RUNE_WAY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
const EDGE: f32 = 8.0;
static BLANK: rune::Icon = rune::Icon { name: "phantom-blank", view: 16.0, body: "" };

/// The narrowest a submenu is, as the kit has it.
const SUB_MIN_WIDTH: f32 = 160.0;
/// An item's icon, and the kit's gap between an item's parts.
const ICON: f32 = 14.0;
const GAP: f32 = 8.0;

/// What a menu of `entries` gives an item besides its label and key: its padding (12 and 6), the
/// icon's slot and its gap in a menu with a [`gutter`], the column the kit keeps at the right in
/// a menu with a check (16, a gap each side of its spacer), the frame's padding (2 a side), and two
/// points to spare, as widths round.
fn rune_around(entries: &[Entry]) -> f32 {
    let icon = if gutter(entries) { ICON + GAP } else { 0.0 };
    let checks = entries.iter().any(|e| matches!(e, Entry::Choice { checked: Some(_), .. } | Entry::Disabled { checked: Some(_), .. }));
    let column = if checks { 2.0 * GAP + 16.0 } else { 0.0 };
    12.0 + 6.0 + icon + column + 4.0 + 2.0
}

impl Ui {
    pub fn rune_off_notes<S: 'static>(
        &self,
        menu: &str,
        entries: &[Entry],
        shown: Option<&str>,
        layout: impl Fn(&str) -> Option<[f32; 4]>,
        on_press: impl Fn(&mut S, &str) + Clone + 'static,
        layer: &mut Vec<El>,
    ) {
        for (id, why) in off_items(entries) {
            let item = off_key(menu, id);
            let Some([_, _, w, h]) = layout(&item) else { continue };
            let (press, own) = (on_press.clone(), id.to_owned());
            layer.push(
                el().key(format!("{item}-zone"))
                    .size(w, h)
                    .anchored(item.clone(), rune::Side::Bottom, rune::Align::Start, -h)
                    .a11y_hidden()
                    .on_press(move |s: &mut S| press(s, &own)),
            );
            if shown == Some(id) {
                {
                    let item = off_key(menu, id);
                    self.tooltip_under(&format!("{item}-note"), &item, why.clone(), layer)
                };
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn rune_built_menu<S: 'static>(
        &self,
        least: f32,
        key: impl Into<String>,
        trigger: El,
        open: Option<At>,
        entries: Vec<Entry>,
        on_pick: impl Fn(&mut S, &str, &mut Tx) + Clone + 'static,
        on_sub: Option<OnSub<S>>,
        on_close: impl Fn(&mut S) + 'static,
        layer: &mut Vec<El>,
    ) -> El {
        self.float(Ground::Raised, layer, |ui, layer| {
            ui.rune_menu_on_its_ground(least, key, trigger, open, entries, on_pick, on_sub, on_close, layer)
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn rune_menu_on_its_ground<S: 'static>(
        &self,
        least: f32,
        key: impl Into<String>,
        trigger: El,
        open: Option<At>,
        entries: Vec<Entry>,
        on_pick: impl Fn(&mut S, &str, &mut Tx) + Clone + 'static,
        on_sub: Option<OnSub<S>>,
        on_close: impl Fn(&mut S) + 'static,
        layer: &mut Vec<El>,
    ) -> El {
        // As wide as its widest item, so no label is cut ("Delete 3 torrents (files to the
        // Trash)"), and never narrower than a short menu has always been. Only where the window
        // hasn't the room is it narrower, its long names cut in the middle.
        let room = self.window_size().map_or(f32::MAX, |(w, _)| w - 2.0 * EDGE);
        let width = self.rune_menu_width(&entries).max(least).min(room);
        let (with_gutter, pad) = (gutter(&entries), rune_around(&entries));
        let key = key.into();
        let mut menu = rune_kit::Menu::new(key.clone()).open(open.is_some()).min_width(width);
        menu = match open {
            Some(At::Point(x, y)) => menu.at(x, y),
            Some(At::Below) | None => menu.placement(Placement::BottomStart).gutter(4.0),
        };
        for entry in entries {
            menu = match entry {
                Entry::Separator => menu.separator(),
                item => menu.item(self.rune_menu_item(&key, item, with_gutter, room, pad, &on_pick, on_sub.as_ref())),
            };
        }
        // The kit draws a checked item's mark at the right edge; Phantom's is the icon in the gutter
        // (the style's `Icon::Check`), so the kit's is blanked (its state stays, for screen readers).
        let mut kit = self.k.clone();
        kit.glyph.check_small = &BLANK;
        // The trigger goes into the kit's anchor here, not through `Menu::trigger`: the kit would also
        // have Return open the menu (`press_on_return`), and in a dialog Return is the default button's.
        let trigger = match open {
            Some(At::Point(..)) => trigger,
            Some(At::Below) => trigger.expanded(true).has_popup(HasPopup::Menu).controls(format!("{key}-menu")),
            None => trigger.expanded(false).has_popup(HasPopup::Menu),
        };
        menu.on_close(on_close).build(&kit, layer).child(trigger)
    }

    /// A choice, or a submenu with its own, as the kit draws it, in a menu with a `gutter` or not.
    #[allow(clippy::too_many_arguments)]
    fn rune_menu_item<S: 'static>(
        &self,
        menu: &str,
        entry: Entry,
        with_gutter: bool,
        // The widest the window lets a menu be, and what of its width isn't label or key ([`rune_around`]).
        room: f32,
        pad: f32,
        on_pick: &(impl Fn(&mut S, &str, &mut Tx) + Clone + 'static),
        on_sub: Option<&OnSub<S>>,
    ) -> MenuItem {
        let (id, label, icon) = match &entry {
            Entry::Choice { id, label, icon, .. } | Entry::Sub { id, label, icon, .. } | Entry::Disabled { id, label, icon, .. } => {
                (id.clone(), label.clone(), *icon)
            }
            Entry::Separator => unreachable!("not an item"),
        };
        let pick = on_pick.clone();
        // What the menu's width leaves the label, past what [`Ui::rune_menu_width`] counts rune_around it.
        let rest = match &entry {
            Entry::Choice { hint, .. } | Entry::Disabled { hint, .. } => hint.as_deref().map_or(0.0, |h| GAP + self.rune_hint_width(h)),
            Entry::Sub { .. } => GAP + 16.0,
            Entry::Separator => 0.0,
        };
        let space = room - pad - rest;
        let shown = shorten_middle(&label, |t| self.label_width(t) <= space);
        let cut = shown != label;
        // The kit writes a label in letters alone. One with signs goes in the place before it, its icon with it.
        let signed = super::signs::has_sign(&shown);
        let mut item = MenuItem::new(if signed { "" } else { &*shown }).on_select_tx(move |s: &mut S, tx: &mut Tx| pick(s, &id, tx));
        if cut || signed {
            item = item.a11y_label(label.clone());
        }
        if cut {
            item = item.help(label);
        }
        item = match icon {
            _ if signed => {
                let slot = match icon {
                    Some(icon) => Some(rune::icon(self.icon(icon), ICON).color(self.k.c.icon_base)),
                    None => with_gutter.then(|| el().w(ICON).h(ICON)),
                };
                let words = self.signed(&shown, self.k.ty.ui_compact, self.k.c.text_base);
                // The kit's gap before the label that isn't there.
                item.lead(row().gap(GAP).center_y().children(slot).child(words).mr(-GAP))
            }
            Some(icon) => item.icon(self.icon(icon)),
            // An empty slot the icon's size, so every label starts at the same x.
            None if with_gutter => item.lead(el().w(ICON).h(ICON)),
            None => item,
        };
        match entry {
            Entry::Choice { hint, checked, .. } => {
                if let Some(on) = checked {
                    item = item.checked(on);
                }
                match hint {
                    Some(hint) => item.shortcut(hint),
                    None => item,
                }
            }
            Entry::Disabled { id, checked, hint, why, .. } => {
                let mut item = item.disabled(true);
                if let Some(why) = why {
                    // Keyed by what it is, so [`Ui::rune_off_notes`] finds where it was drawn.
                    // The kit's item has no description but its tip, so it's read cut here; the note a
                    // press shows is read whole.
                    item = item.key(off_key(menu, &id)).help(note_words(&why));
                }
                if let Some(hint) = hint {
                    item = item.shortcut(hint);
                }
                match checked {
                    Some(on) => item.checked(on),
                    None => item,
                }
            }
            Entry::Sub { id, entries, open, .. } => {
                // As wide as its widest item, as the menu itself is: no label cut.
                let width = self.rune_menu_width(&entries).max(SUB_MIN_WIDTH).min(room);
                let (sub_gutter, pad) = (gutter(&entries), rune_around(&entries));
                let sub = entries
                    .into_iter()
                    .map(|e| match e {
                        Entry::Separator => MenuEntry::Separator,
                        item => MenuEntry::item(self.rune_menu_item(menu, item, sub_gutter, room, pad, on_pick, on_sub)),
                    })
                    .collect();
                let item = item.submenu(sub, open).submenu_min_width(width);
                match on_sub {
                    Some(on_sub) => {
                        let on_sub = on_sub.clone();
                        item.on_submenu(move |s: &mut S, open| on_sub(s, &id, open))
                    }
                    None => item,
                }
            }
            Entry::Separator => unreachable!("not an item"),
        }
    }

    pub fn rune_menu_width(&self, entries: &[Entry]) -> f32 {
        let rune_around = rune_around(entries);
        let item = |label: &str, hint: &Option<String>| {
            let mut w = rune_around + self.label_width(label);
            if let Some(hint) = hint {
                w += GAP + self.rune_hint_width(hint);
            }
            w
        };
        let widest = entries.iter().map(|e| match e {
            Entry::Choice { label, hint, .. } => item(label, hint),
            Entry::Disabled { label, hint, .. } => item(label, hint),
            // Its chevron at the right edge, the width of a key's gap and a glyph.
            Entry::Sub { label, .. } => item(label, &None) + GAP + 16.0,
            Entry::Separator => 0.0,
        });
        widest.fold(0.0, f32::max).ceil()
    }

    /// How wide an item's key is, set as the kit sets it.
    fn rune_hint_width(&self, hint: &str) -> f32 {
        rune::text::measure(hint, &[], rune::TextStyle { line_height: 11.0, ..self.k.ty.small_medium }, None).0
    }
}
fn off_items(entries: &[Entry]) -> Vec<(&str, &Sentence)> {
    let mut out = Vec::new();
    for entry in entries {
        match entry {
            Entry::Disabled { id, why: Some(why), .. } => out.push((id.as_ref(), why)),
            Entry::Sub { entries, .. } => out.extend(off_items(entries)),
            Entry::Choice { .. } | Entry::Disabled { .. } | Entry::Separator => {}
        }
    }
    out
}
