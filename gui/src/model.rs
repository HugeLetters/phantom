//! The app's state, [`Phantom`], and what actions do to it: applying the service's live data and
//! answering its commands, reading
//! the selection, adding (into the default destination, or asking for one when there's none), removing and
//! deleting, sorting, and the details pane of the one selected torrent with its files' priorities.
//! No drawing; views call these. Each helper takes only the pieces it uses.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use client::{LinkProblem, display};
use proto::{AbsolutePath, Action, Added, Details, File, Priority, TorrentCommand, TorrentId, TorrentInfo};
use rune::{FileDialogOptions, TextEdit, Tx};
use rune_kit::{SortDir, TableState};

use crate::bar::Bar;
use crate::menu::{Event, Menu, Open as MenuOpen};
use crate::notice::{Listing, Notice, NoticeAction};
use crate::pane::{self, DetailsPane};
use crate::platform::OpenRefusal;
use crate::platform::{Desktop, Shown};
use crate::service::{AddError, AddRequest, Connection, Done, Live, Service};
use crate::style::theme::Looks;
use crate::windows::{Inbox, Link, Shared, Which, Window};
use client::display::undo::UndoOff;
use proto::Leave;
use undone::Undos;

pub mod copying;
pub mod layout;
pub mod moving;
pub mod opening;
pub mod palette;
pub mod picker;
pub mod placing;
pub mod recent;
pub mod renaming;
pub mod replacing;
pub mod restoring;
pub mod retry;
pub mod settings;
pub mod undone;
pub mod zoom;

use settings::SettingsWindow;

pub struct Phantom {
    pub service: Box<dyn Service>,
    /// Brings the main window back: for a link opened while it's closed, the Dock icon, Window ▸
    /// Phantom.
    pub window: Window,
    pub torrents: Vec<TorrentInfo>,
    /// Rows are keyed by torrent id.
    pub table: TableState,
    pub magnet: TextEdit,
    /// What Add's popover says, until the field's text changes: why the text can't be added, or
    /// why the add failed.
    pub add_note: Option<AddNote>,
    /// Where Open and Reveal in Finder go.
    pub desktop: Box<dyn Desktop>,
    /// How Restart starts the app again.
    pub relauncher: Box<dyn crate::platform::Relauncher>,
    /// Whether a relaunch has started: Restart then does nothing more until the app has quit.
    pub relaunching: bool,
    /// What the last look at the disk found, for Open and Reveal ([`Looked`]).
    pub looked: Looked,
    /// Which menu is open.
    pub menu: Menu,
    pub connection: Connection,
    /// What the status bar tells.
    pub bar: Bar,
    pub pane: DetailsPane,
    pub adds: Adds,
    /// The Settings window (#257), which has the sheet and the App icon.
    pub settings: Link<SettingsWindow>,
    /// What Settings posted here.
    pub inbox: Inbox<Phantom>,
    /// The window in front, which keys go to.
    pub front: Which,
    /// What Settings last told of itself: whether it shows, and its field, palette and editing.
    pub settings_told: settings::Told,
    /// The current theme, and the look each Appearance shows: Settings' too.
    pub looks: Shared<Looks>,
    /// The zoom of both windows ([`zoom`]), and the one this window last showed.
    pub zoom: Shared<zoom::Zooms>,
    /// The `(epoch, version)` of the snapshot the list and the pane are from: an older one, from
    /// another connection or from before the service restarted, is dropped.
    pub latest: (u64, u64),
    /// The service's settings reset at its start, as last told, so it's told of once.
    pub service_reset: Vec<String>,
    /// Where the service kept the torrents' database aside, as last told, so it's told of once.
    pub service_records_set_aside: Option<std::path::PathBuf>,
    /// The names of the torrents whose records the service couldn't read, as the last snapshot said.
    pub service_records_unreadable: Vec<Option<String>>,
    /// The files saved under other names that the last snapshot told of.
    pub service_saved_as: Vec<proto::SavedAs>,
    /// The disks torrents still need space on, as the latest snapshot has them.
    pub volumes: Vec<proto::Volume>,
    /// Why the default destination can't be reached, as the latest snapshot says (#209): Settings'
    /// row shows it as it changes, told each time it does.
    pub default_unavailable: Option<proto::Unavailable>,
    /// Why peers on the internet likely can't connect, as the latest snapshot says (#9):
    /// [`Phantom::hard_to_reach`] while that's to be shown.
    pub unreachable: Option<proto::HardToReach>,
    /// The service's undo stack, as the latest snapshot has it: whether a notice's Undo is on.
    pub undo: Vec<proto::Undoable>,
    /// What became of the entries that left it (#200).
    pub undos: undone::Undos,
    /// Why a notice's action is off, once it was pressed while off: shown under it.
    pub why_off_note: Option<display::Sentence>,
    /// The torrents an undo is putting back, timed for their Restoring status (#468).
    pub restoring: restoring::Restoring,
    /// The changes ⌘Z takes back, torrent actions and settings changes in one list (#221, #255).
    pub changes: crate::changes::Changes,
    /// Move to…: the folder picker, the clash check and the clash dialog of the Move asked about,
    /// and the Moves waiting their turn (#24, #270, #788).
    pub moving: moving::Moving,
    /// The dialog Resume asks in at Files don't match (rule 4).
    pub replacing: replacing::Replacing,
    /// The dialog that asks before many items are opened at once, while it's up.
    pub open_many: Option<opening::OpenMany>,
    /// A torrent's name being edited in its row (#331).
    pub rename: renaming::Rename,
    /// Move to Folder…'s list and a file's Rename… field (#358).
    pub placing: placing::Placing,
    /// The command palette (⌘P, #33).
    pub palette: palette::Palette,
    /// The commands the screen shown offers, as its views registered them (#33).
    pub mounted: crate::commands::Mounted,
    /// The columns hidden and the pane's dragged height, kept in `gui.json` (#33).
    pub prefs: layout::WindowPrefs,
    /// The folders torrents were last moved to, for Move to ▸ (#87).
    pub recent: recent::RecentFolders,
    /// The service's default folder, as its settings last said: Move to ▸'s first.
    pub default_folder: Option<proto::AbsolutePath>,
    /// The service's settings as last told, in a snapshot or an answer: the palette's values
    /// (#434). `None` until the first.
    pub service_settings: Option<proto::Settings>,
    /// How the OS frames the window, its band with it: where the window buttons are, and whether
    /// the band has the main menu (`platform::band`).
    pub frame: Box<dyn crate::platform::band::WindowFrame>,
    /// What only the views keep of the main window: the row under the pointer, the list's height and
    /// columns as drawn, the main menu's submenus and Move to ▸'s, where the focus is (#789).
    pub screen: crate::views::Screen,
}

/// One batch of adds made with no control in the window (files dropped on it or opened from
/// Finder, a magnet clicked in a browser) in which some failed: "Couldn't add 2 of 5". The
/// batch stays one error notice, its list as the view.
#[derive(Debug, Clone, PartialEq)]
pub struct FailedAdds {
    /// How many were in the batch.
    pub total: usize,
    pub failed: Vec<AddFailure>,
}

impl FailedAdds {
    /// The entry as a [`Notice`]: "Couldn't add 2 of 5", and each failure as its view.
    pub fn notice(&self) -> Notice {
        let list = Listing::of_entries(self.failed.iter().map(|f| (f.what.as_str(), &f.why)));
        let again: Vec<Asked> = self.failed.iter().filter_map(|f| f.request.clone()).collect();
        let actions = if again.is_empty() { Vec::new() } else { vec![retry::add(again)] };
        Notice { more: Some(list), ..Notice::error(display::torrents::adds_failed(self.failed.len(), self.total)) }.with_actions(actions)
    }
}

/// An add that failed: the file or link, and why.
#[derive(Debug, Clone, PartialEq)]
pub struct AddFailure {
    pub what: String,
    pub why: display::notice::Reason,
    /// What was asked of the service, if it was: Try again sends it again.
    pub request: Option<Asked>,
}

/// An add as it was asked of the service.
#[derive(Debug, Clone, PartialEq)]
pub struct Asked {
    pub request: AddRequest,
    /// The folder chosen for it; `None`: the default one.
    pub to: Option<AbsolutePath>,
    /// The field sent it, and empties once it's added.
    pub by_field: bool,
}

impl AddFailure {
    pub fn refused(request: &AddRequest, why: OpenRefusal) -> Self {
        Self { what: what(request), why: why.words().into(), request: None }
    }

    /// The link `text`, handed to the app from outside, refused for `why`.
    pub fn refused_link(text: &str, why: OpenRefusal) -> Self {
        Self { what: text.trim().to_owned(), why: why.words().into(), request: None }
    }

    /// `text` isn't a link Add accepts.
    pub fn not_a_link(text: &str, problem: LinkProblem) -> Self {
        Self { what: text.trim().to_owned(), why: display::torrents::link_problem(problem).into(), request: None }
    }
}

/// The file's name, or the link, as a note names an add.
fn what(request: &AddRequest) -> String {
    match request {
        AddRequest::File(path) => path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned(),
        AddRequest::Link { text, .. } => text.clone(),
    }
}

/// Add's tooltip: why the field's text can't be added, about the text as it was when it arose.
/// What the service answers (a refusal, "No peers have this torrent") is a notice, as any failed
/// add's: this is only what's known before anything is sent.
#[derive(Clone)]
pub struct AddNote {
    pub text: String,
    pub message: String,
}

