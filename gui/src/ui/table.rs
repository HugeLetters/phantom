//! Tables: screens describe the columns and cells with rune-kit's [`Table`] builder and hand it to
//! [`Ui::table`], which draws it in the current look. Cells that need the look's colors come
//! from here too.

use rune::{Align, El, el, row};

pub use rune_kit::{Cell, Table, TableColumn};
use rune_kit::{TableState, TableStyle};

use super::backdrop::Backing;
use super::warning::Warns;
use super::{Button, Cut, Icon, Role, Said, Text, Tone, Ui};

/// The ids of the empty columns at a table's left and right ends ([`Ui::table`]): a screen's cell there is empty.
pub const TABLE_ROOM: [&str; 2] = ["room-left", "room-right"];

/// What a style draws over a column's title from (design round, #1012). Lengths are the grip's.
pub struct GripData<'a> {
    pub key: &'a str,
    pub title: &'a str,
    /// Its title is at its right end.
    pub end: bool,
    /// Its list is sorted by it, the smallest first.
    pub sorted: Option<bool>,
    pub hovered: bool,
    pub pressed: bool,
    pub dragging: bool,
    /// Its left edge in the list, and where the pointer has taken it.
    pub start: f32,
    pub at: f32,
    pub width: f32,
    pub height: f32,
}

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
    ///
    /// It has `columns`, their titles the look's texts ([`Role::Column`]) over the look's background for them
    /// ([`Backing::Header`]), as `state`, the table's, says it's sorted. The rest of a header is the table's:
    /// the sort mark's place, beside the title and in its ink, its press, and what a screen reader hears. The mark
    /// itself is an icon of the look's ([`Icon::SortAscending`], [`Icon::SortDescending`]).
    ///
    /// Where the look leaves room past the list's edges or steps its rows, an empty column at each end
    /// ([`TABLE_ROOM`]) is that room, in the header and in every row, so both divide the same width.
    pub fn table<S: 'static>(&self, s: &S, state: &TableState, mut table: Table<S>, columns: impl IntoIterator<Item = TableColumn>) -> El {
        for column in self.with_ends(columns) {
            if !column.title().is_empty() {
                let title = self.text(Role::Column, column.title());
                let sorted = state.sort().is_some_and(|(by, _)| by == column.id());
                let title = if sorted { title } else { title.quiet() };
                let title = title.in_cell().a11y_hidden();
                // The mark goes after the title, which moves over the padding before it.
                let over = sorted && column.alignment() == Align::End && self.blocks.text.whole_titles;
                table = table.header_el(column.id(), if over { title.ml(-Self::SORT_MARK) } else { title });
            }
            table = table.column(column);
        }
        let style = self.rows_style();
        let room = self.table_room();
        let header = el().pin(Some(room), Some(0.0), Some(room), None).h(self.spacing.table_header);
        let header = self.backdrop("table-header", Backing::Header, true, header);
        let mut k = self.k.clone();
        k.glyph.chevron_up = self.icon(Icon::SortAscending);
        k.glyph.chevron_down = self.icon(Icon::SortDescending);
        let table = table.style(style).cursor_outline(false).build(s, &k).no_focus_ring();
        table.child(header.paint_order(-1).inert().a11y_hidden())
    }

    /// Rows that left `table`'s list, over it on their way out ([`Ui::table`]): pictures in the same columns, with
    /// nothing in the header, that no pointer, key or screen reader finds.
    pub fn table_leaving<S: 'static>(&self, s: &S, mut table: Table<S>, columns: impl IntoIterator<Item = TableColumn>) -> El {
        for column in self.with_ends(columns) {
            table = table.header_el(column.id(), el()).column(column);
        }
        let clear = rune::Color::TRANSPARENT;
        let table = table.key("leaving").style(TableStyle { rule: clear, ..self.rows_style() }).build(s, &self.k);
        table.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).inert().a11y_hidden()
    }

    /// A table's columns, with the empty one at each end where the look leaves room there.
    fn with_ends(&self, columns: impl IntoIterator<Item = TableColumn>) -> impl Iterator<Item = TableColumn> {
        let [left, right] = self.table_ends();
        let end =
            |id: &str, width: f32| (width > 0.0).then(|| TableColumn::new(id, "").width(width).min(width).max(width).resizable(false));
        end(TABLE_ROOM[0], left).into_iter().chain(columns).chain(end(TABLE_ROOM[1], right))
    }

    /// The kit's table style where the rows are Highlights: no fill, tint or stripe of the table's own.
    fn rows_style(&self) -> TableStyle {
        let clear = rune::Color::TRANSPARENT;
        let style = TableStyle { selected: clear, stripe: clear, text: self.text(Role::Column, "").ink(), ..self.table_style() };
        if self.blocks.backdrop.header_lines { style } else { TableStyle { rule: clear, ..style } }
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

    /// How wide the empty column at each end of a table is ([`Ui::table`]): the room past the list's edge, and at the
    /// right the room its rows step into ([`crate::style::Spacing::row_step`]). None where it's 0.
    pub fn table_ends(&self) -> [f32; 2] {
        [self.table_room(), self.table_room() + self.spacing.row_step]
    }

    /// The room for a cell's content in a column `column` wide as laid out last: less the cell's padding.
    pub fn cell_room(&self, column: f32) -> f32 {
        column - 2.0 * self.spacing.cell_pad
    }

    /// The kit's table style, with the look's row and header heights and cell padding.
    pub fn table_style(&self) -> TableStyle {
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
    /// The least between a title that makes room for its sort mark and the title before it.
    const TITLE_GAP: f32 = 3.0;

    /// How wide a column's header is with its sort mark, padding included.
    pub fn header_width(&self, title: &str) -> f32 {
        self.text(Role::Column, title).width() + 2.0 * self.spacing.cell_pad + Self::SORT_MARK
    }

    /// How wide `column` is until it's dragged: `own`, or what its title takes if that's more, with its sort mark where the
    /// look keeps titles whole beside it ([`super::TextSlot::whole_titles`]). There, at the end of its column, a title
    /// moves over the padding before it for the mark, its own and that of the column before ([`Ui::table`]), so there the mark takes only what the two don't have.
    pub fn column_width(&self, column: &TableColumn, own: f32) -> f32 {
        let over = match column.alignment() {
            _ if !self.blocks.text.whole_titles => Self::SORT_MARK,
            Align::End => (2.0 * self.spacing.cell_pad - Self::TITLE_GAP).min(Self::SORT_MARK),
            _ => 0.0,
        };
        own.max((self.header_width(column.title()) - over).ceil())
    }

    /// What a drag moves a column by, over its header cell: clear, tinted on hover and while its
    /// column is being moved (`active`).
    pub fn column_grip(&self, active: bool) -> El {
        let tint = self.colors.grip_active;
        let grip = rune::el().grow(1.0).h_full().radius(self.k.radius.sm).cursor(rune::Cursor::Pointer).hover(self.k.c.hover);
        if active { grip.fill(tint) } else { grip }
    }

    /// [`Ui::column_grip`] as the look draws it, if it does, and whether it lies over the others.
    pub fn drawn_grip(&self, data: impl FnOnce(bool) -> GripData<'static>, key: &str) -> Option<(El, bool)> {
        let slot = self.blocks.column_grip.clone()?;
        let over = self.local::<bool>(&format!("{key}\u{0}grip"));
        let (drawn, above) = slot(self, &data(*over.borrow()));
        let grip = rune::el().grow(1.0).h_full().cursor(rune::Cursor::Pointer).child(drawn);
        Some((grip.on_hover_change_any(move |inside, _| *over.borrow_mut() = inside), above))
    }

    /// A status that carries a warning: its text in the warning color and the warning sign after it, the
    /// whole thing explaining itself on hover with `why`. `key` names the sign.
    pub fn warned_text(&self, word: &str, why: impl Into<String>, key: impl Into<String>) -> El {
        let why = why.into();
        let sign = self.warning_sign(&key.into(), Warns::Status, 14.0);
        row()
            .gap(self.spacing.s2)
            .center_y()
            .min_w(0.0)
            .child(self.text(Role::Status, word).tone(Tone::Warning).cut(Cut::End).build().shrink().min_w(0.0))
            .child(sign)
            .help(why)
    }

    /// A row's toggle (#33), keyed `key`: the kit Button whose content is the icon for what a click
    /// does, `pausing` (❚❚) or resuming (▶), in the row's size ([`Size::InRow`](super::Size)). `off` is
    /// why it can't be pressed now (a torrent moving), when it can't: then it's off, with that as its
    /// hover tip. The icon rests muted, in full strength while `strong` (its row hovered or
    /// selected). It's a little under the row's height; the screen centres it in its cell, and gives
    /// it its press.
    pub fn row_toggle(&self, key: impl Into<String>, pausing: bool, strong: bool, off: Option<&Said>) -> Button<'_> {
        let (icon, label) = if pausing { (Icon::PauseSolid, "Pause") } else { (Icon::ResumeSolid, "Resume") };
        let button = self.button(key, "").icon(icon).accessible(label).in_row().disabled(off.is_some());
        let button = if strong { button.ghost() } else { button.muted() };
        match off {
            None => button.on_part(move |part| part.help(label)),
            Some(why) => {
                let why = why.clone();
                button.on_part(move |part| why.heard(part.help(why.shown.clone())))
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
