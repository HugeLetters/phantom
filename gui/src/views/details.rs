//! The details pane, under the list while exactly one torrent is selected, as tall as its content
//! (#33: [`layout::pane`]). Its header is two lines, each with a left and a right side:
//!
//! ```text
//! Tears of Steel (2012)                                  3.3 GiB · 4.1 GiB Off
//! ~/Downloads/Tears of Steel (2012)                                The disk is full
//! ```
//!
//! The name, shortened in the middle as Finder does where it's too long (whole on hover, with the
//! original name after a Rename, #331; Rename… turns it into a field, in place, as wide), and on its right the Size and how much is Off when some
//! files are. Under it, where it is, always, shortened in the middle as well (whole on hover), and
//! on its right the problem it has, short and in the error color, when it has one. Where the
//! window is short the header is one line (name · size · where), the problem on its hover, with the
//! tabs at its right; whole, they're a row under it. The two tabs: Files, its files with their progress (or Missing) and priority (High, Normal, Low or Off), which a click turns off or, once Off, on
//! (a placed file's original path on its hover, and Rename… a field in its row, #358);
//! and Info, what it uploaded, its ratio, the seeding limit it stopped at, its info hash and magnet
//! link (with Copy) and, when renamed, its original name. Everything else that can be done to it is
//! in its row's menu.
//!
//! [`layout::pane`]: crate::model::layout::pane

use std::borrow::Cow;
use std::path::PathBuf;

use super::ListFocus;
use client::display;
use proto::{Action, File, Priority, Status, TorrentInfo};
use rune::{Align, El, PointerHandler, ScrollSpec, Tx, col, el, row};

use crate::commands::OnTorrents;
use crate::model::layout::{Header, HeaderRoom, PaneContent, PaneTab};
use crate::model::{Phantom, copy_magnet, cycle_priority, placing, renaming, reveal_target, size_label, sort_files};
use crate::shortcuts;
use crate::ui::{Bar, Cut, Ground, PanelPlace, Place, ProgressData, Role, Tab, Table, TableColumn, TabsPlace, Text, Tone, Ui};

/// How the pane is drawn: its header's shape and its width, for fitting the header's sides.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub header: Header,
    pub width: f32,
}

/// What the pane holds under its header and tabs, for its height: `files` its files as last
/// fetched (one until they arrive), none before its info; and the Info tab's lines.
pub fn content(t: &TorrentInfo, files: Option<usize>) -> PaneContent {
    PaneContent { files, info: info_lines(t).len() }
}

/// The Info tab's lines: what each is, its text, and its key. What it uploaded and its ratio
/// come once its info has arrived; the seeding limit only when it stopped at one.
fn info_lines(t: &TorrentInfo) -> Vec<(&'static str, String, &'static str)> {
    let labels = display::app::info_labels();
    let mut lines = Vec::new();
    if let Some(c) = t.content {
        lines.push((labels.uploaded, display::bytes(t.uploaded_bytes), "info-uploaded"));
        lines.extend(display::app::uploaded_ratio(t.uploaded_bytes, c.size_bytes).map(|ratio| (labels.ratio, ratio, "info-ratio")));
    }
    lines.extend(display::app::seeding_limit(&t.status).map(|limit| (labels.limit, limit, "info-limit")));
    lines.push((labels.hash, t.info_hash.clone(), "info-hash"));
    lines.push((labels.magnet, client::magnet_link(t), "info-magnet"));
    lines.extend(t.original_name.iter().map(|name| (labels.original, name.clone(), "info-original")));
    lines
}

/// The problem it has, short, with its longer wording if there's one.
fn reason(s: &Phantom, t: &TorrentInfo) -> Option<(String, Option<display::Sentence>)> {
    let files = s.pane.details.as_ref().filter(|d| d.id == t.id).map_or(&[][..], |d| &d.files[..]);
    let count = |marked: fn(&proto::File) -> bool| files.iter().filter(|f| marked(f)).count();
    display::app::pane_reason(&t.status, count(|f| f.missing), count(|f| f.mismatched))
}

/// The name and the path stop at this share of the header's width, however wide it is: shortened
/// in the middle to it, whole on hover.
const NAME_CAP: f32 = 0.6;