impl AddNote {
    /// Why the text can't be added.
    pub fn about(field: &TextEdit, message: impl Into<String>) -> Self {
        Self { text: field.text.clone(), message: message.into() }
    }
}

/// Adds the service refused for want of a destination, waiting for the folder picker: one at a
/// time. Each entry is one action's torrents (several files dropped together), which get one
/// destination.
#[derive(Default)]
pub struct Adds {
    /// Which add is asked about and which wait ([`picker`]); each is a ticket for one in `parked`.
    queue: picker::State,
    /// The add the open picker was opened for.
    open: Option<picker::Ticket>,
    next_ticket: picker::Ticket,
    /// What each add in the queue stands for, until its picker opens.
    parked: BTreeMap<picker::Ticket, Waiting>,
}

impl Adds {
    /// An add the service refused for want of a destination goes last in the queue.
    fn refused(&mut self, waiting: Waiting) {
        let ticket = self.next_ticket;
        self.next_ticket += 1;
        self.parked.insert(ticket, waiting);
        let event = picker::Event::Command(picker::Command::Refused(ticket));
        self.queue = picker::decide(&self.queue, &event).expect("a ticket is new");
    }

    /// The picker answered the add it asked about.
    fn answered(&mut self, answer: picker::Observed) {
        self.open = None;
        if let Ok(queue) = picker::decide(&self.queue, &picker::Event::Observed(answer)) {
            self.queue = queue;
        }
    }
}

/// An add waiting for a destination. Its batch goes on with it, so the whole batch is told of
/// once, when the last of it is answered.
struct Waiting {
    requests: Vec<AddRequest>,
    batch: Batch,
}

type OnAdded = Done<Vec<Result<Added, AddError>>>;

/// What one action's adds have come to so far. Its failures are told of together, once none of
/// it waits for a destination any more.
struct Batch {
    /// The link the field sent, if this is the field's add: the field answers for it.
    field: Option<String>,
    /// Answered so far, or refused before reaching the service.
    total: usize,
    failed: Vec<AddFailure>,
}

impl Batch {
    /// A batch of adds with `refused` already failed before the service is asked.
    fn new(field: Option<String>, refused: Vec<AddFailure>) -> Self {
        Self { field, total: refused.len(), failed: refused }
    }

    /// What the service's answer to `requests`, asked into `to`, does to the batch.
    fn answer(self, requests: &[AddRequest], to: Option<AbsolutePath>) -> OnAdded {
        let requests = requests.to_vec();
        Box::new(move |s, results, tx| self.answered(s, &requests, to, results, tx))
    }

    /// Each add that was added is told of in the status bar, the last one showing; those refused
    /// for want of a destination wait for the picker, as one. The field's own add, while the
    /// field still holds its link, empties the field once added; a failure, the field's too, goes
    /// to the batch's notice, the link staying in the field to try again.
    fn answered(
        mut self,
        s: &mut Phantom,
        asked: &[AddRequest],
        to: Option<AbsolutePath>,
        results: Vec<Result<Added, AddError>>,
        tx: &mut Tx,
    ) {
        let holds = self.field.as_deref().is_some_and(|link| s.magnet.text.trim() == link);
        let mut requests = Vec::new();
        for (request, result) in asked.iter().zip(results) {
            match result {
                Ok(added) => {
                    self.total += 1;
                    if holds {
                        s.magnet.clear();
                        // Add, off now that the field is empty, can't keep the focus a click on
                        // it left there: the field takes it, unless the person moved it meanwhile.
                        if std::mem::take(&mut s.screen.refocus_link) && tx.focus_within("add-focus") {
                            tx.focus("magnet-field", tx.focus_visible());
                        }
                    }
                    let added = show_added(&mut s.table, &added, tx);
                    s.bar.tell(added);
                }
                Err(AddError::NoDestination(request)) => requests.push(request),
                Err(AddError::Failed(e)) => {
                    self.total += 1;
                    self.failed.push(AddFailure {
                        what: what(request),
                        why: display::torrents::add_failure(&e).into(),
                        request: Some(Asked { request: request.clone(), to: to.clone(), by_field: self.field.is_some() }),
                    });
                }
            }
        }
        if requests.is_empty() {
            self.finish(s);
        } else {
            s.adds.refused(Waiting { requests, batch: self });
            ask_destination(s, tx);
        }
    }

    /// Nothing of the batch is left to answer: its failures, if any, are reported as one entry.
    fn finish(self, s: &mut Phantom) {
        // The field refuses its own link, while it still holds it: pressing Add again is trying again.
        let refused = self.field.as_deref().is_some_and(|link| s.magnet.text.trim() == link);
        if let ([failed], true) = (&self.failed[..], refused)
            && failed.why.paths.is_empty()
            && ::thieves::option("PHANTOM_LINK") != "none"
        {
            s.add_note = Some(AddNote::about(&s.magnet, failed.why.text.as_str()));
            return;
        }
        if !self.failed.is_empty() {
            s.bar.tell(FailedAdds { total: self.total, failed: self.failed }.notice());
        }
    }
}

impl Phantom {
    pub fn new(service: Box<dyn Service>) -> Self {
        Self {
            service,
            window: Window::none(),
            torrents: Vec::new(),
            table: TableState::new().multi_select(true),
            magnet: TextEdit::new(""),
            add_note: None,
            // Opens nothing, so a test or a headless run never launches an app: the real app
            // brings the system's.
            desktop: Box::new(Shown::default()),
            relauncher: Box::new(crate::platform::Relaunched::default()),
            relaunching: false,
            looked: Looked::default(),
            menu: Menu::Closed,
            connection: Connection::Connecting,
            bar: Bar::default(),
            pane: DetailsPane::new(),
            adds: Adds::default(),
            settings: crate::windows::detached(),
            inbox: crate::windows::link(|| {}).1,
            front: Which::Main,
            settings_told: Default::default(),
            looks: Shared::default(),
            zoom: Shared::default(),
            latest: (0, 0),
            service_reset: Vec::new(),
            service_records_set_aside: None,
            service_records_unreadable: Vec::new(),
            service_saved_as: Vec::new(),
            volumes: Vec::new(),
            default_unavailable: None,
            unreachable: None,
            undo: Vec::new(),
            undos: undone::Undos::default(),
            why_off_note: None,
            restoring: Default::default(),
            changes: crate::changes::Changes::default(),
            moving: Default::default(),
            replacing: Default::default(),
            open_many: None,
            rename: Default::default(),
            placing: Default::default(),
            palette: Default::default(),
            mounted: Default::default(),
            prefs: layout::WindowPrefs::default(),
            recent: Default::default(),
            default_folder: None,
            service_settings: None,
            frame: crate::platform::band::os(),
            screen: Default::default(),
        }
    }

    pub fn apply(&mut self, mut live: Live) {
        let reach = self.hard_to_reach();
        // The settings go by their own count, whatever the torrents' are.
        if let Live::Snapshot(snapshot) = &mut live
            && let Some(configured) = snapshot.settings.take()
        {
            self.default_folder = configured.settings.default_destination.clone();
            crate::changes::observe(self, configured);
        }
        // Then the undo stack, from any snapshot (the machine keeps the newest), whatever it was
        // built for: of another client's settings change and torrent action in one snapshot, the
        // setting counts as the older (ADR 0008).
        if let Live::Snapshot(snapshot) = &live {
            crate::changes::observe_stack(self, (snapshot.epoch, snapshot.version), &snapshot.undo);
        }
        match live {
            // One the app has a later one of, from another connection or an earlier run.
            Live::Snapshot(snapshot) if (snapshot.epoch, snapshot.version) < self.latest => {}
            // Built for other torrents than the app asked for: its silence on the pane's says
            // nothing of them. One for these comes at once.
            Live::Snapshot(snapshot) if !same(&snapshot.watching, &self.pane.watched()) => {}
            Live::Snapshot(snapshot) => {
                if snapshot.epoch != self.latest.0 {
                    self.screen.listed.begin();
                }
                self.latest = (snapshot.epoch, snapshot.version);
                if snapshot.start.reset != self.service_reset {
                    self.service_reset = snapshot.start.reset.clone();
                    if let Some(notice) = settings::reset_notice(&snapshot.start.reset, "settings.json") {
                        self.bar.tell(notice);
                    }
                }
                if snapshot.start.records_set_aside != self.service_records_set_aside {
                    self.service_records_set_aside = snapshot.start.records_set_aside.clone();
                    if let Some(kept) = &snapshot.start.records_set_aside {
                        self.bar.tell(crate::notice::Notice::records_set_aside(kept));
                    }
                }
                if snapshot.start.records_unreadable != self.service_records_unreadable {
                    self.service_records_unreadable = snapshot.start.records_unreadable.clone();
                    for name in &snapshot.start.records_unreadable {
                        self.bar.tell(crate::notice::Notice::record_unreadable(name.as_deref()));
                    }
                }
                // Each is told of once; a run of the engine starts with none.
                for saved in snapshot.saved_as.iter().filter(|saved| !self.service_saved_as.contains(saved)) {
                    self.bar.tell(crate::notice::Notice::saved_as(saved));
                }
                self.service_saved_as = snapshot.saved_as;
                let before = std::mem::replace(&mut self.torrents, snapshot.torrents);
                self.volumes = snapshot.volumes;
                let left = self.undos.observe(&snapshot.left);
                if snapshot.default_destination_unavailable != self.default_unavailable {
                    let unavailable = snapshot.default_destination_unavailable.clone();
                    self.settings.post(move |w, _| w.default_unavailable = unavailable);
                }
                self.default_unavailable = snapshot.default_destination_unavailable;
                self.unreachable = snapshot.hard_to_reach;
                // Off the stack with no word yet why: an undo under way, whoever asked (#200, #235).
                // Its notices leave now, as for one pressed here, and come back if it's refused.
                let undoing: Vec<u64> = self
                    .undo
                    .iter()
                    .map(|u| u.seq)
                    .filter(|q| !snapshot.undo.iter().any(|u| u.seq == *q) && self.undos.why(*q).is_none())
                    .collect();
                self.undo = snapshot.undo;
                if !undoing.is_empty() {
                    self.bar.undoing(undoing);
                }
                // What of a selection didn't come back, whoever undid it: told once, as the service says.
                for l in &left {
                    if let Leave::Undone { refused, .. } = &l.why {
                        for not in refused {
                            self.bar.tell(not_back_notice(not));
                        }
                    }
                }
                self.bar.left(left);
                if let Some((column, dir)) = self.table.sort() {
                    let column = column.to_owned();
                    sort(&mut self.torrents, &column, dir);
                }
                let listed = self.torrents.iter().map(|t| t.id).collect();
                let detailed = snapshot.details.iter().map(|d| d.id).collect();
                let seen = pane::machine::Event::Observed(pane::machine::Observed::Snapshot { listed, detailed });
                self.pane.state = pane::machine::decide(&self.pane.state, &seen);
                replacing::learn(self, &snapshot.details);
                self.show_details(snapshot.details, &before);
                self.screen.listed.hear(before, &self.torrents);
            }
            Live::Connection(connection) => {
                // The next service's to say.
                if !matches!(connection, Connection::Connected { .. }) {
                    self.unreachable = None;
                    self.screen.listed.begin();
                }
                self.connection = connection;
            }
        }
        if self.hard_to_reach() != reach {
            self.tell_reach();
        }
    }

