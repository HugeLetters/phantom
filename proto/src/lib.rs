//! The contract between the service and its clients: every request a client can make, every
//! answer, and the data they carry. No I/O; clients reach the service through the `client` crate.
//! Data, not sentences: a refusal is a [`Refusal`] with its facts, which `client` words.
//!
//! Wire format: one JSON object per line over a Unix socket at [`socket_path`]. Cap'n Proto and
//! QUIC were considered and rejected: the messages are tiny (a few KB per second) and both sides
//! are on the same machine, so JSON's simplicity and debuggability win.

pub mod tolerant;

use std::num::{NonZeroU16, NonZeroU32};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Deserializer, Serialize};

/// Identifies the build of the executable a service runs from. The service and its clients ship
/// together, so a client replaces a service whose id isn't that of the `phantom-service` it would
/// start. A Mach-O executable (macOS) has the UUID its linker gave the code (`LC_UUID`), which a
/// signature leaves alone: the app's copy, signed again as it's packaged, is the same build as
/// the one `cargo build` made. An ELF executable (Linux) has the build id its linker wrote
/// (`.note.gnu.build-id`, which `service/build.rs` asks for): both are read from the headers, a
/// few KB, not the file (#746: hashing a service of hundreds of MB took seconds on a busy
/// machine, longer than a client waits for it to start). Anything else is known by a hash of its
/// bytes, a fat (universal) binary too, whose header lists one Mach-O per architecture rather
/// than load commands.
pub fn exe_id(exe: &Path) -> std::io::Result<String> {
    use std::hash::Hasher;
    use std::io::{Read, Seek};
    let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let mut file = std::fs::File::open(exe)?;
    let len = file.metadata()?.len();
    if let Some(uuid) = macho_uuid(&mut file, len) {
        return Ok(hex(&uuid));
    }
    file.rewind()?;
    if let Some(id) = elf_build_id(&mut file, len) {
        return Ok(hex(&id));
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    let mut file = std::fs::File::open(exe)?;
    let mut buf = vec![0; 1 << 16];
    loop {
        match file.read(&mut buf)? {
            0 => break,
            n => hasher.write(&buf[..n]),
        }
    }
    Ok(format!("{:016x}", hasher.finish()))
}

/// The `LC_UUID` of a 64-bit little-endian Mach-O file (what Apple silicon and Intel Macs run),
/// read from its load commands; `None` for any other file, or one without it. `len` is the file's
/// length, which its load commands can't be longer than.
fn macho_uuid(file: &mut impl std::io::Read, len: u64) -> Option<[u8; 16]> {
    const MH_MAGIC_64: u32 = 0xfeed_facf;
    const LC_UUID: u32 = 0x1b;
    let word = |bytes: &[u8], at: usize| bytes.get(at..at + 4).map(|w| u32::from_le_bytes(w.try_into().expect("4 bytes")));
    let mut header = [0; 32];
    file.read_exact(&mut header).ok()?;
    if word(&header, 0)? != MH_MAGIC_64 {
        return None;
    }
    let (count, size) = (word(&header, 16)?, word(&header, 20)?);
    if u64::from(size) > len.saturating_sub(header.len() as u64) {
        return None;
    }
    let mut commands = vec![0; size as usize];
    file.read_exact(&mut commands).ok()?;
    let mut at = 0;
    for _ in 0..count {
        let (cmd, len) = (word(&commands, at)?, word(&commands, at + 4)?);
        if cmd == LC_UUID {
            return commands.get(at + 8..at + 24).map(|uuid| uuid.try_into().expect("16 bytes"));
        }
        if len < 8 {
            return None;
        }
        at += len as usize;
    }
    None
}

/// The GNU build id (`NT_GNU_BUILD_ID`) of a 64-bit little-endian ELF file (x86-64 and ARM64
/// Linux), found in its `PT_NOTE` segments; `None` for any other file, or one without it. Reads
/// the program headers and the notes only, each no larger than 64 KB. `len` is the file's length.
fn elf_build_id(file: &mut (impl std::io::Read + std::io::Seek), len: u64) -> Option<Vec<u8>> {
    use std::io::SeekFrom;
    const PT_NOTE: u32 = 4;
    const NT_GNU_BUILD_ID: u32 = 3;
    const CAP: u64 = 1 << 16;
    let u16_at = |b: &[u8], at: usize| b.get(at..at + 2).map(|w| u16::from_le_bytes(w.try_into().expect("2 bytes")));
    let u32_at = |b: &[u8], at: usize| b.get(at..at + 4).map(|w| u32::from_le_bytes(w.try_into().expect("4 bytes")));
    let u64_at = |b: &[u8], at: usize| b.get(at..at + 8).map(|w| u64::from_le_bytes(w.try_into().expect("8 bytes")));
    // Reads `size` bytes at `at`, if the file has them and they're few.
    let read = |file: &mut dyn ReadSeek, at: u64, size: u64| -> Option<Vec<u8>> {
        if size > CAP || at.checked_add(size)? > len {
            return None;
        }
        let mut bytes = vec![0; size as usize];
        file.seek(SeekFrom::Start(at)).ok()?;
        file.read_exact(&mut bytes).ok()?;
        Some(bytes)
    };
    let header = read(file, 0, 64)?;
    // ELF magic, 64-bit (class 2), little-endian (data 1).
    if header[..4] != *b"\x7fELF" || header[4] != 2 || header[5] != 1 {
        return None;
    }
    let (table, entry, count) = (u64_at(&header, 32)?, u64::from(u16_at(&header, 54)?), u64::from(u16_at(&header, 56)?));
    if entry < 56 {
        return None;
    }
    let headers = read(file, table, entry * count)?;
    for n in 0..count as usize {
        let at = n * entry as usize;
        if u32_at(&headers, at)? != PT_NOTE {
            continue;
        }
        let notes = read(file, u64_at(&headers, at + 8)?, u64_at(&headers, at + 32)?)?;
        let mut at = 0;
        while at + 12 <= notes.len() {
            let (name_len, desc_len, kind) = (u32_at(&notes, at)? as usize, u32_at(&notes, at + 4)? as usize, u32_at(&notes, at + 8)?);
            let name = notes.get(at + 12..at + 12 + name_len)?;
            let desc_at = at + 12 + name_len.div_ceil(4) * 4;
            let desc = notes.get(desc_at..desc_at + desc_len)?;
            if kind == NT_GNU_BUILD_ID && name == b"GNU\0" && !desc.is_empty() {
                return Some(desc.to_vec());
            }
            at = desc_at + desc_len.div_ceil(4) * 4;
        }
    }
    None
}

trait ReadSeek: std::io::Read + std::io::Seek {}
impl<T: std::io::Read + std::io::Seek> ReadSeek for T {}

/// Given by the service when a torrent is added, before its info arrives, and kept for as long
/// as the torrent is in the list, across restarts of the service.
pub type TorrentId = u64;

/// What a client asks of the service, one JSON line each; the service answers with a [`Response`].
/// A new request: `proto/RECIPES.md`.
#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Request {
    Hello,
    /// Turns the connection into a stream of [`Response::Snapshot`]s: one at once, then one after
    /// each change, at most about every 100 ms (a slow client skips to the latest, never backs
    /// up), with the details of the torrents `watching` that have info. Sent again, with the same
    /// torrents or others, it's answered with a snapshot at once, built for them. Nothing else is
    /// asked on it after; closing it ends the stream. Refused while the service is stopping, which
    /// also ends a stream.
    Subscribe {
        watching: Vec<TorrentId>,
    },
    /// Answered with `Added` as soon as the torrent is in the list, while its info is still being
    /// fetched; a .torrent URL is downloaded first (failing to is a failed add). Its files go into
    /// `destination`, or without one the default destination: refused with
    /// [`Refusal::NoDestination`] without either, and with [`Refusal::Destination`] when it can't
    /// be reached.
    Add {
        source: AddSource,
        paused: bool,
        destination: Option<AbsolutePath>,
    },
    /// `command` for each of `ids`, answered with `Commanded` once each did as asked or failed.
    /// A Remove or a Delete of several is one step of the undo stack, one entry, which one `Undo`
    /// takes back whole (#235); any other command is one for each.
    Torrents {
        ids: Vec<TorrentId>,
        command: TorrentCommand,
    },
    /// Move each of `moves` into `to`, one step each in the order given, so they run one after
    /// another in it (#270), each with the choice made for its own clash. Answered as `Torrents`
    /// is, once each is moved or failed.
    Moves {
        to: AbsolutePath,
        moves: Vec<MoveOf>,
    },
    /// Which of `ids` a Move into `to` would find files at already (#270), asked before the Move
    /// of a selection so each clash is decided before anything moves; answered with `Clashes`,
    /// in the order of `ids`. Nothing is started or changed. A torrent that can't move at all is
    /// left out: its Move is refused as it would be on its own. One whose files would go where
    /// another listed torrent's are is in, with that torrent ([`Clashing::other`]).
    Clashes {
        ids: Vec<TorrentId>,
        to: AbsolutePath,
    },
    /// A name torrent `id` could take in the folder `to`, as its Move's Rename… (#270) offers: its
    /// own with ` (2)`, ` (3)`… added (before the extension, for a torrent of one file), the first
    /// that nothing is at in `to` and no other torrent has a path at; answered with `FreeName`.
    /// Decided on the disk as it is when asked. Nothing is started or changed.
    FreeName {
        id: TorrentId,
        to: AbsolutePath,
    },
    /// The service's settings, answered with `Settings`.
    Settings,
    /// Change one setting, answered with `SettingSet`: all of them, as they are now, once the change
    /// applies, and the change it made, if it made one. A default destination is refused as an add's is ([`Refusal::DefaultDestination`]).
    /// A new port or UPnP restarts the torrents, which come back as they were. One that changes the
    /// value goes on the service's settings changes ([`Configured::changes`]), `by` the client's
    /// own id for it, if it gave one, so the client knows it there (#221).
    SetSetting {
        setting: Setting,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<u64>,
    },
    /// Undo the newest of the service's settings changes, whoever made it: its setting goes back to
    /// the value it had before, answered with [`Response::SettingUndone`]; refused with
    /// [`Refusal::NothingToUndo`] without one. It's taken off at once and gone whatever the answer:
    /// an undo refused, as the value set by hand would be, is dropped. A default folder that
    /// can't be reached now goes back all the same (#221).
    UndoSetting,
    /// Undo the last Remove, Delete or Move to Trash on the service's undo stack ([`Snapshot::undo`]),
    /// whether it's done or still running (#190): taken off the stack at once, answered with
    /// `Undone` once it's back, refused with [`Refusal::NothingToUndo`], or with [`Refusal::Undo`]
    /// when it can't be undone, which drops it.
    Undo,
    Shutdown,
}

