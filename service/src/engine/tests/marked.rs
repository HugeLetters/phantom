//! Windows: a file Phantom downloads has the mark of files from the internet (#1927), put on it as Phantom makes it or is
//! let download into it, and never as an edit: each start here has its full checks held, so a torrent that's checked at
//! one never seeds.

use std::process::Command;
use std::time::SystemTime;

use super::moving::{holding, move_to, moved};
use super::start::{Ticks, engine_at};
use super::*;

const MARK: &str = "[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=about:internet\r\n";

type Files = &'static [(&'static str, usize)];
/// A small file that lies whole in a piece it shares, between two programs.
const SHARING: Files = &[("setup.exe", 3 * PIECE + 100), ("read.txt", 10), ("more.exe", 2 * PIECE)];
/// Two programs that share no piece: a person's file of one is the torrent's whatever there is of the other (#858).
const APART: Files = &[("setup.exe", 3 * PIECE), ("more.exe", 2 * PIECE)];

/// What file `name`, of `len` bytes, holds: no zero, and each piece its own.
fn bytes_of((name, len): (&str, usize)) -> Vec<u8> {
    (0..len).map(|n| (n * 7 + n / PIECE * 2 + usize::from(name.as_bytes()[0]) * 31) as u8 | 1).collect()
}

fn mark_of(path: &Path) -> Option<String> {
    std::fs::read_to_string(stream(path)).ok()
}

fn stream(path: &Path) -> PathBuf {
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    stream.into()
}

/// What Windows PowerShell says to `script`, `$env:AT` being `path`.
fn powershell(script: &str, path: &Path) -> String {
    let out = Command::new("powershell").args(["-NoProfile", "-Command", script]).env("AT", path).output().unwrap();
    assert!(out.status.success(), "{script}: {out:?}");
    String::from_utf8(out.stdout).unwrap().trim().replace("\r\n", "\n")
}

/// A torrent's file as it is: its bytes, its time and its mark.
fn as_it_is(path: &Path) -> (Vec<u8>, SystemTime, Option<String>) {
    (std::fs::read(path).unwrap(), std::fs::metadata(path).unwrap().modified().unwrap(), mark_of(path))
}

/// `files` seeded, and the folder an engine downloads them into.
struct Torrent {
    files: Files,
    dir: TempDir,
    gate: Arc<super::super::files::Gate>,
    _opens: Opens,
    _seeder: Arc<librqbit::Session>,
    source: Vec<u8>,
}

impl Torrent {
    async fn of(files: Files) -> Self {
        let dir = temp();
        let pack = dir.path().join("seed/pack");
        std::fs::create_dir_all(&pack).unwrap();
        for file in files {
            std::fs::write(pack.join(file.0), bytes_of(*file)).unwrap();
        }
        let (_seeder, source, ..) = seed(dir.path(), &pack, PIECE as u32).await;
        let gate = Arc::new(super::super::files::Gate::default());
        std::fs::create_dir_all(dir.path().join("downloads/pack")).unwrap();
        Self { files, dir, _opens: Opens(gate.clone()), gate, _seeder, source }
    }

    fn at(&self, name: &str) -> PathBuf {
        self.dir.path().join("downloads/pack").join(name)
    }

    /// Added, over what's at its paths.
    async fn added(&self) -> (Engine, u64) {
        let engine = engine_at(self.dir.path(), &self.gate, Ticks::Usual).await;
        let id = add(&engine, &self.dir.path().join("downloads"), AddSource::TorrentFile(self.source.clone()), false).await.unwrap().id;
        (engine, id)
    }

    async fn seeding(&self) -> (Engine, u64) {
        let (engine, id) = self.added().await;
        seeds(&engine, id).await;
        (engine, id)
    }

