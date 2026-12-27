//! Move to… (#24, #270): the row menu's item asks for one folder (the system's picker, starting
//! where the first torrent that can move is) and moves the selected torrents that can into it, each
//! as it would be on its own; those that can't are skipped. Before anything moves the service says
//! which of them clash with files already in the folder (`Request::Clashes`), and the clash dialog
//! asks about each clashing file (#1332), one after another, the torrents in the list's order: Use
//! existing, Replace or Rename… is that file's answer, and "Apply to the remaining N" gives it to
//! every file still to be asked about, of every torrent (but where another listed torrent keeps its
//! files, which are never replaced nor used). Rename… opens a name field holding the file's name
//! numbered; the files it's applied to are numbered by the service. Cancel skips the whole torrent,
//! whatever was answered for its files, and goes on to the next. For a clash with another listed
//! torrent's files the dialog offers only Show in list (which skips it, as Cancel does, and selects
//! that torrent), Cancel and Rename…, which moves the torrent in under another name; those names are
//! checked again before anything is sent (`Request::Clashes` with `names`, #1019: the machine's Asking
//! → Checking), the other answers kept. Then one request moves them all (`Request::Moves`), which the
//! service runs one after another in that order, each saying Waiting to move till its turn. A name given
//! to a file that something took by then asks again, about that file alone.
//!
//! One torrent that fails is told as an error notice, as ever; a selection tells once all have
//! ended: "Moved 2 of 3", the torrents that didn't, and why, in its list.
//!
//! A Rename (#331) goes through the same machine, as a Move of its one torrent into its own folder
//! under the new name (rule 7: Rename follows Move): its check is the Rename itself, sent with no
//! answer, and a clash it's refused with is the dialog's, whose answer sends it again. So does a
//! Place of files inside a torrent's own folder (#358, Move to Folder… and a file's Rename…).

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

use client::{Failure, display};
use proto::layout::Spelling;
use proto::{AbsolutePath, Action, FileName, FilePath, Found, MoveOf, NotMoved, Refusal, TorrentId, TorrentRefusal};
use rune::{FileDialogOptions, TextEdit, Tx};

use super::{AddFailure, Phantom, placing, retry};
use crate::bar::machine::NoticeId;
use crate::notice::{Listing, Notice, NoticeAction};
use crate::overlay::Overlay;
use crate::platform::Show;
use crate::platform::names::Names;
use machine::{Command, Do, Observed, State};

mod machine;

/// The clash dialog, while it asks about one file of torrent `id`, called `name`: its new path, in
/// `to`, has a file at it already.
#[derive(Debug, Clone, PartialEq)]
pub struct Clash {
    pub id: TorrentId,
    pub name: String,
    pub to: AbsolutePath,
    /// The file asked about, one; against another listed torrent, every one of its files there.
    pub files: Vec<AbsolutePath>,
    /// How many more files "Apply to the remaining N" answers for: those of every torrent still to be
    /// asked about, but not where another listed torrent keeps its files.
    pub remaining: usize,
    /// Where it is among what's asked, 1 first, and how many there are: the title's counter ("· 3 of
    /// 18"), none for one alone. Another listed torrent's files count as one.
    pub at: usize,
    pub of: usize,
    /// "Apply to the remaining N" is ticked: the answer goes to every file it counts.
    pub apply_to_rest: bool,
    /// The files are another listed torrent's, this one: only Show in list, Cancel and Rename… (#270).
    pub other: Option<TorrentId>,
    /// Rename… is open: the name the file takes beside the one there; against another torrent, the
    /// name the whole torrent takes in `to`.
    pub renaming: Option<Naming>,
    /// The choice (its key) the pointer rests on, whose tooltip says what it does.
    pub explained: Option<String>,
    /// A Rename to this name asks, not a Move: `to` is the torrent's own folder.
    pub renames: Option<FileName>,
    /// A Place of files asks (#358): `to` is the folder inside the torrent's own they go into.
    pub places: bool,
    /// Every file asked about, in the order asked, with what was answered so far: "Show all N".
    pub all: Vec<Listed>,
    /// "Show all N" is unfolded.
    pub show_all: bool,
}

