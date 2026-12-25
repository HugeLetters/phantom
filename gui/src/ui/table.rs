//! Tables: screens describe the columns and cells with rune-kit's [`Table`] builder and hand it to
//! [`Ui::table`], which draws it in the current look. Cells that need the look's colors come
//! from here too.

use client::display::Sentence;
use rune::{Align, El, el, icon, row};

use rune_kit::TableStyle;
pub use rune_kit::{Cell, Table, TableColumn};

use super::{Button, Cut, Icon, Role, Text, Tone, Ui, note_words};

/// The toggle button's size: compact, so a row keeps its height.
pub(crate) const TOGGLE_BUTTON: (f32, f32) = (24.0, 20.0);
/// How much of the toggle shows while it is disabled, as the kit's neutral button does.
pub(super) const DISABLED: f32 = 0.5;

impl Text<'_> {
    /// As a table's cell shows it: one line, its end cut where the column is narrower, whole on hover.
    pub fn in_cell(self) -> El {
        self.cut(Cut::End).whole_on_hover().build().shrink().min_w(0.0)
    }
}

impl Ui {
    /// The table, filling the height its parent gives it. Its rows are Highlights the look's
    /// style draws ([`Ui::highlight`], from the table's [`Table::row`]): the table draws no fill,
    /// tint or outline of its own on them. The selected row shows where the focus is, so the table
    /// has no ring of its own: its panel's edge would clip it to a line along the top.
    pub fn table<S: 'static>(&self, s: &S, table: Table<S>) -> El {
        let clear = rune::Color::TRANSPARENT;
        let style = TableStyle { selected: clear, stripe: clear, ..self.table_style() };
        table.style(style).cursor_outline(false).build(s, &self.k).no_focus_ring()
    }

    /// How wide a table's room column is past each of its list's edges, where the look leaves room
    /// there ([`crate::style::Spacing::list_bleed`]): the room, or more where a column can't be
    /// that narrow (both sides' cell padding is the least a column takes); 0 with no room. The
    /// table reaches that far past its panel, past the window's edge too where the room is
    /// narrower, which no one sees, and its rows' highlight draws no further than the room
    /// ([`super::HighlightData::room`]).
    pub fn table_room(&self) -> f32 {
        let bleed = self.spacing.list_bleed;
        if bleed > 0.0 { bleed.max(2.0 * self.spacing.cell_pad) } else { 0.0 }
    }

    /// What covers a table's header over its room past the list's left edge, or its right
    /// (`left`), `bleed` points wide ([`Self::table_room`]): the window's own
    /// color, as the room is outside the list's panel. The kit's header draws its rule all along
    /// and a divider after each column but the last, so the room's columns would carry them out of
    /// the panel. On the right it also covers the divider after the last real column, at the
    /// panel's edge, in the panel's color.
    pub fn header_room(&self, bleed: f32, left: bool) -> El {
        let h = self.spacing.table_header;
        let room = el().w(bleed).h(h).fill(self.k.c.page);
        let cover = if left {
            row().pin(Some(0.0), Some(0.0), None, None).child(room)
        } else {
            row().pin(None, Some(0.0), Some(0.0), None).child(el().w(1.0).h(h).fill(self.k.c.bg_base)).child(room)
        };
        cover.paint_order(1).inert()
    }

    /// The room for the content of a row's cell in the column that takes what the others leave (Name, File),
    /// `column` wide as laid out last: less the cell's padding, and what the style's rows step by.
    pub fn cell_room(&self, column: f32) -> f32 {
        column - 2.0 * self.spacing.cell_pad - self.spacing.row_step
    }

    /// The kit's table style, with the look's row and header heights and cell padding.
    pub(super) fn table_style(&self) -> TableStyle {
        let sp = &self.spacing;
        TableStyle { row_height: sp.row, header_height: sp.table_header, cell_pad: sp.cell_pad, ..TableStyle::from_kit(&self.k) }
    }

    /// The fill of a selected row, for a list drawn as a table's rows are.
    pub fn selected_fill(&self) -> rune::Color {
        self.table_style().selected
    }

    /// How wide a cell holding the status `word` is, padding included.
    pub fn cell_width(&self, word: &str) -> f32 {
        self.text(Role::Status, word).width() + 2.0 * self.spacing.cell_pad
    }

    /// The room a header's sort mark takes beside its title.
    const SORT_MARK: f32 = 16.0;

    /// How wide a column's header is with its sort mark, padding included.
    pub fn header_width(&self, title: &str) -> f32 {
        let style = self.table_style();
        rune::text::measure(title, &[], style.header_font, None).0 + 2.0 * style.cell_pad + Self::SORT_MARK
    }

    /// What a drag moves a column by, over its header cell: clear, tinted on hover and while its
    /// column is being moved (`active`).
    pub fn column_grip(&self, active: bool) -> El {
        let tint = self.colors.grip_active;
        let grip = rune::el().grow(1.0).h_full().radius(self.k.radius.sm).cursor(rune::Cursor::Pointer).hover(self.k.c.hover);
        if active { grip.fill(tint) } else { grip }
    }

    /// A status that carries a warning: its text and a warning icon after it, both in the warning
    /// color, the whole thing explaining itself on hover with `why`. `key` names the icon.
    pub fn warned_text(&self, word: &str, why: impl Into<String>, key: impl Into<String>) -> El {
        let color = self.tone_color(Tone::Warning);
        let why = why.into();
        let icon = icon(self.icon(Icon::Warning), 14.0).color(color).key(key.into());
        row()
            .gap(self.spacing.s2)
            .center_y()
            .min_w(0.0)
            .child(self.text(Role::Status, word).tone(Tone::Warning).cut(Cut::End).build().shrink().min_w(0.0))
            .child(icon)
            .help(why)
    }

    /// A row's toggle (#33), keyed `key`: the kit Button whose content is the icon for what a click
    /// does, `pausing` (❚❚) or resuming (▶), in the row's size ([`Size::InRow`](super::Size)). `off` is
    /// why it can't be pressed now (a torrent moving), when it can't: then it's off, with that as its
    /// hover tip. The icon rests muted, in full strength while `strong` (its row hovered or
    /// selected). It's a little under the row's height; the screen centres it in its cell, and gives
    /// it its press.
    pub fn row_toggle(&self, key: impl Into<String>, pausing: bool, strong: bool, off: Option<&Sentence>) -> Button<'_> {
        let (icon, label) = if pausing { (Icon::PauseSolid, "Pause") } else { (Icon::ResumeSolid, "Resume") };
        let button = self.button(key, "").icon(icon).accessible(label).in_row().disabled(off.is_some());
        let button = if strong { button.ghost() } else { button.muted() };
        match off {
            None => button.on_part(move |part| part.help(label)),
            Some(why) => {
                let (ui, why, shown) = (self.clone(), why.clone(), note_words(why));
                button.on_part(move |part| ui.heard(part.help(shown.clone()), &shown, &why))
            }
        }
    }

    /// `content` as a cell, filling it, placed by `align`. A table's rows carry the context menu
    /// and the hover ([`Table::row`]), so a cell is only what it shows.
    pub fn cell(&self, content: El, align: Align) -> Cell {
        let cell = row().w_full().h_full().center_y().child(content);
        Cell::el(match align {
            Align::Start => cell,
            Align::Center => cell.justify_center(),
            Align::End => cell.justify_end(),
        })
    }

    /// `content`, pressable where `on_press` is given (the whole cell, keyed `press`, with the
    /// pointing hand over it and no other change of look).
    pub fn press_cell<S: 'static>(&self, content: El, on_press: Option<impl Fn(&mut S) + 'static>) -> Cell {
        let cell = row().w_full().h_full().center_y().child(content);
        Cell::el(match on_press {
            Some(f) => cell.key("press").cursor(rune::Cursor::Pointer).on_press(f),
            None => cell,
        })
    }
}
