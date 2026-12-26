//! A menu of choices: `ui.menu_at_least(...)` draws the kit's menu in the current look, for a context menu
//! at a point or a dropdown under its trigger. Screens say what the choices are and what a pick
//! or a dismissal does; the look, the keyboard focus and Escape and outside presses are the kit's.
//!
//! A menu, and each submenu on its own, has a gutter (a column left of the labels for an icon or a
//! ✓) only if one of its items shows an icon or can be checked ([`gutter`]): File, Edit… at the
//! main menu's top have none, so their labels start at the menu's edge.

use std::borrow::Cow;

use client::display::Sentence;
use rune::{El, HasPopup, Tx, el, row};
use rune_kit::{MenuEntry, MenuItem, Placement};

use super::{Ground, Icon, Ui, note_words, shorten_middle};

/// One entry of a menu.
pub enum Entry {
    /// `id` names it to the pick's handler.
    Choice {
        id: Cow<'static, str>,
        label: String,
        /// Its shortcut, shown right-aligned and dimmed, as in macOS menus.
        hint: Option<String>,
        icon: Option<Icon>,
        /// A choice among values, as the priorities: `Some(true)` for the current one. Screen readers
        /// hear it (`menuitemcheckbox`, checked); what's drawn is the entry's `icon` (a check in the
        /// gutter), never the kit's own mark at the right edge, which is blanked.
        checked: Option<bool>,
    },
    /// A choice that can't be picked now: drawn dimmed, its shortcut too, `checked` as
    /// [`Entry::Choice`]'s; `why`, its tip, says why it can't (`commands::Offer::why`).
    Disabled {
        id: Cow<'static, str>,
        label: String,
        hint: Option<String>,
        icon: Option<Icon>,
        checked: Option<bool>,
        why: Option<Sentence>,
    },
    /// A choice that opens more to its right while `open` (Move to ▸): picking it calls the pick's
    /// handler with `id`, to open or close it, or in a [`Ui::pull_down`] its submenu handler; its
    /// entries are picked as the menu's own.
    Sub {
        id: Cow<'static, str>,
        label: String,
        icon: Option<Icon>,
        entries: Vec<Entry>,
        open: bool,
    },
    Separator,
}

/// Draws nothing.
static BLANK: rune::Icon = rune::Icon { name: "phantom-blank", view: 16.0, body: "" };

/// The narrowest a menu is, however short its items.
const MIN_WIDTH: f32 = 280.0;
/// The narrowest a submenu is, as the kit has it.
const SUB_MIN_WIDTH: f32 = 160.0;
/// An item's icon, and the kit's gap between an item's parts.
const ICON: f32 = 14.0;
const GAP: f32 = 8.0;

/// What a menu of `entries` gives an item besides its label and key: its padding (12 and 6), the
/// icon's slot and its gap in a menu with a [`gutter`], the column the kit keeps at the right in
/// a menu with a check (16, a gap each side of its spacer), the frame's padding (2 a side), and two
/// points to spare, as widths round.
fn around(entries: &[Entry]) -> f32 {
    let icon = if gutter(entries) { ICON + GAP } else { 0.0 };
    let checks = entries.iter().any(|e| matches!(e, Entry::Choice { checked: Some(_), .. } | Entry::Disabled { checked: Some(_), .. }));
    let column = if checks { 2.0 * GAP + 16.0 } else { 0.0 };
    12.0 + 6.0 + icon + column + 4.0 + 2.0
}

/// A pull-down's submenu handler ([`Ui::pull_down`]).
type OnSub<S> = std::rc::Rc<dyn Fn(&mut S, &str, bool)>;

/// Where an open menu is.
#[derive(Clone, Copy)]
pub enum At {
    /// A context menu's corner, in window points.
    Point(f32, f32),
    /// A dropdown's list, under its trigger.
    Below,
}

