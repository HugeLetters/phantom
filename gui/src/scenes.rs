//! The demo scenes headless runs show (`--scene`), with the fake service's torrents they start from:
//! `--snap`, `--tree` and `--script` (feature `headless`, on by default, off in what users install).

use std::num::NonZeroU16;
use std::time::Instant;

use client::connection::{Lost, Step};
use proto::{AbsolutePath, Content, File, HardToReach, ListenPort, Priority, Settings, Status, TorrentInfo, Unavailable};

use crate::model::add;
use crate::model::settings::{SettingsSheet, Tab};
use crate::service::{AddRequest, Connection, DiskChange, MemoryService};
use crate::style::icon::Tint;
use crate::style::saved;
use crate::style::theme::{self, Theme};

use super::*;

/// A scene: its name, and what sets it up in a window `W`.
pub(crate) type Scene<W> = (&'static str, fn(&mut W));

/// The main window's scenes.
pub(crate) const MAIN: &[Scene<Phantom>] = &[
    ("demo", |s| {
        s.service = Box::new(demo_service());
        s.table.select("0");
    }),
    // The demo in Phantom Thieves, a link in the field so Add can
    // take it (#1012: only its button and its faces are its own so far).
    ("thieves", |s| {
        s.service = Box::new(demo_service());
        s.table.select("0");
        s.magnet = rune::TextEdit::new(NOBODY);
        in_thieves(&s.looks);
    }),
    // For a tour of a theme (`scripts/theme-tour.ts`): a torrent at most statuses, drives to move to, one of which has a
    // file of each torrent already, and a link that fails. In the second, a torrent's drive goes at 5 s and is back at 11.
    ("tour", |s| tour(s, every_status())),
    ("tour-drive", |s| {
        let gone = DiskChange::DestinationGone { id: 5, reason: Unavailable::DriveNotConnected { name: "MyDisk".into() } };
        tour(s, every_status().at(5.0, gone).at(11.0, DiskChange::DestinationBack { id: 5 }));
    }),
    // Jose's shop (#1324): the demo, and a list with nothing in it.
    ("jose", |s| {
        s.service = Box::new(demo_service());
        s.table.select("0");
        in_jose(&s.looks);
    }),
    ("jose-empty", |s| in_jose(&s.looks)),
    // Every status there is, on a disk short of space; 200 rows, to scroll.
    ("jose-statuses", |s| {
        listed(s, all_statuses());
        // One is moved, the next waits for it.
        model::moving::start(s, vec![7, 8], proto::AbsolutePath::new("/Users/me/Films").expect("absolute"));
        in_jose(&s.looks);
    }),
    ("jose-many", |s| {
        s.service = Box::new(many());
        s.table.select("3");
        in_jose(&s.looks);
    }),
    ("thieves-many", |s| {
        s.service = Box::new(many());
        s.table.select("3");
        in_thieves(&s.looks);
    }),
    // The pane's Files with one chosen, and its Info; a file being renamed; a link refused; a notice; no service.
    ("jose-details", |s| {
        s.service = Box::new(demo_service());
        s.table.select("4");
        s.pane.files.select("1");
        in_jose(&s.looks);
    }),
    ("jose-info-tab", |s| in_jose_too(s, "info-tab")),
    ("jose-file-rename", |s| in_jose_too(s, "file-in-folder-rename")),
    ("jose-add-note", |s| in_jose_too(s, "add-note")),
    // Its menus (#1324): a torrent's, then with Move to's submenu open.
    ("jose-row-menu", |s| {
        row_menu_scene(s, false);
        in_jose(&s.looks);
    }),
    ("jose-row-menu-move-to", |s| {
        row_menu_scene(s, true);
        in_jose(&s.looks);
    }),
    // The details title: a name too long for it, one typed over, and the same closed.
    ("jose-long-name", |s| in_jose_too(s, "long-name")),
    ("jose-rename", |s| in_jose_too(s, "rename")),
    ("jose-rename-closed", |s| in_jose_too(s, "rename-closed")),
    ("jose-add-failed", |s| in_jose_too(s, "add-failed")),
    // A checkbox, which only dialogs have.
    ("jose-clash", |s| in_jose_too(s, "clash-many")),
    // The bar's notices: a receipt, a warning, an error, three with an error among them, twenty-four.
    ("jose-notice-receipt", |s| {
        s.service = Box::new(demo_service());
        s.bar.tell(Notice::new(display::app::copied_magnet()));
        in_jose(&s.looks);
    }),
    ("jose-notice-warning", |s| {
        s.service = Box::new(demo_service());
        s.bar.tell(model::settings::reset_notice(&["app_icon".into()], "gui.json").expect("a reset"));
        in_jose(&s.looks);
    }),
    ("jose-notice-error", |s| in_jose_too(s, "add-failed")),
    ("jose-notice-mixed", |s| in_jose_too(s, "mixed")),
    ("jose-notice-many", |s| in_jose_too(s, "many-errors")),
    ("jose-lost", |s| {
        s.magnet = rune::TextEdit::new(NOBODY);
        in_jose_too(s, "lost");
    }),
    // Its dialogs (#1324), each of the app's.
    ("jose-clash", |s| in_jose_too(s, "clash")),
    ("jose-clashes", |s| in_jose_too(s, "clashes")),
    ("jose-clash-many", |s| in_jose_too(s, "clash-many")),
    ("jose-clash-another", |s| in_jose_too(s, "clash-another")),
    ("jose-clash-name-taken", |s| in_jose_too(s, "clash-name-taken")),
    ("jose-clash-long-path", |s| in_jose_too(s, "clash-long-path")),
    ("jose-resume-asks", |s| in_jose_too(s, "resume-asks")),
    ("jose-resume-asks-many", |s| in_jose_too(s, "resume-asks-many")),
    ("jose-open-many", |s| in_jose_too(s, "open-many")),
    ("jose-place-folders", |s| in_jose_too(s, "place-folders")),
    ("jose-clash-files", |s| in_jose_too(s, "clash-files")),
    ("jose-place-clash-many", |s| in_jose_too(s, "place-clash-many")),
    ("jose-folders-d", |s| in_jose_too(s, "folders-d")),
    // As the dialog's approved picture has it: Ubuntu moved into a folder that has it.
    ("jose-ubuntu-films", |s| {
        s.service = Box::new(moves().holding_all(format!("{ARCHIVE}/Films")));
        s.table.select("4");
        in_jose(&s.looks);
        model::moving::start(s, vec![1], archive("/Films"));
    }),
    // The same, opening a second in: for a clip.
    ("jose-ubuntu-films-opens", |s| {
        s.service = Box::new(moves().clashes_take(1.0).holding_all(format!("{ARCHIVE}/Films")));
        s.table.select("4");
        in_jose(&s.looks);
        model::moving::start(s, vec![1], archive("/Films"));
    }),
    // A name too long for the question's line, already where it goes.
    ("jose-long-name-clash", |s| {
        let long = t(5, LONG_ISO, Status::Seeding, 6100 * MIB, 6100 * MIB, 0, 0, 3);
        s.service = Box::new(moves().with_torrents(vec![long]).holding_all(format!("{ARCHIVE}/Films")));
        s.table.select("5");
        in_jose(&s.looks);
        model::moving::start(s, vec![5], archive("/Films"));
    }),
    // What floats in it (#1324). The bar's notices, which a press opens in its popover: one with its button, several with an
    // error among them, twenty-four, a receipt, a reason, a long name.
    ("jose-notice", |s| in_jose_too(s, "removed")),
    ("jose-notice-mixed", |s| in_jose_too(s, "mixed")),
    ("jose-notice-many", |s| in_jose_too(s, "many-errors")),
    ("jose-notice-plain", |s| {
        s.service = Box::new(demo_service());
        s.bar.tell(model::settings::reset_notice(&["app_icon".into()], "gui.json").expect("a reset"));
        in_jose(&s.looks);
    }),
    ("jose-notice-reason", |s| in_jose_too(s, "notice-delete-no-trash")),
    ("jose-notice-long", |s| {
        listed(s, demo_service());
        s.table.select("0");
        named_move_failed(s, LONG_NAME, "/Volumes/Backup/Films");
        in_jose(&s.looks);
    }),
    // The command palette: a filter, everything, nothing found, a command's choices.
    ("jose-palette", |s| in_jose_too(s, "palette-q-col")),
    ("jose-palette-all", |s| in_jose_too(s, "palette-empty")),
    ("jose-palette-none", |s| {
        palette_query(s, "zzz");
        in_jose(&s.looks);
    }),
    ("jose-palette-move", |s| in_jose_too(s, "palette-move-step")),
    ("jose-palette-sort", |s| in_jose_too(s, "palette-sort-step")), // What tooltips are about: long names, every status, a path in the pane.
    ("jose-names", |s| {
        s.service = Box::new(long_list());
        s.table.select("3");
        in_jose(&s.looks);
    }),
    // Phantom Thieves' rows coming and going (#1512), by name, so that one added lands among the others.
    ("thieves-rows", |s| {
        let mib = MIB;
        let more = [
            t(10, "Cosmos Laundromat (2015)", Status::Seeding, 900 * mib, 900 * mib, 0, 2 * mib, 5),
            t(11, "Elephants Dream (2006)", Status::Paused, 300 * mib, 850 * mib, 0, 0, 0),
            t(12, "Tears of Steel (2012)", Status::Downloading, 1400 * mib, 3300 * mib, 9 * mib, 0, 21),
            t(13, "Spring (2019)", Status::Checking, 500 * mib, 1100 * mib, 0, 0, 0),
        ];
        s.service = Box::new(demo_service().with_torrents(more.into()).adds_after(0.0, 0.0));
        s.table.set_sort("name", rune_kit::SortDir::Ascending);
        in_thieves(&s.looks);
    }), // Phantom Thieves' texts (#1012): long names, two scripts the ransom faces lack or half have, an
    // error, a file that's off.
    ("thieves-long-names", |s| {
        let mib = MIB;
        listed(
            s,
            MemoryService::new()
                .with_torrents(vec![
                    t(0, "debian-13.7.0-amd64-netinst.iso", Status::Downloading, 412 * mib, 756 * mib, 68 * mib, 0, 32),
                    t(
                        1,
                        "The Long Way Home (2011) Complete Series [1080p BluRay x265]",
                        Status::Seeding,
                        6100 * mib,
                        6100 * mib,
                        0,
                        3 * mib / 2,
                        7,
                    ),
                    t(4, "Big Buck Bunny (2008)", Status::Checking, 900 * mib, 1700 * mib, 0, 0, 18),
                    t(2, "Сезон 5 - Дорога домой", Status::Paused, 300 * mib, 1200 * mib, 0, 0, 0),
                    t(3, "シーズン6 - 長い道のり", Status::FetchingInfo, 0, 0, 0, 0, 0),
                    t(
                        5,
                        "Tears of Steel (2012)",
                        Status::Error { failure: proto::TorrentFailure::DiskFull },
                        200 * mib,
                        3300 * mib,
                        0,
                        0,
                        0,
                    ),
                ])
                .with_files(4, bunny_files()),
        );
        model::command(&mut *s.service, &[4], proto::TorrentCommand::SetPriority { files: vec![1], priority: Priority::Off });
        s.table.select("4");
        in_thieves(&s.looks);
    }), // `clashes` in Phantom Thieves (#1012): its checkbox is the style's.
    ("clashes-thieves", |s| {
        s.service = Box::new(moves());
        s.table.select("1");
        in_thieves(&s.looks);
        model::moving::start(s, vec![0, 1, 2], archive("/Clash"));
    }),
    // Phantom Thieves' dialogs (#1012): one file already there, 18 of them, Resume's, Open many.
    ("thieves-clash", |s| {
        s.service = Box::new(moves());
        s.table.select("1");
        in_thieves(&s.looks);
        model::moving::start(s, vec![1], archive("/Clash"));
    }),
    ("thieves-clash-many", |s| {
        s.service = Box::new(planet(moves().holding_all(format!("{ARCHIVE}/Series"))));
        s.table.select("5");
        in_thieves(&s.looks);
        model::moving::start(s, vec![5], archive("/Series"));
    }),
    ("thieves-replace", |s| {
        let all: Vec<usize> = (0..18).collect();
        listed(s, planet(demo_service()).with_not_its_own(5, &all));
        s.table.select("5");
        in_thieves(&s.looks);
        model::replacing::resume(s, &[5]);
    }),
    // Resume's question, which the service's answer to a Move closes: the Move's question beats it.
    ("thieves-answer", |s| {
        let all: Vec<usize> = (0..18).collect();
        listed(s, planet(moves().clashes_take(1.0)).with_not_its_own(5, &all));
        in_thieves(&s.looks);
        model::moving::start(s, vec![1], archive("/Clash"));
        model::replacing::resume(s, &[5]);
    }),
    ("thieves-open-many", |s| {
        s.service = Box::new(demo_service());
        in_thieves(&s.looks);
        s.open_many = Some(model::opening::OpenMany {
            what: model::opening::What::Torrents,
            items: (1..=12)
                .map(|n| model::opening::Item {
                    path: format!("/srv/Season/Episode {n}.mkv").into(),
                    of: Some(n),
                    unfinished: None,
                    how: platform::Show::Open,
                })
                .collect(),
        });
    }),
    // Phantom Thieves' Highlight (#1012) in its other shapes: a tab, a palette's items, a folder
    // browser's rows, the Files list's rows; in a release build, Phantom's.
    ("thieves-info-tab", |s| {
        s.service = Box::new(demo_service());
        s.table.select("4");
        s.prefs.set_tab(model::layout::PaneTab::Info);
        in_thieves(&s.looks);
    }),
    // Its menus (#1012): a torrent's, Move to's submenu open; and the main one, open on greyed items, on ticked
    // ones, and on a submenu's submenu.
    ("thieves-row-menu", |s| {
        row_menu_scene(s, true);
        in_thieves(&s.looks);
    }),
    ("thieves-main-menu-away", |s| {
        band_scene(s, "appmenu:close");
        s.service = Box::new(states());
        s.table.select("8");
        s.menu = menu::Menu::Open(menu::Open::Main);
        s.screen.main_menu = views::main_menu::Subs::at("Torrent");
        in_thieves(&s.looks);
    }),
    ("thieves-main-menu-columns", |s| {
        band_scene(s, "appmenu:close");
        s.menu = menu::Menu::Open(menu::Open::Main);
        s.screen.main_menu = views::main_menu::Subs::inside("View", "Columns");
        in_thieves(&s.looks);
    }),
    ("thieves-details", |s| {
        s.service = Box::new(demo_service());
        s.table.select("4");
        s.pane.files.select("1");
        in_thieves(&s.looks);
    }),
    ("thieves-palette", |s| {
        palette_query(s, "col");
        in_thieves(&s.looks);
    }),
    ("thieves-folders", |s| {
        deep(s);
        in_thieves(&s.looks);
    }),
    // Phantom Thieves with no service: the link field and the buttons off, with a link and empty.
    ("thieves-lost", |s| {
        s.magnet = rune::TextEdit::new(NOBODY);
        in_thieves(&s.looks);
        connection(s, Connection::Lost { why: Lost::DidNotStart, retry_at: Instant::now() });
    }),
    // `rename` and `rename-closed` in Phantom Thieves: the name's text where it was.
    ("thieves-rename", |s| {
        listed(s, demo_service());
        s.table.select("4");
        in_thieves(&s.looks);
        model::renaming::open(s, 4);
    }),
    ("thieves-rename-closed", |s| {
        listed(s, demo_service());
        s.table.select("4");
        in_thieves(&s.looks);
    }),
    // `rename-refused` in Phantom Thieves: the refused copy out at the field's upper left.
    ("thieves-rename-refused", |s| {
        listed(s, demo_service());
        s.table.select("1");
        model::follow_selection(&mut *s.service, &s.table, &s.torrents, &mut s.pane);
        in_thieves(&s.looks);
        model::renaming::open(s, 1);
        s.rename.field = rune::TextEdit::new("Ubuntu: Noble Numbat");
        s.rename.field.focused = true;
        model::renaming::submit(s);
    }),
    // What floats in Phantom Thieves (#1012): the notices' popover, and Add's refusal.
    ("thieves-notices", |s| {
        s.service = Box::new(demo_service());
        named_move_failed(s, LONG_NAME, "/Volumes/Backup/Films");
        named_move_failed(s, LONG_NAME_2, "/Volumes/Archive/Cartoons");
        s.bar.press();
        in_thieves(&s.looks);
    }),
    ("thieves-add-note", |s| {
        s.service = Box::new(demo_service());
        s.magnet = rune::TextEdit::new("hello");
        s.add_note = Some(model::AddNote::about(&s.magnet, display::torrents::link_problem(client::LinkProblem::NotALink)));
        in_thieves(&s.looks);
    }),
    ("thieves-lost-empty", |s| {
        in_thieves(&s.looks);
        connection(s, Connection::Lost { why: Lost::DidNotStart, retry_at: Instant::now() });
    }),
    // Persona 3 Reload (#12): a list longer than the window, the pane, a dialog, a menu,
    // the notices and the palette.
    ("reload", |s| {
        s.service = Box::new(long_list());
        in_reload(&s.looks);
    }),
    // Most statuses there are.
    ("reload-rows", |s| {
        s.service = Box::new(every_status());
        in_reload(&s.looks);
    }),
    // Sorted by name, one leaves from the middle after 3 seconds.
    ("reload-row-leaves", |s| {
        s.service = Box::new(long_list().at(3.0, DiskChange::RemovedByAnother(8)));
        model::sort_by(s, model::layout::Column::Name);
        in_reload(&s.looks);
    }),
    ("reload-details", |s| {
        s.service = Box::new(long_list());
        s.table.select("4");
        s.pane.files.select("1");
        in_reload(&s.looks);
    }),
    ("reload-folders", |s| {
        deep(s);
        in_reload(&s.looks);
    }),
    ("reload-dialog", |s| {
        s.service = Box::new(moves());
        s.table.select("1");
        in_reload(&s.looks);
        model::moving::start(s, vec![1], archive("/Clash"));
    }),
    // The same dialog, a second later: it opens once the window is there.
    ("reload-dialog-opens", |s| {
        s.service = Box::new(moves().clashes_take(1.0));
        s.table.select("1");
        in_reload(&s.looks);
        model::moving::start(s, vec![1], archive("/Clash"));
    }),
    ("reload-replace", |s| {
        let all: Vec<usize> = (0..18).collect();
        listed(s, planet(demo_service()).with_not_its_own(5, &all));
        s.table.select("5");
        in_reload(&s.looks);
        model::replacing::resume(s, &[5]);
    }),
    // Its other dialogs, a long name in one, and a new folder's name in the folder browser.
    ("reload-open-many", |s| in_reload_too(s, "open-many")),
    ("reload-resume-asks", |s| in_reload_too(s, "resume-asks")),
    ("reload-long-path", |s| in_reload_too(s, "clash-long-path")),
    ("reload-long-name", |s| {
        let name = "The.Long.Way.Home.2011.Complete.Series.Remastered.Extended.Directors.Cut.2160p.UHD.BluRay.Remux.HDR.DV.TrueHD.7.1.Atmos-ARCHIVE";
        let torrent = t(1, name, Status::Seeding, 6000 * MIB, 6000 * MIB, 0, 0, 0);
        s.service = Box::new(MemoryService::new().with_torrents(vec![torrent]).holding(format!("{ARCHIVE}/Clash")));
        s.table.select("1");
        in_reload(&s.looks);
        model::moving::start(s, vec![1], archive("/Clash"));
    }),
    // Letters the title's face hasn't, the system's in their place.
    ("reload-other-letters", |s| {
        s.service = Box::new(MemoryService::new().with_torrents(vec![t(
            1,
            "進撃の巨人 Сталкер (1979)",
            Status::Seeding,
            6000 * MIB,
            6000 * MIB,
            0,
            0,
            0,
        )]));
        s.table.select("1");
        in_reload(&s.looks);
    }),
    ("reload-new-folder", |s| in_reload_too(s, "place-new-folder")),
    ("reload-add-note", |s| in_reload_too(s, "add-note")),
    // The same of a text longer than its field, which ends before the sign.
    ("reload-add-long", |s| {
        s.service = Box::new(demo_service());
        s.magnet =
            rune::TextEdit::new("https://example.org/releases/2026/the-long-way-home/complete-series/remastered/extended-cut/download");
        s.add_note = Some(model::AddNote::about(&s.magnet, display::torrents::link_problem(client::LinkProblem::NotALink)));
        in_reload(&s.looks);
    }),
    // What a window says in its biggest words, and a file's name typed over in the pane's list.
    ("reload-empty", |s| in_reload(&s.looks)),
    ("reload-connecting", |s| in_reload_too(s, "connecting")),
    ("reload-lost", |s| in_reload_too(s, "lost")),
    // What has a sign or a tone of its own: the app updated, and a torrent's error in the pane.
    ("reload-outdated", |s| in_reload_too(s, "outdated")),
    ("reload-pane-error", |s| in_reload_too(s, "pane-error")),
    ("reload-fetching", |s| in_reload_too(s, "fetching")),
    ("reload-file-rename", |s| in_reload_too(s, "file-in-folder-rename")),
    ("reload-menu", |s| {
        row_menu_scene(s, true);
        in_reload(&s.looks);
    }),
    ("reload-notices", |s| {
        s.service = Box::new(short_of_space());
        s.bar.tell(model::settings::reset_notice(&["app_icon".into()], "gui.json").expect("a reset"));
        s.bar.tell(Notice::new("Added the torrent").with_text("Big Buck Bunny (2008)"));
        s.bar.press();
        in_reload(&s.looks);
    }),
    // The bar's notice while its popover is closed: one, several, and several with an error among them.
    ("reload-notice", |s| {
        s.service = Box::new(long_list());
        s.bar.tell(model::settings::reset_notice(&["app_icon".into()], "gui.json").expect("a reset"));
        in_reload(&s.looks);
    }),
    ("reload-notice-several", |s| {
        s.service = Box::new(long_list());
        s.bar.tell(model::settings::reset_notice(&["app_icon".into()], "gui.json").expect("a reset"));
        s.bar.tell(Notice::new("Added the torrent").with_text("Big Buck Bunny (2008)"));
        in_reload(&s.looks);
    }),
    ("reload-notice-error", |s| {
        s.service = Box::new(long_list());
        s.bar.tell(Notice::new("Added the torrent").with_text("Big Buck Bunny (2008)"));
        s.bar.tell(Notice::error("Couldn't rename the torrent"));
        in_reload(&s.looks);
    }),
    // The open notice: as low as it gets, with a long line, with a reason and buttons, one of many, and a low one before a
    // high one, for ›. A script opens the last two.
    ("reload-notice-low", |s| {
        s.service = Box::new(long_list());
        s.bar.tell(Notice::error("Couldn't rename the torrent"));
        s.bar.press();
        in_reload(&s.looks);
    }),
    ("reload-notice-long", |s| {
        s.service = Box::new(long_list());
        named_move_failed(s, LONG_NAME, "/Volumes/Backup/Films");
        s.bar.press();
        in_reload(&s.looks);
    }),
    ("reload-notice-reason", |s| {
        in_reload_too(s, "notice-delete-no-trash");
        s.bar.press();
    }),
    ("reload-notice-many", |s| in_reload_too(s, "many-errors")),
    ("reload-notice-next", |s| {
        in_reload_too(s, "notice-delete-no-trash");
        s.bar.tell(Notice::new("Added the torrent").with_text("Big Buck Bunny (2008)"));
    }),
    ("reload-palette", |s| {
        palette_query(s, "col");
        in_reload(&s.looks);
    }),
    // Nothing matches what's typed.
    ("reload-palette-none", |s| {
        palette_query(s, "zzz");
        in_reload(&s.looks);
    }),
    // All commands, to scroll.
    ("reload-palette-all", |s| {
        palette_query(s, "");
        in_reload(&s.looks);
    }),
    // Nothing selected; a selected torrent's details come 2 s after it's selected.
    ("slow-details", |s| s.service = Box::new(demo_service().details_after(2.0))),
    ("details", |s| {
        s.service = Box::new(demo_service());
        s.table.select("4");
        s.pane.files.select("1");
    }),
    // The Files list of a torrent of many files, with a Finder that can't start: headless runs
    // open nothing, so a double-click or Return that opens a file shows as the failure it tells.
    ("files-open", |s| {
        struct CantStart;
        impl platform::Desktop for CantStart {
            fn show(&mut self, _: &std::path::Path, _: platform::Show) -> Result<(), platform::ShowError> {
                Err(platform::ShowError::CantStart("No such application".into()))
            }
            fn exists(&self, _: &std::path::Path) -> bool {
                true
            }
        }
        s.service = Box::new(demo_service());
        s.desktop = Box::new(CantStart);
        s.table.select("4");
    }),
    // The Files list with all four priorities (#10): the first file High, the second Off, the third
    // Normal, the fourth Low. Only Off is muted. A script right-clicks a file for the menu (✓ on its
    // priority), or selects several first (no ✓ for a mix).
    ("files-priorities", |s| {
        priorities_demo(s);
    }),
    // The Files list with paths longer than its File column: cut in pairs of segments, the whole
    // path on disk on hover (#1250).
    ("files-long-path", |s| {
        s.service = Box::new(demo_service().with_files(4, long_files()));
        s.table.select("4");
    }),
    // Open with many torrents selected (more than 10): the dialog asks first.
    ("open-many", |s| {
        s.service = Box::new(demo_service());
        s.table.select("4");
        s.open_many = Some(model::opening::OpenMany {
            items: (0..12)
                .map(|i| model::opening::Item {
                    path: std::path::PathBuf::from(format!("/Users/me/Downloads/torrent-{i}")),
                    of: Some(i),
                    unfinished: None,
                    how: platform::Show::Open,
                })
                .collect(),
            what: model::opening::What::Torrents,
        });
    }),
    // The same for files.
    ("open-many-files", |s| {
        s.service = Box::new(demo_service());
        s.table.select("4");
        s.open_many = Some(model::opening::OpenMany {
            items: (0..300)
                .map(|i| model::opening::Item {
                    path: std::path::PathBuf::from(format!("/Users/me/Downloads/file-{i}")),
                    of: Some(4),
                    unfinished: None,
                    how: platform::Show::Open,
                })
                .collect(),
            what: model::opening::What::Files,
        });
    }),
    // A downloaded file set Off, then moved to the Trash (#276): it shows none of it, and its
    // menu (right-click it) offers no Move to Trash.
    ("trashed-off", |s| {
        s.service = Box::new(demo_service());
        s.table.select("4");
        s.pane.files.select("5");
        let off = proto::TorrentCommand::SetPriority { files: vec![5], priority: Priority::Off };
        model::command(&mut *s.service, &[4], off);
        model::command(&mut *s.service, &[4], proto::TorrentCommand::TrashFiles { files: vec![5] });
    }),
    // The window's layout (#33): a torrent in each status; the header's column menu open, Peers
    // hidden; a torrent of one file; the pane's divider dragged.
    ("states", |s| s.service = Box::new(states())),
    ("columns-menu", |s| {
        use model::layout::{Column, ColumnOrder};
        s.service = Box::new(states());
        let order = [Column::Name, Column::Status, Column::Progress, Column::Size, Column::Eta, Column::Down, Column::Up, Column::Peers];
        s.prefs.kept.order = ColumnOrder::try_from(order.to_vec()).expect("every column");
        s.prefs.toggle(model::layout::Column::Peers, &model::layout::Column::ALL);
        s.menu = menu::Menu::Open(menu::Open::Columns { at: Some((520.0, 70.0)) });
    }),
    ("single-file", |s| {
        s.service = Box::new(demo_service());
        s.table.select("0");
    }),
    // The band as Linux has it (`platform::band`), the window buttons where GNOME's
    // `button-layout` puts them: close alone at the right (GNOME's default), all three at the
    // right, all three at the left; the main menu open, and its Torrent menu. A still draws
    // no window buttons, only their room.
    ("band-linux", |s| band_scene(s, "appmenu:close")),
    ("band-linux-right", |s| band_scene(s, ":minimize,maximize,close")),
    ("band-linux-left", |s| band_scene(s, "close,minimize,maximize:")),
    // Where the system keeps its frame (KDE, sway, X11): none of the window buttons in the band.
    ("band-linux-system", |s| {
        band_scene(s, "appmenu:close");
        s.frame = Box::new(platform::band::Still::system());
    }),
    ("main-menu", |s| {
        band_scene(s, "appmenu:close");
        s.menu = menu::Menu::Open(menu::Open::Main);
    }),
    // Its Window menu while Settings is open: Phantom and Settings.
    ("main-menu-window", |s| {
        band_scene(s, "appmenu:close");
        s.settings_told.shown = true;
        s.menu = menu::Menu::Open(menu::Open::Main);
        s.screen.main_menu = views::main_menu::Subs::at("Window");
    }),
    ("main-menu-file", |s| {
        band_scene(s, "appmenu:close");
        s.menu = menu::Menu::Open(menu::Open::Main);
        s.screen.main_menu = views::main_menu::Subs::at("File");
    }),
    ("main-menu-torrent", |s| {
        band_scene(s, "appmenu:close");
        s.menu = menu::Menu::Open(menu::Open::Main);
        s.screen.main_menu = views::main_menu::Subs::at("Torrent");
    }),
    // Its Torrent ▸ for a torrent whose destination is away: what can't be done greyed, each saying
    // why in its tip (hover one with a script).
    ("main-menu-torrent-away", |s| {
        band_scene(s, "appmenu:close");
        s.service = Box::new(states());
        s.table.select("8");
        s.menu = menu::Menu::Open(menu::Open::Main);
        s.screen.main_menu = views::main_menu::Subs::at("Torrent");
    }),
    // The same, a press on a greyed item having shown its reason (#87).
    ("main-menu-torrent-away-why", |s| {
        band_scene(s, "appmenu:close");
        s.service = Box::new(states());
        s.table.select("8");
        s.menu = menu::Menu::Open(menu::Open::Main);
        s.screen.main_menu = views::main_menu::Subs::at("Torrent");
        s.screen.menu_off = Some(crate::commands::OnTorrents::MoveTo.spec().id.to_owned());
    }),
    // Its View ▸, with the zoom items (#1018): at Phantom's bottom, 75%, Zoom Out is greyed.
    // Edit ▸ Undo after a priority change (#1032): a step of its own on the stack, named.
    ("main-menu-edit-priority", |s| {
        bunny(s, demo_service(), 0);
        model::command(&mut *s.service, &[4], proto::TorrentCommand::SetPriority { files: vec![0], priority: Priority::Off });
        for incoming in s.service.poll(0.1) {
            if let Incoming::Live(live) = incoming {
                s.apply(live);
            }
        }
        s.frame = Box::new(platform::band::Still::gnome("appmenu:close"));
        s.menu = menu::Menu::Open(menu::Open::Main);
        s.screen.main_menu = views::main_menu::Subs::at("Edit");
    }),
    ("main-menu-view", |s| {
        band_scene(s, "appmenu:close");
        s.menu = menu::Menu::Open(menu::Open::Main);
        s.screen.main_menu = views::main_menu::Subs::at("View");
    }),
    // Its View ▸ Columns: a ✓ by each column shown.
    ("main-menu-columns", |s| {
        band_scene(s, "appmenu:close");
        s.menu = menu::Menu::Open(menu::Open::Main);
        s.screen.main_menu = views::main_menu::Subs::inside("View", "Columns");
    }),
    // The window (#33): a torrent in an error, at a seeding limit; a list of two torrents, one of many
    // files, the pane taking the room; the Info tab; the columns in another order.
    ("pane-error", |s| {
        s.service = Box::new(states());
        s.table.select("5");
    }),
    ("pane-limit", |s| {
        s.service = Box::new(states());
        s.table.select("6");
    }),
    // The row toggles (a paused one hovered by a script; one in an error; and a disabled
    // one, selected, at the end: the service lists neither Pause nor Resume for a torrent
    // whose info couldn't be fetched); the Info tab of a torrent at a seeding limit.
    ("toggles", |s| {
        let failure = proto::TorrentFailure::FetchFailed { detail: "no peers".into() };
        s.service = Box::new(states().with_torrents(vec![t(10, "Sintel (2010)", Status::Error { failure }, 0, 0, 0, 0, 0)]));
        s.table.select("10");
    }),
    ("info-limit", |s| {
        let ratio = proto::Ratio::new(200).expect("a ratio");
        let done = TorrentInfo {
            uploaded_bytes: 3800 * MIB,
            ..t(
                6,
                "Cosmos Laundromat (2015)",
                Status::Done { reached: Some(proto::Reached::Ratio(ratio)) },
                1900 * MIB,
                1900 * MIB,
                0,
                0,
                0,
            )
        };
        s.service = Box::new(few_rows().with_torrents(vec![done]));
        s.table.select("6");
        s.prefs.set_tab(model::layout::PaneTab::Info);
    }),
    // A long name and path: shortened in the middle, whole on hover.
    ("long-name", |s| {
        s.service = Box::new(
                few_rows()
                    .with_torrents(vec![TorrentInfo {
                        uploaded_bytes: 960 * MIB,
                        ..t(
                            5,
                            "Big Buck Bunny (2008) 4K 60 fps, the Blender Open Movie Complete Edition, Director's Cut with Commentary and Behind the Scenes, Extended Edition.mkv",
                            Status::Downloading,
                            0,
                            0,
                            24 * MIB,
                            0,
                            18,
                        )
                    }])
                    .with_files(5, few_rows_files()),
            );
        s.table.select("5");
    }),
    // Big Buck Bunny on a volume of the person's (`/Volumes/Archive`, `/media/<me>/Archive`): the details
    // header reads the volume's name after a drive glyph, the whole path on hover (#1250).
    ("volume-path", |s| {
        s.service = Box::new(demo_service().with_destination(4, on_a_volume("Films and series")));
        s.table.select("4");
    }),
    ("few-rows", |s| {
        s.service = Box::new(few_rows());
        s.table.select("4");
    }),
    ("info-tab", |s| {
        s.service = Box::new(demo_service());
        s.table.select("4");
        s.prefs.set_tab(model::layout::PaneTab::Info);
    }),
    ("columns-reordered", |s| {
        use model::layout::{Column, ColumnOrder};
        s.service = Box::new(demo_service());
        let order = [Column::Name, Column::Status, Column::Progress, Column::Size, Column::Eta, Column::Down, Column::Up, Column::Peers];
        s.prefs.kept.order = ColumnOrder::try_from(order.to_vec()).expect("every column");
    }),
    // A torrent's files, with the Accent changed in both Appearances (#417).
    ("colors-accent", |s| {
        s.service = Box::new(demo_service());
        s.table.select("4");
        s.pane.files.select("1");
        for (half, hex) in [(theme::Appearance::Light, "#c2410c"), (theme::Appearance::Dark, "#fb923c")] {
            let mut look = s.looks.borrow().theme().get(half).clone();
            look.settings.set("accent", style::setting::Value::Color(style::setting::Rgb::parse(hex, style::setting::Space::Srgb)));
            s.looks.borrow_mut().set(half, look);
        }
    }),
    ("pane-dragged", |s| {
        s.service = Box::new(demo_service());
        s.table.select("4");
        s.prefs.kept.pane_height = Some(330.0);
    }),
    ("fetching", |s| {
        s.service = Box::new(demo_service());
        s.table.select("3");
    }),
    // A file too big for its drive (FAT32's 4 GiB, #1157): it says so in the Files list, and the rest downloads.
    ("too-big", |s| {
        let mut files = bunny_files();
        files[1] = File { priority: Priority::Normal, too_big: Some(u64::from(u32::MAX)), ..files[1].clone() };
        s.service = Box::new(demo_service().with_files(4, files));
        s.table.select("4");
    }),
    ("missing", |s| {
        s.service = Box::new(demo_service().with_missing(4, &[0]));
        s.table.select("4");
    }),
    // Its files don't match (#374): the person's own at one file's path, another gone. Right-click its
    // row (a script): its menu has no Replace.
    ("dont-match", |s| {
        listed(s, dont_match());
        s.table.select("4");
    }),
    // The same with another torrent of that name listed at its place, complete, whose own the
    // interview is: Replace sent to it is refused naming it (#374).
    ("dont-match-used-by", |s| {
        let copy = t(5, "Big Buck Bunny (2008)", Status::Seeding, 0, 0, 0, 0, 0);
        let whole =
            bunny_files().into_iter().map(|f| File { progress_bytes: Some(f.size_bytes), priority: Priority::Normal, ..f }).collect();
        listed(s, demo_service().with_torrents(vec![copy]).with_files(5, whole).with_not_its_own(4, &[2]));
        s.table.select("4");
    }),
    // The same, its row menu open: no Replace in it (the clash dialog and Resume's ask are its ways in).
    ("dont-match-row-menu", |s| {
        listed(s, dont_match());
        s.table.select("4");
        s.mounted.offer(commands::OnTorrents::ALL);
        overlay::open_menu(s, menu::Open::Row { id: 4, at: (240.0, 110.0) });
    }),
    // Resume at Files don't match asks (rule 4): the person's copy of Big Buck Bunny's interview is at its path.
    ("resume-asks", |s| {
        listed(s, dont_match());
        s.table.select("4");
        model::replacing::resume(s, &[4]);
    }),
    // The same with the person's files deep in long folders: each path cut in pairs of
    // segments, the whole path on hover (#1250).
    ("resume-asks-long", |s| {
        let files = long_files();
        listed(s, demo_service().with_files(4, files).with_not_its_own(4, &[0, 1, 2, 3]));
        s.table.select("4");
        model::replacing::resume(s, &[4]);
    }),
    // The same for three torrents: "· 1 of 3" and "Apply to the remaining 2".
    ("resume-asks-several", |s| {
        let lone = |id| File {
            original: None,
            index: 0,
            path: format!("Lecture {id}.mkv").into(),
            size_bytes: 300 * MIB,
            progress_bytes: Some(0),
            priority: Priority::Normal,
            missing: false,
            mismatched: false,
            on_disk: false,
            too_big: None,
        };
        let more = |id, name: &str| t(id, name, Status::Seeding, 0, 0, 0, 0, 0);
        let service = demo_service().with_torrents(vec![more(5, "Lecture 5"), more(6, "Lecture 6")]).with_not_its_own(4, &[2]);
        let service = [5, 6].into_iter().fold(service, |service, id| service.with_files(id, vec![lone(id)]).with_not_its_own(id, &[0]));
        listed(s, service);
        s.table.select("4");
        model::replacing::resume(s, &[4, 5, 6]);
    }),
    // A piece shared by two files (16 KiB pieces): README.txt, edited, doesn't match, and the piece it
    // shares with Chapter 1 is charged to it alone (#912): Chapter 1 is only short of that piece.
    ("shared-changed", |s| {
        let mut files = field_notes_files();
        files[0].priority = Priority::Normal;
        files[1].progress_bytes = Some(32 * 1024);
        let notes = t(7, "Field notes", Status::Seeding, 0, 0, 0, 0, 0);
        listed(s, MemoryService::new().with_torrents(vec![notes]).with_files(7, files).with_not_its_own(7, &[0]));
        s.table.select("7");
        s.pane.files.select("1");
    }),
    // Scenario 1 (#912): README.txt set Off and edited. Its torrent's file is a stub in Phantom's
    // folder, where its part of the piece it shares with Chapter 1 downloads again: Chapter 1 is
    // complete, README.txt is Off with no error, and the person's edit stays at its path.
    ("shared-off-edited", |s| {
        let mut files = field_notes_files();
        files[0].on_disk = false;
        let notes = t(7, "Field notes", Status::Seeding, 0, 0, 0, 0, 0);
        listed(s, MemoryService::new().with_torrents(vec![notes]).with_files(7, files).stalled());
        s.table.select("7");
        s.pane.files.select("1");
    }),
    // The same, notes/todo.txt moved to the Trash: the piece it shares with notes/ideas.txt goes
    // with it, so ideas.txt is short of that piece's part, though all its bytes are on disk.
    ("shared-trashed", |s| {
        let mut files = field_notes_files();
        files[0].priority = Priority::Normal;
        files[3] = File { progress_bytes: Some(103 * 1024), ..files[3].clone() };
        let notes = t(7, "Field notes", Status::Downloading, 0, 0, 0, 0, 0);
        listed(s, MemoryService::new().with_torrents(vec![notes]).with_files(7, files).stalled());
        model::command(&mut *s.service, &[7], proto::TorrentCommand::TrashFiles { files: vec![4] });
        s.table.select("7");
        s.pane.files.select("3");
    }),
    // Scenario 2, once a peer sent that piece: todo.txt's part of it went into its stub, so ideas.txt
    // is complete and todo.txt stays gone (Off, nothing at its path).
    ("shared-trashed-got", |s| {
        let mut files = field_notes_files();
        files[0].priority = Priority::Normal;
        files[4] = File { priority: Priority::Off, progress_bytes: Some(0), on_disk: false, ..files[4].clone() };
        let notes = t(7, "Field notes", Status::Seeding, 0, 0, 0, 0, 0);
        listed(s, MemoryService::new().with_torrents(vec![notes]).with_files(7, files).stalled());
        s.table.select("7");
        s.pane.files.select("3");
    }),
    // The same, ☰ ▸ Torrent open.
    ("dont-match-main-menu-torrent", |s| {
        band_scene(s, "appmenu:close");
        listed(s, dont_match());
        s.table.select("4");
        s.menu = menu::Menu::Open(menu::Open::Main);
        s.screen.main_menu = views::main_menu::Subs::at("Torrent");
    }),
    ("unavailable", |s| {
        let reason = Unavailable::DriveNotConnected { name: "MyDisk".into() };
        s.service = Box::new(demo_service().at(0.0, DiskChange::DestinationGone { id: 4, reason }));
        s.table.select("4");
    }),
    // #1267: at a start, a torrent whose drive hasn't answered yet, before the fix (Can't open the folder) and after.
    ("slow-drive-before", |s| {
        let path = AbsolutePath::new("/Users/me/Downloads").unwrap();
        let reason = Unavailable::CantOpen { path };
        s.service = Box::new(demo_service().at(0.0, DiskChange::DestinationGone { id: 4, reason }));
        s.table.select("4");
    }),
    ("slow-drive-after", |s| {
        let reason = Unavailable::WaitingForDrive;
        s.service = Box::new(demo_service().at(0.0, DiskChange::DestinationGone { id: 4, reason }));
        s.table.select("4");
    }),
    ("destination-back", |s| {
        let reason = Unavailable::DriveNotConnected { name: "MyDisk".into() };
        let back = DiskChange::DestinationBack { id: 4 };
        s.service = Box::new(demo_service().at(0.0, DiskChange::DestinationGone { id: 4, reason }).at(2.0, back));
        s.table.select("4");
    }),
    // The missing file is put back 2 s in: checked, then running again, as with the real service.
    ("put-back", |s| {
        let back = DiskChange::FilesPutBack { id: 4, files: vec![0] };
        s.service = Box::new(demo_service().with_missing(4, &[0]).at(2.0, back));
        s.table.select("4");
    }),
    // A check under way (it takes a second): right-click it for Cancel check.
    ("checking", |s| {
        let checking = t(5, "Sintel (2010) 4K", Status::Checking, 0, 3400 * MIB, 0, 0, 0);
        s.service = Box::new(demo_service().with_torrents(vec![checking]));
        s.table.select("5");
    }),
    // Its check was cancelled.
    ("unchecked", |s| {
        let unchecked = t(5, "Sintel (2010) 4K", Status::Unchecked, 0, 3400 * MIB, 0, 0, 0);
        s.service = Box::new(demo_service().with_torrents(vec![unchecked]));
        s.table.select("5");
    }),
    // Every halted status, a row each, below a Paused one (ADR 0015, rule 3): "—" for its progress,
    // Phantom's bar empty at Unchecked and full in the error colour at the rest. The Missing files one
    // is selected: every file of it shows "—" too, the missing one flagged.
    ("halted", |s| {
        listed(s, halted());
        s.table.select("4");
    }),
    ("error", |s| {
        let failure = proto::TorrentFailure::DiskFull;
        let failed = t(5, "Tears of Steel (2012)", Status::Error { failure }, 210 * MIB, 3400 * MIB, 0, 0, 0);
        s.service = Box::new(demo_service().with_torrents(vec![failed]));
        s.table.select("5");
    }),
    // Rename (#331) of Big Buck Bunny, a folder of files: `rename` has its field open, the
    // name selected; `renamed` shows it renamed, its details its original name;
    // `rename-refused` a name a file can't have for Ubuntu's (a row in sight at the smallest
    // window), said in a tooltip under the field. `renames` is the demo as it is, for a
    // script to rename one in.
    ("renames", |s| {
        s.service = Box::new(demo_service());
        s.table.select("4");
    }),
    ("rename", |s| {
        listed(s, demo_service());
        s.table.select("4");
        model::renaming::open(s, 4);
    }),
    // `rename` and `rename-long` before Rename… is pressed: their stills, laid over the open ones, show
    // that nothing moves when the field opens.
    ("rename-closed", |s| {
        listed(s, demo_service());
        s.table.select("4");
    }),
    // A torrent of one file: the part before its extension selected.
    ("rename-file", |s| {
        let iso = File {
            original: None,
            index: 0,
            path: "debian-13.7.0-amd64-netinst.iso".into(),
            size_bytes: 756 * MIB,
            progress_bytes: Some(412 * MIB),
            priority: Priority::Normal,
            missing: false,
            mismatched: false,
            on_disk: false,
            too_big: None,
        };
        listed(s, demo_service().with_files(0, vec![iso]));
        s.table.select("0");
        model::follow_selection(&mut *s.service, &s.table, &s.torrents, &mut s.pane);
        for incoming in s.service.poll(0.1) {
            if let Incoming::Live(live) = incoming {
                s.apply(live);
            }
        }
        model::renaming::open(s, 0);
    }),
    ("renamed", |s| {
        listed(s, demo_service());
        s.table.select("4");
        let name = proto::FileName::new("Big Buck Bunny (Director's Cut)").expect("a name");
        model::rename(s, 4, name);
    }),
    // Step 5: a Rename into a name the person's folder has asks as a Move does, in Move's clash
    // dialog (`rename-clash`, PR 1b); an Unchecked torrent, whose Move to… is off
    // until a Check: moved with another, it's skipped, and the notice says why (`move-unchecked`).
    ("rename-clash", |s| {
        let taken = std::path::Path::new("/Users/me/Downloads").join("Big Buck Bunny (Live)");
        listed(s, demo_service().taken_on_disk(taken));
        s.table.select("4");
        model::rename(s, 4, proto::FileName::new("Big Buck Bunny (Live)").expect("a name"));
    }),
    ("move-unchecked", |s| {
        let unchecked = t(9, "Elephants Dream (2006)", Status::Unchecked, 0, 1100 * MIB, 0, 0, 0);
        listed(s, demo_service().with_torrents(vec![unchecked]));
        s.table.select("9");
        model::moving::start(s, vec![4, 9], archive(""));
    }),
    // The same while it's checked from Unchecked, the person's first Check or Phantom's own after an
    // undo (rule 5, #843): refused as being checked (`move-checking`).
    ("move-checking", |s| {
        let checking = t(9, "Elephants Dream (2006)", Status::Checking, 0, 1100 * MIB, 0, 0, 0);
        listed(s, demo_service().with_torrents(vec![checking]));
        s.table.select("9");
        model::moving::start(s, vec![4, 9], archive(""));
    }),
    ("rename-refused", |s| {
        listed(s, demo_service());
        s.table.select("1");
        model::follow_selection(&mut *s.service, &s.table, &s.torrents, &mut s.pane);
        model::renaming::open(s, 1);
        s.rename.field = rune::TextEdit::new("Ubuntu: Noble Numbat");
        s.rename.field.focused = true;
        model::renaming::submit(s);
    }),
    // Move to Folder… and Rename… of files (#358), in Big Buck Bunny's Files list: `place-menu` poster.jpg
    // selected, for a script to open its file menu; `place-folders` the list of its folders, Making of chosen;
    // `place-new-folder` New Folder…'s field for it; `place-rename` poster.jpg's field,
    // its name selected; `place-refused` English.srt renamed to Deutsch.srt, said under the field;
    // `place-moving` the row Moving while poster.jpg goes into Artwork (`--at 0.5`); `place-clash`
    // something of the person's at Artwork/poster.jpg (`--at 0.5`); `placed` poster.jpg in
    // Artwork, for a script to rest the pointer on for its original path.
    ("place-menu", |s| bunny(s, demo_service(), 7)),
    ("place-folders", |s| {
        bunny(s, demo_service(), 7);
        model::placing::open_folders(s);
        model::placing::choose(s, 1);
    }),
    // `place-folders-disk` (#1331): Extras and haha, folders the person made in it, among its own (`--at 0.5`).
    ("place-folders-disk", |s| {
        let at = "/Users/me/Downloads/Big Buck Bunny (2008)";
        let service = demo_service()
            .folder_on_disk(format!("{at}/haha"))
            .taken_on_disk(format!("{at}/haha/notes.txt"))
            .taken_on_disk(format!("{at}/Extras/Trailer.mp4"))
            .taken_on_disk(format!("{at}/Extras/Stills/01.png"));
        bunny(s, service, 7);
        model::placing::open_folders(s);
    }),
    ("place-new-folder", |s| {
        bunny(s, demo_service(), 7);
        model::placing::open_folders(s);
        model::placing::new_folder(s);
        if let Some((field, _)) = s.placing.folders.as_mut().and_then(|f| f.naming.as_mut()) {
            *field = rune::TextEdit::new("Artwork");
            field.focused = true;
        }
    }),
    // Move to Folder…'s browser (#87) in a season pack of 120 folders, six levels deep: a the torrent's own
    // folder, as it opens; b three levels in with a row picked; c six levels in; d New Folder… in a deep
    // folder; e a folder with no folders in it.
    ("folders-a", |s| deep(s)),
    ("folders-b", |s| {
        deep(s);
        model::placing::choose_path(s, "Season 3 - Crossroads/Extras/Subs");
        if let Some(f) = s.placing.folders.as_mut() {
            f.cursor = Some(f.chosen + 1);
        }
    }),
    ("folders-c", |s| {
        deep(s);
        model::placing::choose_path(
            s,
            "Season 4 - The Winter Campaign (Director's Cut, Extended Edition)/Extras/Subs/en/Forced/Signs and Songs",
        );
    }),
    ("folders-d", |s| {
        deep(s);
        model::placing::choose_path(s, "Season 4 - The Winter Campaign (Director's Cut, Extended Edition)/Extras/Subs/en");
        model::placing::new_folder(s);
        if let Some((field, _)) = s.placing.folders.as_mut().and_then(|f| f.naming.as_mut()) {
            *field = rune::TextEdit::new("Commentary in Español (Latinoamérica)");
            field.focused = true;
        }
    }),
    ("folders-e", |s| {
        deep(s);
        model::placing::choose_path(s, "Season 2 - Into the Dark/Episodes");
    }),
    ("place-rename", |s| {
        bunny(s, demo_service(), 7);
        model::placing::open_rename(s);
    }),
    // A file in a folder: before Rename… (for a script), its field open, and open with another row chosen, as after
    // a refused name and a click there; `file-rename-long` one in a folder with a very long name.
    ("file-renames", |s| bunny(s, demo_service(), 2)),
    ("thieves-file-renames", |s| {
        bunny(s, demo_service(), 2);
        in_thieves(&s.looks);
    }),
    ("file-in-folder-rename", |s| {
        bunny(s, demo_service(), 2);
        model::placing::open_rename(s);
    }),
    ("thieves-file-in-folder-rename", |s| {
        bunny(s, demo_service(), 2);
        in_thieves(&s.looks);
        model::placing::open_rename(s);
    }),
    ("file-rename-unchosen", unchosen_rename),
    ("thieves-file-rename-unchosen", |s| {
        unchosen_rename(s);
        in_thieves(&s.looks);
    }),
    ("file-rename-long", long_folder_rename),
    ("thieves-file-rename-long", |s| {
        long_folder_rename(s);
        in_thieves(&s.looks);
    }),
    ("place-refused", |s| {
        bunny(s, demo_service(), 5);
        model::placing::open_rename(s);
        if let Some(r) = s.placing.rename.as_mut() {
            r.field = rune::TextEdit::new("Deutsch.srt");
            r.field.focused = true;
        }
        model::placing::submit_rename(s);
    }),
    // `place-phantoms`: a file renamed to Phantom's own folder's name, refused under the field.
    ("place-phantoms", |s| {
        bunny(s, demo_service(), 5);
        model::placing::open_rename(s);
        if let Some(r) = s.placing.rename.as_mut() {
            r.field = rune::TextEdit::new(".phantom");
            r.field.focused = true;
        }
        model::placing::submit_rename(s);
    }),
    ("place-moving", |s| {
        bunny(s, demo_service().moves_take(60.0), 7);
        let to = proto::FilePath::new("Artwork/poster.jpg").expect("a path");
        model::moving::place_files(s, 4, std::collections::BTreeMap::from([(7, to)]));
    }),
    ("place-clash", |s| {
        let taken = std::path::Path::new("/Users/me/Downloads/Big Buck Bunny (2008)/Artwork/poster.jpg");
        bunny(s, demo_service().taken_on_disk(taken), 7);
        let to = proto::FilePath::new("Artwork/poster.jpg").expect("a path");
        model::moving::place_files(s, 4, std::collections::BTreeMap::from([(7, to)]));
    }),
    // A Place's clash dialog: `place-clash-names` Deutsch.srt and English.srt going into Making of, both
    // names taken; `place-clash-rename` the Rename… of English.srt to
    // Spanish.srt, taken; `place-clash-many` every file going into Artwork, each name taken.
    ("place-clash-names", |s| {
        let at = |name: &str| std::path::PathBuf::from(format!("/Users/me/Downloads/Big Buck Bunny (2008)/Making of/{name}"));
        let taken = demo_service().taken_on_disk(at("Deutsch.srt")).taken_on_disk(at("English.srt")).taken_on_disk(at("English (2).srt"));
        bunny(s, taken, 4);
        let to = ["Deutsch.srt", "English.srt"]
            .iter()
            .enumerate()
            .map(|(i, n)| (4 + i, proto::FilePath::new(format!("Making of/{n}")).expect("a path")));
        model::moving::place_files(s, 4, to.collect());
    }),
    ("place-clash-rename", |s| {
        let taken = std::path::Path::new("/Users/me/Downloads/Big Buck Bunny (2008)/Subtitles/Spanish.srt");
        bunny(s, demo_service().taken_on_disk(taken), 5);
        let to = proto::FilePath::new("Subtitles/Spanish.srt").expect("a path");
        model::moving::place_files(s, 4, std::collections::BTreeMap::from([(5, to)]));
    }),
    ("place-clash-many", |s| {
        let mut service = demo_service();
        let mut to = std::collections::BTreeMap::new();
        for f in bunny_files() {
            let name = f.path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            service = service.taken_on_disk(std::path::PathBuf::from(format!("/Users/me/Downloads/Big Buck Bunny (2008)/Artwork/{name}")));
            to.insert(f.index, proto::FilePath::new(format!("Artwork/{name}")).expect("a path"));
        }
        bunny(s, service, 0);
        model::moving::place_files(s, 4, to);
    }),
    ("placed", |s| {
        let mut files = bunny_files();
        files[7].path = "Artwork/poster.jpg".into();
        files[7].original = Some("poster.jpg".into());
        bunny(s, demo_service().with_files(4, files), 7);
    }),
    // Moves (#24): each takes 3 s; into Clash a file of each is already, into Full the disk fills
    // halfway. `moving` has one under way, `clash` its dialog open, `move-failed` the error.
    ("moves", |s| s.service = Box::new(moves())),
    ("moving", |s| {
        s.service = Box::new(moves());
        s.table.select("1");
        model::moving::start(s, vec![1], archive(""));
    }),
    ("clash", |s| {
        s.service = Box::new(moves());
        s.table.select("1");
        model::moving::start(s, vec![1], archive("/Clash"));
    }),
    // One conflict at a time (#1332): a Move of 18 files that are all there already ("· 1 of 18"), and
    // the same torrent's Resume, all 18 the person's own. A script answers them.
    ("clash-many", |s| {
        s.service = Box::new(planet(moves().holding_all(format!("{ARCHIVE}/Series"))));
        s.table.select("5");
        model::moving::start(s, vec![5], archive("/Series"));
    }),
    ("resume-asks-many", |s| {
        let all: Vec<usize> = (0..18).collect();
        listed(s, planet(demo_service()).with_not_its_own(5, &all));
        s.table.select("5");
        model::replacing::resume(s, &[5]);
    }),
    // `clash` where "Ubuntu Noble.iso" is taken too: a script presses Rename… and types that
    // name, and the dialog asks again about it.
    ("clash-name-taken", |s| {
        s.service = Box::new(moves().taken_on_disk(format!("{ARCHIVE}/Clash/Ubuntu Noble.iso")));
        s.table.select("1");
        model::moving::start(s, vec![1], archive("/Clash"));
    }),
    ("move-failed", |s| {
        s.service = Box::new(moves().moves_take(0.0));
        s.table.select("1");
        model::moving::start(s, vec![1], archive("/Full"));
    }),
    // Moves of three torrents (#270): the first under way, the others Waiting to move.
    ("moves-several", |s| {
        s.service = Box::new(moves());
        s.table.select("1");
        model::moving::start(s, vec![0, 1, 2], archive(""));
    }),
    // The same into a folder holding a file of each: the first one's dialog, asking to apply its
    // answer to the remaining two.
    ("clashes", |s| {
        s.service = Box::new(moves());
        s.table.select("1");
        model::moving::start(s, vec![0, 1, 2], archive("/Clash"));
    }),
    // Two Moves started one after the other, each with a clash (#788): the first's dialog, then
    // the second's once it's answered.
    ("clashes-queued", |s| {
        s.service = Box::new(moves());
        s.table.select("1");
        model::moving::start(s, vec![1], archive("/Clash"));
        model::moving::start(s, vec![2], archive("/Clash"));
    }),
    // The palette opened while the service checks a Move's clashes, which takes a second
    // (#788): the answer closes the palette and its dialog asks.
    ("clash-waits", |s| {
        s.service = Box::new(moves().clashes_take(1.0));
        s.table.select("1");
        model::moving::start(s, vec![1], archive("/Clash"));
        model::palette::open(s);
    }),
    // A Move into a folder where another torrent of the same name keeps its files (#270): the
    // dialog offers only Show in list, Cancel and Rename…, and says where it keeps them.
    ("clash-another", |s| {
        let ubuntu = t(5, "ubuntu-24.04.3-desktop-amd64.iso", Status::Seeding, 6100 * MIB, 6100 * MIB, 0, 0, 2);
        s.service = Box::new(moves().with_torrents(vec![ubuntu]).kept_in(5, format!("{ARCHIVE}/Isos")));
        s.table.select("1");
        model::moving::start(s, vec![1], archive("/Isos"));
    }),
    // Three torrents, one of them still fetching its info: two move, and the notice lists the one that can't.
    ("moved-some", |s| {
        s.service = Box::new(moves().moves_take(0.0));
        s.table.select("1");
        model::moving::start(s, vec![0, 3, 4], archive(""));
    }),
    // Rename… on a name longer than the header's room for it (it scrolls inside the field,
    // as wide as the header's name may be), a clash of several files, the Add tooltip, a
    // refused add as a notice, and Move to ▸ with recent folders in the palette
    // (`moves-recent`, for a script to open the row menu's).
    ("rename-long", |s| {
        let iso = File {
            original: None,
            index: 0,
            path: LONG_ISO.into(),
            size_bytes: 6100 * MIB,
            progress_bytes: Some(6100 * MIB),
            priority: Priority::Normal,
            missing: false,
            mismatched: false,
            on_disk: false,
            too_big: None,
        };
        let long = t(5, LONG_ISO, Status::Seeding, 6100 * MIB, 6100 * MIB, 0, 0, 3);
        listed(s, demo_service().with_torrents(vec![long]).with_files(5, vec![iso]));
        s.table.select("5");
        model::follow_selection(&mut *s.service, &s.table, &s.torrents, &mut s.pane);
        for incoming in s.service.poll(0.1) {
            if let Incoming::Live(live) = incoming {
                s.apply(live);
            }
        }
        model::renaming::open(s, 5);
    }),
    ("rename-long-closed", |s| {
        let iso = File {
            original: None,
            index: 0,
            path: LONG_ISO.into(),
            size_bytes: 6100 * MIB,
            progress_bytes: Some(6100 * MIB),
            priority: Priority::Normal,
            missing: false,
            mismatched: false,
            on_disk: false,
            too_big: None,
        };
        let long = t(5, LONG_ISO, Status::Seeding, 6100 * MIB, 6100 * MIB, 0, 0, 3);
        listed(s, demo_service().with_torrents(vec![long]).with_files(5, vec![iso]));
        s.table.select("5");
        model::follow_selection(&mut *s.service, &s.table, &s.torrents, &mut s.pane);
        for incoming in s.service.poll(0.1) {
            if let Incoming::Live(live) = incoming {
                s.apply(live);
            }
        }
    }),
    // The same field on a name shorter than the header's room.
    ("rename-short", |s| {
        listed(s, demo_service());
        s.table.select("4");
        model::follow_selection(&mut *s.service, &s.table, &s.torrents, &mut s.pane);
        model::renaming::open(s, 4);
    }),
    ("clash-files", |s| {
        s.service = Box::new(moves().holding_all(format!("{ARCHIVE}/Films")));
        s.table.select("4");
        model::moving::start(s, vec![4], archive("/Films"));
    }),
    // A clashing file whose path is longer than a line of the dialog (#420): it's cut in the middle.
    ("clash-long-path", |s| {
        let folder = format!("{ARCHIVE}/Films and series/Documentaries about the history of the long and winding road/Season 01");
        s.service = Box::new(moves().holding_all(folder.clone()));
        s.table.select("4");
        model::moving::start(s, vec![4], archive(&folder[ARCHIVE.len()..]));
    }),
    ("add-note", |s| {
        s.service = Box::new(demo_service());
        s.magnet = rune::TextEdit::new("hello");
        s.add_note = Some(model::AddNote::about(&s.magnet, display::torrents::link_problem(client::LinkProblem::NotALink)));
    }),
    ("add-refused", |s| {
        s.service = Box::new(failing_adds().adds_after(0.0, 0.0));
        s.magnet = rune::TextEdit::new(NOBODY);
        model::submit_url(&mut *s.service, &s.magnet, &mut s.add_note, &mut s.screen.refocus_link, true);
    }),
    // Nothing typed: every entry, the list scrolling.
    ("palette-empty", |s| {
        listed(s, moves());
        s.table.select("1");
        recent_demo(s);
        model::palette::open(s);
        s.palette.query.focused = true;
    }),
    // Demo (#87): the palette with a query, on a second step, with several torrents selected.
    // Commands of torrents that aren't selected, listed once its name, their trigger, is typed (#1669).
    ("triggers-p", |s| trigger_query(s, MemoryService::new().with_torrents(triggers_example()), "p")),
    ("triggers-p-a", |s| trigger_query(s, MemoryService::new().with_torrents(triggers_example()), "p a")),
    ("triggers-pause-deb", |s| trigger_query(s, library(), "pause deb")),
    ("triggers-deb", |s| trigger_query(s, library(), "deb")),
    ("triggers-spring", |s| trigger_query(s, library(), "check spring")),
    ("triggers-long", |s| trigger_query(s, library(), "resume long")),
    ("triggers-library", |s| {
        listed(s, library());
        s.table.select("1");
    }),
    ("triggers-300-p", |s| trigger_query(s, MemoryService::new().with_torrents(crowd()), "p")),
    ("triggers-300-mov", |s| trigger_query(s, MemoryService::new().with_torrents(crowd()), "mov")),
    ("palette-q-col", |s| palette_query(s, "col")),
    ("palette-q-appe", |s| palette_query(s, "appe")),
    ("palette-q-sort", |s| palette_query(s, "sort")),
    ("palette-q-mov", |s| palette_query(s, "mov")),
    ("palette-move-step", |s| {
        palette_query(s, "");
        model::palette::enter_step(s, model::palette::SettingRef::MoveTo(None), "Move to");
    }),
    ("palette-sort-step", |s| {
        palette_query(s, "");
        model::palette::enter_step(s, model::palette::SettingRef::SortBy, "Sort by");
    }),
    ("move-palette", |s| {
        listed(s, moves());
        s.table.select("1");
        recent_demo(s);
        model::palette::open(s);
        s.palette.query = rune::TextEdit::new("move");
        s.palette.query.focused = true;
    }),
    // Moves, with recent folders: for a script to move one to a recent folder.
    ("moves-recent", |s| {
        s.service = Box::new(moves());
        recent_demo(s);
    }),
    // A torrent's row menu, as a right-click on its row opens it, and with its Move to ▸ open:
    // the default folder, the recent ones, Other….
    ("row-menu", |s| row_menu_scene(s, false)),
    ("row-menu-move-to", |s| row_menu_scene(s, true)),
    ("row-menu-first-check", row_menu_first_check_scene),
    // The row menu of a torrent whose destination is away, a press on its greyed Move to… having shown why (#87).
    ("row-menu-why", |s| {
        s.service = Box::new(states());
        s.table.select("8");
        model::look_at_disk(s);
        s.mounted.offer(commands::OnTorrents::ALL);
        overlay::open_menu(s, menu::Open::Row { id: 8, at: (240.0, 110.0) });
        s.screen.menu_off = Some(commands::OnTorrents::MoveTo.spec().id.to_owned());
    }),
    // Copy ▸ (#87): the row menu of a renamed torrent with it open; the file menu of a selection with a
    // placed file, Copy ▸ open; the palette filtered to "copy"; the status bar after a copy.
    ("copy-row-menu", copy_row_menu_scene),
    ("copy-file-menu", copy_file_menu_scene),
    ("copy-palette", |s| {
        copy_selected(s);
        model::palette::open(s);
        s.palette.query = rune::TextEdit::new("copy");
        s.palette.query.focused = true;
    }),
    ("copy-status", |s| {
        copy_selected(s);
        s.bar.tell(Notice::new(client::display::app::copied(client::display::app::Copied::InfoHash, 1)).brief());
    }),
    ("notice", |s| {
        s.service = Box::new(demo_service());
        s.bar.tell(Notice::error("Not a magnet link or .torrent URL"));
    }),
    // An Open that couldn't find its file, the path long: the line holds Phantom's words only.
    ("open-failed", |s| {
        struct NotThere;
        impl platform::Desktop for NotThere {
            fn show(&mut self, _: &std::path::Path, _: platform::Show) -> Result<(), platform::ShowError> {
                Err(platform::ShowError::NotOnDisk)
            }
            fn exists(&self, _: &std::path::Path) -> bool {
                true
            }
        }
        s.service = Box::new(demo_service());
        s.desktop = Box::new(NotThere);
        let path = "/Volumes/An External Drive With a Long Name/Downloads/Big Buck Bunny (2008) [1080p x265 10bit]/Big Buck Bunny (2008) 1080p.mkv";
        model::opening::show(s, std::path::Path::new(path), platform::Show::Open);
    }),
    // A torrent paused at 0%, nothing of it on disk but its destination: its row menu (as a
    // right-click on the row opens it) has Reveal, which shows where the files will go, and
    // no Open.
    ("reveal-destination", |s| {
        struct DestinationOnly;
        impl platform::Desktop for DestinationOnly {
            fn show(&mut self, _: &std::path::Path, _: platform::Show) -> Result<(), platform::ShowError> {
                Ok(())
            }
            fn exists(&self, path: &std::path::Path) -> bool {
                path == std::path::Path::new("/Users/me/Downloads")
            }
        }
        let new = t(10, "Sintel (2010)", Status::Paused, 0, 1200 * MIB, 0, 0, 0);
        s.service = Box::new(demo_service().with_torrents(vec![new]));
        s.desktop = Box::new(DestinationOnly);
        s.table.select("10");
    }),
    // A receipt: an add, its torrent's name in the list.
    ("receipt", |s| {
        s.service = Box::new(demo_service());
        s.bar.tell(
            Notice::new(display::torrents::added_line(&proto::Added {
                id: 1,
                name: Some("Big Buck Bunny (2008)".into()),
                already_existed: false,
            }))
            .brief()
            .with_text("Big Buck Bunny (2008)"),
        );
    }),
    ("settings-reset", |s| {
        s.service = Box::new(demo_service());
        s.bar.tell(model::settings::reset_notice(&["app_icon".into()], "gui.json").expect("a reset"));
    }),
    // What the service does after it set the list aside: it starts with no torrents, so the still has none.
    ("records-set-aside", |s| {
        s.service =
            Box::new(MemoryService::new().with_records_set_aside("/Users/me/Library/Application Support/Phantom/records.invalid.db"));
    }),
    // The same, its notice open: what the list says of the damaged file.
    ("records-set-aside-open", |s| {
        s.service = Box::new(MemoryService::new());
        s.bar.tell(Notice::records_set_aside(std::path::Path::new("/Users/me/Library/Application Support/Phantom/records.invalid.db")));
        s.bar.press();
    }),
    // The same with a damaged file deep under the home folder: `~`, cut in the middle (#1250).
    ("notice-long-path", |s| {
        s.service = Box::new(MemoryService::new());
        let home = proto::platform::home().unwrap_or_else(|| "/home/me".into());
        let path = home.join("Library/Application Support/Phantom/An unusually long folder name for a data folder/records.invalid.db");
        s.bar.tell(Notice::records_set_aside(&path));
        s.bar.press();
    }),
    // A path inside a notice's sentence, a piece of its own (#1345).
    ("notice-sentence-path", |s| {
        s.service = Box::new(demo_service());
        let folder = proto::AbsolutePath::new(
            "/Users/me/Library/Mobile Documents/Archive of Films/Season One Complete/Extras and Bonus Features/Behind the Scenes",
        )
        .expect("absolute");
        let failure = client::Failure::Refused(proto::Refusal::Destination { reason: proto::Unavailable::FolderMissing { path: folder } });
        let (name, why) = display::torrents::command_failure("Sintel (2010)", &failure);
        let list = notice::Listing::of_entries([(name.as_str(), &why)]);
        s.bar.tell(Notice::error(display::commands_failed(proto::Action::Move, 1, 1)).with_listing(list));
        s.bar.press();
    }),
    // Two paths in one sentence.
    ("notice-sentence-paths", |s| {
        s.service = Box::new(demo_service());
        let kept = ["Behind the Scenes/Making of the Dragon.mkv", "Interviews/The Director's Commentary.mkv"].map(|file| {
            let path = std::path::Path::new("/Users/me/Movies/Archive of Films/Sintel (2010)/Extras and Bonus Features").join(file);
            proto::Kept { path: proto::AbsolutePath::new(path).expect("absolute"), why: proto::KeptWhy::Interrupted }
        });
        let refused = proto::TorrentRefusal::NotTrashed { name: "Sintel (2010)".into(), kept: kept.into() };
        let refusal = proto::Refusal::Torrent { id: 1, why: refused };
        let undo = proto::Undoable {
            seq: 1,
            action: proto::UndoAction::Remove,
            torrents: vec![proto::Named { id: 1, name: "Sintel (2010)".into() }],
        };
        let (short, list) = display::undo::cant_undo_line(&undo, &proto::CantUndo::Refused { refusal: Box::new(refusal) });
        s.bar.tell(Notice::error(short).with_listing(list));
        s.bar.press();
    }),
    ("records-unreadable", |s| {
        s.service = Box::new(demo_service());
        s.bar.tell(Notice::record_unreadable(None));
        s.bar.tell(Notice::record_unreadable(Some("Album")));
        s.bar.press();
    }),
    ("saved-as", |s| {
        s.service = Box::new(demo_service());
        let path = |p: &str| std::path::PathBuf::from(p);
        s.bar.tell(Notice::saved_as(&proto::SavedAs {
            torrent: "Album".into(),
            files: vec![
                (path("Docs/Readme.txt"), path("Docs/Readme (2).txt")),
                (path("Docs/Очень длинное название книги, целиком.pdf"), path("Docs/Очень длинное название кни.pdf")),
            ],
            too_big: vec![path("Video/Concert.mkv")],
        }));
        s.bar.press();
    }),
    ("rejecting", |s| s.service = Box::new(MemoryService::new().rejecting_links())),
    // An undo refused: what Delete moved left the Trash.
    // Deletes that take 3 s to move their files and undos that take 1.5 s to put them back
    // (#190): the list changes at once all the same.
    ("slow-deletes", |s| s.service = Box::new(demo_service().trash_takes(3.0).undo_takes(1.5))),
    ("cant-undo", |s| {
        s.service = Box::new(demo_service());
        let path = proto::AbsolutePath::new("/Users/me/Downloads/archlinux-2026.11.01-x86_64.iso").expect("absolute");
        let undo = proto::Undoable {
            seq: 1,
            action: proto::UndoAction::Delete,
            torrents: vec![proto::Named { id: 9, name: "archlinux-2026.11.01-x86_64.iso".into() }],
        };
        let refused = client::Failure::Refused(proto::Refusal::Undo { undo, why: proto::CantUndo::NotInTrash { path } });
        for notice in model::undo_notices(&Err(refused), &s.undos) {
            s.bar.tell(notice);
        }
    }),
    // An undo refused because another torrent has the files now (#371).
    ("cant-undo-place", |s| {
        s.service = Box::new(demo_service());
        let undo = proto::Undoable {
            seq: 1,
            action: proto::UndoAction::Remove,
            torrents: vec![proto::Named { id: 9, name: "Big Buck Bunny (2008)".into() }],
        };
        let why = proto::CantUndo::AnotherHasFiles {
            other: proto::Named { id: 10, name: "Big Buck Bunny (2008) [1080p]".into() },
            path: proto::AbsolutePath::new("/Users/me/Downloads/Big Buck Bunny (2008)/Big_Buck_Bunny_1080p_surround_FrostWire.com.avi")
                .expect("absolute"),
            magnet: Some("magnet:?xt=urn:btih:dd8255ecdc7ca55fb0bbf81323d87062db1f6d1c&dn=Big%20Buck%20Bunny".into()),
        };
        let refused = client::Failure::Refused(proto::Refusal::Undo { undo, why });
        for notice in model::undo_notices(&Err(refused), &s.undos) {
            s.bar.tell(notice);
        }
    }),
    // An undo's answer (ADR 0015, rule 9): everything back, one file that stayed in the Trash because
    // something is at its path, one that isn't in the Trash any more.
    ("undone", |s| undone(s, None)),
    ("undone-taken", |s| undone(s, Some(proto::Stayed::Taken))),
    ("undone-emptied", |s| undone(s, Some(proto::Stayed::Emptied))),
    // Adds take 1 s, a .torrent URL 3 s, as from a busy service; the magnet named Nobody fails.
    ("adds", |s| s.service = Box::new(slow_adds())),
    ("no-default", |s| s.service = Box::new(slow_adds().with_default_destination(None))),
    // The connection's states, as the status bar words them.
    ("connecting", |s| connection(s, Connection::Connecting)),
    ("replacing", |s| connection(s, Connection::Replacing { deadline: Instant::now(), step: Step::Act, asked: true, progress: None })),
    ("spawning", |s| connection(s, Connection::Spawning { deadline: Instant::now(), step: Step::Act })),
    ("lost", |s| connection(s, Connection::Lost { why: Lost::DidNotStart, retry_at: Instant::now() })),
    ("stuck", |s| connection(s, Connection::Stuck { refused: None })),
    ("outdated", |s| connection(s, Connection::Outdated)),
    // The list, ready for files to be dropped (scripts); `bad…` ones fail.
    ("outside-adds", |s| s.service = Box::new(failing_adds())),
    // Adds made outside the window, failing: one link, 2 of 5 files, two batches together.
    ("add-failed", |s| {
        s.service = Box::new(failing_adds());
        add(s, vec![AddRequest::link(NOBODY).expect("a magnet link")], Vec::new());
    }),
    ("add-failed-some", |s| {
        s.service = Box::new(failing_adds());
        add(
            s,
            files(&["Sintel.torrent", "bad-1.torrent", "Tears of Steel.torrent", "bad-2.torrent", "Elephants Dream.torrent"]),
            Vec::new(),
        );
    }),
    ("add-failed-two", |s| {
        s.service = Box::new(failing_adds());
        add(s, files(&["bad-1.torrent", "Sintel.torrent", "bad-2.torrent"]), Vec::new());
        add(s, vec![AddRequest::link(NOBODY).expect("a magnet link")], Vec::new());
    }),
    // The error notice with the message by Add open.
    ("add-failed-and-add-note", |s| {
        s.service = Box::new(failing_adds());
        add(s, files(&["bad-1.torrent", "Sintel.torrent", "bad-2.torrent"]), Vec::new());
        s.add_note = Some(model::AddNote::about(&s.magnet, display::torrents::link_problem(client::LinkProblem::NotALink)));
    }),
    // Several entries of different shapes, enough to scroll.
    ("several-entries", |s| {
        s.service = Box::new(failing_adds());
        add(s, files(&["bad-1.torrent", "Sintel.torrent", "bad-2.torrent"]), Vec::new());
        add(s, vec![AddRequest::link(NOBODY).expect("a magnet link")], Vec::new());
        s.bar.tell(Notice::error(display::app::cant_start_finder()).with_text("No such application"));
        add(s, files(&["bad-1.torrent", "bad-2.torrent", "bad-3.torrent", "Tears of Steel.torrent"]), Vec::new());
        add(s, vec![AddRequest::link(NOBODY).expect("a magnet link")], Vec::new());
    }),
    // 5 GiB free, and a 6 GiB torrent on top of the others: its own warning, and the disk's.
    ("free-space", |s| s.service = Box::new(short_of_space())),
    // The same in Phantom Thieves (#1511): turning stars; with a warned row selected, and in a short list.
    ("thieves-short-on-space", |s| {
        s.service = Box::new(short_of_space());
        in_thieves(&s.looks);
    }),
    ("thieves-short-on-space-selected", |s| {
        s.service = Box::new(short_of_space());
        s.table.select("5");
        in_thieves(&s.looks);
    }),
    // Several notices at once: the settings reset, an add, and a disk short of space (which
    // comes with the first snapshot, so it's the newest).
    ("notices", |s| {
        s.service = Box::new(short_of_space());
        s.bar.tell(model::settings::reset_notice(&["app_icon".into()], "gui.json").expect("a reset"));
        s.bar.tell(Notice::new("Added the torrent").with_text("Big Buck Bunny (2008)"));
    }),
    // Peers on the internet likely can't connect (#9): the word in the bar (Settings' Network page
    // says why, for each cause: `settings-network-reach-*`).
    ("reach", |s| s.service = Box::new(demo_service().hard_to_reach(HardToReach::NoRouter))),
    ("reach-notice", |s| {
        s.service = Box::new(demo_service().hard_to_reach(HardToReach::NoRouter));
        s.bar.tell(Notice::error("Not a magnet link or .torrent URL"));
    }),
    ("many-errors", |s| {
        s.service = Box::new(failing_adds());
        for n in 0..12 {
            add(s, files(&["bad-1.torrent", "bad-2.torrent"]), Vec::new());
            s.bar.tell(Notice::error(display::app::cant_start_finder()).with_text(format!("Attempt {n}")));
        }
    }),
    // The notices of #87: an action's, with its Undo in the bar and the list; notices of
    // each severity, the newest a receipt and the worst an error.
    ("removed", |s| {
        listed(s, demo_service());
        s.table.select("4");
        remove_selected(s);
    }),
    // Two Removes: Undo and the pill, both.
    ("removed-two", |s| {
        listed(s, demo_service());
        for row in ["4", "3"] {
            s.table.select(row);
            remove_selected(s);
        }
    }),
    // The same while the app was replaced by a newer build: Undo beside Restart.
    ("removed-outdated", |s| {
        listed(s, demo_service());
        s.table.select("4");
        remove_selected(s);
        s.connection = Connection::Outdated;
    }),
    // The list, for a script to remove a torrent in and undo it from the bar, then drop
    // files on it (`bad…` ones fail).
    ("removes", |s| {
        listed(s, failing_adds());
    }),
    ("mixed", |s| {
        s.service = Box::new(demo_service());
        let failed = vec![model::AddFailure { what: "bad-1.torrent".into(), why: "Not a torrent file.".into(), request: None }];
        s.bar.tell(model::FailedAdds { total: 3, failed }.notice());
        s.bar.tell(model::settings::reset_notice(&["app_icon".into()], "gui.json").expect("a reset"));
        s.bar.tell(Notice::new(display::app::copied_magnet()).brief().with_names("Big Buck Bunny (2008)"));
    }),
    // The buttons of a failure's notice (#367): Try again after a failed add.
    ("notice-add-failed", |s| {
        s.service = Box::new(demo_service());
        let request = AddRequest::link(NOBODY).expect("a magnet link");
        let failed = vec![model::AddFailure {
            what: "Nobody".into(),
            why: "No peers have this torrent".into(),
            request: Some(model::Asked { request, to: None, by_field: false }),
        }];
        s.bar.tell(model::FailedAdds { total: 1, failed }.notice());
    }),
    ("notice-delete-failed", |s| {
        listed(s, demo_service());
        let list = notice::Listing::of_entries([("Big Buck Bunny (2008)", &"Some of its files are locked".into())]);
        s.bar.tell(
            Notice::error(display::commands_failed(proto::Action::Delete, 1, 1))
                .with_listing(list)
                .with_actions(vec![model::retry::command(s, &[1], proto::Action::Delete)]),
        );
    }),
    ("notice-resume-failed", |s| {
        listed(s, demo_service());
        let list = notice::Listing::of_entries([("Sintel (2010)", &"The disk is full".into())]);
        s.bar.tell(
            Notice::error(display::commands_failed(proto::Action::Resume, 1, 2))
                .with_listing(list)
                .with_actions(vec![model::retry::command(s, &[2], proto::Action::Resume)]),
        );
    }),
    ("notice-move-partial", |s| {
        listed(s, demo_service());
        let to = proto::AbsolutePath::new("/Users/me/Films").expect("absolute");
        let list = notice::Listing::of_entries([("Sintel (2010)", &"Cancelled".into())]);
        let actions = model::retry::moving(s, &[1], to);
        s.bar.tell(Notice::warning(display::moving::moved_of(1, 2)).with_listing(list).with_actions(actions));
    }),
    // A Move with another that skipped a torrent being checked from Unchecked (`notice-move-checking`).
    ("notice-move-checking", |s| {
        let checking = t(9, "Elephants Dream (2006)", Status::Checking, 0, 1100 * MIB, 0, 0, 0);
        listed(s, demo_service().with_torrents(vec![checking]));
        let to = proto::AbsolutePath::new("/Users/me/Films").expect("absolute");
        let why = display::torrents::refused_why(&proto::TorrentRefusal::Checking);
        let list = notice::Listing::of_entries([("Elephants Dream (2006)", &why)]);
        let actions = model::retry::moving(s, &[9], to);
        s.bar.tell(Notice::warning(display::moving::moved_of(1, 2)).with_listing(list).with_actions(actions));
    }),
    ("notice-rename-clash", |s| {
        listed(s, demo_service());
        let path = proto::AbsolutePath::new("/Users/me/Downloads/Big Buck Bunny (2008) (1)").expect("absolute");
        let why = display::torrents::refused_why(&proto::TorrentRefusal::NameOfAnother { path: path.clone(), other: "Sintel".into() });
        let list = notice::Listing::of_entries([("Big Buck Bunny (2008)", &why)]);
        let way = notice::NoticeAction::reveal(std::path::Path::new(&path.display().to_string()));
        s.bar.tell(
            Notice::error(display::commands_failed(proto::Action::Rename, 1, 1))
                .with_listing(list)
                .with_actions(vec![model::retry::rename(s, 1), way]),
        );
    }),
    ("notice-restart-failed", |s| {
        s.service = Box::new(demo_service());
        s.bar.tell(
            Notice::error(display::connection::cant_restart())
                .with_text(display::sentence("no such file or directory"))
                .with_actions(vec![model::retry::restart()]),
        );
    }),
    // Before #367's second part: Open settings alone.
    ("notice-setting-failed-before", |s| {
        s.service = Box::new(demo_service());
        let list = display::notice::Listing::new("Listen port", display::sentence("the torrents didn't start again"));
        s.bar.tell(
            Notice::error(display::settings::setting_not_changed())
                .with_listing(list)
                .with_actions(vec![model::retry::open_settings("listen_port")]),
        );
    }),
    ("notice-setting-failed", |s| {
        s.service = Box::new(demo_service());
        let list = display::notice::Listing::new("Listen port", display::sentence("the torrents didn't start again"));
        s.bar.tell(Notice::error(display::settings::setting_not_changed()).with_listing(list).with_actions(vec![
            model::retry::setting(proto::Setting::ListenPort(std::num::NonZeroU16::new(40001))),
            model::retry::open_settings("listen_port"),
        ]));
    }),
    // A Delete the drive's missing Trash refused (#367): Try again, Remove; the -before one has neither.
    ("notice-delete-no-trash", |s| no_trash_notice(s, true)),
    ("notice-delete-no-trash-before", |s| no_trash_notice(s, false)),
    // An undo the connection failed: Try again; the -before one has none.
    // Remove, then press the bar's Undo and the notice: the connection fails the undo (a script does the presses).
    ("notice-undo-failed", |s| {
        listed(s, demo_service().losing_undos(1));
        s.table.select("4");
        remove_selected(s);
    }),
    ("notice-undo-failed-before", |s| undo_failed_notice(s, false)),
    // A setting's undo the connection failed (#1710): the change sent, ⌘Z, and the answer lost.
    ("notice-setting-undo-failed", |s| {
        listed(s, demo_service().losing_setting_undos(1));
        model::send_setting(s, proto::Setting::KeepAwake(Some(true)), |_| {});
        crate::changes::press(s);
    }),
    ("notice-setting-undo-failed-thieves", |s| {
        listed(s, demo_service().losing_setting_undos(1));
        in_thieves(&s.looks);
        model::send_setting(s, proto::Setting::KeepAwake(Some(true)), |_| {});
        crate::changes::press(s);
    }),
    // A failed Open of a file of torrent 1: Show folder, then Check.
    ("notice-open-check", |s| {
        struct NotThere;
        impl platform::Desktop for NotThere {
            fn show(&mut self, _: &std::path::Path, _: platform::Show) -> Result<(), platform::ShowError> {
                Err(platform::ShowError::NotOnDisk)
            }
            fn exists(&self, _: &std::path::Path) -> bool {
                true
            }
        }
        listed(s, demo_service());
        s.desktop = Box::new(NotThere);
        model::opening::show_of(s, std::path::Path::new("/Users/me/Downloads/Big Buck Bunny.mkv"), platform::Show::Open, Some(1));
    }),
    // The popover's width follows the widest notice: a narrow one alone, a path, and a list
    // of both on two pages.
    ("notice-width-narrow", |s| {
        s.service = Box::new(demo_service());
        s.bar.tell(Notice::new(display::app::copied_magnet()).brief());
    }),
    ("notice-width-path", |s| {
        s.service = Box::new(demo_service());
        s.bar.tell(
            Notice::error("Can't open the file").with_listing(display::app::show_failed_listing(
                std::path::Path::new("/Users/me/Downloads/Pack/a.mkv"),
                "It isn't on disk",
            )),
        );
    }),
    // A long path and a long reason in the list: both wrap whole, at any window size; the line is short.
    ("notice-long", |s| {
        s.service = Box::new(demo_service());
        s.bar.tell(Notice::error("Couldn't add the torrent").with_listing(display::app::show_failed_listing(
            std::path::Path::new(
                "/Volumes/An External Drive With a Long Name/Downloads/A Folder Deep Down/And Deeper/And Deeper Still/file.torrent",
            ),
            "The folder it was going into was moved, renamed or deleted while it waited",
        )));
    }),
    // A Move that failed, the torrent's name long: the title is Phantom's words and the name, which the bar
    // cuts in the middle; the drive, the path and the reason are in the list. One notice, and two of one kind.
    ("notice-named-lone", |s| {
        s.service = Box::new(demo_service());
        named_move_failed(s, LONG_NAME, "/Volumes/Backup/Films");
    }),
    ("notice-named-lone-open", |s| {
        s.service = Box::new(demo_service());
        named_move_failed(s, LONG_NAME, "/Volumes/Backup/Films");
        s.bar.press();
    }),
    ("notice-named-two", |s| {
        s.service = Box::new(demo_service());
        named_move_failed(s, LONG_NAME, "/Volumes/Backup/Films");
        named_move_failed(s, LONG_NAME_2, "/Volumes/Archive/Cartoons");
    }),
    ("notice-named-two-open", |s| {
        s.service = Box::new(demo_service());
        named_move_failed(s, LONG_NAME, "/Volumes/Backup/Films");
        named_move_failed(s, LONG_NAME_2, "/Volumes/Archive/Cartoons");
        s.bar.press();
    }),
    ("notice-width-mixed", |s| {
        s.service = Box::new(demo_service());
        s.bar.tell(
            Notice::error("Can't open the file").with_listing(display::app::show_failed_listing(
                std::path::Path::new("/Users/me/Downloads/Pack/a.mkv"),
                "It isn't on disk",
            )),
        );
        s.bar.tell(Notice::new(display::app::copied_magnet()).brief());
    }),
    // The list, for scripts that open Settings; a folder on a drive that isn't connected
    // can't be the default.
    ("settings-script", |s| {
        let reason = Unavailable::DriveNotConnected { name: "MyDisk".into() };
        s.service = Box::new(
            demo_service().with_default_destination(Some("/Users/me/Downloads".into())).unreachable("/Volumes/MyDisk/Films", reason),
        );
    }),
    // A small torrent seeding at 1 MiB/s, with a ratio of 1.0 set: Done in three seconds.
    ("seeding-limit", |s| {
        let short = t(5, "Cosmos Laundromat (2015)", Status::Seeding, 3 * MIB, 3 * MIB, 0, MIB, 4);
        let ratio = proto::Ratio::new(100).ok();
        s.service = Box::new(demo_service().with_torrents(vec![short]).with_seeding(proto::SeedingLimits { ratio, time: None }));
    }),
];

/// The Settings window's scenes, shown open on a tab, as already answered (`--window settings --scene settings-network`).
pub(crate) const SETTINGS: &[Scene<SettingsWindow>] = &[
    ("settings", |s| settings_scene(s, Tab::General, demo_settings(false))),
    // The default folder is on a drive that isn't connected: the row says so.
    ("settings-folder-gone", |s| {
        let settings =
            Settings { default_destination: Some(AbsolutePath::new("/Volumes/MyDisk/Torrents").unwrap()), ..demo_settings(false) };
        settings_scene(s, Tab::General, settings);
        s.default_unavailable = Some(Unavailable::DriveNotConnected { name: "MyDisk".into() });
    }),
    // The default folder went: the warning names it, cut to the line.
    ("settings-folder-missing", |s| {
        let folder =
            AbsolutePath::new("/Users/me/Movies/Archive of Films/Season One Complete/Extras and Bonus Features/Behind the Scenes").unwrap();
        settings_scene(s, Tab::General, Settings { default_destination: Some(folder.clone()), ..demo_settings(false) });
        s.default_unavailable = Some(Unavailable::FolderMissing { path: folder });
    }),
    ("settings-network", |s| settings_scene(s, Tab::Network, demo_settings(false))),
    // General and Network in Phantom Thieves (#1012): their switches are the style's.
    ("settings-jose", |s| {
        in_jose(&s.looks);
        settings_scene(s, Tab::General, demo_settings(false));
    }),
    ("settings-jose-network", |s| in_jose_settings(s, "settings-network")),
    ("settings-jose-appearance", |s| {
        in_jose_settings(s, "settings-appearance");
        s.saved.set(demo_themes());
    }),
    // A theme's editor, a sheet over the page; and Phantom in Light beside the shop in Dark, a list for each half.
    ("settings-jose-theme", |s| {
        in_jose_settings(s, "settings-appearance");
        model::settings::themes::edit_active(s);
    }),
    ("settings-jose-theme-dark", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        let settings = style::setting::Values::defaults(&[]);
        s.looks.borrow_mut().set(theme::Appearance::Dark, style::ThemeHalf { style: &style::jose::JOSE, settings });
        model::settings::themes::edit_active(s);
    }),
    ("settings-jose-customize", |s| {
        in_jose_settings(s, "settings-appearance");
        model::settings::customize::open(s);
    }),
    ("settings-jose-icons", |s| {
        in_jose_settings(s, "settings-appearance");
        model::settings::choose_icons(s);
    }),
    // The color picker, which has no tail, over the App icon's colors.
    ("settings-jose-picker", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        in_jose(&s.looks);
        model::settings::customize::open(s);
        split_open(s, theme::Appearance::Light);
    }),
    ("settings-thieves", |s| {
        in_thieves(&s.looks);
        settings_scene(s, Tab::General, demo_settings(false))
    }),
    ("settings-thieves-network", |s| {
        in_thieves(&s.looks);
        settings_scene(s, Tab::Network, demo_settings(false))
    }),
    ("settings-network-reach-local-network", |s| reach_scene(s, HardToReach::LocalNetwork)),
    ("settings-network-reach-no-router", |s| reach_scene(s, HardToReach::NoRouter)),
    ("settings-network-reach-refused", |s| reach_scene(s, HardToReach::Refused)),
    ("settings-network-reach-no-public-address", |s| reach_scene(s, HardToReach::NoPublicAddress)),
    ("settings-network-reach-upnp-off", |s| reach_scene(s, HardToReach::UpnpOff)),
    // A pinned port another program has: a temporary one for now.
    ("settings-taken", |s| settings_scene(s, Tab::Network, demo_settings(true))),
    ("settings-refused", |s| {
        settings_scene(s, Tab::Network, demo_settings(false));
        s.sheet.as_mut().unwrap().port = rune::TextEdit::new("70000");
        model::settings::submit_port(s);
    }),
    ("settings-no-default", |s| {
        settings_scene(s, Tab::General, Settings { default_destination: None, ..demo_settings(false) });
    }),
    // A default folder too long for its line: cut in the middle, the whole path on hover.
    ("settings-long-path", |s| settings_scene(s, Tab::General, long_path())),
    // A default folder on a volume of the person's, too long for its line: the volume's name after a
    // drive glyph, its first segment (#1250).
    ("settings-volume-path", |s| {
        let folder = on_a_volume("Films and series/Documentaries about the long and winding road/Season 01");
        let settings = Settings { default_destination: Some(AbsolutePath::new(folder).unwrap()), ..demo_settings(false) };
        settings_scene(s, Tab::General, settings)
    }),
    // The same at 200%, as the window's zoom (in a window with room for it).
    ("settings-z200", |s| settings_zoomed(s, Tab::General, demo_settings(false))),
    ("settings-network-z200", |s| settings_zoomed(s, Tab::Network, demo_settings(false))),
    ("settings-taken-z200", |s| settings_zoomed(s, Tab::Network, demo_settings(true))),
    ("settings-folder-gone-z200", |s| {
        settings_zoomed(s, Tab::General, long_path());
        s.default_unavailable = Some(Unavailable::DriveNotConnected { name: "MyDisk".into() });
    }),
    ("settings-long-path-z200", |s| settings_zoomed(s, Tab::General, long_path())),
    ("settings-no-default-z200", |s| {
        settings_zoomed(s, Tab::General, Settings { default_destination: None, ..demo_settings(false) });
    }),
    // A fresh install's look: Tone split, Light in Light and Dark in Dark; the App icons under it.
    ("settings-appearance", |s| settings_scene(s, Tab::Appearance, demo_settings(false))),
    // Phantom Thieves' Highlight (#1012) on Settings' segments and the App icon list; in a release
    // build, Phantom's.
    ("thieves-settings-appearance", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        in_thieves(&s.looks);
    }),
    // The themes' rows on their one field (#1012): three saved, and more than fit.
    ("thieves-settings-themes", |s| thieves_themes(s, 3)),
    ("thieves-settings-themes-12", |s| thieves_themes(s, 12)),
    // Its own sheet, with its settings (#1439, #1690).
    ("thieves-settings-theme", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        in_thieves(&s.looks);
        model::settings::themes::edit_active(s);
    }),
    // The current theme's sheet with Phantom Thieves in Dark alone (#1503): a list for each half.
    ("thieves-settings-theme-dark", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        if let Some(style) = style::find("phantom-thieves") {
            let settings = style::setting::Values::defaults(style.settings());
            s.looks.borrow_mut().set(theme::Appearance::Dark, style::ThemeHalf { style, settings });
        }
        model::settings::themes::edit_active(s);
    }),
    ("jose-settings-theme", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        in_jose(&s.looks);
        model::settings::themes::edit_active(s);
    }),
    // Saved themes, each with its Delete.
    ("jose-settings-themes", |s| {
        thieves_themes(s, 2);
        in_jose(&s.looks);
    }),
    ("thieves-settings-p3-picker", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        set_colors(s, &[(theme::Appearance::Light, "accent", P3_ORANGE)]);
        model::settings::themes::edit_active(s);
        model::settings::open_picker(s, model::settings::Side::Only(theme::Appearance::Light), "accent");
        in_thieves(&s.looks);
    }),
    // The icon colours' picker open on Light's Tile: its sRGB / P3 switch, Phantom Thieves' only
    // one, as its style has no colours of its own.
    ("thieves-settings-customize-picker", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        model::settings::customize::open(s);
        split_open(s, theme::Appearance::Light);
        in_thieves(&s.looks);
    }),
    // The ghost in the style's own colors in Light, and on an orange past sRGB in Dark.
    ("thieves-settings-customize-tinted", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        in_thieves(&s.looks);
        tint(s, &[(theme::Appearance::Light, Tint::Follow), (theme::Appearance::Dark, Tint::Color(P3_TILE))]);
        model::settings::customize::open(s);
    }),
    // Two icons in the halves, each column its own half's (#1701): a pair of Persona 5's, in Phantom Thieves with a blue primary
    // and in Phantom's look with a blue by hand in Dark; and the ghost beside one of them.
    ("thieves-settings-customize-pair", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        in_thieves(&s.looks);
        set_colors(s, &[(theme::Appearance::Light, "primary", "#1e5bd8"), (theme::Appearance::Dark, "primary", "#1e5bd8")]);
        edit_icons(s, "phantom-thief", "phantom-thief-alt");
    }),
    ("settings-customize-pair", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        let blue = Tint::Color(style::setting::Rgb::Srgb([0x1e, 0x5b, 0xd8]));
        s.app_icon.set_tint("phantom-thief-alt", theme::Appearance::Dark, style::icon::persona5::PRIMARY.key, blue);
        edit_icons(s, "phantom-thief", "phantom-thief-alt");
    }),
    ("settings-customize-mixed", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        edit_icons(s, "phantom", "calling-card");
    }),
    ("thieves-settings-icons", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        s.app_icon.choice = s.app_icon.manifest.as_ref().and_then(|m| m.pairs().get(1)).map(|p| p.icons());
        model::settings::choose_icons(s);
        in_thieves(&s.looks);
    }),
    // Persona 3 Reload (#12).
    ("reload-settings", |s| {
        in_reload(&s.looks);
        settings_scene(s, Tab::General, demo_settings(false));
    }),
    ("reload-settings-network", |s| {
        in_reload(&s.looks);
        settings_scene(s, Tab::Network, demo_settings(false));
    }),
    ("reload-settings-refused", |s| {
        in_reload(&s.looks);
        settings_scene(s, Tab::Network, demo_settings(false));
        s.sheet.as_mut().unwrap().port = rune::TextEdit::new("70000");
        model::settings::submit_port(s);
    }),
    // Warning notes: a port that's taken, a folder that's gone.
    ("reload-settings-taken", |s| {
        in_reload(&s.looks);
        settings_scene(s, Tab::Network, demo_settings(true));
    }),
    ("reload-settings-folder-gone", |s| {
        in_reload(&s.looks);
        let (_, set) = SETTINGS.iter().find(|(scene, _)| *scene == "settings-folder-gone").expect("a scene");
        set(s);
    }),
    ("reload-settings-appearance", |s| {
        in_reload(&s.looks);
        let icons = s.looks.borrow().app_icons();
        s.app_icon.follow(icons);
        settings_scene(s, Tab::Appearance, demo_settings(false));
    }),
    // Every style there is, by name.
    ("reload-settings-styles", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        in_reload(&s.looks);
        model::settings::themes::edit_active(s);
        model::settings::toggle_menu(s, model::settings::STYLE, model::settings::Side::Only(theme::Appearance::Light));
    }),
    // Three saved themes: one in use whole, one with a light half and a dark one, and one with neither half in use.
    ("reload-settings-themes", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        in_reload(&s.looks);
        let icons = s.looks.borrow().app_icons();
        s.app_icon.follow(icons);
        let own = s.looks.borrow().theme().clone();
        let turned = Theme { light: own.dark.clone(), dark: own.light.clone() };
        let named = [("Night", own), ("Day", Theme::fresh()), ("Sea", turned)];
        let saved = named.map(|(name, theme)| saved::SavedTheme { name: saved::Name::parse(name).expect("a name"), theme });
        s.saved.set(saved.into());
    }),
    // One icon in both halves: its row is chosen whole.
    ("reload-settings-icons-one", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        in_reload(&s.looks);
        s.app_icon.choice = Some(platform::app_icon::Icons::One { icon: "full-moon".into() });
        model::settings::choose_icons(s);
    }),
    // One style in both halves: its rows are in one card.
    ("reload-settings-theme-joined", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        in_reload(&s.looks);
        let dark = s.looks.borrow().theme().dark.clone();
        s.looks.borrow_mut().set(theme::Appearance::Light, dark);
        model::settings::themes::edit_active(s);
    }),
    // A color's picker over the current theme's sheet.
    ("reload-settings-picker", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        in_reload(&s.looks);
        model::settings::themes::edit_active(s);
        model::settings::open_picker(s, model::settings::Side::Only(theme::Appearance::Light), "secondary");
    }),
    ("reload-settings-icons", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        in_reload(&s.looks);
        s.app_icon.choice = s.app_icon.manifest.as_ref().and_then(|m| m.pairs().get(1)).map(|p| p.icons());
        model::settings::choose_icons(s);
    }),
    ("reload-settings-theme", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        in_reload(&s.looks);
        model::settings::themes::edit_active(s);
    }),
    // The App icon's Edit…: the Persona 3 icons in their styles' colors, one following and one by hand with its picker open; and
    // Phantom's ghost following.
    ("reload-settings-customize", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        in_reload(&s.looks);
        edit_icons(s, "full-moon", "dark-hour");
    }),
    ("reload-settings-customize-hand", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        in_reload(&s.looks);
        let key = style::icon::persona3::GREEN.key;
        s.app_icon.set_tint("dark-hour", theme::Appearance::Dark, key, Tint::Color(style::setting::Rgb::Srgb([0x9a, 0x4d, 0xff])));
        edit_icons(s, "full-moon", "dark-hour");
        model::settings::customize::open_picker(s, model::settings::Side::Only(theme::Appearance::Dark), key);
    }),
    ("reload-settings-customize-ghost", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        in_reload(&s.looks);
        tint(s, &[(theme::Appearance::Light, Tint::Follow), (theme::Appearance::Dark, Tint::Follow)]);
        edit_icons(s, "phantom", "phantom");
    }),
    ("reload-settings-customize-picker", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        in_reload(&s.looks);
        model::settings::customize::open(s);
        split_open(s, theme::Appearance::Light);
    }),
    // Twelve saved themes, their halves light, dark and in the person's own colors: one in use whole, one by its Dark half
    // alone (#1503).
    ("thieves-settings-chips", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        in_thieves(&s.looks);
        s.saved.set(many_themes(s.looks.borrow().theme()));
    }),
    // The App icon's sheet with one icon in both halves: its row is chosen, on the style's red, and its ◐ in use.
    ("thieves-settings-icons-one", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        s.app_icon.choice = Some(platform::app_icon::Icons::One { icon: "full-moon".into() });
        model::settings::choose_icons(s);
        in_thieves(&s.looks);
    }),
    // An image added, wide and see-through in places, and one of the shipped icons' own shape.
    ("thieves-settings-icons-added", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        model::settings::choose_icons(s);
        let icons = platform::app_icon::manifest_dir();
        for file in ["../01g-blindfold-mask.png", "../03-invisible-thief.png"] {
            model::settings::add_image(s, &icons.join(file));
        }
        let id = s.app_icon.added.last().cloned().unwrap_or_default();
        model::settings::choose_chip(s, Some(&id), Some(theme::Appearance::Dark));
        in_thieves(&s.looks);
    }),
    // The App icon's row: the light one and the dark one, and one icon in both.
    ("thieves-settings-icon-row", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        s.app_icon.choice = s.app_icon.manifest.as_ref().and_then(|m| m.pairs().get(1)).map(|p| p.icons());
        in_thieves(&s.looks);
    }),
    ("thieves-settings-icon-row-one", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        s.app_icon.choice = Some(platform::app_icon::Icons::One { icon: "full-moon".into() });
        in_thieves(&s.looks);
    }),
    // Two saved themes, the active one one of them.
    ("settings-presets", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        s.saved.set(demo_themes());
    }),
    // Night's sheet open over Settings: both windows show Night meanwhile.
    ("settings-preset-sheet", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        s.saved.set(demo_themes());
        model::settings::themes::edit(s, 1);
    }),
    ("settings-no-presets", |s| settings_scene(s, Tab::Appearance, demo_settings(false))),
    // Save as… open with a name typed, and with a name taken: its question, the row as tall.
    ("settings-save-as", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        s.saved.set(demo_themes());
        model::settings::themes::save_as(s);
        s.sheet.as_mut().unwrap().save_as.as_mut().unwrap().name = rune::TextEdit::new("Night");
    }),
    ("settings-replace", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        s.saved.set(demo_themes());
        model::settings::themes::save_as(s);
        let save_as = s.sheet.as_mut().unwrap().save_as.as_mut().unwrap();
        save_as.name = rune::TextEdit::new("Night");
        save_as.replace = Some(style::saved::Name::parse("Night").expect("a name"));
    }),
    // The current theme's sheet: one style, every row joined (Dark in both); a fresh install's,
    // its Tone split; the Dark half the stand-in style (debug builds), the Style row split and
    // each style's rows in its own column; and that with ☾'s Style dropdown open.
    ("settings-sheet-joined", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        let dark = Theme::fresh().dark;
        s.looks.borrow_mut().set(theme::Appearance::Light, dark);
        model::settings::themes::edit_active(s);
    }),
    // Restore Defaults (#417): joined with a Corners and a color changed; the pull-down open
    // over a style in each half, Light's changed.
    ("settings-restore-changed", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        set_colors(s, &[(theme::Appearance::Light, "accent", "#c2410c"), (theme::Appearance::Dark, "accent", "#c2410c")]);
        model::settings::themes::edit_active(s);
    }),
    // The command palette over Settings (#434): on General, nothing typed; over the Active
    // look's sheet with its Text changed (Restore Defaults is offered); the same, for a
    // script to type in.
    ("settings-palette", |s| {
        settings_scene(s, Tab::General, demo_settings(false));
        model::palette::open(s);
        s.palette.query.focused = true;
    }),
    // Typed, so that the switches it finds show their values.
    ("settings-palette-typed", |s| {
        settings_scene(s, Tab::General, demo_settings(false));
        model::palette::open(s);
        s.palette.query = rune::TextEdit::new("c");
        s.palette.query.focused = true;
    }),
    ("settings-palette-awake", |s| {
        settings_scene(s, Tab::General, demo_settings(false));
        model::palette::open(s);
        s.palette.query = rune::TextEdit::new("awake");
        s.palette.query.focused = true;
    }),
    ("settings-palette-sheet", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        // A color that isn't the accent: the accent is the focus ring's, which a still
        // of the palette's field should show as the window's own.
        set_colors(s, &[(theme::Appearance::Light, "text", "#2a2a40"), (theme::Appearance::Dark, "text", "#dcdcf0")]);
        model::settings::themes::edit_active(s);
        model::palette::open(s);
        s.palette.query.focused = true;
    }),
    // Everything at its defaults: Restore Defaults greyed.
    ("settings-restore-defaults", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        model::settings::themes::edit_active(s);
    }),
    ("settings-restore-menu", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        set_colors(s, &[(theme::Appearance::Light, "accent", "#c2410c")]);
        stand_in_dark(s);
        model::settings::themes::edit_active(s);
        model::settings::toggle_menu(s, model::settings::RESTORE, model::settings::Side::Both);
    }),
    ("settings-sheet-split", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        model::settings::themes::edit_active(s);
    }),
    ("settings-sheet-themes", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        stand_in_dark(s);
        model::settings::themes::edit_active(s);
    }),
    ("settings-theme-menu", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        stand_in_dark(s);
        model::settings::themes::edit_active(s);
        model::settings::toggle_menu(s, model::settings::STYLE, model::settings::Side::Only(theme::Appearance::Dark));
    }),
    // The current theme's sheet: Look and Colors; "Every color" open, Faint text set by hand
    // in Light and Muted text in Dark; the Accent changed in Light (#417).
    ("settings-colors", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        model::settings::themes::edit_active(s);
    }),
    ("settings-every-color", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        set_colors(s, &[(theme::Appearance::Light, "faint_text", "#a3a6ab"), (theme::Appearance::Dark, "muted_text", "#c9b99a")]);
        model::settings::themes::edit_active(s);
        model::settings::toggle_section(s, "every-color");
    }),
    // The picker on a hand-set Faint text in Dark's half: two warnings under it (#417).
    ("settings-faint-picker", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        set_colors(s, &[(theme::Appearance::Light, "faint_text", "#a3a6ab"), (theme::Appearance::Dark, "faint_text", "#5f656f")]);
        model::settings::themes::edit_active(s);
        model::settings::toggle_section(s, "every-color");
        model::settings::open_picker(s, model::settings::Side::Only(theme::Appearance::Dark), "faint_text");
    }),
    // The picker on a pure blue Accent in Light's half: no seam at that hue (#454).
    ("settings-blue-picker", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        set_colors(s, &[(theme::Appearance::Light, "accent", "#0000ff")]);
        model::settings::themes::edit_active(s);
        model::settings::open_picker(s, model::settings::Side::Only(theme::Appearance::Light), "accent");
    }),
    // The pure blue Accent's picker on an sRGB screen: the picker as it was before P3 (#470).
    ("settings-blue-picker-srgb-screen", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        set_colors(s, &[(theme::Appearance::Light, "accent", "#0000ff")]);
        s.screen = style::oklab::Gamut::Srgb;
        model::settings::themes::edit_active(s);
        model::settings::open_picker(s, model::settings::Side::Only(theme::Appearance::Light), "accent");
    }),
    // A P3 orange past sRGB as the Accent in Light's half: the picker on P3, the switch on P3 and
    // the field its P3 hex (#470).
    ("settings-p3-picker", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        set_colors(s, &[(theme::Appearance::Light, "accent", P3_ORANGE)]);
        model::settings::themes::edit_active(s);
        model::settings::open_picker(s, model::settings::Side::Only(theme::Appearance::Light), "accent");
    }),
    // The same on an sRGB screen: the sRGB picker, the color at its nearest sRGB place (#470).
    ("settings-p3-picker-srgb-screen", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        set_colors(s, &[(theme::Appearance::Light, "accent", P3_ORANGE)]);
        s.screen = style::oklab::Gamut::Srgb;
        model::settings::themes::edit_active(s);
        model::settings::open_picker(s, model::settings::Side::Only(theme::Appearance::Light), "accent");
    }),
    // The same, the picker still closed: for a script to scroll to the swatch and open it.
    ("settings-faint-sheet", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        set_colors(s, &[(theme::Appearance::Light, "faint_text", "#a3a6ab"), (theme::Appearance::Dark, "faint_text", "#5f656f")]);
        model::settings::themes::edit_active(s);
        model::settings::toggle_section(s, "every-color");
    }),
    ("settings-accent-set", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        set_colors(s, &[(theme::Appearance::Light, "accent", "#6526d4")]);
        model::settings::themes::edit_active(s);
    }),
    // The current theme's sheet with Motion's dropdown open.
    ("settings-motion-menu", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        model::settings::themes::edit_active(s);
        model::settings::toggle_menu(s, style::phantom::MOTION, model::settings::Side::Both);
    }),
    // The App icon's sheet: a designed pair chosen; an image added and used in Dark.
    ("settings-icons", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        s.app_icon.choice = s.app_icon.manifest.as_ref().and_then(|m| m.pairs().get(1)).map(|p| p.icons());
        model::settings::choose_icons(s);
    }),
    // The App icon's sheet in a tinted theme: its chips and the row's marks draw its pages and texts.
    ("settings-icons-tinted", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        set_colors(
            s,
            &[
                (theme::Appearance::Light, "background", "#e6d6ff"),
                (theme::Appearance::Light, "text", "#3b1d6e"),
                (theme::Appearance::Dark, "background", "#12304a"),
                (theme::Appearance::Dark, "text", "#ffd27a"),
            ],
        );
        s.app_icon.choice = s.app_icon.manifest.as_ref().and_then(|m| m.pairs().get(1)).map(|p| p.icons());
        model::settings::choose_icons(s);
    }),
    // The App icon's sheet: a pair's Light icon in Light, the Dark half following the style.
    ("settings-icons-follow", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        let light = s.app_icon.manifest.as_ref().and_then(|m| m.pairs().get(1)).map(|p| p.light.clone()).unwrap_or_default();
        s.app_icon.choice = Some(platform::app_icon::Icons::Pair { dark: platform::app_icon::FOLLOW.into(), light });
        model::settings::choose_icons(s);
    }),
    ("settings-icons-added", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        s.app_icon.choice = s.app_icon.manifest.as_ref().and_then(|m| m.pairs().get(1)).map(|p| p.icons());
        model::settings::choose_icons(s);
        model::settings::add_image(s, &platform::app_icon::manifest_dir().join("../03-invisible-thief.png"));
        let id = s.app_icon.added.last().cloned().unwrap_or_default();
        model::settings::choose_chip(s, Some(&id), Some(theme::Appearance::Dark));
    }),
    // One icon in both halves, an image added: its row is chosen whole, with its chips and × on it.
    ("settings-icons-one", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        model::settings::choose_icons(s);
        model::settings::add_image(s, &platform::app_icon::manifest_dir().join("../03-invisible-thief.png"));
        let id = s.app_icon.added.last().cloned().unwrap_or_default();
        model::settings::choose_chip(s, Some(&id), None);
    }),
    ("settings-icon-row", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        s.app_icon.choice = s.app_icon.manifest.as_ref().and_then(|m| m.pairs().get(1)).map(|p| p.icons());
    }),
    // Two icons that aren't a designed pair: the row's caption names both.
    ("settings-icon-row-mixed", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        s.app_icon.choice = Some(platform::app_icon::Icons::Pair { dark: "phantom".into(), light: "full-moon".into() });
    }),
    // One icon in both halves: the row shows it once.
    ("settings-icon-row-one", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        s.app_icon.choice = Some(platform::app_icon::Icons::One { icon: "full-moon".into() });
    }),
    // Phantom's icon customized (#417): the row with its Edit…, Light following the
    // look, Dark a blue tile set by hand.
    ("settings-icon-row-tinted", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        tint(s, &[(theme::Appearance::Light, Tint::Follow), (theme::Appearance::Dark, Tint::Color(BLUE))]);
    }),
    // The Customize sheet as it first opens: Original in both halves.
    ("settings-customize", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        model::settings::customize::open(s);
    }),
    // Its picker open on Light's Tile.
    ("settings-customize-picker", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        model::settings::customize::open(s);
        split_open(s, theme::Appearance::Light);
    }),
    // The joined row's picker, open on the one swatch for both halves.
    ("settings-customize-joined-picker", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        model::settings::customize::open(s);
        model::settings::customize::open_picker(s, model::settings::Side::Both, style::icon::ghost::TILE.key);
    }),
    // The halves differing: the row is split, with its Join.
    ("settings-customize-split", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        tint(s, &[(theme::Appearance::Light, Tint::Follow), (theme::Appearance::Dark, Tint::Color(BLUE))]);
        model::settings::customize::open(s);
    }),
    // A different icon in each half, Dark's Tile set: Restore Defaults is a pull-down, Light's entry greyed.
    ("settings-customize-restore-menu", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        s.app_icon.choice = Some(platform::app_icon::Icons::Pair { dark: "phantom".into(), light: "full-moon".into() });
        tint(s, &[(theme::Appearance::Dark, Tint::Color(BLUE))]);
        model::settings::customize::open(s);
        model::settings::customize::toggle_menu(s);
    }),
    // A different icon in each half: every row split, with no Join or Split.
    ("settings-customize-different-icons", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        s.app_icon.choice = Some(platform::app_icon::Icons::Pair { dark: "phantom".into(), light: "full-moon".into() });
        model::settings::customize::open(s);
    }),
    // Light following the look, Dark a blue set by hand, its picker open.
    ("settings-customize-follow", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        tint(s, &[(theme::Appearance::Light, Tint::Follow), (theme::Appearance::Dark, Tint::Color(BLUE))]);
        model::settings::customize::open(s);
        split_open(s, theme::Appearance::Dark);
    }),
    // The Dark look another style's: Dark's Follow the look is off (why on hover).
    ("settings-customize-other", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        stand_in_dark(s);
        tint(s, &[(theme::Appearance::Light, Tint::Follow)]);
        model::settings::customize::open(s);
        split_open(s, theme::Appearance::Dark);
    }),
    // A P3 orange past sRGB as Light's Tile, its picker open: P3's, the switch on P3 (#1029).
    ("settings-customize-p3-picker", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        tint(s, &[(theme::Appearance::Light, Tint::Color(P3_TILE))]);
        model::settings::customize::open(s);
        split_open(s, theme::Appearance::Light);
    }),
    // Light's Tile still Original, its picker open and the switch flipped to P3 (#1081): the color
    // stays Original, its hex written in P3.
    ("settings-customize-original-p3-switch", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        model::settings::customize::open(s);
        split_open(s, theme::Appearance::Light);
        model::settings::customize::set_space(s, style::setting::Space::P3);
    }),
    // The same on an sRGB screen: the sRGB picker, the color at its nearest sRGB place.
    ("settings-customize-p3-picker-srgb-screen", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        tint(s, &[(theme::Appearance::Light, Tint::Color(P3_TILE))]);
        s.screen = style::oklab::Gamut::Srgb;
        model::settings::customize::open(s);
        split_open(s, theme::Appearance::Light);
    }),
    // The tile in a few colors set by hand, the same in both halves.
    ("settings-customize-orange", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        let c = Tint::Color(style::setting::Rgb::Srgb([0xa7, 0x58, 0x31]));
        tint(s, &[(theme::Appearance::Light, c), (theme::Appearance::Dark, c)]);
        model::settings::customize::open(s);
    }),
    ("settings-customize-purple", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        let c = Tint::Color(style::setting::Rgb::Srgb([0x69, 0x33, 0xc2]));
        tint(s, &[(theme::Appearance::Light, c), (theme::Appearance::Dark, c)]);
        model::settings::customize::open(s);
    }),
    ("settings-customize-green", |s| {
        settings_scene(s, Tab::Appearance, demo_settings(false));
        let c = Tint::Color(style::setting::Rgb::Srgb([0x2f, 0x9e, 0x6a]));
        tint(s, &[(theme::Appearance::Light, c), (theme::Appearance::Dark, c)]);
        model::settings::customize::open(s);
    }),
];