/// A clashing file in the list "Show all N" unfolds.
#[derive(Debug, Clone, PartialEq)]
pub struct Listed {
    pub path: AbsolutePath,
    /// Its path below the folder everything goes into.
    pub below: PathBuf,
    /// The dialog asks about it now.
    pub current: bool,
    /// What was answered for it, as the list says it.
    pub answer: Option<String>,
}

/// The clash dialog's name field, while Rename… is open: as #335's in a row.
#[derive(Clone, PartialEq)]
pub struct Naming {
    pub field: TextEdit,
    /// Why the name sent with Return isn't taken, with that text: shown until the text changes.
    pub refused: Option<(String, placing::Refused)>,
}

impl Naming {
    /// The field, focused, holding `name` with its first `selected` bytes selected.
    fn new(name: &str, selected: usize) -> Self {
        let mut field = TextEdit::new(name.to_owned());
        field.anchor = 0;
        field.focus = selected;
        field.focused = true;
        Naming { field, refused: None }
    }

    /// Why the name in the field isn't taken, while it's the text Return was refused for.
    pub fn note(&self) -> Option<display::Sentence> {
        self.refused.as_ref().filter(|(text, _)| *text == self.field.text).map(|(_, why)| why.words())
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

/// What the person chose for one clashing file.
#[derive(Debug, Clone, PartialEq, Eq)]
enum FileChoice {
    UseExisting,
    Replace,
    /// Beside the one there, under this name; none: the service numbers it.
    Rename(Option<FileName>),
}

impl FileChoice {
    /// As the unfolded list says it.
    fn words(&self) -> String {
        let [use_existing, replace, ..] = display::moving::clash_choices();
        match self {
            FileChoice::UseExisting => use_existing.to_owned(),
            FileChoice::Replace => replace.to_owned(),
            FileChoice::Rename(name) => display::moving::clash_renamed(name.as_ref().map(FileName::as_str)),
        }
    }
}

/// What the person chose for a torrent that clashes.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Choice {
    /// A choice for each file found, in order.
    Files(Vec<FileChoice>),
    /// Rename… against another torrent's files: it moves in under this name, nothing of what's there
    /// answered for.
    Rename(FileName),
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
        let place = clash.places.then(|| Place { to: BTreeMap::new() });
        let move_ = Move { rename: clash.renames.clone(), place, ..Move::new(clash.to.clone(), vec![clash.id]) };
        let all = vec![(clash.id, Vec::new(), clash.other)];
        let round = Round { left: all.iter().cloned().collect(), all, of: 1, ..Default::default() };
        let now = Asking { move_, round, dialog: clash };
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
    /// The names given in the dialogs to whole torrents (Rename… against another torrent's files,
    /// #1019): checked again before anything is sent, and the Move of each is under its name.
    named: BTreeMap<TorrentId, FileName>,
    /// What was answered already, for the torrents the check asks about again: those aren't asked again.
    answered: BTreeMap<TorrentId, (Choice, Vec<Found>)>,
    /// The answers of its one torrent, asked about again for a name that was taken: only the files
    /// with none here, or that changed since, are asked about.
    kept: Vec<(Found, FileChoice)>,
    /// The paths found taken so: never suggested again.
    taken: BTreeSet<PathBuf>,
}

impl Move {
    /// A Move of `order` into `to`, nothing answered yet.
    fn new(to: AbsolutePath, order: Vec<TorrentId>) -> Self {
        let selected = order.len();
        Move {
            to,
            order,
            skipped: Vec::new(),
            selected,
            leaves: None,
            rename: None,
            place: None,
            named: BTreeMap::new(),
            answered: BTreeMap::new(),
            kept: Vec::new(),
            taken: BTreeSet::new(),
        }
    }
}

/// A Place's files, by index, at these paths in the torrent's own folder.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    to: BTreeMap<usize, FilePath>,
}

/// A Move, while the dialogs ask what to do with each clash: nothing is sent till they're answered.
#[derive(Debug, Clone, PartialEq)]
pub struct Asking {
    move_: Move,
    round: Round,
    /// The dialog, asking about what `round` has next.
    dialog: Clash,
}