impl Ui {
    /// A greyed item of the menu keyed `menu` that says why takes a press, as a greyed button does:
    /// `on_press` hears its id, and `shown` (the id it was last given) has the reason as a tooltip
    /// under the item. The kit's greyed item takes none, so a zone over it does, sized by where
    /// `layout` says the item was drawn at the last frame; it's part of the open menu, in `layer`
    /// after it.
    pub fn off_notes<S: 'static>(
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
                self.off_note(menu, id, why, layer);
            }
        }
    }

    /// The reason `why` of the greyed item `id`, as a tooltip under it ([`Ui::off_notes`]).
    pub fn off_note(&self, menu: &str, id: &str, why: &Sentence, layer: &mut Vec<El>) {
        let item = off_key(menu, id);
        self.tooltip_under(&format!("{item}-note"), &item, why.clone(), layer);
    }

    /// `trigger`, with a menu of `entries` while `open` says where. A pick calls `on_pick` with
    /// the choice's id; Escape and a press outside call `on_close`. As narrow as its items allow, down to `least`.
    #[allow(clippy::too_many_arguments)]
    pub fn menu_at_least<S: 'static>(
        &self,
        least: f32,
        key: impl Into<String>,
        trigger: El,
        open: Option<At>,
        entries: Vec<Entry>,
        on_pick: impl Fn(&mut S, &str, &mut Tx) + Clone + 'static,
        on_close: impl Fn(&mut S) + 'static,
        layer: &mut Vec<El>,
    ) -> El {
        self.built_menu(least, key, trigger, open, entries, on_pick, None, on_close, layer)
    }

    /// A pull-down under `trigger` (the band's main menu), whose submenus the kit opens and
    /// closes, by the pointer resting on their row and by → and ←: `on_sub` hears a submenu's id
    /// and whether it's to be open, which the next frame's entries say back (`Entry::Sub::open`).
    #[allow(clippy::too_many_arguments)]
    pub fn pull_down<S: 'static>(
        &self,
        key: impl Into<String>,
        trigger: El,
        open: bool,
        entries: Vec<Entry>,
        on_pick: impl Fn(&mut S, &str, &mut Tx) + Clone + 'static,
        on_sub: impl Fn(&mut S, &str, bool) + 'static,
        on_close: impl Fn(&mut S) + 'static,
        layer: &mut Vec<El>,
    ) -> El {
        let open = open.then_some(At::Below);
        self.built_menu(0.0, key, trigger, open, entries, on_pick, Some(std::rc::Rc::new(on_sub)), on_close, layer)
    }

    #[allow(clippy::too_many_arguments)]
    fn built_menu<S: 'static>(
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
            ui.menu_on_its_ground(least, key, trigger, open, entries, on_pick, on_sub, on_close, layer)
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn menu_on_its_ground<S: 'static>(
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
        let width = self.menu_width(&entries).max(least).min(room);
        let (with_gutter, pad) = (gutter(&entries), around(&entries));
        let key = key.into();
        let mut menu = rune_kit::Menu::new(key.clone()).open(open.is_some()).min_width(width);
        menu = match open {
            Some(At::Point(x, y)) => menu.at(x, y),
            Some(At::Below) | None => menu.placement(Placement::BottomStart).gutter(4.0),
        };
        for entry in entries {
            menu = match entry {
                Entry::Separator => menu.separator(),
                item => menu.item(self.menu_item(&key, item, with_gutter, room, pad, &on_pick, on_sub.as_ref())),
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
    fn menu_item<S: 'static>(
        &self,
        menu: &str,
        entry: Entry,
        with_gutter: bool,
        // The widest the window lets a menu be, and what of its width isn't label or key ([`around`]).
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
        // What the menu's width leaves the label, past what [`Ui::menu_width`] counts around it.
        let rest = match &entry {
            Entry::Choice { hint, .. } | Entry::Disabled { hint, .. } => hint.as_deref().map_or(0.0, |h| GAP + self.hint_width(h)),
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
                    // Keyed by what it is, so [`Ui::off_notes`] finds where it was drawn.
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
                let width = self.menu_width(&entries).max(SUB_MIN_WIDTH).min(room);
                let (sub_gutter, pad) = (gutter(&entries), around(&entries));
                let sub = entries
                    .into_iter()
                    .map(|e| match e {
                        Entry::Separator => MenuEntry::Separator,
                        item => MenuEntry::item(self.menu_item(menu, item, sub_gutter, room, pad, on_pick, on_sub)),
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

    /// How wide a menu of `entries` must be for its widest item to show whole, as the kit lays an
    /// item out: its padding, its icon (in a menu with a [`gutter`]), its label and its key, with the
    /// gaps between.
    pub fn menu_width(&self, entries: &[Entry]) -> f32 {
        let around = around(entries);
        let item = |label: &str, hint: &Option<String>| {
            let mut w = around + self.label_width(label);
            if let Some(hint) = hint {
                w += GAP + self.hint_width(hint);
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
    fn hint_width(&self, hint: &str) -> f32 {
        rune::text::measure(hint, &[], rune::TextStyle { line_height: 11.0, ..self.k.ty.small_medium }, None).0
    }

    /// How wide an item's `label` is, set as the kit sets it, whole.
    pub fn label_width(&self, label: &str) -> f32 {
        super::signed_size(label, self.k.ty.ui_compact, None).0
    }

    /// A context menu has no trigger on the page: its anchor is a point in the layer. It opens
    /// there when it fits below it in `window` (its size, when known); else it's moved up as far
    /// as it must, as macOS slides such a menu up, and one taller than the window starts at its
    /// top and scrolls.
    #[allow(clippy::too_many_arguments)]
    pub fn context_menu<S: 'static>(
        &self,
        key: &'static str,
        at: Option<(f32, f32)>,
        window: Option<(f32, f32)>,
        entries: Vec<Entry>,
        on_pick: impl Fn(&mut S, &str, &mut Tx) + Clone + 'static,
        on_close: impl Fn(&mut S) + 'static,
        layer: &mut Vec<El>,
    ) {
        self.context_menu_with(key, at, window, entries, on_pick, None, on_close, layer);
    }

    /// [`Ui::context_menu`] whose submenus the kit opens and closes, as a [`Ui::pull_down`]'s do: by the
    /// pointer resting on their row, by → / Return and ← / Escape, flipping to the left where there's
    /// no room on the right. `on_sub` hears a submenu's id and whether it's to be open, which the
    /// next frame's entries say back (`Entry::Sub::open`).
    #[allow(clippy::too_many_arguments)]
    pub fn context_menu_subs<S: 'static>(
        &self,
        key: &'static str,
        at: Option<(f32, f32)>,
        window: Option<(f32, f32)>,
        entries: Vec<Entry>,
        on_pick: impl Fn(&mut S, &str, &mut Tx) + Clone + 'static,
        on_sub: impl Fn(&mut S, &str, bool) + 'static,
        on_close: impl Fn(&mut S) + 'static,
        layer: &mut Vec<El>,
    ) {
        self.context_menu_with(key, at, window, entries, on_pick, Some(std::rc::Rc::new(on_sub)), on_close, layer);
    }

    #[allow(clippy::too_many_arguments)]
    fn context_menu_with<S: 'static>(
        &self,
        key: &'static str,
        at: Option<(f32, f32)>,
        window: Option<(f32, f32)>,
        entries: Vec<Entry>,
        on_pick: impl Fn(&mut S, &str, &mut Tx) + Clone + 'static,
        on_sub: Option<OnSub<S>>,
        on_close: impl Fn(&mut S) + 'static,
        layer: &mut Vec<El>,
    ) {
        let at = at.map(|(x, y)| match window {
            Some((_, h)) => (x, y.min(h - EDGE - menu_height(&entries)).max(EDGE)),
            None => (x, y),
        });
        let anchor = self.built_menu(MIN_WIDTH, key, el(), at.map(|(x, y)| At::Point(x, y)), entries, on_pick, on_sub, on_close, layer);
        layer.push(anchor);
    }
}

/// The key of the greyed item `id` of the menu keyed `menu`, when it says why ([`Entry::Disabled::why`]).
pub fn off_key(menu: &str, id: &str) -> String {
    format!("{menu}-off-{id}")
}

/// The greyed items of `entries` that say why, in submenus too: their id and their reason.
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

/// Whether a menu of `entries` (its own items, not its submenus') has a gutter: one of them shows an
/// icon, or can show a ✓ (`checked`), so a menu of ticks keeps its column with none ticked. The
/// others' labels line up with the iconed ones.
pub fn gutter(entries: &[Entry]) -> bool {
    entries.iter().any(|e| match e {
        Entry::Choice { icon, checked, .. } | Entry::Disabled { icon, checked, .. } => icon.is_some() || checked.is_some(),
        Entry::Sub { icon, .. } => icon.is_some(),
        Entry::Separator => false,
    })
}

/// How far from the window's edges a menu stays, as Rune keeps it.
const EDGE: f32 = 8.0;

/// How tall a menu of `entries` is, as the kit lays it out: a row each choice and title, a rule
/// with its margins each separator, the frame's padding.
///
/// These numbers (28 pt a row, 5 a separator, 4 of padding) copy rune-kit's menu metrics, which
/// the kit doesn't expose to measure or style: if they change there, this drifts, and the
/// 640×320 test (`a_row_menu_near_the_bottom_moves_up_inside_the_window`) and the generated
/// model's small-window menus (`assert_inside_window`) are what fail.
fn menu_height(entries: &[Entry]) -> f32 {
    4.0 + entries.iter().map(|e| if matches!(e, Entry::Separator) { 5.0 } else { 28.0 }).sum::<f32>()
}