/// The share of the header's width the reason may take on the right.
const REASON_CAP: f32 = 0.6;

pub fn details_pane(s: &Phantom, ui: &Ui, t: &TorrentInfo, shape: Shape) -> El {
    // Where the look leaves room past a list's edges, the Files list reaches into it past the
    // pane's (`file_table`), and the pane clips nothing.
    let files = shape.header != Header::Collapsed && s.prefs.tab() == PaneTab::Files && s.pane.details.is_some() && t.content.is_some();
    ui.panel("details", PanelPlace::Details, files && ui.spacing().list_bleed > 0.0, |ui| pane(s, ui, t, shape))
}

/// What the pane holds.
fn pane(s: &Phantom, ui: &Ui, t: &TorrentInfo, shape: Shape) -> El {
    // The header offers Rename…, as its name is where the field opens (ADR 0013).
    s.mounted.offer([OnTorrents::Rename]);
    let fetching = t.content.is_none();
    let name = t.display_name();
    let location = match reveal_target(t) {
        Some(path) => Location::Path(path.to_owned()),
        None if fetching => Location::Words("Not on disk until its info arrives"),
        None => Location::Words(""),
    };
    let reason = reason(s, t);
    // The header's text runs from the pane's inset (its side padding) to its edge, further in where
    // the style's field frame needs it for Rename.
    let reach = reach(ui);
    let room = shape.width - 2.0 * ui.spacing().s5 - reach.lead;

    // The name, shortened in the middle to what the right side leaves; its hover is the whole of
    // it where it was cut, and after a Rename the original name under it, with no label (#331). rune's tooltip is one plain
    // text, so it isn't muted. A renamed name shown whole says nothing the heading doesn't: its hover is the original alone.
    let name_hover = |cut: bool| {
        let mut lines = Vec::new();
        if cut {
            lines.push(name.to_owned());
        }
        lines.extend(t.original_name.as_deref().map(str::to_owned));
        (!lines.is_empty()).then(|| lines.join("\n"))
    };
    // `tight`: the size follows the name at once (the one-line header), so a field's box stops short of it.
    let heading = |room: f32, tight: bool| {
        let text = ui.text(Role::Name, name).large().cut(Cut::Middle).room(room);
        if s.rename.editing(t.id) {
            // What the closed name takes, which the room under the field keeps.
            let closed = text.width();
            let text = text.plain();
            let reach = if tight { (text.width() + ui.spacing().field_text + CARET).min(room) } else { room };
            return rename_field(s, ui, text, closed, reach);
        }
        let hover = name_hover(text.is_cut());
        let heading = text.build().key("details-name").min_w(0.0).shrink();
        match hover {
            Some(hover) => heading.help(hover),
            None => heading,
        }
    };
    // A path is a value, shown as `Ui::path` shows one, no icon: it isn't a setting. Words in its place are a label.
    let where_ = |room: f32| match &location {
        Location::Path(path) => ui.path("details-location", path, Some(room), false).max_w(room),
        Location::Words(words) => ui.text(Role::Detail, words).cut(Cut::End).build().key("details-location").min_w(0.0).shrink(),
    };
    let tab = s.prefs.tab();
    // The pane's tabs, after `lead`: what's before them in the bar (the one-line header), which
    // holds it alone while the pane is collapsed (no tabs).
    let tab_bar = |key: &str, lead: Option<El>, tabs: bool| {
        let tabs = PaneTab::ALL
            .into_iter()
            .filter(|_| tabs)
            .map(|each| Tab { key: format!("tab-{}", each.id()), label: each.title().to_owned() })
            .collect();
        let selected = PaneTab::ALL.into_iter().position(|each| each == tab).unwrap_or(0);
        ui.tab_bar(key, "Details", TabsPlace::Pane, tabs, selected, lead, |s: &mut Phantom, i| s.prefs.set_tab(PaneTab::ALL[i]))
    };
    // Another torrent's name is a new title, not this one resizing: the sides land at once
    // instead of sliding over a longer name.
    let header = match shape.header {
        Header::Whole => {
            // The name's line: the size (and Off) whole, the name in what it leaves.
            let (side, side_width) = size_and_off(ui, t);
            let gap = || el().grow(1.0).min_w(ui.spacing().s7);
            let first = row()
                .w_full()
                .h(ui.spacing().pane_name_line)
                .center_y()
                .child(heading((room - side_width - ui.spacing().s7).min(room * NAME_CAP), false))
                .child(gap())
                .child(side);
            // The path's line: the problem whole, the path shortened to what it leaves.
            let reason = reason.map(|(line, more)| {
                let text = ui.text(Role::Detail, &line).tone(Tone::Error).cut(Cut::End);
                let width = text.width().min(room * REASON_CAP);
                let text = text.build().key("details-reason").min_w(0.0).max_w(width + 1.0);
                (
                    width,
                    match more {
                        Some(more) => ui.helped(text, &more),
                        None => text,
                    },
                )
            });
            let path_room = room - ui.spacing().s7 - reason.as_ref().map_or(0.0, |(w, _)| *w);
            let second = row()
                .w_full()
                .h(ui.spacing().pane_line)
                .center_y()
                .child(where_(path_room.min(room * NAME_CAP)))
                .child(gap())
                .children(reason.map(|(_, r)| r));
            let under = (reach.under > 0.0).then(|| el().h(reach.under));
            let header = col().key("details-header").instant_changes().w_full();
            let header =
                if reach.lead > 0.0 { header.pl(ui.spacing().s5 + reach.lead).pr(ui.spacing().s5) } else { header.px(ui.spacing().s5) };
            header.pt(ui.spacing().s4 + reach.over).pb(ui.spacing().s3).child(first).children(under).child(second)
        }
        // One line: name · size · where, the tabs at its right; the problem it has on hover.
        Header::OneLine | Header::Collapsed => {
            let collapsed = shape.header == Header::Collapsed;
            // About as wide as the tabs' labels, which are the tab bar's own.
            let label = |title: &str| ui.text(Role::Detail, title).width();
            let tabs_room = if collapsed { 0.0 } else { label("Files") + label("Info") + 3.0 * ui.spacing().tabs_gap };
            let room = room - tabs_room;
            let name_room = (room * 0.45).max(120.0);
            let (size, size_width) = size_and_off(ui, t);
            let dot = ui.text(Role::Detail, "·");
            // The rename field's box reaches the field's text inset past the name, and its
            // frame the style's margin past that: the size starts no nearer.
            let further = ui.spacing().field_text + ui.spacing().field_margin.right - ui.spacing().s4;
            // What the name (cut to its room), the size, the dot and the gaps leave the path. Phantom's own path
            // takes all the name's cap leaves, and Rune cuts it again where that's too much.
            let path_room = if reach.lead > 0.0 {
                let name = ui.text(Role::Name, name).large().cut(Cut::Middle).room(name_room).width();
                let beside = name + further.max(0.0) + size_width + dot.width() + 3.0 * ui.spacing().s4;
                (room - beside).min(room - name_room)
            } else {
                room - name_room
            };
            let dot = dot.build();
            let name = heading(name_room, true);
            let name = if further > 0.0 { name.mr(further) } else { name };
            let line = row()
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .gap(ui.spacing().s4)
                .center_y()
                .child(name)
                .child(size)
                .child(row().gap(ui.spacing().s4).min_w(0.0).shrink().grow(1.0).child(dot).child(where_(path_room)));
            let line = if reach.lead > 0.0 { line.ml(reach.lead) } else { line };
            let line = match reason {
                Some((line_, _)) if !collapsed => line.help(line_),
                _ => line,
            };
            tab_bar("details-header", Some(line), !collapsed).key("details-header").instant_changes().w_full().h(ui
                .spacing()
                .pane_name_line
                + ui.spacing().s4
                + ui.spacing().s3
                + header_room(ui).one_line)
        }
    };

    // Collapsed: only the header, which a click opens.
    if shape.header == Header::Collapsed {
        return header
            .role("button")
            .cursor(rune::Cursor::Pointer)
            .help(display::app::show_details())
            .on_press(|s: &mut Phantom| s.screen.pane_opened.set(true));
    }

    let tabs = tab_bar("pane-tabs", None, true).w_full().h(ui.spacing().pane_tabs);
    let tabs = (shape.header == Header::Whole).then_some(tabs);
    let body = match tab {
        PaneTab::Files if fetching => {
            // The header's line already says why: not on disk until its info arrives.
            ui.empty_state("No files yet", "").key("no-files").h(ui.spacing().no_files)
        }
        PaneTab::Files if s.pane.details.is_some() => file_table(s, ui, t.actions.does(Action::SetPriority)),
        PaneTab::Files => el().grow(1.0),
        PaneTab::Info => info(ui, t),
    };
    col().w_full().h_full().child(header).children(tabs).child(body.grow(1.0).min_h(0.0))
}

