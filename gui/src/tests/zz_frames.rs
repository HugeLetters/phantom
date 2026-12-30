//! Temporary: every frame's pixels and what a pointer move costs, to compare two builds.
use std::hash::{DefaultHasher, Hash, Hasher};

use proto::Snapshot;
use rune::{Key, KeyEvent, Mods, Runtime};

use super::asleep::Asleep;
use super::power_saving::choose;
use super::progress::{in_style, long_list};
use super::{FRAME, app_in, desk, pane_lands, settle, tap, torrent, wait};
use crate::model::Phantom;
use crate::model::settings::Tab;
use crate::service::Live;
use crate::style::ThemeHalf;
use crate::style::theme::Appearance;
use crate::style::thieves::THIEVES;

struct Shots(String, usize);
impl Shots {
    fn shot<S: 'static>(&mut self, rt: &mut Runtime<S>) {
        let mut h = DefaultHasher::new();
        rt.capture_subtree_pixels("kit-root").expect("drawn").rgba().hash(&mut h);
        println!("SHOT {} {} {:016x}", self.0, self.1, h.finish());
        self.1 += 1;
    }
    fn run<S: 'static>(&mut self, rt: &mut Runtime<S>, frames: usize) {
        for _ in 0..frames {
            rt.frame(FRAME);
            self.shot(rt);
        }
    }
    fn to<S: 'static>(&mut self, rt: &mut Runtime<S>, (x, y): (f32, f32), frames: usize) {
        rt.pointer_move(x, y);
        self.run(rt, frames);
    }
}

fn mid(rt: &Runtime<Phantom>, path: &str) -> (f32, f32) {
    let e = rt.elements().into_iter().find(|e| !e.exiting && e.path.ends_with(path)).unwrap_or_else(|| panic!("no {path}"));
    let [x, y, w, h] = e.rect;
    (x + w / 2.0, y + h / 2.0)
}

fn files_too(dark: bool) -> Runtime<Phantom> {
    let service = super::files::album([false, true, false], [true, false, false], None);
    let more = (2..40).map(|i| torrent(i, &format!("Torrent {i:03}"))).collect();
    let mut rt = app_in(service.with_torrents(more).paused(), dark);
    in_style(&mut rt, &THIEVES);
    rt.set_viewport((960.0, 600.0), 1.0);
    wait(&mut rt, 1.0);
    rt
}

fn list(rt: &mut Runtime<Phantom>, s: &mut Shots) {
    let row = |rt: &Runtime<Phantom>, i: u64| mid(rt, &format!("viewport/rows/{i}"));
    for i in [3, 4, 5, 4] {
        let p = row(rt, i);
        s.to(rt, p, 5);
    }
    s.run(rt, 25);
    for i in [5, 6, 7, 8, 9, 8, 7, 3] {
        let p = row(rt, i);
        s.to(rt, p, 1);
    }
    s.run(rt, 25);
    // The toggle, and off it.
    let t = mid(rt, "viewport/rows/4/4/toggle");
    s.to(rt, t, 8);
    let p = row(rt, 4);
    s.to(rt, p, 4);
    // A press held, away and back, then let go: selected under the pointer.
    rt.pointer_down(p.0, p.1);
    s.run(rt, 5);
    let q = row(rt, 6);
    s.to(rt, q, 5);
    s.to(rt, p, 5);
    rt.pointer_up(p.0, p.1);
    s.run(rt, 50);
    let q = row(rt, 5);
    s.to(rt, q, 6);
    s.to(rt, p, 6);
    s.to(rt, q, 20);
    // The keys take the selection from under the pointer and to it.
    s.to(rt, p, 10);
    for key in [Key::Down, Key::Up] {
        rt.key(KeyEvent { key, mods: Mods::default() });
        s.run(rt, 15);
    }
    // Scrolled under a still pointer.
    for by in [-40.0, -300.0, 150.0] {
        rt.wheel(p.0, p.1, by);
        s.run(rt, 15);
    }
    rt.pointer_leave();
    s.run(rt, 30);
}

