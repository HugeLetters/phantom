//! Move to… (#24, #270): the row menu's item asks for one folder (the system's picker, starting
//! where the first torrent that can move is) and moves the selected torrents that can into it, each
//! as it would be on its own; those that can't are skipped. Before anything moves the service says
//! which of them clash with files already in the folder (`Request::Clashes`), and the clash dialog
//! asks about each, one after another, in the list's order (#1332): a row for each clashing file,
//! Use existing, Replace or Rename, and a top row that sets every file at once. The rows start at
//! Rename, the choice that trashes nothing; the top row says "mixed" while they differ. Rename opens
//! a name field in the row (#335's rules and notes), holding a free numbered name; a row left at
//! Rename with no field is numbered by the service. The answer is the top row's choice for the rest
//! and the rows that differ, by file index ([`proto::Answered`]). Cancel skips only that torrent,
//! and "Apply to the remaining N" gives the rest of the torrents the top row's choice (those it's
//! offered to: another torrent's files are never replaced nor used). A name the service finds taken
//! by then (`TorrentRefusal::NameTaken`) asks again, about the fresh clash. For a clash with another
//! listed torrent's files the dialog offers only Show in list (which skips it, as Cancel does, and
//! selects that torrent) and Cancel. Then one request moves them all (`Request::Moves`), which the
//! service runs one after another in that order, each saying Waiting to move till its turn.
//!
//! One torrent that fails is told as an error notice, as ever; a selection tells once all have
//! ended: "Moved 2 of 3", the torrents that didn't, and why, in its list.
//!
//! A Rename (#331) goes through the same machine, as a Move of its one torrent into its own folder
//! under the new name (rule 7: Rename follows Move): its check is the Rename itself, sent with no
//! answer, and a clash it's refused with is the dialog's, whose answer sends it again. So does a
//! Place of files inside a torrent's own folder (#358, Move to Folder… and a file's Rename…), its
//! dialog asking about the folder the files go into, its rows' Rename numbering or naming each file
//! beside the one there.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use client::{Failure, display};
use proto::{AbsolutePath, Action, FileName, FilePath, Found, MoveOf, NameProblem, NotMoved, Refusal, TorrentId, TorrentRefusal};
use rune::{FileDialogOptions, TextEdit, Tx};

use super::{AddFailure, Phantom, retry};
use crate::bar::machine::NoticeId;
use crate::notice::{Listing, Notice, NoticeAction};
use crate::overlay::Overlay;
use crate::platform::Show;
use machine::{Command, Do, Observed, State};

mod machine;

/// The clash dialog, while it asks about torrent `id`, called `name`: its files, in `to`, are there
/// already, and `remaining` more of the selection clash.
#[derive(Debug, Clone, PartialEq)]
pub struct Clash {
    pub id: TorrentId,
    pub name: String,
    pub to: AbsolutePath,
    pub files: Vec<AbsolutePath>,
    /// What's chosen for each of `files`, in the same order (none for another torrent's files).
    pub rows: Vec<Row>,
    pub remaining: usize,
    /// Where it is among the selection's clashes, 1 first, and how many there are: the title's
    /// counter ("· 1 of 3"), none for one alone.
    pub at: usize,
    pub of: usize,
    /// "Apply to the remaining N" is ticked: the top row's choice goes to every torrent still to be asked.
    pub apply_to_rest: bool,
    /// The files are another listed torrent's, this one: only Show in list and Cancel (#270).
    pub other: Option<TorrentId>,
    /// The choice (its key) the pointer rests on, whose tooltip says what it does.
    pub explained: Option<String>,
    /// A Rename to this name asks, not a Move: `to` is the torrent's own folder.
    pub renames: Option<FileName>,
    /// A Place of files asks (#358): `to` is the folder inside the torrent's own they go into.
    pub places: bool,
    /// A file's Rename… started the Place: the button says Rename, not Move.
    pub renames_file: bool,
}

impl Clash {
    /// What every row chooses, `None` while they differ (the top row shows it mixed).
    pub fn top(&self) -> Option<proto::Clash> {
        let first = self.rows.first()?.pick;
        self.rows.iter().all(|r| r.pick == first).then_some(first)
    }

    /// The choice for every file not named in the answer: the top row's, or while they differ the
    /// most common, Rename winning a tie (nothing trashed).
    fn rest(&self) -> proto::Clash {
        if let Some(top) = self.top() {
            return top;
        }
        let count = |p: proto::Clash| self.rows.iter().filter(|r| r.pick == p).count();
        [proto::Clash::Rename, proto::Clash::UseExisting, proto::Clash::Replace]
            .into_iter()
            .max_by_key(|p| (count(*p), std::cmp::Reverse(*p as u8)))
            .unwrap_or(proto::Clash::Rename)
    }