    /// Stopped and started again: seeding with no check.
    async fn restarted(&self, engine: Engine, id: u64) -> Engine {
        engine.stop().await;
        self.gate.hold(true);
        let engine = engine_at(self.dir.path(), &self.gate, Ticks::Usual).await;
        seeds(&engine, id).await;
        assert_eq!(librqbit_torrent(&engine, id).await, 1, "added once, with its saved pieces");
        self.gate.hold(false);
        engine
    }
}

/// Torrent `id` seeds, each of its files as its note keeps it.
async fn seeds(engine: &Engine, id: u64) {
    sampled(engine, id).await;
    wait_for(engine, id, Status::Seeding).await;
    settled(engine).await;
    let edited = engine.inspect(move |a| {
        let record = &a.torrents[&id].record;
        super::super::notes::start_checks(&record.notes, &record.normal(), super::super::notes::at_paths(&record.paths()))
    });
    assert!(!edited.await, "a file isn't as it was noted");
}

/// Pauses, restarts, checks and moves torrent `id`, by a rename and by a copy, which change none of its files.
async fn goes_on(torrent: &Torrent, mut engine: Engine, id: u64) {
    let all = |folder: &Path| torrent.files.iter().map(|(name, _)| as_it_is(&folder.join("pack").join(name))).collect::<Vec<_>>();
    let downloads = torrent.dir.path().join("downloads");
    let before = all(&downloads);
    engine.command(id, TorrentCommand::Pause).await.unwrap();
    until(&engine, id, |s| matches!(s, Status::Done { .. })).await;
    assert!(all(&downloads) == before, "paused");
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    seeds(&engine, id).await;
    assert!(all(&downloads) == before, "resumed");
    engine = torrent.restarted(engine, id).await;
    assert!(all(&downloads) == before, "restarted");
    engine.command(id, TorrentCommand::Check).await.unwrap();
    seeds(&engine, id).await;
    assert!(all(&downloads) == before, "checked");
    for (to, copies) in [("renamed", false), ("copied", true)] {
        let to = torrent.dir.path().join(to);
        std::fs::create_dir(&to).unwrap();
        holding(&engine, copies, None).await;
        engine.command(id, move_to(&to)).await.unwrap();
        moved(&engine, id).await;
        seeds(&engine, id).await;
        assert!(all(&to) == before, "moved, copies {copies}");
        engine = torrent.restarted(engine, id).await;
        assert!(all(&to) == before, "restarted once moved, copies {copies}");
    }
    engine.stop().await;
}

/// Every file downloaded is marked, as Windows, its PowerShell and Explorer tell it, a small one too that lies whole in a
/// piece it shares; and nothing takes it for an edit.
#[tokio::test(flavor = "multi_thread")]
async fn a_downloaded_file_is_marked_and_stays_the_torrents() {
    let torrent = Torrent::of(SHARING).await;
    let (engine, id) = torrent.seeding().await;
    for &(name, len) in SHARING {
        let (bytes, _, mark) = as_it_is(&torrent.at(name));
        assert!(bytes == bytes_of((name, len)), "{name}");
        assert_eq!(mark.as_deref(), Some(MARK), "{name}");
    }
    let program = torrent.at("setup.exe");
    let told = powershell("(Get-Item -LiteralPath $env:AT -Stream Zone.Identifier).Length", &program);
    assert_eq!(told, MARK.len().to_string());
    assert_eq!(powershell("Get-Content -LiteralPath $env:AT -Stream Zone.Identifier", &program), MARK.trim().replace("\r\n", "\n"));
    // What Explorer asks before it runs a program (`IInternetSecurityManager::MapUrlToZone`).
    let zone = "[System.Security.Policy.Zone]::CreateFromUrl($env:AT).SecurityZone";
    assert_eq!(powershell(zone, &program), "Internet");
    goes_on(&torrent, engine, id).await;
}

