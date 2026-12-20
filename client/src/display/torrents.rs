//! Torrents: statuses, priorities, why a destination is unavailable, the service's refusals and errors, and what an add or a command did.

use super::*;

/// What a torrent is doing, as a list shows it: "Fetching info".
pub fn status(status: &Status) -> &'static str {
    match status {
        Status::FetchingInfo => "Fetching info",
        Status::Checking => "Checking",
        Status::Unchecked => "Unchecked",
        Status::Downloading => "Downloading",
        Status::Seeding => "Seeding",
        Status::Paused => "Paused",
        Status::Done { .. } => "Done",
        Status::MissingFiles => "Missing files",
        Status::FilesDontMatch => "Files don't match",
        Status::DestinationUnavailable { .. } => "Destination unavailable",
        Status::WaitingForDrive => "Waiting for drive",
        Status::Moving { .. } => "Moving",
        Status::WaitingToMove { .. } => "Waiting to move",
        Status::Error { .. } => "Error",
    }
}

/// The status the app shows while an undo has been putting a torrent's files back for a moment
/// (#468): no status of the service's, the app times it.
pub fn restoring() -> &'static str {
    "Restoring"
}

/// How far a move is, beside its status, while it copies: "1.2 GiB of 3.0 GiB". None while
/// nothing is copied (a rename on the same drive, a move ending or going back).
pub fn move_progress(status: &Status) -> Option<String> {
    match status {
        Status::Moving { done, total, .. } if *total > 0 => Some(format!("{} of {}", bytes(*done), bytes(*total))),
        _ => None,
    }
}

/// A name that differs from the torrent's only in case, on a drive that doesn't tell cases apart.
pub(super) fn only_normalization() -> &'static str {
    "Only the Unicode form of its letters differs, and this drive doesn't tell them apart"
}

pub(super) fn only_case() -> &'static str {
    "Only the case differs, and this drive doesn't tell cases apart"
}

/// Why a name typed for a Rename isn't one a file can have (#331): "A name can't contain “/”".
pub fn name_problem(problem: proto::NameProblem) -> String {
    use proto::NameProblem as P;
    match problem {
        P::Empty => "A name can't be empty".into(),
        P::Slash => "A name can't contain “/”".into(),
        P::Colon => "A name can't contain “:”".into(),
        P::Dots => "A name can't be “.” or “..”".into(),
        P::TooLong => "This name is too long".into(),
        P::Nul => "A name can't contain a NUL character".into(),
        P::Phantoms => "“.phantom” and names starting with “.phantom-” are Phantom's own".into(),
    }
}

pub fn priority(priority: Priority) -> &'static str {
    match priority {
        Priority::High => "High",
        Priority::Normal => "Normal",
        Priority::Low => "Low",
        Priority::Off => "Off",
    }
}

/// What an add did, as the bar's line: "Added the torrent", or "Already in the list". The
/// torrent's name ([`Added::name`]) is the list's.
pub fn added_line(added: &Added) -> &'static str {
    match added.already_existed {
        false => "Added the torrent",
        true => already_in_list(),
    }
}

/// What an add did, as the CLI prints it: "Added Big Buck Bunny", or "Big Buck Bunny is already in
/// the list". The status bar's line is [`added_line`].
pub fn added(added: &Added) -> String {
    match (&added.name, added.already_existed) {
        (Some(name), false) => format!("Added {name}"),
        (Some(name), true) => format!("{name} is already in the list"),
        (None, false) => "Added the torrent".into(),
        (None, true) => "The torrent is already in the list".into(),
    }
}

/// Why the link field's text can't be added.
pub fn link_problem(problem: LinkProblem) -> &'static str {
    match problem {
        LinkProblem::NotALink => "Not a magnet link, a .torrent URL or an info hash",
        LinkProblem::NoInfoHash => "The magnet link has no complete info hash",
    }
}