#[test]
fn zz_shots_list() {
    for (name, dark, saving, still) in [
        ("dark", true, "never", false),
        ("light", false, "never", false),
        ("reduced", true, "never", true),
        ("saving", true, "always", false),
    ] {
        let mut rt = files_too(dark);
        choose(&mut rt, saving);
        rt.set_system_reduced_motion(still);
        wait(&mut rt, 1.0);
        list(&mut rt, &mut Shots(format!("list-{name}"), 0));
    }
}

#[test]
fn zz_shots_files() {
    for (name, saving, still) in [("moving", "never", false), ("reduced", "never", true), ("saving", "always", false)] {
        let mut rt = files_too(true);
        choose(&mut rt, saving);
        rt.set_system_reduced_motion(still);
        tap(&mut rt, "rows/1");
        wait(&mut rt, 1.5);
        let s = &mut Shots(format!("files-{name}"), 0);
        let f = |rt: &Runtime<Phantom>, i: u64| mid(rt, &format!("files/viewport/rows/{i}"));
        for i in [0, 1, 2, 1, 0] {
            let p = f(&rt, i);
            s.to(&mut rt, p, 6);
        }
        s.run(&mut rt, 20);
        let p = f(&rt, 1);
        s.to(&mut rt, p, 3);
        rt.pointer_down(p.0, p.1);
        s.run(&mut rt, 3);
        rt.pointer_up(p.0, p.1);
        s.run(&mut rt, 30);
        for path in ["files/viewport/rows/2", "files/viewport/rows/1", "viewport/rows/3"] {
            let p = mid(&rt, path);
            s.to(&mut rt, p, 8);
        }
        rt.pointer_leave();
        s.run(&mut rt, 20);
    }
}

/// Rows leaving and coming under a still pointer.
#[test]
fn zz_shots_passing() {
    let mut rt = files_too(true);
    let s = &mut Shots("passing".into(), 0);
    let p = mid(&rt, "viewport/rows/5");
    s.to(&mut rt, p, 12);
    for round in 0..3 {
        rt.update(move |s, _| {
            let mut torrents = s.torrents.clone();
            match round {
                1 => torrents.insert(1, torrent(90, "New")),
                _ => drop(torrents.remove(2)),
            }
            let (epoch, version) = s.latest;
            s.apply(Live::Snapshot(Snapshot { epoch, version: version + 1, torrents, watching: s.pane.watched(), ..Default::default() }));
        });
        s.run(&mut rt, 8);
        s.to(&mut rt, (p.0, p.1 + 28.0), 8);
        s.to(&mut rt, p, 60);
    }
}

/// The pointer over all of both windows.
#[test]
fn zz_shots_sweep() {
    let mut rt = files_too(true);
    tap(&mut rt, "rows/1");
    wait(&mut rt, 1.5);
    let s = &mut Shots("sweep-main".into(), 0);
    for y in (10..600).step_by(22) {
        for x in [60.0, 330.0, 700.0] {
            s.to(&mut rt, (x, y as f32), 3);
        }
    }
    for tab in [Tab::General, Tab::Network, Tab::Appearance] {
        let mut d = desk(super::files::album([false; 3], [false; 3], None).paused());
        for half in [Appearance::Light, Appearance::Dark] {
            d.main.state.looks.borrow_mut().set(half, ThemeHalf::defaults(&THIEVES));
        }
        d.settle();
        crate::model::settings::open(&mut d.settings.state);
        crate::model::settings::show_tab(&mut d.settings.state, tab);
        d.settle();
        d.settings.set_viewport((760.0, 560.0), 1.0);
        wait(&mut d.settings, 1.0);
        let s = &mut Shots(format!("sweep-{tab:?}"), 0);
        for y in (8..560).step_by(18) {
            for x in [90.0, 300.0, 560.0] {
                s.to(&mut d.settings, (x, y as f32), 3);
            }
        }
    }
}

/// How many frames a window that sleeps draws for a hover.
#[test]
fn zz_frames_asleep() {
    let mut rt = long_list(200);
    rt.set_viewport((960.0, 600.0), 1.0);
    let mut w = Asleep::new(rt, 2.0, |s| &s.screen.locals);
    for i in [2, 3, 4, 3] {
        let (x, y) = w.middle(&format!("viewport/rows/{i}"));
        w.rt.pointer_move(x, y);
        w.handle();
        println!("SHOT asleep {i} {}", w.pass(1.0));
    }
}

