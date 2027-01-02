//! Tables: screens describe the columns and cells with rune-kit's [`Table`] builder and hand it to
//! [`Ui::table`], which draws it in the current look. Cells that need the look's colors come
//! from here too.

use std::cell::RefCell;
use std::rc::Rc;

use rune::{Align, Drag, El, Phase, Tx, el, row};

pub use rune_kit::{Cell, Table, TableColumn};
use rune_kit::{SortDir, TableState, TableStyle};

use super::backdrop::Backing;
use super::{Button, Cut, HighlightBuilder, Icon, Mark, MarkData, Role, Said, Text, Tone, Ui};

/// The ids of the empty columns at a table's left and right ends ([`Ui::table`]): a screen's cell there is empty.
pub const TABLE_ROOM: [&str; 2] = ["room-left", "room-right"];

/// What a style draws a column's title from ([`Ui::table`]). Lengths are in points.
pub struct TitleData<'a> {
    /// The key of its local state ([`Ui::local`]), unique in the window.
    pub key: String,
    pub title: &'a str,
    /// It lies at the right end of its column, its sort mark after it.
    pub end: bool,
    /// The table is sorted by it, this way.
    pub sorted: Option<SortDir>,
    /// Its column is being moved.
    pub dragged: bool,
    /// Its place's left edge in the table, which changes as the column moves, and its width.
    pub start: f32,
    pub width: f32,
    /// The room between the place's ends and the title.
    pub pad: f32,
    pointer: Rc<RefCell<Pointer>>,
}

/// What the pointer does with a title, kept between frames, and what its style asked of it.
#[derive(Default)]
struct Pointer {
    over: bool,
    held: bool,
    dragged: bool,
    asks_over: bool,
    asks_held: bool,
}

impl<'a> TitleData<'a> {
    /// The pointer is over it. The view is built for the pointer only where a style asks.
    pub fn hovered(&self) -> bool {
        self.pointer.borrow_mut().asks_over = true;
        self.pointer.borrow().over
    }

    /// A press is held on it.
    pub fn pressed(&self) -> bool {
        self.pointer.borrow_mut().asks_held = true;
        self.pointer.borrow().held
    }

    /// Its words, as the look sets them.
    pub fn words<'u>(&'u self, ui: &'u Ui) -> Text<'u> {
        let words = ui.text(Role::Column, self.title);
        if self.sorted.is_some() { words } else { words.quiet() }
    }

    /// The look's sort mark in `ink`, if the table is sorted by it.
    pub fn mark(&self, ui: &Ui, ink: rune::Color) -> Option<El> {
        let icon = if self.sorted? == SortDir::Ascending { Icon::SortAscending } else { Icon::SortDescending };
        Some(rune::icon(ui.icon(icon), Ui::SORT_MARK - Ui::MARK_GAP).key("sort").color(ink))
    }
}

/// Draws a column's title in its place: a row as tall as the header, clear of its column's edges, set at the title's
/// end. The place takes the pointer already, so what the slot adds takes none.
pub type ColumnTitle = Rc<dyn Fn(&Ui, &TitleData, El) -> El>;

/// Where a drag of a title takes its column.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ColumnMove {
    /// The pointer is this far from the table's left end.
    To(f32),
    Dropped,
    Cancelled,
}

type OnSort<S> = Rc<dyn Fn(&mut S, &str, SortDir, &mut Tx)>;
type OnMove<S> = Rc<dyn Fn(&mut S, &str, ColumnMove)>;
type OnEdge = Rc<dyn Fn(&str) -> Option<El>>;

/// What a table's titles do: each sorts, and what else a table turns on.
pub struct Titles<S> {
    key: &'static str,
    state: Rc<dyn Fn(&mut S) -> &mut TableState>,
    sort: OnSort<S>,
    movable: Option<OnMove<S>>,
    edge: Option<OnEdge>,
    lead: f32,
}