/// What a client can ask of one torrent. A torrent's [`TorrentInfo::actions`] are those that do
/// something to it now; the others are refused, or (Pause on a paused torrent) do nothing.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "command", rename_all = "snake_case")]
pub enum TorrentCommand {
    /// Stop it. A check that's running ends first.
    Pause,
    /// Start it. One that's Missing files is checked first, then downloads them again. Refused
    /// while its destination is unavailable.
    Resume,
    /// Check its files on disk against its info, keeping what's valid; it then runs or stays
    /// stopped as it's wanted. Refused while it's fetching info or its destination is unavailable.
    Check,
    /// Stop a check that's running. What it had learned is lost: the torrent is Unchecked until
    /// it's checked again (Check or Resume). Refused unless it's being checked.
    CancelCheck,
    /// Take it off the list, keeping its files. A torrent fetching info stops.
    Remove,
    /// Remove it and move its files to the Trash; nothing else in its destination moves. Refused
    /// while its destination is unavailable.
    Delete,
    /// Set the priority of the files at `files` (their [`File::index`]). Every file Off is fine:
    /// the torrent is then finished. While it's being checked the change is held and applied when
    /// the check ends.
    SetPriority { files: Vec<usize>, priority: Priority },
    /// Set the files at `files` to Off, then move those on disk to the Trash, in that order, so the
    /// torrent is never missing a file it's getting. It does what Set priority does, to the same
    /// torrents: refused when that is. A Trash move that moved something can be undone.
    TrashFiles { files: Vec<usize> },
    /// Move its files into the folder `to`, its destination from then on (#24): renamed on the same
    /// drive, copied to another, then the originals removed. Answered once it's moved, or back where
    /// it was. Refused with [`TorrentRefusal::Clash`] when something is at a path one of its files
    /// would take there and `clash` doesn't say what to do with it, with
    /// [`TorrentRefusal::ClashChanged`] when what's there isn't what `clash` was answered for, and
    /// with [`Refusal::Destination`] when `to` can't be reached. Under `name` there, if it's given
    /// one (#270): refused with [`TorrentRefusal::NameTaken`] when anything is at `to/name`, and
    /// with [`TorrentRefusal::NameOfAnother`] when that's another listed torrent's place.
    Move {
        to: AbsolutePath,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        clash: Option<Answered>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<FileName>,
    },
    /// Give it a new name on disk (#331): a torrent of one file's file, a torrent of several's own
    /// folder (the files in it keep theirs), renamed where it is, as a Move on the same drive.
    /// Answered once it's renamed. On the undo stack: an `Undo` renames it back. Refused with
    /// [`TorrentRefusal::NameTaken`] when something is at the new name, and with
    /// [`TorrentRefusal::NameOfAnother`] when it's another listed torrent's. Its own name does
    /// nothing.
    Rename { name: FileName },
    /// Take a Move that waits its turn behind another's out of the queue (#270): it never starts,
    /// and its torrent stays where it is. Refused with [`TorrentRefusal::NotWaitingToMove`]
    /// unless one waits. It never waits on its torrent's lane, as it'd wait for what it cancels.
    CancelMove,
    /// Download over the files of a torrent whose files don't match (#374): each file at its path
    /// that isn't the torrent's goes to the Trash (nothing is erased), then the torrent is checked
    /// and downloads them from nothing. Refused with [`TorrentRefusal::NothingToDownloadOver`]
    /// unless its files don't match.
    DownloadOver,
}

/// A name a file or folder can have on macOS, which a Rename gives (#331): parsed once, at the
/// edge, so the service never renames to one it can't hold.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(try_from = "String", into = "String")]
pub struct FileName(String);

/// Why a name isn't one a file or folder can have ([`FileName::new`]).
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum NameProblem {
    /// Nothing, or only spaces.
    Empty,
    /// `/`, which separates folders in a path.
    Slash,
    /// `:`, which Finder shows as `/` and older programs read as a folder's end.
    Colon,
    /// `.` or `..`, which name a folder itself or the one it's in.
    Dots,
    /// More than [`FileName::MAX_BYTES`] bytes, as UTF-8: longer than macOS keeps.
    TooLong,
    /// A NUL character, which ends a path for the system.
    Nul,
    /// A name of Phantom's own (`.phantom-…`), which it keeps for its work in a destination.
    Phantoms,
}

impl FileName {
    /// The longest name macOS keeps, in bytes of UTF-8.
    pub const MAX_BYTES: usize = 255;

    /// The highest number a suggested name (`A (2)`, `A (3)`…) is tried with.
    pub const MAX_NUMBER: usize = 999;

    pub fn new(name: impl Into<String>) -> Result<Self, NameProblem> {
        let name = name.into();
        if name.trim().is_empty() {
            return Err(NameProblem::Empty);
        }
        if name.contains('/') {
            return Err(NameProblem::Slash);
        }
        if name.contains(':') {
            return Err(NameProblem::Colon);
        }
        if name == "." || name == ".." {
            return Err(NameProblem::Dots);
        }
        if name.contains('\0') {
            return Err(NameProblem::Nul);
        }
        if name.len() > Self::MAX_BYTES {
            return Err(NameProblem::TooLong);
        }
        if name.starts_with(".phantom-") {
            return Err(NameProblem::Phantoms);
        }
        Ok(Self(name))
    }

    /// `stem`, ` (n)` and `extension`, as one name: the stem is cut (on a character's edge) as far
    /// as it takes to stay within [`FileName::MAX_BYTES`], the extension kept. None if it still
    /// isn't a name.
    pub fn numbered(stem: &str, n: usize, extension: &str) -> Option<Self> {
        let tail = format!(" ({n}){extension}");
        let room = Self::MAX_BYTES.saturating_sub(tail.len());
        let mut end = stem.len().min(room);
        while !stem.is_char_boundary(end) {
            end -= 1;
        }
        Self::new(format!("{}{tail}", &stem[..end])).ok()
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::ops::Deref for FileName {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for FileName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for FileName {
    type Error = String;

    fn try_from(name: String) -> Result<Self, String> {
        Self::new(name.clone()).map_err(|problem| format!("{name:?} isn't a name: {problem:?}"))
    }
}

impl From<FileName> for String {
    fn from(name: FileName) -> String {
        name.0
    }
}

/// What a Move does with what's already at the paths its torrent's files take in the new
/// destination: the person's choice, once a Move refused for it says which they are. Cancel is the
/// client's own: it doesn't send the Move again.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Clash {
    /// Keep those, as the torrent's: the torrent is checked there once it's moved.
    UseExisting,
    /// Put the torrent's own over them; the other files there stay.
    Replace,
}

/// A clash answered (#270): the person's choice, for the files the clash was told with, and only
/// those, as they were then. When the Move runs, anything at its paths that isn't one of them, or
/// isn't as it was (another file put at that path since, or this one written), refuses it with
/// [`TorrentRefusal::ClashChanged`]: nothing goes to the Trash, or is taken as the torrent's, that
/// the person wasn't asked about. One of them gone since is no clash any more.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Answered {
    pub choice: Clash,
    pub found: Vec<Found>,
}

/// A file a Move found at a path its torrent's files take in the new destination, as it was then:
/// its volume and inode (which a rename keeps), its length and its modification time tell it from
/// another put at that path since, or from itself written since.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub path: AbsolutePath,
    pub dev: u64,
    pub ino: u64,
    pub len: u64,
    pub secs: i64,
    pub nanos: i64,
}

impl Found {
    /// The paths of `found`, as a clash names them.
    pub fn paths(found: &[Found]) -> Vec<AbsolutePath> {
        found.iter().map(|f| f.path.clone()).collect()
    }
}

impl TorrentCommand {
    pub fn action(&self) -> Action {
        match self {
            TorrentCommand::Pause => Action::Pause,
            TorrentCommand::Resume => Action::Resume,
            TorrentCommand::Check => Action::Check,
            TorrentCommand::CancelCheck => Action::CancelCheck,
            TorrentCommand::Remove => Action::Remove,
            TorrentCommand::Delete => Action::Delete,
            TorrentCommand::SetPriority { .. } => Action::SetPriority,
            TorrentCommand::TrashFiles { .. } => Action::TrashFiles,
            TorrentCommand::Move { .. } => Action::Move,
            TorrentCommand::Rename { .. } => Action::Rename,
            TorrentCommand::CancelMove => Action::CancelMove,
            TorrentCommand::DownloadOver => Action::DownloadOver,
        }
    }
}

/// What an add names, parsed by the client (`client::add_source`), so the service never guesses.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AddSource {
    /// A magnet link with an info hash; a bare info hash arrives as one.
    Magnet(String),
    /// The http(s) URL of a .torrent file, which the service downloads.
    TorrentUrl(String),
    /// Contents of a .torrent file.
    TorrentFile(Vec<u8>),
}

