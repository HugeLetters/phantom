//! The toolbar: the magnet field, Add and Add file…. Resume and Pause aren't here: a row has its own
//! toggle ([`super::table`]) and the row menu its items. Remove and Delete have no button: ⌫ removes
//! the selection and ⌘⌫ deletes it, and the row menu has both.
//!
//! It sits in the band (#33), as Safari's: the link field centred in the window, Add at
//! its end and Add file… beside it; the window buttons where the OS puts them (`platform::band`:
//! the traffic lights at the left on the Mac, GNOME's at the side its layout names, none in full
//! screen), and off the Mac the main menu (☰) at the other end. The free room either side of the
//! field moves the window, and holds what a theme puts there ([`Ui::band`], a logo). The field
//! (with Add) is in the window's middle, as wide as that leaves, up to [`FIELD_MAX`], with
//! [`DRAG_MIN`] of free room either side at the least. Where its placeholder doesn't fit whole, a
//! shorter one shows. Only the band's ends swap with the buttons' side (the buttons at one, the main menu at the other):
//! the field, Add and Add file… keep their order. The layout reads nothing else of the OS.

use client::display;
use rune::{El, row};

use crate::commands::InApp;
use crate::model::{AddNote, Phantom, add_torrent_file, link_problem, submit_url};
use crate::platform::band::{Ends, Side};
use crate::ui::{BandSide, Ui};

/// The widest the link field gets; the narrowest, before the band's free room gives way.
pub const FIELD_MAX: f32 = 460.0;
const FIELD_LEAST: f32 = 80.0;
/// The least free room either side of the field, to drag the window by.
pub const DRAG_MIN: f32 = 12.0;

/// The field's placeholder, the longest that fits whole.
pub const PLACEHOLDERS: [&str; 3] =
    ["Paste a magnet link, .torrent URL or info hash", "Magnet link, .torrent URL or info hash", "Magnet link or info hash"];

/// The band's room, as last laid out: the window's width, what the OS puts in it (`ends`), and how
/// wide Add, Add file… and the main menu's button are; the room kept at the window's edges (past the
/// window buttons where they are), and the gap between its controls, as the look spaces them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    pub width: f32,
    pub ends: Ends,
    pub add: f32,
    pub add_file: f32,
    pub menu: f32,
    pub edge: f32,
    pub gap: f32,
}

impl Band {
    /// The room kept at `side`'s end of the band before its first control: past the window
    /// buttons there, or the window's edge.
    fn end(self, side: Side) -> f32 {
        let buttons = self.ends.buttons;
        if buttons.side == side && buttons.width > 0.0 { buttons.width + self.edge } else { self.edge }
    }

    /// What the main menu's button takes at `side`'s end, with its gap: the end away from the
    /// window buttons.
    fn menu_at(self, side: Side) -> f32 {
        if self.ends.menu && self.ends.buttons.side.other() == side { self.menu + self.gap } else { 0.0 }
    }

    /// Where the free room left of the field starts, and where the right one ends, from the
    /// window's edges.
    fn lead(self) -> f32 {
        self.end(Side::Left) + self.menu_at(Side::Left)
    }

    fn trail(self) -> f32 {
        self.end(Side::Right) + self.menu_at(Side::Right)
    }

    /// What the band holds besides the field and its free room: the ends, Add, Add file… and the
    /// gaps between.
    fn fixed(self) -> f32 {
        self.lead() + self.add + self.add_file + self.trail() + 4.0 * self.gap
    }

    /// The field's width: as wide as keeping it (with Add at its end) in the window's middle
    /// leaves, up to [`FIELD_MAX`]. The field stays in the middle at any width: where its room is
    /// short, its placeholder is cut with "…" (a hint, not a name, and no tooltip says the rest).
    pub fn field(self) -> f32 {
        let left = self.lead() + self.gap + DRAG_MIN;
        let right = 2.0 * self.gap + self.add_file + DRAG_MIN + self.trail();
        let centred = self.width - 2.0 * left.max(right) - self.gap - self.add;
        let room = self.width - self.fixed() - 2.0 * DRAG_MIN;
        centred.min(room).clamp(FIELD_LEAST, FIELD_MAX)
    }

    /// The free room left and right of the field, each [`DRAG_MIN`] at least: as much on the left as
    /// keeps the field and Add in the window's middle, the rest on the right.
    fn free(self) -> (f32, f32) {
        let free = (self.width - self.fixed() - self.field()).max(2.0 * DRAG_MIN);
        let middle = self.width / 2.0 - (self.field() + self.gap + self.add) / 2.0 - self.lead() - self.gap;
        let left = middle.clamp(DRAG_MIN, free - DRAG_MIN);
        (left, free - left)
    }
}

/// DEMO: the other toolbars, with window buttons drawn as stand-ins (a headless run has none).
fn demo_toolbar(ui: &Ui, band: Band, menu: Option<El>, demo: &str, field: El, add: El, add_file: El) -> El {
    use rune::el;
    let os = std::env::var("PHANTOM_BAND_OS").unwrap_or_default();
    let h = ui.spacing().toolbar;
    let lights = demo_lights(ui, band);
    let menu_left = if os == "mac" { None } else { menu };
    let pl = band.end(Side::Left);
    let pr = band.end(Side::Right);
    let field = match demo {
        "cap" => row().w(FIELD_MAX).child(field.grow(1.0).min_w(0.0)),
        _ => row().grow(1.0).min_w(0.0).child(field.grow(1.0).min_w(0.0)),
    };
    let mut line = row().key("toolbar").w_full().h(h).pl(pl).pr(pr).gap(band.gap).center_y().window_drag().children(menu_left);
    if demo == "row" {
        line = line.child(el().grow(1.0));
        let under = row()
            .key("toolbar-row")
            .w_full()
            .h(44.0)
            .px(ui.spacing().margin)
            .gap(band.gap)
            .center_y()
            .child(row().grow(1.0).min_w(0.0).child(field.grow(1.0).min_w(0.0)))
            .child(add)
            .child(add_file);
        let mut band_row = line;
        for l in lights {
            band_row = band_row.child(l);
        }
        return rune::col().key("toolbar-col").w_full().child(band_row).child(under);
    }
    line = line.child(field).child(add).child(add_file);
    if demo == "cap" {
        line = line.child(el().grow(1.0));
    }
    for l in lights {
        line = line.child(l);
    }
    line
}