/// How large the torrent is, and how much of it is off where some is, that half as what's off ([`Ui::off`]);
/// and how wide that is.
fn size_and_off(ui: &Ui, t: &TorrentInfo) -> (El, f32) {
    let all = size_label(t);
    let whole = ui.text(Role::Value, &all).quiet();
    let width = whole.width();
    let greyed = ui.off(true);
    let side = match all.split_once(" · ") {
        // Apart only in a look that draws what's off its own way.
        Some((size, off)) if greyed.text(Role::Value, off).quiet().ink() != whole.ink() => {
            let off = format!("· {off}");
            let (size, off) = (ui.text(Role::Value, size).quiet(), greyed.text(Role::Value, &off).quiet());
            // The space between them in one text.
            let space = width - size.width() - off.width();
            let halves = [size, off].map(|half| half.build().a11y_hidden());
            row().w(width).items_baseline().gap(space).children(halves).label(all.clone())
        }
        _ => whole.build(),
    };
    (side.key("details-side"), width)
}

/// The rename field (#331), in place of the header's name, with a box of its own. The name's place
/// stays as the title takes it (`title`, undrawn) and the box is drawn over it, out of the layout, reaching
/// the style's `field_text` left (where its field's text starts) and [`BOX_OUT`] above and below the text, so the text stays where it was and
/// opening or closing the field moves nothing. The box ends at `room`: as wide as the name may be
/// (the 60 % cap), or short of the size in the one-line header; a long name scrolls inside it. Its
/// tooltip, while the name typed is refused, is drawn by the window under the element keyed
/// [`RENAME_FIELD`].
fn rename_field(s: &Phantom, ui: &Ui, title: Text, closed: f32, room: f32) -> El {
    let height = ui.spacing().pane_name_line + 2.0 * BOX_OUT;
    let field = ui
        .text_field("rename-field", &s.rename.field, "Name")
        .text_style(title.font())
        .refused(s.rename.note().is_some())
        .height(height)
        .on_edit(|s: &mut Phantom| &mut s.rename.field)
        .on_submit(|s: &mut Phantom, _| renaming::submit(s))
        .on_key(|s: &mut Phantom, ev: &rune::KeyEvent, _: &mut Tx| match ev.key {
            rune::Key::Escape => {
                renaming::close(s);
                true
            }
            _ => false,
        })
        .build()
        .grow(1.0)
        .min_w(0.0);
    let inset = ui.spacing().field_text;
    let boxed = row().key(RENAME_FIELD).absolute(-inset, -BOX_OUT).w(room + inset).h(height).child(field);
    row()
        .key(RENAME_ROOM)
        .h(ui.spacing().pane_name_line)
        .center_y()
        .min_w(0.0)
        .shrink()
        .child({
            // A style may set the closed name in wider letters than it's typed in: nothing beside it moves.
            let wider = (closed - title.width()).abs() > 0.5;
            let under = title.build().min_w(0.0).shrink().opacity(0.0);
            if wider { under.w(closed) } else { under }
        })
        .child(boxed)
        .child(ui.focus_goes_nowhere())
}