/// What the service sends back: the answer to a [`Request`], or a [`Snapshot`] pushed to a
/// subscribed connection.
#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Response {
    Hello {
        build_id: String,
        service_version: String,
    },
    /// A hello's answer while the service stops, where every other request is refused
    /// ([`Refusal::Stopping`]): how far its stop has got, a count that rises as it goes on
    /// ([`STOP_WITHIN`]). A client that asked it to stop waits as long as the count rises (#625).
    Stopping {
        progress: u64,
    },
    /// Pushed to a subscribed connection.
    Snapshot(Snapshot),
    Added(Added),
    /// The torrents a `Clashes` found files for.
    Clashes {
        clashing: Vec<Clashing>,
    },
    /// The name a `FreeName` found.
    FreeName {
        name: FileName,
    },
    Settings(Settings),
    /// What an `Undo` undid.
    Undone(Undone),
    /// What an `UndoSetting` undid, and the settings now.
    SettingUndone(SettingUndone),
    /// What a `SetSetting` did.
    SettingSet(SettingSet),
    /// How a `Torrents` command went: the torrents that didn't do as asked, with why (none: all
    /// did). One taken back by an Undo before it ended is refused with [`Refusal::Undone`].
    Commanded {
        failed: Vec<TorrentFailed>,
    },
    /// Refused, for a reason the client may act on.
    Refused(Refusal),
    /// Failed otherwise, for a reason clients word.
    Error {
        error: ServiceError,
    },
}

/// Why a request failed without being refused: the case, which clients word, and the text of
/// what's not Phantom's own (librqbit's, the network's, the OS's), kept as it is in `detail`
/// (#100).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ServiceError {
    /// The line sent isn't a [`Request`]; `detail` is what serde says of it.
    BadRequest { detail: String },
    /// An add's .torrent URL doesn't start with `http://` or `https://`.
    NotHttpUrl { url: String },
    /// Downloading an add's .torrent URL was answered with a status other than a success.
    /// `phrase` is its reason phrase ("Not Found"), when it has one.
    TorrentUrlStatus { url: String, status: u16, phrase: Option<String> },
    /// An add's .torrent URL couldn't be downloaded.
    TorrentDownload { detail: String },
    /// An add's magnet link isn't one librqbit can read.
    InvalidMagnet,
    /// An add's magnet link has no BitTorrent v1 info hash.
    NoV1InfoHash,
    /// An add's .torrent file isn't one librqbit can read.
    InvalidTorrentFile { detail: String },
    /// Adding torrent `id` to librqbit again, as a check does, failed after taking it out.
    AddAgainFailed { id: TorrentId, detail: String },
    /// A setting that restarts the torrents was applied, and they didn't start again.
    NotRestarted { detail: String },
    /// Anything else, with the text of the error as it is.
    Internal { detail: String },
}

/// Why the service refused a request: the facts, which clients word.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "refusal", rename_all = "snake_case")]
pub enum Refusal {
    /// An add names no destination and there's no default destination.
    NoDestination,
    /// An add's destination can't be reached.
    Destination { reason: Unavailable },
    /// The default destination being set can't be reached.
    DefaultDestination { reason: Unavailable },
    /// A command for torrent `id`, or its details.
    Torrent { id: TorrentId, why: TorrentRefusal },
    /// The service is stopping: every request is refused from then on, but a hello, answered with
    /// how far the stop has got ([`Response::Stopping`]). A client waits for it to go, then starts a
    /// new one.
    Stopping,
    /// A speed limit being set isn't one ([`SpeedLimit::new`]).
    SpeedLimit { direction: Direction, problem: LimitProblem },
    /// A seeding limit being set isn't one ([`Ratio::new`], [`SeedTime::new`]).
    StopSeeding { at: SeedingLimit, problem: LimitProblem },
    /// An `Undo` with nothing on the undo stack.
    NothingToUndo,
    /// The command was taken back by an Undo before it ended (#190): what it did so far is put
    /// back, and the Undo is answered for that.
    Undone,
    /// `undo` can't be undone, for `why`: it's dropped from the stack. Nothing it moved stays moved,
    /// but `stranded`: what went back from the Trash and couldn't return.
    Undo {
        undo: Undoable,
        why: CantUndo,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        stranded: Vec<AbsolutePath>,
    },
}

/// A torrent of a selection's Move, and what to do with the files it finds in the new destination.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct MoveOf {
    pub id: TorrentId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clash: Option<Answered>,
    /// The name it takes there, its own folder's or its one file's (a clash's Rename…, #270): as a
    /// Rename's, refused with [`TorrentRefusal::NameTaken`] when anything is at it at its turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<FileName>,
}

/// A torrent a Move would meet files at, in the new destination (#270): those files, as found.
/// With `other`, they're where that torrent in the list has its files (even with nothing at them
/// now), which a Move never replaces nor takes: only a new name moves it there.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Clashing {
    pub id: TorrentId,
    pub files: Vec<Found>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub other: Option<TorrentId>,
}

/// A torrent of a `Torrents` command that didn't do as asked, and why.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct TorrentFailed {
    pub id: TorrentId,
    pub failure: Fault,
}

/// Why a request failed: refused, or failed otherwise ([`Response::Refused`], [`Response::Error`]).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "fault", rename_all = "snake_case")]
pub enum Fault {
    Refused { refusal: Refusal },
    Error { error: ServiceError },
}

/// How long a client waits for a service it asked to go, or saw stopping, before it tells it to
/// quit (`client::machine`). For one it asked, counted from the last rise it saw in the stop's
/// progress ([`Response::Stopping`]), so a long stop that goes on is never cut short (#625).
pub const REPLACE_WITHIN: Duration = Duration::from_secs(30);

/// How long a service's stop may go without progress before the service exits without finishing
/// it, leaving its torrents as after a crash. Shorter than [`REPLACE_WITHIN`], which a client counts
/// from the last progress it saw, so a stop that sticks, at its start or after going on for a
/// while, is gone by itself before a client would tell it to quit.
pub const STOP_WITHIN: Duration = Duration::from_secs(20);

const _: () =
    assert!(STOP_WITHIN.as_secs() < REPLACE_WITHIN.as_secs(), "a stop that sticks ends by itself before a client tells it to quit");

/// How many actions the undo stack holds: the oldest goes past it.
pub const UNDO_DEPTH: usize = 20;

/// A subscription's snapshots of the engine's changes come at most one per this, so a busy engine
/// doesn't flood a client; a change of the settings and a new subscription come at once.
pub const SNAPSHOTS_EVERY: Duration = Duration::from_millis(100);

/// What an Undo would undo, or did: the action and the torrents it was done to, one step of the
/// stack (a Remove or a Delete of several is one: #235).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Undoable {
    /// Which entry of the stack it is: each has its own, larger than any before.
    pub seq: u64,
    pub action: UndoAction,
    /// Each torrent, by id (the one it had, and has again once it's back), in order. Never empty.
    pub torrents: Vec<Named>,
}

/// A torrent of an undo entry: its id and its name, or its info hash without one.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Named {
    pub id: TorrentId,
    pub name: String,
}

/// What an `Undo` undid: the entry, with the torrents that came back in `undo`, and those of it
/// that couldn't, each with why (an undo of several torrents brings back each on its own). One
/// whose torrents none came back is refused instead ([`Refusal::Undo`]).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Undone {
    pub undo: Undoable,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refused: Vec<NotBack>,
}

/// A torrent of an undo that didn't come back, and why: what moved for it is back in the Trash,
/// but `stranded`. `action` is what it undid of that torrent (of a Delete's selection, a torrent
/// without info was removed).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct NotBack {
    pub torrent: Named,
    pub action: UndoAction,
    pub why: CantUndo,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stranded: Vec<AbsolutePath>,
}

/// The actions Undo can undo.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UndoAction {
    Remove,
    Delete,
    /// Files moved to the Trash and set Off, `count` of them (those that were on disk).
    TrashFiles {
        count: usize,
    },
    /// A Rename (#331): its undo renames it back.
    Rename,
}

/// Why an Undo can't be carried out. Each is found before anything moves, and the put-back checks
/// them again before each item: what had moved is then back in the Trash, as after
/// [`CantUndo::PutBackFailed`] and [`CantUndo::AddFailed`].
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CantUndo {
    /// The torrent is in the list again: added since.
    InList,
    /// Another torrent in the list has the files now (#371): at the torrent's paths, or its own
    /// folder, in any spelling, or a Move of it that is waiting or under way. Bringing the torrent
    /// back would have two torrents write the same files. `other` is that torrent, `path` the one of
    /// the undone torrent's files (or its folder) where they clash. `magnet` is the
    /// undone torrent's own magnet link (its info hash, name and trackers), which stays valid after
    /// the entry is dropped; none for a torrent without an info hash.
    AnotherHasFiles { other: Named, path: AbsolutePath, magnet: Option<String> },
    /// A partial Delete's torrent, or the one whose files were moved, isn't in the list any more.
    NotInList,
    /// A Delete of the torrent is under way, or it's partly deleted.
    Deleting,
    /// A file or folder Delete moved isn't in the Trash any more: the Trash was emptied, or it was
    /// put back or moved by hand.
    NotInTrash { path: AbsolutePath },
    /// Something is at the path a file or folder would go back to.
    PathTaken { path: AbsolutePath },
    /// A folder on the way back is a symbolic link or a file, not a real folder.
    NotAFolder { path: AbsolutePath },
    /// A Move to Trash's torrent moved to another folder since (#24): its files stay in the Trash.
    /// (An undo waiting behind the Move, pressed before it ran.)
    Moved,
    /// A Rename's torrent is moving to another folder now (#331): its undo is refused rather than
    /// wait for the move.
    Busy,
    /// The torrent's record names no destination.
    NoDestination,
    /// What was kept of the torrent to add it again can't be read.
    NotKept,
    /// Adding the torrent again failed once its files were back: `detail` is why.
    AddFailed { detail: String },
    /// The torrent's destination can't be reached.
    Destination { reason: Unavailable },
    /// A Move to Trash's files were back, but setting their priorities again failed: `detail` is why.
    PriorityFailed { detail: String },
    /// The undo failed for a reason that isn't one of the above (the service couldn't finish it, say):
    /// `detail` is why. Nothing is known to have been left half done beyond what the others say.
    Failed { detail: String },
    /// Moving it back from the Trash failed: `detail` is the system's text.
    PutBackFailed { path: AbsolutePath, detail: String },
    /// The service failed it, for this reason, which clients word as any other.
    Error { error: ServiceError },
    /// The service refused what the undo asked of it, for this reason.
    Refused { refusal: Box<Refusal> },
}

/// A share ratio, uploaded ÷ Size, in hundredths (2.0 is 200): from 0.01 to 1000.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(try_from = "u64", into = "u64")]
pub struct Ratio(NonZeroU32);