    /// Tells Settings why it's hard to reach, as it's now: its Network page says so.
    pub fn tell_reach(&self) {
        let reach = self.hard_to_reach();
        self.settings.post(move |w, _| w.reach = reach);
    }

    /// Why it's hard to reach, while it is and the service is there to say so.
    pub fn hard_to_reach(&self) -> Option<proto::HardToReach> {
        self.unreachable.filter(|_| matches!(self.connection, Connection::Connected { .. }))
    }

    /// The pane shows the details of the torrent its machine says, out of `details`, from the
    /// snapshot just applied after `before`; another torrent's files and their selection go.
    fn show_details(&mut self, details: Vec<Details>, before: &[TorrentInfo]) {
        let Some(shown) = self.pane.state.shown() else { return self.pane.leave(before) };
        if self.pane.details.as_ref().is_none_or(|d| d.id != shown) {
            (self.pane.files, self.pane.left) = (DetailsPane::new().files, None);
        }
        self.pane.details = details.into_iter().find(|d| d.id == shown).map(|mut details| {
            if let Some((column, dir)) = self.pane.files.sort() {
                let column = column.to_owned();
                sort_files(&mut details, &column, dir);
            }
            details
        });
    }
}

/// The same torrents, in any order.
fn same(a: &[TorrentId], b: &[TorrentId]) -> bool {
    let set = |ids: &[TorrentId]| ids.iter().copied().collect::<std::collections::BTreeSet<_>>();
    set(a) == set(b)
}

/// What to tell the user about an add. A torrent that was already in the list gets selected and
/// scrolled to, instead of a second row.
pub(crate) fn show_added(table: &mut TableState, added: &Added, tx: &mut Tx) -> Notice {
    if added.already_existed {
        table.reveal(added.id.to_string(), tx);
    }
    let notice = Notice::new(display::torrents::added_line(added)).brief();
    let notice = if added.already_existed { notice.nothing_done() } else { notice };
    // A torrent without a name yet has nothing to list.
    match &added.name {
        Some(name) => notice.with_names(name.clone()),
        None => notice,
    }
}

pub fn selected_torrents(table: &TableState) -> Vec<TorrentId> {
    table.selected().filter_map(|id| id.parse().ok()).collect()
}

/// The selected torrents, in the list's order: what a command of the selection is told.
pub fn selection(s: &Phantom) -> Vec<TorrentId> {
    let selected = selected_torrents(&s.table);
    s.torrents.iter().filter(|t| selected.contains(&t.id)).map(|t| t.id).collect()
}

/// Those of `ids` that `action` does something to now, as the service says, in the list's order.
pub fn applying(torrents: &[TorrentInfo], ids: &[TorrentId], action: Action) -> Vec<TorrentId> {
    torrents.iter().filter(|t| t.actions.does(action) && ids.contains(&t.id)).map(|t| t.id).collect()
}

/// Which of Pause (❚❚) and Resume (▶) torrent `t`'s row toggle stands for (#33): Pause on one that
/// runs, Resume on one that's stopped, which starts a paused torrent and retries one in Error or
/// with files gone (Pause would do nothing to those, or stop what's wanted); one waiting on its
/// info or its drive pauses or resumes as it's wanted. Where the service lists neither (a torrent
/// whose destination is away, or whose info couldn't be fetched) it's what it would do next:
/// Resume for one the service says is wanted stopped (its Pause does nothing, being stopped
/// already), else Pause, which is also the guess where that isn't known. Whether a click does it is
/// [`crate::commands::row_toggle`]'s.
pub fn toggle_icon(t: &TorrentInfo) -> Action {
    use proto::Status::{
        Checking, DestinationUnavailable, Done, Downloading, Error, FetchingInfo, FilesDontMatch, MissingFiles, Moving, Paused, Seeding,
        Unchecked, WaitingForDrive, WaitingToMove,
    };
    let does = |a| t.actions.does(a).then_some(a);
    let next = match t.status {
        Paused | Done { .. } | Error { .. } | MissingFiles | FilesDontMatch | Unchecked => does(Action::Resume),
        FetchingInfo
        | Checking
        | Downloading
        | Seeding
        | DestinationUnavailable { .. }
        | WaitingForDrive
        | Moving { .. }
        | WaitingToMove { .. } => does(Action::Pause).or(does(Action::Resume)),
    };
    let stopped = matches!(t.actions.get(Action::Pause), proto::Answer::DoesNothing { why: proto::Why::AlreadyStopped });
    next.unwrap_or(if stopped { Action::Resume } else { Action::Pause })
}

/// A click on torrent `id`'s toggle: it alone is paused or resumed, whatever is selected, where
/// its command is offered for it ([`crate::commands::row_toggle`]).
pub fn toggle_row(s: &mut Phantom, id: TorrentId) {
    let Some(t) = s.torrents.iter().find(|t| t.id == id) else { return };
    match crate::commands::row_toggle(s, t) {
        (crate::commands::OnTorrents::Pause, crate::commands::Offer::Enabled) => command(&mut *s.service, &[id], TorrentCommand::Pause),
        (_, crate::commands::Offer::Enabled) => replacing::resume(s, &[id]),
        _ => {}
    }
}

/// Closes the open menu once there's nothing for it to list: the selection is gone. What it greys
/// while an undo puts the selection back counts (#468).
pub fn close_empty_menu(s: &mut Phantom) {
    let empty = match s.menu {
        Menu::Closed => return,
        Menu::Open(MenuOpen::Row { .. }) => crate::commands::on_torrents_offered(s).is_empty(),
        Menu::Open(MenuOpen::File { .. }) => crate::commands::on_files_offered(s).is_empty(),
        Menu::Open(MenuOpen::Columns { .. } | MenuOpen::Main) => false,
    };
    if empty {
        s.menu = s.menu.then(Event::Close);
    }
}

/// The torrent the pane shows and its selected files, as the pane has them: nothing selected, or
/// no pane, is none.
pub(crate) fn selected_in_pane<'a>(
    table: &TableState,
    torrents: &'a [TorrentInfo],
    pane: &'a DetailsPane,
) -> Option<(&'a TorrentInfo, Vec<&'a File>)> {
    let details = pane.details.as_ref()?;
    let torrent = details_torrent(table, torrents).filter(|t| t.id == details.id)?;
    let selected = selected_files(pane);
    let files: Vec<&File> = details.files.iter().filter(|f| selected.contains(&f.index)).collect();
    (!files.is_empty()).then_some((torrent, files))
}

/// Whether file `f` is at its path, as the service last looked, and not missing.
pub fn on_disk(f: &File) -> bool {
    f.on_disk && !f.missing
}

/// What the last look at the disk found of what Open and Reveal would show, taken when a menu
/// opens or their shortcut is pressed ([`look_at_disk`], [`look_at_file`]): the menus and the
/// palette offer them only for what was there, and never look again while they're drawn (#307).
/// Open shows what was there; Reveal also where it goes, while it isn't there yet.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Looked {
    /// The selected torrents whose location was on disk.
    torrents_there: BTreeSet<TorrentId>,
    /// Those whose destination, the folder the location is in, was (a torrent at 0%, say).
    torrents_beside: BTreeSet<TorrentId>,
    /// The details pane's selected files (by index) that were at their path.
    files_there: BTreeSet<usize>,
    /// The pane's torrent's destination was on disk, with files selected.
    file_beside: bool,
}

impl Looked {
    /// Open shows torrent `id`'s location: it was there.
    pub fn opens(&self, id: TorrentId) -> bool {
        self.torrents_there.contains(&id)
    }