    /// The answer the rows give: [`rest`](Self::rest), and by index each row that differs, or that
    /// names its file.
    fn choices(&self) -> (proto::Clash, BTreeMap<usize, proto::Choice>) {
        let rest = self.rest();
        let mut files = BTreeMap::new();
        for row in &self.rows {
            let named = row.pick == proto::Clash::Rename && row.name.is_some();
            if row.pick == rest && !named {
                continue;
            }
            let choice = match row.pick {
                proto::Clash::UseExisting => proto::Choice::UseExisting,
                proto::Clash::Replace => proto::Choice::Replace,
                proto::Clash::Rename => {
                    let text = row.name.as_ref().map_or_else(|| row.suggest.clone(), |n| n.field.text.clone());
                    match FileName::new(text) {
                        Ok(name) => proto::Choice::Rename { name },
                        Err(_) => continue,
                    }
                }
            };
            files.insert(row.index, choice);
        }
        (rest, files)
    }
}

/// One clashing file's row in the clash dialog (#1332): what to do with what's at its new path.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// The torrent's file whose new path it is.
    pub index: usize,
    pub pick: proto::Clash,
    /// The name Rename suggests: the file's own, numbered, free of the other rows' names.
    pub suggest: String,
    /// Rename's name field, once the row's Rename opened it.
    pub name: Option<NameField>,
}

/// A row's name field, as #335's in a header: Return or the dialog's verb takes it, Escape closes it.
#[derive(Clone, PartialEq)]
pub struct NameField {
    pub field: TextEdit,
    /// Why the name sent is no name, with that text: shown until the text changes.
    pub refused: Option<(String, NameProblem)>,
}

impl NameField {
    /// Why the name in the field isn't one, while it's the text the verb was refused for.
    pub fn note(&self) -> Option<NameProblem> {
        self.refused.as_ref().filter(|(text, _)| *text == self.field.text).map(|(_, p)| *p)
    }
}

impl std::fmt::Debug for NameField {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NameField").field("text", &self.field.text).field("refused", &self.refused).finish()
    }
}

impl From<Command> for machine::Event {
    fn from(c: Command) -> Self {
        machine::Event::Command(c)
    }
}

impl From<Observed> for machine::Event {
    fn from(o: Observed) -> Self {
        machine::Event::Observed(o)
    }
}

/// What the person chose for a torrent that clashes.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Choice {
    /// The dialog's rows: `rest` for every clashing file but those named in `files`.
    Answer { rest: proto::Clash, files: BTreeMap<usize, proto::Choice> },
    /// Cancel: it isn't moved, the others are.
    Skip,
}

/// Move to…, as one machine ([`machine`]): which Move has the floor, and which wait their turn.
#[derive(Debug, Default)]
pub struct Moving {
    state: machine::State,
    /// What's under way for the Move on the floor: its picker open, or its check sent.
    begun: machine::Begun,
    /// A scene's: what to do to the app once a dialog opens, to show it with choices made.
    #[cfg(feature = "headless")]
    preset: Option<fn(&mut Phantom)>,
}

/// A dialog was asked: the question beats what's open to look at, which closes; behind the open
/// dialog, another question, it waits.
fn opened(s: &mut Phantom) {
    crate::overlay::opening(s, Overlay::Clash);
    #[cfg(feature = "headless")]
    if let Some(preset) = s.moving.preset {
        preset(s);
    }
}

impl Moving {
    /// The clash dialog, while one asks, drawn or hidden under another overlay ([`shown`]).
    pub fn dialog(&self) -> Option<&Clash> {
        self.asking().map(|a| &a.dialog)
    }

    pub fn dialog_mut(&mut self) -> Option<&mut Clash> {
        self.asking_mut().map(|a| &mut a.dialog)
    }

    fn asking(&self) -> Option<&Asking> {
        match &self.state {
            State::Asking { now, .. } => Some(now),
            State::Idle | State::Picking { .. } | State::Checking { .. } => None,
        }
    }

    fn asking_mut(&mut self) -> Option<&mut Asking> {
        match &mut self.state {
            State::Asking { now, .. } => Some(now),
            State::Idle | State::Picking { .. } | State::Checking { .. } => None,
        }
    }

    /// A scene's choices: `preset` runs on the app each time a dialog opens.
    #[cfg(feature = "headless")]
    pub fn preset(&mut self, preset: fn(&mut Phantom)) {
        self.preset = Some(preset);
    }

    /// No Move is asked about, and none waits.
    #[cfg(test)]
    pub fn idle(&self) -> bool {
        self.state == State::Idle
    }

    /// A Move of torrent `clash.id` whose clash dialog is `clash`: a scene or a test that draws the
    /// dialog as it is.
    #[cfg(test)]
    pub fn showing(clash: Clash) -> Self {
        let (to, order, rename) = (clash.to.clone(), vec![clash.id], clash.renames.clone());
        let place = clash.places.then(|| Place { to: BTreeMap::new(), renames: false });
        let move_ = Move { to, order, skipped: Vec::new(), selected: 1, leaves: None, rename, place };
        let clashing = VecDeque::from([(clash.id, Vec::new(), clash.other)]);
        let now = Asking { move_, clashing, chosen: BTreeMap::new(), of: 1, dialog: clash };
        Moving { state: State::Asking { now, waiting: VecDeque::new() }, begun: machine::Begun::Nothing, ..Default::default() }
    }
}