impl Ratio {
    pub const MAX_HUNDREDTHS: u64 = 100_000;

    pub fn new(hundredths: u64) -> Result<Self, LimitProblem> {
        match hundredths {
            0 => Err(LimitProblem::TooLow),
            1..=Self::MAX_HUNDREDTHS => Ok(Self(NonZeroU32::new(hundredths as u32).expect("at least 1"))),
            _ => Err(LimitProblem::TooHigh),
        }
    }

    pub fn hundredths(self) -> u64 {
        self.0.get().into()
    }
}

impl TryFrom<u64> for Ratio {
    type Error = String;

    fn try_from(hundredths: u64) -> Result<Self, String> {
        Self::new(hundredths).map_err(|problem| format!("{hundredths} hundredths isn't a ratio: {problem:?}"))
    }
}

impl From<Ratio> for u64 {
    fn from(ratio: Ratio) -> u64 {
        ratio.hundredths()
    }
}

/// How long to seed, in whole minutes: from a minute to ten years.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(try_from = "u64", into = "u64")]
pub struct SeedTime(NonZeroU32);

impl SeedTime {
    pub const MAX_MINUTES: u64 = 10 * 366 * 24 * 60;

    pub fn new(minutes: u64) -> Result<Self, LimitProblem> {
        match minutes {
            0 => Err(LimitProblem::TooLow),
            1..=Self::MAX_MINUTES => Ok(Self(NonZeroU32::new(minutes as u32).expect("at least 1"))),
            _ => Err(LimitProblem::TooHigh),
        }
    }

    pub fn minutes(self) -> u64 {
        self.0.get().into()
    }

    pub fn duration(self) -> Duration {
        Duration::from_secs(self.minutes() * 60)
    }
}

impl TryFrom<u64> for SeedTime {
    type Error = String;

    fn try_from(minutes: u64) -> Result<Self, String> {
        Self::new(minutes).map_err(|problem| format!("{minutes} minutes isn't a seeding time: {problem:?}"))
    }
}

impl From<SeedTime> for u64 {
    fn from(time: SeedTime) -> u64 {
        time.minutes()
    }
}

/// When a finished torrent stops seeding, for all of them: at a ratio, after a time, whichever
/// comes first; `None` never.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SeedingLimits {
    pub ratio: Option<Ratio>,
    pub time: Option<SeedTime>,
}

/// One of the two seeding limits.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case")]
pub enum SeedingLimit {
    Ratio,
    Time,
}

/// The seeding limit a torrent reached, at its value: why it's Done.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(tag = "limit", content = "at", rename_all = "snake_case")]
pub enum Reached {
    Ratio(Ratio),
    Time(SeedTime),
}

/// Which way data goes: downloaded from peers, or uploaded to them.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Download,
    Upload,
}

impl Direction {
    pub const BOTH: [Direction; 2] = [Direction::Download, Direction::Upload];
}

/// A speed limit for all torrents together, in bytes per second: from [`SpeedLimit::MIN`] to
/// [`SpeedLimit::MAX`].
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(try_from = "u64", into = "u64")]
pub struct SpeedLimit(NonZeroU32);

/// Why a number of bytes per second can't be a [`SpeedLimit`].
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LimitProblem {
    /// Below [`SpeedLimit::MIN`].
    TooLow,
    /// Above [`SpeedLimit::MAX`].
    TooHigh,
}

impl SpeedLimit {
    /// One 16 KiB block a second: librqbit asks its rate limiter for a whole block at once, and a
    /// limit below one fails every request: a peer's when downloading, and the torrent's whole
    /// upload scheduler when uploading (`torrent_state/live/mod.rs`). Don't lower it.
    pub const MIN: u64 = 16 * 1024;
    /// The most librqbit's limiter holds: `u32::MAX`, just under 4 GiB/s.
    pub const MAX: u64 = u32::MAX as u64;

    pub fn new(bytes_per_sec: u64) -> Result<Self, LimitProblem> {
        match bytes_per_sec {
            ..Self::MIN => Err(LimitProblem::TooLow),
            Self::MIN..=Self::MAX => Ok(Self(NonZeroU32::new(bytes_per_sec as u32).expect("at least MIN"))),
            _ => Err(LimitProblem::TooHigh),
        }
    }

    pub fn bytes_per_sec(self) -> NonZeroU32 {
        self.0
    }
}

impl TryFrom<u64> for SpeedLimit {
    type Error = String;

    fn try_from(bytes_per_sec: u64) -> Result<Self, String> {
        Self::new(bytes_per_sec).map_err(|problem| format!("{bytes_per_sec} B/s isn't a speed limit: {problem:?}"))
    }
}

impl From<SpeedLimit> for u64 {
    fn from(limit: SpeedLimit) -> u64 {
        limit.0.get().into()
    }
}

/// The speed limits for all torrents together, each way; `None` is unlimited.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SpeedLimits {
    pub download: Option<SpeedLimit>,
    pub upload: Option<SpeedLimit>,
}

impl SpeedLimits {
    pub fn get(&self, direction: Direction) -> Option<SpeedLimit> {
        match direction {
            Direction::Download => self.download,
            Direction::Upload => self.upload,
        }
    }

    pub fn set(&mut self, direction: Direction, limit: Option<SpeedLimit>) {
        match direction {
            Direction::Download => self.download = limit,
            Direction::Upload => self.upload = limit,
        }
    }
}

/// A path from the root, as every path on disk in the protocol is: clients resolve theirs (against
/// their own working directory) before sending, so the service never sees a relative one. One
/// that isn't absolute doesn't deserialize.
#[derive(Serialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(transparent)]
pub struct AbsolutePath(PathBuf);

impl AbsolutePath {
    /// `Err` hands the path back if it isn't absolute.
    pub fn new(path: impl Into<PathBuf>) -> Result<Self, PathBuf> {
        let path = path.into();
        if path.is_absolute() { Ok(Self(path)) } else { Err(path) }
    }

    pub fn into_path_buf(self) -> PathBuf {
        self.0
    }
}

impl std::ops::Deref for AbsolutePath {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl PartialEq<Path> for AbsolutePath {
    fn eq(&self, other: &Path) -> bool {
        self.0 == other
    }
}

impl PartialEq<PathBuf> for AbsolutePath {
    fn eq(&self, other: &PathBuf) -> bool {
        &self.0 == other
    }
}

impl AsRef<Path> for AbsolutePath {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl<'de> Deserialize<'de> for AbsolutePath {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let path = PathBuf::deserialize(deserializer)?;
        Self::new(path).map_err(|path| serde::de::Error::custom(format!("not an absolute path: {}", path.display())))
    }
}

/// Why a torrent can't do what it's asked.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TorrentRefusal {
    /// No torrent in the list has the id.
    NotInList,
    NoInfoYet,
    /// Cancel check on a torrent that isn't being checked.
    NotChecking,
    /// Download over them on a torrent whose files all match (#374): nothing at its paths is
    /// another's.
    NothingToDownloadOver,
    /// Download over them on a torrent whose file at `path`, which doesn't match, is another torrent
    /// in the list's own, `other`'s (its note names it, #374): trashing it would take it from that
    /// one. Nothing moved.
    UsedBy {
        other: Named,
        path: AbsolutePath,
    },
    /// Fetching its info failed, so it never will have it.
    FetchFailed,
    /// Delete is moving its files to the Trash: nothing else is done to it until that ends.
    Deleting,
    /// Delete moved some of its files to the Trash: resuming or checking it would make them
    /// again, so only Delete (again) and Remove apply.
    PartlyDeleted,
    /// Its destination can't be reached, so it can't do `action`.
    DestinationUnavailable {
        action: Action,
        reason: Unavailable,
    },
    /// It has no file at this index.
    NoFile {
        index: usize,
    },
    /// Delete couldn't move these to the Trash: they're still where they were. Nothing moved, so
    /// it's still in the list as it was; or some did, and it's stopped there until Delete is tried
    /// again.
    NotTrashed {
        /// The torrent's name, for the sentence that says it.
        name: String,
        kept: Vec<Kept>,
    },
    /// A Move to Trash couldn't move these files to the Trash: they're Off all the same, and still
    /// where they were. What did move can be undone.
    FilesNotTrashed {
        /// The torrent's name, for the sentence that says it.
        name: String,
        kept: Vec<Kept>,
    },
    /// Its files are being moved to a new destination (#24): Check and another Move wait for it
    /// to end, and are refused meanwhile.
    Moving,
    /// Its Move waits its turn behind another's (#270): another Move of it is refused.
    WaitingToMove,
    /// Cancel move on a torrent whose Move isn't waiting: it's under way, or there's none.
    NotWaitingToMove,
    /// An Undo is putting it back (its files, or what an aborted Delete moved): none of its
    /// commands applies until its part of the undo is over, and nothing waits for it (#468).
    BeingPutBack,
    /// A Move: something is at these paths in the new destination, which the torrent's files would
    /// take, as they are now. The client asks what to do with them and sends the Move again with
    /// its [`Answered`], which holds these.
    Clash {
        files: Vec<Found>,
    },
    /// A Move whose clash was answered (#270): what's at `path` in the new destination wasn't there
    /// when it was answered, or isn't as it was (an earlier Move put a file there, say, or one was
    /// written). Nothing moved; asking again would show it.
    ClashChanged {
        path: AbsolutePath,
    },
    /// A Move (#270): the file at `path` in the new destination is one of another torrent's in the
    /// list (where it is, or where its Move takes it), however it's reached. It's never replaced,
    /// nor taken as this torrent's, whatever the clash's answer: nothing moved.
    AnothersFiles {
        path: AbsolutePath,
    },
    /// A Move into a folder inside the torrent's own (the same folder on disk, however it's spelled).
    IntoItself,
    /// A Move into the folder its files are in already (the same folder on disk, however it's
    /// spelled: through a link, in another case, with `..`): nothing moves.
    AlreadyThere,
    /// A Move didn't happen, for `why`: what it had copied is gone, and it's back where it was.
    NotMoved {
        name: String,
        why: NotMoved,
    },
    /// A Move or a Rename while some of its files are missing (ADR 0014): nothing moves. A Check
    /// first says what's there.
    FilesMissing,
    /// A Move or a Rename while its files are being checked and some are missing: nothing moves. The
    /// check's end says what's there.
    BeingChecked,
    /// A Rename (#331): something is at `path`, the new name in its destination, already: nothing
    /// goes over it.
    NameTaken {
        path: AbsolutePath,
    },
    /// A Rename: `path`, the new name in its destination, is where another torrent in the list,
    /// `other`, keeps its files.
    NameOfAnother {
        path: AbsolutePath,
        other: String,
    },
    /// A Rename to the name it has but in another case, on a drive that doesn't tell cases apart.
    OnlyCase,
    /// A Rename to the name it has but in another Unicode form (`é` as one character or as `e` and an
    /// accent), which a drive that doesn't tell them apart takes for the same name.
    OnlyNormalization,
    /// A Rename didn't happen, for `why`: it keeps the name it had.
    NotRenamed {
        name: String,
        why: NotMoved,
    },
}