/// A torrent that clashes: the files found, and whose they are, if another listed torrent's.
type Clashing = (TorrentId, Vec<Found>, Option<TorrentId>);

/// What the dialogs of a Move ask about, one file after another, and what was answered so far.
#[derive(Debug, Clone, Default, PartialEq)]
struct Round {
    /// Every torrent that clashed, in order: what "Show all N" lists.
    all: Vec<Clashing>,
    /// Those not answered yet, the one asked about first.
    left: VecDeque<Clashing>,
    /// What was answered for the first of `left`, by the file's place in what was found.
    given: BTreeMap<usize, FileChoice>,
    /// The choice for each torrent answered, with its files as they were found: the answer holds for
    /// those only (#270).
    chosen: BTreeMap<TorrentId, (Choice, Vec<Found>)>,
    /// How many questions there were when the service answered: the dialogs' counter.
    of: usize,
    /// "Show all N" is unfolded.
    show_all: bool,
}

impl Round {
    /// The questions `move_` has for `all`; a file whose answer it kept isn't asked about again.
    fn new(move_: &Move, all: Vec<Clashing>) -> Self {
        let left = all.iter().cloned().collect();
        let mut round = Round { all, left, chosen: move_.answered.clone(), ..Default::default() };
        round.given = round.kept(move_);
        round.go_on(move_);
        round.of = round.left();
        round
    }

    /// The answers `move_` kept for the first of `left`, for the files that are as they were.
    fn kept(&self, move_: &Move) -> BTreeMap<usize, FileChoice> {
        let Some((_, found, None)) = self.left.front() else { return BTreeMap::new() };
        let kept = |f: &Found| move_.kept.iter().find(|(k, _)| k == f).map(|(_, choice)| choice.clone());
        found.iter().enumerate().filter_map(|(i, f)| Some((i, kept(f)?))).collect()
    }

    /// Goes past every torrent whose files are all answered.
    fn go_on(&mut self, move_: &Move) {
        while let Some((id, found, None)) = self.left.front() {
            if self.given.len() < found.len() {
                return;
            }
            let files = std::mem::take(&mut self.given).into_values().collect();
            self.chosen.insert(*id, (Choice::Files(files), found.clone()));
            self.left.pop_front();
            self.given = self.kept(move_);
        }
    }

    /// The file asked about now, by its place in what was found of the first of `left`.
    fn next(&self) -> Option<usize> {
        let (_, found, other) = self.left.front()?;
        if other.is_some() { None } else { (0..found.len()).find(|i| !self.given.contains_key(i)) }
    }

    /// How many files aren't answered yet, none of them where another listed torrent has its own.
    fn files_left(&self) -> usize {
        let files: usize = self.left.iter().filter(|(_, _, other)| other.is_none()).map(|(_, found, _)| found.len()).sum();
        files - self.given.len()
    }

    /// How many questions are left: a file each, and one for each torrent that meets another's files.
    fn left(&self) -> usize {
        self.files_left() + self.left.iter().filter(|(_, _, other)| other.is_some()).count()
    }

    /// `choice` for the file asked about, and with `rest`, `rest` for every other file left.
    fn answer(&mut self, move_: &Move, choice: FileChoice, rest: Option<FileChoice>) {
        let Some(at) = self.next() else { return };
        self.given.insert(at, choice);
        if let Some(rest) = rest {
            let mut others = VecDeque::new();
            for (k, (id, found, other)) in std::mem::take(&mut self.left).into_iter().enumerate() {
                if other.is_some() {
                    others.push_back((id, found, other));
                    continue;
                }
                let mut given = if k == 0 { std::mem::take(&mut self.given) } else { BTreeMap::new() };
                let files = (0..found.len()).map(|i| given.remove(&i).unwrap_or_else(|| rest.clone())).collect();
                self.chosen.insert(id, (Choice::Files(files), found));
            }
            self.left = others;
        }
        self.go_on(move_);
    }

