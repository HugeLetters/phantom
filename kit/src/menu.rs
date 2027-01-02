//! A menu of choices, for a context menu at a point ([`Ui::context_menu`]) or a list under its trigger
//! ([`Ui::menu_at_least`], [`Ui::pull_down`]). Screens say what the choices are and what a pick or a
//! dismissal does. Its rows, its submenus and what its keys and the pointer do in them are here; its
//! background is the look's ([`Float::Menu`](super::Float::Menu)), and so is a lit row's highlight ([`HighlightBuilder::lit_by_focus`](super::HighlightBuilder::lit_by_focus)).
//!
//! The arrows, Home and End, typing to a row, the row the pointer is on taking the focus, a press held
//! into the menu, scrolling and the focus going back as it closes are Rune's own, for whatever has the
//! role of a menu and a row that takes the focus.
//!
//! A menu, and each submenu on its own, has a gutter (a column left of the labels for an icon or a
//! ✓) only if one of its items shows an icon or can be checked ([`gutter`]): File, Edit… at the
//! main menu's top have none, so their labels start at the menu's edge.
//!
//! A row ends with its key or its submenu's arrow, at its right end, its quiet words before the key;
//! no room is kept there for the other rows' arrows.

use std::borrow::Cow;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use rune::{Direction, El, HasPopup, Key, KeyEvent, Mods, Pick, PointerButton, PointerEvent, Tx, TxHandler, col, el, row};
use rune_kit::headless::{self, MenuAimTracker};
use rune_kit::{Placement, popover};

use super::backdrop::Backing;
use super::float::{At as FloatAt, Beside, Close, Floating};
use super::ground::marked;
use super::highlight::Shape;
use super::text::{Role, Text};
use super::{Float, Ground, Icon, Said, Ui, shorten_middle};

/// One entry of a menu.
pub enum Entry {
    /// `id` names it to the pick's handler.
    Choice {
        id: Cow<'static, str>,
        label: String,
        /// Quiet words about it at the row's right end, before its key ("Default"), drawn as the
        /// palette draws a setting's value. Screen readers hear them as the row's description.
        value: Option<String>,
        /// Its shortcut, shown right-aligned and dimmed, as in macOS menus.
        hint: Option<String>,
        icon: Option<Icon>,
        /// A choice among values, as the priorities: `Some(true)` for the current one. Screen readers
        /// hear it (`menuitemcheckbox`, checked); what's drawn is the entry's `icon` (a check in the
        /// gutter).
        checked: Option<bool>,
    },
    /// A choice that can't be picked now: drawn dimmed, its shortcut too, `checked` as
    /// [`Entry::Choice`]'s; `why`, its tip, says why it can't.
    Disabled {
        id: Cow<'static, str>,
        label: String,
        hint: Option<String>,
        icon: Option<Icon>,
        checked: Option<bool>,
        why: Option<Said>,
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

/// The narrowest a menu is, however short its items.
const MIN_WIDTH: f32 = 280.0;
/// The narrowest a submenu is.
const SUB_MIN_WIDTH: f32 = 160.0;
/// The room at the ends of a menu's rows; over and under them it's the look's ([`Spacing::menu_pad`]).
///
/// [`Spacing::menu_pad`]: crate::style::Spacing::menu_pad
const PAD: f32 = 2.0;
/// How tall a row is, its room at each of its ends, and the gap between its parts.
const ROW: f32 = 28.0;
const END: f32 = 12.0;
const GAP: f32 = 8.0;
/// An item's icon, in the gutter.
const ICON: f32 = 14.0;
/// A submenu's arrow, and how far its box reaches into the row's right end: its glyph has blank room there, and
/// its tip ends where a key does.
const ARROW: f32 = 16.0;
const ARROW_IN: f32 = 6.0;
/// A separator, in the look's room ([`Spacing::menu_rule`](crate::style::Spacing::menu_rule)).
const RULE: f32 = 1.0;
/// What a menu is wider than its widest item, as widths round.
const SPARE: f32 = 2.0;

/// How long the pointer rests on a row before its submenu opens, and before it closes another's.
const OPENS_AFTER: Duration = Duration::from_millis(200);
const SWITCHES_AFTER: Duration = Duration::from_millis(100);

/// What a pick calls, with the item's id.
type OnPick<S> = Rc<dyn Fn(&mut S, &str, &mut Tx)>;
/// What opens and closes a menu's submenus, by id ([`Ui::pull_down`]).
type OnSub<S> = Rc<dyn Fn(&mut S, &str, bool)>;

/// What a press does on a greyed item that says why ([`Entry::Disabled`]): `press` hears its id, and
/// `shown`, the id it last heard, has its reason as a tooltip under it. The menu stays open.
pub struct WhyOff<'a, S> {
    pub shown: Option<&'a str>,
    pub press: fn(&mut S, &str),
}

/// Where an open menu is.
#[derive(Clone, Copy)]
pub enum At {
    /// A context menu's corner, in window points.
    Point(f32, f32),
    /// A dropdown's list, under its trigger.
    Below,
}

/// The item of `entries`, or of their submenus, that shows Space as its key and can be picked.
fn shows_space(entries: &[Entry]) -> Option<Cow<'static, str>> {
    entries.iter().find_map(|entry| match entry {
        Entry::Choice { id, hint, .. } if hint.as_deref() == Some("Space") => Some(id.clone()),
        Entry::Sub { entries, .. } => shows_space(entries),
        Entry::Choice { .. } | Entry::Disabled { .. } | Entry::Separator => None,
    })
}

