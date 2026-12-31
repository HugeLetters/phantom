//! #1510: a check in the middle of saving what it found when its torrent is taken out of librqbit. The
//! torrent added again saves at the same path, so the old save has to be over by then, or it lands over the
//! new one's, or takes its temp file from under it ("error storing initial check bitfield").
//! The save is held in its write: librqbit's temp file is a full FIFO, so librqbit needs no hook for it.

use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;

use crate::platform::fs::MetadataExt;

use super::*;

const PIECE: usize = 16384;

/// The next save of a check's pieces, held in its write until [`HeldSave::release`].
struct HeldSave {
    tmp: PathBuf,
    /// What the save leaves.
    bits: Vec<u8>,
    fifo: Option<File>,
}

impl HeldSave {
    fn new(saved: &Path, bits: Vec<u8>) -> Self {
        let tmp = saved.with_extension("bitv.tmp");
        let path = std::ffi::CString::new(tmp.to_str().unwrap()).unwrap();
        // SAFETY: a valid C string; mkfifo has no other preconditions.
        assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0, "{}", std::io::Error::last_os_error());
        let open = |options: &mut OpenOptions| options.custom_flags(libc::O_NONBLOCK).open(&tmp).unwrap();
        let fifo = open(OpenOptions::new().read(true));
        let mut filling = open(OpenOptions::new().write(true));
        for chunk in [4096, 1] {
            while filling.write(&vec![0; chunk]).is_ok() {}
        }
        Self { bits, tmp, fifo: Some(fifo) }
    }

    /// Waits until a check has the file open.
    async fn begun(&self) {
        let fifo = self.fifo.as_ref().unwrap().as_raw_fd();
        let started = std::time::Instant::now();
        loop {
            let mut fd = libc::pollfd { fd: fifo, events: libc::POLLIN, revents: 0 };
            // SAFETY: one valid pollfd, and no wait.
            let polled = unsafe { libc::poll(&mut fd, 1, 0) };
            if polled >= 0 && fd.revents & libc::POLLHUP == 0 {
                return;
            }
            assert!(started.elapsed() < Duration::from_secs(20), "no check began its save");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    /// Holds no save but the one begun: any other has a temp file of its own.
    fn only_this(&self) {
        std::fs::remove_file(&self.tmp).unwrap();
    }

    fn held(&self) -> bool {
        self.fifo.is_some()
    }

    /// Lets the save go on, to its end: it renames the regular file put in the FIFO's place.
    async fn release(&mut self) {
        let Some(mut fifo) = self.fifo.take() else { return };
        let written = self.tmp.with_extension("written");
        std::fs::write(&written, &self.bits).unwrap();
        std::fs::rename(&written, &self.tmp).unwrap();
        let mut buf = [0; 4096];
        loop {
            match fifo.read(&mut buf) {
                Ok(0) => return,
                Ok(_) => {}
                Err(e) if e.kind() == ErrorKind::WouldBlock => tokio::time::sleep(Duration::from_millis(1)).await,
                Err(e) => panic!("{e}"),
            }
        }
    }

    /// Runs what takes the torrent out to its end. It has to wait for the save, which is let go once it
    /// has waited a second.
    async fn past<T>(&mut self, taking_out: impl Future<Output = T>) -> T {
        let mut taking_out = std::pin::pin!(taking_out);
        if let Ok(done) = tokio::time::timeout(Duration::from_secs(1), &mut taking_out).await {
            return done;
        }
        self.release().await;
        taking_out.await
    }

    /// Only where the old save outlived its torrent: it goes on once the new one is in its own.
    async fn cross(&mut self) {
        if self.held() {
            tokio::time::sleep(Duration::from_secs(2)).await;
            self.release().await;
        }
    }
}

/// A test that fails leaves no save waiting for good, which its runtime would wait for.
impl Drop for HeldSave {
    fn drop(&mut self) {
        if self.held() {
            let _ = std::fs::remove_file(&self.tmp);
        }
    }
}

fn saved_at(dir: &Path, hash: &str) -> PathBuf {
    super::super::bitv::path(&super::super::session_folder(&dir.join("data")), hash)
}

async fn rest(engine: &Engine, id: u64) -> Status {
    until(engine, id, |s| {
        !matches!(s, Status::Checking | Status::FetchingInfo | Status::Moving { .. } | Status::DestinationUnavailable { .. })
    })
    .await;
    settled(engine).await;
    find(engine, id).await.status
}

/// A whole torrent, stopped, in an engine of its own.
async fn done(dir: &Path) -> (Engine, u64, PathBuf, AddSource) {
    let engine = engine(dir).await;
    let source = complete_torrent(dir).await;
    let AddSource::TorrentFile(bytes) = &source else { unreachable!() };
    let again = AddSource::TorrentFile(bytes.clone());
    let id = add(&engine, &dir.join("downloads"), source, true).await.unwrap().id;
    assert_eq!(rest(&engine, id).await, Status::Done { reached: None });
    let saved = saved_at(dir, &find(&engine, id).await.info_hash);
    (engine, id, saved, again)
}

/// [`done`], a Check of it held as it saves.
async fn saving(dir: &Path) -> (Engine, u64, PathBuf, AddSource, HeldSave) {
    let (engine, id, saved, again) = done(dir).await;
    let held = HeldSave::new(&saved, std::fs::read(&saved).unwrap());
    engine.command(id, TorrentCommand::Check).await.unwrap();
    held.begun().await;
    (engine, id, saved, again, held)
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum TakenOut {
    RemovedAndAdded,
    RemovedAndUndone,
    DeletedAndUndone,
    Moved,
    AwayAndBack,
}

/// The torrent is back as it was, not in Error.
async fn back_after(how: TakenOut) {
    let dir = temp_taken_out();
    let dir = dir.path();
    let downloads = dir.join("downloads");
    let (engine, mut id, _, source, mut held) = saving(dir).await;
    match how {
        TakenOut::RemovedAndAdded => {
            held.past(engine.command(id, TorrentCommand::Remove)).await.unwrap();
            id = add(&engine, &downloads, source, true).await.unwrap().id;
        }
        TakenOut::RemovedAndUndone => {
            held.past(engine.command(id, TorrentCommand::Remove)).await.unwrap();
            engine.undo().await.unwrap();
        }
        TakenOut::DeletedAndUndone => {
            held.past(engine.command(id, TorrentCommand::Delete)).await.unwrap();
            engine.undo().await.unwrap();
        }
        TakenOut::Moved => {
            let to = dir.join("elsewhere");
            std::fs::create_dir_all(&to).unwrap();
            let to = AbsolutePath::new(&to).unwrap();
            held.past(engine.command(id, TorrentCommand::Move { to, clash: None, name: None })).await.unwrap();
        }
        TakenOut::AwayAndBack => {
            std::fs::rename(&downloads, dir.join("away")).unwrap();
            held.past(until(&engine, id, |s| matches!(s, Status::DestinationUnavailable { .. }))).await;
            std::fs::rename(dir.join("away"), &downloads).unwrap();
        }
    }
    held.cross().await;
    assert_eq!(rest(&engine, id).await, Status::Done { reached: None }, "{how:?}");
    engine.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_torrent_taken_out_as_its_check_saves_comes_back_without_an_error() {
    let every = [TakenOut::RemovedAndAdded, TakenOut::RemovedAndUndone, TakenOut::DeletedAndUndone, TakenOut::Moved, TakenOut::AwayAndBack];
    side_by_side(5, every, back_after).await;
}

/// A Check cancelled as it saves puts back the pieces saved before it: its own don't land over them.
#[tokio::test(flavor = "multi_thread")]
async fn a_check_cancelled_as_it_saves_leaves_the_pieces_put_back() {
    let dir = temp();
    let (engine, id, saved, _, mut held) = saving(dir.path()).await;
    held.only_this();
    held.past(engine.command(id, TorrentCommand::CancelCheck)).await.unwrap();
    rest(&engine, id).await;
    let put_back = crate::platform::fs::metadata(&saved).unwrap().ino();
    held.release().await;
    settled(&engine).await;
    assert_eq!(crate::platform::fs::metadata(&saved).unwrap().ino(), put_back);
    engine.stop().await;
}

/// The old check read a file whole that has changed by the time the torrent is added again: the pieces it
/// found aren't saved over those there are.
#[tokio::test(flavor = "multi_thread")]
async fn the_pieces_an_old_check_found_arent_saved_over_what_the_new_one_did() {
    use crate::platform::fs::FileExt;
    let dir = temp();
    let dir = dir.path();
    let (engine, id, saved, source, mut held) = saving(dir).await;
    held.only_this();
    held.past(engine.command(id, TorrentCommand::Remove)).await.unwrap();
    let a = OpenOptions::new().write(true).open(file(dir, "a.bin")).unwrap();
    a.write_all_at(&[0xEE; PIECE], PIECE as u64).unwrap();
    let id = add(&engine, &dir.join("downloads"), source, true).await.unwrap().id;
    assert_eq!(rest(&engine, id).await, Status::FilesDontMatch);
    held.release().await;
    settled(&engine).await;
    // a.bin, one piece of which is wrong, counts for none.
    assert_eq!(super::super::bitv::pieces(&std::fs::read(&saved).unwrap()), 4);
    engine.stop().await;
}
