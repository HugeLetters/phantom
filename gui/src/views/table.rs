//! The torrent list, with sortable columns in the person's order: those that fit the window
//! ([`layout::fit`], #33), a drag on a header moving its column, a right-click on the header
//! listing them all ([`columns_menu`]). A status with a reason (Destination unavailable) shows
//! it on hover; one moving, what it copied, and its progress is the copy's. A right-click anywhere in a row opens its menu
//! ([`row_menu`]); a double-click opens the torrent. A torrent is renamed in the details pane's
//! header, not here (#331).

use std::borrow::Cow;
use std::rc::Rc;

use super::ListFocus;
use client::display;
use proto::{Status, TorrentInfo};
use rune::{Align, BoolHandler, Cursor, Drag, El, Live, Phase, PointerHandler, RetainedRegion, Tx, el, row};

use super::row_motion::{self, Left};
use super::{columns_menu, row_menu, saying_finer, sentences, space, speed, speed_finer, status_reason};
use crate::model::layout::{self, Column, Fitted};
use crate::model::{Phantom, follow_selection, sort};
use crate::ui::{Cell, Cut, GripData, Ground, HighlightBuilder, Role, Shape, TABLE_ROOM, Table, TableColumn, Text, Tint, Tone, Ui};

/// The room the space warning's icon takes in a Status cell.
const SPACE_ICON: f32 = 18.0;

/// The columns that fit `width` points: each at the width it was dragged to, else its own; Status
/// as wide as its longest current word, Name taking the rest until it was sized.
pub fn fitted(s: &Phantom, ui: &Ui, width: f32) -> Fitted {
    layout::fit(width - layout::TOGGLE, s.prefs.order(), s.prefs.hidden(), s.prefs.width(Column::Name).is_none(), |c| dragged(s, ui, c))
}

/// How wide Status is as its longest current word.
fn longest_status(s: &Phantom, ui: &Ui) -> f32 {
    s.torrents
        .iter()
        .map(|t| ui.cell_width(status_word(s, t)) + if space::short_on_space(s, t.id).is_some() { SPACE_ICON } else { 0.0 })
        .fold(ui.header_width(Column::Status.title()), f32::max)
        .ceil()
}

/// A column's width: the one its edge was dragged to (within its bounds), else its own (Status's
/// longest word, whatever). Name's, unsized, is the least it takes before columns hide: what a look's wider
/// titles add to the others comes out of it, so as many columns show.
fn dragged(s: &Phantom, ui: &Ui, c: Column) -> f32 {
    if c == Column::Status {
        return longest_status(s, ui);
    }
    let own = |c: Column| declared(ui, c).clamp(c.width());
    match s.prefs.width(c) {
        Some(w) => declared(ui, c).clamp(w),
        None if c == Column::Name => {
            let others = Column::ALL.into_iter().filter(|c| !matches!(c, Column::Name | Column::Status));
            c.width() - others.map(|c| own(c) - c.width()).sum::<f32>()
        }
        None => own(c),
    }
}

/// The narrowest a dragged Name gets: room to tell names apart, far more than its title takes.
const NAME_LEAST: f32 = 120.0;

/// A column as the table declares it, its width aside: never narrower than its header ([`Ui::titled`]).
fn declared(ui: &Ui, c: Column) -> TableColumn {
    // The table's own resize handles are off: the edges are the grips' ([`grips`]), which keep the
    // widths in the person's choices and know Name takes the rest.
    let column = TableColumn::new(c.id(), c.title()).sortable().resizable(false);
    ui.titled(match c {
        Column::Name => column.min(NAME_LEAST),
        // The bar and its percentage.
        Column::Progress => column.min(110.0).max(260.0),
        Column::Status => column,
        Column::Size | Column::Down | Column::Up | Column::Peers | Column::Eta => column.align(Align::End),
    })
}