const MIB: u64 = 1024 * 1024;

#[allow(clippy::too_many_arguments)]
pub(crate) fn t(id: u64, name: &str, status: Status, progress: u64, size: u64, down: u64, up: u64, peers: u32) -> TorrentInfo {
    // Nothing known until its info arrives.
    let content =
        (status != Status::FetchingInfo).then_some(Content { size_bytes: size, full_size_bytes: size, progress_bytes: Some(progress) });
    TorrentInfo {
        id,
        info_hash: format!("{id:040x}"),
        name: Some(name.into()),
        status,
        content,
        uploaded_bytes: 0,
        download_bytes_per_sec: down,
        upload_bytes_per_sec: up,
        live_peers: peers,
        original_name: None,
        trackers: Vec::new(),
        location: None,
        actions: proto::Actions::default(),
    }
}

/// The demo, with a 6 GiB torrent more and 5 GiB free.
fn short_of_space() -> MemoryService {
    let tears = t(5, "Tears of Steel (2012) 4K", Status::Downloading, 0, 6 << 30, 31 * MIB, 0, 9);
    demo_service().with_torrents(vec![tears]).with_free_space(5 << 30)
}

fn demo_service() -> MemoryService {
    demo_service_renamed(None)
}

/// [`demo_service`], its second torrent renamed from `original` (#331).
fn demo_service_renamed(original: Option<&str>) -> MemoryService {
    let mib = MIB;
    MemoryService::new()
        .with_torrents(vec![
            t(0, "debian-13.7.0-amd64-netinst.iso", Status::Downloading, 412 * mib, 756 * mib, 68 * mib, 0, 32),
            TorrentInfo {
                uploaded_bytes: 3277 * mib,
                original_name: original.map(str::to_owned),
                ..t(1, "ubuntu-24.04.3-desktop-amd64.iso", Status::Seeding, 6100 * mib, 6100 * mib, 0, 3 * mib / 2, 7)
            },
            t(2, "archlinux-2026.11.01-x86_64.iso", Status::Paused, 300 * mib, 1200 * mib, 0, 0, 0),
            t(3, "Sintel (4K)", Status::FetchingInfo, 0, 0, 0, 0, 0),
            TorrentInfo { uploaded_bytes: 960 * mib, ..t(4, "Big Buck Bunny (2008)", Status::Downloading, 0, 0, 24 * mib, 0, 18) },
        ])
        .with_files(4, bunny_files())
}

