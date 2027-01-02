use proto::AbsolutePath;

use super::*;

/// The signal was sent and the service still runs: the approved words, on one line.
#[test]
fn stuck_after_a_signal_that_was_sent() {
    assert_eq!(
        stuck(None),
        "A Phantom service of another build is still running: it didn't stop when asked, nor when told to quit. End phantom-service, then try again"
    );
}

/// The signal couldn't be sent: the reason is in the one sentence, not on a line of its own.
#[test]
fn stuck_after_a_signal_that_could_not_be_sent() {
    assert_eq!(
        stuck(Some(&Cant::Tell(TellRefusal::NotPhantomService { pid: 42, exe: "/usr/bin/sleep".into() }))),
        "A Phantom service of another build is still running: it didn't stop when asked, and couldn't be told to quit (the process on the service's socket (42) is /usr/bin/sleep, not phantom-service). End phantom-service, then try again"
    );
}

/// A torrent list set aside as damaged: what Phantom did first, then where the file went.
#[test]
fn a_torrent_list_set_aside_says_where_the_damaged_file_went() {
    let kept = std::path::Path::new("/data/records.invalid.db");
    assert_eq!(
        settings::records_set_aside_why(kept),
        "Phantom started with an empty list. The damaged file was saved as /data/records.invalid.db"
    );
    let lines: Vec<_> = settings::records_set_aside_listing(kept).groups.concat();
    assert_eq!(
        lines,
        [
            Line::Muted("Phantom started with an empty list".into()),
            Line::Muted("The damaged file was saved as:".into()),
            Line::Path("/data/records.invalid.db".into()),
        ]
    );
}

/// What the connection couldn't do, each as it read when it was text (#780): the OS's own words
/// for its error, the path or pid with them.
#[test]
fn each_thing_a_connection_cant_do_says_so() {
    let os = |code| OsError { kind: std::io::Error::from_raw_os_error(code).kind(), code: Some(code) };
    // A file that isn't there, and one this user may not have, as each system numbers and words them.
    #[cfg(unix)]
    let (enoent, eacces) = (os(libc::ENOENT), os(libc::EACCES));
    #[cfg(windows)]
    let (enoent, eacces) = (os(2), os(5));
    let here = |words: &str| {
        if cfg!(not(windows)) {
            return words.to_owned();
        }
        words
            .replace("No such file or directory (os error 2)", "The system cannot find the file specified. (os error 2)")
            .replace("Permission denied (os error 13)", "Access is denied. (os error 5)")
    };
    let tell = |refusal| cant(&Cant::Tell(refusal));
    let exe = std::path::PathBuf::from("/A/phantom-service");
    for (said, words) in [
        (cant(&Cant::Read { path: exe.clone(), error: enoent }), "can't read /A/phantom-service: No such file or directory (os error 2)"),
        (cant(&Cant::Changing(exe.clone())), "/A/phantom-service is changing"),
        (cant(&Cant::Spawn { exe: exe.clone(), error: eacces }), "failed to start /A/phantom-service: Permission denied (os error 13)"),
        (cant(&Cant::DataDir(eacces)), "Permission denied (os error 13)"),
        (tell(TellRefusal::CantName(eacces)), "can't tell which process the service is: Permission denied (os error 13)"),
        (tell(TellRefusal::NoPid { pid: 0 }), "can't tell which process the service is (pid 0)"),
        (tell(TellRefusal::AnotherUser { pid: 7 }), "the service's socket belongs to another user's process (7)"),
        (tell(TellRefusal::CantHold { pid: 7, error: eacces }), "can't hold process 7: Permission denied (os error 13)"),
        (tell(TellRefusal::CantSee { pid: 7, error: eacces }), "can't tell what process 7 runs: Permission denied (os error 13)"),
        (
            tell(TellRefusal::NotPhantomService { pid: 7, exe: "/bin/sh".into() }),
            "the process on the service's socket (7) is /bin/sh, not phantom-service",
        ),
        (
            tell(TellRefusal::CantSignal { pid: 7, error: eacces }),
            "can't tell phantom-service (7) to quit: Permission denied (os error 13)",
        ),
        (tell(TellRefusal::UnsupportedHere), "unsupported here: telling which process the service is"),
        (other_build("abc", "def").into(), "the running service is build abc; this Phantom starts build def"),
    ] {
        assert_eq!(said.as_str(), here(words));
    }
}

fn at(path: &str) -> AbsolutePath {
    proto::platform::test_path(path)
}

/// [`at`] as it's shown: on Windows with its drive.
fn shown(path: &str) -> String {
    at(path).display().to_string()
}