/// A status's word that explains itself on hover: `why`.
fn explained(ui: &Ui, word: &str, status: &Status, why: impl Into<display::Sentence>) -> El {
    sentences::helped(ui, status_text(ui, word, status).cut(Cut::End).build().shrink().min_w(0.0), &why.into())
}

/// The toggle first, whatever the order: no column the person can move or hide.
fn columns(s: &Phantom, ui: &Ui, fitted: &Fitted) -> Vec<TableColumn> {
    let toggle = TableColumn::new(TOGGLE_ID, "").width(layout::TOGGLE).min(layout::TOGGLE).max(layout::TOGGLE).resizable(false);
    let rest = fitted.iter().map(|(c, width)| match width {
        None => declared(ui, *c).flex(1.0).min(dragged(s, ui, *c)),
        Some(w) => declared(ui, *c).width(*w),
    });
    std::iter::once(toggle).chain(rest).collect()
}

/// Torrent `id`'s row, the list's `i`th, as a Highlight.
fn lit<'u>(s: &Phantom, ui: &'u Ui, id: proto::TorrentId, i: usize) -> HighlightBuilder<'u> {
    let key = id.to_string();
    let selected = s.table.is_selected(&key);
    ui.highlight(key, Shape::Row)
        .index(i)
        .bleed(ui.table_room())
        .end_room(ui.spacing().row_step)
        .room(ui.spacing().list_bleed)
        // The list always selects several (`TableState::multi_select`, in `Phantom::new`).
        .several(true)
        .selected(selected)
}

/// The rows of the torrents that left, over the list on their way out ([`super::row_motion`]).
fn leaving(s: &Phantom, ui: &Ui, fitted: &Fitted, left: Vec<(Rc<Left>, Live<[f32; 2]>)>) -> El {
    let (count, left) = (left.len(), Rc::new(left));
    let (ids, cells, cui, rui) = (left.clone(), left.clone(), Rc::new(ui.clone()), ui.clone());
    let table = Table::new_static(move |_: &Phantom| count, move |_, i| Cow::Owned(ids[i].0.torrent.id.to_string()))
        .cell(move |s: &Phantom, i, column| cell(s, &cui, &cells[i].0.torrent, column))
        .row(move |s: &Phantom, i, cells| {
            let (row, offset) = &left[i];
            lit(s, &rui, row.torrent.id, row.row).build(|_| cells).live_offset(offset)
        });
    ui.table_leaving(s, table, columns(s, ui, fitted))
}