/// Big Buck Bunny's pane open on its files, which have each priority (#10).
fn priorities_demo(s: &mut Phantom) {
    s.service = Box::new(demo_service());
    s.table.select("4");
    for (file, priority) in [(0, Priority::High), (3, Priority::Low)] {
        model::command(&mut *s.service, &[4], proto::TorrentCommand::SetPriority { files: vec![file], priority });
    }
}

/// A season pack's files, for Move to Folder…'s browser: the poster selected, its picker open.
fn deep(s: &mut Phantom) {
    let names = [
        "The Beginning",
        "Into the Dark",
        "Crossroads",
        "The Winter Campaign (Director's Cut, Extended Edition)",
        "Fallout",
        "The Long Road",
        "Reckoning",
        "Endgame",
    ];
    let mut paths: Vec<String> = Vec::new();
    for (n, name) in names.iter().enumerate() {
        let season = format!("Season {} - {name}", n + 1);
        paths.push(format!("{season}/Episodes/S0{}E01.mkv", n + 1));
        paths.push(format!("{season}/Extras/Behind the Scenes/making-of.mkv"));
        for lang in ["en", "fr", "de", "pt-BR"] {
            paths.push(format!("{season}/Extras/Subs/{lang}/extras.srt"));
        }
        paths.push(format!("{season}/Extras/Subs/en/Forced/Signs and Songs/forced.srt"));
        paths.push(format!("{season}/Extras/Subs/fr/Forced/forced.srt"));
        paths.push(format!("{season}/Subs/en/Forced/forced.srt"));
    }
    paths.push("Series poster.jpg".into());
    let last = paths.len() - 1;
    let files: Vec<File> = paths
        .iter()
        .enumerate()
        .map(|(index, p)| File {
            original: None,
            index,
            path: p.into(),
            size_bytes: MIB,
            progress_bytes: Some(MIB),
            priority: Priority::Normal,
            missing: false,
            mismatched: false,
            on_disk: false,
            too_big: None,
        })
        .collect();
    let service = MemoryService::new()
        .with_torrents(vec![t(
            4,
            "The Long Way Home (2011-2018) Complete Series [1080p]",
            Status::Seeding,
            40_000 * MIB,
            40_000 * MIB,
            0,
            0,
            4,
        )])
        .with_files(4, files);
    bunny(s, service, last);
    model::placing::open_folders(s);
}

