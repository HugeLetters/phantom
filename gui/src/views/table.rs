//! The torrent list, with sortable columns in the person's order: those that fit the window
//! ([`layout::fit`], #33), a drag on a header moving its column, a right-click on the header
//! listing them all ([`columns_menu`]). A status with a reason (Destination unavailable) shows
//! it on hover; one moving, what it copied, and its progress is the copy's. A right-click anywhere in a row opens its menu
//! ([`row_menu`]); a double-click opens the torrent. A torrent is renamed in the details pane's
//! header, not here (#331).

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::rc::Rc;

use super::ListFocus;
use client::display;
use proto::{Status, TorrentInfo};
use rune::{Align, BoolHandler, Cursor, Drag, El, Live, Phase, PointerHandler, RetainedRegion, Tx, el, row};

use super::row_motion::{self, Left};
use super::{columns_menu, row_menu, saying_finer, sentences, space, speed, speed_finer, status_reason};
use crate::model::layout::{self, Column, Fitted};
use crate::model::{Phantom, follow_selection, sort};
use crate::ui::{ColumnMove, Cut, HighlightBuilder, Role, Shape, Table, TableColumn, Text, Tint, Titles, Tone, Ui};

/// The room the space warning's icon takes in a Status cell.
const SPACE_ICON: f32 = 18.0;

/// The columns that fit `width` points: each at the width it was dragged to, else its own; Status
/// as wide as its longest current word, Name taking the rest until it was sized.
pub fn fitted(s: &Phantom, ui: &Ui, width: f32) -> Fitted {
    layout::fit(width - layout::TOGGLE, s.prefs.order(), s.prefs.hidden(), s.prefs.width(Column::Name).is_none(), |c| dragged(s, ui, c))
}

/// How wide Status is as its longest current word, or as "Unchecked", the longest a quick check shows: one
/// moves no column. Each word is measured once, however many torrents show it.
fn longest_status(s: &Phantom, ui: &Ui) -> f32 {
    let least = ui.cell_width(display::status(&Status::Unchecked)).max(ui.header_width(Column::Status.title()));
    let short = space::short_ones(s);
    let shown: BTreeSet<(&str, bool)> = s.torrents.iter().map(|t| (status_word(s, t), short.contains(&t.id))).collect();
    #[cfg(test)]
    MEASURED.set(MEASURED.get() + shown.len());
    shown.into_iter().map(|(word, short)| ui.cell_width(word) + if short { SPACE_ICON } else { 0.0 }).fold(least, f32::max).ceil()
}

#[cfg(test)]
thread_local! {
    /// How many status words were measured for the column's width.
    pub static MEASURED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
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
    // The table's own resize handles are off: the edges are the list's ([`titles`]), which keep the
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
    let [ids, rows, cells] = [(); 3].map(|()| left.clone());
    let table = Table::new_static(move |_: &Phantom| count, move |_, i| Cow::Owned(ids[i].0.torrent.id.to_string()));
    let columns = columns(s, ui, fitted);
    let table = ui.rows(
        table,
        &columns,
        move |ui, s, i| lit(s, ui, rows[i].0.torrent.id, rows[i].0.row),
        move |ui, s, i, column| cell(s, ui, &cells[i].0.torrent, column),
        move |_, i, row| row.live_offset(&left[i].1),
    );
    ui.table_leaving(s, table, columns)
}

