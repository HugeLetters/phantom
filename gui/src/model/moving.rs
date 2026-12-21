//! Move to… (#24, #270): the row menu's item asks for one folder (the system's picker, starting
//! where the first torrent that can move is) and moves the selected torrents that can into it, each
//! as it would be on its own; those that can't are skipped. Before anything moves the service says
//! which of them clash with files already in the folder (`Request::Clashes`), and the clash dialog
//! asks about each, one after another, in the list's order: Use existing or Replace is that
//! torrent's choice, Cancel skips only it, and "Apply to the remaining N" gives the same answer to
//! the rest (those it's offered to: another torrent's files are never replaced nor used). Rename…
//! moves that torrent in under a name typed in the dialog, a field with #335's rules and notes; a
//! name is one torrent's, so the box is hidden meanwhile. Names given are checked again before
//! anything is sent (`Request::Clashes` with `names`, #1019: the machine's Asking → Checking): a name
//! something is at asks again, about that torrent under it, the other answers kept; only a name taken
//! after that, while the Move waits its turn, is told in a notice. For a clash with another listed
//! torrent's files the dialog offers only Show in list (which skips it, as Cancel does, and selects
//! that torrent), Cancel and Rename…. Then one request moves them all (`Request::Moves`), which the service runs one after
//! another in that order, each saying Waiting to move till its turn.
//!
//! One torrent that fails is told as an error notice, as ever; a selection tells once all have
//! ended: "Moved 2 of 3", the torrents that didn't, and why, in its list.
//!
//! A Rename (#331) goes through the same machine, as a Move of its one torrent into its own folder
//! under the new name (rule 7: Rename follows Move): its check is the Rename itself, sent with no
//! answer, and a clash it's refused with is the dialog's, whose answer sends it again. So does a
//! Place of files inside a torrent's own folder (#358, Move to Folder… and a file's Rename…), its
//! dialog asking about the folder the files go into. Its Rename… (#1019) asks the service for free
//! paths (`FreePlaces`) and turns the paths into a name field for each clashing file; Return sends
//! the Place again at the new paths, with no answer, so the service refuses it whole if a name is
//! taken by now, and the dialog asks only about the files still clashing, the other names kept.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use client::{Failure, display};
use proto::{AbsolutePath, Action, FileName, FilePath, Found, MoveOf, NameProblem, NotMoved, Refusal, TorrentId, TorrentRefusal};
use rune::{FileDialogOptions, TextEdit, Tx};

use super::{AddFailure, Phantom, placing, retry};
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
    pub remaining: usize,
    /// Where it is among the selection's clashes, 1 first, and how many there are: the title's
    /// counter ("· 1 of 3"), none for one alone.
    pub at: usize,
    pub of: usize,
    /// "Apply to the remaining N" is ticked: the choice goes to every torrent still to be asked.
    pub apply_to_rest: bool,
    /// The files are another listed torrent's, this one: only Show in list, Cancel and Rename… (#270).
    pub other: Option<TorrentId>,
    /// Rename… is open: the name it takes in `to`.
    pub renaming: Option<Naming>,
    /// The choice (its key) the pointer rests on, whose tooltip says what it does.
    pub explained: Option<String>,
    /// A Rename to this name asks, not a Move: `to` is the torrent's own folder.
    pub renames: Option<FileName>,
    /// A Place of files asks (#358): `to` is the folder inside the torrent's own they go into.
    pub places: bool,
    /// Rename… is open for a Place's clashing files (#1019): a name field for each.
    pub names: Option<Names>,
}

/// Rename… in a Place's clash dialog (#1019): a name field for each clashing file, in the order of
/// their indices.
#[derive(Debug, Clone, PartialEq)]
pub struct Names {
    pub fields: Vec<NameField>,
    /// A file's Rename… started the Place: the field's button says Rename, not Move.
    pub renames: bool,
}

/// One clashing file's name field.
#[derive(Clone, PartialEq)]
pub struct NameField {
    /// The file's index as listed.
    pub index: usize,
    /// The folder it goes into inside the torrent's own, with its `/` (empty at the top).
    pub folder: String,
    /// The name that clashes, which the title says.
    pub was: String,
    pub field: TextEdit,
    /// Why the name sent with Return isn't taken, with that text: shown until the text changes.
    pub refused: Option<(String, placing::Refused)>,
}