/// Big Buck Bunny's files in the demo, some downloaded, one set Off.
fn bunny_files() -> Vec<File> {
    let mib = MIB;
    let kib = 1024;
    let f = |index, path: &str, size, progress, priority| File {
        original: None,
        index,
        path: path.into(),
        size_bytes: size,
        progress_bytes: Some(progress),
        priority,
        missing: false,
        mismatched: false,
        on_disk: false,
        too_big: None,
    };
    vec![
        f(0, "Big Buck Bunny (2008) 1080p.mkv", 1430 * mib, 862 * mib, Priority::Normal),
        f(1, "Big Buck Bunny (2008) 2160p.mkv", 4210 * mib, 0, Priority::Off),
        f(2, "Making of/Interview with the director.mp4", 312 * mib, 0, Priority::Normal),
        f(3, "Making of/Storyboards.pdf", 38 * mib, 0, Priority::Normal),
        f(4, "Subtitles/Deutsch.srt", 51 * kib, 51 * kib, Priority::Normal),
        f(5, "Subtitles/English.srt", 48 * kib, 48 * kib, Priority::Normal),
        f(6, "Subtitles/Français.srt", 50 * kib, 50 * kib, Priority::Normal),
        f(7, "poster.jpg", 820 * kib, 820 * kib, Priority::Normal),
    ]
}