    /// Reveal shows torrent `id`'s location, or its destination while the location isn't there.
    pub fn reveals(&self, id: TorrentId) -> bool {
        self.opens(id) || self.torrents_beside.contains(&id)
    }

    /// Open shows file `index` of the pane's: it's on disk, as the service says ([`on_disk`]), and
    /// it was at its path.
    pub fn opens_file(&self, index: usize, on_disk: bool) -> bool {
        on_disk && self.files_there.contains(&index)
    }

    /// Reveal shows where the selected files go, whichever Open shows: their destination was there.
    pub fn reveals_files(&self) -> bool {
        self.file_beside
    }

    /// As if every location of `ids` were on disk: what the menu bar offers, which never looks.
    pub fn assuming_there(self, ids: impl IntoIterator<Item = TorrentId>) -> Looked {
        Looked { torrents_there: ids.into_iter().collect(), ..self }
    }

    /// Found so: the torrents `there`, and those whose destination was `beside`.
    #[cfg(test)]
    pub fn found(there: impl IntoIterator<Item = TorrentId>, beside: impl IntoIterator<Item = TorrentId>) -> Looked {
        Looked { torrents_there: there.into_iter().collect(), torrents_beside: beside.into_iter().collect(), ..Looked::default() }
    }
}

/// The priority every selected file has, if they all have the same: what's checked in the menu.
pub fn common_priority(table: &TableState, torrents: &[TorrentInfo], pane: &DetailsPane) -> Option<Priority> {
    let (_, files) = selected_in_pane(table, torrents, pane)?;
    let first = files.first()?.priority;
    files.iter().all(|f| f.priority == first).then_some(first)
}

/// Looks at the disk for the locations Open and Reveal would show, those of the selected torrents,
/// for the menu that's opening or the shortcut pressed. The one look; nothing offered rests on
/// another until the next (#307). Also at each destination: Reveal still shows where the files
/// will go while the location isn't there yet.
pub fn look_at_disk(s: &mut Phantom) {
    let selected = selected_torrents(&s.table);
    let targets: Vec<(TorrentId, &Path)> =
        s.torrents.iter().filter(|t| selected.contains(&t.id)).filter_map(|t| Some((t.id, reveal_target(t)?))).collect();
    let there = |p: &Path| s.desktop.exists(p);
    let found = (
        targets.iter().filter(|(_, p)| there(p)).map(|(id, _)| *id).collect(),
        targets.iter().filter(|(_, p)| destination(p).is_some_and(there)).map(|(id, _)| *id).collect(),
    );
    (s.looked.torrents_there, s.looked.torrents_beside) = found;
}

/// [`look_at_disk`] for the files Open and Reveal would show in the Files list: the selected ones.
pub fn look_at_file(s: &mut Phantom) {
    let targets = file_targets(&s.table, &s.torrents, &s.pane);
    s.looked.files_there = targets.iter().filter(|t| s.desktop.exists(&t.path)).map(|t| t.index).collect();
    let location = s.pane.details.as_ref().map(|d| d.location.to_path_buf());
    s.looked.file_beside = !targets.is_empty() && location.as_deref().and_then(destination).is_some_and(|p| s.desktop.exists(p));
}

/// Where a torrent's files go: the folder its location is in (the location is its file or folder).
pub fn destination(location: &Path) -> Option<&Path> {
    location.parent()
}

/// A selected file of the pane's torrent, and where it is (or would be) on disk.
pub struct FileTarget {
    pub index: usize,
    /// The torrent's location for one that is a file, else the file's path in its folder.
    pub path: PathBuf,
    /// What the service says: it's at its path (#276).
    pub on_disk: bool,
    /// The torrent has all of it.
    pub whole: bool,
}

/// Each selected file of the pane's torrent, in the list's order, with where it is.
pub fn file_targets(table: &TableState, torrents: &[TorrentInfo], pane: &DetailsPane) -> Vec<FileTarget> {
    let (Some(details), Some((_, files))) = (pane.details.as_ref(), selected_in_pane(table, torrents, pane)) else { return Vec::new() };
    let path = |f: &File| if details.is_file { details.location.to_path_buf() } else { details.location.join(&f.path) };
    let whole = |f: &File| f.progress_bytes.is_some_and(|had| had >= f.size_bytes);
    files.into_iter().map(|f| FileTarget { index: f.index, path: path(f), on_disk: on_disk(f), whole: whole(f) }).collect()
}

/// A right-click on file `index`'s row selects it alone first if it isn't selected; else the
/// selection stays.
pub fn select_file_for_menu(pane: &mut DetailsPane, index: usize) {
    let row = index.to_string();
    if !pane.files.is_selected(&row) {
        pane.files.select(row);
    }
}

/// A choice of the file menu applied to every selected file.
pub fn set_selected_files(s: &mut Phantom, priority: Priority) {
    let (Some(details), files) = (&s.pane.details, selected_files(&s.pane)) else { return };
    if !files.is_empty() {
        command(&mut *s.service, &[details.id], TorrentCommand::SetPriority { files, priority });
    }
}

/// Moves the selected files on disk to the Trash, set Off first; what moved is told in the status
/// bar, its notice with an Undo of it. The others are left as they are (#276).
pub fn trash_selected_files(s: &mut Phantom) {
    let Some((torrent, files)) = selected_in_pane(&s.table, &s.torrents, &s.pane) else { return };
    let files: Vec<&File> = files.into_iter().filter(|f| on_disk(f)).collect();
    if files.is_empty() {
        return;
    }
    let (id, selected) = (torrent.id, files.iter().map(|f| f.index).collect::<Vec<_>>());
    // What the notice's list names: the torrent, then each file (how many moved is the service's to say).
    let mut names = vec![torrent.display_name().to_owned()];
    names.extend(
        files
            .iter()
            .map(|f| f.path.file_name().map_or_else(|| f.path.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned())),
    );
    let after = s.undo.iter().map(|u| u.seq).max().unwrap_or(0);
    let pending = crate::changes::acted(s, after, vec![id]);
    command_then(&mut *s.service, Some(after), &[id], TorrentCommand::TrashFiles { files: selected }, move |s, _| {
        // The snapshot with its effect comes before its answer: its entry is on the stack now.
        let entry = s
            .undo
            .iter()
            .rev()
            .find(|u| u.torrents.iter().any(|t| t.id == id) && u.seq > after && matches!(u.action, proto::UndoAction::TrashFiles { .. }))
            .map(|entry| (entry.seq, entry.action));
        crate::changes::made(s, pending, entry.map(|(seq, _)| seq));
        if let Some((seq, action)) = entry {
            tell_happened(s, Happened { seq }, action, &names);
        }
    });
}

/// A right-click on a row that isn't selected selects it alone first, as in Finder; on one that
/// is, the selection stays.
pub fn select_for_menu(service: &mut dyn Service, table: &mut TableState, torrents: &[TorrentInfo], pane: &mut DetailsPane, id: TorrentId) {
    let row = id.to_string();
    if !table.is_selected(&row) {
        table.select(row);
        follow_selection(service, table, torrents, pane);
    }
}

/// The torrent the details pane shows: the selection, when it's exactly one torrent. (The table keeps one
/// that left the list selected.)
pub fn details_torrent<'a>(table: &TableState, torrents: &'a [TorrentInfo]) -> Option<&'a TorrentInfo> {
    let selected = selected_torrents(table);
    let mut listed = torrents.iter().filter(|t| selected.contains(&t.id));
    listed.next().filter(|_| listed.next().is_none())
}

/// The torrent the pane shows: the one its details are of, from the same snapshot, or while none
/// are (yet), the selected one, with no files. A switch to a torrent with info lands whole once
/// its details arrive, rather than through a pane with no files and its buttons off; one fetching
/// info has none to wait for (#340), so the pane shows it at once.
pub fn shown_torrent<'a>(table: &TableState, torrents: &'a [TorrentInfo], pane: &DetailsPane) -> Option<&'a TorrentInfo> {
    let selected = details_torrent(table, torrents)?;
    let shown = pane.details.as_ref().and_then(|d| torrents.iter().find(|t| t.id == d.id));
    Some(shown.unwrap_or(selected))
}

/// Tells the pane's machine what's selected, and the service what it needs the details of. Runs
/// when the selection or the list changes.
pub fn follow_selection(service: &mut dyn Service, table: &TableState, torrents: &[TorrentInfo], pane: &mut DetailsPane) {
    let selected = details_torrent(table, torrents).map(|t| pane::machine::Selected { id: t.id, has_info: t.content.is_some() });
    let select = pane::machine::Event::Command(pane::machine::Command::Select(selected));
    pane.state = pane::machine::decide(&pane.state, &select);
    if pane.state.shown().is_none() {
        pane.leave(torrents);
    }
    if let Some(pane::machine::Do::Watch(ids)) = pane::machine::next(&pane.state, &pane.watching) {
        pane.watching = ids;
        service.watch_details(pane.watched());
    }
}

/// What Open and Reveal in Finder show: where the torrent is on disk, the file itself for a
/// torrent that is a file and its folder otherwise. Nothing until its info arrives.
pub fn reveal_target(torrent: &TorrentInfo) -> Option<&Path> {
    torrent.location.as_deref()
}

pub fn selected_files(pane: &DetailsPane) -> Vec<usize> {
    pane.files.selected().filter_map(|i| i.parse().ok()).collect()
}

/// The priority a click on a file's priority `p` sets: Off, or Normal once it's Off (the user's choice,
/// #10): a click stays on/off, and High and Low are set from the menus.
fn next_priority(p: Priority) -> Priority {
    match p {
        Priority::High | Priority::Normal | Priority::Low => Priority::Off,
        Priority::Off => Priority::Normal,
    }
}