/// Why the CLI's `add` of `source` stops before the service: it's no file, nor a link Add accepts.
/// Lowercase, as an error's tail.
pub fn not_added(source: &str, problem: LinkProblem) -> String {
    match problem {
        LinkProblem::NotALink => format!("{source} is no file, magnet link, .torrent URL or info hash"),
        LinkProblem::NoInfoHash => format!("{source}: the magnet link has no complete info hash"),
    }
}

/// Why an add failed, as a sentence: "No peers have this torrent".
pub fn add_failure(failure: &Failure, show: Show) -> String {
    sentence(&failure_words(failure, show))
}

/// A failure in words, its paths as `show` writes them; what the error says itself (`{:#}`) otherwise.
fn failure_words(failure: &Failure, show: Show) -> String {
    match failure {
        Failure::Refused(refused) => refusal(refused, show),
        Failure::Lost(why) => lost(why, show),
        Failure::Stuck { refused } => stuck(refused.as_ref(), show),
        other => format!("{other:#}"),
    }
}

/// The title of the note about a batch of adds, `failed` of `total` not added: "Couldn't add 2
/// of 5", or "Couldn't add the torrent" when it was one alone.
pub fn adds_failed(failed: usize, total: usize) -> String {
    match total {
        1 => "Couldn't add the torrent".into(),
        _ => format!("Couldn't add {failed} of {total}"),
    }
}

/// Why a destination can't be reached, as a sentence: "Drive MyDisk isn't connected".
pub fn unavailable(reason: &Unavailable, show: Show) -> String {
    match reason {
        Unavailable::DriveNotConnected { name } => format!("Drive {name} isn't connected"),
        Unavailable::FolderMissing { path } => format!("Folder {} doesn't exist", show(path)),
        Unavailable::NoPermission { path } => format!("No permission to open folder {}", show(path)),
        Unavailable::NotAFolder { path } => format!("{} isn't a folder", show(path)),
        Unavailable::CantOpen { path } => format!("Can't open folder {}", show(path)),
        Unavailable::WaitingForDrive => "Its drive hasn't answered yet".into(),
    }
}

/// [`unavailable`] for a list: the path of the folder on a line of its own.
pub(crate) fn unavailable_reason(reason: &Unavailable) -> Reason {
    match reason {
        Unavailable::DriveNotConnected { name } => Reason::new(format!("Drive {name} isn't connected")),
        Unavailable::FolderMissing { path } => Reason::at("Folder doesn't exist", path),
        Unavailable::NoPermission { path } => Reason::at("No permission to open the folder", path),
        Unavailable::NotAFolder { path } => Reason::at("Not a folder", path),
        Unavailable::CantOpen { path } => Reason::at("Can't open the folder", path),
        Unavailable::WaitingForDrive => Reason::new("Its drive hasn't answered yet"),
    }
}

/// Why the status needs the user, when it says: "Drive MyDisk isn't connected", or the error.
pub fn status_reason(name: &str, status: &Status, show: Show) -> Option<String> {
    match status {
        Status::DestinationUnavailable { reason } => Some(unavailable(reason, show)),
        Status::WaitingForDrive => Some(unavailable(&Unavailable::WaitingForDrive, show)),
        Status::Error { failure } => Some(torrent_failure(name, failure, show)),
        Status::Done { reached: Some(reached) } => Some(stopped_seeding(reached)),
        _ => None,
    }
}

/// What went wrong with a torrent, as a sentence: Phantom's part worded here, librqbit's text as
/// it says it.
pub(crate) fn torrent_failure(name: &str, failure: &TorrentFailure, show: Show) -> String {
    match failure {
        TorrentFailure::FetchFailed { detail } => format!("Couldn't fetch its info: {detail}"),
        TorrentFailure::AddAgainFailed { detail } => format!("Couldn't check it: {detail}"),
        TorrentFailure::Librqbit { detail } => sentence(detail),
        TorrentFailure::DiskFull => "The disk is full: free some space, then Resume".into(),
        TorrentFailure::NotTrashed { kept } => sentence(&not_trashed(name, kept, show)),
    }
}