/// The demo with a torrent in each status that needs the user, and a check under way (#33).
fn states() -> MemoryService {
    let failure = proto::TorrentFailure::DiskFull;
    let ratio = proto::Ratio::new(200).expect("a ratio");
    let reason = Unavailable::DriveNotConnected { name: "MyDisk".into() };
    demo_service()
        .with_torrents(vec![
            t(5, "Tears of Steel (2012)", Status::Error { failure }, 210 * MIB, 3400 * MIB, 0, 0, 0),
            t(6, "Cosmos Laundromat (2015)", Status::Done { reached: Some(proto::Reached::Ratio(ratio)) }, 1900 * MIB, 1900 * MIB, 0, 0, 0),
            t(7, "Elephants Dream (2006)", Status::Downloading, 300 * MIB, 820 * MIB, 3 * MIB, 0, 4),
            t(8, "Spring (2019)", Status::Seeding, 1100 * MIB, 1100 * MIB, 0, 0, 0),
            t(9, "Agent 327 (2017)", Status::Checking, 0, 2600 * MIB, 0, 0, 0),
        ])
        .with_missing(7, &[0])
        .at(0.0, DiskChange::DestinationGone { id: 8, reason })
}

/// A Paused torrent, then one of each halted status: Unchecked, Missing files, Files don't match,
/// Destination unavailable and Error.
fn halted() -> MemoryService {
    let failure = proto::TorrentFailure::DiskFull;
    let reason = Unavailable::DriveNotConnected { name: "MyDisk".into() };
    MemoryService::new()
        .with_torrents(vec![
            t(2, "archlinux-2026.11.01-x86_64.iso", Status::Paused, 300 * MIB, 1200 * MIB, 0, 0, 0),
            t(3, "Sintel (2010) 4K", Status::Unchecked, 0, 3400 * MIB, 0, 0, 0),
            TorrentInfo { uploaded_bytes: 960 * MIB, ..t(4, "Big Buck Bunny (2008)", Status::Paused, 0, 0, 0, 0, 0) },
            t(5, "Elephants Dream (2006)", Status::Paused, 300 * MIB, 820 * MIB, 0, 0, 0),
            t(6, "Spring (2019)", Status::Seeding, 1100 * MIB, 1100 * MIB, 0, 0, 0),
            t(7, "Tears of Steel (2012)", Status::Error { failure }, 210 * MIB, 3400 * MIB, 0, 0, 0),
        ])
        .with_files(4, bunny_files())
        .with_missing(4, &[3])
        .with_not_its_own(5, &[0])
        .at(0.0, DiskChange::DestinationGone { id: 6, reason })
}