/// An open menu, as its rows and those of its submenus need it.
struct Shown<'a, S> {
    /// Its key.
    key: &'a str,
    /// The widest the window lets a menu be.
    room: f32,
    on_pick: OnPick<S>,
    on_sub: Option<OnSub<S>>,
    why_off: Option<WhyOff<'a, S>>,
    /// The ids of the submenus open in it, and in them.
    open: Rc<[String]>,
    /// The item that shows Space as its key: what Space picks while no item is seen lit.
    space: Option<Cow<'static, str>>,
    /// Where the pointer heads, for the slide to a submenu over the rows beside it.
    aim: Rc<RefCell<MenuAimTracker>>,
}

impl<S: 'static> Shown<'_, S> {
    /// Closes every submenu that's open, so the next time the menu opens they start closed.
    fn closes_subs(&self) -> impl Fn(&mut S) + 'static {
        let (open, on_sub) = (self.open.clone(), self.on_sub.clone());
        move |s| {
            if let Some(on_sub) = &on_sub {
                open.iter().for_each(|id| on_sub(s, id, false));
            }
        }
    }
}

/// What the overlays of an open menu go to: its submenus, and over them a greyed item's reason.
#[derive(Default)]
struct Over {
    subs: Vec<El>,
    notes: Vec<El>,
}

/// The submenus open in one menu: the place of each one's row, its key and its id.
type OpenSubs = Rc<[(usize, String, String)]>;

/// The columns of a menu beside its labels and what's after them.
#[derive(Clone, Copy)]
struct Columns {
    gutter: bool,
    /// The room at the rows' right ends for a look's scroll bar ([`Ui::scroll_bar_room`]).
    bar: f32,
}

impl Columns {
    fn of(entries: &[Entry]) -> Columns {
        Columns { gutter: gutter(entries), bar: 0.0 }
    }

    /// What of a menu's width isn't an item's label or what's after it ([`Ui::after_label`]).
    fn width(self) -> f32 {
        let gutter = if self.gutter { ICON + GAP } else { 0.0 };
        2.0 * END + self.bar + gutter + 2.0 * PAD + SPARE
    }
}

impl Entry {
    fn label(&self) -> &str {
        match self {
            Entry::Choice { label, .. } | Entry::Disabled { label, .. } | Entry::Sub { label, .. } => label,
            Entry::Separator => "",
        }
    }

    fn value(&self) -> Option<&str> {
        match self {
            Entry::Choice { value, .. } => value.as_deref(),
            Entry::Disabled { .. } | Entry::Sub { .. } | Entry::Separator => None,
        }
    }

    fn hint(&self) -> Option<&str> {
        match self {
            Entry::Choice { hint, .. } | Entry::Disabled { hint, .. } => hint.as_deref(),
            Entry::Sub { .. } | Entry::Separator => None,
        }
    }

    fn icon(&self) -> Option<Icon> {
        match self {
            Entry::Choice { icon, .. } | Entry::Disabled { icon, .. } | Entry::Sub { icon, .. } => *icon,
            Entry::Separator => None,
        }
    }