/// DEMO: the window buttons as stand-ins: the Mac's lights at the left, GNOME's three at the right.
fn demo_lights(ui: &Ui, band: Band) -> Vec<El> {
    use rune::el;
    let os = std::env::var("PHANTOM_BAND_OS").unwrap_or_default();
    let h = ui.spacing().toolbar;
    let dot = |x: f32, color: u32| {
        let c = rune::color::hex(&format!("#{color:06x}")).expect("a color");
        el().absolute(x, (h - 14.0) / 2.0).size(14.0, 14.0).radius(7.0).border(1.5, c)
    };
    if os == "mac" {
        vec![dot(7.0, 0xff5f57), dot(27.0, 0xfebc2e), dot(47.0, 0x28c840)]
    } else {
        let w = band.width;
        vec![dot(w - 28.0, 0xff5f57), dot(w - 62.0, 0xfebc2e), dot(w - 96.0, 0x28c840)]
    }
}

/// The toolbar, in the band; `menu` is the main menu's button with its menu, where the
/// band has one.
pub fn toolbar(s: &Phantom, ui: &Ui, band: Band, menu: Option<El>, overlays: &mut Vec<El>) -> El {
    // With no service to add to, all three are off (the list says why).
    let away = !super::unavailable::connected(s);
    let add = ui
        .button("add", "Add")
        .primary()
        .disabled(away || link_problem(&s.magnet.text).is_some())
        .on_press(|s: &mut Phantom| submit_url(&mut *s.service, &s.magnet, &mut s.add_note, &mut s.screen.refocus_link, true))
        .on_press_disabled(|s: &mut Phantom| {
            s.add_note = link_problem(&s.magnet.text).map(|p| AddNote::about(&s.magnet, client::display::torrents::link_problem(p)));
        })
        .build();
    // The message about the text in the field, until the text changes.
    let note = s.add_note.as_ref().filter(|n| n.text == s.magnet.text);
    let close = |s: &mut Phantom| s.add_note = None;
    let add = ui.note("add-note", add, note.map_or("", |n| &n.message), note.is_some(), close, overlays);
    // Where the focus a click on Add leaves is looked for once its add lands (`refocus_link`).
    let add = row().key("add-focus").children([add]);
    let add_file = ui
        .button(InApp::AddFile.spec().id, InApp::AddFile.spec().name)
        .disabled(away)
        .on_press_tx(add_torrent_file)
        .build()
        .help(display::app::add_file_help(&crate::shortcuts::hint(InApp::AddFile)));
    let placeholder =
        PLACEHOLDERS.into_iter().find(|p| ui.placeholder_fits(p, band.field())).unwrap_or(PLACEHOLDERS[PLACEHOLDERS.len() - 1]);
    let field = ui
        .text_field("magnet-field", &s.magnet, "Magnet link")
        .placeholder(placeholder)
        .on_edit(|s: &mut Phantom| &mut s.magnet)
        .on_submit(|s: &mut Phantom, _| submit_url(&mut *s.service, &s.magnet, &mut s.add_note, &mut s.screen.refocus_link, false))
        .build();
    // DEMO (not for merging): PHANTOM_BAND_DEMO = full | cap | row, PHANTOM_BAND_OS = mac | linux.
    let demo = std::env::var("PHANTOM_BAND_DEMO").unwrap_or_default();
    if !demo.is_empty() && demo != "now" {
        return demo_toolbar(ui, band, menu, &demo, field, add, add_file);
    }
    let field = row().w(band.field()).child(field.grow(1.0).min_w(0.0));
    let field = if away { field.inert().opacity(0.5) } else { field };
    let field = row().key("band-field").gap(band.gap).center_y().child(field).child(add).child(add_file);
    // Each side's free room is what keeps the field in the window's middle.
    let free = |key: &'static str, side: BandSide, width: f32| {
        row().key(key).w(width).min_w(DRAG_MIN).h_full().center().window_drag().child(ui.band(side))
    };
    let (left, right) = band.free();
    // The main menu at the end away from the window buttons.
    let menu_side = band.ends.buttons.side.other();
    let (menu_left, menu_right) = match menu_side {
        Side::Left => (menu, None),
        Side::Right => (None, menu),
    };
    let lights = if demo == "now" { demo_lights(ui, band) } else { Vec::new() };
    row()
        .key("toolbar")
        .w_full()
        .h(ui.spacing().toolbar)
        .pl(band.end(Side::Left))
        .pr(band.end(Side::Right))
        .gap(band.gap)
        .center_y()
        .window_drag()
        .children(menu_left)
        .child(free("band-left", BandSide::Left, left))
        .child(field)
        // The right side takes what rounding leaves, so it ends where the band's end begins.
        .child(free("band-right", BandSide::Right, right).grow(1.0))
        .children(menu_right)
        .children(lights)
}