/// Why a Move didn't happen.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NotMoved {
    /// The old or the new destination can't be reached any more.
    Unavailable { reason: Unavailable },
    /// The new destination's disk is full.
    DiskFull,
    /// A file copied into the new destination is gone from there: deleted by hand, say.
    CopyGone { path: AbsolutePath },
    /// A file of it went from where it was while it moved (ADR 0014: a surprise takes the move back).
    SourceGone { path: AbsolutePath },
    /// Something else is where a file of it was (put there by hand, say) while it moved: the move goes
    /// back, as for one gone, and the thing at the path stays.
    SourceReplaced { path: AbsolutePath },
    /// Something on the way to `path` in the new destination is a symbolic link or a file, not a
    /// real folder: nothing is moved through it.
    NotAFolder { path: AbsolutePath },
    /// Something was put at `path` in the new destination while the files were copied: nothing goes
    /// over it.
    Taken { path: AbsolutePath },
    /// A Remove or a Delete of it came first.
    Cancelled,
    /// Phantom stopped (or crashed) while it moved.
    Interrupted,
    /// Copying failed otherwise; `detail` is the system's text.
    Failed { detail: String },
}

/// A file or folder of a torrent's that Delete couldn't move to the Trash.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Kept {
    pub path: AbsolutePath,
    pub why: KeptWhy,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum KeptWhy {
    /// Its volume has no Trash, such as some external drives and network shares: Phantom won't
    /// erase it instead. On Linux, also a drive with no trash Phantom may write, whose items would
    /// go to the home trash on another drive: copied there and deleted, which Phantom never does.
    NoTrash,
    /// Moving it failed otherwise, e.g. it's locked; `detail` is the system's text.
    Failed { detail: String },
    /// Phantom stopped (or crashed) before it was moved.
    Interrupted,
}

/// The answer to an add.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Added {
    pub id: TorrentId,
    pub name: Option<String>,
    /// A torrent with the same info hash was already in the list, and `id` is that torrent's.
    pub already_existed: bool,
}

/// What clients see of the torrents at one moment: the list, and the files of those a subscriber
/// watches. Everything a client shows comes from one, so it can't contradict itself.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct Snapshot {
    /// Which run of the engine it's from: a later one is larger. A client orders snapshots by
    /// `(epoch, version)` and keeps the latest, so one from another connection, or from before
    /// the service restarted, never replaces a newer one.
    pub epoch: u64,
    /// Counts up with every change in the torrents, within an epoch; not with what's watched.
    pub version: u64,
    /// The torrents it was built for (its `Subscribe`'s `watching`): it has the details of those
    /// that have info, and says nothing of others'.
    pub watching: Vec<TorrentId>,
    /// Every torrent, including those fetching info, by id.
    pub torrents: Vec<TorrentInfo>,
    /// The details of the watched torrents that have info, by id.
    pub details: Vec<Details>,
    /// The names, as `settings.json` has them, of the settings the service found invalid when it
    /// read the file and reset to their defaults. Empty when the file was fine.
    pub reset: Vec<String>,
    /// Where the service kept the torrents' database (`records.db`) aside, when it started because
    /// it couldn't read it, and so with an empty list. `None` at every other start, and in a run
    /// after the first (a restart of the engine after a setting).
    #[serde(default)]
    pub records_set_aside: Option<PathBuf>,
    /// Each disk torrents download to that still need space on it: what they need and what's
    /// free. Warnings follow from it ([`Volume::short`], [`Volume::too_big`]); none ever blocks
    /// an add.
    #[serde(default)]
    pub volumes: Vec<Volume>,
    /// The service's undo stack, oldest first: an `Undo` undoes the last.
    #[serde(default)]
    pub undo: Vec<Undoable>,
    /// Why the entries that left the undo stack last did, oldest first: the last
    /// [`Left::KEPT`], kept across restarts. A client that sees an entry in its notice
    /// gone from `undo` reads here whether it was undone, refused, pushed past the last 20, taken
    /// by a newer Delete or dropped. Repeated in every snapshot until newer ones push them out.
    #[serde(default)]
    pub left: Vec<Left>,
    /// Why the default destination can't be reached now (the drive isn't connected, the folder is
    /// gone, no permission), if it can't; the service watches it as it does a torrent's
    /// destination. `None` while it can, or there's none.
    #[serde(default)]
    pub default_destination_unavailable: Option<Unavailable>,
    /// The settings and their changes, as they are now (#221): a change from any client shows in
    /// every client at once. `None` from a service that doesn't send them.
    #[serde(default)]
    pub settings: Option<Configured>,
}

/// The service's settings at one moment, and the changes it can undo.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Configured {
    /// Counts up with every change of the settings, from the service's start in nanoseconds, so a
    /// later service's are larger: a client keeps the settings of the largest it has seen, as
    /// snapshots from different connections can come in either order.
    pub at: u64,
    pub settings: Settings,
    /// The settings changes an `UndoSetting` can undo, oldest first: the last
    /// [`SettingChange::KEPT`], in memory only, so a restart of the service clears them.
    pub changes: Vec<SettingChange>,
}

/// A change of one setting that an `UndoSetting` can undo.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct SettingChange {
    /// Which change it is: each has its own, larger than any before, from the service's start in
    /// nanoseconds.
    pub seq: u64,
    pub name: SettingName,
    /// The id its client gave it (`SetSetting`'s `by`), if it gave one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<u64>,
}

impl SettingChange {
    /// How many changes are kept.
    pub const KEPT: usize = 20;
}

/// What a `SetSetting` did: the settings now, and the change it made on the service's settings
/// changes, which a client places by it whatever comes first, this or a snapshot listing it; `None`
/// when the value was already that.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct SettingSet {
    pub settings: Settings,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<SettingChange>,
    /// [`Configured::at`] once the change was made: a snapshot's settings from before it are older.
    pub at: u64,
}

/// What an `UndoSetting` undid, and the settings now: its setting back to what it was.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct SettingUndone {
    pub change: SettingChange,
    pub settings: Settings,
}

/// A service setting, by what changes: each [`Setting`] sets one.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum SettingName {
    DefaultDestination,
    ListenPort,
    Upnp,
    KeepAwake,
    DownloadLimit,
    UploadLimit,
    SeedRatio,
    SeedTime,
}

impl SettingName {
    /// Every setting: a new one is a row here (`service/RECIPES.md`).
    pub const ALL: [SettingName; 8] = [
        SettingName::DefaultDestination,
        SettingName::ListenPort,
        SettingName::Upnp,
        SettingName::KeepAwake,
        SettingName::DownloadLimit,
        SettingName::UploadLimit,
        SettingName::SeedRatio,
        SettingName::SeedTime,
    ];

    /// Its name in `settings.json`.
    pub const fn key(self) -> &'static str {
        match self {
            SettingName::DefaultDestination => "default_destination",
            SettingName::ListenPort => "listen_port",
            SettingName::Upnp => "upnp",
            SettingName::KeepAwake => "keep_awake",
            SettingName::DownloadLimit => "download_limit",
            SettingName::UploadLimit => "upload_limit",
            SettingName::SeedRatio => "seed_ratio",
            SettingName::SeedTime => "seed_time",
        }
    }
}

impl Setting {
    /// The setting it sets.
    pub fn name(&self) -> SettingName {
        match self {
            Setting::DefaultDestination(_) => SettingName::DefaultDestination,
            Setting::ListenPort(_) => SettingName::ListenPort,
            Setting::Upnp(_) => SettingName::Upnp,
            Setting::KeepAwake(_) => SettingName::KeepAwake,
            Setting::SpeedLimit { direction: Direction::Download, .. } => SettingName::DownloadLimit,
            Setting::SpeedLimit { direction: Direction::Upload, .. } => SettingName::UploadLimit,
            Setting::StopSeeding { at: SeedingLimit::Ratio, .. } => SettingName::SeedRatio,
            Setting::StopSeeding { at: SeedingLimit::Time, .. } => SettingName::SeedTime,
        }
    }
}

/// An entry that left the undo stack, and why.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Left {
    /// The entry's [`Undoable::seq`].
    pub seq: u64,
    pub why: Leave,
}

impl Left {
    /// How many are kept.
    pub const KEPT: usize = 64;
}

/// Why an entry left the undo stack.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Leave {
    /// Its undo finished: what it did is undone (a partly emptied Trash's too). Of a selection,
    /// `refused` are its torrents that didn't come back, each with why (#235); the rest did.
    Undone {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        refused: Vec<NotBack>,
    },
    /// Its undo was refused, whoever asked: nothing was undone, and the entry is dropped.
    Refused { why: CantUndo, stranded: Vec<AbsolutePath> },
    /// Newer ones pushed it past the last 20.
    Aged,
    /// A newer Delete of the same torrent took its place (`by` is that entry): undoing that one
    /// undoes this one's too.
    Absorbed { by: u64 },
    /// A Move to Trash whose torrent's files moved to another destination since (#24): its undo
    /// would put them back in the old one. They stay in the Trash.
    Moved,
    /// It changed nothing, or a stop dropped it while it waited: there was nothing to undo.
    Dropped,
}