    /// `choice` for the whole torrent asked about, what was answered for its files dropped; with
    /// `rest`, for every one left but those that meet another torrent's files.
    fn answer_whole(&mut self, move_: &Move, choice: Choice, rest: bool) {
        self.given.clear();
        let mut answered: Vec<_> = self.left.pop_front().into_iter().collect();
        if rest {
            let (to, left): (VecDeque<_>, VecDeque<_>) = self.left.drain(..).partition(|(_, _, other)| other.is_none());
            answered.extend(to);
            self.left = left;
        }
        self.chosen.extend(answered.into_iter().map(|(id, found, _)| (id, (choice.clone(), found))));
        self.given = self.kept(move_);
        self.go_on(move_);
    }

    /// Every file asked about, in order, with its answer: what "Show all N" lists, below `to`.
    fn listed(&self, s: &Phantom, to: &AbsolutePath) -> Vec<Listed> {
        let front = self.left.front().map(|(id, ..)| *id);
        let below = |path: &AbsolutePath| path.strip_prefix(to.as_ref() as &Path).map_or_else(|_| path.to_path_buf(), Path::to_path_buf);
        let mut listed = Vec::new();
        for (id, found, other) in &self.all {
            let asked = front == Some(*id);
            let whole = self.chosen.get(id).map(|(choice, _)| choice);
            let answer = |i: usize| match whole {
                Some(Choice::Files(files)) => files.get(i).map(FileChoice::words),
                Some(Choice::Rename(name)) => Some(display::moving::clash_renamed(Some(name.as_str()))),
                Some(Choice::Skip) => Some(display::moving::clash_skipped().to_owned()),
                None if asked => self.given.get(&i).map(FileChoice::words),
                None => None,
            };
            if other.is_some() || found.is_empty() {
                let place = found.first().map(|f| f.path.clone()).or_else(|| AbsolutePath::new(to.join(name(s, *id))).ok());
                listed.extend(place.map(|path| Listed { below: below(&path), path, current: asked, answer: answer(0) }));
                continue;
            }
            listed.extend(found.iter().enumerate().map(|(i, f)| Listed {
                path: f.path.clone(),
                below: below(&f.path),
                current: asked && self.next() == Some(i),
                answer: answer(i),
            }));
        }
        listed
    }

    /// Whether a file of this Move is, or is to be, at `path`, as [`folded`] takes paths.
    fn has(&self, path: &Path) -> bool {
        let given = self.left.front().into_iter().flat_map(|(_, found, _)| self.given.iter().map(|(i, c)| (&found[*i], c)));
        let chosen = self.chosen.values().filter_map(|(choice, found)| match choice {
            Choice::Files(files) => Some(found.iter().zip(files)),
            Choice::Rename(_) | Choice::Skip => None,
        });
        let named = given.chain(chosen.flatten()).filter_map(|(f, c)| renamed(f, c));
        let there = self.all.iter().flat_map(|(_, found, _)| found.iter().map(|f| f.path.to_path_buf()));
        there.chain(named).any(|p| folded(&p) == folded(path))
    }
}

/// `path` as the dialog compares it, as the service does on a drive that tells no case apart
/// ([`Names`]), on every drive (#1383): the destination's case rule isn't known here, so it takes the
/// one that tells the least apart.
fn folded(path: &Path) -> String {
    Names { tells_cases: false }.key(&path.to_string_lossy())
}

/// Where a file found goes under the name `choice` gives it, if it does.
fn renamed(found: &Found, choice: &FileChoice) -> Option<PathBuf> {
    match choice {
        FileChoice::Rename(Some(name)) => Some(found.path.with_file_name(name.as_str())),
        FileChoice::Rename(None) | FileChoice::UseExisting | FileChoice::Replace => None,
    }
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
    Some(Move { skipped, selected: ids.len(), leaves, ..Move::new(to, order) })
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
    let move_ = Move { rename: Some(name), ..Move::new(to, vec![id]) };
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
    let move_ = Move { place: Some(Place { to }), ..Move::new(dialog, vec![id]) };
    if step(s, Command::Start(move_).into()) {
        drive(s, None);
    }
}