/// A click on file `index`'s priority: it's the baseline, so its next priority goes to every
/// selected file if it's one of them, else to it alone.
pub fn cycle_priority(service: &mut dyn Service, pane: &DetailsPane, index: usize) {
    let Some(details) = &pane.details else { return };
    let Some(clicked) = details.files.iter().find(|f| f.index == index) else { return };
    let selected = selected_files(pane);
    let files = if selected.contains(&index) { selected } else { vec![index] };
    command(service, &[details.id], TorrentCommand::SetPriority { files, priority: next_priority(clicked.priority) });
}

/// Copies the magnet link of each torrent of `ids`, a line each in the list's order, and says so in
/// the status bar.
pub fn copy_magnet(s: &mut Phantom, ids: &[TorrentId], tx: &mut Tx) {
    let torrents: Vec<&TorrentInfo> = s.torrents.iter().filter(|t| ids.contains(&t.id)).collect();
    if torrents.is_empty() {
        return;
    }
    let lines = |of: fn(&TorrentInfo) -> String| torrents.iter().map(|t| of(t)).collect::<Vec<_>>().join("\n");
    let (names, links) = (lines(|t| t.display_name().to_owned()), lines(client::magnet_link));
    s.bar.tell(Notice::new(display::app::copied_magnets(torrents.len())).brief().with_names(names));
    tx.copy(links);
}

/// "Size of Full size" when some files are Off, else just the Size.
/// Nothing until its info arrives.
pub fn size_label(t: &TorrentInfo) -> String {
    display::app::size_and_off(t.content.as_ref())
}

/// Whether the text is something Add accepts: a magnet link with an info hash, an info hash on
/// its own, or an http(s) URL. An info hash is 40 hex digits or 32 base32 letters and digits.
pub fn link_problem(text: &str) -> Option<LinkProblem> {
    client::parse_link(text).err()
}

/// Sends the field's link to the service, each time: one already in the list is answered so. If
/// it isn't a link, `note` says why instead. `button`: it was sent by a click on Add, which
/// leaves the focus on the button; `refocus` says the field takes the focus back once added, if
/// the focus is still there ([`Phantom::refocus_link`]). The answer is the field's: see [`Batch::answered`].
pub fn submit_url(service: &mut dyn Service, field: &TextEdit, note: &mut Option<AddNote>, refocus: &mut bool, button: bool) {
    match AddRequest::link(&field.text) {
        Err(problem) => *note = Some(AddNote::about(field, display::torrents::link_problem(problem))),
        Ok(request) => {
            *note = None;
            *refocus = button;
            let requests = vec![request];
            let batch = Batch::new(Some(field.text.trim().to_owned()), Vec::new());
            service.add(requests.clone(), None, batch.answer(&requests, None));
        }
    }
}

pub fn add_files(s: &mut Phantom, files: &[PathBuf]) {
    add(s, files.iter().cloned().map(AddRequest::File).collect(), Vec::new());
}

/// Add file…: picks a .torrent file and adds it.
pub fn add_torrent_file(_: &mut Phantom, tx: &mut Tx) {
    let options = FileDialogOptions { title: "Add torrent file".into(), ..Default::default() }.filter("Torrent", &["torrent"]);
    tx.open_file(options, |s: &mut Phantom, result, _| match result {
        Ok(Some(path)) => add_files(s, &[path]),
        Ok(None) => {}
        Err(e) => s
            .bar
            .tell(Notice::error(client::display::settings::cant_ask_for_file()).with_text(client::display::sentence(&format!("{e:#}")))),
    });
}

/// Adds the torrents into the default destination, for adds with no control in the window; the
/// `refused` ones never reach the service, and fail in the same note as the rest. Without a
/// default destination the service says so ([`AddError::NoDestination`]), and the user picks a
/// folder for them all first; cancelling adds none. Failures are told of in one note, once the
/// whole batch is answered.
pub fn add(s: &mut Phantom, requests: Vec<AddRequest>, refused: Vec<AddFailure>) {
    let batch = Batch::new(None, refused);
    if requests.is_empty() {
        batch.finish(s);
    } else {
        let answer = batch.answer(&requests, None);
        s.service.add(requests, None, answer);
    }
}

/// Adds again what failed, as it was asked: those with the same folder as one batch (the field's is
/// alone in its own).
fn add_again(s: &mut Phantom, adds: Vec<Asked>) {
    let field = match adds.as_slice() {
        [Asked { request: AddRequest::Link { text, .. }, by_field: true, .. }] => Some(text.clone()),
        _ => None,
    };
    let mut batches: Vec<(Option<AbsolutePath>, Vec<AddRequest>)> = Vec::new();
    for Asked { request, to, .. } in adds {
        match batches.iter_mut().find(|(into, _)| *into == to) {
            Some((_, requests)) => requests.push(request),
            None => batches.push((to, vec![request])),
        }
    }
    for (to, requests) in batches {
        let answer = Batch::new(field.clone(), Vec::new()).answer(&requests, to.clone());
        s.service.add(requests, to, answer);
    }
}

/// Hears which entry the service took, if it names one.
pub type Took = Box<dyn FnOnce(&mut Phantom, Option<crate::changes::machine::Entry>, &mut Tx) + Send>;

/// Asks the service to undo its top torrent action, for the entry `seq` ⌘Z or its notice's Undo
/// took (`crate::changes`): the service takes the top step at once, whatever runs (#190), and the
/// list shows it undone in the next snapshot, behind Settings if it's open. The notice of that
/// action leaves at once (#200), and comes back if the undo is refused; the status bar says what
/// came back, selected in the list, or why it couldn't. A selection's Remove or Delete is one entry:
/// all of it comes back (#235). `took` hears which entry the service took, undone or refused, if
/// it names one.
pub fn ask_undo(s: &mut Phantom, seq: u64, took: Took) {
    s.bar.undoing(vec![seq]);
    s.service.undo(Box::new(move |s: &mut Phantom, answer: Result<proto::Undone, client::Failure>, tx: &mut Tx| {
        let entry = taken_entry(&answer);
        match &answer {
            Ok(undone) => {
                for t in &undone.undo.torrents {
                    s.table.reveal(t.id.to_string(), tx);
                }
            }
            Err(e) => refused_asked(s, vec![seq], e),
        }
        // Not refused: the connection failed, so the entry stays, and Try again takes it again.
        let again = matches!(&answer, Err(e) if !matches!(e, client::Failure::Refused(_)));
        for notice in undo_notices(&answer, &s.undos) {
            s.bar.tell(if again { notice.with_actions(vec![retry::undo(seq)]) } else { notice });
        }
        took(s, entry, tx);
    }));
}

/// The entry an undo's answer says the service took off its stack: undone, or refused (a refused
/// undo is gone too, ADR 0008); none when it says nothing of one (nothing to undo, the connection
/// lost).
pub(crate) fn taken_entry(answer: &Result<proto::Undone, client::Failure>) -> Option<crate::changes::machine::Entry> {
    let entry =
        |undo: &proto::Undoable| crate::changes::machine::Entry { seq: undo.seq, torrents: undo.torrents.iter().map(|t| t.id).collect() };
    match answer {
        Ok(undone) => Some(entry(&undone.undo)),
        Err(client::Failure::Refused(proto::Refusal::Undo { undo, .. })) => Some(entry(undo)),
        Err(_) => None,
    }
}

/// Undos asked for `seqs` weren't done, for the reason `failure` is: each such entry is told refused,
/// so its notice comes back saying why. (The service says it too, if it refused; the same word
/// is taken once.)
pub(crate) fn refused_asked(s: &mut Phantom, mut seqs: Vec<u64>, failure: &client::Failure) {
    let why = match failure {
        client::Failure::Refused(proto::Refusal::Undo { undo, why }) => {
            seqs.push(undo.seq);
            why.clone()
        }
        client::Failure::Refused(proto::Refusal::NothingToUndo) => proto::CantUndo::Failed { detail: "there is nothing to undo".into() },
        other => proto::CantUndo::Failed { detail: display::sentence(&format!("{other:#}")).to_lowercase() },
    };
    seqs.sort();
    seqs.dedup();
    let left: Vec<proto::Left> = seqs.into_iter().map(|seq| proto::Left { seq, why: proto::Leave::Refused { why: why.clone() } }).collect();
    let new = s.undos.observe(&left);
    s.bar.left(new);
}

/// A torrent of an undo that didn't come back (#235): one added again since says so, short
/// (nothing was touched); another, "Couldn't undo Delete of X", and why (more, in the popover).
pub(crate) fn not_back_notice(not: &proto::NotBack) -> Notice {
    match display::undo::not_back_line(not) {
        (short, list) if matches!(not.why, proto::CantUndo::InList) => Notice::new(short).brief().nothing_done().with_listing(list),
        (short, list) => cant_undo(short, list, &not.why, Some(&not.torrent.name)),
    }
}

/// An undo that couldn't be done: an error, as every "Couldn't undo" is, with Reveal in Finder for
/// what's in its way, while that's on disk.
fn cant_undo(short: String, list: crate::notice::Listing, why: &proto::CantUndo, name: Option<&str>) -> Notice {
    let path = display::undo::cant_undo_reason(why, &[]).paths.first().map(std::path::PathBuf::from);
    let mut actions: Vec<NoticeAction> = path.iter().map(|p| NoticeAction::reveal(p)).collect();
    // Another torrent has its files (#371): the refused one stays off the list and its step is
    // dropped, so its link, kept in the refusal, is how to add it again.
    if let proto::CantUndo::AnotherHasFiles { magnet: Some(link), .. } = why {
        actions.push(NoticeAction::copy_magnet(link.clone(), name.map(String::from)));
    }
    Notice::error(short).with_listing(list).with_actions(actions)
}