#[test]
fn a_file_used_by_a_torrent_of_the_same_name_says_another_torrent() {
    let used = |other: &str| {
        let why = TorrentRefusal::UsedBy { other: proto::Named { id: 2, name: other.into() }, path: at("/d/Album/a.mkv") };
        command_failure("Album", &crate::Failure::Refused(Refusal::Torrent { id: 3, why })).1
    };
    assert_eq!(used("Album"), Reason::at("Used by another torrent with the same name", &at("/d/Album/a.mkv")), "the same name");
    assert_eq!(used("Film"), Reason::at("Used by Film", &at("/d/Album/a.mkv")), "another name");
}

/// Reveal is Finder's on macOS, Explorer's on Windows and Files' elsewhere, and this build's is its platform's.
#[test]
fn reveal_is_named_for_each_platforms_file_manager() {
    let named = [
        (System::Mac, "Reveal in Finder", "Reveal a.mkv in Finder"),
        (System::Linux, "Show in Files", "Show a.mkv in Files"),
        (System::Windows, "Show in Explorer", "Show a.mkv in Explorer"),
    ];
    for (system, command, file) in named {
        assert_eq!((reveal_on(system), reveal_file_on("a.mkv", system).as_str()), (command, file));
    }
    assert_eq!((reveal(), reveal_file("a.mkv")), (reveal_on(System::HERE), reveal_file_on("a.mkv", System::HERE)));
}

/// A Rename's clash asks about the new name: the name itself when it's the one file there, else
/// the files under it.
#[test]
fn a_renames_clash_asks_about_the_new_name() {
    let one = clash_question_rename("a.mkv", "b.mkv", &[at("/d/b.mkv")], &at("/d"));
    assert_eq!(one, "b.mkv is already in d");
    let files = clash_question_rename("Album", "Disc", &[at("/d/Disc/a.flac"), at("/d/Disc/b.flac")], &at("/d"));
    assert_eq!(files, "2 files of Album are already in Disc");
    let file = clash_question_rename("Album", "Disc", &[at("/d/Disc/a.flac")], &at("/d"));
    assert_eq!(file, "a.flac of Album is already in Disc");
}

/// A setting's undo says which, short, and in the popover from what to what.
#[test]
fn a_setting_undo_says_which_and_from_what_to_what() {
    assert_eq!(setting_undone_short("Download limit"), "Download limit undone");
    assert_eq!(setting_undone_short("Accent color (Dark)"), "Accent color (Dark) undone");
}

/// A change reads "old → new" in a list, the setting's name staying in the line (rule 6).
#[test]
fn a_change_reads_old_arrow_new() {
    assert_eq!(changed("10 MB/s", "2 MB/s"), "10 MB/s → 2 MB/s");
}

/// A theme's name, which the user chose, is never in the bar's line (rule 8).
#[test]
fn the_line_of_a_theme_undo_names_no_theme() {
    assert_eq!(theme_undone(), "Theme change undone");
    assert_eq!(setting_undone_short(&of_a_saved_theme("Accent color (Dark)")), "Accent color (Dark) of a saved theme undone");
}

/// One failure, one wording (rule 5): an undo that couldn't be done says "Couldn't undo" with its
/// subject, for a setting or a torrent action alike.
#[test]
fn a_failed_undo_has_one_wording() {
    assert_eq!(undo_failed(), "Couldn't undo the change");
    let undo = Undoable { seq: 1, action: UndoAction::Delete, torrents: vec![proto::Named { id: 3, name: "Album".into() }] };
    assert_eq!(cant_undo_line(&undo, &CantUndo::NotInList).0, "Couldn't undo the Delete");
}

/// A reason is words, and a path on a line of its own, never inside the sentence (rules 1 and 3).
#[test]
fn a_reason_keeps_its_path_out_of_its_words() {
    let path = at("/Users/me/Downloads/Album");
    let taken = refused_why(&TorrentRefusal::NameOfAnother { path: path.clone(), other: "Beta".into() });
    assert_eq!((taken.text.as_str(), taken.paths.clone()), ("Beta keeps its files at", vec![shown("/Users/me/Downloads/Album")]));
    let full = refused_why(&TorrentRefusal::NotMoved { name: "Album".into(), why: NotMoved::DiskFull });
    assert_eq!(full.text, "The new destination's disk is full", "no \"Not moved:\", the line says it");
    let gone = cant_undo_reason(&CantUndo::NotInTrash { path }, &[]);
    assert_eq!((gone.text.as_str(), gone.paths.len()), (concat!("Not in the ", crate::trash!(), " any more"), 1));
    let kept = [Kept { path: at("/d/pack/a"), why: KeptWhy::Failed { detail: "Operation not permitted (os error 1)".into() } }];
    let still = refused_why(&TorrentRefusal::NotTrashed { name: "Pack".into(), kept: kept.to_vec() });
    assert_eq!(
        (still.text.as_str(), still.label.as_str(), still.paths.clone()),
        ("Operation not permitted", "Still at:", vec![shown("/d/pack/a")]),
        "the system's words on one line, no os error code, the path under a label"
    );
    let no_trash = [Kept { path: at("/Volumes/USB/pack"), why: KeptWhy::NoTrash }];
    assert_eq!(
        refused_why(&TorrentRefusal::NotTrashed { name: "Album".into(), kept: no_trash.to_vec() }).text,
        concat!("The drive has no ", crate::trash!())
    );
}