/// Why a request failed, as the service says it: Phantom's part worded here, the text of
/// librqbit, the network or the OS as it is.
pub fn service_error(error: &ServiceError) -> String {
    match error {
        ServiceError::BadRequest { detail } => format!("bad request: {detail}"),
        ServiceError::NotHttpUrl { url } => format!("{url} isn't an http(s) URL"),
        ServiceError::TorrentUrlStatus { url, status, phrase } => {
            let answer = match phrase {
                Some(phrase) => format!("{status} {phrase}"),
                None => status.to_string(),
            };
            format!("downloading the .torrent: {url} answered {answer}")
        }
        ServiceError::TorrentDownload { detail } => format!("can't download the .torrent: {detail}"),
        ServiceError::InvalidMagnet => "not a valid magnet link".into(),
        ServiceError::NoV1InfoHash => "the magnet link has no BitTorrent v1 info hash".into(),
        ServiceError::InvalidTorrentFile { detail } => format!("not a valid .torrent file: {detail}"),
        ServiceError::TorrentV2Only => "BitTorrent v2 only torrents are not supported yet.".into(),
        ServiceError::AddAgainFailed { id, detail } => format!("torrent {id} failed to add it again: {detail}"),
        ServiceError::NotRestarted { detail } => format!("the torrents didn't start again with the new settings: {detail}"),
        ServiceError::Internal { detail } => detail.clone(),
    }
}

/// Why a disabled button is off, from the selected torrents' answers for its action (#89), as the
/// note under it says: just the reason, naming no torrent and counting none. `None` while the
/// action does something to one of them. With several reasons, the most common one; a tie goes to
/// a refusal, which the user can act on, then to the reason that sorts first.
pub fn why_off(selected: &[&Answer]) -> Option<String> {
    if selected.is_empty() {
        return Some("No torrent selected".into());
    }
    // (reason, whether it's a refusal, how many torrents have it)
    let mut reasons: Vec<(String, bool, usize)> = Vec::new();
    for answer in selected {
        let (reason, refused) = match answer {
            Answer::Does => return None,
            Answer::DoesNothing { why } => (does_nothing(*why), false),
            Answer::Refused { why } => (torrent_reason(why), true),
        };
        match reasons.iter_mut().find(|(r, _, _)| *r == reason) {
            Some((_, _, n)) => *n += 1,
            None => reasons.push((reason, refused, 1)),
        }
    }
    reasons.into_iter().max_by(|a, b| (a.2, a.1).cmp(&(b.2, b.1)).then_with(|| b.0.cmp(&a.0))).map(|(reason, _, _)| reason)
}

/// Why an action does nothing: "Already paused".
pub(super) fn does_nothing(why: AnswerWhy) -> String {
    match why {
        AnswerWhy::AlreadyStopped => "Already paused",
        AnswerWhy::AlreadyRunning => "Already running",
        AnswerWhy::AlreadyChecking => "Already being checked",
        AnswerWhy::NoFilesYet => "No files yet",
        AnswerWhy::FilesMissing => "Its files are missing from disk",
    }
    .into()
}