/// Torrent `t`'s cell in `column`.
fn cell(s: &Phantom, plain: &Rc<Ui>, t: &TorrentInfo, column: &str) -> Cell {
    let id = t.id;
    // What the row sits on.
    let ground = if s.table.is_selected(&id.to_string()) { Ground::Chosen } else { plain.ground() };
    let cui = plain.on(ground);
    let content = match (column, t.content) {
        (room, _) if TABLE_ROOM.contains(&room) => return plain.cell(el(), Align::Start),
        (TOGGLE_ID, _) => {
            // Drawn alone as the pointer comes to its row or leaves it ([`hover`]).
            let (ui, t, alone) = (plain.clone(), t.clone(), plain.local::<RetainedRegion>(&toggle_key(id)));
            let toggle = row().w_full().h_full().center();
            let toggle = toggle.retained(&alone.borrow(), move |s, _| layout_toggle(s, &ui.on(ground), &t));
            return plain.cell(toggle, Align::Center);
        }
        ("name", _) => {
            let room = s.table.laid_out_width("name").map(|column| cui.cell_room(column));
            cui.text(Role::Name, t.display_name()).cut(Cut::End).room(room).whole_on_hover().build()
        }
        // The free-space warning, while its disk is short for the torrents that need it (#127,
        // #209): its status as ever, in the warning color with a warning icon, and the
        // disk's picture on hover.
        ("status", _) => match (space::short_on_space(s, id), status_reason(t)) {
            (Some(why), _) => cui.warned_text(status_word(s, t), why, format!("short-on-space/{id}")),
            (None, Some(reason)) => explained(&cui, status_word(s, t), &t.status, reason),
            // Moving, what's copied of what it copies, on hover (#24).
            (None, None) => match display::move_progress(&t.status) {
                Some(copied) => explained(&cui, status_word(s, t), &t.status, copied),
                None => status_text(&cui, status_word(s, t), &t.status).in_cell(),
            },
        },
        ("progress", _) => super::progress::torrent_bar(&cui, t),
        // Nothing to show until the torrent's info arrives.
        (_, None) => cui.text(Role::Value, "–").column().quiet().in_cell(),
        ("size", Some(c)) => {
            let size = cui.text(Role::Value, &display::bytes(c.size_bytes)).column().in_cell();
            saying_finer(size, display::bytes_finer(c.size_bytes))
        }
        ("down" | "up", _) => {
            let (way, rate) = if column == "down" { (Tint::In, t.download_bytes_per_sec) } else { (Tint::Out, t.upload_bytes_per_sec) };
            let (words, key) = (speed(rate), id.to_string());
            // A dash counts nothing: it has no tint.
            let tint = words.is_some().then_some(way);
            let figure = cui.text(Role::Value, words.as_deref().unwrap_or("–")).column().tint(tint).key(&key).in_cell();
            saying_finer(figure, speed_finer(rate))
        }
        ("peers", _) => cui.text(Role::Value, &t.live_peers.to_string()).column().in_cell(),
        _ => {
            let eta = t.eta().map(display::duration).unwrap_or_else(|| "–".into());
            cui.text(Role::Value, &eta).column().quiet().in_cell()
        }
    };
    let align = if matches!(column, "size" | "down" | "up" | "peers" | "eta") { Align::End } else { Align::Start };
    cui.cell(content, align)
}