/// What the status bar tells of an undo's answer: what came back (what of a selection didn't, the
/// snapshot before it told), or why the first couldn't when none did (more, in the popover); nothing when there was
/// nothing to undo.
pub fn undo_notices(undone: &Result<proto::Undone, client::Failure>, undos: &Undos) -> Vec<Notice> {
    let did = |undo: &proto::Undoable| undos.did(undo.seq);
    match undone {
        // What didn't come back the snapshot told already, as it comes first (`Leave::Undone`).
        // What stayed in the Trash (rule 9) is listed after, a path a line; then it's a warning, and stays till read.
        Ok(undone) => {
            let list = display::undo::undone_listing(&undone.undo, did(&undone.undo)).then(display::undo::stayed_lines(&undone.stayed));
            let line = display::undo::undone_line(&undone.undo, &undone.stayed);
            let notice = if undone.stayed.is_empty() { Notice::new(line).brief() } else { Notice::warning(line) };
            vec![notice.with_listing(list)]
        }
        Err(client::Failure::Refused(proto::Refusal::NothingToUndo)) => Vec::new(),
        // None came back. The reason is the first torrent's, so it alone is named, and the others are
        // refused without a word (ADR 0008).
        Err(client::Failure::Refused(proto::Refusal::Undo { undo, why })) => undo
            .torrents
            .first()
            .map(|torrent| not_back_notice(&proto::NotBack { torrent: torrent.clone(), action: undo.action, why: why.clone() }))
            .into_iter()
            .collect(),
        Err(e) => vec![Notice::error(display::undo::undo_failed()).with_text(display::sentence(&format!("{e:#}")))],
    }
}

/// Sends `command` to each of `ids`; those that fail show together, as one entry in the error
/// list: "Couldn't delete 2 of 5", each torrent with why.
pub fn command(service: &mut dyn Service, ids: &[TorrentId], command: TorrentCommand) {
    command_then(service, None, ids, command, |_, _| {});
}

/// [`command`], then `done` with the torrents it did as asked. A Remove, Delete or Move to Trash
/// that failed in part tells of the entries it left on the undo stack past `after` (#200), so the
/// notice goes with them once they're undone.
fn command_then(
    service: &mut dyn Service,
    after: Option<u64>,
    ids: &[TorrentId],
    command: TorrentCommand,
    done: impl FnOnce(&mut Phantom, Vec<TorrentId>) + Send + 'static,
) {
    command_holding(service, after, ids, command, done, |_, _| {});
}

/// [`command_then`], with `held` taking out of the failures those that aren't told as failures
/// (a Rename's clash, which its dialog asks about), once `done` has seen what it did.
fn command_holding(
    service: &mut dyn Service,
    after: Option<u64>,
    ids: &[TorrentId],
    command: TorrentCommand,
    done: impl FnOnce(&mut Phantom, Vec<TorrentId>) + Send + 'static,
    held: impl FnOnce(&mut Phantom, &mut Vec<(TorrentId, client::Failure)>) + Send + 'static,
) {
    let (action, total, all) = (command.action(), ids.len(), ids.to_vec());
    service.command(
        ids,
        command,
        Box::new(move |s: &mut Phantom, mut failed: Vec<(TorrentId, client::Failure)>, _: &mut Tx| {
            let succeeded = all.into_iter().filter(|id| failed.iter().all(|(f, _)| f != id)).collect();
            done(s, succeeded);
            held(s, &mut failed);
            let all_failed = failed.len();
            // Taken back by an Undo before it ended (#190): not a failure, and the Undo tells it.
            let failed: Vec<(TorrentId, client::Failure)> =
                failed.into_iter().filter(|(_, e)| !matches!(e, client::Failure::Refused(proto::Refusal::Undone))).collect();
            if failed.is_empty() {
                return;
            }
            let rename_buttons: Vec<NoticeAction> = match failed.first() {
                Some((id, failure)) if action == Action::Rename => {
                    let way = match failure {
                        client::Failure::Refused(proto::Refusal::Torrent {
                            why: proto::TorrentRefusal::NameOfAnother { path, .. },
                            ..
                        }) => Some(NoticeAction::reveal(path)),
                        // The person's file at one of its paths under the new name (rule 7): shown where it is.
                        client::Failure::Refused(proto::Refusal::Torrent { why: proto::TorrentRefusal::Clash { files }, .. }) => {
                            files.first().map(|found| NoticeAction::reveal(&found.path))
                        }
                        _ => None,
                    };
                    std::iter::once(retry::rename(s, *id)).chain(way).collect()
                }
                _ => Vec::new(),
            };
            let named = |id: TorrentId| {
                s.torrents.iter().find(|t| t.id == id).map_or_else(|| display::app::unnamed_torrent(id), |t| t.display_name().to_owned())
            };
            let failed_ids: Vec<TorrentId> = failed.iter().map(|(id, _)| *id).collect();
            // Delete found no Trash on their drive: Remove is the way out that keeps the files.
            let trashless: Vec<TorrentId> = failed
                .iter()
                .filter(|(_, e)| {
                    matches!(e, client::Failure::Refused(proto::Refusal::Torrent { why: proto::TorrentRefusal::NotTrashed { kept, .. }, .. })
                        if !kept.is_empty() && display::torrents::no_trash(kept))
                })
                .map(|(id, _)| *id)
                .collect();
            let failed: Vec<AddFailure> = failed
                .iter()
                .map(|(id, e)| {
                    let (what, why) = display::torrents::command_failure(&named(*id), e);
                    AddFailure { what, why, request: None }
                })
                .collect();
            let total = total - (all_failed - failed.len());
            // One torrent: its name is in the title, and the list says why. Several: the list names each.
            let one = (total == 1 && failed.len() == 1).then(|| failed[0].what.clone());
            let title = match &one {
                Some(name) => display::torrents::command_failed_of(action, name),
                None => display::commands_failed(action, failed.len(), total).into(),
            };
            let list = match &one {
                Some(_) => Listing::reason(&failed[0].why),
                None => Listing::of_entries(failed.iter().map(|f| (f.what.as_str(), &f.why))),
            };
            // Tells of the entries its failures left, if each left one: else a notice that went with
            // one's undo would take another's failure with it.
            let entries = |id: TorrentId| -> Vec<u64> {
                s.undo.iter().filter(|u| after.is_some_and(|a| u.seq > a) && u.torrents.iter().any(|t| t.id == id)).map(|u| u.seq).collect()
            };
            let of: Vec<u64> = match failed_ids.iter().all(|id| !entries(*id).is_empty()) {
                true => failed_ids.iter().flat_map(|id| entries(*id)).collect(),
                false => Vec::new(),
            };
            let again = match action {
                Action::Rename => rename_buttons,
                Action::Delete if !trashless.is_empty() => vec![retry::command(s, &failed_ids, action), retry::remove(s, &trashless)],
                Action::Pause | Action::Resume | Action::Delete => vec![retry::command(s, &failed_ids, action)],
                Action::Check
                | Action::CancelCheck
                | Action::SetPriority
                | Action::TrashFiles
                | Action::Remove
                | Action::PlaceFiles
                | Action::Move
                | Action::CancelMove
                | Action::Open
                | Action::Reveal
                | Action::Replace => Vec::new(),
            };
            let notice = Notice { more: Some(list), of, ..Notice::error(title) };
            s.bar.tell(notice.with_actions(again));
        }),
    );
}

/// Asks where the next refused torrents go: one picker at a time, so adds refused while it asks
/// wait their turn.
fn ask_destination(s: &mut Phantom, tx: &mut Tx) {
    let Some(picker::Do::Ask(ticket)) = picker::next(&s.adds.queue, &s.adds.open) else { return };
    let Some(Waiting { requests, mut batch }) = s.adds.parked.remove(&ticket) else { return };
    s.adds.open = Some(ticket);
    let options = FileDialogOptions { title: destination_title(&requests), directory: proto::platform::downloads(), ..Default::default() };
    tx.open_folder(options, move |s: &mut Phantom, chosen, tx| {
        s.adds.answered(match &chosen {
            Ok(Some(_)) => picker::Observed::Chosen,
            Ok(None) => picker::Observed::Cancelled,
            Err(_) => picker::Observed::Failed,
        });
        let folder = match chosen {
            Ok(Some(folder)) => client::absolute(&folder).map_err(|e| Some(format!("{e:#}"))),
            Ok(None) => Err(None),
            Err(e) => Err(Some(display::app::cant_ask_where_to_download(e))),
        };
        match folder {
            Ok(folder) => {
                let answer = batch.answer(&requests, Some(folder.clone()));
                s.service.add(requests, Some(folder), answer);
            }
            // None added: the batch fails for them, with the reason, unless cancelled.
            Err(why) => {
                if let Some(why) = why {
                    batch.total += requests.len();
                    batch.failed.extend(requests.iter().map(|r| AddFailure {
                        what: what(r),
                        why: display::sentence(&why).into(),
                        request: Some(Asked { request: r.clone(), to: None, by_field: batch.field.is_some() }),
                    }));
                }
                batch.finish(s);
            }
        }
        ask_destination(s, tx);
    });
}

