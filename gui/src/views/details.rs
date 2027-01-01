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

use super::{ListFocus, paths, saying_finer, sentences};
use client::display;
use proto::{Action, File, Priority, Status, TorrentInfo};
use rune::{Align, El, PointerHandler, ScrollSpec, Tx, col, el, row};

use crate::commands::OnTorrents;
use crate::model::layout::{Header, HeaderRoom, INFO_LINE, INFO_PAD, LINE, NAME_LINE, NO_FILES, PaneContent, PaneTab, TABS};
use crate::model::{Phantom, copy_magnet, cycle_priority, placing, renaming, reveal_target, size_label, sort_files};
use crate::shortcuts;
use crate::ui::{
    Count, Cut, Ground, HighlightBuilder, Icon, Mark, MarkData, PanelPlace, Role, Table, TableColumn, Text, TextSize, Titles, Tone, Ui,
};

/// How the pane is drawn: its header's shape and its width, for fitting the header's sides.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub header: Header,
    pub width: f32,
    pub height: f32,
}

/// What the pane holds under its header and tabs, for its height: `files` its files as last
/// fetched (one until they arrive), none before its info; and the Info tab's lines.
pub fn content(t: &TorrentInfo, files: Option<usize>, row: f32, figures: Option<&crate::ui::Counts>) -> PaneContent {
    // Two of the lines are figures in a look that draws them, as tall as so many lines.
    let figures = figures.filter(|_| t.content.is_some()).map_or(0, |f| (f.height / INFO_LINE).ceil() as usize - 2);
    PaneContent { files, row, info: info_lines(t).len() + figures }
}