/// `pushed`: how far its rows are moved while the details pane is on its way ([`super::pane_motion`]). `moving`: the
/// rows on their way as torrents came and left, which counts `pushed` in.
pub fn torrent_table(
    s: &Phantom,
    ui: &Ui,
    fitted: &Fitted,
    width: f32,
    pushed: Option<&Live<[f32; 2]>>,
    moving: Option<&row_motion::Motion>,
) -> El {
    let (pushed, way) = (pushed.cloned(), moving.cloned());
    // The list offers the torrent commands, for its selection, but Rename…: the details pane's
    // header offers it, as its field is the header's name (ADR 0013).
    s.mounted.offer(crate::commands::OnTorrents::ALL.into_iter().filter(|c| *c != crate::commands::OnTorrents::Rename));
    let cui = Rc::new(ui.clone());
    let rui = cui.clone();
    let table = Table::new(
        |s: &Phantom| &s.table,
        |s: &mut Phantom| &mut s.table,
        |s: &Phantom| s.torrents.len(),
        |s: &Phantom, i| Cow::Owned(s.torrents[i].id.to_string()),
    )
    .name("Torrents");
    let table = table
        .cell(move |s: &Phantom, i, column| cell(s, &cui, &s.torrents[i], column))
        // The row as the look's style draws a Highlight round its cells (ADR 0016). Its wiring puts on the
        // whole row, its padding and the gaps between cells too: a right-click opens its menu
        // (VoiceOver's Show Context Menu as well), and the pointer on it strengthens its toggle.
        .row(move |s: &Phantom, i, cells| {
            let id = s.torrents[i].id;
            let key = id.to_string();
            let menu = PointerHandler::new(move |s: &mut Phantom, press: rune::PointerEvent, tx: &mut Tx| {
                row_menu::open(s, id, press.window(), tx)
            });
            let hui = rui.clone();
            let hovered = BoolHandler::new(move |s: &mut Phantom, inside, tx: &mut Tx| hover(s, &hui, id, inside, tx));
            let row = lit(s, &rui, id, i)
                .cursor(s.screen.list_focus.marks(s.table.cursor(), &key, i, s.torrents.iter().map(|t| t.id.to_string())))
                .on_menu(menu)
                .on_hover(hovered)
                .build(|_| cells.position_in_set(i + 1, s.torrents.len()));
            match (&way, &pushed) {
                (Some(way), _) => way.row(i, row),
                (None, Some(pushed)) => row.live_offset(pushed),
                (None, None) => row,
            }
        })
        .on_sort(|s: &mut Phantom, column, dir, _| sort(&mut s.torrents, column, dir))
        // Double-click (which selects its row first), or Return: Open, for the one torrent
        // selected, never the cursor's with several selected.
        .on_open(|s: &mut Phantom, _, _| crate::shortcuts::open_by_return(s))
        .on_select(|s: &mut Phantom, _, _| follow_selection(&mut *s.service, &s.table, &s.torrents, &mut s.pane));
    // A right-click on the header (the rows have their own menu) lists the columns.
    ui.table(s, &s.table, table, columns(s, ui, fitted))
        .grow(1.0)
        .min_h(0.0)
        .on_secondary_press_local(columns_menu::open)
        .on_key_preview(crate::shortcuts::on_list_key)
        .chain_on_focus_change(|s: &mut Phantom, on, tx: &mut Tx| {
            s.screen.list_focus = ListFocus::new(on, tx.focus_visible());
            // The row that shows the keyboard's focus comes into view.
            let row = s.table.cursor().map(str::to_owned).or_else(|| s.torrents.first().map(|t| t.id.to_string()));
            if let Some(row) = row.filter(|_| s.screen.list_focus == ListFocus::Keyboard) {
                tx.scroll_into_view_in("table", row);
            }
        })
        .child(grips(s, ui, fitted, width - layout::TOGGLE))
        .children(moving.map(|m| m.leaving()).filter(|left| !left.is_empty()).map(|left| leaving(s, ui, fitted, left)))
}

/// What ❚❚ stops on a torrent whose destination can't be reached.
pub(crate) const PAUSE_UNAVAILABLE_TIP: &str = "Pause: it won't start by itself when its destination is back";

/// The toggle's column id.
const TOGGLE_ID: &str = "toggle";

/// Tells the model which row the pointer is on, for its toggle's strength: only that toggle is drawn again, and the one
/// it was on.
fn hover(s: &mut Phantom, ui: &Ui, id: proto::TorrentId, inside: bool, tx: &mut Tx) {
    let was = s.screen.hot;
    s.screen.hot = if inside { Some(id) } else { was.filter(|hot| *hot != id) };
    if s.screen.hot == was {
        return tx.live_only();
    }
    for id in [was, s.screen.hot].into_iter().flatten() {
        tx.retained_only(ui.local::<RetainedRegion>(&toggle_key(id)).borrow().token());
    }
}

/// What torrent `id`'s toggle is found by.
fn toggle_key(id: proto::TorrentId) -> String {
    format!("toggle-button-{id}")
}

/// A row's toggle: what a click on it does to its torrent alone, strong while its row is selected
/// or hovered. Where its command isn't offered for that torrent (`commands::row_toggle`: a
/// torrent whose info couldn't be fetched, one an undo is putting back) it's shown disabled, the
/// icon of what it would do, its tip why ([`toggle_off_tip`]).
fn layout_toggle(s: &Phantom, ui: &Ui, t: &TorrentInfo) -> El {
    let id = t.id;
    let strong = s.screen.hot == Some(id) || s.table.is_selected(&id.to_string());
    let (command, offer) = crate::commands::row_toggle(s, t);
    let pausing = command == crate::commands::OnTorrents::Pause;
    let key = toggle_key(id);
    let button = match offer {
        crate::commands::Offer::Enabled => {
            let button = ui.row_toggle(key, pausing, strong, None).on_press(move |s: &mut Phantom| crate::model::toggle_row(s, id));
            // Pause on a torrent waiting for its destination keeps it from starting by itself once
            // the destination is back: the tip says what ❚❚ stops there.
            match (pausing, &t.status) {
                (true, Status::DestinationUnavailable { .. }) => button.on_part(|part| part.help(PAUSE_UNAVAILABLE_TIP)),
                _ => button,
            }
        }
        // A press on it is taken, so it doesn't reach the row and select it.
        _ => {
            ui.row_toggle(key, pausing, strong, Some(&sentences::note(&toggle_off_tip(t, &offer)))).on_press_disabled(|_: &mut Phantom| {})
        }
    };
    button.build()
}

