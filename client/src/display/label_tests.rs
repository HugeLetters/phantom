use proptest::prelude::*;

use super::*;

const KEYS: [&str; 11] = [
    "listen_port",
    "upnp",
    "default_destination",
    "start_new_torrents",
    "keep_awake",
    "download_limit",
    "upload_limit",
    "seed_ratio",
    "seed_time",
    "app_icon",
    "look_preset",
];

proptest! {
    #[test]
    fn a_known_key_has_a_label_and_any_other_comes_back_unchanged(key in "[a-z_]{1,16}") {
        if KEYS.contains(&key.as_str()) {
            prop_assert_ne!(setting_label(&key), key.as_str());
        } else {
            prop_assert_eq!(setting_label(&key), key.as_str());
        }
    }

    #[test]
    fn the_notice_counts_and_labels_every_name_reported(keys in proptest::collection::vec(proptest::sample::select(KEYS.to_vec()), 0..=4)) {
        let names: Vec<String> = keys.iter().map(|k| k.to_string()).collect();
        match settings_reset(&names) {
            None => prop_assert!(names.is_empty()),
            Some(notice) => {
                prop_assert!(notice.starts_with(&names.len().to_string()));
                for name in &names {
                    prop_assert!(notice.contains(setting_label(name)));
                    prop_assert!(!notice.contains(name.as_str()) || setting_label(name).contains(name.as_str()));
                }
            }
        }
    }
}

#[test]
fn what_delete_left_says_why_and_where() {
    let at = |p: &str| proto::platform::test_path(p);
    let no_trash = [Kept { path: at("/Volumes/USB/pack"), why: KeptWhy::NoTrash }];
    assert_eq!(not_trashed("Album", &no_trash), concat!("Couldn't delete Album: the drive has no ", crate::trash!()));
    let locked = [
        Kept { path: at("/d/pack/a"), why: KeptWhy::Failed { detail: "it's locked".into() } },
        Kept { path: at("/d/pack/b"), why: KeptWhy::NoTrash },
    ];
    assert_eq!(
        not_trashed("Pack", &locked),
        format!(
            concat!("couldn't move everything to the ", crate::trash!(), ": it's locked (they are still there: {}, {})"),
            at("/d/pack/a").display(),
            at("/d/pack/b").display()
        )
        .as_str()
    );
    let why = TorrentRefusal::NotTrashed { name: "Album".into(), kept: no_trash.to_vec() };
    let refused = Refusal::Torrent { id: 3, why };
    assert_eq!(refusal(&refused), concat!("Couldn't delete Album: the drive has no ", crate::trash!()));
    let failure = crate::Failure::Refused(refused);
    assert_eq!(
        command_failure("Album", &failure),
        ("Album".to_owned(), Reason::new(concat!("The drive has no ", crate::trash!()))),
        "the name, then why"
    );
    let waiting = Status::Error { failure: TorrentFailure::NotTrashed { kept: no_trash.to_vec() } };
    assert_eq!(
        status_reason("Album", &waiting).as_ref().map(Sentence::as_str),
        Some(concat!("Couldn't delete Album: the drive has no ", crate::trash!()))
    );
    let two = Refusal::Torrent { id: 4, why: TorrentRefusal::NotTrashed { name: "Film".into(), kept: no_trash.to_vec() } };
    assert_eq!(refusal(&two), concat!("Couldn't delete Film: the drive has no ", crate::trash!()));
}

#[test]
fn a_button_off_says_just_the_reason() {
    use proto::{Answer, Why};
    let paused = Answer::DoesNothing { why: Why::AlreadyStopped };
    let running = Answer::DoesNothing { why: Why::AlreadyRunning };
    let away = |name: &str| Answer::Refused {
        why: TorrentRefusal::DestinationUnavailable {
            action: Action::Resume,
            reason: Unavailable::DriveNotConnected { name: name.into() },
        },
    };
    let (disk, usb) = (away("MyDisk"), away("USB"));
    assert_eq!(why_off(&[]).as_ref().map(Sentence::as_str), Some("No torrent selected"));
    assert_eq!(why_off(&[&paused]).as_ref().map(Sentence::as_str), Some("Already paused"));
    assert_eq!(why_off(&[&running, &running]).as_ref().map(Sentence::as_str), Some("Already running"));
    assert_eq!(why_off(&[&disk]).as_ref().map(Sentence::as_str), Some("Drive MyDisk isn't connected"));
    assert_eq!(why_off(&[&disk, &disk]).as_ref().map(Sentence::as_str), Some("Drive MyDisk isn't connected"));
    assert_eq!(why_off(&[&paused, &disk, &disk]).as_ref().map(Sentence::as_str), Some("Drive MyDisk isn't connected"), "the most common");
    assert_eq!(why_off(&[&disk, &paused, &paused]).as_ref().map(Sentence::as_str), Some("Already paused"), "the most common");
    assert_eq!(why_off(&[&paused, &disk]).as_ref().map(Sentence::as_str), Some("Drive MyDisk isn't connected"), "a tie: the refusal");
    assert_eq!(why_off(&[&disk, &paused]).as_ref().map(Sentence::as_str), Some("Drive MyDisk isn't connected"), "in either order");
    assert_eq!(
        why_off(&[&usb, &disk]).as_ref().map(Sentence::as_str),
        Some("Drive MyDisk isn't connected"),
        "equal refusals: the one that sorts first"
    );
    assert_eq!(why_off(&[&disk, &usb]).as_ref().map(Sentence::as_str), Some("Drive MyDisk isn't connected"));
    assert_eq!(why_off(&[&paused, &Answer::Does]), None, "on: it does something to one of them");
}