/// What's larger than the Recycle Bin's limit, as the notice says it over its button, and the CLI in one sentence. It names the
/// torrent's files where there are several, as none alone may be over.
#[test]
fn what_is_over_the_recycle_bins_limit_is_told_with_where_to_raise_it() {
    let kept = |n: usize| (0..n).map(|i| Kept { path: at(&format!("/d/pack/{i}")), why: KeptWhy::OverLimit }).collect::<Vec<_>>();
    let name = || "Pack".to_owned();
    let replaced = || NotMoved::OverLimit;
    let whys = [
        (TorrentRefusal::NotTrashed { name: name(), kept: kept(2) }, "It's", "Couldn't delete Pack: it's".to_owned()),
        (
            TorrentRefusal::FilesNotTrashed { name: name(), kept: kept(1) },
            "The file is",
            format!("Couldn't move files of Pack to the {TRASH}: the file is"),
        ),
        (
            TorrentRefusal::FilesNotTrashed { name: name(), kept: kept(2) },
            "Together the files are",
            format!("Couldn't move files of Pack to the {TRASH}: together the files are"),
        ),
        (
            TorrentRefusal::NotMoved { name: name(), why: replaced() },
            "What it would replace is",
            "Couldn't move Pack: what it would replace is".to_owned(),
        ),
        (
            TorrentRefusal::NotRenamed { name: name(), why: replaced() },
            "What it would replace is",
            "Couldn't rename Pack: what it would replace is".to_owned(),
        ),
        (
            TorrentRefusal::NotPlaced { files: vec!["a".into()], why: NotPlaced::Failed { why: replaced() } },
            "What it would replace is",
            "Couldn't move a in torrent 3: not moved: what it would replace is".to_owned(),
        ),
    ];
    for (why, what, cli) in whys {
        let reason = refused_why(&why);
        let notice = format!("{what} larger than the {TRASH}'s limit. You can raise the limit in the bin's properties");
        assert_eq!((reason.text.as_str(), reason.paths.len()), (notice.as_str(), 0));
        let refusal = Refusal::Torrent { id: 3, why };
        assert_eq!(
            super::torrents::refusal(&refusal),
            *format!("{cli} larger than the {TRASH}'s limit, which you can raise in the bin's properties")
        );
        assert!(super::torrents::is_over_limit(&Failure::Refused(refusal)));
    }
    let locked = vec![Kept { path: at("/d/pack/a"), why: KeptWhy::Failed { detail: "locked".into() } }];
    let other = Refusal::Torrent { id: 3, why: TorrentRefusal::NotTrashed { name: name(), kept: locked } };
    assert!(!super::torrents::is_over_limit(&Failure::Refused(other)));
    let stayed = proto::InTrash { path: at("/d/pack/a"), why: proto::Stayed::OverLimit };
    let in_the_way = format!("Stayed in the {TRASH}: the new files in the way are larger than the {TRASH}'s limit:");
    assert_eq!(super::undo::stayed_lines(&[stayed])[0].text(), in_the_way);
}

#[test]
fn a_refused_undo_names_both_torrents_and_the_path_where_their_files_clash() {
    let undo = Undoable { seq: 1, action: UndoAction::Remove, torrents: vec![proto::Named { id: 1, name: "Album".into() }] };
    let why = CantUndo::AnotherHasFiles { other: proto::Named { id: 2, name: "Album".into() }, path: at("/d/Album/a.flac"), magnet: None };
    let (short, list) = cant_undo_line(&undo, &why);
    assert_eq!(short, "Couldn't undo the Remove");
    assert_eq!(
        list.lines().cloned().collect::<Vec<_>>(),
        [
            Line::Name("Album".into()),
            Line::Muted("Its files would clash with another torrent's:".into()),
            Line::Name("Album".into()),
            Line::Path(shown("/d/Album/a.flac")),
        ]
    );
    assert_eq!(
        cant_undo(&undo, &why).1,
        format!("Its files would clash with another torrent's, Album, at {}", shown("/d/Album/a.flac")).as_str()
    );
}