    fn checked(&self) -> Option<bool> {
        match self {
            Entry::Choice { checked, .. } | Entry::Disabled { checked, .. } => *checked,
            Entry::Sub { .. } | Entry::Separator => None,
        }
    }
}

impl Ui {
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
        on_pick: impl Fn(&mut S, &str, &mut Tx) + 'static,
        on_close: impl Fn(&mut S) + 'static,
        layer: &mut Vec<El>,
    ) -> El {
        self.built_menu(least, key.into(), trigger, open, entries, Rc::new(on_pick), None, None, on_close, layer)
    }

    /// A pull-down under `trigger` (the band's main menu), whose submenus open and
    /// close by the pointer resting on their row and by → and ←: `on_sub` hears a submenu's id
    /// and whether it's to be open, which the next frame's entries say back (`Entry::Sub::open`).
    #[allow(clippy::too_many_arguments)]
    pub fn pull_down<S: 'static>(
        &self,
        key: impl Into<String>,
        trigger: El,
        open: bool,
        entries: Vec<Entry>,
        on_pick: impl Fn(&mut S, &str, &mut Tx) + 'static,
        on_sub: impl Fn(&mut S, &str, bool) + 'static,
        why_off: WhyOff<S>,
        on_close: impl Fn(&mut S) + 'static,
        layer: &mut Vec<El>,
    ) -> El {
        let (open, on_pick, on_sub) = (open.then_some(At::Below), Rc::new(on_pick), Rc::new(on_sub));
        self.built_menu(0.0, key.into(), trigger, open, entries, on_pick, Some(on_sub), Some(why_off), on_close, layer)
    }

    #[allow(clippy::too_many_arguments)]
    fn built_menu<S: 'static>(
        &self,
        least: f32,
        key: String,
        trigger: El,
        open: Option<At>,
        entries: Vec<Entry>,
        on_pick: OnPick<S>,
        on_sub: Option<OnSub<S>>,
        why_off: Option<WhyOff<S>>,
        on_close: impl Fn(&mut S) + 'static,
        layer: &mut Vec<El>,
    ) -> El {
        let home = format!("{key}-trigger");
        // Return doesn't open the menu: in a dialog it's the default button's.
        let trigger = match open {
            Some(At::Point(..)) => trigger,
            Some(At::Below) => trigger.expanded(true).has_popup(HasPopup::Menu).controls(format!("{key}-menu")),
            None => trigger.expanded(false).has_popup(HasPopup::Menu),
        };
        let trigger = row().key(home.clone()).child(trigger);
        let Some(at) = open else { return trigger };
        let at = match at {
            At::Point(x, y) => {
                let point = format!("{key}-point");
                let corner = el().key(point.clone()).absolute(x, y).size(0.0, 0.0).unmirrored().a11y_hidden();
                layer.push(marked(corner, Ground::Raised));
                Beside::new(&point, Placement::BottomStart, 0.0)
            }
            At::Below => Beside::new(&home, Placement::BottomStart, 4.0),
        };
        let (mut open, mut surfaces) = (Vec::new(), Vec::new());
        open_subs(&key, &entries, &mut open, &mut surfaces);
        let menu = Shown {
            key: &key,
            room: self.window_size().map_or(f32::MAX, |(w, _)| w - 2.0 * EDGE),
            on_pick,
            on_sub,
            why_off,
            open: open.into(),
            space: shows_space(&entries),
            aim: self.local::<MenuAimTracker>(&key),
        };
        let closes_subs = menu.closes_subs();
        let close: Rc<dyn Fn(&mut S)> = Rc::new(move |s| {
            closes_subs(s);
            on_close(s);
        });
        let mut over = Over::default();
        let middle = close.clone();
        self.floats(
            Floating {
                key: &key,
                kind: Float::Menu { sub: false, left: false, holds_sub: !menu.open.is_empty() },
                at: FloatAt::Beside(at),
            },
            Close::Modal { press: close.clone(), escape: close },
            |ui| {
                // As wide as its widest item, so no label is cut ("Delete 3 torrents (files to the
                // Trash)"), and never narrower than a short menu has always been. Only where the window
                // hasn't the room is it narrower, its long names cut in the middle.
                let width = ui.menu_width(&entries).max(least).min(menu.room);
                ui.menu_rows(&menu, &key, None, entries, width, &mut over).focus_return(home).on_any_press(
                    move |_: &mut S, button: PointerButton, at: PointerEvent, tx: &mut Tx| {
                        tx.live_only();
                        if button == PointerButton::Middle {
                            closes_outside(at, surfaces.clone(), middle.clone(), tx);
                        }
                    },
                )
            },
            layer,
        );
        layer.extend(over.subs);
        layer.extend(over.notes);
        trigger
    }

    /// A menu keyed `key` with a row for each of `entries`, `least` wide at least. `parent` is the key of the menu
    /// it's a submenu of, and what it's called there.
    fn menu_rows<S: 'static>(
        &self,
        menu: &Shown<S>,
        key: &str,
        parent: Option<(&str, &str)>,
        entries: Vec<Entry>,
        least: f32,
        over: &mut Over,
    ) -> El {
        let area = format!("{key}-scroll-area");
        let mut columns = Columns::of(&entries);
        columns.bar = self.scroll_bar_room(&area);
        // The rows hear the pointer rest on them only where one of them has a submenu it opens.
        let has_subs = menu.on_sub.is_some() && entries.iter().any(|e| matches!(e, Entry::Sub { .. }));
        let open: OpenSubs = entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| match e {
                Entry::Sub { id, open: true, .. } => Some((i, sub_key(&row_key(key, i)), id.to_string())),
                Entry::Sub { .. } | Entry::Choice { .. } | Entry::Disabled { .. } | Entry::Separator => None,
            })
            .collect();
        if has_subs {
            menu.aim.borrow_mut().sync_open_submenu(key, open.first().map(|(_, sub, _)| sub.as_str()));
        }
        let [rule_room, rule_in] = self.spacing.menu_rule;
        let rows = entries.into_iter().enumerate().map(|(i, entry)| match entry {
            Entry::Separator => {
                let rule = el().key(format!("sep{i}")).h(RULE).my(rule_room).mx(rule_in - PAD).role("separator");
                self.backdrop(&format!("{key}-sep{i}"), Backing::Rule, false, rule)
            }
            item => self.menu_row(menu, key, i, item, columns, has_subs.then(|| open.clone()), over),
        });
        let rows = col().key("rows").items_stretch().px(PAD).py(self.spacing.menu_pad).children(rows.collect::<Vec<_>>());
        let rows = self.stays_scrolled(self.menu_scroll(rows), &self.scroll_bar_viewport(&area));
        let rows = self.scroll_bar(&area, self.spacing.menu_bleed, rows);
        let frame = col().min_w(least).items_stretch().key(format!("{key}-menu")).role("menu");
        let frame = match parent {
            Some((_, name)) if !name.trim().is_empty() => frame.label(name.to_owned()),
            _ => frame,
        };
        let frame = frame.child(rows.w_full().shrink().min_h(0.0));
        if !has_subs && parent.is_none() {
            return frame;
        }
        let (at, laid_out) = (key.to_owned(), menu.aim.clone());
        let (own, parent, moved) = (key.to_owned(), parent.map(|(key, _)| key.to_owned()), menu.aim.clone());
        frame
            .on_layout_any(move |rect, tx| {
                laid_out.borrow_mut().record_layout(&at, rect);
                tx.live_only();
            })
            .on_pointer_move_any(move |p, tx| {
                moved.borrow_mut().record_pointer_move(&own, parent.as_deref(), [p.window_x, p.window_y], tx.clock());
                tx.live_only();
            })
    }

    /// The row of `entry`, the `i`th of the menu keyed `parent`, which has these `columns`; its submenu, if it's open,
    /// goes to `over`. `steers`, where the menu has submenus: those open in it.
    #[allow(clippy::too_many_arguments)]
    fn menu_row<S: 'static>(
        &self,
        menu: &Shown<S>,
        parent: &str,
        i: usize,
        entry: Entry,
        columns: Columns,
        steers: Option<OpenSubs>,
        over: &mut Over,
    ) -> El {
        let label = entry.label().to_owned();
        let space = menu.room - columns.width() - self.after_label(&entry);
        let shown = shorten_middle(&label, |t| self.label_width(t) <= space);
        let cut = (shown != label).then(|| label.clone());
        let checked = entry.checked();
        let hint = entry.hint().map(str::to_owned);
        let value = entry.value().map(str::to_owned);

        let (icon, opens, off) = (entry.icon(), matches!(entry, Entry::Sub { .. }), matches!(entry, Entry::Disabled { .. }));
        // What's in the row, in the inks of what it's on: a lit row may have its own.
        let parts = |ui: &Ui| {
            let c = &ui.k.c;
            // A greyed item's are grey, as the rest of it.
            let marks = ui.colors.menu_marks.filter(|_| !off);
            let slot = match icon {
                Some(icon) => {
                    Some(rune::icon(ui.icon(icon), ICON).key("icon").color(marks.filter(|_| checked == Some(true)).unwrap_or(c.icon_base)))
                }
                // An empty one, so every label starts at the same x.
                None => columns.gutter.then(|| el().size(ICON, ICON)),
            };
            let words = match super::signs::has_sign(&shown) {
                true => ui.signed(&shown, ui.k.ty.ui_compact, c.text_base),
                false => rune::text(shown.clone()).key("label").font(ui.k.ty.ui_compact).color(c.text_base).truncate(),
            };
            // It takes what's spare, so what's after it ends at the row's right end.
            let words = row().key("content").grow(1.0).shrink().min_w(0.0).gap(GAP).center_y().a11y_hidden().children(slot).child(words);
            let value = value.as_ref().map(|v| ui.palette_value(v).build().key("value").a11y_hidden());
            let key_hint = hint.as_ref().map(|h| ui.menu_shortcut(h).build().key("shortcut").dir(Direction::Ltr).a11y_hidden());
            let arrow = opens.then(|| {
                rune::icon(ui.icon(Icon::Submenu), ARROW)
                    .key("chevron")
                    .mr(-ARROW_IN)
                    .a11y_hidden()
                    .mirror_in_rtl()
                    .color(marks.unwrap_or(c.text_faint))
            });
            [Some(words), value, key_hint, arrow].into_iter().flatten()
        };

        // What assistive technology hears, and the focus.
        let wired = |key: &str, of: fn(headless::MenuItem) -> headless::MenuItem, help: Option<String>| {
            let mut item = headless::MenuItem::new(key, label.as_str()).visual(row().gap(GAP).center_y());
            if let Some(on) = checked {
                item = item.checked(on);
            }
            if let Some(value) = &value {
                item = item.description(value.as_str());
            }
            if let Some(hint) = &hint {
                item = item.shortcut(hint.as_str());
            }
            if let Some(help) = help {
                item = item.help(help);
            }
            // The menu opens on its checked item.
            let row = of(item).build_menu_item(key.to_owned(), checked == Some(true)).h(ROW).pl(END).pr(END + columns.bar);
            // Rune drops a Space on an item that has the focus but isn't seen lit, before the window's keys.
            let Some(id) = menu.space.clone() else { return row };
            let (pick, closes_subs, key) = (menu.on_pick.clone(), menu.closes_subs(), key.to_owned());
            row.on_key_preview(move |s: &mut S, ev: &KeyEvent, tx: &mut Tx| {
                let space = ev.key == Key::Text(" ".into()) && ev.mods == Mods::default();
                if !space || tx.key_repeat() || tx.focus_visible() || tx.is_hovered(&key) {
                    return false;
                }
                closes_subs(s);
                pick(s, &id, tx);
                true
            })
        };
        let lit = |key: &str| self.highlight(key, Shape::Item).index(i).over_edge(self.spacing.menu_bleed).lit_by_focus();
        match entry {
            Entry::Separator => el(),
            Entry::Choice { id, .. } => {
                let key = row_key(parent, i);
                let row = self.steered(menu, parent, i, None, steers, wired(&key, |item| item, cut));
                lit(&key).on_select(self.picks(menu, id, checked.is_none())).build(|ui| row.children(parts(ui)))
            }
            Entry::Disabled { id, why, .. } => {
                let key = why.as_ref().map_or_else(|| row_key(parent, i), |_| off_key(menu.key, &id));
                let words = why.as_ref().map(|why| why.shown.clone());
                let row = match (&why, &menu.why_off) {
                    // A press says why, so it's no tip under the pointer too.
                    (Some(why), Some(WhyOff { shown, press })) => {
                        if *shown == Some(&*id) {
                            self.tooltip_under(&format!("{key}-note"), &key, why.clone(), &mut over.notes);
                        }
                        let press = *press;
                        wired(&key, |item| item.aria_disabled(true), None)
                            .description(why.shown.clone())
                            .focusable(false)
                            .aria_disabled_pressable(true)
                            .on_press(move |s: &mut S| press(s, &id))
                    }
                    _ => self.steered(menu, parent, i, None, steers, wired(&key, |item| item.disabled(true), words.or(cut))),
                };
                lit(&key).off(true).build(|ui| ui.k.disabled_dim(row.children(parts(&ui.off(true))), true))
            }
            Entry::Sub { id, entries, open, .. } => {
                let key = row_key(parent, i);
                let of: fn(headless::MenuItem) -> headless::MenuItem = if open { |i| i.expanded(true) } else { |i| i.expanded(false) };
                let row = self.opens_sub(menu, &key, i, &id, open, steers.clone(), wired(&key, of, cut));
                let row_el = self.steered(menu, parent, i, (!open).then_some(&id), steers, row);
                // The submenu is beside this, so that its first row is level with this one.
                let beside = open.then(|| {
                    self.submenu(menu, parent, &key, &id, &label, entries, over);
                    let up = PAD - self.spacing.menu_pad;
                    el().key(beside_key(&key)).pin(Some(0.0), Some(up), Some(0.0), Some(0.0)).inert().a11y_hidden()
                });
                // Lit for as long as it's open, wherever the focus is.
                let row = lit(&key).in_use(open).selected(open).on_select(self.picks(menu, id, true));
                row.build(|ui| row_el.children(parts(ui)).children(beside))
            }
        }
    }

    /// The press that picks the item `id`. One that isn't a tick closes the submenus that are open.
    fn picks<S: 'static>(&self, menu: &Shown<S>, id: Cow<'static, str>, closes: bool) -> TxHandler {
        let (pick, closes_subs) = (menu.on_pick.clone(), closes.then(|| menu.closes_subs()));
        TxHandler::new(move |s: &mut S, tx: &mut Tx| {
            if let Some(closes_subs) = &closes_subs {
                closes_subs(s);
                tx.set_keyboard_cues(false);
            }
            pick(s, &id, tx);
        })
    }

    /// `row`, the `i`th of the menu keyed `parent`, which closes the submenus of the others once the pointer rests on
    /// it, unless it only crosses it on its way to one, and opens its own, `opens`.
    fn steered<S: 'static>(
        &self,
        menu: &Shown<S>,
        parent: &str,
        i: usize,
        opens: Option<&Cow<'static, str>>,
        steers: Option<OpenSubs>,
        row: El,
    ) -> El {
        let (Some(open), Some(on_sub)) = (steers, menu.on_sub.clone()) else { return row };
        let (aim, parent, opens) = (menu.aim.clone(), parent.to_owned(), opens.cloned());
        let after = if open.iter().any(|(at, ..)| *at != i) { SWITCHES_AFTER } else { OPENS_AFTER };
        row.hover_delays(after, Duration::ZERO).on_hover_change(move |s: &mut S, inside, tx: &mut Tx| {
            if !inside {
                return tx.live_only();
            }
            let others = || open.iter().filter(|(at, ..)| *at != i);
            let now = tx.clock();
            let crossing = others().filter_map(|(_, sub, _)| aim.borrow_mut().remaining_grace(&parent, sub, now)).max();
            if let Some(left) = crossing {
                tx.defer_hover_enter(left);
                return tx.live_only();
            }
            if others().next().is_none() && opens.is_none() {
                return tx.live_only();
            }
            others().for_each(|(_, _, id)| on_sub(s, id, false));
            if let Some(id) = &opens {
                on_sub(s, id, true);
            }
        })
    }

    /// `row`, whose submenu `id` →, Return and Space open, the focus going to its first item.
    #[allow(clippy::too_many_arguments)]
    fn opens_sub<S: 'static>(&self, menu: &Shown<S>, key: &str, i: usize, id: &str, open: bool, steers: Option<OpenSubs>, row: El) -> El {
        let (Some(subs), Some(on_sub)) = (steers, menu.on_sub.clone()) else { return row };
        let (id, sub) = (id.to_owned(), format!("{}-menu", sub_key(key)));
        row.chain_on_key(move |s: &mut S, ev: &KeyEvent, tx: &mut Tx| {
            let opens = ev.key == arrows(tx).0 || ev.key == Key::Enter || matches!(&ev.key, Key::Text(t) if t == " ");
            if !opens || ev.mods != Mods::default() {
                return false;
            }
            subs.iter().filter(|(at, ..)| *at != i).for_each(|(_, _, id)| on_sub(s, id, false));
            tx.focus_when_shown(sub.clone(), true);
            if !open {
                on_sub(s, &id, true);
            }
            true
        })
    }

    /// The open submenu `id` of the row keyed `row`, beside it. ← and Escape close it, back to its row.
    #[allow(clippy::too_many_arguments)]
    fn submenu<S: 'static>(&self, menu: &Shown<S>, parent: &str, row: &str, id: &str, name: &str, entries: Vec<Entry>, over: &mut Over) {
        let key = sub_key(row);
        // As wide as its widest item, as the menu itself is: no label cut.
        let width = self.menu_width(&entries).max(SUB_MIN_WIDTH).min(menu.room);
        let holds_sub = entries.iter().any(|e| matches!(e, Entry::Sub { open: true, .. }));
        let mut deeper = Over::default();
        let at = FloatAt::Beside(Beside::new(&beside_key(row), Placement::RightStart, 0.0));
        let content = |ui: &Ui| {
            let sub =
                ui.menu_rows(menu, &key, Some((parent, name)), entries, width, &mut deeper).focus_return(format!("{}-trigger", menu.key));
            let Some(on_sub) = menu.on_sub.clone() else { return sub };
            let (row, id) = (row.to_owned(), id.to_owned());
            sub.chain_on_key(move |s: &mut S, ev: &KeyEvent, tx: &mut Tx| {
                if ev.mods != Mods::default() || !(ev.key == arrows(tx).1 || ev.key == Key::Escape) {
                    return false;
                }
                tx.focus(row.clone(), true);
                on_sub(s, &id, false);
                true
            })
        };
        // Rune picks its side as it lays it out: read back from where both were.
        let middle = |key: String| rune::memo::window_layout(&key).map(|[x, _, w, _]| x + w / 2.0);
        let middles = middle(format!("{key}-menu")).zip(middle(beside_key(row)));
        let kind = Float::Menu { sub: true, left: middles.is_some_and(|(sub, item)| sub < item), holds_sub };
        self.floats::<S>(Floating { key: &key, kind, at }, Close::Menu, content, &mut over.subs);
        over.subs.extend(deeper.subs);
        over.notes.extend(deeper.notes);
    }

    /// A menu's `rows` in the viewport they scroll in where the window hasn't the room for all. It's rune-kit's, but
    /// that it reaches out past the menu's sides where the look draws there
    /// ([`Spacing::menu_bleed`](crate::style::Spacing::menu_bleed)), the rows staying where they were.
    fn menu_scroll(&self, rows: El) -> El {
        let bleed = self.spacing.menu_bleed;
        if bleed == 0.0 {
            return popover::fit_scroll(rows);
        }
        let list = col().key("scroll").self_stretch().mx(-bleed).px(bleed).shrink().min_h(0.0);
        self.ends_bare(list.scroll(rune::ScrollSpec { stick_bottom: false })).child(rows)
    }

    /// How tall a menu of `entries` is.
    fn menu_height(&self, entries: &[Entry]) -> f32 {
        let entry = |e: &Entry| if matches!(e, Entry::Separator) { RULE + 2.0 * self.spacing.menu_rule[0] } else { ROW };
        2.0 * self.spacing.menu_pad + entries.iter().map(entry).sum::<f32>()
    }

    /// How wide a menu of `entries` must be for its widest item to show whole.
    fn menu_width(&self, entries: &[Entry]) -> f32 {
        let columns = Columns::of(entries).width();
        let items = entries.iter().filter(|e| !matches!(e, Entry::Separator));
        items.map(|e| columns + self.label_width(e.label()) + self.after_label(e)).fold(0.0, f32::max).ceil()
    }

    /// What an item has after its label: its quiet words and its key, or its submenu's arrow, each with
    /// the gap before it.
    fn after_label(&self, entry: &Entry) -> f32 {
        if matches!(entry, Entry::Sub { .. }) {
            return GAP + ARROW - ARROW_IN;
        }
        let value = entry.value().map_or(0.0, |v| GAP + self.palette_value(v).width());
        let hint = entry.hint().map_or(0.0, |h| GAP + self.menu_shortcut(h).width());
        value + hint
    }

    /// An item's shortcut.
    fn menu_shortcut<'a>(&'a self, shortcut: &'a str) -> Text<'a> {
        self.text(Role::Key, shortcut).line(11.0)
    }

    /// How wide an item's `label` is, whole.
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
        on_pick: impl Fn(&mut S, &str, &mut Tx) + 'static,
        on_close: impl Fn(&mut S) + 'static,
        layer: &mut Vec<El>,
    ) {
        self.context_menu_with(key, at, window, entries, Rc::new(on_pick), None, None, on_close, layer);
    }

    /// [`Ui::context_menu`] whose submenus open and close as a [`Ui::pull_down`]'s do: by the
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
        on_pick: impl Fn(&mut S, &str, &mut Tx) + 'static,
        on_sub: impl Fn(&mut S, &str, bool) + 'static,
        why_off: WhyOff<S>,
        on_close: impl Fn(&mut S) + 'static,
        layer: &mut Vec<El>,
    ) {
        self.context_menu_with(key, at, window, entries, Rc::new(on_pick), Some(Rc::new(on_sub)), Some(why_off), on_close, layer);
    }

    #[allow(clippy::too_many_arguments)]
    fn context_menu_with<S: 'static>(
        &self,
        key: &'static str,
        at: Option<(f32, f32)>,
        window: Option<(f32, f32)>,
        entries: Vec<Entry>,
        on_pick: OnPick<S>,
        on_sub: Option<OnSub<S>>,
        why_off: Option<WhyOff<S>>,
        on_close: impl Fn(&mut S) + 'static,
        layer: &mut Vec<El>,
    ) {
        let at = at.map(|(x, y)| match window {
            Some((_, h)) => (x, y.min(h - EDGE - self.menu_height(&entries)).max(EDGE)),
            None => (x, y),
        });
        let at = at.map(|(x, y)| At::Point(x, y));
        let anchor = self.built_menu(MIN_WIDTH, key.to_owned(), el(), at, entries, on_pick, on_sub, why_off, on_close, layer);
        layer.push(anchor);
    }
}