#[cfg(target_os = "macos")]
fn instructions() -> u64 {
    #[link(name = "proc")]
    unsafe extern "C" {
        fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut u64) -> i32;
    }
    let mut info = [0u64; 64];
    // rusage_info_v4: a 16-byte uuid, then u64s; ri_instructions is the 30th of them.
    assert_eq!(unsafe { proc_pid_rusage(std::process::id() as i32, 4, info.as_mut_ptr()) }, 0);
    info[2 + 29]
}

#[cfg(target_os = "macos")]
#[test]
fn zz_cost() {
    let median = |mut v: Vec<u64>| {
        v.sort_unstable();
        v[v.len() / 2] as f64 / 1e6
    };
    let report = |name: &str, v: Vec<u64>, views: u64| println!("COST {name}: {:.1} M, {views} views in 12", median(v));
    let files = (0..12).map(|index| proto::File {
        original: None,
        index,
        path: format!("{index:02} Track.flac").into(),
        size_bytes: 4 << 20,
        progress_bytes: Some(2 << 20),
        priority: proto::Priority::Normal,
        missing: false,
        mismatched: false,
        on_disk: true,
        too_big: None,
    });
    let torrents = (0..200)
        .map(|i| proto::TorrentInfo { status: proto::Status::Paused, download_bytes_per_sec: 0, ..torrent(i, &format!("Torrent {i:03}")) })
        .collect();
    let service = crate::service::MemoryService::new().with_torrents(torrents).with_files(1, files.collect()).paused();
    let mut rt = app_in(service, true);
    in_style(&mut rt, &THIEVES);
    rt.set_viewport((960.0, 600.0), 2.0);
    rt.check_live_only(false);
    rt.state.screen.locals.hold_turning(true);
    wait(&mut rt, 2.0);
    let mut go = |rt: &mut Runtime<Phantom>, name: &str, at: &dyn Fn(usize) -> String, frames: usize| {
        let views = rt.state.screen.locals.views();
        let mut spent = Vec::new();
        for i in 0..12 {
            let (x, y) = mid(rt, &at(i));
            let from = instructions();
            rt.pointer_move(x, y);
            for _ in 0..frames {
                rt.frame(FRAME);
            }
            spent.push(instructions() - from);
        }
        report(name, spent, rt.state.screen.locals.views() - views);
    };
    go(&mut rt, "list, row to row, till it rests (45 frames)", &|i| format!("viewport/rows/{}", 2 + i % 4), 45);
    for frames in [1, 6] {
        let of = |i: usize| format!("viewport/rows/{}", 2 + i % 4);
        go(&mut rt, &format!("list, row to row ({frames} frames)"), &of, frames);
    }
    go(&mut rt, "list, quickly over rows (1 frame each)", &|i| format!("viewport/rows/{}", 1 + i), 1);
    wait(&mut rt, 1.0);
    let full = |rt: &mut Runtime<Phantom>, name: &str| {
        let views = rt.state.screen.locals.views();
        let spent = (0..12)
            .map(|_| {
                let from = instructions();
                rt.update(|_, _| ());
                rt.frame(FRAME);
                instructions() - from
            })
            .collect();
        report(name, spent, rt.state.screen.locals.views() - views);
    };
    rt.pointer_leave();
    wait(&mut rt, 1.0);
    full(&mut rt, "a full view, the list");
    tap(&mut rt, "rows/1");
    pane_lands(|| settle(&mut rt));
    rt.pointer_leave();
    wait(&mut rt, 2.0);
    full(&mut rt, "a full view, the list and Files, a row selected");
    go(&mut rt, "Files, row to row (45 frames)", &|i| format!("files/viewport/rows/{}", i % 3), 45);
    go(&mut rt, "Files, row to row (1 frame)", &|i| format!("files/viewport/rows/{}", i % 3), 1);
}