/// Torrent `t`'s cell in `column`.
fn cell(s: &Phantom, cui: &Ui, t: &TorrentInfo, column: &str) -> El {
    let id = t.id;
    let content = match (column, t.content) {
        (TOGGLE_ID, _) => {
            // Drawn alone as the pointer comes to its row or leaves it ([`hover`]).
            let (ui, t, alone) = (cui.clone(), t.clone(), cui.local::<RetainedRegion>(&toggle_key(id)));
            let toggle = row().w_full().h_full().center();
            let toggle = toggle.retained(&alone.borrow(), move |s, _| layout_toggle(s, &ui, &t));
            return cui.cell(toggle, Align::Center);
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
            (None, Some(reason)) => explained(cui, status_word(s, t), &t.status, reason),
            // Moving, what's copied of what it copies, on hover (#24).
            (None, None) => match display::move_progress(&t.status) {
                Some(copied) => explained(cui, status_word(s, t), &t.status, copied),
                None => status_text(cui, status_word(s, t), &t.status).in_cell(),
            },
        },
        ("progress", _) => super::progress::torrent_bar(cui, t),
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
    let table = Table::new(
        |s: &Phantom| &s.table,
        |s: &mut Phantom| &mut s.table,
        |s: &Phantom| s.torrents.len(),
        |s: &Phantom, i| Cow::Owned(s.torrents[i].id.to_string()),
    )
    .name("Torrents");
    let hui = Rc::new(ui.clone());
    let columns = columns(s, ui, fitted);
    let table = ui
        .rows(
            table,
            &columns,
            // The row as the look's style draws a Highlight round its cells (ADR 0016). Its wiring puts on the
            // whole row, its padding and the gaps between cells too: a right-click opens its menu
            // (VoiceOver's Show Context Menu as well), and the pointer on it strengthens its toggle.
            move |ui, s: &Phantom, i| {
                let id = s.torrents[i].id;
                let key = id.to_string();
                let menu = PointerHandler::new(move |s: &mut Phantom, press: rune::PointerEvent, tx: &mut Tx| {
                    row_menu::open(s, id, press.window(), tx)
                });
                let hui = hui.clone();
                let hovered = BoolHandler::new(move |s: &mut Phantom, inside, tx: &mut Tx| hover(s, &hui, id, inside, tx));
                lit(s, ui, id, i)
                    .nth("torrents", i)
                    .out_of(s.torrents.len())
                    .cursor(s.screen.list_focus.marks(s.table.cursor(), &key, i, s.torrents.iter().map(|t| t.id.to_string())))
                    .on_menu(menu)
                    .on_hover(hovered)
            },
            |ui, s, i, column| cell(s, ui, &s.torrents[i], column),
            move |_, i, row| match (&way, &pushed) {
                (Some(way), _) => way.row(i, row),
                (None, Some(pushed)) => row.live_offset(pushed),
                (None, None) => row,
            },
        )
        // Double-click (which selects its row first), or Return: Open, for the one torrent
        // selected, never the cursor's with several selected.
        .on_open(|s: &mut Phantom, _, _| crate::shortcuts::open_by_return(s))
        .on_select(|s: &mut Phantom, _, _| follow_selection(&mut *s.service, &s.table, &s.torrents, &mut s.pane));
    let titles = titles(s, ui, fitted, width - layout::TOGGLE);
    // A right-click on the header (the rows have their own menu) lists the columns.
    ui.table(s, &s.table, table, columns, titles)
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

/// What the list's titles do that Files' don't: a drag moves a column, and a drag of an
/// edge ([`resize_handle`], not Status's: as wide as its longest word) moves that edge under the pointer, the
/// columns left of it staying and those right of it shifting; room that frees at the right end
/// stays empty until a hidden column fits whole. All kept when let go; a double-click on an edge puts it back
/// (Name: to taking the rest).
fn titles(s: &Phantom, ui: &Ui, fitted: &Fitted, width: f32) -> Titles<Phantom> {
    let fixed: f32 = fitted.iter().filter_map(|(_, w)| *w).sum();
    let rest = width - ui.spacing().row_step - fixed;
    let spans: Vec<(Column, f32)> = fitted.iter().map(|(c, w)| (*c, w.unwrap_or_else(|| rest.max(dragged(s, ui, *c))))).collect();
    // Name's drawn width while it takes the rest: another column's drag fixes it there.
    let name = fitted
        .iter()
        .find(|(c, w)| *c == Column::Name && w.is_none())
        .and_then(|_| spans.iter().find(|(c, _)| *c == Column::Name))
        .map(|(_, w)| *w);
    let shown: Vec<Column> = spans.iter().map(|(c, _)| *c).collect();
    let (all, [left, _], eui) = (spans.clone(), ui.table_ends(), ui.clone());
    Titles::new("table", |s: &mut Phantom| &mut s.table, |s, column, dir, _| sort(&mut s.torrents, column, dir))
        .movable(move |s, column, to| {
            let Some(c) = Column::from_id(column) else { return };
            match to {
                ColumnMove::To(x) => s.prefs.move_to(c, &shown, layout::drop_index(&all, c, x - left)),
                ColumnMove::Dropped => s.prefs.end_move(false),
                ColumnMove::Cancelled => s.prefs.end_move(true),
            }
        })
        .edge(move |column| {
            let at = spans.iter().position(|(c, _)| c.id() == column && *c != Column::Status)?;
            let (c, drawn) = spans[at];
            let before: f32 = spans[..at].iter().map(|(_, w)| w).sum();
            let bounds = declared(&eui, c);
            Some(resize_handle(c, drawn, width - before, (bounds.clamp(0.0), bounds.clamp(f32::MAX)), name))
        })
}
/// The drag target on a column's right edge, in the room the table's own handle took: the column is at `drawn` points as the drag starts, and goes where the pointer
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