/// Why a torrent of a list refused, as its line under its name says it: "It's in that folder
/// already"; a path it names on a line of its own.
pub fn refused_why(why: &TorrentRefusal, show: Show) -> Reason {
    match why {
        TorrentRefusal::Clash { files } => {
            Reason::new("Already in the new destination:").still("", Found::paths(files).iter().map(|f| f.display().to_string()).collect())
        }
        TorrentRefusal::ClashChanged { path } => Reason::at("Its new folder changed while it waited", path),
        TorrentRefusal::AnothersFiles { path } => Reason::at("Another torrent has its files at", path),
        TorrentRefusal::Unchecked => Reason::new(unchecked()),
        TorrentRefusal::AsksFirst { .. } => Reason::new(replace_question()),
        TorrentRefusal::Checking => Reason::new(checking()),
        TorrentRefusal::NameOfAnother { path, other } => Reason::at(format!("{other} keeps its files at"), path),
        TorrentRefusal::UsedBy { other, path } => Reason::at(format!("Used by {}", other.name), path),
        TorrentRefusal::NotMoved { why, .. } | TorrentRefusal::NotRenamed { why, .. } => not_moved_reason(why),
        TorrentRefusal::DestinationUnavailable { reason, .. } => unavailable_reason(reason),
        TorrentRefusal::NotTrashed { kept, .. } if no_trash(kept) => Reason::new("The drive has no Trash"),
        TorrentRefusal::NotTrashed { kept, .. } => kept_reason("Phantom stopped before moving everything to the Trash", "Still at:", kept),
        TorrentRefusal::FilesNotTrashed { kept, .. } if no_trash(kept) => Reason::new("The drive has no Trash to move its files to"),
        TorrentRefusal::FilesNotTrashed { kept, .. } => {
            kept_reason("Phantom stopped before moving every file to the Trash", "Still at (set to Off):", kept)
        }
        other => Reason::new(torrent_reason(other, show)),
    }
}

/// What a Delete or Move to Trash left: the system's words if it gave any, else `stopped`; each
/// path left where it was on a line of its own, under `label`.
pub(super) fn kept_reason(stopped: &str, label: &str, kept: &[Kept]) -> Reason {
    let detail = kept.iter().find_map(|k| match &k.why {
        KeptWhy::Failed { detail } => Some(sentence(without_os_code(detail))),
        KeptWhy::NoTrash | KeptWhy::Interrupted => None,
    });
    let text = detail.unwrap_or_else(|| stopped.to_owned());
    Reason::new(text).still(label, kept.iter().map(|k| k.path.display().to_string()).collect())
}

/// Why a torrent refuses, alone, as a sentence naming no torrent: "Drive MyDisk isn't connected".
pub(super) fn torrent_reason(why: &TorrentRefusal, show: Show) -> String {
    match why {
        TorrentRefusal::NotInList => "Not in the list".into(),
        TorrentRefusal::NoInfoYet => "No info yet".into(),
        TorrentRefusal::NotChecking => "Not being checked".into(),
        TorrentRefusal::NothingToReplace => "Its files match".into(),
        TorrentRefusal::AsksFirst { .. } => replace_question().into(),
        TorrentRefusal::UsedBy { other, path } => format!("Used by {}: {}", other.name, show(path)),
        TorrentRefusal::FetchFailed => "No info: fetching it failed".into(),
        TorrentRefusal::Deleting => "Being deleted".into(),
        TorrentRefusal::PartlyDeleted => "Partly in the Trash: delete it again, or remove it".into(),
        TorrentRefusal::NoFile { index } => format!("No file {index}"),
        TorrentRefusal::NotTrashed { kept, .. } if no_trash(kept) => "The drive has no Trash".into(),
        TorrentRefusal::NotTrashed { name, kept } => sentence(&not_trashed(name, kept, show)),
        TorrentRefusal::FilesNotTrashed { kept, .. } if no_trash(kept) => "The drive has no Trash to move its files to".into(),
        TorrentRefusal::FilesNotTrashed { name, kept } => sentence(&files_not_trashed(name, kept, show)),
        TorrentRefusal::DestinationUnavailable { reason, .. } => unavailable(reason, show),
        TorrentRefusal::Moving => "Being moved".into(),
        TorrentRefusal::WaitingToMove => "Waiting to move".into(),
        TorrentRefusal::NotWaitingToMove => "Not waiting to move".into(),
        TorrentRefusal::BeingPutBack => "Coming back from an Undo".into(),
        TorrentRefusal::Clash { files } => format!("Already in the new destination: {}", paths(&Found::paths(files), show)),
        TorrentRefusal::ClashChanged { path } => format!("Its new folder changed while it waited: {}", show(path)),
        TorrentRefusal::AnothersFiles { path } => format!("Another torrent has its files there: {}", show(path)),
        TorrentRefusal::IntoItself => "That folder is inside its own".into(),
        TorrentRefusal::AlreadyThere => "It's in that folder already".into(),
        TorrentRefusal::NotMoved { why, .. } => format!("Not moved: {}", lower(&not_moved(why, show))),
        TorrentRefusal::NotPlaced { why, .. } => not_placed(why, show),
        TorrentRefusal::Unchecked => unchecked().into(),
        TorrentRefusal::Checking => checking().into(),
        TorrentRefusal::NameOfAnother { path, other } => format!("{other} keeps its files at {}", show(path)),
        TorrentRefusal::OnlyCase => only_case().into(),
        TorrentRefusal::OnlyNormalization => only_normalization().into(),
        TorrentRefusal::NotRenamed { why, .. } => format!("Not renamed: {}", lower(&not_moved(why, show))),
    }
}