/// The key of the greyed item `id` of the menu keyed `menu`, when it says why ([`Entry::Disabled::why`]).
pub fn off_key(menu: &str, id: &str) -> String {
    format!("{menu}-off-{id}")
}

/// The key of the `i`th row of the menu keyed `menu`, and of the submenu of the row keyed `row`.
fn row_key(menu: &str, i: usize) -> String {
    format!("{menu}-item{i}")
}

fn sub_key(row: &str) -> String {
    format!("{row}-sub")
}

/// The key of what the submenu of the row keyed `row` is placed beside.
fn beside_key(row: &str) -> String {
    format!("{row}-beside")
}

/// The submenus open in `entries`, those of the menu keyed `menu`, and in them: their `ids`, and with the menu's
/// the keys of their `surfaces`.
fn open_subs(menu: &str, entries: &[Entry], ids: &mut Vec<String>, surfaces: &mut Vec<String>) {
    surfaces.push(format!("{menu}-menu"));
    for (i, entry) in entries.iter().enumerate() {
        if let Entry::Sub { id, entries, open: true, .. } = entry {
            ids.push(id.to_string());
            open_subs(&sub_key(&row_key(menu, i)), entries, ids, surfaces);
        }
    }
}

/// The arrows that enter a submenu and leave it, as its row's arrow points.
fn arrows(tx: &Tx) -> (Key, Key) {
    match tx.key_direction() {
        Direction::Rtl => (Key::Left, Key::Right),
        _ => (Key::Right, Key::Left),
    }
}

/// Calls `close` if a middle press `at` is in none of a menu's `surfaces`: the menu being modal, its scrim hears none.
fn closes_outside<S: 'static>(at: PointerEvent, surfaces: Vec<String>, close: Rc<dyn Fn(&mut S)>, tx: &mut Tx) {
    tx.elements_at_with(at.window_x, at.window_y, Pick::new().transparent(true), move |s: &mut S, under, tx| {
        match under.iter().any(|e| e.path().split('/').any(|part| surfaces.iter().any(|s| s == part))) {
            true => tx.live_only(),
            false => close(s),
        }
    });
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