/// Two torrents, one of them of 24 files: the list needs little of the window (#33).
fn few_rows() -> MemoryService {
    MemoryService::new()
        .with_torrents(vec![
            t(0, "debian-13.7.0-amd64-netinst.iso", Status::Downloading, 412 * MIB, 756 * MIB, 68 * MIB, 0, 32),
            TorrentInfo { uploaded_bytes: 960 * MIB, ..t(4, "Big Buck Bunny (2008)", Status::Downloading, 0, 0, 24 * MIB, 0, 18) },
        ])
        .with_files(4, few_rows_files())
}

/// 24 files, every seventh Off.
fn few_rows_files() -> Vec<File> {
    let file = |index: usize| File {
        original: None,
        index,
        path: format!("Big Buck Bunny (2008)/Frames/{:03}-{:03}.png", index * 100, index * 100 + 99).into(),
        size_bytes: (40 + index as u64 * 3) * MIB,
        progress_bytes: Some((index as u64 % 3) * 20 * MIB),
        priority: if index % 7 == 6 { Priority::Off } else { Priority::Normal },
        missing: false,
        mismatched: false,
        on_disk: false,
        too_big: None,
    };
    (0..24).map(file).collect()
}

/// Files deep in folders with long names, longer than the File column and a dialog's line.
fn long_files() -> Vec<File> {
    let file = |index: usize, path: &str| File {
        original: None,
        index,
        path: path.into(),
        size_bytes: (120 + index as u64 * 40) * MIB,
        progress_bytes: Some((index as u64 % 3) * 40 * MIB),
        priority: Priority::Normal,
        missing: false,
        mismatched: false,
        on_disk: false,
        too_big: None,
    };
    [
        "Extras and bonus material from the collector's edition box set/Interviews/The director on the opening sequence.mkv",
        "Extras and bonus material from the collector's edition box set/Interviews/Composer.mkv",
        "Extras and bonus material from the collector's edition box set/Storyboards and concept art/Act one.pdf",
        "Subtitles for the hearing impaired, all languages/English (SDH).srt",
        "Big Buck Bunny (2008) 1080p.mkv",
    ]
    .iter()
    .enumerate()
    .map(|(i, p)| file(i, p))
    .collect()
}

