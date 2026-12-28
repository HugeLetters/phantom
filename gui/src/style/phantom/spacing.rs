//! The room Phantom leaves between and around things, and its fixed heights ([`Spacing`]).
//!
//! Some are also the model's, which lays out the pane before anything is drawn (`model::layout`): they hold the
//! same values, which a test pins.

use kit::style::spacing::PaletteRoom;
use kit::style::{CardRows, Sides, Spacing};

/// Phantom's, as every screen has drawn so far.
pub fn spacing() -> Spacing {
    Spacing {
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
        picker_apart: 8.0,
        tail: 6.0,
        note: 320.0,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::layout;

    /// Every token is the length its screen or block wrote before it was a token, and a size the
    /// model lays out with is the model's.
    #[test]
    fn tokens_equal_todays_lengths() {
        let t = spacing();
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
        assert_eq!((t.palette_icon, t.count_h, t.count_min_w, t.count_pad), (14.0, 16.0, 26.0, 9.0));
        assert_eq!((t.dismiss, t.setting_row, t.halves_cell, t.join_cell, t.field_text), (20.0, 36.0, 44.0, 46.0, 8.0));
        assert_eq!((t.menu_pad, t.menu_bleed, t.menu_rule), (2.0, 0.0, [2.0, 0.0]));
        assert_eq!((t.under_toolbar, t.foot, t.page_top), (0.0, 0.0, 0.0));
        assert_eq!((t.field_margin, t.card_rows, t.under_head), (Sides::default(), CardRows::Hairline, None));
        assert_eq!(t.button_margin, Sides { left: 8.0, top: 6.0, right: 8.0, bottom: 6.0 });
        let kit = rune_kit::TableStyle::from_kit(&rune_kit::Kit::neutral(false));
        assert_eq!((t.row, t.table_header, t.cell_pad), (kit.row_height, kit.header_height, kit.cell_pad), "the kit's table");
    }
}
