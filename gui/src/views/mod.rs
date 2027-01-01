//! The window's contents: what's shown and which actions exist, drawn through `ui`. Handlers
//! reach the service through `s.service`; the model helpers they call take only the pieces they
//! use.

mod clash;
pub(crate) mod columns_menu;
pub(crate) mod details;
mod empty;
pub(crate) mod file_lines;
pub(crate) mod file_menu;
pub(crate) mod folders;
pub(crate) mod main_menu;
pub(crate) mod notices;
mod open_many;
pub(crate) mod palette;
pub(crate) mod pane_motion;
pub(crate) mod paths;
mod progress;
mod replace;
pub(crate) mod row_menu;
pub(crate) mod row_motion;
pub(crate) mod sentences;
pub mod settings;
mod space;
pub mod status_bar;
pub(crate) mod table;
pub(crate) mod toolbar;
mod unavailable;

use client::display;
use proto::TorrentInfo;
use rune::{Cx, Drag, El, Phase, Tx, col, el, row};

pub(crate) use details::{Shape as PaneShape, details_pane};

use crate::model::layout::{self, Column};
use crate::model::{AddFailure, Phantom, add, add_files, shown_torrent};
use crate::service::AddRequest;
use crate::style::theme::Appearance;
use crate::ui::{PanelPlace, Ui};

/// Whether a list has the focus, and whether the keyboard put it there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ListFocus {
    #[default]
    Away,
    Pointer,
    Keyboard,
}

impl ListFocus {
    pub fn new(focused: bool, keyboard: bool) -> Self {
        match (focused, keyboard) {
            (false, _) => Self::Away,
            (true, false) => Self::Pointer,
            (true, true) => Self::Keyboard,
        }
    }

    /// Whether the row `key`, the list's `i`th, is marked as where the keys move from: the
    /// cursor's row while the list has the focus. With the cursor on no row (`rows` are the list's),
    /// the keyboard's focus shows on the first, selecting nothing.
    pub fn marks(self, cursor: Option<&str>, key: &str, i: usize, mut rows: impl Iterator<Item = String>) -> bool {
        self != Self::Away && (cursor == Some(key) || self == Self::Keyboard && i == 0 && !rows.any(|row| Some(row.as_str()) == cursor))
    }
}

/// What only the views keep of the main window, between frames: none of it is the model's to
/// decide (#789). [`Phantom::screen`] holds it.
#[derive(Default)]
pub struct Screen {
    /// The torrent whose row the pointer is on, for its toggle's strength (#33).
    pub hot: Option<proto::TorrentId>,
    /// The list's height as last laid out: when it changes (the pane opens, the window shrinks),
    /// the selected row is scrolled back into view.
    pub list_height: f32,
    /// The details pane as last drawn, there or not, and how far the list was scrolled as that changes ([`follow_pane`]).
    pub pane_shown: std::cell::Cell<bool>,
    pub scrolled: f32,
    /// How far the rows were pushed as the pane landed, for the list to scroll by.
    pub pushed: std::rc::Rc<std::cell::Cell<Option<f32>>>,
    /// The torrents that came to the list or left it, for their rows' way ([`row_motion`]); and while some leave, how
    /// far the list is scrolled, for them to go with it.
    pub listed: row_motion::Listed,
    pub leaving: std::cell::RefCell<Option<std::rc::Rc<std::cell::Cell<f32>>>>,
    /// The columns the list last drew, for View ▸ Columns.
    pub drawn_columns: std::cell::RefCell<Vec<Column>>,
    /// The main menu's open submenus, while it's open.
    pub main_menu: main_menu::Subs,
    /// The row menu whose Move to ▸ or Copy ▸ is open, and which: its submenu shows while that menu is
    /// the one open.
    pub row_sub: Option<(crate::menu::Open, row_menu::Sub)>,
    /// The greyed item of the open menu that was pressed, by its id: its reason shows under it, as a
    /// greyed button's does, until the menu closes or opens again.
    pub menu_off: Option<String>,
    /// The file menu's open submenu, Priority ▸ or Copy ▸: it shows while that menu is the one open.
    pub file_sub: Option<file_menu::Sub>,
    /// The file list of the details pane has the focus, as it last said: ⌫ and ⌘⌫ are the files' then.
    pub files_focused: bool,
    /// How the torrent list and the Files list have the focus: its cursor's row is marked only while
    /// the list has it.
    pub list_focus: ListFocus,
    pub files_focus: ListFocus,
    /// An add sent by a click on Add is on its way. Once it's added the link field takes the focus
    /// if it's still on Add; wherever the person put it meanwhile, it stays. The answer may come
    /// in the click's own frame (Rune polls again right after a handler), so this is decided as
    /// it lands, not by a marker that would have to be drawn first.
    pub refocus_link: bool,
    /// The zoom this window last showed ([`crate::model::zoom::Applied`]).
    pub zoomed: crate::model::zoom::Applied,
    /// The details pane was opened (a click on its header, a drag of the divider) in a window too
    /// short to give it its least with the list's rows ([`layout::pane`]); it collapses again once
    /// the room is there.
    pub pane_opened: std::cell::Cell<bool>,
    /// The details pane showed a tab's body in the last frame: it was there, and not collapsed to
    /// its header.
    pub pane_tabbed: std::cell::Cell<bool>,
    /// What the window's blocks keep between frames ([`crate::ui::Ui::local`]).
    pub locals: crate::ui::Locals,
}