/// The clash dialog, while it's drawn: one asks, and no other overlay is up over it. Another
/// overlay only hides it; it's back once that closes (#788).
pub fn shown(s: &Phantom) -> Option<&Clash> {
    s.moving.dialog().filter(|_| crate::overlay::up(s) == Some(crate::overlay::Overlay::Clash))
}

/// Move to… (Other…), while it waits for the folder picker: the torrents it's for, and the notice
/// whose button asked, which goes once the Move is sent.
#[derive(Debug, Clone, PartialEq)]
pub struct Pick {
    ids: Vec<TorrentId>,
    leaves: Option<NoticeId>,
}

/// A Move of a selection into a folder, before anything is sent.
#[derive(Debug, Clone, PartialEq)]
pub struct Move {
    to: AbsolutePath,
    /// The selection's torrents that can move, in the list's order.
    order: Vec<TorrentId>,
    /// The others, with why each can't, for the notice's list.
    skipped: Vec<Unmoved>,
    /// How many torrents were selected.
    selected: usize,
    /// The notice whose Move to… asked: it goes once a Move is sent.
    leaves: Option<NoticeId>,
    /// A Rename of its one torrent to this name, in its own folder `to` (rule 7: Rename follows
    /// Move): the Rename sent is its check, and a clash it's refused with is the dialog's.
    rename: Option<FileName>,
    /// A Place of its one torrent's files (#358): as a Rename, the Place sent is its check.
    place: Option<Place>,
}

/// A Place's files, by index, at these paths in the torrent's own folder.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    to: BTreeMap<usize, FilePath>,
    /// One file renamed in its folder, as a person says it: the dialog's name field says Rename.
    renames: bool,
}

/// A Move, while the dialogs ask what to do with each clash: nothing is sent till they're answered.
#[derive(Debug, Clone, PartialEq)]
pub struct Asking {
    move_: Move,
    /// Those not asked about yet, the one the dialog asks about first, in order, with their files
    /// and whose they are, if another listed torrent's.
    clashing: VecDeque<(TorrentId, Vec<Found>, Option<TorrentId>)>,
    /// The choice for each that was asked about, with its files as they were found: the answer
    /// holds for those only (#270).
    chosen: BTreeMap<TorrentId, (Choice, Vec<Found>)>,
    /// How many clashed when the service answered: the dialogs' counter.
    of: usize,
    /// The dialog, asking about the first of `clashing`.
    dialog: Clash,
}

/// A torrent of the selection that didn't move, and why: what the notice's list says.
#[derive(Debug, Clone, PartialEq)]
struct Unmoved {
    /// Try again and Move to… are for these.
    id: TorrentId,
    name: String,
    why: display::notice::Reason,
}

/// The selected torrents, in the list's order.
fn selection(s: &Phantom) -> Vec<TorrentId> {
    let selected = super::selected_torrents(&s.table);
    s.torrents.iter().filter(|t| selected.contains(&t.id)).map(|t| t.id).collect()
}

/// Move to ▸ a folder it offers (the default, a recent one): moves the selected torrents that can
/// into `to`, with no picker.
pub fn move_selection_to(s: &mut Phantom, to: AbsolutePath) {
    let ids = selection(s);
    start(s, ids, to);
}

/// Other…: asks where the selected torrents go, starting at the folder of the first that can
/// move, and moves those that can.
pub fn move_to(s: &mut Phantom, tx: &mut Tx) {
    let ids = selection(s);
    pick_folder(s, ids, None, tx);
}

/// [`move_to`] for `ids`; the notice `leaves` goes once the Move is sent. While a picker is open
/// no second opens; while another Move is asked about, this one waits its turn.
pub fn pick_folder(s: &mut Phantom, ids: Vec<TorrentId>, leaves: Option<NoticeId>, tx: &mut Tx) {
    if step(s, Command::Pick(Pick { ids, leaves }).into()) {
        drive(s, Some(tx));
    }
}

/// Moves the torrents of `ids` (the selection, in the list's order) that can move into `to`: asks
/// the service which clash, then each dialog in turn, then sends the Moves; `to` is the newest of
/// the recent folders (Move to ▸) once they're sent. While another Move is asked about, this one
/// waits its turn.
pub fn start(s: &mut Phantom, ids: Vec<TorrentId>, to: AbsolutePath) {
    let Some(move_) = prepare(s, ids, to, None) else { return };
    if step(s, Command::Start(move_).into()) {
        drive(s, None);
    }
}

/// Every frame: what the Move on the floor needs that wanted a `tx` (a picker whose turn came).
pub fn follow(s: &mut Phantom, tx: &mut Tx) {
    drive(s, Some(tx));
}

/// `event` to the machine; whether it took it.
fn step(s: &mut Phantom, event: machine::Event) -> bool {
    match machine::decide(&s.moving.state, &event) {
        Ok(state) => {
            s.moving.state = state;
            true
        }
        Err(_) => false,
    }
}