#[test]
fn the_cli_names_the_torrent_a_refusal_is_about() {
    let away =
        TorrentRefusal::DestinationUnavailable { action: Action::Resume, reason: Unavailable::DriveNotConnected { name: "MyDisk".into() } };
    let refused = Refusal::Torrent { id: 3, why: away };
    assert_eq!(refusal(&refused), "torrent 3 can't start: its destination is unavailable. Drive MyDisk isn't connected");
    assert_eq!(refusal(&Refusal::Torrent { id: 3, why: TorrentRefusal::NoInfoYet }), "torrent 3 has no info yet");
    assert_eq!(refusal(&Refusal::Torrent { id: 3, why: TorrentRefusal::NotChecking }), "torrent 3 isn't being checked");
}

/// Every reason a button can be off, each kind once: a new one fails to compile here.
fn every_answer_off() -> Vec<proto::Answer> {
    use proto::{Answer, Why};
    let path = || proto::platform::test_path("/d/a");
    let found = || proto::Found { index: 0, path: path(), dev: 1, ino: 2, len: 3, secs: 4, nanos: 5 };
    let kept = vec![Kept { path: path(), why: KeptWhy::Failed { detail: "locked".into() } }];
    let kept_files = kept.clone();
    let no_trash = vec![Kept { path: path(), why: KeptWhy::NoTrash }];
    let why = [Why::AlreadyStopped, Why::AlreadyRunning, Why::AlreadyChecking, Why::NoFilesYet, Why::FilesMissing];
    let refusals = [
        TorrentRefusal::NotInList,
        TorrentRefusal::NoInfoYet,
        TorrentRefusal::NotChecking,
        TorrentRefusal::FetchFailed,
        TorrentRefusal::Deleting,
        TorrentRefusal::PartlyDeleted,
        TorrentRefusal::NoFile { index: 2 },
        TorrentRefusal::NotTrashed { name: "Album".into(), kept },
        TorrentRefusal::NotTrashed { name: "Album".into(), kept: no_trash.clone() },
        TorrentRefusal::FilesNotTrashed { name: "Album".into(), kept: kept_files },
        TorrentRefusal::FilesNotTrashed { name: "Album".into(), kept: no_trash },
        TorrentRefusal::DestinationUnavailable {
            action: Action::SetPriority,
            reason: Unavailable::DriveNotConnected { name: "MyDisk".into() },
        },
        TorrentRefusal::Moving,
        TorrentRefusal::WaitingToMove,
        TorrentRefusal::NotWaitingToMove,
        TorrentRefusal::BeingPutBack,
        TorrentRefusal::Clash { files: vec![found()] },
        TorrentRefusal::ClashChanged { path: path() },
        TorrentRefusal::NameTaken { path: path() },
        TorrentRefusal::AnothersFiles { path: path() },
        TorrentRefusal::IntoItself,
        TorrentRefusal::AlreadyThere,
        TorrentRefusal::NotMoved { name: "Album".into(), why: NotMoved::DiskFull },
        TorrentRefusal::Unchecked,
        TorrentRefusal::Checking,
        TorrentRefusal::NameOfAnother { path: path(), other: "Theirs".into() },
        TorrentRefusal::OnlyCase,
        TorrentRefusal::OnlyNormalization,
        TorrentRefusal::NotRenamed { name: "Album".into(), why: NotMoved::DiskFull },
        TorrentRefusal::NotPlaced { files: vec!["a.mkv".into()], why: proto::NotPlaced::OneFile },
        TorrentRefusal::NotPlaced {
            files: vec!["a.mkv".into(), "b.mkv".into()],
            why: proto::NotPlaced::SamePath { path: proto::FilePath::new("S1/a.mkv").unwrap() },
        },
        TorrentRefusal::NotPlaced {
            files: vec!["a.mkv".into()],
            why: proto::NotPlaced::OnTheWay { path: proto::FilePath::new("S1").unwrap() },
        },
        TorrentRefusal::NotPlaced { files: vec!["a.mkv".into()], why: proto::NotPlaced::Failed { why: NotMoved::DiskFull } },
        TorrentRefusal::NothingToReplace,
        TorrentRefusal::AsksFirst { yours: Vec::new() },
        TorrentRefusal::UsedBy { other: proto::Named { id: 2, name: "Theirs".into() }, path: path() },
    ];
    for r in &refusals {
        match r {
            TorrentRefusal::NotInList
            | TorrentRefusal::NoInfoYet
            | TorrentRefusal::NotChecking
            | TorrentRefusal::NothingToReplace
            | TorrentRefusal::AsksFirst { .. }
            | TorrentRefusal::UsedBy { .. }
            | TorrentRefusal::FetchFailed
            | TorrentRefusal::Deleting
            | TorrentRefusal::PartlyDeleted
            | TorrentRefusal::NoFile { .. }
            | TorrentRefusal::NotTrashed { .. }
            | TorrentRefusal::FilesNotTrashed { .. }
            | TorrentRefusal::DestinationUnavailable { .. }
            | TorrentRefusal::Moving
            | TorrentRefusal::WaitingToMove
            | TorrentRefusal::NotWaitingToMove
            | TorrentRefusal::BeingPutBack
            | TorrentRefusal::Clash { .. }
            | TorrentRefusal::ClashChanged { .. }
            | TorrentRefusal::NameTaken { .. }
            | TorrentRefusal::AnothersFiles { .. }
            | TorrentRefusal::IntoItself
            | TorrentRefusal::AlreadyThere
            | TorrentRefusal::NotMoved { .. }
            | TorrentRefusal::Unchecked
            | TorrentRefusal::Checking
            | TorrentRefusal::NameOfAnother { .. }
            | TorrentRefusal::OnlyCase
            | TorrentRefusal::OnlyNormalization
            | TorrentRefusal::NotRenamed { .. }
            | TorrentRefusal::NotPlaced { .. } => {}
        }
    }
    for w in &why {
        match w {
            Why::AlreadyStopped | Why::AlreadyRunning | Why::AlreadyChecking | Why::NoFilesYet | Why::FilesMissing => {}
        }
    }
    why.into_iter().map(|why| Answer::DoesNothing { why }).chain(refusals.into_iter().map(|why| Answer::Refused { why })).collect()
}