/// The room the pane's header leaves around its name for Rename's field: the box reaches
/// `field_text` left of the name and [`BOX_OUT`] over and under its line, and the style's frame
/// its `field_margin` past the box. Phantom's needs nothing past the header's own padding.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Reach {
    /// More left of the name than the pane's inset.
    lead: f32,
    /// More over the name's line than the header's top padding (a whole header).
    over: f32,
    /// Between the name's line and the path's (a whole header): the box's reach under the line
    /// and the frame's margin under the box. A box that draws nothing past itself (Phantom's)
    /// reaches into the path line's empty room over its text, as it always has.
    under: f32,
}

fn reach(ui: &Ui) -> Reach {
    let sp = ui.spacing();
    let m = sp.field_margin;
    Reach {
        lead: (sp.field_text + m.left - sp.s5).max(0.0),
        over: (BOX_OUT + m.top - sp.s4).max(0.0),
        under: if m.bottom > 0.0 { BOX_OUT + m.bottom } else { 0.0 },
    }
}

/// What the style's field adds to the pane's header ([`HeaderRoom`]), for the model to lay out
/// the pane with: a whole header's room over and under the name's line, and, in a one-line
/// header, whose name's line sits in its middle, twice the more the box and its frame reach past
/// that line's half of the padding on either side.
pub fn header_room(ui: &Ui) -> HeaderRoom {
    let sp = ui.spacing();
    let r = reach(ui);
    let half = (sp.s4 + sp.s3) / 2.0;
    let m = sp.field_margin;
    let past = (BOX_OUT + m.top - half).max(BOX_OUT + m.bottom - half).max(0.0);
    HeaderRoom { whole: r.over + r.under, one_line: 2.0 * past }
}