/// What the folder picker asks.
fn destination_title(requests: &[AddRequest]) -> String {
    let name = match requests {
        [AddRequest::File(path)] => path.file_stem().map(|name| name.to_string_lossy()),
        _ => None,
    };
    display::app::download_folder_title(requests.len(), name.as_deref())
}

/// Removes the torrents of `ids`, or deletes them with their files if `delete`: one command, one
/// step on the undo stack (#235). Only those the service lists the action for: the rest are skipped,
/// as Pause skips, and stay in the list. What went is told in the status bar, its notice with an
/// Undo of it. (Where they're all that's selected, the selection is cleared: the table keeps no way to
/// select several rows by id, so the skipped ones aren't selected any more.)
pub fn remove(s: &mut Phantom, ids: &[TorrentId], delete: bool) {
    let action = if delete { Action::Delete } else { Action::Remove };
    let going = applying(&s.torrents, ids, action);
    if going.is_empty() {
        return;
    }
    remove_ids(s, going, delete);
    if selected_torrents(&s.table).iter().all(|id| ids.contains(id)) {
        s.table.clear_selection();
    }
}

/// [`remove`] for `ids` as they are, the selection kept as it is.
pub(crate) fn remove_ids(s: &mut Phantom, ids: Vec<TorrentId>, delete: bool) {
    let (command, action) = match delete {
        true => (TorrentCommand::Delete, proto::UndoAction::Delete),
        false => (TorrentCommand::Remove, proto::UndoAction::Remove),
    };
    let names: Vec<(TorrentId, String)> =
        s.torrents.iter().filter(|t| ids.contains(&t.id)).map(|t| (t.id, t.display_name().to_owned())).collect();
    // Its entry on the undo stack comes after every one there now.
    let after = s.undo.iter().map(|u| u.seq).max().unwrap_or(0);
    // The newest change from now: ⌘Z takes it even before a snapshot lists it (#255).
    let pending = crate::changes::acted(s, after, ids.clone());
    command_then(&mut *s.service, Some(after), &ids, command, move |s, went| {
        let names: Vec<String> = names.into_iter().filter(|(id, _)| went.contains(id)).map(|(_, name)| name).collect();
        // The snapshot with its effect comes before its answer: its entry is on the stack now.
        let entry = s.undo.iter().find(|u| u.seq > after && u.torrents.iter().any(|t| went.contains(&t.id))).map(|u| u.seq);
        crate::changes::made(s, pending, entry);
        if let (false, Some(seq)) = (names.is_empty(), entry) {
            tell_happened(s, Happened { seq }, action, &names);
        }
    });
}

/// Renames torrent `id` to `name` on disk (#331): one step on the undo stack. Something at its files'
/// paths under the new name that isn't the torrent's own asks Move's clash dialog first, as a Move
/// into a folder does (rule 7: Rename follows Move; [`moving::rename_torrent`]).
pub fn rename(s: &mut Phantom, id: TorrentId, name: proto::FileName) {
    moving::rename_torrent(s, id, name);
}

/// A refusal of a Rename or a Place that the clash dialog asks about rather than a notice telling it.
pub(crate) enum Held {
    /// Sent with no answer: files are at its new paths.
    Clash(Vec<proto::Found>),
    /// Sent with one: something took this path, a name given to one of its files, by then.
    NameTaken(proto::AbsolutePath),
}

/// What a Rename or a Place does with its refusal: `clashed` gets it, taken from the failures, when the
/// dialog asks about it ([`Held`]); anything else is told as ever.
fn clash_held(
    asks: bool,
    clashed: impl FnOnce(&mut Phantom, Option<Held>) + Send + 'static,
) -> impl FnOnce(&mut Phantom, &mut Vec<(TorrentId, client::Failure)>) + Send + 'static {
    move |s, failed| {
        let at = failed.iter().position(|(_, failure)| match failure {
            client::Failure::Refused(proto::Refusal::Torrent { why, .. }) => match why {
                proto::TorrentRefusal::Clash { .. } => asks,
                proto::TorrentRefusal::NameTaken { .. } => !asks,
                _ => false,
            },
            _ => false,
        });
        match at.map(|at| failed.remove(at).1) {
            Some(client::Failure::Refused(proto::Refusal::Torrent { why: proto::TorrentRefusal::Clash { files }, .. })) => {
                clashed(s, Some(Held::Clash(files)))
            }
            Some(client::Failure::Refused(proto::Refusal::Torrent { why: proto::TorrentRefusal::NameTaken { path }, .. })) => {
                clashed(s, Some(Held::NameTaken(path)))
            }
            Some(_) | None => clashed(s, None),
        }
    }
}

/// Sends the Rename of torrent `id` to `name`, `clash` answering what's there, if its dialog asked.
/// What it did is told in the status bar under its new name, its notice with an Undo of it; a
/// refusal, as any command's failure. Unanswered, a clash isn't: `clashed` has its files (and
/// `None` for any other end), for the dialog to ask about.
pub(crate) fn send_rename(
    s: &mut Phantom,
    id: TorrentId,
    name: proto::FileName,
    clash: Option<proto::Answered>,
    clashed: impl FnOnce(&mut Phantom, Option<Held>) + Send + 'static,
) {
    let after = s.undo.iter().map(|u| u.seq).max().unwrap_or(0);
    // The newest change from now: ⌘Z takes it even before a snapshot lists it (#255).
    let pending = crate::changes::acted(s, after, vec![id]);
    let (was, now) = (s.torrents.iter().find(|t| t.id == id).map(|t| t.display_name().to_owned()), name.to_string());
    let held = clash_held(clash.is_none(), clashed);
    let command = TorrentCommand::Rename { name, clash };
    command_holding(
        &mut *s.service,
        Some(after),
        &[id],
        command,
        move |s, went| {
            let entry = s.undo.iter().find(|u| u.seq > after && u.torrents.iter().any(|t| went.contains(&t.id))).map(|u| u.seq);
            crate::changes::made(s, pending, entry);
            if let (true, Some(seq)) = (went.contains(&id), entry) {
                // "old → new"; its undo lists them the other way round.
                let listed = match &was {
                    Some(was) => {
                        s.undos.remember(seq, vec![was.clone(), now.clone()]);
                        display::changed(was, &now)
                    }
                    None => now,
                };
                tell_happened(s, Happened { seq }, proto::UndoAction::Rename, &[listed]);
            }
        },
        held,
    );
}

/// Sends the Place of torrent `id`'s files at `to` (#358), `clash` answering what's there, if its
/// dialog asked. What it did is told in the status bar, as a Rename for one file renamed in its
/// folder ("old → new"), else as a Move of files, each "old → new" under the torrent's name, its
/// notice with an Undo of it; a refusal, as any command's failure. Unanswered, a clash isn't:
/// `clashed` has its files (and `None` for any other end), for the dialog to ask about.
pub(crate) fn send_place(
    s: &mut Phantom,
    id: TorrentId,
    to: std::collections::BTreeMap<usize, proto::FilePath>,
    clash: Option<proto::Answered>,
    clashed: impl FnOnce(&mut Phantom, Option<Held>) + Send + 'static,
) {
    let after = s.undo.iter().map(|u| u.seq).max().unwrap_or(0);
    // The newest change from now: ⌘Z takes it even before a snapshot lists it (#255).
    let pending = crate::changes::acted(s, after, vec![id]);
    let files = s.pane.details.as_ref().filter(|d| d.id == id).map(|d| d.files.as_slice()).unwrap_or_default();
    // Where each file goes: none for one its clash's answer leaves to the service to number.
    let goes = |index: usize, path: &proto::FilePath| match &clash {
        Some(a) if a.found.iter().any(|f| f.index == index) => match a.choice(index) {
            Some(proto::Choice::Rename { name }) => Some(path.beside(&name)),
            Some(proto::Choice::UseExisting | proto::Choice::Replace) => Some(path.clone()),
            None => None,
        },
        _ => Some(path.clone()),
    };
    let moved: Vec<(std::path::PathBuf, Option<std::path::PathBuf>)> =
        files.iter().filter_map(|f| Some((f.path.clone(), goes(f.index, to.get(&f.index)?).map(|p| p.to_path_buf())))).collect();
    // One file in the folder it's in: a rename, as Finder says it.
    let renames = matches!(moved.as_slice(), [(old, Some(new))] if old.parent() == new.parent());
    let mut names: Vec<String> = match renames {
        true => Vec::new(),
        false => s.torrents.iter().filter(|t| t.id == id).map(|t| t.display_name().to_owned()).collect(),
    };
    names.extend(moved.iter().map(|(old, new)| match new {
        Some(new) => display::changed(&old.to_string_lossy(), &new.to_string_lossy()),
        None => old.to_string_lossy().into_owned(),
    }));
    let held = clash_held(clash.is_none(), clashed);
    let action = match renames {
        true => proto::UndoAction::Rename,
        false => proto::UndoAction::PlaceFiles { count: to.len() },
    };
    command_holding(
        &mut *s.service,
        Some(after),
        &[id],
        TorrentCommand::PlaceFiles { to, clash },
        move |s, went| {
            let entry = s.undo.iter().find(|u| u.seq > after && u.torrents.iter().any(|t| went.contains(&t.id))).map(|u| u.seq);
            crate::changes::made(s, pending, entry);
            if let (true, Some(seq)) = (went.contains(&id), entry) {
                tell_happened(s, Happened { seq }, action, &names);
            }
        },
        held,
    );
}