/// The window, in the look of the system's Appearance: the toolbar in the band, then the
/// list, the divider and the details pane, which share the room (#33), then the status bar.
pub fn view(s: &Phantom, cx: &mut Cx<Phantom>) -> El {
    // What the views built below offer, registered as they're built (#33).
    s.mounted.begin();
    let look = s.looks.borrow().shown(Appearance::of(cx.system_dark())).clone();
    s.screen.locals.begin();
    // Linux: the dock's icon is the half of the App icon this Appearance shows.
    crate::platform::dock_icon::appearance(cx.system_dark());
    let ui = &look.ui.in_window(&s.screen.locals);
    let sp = ui.spacing();
    cx.help_look(ui.help_look());
    ui.motion(cx);
    let zoom = s.screen.zoomed.factor(&s.zoom, cx.window_size(), cx.env().scale, crate::model::zoom::MAIN_MIN);
    cx.zoom(zoom);
    ui.in_room(cx.window_size());
    let mut overlays = Vec::new();
    // The room the list and the pane share: what the toolbar and the status bar leave of the window. Worked out,
    // not read as last laid out, which a resize would build the view a second time for.
    let window = cx.window_size();
    let status_room = [sp.foot + sp.s4, sp.s5];
    let status_line = cx.layout_with("status-panel", |[.., h]| h).map_or(sp.status_line, |h| h - status_room[0] - status_room[1]);
    let status_top = window.1 - status_room[1] - status_line;
    let [width, room] = [window.0 - 2.0 * sp.margin, status_top - status_room[0] - sp.toolbar - sp.under_toolbar];
    let fitted = table::fitted(s, ui, width);
    let shown: Vec<Column> = fitted.iter().map(|(c, _)| *c).collect();
    s.screen.drawn_columns.borrow_mut().clone_from(&shown);
    // With the service away the app doesn't know what it holds: the state, not an empty list.
    let connected = unavailable::connected(s);
    let mut piece = None;
    s.screen.pane_tabbed.set(false);
    if let Some(torrent) = shown_torrent(&s.table, &s.torrents, &s.pane).filter(|_| connected) {
        let files = torrent.content.map(|_| s.pane.details.as_ref().filter(|d| d.id == torrent.id).map_or(1, |d| d.files.len()));
        let header = details::header_room(ui);
        if layout::pane_most(room, sp.row, sp.divider) >= layout::pane_least(header, sp.row) {
            s.screen.pane_opened.set(false);
        }
        let opened = s.screen.pane_opened.get();
        let content = details::content(torrent, files, sp.row, ui.counts());
        let pane_at = |dragged, opened| layout::pane_with(room, content, dragged, s.torrents.len(), opened, header, sp.divider);
        let pane = pane_at(s.prefs.dragged(), opened);
        // How tall the divider can make it: a pane whose content is short stops at that.
        let least = layout::pane_least(header, sp.row);
        let limits = [least, layout::pane_most(room, sp.row, sp.divider).max(least)];
        let [least, most] = limits.map(|to| pane_at(Some(to), true).height);
        let further = [pane.height < most - 0.01, pane.height > least + 0.01];
        s.screen.pane_tabbed.set(pane.header != layout::Header::Collapsed);
        let shape = PaneShape { header: pane.header, width, height: pane.height };
        // Keyed by the torrent: another one's pane takes this marker away, and the focus that was
        // in the pane (its files, its Rename field, Copy on Info) goes to the list's selected row
        // instead of nowhere (#364). Focus elsewhere, and a pane that stays, are left alone. Gone already
        // while a Rename… field waits for its torrent's pane, or the field's own focus would go too (#1676).
        let marker = el().key(format!("pane-of-{}", torrent.id)).w(0.0).h(0.0).focus_return("table");
        let marker = (!s.rename.waits).then_some(marker);
        let gap = divider(ui, pane.height, limits, further);
        let details = (look.screens.details)(s, ui, torrent, shape).h(pane.height).children(marker);
        piece = Some((col().key("pane-piece").w_full().child(gap).child(details), sp.divider + pane.height));
        // Under the rename field, while what was typed in it isn't a name, until the next keystroke.
        if let Some(why) = s.rename.note().filter(|_| s.rename.editing(torrent.id)) {
            ui.tooltip_under("rename-note", details::RENAME_FIELD, client::display::name_problem(why), &mut overlays);
        }
        // Under a file's Rename… field, the same (#358).
        if let Some(why) = s.placing.rename.as_ref().filter(|r| r.id == torrent.id).and_then(|r| r.note()) {
            ui.tooltip_under("file-rename-note", details::FILE_RENAME_FIELD, sentences::note(&why), &mut overlays);
        }
    }
    let chosen = s.torrents.iter().position(|t| s.table.cursor() == Some(t.id.to_string().as_str()));
    let (scrolled, room_for_rows) = (s.screen.scrolled, room - sp.table_header);
    // One out of sight is the table's to scroll to.
    let seen = |foot: &f32| (scrolled..=scrolled + room_for_rows + sp.row).contains(foot);
    let keep = piece.as_ref().and(chosen).map(|i| (i + 1) as f32 * sp.row).filter(seen);
    let rows = pane_motion::Rows { scrolled, tall: s.torrents.len() as f32 * sp.row, room: room_for_rows, keep };
    s.screen.pane_shown.set(piece.is_some());
    let motion = pane_motion::follow(ui, piece.as_ref().map(|(_, h)| *h), rows, &s.screen.pushed);
    let slot = pane_motion::slot(ui, piece, &motion);
    // Not while the service is away: once it's back, the list begins anew.
    let on_their_way = connected.then(|| {
        let seen = if s.screen.list_height > 0.0 { s.screen.list_height - sp.table_header } else { room_for_rows };
        let list = || row_motion::List { row: sp.row, width, seen, scrolled };
        row_motion::follow(ui, &s.screen.listed, &s.torrents, motion.pushed.as_ref(), list)
    });
    let (on_their_way, rows_instant) = on_their_way.unwrap_or_default();
    let leaving = on_their_way.as_ref().is_some_and(|m| !m.leaving().is_empty());
    *s.screen.leaving.borrow_mut() = on_their_way.as_ref().filter(|_| leaving).map(|m| m.scrolled());
    // The last one is still seen leaving.
    let listed = !s.torrents.is_empty() || leaving;
    // The look's own picture of a list with nothing to show: over it, still, while it leaves.
    let picture = empty::picture(s, &ui.on(crate::ui::Ground::Panel), connected && listed, [width, room]);
    let list = if ui.draws_nothing() && !(connected && listed) {
        list_panel(ui, false, None, |_| el().w_full().h_full().key("nothing-listed"))
    } else if !connected {
        list_panel(ui, false, None, |ui| unavailable::state(s, ui))
    } else if !listed {
        list_panel(ui, false, None, empty::empty)
    } else {
        list_panel(ui, true, motion.pushed.as_ref().map(|_| room), |ui| {
            table::torrent_table(s, ui, &fitted, width, motion.pushed.as_ref(), on_their_way.as_ref())
        })
    };
    let list = list.children(picture).children((connected && listed).then(|| ui.focus_goes_nowhere()));
    let body = col().key("body").w_full().grow(1.0).min_h(0.0).mt(sp.under_toolbar).px(sp.margin).child(list).children(slot);
    // A pane at rest that changes its height, and the list with it, moves as Rune has it.
    let body = if motion.instant || rows_instant { body.instant_changes() } else { body };
    // The band is as tall as the look's toolbar, where the OS's frame follows the view (Linux).
    cx.set_titlebar(crate::ui::titlebar(sp.toolbar, zoom));
    let ends = crate::platform::band::Ends::of(&*s.frame, cx);
    let inset = cx.titlebar_inset();
    // The band's room; its buttons as last laid out.
    let band = toolbar::Band {
        width: window.0,
        ends,
        add: cx.layout_size("add-focus").map_or(50.0, |[w, _]| w),
        add_file: cx.layout_size("add-file").map_or(84.0, |[w, _]| w),
        menu: cx.layout_size(main_menu::BUTTON).map_or(32.0, |[w, _]| w),
        edge: sp.s6,
        gap: sp.toolbar_gap,
    };
    let menu = ends.menu.then(|| main_menu::button(s, ui, &mut overlays));
    let toolbar = toolbar::toolbar(s, ui, band, menu, &mut overlays);
    // The room above the status bar for its popover, from where it was last drawn: under the
    // toolbar, and under the message by Add while it's shown, which the popover never covers.
    let under = |key: &str| cx.layout_with(key, |[_, y, _, h]| y + h);
    let top = under("toolbar").into_iter().chain(under("add-note-content")).fold(inset, f32::max);
    // The totals are in the middle of their line.
    let totals = status_top + (status_line - cx.layout_with("totals", |[.., h]| h).unwrap_or(status_line)) / 2.0;
    let room = totals - (sp.tail + 4.0) - top - sp.s1;
    let status = ui.panel("status-bar", PanelPlace::Foot, false, |ui| {
        let bar = status_bar::status_bar(s, ui, width - 2.0 * sp.foot_ends, room, &mut overlays);
        row().key("status-panel").w_full().px(sp.margin + sp.foot_ends).pt(status_room[0]).pb(status_room[1]).child(bar)
    });
    // What a style draws past their boxes: a button's over a panel's, a panel's over the status bar's.
    let page =
        ui.page("app", [toolbar.paint_order(2), body.paint_order(1), status.paint_order(if motion.pushed.is_some() { 2 } else { 0 })]);
    // Last: a menu is modal, and takes what's drawn after it into its own focus.
    let window = Some(window);
    row_menu::overlay(s, ui, window, &mut overlays);
    file_menu::overlay(s, ui, window, &mut overlays);
    columns_menu::overlay(s, ui, window, &shown, &mut overlays);
    (look.screens.palette)(s, ui, window, &mut overlays);
    clash::overlay(s, ui, window, &mut overlays);
    open_many::overlay(s, ui, window, &mut overlays);
    folders::overlay(s, ui, window, &mut overlays);
    replace::overlay(s, ui, window, &mut overlays);
    // On the root, where Rune routes window-level pastes and drops: drop .torrent files
    // anywhere, or paste a magnet link with no field focused.
    // Any key the window sees before a field takes it, a pointer press and the window losing focus
    // end a tap of Alt (the main menu's).
    let root = ui
        .root(page, overlays)
        .on_key_preview(|s: &mut Phantom, ev: &rune::KeyEvent, _: &mut Tx| {
            main_menu::interrupt(s, ev);
            false
        })
        // A click, or Alt+Tab (Rune releases the held Alt as the window loses focus), is no tap.
        .on_any_press(|s: &mut Phantom, _, _, _| main_menu::cancel_tap(s))
        .on_window_focus(|s: &mut Phantom, focused, _| {
            if !focused {
                main_menu::cancel_tap(s);
            }
        });
    root.on_drop_files(|s: &mut Phantom, files, _| add_files(s, files)).accepts_extensions(&["torrent"]).on_paste(
        |s: &mut Phantom, pasted, _| match AddRequest::link(pasted) {
            Ok(request) => add(s, vec![request], Vec::new()),
            Err(problem) => add(s, Vec::new(), vec![AddFailure::not_a_link(pasted, problem)]),
        },
    )
}