/// The key of the title's place while the rename field is drawn over it.
pub const RENAME_ROOM: &str = "details-name-room";

/// The room the caret at the end of the name takes in a box as wide as the name: with less, the text scrolls.
const CARET: f32 = 2.0;

/// How far the rename field's box reaches above and below the line the name takes.
const BOX_OUT: f32 = 2.0;

/// The key of the rename field's place in the header, which its tooltip hangs under.
pub const RENAME_FIELD: &str = "rename-over";

/// The Info tab: a line for each of [`info_lines`], what it is on the left, its text after, cut
/// with all of it on hover, scrolling where the pane is short; the magnet link's with a Copy
/// button, which tells the bar as the row menu's Copy magnet link does.
fn info(ui: &Ui, t: &TorrentInfo) -> El {
    let lines = info_lines(t).into_iter().map(|(label, text, key)| {
        let value = match key {
            "info-uploaded" | "info-ratio" => ui.text(Role::Value, &text).quiet(),
            _ => ui.text(Role::Detail, &text),
        };
        let value = value.cut(Cut::End).build().key(key).min_w(0.0).shrink().help(text);
        let label = ui.text(Role::Detail, label).build().w(INFO_LABEL);
        let line = row().w_full().h(ui.spacing().info_line).gap(ui.spacing().s6).center_y().child(label).child(value);
        if key == "info-magnet" {
            line.child(el().grow(1.0)).child(ui.button("copy-magnet", display::app::copy()).tab_stop().on_press_tx(copy_magnet).build())
        } else {
            line
        }
    });
    // Scrolls where the pane is too short for all of it.
    col()
        .key("info")
        .w_full()
        .scroll(ScrollSpec { stick_bottom: false })
        .child(col().w_full().px(ui.spacing().s5).py(ui.spacing().info_pad).children(lines))
}

/// The width of the Info tab's labels, so the texts line up.
const INFO_LABEL: f32 = 96.0;

/// The status of the torrent the pane shows: its files' bars say it while it's halted.
fn pane_status(s: &Phantom) -> &Status {
    let id = s.pane.details.as_ref().map(|d| d.id);
    s.torrents.iter().find(|t| Some(t.id) == id).map_or(&Status::Unchecked, |t| &t.status)
}

/// The files; with `settable`, a click on a file's priority turns it Off, or Normal once it's Off (High
/// and Low are set from the menus, #10): for the selected files if it's one of them, else for it alone.
/// A file's bar: under Files don't match and Missing files only the files at fault are red, and they
/// say so in their own cell, so the others show an empty bar, as Unchecked does.
fn file_bar(bar: Bar) -> Bar {
    match bar {
        Bar::Halted(proto::Halted::FilesDontMatch | proto::Halted::MissingFiles) => Bar::Halted(proto::Halted::Unchecked),
        bar => bar,
    }
}

