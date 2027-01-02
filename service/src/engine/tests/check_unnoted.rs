//! #1934, rule 2: the person's Check read other bytes in a file, and Phantom went before it noted that. The next start
//! doesn't trust the pieces that check saved, which lack those, or they'd be downloaded over: it checks the torrent.

use super::*;

/// The files `edited` in place, their old times put back, and a Check whose end isn't noted, as Phantom quits or crashes
/// just then.
async fn a_check_ends_as_phantom_goes(edited: &[&str], crash: bool) {
    a_check_ends(edited, crash, false).await;
}

/// The drive `away` as Phantom starts again, and back after.
async fn a_check_ends(edited: &[&str], crash: bool, away: bool) {
    let dir = temp_taken_out();
    let dir = dir.path();
    let started = engine(dir).await;
    let id = add(&started, &dir.join("downloads"), complete_torrent(dir).await, false).await.unwrap().id;
    wait_for(&started, id, Status::Seeding).await;
    settled(&started).await;
    for name in edited {
        let f = std::fs::OpenOptions::new().write(true).open(file(dir, name)).unwrap();
        let was = f.metadata().unwrap().modified().unwrap();
        crate::platform::fs::FileExt::write_all_at(&f, &[0xee; 2 * PIECE], 0).unwrap();
        f.set_modified(was).unwrap();
    }
    started.inspect(|a| a.hooks.noting_held = true).await;
    started.command(id, TorrentCommand::Check).await.unwrap();
    until_actor(&started, "the check is over", move |a| a.check_over_unnoted(id)).await;
    if crash {
        started.kill().await;
    } else {
        started.stop().await;
    }
    if away {
        take_away(&dir.join("downloads"));
    }
    let engine = engine(dir).await;
    if away {
        until(&engine, id, |s| matches!(s, Status::DestinationUnavailable { .. })).await;
        bring_back(&dir.join("downloads"));
    }
    wait_for(&engine, id, Status::FilesDontMatch).await;
    engine.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_check_over_as_phantom_quits_isnt_trusted() {
    a_check_ends_as_phantom_goes(&["b.bin"], false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_check_over_as_phantom_crashes_isnt_trusted() {
    a_check_ends_as_phantom_goes(&["b.bin"], true).await;
}

/// Not one piece of it matches.
#[tokio::test(flavor = "multi_thread")]
async fn a_check_that_found_nothing_isnt_trusted_either() {
    a_check_ends_as_phantom_goes(&["a.bin", "b.bin", "c.bin"], false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_check_over_as_phantom_quits_isnt_trusted_once_an_away_drive_is_back() {
    a_check_ends(&["b.bin"], false, true).await;
}

/// No check was under way, so none is made: a Remove undone, then a crash before the next regular size check.
#[tokio::test(flavor = "multi_thread")]
async fn a_remove_undone_then_a_crash_checks_nothing() {
    let dir = temp();
    let dir = dir.path();
    let first = engine_size_checking_every(dir, Duration::from_secs(600)).await;
    let id = add(&first, &dir.join("downloads"), complete_torrent(dir).await, false).await.unwrap().id;
    wait_for(&first, id, Status::Seeding).await;
    first.command(id, TorrentCommand::Remove).await.unwrap();
    first.undo().await.unwrap();
    wait_for(&first, id, Status::Seeding).await;
    first.kill().await;
    let second = engine(dir).await;
    wait_for(&second, id, Status::Seeding).await;
    settled(&second).await;
    assert!(second.inspect(move |a| a.torrents[&id].last_read.is_empty()).await, "checked in full");
    second.stop().await;
}