/// The divider between the list and the pane, `height` tall now: a drag moves it between the `limits`, the
/// pane never under a one-line header over one file nor into the list's header and five rows (a drag
/// from a collapsed pane opens it at its least, over them); let
/// go, its height is kept (`gui.json`). `further` is whether the pane can still grow, and shrink.
///
/// A dragged height is whole pixels: between two, the pane's top and its height would round apart, and its
/// foot, which stays, would tremble.
fn divider(ui: &Ui, height: f32, [least, most]: [f32; 2], further: [bool; 2]) -> El {
    let to = move |d: &Drag, tx: &Tx| (((d.data - d.dy) * tx.scale()).round() / tx.scale()).clamp(least, most);
    ui.divider("divider", ui.spacing().divider, further, move |s: &mut Phantom, d: &mut Drag, tx: &mut Tx| match d.phase {
        Phase::Down => {
            d.data = height;
            s.screen.pane_opened.set(true);
        }
        Phase::Move => s.prefs.dragging = Some(to(d, tx)),
        Phase::Up if d.cancelled() => s.prefs.dragging = None,
        Phase::Up => s.prefs.set_pane_height(to(d, tx)),
    })
}

/// The list's panel round `content`, the torrent table if `table`. Where the look leaves room past
/// the list's edges ([`crate::style::Spacing::list_bleed`]), the table reaches that far past the
/// panel each side (its first and last columns are that room), and the panel clips nothing: the
/// table's own viewport, as wide as the table, clips the rows as they scroll.
fn list_panel(ui: &Ui, table: bool, tall: Option<f32>, content: impl FnOnce(&Ui) -> El) -> El {
    let bleed = if table { ui.table_room() } else { 0.0 };
    let panel = ui.panel("list", PanelPlace::Above, bleed > 0.0, |ui| {
        let content = content(ui);
        let content = match tall {
            Some(tall) => content.min_h(tall),
            None => content,
        };
        if bleed > 0.0 {
            let room = col().pin(Some(-bleed), Some(0.0), Some(-bleed), Some(0.0)).child(content);
            if tall.is_some() { room.clip_y() } else { room }
        } else {
            content
        }
    });
    let panel = panel.grow(1.0).min_h(0.0);
    // While the pane moves, the edge pushes the selected row, and a screen reader is told no place for what it cuts.
    if tall.is_some() { panel.a11y_clip() } else { panel.on_layout_tx(keep_selection_in_view) }
}