/// What Resume asks at Files don't match (rule 4), by the dialog and by the refusal alike.
pub fn replace_question() -> &'static str {
    "Replace your files with the torrent's? Yours go to the Trash."
}

/// The buttons of that question, Cancel (the default) then Replace.
pub fn replace_choices() -> [&'static str; 2] {
    ["Cancel", "Replace"]
}

/// A Move or a Rename refused while it's Unchecked (rule 5).
pub(super) fn unchecked() -> &'static str {
    "Its files haven't been checked: Check first"
}

/// A Move or a Rename refused while a check from Unchecked runs (rule 5, #843): the person's first
/// Check or Phantom's own, after an undo.
pub(super) fn checking() -> &'static str {
    "Its files are being checked: Try again once it's done"
}

/// Why a torrent is Done: "Stopped seeding at ratio 2.0", "Stopped seeding after 24 h".
pub(crate) fn stopped_seeding(reached: &Reached) -> String {
    match reached {
        Reached::Ratio(ratio) => format!("Stopped seeding at ratio {}", self::ratio(*ratio)),
        Reached::Time(time) => format!("Stopped seeding after {}", seed_time(*time)),
    }
}

pub(crate) fn refusal(refusal: &Refusal, show: Show) -> String {
    match refusal {
        // Each client adds its own fix: the CLI names its options, the app asks.
        Refusal::NoDestination => "no destination".into(),
        Refusal::Destination { reason } => {
            format!("can't add the torrent: its destination is unavailable. {}", unavailable(reason, show))
        }
        Refusal::DefaultDestination { reason } => {
            format!("can't use it as the default destination. {}", unavailable(reason, show))
        }
        Refusal::Torrent { id, why } => torrent(&format!("torrent {id}"), why, show),
        Refusal::Stopping => "the service is stopping".into(),
        Refusal::StopSeeding { at, problem } => {
            let problem = match at {
                SeedingLimit::Ratio => ValueProblem::Ratio(*problem),
                SeedingLimit::Time => ValueProblem::Time(*problem),
            };
            format!("can't stop seeding there: {}", value_problem(problem).to_lowercase())
        }
        Refusal::SpeedLimit { direction, problem } => {
            let limit = value_problem(ValueProblem::Limit(*problem)).to_lowercase();
            format!("can't use it as the {} limit: {limit}", direction_word(*direction))
        }
        Refusal::NothingToUndo => "nothing to undo".into(),
        Refusal::Undone => "undone before it finished".into(),
        Refusal::Undo { undo, why } => {
            let said =
                format!("can't undo {} of {}: {}", undo_action(undo.action), undo_names(undo), cant_undo_why(why, &undo.torrents, show));
            match why {
                CantUndo::AnotherHasFiles { magnet: Some(link), .. } => format!("{said}. Its magnet link: {link}"),
                _ => said,
            }
        }
    }
}

