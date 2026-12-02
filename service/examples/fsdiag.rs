//! Temporary diagnosis of #678: when does FSEvents deliver on a hosted macOS runner.
use notify::{Config, RecommendedWatcher, RecursiveMode, Watcher};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

fn probe(rx: &mpsc::Receiver<notify::Result<notify::Event>>, folder: &Path, secs: u64) -> Option<Duration> {
    let start = Instant::now();
    let file = folder.join(".probe");
    while start.elapsed() < Duration::from_secs(secs) {
        std::fs::write(&file, b"").unwrap();
        std::thread::sleep(Duration::from_millis(100));
        std::fs::remove_file(&file).unwrap();
        while let Ok(ev) = rx.recv_timeout(Duration::from_millis(200)) {
            if ev.is_ok_and(|e| e.paths.iter().any(|p| p.ends_with(".probe"))) {
                return Some(start.elapsed());
            }
        }
    }
    None
}

fn case(name: &str, root: &Path, watches: &[(&str, RecursiveMode)], probe_in: &str) {
    let base = root.join(name.replace(' ', "_"));
    std::fs::create_dir_all(base.join("downloads/pack")).unwrap();
    let (tx, rx) = mpsc::channel();
    let mut w = RecommendedWatcher::new(tx, Config::default()).unwrap();
    let t = Instant::now();
    for (p, m) in watches {
        w.watch(&base.join(p), *m).unwrap();
    }
    let watched = t.elapsed();
    let got = probe(&rx, &base.join(probe_in), 30);
    println!("{name}: watch calls {watched:?}, first event for {probe_in}: {got:?}");
}

fn main() {
    use RecursiveMode::*;
    let tmp = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let slash_tmp = tempfile::tempdir_in("/tmp").unwrap();
    println!("TMPDIR {:?}", std::env::temp_dir());
    for round in 0..2 {
        for (label, root) in [("TMPDIR", tmp.path()), ("HOME", home.path()), ("/tmp", slash_tmp.path())] {
            let r: PathBuf = root.join(format!("r{round}"));
            case(&format!("{label} one-rec"), &r, &[("downloads", Recursive)], "downloads");
            case(&format!("{label} one-nonrec"), &r, &[("downloads", NonRecursive)], "downloads");
            case(&format!("{label} nested pack"), &r, &[("downloads", NonRecursive), ("downloads/pack", Recursive)], "downloads/pack");
            case(&format!("{label} nested down"), &r, &[("downloads", NonRecursive), ("downloads/pack", Recursive)], "downloads");
        }
    }
}