/// Carries out what the Move on the floor needs: sends its check, or opens its picker. A picker
/// needs a `tx`: without one it opens at the next frame ([`follow`]).
fn drive(s: &mut Phantom, mut tx: Option<&mut Tx>) {
    loop {
        match machine::next(&s.moving.state, &s.moving.begun) {
            None => return,
            Some(Do::Check(move_)) => {
                s.moving.begun = machine::Begun::Check;
                return check(s, move_);
            }
            Some(Do::Pick(pick)) => {
                let Some(tx) = tx.as_deref_mut() else { return };
                if open_picker(s, pick, tx) {
                    return;
                }
                // None of them can move any more: nothing to ask.
                step(s, Observed::Over.into());
            }
        }
    }
}

/// Opens the folder picker for `pick`, starting where the first torrent that can move is;
/// `false` when none can.
fn open_picker(s: &mut Phantom, pick: Pick, tx: &mut Tx) -> bool {
    let Pick { ids, leaves } = pick;
    let Some(first) = s.torrents.iter().find(|t| ids.contains(&t.id) && t.actions.does(Action::Move)) else { return false };
    let directory = first.location.as_ref().and_then(|l| l.parent()).map(|p| p.to_path_buf());
    let title = match ids.as_slice() {
        [_] => display::moving::move_picker(first.display_name()),
        _ => display::moving::move_picker_several(ids.len()),
    };
    let options = FileDialogOptions { title, directory, ..Default::default() };
    s.moving.begun = machine::Begun::Picker;
    tx.open_folder(options, move |s: &mut Phantom, chosen, tx| {
        s.moving.begun = machine::Begun::Nothing;
        match chosen {
            Ok(Some(folder)) => match client::absolute(&folder) {
                Ok(to) => {
                    let answer = prepare(s, ids, to, leaves).map_or(Observed::Over, Observed::Chosen);
                    step(s, answer.into());
                }
                Err(e) => {
                    step(s, Observed::Over.into());
                    unasked(s, &ids, &format!("{e:#}"));
                }
            },
            Ok(None) => {
                step(s, Observed::Over.into());
            }
            Err(e) => {
                step(s, Observed::Over.into());
                unasked(s, &ids, &display::app::cant_ask_for_folder(e));
            }
        }
        drive(s, Some(tx));
    });
    true
}

/// A Move of `ids` with no folder to go to: `why`, and Move to… to ask for one again.
fn unasked(s: &mut Phantom, ids: &[TorrentId], why: &str) {
    let actions = vec![retry::move_to(s, ids)];
    tell(s, ids.first().copied().unwrap_or_default(), why, actions);
}

/// The Move of those of `ids` that can move into `to`, the others skipped; none when none can.
fn prepare(s: &Phantom, ids: Vec<TorrentId>, to: AbsolutePath, leaves: Option<NoticeId>) -> Option<Move> {
    let mut order = Vec::new();
    let mut skipped = Vec::new();
    for id in &ids {
        match s.torrents.iter().find(|t| t.id == *id) {
            Some(t) if t.actions.does(Action::Move) => order.push(*id),
            Some(t) => skipped.push(Unmoved {
                id: *id,
                name: t.display_name().to_owned(),
                why: display::torrents::why_off(&[t.actions.get(Action::Move)]).unwrap_or_default().into(),
            }),
            // Not listed yet (a scene before its first snapshot): the service says whether it moves.
            None => order.push(*id),
        }
    }
    if order.is_empty() {
        return None;
    }
    Some(Move {
        to,
        order,
        skipped,
        selected: ids.len(),
        leaves,
        rename: None,
        place: None,
    })
}

/// Renames torrent `id` to `name` on disk, as a Move of it into its own folder under that name: it
/// waits its turn behind a Move asked about, and something at its files' paths there that isn't
/// its own brings the clash dialog, whose answer sends it again. Its Rename… renames it to
/// another name, asked about the same way; Cancel leaves it as it was.
pub fn rename_torrent(s: &mut Phantom, id: TorrentId, name: FileName) {
    let folder = s.torrents.iter().find(|t| t.id == id).and_then(|t| t.location.as_ref()?.parent().map(|p| p.to_path_buf()));
    // Not listed yet (a scene before its first snapshot): no dialog has a folder to name, and the
    // service says how it went.
    let Some(to) = folder.and_then(|folder| AbsolutePath::new(folder).ok()) else {
        return super::send_rename(s, id, name, None, |_, _| {});
    };
    let move_ = Move {
        to,
        order: vec![id],
        skipped: Vec::new(),
        selected: 1,
        leaves: None,
        rename: Some(name),
        place: None,
    };
    if step(s, Command::Start(move_).into()) {
        drive(s, None);
    }
}