/// Asks the service which torrents of `move_` clash, then the first dialog, or with none, sends
/// the Moves.
fn check(s: &mut Phantom, move_: Move) {
    if let (Some(name), [id]) = (move_.rename.clone(), move_.order.as_slice()) {
        let id = *id;
        return super::send_rename(s, id, name, None, move |s, held| ask_held(s, id, move_, held));
    }
    if let (Some(place), [id]) = (move_.place.clone(), move_.order.as_slice()) {
        let id = *id;
        return super::send_place(s, id, place.to, None, move |s, held| ask_held(s, id, move_, held));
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
                Ok(found) => ask(s, move_, found.into_iter().map(|c| (c.id, c.files, c.other)).collect()),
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

/// What a Rename's or a Place's check came to: sent with no answer, it's its own check. Refused for a
/// clash, the dialog asks about it; any other end ends it, told as that command's.
fn ask_held(s: &mut Phantom, id: TorrentId, move_: Move, held: Option<super::Held>) {
    s.moving.begun = machine::Begun::Nothing;
    match held {
        Some(super::Held::Clash(files)) => ask(s, move_, vec![(id, files, None)]),
        Some(super::Held::NameTaken(_)) | None => {
            step(s, Observed::Over.into());
        }
    }
    drive(s, None);
}

/// Asks about `all`, those of `move_` that clash, one file after another; with nothing to ask, sends
/// the Moves.
fn ask(s: &mut Phantom, move_: Move, all: Vec<Clashing>) {
    let round = Round::new(&move_, all);
    match dialog(s, &move_, &round) {
        Some(dialog) => {
            step(s, Observed::Clashing(Asking { move_, round, dialog }).into());
            // The question beats what's open to look at, which closes; behind the open dialog,
            // another question, it waits.
            crate::overlay::opening(s, Overlay::Clash);
        }
        None => {
            step(s, Observed::Over.into());
            send(s, move_, round.chosen);
        }
    }
}

/// The dialog for what `round` of `move_` asks next; none when nothing's left.
fn dialog(s: &Phantom, move_: &Move, round: &Round) -> Option<Clash> {
    let (id, found, other) = round.left.front()?;
    let files = match round.next() {
        Some(at) => vec![found[at].path.clone()],
        None => Found::paths(found),
    };
    // Asked again about a name it was given: the question is about the torrent under it.
    let name = move_.named.get(id).map_or_else(|| name(s, *id), |named| named.to_string());
    Some(Clash {
        id: *id,
        name,
        to: move_.to.clone(),
        files,
        remaining: round.files_left() - usize::from(other.is_none()),
        // Those answered by "Apply to the remaining" count as asked: it's the next one's place.
        at: round.of - round.left() + 1,
        of: round.of,
        apply_to_rest: false,
        other: *other,
        renaming: None,
        explained: None,
        renames: move_.rename.clone(),
        places: move_.place.is_some(),
        all: round.listed(s, &move_.to),
        show_all: round.show_all,
    })
}

/// The next question's dialog, or, with none left to ask, the Moves.
fn go_on(s: &mut Phantom) {
    let Some(asking) = s.moving.asking() else { return };
    match dialog(s, &asking.move_, &asking.round) {
        Some(next) => {
            if let Some(asking) = s.moving.asking_mut() {
                asking.dialog = next;
            }
        }
        None => {
            let Asking { mut move_, round: Round { mut chosen, .. }, .. } = asking.clone();
            // The names given to whole torrents are checked again before anything is sent (#1019), the
            // other answers kept.
            let named: Vec<TorrentId> = chosen.iter().filter(|(_, (c, _))| matches!(c, Choice::Rename(_))).map(|(id, _)| *id).collect();
            for id in &named {
                if let Some((Choice::Rename(name), _)) = chosen.remove(id) {
                    move_.named.insert(*id, name);
                }
            }
            if !named.is_empty() {
                move_.answered = chosen;
                step(s, Observed::Renamed(move_).into());
                return drive(s, None);
            }
            step(s, Observed::Over.into());
            send(s, move_, chosen);
            drive(s, None);
        }
    }
}

/// Use existing or Replace for the file asked about, and with "Apply to the remaining" ticked, for
/// every one still to be asked but where another torrent has its files.
pub fn choose(s: &mut Phantom, choice: proto::Clash, tx: &mut Tx) {
    let choice = match choice {
        proto::Clash::UseExisting => FileChoice::UseExisting,
        proto::Clash::Replace => FileChoice::Replace,
        proto::Clash::Rename => FileChoice::Rename(None),
    };
    let rest = choice.clone();
    answer(s, choice, rest);
    show_current(s, tx);
}

/// `choice` for the file asked about, and with "Apply to the remaining" ticked, `rest` for the others.
fn answer(s: &mut Phantom, choice: FileChoice, rest: FileChoice) {
    let Some(asking) = s.moving.asking_mut() else { return };
    let rest = asking.dialog.apply_to_rest.then_some(rest);
    asking.round.answer(&asking.move_, choice, rest);
    go_on(s);
}

/// Cancel: the torrent asked about isn't moved, whatever was answered for its files; the next one is
/// asked about. With "Apply to the remaining" ticked, those it covers aren't moved either.
pub fn cancel(s: &mut Phantom) {
    // Another torrent's name field hides the box, so a tick made before it covers nothing there.
    let rest = s.moving.dialog().is_some_and(|c| c.apply_to_rest && !(c.other.is_some() && c.renaming.is_some()));
    answer_whole(s, Choice::Skip, rest);
}

fn answer_whole(s: &mut Phantom, choice: Choice, rest: bool) {
    let Some(asking) = s.moving.asking_mut() else { return };
    asking.round.answer_whole(&asking.move_, choice, rest);
    go_on(s);
}

/// Rename…: the name field opens, focused, holding the file's own name numbered, one no other file of
/// the Move has, the part before its extension selected, as in a row's field. Against another torrent's files it's
/// the whole torrent's name, which the service finds free.
pub fn rename(s: &mut Phantom) {
    let Some(asking) = s.moving.asking() else { return };
    let (id, to) = (asking.dialog.id, asking.dialog.to.clone());
    if asking.dialog.other.is_some() {
        return s.service.free_name(
            id,
            to,
            Box::new(move |s: &mut Phantom, found: Result<FileName, Failure>, _: &mut Tx| {
                let Some(clash) = s.moving.dialog_mut().filter(|c| c.id == id && c.other.is_some()) else { return };
                // With no free name to suggest it opens with the torrent's own, to change by hand.
                let name = found.map_or_else(|_| clash.name.clone(), |name| name.to_string());
                // The service numbers a name before its extension only for a torrent that is a file.
                let extension = &clash.name[super::renaming::stem(&clash.name)..];
                let is_file = !extension.is_empty() && name.strip_suffix(extension).is_some_and(|n| n.ends_with(')'));
                clash.renaming = Some(Naming::new(&name, super::renaming::selected_end(&name, is_file)));
            }),
        );
    }
    let Some(path) = asking.dialog.files.first() else { return };
    let own = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let (stem, extension) = own.split_at(super::renaming::stem(&own));
    let free = |name: &FileName| {
        let at = path.with_file_name(name.as_str());
        !asking.round.has(&at) && !asking.move_.taken.contains(&at)
    };
    let name = (2..=FileName::MAX_NUMBER).filter_map(|n| FileName::numbered(stem, n, extension)).find(free);
    let name = name.map_or(own.clone(), |n| n.to_string());
    if let Some(clash) = s.moving.dialog_mut() {
        clash.renaming = Some(Naming::new(&name, super::renaming::stem(&name)));
    }
}

/// Return in the name field, or its button: the name for the file asked about, if it's one a file can
/// have and no other file of the Move has it; else the field stays, saying why. With "Apply to the
/// remaining" ticked the others are numbered by the service. Against another torrent's files it names
/// the whole torrent.
pub fn submit_name(s: &mut Phantom, tx: &mut Tx) {
    let Some(asking) = s.moving.asking() else { return };
    let Some(text) = asking.dialog.renaming.as_ref().map(|n| n.field.text.clone()) else { return };
    let named = FileName::new(text.clone()).map_err(placing::Refused::Name);
    if asking.dialog.other.is_some() {
        return match named {
            Ok(name) => answer_whole(s, Choice::Rename(name), false),
            Err(why) => refuse_name(s, text, why),
        };
    }
    let taken = |name: &FileName| {
        let at = asking.dialog.files.first()?.with_file_name(name.as_str());
        AbsolutePath::new(at).ok().filter(|at| asking.round.has(at))
    };
    match named.and_then(|name| match taken(&name) {
        Some(path) => Err(placing::Refused::Placed(TorrentRefusal::NameTaken { path })),
        None => Ok(name),
    }) {
        Ok(name) => {
            answer(s, FileChoice::Rename(Some(name)), FileChoice::Rename(None));
            show_current(s, tx);
        }
        Err(why) => refuse_name(s, text, why),
    }
}

fn refuse_name(s: &mut Phantom, text: String, why: placing::Refused) {
    if let Some(naming) = s.moving.dialog_mut().and_then(|c| c.renaming.as_mut()) {
        naming.refused = Some((text, why));
        naming.field.focused = true;
    }
}

/// Escape in the name field: back to the dialog's choices, the box as it was.
pub fn close_name(s: &mut Phantom) {
    if let Some(clash) = s.moving.dialog_mut() {
        clash.renaming = None;
    }
}

/// "Show all N": unfolds the list of every file asked about, at the one asked about now, or folds it.
/// It stays so for the Move's other files.
pub fn show_all(s: &mut Phantom, tx: &mut Tx) {
    if let Some(asking) = s.moving.asking_mut() {
        asking.round.show_all = !asking.round.show_all;
        asking.dialog.show_all = asking.round.show_all;
    }
    show_current(s, tx);
}

/// The unfolded list scrolls to the file asked about.
fn show_current(s: &Phantom, tx: &mut Tx) {
    if let Some(at) = s.moving.dialog().filter(|c| c.show_all).and_then(|c| c.all.iter().position(|l| l.current)) {
        tx.scroll_into_view(format!("clash-all-{at}"));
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
    answer_whole(s, Choice::Skip, false);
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

/// A clash's answer (#1332) for what was `found`, from the choice for each: one choice for all goes as
/// the rest's; else each file has its own, and the rest is Rename, which trashes nothing and is the
/// only way to say "numbered by the service".
fn answered(files: &[FileChoice], found: Vec<Found>) -> proto::Answered {
    let rest = match files.first() {
        Some(FileChoice::UseExisting) if files.iter().all(|c| *c == FileChoice::UseExisting) => proto::Clash::UseExisting,
        Some(FileChoice::Replace) if files.iter().all(|c| *c == FileChoice::Replace) => proto::Clash::Replace,
        _ => proto::Clash::Rename,
    };
    let own = |choice: &FileChoice| match choice {
        FileChoice::UseExisting => (rest != proto::Clash::UseExisting).then_some(proto::Choice::UseExisting),
        FileChoice::Replace => (rest != proto::Clash::Replace).then_some(proto::Choice::Replace),
        FileChoice::Rename(name) => name.clone().map(|name| proto::Choice::Rename { name }),
    };
    let files = found.iter().zip(files).filter_map(|(f, choice)| Some((f.index, own(choice)?))).collect();
    proto::Answered { rest, files, found }
}

/// The name given to a file, now at `path`, was taken by the time `move_` ran: it's asked about again
/// for torrent `id`, only that file, the other answers kept. A name the service can't tie to a file asks about them all.
fn ask_again(s: &mut Phantom, move_: Move, id: TorrentId, files: Vec<FileChoice>, found: Vec<Found>, path: AbsolutePath) {
    let mut kept: Vec<(Found, FileChoice)> = found.into_iter().zip(files).collect();
    let taken = |(f, c): &(Found, FileChoice)| renamed(f, c).is_some_and(|p| folded(&p) == folded(&path));
    match kept.iter().any(taken) {
        true => kept.retain(|k| !taken(k)),
        false => kept.clear(),
    }
    let mut again = Move { order: vec![id], skipped: Vec::new(), selected: 1, leaves: None, answered: BTreeMap::new(), kept, ..move_ };
    again.taken.insert(path.to_path_buf());
    again.named.retain(|named, _| *named == id);
    if step(s, Command::Start(again).into()) {
        drive(s, None);
    }
}

/// Sends the Moves of those that weren't skipped (`chosen` says what to do with each that clashed),
/// in the list's order, and tells how they went. A name taken by then asks again ([`ask_again`]).
fn send(s: &mut Phantom, move_: Move, mut chosen: BTreeMap<TorrentId, (Choice, Vec<Found>)>) {
    if let ([id], true) = (move_.order.as_slice(), move_.rename.is_some() || move_.place.is_some()) {
        let id = *id;
        // Cancel: it stays as it was.
        let Some((Choice::Files(files), found)) = chosen.remove(&id) else { return };
        let answer = Some(answered(&files, found.clone()));
        let (rename, place) = (move_.rename.clone(), move_.place.clone());
        let held = move |s: &mut Phantom, held: Option<super::Held>| {
            if let Some(super::Held::NameTaken(path)) = held {
                ask_again(s, move_, id, files, found, path);
            }
        };
        return match (rename, place) {
            (Some(name), _) => super::send_rename(s, id, name, answer, held),
            (None, Some(place)) => super::send_place(s, id, place.to, answer, held),
            (None, None) => {}
        };
    }
    let mut skipped = move_.skipped.clone();
    let (to, selected) = (move_.to.clone(), move_.selected);
    let mut moves = Vec::new();
    for id in move_.order.iter().copied() {
        let name_ = move_.named.get(&id).cloned();
        match chosen.get(&id) {
            Some((Choice::Skip, _)) => {
                skipped.push(Unmoved { id, name: name(s, id), why: display::moving::not_moved(&NotMoved::Cancelled).into() })
            }
            Some((Choice::Files(files), found)) => moves.push(MoveOf { id, clash: Some(answered(files, found.clone())), name: name_ }),
            Some((Choice::Rename(name), _)) => moves.push(MoveOf { id, clash: None, name: Some(name.clone()) }),
            None => moves.push(MoveOf { id, clash: None, name: name_ }),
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
    if let Some(notice) = move_.leaves {
        s.bar.take(notice);
    }
    s.recent.record(to.clone());
    let sent: Vec<TorrentId> = moves.iter().map(|m| m.id).collect();
    s.service.moves(
        to.clone(),
        moves,
        Box::new(move |s: &mut Phantom, failed: Vec<(TorrentId, Failure)>, _: &mut Tx| {
            // Taken back by an Undo before it ended: not a failure, and the Undo tells it.
            let failed = failed.into_iter().filter(|(_, e)| !matches!(e, Failure::Refused(Refusal::Undone)));
            // A name given to a file that something took by now: asked about again.
            let mut others = Vec::new();
            let mut asked_again = Vec::new();
            for (id, failure) in failed {
                match (failure, chosen.get(&id)) {
                    (
                        Failure::Refused(Refusal::Torrent { why: TorrentRefusal::NameTaken { path }, .. }),
                        Some((Choice::Files(files), found)),
                    ) => {
                        asked_again.push(id);
                        ask_again(s, move_.clone(), id, files.clone(), found.clone(), path);
                    }
                    (failure, _) => others.push((id, failure)),
                }
            }
            // One asked about again is a Move of its own from here: it isn't counted in this one's.
            let selected = selected - asked_again.len();
            let sent: Vec<TorrentId> = sent.iter().copied().filter(|id| !asked_again.contains(id)).collect();
            match (selected, sent.as_slice()) {
                (0, _) => {}
                (1, [id]) => one(s, *id, others, &to),
                _ => {
                    let moved = sent.iter().filter(|id| others.iter().all(|(f, _)| f != *id)).count();
                    let mut unmoved = skipped;
                    unmoved.extend(others.iter().map(|(id, failure)| unmoved_by(s, *id, failure)));
                    tell_selection(s, selected, moved, unmoved, &to);
                }
            }
        }),
    );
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
    s.bar.tell(Notice { more: Some(Listing::reason(&failed.why)), ..Notice::error(title) }.with_actions(actions));
}