/// The title of the entry about a command sent to `total` torrents, `failed` of which it didn't do:
/// "Couldn't delete 2 of 5", or "Couldn't delete the torrent" when it was sent to one. A command that
/// takes its torrents as an object counts them instead, as "of 2 of 5" doesn't read: "Couldn't move
/// the files of 2 torrents to the Trash" (the list under it names them).
pub fn commands_failed(action: Action, failed: usize, total: usize) -> String {
    let verb = command_verb(action);
    let of = verb.ends_with(" of");
    match (total, of) {
        (1, _) if matches!(action, Action::TrashFiles) => "Couldn't move the torrent's files to the Trash".to_owned(),
        (1, _) => format!("Couldn't {verb} the torrent"),
        (_, true) if matches!(action, Action::TrashFiles) => match failed {
            1 => "Couldn't move the files of a torrent to the Trash".to_owned(),
            n => format!("Couldn't move the files of {n} torrents to the Trash"),
        },
        (_, true) => match failed {
            1 => format!("Couldn't {verb} a torrent"),
            n => format!("Couldn't {verb} {n} torrents"),
        },
        _ => format!("Couldn't {verb} {failed} of {total}"),
    }
}

/// "Couldn't move “Sintel (4K)”": a command that failed for one torrent, Phantom's words and its name.
/// The bar cuts a long name in the middle, the popover shows it whole.
pub fn command_failed_of(action: Action, name: &str) -> String {
    format!("Couldn't {} “{name}”", command_verb(action))
}

fn command_verb(action: Action) -> &'static str {
    match action {
        Action::Pause => "pause",
        Action::Resume => "resume",
        Action::Check => "check",
        Action::CancelCheck => "cancel the check of",
        Action::SetPriority => "change the priority of",
        Action::TrashFiles => "move files to the Trash of",
        Action::Remove => "remove",
        Action::Delete => "delete",
        Action::Move => "move",
        Action::Rename => "rename",
        Action::PlaceFiles => "move files of",
        Action::CancelMove => "cancel the move of",
        Action::Replace => "replace the files of",
        Action::Open => "open",
        Action::Reveal => "show",
    }
}

/// A failed command for one torrent called `name`, as an entry of an error notice's list: the name,
/// and why under it, a path on a line of its own. A file used by another torrent of the same name
/// says "Used by another torrent with the same name", not that name again.
pub fn command_failure(name: &str, failure: &Failure, show: Show) -> (String, Reason) {
    match failure {
        // Two torrents of one name would read as the torrent itself: say it's another.
        Failure::Refused(Refusal::Torrent { why: TorrentRefusal::UsedBy { other, path }, .. }) if other.name == name => {
            (name.to_owned(), Reason::at("Used by another torrent with the same name", path))
        }
        Failure::Refused(Refusal::Torrent { why, .. }) => (name.to_owned(), refused_why(why)),
        other => (name.to_owned(), Reason::new(sentence(&failure_words(other, show)))),
    }
}

/// Whether every item Delete kept stayed for want of a Trash on its drive.
pub fn no_trash(kept: &[Kept]) -> bool {
    kept.iter().all(|k| k.why == KeptWhy::NoTrash)
}

/// What Delete of the torrent called `name` left where it was, and why. Where the drive has no
/// Trash it's a sentence, "Couldn't delete Album: the drive has no Trash"; otherwise lowercase,
/// as a refusal's tail. Nothing is ever erased instead.
pub(crate) fn not_trashed(name: &str, kept: &[Kept], show: Show) -> String {
    let paths: Vec<String> = kept.iter().map(|k| show(&k.path)).collect();
    let paths = paths.join(", ");
    let what = if kept.len() == 1 { "it is" } else { "they are" };
    match kept.iter().find_map(|k| match &k.why {
        KeptWhy::Failed { detail } => Some(detail),
        KeptWhy::NoTrash | KeptWhy::Interrupted => None,
    }) {
        _ if no_trash(kept) => format!("Couldn't delete {name}: the drive has no Trash"),
        Some(detail) => format!("couldn't move everything to the Trash: {detail} ({what} still there: {paths})"),
        None => format!("Phantom stopped before moving everything to the Trash ({what} still there: {paths})"),
    }
}