/// A disk (a volume) and the torrents downloading to it that still need space there, at one
/// moment.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Volume {
    /// Where it's mounted, as `statfs` says: `/System/Volumes/Data` for the startup disk's data,
    /// `/Volumes/MyDisk` for a drive. It tells which disk a folder is on.
    pub mount: AbsolutePath,
    /// What Finder calls the disk ("Macintosh HD", "MyDisk"); empty from a service that doesn't
    /// say, which clients then call by its mount.
    #[serde(default)]
    pub name: String,
    /// What can still be written there; `None` while the disk doesn't answer (a stalled network
    /// volume, say): then nothing on it is short.
    pub free_bytes: Option<u64>,
    /// Each torrent that still needs space here, by id: one wanted running, with info, and what's
    /// left of the files it's getting (files set Off don't count). Never empty.
    pub needs: Vec<Needs>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Needs {
    pub id: TorrentId,
    pub bytes: u64,
}

impl Volume {
    /// What the torrents on it need together.
    pub fn needs_bytes(&self) -> u64 {
        self.needs.iter().map(|n| n.bytes).sum()
    }

    /// The torrents together need more than is free: the disk's warning. Downloads run at once,
    /// so no one torrent is the one that doesn't fit.
    pub fn short(&self) -> bool {
        self.free_bytes.is_some_and(|free| self.needs_bytes() > free)
    }

    /// What torrent `id` needs, when it alone needs more than is free: its own warning.
    pub fn too_big(&self, id: TorrentId) -> Option<u64> {
        let free = self.free_bytes?;
        self.needs.iter().find(|n| n.id == id).map(|n| n.bytes).filter(|&bytes| bytes > free)
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct TorrentInfo {
    pub id: TorrentId,
    pub info_hash: String,
    /// While fetching info: from the magnet's `dn=`, if there is one.
    pub name: Option<String>,
    pub status: Status,
    /// Its files' sizes and progress: `None` until its info arrives.
    pub content: Option<Content>,
    pub uploaded_bytes: u64,
    pub download_bytes_per_sec: u64,
    pub upload_bytes_per_sec: u64,
    pub live_peers: u32,
    /// Its info's own name, when it's been renamed to another (#331): `name` is the one on disk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_name: Option<String>,
    /// The trackers it names (a magnet's `tr=`, a .torrent's announce list), for its magnet link.
    /// Absent from a service that doesn't send them.
    #[serde(default)]
    pub trackers: Vec<String>,
    /// Where it is on disk: the file itself for a single-file torrent, the torrent's folder
    /// otherwise. It may not exist yet. `None` until its info arrives.
    #[serde(default)]
    pub location: Option<AbsolutePath>,
    /// What each action would do to it now, as the service decides: clients offer those that
    /// [`Answer::Does`] something, and say why the others don't.
    pub actions: Actions,
}

/// A torrent's files, summed: what it has of the files it's getting.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Content {
    /// The torrent's Size: the files you're getting.
    pub size_bytes: u64,
    /// The torrent's Full size: all its files, whatever their priority.
    pub full_size_bytes: u64,
    pub progress_bytes: u64,
}

impl Content {
    /// Downloaded fraction, 0.0 to 1.0. With every file Off nothing is left: 1.0.
    pub fn progress(&self) -> f32 {
        if self.size_bytes == 0 { 1.0 } else { (self.progress_bytes as f64 / self.size_bytes as f64) as f32 }
    }

    /// How long what's left takes at `bytes_per_sec`; `None` with nothing left or no speed.
    pub fn eta(&self, bytes_per_sec: u64) -> Option<Duration> {
        let left = self.size_bytes.saturating_sub(self.progress_bytes);
        if left == 0 || bytes_per_sec == 0 {
            return None;
        }
        Some(Duration::from_secs(left / bytes_per_sec))
    }
}

/// What an action would do to a torrent now (#89): something, nothing (with why), or it's
/// refused (with the same reason the command would get).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "answer", rename_all = "snake_case")]
pub enum Answer {
    Does,
    DoesNothing { why: Why },
    Refused { why: TorrentRefusal },
}

/// Why an action would do nothing to a torrent: answered Ok, but nothing changes.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// Pause on one wanted stopped.
    AlreadyStopped,
    /// Resume on one wanted running.
    AlreadyRunning,
    /// Check on one being checked, or about to be.
    AlreadyChecking,
    /// Delete on one fetching info: it has no files to delete (it's removed).
    NoFilesYet,
    /// Open or Reveal on one whose files are gone from disk.
    FilesMissing,
}

/// Each [`Action`]'s [`Answer`] for one torrent: one field per action, so a new action needs its
/// answer.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Actions {
    pub pause: Answer,
    pub resume: Answer,
    pub check: Answer,
    pub cancel_check: Answer,
    pub set_priority: Answer,
    pub trash_files: Answer,
    pub remove: Answer,
    pub delete: Answer,
    /// Move to another destination.
    #[serde(rename = "move")]
    pub move_to: Answer,
    pub rename: Answer,
    /// Take its Move out of the queue.
    pub cancel_move: Answer,
    pub download_over: Answer,
    pub open: Answer,
    pub reveal: Answer,
}

impl Actions {
    /// Each action's answer, as `answer` says.
    pub fn new(answer: impl Fn(Action) -> Answer) -> Self {
        Self {
            pause: answer(Action::Pause),
            resume: answer(Action::Resume),
            check: answer(Action::Check),
            cancel_check: answer(Action::CancelCheck),
            set_priority: answer(Action::SetPriority),
            trash_files: answer(Action::TrashFiles),
            remove: answer(Action::Remove),
            delete: answer(Action::Delete),
            move_to: answer(Action::Move),
            rename: answer(Action::Rename),
            cancel_move: answer(Action::CancelMove),
            download_over: answer(Action::DownloadOver),
            open: answer(Action::Open),
            reveal: answer(Action::Reveal),
        }
    }

    pub fn get(&self, action: Action) -> &Answer {
        match action {
            Action::Pause => &self.pause,
            Action::Resume => &self.resume,
            Action::Check => &self.check,
            Action::CancelCheck => &self.cancel_check,
            Action::SetPriority => &self.set_priority,
            Action::TrashFiles => &self.trash_files,
            Action::Remove => &self.remove,
            Action::Delete => &self.delete,
            Action::Move => &self.move_to,
            Action::Rename => &self.rename,
            Action::CancelMove => &self.cancel_move,
            Action::DownloadOver => &self.download_over,
            Action::Open => &self.open,
            Action::Reveal => &self.reveal,
        }
    }

    /// Whether `action` does something now: what clients offer.
    pub fn does(&self, action: Action) -> bool {
        *self.get(action) == Answer::Does
    }
}

/// Before the service has said: nothing is known to do anything.
impl Default for Actions {
    fn default() -> Self {
        Self::new(|_| Answer::Refused { why: TorrentRefusal::NoInfoYet })
    }
}

/// What can be done to a torrent: its [`TorrentCommand`]s without their arguments, and Open and
/// Reveal, which a client does itself with the torrent's [`TorrentInfo::location`].
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Pause,
    Resume,
    Check,
    /// Stop a running check; the torrent is then Unchecked.
    CancelCheck,
    SetPriority,
    /// Set files Off and move them to the Trash.
    TrashFiles,
    Remove,
    /// Remove, moving its files to the Trash.
    Delete,
    /// Move its files to another destination.
    Move,
    /// Give it a new name on disk (#331).
    Rename,
    /// Take a Move that waits its turn out of the queue (#270).
    CancelMove,
    /// Move the files at its paths that aren't its own to the Trash, and download them (#374).
    DownloadOver,
    /// Open its [`TorrentInfo::location`]: the file in its default app, or the folder in Finder.
    /// Offered while its files are on disk (even unfinished ones), not while it's fetching info,
    /// missing files, or its destination is unavailable.
    Open,
    /// Show its [`TorrentInfo::location`] in Finder, selected. Offered when Open is.
    Reveal,
}

impl Action {
    pub const ALL: [Action; 14] = [
        Action::Pause,
        Action::Resume,
        Action::Check,
        Action::CancelCheck,
        Action::SetPriority,
        Action::TrashFiles,
        Action::Remove,
        Action::Delete,
        Action::Move,
        Action::Rename,
        Action::CancelMove,
        Action::DownloadOver,
        Action::Open,
        Action::Reveal,
    ];
}

#[cfg(test)]
mod actions_tests {
    use super::{Action, Actions, Answer};

    /// `Action::ALL` is every action `Actions` answers for, in its order: a new one can't drop out of
    /// what a client asks of each (the GUI's `commands::put_back`, #468).
    #[test]
    fn every_action_is_in_all() {
        let asked = std::cell::RefCell::new(Vec::new());
        let _ = Actions::new(|a| {
            asked.borrow_mut().push(a);
            Answer::Does
        });
        assert_eq!(asked.into_inner(), Action::ALL);
    }
}

/// The service's settings, the answer to `Settings`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// Where an add that names no destination goes. Without one, clients ask for a destination
    /// on every add.
    pub default_destination: Option<AbsolutePath>,
    /// Why `default_destination` can't be reached now, if it can't: the same as every snapshot
    /// says, as the service watches it. `None` while it can, or there's none.
    #[serde(default)]
    pub default_destination_unavailable: Option<Unavailable>,
    pub listen_port: ListenPort,
    /// The port peers reach it on now: `listen_port`'s, or a temporary one while a pinned port is
    /// taken by another program.
    pub listening_on: NonZeroU16,
    /// Ask the router to forward the port (UPnP).
    pub upnp: bool,
    /// Keep the Mac from going to sleep while a torrent downloads, fetches its info or checks; the display still may.
    pub keep_awake: bool,
    /// For all torrents together; applied at once, without restarting them.
    pub speed_limits: SpeedLimits,
    /// When a finished torrent stops seeding.
    pub seeding: SeedingLimits,
    /// The names, as `settings.json` has them, of the settings the service found invalid when it
    /// read the file and reset to their defaults. Empty when the file was fine. Also in every
    /// [`Snapshot`].
    #[serde(default)]
    pub reset: Vec<String>,
    /// As in [`Snapshot::records_set_aside`].
    #[serde(default)]
    pub records_set_aside: Option<PathBuf>,
}