/// A file that was the person's, whole, is only read: it isn't marked, as the one beside it is.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_was_there_whole_isnt_marked() {
    let torrent = Torrent::of(APART).await;
    let theirs = torrent.at("setup.exe");
    std::fs::write(&theirs, bytes_of(APART[0])).unwrap();
    let before = as_it_is(&theirs);
    let (engine, id) = torrent.seeding().await;
    assert!(as_it_is(&theirs) == before);
    assert_eq!(mark_of(&torrent.at("more.exe")).as_deref(), Some(MARK));
    goes_on(&torrent, engine, id).await;
}

/// A half of a file another program left, which Phantom downloads the rest of, is marked; the mark a browser left on one
/// stays as it was.
#[tokio::test(flavor = "multi_thread")]
async fn a_half_file_is_marked_once_its_rest_is_downloaded() {
    let torrent = Torrent::of(APART).await;
    for file in APART {
        let mut half = bytes_of(*file);
        half[PIECE..].fill(0);
        std::fs::write(torrent.at(file.0), half).unwrap();
    }
    let browsers = "[ZoneTransfer]\r\nZoneId=3\r\nReferrerUrl=https://a.example/\r\nHostUrl=https://a.example/more.exe\r\n";
    std::fs::write(stream(&torrent.at("more.exe")), browsers).unwrap();
    let (engine, id) = torrent.seeding().await;
    assert_eq!(mark_of(&torrent.at("setup.exe")).as_deref(), Some(MARK));
    assert_eq!(mark_of(&torrent.at("more.exe")).as_deref(), Some(browsers));
    goes_on(&torrent, engine, id).await;
}

/// The person takes the mark off a whole file (*Unblock*): nothing Phantom does later puts it back.
#[tokio::test(flavor = "multi_thread")]
async fn a_mark_taken_off_isnt_put_back() {
    let torrent = Torrent::of(SHARING).await;
    let (engine, id) = torrent.seeding().await;
    let program = torrent.at("setup.exe");
    let before = as_it_is(&program);
    powershell("Unblock-File -LiteralPath $env:AT", &program);
    let after = as_it_is(&program);
    assert_eq!(after.2, None);
    assert!(after.0 == before.0);
    eprintln!("Unblock-File changes the file's time: {}", after.1 != before.1);
    // The next start reads the file again if its time changed: that's Windows' doing, and it still matches.
    engine.command(id, TorrentCommand::Check).await.unwrap();
    seeds(&engine, id).await;
    goes_on(&torrent, engine, id).await;
}

/// Replace sends the person's files to the Trash as they are, and the torrent's own in their place are marked.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_replace_makes_is_marked() {
    let torrent = Torrent::of(SHARING).await;
    for &(name, len) in SHARING {
        std::fs::write(torrent.at(name), vec![0x5a; len]).unwrap();
    }
    let (engine, id) = torrent.added().await;
    wait_for(&engine, id, Status::FilesDontMatch).await;
    engine.command(id, TorrentCommand::Replace { keep: Default::default(), asked: None }).await.unwrap();
    seeds(&engine, id).await;
    for &(name, len) in SHARING {
        assert!(std::fs::read(torrent.at(name)).unwrap() == bytes_of((name, len)), "{name}");
        assert_eq!(mark_of(&torrent.at(name)).as_deref(), Some(MARK), "{name}");
    }
    goes_on(&torrent, engine, id).await;
}

/// Another client's half of a program with no piece of its own, which ends where its bytes do, is marked.
#[tokio::test(flavor = "multi_thread")]
async fn a_cut_half_of_a_small_file_is_marked() {
    const SMALL: Files = &[("a.txt", PIECE / 2), ("setup.exe", PIECE), ("z.txt", PIECE / 2)];
    let torrent = Torrent::of(SMALL).await;
    std::fs::write(torrent.at("a.txt"), bytes_of(SMALL[0])).unwrap();
    std::fs::write(torrent.at("setup.exe"), &bytes_of(SMALL[1])[..PIECE / 2]).unwrap();
    let (engine, _) = torrent.seeding().await;
    engine.stop().await;
    assert_eq!(mark_of(&torrent.at("setup.exe")).as_deref(), Some(MARK));
}