impl NameField {
    /// Why the text in the field isn't taken, while it's the text Return was refused for.
    pub fn note(&self) -> Option<String> {
        self.refused.as_ref().filter(|(text, _)| *text == self.field.text).map(|(_, why)| why.words())
    }
}

impl std::fmt::Debug for NameField {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NameField").field("index", &self.index).field("text", &self.field.text).field("refused", &self.refused).finish()
    }
}

/// The clash dialog's name field, while Rename… is open: as #335's in a row.
#[derive(Clone, PartialEq)]
pub struct Naming {
    pub field: TextEdit,
    /// Why the name sent with Return isn't one, with that text: shown until the text changes.
    pub refused: Option<(String, NameProblem)>,
}

impl Naming {
    /// Why the name in the field isn't one, while it's the text Return was refused for.
    pub fn note(&self) -> Option<NameProblem> {
        self.refused.as_ref().filter(|(text, _)| *text == self.field.text).map(|(_, p)| *p)
    }
}

impl std::fmt::Debug for Naming {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Naming").field("text", &self.field.text).field("refused", &self.refused).finish()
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
    Use(proto::Clash),
    /// Rename…: it moves in under this name, nothing of what's there answered for.
    Rename(FileName),
    /// Rename… of a Place's clashing files: the Place again, at these paths, nothing answered for (#1019).
    Place(BTreeMap<usize, FilePath>),
    /// Cancel: it isn't moved, the others are.
    Skip,
}

/// Move to…, as one machine ([`machine`]): which Move has the floor, and which wait their turn.
#[derive(Debug, Default)]
pub struct Moving {
    state: machine::State,
    /// What's under way for the Move on the floor: its picker open, or its check sent.
    begun: machine::Begun,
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
        let move_ = Move {
            to,
            order,
            skipped: Vec::new(),
            selected: 1,
            leaves: None,
            rename,
            place,
            named: BTreeMap::new(),
            answered: BTreeMap::new(),
        };
        let clashing = VecDeque::from([(clash.id, Vec::new(), clash.other)]);
        let now = Asking { move_, clashing, chosen: BTreeMap::new(), of: 1, dialog: clash };
        Moving { state: State::Asking { now, waiting: VecDeque::new() }, begun: machine::Begun::Nothing }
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
    /// The names given in the dialogs to torrents of the Move (Rename…, #1019): checked again before
    /// anything is sent, and the Move of each is under its name.
    named: BTreeMap<TorrentId, FileName>,
    /// What was answered already, for the torrents the check asks about again: those aren't asked again.
    answered: BTreeMap<TorrentId, (Choice, Vec<Found>)>,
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
        named: BTreeMap::new(),
        answered: BTreeMap::new(),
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
        named: BTreeMap::new(),
        answered: BTreeMap::new(),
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
        named: BTreeMap::new(),
        answered: BTreeMap::new(),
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
    // Checked again after Rename… (#1019): only the torrents given a name that nothing was answered for.
    let (ids, names) = match move_.named.is_empty() {
        true => (move_.order.clone(), BTreeMap::new()),
        false => {
            let ids: Vec<TorrentId> =
                move_.order.iter().copied().filter(|id| move_.named.contains_key(id) && !move_.answered.contains_key(id)).collect();
            let names = ids.iter().filter_map(|id| Some((*id, move_.named.get(id)?.clone()))).collect();
            (ids, names)
        }
    };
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
                            let chosen = move_.answered.clone();
                            step(s, Observed::Clashing(Asking { move_, clashing, chosen, of, dialog }).into());
                            // The question beats what's open to look at, which closes; behind the
                            // open dialog, another question, it waits.
                            crate::overlay::opening(s, Overlay::Clash);
                        }
                        None => {
                            step(s, Observed::Over.into());
                            let answered = move_.answered.clone();
                            send(s, move_, answered);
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
                crate::overlay::opening(s, Overlay::Clash);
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
                crate::overlay::opening(s, Overlay::Clash);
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
    let (id, files, other) = clashing.front()?;
    let (id, files, to, remaining) = (*id, Found::paths(files), move_.to.clone(), clashing.len() - 1);
    // Those answered by "Apply to the remaining" count as asked: it's the next one's place.
    let at = of - clashing.len() + 1;
    // Asked again about a name it was given: the question is about the torrent under it.
    let name = move_.named.get(&id).map_or_else(|| name(s, id), |named| named.to_string());
    let (renames, places) = (move_.rename.clone(), move_.place.is_some());
    Some(Clash {
        id,
        name,
        to,
        files,
        remaining,
        at,
        of,
        apply_to_rest: false,
        other: *other,
        renaming: None,
        explained: None,
        renames,
        places,
        names: None,
    })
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
            let Asking { mut move_, mut chosen, .. } = asking.clone();
            // A Move of torrents (not a Rename's or a Place's own asking again): the names given are
            // checked again before anything is sent (#1019), the other answers kept.
            if move_.rename.is_none() && move_.place.is_none() {
                let renamed: Vec<TorrentId> =
                    chosen.iter().filter(|(_, (c, _))| matches!(c, Choice::Rename(_))).map(|(id, _)| *id).collect();
                for id in &renamed {
                    if let Some((Choice::Rename(name), _)) = chosen.remove(id) {
                        move_.named.insert(*id, name);
                    }
                }
                if !renamed.is_empty() {
                    move_.answered = chosen;
                    step(s, Observed::Renamed(move_).into());
                    return drive(s, None);
                }
            }
            step(s, Observed::Over.into());
            send(s, move_, chosen);
            drive(s, None);
        }
    }
}