/// The list's height changed (the pane opened or was dragged, the window was resized, or it's the
/// first layout): the selected row is scrolled into view, if it isn't.
fn keep_selection_in_view(s: &mut Phantom, at: [f32; 4], tx: &mut Tx) {
    let height = at[3];
    if (height - s.screen.list_height).abs() < 0.5 {
        tx.live_only();
        return;
    }
    s.screen.list_height = height;
    if let Some(id) = s.table.cursor().filter(|id| s.table.is_selected(id)) {
        tx.scroll_into_view_in("table", id.to_owned());
    }
}

/// The poll's part in the details pane's way and the rows': as one is about to set off, how far the list is scrolled is read; once
/// the pane has landed, the list scrolls as far as its rows were pushed.
pub fn follow_pane(s: &Phantom, tx: &mut Tx) {
    const ROWS: &str = "table/viewport";
    if let Some(by) = s.screen.pushed.take() {
        tx.scroll_by_f64(ROWS, None, Some(-f64::from(by)));
    }
    let shown = unavailable::connected(s) && shown_torrent(&s.table, &s.torrents, &s.pane).is_some();
    if let Some(scrolled) = s.screen.leaving.borrow().clone() {
        tx.read_scroll_offset(ROWS, move |_: &mut Phantom, at, tx| {
            scrolled.set(at.map_or(0.0, |at| at.offset[1]));
            tx.live_only();
        });
    }
    if shown != s.screen.pane_shown.get() || s.screen.listed.changed() {
        tx.read_scroll_offset(ROWS, |s: &mut Phantom, at, tx| {
            s.screen.scrolled = at.map_or(0.0, |at| at.offset[1]);
            tx.live_only();
        });
    }
}