/// Places torrent `id`'s files at `to` (by index, each at its path in the torrent's own folder),
/// as a Rename is: it waits its turn behind a Move asked about, and something at a new path that
/// isn't the torrent's own brings the clash dialog, about the folder the first goes into, whose
/// answer sends it again; Cancel leaves them where they were.
pub fn place_files(s: &mut Phantom, id: TorrentId, to: BTreeMap<usize, FilePath>) {
    let own = s.pane.details.as_ref().filter(|d| d.id == id).map(|d| d.location.to_path_buf());
    let folder = to.values().next().and_then(|p| p.to_path_buf().parent().map(|p| p.to_path_buf()));
    let Some(dialog) = own.zip(folder).and_then(|(own, folder)| AbsolutePath::new(own.join(folder)).ok()) else {
        return super::send_place(s, id, to, None, |_, _| {});
    };
    let files = s.pane.details.as_ref().filter(|d| d.id == id).map(|d| d.files.as_slice()).unwrap_or_default();
    let moved: Vec<_> = files
        .iter()
        .filter_map(|f| Some((f.path.parent()?.to_path_buf(), to.get(&f.index)?.to_path_buf().parent()?.to_path_buf())))
        .collect();
    let renames = matches!(moved.as_slice(), [(old, new)] if old == new);
    let place = Place { to, renames };
    let move_ = Move {
        to: dialog,
        order: vec![id],
        skipped: Vec::new(),
        selected: 1,
        leaves: None,
        rename: None,
        place: Some(place),
    };
    if step(s, Command::Start(move_).into()) {
        drive(s, None);
    }
}

/// Asks the service which torrents of `move_` clash, then the first dialog, or with none, sends
/// the Moves.
fn check(s: &mut Phantom, move_: Move) {
    if let (Some(name), [id]) = (move_.rename.clone(), move_.order.as_slice()) {
        return check_rename(s, *id, name, move_);
    }
    if let (Some(place), [id]) = (move_.place.clone(), move_.order.as_slice()) {
        return check_place(s, *id, place.to, move_);
    }
    let to = move_.to.clone();
    let ids = move_.order.clone();
    let names = BTreeMap::new();
    s.service.clashes(
        ids,
        to,
        names,
        Box::new(move |s: &mut Phantom, found: Result<Vec<proto::Clashing>, Failure>, tx: &mut Tx| {
            s.moving.begun = machine::Begun::Nothing;
            match found {
                Ok(found) => {
                    let clashing: VecDeque<_> = found.into_iter().map(|c| (c.id, c.files, c.other)).collect();
                    match dialog(s, &move_, &clashing, clashing.len()) {
                        Some(dialog) => {
                            let of = clashing.len();
                            step(s, Observed::Clashing(Asking { move_, clashing, chosen: BTreeMap::new(), of, dialog }).into());
                            // The question beats what's open to look at, which closes; behind the
                            // open dialog, another question, it waits.
                            opened(s);
                        }
                        None => {
                            step(s, Observed::Over.into());
                            send(s, move_, BTreeMap::new());
                        }
                    }
                }
                Err(e) => {
                    step(s, Observed::Over.into());
                    let id = move_.order.first().copied().unwrap_or_default();
                    let actions = retry::moving(s, &move_.order, move_.to.clone());
                    tell(s, id, &format!("{e:#}"), actions);
                }
            }
            drive(s, Some(tx));
        }),
    );
}

/// A Rename's check: the Rename itself, sent with no answer. Refused for a clash, the dialog asks
/// about it; any other end ends it, told as a Rename's.
fn check_rename(s: &mut Phantom, id: TorrentId, name: FileName, move_: Move) {
    super::send_rename(s, id, name, None, move |s: &mut Phantom, clashed: Option<Vec<Found>>| {
        s.moving.begun = machine::Begun::Nothing;
        let clashing: VecDeque<_> = clashed.into_iter().map(|files| (id, files, None)).collect();
        match dialog(s, &move_, &clashing, clashing.len()) {
            Some(dialog) => {
                step(s, Observed::Clashing(Asking { move_, clashing, chosen: BTreeMap::new(), of: 1, dialog }).into());
                opened(s);
            }
            None => {
                step(s, Observed::Over.into());
            }
        }
        drive(s, None);
    });
}

/// A Place's check (#358): the Place itself, sent with no answer, as a Rename's is.
fn check_place(s: &mut Phantom, id: TorrentId, to: BTreeMap<usize, FilePath>, move_: Move) {
    super::send_place(s, id, to, None, move |s: &mut Phantom, clashed: Option<Vec<Found>>| {
        s.moving.begun = machine::Begun::Nothing;
        let clashing: VecDeque<_> = clashed.into_iter().map(|files| (id, files, None)).collect();
        match dialog(s, &move_, &clashing, clashing.len()) {
            Some(dialog) => {
                step(s, Observed::Clashing(Asking { move_, clashing, chosen: BTreeMap::new(), of: 1, dialog }).into());
                opened(s);
            }
            None => {
                step(s, Observed::Over.into());
            }
        }
        drive(s, None);
    });
}

/// The dialog for the first of `clashing` of `move_`, `of` having clashed in all; none when none's
/// left.
fn dialog(s: &Phantom, move_: &Move, clashing: &VecDeque<(TorrentId, Vec<Found>, Option<TorrentId>)>, of: usize) -> Option<Clash> {
    let (id, found, other) = clashing.front()?;
    let (id, files, to, remaining) = (*id, Found::paths(found), move_.to.clone(), clashing.len() - 1);
    // Those answered by "Apply to the remaining" count as asked: it's the next one's place.
    let at = of - clashing.len() + 1;
    let (renames, places) = (move_.rename.clone(), move_.place.is_some());
    let renames_file = move_.place.as_ref().is_some_and(|p| p.renames);
    let rows = match other {
        Some(_) => Vec::new(),
        None => rows(found),
    };
    Some(Clash {
        id,
        name: name(s, id),
        to,
        files,
        rows,
        remaining,
        at,
        of,
        apply_to_rest: false,
        other: *other,
        explained: None,
        renames,
        places,
        renames_file,
    })
}