impl<S: 'static> Titles<S> {
    /// A press on a title sorts `state`'s table by it, the other way if it already is, and tells `sort`.
    /// `key` is the table's.
    pub fn new(
        key: &'static str,
        state: impl Fn(&mut S) -> &mut TableState + 'static,
        sort: impl Fn(&mut S, &str, SortDir, &mut Tx) + 'static,
    ) -> Self {
        Titles { key, state: Rc::new(state), sort: Rc::new(sort), movable: None, edge: None, lead: 0.0 }
    }

    /// A drag of a title moves its column.
    pub fn movable(mut self, to: impl Fn(&mut S, &str, ColumnMove) + 'static) -> Self {
        self.movable = Some(Rc::new(to));
        self
    }

    /// What's on a column's right edge in place of the table's own handle, pinned to it.
    pub fn edge(mut self, edge: impl Fn(&str) -> Option<El> + 'static) -> Self {
        self.edge = Some(Rc::new(edge));
        self
    }

    /// The first column's title starts this much further in, as the screen has its cells.
    pub fn lead(mut self, lead: f32) -> Self {
        self.lead = lead;
        self
    }

    /// `column`'s title in `ui`'s look, `lead` further in than its column, which is `start` points from the table's left end: what the table's header cell holds.
    fn title(&self, ui: &Ui, state: &TableState, column: &TableColumn, start: f32, lead: f32) -> El {
        let (id, pad) = (column.id().to_owned(), ui.spacing.cell_pad);
        let key = format!("{}\u{0}{id}\u{0}title", self.key);
        let pointer = ui.local::<Pointer>(&key);
        {
            let mut p = pointer.borrow_mut();
            (p.asks_over, p.asks_held) = (false, false);
        }
        let sorted = state.sort().filter(|(by, _)| *by == id).map(|(_, way)| way);
        let end = matches!(column.alignment(), Align::End);
        let place = row().key("place").h_full().px(pad - EDGE).gap(Ui::MARK_GAP).center_y().cursor(rune::Cursor::Pointer);
        let place = if end { place.justify_end() } else { place };
        // The table leaves its own mark's room free, past which the title's place goes on.
        let past = pad + if sorted.is_some() { Ui::SORT_MARK } else { 0.0 };
        let place = place.pin(Some(EDGE - pad + lead), Some(0.0), Some(EDGE - past), Some(0.0));

        let (over, held, locals) = (pointer.clone(), pointer.clone(), ui.locals.clone());
        let place = place.on_hover_change_any(move |inside, tx| {
            over.borrow_mut().over = inside;
            if over.borrow().asks_over { locals.hovers(tx) } else { tx.live_only() }
        });
        let place = place.on_pressing_change_any(move |on, tx| {
            held.borrow_mut().held = on;
            if !held.borrow().asks_held {
                tx.live_only();
            }
        });
        let (states, sort, by) = (self.state.clone(), self.sort.clone(), id.clone());
        let mut place = place.on_press(move |s: &mut S, tx: &mut Tx| {
            let state = states(s);
            let way = state.next_sort(&by);
            state.set_sort(by.as_str(), way);
            sort(s, &by, way, tx);
        });
        if let Some(to) = self.movable.clone() {
            let (drag, by) = (pointer.clone(), id.clone());
            place = place.on_drag(move |s: &mut S, d: &mut Drag, _: &mut Tx| {
                let mut p = drag.borrow_mut();
                match d.phase {
                    Phase::Down => d.data = start + EDGE + lead + d.x,
                    Phase::Move if p.dragged || d.dx.abs() > DRAG_SLOP => {
                        p.dragged = true;
                        to(s, &by, ColumnMove::To(d.data + d.dx));
                    }
                    Phase::Move => {}
                    Phase::Up if std::mem::take(&mut p.dragged) => {
                        to(s, &by, if d.cancelled() { ColumnMove::Cancelled } else { ColumnMove::Dropped })
                    }
                    Phase::Up => {}
                }
            });
        }
        let dragged = pointer.borrow().dragged;
        let data = TitleData {
            key,
            title: column.title(),
            end,
            sorted,
            dragged,
            start: start + EDGE + lead,
            width: ui.drawn_width(state, column) - 2.0 * EDGE - lead,
            pad: pad - EDGE,
            pointer,
        };
        // The header says the title to a screen reader, and takes its press: all of the style's drawing is hidden.
        let place = (ui.blocks.column_title)(ui, &data, place).a11y_hidden();
        el().key("title").grow(1.0).h(ui.spacing.table_header).child(place)
    }

    /// What's on `column`'s right edge, if anything, in a box as wide as the column.
    fn edge_of(&self, column: &TableColumn) -> El {
        let edge = self.edge.as_ref().and_then(|edge| edge(column.id()));
        column.size_el(el().key(column.id()).h_full(), None).children(edge)
    }
}

/// What a title's place leaves free at each side of its column: the handle of its edge.
const EDGE: f32 = 5.0;

/// How far a press on a title travels before it's a drag of its column, not a click that sorts.
const DRAG_SLOP: f32 = 4.0;

/// What the table draws for its own sort mark: nothing, as the title's slot draws it.
static NO_MARK: rune::Icon = rune::Icon { name: "no-mark", view: 14.0, body: "" };

/// A row's cells side by side, as the table lays its own out.
fn row_of(cells: impl Iterator<Item = El>) -> El {
    row().w_full().h_full().center_y().children(cells.collect::<Vec<_>>())
}