/// Why the torrent's status needs the user, if it says: "Drive MyDisk isn't connected", or the
/// error. The list shows it on hover, the details pane in its header.
fn status_reason(t: &TorrentInfo) -> Option<display::Sentence> {
    client::display::status_reason(t.display_name(), &t.status)
}

fn speed(bytes_per_sec: u64) -> Option<String> {
    (bytes_per_sec > 0).then(|| format!("{}/s", display::bytes(bytes_per_sec)))
}

/// What a speed's hover says: it more exactly ([`display::bytes_finer`]).
fn speed_finer(bytes_per_sec: u64) -> Option<String> {
    display::bytes_finer(bytes_per_sec).map(|finer| format!("{finer}/s"))
}

/// `el`, a size as a cell shows it, with `finer` on hover in place of its own words.
fn saying_finer(el: El, finer: Option<String>) -> El {
    match finer {
        Some(finer) => el.help(finer),
        None => el,
    }
}

/// What a press on a greyed item of the open menu does: its reason shows under it, as a greyed button's does.
fn why_off(s: &Phantom) -> crate::ui::WhyOff<'_, Phantom> {
    crate::ui::WhyOff { shown: s.screen.menu_off.as_deref(), press: |s, id| s.screen.menu_off = Some(id.to_owned()) }
}