fn file_table(s: &Phantom, ui: &Ui, settable: bool) -> El {
    // The Files list offers the file commands, for its selection.
    s.mounted.offer(crate::commands::OnFiles::ALL);
    let cui = ui.clone();
    let rui = ui.clone();
    // The room past the list's edges, where the look's style draws past them: an empty column
    // each side, outside the pane, as the torrent list has.
    let bleed = ui.table_room();
    let room = |id: &str| TableColumn::new(id, "").width(bleed).min(bleed).max(bleed).resizable(false);
    let table = Table::new(
        |s: &Phantom| &s.pane.files,
        |s: &mut Phantom| &mut s.pane.files,
        |s: &Phantom| s.pane.details.as_ref().map_or(0, |d| d.files.len()),
        |s: &Phantom, i| Cow::Owned(files(s)[i].index.to_string()),
    )
    .name("Files");
    let column = |column: TableColumn, own: f32| {
        let width = ui.column_width(&column, own);
        column.width(width).sortable()
    };
    let mut columns = vec![
        TableColumn::new("path", "File").flex(3.0).min(160.0).sortable(),
        column(TableColumn::new("progress", "Progress"), 150.0).min(110.0).max(260.0),
        column(TableColumn::new("size", "Size").align(Align::End), 84.0).min(70.0),
        column(TableColumn::new("priority", "Priority"), 72.0).min(60.0),
    ];
    if bleed > 0.0 {
        columns.insert(0, room(ROOM_LEFT));
        columns.push(room(ROOM_RIGHT));
    }
    let table = table
        .cell(move |s: &Phantom, i, column| {
            let f = &files(s)[i];
            let index = f.index;
            // What the row sits on.
            let plain = &cui;
            let on = plain.on(if s.pane.files.is_selected(&index.to_string()) { Ground::Chosen } else { plain.ground() });
            let cui = on.off(f.priority == Priority::Off);
            match column {
                ROOM_LEFT | ROOM_RIGHT => plain.cell(el(), Align::Start),
                "path" if s.placing.rename.as_ref().is_some_and(|r| r.index == index && Some(r.id) == pane_id(s)) => {
                    cui.cell(file_rename_field(s, &cui), Align::Start)
                }
                "path" => {
                    // As `Ui::path` shows a path, in the list's own font: cut to the column (as laid out
                    // last), the whole path on disk on hover, and a placed
                    // file's original path under it (#358, Q8).
                    let path = cui.path_of("file-path", &f.path).in_cell().whole(on_disk_at(s, f));
                    let path = match s.pane.files.laid_out_width("path") {
                        Some(column) => path.room(cui.cell_room(column)),
                        None => path,
                    };
                    let path = match &f.original {
                        Some(original) => path.note(display::moving::original_path(&original.to_string_lossy())),
                        None => path,
                    };
                    cui.cell(path.build(), Align::Start)
                }
                // Just "Too big", which the column holds; the whole reason on hover.
                "progress" if f.too_big.is_some() => {
                    let why = display::app::too_big(f.too_big.unwrap_or_default());
                    cui.cell(cui.text(Role::Status, "Too big").tone(Tone::Error).in_cell().help(why), Align::Start)
                }
                "progress" if f.missing => cui.cell(cui.text(Role::Status, "Missing").tone(Tone::Error).in_cell(), Align::Start),
                "progress" if f.mismatched => {
                    cui.cell(cui.text(Role::Status, display::app::doesnt_match()).tone(Tone::Error).in_cell(), Align::Start)
                }
                // A halted torrent's files show no number, as it does (ADR 0015, rule 3).
                // Beside the files at fault (Files don't match, Missing files), the others show it as
                // Unchecked does: an empty bar, so only "Doesn't match" and "Missing" are red.
                "progress" => {
                    let status = pane_status(s);
                    // Its torrent in the key: the same row of another torrent's files is no change of status.
                    let key = format!("file\u{0}{}\u{0}{index}", pane_id(s).unwrap_or_default());
                    let bar = file_bar(Bar::of(f.progress(), status));
                    cui.cell(cui.progress_bar(&ProgressData { key: &key, status, bar }), Align::Start)
                }
                "size" => cui.cell(cui.text(Role::Value, &display::bytes(f.size_bytes)).column().in_cell(), Align::End),
                _ => {
                    let tone = if f.priority == Priority::Off { Tone::Muted } else { Tone::Normal };
                    let label = cui.text(Role::Value, client::display::priority(f.priority)).tone(tone).in_cell();
                    cui.press_cell(label, settable.then_some(move |s: &mut Phantom| cycle_priority(&mut *s.service, &s.pane, index)))
                }
            }
        })
        // The row as the look's style draws a Highlight round its cells (ADR 0016). A right-click
        // anywhere in it, its padding too, opens the file menu.
        .row(move |s: &Phantom, i, cells| {
            let index = files(s)[i].index;
            let key = index.to_string();
            let menu = PointerHandler::new(move |s: &mut Phantom, press: rune::PointerEvent, tx: &mut Tx| {
                super::file_menu::open(s, index, press.window(), tx)
            });
            rui.highlight(format!("file\u{0}{key}"), crate::ui::Shape::Row, Place::List)
                .index(i)
                .bleed(rui.table_room())
                .room(rui.spacing().list_bleed)
                .several(true)
                .selected(s.pane.files.is_selected(&key))
                .cursor(s.screen.files_focus.marks(s.pane.files.cursor(), &key, i, files(s).iter().map(|f| f.index.to_string())))
                .on_menu(menu)
                .build(|_| cells.position_in_set(i + 1, files(s).len()))
        })
        .on_sort(|s: &mut Phantom, column, dir, _| {
            if let Some(details) = &mut s.pane.details {
                sort_files(details, column, dir);
            }
        })
        // Double-click, or Return: Open, as in the torrent list.
        .on_open(|s: &mut Phantom, _, _| crate::model::opening::open_file(s));
    let table = ui.table(s, &s.pane.files, table, columns).chain_on_focus_change(|s: &mut Phantom, on, tx: &mut Tx| {
        s.screen.files_focus = ListFocus::new(on, tx.focus_visible());
        let row = s.pane.files.cursor().map(str::to_owned).or_else(|| files(s).first().map(|f| f.index.to_string()));
        if let Some(row) = row.filter(|_| s.screen.files_focus == ListFocus::Keyboard) {
            tx.scroll_into_view_in("files", row);
        }
    });
    // Where the file list has focus, the file shortcuts are its own: a key it leaves goes up to
    // here before the app's, so ⌘⌫ moves files to the Trash and never deletes the torrent.
    let list = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .on_key(|s: &mut Phantom, ev: &rune::KeyEvent, tx: &mut Tx| shortcuts::on_file_key(s, ev, tx))
        .on_focus_within_change(|s: &mut Phantom, within, _: &mut Tx| s.screen.files_focused = within);
    if bleed > 0.0 {
        // The table reaches the room past the pane each side; its own viewport, as wide, clips the
        // rows as they scroll.
        list.child(col().pin(Some(-bleed), Some(0.0), Some(-bleed), Some(0.0)).child(table.grow(1.0).min_h(0.0)))
    } else {
        list.child(table.grow(1.0).min_h(0.0))
    }
}