/// A row for each file found, at Rename (nothing is trashed) with the name it suggests: its own,
/// numbered, that no other row's file in the same folder has.
fn rows(found: &[Found]) -> Vec<Row> {
    let name_of = |f: &Found| f.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let key = |f: &Found, name: &str| (f.path.parent().map(|p| p.to_path_buf()), name.to_lowercase());
    let taken: BTreeSet<_> = found.iter().map(|f| key(f, &name_of(f))).collect();
    let mut given = BTreeSet::new();
    found
        .iter()
        .map(|f| {
            let name = name_of(f);
            let suggest = (2..)
                .map(|n| display::moving::clash_numbered(&name, n))
                .find(|candidate| !taken.contains(&key(f, candidate)) && !given.contains(&key(f, candidate)))
                .unwrap_or_else(|| name.clone());
            given.insert(key(f, &suggest));
            Row { index: f.index, pick: proto::Clash::Rename, suggest, name: None }
        })
        .collect()
}

/// The next clash's dialog, or, with none left to ask, the Moves.
fn go_on(s: &mut Phantom) {
    let Some(asking) = s.moving.asking() else { return };
    match dialog(s, &asking.move_, &asking.clashing, asking.of) {
        Some(next) => {
            if let Some(asking) = s.moving.asking_mut() {
                asking.dialog = next;
            }
        }
        None => {
            let Asking { move_, chosen, .. } = asking.clone();
            step(s, Observed::Over.into());
            send(s, move_, chosen);
            drive(s, None);
        }
    }
}

/// Cancel in the clash dialog: the torrent it asks about isn't moved, and with "Apply to the
/// remaining" ticked, nor is any still to be asked.
pub fn cancel(s: &mut Phantom) {
    let rest = s.moving.dialog().is_some_and(|c| c.apply_to_rest);
    answer(s, Choice::Skip, rest);
}

/// The dialog's verb (Move, Rename), or Return in a name field: the rows' choices answer for the
/// torrent asked about, and with "Apply to the remaining" ticked, the top row's for every one still
/// to be asked it's offered to. A name that isn't one a file can have keeps the dialog open, its
/// field saying why.
pub fn submit(s: &mut Phantom) {
    let Some(clash) = s.moving.dialog_mut() else { return };
    let mut refused = false;
    for row in &mut clash.rows {
        let Some(name) = row.name.as_mut().filter(|_| row.pick == proto::Clash::Rename) else { continue };
        let text = name.field.text.clone();
        if let Err(problem) = FileName::new(text.clone()) {
            name.refused = Some((text, problem));
            // The first refused name takes the focus.
            name.field.focused = !refused;
            refused = true;
        }
    }
    if refused {
        return;
    }
    let (rest, files) = clash.choices();
    let more = clash.apply_to_rest;
    answer(s, Choice::Answer { rest, files }, more);
}

/// `choice` for the torrent asked about, and with `rest`, for those still to be asked it's offered
/// to: the same for Cancel, only the top row's `rest` for an answer.
fn answer(s: &mut Phantom, choice: Choice, rest: bool) {
    let Some(asking) = s.moving.asking_mut() else { return };
    let mut answered: Vec<_> = asking.clashing.pop_front().into_iter().collect();
    // The others get the top row's choice; the files picked one by one are this torrent's own.
    let general = match &choice {
        Choice::Answer { rest, .. } => Choice::Answer { rest: *rest, files: BTreeMap::new() },
        Choice::Skip => Choice::Skip,
    };
    if rest {
        let offered = |other: &Option<TorrentId>| other.is_none() || choice == Choice::Skip;
        let (to, left): (VecDeque<_>, VecDeque<_>) = asking.clashing.drain(..).partition(|(_, _, other)| offered(other));
        asking.chosen.extend(to.into_iter().map(|(id, found, _)| (id, (general.clone(), found))));
        asking.clashing = left;
    }
    if let Some((id, found, _)) = answered.pop() {
        asking.chosen.insert(id, (choice, found));
    }
    go_on(s);
}

/// A row's choice (`Some(i)`), or the top row's for every row (`None`), picked: Rename in a row
/// opens its name field holding the suggested name, in the top row it numbers them all; the other
/// two close the field.
pub fn pick(s: &mut Phantom, row: Option<usize>, pick: proto::Clash) {
    let Some(clash) = s.moving.dialog_mut() else { return };
    let at = |i: usize| (i < clash.rows.len()).then_some(i);
    let targets: Vec<usize> = match row {
        Some(i) => at(i).into_iter().collect(),
        None => (0..clash.rows.len()).collect(),
    };
    for i in targets {
        let row_ = &mut clash.rows[i];
        let opens = row.is_some() && pick == proto::Clash::Rename && row_.name.is_none();
        row_.pick = pick;
        if opens {
            row_.name = Some(name_field(&row_.suggest));
        } else if pick != proto::Clash::Rename || row.is_none() {
            row_.name = None;
        }
    }
}