/// Folders torrents were moved to, for Move to ▸ in scenes: Films last.
fn recent_demo(s: &mut Phantom) {
    for inside in ["/Clash", "/Isos", "/Films"] {
        s.recent.record(archive(inside));
    }
}

/// The palette over `torrents`, Ubuntu selected, `query` typed.
fn trigger_query(s: &mut Phantom, service: MemoryService, query: &str) {
    listed(s, service);
    s.table.select("1");
    // What the list and the pane offer, as their first frame registers it.
    s.mounted.offer(commands::OnTorrents::ALL);
    model::palette::open(s);
    s.palette.query = rune::TextEdit::new(query);
    s.palette.query.focused = true;
}

/// Ubuntu, and three torrents with an A in their names (#1669).
pub(crate) fn triggers_example() -> Vec<TorrentInfo> {
    let named = |(i, name)| at(t(i, name, Status::Downloading, 300 * MIB, 700 * MIB, 0, 0, 3), "/Users/me/Downloads");
    [(1, "Ubuntu"), (2, "A"), (3, "BA"), (4, "Debian")].map(named).into()
}

fn at(t: TorrentInfo, folder: &str) -> TorrentInfo {
    let path = AbsolutePath::new(format!("{folder}/{}", t.display_name())).expect("a path");
    TorrentInfo { location: Some(path), ..t }
}

/// A library with two torrents of one name, two Debians, long names and one fetching its info.
pub(crate) fn library() -> MemoryService {
    let here = "/Users/me/Downloads";
    let of = |id, name: &str, status, had: u64, size: u64| at(t(id, name, status, had * MIB, size * MIB, 0, 0, 5), here);
    let torrents = vec![
        of(4, "Big Buck Bunny (2008)", Status::Downloading, 700, 1700),
        of(1, "ubuntu-24.04.3-desktop-amd64.iso", Status::Seeding, 6100, 6100),
        of(2, "archlinux-2026.11.01-x86_64.iso", Status::Paused, 300, 1200),
        t(3, "Sintel (4K)", Status::FetchingInfo, 0, 0, 0, 0, 0),
        of(6, "Spring (2019)", Status::Seeding, 1100, 1100),
        at(t(7, "Spring (2019)", Status::Paused, 300 * MIB, 4100 * MIB, 0, 0, 0), "/Users/me/Movies"),
        of(8, "Cosmos Laundromat (2015)", Status::Seeding, 900, 900),
        of(11, "fedora-43-workstation-x86_64.iso", Status::Seeding, 2300, 2300),
        of(13, "debian-13.7.0-amd64-netinst.iso", Status::Downloading, 112, 756),
        of(14, "debian-12.11.0-amd64-DVD-1.iso", Status::Seeding, 3900, 3900),
        of(15, "The Long Way Home (2011) Complete Series [1080p BluRay x265]", Status::Paused, 90, 6100),
    ];
    MemoryService::new().with_torrents(torrents).with_destination(7, "/Users/me/Movies".into())
}

/// 300 torrents, most of them films with their resolution in the name.
fn crowd() -> Vec<TorrentInfo> {
    let names = ["Movie Night", "Tears of Steel", "Lecture", "The Movie Collection", "Album", "Season"];
    let of = |i: u64| {
        let name = if i == 1 {
            "Ubuntu".to_owned()
        } else {
            format!("{} {i} (20{:02}) [{}p]", names[i as usize % 6], i % 25, [720, 1080, 2160][i as usize % 3])
        };
        at(t(i, &name, Status::Seeding, 900 * MIB, 900 * MIB, 0, 0, 2), "/Users/me/Movies")
    };
    (1..=300).map(of).collect()
}

/// Remove, as the row menu's does it.
fn remove_selected(s: &mut Phantom) {
    let ids = model::selection(s);
    model::remove(s, &ids, false);
}

fn palette_query(s: &mut Phantom, query: &str) {
    listed(s, moves());
    s.table.select("1");
    recent_demo(s);
    model::palette::open(s);
    s.palette.query = rune::TextEdit::new(query);
    s.palette.query.focused = true;
}

/// The second torrent's row menu open, with recent folders; its Move to ▸ open too if `move_to`.
fn row_menu_scene(s: &mut Phantom, move_to: bool) {
    listed(s, moves());
    recent_demo(s);
    s.table.select("1");
    model::look_at_disk(s);
    // What the list offers, as its first frame registers it: the menu lists these.
    s.mounted.offer(commands::OnTorrents::ALL);
    let open = menu::Open::Row { id: 1, at: (240.0, 110.0) };
    overlay::open_menu(s, open);
    if move_to {
        s.screen.row_sub = Some((open, crate::views::row_menu::Sub::MoveTo));
    }
}

/// The second torrent, renamed, selected.
fn copy_selected(s: &mut Phantom) {
    listed(s, demo_service_renamed(Some("Ubuntu Noble Numbat 24.04.3.iso")));
    s.table.select("1");
    model::look_at_disk(s);
    s.mounted.offer(commands::OnTorrents::ALL);
}

/// Its row menu open, with Copy ▸ open.
fn copy_row_menu_scene(s: &mut Phantom) {
    copy_selected(s);
    let open = menu::Open::Row { id: 1, at: (240.0, 110.0) };
    overlay::open_menu(s, open);
    s.screen.row_sub = Some((open, crate::views::row_menu::Sub::Copy));
}

/// Big Buck Bunny's files, one placed, selected, the file menu open with Copy ▸ open.
fn copy_file_menu_scene(s: &mut Phantom) {
    let mut files = bunny_files();
    files[5].original = Some("Extras/Interview.mp4".into());
    bunny(s, demo_service().with_files(4, files), 5);
    model::look_at_disk(s);
    s.mounted.offer(commands::OnFiles::ALL);
    s.mounted.offer(commands::OnTorrents::ALL);
    overlay::open_menu(s, menu::Open::File { at: (420.0, 330.0) });
    s.screen.file_sub = Some(crate::views::file_menu::Sub::Copy);
}

/// The row menu of a torrent in its first check, Phantom's own: no Move to… or Rename until it ends
/// (rule 5, #843); Cancel check is there.
fn row_menu_first_check_scene(s: &mut Phantom) {
    let torrents = vec![
        t(0, "debian-13.7.0-amd64-netinst.iso", Status::Seeding, 756 * MIB, 756 * MIB, 0, MIB, 4),
        t(1, "Sintel (2010) 4K", Status::Checking, 0, 3400 * MIB, 0, 0, 0),
    ];
    listed(s, MemoryService::new().with_torrents(torrents));
    s.table.select("1");
    model::look_at_disk(s);
    s.mounted.offer(commands::OnTorrents::ALL);
    overlay::open_menu(s, menu::Open::Row { id: 1, at: (240.0, 110.0) });
}

/// A name longer than the details header's room for it, in `rename-long`.
const LONG_ISO: &str = "ubuntu-24.04.3-desktop-amd64 (Noble Numbat, the point release with the long description of its build).iso";

/// A drive to move torrents to, in the `moves` scenes.
const ARCHIVE: &str = "/Volumes/Archive";

/// A folder of the drive moves go to.
fn archive(inside: &str) -> proto::AbsolutePath {
    proto::AbsolutePath::new(format!("{ARCHIVE}{inside}")).expect("absolute")
}

/// A torrent of 18 files, 5, in `service`.
fn planet(service: MemoryService) -> MemoryService {
    let episode = |season: usize, n: usize, ext: &str| format!("Season {season}/S0{season}E0{n}.{ext}");
    let videos = (1..=2).flat_map(|season| (1..=6).map(move |n| (season, n))).map(|(season, n)| (episode(season, n, "mkv"), 900 * MIB));
    let subtitles = (1..=5).map(|n| (episode(1, n, "srt"), MIB / 16));
    let files = videos.chain(subtitles).chain([("poster.jpg".to_owned(), 2 * MIB)]).enumerate().map(|(index, (path, size_bytes))| File {
        original: None,
        index,
        path: path.into(),
        size_bytes,
        progress_bytes: Some(size_bytes),
        priority: Priority::Normal,
        missing: false,
        mismatched: false,
        on_disk: true,
        too_big: None,
    });
    let info = t(5, "Planet Earth (2006)", Status::Seeding, 10800 * MIB, 10800 * MIB, 0, 0, 3);
    service.with_torrents(vec![info]).with_files(5, files.collect())
}

/// [`demo_service`] whose moves take 3 s: into `Clash` a file of each torrent is already, into
/// `Full` the disk fills halfway.
fn moves() -> MemoryService {
    demo_service().moves_take(3.0).holding(format!("{ARCHIVE}/Clash")).move_failing(format!("{ARCHIVE}/Full"), proto::NotMoved::DiskFull)
}

fn slow_adds() -> MemoryService {
    let nobody = "magnet:?xt=urn:btih:00000000000000000000000000000000000000ff&dn=Nobody";
    MemoryService::new()
        .with_torrents(vec![t(0, "debian-13.7.0-amd64-netinst.iso", Status::Seeding, 756 * MIB, 756 * MIB, 0, MIB, 4)])
        .adds_after(1.0, 3.0)
        .rejecting(nobody)
}

/// The demo's torrents, Big Buck Bunny's files not matching (#374): the person's own interview at its
/// path (a file gone beside it would make it Missing files, rule 3).
fn dont_match() -> MemoryService {
    demo_service().with_not_its_own(4, &[2])
}

/// Field notes' files in 16 KiB pieces: README.txt set Off, sharing a piece with Chapter 1.
fn field_notes_files() -> Vec<File> {
    let kib = 1024;
    let f = |index, path: &str, size: u64, priority| File {
        original: None,
        index,
        path: path.into(),
        size_bytes: size,
        progress_bytes: Some(size),
        priority,
        missing: false,
        mismatched: false,
        on_disk: true,
        too_big: None,
    };
    vec![
        f(0, "README.txt", 9 * kib, Priority::Off),
        f(1, "Chapter 1.txt", 41 * kib, Priority::Normal),
        f(2, "Chapter 2.txt", 37 * kib, Priority::Normal),
        f(3, "notes/ideas.txt", 117 * kib, Priority::Normal),
        f(4, "notes/todo.txt", 12 * kib, Priority::Normal),
    ]
}

/// An app talking to `service`, its list in already: what a scene acts on at once.
/// Big Buck Bunny selected, its files in, and of them `file` selected (#358's scenes).
fn bunny(s: &mut Phantom, service: MemoryService, file: usize) {
    listed(s, service);
    s.table.select("4");
    model::follow_selection(&mut *s.service, &s.table, &s.torrents, &mut s.pane);
    for incoming in s.service.poll(0.1) {
        if let Incoming::Live(live) = incoming {
            s.apply(live);
        }
    }
    s.pane.files.select(file.to_string());
}

/// A file's name being edited in its row, another row chosen.
fn unchosen_rename(s: &mut Phantom) {
    bunny(s, demo_service(), 2);
    model::placing::open_rename(s);
    s.pane.files.select("3");
}

/// A file's name being edited, its folder's far longer than the column.
fn long_folder_rename(s: &mut Phantom) {
    let mut files = bunny_files();
    files[2].path = "Making of the film, with every interview the crew gave in the spring of 2008/Interview.mp4".into();
    bunny(s, demo_service().with_files(4, files), 2);
    model::placing::open_rename(s);
}

fn listed(s: &mut Phantom, service: MemoryService) {
    s.service = Box::new(service);
    for incoming in s.service.poll(0.0) {
        if let Incoming::Live(live) = incoming {
            s.apply(live);
        }
    }
}

/// An app whose link is in `connection`: after what the fake service sent first, which says
/// it's connected.
fn connection(s: &mut Phantom, connection: Connection) {
    for incoming in s.service.poll(0.0) {
        if let Incoming::Live(live) = incoming {
            s.apply(live);
        }
    }
    s.connection = connection;
}

const NOBODY: &str = "magnet:?xt=urn:btih:00000000000000000000000000000000000000ff&dn=Nobody";

/// Files named `names` in Downloads, as dropped on the window; those starting with `bad` fail.
fn files(names: &[&str]) -> Vec<AddRequest> {
    names.iter().map(|name| AddRequest::File(format!("/Users/me/Downloads/{name}").into())).collect()
}

/// The demo list, adds answered after half a second, the magnet named Nobody and the files
/// named `bad…` failing.
fn failing_adds() -> MemoryService {
    let mut service = demo_service().adds_after(0.5, 0.5).rejecting(NOBODY).with_default_destination(Some("/srv/torrents".into()));
    for name in ["bad-1.torrent", "bad-2.torrent", "bad-3.torrent"] {
        service = service.rejecting(&format!("/Users/me/Downloads/{name}"));
    }
    service
}

/// The settings the fake service answers with, its port pinned and taken if `taken`.
fn demo_settings(taken: bool) -> Settings {
    let port = NonZeroU16::new(51413).unwrap();
    Settings {
        default_destination: Some(AbsolutePath::new("/Users/me/Downloads").unwrap()),
        default_destination_unavailable: None,
        listen_port: if taken { ListenPort::Pinned(port) } else { ListenPort::Picked(port) },
        listening_on: if taken { NonZeroU16::new(54321).unwrap() } else { port },
        upnp: true,
        keep_awake: false,
        speed_limits: proto::SpeedLimits { download: proto::SpeedLimit::new(2 << 20).ok(), upload: None },
        seeding: proto::SeedingLimits { ratio: proto::Ratio::new(200).ok(), time: None },
    }
}

/// Saved themes for scenes: the fresh one, as "System", and Dark in both, as "Night".
fn demo_themes() -> Vec<saved::SavedTheme> {
    let fresh = Theme::fresh();
    let night = Theme { light: fresh.dark.clone(), dark: fresh.dark.clone() };
    [("System", fresh), ("Night", night)]
        .map(|(name, theme)| saved::SavedTheme { name: saved::Name::parse(name).expect("a name"), theme })
        .to_vec()
}