/// The clash dialog's choice for the torrent it asks about (`None`, Cancel: skip it), and, with
/// "Apply to the remaining" ticked, for every one still to be asked.
/// While Rename… is open the box is hidden: Cancel skips only this one. Replace and Use existing
/// go to the rest whose files aren't another torrent's; those are still asked about.
pub fn choose(s: &mut Phantom, choice: Option<proto::Clash>) {
    let rest = s.moving.dialog().is_some_and(|c| c.apply_to_rest && c.renaming.is_none());
    answer(s, choice.map_or(Choice::Skip, Choice::Use), rest);
}

/// `choice` for the torrent asked about, and with `rest`, for those still to be asked it's offered to.
fn answer(s: &mut Phantom, choice: Choice, rest: bool) {
    let Some(asking) = s.moving.asking_mut() else { return };
    let mut answered: Vec<_> = asking.clashing.pop_front().into_iter().collect();
    if rest {
        let offered = |other: &Option<TorrentId>| other.is_none() || choice == Choice::Skip;
        let (to, left): (VecDeque<_>, VecDeque<_>) = asking.clashing.drain(..).partition(|(_, _, other)| offered(other));
        answered.extend(to);
        asking.clashing = left;
    }
    asking.chosen.extend(answered.into_iter().map(|(id, found, _)| (id, (choice.clone(), found))));
    go_on(s);
}

/// Rename…: asks the service for a name that is free in the folder now, as the dialog's name field
/// opens (never with the name that clashes): see [`rename_opens`]. With none to suggest it opens with
/// the torrent's own.
pub fn rename(s: &mut Phantom) {
    let Some(clash) = s.moving.dialog() else { return };
    if clash.places {
        return rename_files(s);
    }
    let (id, to) = (clash.id, clash.to.clone());
    s.service.free_name(
        id,
        to,
        Box::new(move |s: &mut Phantom, found: Result<proto::FileName, Failure>, _: &mut Tx| match found {
            Ok(name) => rename_opens(s, id, name.as_str()),
            // No free name to suggest: the field opens with the torrent's own, to change by hand.
            Err(_) => {
                let own = s.moving.dialog().filter(|c| c.id == id).map(|c| c.name.clone());
                if let Some(own) = own {
                    rename_opens(s, id, &own);
                }
            }
        }),
    );
}

/// The name field opens, focused, with `name`, the free one: the same selection as #335's field in
/// a row ([`super::renaming::selected_end`]). Nothing opens if the dialog is another torrent's by now.
///
/// The dialog doesn't have the torrent's files, whoever's the clash is with; the service does, and
/// numbers a name before its extension only for a torrent of one file. So it's one file when the
/// name is the torrent's own extension after a ` (n)`.
fn rename_opens(s: &mut Phantom, id: TorrentId, name: &str) {
    let Some(clash) = s.moving.dialog_mut().filter(|c| c.id == id) else { return };
    let extension = &clash.name[super::renaming::stem(&clash.name)..];
    let one_file = !extension.is_empty() && name.strip_suffix(extension).is_some_and(|numbered| numbered.ends_with(')'));
    let mut field = TextEdit::new(name.to_owned());
    field.anchor = 0;
    field.focus = super::renaming::selected_end(name, one_file);
    field.focused = true;
    clash.renaming = Some(Naming { field, refused: None });
}