/// What Move to Trash of files of the torrent called `name` left where it was, and why: as
/// [`not_trashed`], for files. They're Off all the same.
pub(crate) fn files_not_trashed(name: &str, kept: &[Kept], show: Show) -> String {
    let paths: Vec<String> = kept.iter().map(|k| show(&k.path)).collect();
    let paths = paths.join(", ");
    let what = if kept.len() == 1 { "it is" } else { "they are" };
    match kept.iter().find_map(|k| match &k.why {
        KeptWhy::Failed { detail } => Some(detail),
        KeptWhy::NoTrash | KeptWhy::Interrupted => None,
    }) {
        _ if no_trash(kept) => format!("Couldn't move files of {name} to the Trash: the drive has no Trash"),
        Some(detail) => format!("couldn't move every file to the Trash: {detail} ({what} still there, set to Off: {paths})"),
        None => format!("Phantom stopped before moving every file to the Trash ({what} still there, set to Off: {paths})"),
    }
}

/// Why files weren't placed in their torrent's folder (#358), as a sentence naming no torrent.
fn not_placed(why: &NotPlaced, show: Show) -> String {
    match why {
        NotPlaced::OneFile => "A torrent of one file has no folder: rename the torrent instead".into(),
        NotPlaced::SamePath { path } => format!("Another of its files is at {}", show(Path::new(path))),
        NotPlaced::OnTheWay { path } => format!("Another of its files is in the way at {}", show(Path::new(path))),
        NotPlaced::Failed { why } => format!("Not moved: {}", lower(&not_moved(why, show))),
    }
}