/// A Remove, Delete or Move to Trash that was done, as its notice knows it: its entry on the undo
/// stack, by seq (one press, one entry: #235).
#[derive(Debug, Clone, PartialEq)]
pub struct Happened {
    pub seq: u64,
}

impl Happened {
    /// Why it can't be undone now (#200), as the service says why its entry left the stack: its undo
    /// was refused, or it was pushed past the last 20. Or something
    /// newer is above it. `None`: its entry is the top of the stack.
    pub fn off(&self, stack: &[proto::Undoable], undos: &Undos) -> Option<UndoOff> {
        match stack.iter().rposition(|u| u.seq == self.seq) {
            Some(at) if at + 1 == stack.len() => None,
            Some(_) => Some(UndoOff::Newer),
            None => Some(match undos.why(self.seq) {
                // Its torrent moved or was replaced, or its files' paths changed under it (#1032).
                Some(Leave::Refused { why: proto::CantUndo::Changed, .. }) | Some(Leave::Changed) => UndoOff::Changed,
                Some(Leave::Refused { why }) => UndoOff::Refused(why.clone()),
                // Pushed off the stack, or undone (its notice leaves with it): the stack moved on.
                // (No word yet: an undo of it under way elsewhere, which took its notice out of the list.)
                Some(Leave::Aged | Leave::Dropped | Leave::Undone { .. }) | None => UndoOff::PastLimit,
            }),
        }
    }
}

/// The torrents in the list, by id and name: how a refusal about one is worded.
fn named(torrents: &[TorrentInfo]) -> Vec<proto::Named> {
    torrents.iter().filter_map(|t| Some(proto::Named { id: t.id, name: t.name.clone()? })).collect()
}

/// Tells that `happened`, to the torrents `names`: what its files are now, and Undo, which takes
/// back that Remove or Delete and then tells what came back in its place.
fn tell_happened(s: &mut Phantom, happened: Happened, action: proto::UndoAction, names: &[String]) {
    let off = happened.clone();
    let mut undo = crate::notice::NoticeAction::new(display::app::undo(), {
        let happened = happened.clone();
        move |s: &mut Phantom| {
            if happened.off(&s.undo, &s.undos).is_none() {
                crate::changes::press_action(s, happened.seq);
            }
        }
    });
    // ⌘Z's, while ⌘Z would take this action; the button takes it all the same.
    let seq = happened.seq;
    undo.hint = Some(Rc::new(move |s: &Phantom| {
        let next = s.changes.state.top().and_then(crate::changes::machine::Change::entry);
        (next == Some(seq)).then(|| crate::shortcuts::hint(crate::commands::InApp::Undo))
    }));
    undo.off = Some(Rc::new(move |s: &Phantom| off.off(&s.undo, &s.undos).map(|why| display::undo::undo_off(&why, &named(&s.torrents)))));
    let count = match action {
        proto::UndoAction::TrashFiles { count } | proto::UndoAction::PlaceFiles { count } | proto::UndoAction::SetPriority { count } => {
            count
        }
        proto::UndoAction::Remove | proto::UndoAction::Delete | proto::UndoAction::Rename => names.len(),
    };
    undo.undo = true;
    // Its undo names the files too.
    if matches!(action, proto::UndoAction::TrashFiles { .. }) {
        s.undos.remember(happened.seq, names.to_vec());
    }
    let notice = Notice::new(display::undo::happened(action, names.len()))
        .long()
        .with_listing(display::undo::happened_listing(action, count, names));
    s.bar.tell(Notice { of: vec![happened.seq], ..notice.with_actions(vec![undo]) });
}

/// The list sorts by `c`, the other way if it already does: a click on its header, View ▸ Sort By.
pub fn sort_by(s: &mut Phantom, c: layout::Column) {
    let dir = s.table.next_sort(c.id());
    s.table.set_sort(c.id(), dir);
    sort(&mut s.torrents, c.id(), dir);
}

pub fn sort(torrents: &mut [TorrentInfo], column: &str, dir: SortDir) {
    torrents.sort_by(|a, b| {
        dir.apply(match column {
            "name" => rune_kit::natural_cmp(a.name.as_deref().unwrap_or(""), b.name.as_deref().unwrap_or("")),
            // Halted ones, with no number, below 0%; those still fetching info below them.
            "progress" => {
                a.content.map(|c| c.progress()).partial_cmp(&b.content.map(|c| c.progress())).unwrap_or(std::cmp::Ordering::Equal)
            }
            "status" => a.status.cmp(&b.status),
            "size" => a.content.map(|c| c.size_bytes).cmp(&b.content.map(|c| c.size_bytes)),
            "down" => a.download_bytes_per_sec.cmp(&b.download_bytes_per_sec),
            "up" => a.upload_bytes_per_sec.cmp(&b.upload_bytes_per_sec),
            "peers" => a.live_peers.cmp(&b.live_peers),
            "eta" => a.eta().cmp(&b.eta()),
            _ => a.id.cmp(&b.id),
        })
    });
}

pub fn sort_files(details: &mut Details, column: &str, dir: SortDir) {
    details.files.sort_by(|a, b| {
        dir.apply(match column {
            "path" => rune_kit::natural_cmp(&a.path.to_string_lossy(), &b.path.to_string_lossy()),
            "progress" => a.progress().partial_cmp(&b.progress()).unwrap_or(std::cmp::Ordering::Equal),
            "size" => a.size_bytes.cmp(&b.size_bytes),
            "priority" => a.priority.cmp(&b.priority),
            _ => a.index.cmp(&b.index),
        })
    });
}

/// Sends `setting` from the main window: Settings shows its answer at its row if it's open, and
/// `told` runs once it's made a change. The palette's (#434) and Settings' own: main-window code,
/// since the main window has the service.
pub fn send_setting(s: &mut Phantom, setting: proto::Setting, told: impl FnOnce(&mut Phantom) + Send + 'static) {
    let by = crate::changes::sent(s, setting.name());
    let done = settings::answer(settings::Row::Service(setting.name()), Some(setting.clone()));
    s.service.set_setting(
        setting,
        Some(by),
        Box::new(move |s: &mut Phantom, result: Result<proto::SettingSet, client::Failure>, tx: &mut Tx| {
            crate::changes::answered(s, by, result.as_ref().ok());
            if let Ok(set) = &result {
                s.service_settings = Some(set.settings.clone());
                if set.change.is_some() {
                    told(s);
                }
            }
            done(s, result.map(|set| set.settings), tx);
        }),
    );
}

#[cfg(test)]
mod link_problem_tests {
    //! What Add accepts, over generated text rather than examples.

    use proptest::prelude::*;

    use super::link_problem;
    use client::LinkProblem;

    /// An info hash: 40 hex digits, or 32 base32 letters and digits, in either case.
    fn info_hash() -> impl Strategy<Value = String> {
        prop_oneof!["[0-9a-fA-F]{40}", "[a-zA-Z2-7]{32}"]
    }

    /// Other magnet parameters, never `xt=`: their keys have no `x`.
    fn params() -> impl Strategy<Value = Vec<String>> {
        proptest::collection::vec("[a-w]{1,4}=[A-Za-z0-9%+.:/-]{0,12}", 0..4)
    }

    fn whitespace() -> impl Strategy<Value = String> {
        "[ \t\n\r]{0,3}"
    }

    proptest! {
        #[test]
        fn whitespace_around_never_changes_the_answer(text in "\\PC{0,60}", before in whitespace(), after in whitespace()) {
            prop_assert_eq!(link_problem(&format!("{before}{text}{after}")), link_problem(&text));
        }

        #[test]
        fn a_magnet_with_an_info_hash_is_a_link(hash in info_hash(), params in params(), at in 0..4usize) {
            let mut params = params;
            params.insert(at.min(params.len()), format!("xt=urn:btih:{hash}"));
            let link = format!("magnet:?{}", params.join("&"));
            prop_assert_eq!(link_problem(&link), None, "{}", link);
        }

        #[test]
        fn a_magnet_without_xt_has_no_info_hash(params in params()) {
            let link = format!("magnet:?{}", params.join("&"));
            prop_assert_eq!(link_problem(&link), Some(LinkProblem::NoInfoHash), "{}", link);
        }

        #[test]
        fn a_bare_info_hash_is_a_link(hash in info_hash()) {
            prop_assert_eq!(link_problem(&hash), None);
        }

        #[test]
        fn a_torrent_url_is_a_link(scheme in "https?", host in "[a-z0-9-]{1,12}(\\.[a-z]{2,6}){1,2}", path in "(/[A-Za-z0-9._%-]{1,10}){0,3}", name in "[A-Za-z0-9._%-]{1,16}") {
            let url = format!("{scheme}://{host}{path}/{name}.torrent");
            prop_assert_eq!(link_problem(&url), None, "{}", url);
        }

        /// Text with a character no info hash has, and no scheme in front.
        #[test]
        fn other_text_is_not_a_link(before in "\\PC{0,20}", odd in "[!_./ #?=-]", after in "\\PC{0,20}") {
            let text = format!("{before}{odd}{after}");
            let trimmed = text.trim();
            prop_assume!(!["magnet:?", "http://", "https://"].iter().any(|scheme| trimmed.starts_with(scheme)));
            prop_assert_eq!(link_problem(&text), Some(LinkProblem::NotALink), "{:?}", text);
        }

        #[test]
        fn nothing_or_only_whitespace_is_not_a_link(text in whitespace()) {
            prop_assert_eq!(link_problem(&text), Some(LinkProblem::NotALink));
        }
    }
}