/// Return in the name field, or Move: the torrent moves in under the name typed, if it's one a
/// file can have; else the field stays, saying why. It answers only this torrent.
pub fn submit_name(s: &mut Phantom) {
    let Some(naming) = s.moving.dialog_mut().and_then(|c| c.renaming.as_mut()) else { return };
    let text = naming.field.text.clone();
    match FileName::new(text.clone()) {
        Ok(name) => answer(s, Choice::Rename(name), false),
        Err(problem) => {
            naming.refused = Some((text, problem));
            naming.field.focused = true;
        }
    }
}

/// Escape in the name field: back to the dialog's choices, the box as it was.
pub fn close_name(s: &mut Phantom) {
    if let Some(clash) = s.moving.dialog_mut() {
        clash.renaming = None;
        clash.names = None;
    }
}

/// Rename… in a Place's clash dialog (#1019): asks the service for free paths for the whole Place
/// ([`proto::Request::FreePlaces`]), then a name field opens for each clashing file, holding its
/// free name. With none to suggest the fields open with the names that clash, to change by hand.
fn rename_files(s: &mut Phantom) {
    let Some(asking) = s.moving.asking() else { return };
    let (Some(place), id, clashing) = (asking.move_.place.clone(), asking.dialog.id, asking.dialog.files.clone()) else { return };
    s.service.free_places(
        id,
        place.to.clone(),
        Box::new(move |s: &mut Phantom, found: Result<BTreeMap<usize, FilePath>, Failure>, _: &mut Tx| {
            let free = found.unwrap_or_else(|_| place.to.clone());
            names_open(s, id, &place, &clashing, &free);
        }),
    );
}

/// The name fields open, the first focused: one for each file of `place` whose new path is one of
/// `clashing` (absolute), holding its name in `free`, the part before its extension selected. Nothing
/// opens if the dialog is another torrent's by now, or already shows them.
fn names_open(s: &mut Phantom, id: TorrentId, place: &Place, clashing: &[AbsolutePath], free: &BTreeMap<usize, FilePath>) {
    let Some(clash) = s.moving.dialog_mut().filter(|c| c.id == id && c.names.is_none()) else { return };
    let ends = |path: &std::path::Path, tail: &std::path::Path| {
        let lower = |p: &std::path::Path| p.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect::<Vec<_>>();
        lower(path).ends_with(&lower(tail))
    };
    let mut indices = BTreeSet::new();
    for found in clashing {
        // The longest path it ends with: `S1/b.bin` over `b.bin`; of two in another case, the one spelled so.
        let spelled = |path: &FilePath| found.ends_with(path.to_path_buf());
        let own = place.to.iter().filter(|(_, path)| ends(found, &path.to_path_buf()));
        let own = own.max_by_key(|(_, path)| (path.parts().count(), spelled(path)));
        indices.extend(own.map(|(i, _)| *i));
    }
    let mut fields = Vec::new();
    for index in indices {
        let was = &place.to[&index];
        let (folder, was_name) = split(was);
        let name = free.get(&index).map_or_else(|| was_name.clone(), |p| split(p).1);
        let mut field = TextEdit::new(name.clone());
        field.anchor = 0;
        field.focus = super::renaming::stem(&name);
        field.focused = fields.is_empty();
        fields.push(NameField { index, folder, was: was_name, field, refused: None });
    }
    if !fields.is_empty() {
        clash.names = Some(Names { fields, renames: place.renames });
    }
}

/// A path's folder, with its `/` (empty at the top), and its name.
fn split(path: &FilePath) -> (String, String) {
    match path.as_str().rsplit_once('/') {
        Some((folder, name)) => (format!("{folder}/"), name.to_owned()),
        None => (String::new(), path.as_str().to_owned()),
    }
}

