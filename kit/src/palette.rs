//! A command palette: `ui.palette("palette", field, rows, at, on_pick, on_close, &mut layer)`, a
//! panel over the top of the window with a search field and the commands under it, each with its
//! icon and key, one highlighted, a group of them under a muted heading ([`PaletteRow::heading`]). Screens say what's listed and what a pick or a dismissal does;
//! the look is the style's: the panel is a [`Float::Palette`], its search row on a [`Backing::Search`].

use std::rc::Rc;

use rune::{BoolHandler, El, TextStyle, Transition, Tx, TxHandler, col, el, icon, row, text};

use super::float::{At, Close, Dismiss, Float, Floating};
use super::ground::marked;
use super::hover_tip::KeyLine;
use super::text::{Cut, Role, Text, tip};
use super::{Backing, Ground, Icon, Shape, Ui};

/// One command as the palette lists it.
pub struct PaletteRow {
    /// Some on the first row of a group: the muted heading drawn above it.
    pub heading: Option<String>,
    pub label: String,
    pub hint: Option<String>,
    /// None: an empty slot, so every label starts at the same x.
    pub icon: Option<Icon>,
    /// Muted after the label: where a setting lives, "Appearance ▸ Edit… ▸ Details".
    pub place: Option<String>,
    /// A setting's value, muted, at the right of the row, before its key.
    pub value: Option<String>,
    /// The current one of a setting's choices: highlighted for assistive technology too.
    pub selected: bool,
    /// What assistive technology reads for the row, where it's more than the label: its name,
    /// value and place.
    pub read: Option<String>,
}

/// The narrowest the panel is, however short its commands: it's placed so that, at this width, it's
/// centred in the window, and it keeps its left edge as it widens, so only its right edge moves.
const MIN_WIDTH: f32 = 440.0;
/// The widest it grows to, for a long name; a longer label is cut in its middle.
const MAX_WIDTH: f32 = 720.0;
/// How many lines the list shows before it scrolls, a row or a heading each: the panel's height is capped here, not
/// at a share of the window.
const VISIBLE_LINES: f32 = 10.0;
/// How far from the window's sides it stays.
const SIDE: f32 = 16.0;
/// How far below the window's top the panel is: under the toolbar, as Spotlight sits high.
const TOP: f32 = 48.0;

/// How a look lays out the palette's list: how tall a line is, and the list.
#[derive(Clone, Copy, Default, PartialEq)]
struct Lines {
    row: f32,
    height: f32,
}

impl Lines {
    /// How far the list is scrolled in this look, `at` in one that laid it out as `was`: as many lines are over it, and line
    /// `chosen` is whole in it, under the heading that stays at its top, if it was.
    fn scrolled(self, at: f32, was: Lines, chosen: usize) -> f32 {
        // It's just open, or it's laid out the same: the picture of one that leaves, too.
        if was.row == 0.0 || was == self {
            return at;
        }
        // How far it's scrolled at least and at most with the line whole in it.
        let whole = |of: Lines| [(chosen as f32 + 1.0) * of.row - of.height, (chosen as f32 - 1.0).max(0.0) * of.row];
        let ([least, most], to) = (whole(was), at / was.row * self.row);
        if at < least - 0.5 || at > most + 0.5 {
            return to;
        }
        let [least, most] = whole(self);
        to.max(least).min(most)
    }
}

/// What the palette's keys do, for the tooltip of its magnifier.
fn key_lines() -> Vec<KeyLine> {
    let with = |mods| rune::modifier_keycaps(mods).into_iter().chain(["Return".into()]).collect();
    vec![
        KeyLine::new("Run and close", vec!["Return".into()]),
        KeyLine::new("Run and keep the palette open", with(rune::Mods { shift: true, ..Default::default() })),
        KeyLine::new("Back", vec!["Esc".into()]),
    ]
}