/// What stayed in the Trash of an undo (rule 9): the CLI's sentence, and in the list a path a
/// line under why, never a path inside a sentence.
#[test]
fn what_stayed_in_the_trash_is_said_with_its_path_on_a_line() {
    let taken = proto::InTrash { path: at("/d/A/a.flac"), why: proto::Stayed::Taken };
    let emptied = proto::InTrash { path: at("/d/A/b.flac"), why: proto::Stayed::Emptied };
    assert_eq!(undo::stayed(&taken), format!("{} stayed in the {TRASH}: something is already at its path", shown("/d/A/a.flac")).as_str());
    assert_eq!(undo::stayed(&emptied), format!("{} isn't in the {TRASH} any more", shown("/d/A/b.flac")).as_str());
    let lines = undo::stayed_lines(&[taken, emptied]);
    assert_eq!(
        lines,
        [
            Line::Muted(concat!("Stayed in the ", crate::trash!(), ": something is already at its path:").into()),
            Line::Path(shown("/d/A/a.flac")),
            Line::Muted(concat!("Not in the ", crate::trash!(), " any more:").into()),
            Line::Path(shown("/d/A/b.flac")),
        ]
    );
}

/// An add of a magnet link names the link's `dn=` name, else the link as a line of its own; a
/// file is its name (rule 1).
#[test]
fn a_failed_adds_list_names_the_dn_name_or_the_link() {
    let hash = "00000000000000000000000000000000000000ff";
    assert_eq!(add_what(&format!("magnet:?xt=urn:btih:{hash}&dn=Big+Buck%20Bunny")), Line::Name("Big Buck Bunny".into()));
    let bare = format!("magnet:?xt=urn:btih:{hash}&tr=udp%3A%2F%2Ft.example");
    assert_eq!(add_what(&bare), Line::Path(bare));
    assert_eq!(add_what("bad-1.torrent"), Line::Name("bad-1.torrent".into()));
}

/// A Move to Trash is worded by how many files the service says moved; no file is named in the
/// line, the list has the torrent and the file.
#[test]
fn a_move_to_trash_says_how_many_files_moved() {
    let files = |count| UndoAction::TrashFiles { count };
    assert_eq!(happened(files(1), 2), concat!("Moved a file to the ", crate::trash!()));
    assert_eq!(happened(files(3), 1), concat!("Moved 3 files to the ", crate::trash!()));
    let named = ["Album".to_owned(), "01 Intro.flac".to_owned()];
    assert_eq!(
        happened_listing(files(1), 1, &named).plain(),
        "Album\n01 Intro.flac\nIts priority is now Off",
        "no \"so it won't be downloaded again\""
    );
    assert_eq!(happened_listing(files(3), 3, &named[..1]).plain(), "Album\nTheir priority is now Off");
    let undo = |count| Undoable { seq: 1, action: files(count), torrents: vec![proto::Named { id: 3, name: "Album".into() }] };
    assert_eq!(undone_line(&undo(1), &[]), concat!("A file is back from the ", crate::trash!()));
    assert_eq!(undone_listing(&undo(1), None).plain(), "Album");
    assert_eq!(undone_listing(&undo(1), Some(&named)).plain(), "Album\n01 Intro.flac", "the file is named too");
    assert_eq!(undone_line(&undo(2), &[]), concat!("2 files are back from the ", crate::trash!()));
    let (short, why) = cant_undo_line(&undo(2), &CantUndo::NotInTrash { path: at("/d/Album/a.flac") });
    assert_eq!(short, concat!("Couldn't undo the Move to ", crate::trash!()));
    assert_eq!(why.plain(), format!("Album\nNot in the {TRASH} any more\n{}", shown("/d/Album/a.flac")).as_str());
}

/// The line of an undo says what really came back (#1705): of a Move to Trash, how many of its
/// files; of a Delete, that not all did, with no number, as an item may be a whole folder.
/// Emptied from the Trash is as not come back as one that stayed there.
#[test]
fn an_undo_that_left_files_behind_says_so_in_the_app_and_the_cli() {
    let torrent = |id| proto::Named { id, name: "Album".into() };
    let undo = |action, torrents: u64| Undoable { seq: 1, action, torrents: (1..=torrents).map(torrent).collect() };
    let stayed = |n: usize| {
        let whys = [proto::Stayed::Taken, proto::Stayed::Emptied, proto::Stayed::Failed { detail: "no".into() }];
        whys.iter().cycle().take(n).map(|why| proto::InTrash { path: at("/d/Album/a.flac"), why: why.clone() }).collect::<Vec<_>>()
    };
    let files = |count| UndoAction::TrashFiles { count };
    let cases = [
        (
            files(1),
            1,
            concat!("A file couldn't come back from the ", crate::trash!()),
            concat!("A file of Album couldn't come back from the ", crate::trash!()),
        ),
        (
            files(3),
            3,
            concat!("3 files couldn't come back from the ", crate::trash!()),
            concat!("3 files of Album couldn't come back from the ", crate::trash!()),
        ),
        (
            files(3),
            1,
            concat!("2 of 3 files are back from the ", crate::trash!()),
            concat!("2 of 3 files of Album are back from the ", crate::trash!()),
        ),
        (
            files(3),
            2,
            concat!("1 of 3 files is back from the ", crate::trash!()),
            concat!("1 of 3 files of Album is back from the ", crate::trash!()),
        ),
        (
            files(3),
            0,
            concat!("3 files are back from the ", crate::trash!()),
            concat!("3 files of Album are back from the ", crate::trash!()),
        ),
        (UndoAction::Delete, 1, "Back in the list, but not all its files", "Album is back, but not all its files"),
        (UndoAction::Delete, 0, "Back in the list, with its files", "Album is back, with its files"),
    ];
    for (action, n, app, cli) in cases {
        let (undo, stayed) = (undo(action, 1), stayed(n));
        assert_eq!(undone_line(&undo, &stayed), app);
        assert_eq!(undone(&undo, &stayed), cli);
    }
    // Of several torrents the line says nothing of files, so it stays.
    let several = undo(UndoAction::Delete, 3);
    assert_eq!(undone_line(&several, &stayed(2)), "3 torrents are back");
    assert_eq!(undone(&several, &stayed(2)), "3 torrents are back");
}