/// Return in a name field, or Rename or Move: the Place is sent again at the new paths, with no
/// answer to a clash, if every name is one a file can have and none meets another file of the
/// torrent's, or another field's, as [`placing::check_at`] judges it; else nothing is sent, and a
/// tooltip under the field says why until its text changes. What's taken by now asks again.
pub fn submit_names(s: &mut Phantom) {
    let Some(asking) = s.moving.asking() else { return };
    let (Some(names), Some(place), id) = (asking.dialog.names.as_ref(), asking.move_.place.as_ref(), asking.dialog.id) else { return };
    let mut to = place.to.clone();
    let mut refuse: Option<(usize, placing::Refused)> = None;
    for (at, f) in names.fields.iter().enumerate() {
        let named = FileName::new(f.field.text.clone()).map_err(placing::Refused::Name);
        match named.and_then(|name| FilePath::new(format!("{}{name}", f.folder)).map_err(placing::Refused::Name)) {
            Ok(path) => {
                to.insert(f.index, path);
            }
            Err(why) => {
                refuse = Some((at, why));
                break;
            }
        }
    }
    if refuse.is_none() {
        let details = s.pane.details.as_ref().filter(|d| d.id == id);
        let (files, tells_cases) = details.map(|d| (d.files.as_slice(), d.tells_cases)).unwrap_or_default();
        if let Err((index, why)) = placing::check_at(files, &to, tells_cases) {
            let folded = |p: &FilePath| proto::layout::folded(p.as_str(), tells_cases);
            let at = names
                .fields
                .iter()
                .position(|f| f.index == index)
                .or_else(|| names.fields.iter().position(|f| to.get(&index).is_some_and(|p| folded(p) == folded(&to[&f.index]))))
                .unwrap_or(0);
            refuse = Some((at, why));
        }
    }
    match refuse {
        None => answer(s, Choice::Place(to), false),
        Some((at, why)) => {
            if let Some(names) = s.moving.dialog_mut().and_then(|c| c.names.as_mut()) {
                for f in &mut names.fields {
                    f.field.focused = false;
                }
                let f = &mut names.fields[at];
                f.refused = Some((f.field.text.clone(), why));
                f.field.focused = true;
            }
        }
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
/// in the list's order, and tells how they went.
fn send(s: &mut Phantom, move_: Move, chosen: BTreeMap<TorrentId, (Choice, Vec<Found>)>) {
    if let (Some(name), [id]) = (move_.rename.clone(), move_.order.as_slice()) {
        return send_rename(s, *id, name, chosen.get(id).cloned());
    }
    if let (Some(place), [id]) = (move_.place.clone(), move_.order.as_slice()) {
        match chosen.get(id).cloned() {
            Some((Choice::Use(choice), found)) => {
                super::send_place(s, *id, place.to, Some(answered(choice, BTreeMap::new(), found)), |_, _| {});
            }
            // Rename…: each file under the name its field has, beside what's there (#1019, #1332).
            Some((Choice::Place(to), found)) => {
                let named = |path: &proto::FilePath| FileName::new(path.parts().last().unwrap_or_default()).ok();
                let files = to.iter().filter_map(|(i, path)| Some((*i, proto::Choice::Rename { name: named(path)? }))).collect();
                super::send_place(s, *id, place.to, Some(answered(proto::Clash::Rename, files, found)), |_, _| {});
            }
            Some((Choice::Rename(_) | Choice::Skip, _)) | None => {}
        }
        return;
    }
    let Move { to, order, mut skipped, selected, leaves, named, .. } = move_;
    let mut moves = Vec::new();
    for id in order {
        match chosen.get(&id) {
            Some((Choice::Skip, _)) => {
                skipped.push(Unmoved { id, name: name(s, id), why: display::moving::not_moved(&NotMoved::Cancelled).into() })
            }
            Some((Choice::Use(choice), found)) => {
                moves.push(MoveOf { id, clash: Some(answered(*choice, BTreeMap::new(), found.clone())), name: named.get(&id).cloned() })
            }
            Some((Choice::Rename(name), _)) => moves.push(MoveOf { id, clash: None, name: Some(name.clone()) }),
            // Only a Place's files are renamed so.
            Some((Choice::Place(_), _)) => {}
            None => moves.push(MoveOf { id, clash: None, name: named.get(&id).cloned() }),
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

/// A Rename of torrent `id` to `name` once its dialog answered `chosen`: sent again with the answer,
/// for the files it was asked about; Rename… a Rename to that name, asked about afresh; Cancel
/// nothing, as it was.
fn send_rename(s: &mut Phantom, id: TorrentId, name: FileName, chosen: Option<(Choice, Vec<Found>)>) {
    match chosen {
        Some((Choice::Use(choice), found)) => {
            super::send_rename(s, id, name, Some(answered(choice, BTreeMap::new(), found)), |_, _| {});
        }
        Some((Choice::Rename(other), _)) => rename_torrent(s, id, other),
        Some((Choice::Skip | Choice::Place(_), _)) | None => {}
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