/// The name field of a row's Rename, focused, holding `name` with the part before its extension
/// selected: #335's field.
fn name_field(name: &str) -> NameField {
    let mut field = TextEdit::new(name.to_owned());
    field.anchor = 0;
    field.focus = super::renaming::stem(name);
    field.focused = true;
    NameField { field, refused: None }
}

/// Escape in a row's name field: back to Rename with no name given (the service numbers it).
pub fn close_name(s: &mut Phantom, row: usize) {
    if let Some(row) = s.moving.dialog_mut().and_then(|c| c.rows.get_mut(row)) {
        row.name = None;
    }
}

/// Ticks or unticks "Apply to the remaining N".
pub fn apply_to_rest(s: &mut Phantom) {
    if let Some(clash) = s.moving.dialog_mut() {
        clash.apply_to_rest = !clash.apply_to_rest;
    }
}

/// The pointer came to rest on choice `key` (`Some`), or left it: its tooltip shows while it rests.
pub fn explain(s: &mut Phantom, key: &str, resting: bool) {
    if let Some(clash) = s.moving.dialog_mut() {
        match resting {
            true => clash.explained = Some(key.to_owned()),
            false if clash.explained.as_deref() == Some(key) => clash.explained = None,
            false => {}
        }
    }
}

/// Show in list, in a clash with another listed torrent's files: this torrent's question ends as
/// Cancel's does (it isn't moved, only it: the box doesn't count), then the list selects that
/// other torrent alone and scrolls it into view, its details in the pane. With more to ask, the
/// next dialog follows.
pub fn show_in_list(s: &mut Phantom, tx: &mut Tx) {
    let Some(other) = s.moving.dialog().and_then(|c| c.other) else { return };
    answer(s, Choice::Skip, false);
    s.table.reveal(other.to_string(), tx);
    super::follow_selection(&mut *s.service, &s.table, &s.torrents, &mut s.pane);
}

/// Shows the `i`th clashing file in Finder (another torrent's place, where none was found); the
/// dialog stays open, for the choice.
pub fn reveal(s: &mut Phantom, i: usize) {
    let Some(clash) = s.moving.dialog() else { return };
    let path = clash.files.get(i).map_or_else(|| clash.to.join(&clash.name), |f| f.to_path_buf());
    crate::model::opening::show(s, &path, Show::Reveal);
}

/// A clash's answer (#1332): `rest` for every clashing file but those `files` names, by index, for
/// what was `found`.
pub(crate) fn answered(rest: proto::Clash, files: BTreeMap<usize, proto::Choice>, found: Vec<Found>) -> proto::Answered {
    proto::Answered { rest, files, found }
}

/// Sends the Moves of those that weren't skipped (`chosen` says what to do with each that clashed),
/// in the list's order, and tells how they went. A name the service finds taken by then asks again.
fn send(s: &mut Phantom, move_: Move, chosen: BTreeMap<TorrentId, (Choice, Vec<Found>)>) {
    if let (Some(name), [id]) = (move_.rename.clone(), move_.order.as_slice()) {
        return send_rename(s, *id, name, chosen.get(id).cloned());
    }
    if let (Some(place), [id]) = (move_.place.clone(), move_.order.as_slice()) {
        if let Some((Choice::Answer { rest, files }, found)) = chosen.get(id).cloned() {
            let (id, to) = (*id, place.to.clone());
            // A name taken by now: the Place is asked about afresh.
            super::send_place(s, id, place.to, Some(answered(rest, files, found)), move |s, taken| {
                if taken.is_some() {
                    place_files(s, id, to);
                }
            });
        }
        return;
    }
    let Move { to, order, mut skipped, selected, leaves, .. } = move_;
    let mut moves = Vec::new();
    for id in order {
        match chosen.get(&id) {
            Some((Choice::Skip, _)) => {
                skipped.push(Unmoved { id, name: name(s, id), why: display::moving::not_moved(&NotMoved::Cancelled).into() })
            }
            Some((Choice::Answer { rest, files }, found)) => {
                moves.push(MoveOf { id, clash: Some(answered(*rest, files.clone(), found.clone())), name: None })
            }
            None => moves.push(MoveOf { id, clash: None, name: None }),
        }
    }
    if moves.is_empty() {
        // The only torrent, its Move cancelled in its dialog: as asked, nothing to tell.
        if selected != 1 {
            tell_selection(s, selected, 0, skipped, &to);
        }
        return;
    }
    // Sent, even if only some: the notice's buttons were for the whole, and what's not sent was
    // answered for in a dialog.
    if let Some(notice) = leaves {
        s.bar.take(notice);
    }
    s.recent.record(to.clone());
    let sent: Vec<TorrentId> = moves.iter().map(|m| m.id).collect();
    s.service.moves(
        to.clone(),
        moves,
        Box::new(move |s: &mut Phantom, failed: Vec<(TorrentId, Failure)>, _: &mut Tx| {
            // Taken back by an Undo before it ended: not a failure, and the Undo tells it.
            let failed: Vec<(TorrentId, Failure)> =
                failed.into_iter().filter(|(_, e)| !matches!(e, Failure::Refused(Refusal::Undone))).collect();
            // A name chosen for a file that something took by now: asked about again, afresh.
            let (taken, failed): (Vec<_>, Vec<_>) = failed.into_iter().partition(|(_, e)| name_taken(e));
            if !taken.is_empty() {
                start(s, taken.into_iter().map(|(id, _)| id).collect(), to.clone());
            }
            match (selected, sent.as_slice()) {
                (1, [id]) => one(s, *id, failed, &to),
                _ => {
                    let moved = sent.iter().filter(|id| failed.iter().all(|(f, _)| f != *id)).count();
                    let mut unmoved = skipped;
                    unmoved.extend(failed.iter().map(|(id, failure)| unmoved_by(s, *id, failure)));
                    tell_selection(s, selected, moved, unmoved, &to);
                }
            }
        }),
    );
}