impl Text<'_> {
    /// As a table's cell shows it: one line, its end cut where the column is narrower, whole on hover.
    pub fn in_cell(self) -> El {
        self.cut(Cut::End).whole_on_hover().build().shrink().min_w(0.0)
    }
}

impl Ui {
    /// `table` with a Highlight round the cells of each of its rows. `row` says what the Highlight of the `i`th is, `cell`
    /// draws what's in one of its columns, and `placed` gets the whole row, for what the screen puts on it. A table builds a
    /// row's cells before the row, so `row` is asked for either: a cell's `Ui` knows what its row is doing
    /// ([`Ui::within`]), as all that's in a Highlight does. The empty columns at the ends ([`TABLE_ROOM`]) are the kit's.
    ///
    /// While the list's mark passes a row ([`HighlightBuilder::nth`]), its cells are built again for what's on the mark, in
    /// the same `columns` as [`Ui::table`]'s.
    pub fn rows<S: 'static>(
        &self,
        table: Table<S>,
        columns: &[TableColumn],
        row: impl for<'u> Fn(&'u Ui, &S, usize) -> HighlightBuilder<'u> + 'static,
        cell: impl Fn(&Ui, &S, usize, &str) -> El + 'static,
        placed: impl Fn(&S, usize, El) -> El + 'static,
    ) -> Table<S> {
        let of_cells = Rc::new((self.clone(), row, cell));
        let columns: Vec<TableColumn> = self.with_ends(columns.iter().cloned()).collect();
        let of_rows = of_cells.clone();
        let table = table.cell(move |s: &S, i, column| {
            let (ui, row, cell) = &*of_cells;
            if TABLE_ROOM.contains(&column) {
                return Cell::el(ui.cell(el(), Align::Start));
            }
            let row = row(ui, s, i);
            let flags = row.flags();
            let flags = row.mark(flags).map_or(flags, |(_, [_, without])| without);
            Cell::el(ui.locals.in_row(|| cell(&row.content_ui(flags), s, i, column)))
        });
        table.row(move |s: &S, i, cells| {
            let (ui, row, cell) = &*of_rows;
            let again = |ui: &Ui| {
                let pad = ui.spacing.cell_pad;
                row_of(columns.iter().map(|c| {
                    let inside = if TABLE_ROOM.contains(&c.id()) { el() } else { cell(ui, s, i, c.id()) };
                    c.size_el(rune::row().h_full().px(pad).center_y().clip_soft(0.0).child(inside), None)
                }))
            };
            ui.locals.in_row(|| placed(s, i, row(ui, s, i).build_again(|_, _| cells, Some(&again))))
        })
    }
    /// The table, filling the height its parent gives it. Its rows are Highlights the look's
    /// style draws ([`Ui::highlight`], from [`Ui::rows`]): the table draws no fill,
    /// tint or outline of its own on them. The selected row shows where the focus is, so the table
    /// has no ring of its own: its panel's edge would clip it to a line along the top.
    ///
    /// It has `columns`. Each title is drawn by the look's style ([`ColumnTitle`]) over its background for them
    /// ([`Backing::Header`]), as `state`, the table's, says it's sorted; `titles` says what a press and a drag of one do.
    /// What a screen reader hears of a header is the table's.
    ///
    /// No column is narrower than its header ([`Ui::titled`]), as it's laid out or dragged.
    ///
    /// Where the look leaves room past the list's edges or steps its rows, an empty column at each end
    /// ([`TABLE_ROOM`]) is that room, in the header and in every row, so both divide the same width.
    pub fn table<S: 'static>(
        &self,
        s: &S,
        state: &TableState,
        mut table: Table<S>,
        columns: impl IntoIterator<Item = TableColumn>,
        titles: Titles<S>,
    ) -> El {
        let (mut start, mut lead) = (0.0, titles.lead);
        // Over the header, as wide as it: half of an edge lies on the next column's title, which would take its press. Not in
        // the header and raised out of it, as Rune then draws a rounded panel round the table in a pass more for each.
        let mut edges = row().key("edges").pin(Some(0.0), Some(0.0), Some(0.0), None).h(self.spacing.table_header);
        for column in self.with_ends(columns) {
            if !column.title().is_empty() {
                table = table.header_el(column.id(), titles.title(self, state, &column, start, std::mem::take(&mut lead)));
            }
            edges = edges.child(titles.edge_of(&column));
            start += self.drawn_width(state, &column);
            table = table.column(column);
        }
        let sort = titles.sort.clone();
        // A screen reader presses the header itself.
        table = table.on_sort(move |s, column, way, tx| sort(s, column, way, tx));
        let style = self.rows_style();
        let room = self.table_room();
        let header = el().pin(Some(room), Some(0.0), Some(room), None).h(self.spacing.table_header);
        let header = self.backdrop("table-header", Backing::Header, true, header);
        let mut k = self.k.clone();
        (k.glyph.chevron_up, k.glyph.chevron_down) = (&NO_MARK, &NO_MARK);
        k.c.hover = rune::Color::TRANSPARENT;
        let mut table = table.style(style).cursor_outline(false).build(s, &k).no_focus_ring();
        let parts = std::mem::take(&mut table.children).into_iter();
        let viewport = |part: &El| part.key_ref() == Some("viewport");
        let stays = |part: El| if viewport(&part) { self.stays_scrolled(part, &format!("{}/viewport", titles.key)) } else { part };
        table.children = parts.map(stays).collect();
        table.child(header.paint_order(-1).inert().a11y_hidden()).children(titles.edge.is_some().then_some(edges))
    }

    /// How wide `column` was laid out last, or will be if it wasn't yet.
    fn drawn_width(&self, state: &TableState, column: &TableColumn) -> f32 {
        state.laid_out_width(column.id()).or(column.fixed_width()).unwrap_or(column.min_width())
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

    /// A table's columns, each [`Ui::titled`], with the empty one at each end where the look leaves room there.
    fn with_ends(&self, columns: impl IntoIterator<Item = TableColumn>) -> impl Iterator<Item = TableColumn> {
        let [left, right] = self.table_ends();
        let end =
            |id: &str, width: f32| (width > 0.0).then(|| TableColumn::new(id, "").width(width).min(width).max(width).resizable(false));
        let columns = columns.into_iter().map(|column| self.titled(column));
        end(TABLE_ROOM[0], left).into_iter().chain(columns).chain(end(TABLE_ROOM[1], right))
    }

    /// The kit's table style where the rows are Highlights: no fill, tint or stripe of the table's own.
    fn rows_style(&self) -> TableStyle {
        let clear = rune::Color::TRANSPARENT;
        let style = TableStyle { selected: clear, stripe: clear, text: self.text(Role::Column, "").ink(), ..self.table_style() };
        TableStyle { rule: self.blocks.backdrop.table_lines, ..style }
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

    /// The room a header's sort mark takes beside its title, the gap before it included.
    const SORT_MARK: f32 = 16.0;
    const MARK_GAP: f32 = 2.0;

    /// How wide a column's header is with its sort mark, padding included.
    pub fn header_width(&self, title: &str) -> f32 {
        self.text(Role::Column, title).width() + 2.0 * self.spacing.cell_pad + Self::SORT_MARK
    }

    /// `column`, no narrower than its header: its title in the look's letters, the cell's padding, and the sort mark if
    /// it sorts. [`Ui::table`] does this to every column it draws; a screen that works out widths itself asks here
    /// ([`TableColumn::clamp`]). A column whose content needs more says so with its own `min`.
    pub fn titled(&self, column: TableColumn) -> TableColumn {
        if column.title().is_empty() {
            return column;
        }
        let mark = if column.is_sortable() { 0.0 } else { Self::SORT_MARK };
        let header = (self.header_width(column.title()) - mark).ceil();
        // Its `min` as it is: what nothing is clamped to.
        let least = column.clamp(0.0).max(header);
        column.min(least)
    }

    /// A status that carries a warning: its text in the warning color and the warning sign after it, the
    /// whole thing explaining itself on hover with `why`. `key` names the sign.
    pub fn warned_text(&self, word: &str, why: impl Into<String>, key: impl Into<String>) -> El {
        let why = why.into();
        let mark = Mark::Icon { icon: Icon::Warning, size: 14.0 };
        let sign = self.mark(MarkData { key: &key.into(), mark, tone: Tone::Warning, live: true });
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
    pub fn cell(&self, content: El, align: Align) -> El {
        let cell = row().w_full().h_full().center_y().child(content);
        match align {
            Align::Start => cell,
            Align::Center => cell.justify_center(),
            Align::End => cell.justify_end(),
        }
    }

    /// `content`, pressable where `on_press` is given (the whole cell, keyed `press`, with the
    /// pointing hand over it and no other change of look).
    pub fn press_cell<S: 'static>(&self, content: El, on_press: Option<impl Fn(&mut S) + 'static>) -> El {
        let cell = row().w_full().h_full().center_y().child(content);
        match on_press {
            Some(f) => cell.key("press").cursor(rune::Cursor::Pointer).on_press(f),
            None => cell,
        }
    }
}