/// A priority change on the stack (#1032): Edit ▸ Undo names it, and its undo says the priorities are back.
#[test]
fn a_priority_change_is_named_in_the_undo_menu_and_its_undo_says_what_came_back() {
    let undo = |count| Undoable {
        seq: 1,
        action: UndoAction::SetPriority { count },
        torrents: vec![proto::Named { id: 3, name: "Album".into() }],
    };
    assert_eq!(undo_entry(&undo(1)), "Undo Priority Change");
    assert_eq!(undone_line(&undo(1), &[]), "A file's priority is back");
    assert_eq!(undone_line(&undo(2), &[]), "The priorities of 2 files are back");
    assert_eq!(undone(&undo(1), &[]), "The priority of a file of Album is back");
    let (short, why) = cant_undo_line(&undo(1), &CantUndo::Changed);
    assert_eq!((short.as_str(), why.plain().as_str()), ("Couldn't undo the Priority Change", "Album\nSomething changed since"));
}

/// What a Remove or a Rename lists carries no note: "Its files stay where they are" and "Its
/// files have this name on disk now" went (rule 2); a Delete's files are in the Trash.
#[test]
fn a_remove_and_a_rename_have_no_note_and_a_delete_keeps_its_one() {
    let one = ["Album".to_owned()];
    assert_eq!(happened_listing(UndoAction::Remove, 1, &one).plain(), "Album");
    assert_eq!(happened_listing(UndoAction::Rename, 1, &[changed("Album", "Album 2")]).plain(), "Album → Album 2");
    assert_eq!(happened_listing(UndoAction::Delete, 1, &one).plain(), concat!("Album\nIts files are in the ", crate::trash!()));
    assert_eq!(happened_listing(UndoAction::Delete, 2, &one).plain(), concat!("Album\nTheir files are in the ", crate::trash!()));
}

/// A Rename's undo lists "renamed → original", once this app knows what it was renamed from.
#[test]
fn a_renamed_back_lists_old_arrow_new() {
    let undo = Undoable { seq: 1, action: UndoAction::Rename, torrents: vec![proto::Named { id: 3, name: "Album 2".into() }] };
    assert_eq!(undone_listing(&undo, Some(&["Album".to_owned(), "Album 2".to_owned()])).plain(), "Album 2 → Album");
    assert_eq!(undone_listing(&undo, None).plain(), "Album 2", "a Rename this app didn't tell has only the name");
}

/// A failed part is worded as any service error or refusal, never as debug text.
#[test]
fn an_undo_that_failed_or_was_refused_otherwise_is_worded() {
    let error = CantUndo::Error { error: ServiceError::AddAgainFailed { id: 3, detail: "no room".into() } };
    assert!(!cant_undo_why(&error, &[]).as_str().contains("AddAgainFailed"), "{}", cant_undo_why(&error, &[]));
    let refused = CantUndo::Refused { refusal: Box::new(Refusal::Stopping) };
    assert_eq!(cant_undo_why(&refused, &[]), "it was refused: the service is stopping");
}

/// A refused Undo of a Rename names its torrent, as the app words the refusal, not "torrent 7".
#[test]
fn an_undo_refused_for_a_torrent_names_it() {
    let album = vec![proto::Named { id: 7, name: "Album".into() }];
    let missing = |why| CantUndo::Refused { refusal: Box::new(Refusal::Torrent { id: 7, why }) };
    assert_eq!(
        cant_undo_why(&missing(TorrentRefusal::Unchecked), &album),
        "it was refused: Album's files haven't been checked: Check first"
    );
    let undo = Undoable { seq: 1, action: UndoAction::Rename, torrents: album };
    let (short, list) = cant_undo_line(&undo, &missing(TorrentRefusal::Unchecked));
    assert_eq!(short, "Couldn't undo the Rename");
    assert!(list.plain().contains("It was refused: Album's files haven't been checked: Check first"), "{}", list.plain());
}