/// The empty columns past the Files list's edges, where the look leaves room there
/// ([`crate::style::Spacing::list_bleed`]).
const ROOM_LEFT: &str = "room-left";
const ROOM_RIGHT: &str = "room-right";

/// The torrent whose files the pane shows.
fn pane_id(s: &Phantom) -> Option<proto::TorrentId> {
    s.pane.details.as_ref().map(|d| d.id)
}

/// A file's Rename… field (#358), in place of its path in its row: its folder before it, muted, the
/// field as wide as the rest, its text where the name was, in the row's own font, drawn as the
/// header's field is (`Ui::in_place`), over the selected row. Its tooltip, while the name typed isn't taken, is drawn by the window
/// under the element keyed [`FILE_RENAME_FIELD`].
fn file_rename_field(s: &Phantom, ui: &Ui) -> El {
    let Some(r) = s.placing.rename.as_ref() else { return el() };
    let field = ui
        .text_field("file-rename-field", &r.field, "Name")
        .plain()
        .text_style(ui.text(Role::Text, "").plain().font())
        .height(ui.spacing().row - 4.0)
        .on_edit(|s: &mut Phantom| &mut s.placing.rename.as_mut().expect("the field is open").field)
        .on_submit(|s: &mut Phantom, _| placing::submit_rename(s))
        .on_key(|s: &mut Phantom, ev: &rune::KeyEvent, _: &mut Tx| match ev.key {
            rune::Key::Escape => {
                placing::close_rename(s);
                true
            }
            _ => false,
        })
        .build()
        .grow(1.0)
        .min_w(0.0);
    // The folder inside the field's face, so the name follows it where it was.
    let inset = ui.spacing().field_text;
    let folder = (!r.folder.is_empty()).then(|| {
        // Off: it isn't what's typed over.
        // The most it gets is its cell: a style that can't be cut in its box is cut to that.
        let room = s.pane.files.laid_out_width("path").map(|column| ui.cell_room(column));
        let folder = ui.text(Role::Text, &r.folder).plain().quiet().cut(Cut::End).room(room).whole_on_hover().build();
        row().key("folder").shrink().pl(inset).child(folder)
    });
    let field = if folder.is_some() { field.ml(-inset) } else { field };
    let inside = row().w_full().min_w(0.0).center_y().children(folder).child(field);
    let field = ui.in_place(inside, ui.selected_fill()).grow(1.0).min_w(0.0).ml(-inset);
    row().key(FILE_RENAME_FIELD).w_full().min_w(0.0).center_y().child(field)
}

