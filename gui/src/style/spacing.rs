//! The room Phantom's screens and blocks leave between and around things, and the fixed heights
//! they draw at: a small scale of steps for gaps and padding, and a size named for each fixed
//! height or inset that isn't on it. A style sets them ([`Spacing::phantom`] is today's); screens
//! and blocks read these and never write a length of their own for room.
//!
//! Some sizes are also the model's, which lays out the pane before anything is drawn
//! (`model::layout`): they hold the same values, which a test pins.

/// Phantom's spacing: steps `s1` (the smallest) to `s7`, and named sizes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spacing {
    /// 2: between lines of one item.
    pub s1: f32,
    /// 4
    pub s2: f32,
    /// 6
    pub s3: f32,
    /// 8: the usual gap between controls.
    pub s4: f32,
    /// 10
    pub s5: f32,
    /// 12
    pub s6: f32,
    /// 16: a dialog's or a sheet's padding.
    pub s7: f32,

    /// The window's margin, either side of the list, the pane and the status bar.
    pub margin: f32,
    /// The room a list leaves past its left and right edges for what a style's Highlight draws
    /// there, out to the window's margin at most (Phantom Thieves' band, at the right): the torrent
    /// list and the Files list draw their rows that much wider each side, the palette and the
    /// folder browser their scrolling list ([`crate::ui::Ui::list_room`]), and the clip is that
    /// much further out. 0: the lists lay out and clip as before it. Only a style that draws its
    /// own Highlight sets it: Phantom's would fill the room.
    pub list_bleed: f32,
    /// The same room past a list on a dialog or a sheet, whose body has padding round it to draw in.
    pub dialog_bleed: f32,
    /// The band's height, which the toolbar fills.
    pub toolbar: f32,
    /// The room between the toolbar and the list, for a style whose controls and panels draw past their boxes
    /// there. The window buttons are centred in the band, without it. Phantom's have none.
    pub under_toolbar: f32,
    /// A table's row, and its header.
    pub row: f32,
    pub table_header: f32,
    /// The room either side of a table cell's content.
    pub cell_pad: f32,
    /// The room a style's Highlight steps a table's row into: empty, at the right end of its header and rows
    /// alike ([`crate::ui::Ui::table_ends`]). The column that gives way (Name, File) is that much narrower.
    /// On a dialog's list, how much less room a row's words have.
    pub row_step: f32,
    /// The status bar's notice line, a button.
    pub status_line: f32,
    /// How much wider than Phantom's dot a style's status mark is: the status bar keeps that much more room
    /// beside its words.
    pub status_mark_over: f32,
    /// The divider between the list and the pane, which the model lays the pane out with.
    pub divider: f32,
    /// The pane's header: the name's line and the path's under it.
    pub pane_name_line: f32,
    pub pane_line: f32,
    /// The pane's tab bar, Files · Info.
    pub pane_tabs: f32,
    /// What shows in place of the files before the info arrives.
    pub no_files: f32,
    /// The Info tab: a line each, and the padding around them.
    pub info_line: f32,
    pub info_pad: f32,
    /// A tab bar's gap between tabs, and between a tab's title and its mark.
    pub tabs_gap: f32,
    pub tab_mark_gap: f32,
    /// The gap under a dialog's header and between its parts.
    pub dialog_gap: f32,
    /// A palette row, its section's title row, and the room over the title.
    pub palette_row: f32,
    pub palette_section: f32,
    /// The palette row's icon, and the empty slot that stands in for one.
    pub palette_icon: f32,
    pub palette: PaletteRoom,
    /// The status bar's notice count: its height, its least width, and the room either side of its number.
    pub count_h: f32,
    pub count_min_w: f32,
    pub count_pad: f32,
    /// A menu's room over its first row and under its last.
    pub menu_pad: f32,
    /// The room past a menu's rows, each side, for what a style's Highlight draws there, over the menu's edge and
    /// past it (Phantom Thieves' band): the rows' clip is that much further out. Phantom's has none.
    pub menu_bleed: f32,
    /// A menu's separator: the room over it and under it, and how far in from the menu's sides it starts and ends.
    pub menu_rule: [f32; 2],
    /// How far that separator is turned, in radians.
    pub menu_rule_turn: f32,
    /// How far the tail of the notices' popover reaches below it, to the bar.
    pub tail: f32,
    /// The widest the words of a tooltip or a refusal get before they wrap.
    pub note: f32,
    /// A toggle button's inset from its table cell, all round.
    pub toggle_inset: f32,
    /// A dialog's dismiss button: the side of its square.
    pub dismiss: f32,
    /// What's between two of a card's rows (Settings).
    pub card_rows: CardRows,
    /// The rows under a card's head row ([`crate::ui::Ui::headed_card`]) are joined, for a style that draws them as one:
    /// they touch, with nothing between them, the head painted over them. It's how far they step in at the left and the
    /// right, and the room over the first and under the last. `None`: they lie as any card's.
    pub under_head: Option<Sides>,
    /// The room over the main window's status bar, and over Settings' first heading or row, for a style whose
    /// panels and plates draw past their boxes there. Phantom's have none.
    pub foot: f32,
    pub page_top: f32,
    /// A settings line, and a cell of a line with a control for each half.
    pub setting_row: f32,
    pub halves_cell: f32,
    /// The cell of such a line's Join or Split, at its end: as wide as the style's own small button, whose
    /// drawing stays inside the card.
    pub join_cell: f32,
    /// How far a text field's text sits in from either end of the field: the style's, as its
    /// field's frame wants. A field edited in place (Rename) starts this far left of the text it
    /// replaces, so the text stays where it was, and the one-line pane header keeps the name this
    /// far from the size at least, so the field's box reaching past the name stops at the size.
    pub field_text: f32,
    /// The room a text field's frame takes around the field's box, each side: what the style draws
    /// past it (a rim, a shadow, a copy, a shake). A screen that sets a field where something else
    /// is close (Rename, over the pane's name) keeps this clear around the box, so the frame isn't
    /// cut off and covers nothing. Phantom's is none: its box is all it draws.
    pub field_margin: Sides,
    /// The same round a button in a list that clips it (the reveal buttons beside a dialog's paths): how far what the
    /// style draws under the pointer or for the focus reaches past the button's box.
    pub button_margin: Sides,
}