#[test]
fn an_undo_of_a_torrent_in_the_list_again_says_so_as_the_app_does() {
    let undo = Undoable { seq: 1, action: UndoAction::Remove, torrents: vec![proto::Named { id: 3, name: "X".into() }] };
    let refused = Refusal::Undo { undo, why: CantUndo::InList };
    assert_eq!(refusal(&refused), "can't undo Remove of X: already in the list");
}

/// An undo of a selection says how many came back, and of one that didn't, which and why (#235).
#[test]
fn an_undo_of_several_says_how_many_are_back_and_which_one_isnt() {
    let named = |id: u64| proto::Named { id, name: format!("T{id}") };
    let undo = Undoable { seq: 1, action: UndoAction::Delete, torrents: (1..=3).map(named).collect() };
    assert_eq!(undone(&undo, &[]), "3 torrents are back");
    assert_eq!(cant_undo(&undo, &CantUndo::NotKept).0, "Couldn't undo the Delete of 3 torrents");
    assert_eq!(
        cant_undo_line(&undo, &CantUndo::NotKept),
        ("Couldn't undo the Delete".into(), Listing::new("T1\nT2\nT3", "What Phantom kept of it can't be read"))
    );
    assert_eq!(undo_entry(&undo), "Undo Delete", "Edit ▸ Undo names the action, not the torrents (#87)");
    let not = proto::NotBack { torrent: named(2), action: UndoAction::Delete, why: CantUndo::NotKept };
    assert_eq!(not_back(&not), ("Couldn't undo the Delete of T2".into(), "What Phantom kept of it can't be read".into()));
    let again = proto::NotBack { why: CantUndo::InList, ..not };
    assert_eq!(not_back(&again), ("T2 is already in the list".into(), Sentence::default()), "nothing touched: nothing more to say");
    assert_eq!(not_back_line(&again), ("Already in the list".into(), Listing::new("T2", "")), "the name is the list's");
}

#[test]
fn statuses_priorities_adds_and_link_problems_have_their_words() {
    assert_eq!(status(&Status::FetchingInfo), "Fetching info");
    assert_eq!(status(&Status::Unchecked), "Unchecked");
    assert_eq!(status(&Status::Error { failure: TorrentFailure::Librqbit { detail: "x".into() } }), "Error");
    let fetch = Status::Error { failure: TorrentFailure::FetchFailed { detail: "no peers".into() } };
    assert_eq!(status_reason("x", &fetch).as_ref().map(Sentence::as_str), Some("Couldn't fetch its info: no peers"));
    let again = Status::Error { failure: TorrentFailure::AddAgainFailed { detail: "disk full".into() } };
    assert_eq!(
        status_reason("x", &again).as_ref().map(Sentence::as_str),
        Some("Couldn't check it: disk full"),
        "Phantom's part worded here"
    );
    let full = Status::Error { failure: TorrentFailure::DiskFull };
    assert_eq!(status_reason("x", &full).as_ref().map(Sentence::as_str), Some("The disk is full: free some space, then Resume"));
    assert_eq!(Priority::ALL.map(priority), ["High", "Normal", "Low", "Off"]);
    let new = Added { id: 3, name: Some("Big Buck Bunny".into()), already_existed: false };
    assert_eq!(added(&new), "Added Big Buck Bunny");
    assert_eq!(added_line(&new), "Added the torrent", "the name is the list's");
    assert_eq!(added_line(&Added { already_existed: true, ..new.clone() }), "Already in the list");
    assert_eq!(added(&Added { name: None, ..new.clone() }), "Added the torrent");
    assert_eq!(added(&Added { already_existed: true, ..new.clone() }), "Big Buck Bunny is already in the list");
    assert_eq!(added(&Added { already_existed: true, name: None, ..new }), "The torrent is already in the list");
    assert_eq!(link_problem(LinkProblem::NotALink), "Not a magnet link, a .torrent URL or an info hash");
    assert_eq!(link_problem(LinkProblem::NoInfoHash), "The magnet link has no complete info hash");
    assert_eq!(adds_failed(2, 5), "Couldn't add 2 of 5");
    // A command that takes its torrents as an object counts them: "of 2 of 3" doesn't read.
    assert_eq!(commands_failed(proto::Action::TrashFiles, 1, 1), concat!("Couldn't move the torrent's files to the ", crate::trash!()));
    assert_eq!(commands_failed(proto::Action::TrashFiles, 2, 3), concat!("Couldn't move the files of 2 torrents to the ", crate::trash!()));
    assert_eq!(commands_failed(proto::Action::TrashFiles, 1, 3), concat!("Couldn't move the files of a torrent to the ", crate::trash!()));
    assert_eq!(commands_failed(proto::Action::Delete, 2, 5), "Couldn't delete 2 of 5");
    assert_eq!(adds_failed(1, 1), "Couldn't add the torrent");
    assert_eq!(only_torrent_files(), "Phantom only opens .torrent files");
}

