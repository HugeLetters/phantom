//! A Check, or a Resume that checks, stays the person's when something halts it and it goes again: a file it finds gone
//! is got from nothing (ADR 0014), and one cut short is filled again (rule 2).

use super::*;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Halts {
    Nothing,
    /// A Delete the Trash refuses, so nothing moves: a drive with no Trash, a locked folder.
    RefusedDelete,
    /// Another file, in the Trash, set Normal again: librqbit is given the torrent anew, to read it at its own path.
    SetNormal,
}

#[tokio::test(flavor = "multi_thread")]
async fn a_check_halted_and_begun_again_is_still_the_persons() {
    use Halts::*;
    let gone = [Nothing, RefusedDelete, SetNormal].map(|halts| (TorrentCommand::Check, false, halts));
    let others = [(TorrentCommand::Resume, false, RefusedDelete), (TorrentCommand::Check, true, RefusedDelete)];
    side_by_side(3, gone.into_iter().chain(others), |(asks, cut, halts)| async move {
        let case = format!("{asks:?}, cut short: {cut}, {halts:?}");
        let temp = temp();
        let dir = temp.path();
        let downloads = dir.join("downloads");
        let reads = Opens(Arc::default());
        let refusing: Arc<Mutex<Vec<PathBuf>>> = Arc::default();
        let engine = engine_factory_with(
            dir,
            super::super::files::Factory::default().holding_reads(reads.0.clone()),
            super::super::trash::into(dir.join("trash"), refusing.clone(), Default::default()),
        )
        .await;
        let id = add(&engine, &downloads, complete_torrent(dir).await, false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        let a = index_of(&engine, id, "a.bin").await;
        if halts == SetNormal {
            engine.command(id, TorrentCommand::TrashFiles { files: vec![a] }).await.unwrap();
            settled(&engine).await;
        }
        let b = file(dir, "b.bin");
        if cut {
            std::fs::OpenOptions::new().write(true).open(&b).unwrap().set_len(PIECE as u64).unwrap();
        } else {
            std::fs::remove_file(&b).unwrap();
        }
        wait_for(&engine, id, if cut { Status::FilesDontMatch } else { Status::MissingFiles }).await;

        reads.0.hold(true);
        engine.command(id, asks).await.unwrap();
        assert!(eventually(10, || reads.0.waiting()).await, "{case}: never checked");
        wait_for(&engine, id, Status::Checking).await;
        match halts {
            Nothing => {}
            RefusedDelete => {
                refusing.lock().unwrap().extend([downloads.join("pack"), file(dir, "a.bin"), b.clone(), file(dir, "c.bin")]);
                let (_, why) = refusal(engine.command(id, TorrentCommand::Delete).await);
                assert!(matches!(why, TorrentRefusal::NotTrashed { .. }), "{case}: {why:?}");
            }
            SetNormal => {
                engine.command(id, TorrentCommand::SetPriority { files: vec![a], priority: Priority::Normal }).await.unwrap();
            }
        }
        reads.0.hold(false);
        until(&engine, id, |s| *s != Status::Checking).await;
        settled(&engine).await;
        assert_eq!(find(&engine, id).await.status, Status::Downloading, "{case}");
        // By its grant, which can take several slices after that shows.
        let made = eventually(10, || std::fs::metadata(&b).is_ok_and(|m| m.len() == FULL)).await;
        assert!(made, "{case}: b.bin isn't downloaded again");
        engine.stop().await;
    })
    .await;
}