/// Torrent `t`'s Status cell: its status, but Restoring once an undo has been putting it back for a
/// moment (#468, `model::restoring`).
fn status_word(s: &Phantom, t: &TorrentInfo) -> &'static str {
    if s.restoring.shows(t.id) { display::torrents::restoring() } else { display::status(&t.status) }
}

/// The tip of a toggle shown disabled: why, as the service answers its command for its torrent
/// ("Coming back from an Undo", #468; "Already paused"), else its status word.
pub(crate) fn toggle_off_tip(t: &TorrentInfo, offer: &crate::commands::Offer) -> display::Sentence {
    offer.why().unwrap_or_else(|| display::status(&t.status).into())
}

/// How far a press travels before it's a drag of its column, not a click that sorts.
const DRAG_SLOP: f32 = 4.0;

/// Over the table's own header, a grip on each column and a handle on its right edge, both laid
/// out as the table lays its cells out (Name taking the rest, no less than its least). A click on
/// a grip sorts by it, as the header's own cell would; a drag moves the column along the header,
/// the others making way as it passes them, kept when let go, put back on Escape. A drag on a
/// handle (not Status's: as wide as its longest word) moves that edge under the pointer, the
/// columns left of it staying and those right of it shifting; room that frees at the right end
/// stays empty until a hidden column fits whole. Kept when let go; a double-click puts it back
/// (Name: to taking the rest).
fn grips(s: &Phantom, ui: &Ui, fitted: &Fitted, width: f32) -> El {
    let fixed: f32 = fitted.iter().filter_map(|(_, w)| *w).sum();
    let rest = width - ui.spacing().row_step - fixed;
    let spans: Vec<(Column, f32)> = fitted.iter().map(|(c, w)| (*c, w.unwrap_or(rest.max(dragged(s, ui, *c))))).collect();
    // Name's drawn width while it takes the rest: another column's drag fixes it there.
    let name = fitted
        .iter()
        .find(|(c, w)| *c == Column::Name && w.is_none())
        .and_then(|_| spans.iter().find(|(c, _)| *c == Column::Name))
        .map(|(_, w)| *w);
    let shown: Vec<Column> = spans.iter().map(|(c, _)| *c).collect();
    let [left, right] = ui.table_ends();
    let mut grips =
        row().key("grips").pin(Some(left), Some(0.0), Some(right), None).h(ui.spacing().table_header).child(el().w(layout::TOGGLE));
    let mut start = layout::TOGGLE;
    for (c, w) in fitted.iter().copied() {
        let cell = match w {
            Some(w) => row().w(w),
            None => row().w(0.0).grow(1.0).shrink().min_w(dragged(s, ui, c)),
        };
        let active = s.prefs.moving.as_ref().is_some_and(|m| m.column == c);
        let (all, shown, left) = (spans.clone(), shown.clone(), start + GRIP_INSET);
        let drawn = spans.iter().find(|(s, _)| *s == c).map_or(0.0, |(_, w)| *w);
        let data = GripData {
            key: c.id(),
            title: c.title(),
            end: matches!(declared(ui, c).alignment(), Align::End),
            pad: ui.spacing().cell_pad - GRIP_INSET,
            sorted: s.table.sort().filter(|(by, _)| *by == c.id()).map(|(_, way)| way),
            pressed: active,
            dragged: active && s.prefs.moved,
            start: start + GRIP_INSET,
            width: drawn - 2.0 * GRIP_INSET,
        };
        let grip = ui.column_grip(data).key("grip").on_press(move |s: &mut Phantom| sort_by(s, c)).on_drag(
            move |s: &mut Phantom, d: &mut Drag, _: &mut Tx| match d.phase {
                Phase::Down => {
                    s.prefs.moved = false;
                    s.prefs.start_move(c);
                    d.data = left + d.x;
                }
                Phase::Move if d.dx.abs() > DRAG_SLOP || s.prefs.moved => {
                    s.prefs.moved = true;
                    s.prefs.move_to(&shown, layout::drop_index(&all, c, d.data + d.dx));
                }
                Phase::Move => {}
                Phase::Up => s.prefs.end_move(d.cancelled()),
            },
        );
        let mut cell = cell.key(c.id()).h_full().px(GRIP_INSET).child(grip);
        // Status is as wide as its longest word: no edge to drag.
        if c != Column::Status {
            let bounds = declared(ui, c);
            let bounds = (bounds.clamp(0.0), bounds.clamp(f32::MAX));
            cell = cell.child(resize_handle(c, drawn, width - (start - layout::TOGGLE), bounds, name));
        }
        grips = grips.child(cell);
        start += drawn;
    }
    grips
}