#[test]
fn a_service_error_has_the_words_the_service_used_to_write() {
    let says = |error: ServiceError| service_error(&error);
    assert_eq!(says(ServiceError::BadRequest { detail: "eof".into() }), "bad request: eof");
    assert_eq!(says(ServiceError::NotHttpUrl { url: "ftp://x".into() }), "ftp://x isn't an http(s) URL");
    let status = |phrase: Option<&str>| ServiceError::TorrentUrlStatus {
        url: "http://x/a.torrent".into(),
        status: 404,
        phrase: phrase.map(str::to_owned),
    };
    assert_eq!(says(status(Some("Not Found"))), "downloading the .torrent: http://x/a.torrent answered 404 Not Found");
    assert_eq!(says(status(None)), "downloading the .torrent: http://x/a.torrent answered 404");
    assert_eq!(says(ServiceError::TorrentDownload { detail: "refused".into() }), "can't download the .torrent: refused");
    assert_eq!(says(ServiceError::InvalidMagnet), "not a valid magnet link");
    assert_eq!(says(ServiceError::NoV1InfoHash), "the magnet link has no BitTorrent v1 info hash");
    assert_eq!(says(ServiceError::InvalidTorrentFile { detail: "eof".into() }), "not a valid .torrent file: eof");
    assert_eq!(says(ServiceError::TorrentV2Only), "BitTorrent v2 only torrents are not supported yet.");
    assert_eq!(says(ServiceError::AddAgainFailed { id: 3, detail: "x".into() }), "torrent 3 failed to add it again: x");
    assert_eq!(
        says(ServiceError::NotRestarted { detail: "no room".into() }),
        "the torrents didn't start again with the new settings: no room"
    );
    assert_eq!(says(ServiceError::Internal { detail: "librqbit's own text".into() }), "librqbit's own text");
    assert_eq!(crate::Failure::Failed(ServiceError::InvalidMagnet).to_string(), "not a valid magnet link");
}

#[test]
fn a_sentence_starts_with_a_capital() {
    assert_eq!(sentence("could not add the torrent"), "Could not add the torrent");
    assert_eq!(sentence("Already fine"), "Already fine");
    assert_eq!(sentence("épique"), "Épique");
    assert_eq!(sentence(""), "");
}

#[test]
fn reasons_and_refusals_read_as_sentences() {
    let drive = Unavailable::DriveNotConnected { name: "MyDisk".into() };
    assert_eq!(unavailable(&drive), "Drive MyDisk isn't connected");
    assert_eq!(
        unavailable(&Unavailable::FolderMissing { path: at("/Users/me/Films") }),
        format!("Folder {} doesn't exist", shown("/Users/me/Films")).as_str()
    );
    let why = TorrentRefusal::DestinationUnavailable { action: Action::Resume, reason: drive.clone() };
    let start = Refusal::Torrent { id: 1, why };
    assert_eq!(refusal(&start), "torrent 1 can't start: its destination is unavailable. Drive MyDisk isn't connected");
    let default = Refusal::DefaultDestination { reason: drive };
    assert_eq!(refusal(&default), "can't use it as the default destination. Drive MyDisk isn't connected");
}

/// A notice's dead Undo doesn't say what kind of step is in front: any change takes its place on the
/// stack, a priority change or a file move as a Remove does.
#[test]
fn a_dead_undo_says_a_newer_change_comes_first_whatever_it_is() {
    assert_eq!(undo_off(&UndoOff::Newer, &[]), "Undo the newer change first");
    assert_eq!(undo_off(&UndoOff::PastLimit, &[]), "Only the last 20 changes can be undone");
}

/// Edit ▸ Undo is a menu title, so each action's name in it is in title case.
#[test]
fn undo_titles_name_each_action_in_title_case() {
    let named = vec![proto::Named { id: 1, name: "Album".into() }];
    let title = |action| undo_entry(&proto::Undoable { seq: 1, action, torrents: named.clone() });
    assert_eq!(title(proto::UndoAction::PlaceFiles { count: 2 }), "Undo Move of Files");
    assert_eq!(title(proto::UndoAction::SetPriority { count: 2 }), "Undo Priority Change");
    assert_eq!(title(proto::UndoAction::Remove), "Undo Remove", "no torrent's name, whatever the kind (#87)");
    assert_eq!(title(proto::UndoAction::Delete), "Undo Delete");
}