/// The port for incoming peer connections: picked once at random and kept, so a forward set up by
/// hand on a router keeps working, or pinned by the user and never changed automatically.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ListenPort {
    /// Picked by the service; replaced only when another program has taken it.
    Picked(NonZeroU16),
    /// Set by the user; while another program has it, the service listens on a temporary port.
    Pinned(NonZeroU16),
}

impl ListenPort {
    pub fn port(self) -> NonZeroU16 {
        match self {
            ListenPort::Picked(port) | ListenPort::Pinned(port) => port,
        }
    }
}

/// One setting with its new value; `None` unsets it, which is its default.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "name", content = "value", rename_all = "snake_case")]
pub enum Setting {
    /// A folder that exists; `None`: no default, so every add asks.
    DefaultDestination(Option<AbsolutePath>),
    /// Pin the port; `None`: the service picks it, keeping a pinned one (as picked) until another
    /// program takes it.
    ListenPort(Option<NonZeroU16>),
    /// `None`: on.
    Upnp(Option<bool>),
    /// `None`: off.
    KeepAwake(Option<bool>),
    /// Bytes per second, refused with [`Refusal::SpeedLimit`] unless it's a [`SpeedLimit`];
    /// `None`: unlimited.
    SpeedLimit { direction: Direction, bytes_per_sec: Option<u64> },
    /// A ratio in hundredths, or a time in minutes, refused with [`Refusal::StopSeeding`] unless
    /// it's a [`Ratio`] or a [`SeedTime`]; `None`: never.
    StopSeeding { at: SeedingLimit, value: Option<u64> },
}

/// A torrent's files and where they are, in a [`Snapshot`] for a torrent watched.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Details {
    pub id: TorrentId,
    pub files: Vec<File>,
    /// Where the torrent is on disk: the file itself for a single-file torrent, the torrent's
    /// folder otherwise. It may not exist yet.
    pub location: AbsolutePath,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct File {
    /// Names the file in `SetPriority`; stays the same for the torrent's whole life.
    pub index: usize,
    /// Inside the torrent, e.g. `disc 1/track 01.flac`.
    pub path: PathBuf,
    pub size_bytes: u64,
    pub progress_bytes: u64,
    pub priority: Priority,
    /// Gone from disk (or of a size it can't have) since it was last checked; its progress is 0.
    /// Only a file whose priority is Normal is missing.
    pub missing: bool,
    /// At its path is a file that isn't the torrent's (#374): nothing writes into it, and its progress
    /// is 0. Only while the torrent's files don't match; never missing too.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mismatched: bool,
    /// At its path, as the service last looked: what Open, Reveal and Move to Trash act on. Not one
    /// in the Trash, nor one set Off that was never made.
    pub on_disk: bool,
}

impl File {
    /// Downloaded fraction, 0.0 to 1.0.
    pub fn progress(&self) -> f32 {
        if self.size_bytes == 0 { 1.0 } else { (self.progress_bytes as f64 / self.size_bytes as f64) as f32 }
    }
}

/// Whether a file is downloaded.
// Only Normal and Off: librqbit can include or skip a file, nothing more, and downloads the
// files it includes in name order (its "TODO: make it configurable" in
// `TorrentStateLive::new`). High and Low wait for that: issue #10.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    Normal,
    /// Not downloaded.
    Off,
}

/// What a torrent is doing right now, in the glossary's words. Ordered as a list sorted by
/// status reads.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    FetchingInfo,
    /// Verifying files already on disk.
    Checking,
    /// A check was cancelled: what's on disk isn't verified, so nothing is known of its progress
    /// until it's checked again.
    Unchecked,
    Downloading,
    Seeding,
    /// Paused before it was complete.
    Paused,
    /// Complete and stopped: paused, or `reached` a seeding limit.
    Done {
        #[serde(default)]
        reached: Option<Reached>,
    },
    /// Files it had downloaded are gone from disk; resuming downloads them again.
    MissingFiles,
    /// Files at its paths aren't its own (#374): nothing writes into them. Check checks them again;
    /// Download over them moves them to the Trash and downloads the torrent's.
    FilesDontMatch,
    /// Its destination can't be reached, e.g. the drive isn't connected.
    DestinationUnavailable {
        reason: Unavailable,
    },
    /// Its files are being moved to a new destination: `done` of `total` bytes copied (both none
    /// while nothing is copied: a rename on the same drive, or a move ending or going back).
    Moving {
        done: u64,
        total: u64,
    },
    /// Its Move waits for the one before it to end (#270): the Moves of a selection run one after
    /// another.
    WaitingToMove,
    Error {
        failure: TorrentFailure,
    },
}

/// What went wrong with a torrent: the case, which clients word, and librqbit's own text, kept as
/// it is (#100).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TorrentFailure {
    /// Fetching its info failed, so it never had any.
    FetchFailed { detail: String },
    /// Adding it to librqbit again, as a check does, failed after taking it out.
    AddAgainFailed { detail: String },
    /// librqbit stopped it with this error.
    Librqbit { detail: String },
    /// Its disk is full (ENOSPC): free some space, then Resume.
    DiskFull,
    /// Delete moved some of its files to the Trash, but not these: it's stopped until Delete is
    /// tried again.
    NotTrashed { kept: Vec<Kept> },
}

/// Why a destination can't be reached.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Unavailable {
    /// A drive under `/Volumes` isn't mounted.
    DriveNotConnected {
        name: String,
    },
    FolderMissing {
        path: AbsolutePath,
    },
    NoPermission {
        path: AbsolutePath,
    },
    /// Something other than a folder is at `path`.
    NotAFolder {
        path: AbsolutePath,
    },
    /// It can't be opened for another reason, e.g. a disk error.
    CantOpen {
        path: AbsolutePath,
    },
}

impl TorrentInfo {
    /// What clients call it: its name, else its info hash.
    pub fn display_name(&self) -> &str {
        self.name.as_deref().unwrap_or(&self.info_hash)
    }

    /// How long what's left takes at its speed now; `None` without info, with nothing left, or
    /// not downloading.
    pub fn eta(&self) -> Option<Duration> {
        self.content?.eta(self.download_bytes_per_sec)
    }
}

/// `~/Library/Application Support/Phantom` on macOS, `$XDG_DATA_HOME/phantom` elsewhere.
/// `PHANTOM_DATA_DIR` overrides it, e.g. to run an isolated service for testing.
pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("PHANTOM_DATA_DIR") {
        return PathBuf::from(dir);
    }
    let home = PathBuf::from(std::env::var_os("HOME").expect("HOME is not set"));
    if cfg!(target_os = "macos") {
        return home.join("Library/Application Support/Phantom");
    }
    std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".local/share")).join("phantom")
}

/// Where the service listens and clients find it: part of the contract, like the messages.
pub fn socket_path() -> PathBuf {
    data_dir().join("service.sock")
}