/// The service refused because a name chosen for a file is taken now.
fn name_taken(failure: &Failure) -> bool {
    matches!(failure, Failure::Refused(Refusal::Torrent { why: TorrentRefusal::NameTaken { .. }, .. }))
}

/// A Rename of torrent `id` to `name` once its dialog answered `chosen`: sent again with the answer,
/// for the files it was asked about; a name taken by now asks afresh; Cancel nothing, as it was.
fn send_rename(s: &mut Phantom, id: TorrentId, name: FileName, chosen: Option<(Choice, Vec<Found>)>) {
    if let Some((Choice::Answer { rest, files }, found)) = chosen {
        let again = name.clone();
        super::send_rename(s, id, name, Some(answered(rest, files, found)), move |s, taken| {
            if taken.is_some() {
                rename_torrent(s, id, again);
            }
        });
    }
}

/// The failure of a Move of the only torrent selected, as it's told: an error notice, but not one a
/// Remove, a Delete or Cancel move asked for.
fn one(s: &mut Phantom, id: TorrentId, failed: Vec<(TorrentId, Failure)>, to: &AbsolutePath) {
    let Some((_, failure)) = failed.into_iter().next() else { return };
    if cancelled(&failure) {
        return;
    }
    let name = name(s, id);
    let (what, why) = display::torrents::command_failure(&name, &failure);
    told(s, AddFailure { what, why, request: None }, retry::moving(s, &[id], to.clone()));
}

/// A Move that failed, as a line of the notice's list: the torrent and why, which names it no
/// more ("Its new folder changed while it waited: …").
fn unmoved_by(s: &Phantom, id: TorrentId, failure: &Failure) -> Unmoved {
    match failure {
        _ if cancelled(failure) => Unmoved { id, name: name(s, id), why: display::moving::not_moved(&NotMoved::Cancelled).into() },
        Failure::Refused(Refusal::Torrent { why, .. }) => Unmoved { id, name: name(s, id), why: display::torrents::refused_why(why) },
        Failure::Refused(_) | Failure::Failed(_) | Failure::Lost(_) | Failure::Stuck { .. } | Failure::Error(_) => {
            let (what, why) = display::torrents::command_failure(&name(s, id), failure);
            Unmoved { id, name: what, why }
        }
    }
}

/// What the person asked for meanwhile: a Remove, a Delete or Cancel move.
fn cancelled(failure: &Failure) -> bool {
    matches!(failure, Failure::Refused(Refusal::Torrent { why: TorrentRefusal::NotMoved { why: NotMoved::Cancelled, .. }, .. }))
}

/// A selection's Move once it ended: "Moved 2 of 3", with those that didn't, and why, in the list.
/// Nothing is told when every torrent moved.
fn tell_selection(s: &mut Phantom, selected: usize, moved: usize, unmoved: Vec<Unmoved>, to: &AbsolutePath) {
    if unmoved.is_empty() {
        return;
    }
    let list = Listing::of_entries(unmoved.iter().map(|u| (u.name.as_str(), &u.why)));
    let left: Vec<TorrentId> = unmoved.iter().map(|u| u.id).collect();
    let actions = retry::moving(s, &left, to.clone());
    s.bar.tell(Notice { more: Some(list), ..Notice::warning(display::moving::moved_of(moved, selected)) }.with_actions(actions));
}

fn name(s: &Phantom, id: TorrentId) -> String {
    s.torrents.iter().find(|t| t.id == id).map_or_else(|| display::app::unnamed_torrent(id), |t| t.display_name().to_owned())
}

/// A Move that couldn't be asked, `id` its first torrent: `why`, and the buttons that ask again.
fn tell(s: &mut Phantom, id: TorrentId, why: &str, actions: Vec<NoticeAction>) {
    told(s, AddFailure { what: name(s, id), why: display::sentence(why).into(), request: None }, actions);
}

/// A Move that failed, as any failed command is told: "Couldn't move “name”", and why under it.
fn told(s: &mut Phantom, failed: AddFailure, actions: Vec<NoticeAction>) {
    let title = display::torrents::command_failed_of(Action::Move, &failed.what);
    s.bar.tell(
        Notice { more: Some(Listing::reason(&failed.why)), ..Notice::error(title).naming(failed.what.as_str()) }.with_actions(actions),
    );
}