/// What failed to be shown names the command the platform has: Reveal in Finder on the Mac, Show in
/// Files elsewhere (GUIDELINES: Platforms).
#[test]
fn a_failed_reveal_names_the_platforms_command() {
    use proto::Action;
    for (system, verb) in [(System::Mac, "reveal"), (System::Linux, "show"), (System::Windows, "show")] {
        assert_eq!(cant_show_on(Action::Reveal, system), format!("Can't {verb} the file"));
        assert_eq!(cant_show_on(Action::Open, system), "Can't open the file");
        assert_eq!(cant_show_many_on(Action::Reveal, 3, system), format!("Can't {verb} 3 files"));
    }
    assert_eq!(cant_show(Action::Reveal), cant_show_on(Action::Reveal, System::HERE));
    assert_eq!(cant_show_many(Action::Reveal, 3), cant_show_many_on(Action::Reveal, 3, System::HERE));
}

/// Phantom's own folder is refused by name, as well as what starts with `.phantom-`.
#[test]
fn the_name_problem_for_phantoms_own_names_says_both() {
    assert_eq!(name_problem(proto::NameProblem::Phantoms), "“.phantom” and names starting with “.phantom-” are Phantom's own");
}

/// Replace in a Move's, a Rename's or a file Place's clash dialog: the file there goes to the Trash,
/// whoever's it is, and the torrent's own takes its place.
#[test]
fn replace_in_a_clash_dialog_says_where_the_file_goes() {
    assert_eq!(clash_choice_help()[1], concat!("The file there goes to the ", crate::trash!(), ", and the torrent's own takes its place"));
}

/// A path in a sentence is a piece of its own, and the sentence whole is the CLI's words: its paths
/// uncut, to copy and paste in a terminal.
#[test]
fn a_sentence_has_its_paths_as_pieces_and_whole_is_the_clis_words() {
    const LONG: &str = "/Users/me/Downloads/Some/very/long/folder/Album";
    let (long, whole) = (at(LONG), shown(LONG));
    let used = TorrentRefusal::UsedBy { other: proto::Named { id: 2, name: "Beta".into() }, path: long.clone() };
    let kept = [KeptWhy::Interrupted, KeptWhy::Interrupted].map(|why| Kept { path: long.clone(), why });
    let not_moved_ = TorrentRefusal::NotMoved { name: "Alpha".into(), why: NotMoved::Taken { path: long.clone() } };
    let said = [
        (unavailable(&Unavailable::FolderMissing { path: long.clone() }), "Folder @ doesn't exist", 1),
        (torrent_reason(&not_moved_), "Not moved: something was put at @ while it moved", 1),
        (torrent_reason(&used), "Used by Beta: @", 1),
        (not_moved(&NotMoved::OtherVolume { path: long.clone() }), "@ is on another volume", 1),
        (torrent("Alpha", &used), "Alpha can't replace @: Beta uses it", 1),
        (
            files_not_trashed("Pack", &kept),
            concat!("Phantom stopped before moving every file to the ", crate::trash!(), " (they are still there, set to Off: @, @)"),
            2,
        ),
    ];
    for (sentence, words, paths) in said {
        assert_eq!(sentence, words.replace('@', &whole).as_str());
        let pieces = sentence.pieces();
        assert_eq!(pieces.iter().filter(|p| **p == Piece::Path(std::path::Path::new(&whole))).count(), paths, "{pieces:?}");
    }
}

/// What would print as 1000 or more in its unit goes to the next one, and the hover's words are one
/// unit smaller than what's shown (#1479).
#[test]
fn a_size_from_1000_goes_to_the_next_unit() {
    const K: u64 = 1 << 10;
    const M: u64 = 1 << 20;
    const G: u64 = 1 << 30;
    let tenths = |n: u64, unit: u64| n * unit / 10;
    // 999.95 KiB, the least that one decimal rounds up to 1000.0, is 1_023_948.8 bytes.
    for (n, shown, finer) in [
        (0, "0 B", None),
        (999, "999 B", None),
        (1000, "1.0 KiB", Some("1,000 B")),
        (1536, "1.5 KiB", Some("1,536 B")),
        (tenths(9999, K), "999.9 KiB", Some("1,023,897 B")),
        (1_023_948, "999.9 KiB", Some("1,023,948 B")),
        (1_023_949, "1.0 MiB", Some("1,000 KiB")),
        (1000 * K, "1.0 MiB", Some("1,000 KiB")),
        (tenths(15, M), "1.5 MiB", Some("1,536 KiB")),
        (tenths(9999, M), "999.9 MiB", Some("1,023,898 KiB")),
        (1000 * M, "1.0 GiB", Some("1,000 MiB")),
        (1023 * M, "1.0 GiB", Some("1,023 MiB")),
        (tenths(10239, M), "1.0 GiB", Some("1,024 MiB")),
        (tenths(99, G), "9.9 GiB", Some("10,138 MiB")),
        (1000 * G, "1.0 TiB", Some("1,000 GiB")),
        // The largest unit has nowhere to go.
        (1000 * 1024 * G, "1000.0 TiB", Some("1,024,000 GiB")),
    ] {
        assert_eq!((super::bytes(n).as_str(), super::bytes_finer(n).as_deref()), (shown, finer), "{n}");
    }
}