/// Settings' Appearance in Phantom Thieves with `count` saved themes, the first of them the current one.
fn thieves_themes(s: &mut SettingsWindow, count: usize) {
    settings_scene(s, Tab::Appearance, demo_settings(false));
    in_thieves(&s.looks);
    let current = s.looks.borrow().theme().clone();
    let [fresh, night] = <[_; 2]>::try_from(demo_themes()).unwrap_or_else(|_| unreachable!("two")).map(|saved| saved.theme);
    let saved = [
        ("Persona 5", &current),
        ("Default", &fresh),
        ("Night", &night),
        ("Evening", &night),
        ("Paper", &fresh),
        ("Dark Hour", &night),
        ("Low light", &fresh),
        ("Reading", &night),
        ("Film night", &fresh),
        ("Contrast", &night),
        ("Winter", &fresh),
        ("Sunday", &night),
    ];
    let saved = saved.into_iter().take(count);
    s.saved.set(
        saved.map(|(name, theme)| saved::SavedTheme { name: saved::Name::parse(name).expect("a name"), theme: theme.clone() }).collect(),
    );
}

/// Twelve saved themes, `own` the first of them and the second with its Dark half alone.
fn many_themes(own: &Theme) -> Vec<saved::SavedTheme> {
    let fresh = Theme::fresh();
    let tinted = |half: &style::ThemeHalf, background: &str| {
        let mut half = half.clone();
        half.settings.set("background", style::setting::Value::Color(style::setting::Rgb::parse(background, style::setting::Space::Srgb)));
        half
    };
    let (navy, sand) = (tinted(&fresh.dark, "#10264d"), tinted(&fresh.light, "#f3dfb8"));
    let first = [
        ("Midnight show", own.clone()),
        ("Phantom Thieves at night", Theme { light: fresh.light.clone(), dark: own.dark.clone() }),
        ("System", fresh.clone()),
        ("Night", Theme { light: fresh.dark.clone(), dark: fresh.dark.clone() }),
        ("Day", Theme { light: fresh.light.clone(), dark: fresh.light.clone() }),
        ("Upside down", Theme { light: fresh.dark.clone(), dark: fresh.light.clone() }),
        ("Sand and sea", Theme { light: sand, dark: navy }),
    ];
    let more = (1..=5).map(|i| (format!("Evening {i}"), fresh.clone()));
    let all = first.into_iter().map(|(name, theme)| (name.to_owned(), theme)).chain(more);
    all.map(|(name, theme)| saved::SavedTheme { name: saved::Name::parse(&name).expect("a name"), theme }).collect()
}

/// Phantom Thieves in both halves (#1012).
fn in_thieves(looks: &crate::windows::Shared<theme::Looks>) {
    in_both_halves(looks, "phantom-thieves");
}

/// Jose's shop in both halves (#1324).
fn in_jose(looks: &crate::windows::Shared<theme::Looks>) {
    in_both_halves(looks, "joses-shop");
}

/// The main window's scene `name` in Jose's shop.
fn in_jose_too(s: &mut Phantom, name: &str) {
    in_jose(&s.looks);
    let (_, set) = MAIN.iter().find(|(scene, _)| *scene == name).expect("a scene");
    set(s);
}

/// The Settings window's scene `name` in Jose's shop.
fn in_jose_settings(s: &mut SettingsWindow, name: &str) {
    in_jose(&s.looks);
    let (_, set) = SETTINGS.iter().find(|(scene, _)| *scene == name).expect("a scene");
    set(s);
}

fn in_both_halves(looks: &crate::windows::Shared<theme::Looks>, style: &str) {
    if let Some(style) = style::find(style) {
        for half in theme::Appearance::BOTH {
            let settings = style::setting::Values::defaults(style.settings());
            looks.borrow_mut().set(half, style::ThemeHalf { style, settings });
        }
    }
}

/// Persona 3 Reload's two styles (#12): Full Moon in Light and Dark Hour in Dark, both with the settings in
/// `PHANTOM_SCENE_SETTINGS`, for a picture of them.
fn in_reload(looks: &crate::windows::Shared<theme::Looks>) {
    let both: [(_, &'static dyn style::AppStyle); 2] =
        [(theme::Appearance::Light, &style::reload::FULL_MOON), (theme::Appearance::Dark, &style::reload::DARK_HOUR)];
    // As `gui.json` keeps them: `{"tone": "light", "primary": {"srgb": [154, 77, 255]}}`.
    let picked = std::env::var("PHANTOM_SCENE_SETTINGS").ok().and_then(|json| serde_json::from_str(&json).ok()).unwrap_or_default();
    for (half, style) in both {
        let (settings, _) = style::setting::Values::read(&style::setting::Values::defaults(style.settings()), &picked);
        looks.borrow_mut().set(half, style::ThemeHalf { style, settings });
    }
}

/// The main window's scene `name` in Persona 3 Reload's two styles.
fn in_reload_too(s: &mut Phantom, name: &str) {
    in_reload(&s.looks);
    let (_, set) = MAIN.iter().find(|(scene, _)| *scene == name).expect("a scene");
    set(s);
}

/// The demo with enough torrents more to fill the window.
fn long_list() -> MemoryService {
    let names = [
        "fedora-workstation-43-x86_64.iso",
        "Tears of Steel (2012)",
        "linuxmint-22.3-cinnamon-64bit.iso",
        "Cosmos Laundromat (2015)",
        "openSUSE-Leap-16.0.iso",
        "Elephants Dream (2006)",
        "raspios-trixie-arm64.img",
        "Night of the Living Dead (1968)",
        "nixos-26.05-gnome-x86_64.iso",
        "Spring (2019)",
        "kali-linux-2026.4-installer.iso",
        "Agent 327 (2017)",
        "Charge (2022)",
        "manjaro-kde-26.0.iso",
    ];
    let more = names.into_iter().zip(5..).map(|(name, id)| {
        let size = (300 + 137 * id) * MIB;
        match id % 5 {
            0 => t(id, name, Status::Seeding, size, size, 0, 3 * MIB / 2, 7),
            1 | 2 => t(id, name, Status::Downloading, size * (id % 7 + 1) / 9, size, (3 * id + 1) * MIB, 0, 12),
            3 => t(id, name, Status::Paused, size / 11, size, 0, 0, 0),
            _ => t(id, name, Status::Error { failure: proto::TorrentFailure::DiskFull }, size / 3, size, 0, 0, 0),
        }
    });
    demo_service().with_torrents(more.collect())
}

/// A torrent at every status there is but those of a move, as the list draws them apart, on a disk short of space.
fn all_statuses() -> MemoryService {
    let (mib, gib) = (MIB, 1024 * MIB);
    let still = |id, name, status, percent: u64, size: u64| t(id, name, status, size * percent / 100, size, 0, 0, 0);
    let error = Status::Error { failure: proto::TorrentFailure::Librqbit { detail: "a piece is broken".into() } };
    let away = Status::DestinationUnavailable { reason: proto::Unavailable::DriveNotConnected { name: "Archive".into() } };
    let torrents = vec![
        t(1, "debian-13.7.0-amd64-netinst.iso", Status::Downloading, 545 * mib, 756 * mib, 68 * mib, 0, 32),
        t(2, "Elephants Dream (2006)", Status::Downloading, 254 * mib, 820 * mib, 4 * mib, 0, 9),
        t(3, "Big Buck Bunny (2008)", Status::Downloading, 870 * mib, 17 * gib / 10, 20 * mib, 0, 12),
        t(4, "ubuntu-24.04.3-desktop-amd64.iso", Status::Seeding, 6 * gib, 6 * gib, 0, 3 * mib / 2, 7),
        still(5, "Cosmos Laundromat (2015)", Status::Done { reached: None }, 100, 19 * gib / 10),
        still(6, "kali-linux-2026.3-installer.iso", Status::Checking, 61, 41 * gib / 10),
        still(7, "fedora-workstation-43.iso", Status::Done { reached: None }, 100, 3 * gib),
        still(8, "linuxmint-22.2-cinnamon.iso", Status::Done { reached: None }, 100, 29 * gib / 10),
        still(9, "archlinux-2026.11.01-x86_64.iso", Status::Paused, 25, 12 * gib / 10),
        t(10, "Sintel (4K)", Status::FetchingInfo, 0, 0, 0, 0, 0),
        still(11, "tails-amd64-7.2.img", Status::WaitingForDrive, 100, 15 * gib / 10),
        still(12, "freebsd-15.0-amd64-dvd1.iso", Status::Unchecked, 0, 46 * gib / 10),
        still(13, "Tears of Steel (2012)", error, 30, 33 * gib / 10),
        still(14, "Spring (2019)", Status::Paused, 0, 11 * gib / 10),
        still(15, "Charge (2022)", away, 0, 14 * gib / 10),
    ];
    // Less than what's left of the three being downloaded.
    MemoryService::new().with_torrents(torrents).with_missing(14, &[0]).with_free_space(gib).moves_take(5.0)
}

/// 200 torrents, of the statuses a long list has.
fn many() -> MemoryService {
    let more = (0..200).map(|id| {
        let (name, size) = (format!("linux-distribution-{id:03}-x86_64.iso"), (300 + 13 * id) * MIB);
        match id % 5 {
            0 => t(id, &name, Status::Seeding, size, size, 0, 3 * MIB / 2, 7),
            1 | 2 => t(id, &name, Status::Downloading, size * (id % 7 + 1) / 9, size, (id % 40 + 1) * MIB, 0, 12),
            3 => t(id, &name, Status::Paused, size / 3, size, 0, 0, 0),
            _ => t(id, &name, Status::Done { reached: None }, size, size, 0, 0, 0),
        }
    });
    MemoryService::new().with_torrents(more.collect())
}

/// `service` for the `tour` scenes.
fn tour(s: &mut Phantom, service: MemoryService) {
    let nobody = "magnet:?xt=urn:btih:00000000000000000000000000000000000000ff&dn=Nobody";
    s.service = Box::new(service.moves_take(3.0).holding(format!("{ARCHIVE}/Clash")).rejecting(nobody));
    recent_demo(s);
}

/// The tooltip a look draws itself ([`ui::Locals::hovered`]), from a script's mark `tip X Y W H WORDS` to its mark `tip`: a
/// headless run has no moment after a frame to ask Rune for it. Its words and its box are in `--tree`, as `tooltip`.
pub(crate) fn scripted_tip(now: f64, locals: &ui::Locals) {
    let Some(run) = rune::tooling::headless_run() else { return };
    let Some((mark, _)) = run.marks().filter(|(name, at)| name.starts_with("tip") && *at <= now).last() else { return };
    let mut parts = mark.splitn(6, ' ').skip(1);
    let at: Vec<f32> = parts.by_ref().take(4).filter_map(|v| v.parse().ok()).collect();
    locals.hovered(<[f32; 4]>::try_from(at).ok().zip(parts.next()).map(|(at, words)| (words, at)));
}

/// A list with a torrent at most statuses.
fn every_status() -> MemoryService {
    let (mib, gib, kib) = (MIB, 1024 * MIB, MIB / 1024);
    let of = |size: u64, percent: u64| size * percent / 100 + 1;
    let down = |id, name, percent, size, speed, peers| t(id, name, Status::Downloading, of(size, percent), size, speed, 0, peers);
    let up = |id, name, size, speed, peers| t(id, name, Status::Seeding, size, size, 0, speed, peers);
    let still = |id, name, status, percent, size| t(id, name, status, of(size, percent), size, 0, 0, 0);
    let error = Status::Error { failure: proto::TorrentFailure::DiskFull };
    let torrents = vec![
        down(1, "debian-13.7.0-amd64-netinst.iso", 67, 756 * mib, 68 * mib, 32),
        up(2, "ubuntu-24.04.3-desktop-amd64.iso", 6 * gib, 3 * mib / 2, 7),
        still(3, "archlinux-2026.11.01-x86_64.iso", Status::Paused, 25, 6 * gib / 5),
        t(4, "Sintel (4K)", Status::FetchingInfo, 0, 0, 0, 0, 0),
        down(5, "Big Buck Bunny (2008)", 50, 17 * gib / 10, 20 * mib, 12),
        up(6, "fedora-workstation-43-x86_64.iso", 12 * gib / 5, 310 * kib, 3),
        down(7, "Tears of Steel (2012)", 4, 19 * gib / 10, 11 * mib / 10, 5),
        still(8, "linuxmint-22.3-cinnamon-64bit.iso", Status::Paused, 9, 14 * gib / 5),
        still(9, "Cosmos Laundromat (2015)", error, 30, 33 * gib / 10),
        up(10, "openSUSE-Leap-16.0.iso", 41 * gib / 10, 11 * mib / 5, 11),
        still(11, "Elephants Dream (2006)", Status::Checking, 43, 17 * gib / 10),
        up(12, "raspios-trixie-arm64.img", 13 * gib / 10, 88 * kib, 2),
        t(13, "Night of the Living Dead (1968)", Status::Done { reached: None }, 920 * mib, 920 * mib, 0, 0, 0),
        down(14, "nixos-26.05-gnome-x86_64.iso", 35, 31 * gib / 10, 10 * mib, 4),
        down(15, "Spring (2019)", 99, 7 * gib / 5, 63 * mib / 2, 21),
        up(16, "春のうた – Весна – Άνοιξη – אביב", 6 * gib, 3 * mib / 2, 7),
    ];
    MemoryService::new().with_torrents(torrents).with_missing(14, &[0])
}

/// Settings open on `tab`, as already answered. Its window too: Rune reads no `Live` value in a closed one, so a picture
/// showed what those hide (#1632).
fn settings_scene(s: &mut SettingsWindow, tab: Tab, settings: Settings) {
    s.window.raise();
    s.sheet = Some(SettingsSheet::showing(tab, settings));
}

/// [`settings_scene`] with the window's zoom at 200%.
fn settings_zoomed(s: &mut SettingsWindow, tab: Tab, settings: Settings) {
    for _ in 0..5 {
        s.zoom.borrow_mut().step(model::zoom::Step::In);
    }
    settings_scene(s, tab, settings);
}

/// `inside` the volume Archive, where this system mounts the person's volumes.
fn on_a_volume(inside: &str) -> std::path::PathBuf {
    platform::volumes().into_iter().next().unwrap_or_else(|| "/Volumes".into()).join("Archive").join(inside)
}

/// The demo settings with a default folder far longer than its line.
fn long_path() -> Settings {
    let folder = "/Volumes/Archive/Torrents/Some very long folder name/Another quite long nested folder/Downloads/Finished";
    Settings { default_destination: Some(AbsolutePath::new(folder).unwrap()), ..demo_settings(false) }
}

/// Settings' Network page, with `cause` why peers on the internet likely can't connect.
fn reach_scene(s: &mut SettingsWindow, cause: HardToReach) {
    settings_scene(s, Tab::Network, demo_settings(false));
    s.reach = Some(cause);
}

/// The demo list, a torrent selected, under Linux's band with the window buttons as `layout`
/// puts them.
fn band_scene(s: &mut Phantom, layout: &str) {
    s.service = Box::new(demo_service());
    s.table.select("0");
    s.frame = Box::new(platform::band::Still::gnome(layout));
}

/// Each color `(half, key, hex)` set by hand in the current theme.
fn set_colors(s: &mut SettingsWindow, colors: &[(theme::Appearance, &str, &str)]) {
    for (half, key, hex) in colors {
        let mut look = s.looks.borrow().theme().get(*half).clone();
        // `p3:#rrggbb` is a hex in P3's space.
        let (space, hex) = match hex.strip_prefix("p3:") {
            Some(hex) => (style::setting::Space::P3, hex),
            None => (style::setting::Space::Srgb, *hex),
        };
        look.settings.set(key, style::setting::Value::Color(style::setting::Rgb::parse(hex, space)));
        s.looks.borrow_mut().set(*half, look);
    }
}

/// These icons in the halves, their Edit… open.
fn edit_icons(s: &mut SettingsWindow, light: &str, dark: &str) {
    s.app_icon.choice = Some(platform::app_icon::Icons::Pair { dark: dark.into(), light: light.into() });
    s.app_icon.redraw(&s.looks.borrow());
    model::settings::customize::open(s);
}

/// Phantom's Tile as `tints` set it in each half, drawn (#417).
fn tint(s: &mut SettingsWindow, tints: &[(theme::Appearance, Tint)]) {
    for (half, tint) in tints {
        s.app_icon.set_tint("phantom", *half, style::icon::ghost::TILE.key, *tint);
    }
    s.app_icon.redraw(&s.looks.borrow());
}

/// Customize's Tile row split, its picker open on `half`'s swatch.
fn split_open(s: &mut SettingsWindow, half: theme::Appearance) {
    model::settings::customize::split(s, style::icon::ghost::TILE.key);
    model::settings::customize::open_picker(s, model::settings::Side::Only(half), style::icon::ghost::TILE.key);
}

/// An orange past sRGB (a hex in P3's space), which only a wide-color screen shows.
const P3_ORANGE: &str = "p3:#ff660d";

/// An orange past sRGB for the scenes' Tile, which only a wide-color screen shows.
const P3_TILE: style::setting::Rgb = style::setting::Rgb::DisplayP3([0xff, 0x66, 0x0d]);

/// A blue for the scenes' Tile set by hand.
const BLUE: style::setting::Rgb = style::setting::Rgb::Srgb([0x3f, 0x7e, 0xd0]);

/// The current theme's Dark half the stand-in style, in a debug build; unchanged in a release one,
/// which has no stand-in.
fn stand_in_dark(s: &mut SettingsWindow) {
    if let Some(style) = style::find("stand-in") {
        let look = style::ThemeHalf { style, settings: style::setting::Values::defaults(style.settings()) };
        s.looks.borrow_mut().set(theme::Appearance::Dark, look);
    }
}

/// The notice of an undo of a Delete of Big Buck Bunny, with its trailer file `stayed` if it did.
fn undone(s: &mut Phantom, stayed: Option<proto::Stayed>) {
    s.service = Box::new(demo_service());
    let undo = proto::Undoable {
        seq: 1,
        action: proto::UndoAction::Delete,
        torrents: vec![proto::Named { id: 9, name: "Big Buck Bunny (2008)".into() }],
    };
    let path = proto::AbsolutePath::new("/Users/me/Downloads/Big Buck Bunny (2008)/Big_Buck_Bunny_trailer.mp4").expect("absolute");
    let has_stayed = stayed.is_some();
    let stayed = stayed.into_iter().map(|why| proto::InTrash { path: path.clone(), why }).collect();
    for notice in model::undo_notices(&Ok(proto::Undone { undo, refused: Vec::new(), stayed }), &s.undos) {
        s.bar.tell(notice);
    }
    // The list of what stayed is in the popover.
    if has_stayed {
        s.bar.press();
    }
}

/// A Delete refused for want of a Trash on torrent 1's drive, with its buttons or without.
fn no_trash_notice(s: &mut Phantom, buttons: bool) {
    listed(s, demo_service());
    let list = notice::Listing::of_entries([("Big Buck Bunny (2008)", &"The drive has no Trash".into())]);
    let actions =
        if buttons { vec![model::retry::command(s, &[1], proto::Action::Delete), model::retry::remove(s, &[1])] } else { Vec::new() };
    s.bar.tell(Notice::error(display::commands_failed(proto::Action::Delete, 1, 1)).with_listing(list).with_actions(actions));
}

/// An undo whose connection failed, with Try again or without. The entry is the app's own, listed.
fn undo_failed_notice(s: &mut Phantom, buttons: bool) {
    listed(s, demo_service());
    // A Remove of its own on the stack, whose undo the lost connection didn't reach.
    let seq = 99;
    s.changes.state.list.push(crate::changes::machine::Change::Action { seq, press: crate::changes::machine::Press::No });
    let list = notice::Listing::new("", display::sentence("the connection to the service was lost"));
    let actions = if buttons { vec![model::retry::undo(seq)] } else { Vec::new() };
    s.bar.tell(Notice::error(display::undo::undo_failed()).with_listing(list).with_actions(actions));
}

const LONG_NAME: &str = "Sintel (4K) — The Director's Cut, with commentary and subtitles";
const LONG_NAME_2: &str = "Big Buck Bunny (2008) — Remastered Edition, with all the extras and the making-of";

/// A Move of the torrent called `name` that failed because its drive went away, to `to`.
fn named_move_failed(s: &mut Phantom, name: &str, to: &str) {
    let why = client::display::notice::Reason::at("The drive was unplugged while it was copying", std::path::Path::new(to));
    s.bar.tell(Notice {
        more: Some(notice::Listing::reason(&why)),
        ..Notice::error(display::torrents::command_failed_of(proto::Action::Move, name))
    });
}