/// Held by the service for its whole life, from before it binds the socket until after it has
/// stopped: while it's held, a service is there, starting, serving or stopping.
pub fn lock_path() -> PathBuf {
    data_dir().join("service.lock")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Mach-O header with `commands`, each `(cmd, payload)`, then `rest` (a signature, say).
    fn macho(commands: &[(u32, &[u8])], rest: &[u8]) -> Vec<u8> {
        let mut listed = Vec::new();
        for (cmd, payload) in commands {
            listed.extend(cmd.to_le_bytes());
            listed.extend((8 + payload.len() as u32).to_le_bytes());
            listed.extend(*payload);
        }
        let mut file = Vec::new();
        for word in [0xfeed_facf, 0x0100_000c, 0, 2, commands.len() as u32, listed.len() as u32, 0, 0u32] {
            file.extend(word.to_le_bytes());
        }
        file.extend(listed);
        file.extend(rest);
        file
    }

    /// The app's copy of a build is signed again, which changes its bytes but not the UUID its
    /// linker gave it: it's the same build. Another UUID is another build.
    #[test]
    fn a_mach_o_is_known_by_its_uuid_not_its_signature() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, bytes: Vec<u8>| {
            std::fs::write(dir.path().join(name), bytes).unwrap();
            exe_id(&dir.path().join(name)).unwrap()
        };
        let segment: &[u8] = &[0; 64];
        let built = write("built", macho(&[(0x19, segment), (0x1b, &[7; 16])], b"linker's signature"));
        let signed = write("signed", macho(&[(0x19, segment), (0x1b, &[7; 16])], b"codesign's signature, longer"));
        assert_eq!(built, signed);
        assert_eq!(built, "07".repeat(16));
        assert_ne!(built, write("other", macho(&[(0x19, segment), (0x1b, &[8; 16])], b"linker's signature")));
        let without = macho(&[(0x19, segment)], b"x");
        assert_ne!(
            write("no uuid", without.clone()),
            write("no uuid, other bytes", [without, b"y".to_vec()].concat()),
            "known by its bytes"
        );
    }

    /// A 64-bit little-endian ELF file of `code` bytes after its headers, with a program header
    /// for a load segment and one for notes: a `GNU` build id `id` if given, after another note.
    fn elf(id: Option<&[u8]>, code: usize) -> Vec<u8> {
        let note = |name: &[u8], kind: u32, desc: &[u8]| {
            let mut note = Vec::new();
            for word in [name.len() as u32, desc.len() as u32, kind] {
                note.extend(word.to_le_bytes());
            }
            for part in [name, desc] {
                note.extend(part);
                note.resize(note.len().next_multiple_of(4), 0);
            }
            note
        };
        let mut notes = note(b"GNU\0", 1, &[3, 0, 0, 0]);
        if let Some(id) = id {
            notes.extend(note(b"GNU\0", 3, id));
        }
        let note_at = 64 + 2 * 56;
        let mut file = vec![0; 64];
        file[..6].copy_from_slice(b"\x7fELF\x02\x01");
        file[32..40].copy_from_slice(&64u64.to_le_bytes());
        file[54..56].copy_from_slice(&56u16.to_le_bytes());
        file[56..58].copy_from_slice(&2u16.to_le_bytes());
        for (kind, at, size) in [(1u32, 0, 64), (4, note_at, notes.len())] {
            let mut header = vec![0; 56];
            header[..4].copy_from_slice(&kind.to_le_bytes());
            header[8..16].copy_from_slice(&(at as u64).to_le_bytes());
            header[32..40].copy_from_slice(&(size as u64).to_le_bytes());
            file.extend(header);
        }
        file.extend(notes);
        file.extend(std::iter::repeat_n(0xab, code));
        file
    }

    /// The linker's build id names the build: the same one in files that differ after the
    /// headers (a strip, a patch), another in files that don't.
    #[test]
    fn an_elf_is_known_by_its_build_id_not_its_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, bytes: Vec<u8>| {
            std::fs::write(dir.path().join(name), bytes).unwrap();
            exe_id(&dir.path().join(name)).unwrap()
        };
        let built = write("built", elf(Some(&[0x5a; 20]), 100));
        assert_eq!(built, "5a".repeat(20));
        assert_eq!(built, write("stripped", elf(Some(&[0x5a; 20]), 10)));
        let other = write("other", elf(Some(&[0x5b; 20]), 100));
        assert_ne!(built, other, "another build id is another build");
        let without = elf(None, 100);
        assert_ne!(write("none", without.clone()), write("none, other bytes", [without, vec![1]].concat()), "without one, by its bytes");
    }

    /// A reader that counts the bytes it hands out.
    struct Counting<R>(R, usize);

    impl<R: std::io::Read> std::io::Read for Counting<R> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let n = self.0.read(buf)?;
            self.1 += n;
            Ok(n)
        }
    }

    impl<R: std::io::Seek> std::io::Seek for Counting<R> {
        fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
            self.0.seek(to)
        }
    }

    /// The point of it (#746): a service of hundreds of MB is known from its headers.
    #[test]
    fn an_elf_build_id_is_read_from_the_headers_not_the_whole_file() {
        let file = elf(Some(&[9; 20]), 8 << 20);
        let len = file.len() as u64;
        let mut reader = Counting(std::io::Cursor::new(file), 0);
        assert_eq!(elf_build_id(&mut reader, len), Some(vec![9; 20]));
        assert!(reader.1 < 1024, "read {} bytes of {len}", reader.1);
    }

    #[test]
    fn a_damaged_elf_has_no_build_id_and_no_panic() {
        let whole = elf(Some(&[9; 20]), 0);
        for cut in 0..whole.len() {
            let part = &whole[..cut];
            let _ = elf_build_id(&mut std::io::Cursor::new(part), cut as u64);
        }
        for at in 0..whole.len() {
            let mut bent = whole.clone();
            bent[at] = 0xff;
            let _ = elf_build_id(&mut std::io::Cursor::new(&bent), bent.len() as u64);
        }
        assert_eq!(elf_build_id(&mut std::io::Cursor::new(b"not an elf at all".repeat(10)), 170), None);
    }

    /// What `scripts/package-mac.sh` does to the service: an ad hoc signature over the one the
    /// linker made. The build's id stays.
    #[cfg(target_os = "macos")]
    #[test]
    fn an_executable_signed_again_keeps_its_build_id() {
        let dir = tempfile::tempdir().unwrap();
        let exe = std::env::current_exe().unwrap();
        let copy = dir.path().join("signed");
        std::fs::copy(&exe, &copy).unwrap();
        let status =
            std::process::Command::new("codesign").args(["--force", "--sign", "-", "--identifier", "another"]).arg(&copy).status().unwrap();
        assert!(status.success());
        assert_ne!(std::fs::read(&exe).unwrap(), std::fs::read(&copy).unwrap(), "signed again, its bytes changed");
        assert_eq!(exe_id(&exe).unwrap(), exe_id(&copy).unwrap());
    }

    #[test]
    fn exe_id_follows_the_bytes_not_the_path() {
        let dir = std::env::temp_dir().join(format!("phantom-exe-id-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let write = |name: &str, bytes: &[u8]| {
            std::fs::write(dir.join(name), bytes).unwrap();
            exe_id(&dir.join(name)).unwrap()
        };
        assert_eq!(write("a", b"same"), write("b", b"same"));
        assert_ne!(write("a", b"same"), write("c", b"other"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    #[ignore = "timing of a release service, run by hand"]
    fn exe_id_of_the_release_service_is_quick() {
        let start = std::time::Instant::now();
        exe_id(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/release/phantom-service")).unwrap();
        println!("exe_id: {:?}", start.elapsed());
    }

    #[test]
    fn an_unavailable_destination_travels_as_its_case() {
        let status = Status::DestinationUnavailable { reason: Unavailable::DriveNotConnected { name: "MyDisk".into() } };
        let json = serde_json::to_string(&status).unwrap();
        assert_eq!(json, r#"{"destination_unavailable":{"reason":{"kind":"drive_not_connected","name":"MyDisk"}}}"#);
        assert_eq!(serde_json::from_str::<Status>(&json).unwrap(), status);
    }

    /// A Rename's name is one macOS can hold as a file's or a folder's, and isn't one of Phantom's
    /// own: each name refused says why, and one that isn't one never arrives.
    #[test]
    fn a_name_is_one_a_file_can_have() {
        let long = "é".repeat(128);
        for (name, problem) in [
            ("", NameProblem::Empty),
            ("   ", NameProblem::Empty),
            ("a/b", NameProblem::Slash),
            ("Album: Live", NameProblem::Colon),
            (".", NameProblem::Dots),
            ("..", NameProblem::Dots),
            ("a\0b", NameProblem::Nul),
            (long.as_str(), NameProblem::TooLong),
            (".phantom-moving-ab", NameProblem::Phantoms),
        ] {
            assert_eq!(FileName::new(name), Err(problem), "{name:?}");
            assert!(serde_json::from_value::<FileName>(serde_json::json!(name)).is_err(), "{name:?} doesn't arrive");
        }
        let longest = "a".repeat(FileName::MAX_BYTES);
        for name in ["Album (2024)", "...and more", ".hidden", " spaced ", longest.as_str(), "日本語.mkv"] {
            assert_eq!(FileName::new(name).map(String::from), Ok(name.to_owned()), "{name:?}");
        }
    }

    #[test]
    fn a_relative_path_does_not_deserialize() {
        assert_eq!(serde_json::from_str::<AbsolutePath>(r#""/Users/me""#).unwrap(), AbsolutePath::new("/Users/me").unwrap());
        assert!(serde_json::from_str::<AbsolutePath>(r#""Films""#).is_err());
    }

    #[test]
    fn a_refusal_travels_as_its_facts() {
        let refused = Response::Refused(Refusal::Torrent { id: 3, why: TorrentRefusal::NoFile { index: 5 } });
        let json = serde_json::to_string(&refused).unwrap();
        assert_eq!(json, r#"{"type":"refused","refusal":"torrent","id":3,"why":{"kind":"no_file","index":5}}"#);
        assert!(matches!(serde_json::from_str(&json).unwrap(), Response::Refused(Refusal::Torrent { id: 3, .. })));
    }

    #[test]
    fn an_error_travels_as_its_case_and_the_text_that_isnt_ours() {
        let failed =
            Response::Error { error: ServiceError::TorrentUrlStatus { url: "http://x/a.torrent".into(), status: 404, phrase: None } };
        let json = serde_json::to_string(&failed).unwrap();
        assert_eq!(json, r#"{"type":"error","error":{"kind":"torrent_url_status","url":"http://x/a.torrent","status":404,"phrase":null}}"#);
        assert!(matches!(
            serde_json::from_str(&json).unwrap(),
            Response::Error { error: ServiceError::TorrentUrlStatus { status: 404, .. } }
        ));
        // What an older service sent: not a case this protocol has, so a clean error, not a guess.
        assert!(serde_json::from_str::<Response>(r#"{"type":"error","message":"bad request: x"}"#).is_err());
    }
}

#[cfg(test)]
mod volume_tests {
    use proptest::prelude::*;

    use super::*;

    proptest! {
        /// Right at the edge: a disk is short, and a torrent too big, exactly when what's needed is
        /// more than is free, a byte either way.
        #[test]
        fn short_exactly_when_needs_exceed_free(needs in proptest::collection::vec(1..1000u64, 1..5), edge in -1i64..=1, pick in any::<prop::sample::Index>()) {
            let needs: Vec<Needs> = needs.iter().enumerate().map(|(id, &bytes)| Needs { id: id as TorrentId, bytes }).collect();
            let total: u64 = needs.iter().map(|n| n.bytes).sum();
            let volume = |free_bytes| Volume { mount: AbsolutePath::new("/").unwrap(), name: "Disk".into(), free_bytes, needs: needs.clone() };
            let disk = volume(Some(total.saturating_add_signed(edge)));
            prop_assert_eq!(disk.short(), edge < 0);
            let one = needs[pick.index(needs.len())];
            let alone = volume(Some(one.bytes.saturating_add_signed(edge)));
            prop_assert_eq!(alone.too_big(one.id), (edge < 0).then_some(one.bytes));
            // Free space unknown: no warning, whatever's needed.
            prop_assert!(!volume(None).short() && volume(None).too_big(one.id).is_none());
        }
    }
}

#[cfg(test)]
mod speed_limit_tests {
    use proptest::prelude::*;

    use super::*;

    proptest! {
        /// A number is a limit exactly from MIN to MAX, and goes over the wire as it is; any other
        /// is refused, why, and doesn't decode.
        #[test]
        fn a_limit_is_a_number_from_min_to_max(bytes in prop_oneof![0..SpeedLimit::MIN, SpeedLimit::MIN..=SpeedLimit::MAX, SpeedLimit::MAX + 1..=u64::MAX]) {
            let expected = match bytes {
                ..SpeedLimit::MIN => Err(LimitProblem::TooLow),
                SpeedLimit::MIN..=SpeedLimit::MAX => Ok(bytes),
                _ => Err(LimitProblem::TooHigh),
            };
            prop_assert_eq!(SpeedLimit::new(bytes).map(u64::from), expected);
            let decoded = serde_json::from_value::<SpeedLimit>(bytes.into());
            prop_assert_eq!(decoded.ok().map(u64::from), expected.ok());
        }
    }
}