/// Why the torrent called `name` (or "torrent 3") refuses, lowercase where the name is: the CLI
/// names it, since nothing is selected there.
pub(super) fn torrent(name: &str, why: &TorrentRefusal, show: Show) -> String {
    match why {
        TorrentRefusal::NotInList => format!("{name} isn't in the list"),
        TorrentRefusal::NoInfoYet => format!("{name} has no info yet"),
        TorrentRefusal::NotChecking => format!("{name} isn't being checked"),
        TorrentRefusal::NothingToReplace => format!("{name}'s files match: nothing is to replace"),
        TorrentRefusal::AsksFirst { .. } => format!("{name}'s files don't match. {}", replace_question()),
        TorrentRefusal::UsedBy { other, path } => {
            format!("{name} can't replace {}: {} uses it", show(path), other.name)
        }
        TorrentRefusal::FetchFailed => format!("{name} has no info: fetching it failed"),
        TorrentRefusal::Deleting => format!("{name} is being deleted"),
        TorrentRefusal::PartlyDeleted => format!("{name} is partly in the Trash: delete it again, or remove it"),
        TorrentRefusal::NoFile { index } => format!("{name} has no file {index}"),
        // Names the torrent itself.
        TorrentRefusal::NotTrashed { name, kept } if no_trash(kept) => not_trashed(name, kept, show),
        TorrentRefusal::NotTrashed { name: torrent, kept } => format!("{name}: {}", not_trashed(torrent, kept, show)),
        TorrentRefusal::FilesNotTrashed { name, kept } if no_trash(kept) => files_not_trashed(name, kept, show),
        TorrentRefusal::FilesNotTrashed { name: torrent, kept } => format!("{name}: {}", files_not_trashed(torrent, kept, show)),
        TorrentRefusal::Moving => format!("{name} is being moved"),
        TorrentRefusal::WaitingToMove => format!("{name} is waiting to move"),
        TorrentRefusal::NotWaitingToMove => format!("{name} isn't waiting to move"),
        TorrentRefusal::BeingPutBack => format!("{name} is coming back from an Undo"),
        TorrentRefusal::Clash { files } => format!("{name}: already in the new destination: {}", paths(&Found::paths(files), show)),
        TorrentRefusal::ClashChanged { path } => format!("{name}: its new folder changed while it waited: {}", show(path)),
        TorrentRefusal::AnothersFiles { path } => format!("{name}: another torrent has its files there: {}", show(path)),
        TorrentRefusal::IntoItself => format!("{name} can't move into a folder inside its own"),
        TorrentRefusal::AlreadyThere => format!("{name} is in that folder already"),
        TorrentRefusal::NotMoved { name: torrent, why } => format!("Couldn't move {torrent}: {}", lower(&not_moved(why, show))),
        TorrentRefusal::Unchecked => format!("{name}'s files haven't been checked: Check first"),
        TorrentRefusal::Checking => format!("{name}'s files are being checked: Try again once it's done"),
        TorrentRefusal::NameOfAnother { path, other } => {
            format!("{name} can't take that name: {other} keeps its files at {}", show(path))
        }
        TorrentRefusal::OnlyCase => format!("{name} can't take that name: {}", lower(only_case())),
        TorrentRefusal::OnlyNormalization => format!("{name} can't take that name: {}", lower(only_normalization())),
        TorrentRefusal::NotRenamed { name: torrent, why } => format!("Couldn't rename {torrent}: {}", lower(&not_moved(why, show))),
        TorrentRefusal::NotPlaced { files, why } if files.len() == 1 => {
            format!("Couldn't move {} in {name}: {}", files[0], lower(&not_placed(why, show)))
        }
        TorrentRefusal::NotPlaced { files, why } => {
            format!("Couldn't move {} files in {name}: {}", files.len(), lower(&not_placed(why, show)))
        }
        TorrentRefusal::DestinationUnavailable { action, reason } => {
            let what = match action {
                Action::Pause => "pause",
                Action::Resume => "start",
                Action::Check => "be checked",
                Action::CancelCheck => "have its check cancelled",
                Action::SetPriority => "change its priorities",
                Action::TrashFiles => "have its files moved to the Trash",
                Action::Remove => "be removed",
                Action::Delete => "move its files to the Trash",
                Action::Move => "be moved",
                Action::Rename => "be renamed",
                Action::PlaceFiles => "have its files moved",
                Action::CancelMove => "have its move cancelled",
                Action::Replace => "replace its files",
                Action::Open => "be opened",
                Action::Reveal if cfg!(target_os = "macos") => "be shown in Finder",
                Action::Reveal => "be shown in Files",
            };
            format!("{name} can't {what}: its destination is unavailable. {}", unavailable(reason, show))
        }
    }
}

/// What the bar says when a torrent's files were saved under names their drive has room for (#1157); the list
/// has which ([`saved_as_listing`]).
pub fn saved_as(saved: &proto::SavedAs) -> String {
    match (saved.files.len(), saved.too_big.len()) {
        (0, 1) => "1 file is too big for this drive".into(),
        (0, n) => format!("{n} files are too big for this drive"),
        (1, _) => "1 file saved under another name".into(),
        (n, _) => format!("{n} files saved under other names"),
    }
}

/// What the list behind [`saved_as`] says: whose files, why, and each one's path before and after.
pub fn saved_as_listing(saved: &proto::SavedAs) -> Listing {
    let why = match saved.files.len() {
        1 => "This drive can't hold the name it has.",
        _ => "This drive can't hold the names they have.",
    };
    let each = saved.files.iter().map(|(was, now)| Line::Name(changed(&was.display().to_string(), &now.display().to_string())));
    let mut groups = vec![vec![Line::Name(saved.torrent.clone())]];
    if !saved.files.is_empty() {
        groups[0].push(Line::Muted(why.into()));
        groups.push(each.collect());
    }
    if !saved.too_big.is_empty() {
        let big = std::iter::once(Line::Muted("Too big for this drive, so not downloaded there:".into()));
        groups.push(big.chain(saved.too_big.iter().map(|path| Line::Name(path.display().to_string()))).collect());
    }
    Listing { groups }
}