/// The key of a file's Rename… field's place in its row, which its tooltip hangs under.
pub const FILE_RENAME_FIELD: &str = "file-rename-over";

/// Where file `f` of the pane's torrent is on disk: the torrent's location for one that is a file.
fn on_disk_at(s: &Phantom, f: &File) -> PathBuf {
    match &s.pane.details {
        Some(d) if d.is_file => d.location.to_path_buf(),
        Some(d) => d.location.join(&f.path),
        None => f.path.clone(),
    }
}

fn files(s: &Phantom) -> &[File] {
    s.pane.details.as_ref().map_or(&[], |d| &d.files)
}

/// What the header says of where the torrent is.
enum Location {
    /// Its folder or file, a value.
    Path(PathBuf),
    /// Why there's none yet, a label.
    Words(&'static str),
}

#[cfg(test)]
mod tests {
    use proto::Halted::*;
    use rune::{Env, Runtime, el};

    use super::{Bar, Role, Ui, file_bar, size_and_off, size_label};

    /// What's off is a text of its own beside the size, and in Phantom they look as the one text they were.
    #[test]
    fn phantoms_size_and_off_reads_as_one_text() {
        let content =
            |off: u64| proto::Content { size_bytes: 1_825_361_101, full_size_bytes: 1_825_361_101 + off, progress_bytes: Some(0) };
        for (off, scale) in [(0, 1.0), (39_845_888, 1.0), (4_402_341_478, 2.0), (123, 2.0)] {
            let t = proto::TorrentInfo { content: Some(content(off)), ..crate::tests::torrent(1, "Sintel") };
            let [split, one] = [true, false].map(|split| {
                let view = |(ui, t, split): &(Ui, proto::TorrentInfo, bool), _: &mut rune::Cx<_>| {
                    let one = || ui.text(Role::Value, &size_label(t)).quiet().build();
                    el().key("root").w_full().h_full().child(rune::row().child(if *split { size_and_off(ui, t).0 } else { one() }))
                };
                let state = (Ui::phantom(true), t.clone(), split);
                let mut rt = Runtime::new(state, view, (300.0, 40.0), Env { system_dark: true, scale });
                rt.frame(0.0);
                rt.frame(1.0);
                rt.capture_subtree_pixels("root").expect("the window draws on the CPU").rgba().to_vec()
            });
            assert!(split.chunks(4).any(|p| p != &split[..4]), "something is drawn");
            assert!(split == one, "{off} off at {scale}");
        }
    }

    /// Under Files don't match and Missing files the files not at fault show an empty bar; every other
    /// bar is drawn as it is (Destination unavailable: the whole folder is at fault).
    #[test]
    fn only_the_files_at_fault_are_red() {
        for at_fault in [FilesDontMatch, MissingFiles] {
            assert_eq!(file_bar(Bar::Halted(at_fault)), Bar::Halted(Unchecked));
        }
        for same in [Bar::Halted(Unchecked), Bar::Halted(DestinationUnavailable), Bar::Halted(Error), Bar::Fraction(0.5)] {
            assert_eq!(file_bar(same), same);
        }
    }
}