/// The palette's element in its parts, for a look that moves its search row apart from its rows
/// ([`Backing::Float`] of [`Float::Palette`]).
pub struct PaletteParts {
    /// What holds them, empty.
    pub frame: El,
    /// The search row, on its own background ([`Backing::Search`]).
    pub search: El,
    pub rows: El,
    /// How tall all of it was last drawn. None as it comes: its first frame lays it out.
    pub height: Option<f32>,
}

impl PaletteParts {
    /// `panel`, as [`Ui::palette_content`] puts it together.
    pub fn of(mut panel: El) -> PaletteParts {
        let height = panel.key_ref().and_then(rune::memo::window_layout).map(|[_, _, _, h]| h);
        let mut parts = std::mem::take(&mut panel.children).into_iter();
        let (Some(search), Some(rows), None) = (parts.next(), parts.next(), parts.next()) else {
            panic!("the palette is a search row and its rows");
        };
        // Apart, each is the kit's still, and what a look puts between them isn't.
        let [search, rows] = [search, rows].map(super::heard::whole);
        PaletteParts { frame: super::heard::part(panel), search, rows, height }
    }
}

impl Ui {
    /// The panel keyed `<key>-panel` in `layer` (which the page hands to [`Ui::root`]), at its top the
    /// field that `field` builds with the panel's own `Ui`, `rows` under it with the `at`-th highlighted,
    /// `empty` in their place when there are none. It's modal: the window under it takes nothing; Escape and a press outside
    /// call `on_close`, a press on a row `on_pick` with its index, a row coming under the pointer or leaving
    /// it, by itself too, `on_hover`, and the pointer moving over one `on_move`. The rows scroll when the window
    /// is too short for them; row `i` is keyed by `row_key(i)`. `choices`: the list's label while it
    /// lists one setting's choices ("Corners, 3 choices"). `cut`: said under the rows where they aren't all. It is as wide as its widest row, between
    /// [`MIN_WIDTH`] and [`MAX_WIDTH`], inside the `window` (its width, when known), left edge fixed.
    #[allow(clippy::too_many_arguments)]
    pub fn palette<S: 'static>(
        &self,
        key: &str,
        field: impl FnOnce(&Ui) -> El,
        choices: Option<String>,
        rows: Vec<PaletteRow>,
        cut: Option<String>,
        at: usize,
        empty: &str,
        window: Option<f32>,
        height: Option<f32>,
        row_key: impl Fn(usize) -> String,
        on_pick: impl Fn(&mut S, usize, &mut Tx) + Clone + 'static,
        on_hover: impl Fn(&mut S, usize, bool) + Clone + 'static,
        on_move: impl Fn(&mut S, usize, &mut Tx) + Clone + 'static,
        on_close: impl Fn(&mut S, &mut Tx) + Clone + 'static,
        layer: &mut Vec<El>,
    ) {
        let close: Dismiss<S> = Rc::new(on_close);
        let (left, width) = self.on(Ground::Raised).palette_frame(&rows, window);
        let below = self.spacing.palette.under;
        let place = move |ui: &Ui, panel: El, scrim: Option<El>| {
            // Over the page from its top, the panel's foot clear of the window's.
            let layer = col().absolute(0.0, 0.0).w_full().h_full().pt(TOP).pb(below).pl(left).pr(SIDE).items_start();
            // One with an exit of its own isn't faded by Rune's too.
            let layer = if ui.blocks.backdrop.exit.is_some() { layer.transition(Transition::none()) } else { layer };
            // Keyed, or it would be a new element to Rune each time what leaves beside it is gone.
            el().key("palette-place").absolute(0.0, 0.0).w_full().h_full().children(scrim).child(layer.child(panel))
        };
        let content =
            |ui: &Ui| ui.palette_content(key, field, choices, rows, cut, at, empty, width, height, row_key, on_pick, on_hover, on_move);
        self.floats(Floating { key, kind: Float::Palette, at: At::Own(Rc::new(place)) }, Close::Dismiss(close), content, layer);
    }
    /// The panel, `width` wide: the search row, then the rows ([`PaletteParts::of`] takes them apart).
    #[allow(clippy::too_many_arguments)]
    fn palette_content<S: 'static>(
        &self,
        key: &str,
        field: impl FnOnce(&Ui) -> El,
        choices: Option<String>,
        rows: Vec<PaletteRow>,
        cut: Option<String>,
        at: usize,
        empty: &str,
        width: f32,
        height: Option<f32>,
        row_key: impl Fn(usize) -> String,
        on_pick: impl Fn(&mut S, usize, &mut Tx) + Clone + 'static,
        on_hover: impl Fn(&mut S, usize, bool) + Clone + 'static,
        on_move: impl Fn(&mut S, usize, &mut Tx) + Clone + 'static,
    ) -> El {
        let room = self.spacing.palette;
        let (past, pad) = (room.search_past, room.search_pad);
        let bar = self.on(Ground::Slip);
        let search = row()
            .key("search")
            .h(room.search)
            .ml(-past.left)
            .mr(-past.right)
            .mt(-past.top)
            .pl(pad.left)
            .pr(pad.right)
            .pt(pad.top)
            .pb(pad.bottom)
            .gap(room.search_gap)
            .center_y()
            .child(self.help_lines(icon(bar.icon(Icon::Search), 16.0).key("search-icon").color(bar.k.c.icon_base), key_lines()))
            .child(field(&bar).grow(1.0).min_w(0.0));
        let search = marked(bar.backdrop(&format!("{key}-search"), Backing::Search, true, search), Ground::Slip);
        // The list ends at a whole line, however short the window: no row is cut in half.
        let under = if cut.is_some() { self.spacing.palette_row } else { 0.0 };
        let list_height = self.list_height(height.map_or(f32::MAX, |h| h - under));
        let mut list = col().key("rows").role("listbox").w_full().items_stretch();
        // The room under the rows is under the part that scrolls: inside it, it would be out of sight at ten lines.
        list = list.pl(room.rows.left).pr(room.rows.right).pt(room.rows.top);
        if let Some(label) = choices {
            list = list.label(label);
        }
        // What a row says beside its name: smaller, and as quiet as the style has it.
        let small = self.palette_small("");
        let (small_font, small_ink) = (small.font(), small.ink());
        if rows.is_empty() {
            list = list.child(
                row()
                    .key("empty")
                    .h(self.spacing.palette_row)
                    .px(self.spacing.s5)
                    .center_y()
                    .child(text(empty.to_owned()).font(self.palette_label("").font()).color(small_ink)),
            );
        }
        // A heading and the rows under it, as one box: the heading stays at the list's top while any of the box
        // shows, and the box's end pushes it out.
        let mut section: Option<El> = None;
        let mut sections = 0;
        // Each heading's rows are a list of their own.
        let mut in_list = format!("{key}\u{0}");
        // A heading is a line too.
        let line = |row: usize| row + rows.iter().take(row + 1).filter(|r| r.heading.is_some()).count();
        let chosen = line(at);
        for (i, r) in rows.into_iter().enumerate() {
            if let Some(heading) = &r.heading {
                in_list = format!("{key}\u{0}{heading}");
                list = list.children(section.take());
                let under = col().key(format!("section-{sections}")).w_full().items_stretch();
                sections += 1;
                section = Some(under.child(self.palette_heading::<S>(i, heading)));
            }
            let pick = on_pick.clone();
            let (hovered, moved) = (on_hover.clone(), on_move.clone());
            let content = |ui: &Ui| {
                let c = &ui.k.c;
                // On the highlight, in its ink, as everything there is.
                let small_ink = if ui.ground() == Ground::Chosen { c.text_faint } else { small_ink };
                let label = ui.palette_label(&r.label);
                let mut item = row()
                    .key(row_key(i))
                    .role("option")
                    .label(r.read.clone().unwrap_or_else(|| r.label.clone()))
                    .focus_selected(r.selected)
                    .h(ui.spacing.palette_row)
                    .px(ui.spacing.s5)
                    .gap(ui.spacing.s5)
                    .center_y()
                    .child(match r.icon {
                        Some(i) => icon(ui.icon(i), ui.spacing.palette_icon).key("icon").color(c.icon_base).a11y_hidden(),
                        // An empty slot the icon's size.
                        None => el().w(ui.spacing.palette_icon).h(ui.spacing.palette_icon),
                    })
                    .child(tip(ui.signed(&r.label, label.font(), label.ink()).truncate_middle(), &r.label, &r.label).key("label").shrink());
                // What's left of the row is the place, which gives way first; the value and the key
                // keep their width.
                item = item.child(match &r.place {
                    Some(place) => ui.signed(place, small_font, small_ink).key("place").truncate().grow(1.0).shrink().a11y_hidden(),
                    None => el().grow(1.0),
                });
                if let Some(value) = &r.value {
                    item = item.child(ui.palette_value(value).build().key("value").a11y_hidden());
                }
                if let Some(hint) = &r.hint {
                    item = item.shortcut_hint(hint.clone()).child(ui.text(Role::Key, hint).build().key("hint").a11y_hidden());
                }
                item
            };
            // An item of a list on a float, chosen while it's the highlighted row (the keys move
            // it), hovered under the pointer (which previews it, and runs it on a click).
            let item = self
                .highlight(format!("{key}\u{0}{}", row_key(i)), Shape::Item)
                .nth(in_list.clone(), i)
                // Nothing clips it in the list's own padding, nor in the room past the panel's sides.
                .room(room.rows.left.min(room.rows.right) + self.spacing.list_bleed)
                .selected(i == at)
                .on_select(TxHandler::new(move |s: &mut S, tx: &mut Tx| pick(s, i, tx)))
                .on_hover(BoolHandler::new(move |s: &mut S, on: bool, tx: &mut Tx| {
                    hovered(s, i, on);
                    tx.live_only()
                }))
                .build_sliding(content)
                .on_pointer_move_local(move |s: &mut S, _, tx| moved(s, i, tx));
            match section.take() {
                Some(under) => section = Some(under.child(item)),
                None => list = list.child(item),
            }
        }
        list = list.children(section);
        // Where the look leaves room past a list's edges, the list reaches into it past the panel's.
        let rows = self.list_room(col().key("scroll"), 0.0);
        let rows = rows
            .shrink()
            .min_h(0.0)
            .mt(room.list.top)
            .mb(room.list.bottom + room.rows.bottom)
            .max_h(list_height)
            .scroll(rune::ScrollSpec { stick_bottom: false })
            .child(list);
        let lines = Lines { row: self.spacing.palette_row, height: list_height };
        let place = move |[x, y]: [f32; 2], was| [x, lines.scrolled(y, was, chosen)];
        let rows = self.stays_scrolled_by(rows, &format!("{key}-panel"), lines, place);
        // Under the list, not at its end, where only scrolling with the pointer would reach it.
        let rows = match cut {
            Some(cut) => {
                let words = self.palette_small(&cut).build();
                let inset = room.rows.left + self.spacing.s5;
                let line = row().key("cut").h(self.spacing.palette_row).px(inset).center_y().child(words);
                col().key("cut-list").w_full().shrink().min_h(0.0).child(rows).child(line)
            }
            None => rows,
        };
        col().key(format!("{key}-panel")).role("dialog").label("Commands").w(width).shrink().min_h(0.0).child(search).child(rows)
    }

    /// The heading over row `i`. Stuck, it lies on the panel's own ground, past its box each side so
    /// nothing under it shows beside it. That ground is drawn only while it's stuck.
    fn palette_heading<S: 'static>(&self, i: usize, heading: &str) -> El {
        let room = self.spacing.palette;
        let pad = room.heading;
        let past = -room.rows.left / 2.0;
        let ground = el().pin(Some(past), Some(0.0), Some(past), Some(0.0)).fill(self.k.c.layer_01).stuck_reveal(0.5).a11y_hidden();
        row()
            .key(format!("heading-{i}"))
            .role("heading")
            .label(heading.to_owned())
            .w_full()
            .h(self.spacing.palette_row)
            .pl(pad.left)
            .pr(pad.right)
            .pt(pad.top)
            .pb(pad.bottom)
            .center_y()
            .sticky_top(0.0)
            // What's under it takes no press and no hover.
            .on_hover(|_: &mut S| {})
            .child(ground)
            .child(self.text(Role::Heading, heading).cut(Cut::Middle).whole_on_hover().build().grow(1.0).shrink())
    }

    /// A row's name, as a [`Role::Text`].
    fn palette_label<'a>(&'a self, label: &'a str) -> Text<'a> {
        self.text(Role::Text, label).line(16.0)
    }

    /// Its setting's value; a menu's quiet words too ([`Entry::Choice`](super::Entry::Choice)).
    pub(super) fn palette_value<'a>(&'a self, value: &'a str) -> Text<'a> {
        self.text(Role::Value, value).quiet().line(16.0)
    }

    /// Its place.
    fn palette_small<'a>(&'a self, text: &'a str) -> Text<'a> {
        self.text(Role::Detail, text).small()
    }

    /// How tall the list can be, in a window `height` tall: its room at the top and whole lines under it, as many as
    /// fit below the search field, at most [`VISIBLE_LINES`]. A heading is as tall as a row, so whatever's listed, a
    /// list this tall ends between two lines.
    fn list_height(&self, height: f32) -> f32 {
        let p = self.spacing.palette;
        let search = p.search - p.search_past.top + p.list.top + p.list.bottom + p.rows.bottom;
        let room = height - TOP - p.under - search - 2.0;
        let lines = ((room - p.rows.top) / self.spacing.palette_row).floor().clamp(0.0, VISIBLE_LINES);
        p.rows.top + lines * self.spacing.palette_row
    }

    /// Where the panel's left edge is in the window, and how wide it is: as wide as its widest row
    /// needs (its padding, icon, label and key, with the gaps), no less than [`MIN_WIDTH`], no more
    /// than [`MAX_WIDTH`] or the window leaves; its left edge is where it's centred at the minimum.
    fn palette_frame(&self, rows: &[PaletteRow], window: Option<f32>) -> (f32, f32) {
        let small = TextStyle { line_height: 11.0, ..self.palette_small("").font() };
        // The list's padding, the row's, the icon's slot and its gap.
        let (list, gap) = (self.spacing.palette.rows, self.spacing.s5);
        let around = list.left + list.right + 2.0 * gap + self.spacing.palette_icon + gap;
        let widest = rows
            .iter()
            .map(|r| {
                let hint = r.hint.as_deref().map_or(0.0, |h| gap + self.text(Role::Key, h).width());
                let place = r.place.as_deref().map_or(0.0, |p| gap + super::signed_size(p, small, None).0);
                let value = r.value.as_deref().map_or(0.0, |v| gap + self.palette_value(v).width());
                around + super::signed_size(&r.label, self.palette_label("").font(), None).0 + place + value + hint
            })
            .fold(0.0, f32::max)
            .ceil()
            + 2.0;
        // Centred at the minimum (or the window's width less its sides, when narrower), and growing
        // right to the window's side at most.
        let at_minimum = window.map_or(MIN_WIDTH, |w| MIN_WIDTH.min(w - 2.0 * SIDE));
        let left = window.map_or(SIDE, |w| (w - at_minimum) / 2.0);
        let room = window.map_or(f32::MAX, |w| w - left - SIDE);
        (left, widest.clamp(MIN_WIDTH, MAX_WIDTH).min(room))
    }
}