/// The Info tab's lines: what each is, its text, and its key. What it uploaded and its ratio
/// come once its info has arrived; the seeding limit only when it stopped at one.
fn info_lines(t: &TorrentInfo) -> Vec<(&'static str, String, &'static str)> {
    let labels = display::app::info_labels();
    let mut lines = Vec::new();
    if let Some(c) = t.content {
        lines.push((labels.uploaded, display::bytes(t.uploaded_bytes), "info-uploaded"));
        lines.push((labels.ratio, display::app::uploaded_ratio(t.uploaded_bytes, c.size_bytes), "info-ratio"));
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

/// The share of the header's width the reason and its sign may take on the right.
const REASON_CAP: f32 = 0.6;

/// How big the sign before the reason is.
const SIGN: f32 = 14.0;

pub fn details_pane(s: &Phantom, ui: &Ui, t: &TorrentInfo, shape: Shape) -> El {
    // Where the look leaves room past a list's edges, the Files list reaches into it past the
    // pane's (`file_table`), and the pane clips nothing.
    let files = shape.header != Header::Collapsed && s.prefs.tab() == PaneTab::Files && s.pane.details.is_some() && t.content.is_some();
    ui.panel("details", PanelPlace::Below, files && ui.spacing().list_bleed > 0.0, |ui| pane(s, ui, t, shape))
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
    let room = shape.width - 2.0 * inset(ui) - reach.lead;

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
        let text = ui.text(Role::Title, name).cut(Cut::Middle).room(room);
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
    // A path is a value, shown as `paths::path` shows one, no icon: it isn't a setting. Words in its place are a label.
    let where_ = |room: f32| match &location {
        Location::Path(path) => paths::path(ui, "details-location", path, Some(room), false).max_w(room),
        Location::Words(words) => ui.text(Role::Detail, words).cut(Cut::End).build().key("details-location").min_w(0.0).shrink(),
    };
    let tab = s.prefs.tab();
    // The pane's tabs, after `lead`: what's before them in the bar (the one-line header), which
    // holds it alone while the pane is collapsed (no tabs).
    let tab_bar = |key: &str, lead: Option<El>, tabs: bool| {
        let shown: Vec<PaneTab> = PaneTab::ALL.into_iter().filter(|_| tabs).collect();
        let words: Vec<&str> = shown.iter().map(|each| each.title()).collect();
        let selected = PaneTab::ALL.into_iter().position(|each| each == tab).unwrap_or(0);
        ui.segments(key, "Details", &words, selected)
            .tabs()
            .keys(shown.iter().map(|each| format!("tab-{}", each.id())))
            .lead(lead)
            .on_pick(|s: &mut Phantom, i| s.prefs.set_tab(PaneTab::ALL[i]))
    };
    // Another torrent's name is a new title, not this one resizing: the sides land at once
    // instead of sliding over a longer name.
    let header = match shape.header {
        Header::Whole => {
            // The name's line: the size (and Off) whole, the name in what it leaves.
            let (side, side_width) = size_and_off(ui, t);
            let gap = || el().grow(1.0).min_w(ui.spacing().s7);
            // Before the size, past the gap, the reach of the style's field frame too: a plate behind the name reaches as far.
            let name_room = room - side_width - ui.spacing().s7 - ui.spacing().field_margin.right;
            let first = row().w_full().h(NAME_LINE).center_y().child(heading(name_room, false)).child(gap()).child(side);
            // The path's line: the problem whole, the path shortened to what it leaves.
            let reason = reason.map(|(line, more)| {
                let text = ui.text(Role::Detail, &line).tone(Tone::Error).cut(Cut::End);
                // The error sign before it, sized and spaced as a refusal's, takes its room from the path.
                let sign_room = SIGN + ui.spacing().s3;
                let width = text.width().min(room * REASON_CAP - sign_room);
                let text = text.build().key("details-reason").min_w(0.0).max_w(width + 1.0);
                let text = match more {
                    Some(more) => sentences::helped(ui, text, &more),
                    None => text,
                };
                let mark = Mark::Icon { icon: Icon::Error, size: SIGN };
                let sign = ui.mark(MarkData { key: "details-reason-icon", mark, tone: Tone::Error, live: false });
                (sign_room + width, row().gap(ui.spacing().s3).center_y().child(sign).child(text))
            });
            let path_room = room - reason.as_ref().map_or(0.0, |(w, _)| ui.spacing().s7 + w);
            let second =
                row().w_full().h(LINE).center_y().child(where_(path_room)).children(reason.into_iter().flat_map(|(_, r)| [gap(), r]));
            let under = (reach.under > 0.0).then(|| el().h(reach.under));
            let header = col().key("details-header").instant_changes().w_full();
            let header = if reach.lead > 0.0 { header.pl(inset(ui) + reach.lead).pr(inset(ui)) } else { header.px(inset(ui)) };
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
                let name = ui.text(Role::Title, name).cut(Cut::Middle).room(name_room).width();
                let beside = name + further.max(0.0) + size_width + dot.width() + 3.0 * ui.spacing().s4;
                (room - beside).min(room - name_room)
            } else {
                room - name_room
            };
            // Between the size and where it is: with no size yet, nothing to part.
            let dot = (!fetching).then(|| dot.build());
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
                .child(row().gap(ui.spacing().s4).min_w(0.0).shrink().grow(1.0).children(dot).child(where_(path_room)));
            let line = if reach.lead > 0.0 { line.ml(reach.lead) } else { line };
            let line = match reason {
                Some((line_, _)) if !collapsed => line.help(line_),
                _ => line,
            };
            tab_bar("details-header", Some(line), !collapsed)
                .key("details-header")
                .instant_changes()
                .w_full()
                .h(NAME_LINE + ui.spacing().s4 + ui.spacing().s3 + header_room(ui).one_line)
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

    let tabs = tab_bar("pane-tabs", None, true).w_full().h(TABS);
    let tabs = (shape.header == Header::Whole).then_some(tabs);
    let body = match tab {
        PaneTab::Files if fetching => {
            // The header's line already says why: not on disk until its info arrives.
            ui.empty_state(TextSize::Regular, "No files yet", "").key("no-files").h(NO_FILES)
        }
        PaneTab::Files if s.pane.details.is_some() => file_table(s, ui, t.actions.does(Action::SetPriority)),
        PaneTab::Files => el().grow(1.0),
        PaneTab::Info => info(ui, t),
    };
    let over = if tabs.is_some() { TABS } else { 0.0 };
    let seen = [shape.width, (shape.height - shape.header.height_with(header_room(ui)) + TABS - over).max(1.0)];
    let at = PaneTab::ALL.into_iter().position(|each| each == tab).unwrap_or(0);
    let body = col().w_full().h_full().child(body.grow(1.0).min_h(0.0));
    let body = ui.turned_page("pane-pages", at, body, true, seen, ui.spacing().list_bleed).grow(1.0).min_h(0.0);
    col().w_full().h_full().child(header).children(tabs).child(body)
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
            row().w(width).items_baseline().gap(space).children(halves).role("label").label(all.clone())
        }
        _ => whole.build(),
    };
    (side.key("details-side"), width)
}

/// The rename field (#331), in place of the header's name, with a box of its own. The name's place
/// stays as the title takes it (`title`, undrawn) and the box is drawn over it, out of the layout, reaching
/// the style's `field_text` left (where its field's text starts) and [`BOX_OUT`] above and below the text, so the text stays where it was and
/// opening or closing the field moves nothing. The box ends at `room`: as wide as the name may be,
/// or short of the size in the one-line header; a long name scrolls inside it. Its
/// tooltip, while the name typed is refused, is drawn by the window under the element keyed
/// [`RENAME_FIELD`].
fn rename_field(s: &Phantom, ui: &Ui, title: Text, closed: f32, room: f32) -> El {
    let height = NAME_LINE + 2.0 * BOX_OUT;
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
        .h(NAME_LINE)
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

/// How far in from the pane's sides its words start and end.
fn inset(ui: &Ui) -> f32 {
    ui.spacing().s5 + ui.spacing().pane_ends
}

fn reach(ui: &Ui) -> Reach {
    let sp = ui.spacing();
    let m = sp.field_margin;
    Reach {
        lead: (sp.field_text + m.left - inset(ui)).max(0.0),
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
/// in the middle with all of it on hover, scrolling where the pane is short; the magnet link's with a Copy
/// button, which tells the bar as the row menu's Copy magnet link does.
fn info(ui: &Ui, t: &TorrentInfo) -> El {
    let all = info_lines(t);
    // Uploaded and Ratio, where the look draws figures.
    let counted = |key: &str| ui.counts().is_some() && matches!(key, "info-uploaded" | "info-ratio");
    let figures: Vec<_> = all.iter().filter(|l| counted(l.2)).map(|(label, value, key)| Count { key, label, value }).collect();
    let figures = ui.counts().filter(|_| !figures.is_empty()).map(|by| ui.counts_row(by, &figures));
    let small = if ui.counts().is_some() { TextSize::Small } else { TextSize::Regular };
    let lines = all.iter().filter(|l| !counted(l.2)).map(|(label, text, key)| {
        let (label, key) = (*label, *key);
        let value = match key {
            "info-uploaded" | "info-ratio" => ui.text(Role::Value, text).quiet(),
            _ => ui.text(Role::Detail, text).size(small),
        };
        let value = value.cut(Cut::Middle).whole_on_hover().build().key(key).min_w(0.0).shrink();
        let label = ui.text(Role::Detail, label).size(small).build().w(INFO_LABEL);
        let line = row().w_full().h(INFO_LINE).gap(ui.spacing().s6).center_y().child(label).child(value);
        if key == "info-magnet" {
            let id = t.id;
            line.child(el().grow(1.0)).child(
                ui.button("copy-magnet", display::app::copy())
                    .on_press_tx(move |s: &mut Phantom, tx: &mut rune::Tx| copy_magnet(s, &[id], tx))
                    .build(),
            )
        } else {
            line
        }
    });
    // Scrolls where the pane is too short for all of it.
    let info = col()
        .key("info")
        .w_full()
        .scroll(ScrollSpec { stick_bottom: false })
        .child(col().w_full().px(inset(ui)).py(INFO_PAD).children(figures).children(lines));
    ui.stays_scrolled(info, "info")
}

/// The width of the Info tab's labels, so the texts line up.
const INFO_LABEL: f32 = 96.0;

/// The status of the torrent the pane shows: its files' bars say it while it's halted.
fn pane_status(s: &Phantom) -> &Status {
    match (&s.pane.details, &s.pane.left) {
        (None, Some((_, status))) => status,
        (details, _) => {
            let id = details.as_ref().map(|d| d.id);
            s.torrents.iter().find(|t| Some(t.id) == id).map_or(&Status::Unchecked, |t| &t.status)
        }
    }
}

/// The files; with `settable`, a click on a file's priority turns it Off, or Normal once it's Off (High
/// and Low are set from the menus, #10): for the selected files if it's one of them, else for it alone.
fn file_table(s: &Phantom, ui: &Ui, settable: bool) -> El {
    // The Files list offers the file commands, for its selection.
    s.mounted.offer(crate::commands::OnFiles::ALL);
    let table = Table::new(
        |s: &Phantom| &s.pane.files,
        |s: &mut Phantom| &mut s.pane.files,
        |s: &Phantom| s.pane.drawn().map_or(0, |d| d.files.len()),
        |s: &Phantom, i| Cow::Owned(files(s)[i].index.to_string()),
    )
    .name("Files");
    let column = |column: TableColumn, own: f32| {
        let column = ui.titled(column.sortable());
        let width = column.clamp(own);
        column.width(width)
    };
    // Each no narrower than its header ([`Ui::table`]); a `min` here is for what the column holds.
    let columns = [
        // Room to tell paths apart.
        TableColumn::new("path", "File").flex(3.0).min(160.0).sortable(),
        // The bar and its percentage.
        column(TableColumn::new("progress", "Progress").min(110.0).max(260.0), 150.0),
        column(TableColumn::new("size", "Size").align(Align::End), 84.0),
        column(TableColumn::new("priority", "Priority"), 72.0),
    ];
    let table = ui
        .rows(table, &columns, file_row, move |ui, s, i, column| file_cell(ui, s, i, column, settable), |_, _, row| row)
        // Double-click, or Return: Open, as in the torrent list.
        .on_open(|s: &mut Phantom, _, _| crate::model::opening::open_file(s));
    let titles = Titles::new(
        "files",
        |s: &mut Phantom| &mut s.pane.files,
        |s, column, dir, _| {
            if let Some(details) = &mut s.pane.details {
                sort_files(details, column, dir);
            }
        },
    )
    .lead(ui.spacing().pane_ends);
    let table = ui.table(s, &s.pane.files, table, columns, titles).chain_on_focus_change(|s: &mut Phantom, on, tx: &mut Tx| {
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
    let bleed = ui.table_room();
    if bleed > 0.0 {
        // The table reaches the room past the pane each side; its own viewport, as wide, clips the
        // rows as they scroll.
        list.child(col().pin(Some(-bleed), Some(0.0), Some(-bleed), Some(0.0)).child(table.grow(1.0).min_h(0.0)))
    } else {
        list.child(table.grow(1.0).min_h(0.0))
    }
}

/// The `i`th file's row as the look's style draws a Highlight round its cells (ADR 0016). A right-click anywhere in it, its
/// padding too, opens the file menu.
fn file_row<'u>(ui: &'u Ui, s: &Phantom, i: usize) -> HighlightBuilder<'u> {
    let index = files(s)[i].index;
    let key = index.to_string();
    let menu = PointerHandler::new(move |s: &mut Phantom, press: rune::PointerEvent, tx: &mut Tx| {
        super::file_menu::open(s, index, press.window(), tx)
    });
    ui.highlight(format!("file\u{0}{key}"), crate::ui::Shape::Row)
        .nth("files", i)
        .out_of(files(s).len())
        .bleed(ui.table_room())
        .end_room(ui.spacing().row_step)
        .room(ui.spacing().list_bleed)
        .several(true)
        .selected(s.pane.files.is_selected(&key))
        .cursor(s.screen.files_focus.marks(s.pane.files.cursor(), &key, i, files(s).iter().map(|f| f.index.to_string())))
        .on_menu(menu)
}

/// The `i`th file's cell in `column`, its priority to press where it's `settable`.
fn file_cell(ui: &Ui, s: &Phantom, i: usize, column: &str, settable: bool) -> El {
    let f = &files(s)[i];
    let index = f.index;
    let cui = ui.off(f.priority == Priority::Off);
    let lead = ui.spacing().pane_ends;
    match column {
        "path" if s.placing.rename.as_ref().is_some_and(|r| r.index == index && Some(r.id) == pane_id(s)) => {
            cui.cell(row().w_full().min_w(0.0).pl(lead).child(file_rename_field(s, &cui)), Align::Start)
        }
        "path" => {
            // As `paths::path` shows a path, in the list's own font: cut to the column (as laid out
            // last), the whole path on disk on hover, and a placed
            // file's original path under it (#358, Q8).
            let path = paths::path_of(&cui, "file-path", &f.path).in_cell().whole(on_disk_at(s, f));
            let path = match s.pane.files.laid_out_width("path") {
                Some(column) => path.room(cui.cell_room(column) - lead),
                None => path,
            };
            let path = match &f.original {
                Some(original) => path.note(display::moving::original_path(&original.to_string_lossy())),
                None => path,
            };
            cui.cell(row().w_full().min_w(0.0).pl(lead).child(path.build()), Align::Start)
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
        "progress" => {
            // Its torrent in the key: the same row of another torrent's files is no change of status.
            let key = format!("file\u{0}{}\u{0}{index}", pane_id(s).unwrap_or_default());
            cui.cell(super::progress::file_bar(&cui, &key, pane_status(s), f.progress()), Align::Start)
        }
        "size" => {
            let size = cui.text(Role::Value, &display::bytes(f.size_bytes)).column().in_cell();
            cui.cell(saying_finer(size, display::bytes_finer(f.size_bytes)), Align::End)
        }
        _ => {
            let tone = if f.priority == Priority::Off { Tone::Muted } else { Tone::Normal };
            let label = cui.text(Role::Value, client::display::priority(f.priority)).tone(tone).in_cell();
            cui.press_cell(label, settable.then_some(move |s: &mut Phantom| cycle_priority(&mut *s.service, &s.pane, index)))
        }
    }
}

/// The torrent whose files the pane shows.
fn pane_id(s: &Phantom) -> Option<proto::TorrentId> {
    s.pane.drawn().map(|d| d.id)
}

/// A file's Rename… field (#358), in place of its path in its row: as wide as the cell, its folder in it before
/// the text, both where they were, in the row's own font. Its tooltip, while the name typed isn't taken, is drawn by the window
/// under the element keyed [`FILE_RENAME_FIELD`].
fn file_rename_field(s: &Phantom, ui: &Ui) -> El {
    let Some(r) = s.placing.rename.as_ref() else { return el() };
    // The row being renamed is drawn as the chosen one, which it is but after a refused name and a click on another.
    let ui = &*ui.on(Ground::Chosen);
    let field = ui
        .text_field("file-rename-field", &r.field, "Name")
        .prefix(&r.folder)
        .refused(r.note().is_some())
        .text_style(ui.text(Role::Text, "").plain().font())
        .height(ui.spacing().control - 4.0)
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
        .min_w(0.0)
        .ml(-ui.spacing().field_text);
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
    s.pane.drawn().map_or(&[], |d| &d.files)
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
    use rune::{Env, Runtime, el};

    use super::{Role, Ui, size_and_off, size_label};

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
                let state = (crate::style::Look::phantom(true).ui, t.clone(), split);
                let mut rt = Runtime::new(state, view, (300.0, 40.0), Env { system_dark: true, scale });
                rt.frame(0.0);
                rt.frame(1.0);
                rt.capture_subtree_pixels("root").expect("the window draws on the CPU").rgba().to_vec()
            });
            assert!(split.chunks(4).any(|p| p != &split[..4]), "something is drawn");
            assert!(split == one, "{off} off at {scale}");
        }
    }
}
