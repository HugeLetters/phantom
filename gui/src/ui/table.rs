//! Tables: screens describe the columns and cells with rune-kit's [`Table`] builder and hand it to
//! [`Ui::table`], which draws it in the current look. Cells that need the look's colors come
//! from here too.

use client::display::Sentence;
use rune::{Align, El, el, icon, row, text};

use rune_kit::TableStyle;
pub use rune_kit::{Cell, Table, TableColumn};

use super::ground::marked;
use super::{Icon, Tone, Ui, note_words};

/// The toggle button's size: compact, so a row keeps its height.
const TOGGLE_BUTTON: (f32, f32) = (24.0, 20.0);
/// How much of the toggle shows while it is disabled, as the kit's neutral button does.
const DISABLED: f32 = 0.5;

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

    /// The kit's table style, with the look's row and header heights and cell padding.
    pub(super) fn table_style(&self) -> TableStyle {
        let sp = &self.spacing;
        TableStyle { row_height: sp.row, header_height: sp.table_header, cell_pad: sp.cell_pad, ..TableStyle::from_kit(&self.k) }
    }

    /// Text as a table draws it, in `tone`: for a cell that is an element, see [`Ui::cell`].
    pub fn cell_text(&self, text_: impl Into<String>, tone: Tone, mono: bool) -> El {
        let style = self.table_style();
        let color = match tone {
            Tone::Normal => style.text,
            Tone::Muted => style.muted,
            Tone::Good | Tone::Warning | Tone::Error => self.tone_color(tone),
        };
        let text_ = text_.into();
        text(text_.clone())
            .font(if mono { style.mono } else { style.font })
            .color(color)
            .truncate()
            .shrink()
            .min_w(0.0)
            .help_when_truncated(text_)
    }

    /// The ink of a table's text, as [`cell_text`](Self::cell_text) sets it in [`Tone::Normal`].
    pub fn cell_ink(&self) -> rune::Color {
        self.table_style().text
    }

    /// The font a table's cells are in.
    pub fn cell_font(&self) -> rune::TextStyle {
        self.table_style().font
    }

    /// The fill of a selected row, for a list drawn as a table's rows are.
    pub fn selected_fill(&self) -> rune::Color {
        self.table_style().selected
    }

    /// How wide a cell holding `text_` is, padding included, as [`Ui::cell_text`] sets it.
    pub fn cell_width(&self, text_: &str) -> f32 {
        let style = self.table_style();
        rune::text::measure(text_, &[], style.font, None).0 + 2.0 * style.cell_pad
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

    /// Text in `tone` that explains itself on hover: `help`.
    pub fn text_with_help(&self, s: impl Into<String>, tone: Tone, help: impl Into<Sentence>) -> El {
        let color = if tone == Tone::Normal { self.k.c.text_base } else { self.tone_color(tone) };
        self.helped(text(s.into()).font(self.k.ty.text_small).color(color).truncate().shrink().min_w(0.0), &help.into())
    }

    /// A status that carries a warning: its text and a warning icon after it, both in the warning
    /// color, the whole thing explaining itself on hover with `why`. `key` names the icon.
    pub fn warned_text(&self, text_: impl Into<String>, why: impl Into<String>, key: impl Into<String>) -> El {
        let color = self.tone_color(Tone::Warning);
        let why = why.into();
        let icon = icon(self.icon(Icon::Warning), 14.0).color(color).key(key.into());
        row()
            .gap(self.spacing.s2)
            .center_y()
            .min_w(0.0)
            .child(text(text_.into()).font(self.k.ty.text_small).color(color).truncate().shrink().min_w(0.0))
            .child(icon)
            .help(why)
    }

    /// A row's toggle (#33): the icon for what a click does, `pausing` (❚❚) or resuming (▶), in a
    /// small rounded button: the look's neutral button fill at rest, a step stronger on hover,
    /// stronger again pressed. `off` is why it can't be pressed now (a torrent moving), when it can't:
    /// then it's the same button greyed, with that as its hover tip. The icon is muted, in full strength while `strong` (its row hovered
    /// or selected). It's a little under the row's height; the screen centres it in its cell. It's drawn
    /// through the look's icon lookup, so a style can swap it. The screen gives it its press.
    pub fn row_toggle(&self, pausing: bool, strong: bool, off: Option<&Sentence>) -> El {
        let (icon_, label) = if pausing { (Icon::PauseSolid, "Pause") } else { (Icon::ResumeSolid, "Resume") };
        let c = &self.k.c;
        let color = if strong { c.text_base } else { c.text_muted };
        let button = row()
            .key("toggle-button")
            .role("button")
            .label(label)
            .w(TOGGLE_BUTTON.0 - 2.0)
            .h(TOGGLE_BUTTON.1 - 2.0)
            .mx(self.spacing.toggle_inset)
            .my(self.spacing.toggle_inset)
            .center()
            .fill(c.bg_button_neutral)
            // Around the fill, not over it, so it takes in the row's own color (selected, hovered).
            .box_shadow(rune::Shadow { spread: 1.0, color: c.border_muted, ..Default::default() })
            .radius((self.k.radius.sm - 1.0).max(0.0))
            .child(icon(self.icon(icon_), 12.0).key("toggle-glyph").color(color));
        // On its own fill, whatever its row is.
        let button = marked(button, self.ground);
        match off {
            None => button.cursor(rune::Cursor::Pointer).hover(c.hover).press(c.pressed).help(label),
            // Greyed to half, as the kit's neutral button is while disabled: no hover or press, and the
            // hover tip says why.
            Some(why) => {
                let shown = note_words(why);
                self.heard(button.disabled(true).opacity(DISABLED).help(shown.clone()), &shown, why)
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