/// What's between two rows of a card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CardRows {
    /// A hairline, which the kit draws.
    Hairline,
    /// So much room and no line, for a style that draws each row on a background of its own.
    Gap(f32),
}

/// How the command palette is laid out: the search row at its top, and the rows under it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaletteRoom {
    /// The search row's height, how far it reaches past the palette's box, and the room at its ends.
    pub search: f32,
    pub search_past: Sides,
    pub search_pad: Sides,
    /// Between the search icon and the field.
    pub search_gap: f32,
    /// Around the part that scrolls, and around the rows in it.
    pub list: Sides,
    pub rows: Sides,
    /// Around a heading's words in its row, and over every heading but the first.
    pub heading: Sides,
    pub heading_over: f32,
    /// The room for "No command matches". Phantom's is 0, so there it's cut away, as it always was.
    pub none: f32,
    /// What stays free under the palette in a low window.
    pub under: f32,
}

/// Room on each side of a box, in points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sides {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Spacing {
    /// Phantom's, as every screen has drawn so far.
    pub fn phantom() -> Self {
        Self {
            s1: 2.0,
            s2: 4.0,
            s3: 6.0,
            s4: 8.0,
            s5: 10.0,
            s6: 12.0,
            s7: 16.0,
            margin: 12.0,
            list_bleed: 0.0,
            dialog_bleed: 0.0,
            toolbar: 40.0,
            under_toolbar: 0.0,
            row: 28.0,
            table_header: 30.0,
            cell_pad: 10.0,
            row_step: 0.0,
            status_line: 20.0,
            status_mark_over: 0.0,
            divider: 10.0,
            pane_name_line: 22.0,
            pane_line: 18.0,
            pane_tabs: 30.0,
            no_files: 64.0,
            info_line: 26.0,
            info_pad: 12.0,
            tabs_gap: 18.0,
            tab_mark_gap: 5.0,
            dialog_gap: 14.0,
            palette_row: 28.0,
            palette_section: 24.0,
            palette_icon: 14.0,
            palette: PaletteRoom {
                search: 49.0,
                search_past: Sides::default(),
                // The last point is its rule's.
                search_pad: Sides { left: 12.0, top: 0.0, right: 12.0, bottom: 1.0 },
                search_gap: 8.0,
                list: Sides::default(),
                rows: Sides { left: 4.0, top: 4.0, right: 4.0, bottom: 4.0 },
                heading: Sides { left: 10.0, top: 6.0, right: 10.0, bottom: 0.0 },
                heading_over: 0.0,
                none: 0.0,
                under: 16.0,
            },
            count_h: 16.0,
            count_min_w: 26.0,
            count_pad: 9.0,
            menu_pad: 2.0,
            menu_bleed: 0.0,
            menu_rule: [2.0, 0.0],
            menu_rule_turn: 0.0,
            tail: 6.0,
            note: 320.0,
            toggle_inset: 1.0,
            dismiss: 20.0,
            card_rows: CardRows::Hairline,
            under_head: None,
            foot: 0.0,
            page_top: 0.0,
            setting_row: 36.0,
            halves_cell: 44.0,
            join_cell: 46.0,
            field_text: 8.0,
            field_margin: Sides::default(),
            button_margin: Sides { left: 8.0, top: 6.0, right: 8.0, bottom: 6.0 },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::layout;

    /// Every token is the length its screen or block wrote before it was a token, and a size the
    /// model lays out with is the model's.
    #[test]
    fn tokens_equal_todays_lengths() {
        let t = Spacing::phantom();
        assert_eq!([t.s1, t.s2, t.s3, t.s4, t.s5, t.s6, t.s7], [2.0, 4.0, 6.0, 8.0, 10.0, 12.0, 16.0]);
        assert_eq!((t.margin, t.toolbar, t.cell_pad, t.list_bleed, t.dialog_bleed, t.row_step), (12.0, 40.0, 10.0, 0.0, 0.0, 0.0));
        assert_eq!((t.row, t.table_header), (layout::ROW, layout::TABLE_HEADER));
        assert_eq!((t.row, t.table_header), (28.0, 30.0));
        assert_eq!((t.status_line, t.divider), (20.0, layout::DIVIDER));
        assert_eq!(t.s4 + t.s3, layout::HEADER_PAD, "the pane header's padding, over and under");
        assert_eq!((t.pane_name_line, t.pane_line, t.pane_tabs), (layout::NAME_LINE, layout::LINE, layout::TABS));
        assert_eq!((t.no_files, t.info_line, t.info_pad), (layout::NO_FILES, layout::INFO_LINE, layout::INFO_PAD));
        assert_eq!((t.tabs_gap, t.tab_mark_gap, t.dialog_gap), (18.0, 5.0, 14.0));
        assert_eq!((t.palette_row, t.palette_section), (28.0, 24.0));
        assert_eq!((t.palette_icon, t.count_h, t.count_min_w, t.count_pad, t.toggle_inset), (14.0, 16.0, 26.0, 9.0, 1.0));
        assert_eq!((t.dismiss, t.setting_row, t.halves_cell, t.join_cell, t.field_text), (20.0, 36.0, 44.0, 46.0, 8.0));
        assert_eq!((t.menu_pad, t.menu_bleed, t.menu_rule, t.menu_rule_turn), (2.0, 0.0, [2.0, 0.0], 0.0));
        assert_eq!((t.under_toolbar, t.foot, t.page_top), (0.0, 0.0, 0.0));
        assert_eq!((t.field_margin, t.card_rows, t.under_head), (Sides::default(), CardRows::Hairline, None));
        assert_eq!(t.button_margin, Sides { left: 8.0, top: 6.0, right: 8.0, bottom: 6.0 });
        let kit = rune_kit::TableStyle::from_kit(&rune_kit::Kit::neutral(false));
        assert_eq!((t.row, t.table_header, t.cell_pad), (kit.row_height, kit.header_height, kit.cell_pad), "the kit's table");
    }
}