/// The drag target on a column's right edge, in the room the table's own handle took (the grips
/// leave it free): the column is at `drawn` points as the drag starts, and goes where the pointer
/// does, within its `bounds` and the `room` the list has from its left edge (a column never drags
/// itself out of the list). `name` is Name's drawn width if it takes the rest, which another
/// column's drag fixes. Pressed and let go without moving, it changes
/// nothing, so a double-click is no resize.
fn resize_handle(c: Column, drawn: f32, room: f32, (least, most): (f32, f32), name: Option<f32>) -> El {
    el().key("resize")
        .role("separator")
        .label(format!("Resize {}", c.title()))
        .pin(None, Some(6.0), Some(-4.0), Some(6.0))
        .w(9.0)
        .cursor(Cursor::ResizeColumn)
        .on_drag(move |s: &mut Phantom, d: &mut Drag, _: &mut Tx| match d.phase {
            Phase::Down => d.data = drawn,
            _ if d.cancelled() => s.prefs.end_resize(true),
            // Once it moved, every move counts, back to where it began too.
            Phase::Move if d.dx != 0.0 || s.prefs.resizing.is_some_and(|r| r.column == c) => {
                s.prefs.resize_to(c, (d.data + d.dx).min(room).max(least).min(most.max(least)), name)
            }
            Phase::Move => {}
            Phase::Up => s.prefs.end_resize(false),
        })
        .on_double_press(move |s: &mut Phantom| s.prefs.reset_width(c))
}

/// What a grip leaves free at each side of its column: the table's resize handle.
const GRIP_INSET: f32 = 5.0;

/// A click on a column's grip: the list sorts by it, the other way if it already does, as a click
/// on the table's own header cell would. Not after a drag of it.
fn sort_by(s: &mut Phantom, c: Column) {
    if std::mem::take(&mut s.prefs.moved) {
        return;
    }
    crate::model::sort_by(s, c);
}

/// A torrent's status: one that needs the user looks like an error, the rest are quiet.
fn status_text<'a>(ui: &'a Ui, word: &'a str, status: &Status) -> Text<'a> {
    let text = ui.text(Role::Status, word);
    match status {
        Status::Error { .. } | Status::MissingFiles | Status::FilesDontMatch | Status::DestinationUnavailable { .. } => {
            text.tone(Tone::Error)
        }
        _ => text.quiet(),
    }
}