proptest::proptest! {
    /// The note names no torrent and counts none: any number of torrents with the same answer
    /// get the words one alone gets, whatever it's called.
    #[test]
    fn the_note_names_no_torrent_and_counts_none(n in 1usize..40, k in 0usize..17) {
        let answers = every_answer_off();
        let answer = answers[k % answers.len()].clone();
        // The refusal that carries a name is the one that must not show it.
        let named = match answer {
            proto::Answer::Refused { why: TorrentRefusal::NotTrashed { kept, .. } } => {
                proto::Answer::Refused { why: TorrentRefusal::NotTrashed { name: "Movie 0".into(), kept } }
            }
            proto::Answer::Refused { why: TorrentRefusal::FilesNotTrashed { kept, .. } } => {
                proto::Answer::Refused { why: TorrentRefusal::FilesNotTrashed { name: "Movie 0".into(), kept } }
            }
            other => other,
        };
        let selected: Vec<&proto::Answer> = (0..n).map(|_| &named).collect();
        let text = why_off(&selected).expect("off");
        proptest::prop_assert_eq!(&text, &why_off(&selected[..1]).expect("off"));
        proptest::prop_assert!(!text.as_str().contains("Movie 0") && !text.as_str().contains("All"), "{text}");
    }

    /// With different reasons the note is the most common one; on a tie, a refusal.
    #[test]
    fn mixed_reasons_give_the_most_common_one_and_a_tie_prefers_a_refusal(
        counts in proptest::collection::vec(0usize..4, 17),
        order in proptest::collection::vec(proptest::num::u32::ANY, 40),
    ) {
        let answers = every_answer_off();
        let mut selected: Vec<&proto::Answer> = Vec::new();
        for (answer, &n) in answers.iter().zip(&counts) {
            selected.extend(std::iter::repeat_n(answer, n));
        }
        proptest::prop_assume!(!selected.is_empty());
        // Any order: the reasons are counted, not read first-to-last.
        let mut keyed: Vec<(u32, &proto::Answer)> =
            selected.iter().enumerate().map(|(i, a)| (order[i % order.len()], *a)).collect();
        keyed.sort_by_key(|(key, _)| *key);
        let selected: Vec<&proto::Answer> = keyed.into_iter().map(|(_, a)| a).collect();

        let text = why_off(&selected).expect("off");
        let most = counts.iter().copied().max().unwrap();
        let top_refused = answers
            .iter()
            .zip(&counts)
            .any(|(a, &n)| n == most && matches!(a, proto::Answer::Refused { .. }));
        // The winners: those with the highest count, refusals first when there's one.
        let winners: Vec<Sentence> = answers
            .iter()
            .zip(&counts)
            .filter(|(a, n)| **n == most && matches!(a, proto::Answer::Refused { .. }) == top_refused)
            .map(|(a, _)| why_off(&[a]).unwrap())
            .collect();
        proptest::prop_assert!(winners.contains(&text), "{text} not among {winners:?}");
    }
}

#[test]
fn the_cli_says_why_it_adds_nothing() {
    assert_eq!(not_added("deb.torrnt", LinkProblem::NotALink), "deb.torrnt is no file, magnet link, .torrent URL or info hash");
    assert_eq!(not_added("magnet:?dn=x", LinkProblem::NoInfoHash), "magnet:?dn=x: the magnet link has no complete info hash");
}
